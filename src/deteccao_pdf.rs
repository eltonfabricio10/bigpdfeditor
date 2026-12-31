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
use crate::memoria_padroes::MemoriaPadroes;
use crate::modelo::{Bloco, Caixinha, Campo, Formatacao, LinhaTexto, Retangulo};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::path::Path;

mod valor_fluxo;
mod vetorial;
use vetorial::*;
mod heranca;
mod marcador;
pub use heranca::*;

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
    /// Ocorrência do grupo no fluxo (cópia omite o original
    /// quando a linha vira elemento mexido).
    pub ocorrencia: usize,
    /// Segmentos (x1, y1, x2, y2) como desenhados.
    pub segmentos: Vec<(f64, f64, f64, f64)>,
    pub cor_borda: crate::modelo::Cor,
    pub espessura: f64,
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
/// detecção fica só com o texto extraído pelo motor. Permissão de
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

fn chave_rotulo(texto: &str) -> String {
    texto
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Fonte do valor vazio: primeiro o bloco que contém o rótulo
/// do próprio campo; sem esse vínculo, só considera texto na
/// mesma faixa vertical e prefere o mais próximo na horizontal.
/// Distância vertical sozinha puxava negrito de títulos/colunas.
fn bloco_fonte_campo<'a>(campo: &Campo, blocos: &'a [Bloco], pagina: usize) -> Option<&'a Bloco> {
    let rotulo = chave_rotulo(&campo.rotulo);
    let candidatos: Vec<&Bloco> = blocos
        .iter()
        .filter(|bloco| bloco.pagina == pagina && bloco.fonte_original.is_some())
        .collect();
    if rotulo.chars().count() >= 2
        && let Some(bloco) = candidatos
            .iter()
            .copied()
            .filter(|bloco| chave_rotulo(&bloco.texto).contains(&rotulo))
            .min_by(|a, b| {
                distancia_campo(&campo.area, &a.area)
                    .total_cmp(&distancia_campo(&campo.area, &b.area))
            })
    {
        return Some(bloco);
    }

    candidatos
        .into_iter()
        .filter(|bloco| {
            let vertical =
                (bloco.area.y + bloco.area.altura / 2.0 - campo.area.y - campo.area.altura / 2.0)
                    .abs();
            vertical <= campo.area.altura.max(bloco.area.altura).max(12.0) * 1.5
        })
        .min_by(|a, b| {
            distancia_campo(&campo.area, &a.area).total_cmp(&distancia_campo(&campo.area, &b.area))
        })
}

fn distancia_campo(campo: &Retangulo, bloco: &Retangulo) -> f64 {
    let distancia_horizontal = if bloco.direita() < campo.x {
        campo.x - bloco.direita()
    } else if campo.direita() < bloco.x {
        bloco.x - campo.direita()
    } else {
        0.0
    };
    let distancia_vertical = (bloco.y + bloco.altura / 2.0 - campo.y - campo.altura / 2.0).abs();
    distancia_horizontal + distancia_vertical * 2.0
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
        &mut Vec::new(),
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
    blocos: &mut Vec<crate::modelo::Bloco>,
) -> Detectados {
    detectar_completo_com_padroes(
        caminho,
        senha,
        pagina,
        linhas,
        largura_pagina,
        formato_padrao,
        blocos,
        &MemoriaPadroes::default(),
    )
}

/// Igual, reaproveitando padrões aprendidos de outros arquivos.
// &mut Vec porque o marcador pode picar/juntar blocos.
#[allow(clippy::too_many_arguments, clippy::ptr_arg)]
pub fn detectar_completo_com_padroes(
    caminho: &Path,
    senha: Option<&str>,
    pagina: usize,
    linhas: &[LinhaTexto],
    largura_pagina: f64,
    formato_padrao: Formatacao,
    blocos: &mut Vec<crate::modelo::Bloco>,
    padroes: &MemoriaPadroes,
) -> Detectados {
    let (mut campos, mut caixinhas) = crate::deteccao::campos_e_caixinhas_com_padroes(
        pagina,
        linhas,
        largura_pagina,
        formato_padrao.clone(),
        padroes,
    );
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
        formato_padrao.clone(),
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
        formato_padrao.clone(),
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
        formato_padrao.clone(),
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
    // Fonte herdada/padrão grande demais pro campo baixo
    // corta a letra ao digitar: baixa sozinha até caber.
    for campo in &mut campos {
        campo.ajustar_tamanho_ao_campo();
    }
    deteccao::ordenar_por_coluna(&mut campos, colunas.as_ref(), |c| c.area);
    deteccao::ordenar_por_coluna(&mut caixinhas, colunas.as_ref(), |c| c.area);
    valor_fluxo::reconhecer(&mut campos, &mut caixinhas, linhas, &grupos, largura_pagina);
    // Preenchimento herda fonte e peso do documento, não
    // Helvetica sempre nem o negrito guardado como padrão:
    // campo vazio nasce no peso do rótulo/bloco vizinho
    // (normal na linha comum, negrito só se o documento
    // daquele campo for negrito); negrito de escolha manual
    // é no painel, depois. Valor já desenhado na página
    // (cópia reaberta) preserva o peso com que foi gravado:
    // é o bloco do próprio valor que manda, pra valor antigo
    // não mudar sozinho sem ele mexer.
    for campo in &mut campos {
        let centro = campo.area.y + campo.area.altura / 2.0;
        let do_valor = if campo.valor_no_fluxo && !campo.texto.is_empty() {
            blocos
                .iter()
                .filter(|b| {
                    b.pagina == pagina
                        && b.fonte_original.is_some()
                        && (b.area.y + b.area.altura / 2.0 - centro).abs()
                            <= campo.area.altura.max(12.0)
                        && b.texto.contains(campo.texto.trim())
                })
                .min_by(|a, b| {
                    let da = (a.area.y + a.area.altura / 2.0 - centro).abs();
                    let db = (b.area.y + b.area.altura / 2.0 - centro).abs();
                    da.total_cmp(&db)
                })
        } else {
            None
        };
        let vizinho = do_valor.or_else(|| bloco_fonte_campo(campo, blocos, pagina));
        match vizinho {
            Some(bloco) => {
                if campo.formato.nome_fonte.is_none() {
                    campo.formato.nome_fonte = bloco.fonte_original.clone();
                    campo.formato.familia = bloco.formato.familia;
                }
                campo.formato.negrito = bloco.formato.negrito;
                campo.formato.italico = bloco.formato.italico;
                // Tamanho também é do documento: campo vazio
                // nascia no padrão (10) num documento de 12 e
                // o valor ficava miúdo ao lado do rótulo.
                if campo.texto.is_empty() && bloco.formato.tamanho > 0.0 {
                    campo.herdar_tamanho_documento(bloco.formato.tamanho);
                }
            }
            None => {
                // Sem documento pra herdar: nasce normal.
                campo.formato.negrito = false;
                campo.formato.italico = false;
            }
        }
    }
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
            // Cor/espessura do traço como o fluxo mandou
            // (último RG/G/K/SCN e w do grupo); sem mando,
            // preto fino, o padrão do PDF.
            let mut cor_borda = crate::modelo::Cor {
                r: 0.0,
                g: 0.0,
                b: 0.0,
            };
            let mut espessura = 1.0;
            for op in &g.ops {
                let v: Vec<f64> = op
                    .operands
                    .iter()
                    .filter_map(|o| match o {
                        Object::Integer(n) => Some(*n as f64),
                        Object::Real(n) => Some(*n),
                        _ => None,
                    })
                    .collect();
                match (op.operator.as_str(), v.len()) {
                    ("RG" | "SCN" | "SC", 3) => {
                        cor_borda = crate::modelo::Cor {
                            r: v[0],
                            g: v[1],
                            b: v[2],
                        };
                    }
                    ("G", 1) => {
                        cor_borda = crate::modelo::Cor {
                            r: v[0],
                            g: v[0],
                            b: v[0],
                        }
                    }
                    ("K", 4) => {
                        cor_borda = crate::modelo::Cor {
                            r: (1.0 - v[0]) * (1.0 - v[3]),
                            g: (1.0 - v[1]) * (1.0 - v[3]),
                            b: (1.0 - v[2]) * (1.0 - v[3]),
                        };
                    }
                    ("w", 1) if v[0] > 0.0 => espessura = v[0],
                    _ => {}
                }
            }
            Some(CaminhoOriginal {
                pagina,
                area,
                faixas,
                ocorrencia: g.ordem,
                segmentos: g
                    .segmentos
                    .iter()
                    .map(|s| (s.x1, s.y1, s.x2, s.y2))
                    .collect(),
                cor_borda,
                espessura,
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
        // Widget oculto/invisível/sem exibição (/F bits 1, 2 e
        // 32) não vira campo visível na tela: era campo
        // escondido do documento, não linha pra preencher.
        let flags_anotacao = dict
            .get(b"F")
            .ok()
            .map(|f| conteudo::numero(conteudo::resolver(doc, f)) as i64)
            .unwrap_or(0);
        if flags_anotacao & (1 | 2 | 32) != 0 {
            continue;
        }
        // /FT, /T, /V e /Ff podem vir do pai.
        let (tipo_campo, nome, valor, flags) = campo_e_nome(doc, &dict);
        // Somente-leitura não vira campo editável; botão de ação
        // (pushbutton) não é caixinha.
        if flags & 1 != 0 || flags & (1 << 16) != 0 {
            continue;
        }
        // Senha (Tx, /Ff bit 14): o valor não entra no estado
        // (não vaza pra tela/memória de padrões) e digitar
        // por cima desenharia a senha em claro na cópia.
        if tipo_campo.as_deref() == Some("Tx") && flags & (1 << 13) != 0 {
            continue;
        }
        // Radio (Btn, /Ff bit 16): os widgets são opções
        // exclusivas de um campo só; virar caixinhas
        // independentes marcava várias e o valor antigo
        // ficava no formulário. Sem suporte seguro, não
        // detecta — o widget original fica como está.
        if tipo_campo.as_deref() == Some("Btn") && flags & (1 << 15) != 0 {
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
                texto: String::new(),
                largura_vao: 0.0,
                marcada_original: false,
                texto_original: String::new(),
            }),
            Some("Tx") | None => campos.push(Campo {
                pagina,
                pagina_original: pagina,
                rotulo,
                area,
                texto_original: valor.clone().unwrap_or_default(),
                texto: valor.unwrap_or_default(),
                formato: formato_padrao.clone(),
                deslocamento: (0.0, 0.0),
                apagado: false,
                valor_no_fluxo: false,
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
    // /Ff é herdável: vale o primeiro presente na cadeia,
    // mesmo que seja 0 (presente manda; ausente herda).
    let mut flags: Option<i64> = None;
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
        if valor.is_none()
            && let Ok(v) = atual.get(b"V")
        {
            let v = conteudo::resolver(doc, v);
            valor = texto_pdf(v).or_else(|| {
                v.as_name()
                    .map(|n| String::from_utf8_lossy(n).to_string())
                    .ok()
            });
        }
        if flags.is_none()
            && let Ok(f) = atual.get(b"Ff")
        {
            flags = Some(conteudo::numero(conteudo::resolver(doc, f)) as i64);
        }
        if let Ok(t) = atual.get(b"T")
            && let Some(nome) = texto_pdf(conteudo::resolver(doc, t))
        {
            nomes.push(nome);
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
    (tipo, nome, valor, flags.unwrap_or(0))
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

pub use marcador::{aplicar_marcadores, aplicar_marcadores_pagina, marcadores_pagina};

#[cfg(test)]
mod testes_estilo_preencher {
    use super::*;

    #[test]
    fn usa_o_peso_do_rotulo_em_vez_de_bloco_negrito_na_mesma_altura() {
        let mut titulo = Bloco::caixa_texto(0, (0.0, 0.0), Formatacao::default());
        titulo.area = Retangulo::new(460.0, 100.0, 60.0, 14.0);
        titulo.texto = "TÍTULO".into();
        titulo.formato.negrito = true;
        titulo.fonte_original = Some("Fonte-Bold".into());

        let mut rotulo = Bloco::caixa_texto(0, (0.0, 0.0), Formatacao::default());
        rotulo.area = Retangulo::new(70.0, 100.0, 42.0, 14.0);
        rotulo.texto = "Nome:".into();
        rotulo.fonte_original = Some("Fonte".into());

        let campo = Campo {
            pagina: 0,
            pagina_original: 0,
            rotulo: "Nome".into(),
            area: Retangulo::new(120.0, 100.0, 250.0, 14.0),
            texto: String::new(),
            texto_original: String::new(),
            formato: Formatacao::default(),
            deslocamento: (0.0, 0.0),
            apagado: false,
            valor_no_fluxo: false,
        };

        let blocos = [titulo, rotulo];
        let fonte = bloco_fonte_campo(&campo, &blocos, 0).unwrap();
        assert_eq!(fonte.texto, "Nome:");
        assert!(!fonte.formato.negrito);
    }
}
