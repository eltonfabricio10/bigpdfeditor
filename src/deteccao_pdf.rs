//! Detecção de campos a partir da estrutura do PDF, além do texto:
//! campos AcroForm reais, linhas de preenchimento desenhadas,
//! underscores, caixinhas vetoriais e células de tabela vazias.
//!
//! Prioridade na deduplicação: AcroForm > underscore/linha
//! desenhada > rótulo com ":" (detecção por texto) > célula.
//! Clicar pra criar campo continua como reserva na interface.
//!
//! Confiança (desenho ambíguo não inventa campo): cada candidato
//! soma pontos de geometria e de rótulo e só entra acima do
//! limiar. Linha de largura da página, sublinhado de título,
//! separador de seção, linha grossa/tracejada sem rótulo com
//! ":", borda de célula, célula já preenchida e célula vazia de
//! tabela de dados (cabeçalho acima + irmãs preenchidas) ficam
//! de fora. Com duas colunas, rótulo só associa na mesma coluna
//! e a lista final sai em ordem de Tab (esquerda, depois direita).

use crate::conteudo::{self, Tipo};
use crate::deteccao::{self, Colunas};
use crate::modelo::{Caixinha, Campo, Formatacao, LinhaTexto, Retangulo};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::path::Path;

/// Desenho vetorial original da página (borda de tabela, linha,
/// moldura): área total + faixas dos segmentos. A prévia usa pra
/// restaurar o desenho que atravessa o corte de um parágrafo
/// editado — na cópia ele não desce (topo acima do parágrafo),
/// então na tela também não pode esticar.
#[derive(Clone, Debug)]
pub struct CaminhoOriginal {
    pub pagina: usize,
    pub area: Retangulo,
    /// Caixa de cada segmento, expandida um pouco (traço).
    pub faixas: Vec<Retangulo>,
}

pub struct Detectados {
    pub campos: Vec<Campo>,
    pub caixinhas: Vec<Caixinha>,
    /// Imagens originais da página, pelo objeto.
    pub imagens: Vec<crate::modelo::ImagemOriginal>,
    /// Desenho vetorial original (pra prévia fiel).
    pub caminhos: Vec<CaminhoOriginal>,
    /// O documento é cifrado (a interface guarda a senha e
    /// pergunta recifrar/sem senha ao salvar).
    pub cifrado: bool,
}

impl Detectados {
    fn so_texto(campos: Vec<Campo>, caixinhas: Vec<Caixinha>) -> Self {
        Self {
            campos,
            caixinhas,
            imagens: Vec::new(),
            caminhos: Vec::new(),
            cifrado: false,
        }
    }
}

/// Carrega o documento pra detecção: cifrado abre com a senha
/// (em memória, via `cifrado::carregar_documento` +
/// descriptografar); sem senha certa, devolve `None` e a
/// detecção fica só com o texto do Poppler. Permissão de
/// modificar não é conferida aqui — detectar é leitura; quem
/// confere é o salvamento.
fn carregar(caminho: &Path, senha: Option<&str>) -> Option<(Document, bool)> {
    let mut doc = crate::cifrado::carregar_documento_leve(caminho).ok()?;
    if crate::cifrado::eh_cifrado(&doc) {
        crate::cifrado::descriptografar(&mut doc, senha.unwrap_or("")).ok()?;
        Some((doc, true))
    } else {
        Some((doc, false))
    }
}

/// Detecta na página: junta estrutura do PDF com a detecção por
/// texto já existente, sem duplicar o mesmo campo.
pub fn detectar(
    caminho: &Path,
    pagina: usize,
    linhas: &[LinhaTexto],
    largura_pagina: f64,
    formato_padrao: Formatacao,
) -> Detectados {
    detectar_com_senha(
        caminho,
        None,
        pagina,
        linhas,
        largura_pagina,
        formato_padrao,
    )
}

/// Igual a `detectar`, com a senha do PDF cifrado (só memória).
pub fn detectar_com_senha(
    caminho: &Path,
    senha: Option<&str>,
    pagina: usize,
    linhas: &[LinhaTexto],
    largura_pagina: f64,
    formato_padrao: Formatacao,
) -> Detectados {
    detectar_completo(
        caminho,
        senha,
        pagina,
        linhas,
        largura_pagina,
        formato_padrao,
        &mut [],
    )
}

/// Detecção + herança de fonte dos blocos numa carga só do
/// documento (arquivo grande: carregar duas vezes era metade do
/// tempo de abrir/trocar de página).
pub fn detectar_completo(
    caminho: &Path,
    senha: Option<&str>,
    pagina: usize,
    linhas: &[LinhaTexto],
    largura_pagina: f64,
    formato_padrao: Formatacao,
    blocos: &mut [crate::modelo::Bloco],
) -> Detectados {
    let (mut campos, mut caixinhas) =
        crate::deteccao::campos_e_caixinhas(pagina, linhas, largura_pagina, formato_padrao);
    let Some((doc, cifrado)) = carregar(caminho, senha) else {
        return Detectados::so_texto(campos, caixinhas);
    };
    let paginas = doc.get_pages();
    let Some(&pagina_id) = paginas.get(&(pagina as u32 + 1)) else {
        let mut detectados = Detectados::so_texto(campos, caixinhas);
        detectados.cifrado = cifrado;
        return detectados;
    };
    let (_, altura) = conteudo::tamanho_pagina(&doc, pagina_id);
    herdar_no_doc(&doc, pagina_id, pagina, blocos);

    let mut novos_campos: Vec<Campo> = Vec::new();
    let mut novas_caixinhas: Vec<Caixinha> = Vec::new();

    // 1) AcroForm real (widget annotations da página).
    acroform(
        &doc,
        pagina_id,
        pagina,
        altura,
        formato_padrao,
        &mut novos_campos,
        &mut novas_caixinhas,
    );

    let colunas = deteccao::detectar_colunas(linhas, largura_pagina);

    // 2) Underscores no texto: "Nome: __________".
    underscores(
        pagina,
        linhas,
        largura_pagina,
        colunas.as_ref(),
        formato_padrao,
        &mut novos_campos,
    );

    // 3) Desenho vetorial: linhas, caixinhas e células.
    // Áreas convertidas pras coordenadas da tela (rotação/recorte).
    let caixa = conteudo::caixa_pagina(&doc, pagina_id);
    let mut grupos = conteudo::grupos_da_pagina(&doc, pagina_id);
    for grupo in &mut grupos {
        grupo.area = grupo.area.map(|a| caixa.para_tela(a));
        for segmento in &mut grupo.segmentos {
            let p1 = caixa.para_tela(Retangulo::new(segmento.x1, segmento.y1, 0.0, 0.0));
            let p2 = caixa.para_tela(Retangulo::new(segmento.x2, segmento.y2, 0.0, 0.0));
            segmento.x1 = p1.x;
            segmento.y1 = p1.y;
            segmento.x2 = p2.x;
            segmento.y2 = p2.y;
        }
    }
    vetorial(
        pagina,
        &grupos,
        linhas,
        largura_pagina,
        colunas.as_ref(),
        formato_padrao,
        &mut novos_campos,
        &mut novas_caixinhas,
    );

    // Junta sem duplicar, com prioridade de verdade: AcroForm >
    // underscore > vetorial > texto. O primeiro que chegou manda;
    // os de estrutura expulsam os de texto sobrepostos.
    let mut aceitos: Vec<Campo> = Vec::new();
    for novo in novos_campos {
        if !aceitos.iter().any(|c| sobrepoe(&c.area, &novo.area)) {
            aceitos.push(novo);
        }
    }
    for novo in aceitos {
        campos.retain(|c| !sobrepoe(&c.area, &novo.area));
        campos.push(novo);
    }
    let mut aceitas: Vec<Caixinha> = Vec::new();
    for nova in novas_caixinhas {
        if !aceitas.iter().any(|c| sobrepoe(&c.area, &nova.area)) {
            aceitas.push(nova);
        }
    }
    for nova in aceitas {
        caixinhas.retain(|c| !sobrepoe(&c.area, &nova.area));
        caixinhas.push(nova);
    }
    // Ordem de Tab: coluna esquerda de cima a baixo, depois a
    // direita. Sem texto que revele a calha (só AcroForm, por
    // exemplo), tenta achar a calha nas próprias áreas.
    let colunas = colunas.or_else(|| {
        let areas: Vec<Retangulo> = campos
            .iter()
            .map(|c| c.area)
            .chain(caixinhas.iter().map(|c| c.area))
            .collect();
        deteccao::detectar_colunas_areas(&areas, largura_pagina)
    });
    deteccao::ordenar_por_coluna(&mut campos, colunas.as_ref(), |c| c.area);
    deteccao::ordenar_por_coluna(&mut caixinhas, colunas.as_ref(), |c| c.area);
    // Imagens pelo objeto e desenho vetorial, da mesma carga
    // (antes a interface carregava o PDF mais duas vezes).
    let imagens = conteudo::imagens_da_pagina(&doc, pagina_id, pagina);
    let caminhos: Vec<CaminhoOriginal> = grupos
        .iter()
        .filter(|g| g.tipo == Tipo::Caminho)
        .filter_map(|g| {
            let area = g.area?;
            if g.segmentos.is_empty() || (area.largura <= 0.0 && area.altura <= 0.0) {
                return None;
            }
            let faixas = g
                .segmentos
                .iter()
                .map(|seg| {
                    let x = seg.x1.min(seg.x2) - 2.0;
                    let y = seg.y1.min(seg.y2) - 2.0;
                    Retangulo::new(
                        x,
                        y,
                        (seg.x2 - seg.x1).abs() + 4.0,
                        (seg.y2 - seg.y1).abs() + 4.0,
                    )
                })
                .collect();
            Some(CaminhoOriginal {
                pagina,
                area,
                faixas,
            })
        })
        .collect();
    Detectados {
        campos,
        caixinhas,
        imagens,
        caminhos,
        cifrado,
    }
}

fn sobrepoe(a: &Retangulo, b: &Retangulo) -> bool {
    let x = (a.direita().min(b.direita()) - a.x.max(b.x)).max(0.0);
    let y = (a.baixo().min(b.baixo()) - a.y.max(b.y)).max(0.0);
    let menor = (a.largura * a.altura).min(b.largura * b.altura).max(1.0);
    x * y > menor * 0.35
}

fn texto_pdf(objeto: &Object) -> Option<String> {
    match objeto {
        Object::String(bytes, _) => {
            if bytes.starts_with(&[0xFE, 0xFF]) {
                let unidades: Vec<u16> = bytes[2..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| u16::from_be_bytes([p[0], p[1]]))
                    .collect();
                String::from_utf16(&unidades).ok()
            } else {
                Some(bytes.iter().map(|b| *b as char).collect())
            }
        }
        _ => None,
    }
}

/// Nome do campo AcroForm virando rótulo legível:
/// "nome_completo" / "endereco.rua" -> "Nome completo" / "Rua".
fn rotulo_do_nome(nome: &str) -> String {
    let ultimo = nome.rsplit('.').next().unwrap_or(nome);
    let mut rotulo = ultimo.replace(['_', '-'], " ");
    if let Some(primeira) = rotulo.chars().next() {
        rotulo = primeira.to_uppercase().collect::<String>() + &rotulo[primeira.len_utf8()..];
    }
    rotulo.trim().to_string()
}

fn acroform(
    doc: &Document,
    pagina_id: ObjectId,
    pagina: usize,
    altura: f64,
    formato_padrao: Formatacao,
    campos: &mut Vec<Campo>,
    caixinhas: &mut Vec<Caixinha>,
) {
    let Ok(pagina_dict) = doc.get_object(pagina_id).and_then(|o| o.as_dict()) else {
        return;
    };
    let Ok(anotacoes) = pagina_dict.get(b"Annots") else {
        return;
    };
    let Ok(itens) = conteudo::resolver(doc, anotacoes).as_array() else {
        return;
    };
    for item in itens {
        let dict = conteudo::dicionario(doc, item);
        let subtipo = dict
            .get(b"Subtype")
            .and_then(|o| o.as_name())
            .map(|n| String::from_utf8_lossy(n).to_string())
            .unwrap_or_default();
        if subtipo != "Widget" {
            continue;
        }
        // /FT, /T, /V e /Ff podem vir do pai.
        let (tipo_campo, nome, valor, flags) = campo_e_nome(doc, &dict);
        // Somente-leitura não vira campo editável; botão de ação
        // (pushbutton) não é caixinha.
        if flags & 1 != 0 || flags & (1 << 16) != 0 {
            continue;
        }
        let Some(area) = retangulo_anotacao(doc, &dict, altura) else {
            continue;
        };
        let area = conteudo::caixa_pagina(doc, pagina_id).para_tela(area);
        let rotulo = nome
            .as_deref()
            .map(rotulo_do_nome)
            .unwrap_or_else(|| "Campo".to_string());
        match tipo_campo.as_deref() {
            Some("Btn") => caixinhas.push(Caixinha {
                pagina,
                rotulo,
                area,
                marcada: valor.as_deref().map(|v| v != "Off").unwrap_or(false),
            }),
            Some("Tx") | None => campos.push(Campo {
                pagina,
                rotulo,
                area,
                texto_original: valor.clone().unwrap_or_default(),
                texto: valor.unwrap_or_default(),
                formato: formato_padrao,
            }),
            _ => {}
        }
    }
}

fn campo_e_nome(
    doc: &Document,
    dict: &Dictionary,
) -> (Option<String>, Option<String>, Option<String>, i64) {
    let mut tipo = None;
    let mut valor = None;
    let mut flags = 0i64;
    let mut nomes: Vec<String> = Vec::new();
    let mut atual = dict.clone();
    for _ in 0..8 {
        if tipo.is_none() {
            tipo = atual
                .get(b"FT")
                .and_then(|o| o.as_name())
                .map(|n| String::from_utf8_lossy(n).to_string())
                .ok();
        }
        if valor.is_none() {
            if let Ok(v) = atual.get(b"V") {
                let v = conteudo::resolver(doc, v);
                valor = texto_pdf(v).or_else(|| {
                    v.as_name()
                        .map(|n| String::from_utf8_lossy(n).to_string())
                        .ok()
                });
            }
        }
        if flags == 0 {
            if let Ok(f) = atual.get(b"Ff") {
                flags = conteudo::numero(conteudo::resolver(doc, f)) as i64;
            }
        }
        if let Ok(t) = atual.get(b"T") {
            if let Some(nome) = texto_pdf(conteudo::resolver(doc, t)) {
                nomes.push(nome);
            }
        }
        match atual.get(b"Parent") {
            Ok(pai) => atual = conteudo::dicionario(doc, pai),
            Err(_) => break,
        }
    }
    nomes.reverse();
    let nome = if nomes.is_empty() {
        None
    } else {
        Some(nomes.join("."))
    };
    (tipo, nome, valor, flags)
}

fn retangulo_anotacao(doc: &Document, dict: &Dictionary, altura: f64) -> Option<Retangulo> {
    let rect = dict.get(b"Rect").ok()?;
    let valores = conteudo::resolver(doc, rect).as_array().ok()?;
    if valores.len() != 4 {
        return None;
    }
    let (x1, y1, x2, y2) = (
        conteudo::numero(&valores[0]),
        conteudo::numero(&valores[1]),
        conteudo::numero(&valores[2]),
        conteudo::numero(&valores[3]),
    );
    let (x, largura) = (x1.min(x2), (x2 - x1).abs());
    let topo = altura - y1.max(y2);
    Some(Retangulo::new(x, topo, largura, (y2 - y1).abs()))
}

/// Rótulo vizinho avaliado: texto, pontos de confiança e de
/// onde veio. Limiar de aceitação fica com quem chama.
struct RotuloVizinho {
    texto: String,
    pontos: i32,
    /// Rótulo à esquerda na mesma altura, com ":".
    esquerda_com_dois_pontos: bool,
    /// Rótulo acima (cabeçalho de célula / título do campo).
    acima: bool,
    /// Índice da linha do rótulo (pra não confundir com valor).
    linha: usize,
    /// Rótulo tinha ":".
    dois_pontos: bool,
    /// Distância do rótulo ao desenho (gap acima / distância à esquerda).
    gap: f64,
}

/// Mesma coluna? Rótulo abrangente só rotula campo abrangente
/// ou da esquerda (título acima de campo largo); rótulo da
/// direita nunca rotula campo da esquerda e vice-versa.
fn mesma_coluna(colunas: Option<&Colunas>, rotulo: &Retangulo, area: &Retangulo) -> bool {
    let Some(colunas) = colunas else {
        return true;
    };
    match (colunas.indice_coluna(rotulo), colunas.indice_coluna(area)) {
        (a, b) if a == b => true,
        (None, Some(0)) | (Some(0), None) => true,
        _ => false,
    }
}

/// Melhor rótulo de texto pra um desenho: à esquerda alinhado,
/// acima alinhado ou (se permitido) abaixo, como "Assinatura"
/// sob a linha. Pontos: base por posição + ":" + proximidade +
/// alinhamento; frase de parágrafo e rótulo longe sem ":" não
/// passam do limiar de quem chama (45).
fn rotulo_vizinho(
    linhas: &[LinhaTexto],
    paragrafo: &[bool],
    area: &Retangulo,
    referencia_y: f64,
    permitir_abaixo: bool,
    colunas: Option<&Colunas>,
) -> Option<RotuloVizinho> {
    let mut melhor: Option<RotuloVizinho> = None;
    let considerar = |candidato: RotuloVizinho, melhor: &mut Option<RotuloVizinho>| {
        if melhor
            .as_ref()
            .map(|m| candidato.pontos > m.pontos)
            .unwrap_or(true)
        {
            *melhor = Some(candidato);
        }
    };
    for (indice, linha) in linhas.iter().enumerate() {
        let Some((texto, dois_pontos)) = deteccao::rotulo_valido(&linha.texto) else {
            continue;
        };
        if !mesma_coluna(colunas, &linha.area, area) {
            continue;
        }
        // Linha de parágrafo não é rótulo, salvo com ":" explícito.
        if !dois_pontos && paragrafo.get(indice).copied().unwrap_or(false) {
            continue;
        }
        let centro_linha = linha.area.y + linha.area.altura / 2.0;
        let centro_area = area.y + area.altura / 2.0;
        // À esquerda, alinhado na vertical.
        let distancia = area.x - linha.area.direita();
        let desvio = (centro_linha - centro_area).abs();
        if (-4.0..=120.0).contains(&distancia) && desvio <= 10.0 {
            let mut pontos = 50;
            if dois_pontos {
                pontos += 20;
            }
            pontos += if distancia <= 24.0 {
                15
            } else if distancia <= 48.0 {
                10
            } else if distancia <= 80.0 {
                0
            } else {
                -20
            };
            if desvio <= 4.0 {
                pontos += 10;
            } else if desvio > 8.0 {
                pontos -= 10;
            }
            considerar(
                RotuloVizinho {
                    texto: texto.clone(),
                    pontos,
                    esquerda_com_dois_pontos: dois_pontos,
                    acima: false,
                    linha: indice,
                    dois_pontos,
                    gap: distancia,
                },
                &mut melhor,
            );
        }
        // Acima, alinhado na horizontal. `referencia_y` é a linha
        // de escrita ou o topo da célula.
        let gap = referencia_y - linha.area.baixo();
        let desvio_x = (linha.area.x - area.x).abs();
        let alinhado = desvio_x <= 40.0
            || (linha.area.x >= area.x - 8.0 && linha.area.direita() <= area.direita() + 8.0);
        if (-2.0..=48.0).contains(&gap) && alinhado && texto.split_whitespace().count() <= 5 {
            let mut pontos = 35;
            if dois_pontos {
                pontos += 15;
            }
            if desvio_x <= 8.0 {
                pontos += 10;
            }
            pontos += if (4.0..=24.0).contains(&gap) {
                10
            } else if gap > 36.0 {
                -15
            } else {
                0
            };
            considerar(
                RotuloVizinho {
                    texto: texto.clone(),
                    pontos,
                    esquerda_com_dois_pontos: false,
                    acima: true,
                    linha: indice,
                    dois_pontos,
                    gap,
                },
                &mut melhor,
            );
        }
        // Abaixo (assinatura sob a linha, legenda da célula).
        if permitir_abaixo {
            let gap = linha.area.y - area.baixo();
            if (0.0..=16.0).contains(&gap) && alinhado {
                // "Assinatura" centrada sob a linha é o caso típico.
                let mut pontos = 40;
                if dois_pontos {
                    pontos += 15;
                }
                let centro_rotulo = linha.area.x + linha.area.largura / 2.0;
                if desvio_x <= 8.0 || (centro_rotulo >= area.x && centro_rotulo <= area.direita()) {
                    pontos += 10;
                }
                considerar(
                    RotuloVizinho {
                        texto,
                        pontos,
                        esquerda_com_dois_pontos: false,
                        acima: false,
                        linha: indice,
                        dois_pontos,
                        gap,
                    },
                    &mut melhor,
                );
            }
        }
    }
    melhor.filter(|m| m.pontos >= 45)
}

fn underscores(
    pagina: usize,
    linhas: &[LinhaTexto],
    largura_pagina: f64,
    colunas: Option<&Colunas>,
    formato_padrao: Formatacao,
    campos: &mut Vec<Campo>,
) {
    let paragrafo = deteccao::partes_de_paragrafo(linhas);
    for linha in linhas {
        let caracteres: Vec<char> = linha.texto.chars().collect();
        if caracteres.is_empty() {
            continue;
        }
        let largura_char = linha.area.largura / caracteres.len() as f64;
        // "Data: __/__/____": grupos curtos da mesma linha usam
        // o rótulo base, antes do primeiro grupo.
        let mut rotulo_base: Option<String> = None;
        let mut i = 0;
        while i < caracteres.len() {
            if caracteres[i] != '_' {
                i += 1;
                continue;
            }
            let inicio = i;
            while i < caracteres.len() && caracteres[i] == '_' {
                i += 1;
            }
            let prefixo_bruto: String = caracteres[..inicio].iter().collect();
            let minimo = if prefixo_bruto.trim_end().ends_with(':') || rotulo_base.is_some() {
                2
            } else {
                3
            };
            if i - inicio < minimo {
                continue;
            }
            // Largura medida de verdade (underscore é mais
            // largo que a média da linha): campo cobre o vão
            // inteiro, calibrado pela largura real da linha.
            let formato_medida = Formatacao {
                tamanho: linha.tamanho,
                ..Formatacao::default()
            };
            let medida_total = crate::reflow::largura_texto(linha.texto.trim(), &formato_medida);
            let escala = if medida_total > 0.0 {
                (linha.area.largura / medida_total).clamp(0.5, 2.0)
            } else {
                1.0
            };
            let antes: String = caracteres[..inicio].iter().collect();
            let ate_fim: String = caracteres[..i].iter().collect();
            let x0 = linha.area.x
                + crate::reflow::largura_texto(antes.trim_start(), &formato_medida) * escala;
            let x1 = linha.area.x
                + crate::reflow::largura_texto(ate_fim.trim_start(), &formato_medida) * escala;
            let area = Retangulo::new(
                x0,
                linha.area.y - 2.0,
                (x1 - x0).max((i - inicio) as f64 * largura_char),
                linha.tamanho + 2.0,
            );
            if area.largura < if minimo == 2 { 12.0 } else { 24.0 } {
                continue;
            }
            // Rótulo na própria linha ("Nome: ____") é o sinal
            // forte. Sem ele, só com rótulo vizinho (acima/abaixo)
            // — separador de underscores sozinho não vira campo.
            let prefixo: String = caracteres[..inicio].iter().collect();
            let prefixo = prefixo.trim();
            let rotulo_inline = deteccao::rotulo_valido(prefixo)
                .filter(|_| prefixo.chars().count() <= 48)
                .map(|(rotulo, _)| rotulo);
            let tem_sufixo = caracteres[i..].iter().any(|c| c.is_alphabetic());
            let rotulo = match rotulo_inline {
                _ if rotulo_base.is_some() => rotulo_base.clone(),
                Some(rotulo) => {
                    rotulo_base = Some(rotulo.clone());
                    Some(rotulo)
                }
                None if prefixo.chars().any(|c| c.is_alphabetic()) && area.largura >= 40.0 => {
                    // Frase com lacuna ("Declaro que ____"): o
                    // campo existe, o rótulo é que não dá pra ler.
                    Some("Campo".to_string())
                }
                None if tem_sufixo && area.largura >= 40.0 => Some("Campo".to_string()),
                None => {
                    if area.largura > largura_pagina * 0.75 {
                        None
                    } else {
                        rotulo_vizinho(linhas, &paragrafo, &area, area.y, true, colunas)
                            .map(|r| r.texto)
                    }
                }
            };
            if let Some(rotulo) = rotulo {
                campos.push(Campo {
                    pagina,
                    rotulo,
                    area,
                    texto: String::new(),
                    texto_original: String::new(),
                    formato: formato_padrao,
                });
            }
        }
    }
}

/// Traço do grupo: espessura (`w`), tracejado (`d`) e se a
/// pintura é só preenchimento (quadradinho cheio é marcador,
/// não caixinha).
fn traco(grupo: &conteudo::Grupo) -> (f64, bool, bool) {
    let mut espessura = 1.0;
    let mut tracejado = false;
    let mut preenche = false;
    let mut contorna = false;
    for op in &grupo.ops {
        match op.operator.as_str() {
            "w" => {
                if let Some(v) = op.operands.first() {
                    espessura = conteudo::numero(v);
                }
            }
            "d" => {
                tracejado = matches!(
                    op.operands.first(),
                    Some(Object::Array(itens)) if !itens.is_empty()
                );
            }
            "f" | "F" | "f*" | "sh" => preenche = true,
            "S" | "s" => contorna = true,
            "B" | "B*" | "b" | "b*" => {
                preenche = true;
                contorna = true;
            }
            _ => {}
        }
    }
    (espessura, tracejado, preenche && !contorna)
}

fn texto_dentro(linhas: &[LinhaTexto], area: &Retangulo) -> bool {
    linhas.iter().any(|l| {
        !l.texto.trim().is_empty()
            && area.contem(
                l.area.x + l.area.largura / 2.0,
                l.area.y + l.area.altura / 2.0,
            )
    })
}

/// Retângulos fechados candidatos a célula: os de cada grupo e
/// os da grade (tabela desenhada num caminho só, com horizontais
/// e verticais se cruzando). Retângulo que contém outro sai —
/// vale a célula de dentro, não a moldura da tabela.
fn retangulos_fechados(grupos: &[conteudo::Grupo]) -> Vec<Retangulo> {
    let mut retangulos: Vec<Retangulo> = grupos
        .iter()
        .filter(|g| g.tipo == Tipo::Caminho && g.segmentos.len() >= 4)
        .filter_map(|g| g.area)
        .filter(|a| a.largura >= 30.0 && a.altura >= 12.0)
        .collect();

    let segmentos: Vec<conteudo::Segmento> = grupos
        .iter()
        .filter(|g| g.tipo == Tipo::Caminho)
        .flat_map(|g| g.segmentos.iter().copied())
        .collect();
    let horizontais: Vec<_> = segmentos
        .iter()
        .filter(|s| (s.y2 - s.y1).abs() <= 2.0 && (s.x2 - s.x1).abs() >= 30.0)
        .collect();
    let verticais: Vec<_> = segmentos
        .iter()
        .filter(|s| (s.x2 - s.x1).abs() <= 2.0 && (s.y2 - s.y1).abs() >= 12.0)
        .collect();
    let mut xs: Vec<f64> = verticais.iter().map(|s| s.x1).collect();
    let mut ys: Vec<f64> = horizontais.iter().map(|s| s.y1).collect();
    let dedup = |valores: &mut Vec<f64>| {
        valores.sort_by(|a, b| a.total_cmp(b));
        valores.dedup_by(|a, b| (*a - *b).abs() <= 3.0);
    };
    dedup(&mut xs);
    dedup(&mut ys);
    // Desenho denso demais não é grade de tabela; não gastar tempo.
    // Coberturas pré-agrupadas por coordenada pra não varrer
    // todos os segmentos a cada retângulo candidato.
    if xs.len() <= 40 && ys.len() <= 40 {
        let cobertura_h: Vec<Vec<(f64, f64)>> = ys
            .iter()
            .map(|y| {
                horizontais
                    .iter()
                    .filter(|s| (s.y1 - y).abs() <= 3.0)
                    .map(|s| (s.x1.min(s.x2), s.x1.max(s.x2)))
                    .collect()
            })
            .collect();
        let cobertura_v: Vec<Vec<(f64, f64)>> = xs
            .iter()
            .map(|x| {
                verticais
                    .iter()
                    .filter(|s| (s.x1 - x).abs() <= 3.0)
                    .map(|s| (s.y1.min(s.y2), s.y1.max(s.y2)))
                    .collect()
            })
            .collect();
        let cobre = |cobertura: &[(f64, f64)], inicio: f64, fim: f64| {
            cobertura
                .iter()
                .any(|(a, b)| *a <= inicio + 3.0 && *b >= fim - 3.0)
        };
        for i in 0..xs.len() {
            for i2 in i + 1..xs.len() {
                let (x1, x2) = (xs[i], xs[i2]);
                if x2 - x1 < 30.0 {
                    continue;
                }
                for j in 0..ys.len() {
                    if !cobre(&cobertura_h[j], x1, x2) {
                        continue;
                    }
                    for j2 in j + 1..ys.len() {
                        let (y1, y2) = (ys[j], ys[j2]);
                        if y2 - y1 < 12.0 {
                            continue;
                        }
                        if cobre(&cobertura_h[j2], x1, x2)
                            && cobre(&cobertura_v[i], y1, y2)
                            && cobre(&cobertura_v[i2], y1, y2)
                        {
                            retangulos.push(Retangulo::new(x1, y1, x2 - x1, y2 - y1));
                        }
                    }
                }
            }
        }
    }
    // Deduplica iguais e tira moldura que contém outra célula.
    retangulos.sort_by(|a, b| {
        (a.largura * a.altura)
            .total_cmp(&(b.largura * b.altura))
            .then(a.y.total_cmp(&b.y))
            .then(a.x.total_cmp(&b.x))
    });
    let mut resultado: Vec<Retangulo> = Vec::new();
    for retangulo in retangulos {
        let duplicado = resultado.iter().any(|r: &Retangulo| {
            (r.x - retangulo.x).abs() <= 3.0
                && (r.y - retangulo.y).abs() <= 3.0
                && (r.largura - retangulo.largura).abs() <= 3.0
                && (r.altura - retangulo.altura).abs() <= 3.0
        });
        if !duplicado {
            resultado.push(retangulo);
        }
    }
    resultado
        .iter()
        .copied()
        .filter(|a| {
            !resultado.iter().any(|b| {
                b.x >= a.x - 2.0
                    && b.y >= a.y - 2.0
                    && b.direita() <= a.direita() + 2.0
                    && b.baixo() <= a.baixo() + 2.0
                    && b.largura * b.altura < a.largura * a.altura * 0.8
            })
        })
        .collect()
}

/// Rótulo de caixinha pode ser frase curta ("Aceito os termos e
/// condições do serviço"), mais longa que rótulo de campo.
fn rotulo_caixinha(texto: &str) -> Option<String> {
    let texto = texto.trim().trim_end_matches(':').trim();
    if texto.is_empty()
        || texto.chars().count() > 80
        || texto.split_whitespace().count() > 12
        || !texto.chars().any(|c| c.is_alphabetic())
        || texto.contains("___")
    {
        return None;
    }
    Some(texto.to_string())
}

/// Rótulo de campo de observações nos idiomas principais:
/// acima de linha de largura total, é sinal forte mesmo sem ":".
fn rotulo_observacoes(texto: &str) -> bool {
    let t = texto.trim().to_lowercase();
    [
        "observações",
        "observacao",
        "observação",
        "observations",
        "observation",
        "notes",
        "note",
        "observaciones",
        "remarques",
        "anmerkungen",
        "bemerkungen",
        "osservazioni",
        "opmerkingen",
        "примечания",
        "备注",
        "備考",
        "ملاحظات",
        "הערות",
        "comentários",
        "comentarios",
        "comments",
        "commentaires",
        "kommentare",
        "commenti",
        "opmerkingen",
        "комментарии",
        "意见",
        "コメント",
    ]
    .contains(&t.as_str())
}

#[allow(clippy::too_many_arguments)]
fn vetorial(
    pagina: usize,
    grupos: &[conteudo::Grupo],
    linhas: &[LinhaTexto],
    largura_pagina: f64,
    colunas: Option<&Colunas>,
    formato_padrao: Formatacao,
    campos: &mut Vec<Campo>,
    caixinhas: &mut Vec<Caixinha>,
) {
    let paragrafo = deteccao::partes_de_paragrafo(linhas);
    let segmentos: Vec<conteudo::Segmento> = grupos
        .iter()
        .filter(|g| g.tipo == Tipo::Caminho)
        .flat_map(|g| g.segmentos.iter().copied())
        .collect();
    let verticais: Vec<_> = segmentos
        .iter()
        .filter(|s| (s.x2 - s.x1).abs() <= 2.0 && (s.y2 - s.y1).abs() >= 10.0)
        .collect();
    // Segmento que é borda de célula (vertical nas duas pontas)
    // não é linha de preenchimento — era assim que tabela
    // preenchida ganhava campo falso na borda de baixo.
    let eh_borda = |x1: f64, x2: f64, y: f64| {
        let tem_vertical = |x: f64| {
            verticais.iter().any(|s| {
                (s.x1 - x).abs() <= 3.0
                    && s.y1.min(s.y2) <= y + 3.0
                    && s.y1.max(s.y2) >= y - 3.0
                    && (s.y2 - s.y1).abs() >= 12.0
            })
        };
        tem_vertical(x1) && tem_vertical(x2)
    };

    for grupo in grupos.iter().filter(|g| g.tipo == Tipo::Caminho) {
        let Some(area_grupo) = grupo.area else {
            continue;
        };
        let (espessura, tracejado, so_preenche) = traco(grupo);

        // Linha de preenchimento: segmento horizontal longo e fino.
        for segmento in &grupo.segmentos {
            let largura = (segmento.x2 - segmento.x1).abs();
            let altura_seg = (segmento.y2 - segmento.y1).abs();
            if largura < 50.0 || altura_seg > 2.0 {
                continue;
            }
            let x = segmento.x1.min(segmento.x2);
            let y = segmento.y1;
            if eh_borda(x, x + largura, y) {
                continue;
            }
            // Retângulo fininho preenchido: a espessura é a altura.
            let espessura_efetiva = if grupo.segmentos.len() >= 4 && area_grupo.altura <= 6.0 {
                espessura.max(area_grupo.altura)
            } else {
                espessura
            };
            if espessura_efetiva > 3.5 {
                continue;
            }
            let area_campo = Retangulo::new(x, y - 18.0, largura, 18.0);
            let Some(rotulo) = rotulo_vizinho(linhas, &paragrafo, &area_campo, y, true, colunas)
            else {
                continue;
            };
            // Rótulo forte: ":" à esquerda na mesma altura, ou
            // "Observações:" (e afins) acima com espaço de
            // escrita entre rótulo e linha. É o que separa campo
            // de observações de separador de seção.
            let observacoes_acima = rotulo.acima
                && rotulo.gap >= 14.0
                && (rotulo.dois_pontos || rotulo_observacoes(&rotulo.texto));
            let rotulo_forte = rotulo.esquerda_com_dois_pontos || observacoes_acima;
            // Separador de seção / linha de largura da página:
            // só escapa com rótulo forte.
            let largura_total = largura > largura_pagina * 0.78 && x < largura_pagina * 0.18;
            if largura_total && !rotulo_forte {
                continue;
            }
            // Tracejado é separador ou linha-guia, salvo campo
            // declarado com rótulo forte. Grossa idem: traço de
            // formulário pode vir grosso, separador também — quem
            // decide é o rótulo.
            if tracejado && !rotulo_forte {
                continue;
            }
            if espessura_efetiva > 2.2 && !rotulo.esquerda_com_dois_pontos {
                continue;
            }
            // Eixo de gráfico: vertical cruzando a ponta da linha
            // pra cima E pra baixo (borda de célula só vai pra um
            // lado). Sem rótulo com ":" à esquerda, não é campo.
            let eixo = [x, x + largura].iter().any(|ponta| {
                verticais.iter().any(|v| {
                    (v.x1 - ponta).abs() <= 3.0
                        && v.y1.min(v.y2) <= y - 20.0
                        && v.y1.max(v.y2) >= y + 20.0
                })
            });
            if eixo && !rotulo.esquerda_com_dois_pontos {
                continue;
            }
            // Sublinhado de título: linha colada sob um texto,
            // do tamanho dele. Campo com rótulo acima é bem mais
            // largo que o rótulo ou fica mais longe dele.
            // Inclui a linha do próprio rótulo: título sublinhado
            // tem o título como "rótulo acima" da linha.
            let sublinhado = linhas.iter().any(|l| {
                (2.0..=10.0).contains(&(y - l.area.baixo()))
                    && (l.area.x - x).abs() <= 8.0
                    && largura <= l.area.largura + 28.0
            });
            if sublinhado && !rotulo.esquerda_com_dois_pontos {
                continue;
            }
            // Regra colada sob título sem ":" é separador de
            // seção, mesmo curta: campo com rótulo acima precisa
            // de espaço de escrita entre rótulo e linha.
            // "Observações" colado idem: sem espaço, não escreve.
            if rotulo.acima && rotulo.gap <= 14.0 && !rotulo.dois_pontos {
                continue;
            }
            // Linha dupla decorativa (outra paralela colada, mesmo
            // trecho) sem ":" não é campo.
            let dupla = segmentos.iter().any(|s| {
                (s.y2 - s.y1).abs() <= 2.0
                    && (s.y1 - y).abs() > 1.0
                    && (s.y1 - y).abs() <= 6.0
                    && s.x1.min(s.x2) <= x + largura * 0.2
                    && s.x1.max(s.x2) >= x + largura * 0.8
            });
            if dupla && !rotulo.esquerda_com_dois_pontos {
                continue;
            }
            // Já tem texto escrito sobre a linha: preenchida.
            let preenchida = linhas.iter().enumerate().any(|(i, l)| {
                i != rotulo.linha
                    && !l.texto.trim().is_empty()
                    && area_campo.contem(
                        l.area.x + l.area.largura / 2.0,
                        l.area.y + l.area.altura / 2.0,
                    )
            });
            if preenchida {
                continue;
            }
            // Pontos: rótulo + geometria típica de campo.
            let mut pontos = rotulo.pontos;
            if (80.0..=largura_pagina * 0.72).contains(&largura) {
                pontos += 10;
            }
            if rotulo_forte {
                pontos += 10;
            }
            if espessura_efetiva <= 1.2 {
                pontos += 5;
            }
            if pontos < 55 {
                continue;
            }
            campos.push(Campo {
                pagina,
                rotulo: rotulo.texto,
                area: area_campo,
                texto: String::new(),
                texto_original: String::new(),
                formato: formato_padrao,
            });
        }

        // Caixinha desenhada: quadradinho fechado, contornado,
        // com rótulo curto colado (à direita ou à esquerda).
        // Quadrado cheio é marcador; sem rótulo, não inventa.
        if (7.0..=20.0).contains(&area_grupo.largura)
            && (7.0..=20.0).contains(&area_grupo.altura)
            && (area_grupo.largura - area_grupo.altura).abs() < 5.0
            && grupo.segmentos.len() >= 4
            && !so_preenche
        {
            let rotulo = linhas
                .iter()
                .filter(|l| {
                    let centro = l.area.y + l.area.altura / 2.0;
                    let meu_centro = area_grupo.y + area_grupo.altura / 2.0;
                    (centro - meu_centro).abs() <= 10.0
                        && mesma_coluna(colunas, &l.area, &area_grupo)
                        && rotulo_caixinha(&l.texto).is_some()
                        && ((l.area.x >= area_grupo.direita() - 2.0
                            && l.area.x - area_grupo.direita() <= 28.0)
                            || (l.area.direita() <= area_grupo.x + 2.0
                                && area_grupo.x - l.area.direita() <= 28.0))
                })
                .min_by(|a, b| {
                    let dist = |l: &LinhaTexto| {
                        if l.area.x >= area_grupo.direita() - 2.0 {
                            l.area.x - area_grupo.direita()
                        } else {
                            area_grupo.x - l.area.direita() + 100.0
                        }
                    };
                    dist(a).total_cmp(&dist(b))
                })
                .and_then(|l| rotulo_caixinha(&l.texto));
            if let Some(rotulo) = rotulo {
                caixinhas.push(Caixinha {
                    pagina,
                    rotulo,
                    area: area_grupo,
                    marcada: false,
                });
            }
        }
    }

    // Célula de tabela: retângulo fechado vazio com rótulo
    // vizinho confiante. Célula preenchida nunca é campo; célula
    // vazia só com cabeçalho acima e irmãs preenchidas na coluna
    // é tabela de dados com buraco, não formulário.
    let celulas = retangulos_fechados(grupos);
    for celula in &celulas {
        if celula.largura < 36.0
            || celula.largura > largura_pagina * 0.78
            || !(14.0..=64.0).contains(&celula.altura)
        {
            continue;
        }
        if texto_dentro(linhas, celula) {
            continue;
        }
        if campos.iter().any(|c| sobrepoe(&c.area, celula)) {
            continue;
        }
        let Some(rotulo) = rotulo_vizinho(linhas, &paragrafo, celula, celula.y, false, colunas)
        else {
            continue;
        };
        // Célula estreita ou alta pede rótulo mais forte.
        if celula.largura < 70.0 && rotulo.pontos < 60 {
            continue;
        }
        if celula.altura > 44.0 && (celula.largura < 140.0 || rotulo.pontos < 55) {
            continue;
        }
        if rotulo.acima {
            // Irmã preenchida na mesma coluna contígua (mesma
            // tabela): expande a faixa vertical pelas células
            // encostadas e procura texto dentro dela.
            let (mut topo, mut baixo) = (celula.y, celula.baixo());
            loop {
                let mut expandiu = false;
                for outra in &celulas {
                    if (outra.x - celula.x).abs() <= 6.0
                        && (outra.largura - celula.largura).abs() <= 12.0
                        && outra.y <= baixo + 4.0
                        && outra.baixo() >= topo - 4.0
                        && (outra.y < topo || outra.baixo() > baixo)
                    {
                        topo = topo.min(outra.y);
                        baixo = baixo.max(outra.baixo());
                        expandiu = true;
                    }
                }
                if !expandiu {
                    break;
                }
            }
            let irma_preenchida = celulas.iter().any(|outra| {
                (outra.x - celula.x).abs() <= 6.0
                    && (outra.largura - celula.largura).abs() <= 12.0
                    && outra.y >= topo - 2.0
                    && outra.baixo() <= baixo + 2.0
                    && (outra.y - celula.y).abs() > 4.0
                    && texto_dentro(linhas, outra)
            });
            if irma_preenchida {
                continue;
            }
        }
        campos.push(Campo {
            pagina,
            rotulo: rotulo.texto,
            area: Retangulo::new(
                celula.x + 1.0,
                celula.y + 1.0,
                celula.largura - 2.0,
                celula.altura - 2.0,
            ),
            texto: String::new(),
            texto_original: String::new(),
            formato: formato_padrao,
        });
    }
}

/// Faz cada bloco herdar família/negrito/itálico da fonte original
/// do trecho correspondente, pra redesenhar fiel quando o usuário
/// não mexer na formatação.
pub fn herdar_fontes(caminho: &Path, pagina: usize, blocos: &mut [crate::modelo::Bloco]) {
    herdar_fontes_com_senha(caminho, None, pagina, blocos)
}

/// Igual a `herdar_fontes`, com a senha do PDF cifrado.
pub fn herdar_fontes_com_senha(
    caminho: &Path,
    senha: Option<&str>,
    pagina: usize,
    blocos: &mut [crate::modelo::Bloco],
) {
    let Some((doc, _)) = carregar(caminho, senha) else {
        return;
    };
    let paginas = doc.get_pages();
    let Some(&pagina_id) = paginas.get(&(pagina as u32 + 1)) else {
        return;
    };
    herdar_no_doc(&doc, pagina_id, pagina, blocos);
}

fn herdar_no_doc(
    doc: &Document,
    pagina_id: ObjectId,
    pagina: usize,
    blocos: &mut [crate::modelo::Bloco],
) {
    let recursos = conteudo::recursos_pagina(doc, pagina_id);
    let caixa = conteudo::caixa_pagina(doc, pagina_id);
    let mut grupos = conteudo::grupos_da_pagina(doc, pagina_id);
    for grupo in &mut grupos {
        grupo.area = grupo.area.map(|a| caixa.para_tela(a));
    }
    for bloco in blocos.iter_mut().filter(|b| b.pagina == pagina) {
        let grupo = grupos.iter().find(|g| {
            g.tipo == Tipo::Texto
                && g.area
                    .map(|a| {
                        let centro_y = a.y + a.altura / 2.0;
                        centro_y >= bloco.area.y - 2.0 && centro_y <= bloco.area.baixo() + 2.0
                    })
                    .unwrap_or(false)
        });
        // Herdar fiel: tamanho exato em pt e cor exata do
        // trecho (não o aproximado da caixa da linha nem preto
        // padrão) + família/peso/estilo da fonte original.
        // Clicar pra editar não muda a letra; só a barra muda.
        if let Some(grupo) = grupo {
            if grupo.tamanho_fonte > 0.0 {
                bloco.formato.tamanho = grupo.tamanho_fonte;
            }
            if let Some(cor) = grupo.cor {
                bloco.formato.cor = cor;
            }
            if let Some(nome) = grupo.recurso.as_deref() {
                if let Some(original) = crate::fonte::analisar_original(doc, &recursos, nome) {
                    bloco.formato.familia = original.familia;
                    bloco.formato.negrito = original.negrito;
                    bloco.formato.italico = original.italico;
                    if !original.base_font.is_empty() {
                        bloco.fonte_original =
                            Some(crate::fonte_tela::nome_limpo(&original.base_font));
                        bloco.fonte_recurso = Some(nome.to_string());
                    }
                }
            }
            bloco.formato_original = bloco.formato;
        }
        // Trechos com estilo próprio (negrito/itálico no meio):
        // abrir pra editar não achata. Cada grupo de texto do
        // bloco com estilo diferente do base vira um trecho,
        // localizado pelo texto mostrado (WinAnsi) no bloco.
        let mut trechos = Vec::new();
        for grupo in grupos.iter().filter(|g| {
            g.tipo == Tipo::Texto
                && g.area
                    .map(|a| {
                        let centro_y = a.y + a.altura / 2.0;
                        centro_y >= bloco.area.y - 2.0
                            && centro_y <= bloco.area.baixo() + 2.0
                            && a.x >= bloco.area.x - 4.0
                            && a.direita() <= bloco.area.direita() + 8.0
                    })
                    .unwrap_or(false)
        }) {
            let Some(nome) = grupo.recurso.as_deref() else {
                continue;
            };
            let Some(original) = crate::fonte::analisar_original(doc, &recursos, nome) else {
                continue;
            };
            if original.negrito == bloco.formato.negrito
                && original.italico == bloco.formato.italico
            {
                continue;
            }
            let mostrado = texto_mostrado(grupo);
            let mostrado = mostrado.trim();
            if mostrado.is_empty() {
                continue;
            }
            if let Some(pos) = bloco.texto.find(mostrado) {
                let inicio = bloco.texto[..pos].chars().count();
                trechos.push(crate::modelo::TrechoEstilo {
                    inicio,
                    fim: inicio + mostrado.chars().count(),
                    negrito: original.negrito,
                    italico: original.italico,
                });
            }
        }
        trechos.sort_by_key(|t| t.inicio);
        trechos.dedup();
        bloco.trechos = trechos.clone();
        bloco.trechos_originais = trechos;
    }
}

/// Texto mostrado por um grupo (Tj/TJ), decodificado WinAnsi —
/// o bastante pra localizar o trecho no texto do bloco.
fn texto_mostrado(grupo: &conteudo::Grupo) -> String {
    let mut texto = String::new();
    for op in &grupo.ops {
        match op.operator.as_str() {
            "Tj" | "'" | "\"" => {
                if let Some(Object::String(bytes, _)) = op.operands.last() {
                    texto.push_str(&decodificar_winansi(bytes));
                }
            }
            "TJ" => {
                if let Some(Object::Array(partes)) = op.operands.first() {
                    for parte in partes {
                        if let Object::String(bytes, _) = parte {
                            texto.push_str(&decodificar_winansi(bytes));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    texto
}

fn decodificar_winansi(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| match b {
            0x80 => '\u{20ac}',
            0x82 => '\u{201a}',
            0x83 => '\u{0192}',
            0x84 => '\u{201e}',
            0x85 => '\u{2026}',
            0x86 => '\u{2020}',
            0x87 => '\u{2021}',
            0x88 => '\u{02c6}',
            0x89 => '\u{2030}',
            0x8a => '\u{0160}',
            0x8b => '\u{2039}',
            0x8c => '\u{0152}',
            0x8e => '\u{017d}',
            0x91 => '\u{2018}',
            0x92 => '\u{2019}',
            0x93 => '\u{201c}',
            0x94 => '\u{201d}',
            0x95 => '\u{2022}',
            0x96 => '\u{2013}',
            0x97 => '\u{2014}',
            0x98 => '\u{02dc}',
            0x99 => '\u{2122}',
            0x9a => '\u{0161}',
            0x9b => '\u{203a}',
            0x9c => '\u{0153}',
            0x9e => '\u{017e}',
            0x9f => '\u{0178}',
            outro => *outro as char,
        })
        .collect()
}

/// Imagens originais da página, pelo objeto (pra mover sem raster).
pub fn imagens(caminho: &Path, pagina: usize) -> Vec<crate::modelo::ImagemOriginal> {
    imagens_com_senha(caminho, None, pagina)
}

/// Igual a `imagens`, com a senha do PDF cifrado.
pub fn imagens_com_senha(
    caminho: &Path,
    senha: Option<&str>,
    pagina: usize,
) -> Vec<crate::modelo::ImagemOriginal> {
    let Some((doc, _)) = carregar(caminho, senha) else {
        return Vec::new();
    };
    let paginas = doc.get_pages();
    let Some(&pagina_id) = paginas.get(&(pagina as u32 + 1)) else {
        return Vec::new();
    };
    conteudo::imagens_da_pagina(&doc, pagina_id, pagina)
}
