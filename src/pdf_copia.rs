//! Salvar a cópia achatada, sem tocar o original.
//!
//! Como funciona:
//! - Preencher: desenha por cima (texto nas linhas, X, assinatura/
//!   imagem) num fluxo novo, achatado.
//! - Editar: reconstrói o fluxo de conteúdo da página. O parágrafo
//!   editado sai e é redesenhado requebrado na margem; TODO o
//!   conteúdo abaixo dele — texto, linhas, tabelas, desenhos,
//!   imagens — é deslocado pelo crescimento/encolhimento, e o que
//!   estoura o pé da folha continua em página nova inserida.
//! - Fonte do redesenho: reutiliza a original quando a codificação
//!   cobre o texto; senão embute a equivalente do sistema.
//! - Imagem que já estava no PDF é movida/apagada/substituída pelo
//!   objeto original, sem recorte raster. Imagem inline
//!   (`BI…ID…EI`) é extraída e vira XObject com os mesmos
//!   bytes/filtro na página reconstruída (ver `imagem_inline`).
//! - PDF cifrado: com a senha e a permissão do modo, descriptografa
//!   em memória e a cópia sai recifrada com a mesma senha e as
//!   mesmas permissões; sem senha, só por escolha explícita
//!   (ver `cifrado`). A senha nunca é guardada.

use crate::cifrado::{self, AlgoritmoCifra, ErroCifrado, EscolhaProtecao, ProtecaoAplicada};
use crate::conteudo::{self, Grupo, Tipo};
use crate::copia_desenho::{real, Fontes, LinhaDesenho, Tela};
use crate::fonte::FontePronta;
use crate::idioma::{preencher, Idioma, Textos};
use crate::modelo::{girar_retangulo, Estado, Modo, PaginaDoc, Retangulo};
use crate::reflow;
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::BTreeMap;
use std::path::Path;

const MARGEM_BAIXO: f64 = 36.0;
const MARGEM_TOPO_EXTRA: f64 = 36.0;

/// Página em branco inserida: (índice final, ops, imagens).
type PaginaBranca = (usize, ConteudoBranca);
type ConteudoBranca = (Vec<Operation>, Vec<(String, ObjectId)>);

#[derive(Debug, Default)]
pub struct Relatorio {
    pub paginas_novas: usize,
    pub campos_preenchidos: usize,
    pub blocos_editados: usize,
    /// Como cada fonte redesenhada foi resolvida (pra conferir).
    pub fontes: Vec<String>,
    /// Imagens originais movidas/apagadas/substituídas pelo objeto.
    pub imagens_originais: usize,
    /// Original tinha assinatura digital (a cópia não a mantém).
    pub assinatura_digital: bool,
    /// O que aconteceu com a proteção (cifrado) na cópia.
    pub protecao_aplicada: ProtecaoAplicada,
    /// Algoritmo da proteção do original, se era cifrado.
    pub algoritmo_cifra: Option<AlgoritmoCifra>,
}

/// Opções de salvamento ligadas à proteção do PDF. A senha vive
/// só nesta chamada (memória), nunca em configuração ou arquivo.
#[derive(Clone)]
pub struct OpcoesSalvar<'a> {
    /// Senha do usuário ou do dono, se o PDF for cifrado. `None`
    /// tenta a senha vazia (PDF só com senha de dono/permissões).
    pub senha: Option<&'a str>,
    /// Modo da tela: a permissão conferida é a dele (e a do que o
    /// estado de fato faz — bloco editado exige modificar).
    pub modo: Modo,
    /// Recifrar com a mesma senha (padrão) ou, só explicitamente,
    /// salvar sem senha.
    pub protecao: EscolhaProtecao,
    /// Progresso por página processada (página, total), pra
    /// interface mostrar andamento em arquivo grande. Chamado
    /// da thread que salva.
    pub progresso: Option<std::sync::Arc<dyn Fn(usize, usize) + Send + Sync>>,
}

impl Default for OpcoesSalvar<'_> {
    fn default() -> Self {
        Self {
            senha: None,
            modo: Modo::Preencher,
            protecao: EscolhaProtecao::RecifrarMesmaSenha,
            progresso: None,
        }
    }
}

/// Erro de salvamento: mensagem pronta ou recusa tipada da
/// proteção, pra interface traduzir/mostrar a escolha certa.
#[derive(Debug)]
pub enum ErroSalvar {
    Mensagem(String),
    Cifrado(ErroCifrado),
}

impl std::fmt::Display for ErroSalvar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErroSalvar::Mensagem(mensagem) => write!(f, "{mensagem}"),
            ErroSalvar::Cifrado(erro) => write!(f, "{erro}"),
        }
    }
}

impl std::error::Error for ErroSalvar {}

impl From<String> for ErroSalvar {
    fn from(mensagem: String) -> Self {
        ErroSalvar::Mensagem(mensagem)
    }
}

impl From<ErroCifrado> for ErroSalvar {
    fn from(erro: ErroCifrado) -> Self {
        ErroSalvar::Cifrado(erro)
    }
}

/// Código WinAnsi do caractere, se existir (tabela completa da
/// faixa 0x80–0x9F: €, aspas curvas, •, …, œ, Ÿ etc.).
pub fn winansi_codigo(c: char) -> Option<u8> {
    let n = c as u32;
    match c {
        '€' => Some(0x80),
        '‚' => Some(0x82),
        'ƒ' => Some(0x83),
        '„' => Some(0x84),
        '…' => Some(0x85),
        '†' => Some(0x86),
        '‡' => Some(0x87),
        'ˆ' => Some(0x88),
        '‰' => Some(0x89),
        'Š' => Some(0x8A),
        '‹' => Some(0x8B),
        'Œ' => Some(0x8C),
        'Ž' => Some(0x8E),
        '‘' => Some(0x91),
        '’' => Some(0x92),
        '“' => Some(0x93),
        '”' => Some(0x94),
        '•' => Some(0x95),
        '–' => Some(0x96),
        '—' => Some(0x97),
        '˜' => Some(0x98),
        '™' => Some(0x99),
        'š' => Some(0x9A),
        '›' => Some(0x9B),
        'œ' => Some(0x9C),
        'ž' => Some(0x9E),
        'Ÿ' => Some(0x9F),
        _ if (0x20..0x7F).contains(&n) || (0xA0..0x100).contains(&n) => Some(n as u8),
        '\n' | '\r' | '\t' => Some(b' '),
        _ => None,
    }
}

/// Codifica texto em WinAnsi (o que as fontes padrão do PDF aceitam).
pub fn codificar(texto: &str) -> Vec<u8> {
    texto
        .chars()
        .map(|c| winansi_codigo(c).unwrap_or(b'?'))
        .collect()
}

/// Pra onde vai um item deslocado: (página extra 0=base, y no topo).
fn destino_item(y_deslocado: f64, altura_item: f64, altura_pagina: f64) -> (usize, f64) {
    if !y_deslocado.is_finite() || !altura_item.is_finite() {
        return (0, MARGEM_TOPO_EXTRA);
    }
    let limite = altura_pagina - MARGEM_BAIXO;
    if y_deslocado + altura_item <= limite {
        return (0, y_deslocado);
    }
    let utilizavel = (limite - MARGEM_TOPO_EXTRA).max(50.0);
    let excesso = (y_deslocado - limite).max(0.0);
    // Teto: coordenada absurda não vira bilhões de páginas.
    let mut pagina = (1 + (excesso / utilizavel).floor() as usize).min(201);
    let mut y = MARGEM_TOPO_EXTRA + excesso % utilizavel;
    if y + altura_item > limite && altura_item <= utilizavel {
        pagina += 1;
        y = MARGEM_TOPO_EXTRA;
    }
    (pagina, y)
}

struct PaginaExtra {
    apos_indice: usize,
    ops: Vec<Operation>,
    largura: f64,
    altura: f64,
    caixa: conteudo::CaixaPagina,
    recursos_base: Dictionary,
    nomes_imagens: Vec<(String, ObjectId)>,
}

pub fn salvar_copia(original: &Path, destino: &Path, estado: &Estado) -> Result<Relatorio, String> {
    salvar_copia_idioma(original, destino, estado, Idioma::PtBr)
}

/// Igual a `salvar_copia`, com mensagens de erro no idioma dado.
/// Sem senha/opções: PDF cifrado só salva se a senha vazia abrir
/// e a permissão deixar, recifrado como o original. Quem tem a
/// senha e a escolha do usuário usa `salvar_copia_opcoes`.
pub fn salvar_copia_idioma(
    original: &Path,
    destino: &Path,
    estado: &Estado,
    idioma: Idioma,
) -> Result<Relatorio, String> {
    let modo = if estado.blocos.iter().any(|b| b.foi_editado())
        || estado.imagens.iter().any(|i| i.original.is_some())
        || !estado.paginas.is_empty()
    {
        Modo::Editar
    } else {
        Modo::Preencher
    };
    let textos = idioma.textos();
    salvar_copia_opcoes(
        original,
        destino,
        estado,
        idioma,
        OpcoesSalvar {
            modo,
            ..OpcoesSalvar::default()
        },
    )
    .map_err(|erro| match erro {
        ErroSalvar::Mensagem(mensagem) => mensagem,
        ErroSalvar::Cifrado(ErroCifrado::SemPermissao { .. }) => {
            textos.pdf_nao_permite_alteracao.to_string()
        }
        ErroSalvar::Cifrado(_) => textos.pdf_cifrado.to_string(),
    })
}

/// Salvar a cópia com senha/modo/escolha de proteção explícitos.
/// Recusa por permissão, senha errada ou esquema não suportado
/// vem tipada em [`ErroSalvar::Cifrado`], sem tocar no destino.
pub fn salvar_copia_opcoes(
    original: &Path,
    destino: &Path,
    estado: &Estado,
    idioma: Idioma,
    opcoes: OpcoesSalvar<'_>,
) -> Result<Relatorio, ErroSalvar> {
    let textos = idioma.textos();
    if let (Ok(a), Ok(b)) = (original.canonicalize(), destino.canonicalize()) {
        if a == b {
            return Err(ErroSalvar::Mensagem(textos.copia_nao_original.to_string()));
        }
    }
    if original == destino {
        return Err(ErroSalvar::Mensagem(textos.copia_nao_original.to_string()));
    }
    // Hardlink: caminho diferente, mesmo arquivo — também é o original.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(a), Ok(b)) = (std::fs::metadata(original), std::fs::metadata(destino)) {
            if a.dev() == b.dev() && a.ino() == b.ino() {
                return Err(ErroSalvar::Mensagem(textos.copia_nao_original.to_string()));
            }
        }
    }
    let mut doc = cifrado::carregar_documento(original)
        .map_err(|e| preencher(textos.nao_consegui_abrir_original, &[("erro", &e)]))?;
    // PDF cifrado: autentica e descriptografa em memória, confere
    // a permissão do modo (e do que o estado faz) e guarda a
    // proteção pra recifrar a cópia no fim. Recusa tipada aqui
    // não toca em destino nenhum.
    let mut protecao_original = None;
    if cifrado::eh_cifrado(&doc) {
        let protecao = cifrado::descriptografar(&mut doc, opcoes.senha.unwrap_or(""))?;
        let precisa_modificar = estado.blocos.iter().any(|b| b.foi_editado())
            || estado.imagens.iter().any(|i| i.original.is_some())
            || estado.paginas_alteradas(doc.get_pages().len());
        protecao.conferir_permissao(opcoes.modo, precisa_modificar)?;
        if opcoes.protecao == EscolhaProtecao::SemSenha {
            protecao.conferir_remocao()?;
        }
        protecao_original = Some(protecao);
    }
    let paginas = doc.get_pages();
    let total = paginas.len();
    if total == 0 {
        return Err(ErroSalvar::Mensagem(textos.pagina_ilegivell.to_string()));
    }
    // Páginas na ordem final (girar/apagar/inserir); vazio no
    // estado = ordem original. Item aponta pra página final.
    let finais: Vec<PaginaDoc> = if estado.paginas.is_empty() {
        (0..total)
            .map(|i| {
                let id = paginas[&((i + 1) as u32)];
                let caixa = conteudo::caixa_pagina(&doc, id);
                let (w, h) = if caixa.rotacao == 90 || caixa.rotacao == 270 {
                    (
                        (caixa.crop.3 - caixa.crop.1).abs(),
                        (caixa.crop.2 - caixa.crop.0).abs(),
                    )
                } else {
                    (
                        (caixa.crop.2 - caixa.crop.0).abs(),
                        (caixa.crop.3 - caixa.crop.1).abs(),
                    )
                };
                PaginaDoc::original(i, w, h)
            })
            .collect()
    } else {
        estado.paginas.clone()
    };
    if finais.is_empty()
        || finais
            .iter()
            .any(|p| p.origem.map(|o| o >= total).unwrap_or(false))
    {
        return Err(ErroSalvar::Mensagem(textos.pagina_ilegivell.to_string()));
    }
    let total_final = finais.len();
    // Edição apontando pra página que não existe não some calada.
    let fora = estado.campos.iter().any(|c| c.pagina >= total_final)
        || estado.blocos.iter().any(|b| b.pagina >= total_final)
        || estado.caixinhas.iter().any(|c| c.pagina >= total_final)
        || estado.imagens.iter().any(|i| i.pagina >= total_final);
    if fora {
        return Err(ErroSalvar::Mensagem(textos.pagina_ilegivell.to_string()));
    }
    let area_ok = |a: &Retangulo| {
        a.x.is_finite() && a.y.is_finite() && a.largura.is_finite() && a.altura.is_finite()
    };
    if estado.campos.iter().any(|c| !area_ok(&c.area))
        || estado.blocos.iter().any(|b| !area_ok(&b.area))
        || estado.imagens.iter().any(|i| !area_ok(&i.area))
    {
        return Err(ErroSalvar::Mensagem(textos.pagina_ilegivell.to_string()));
    }
    // O estado vive nas coordenadas da tela (CropBox + Rotate, como
    // o usuário vê); o desenho acontece nas do conteúdo. Converte
    // uma cópia do estado — página rotacionada/recortada desenha
    // no lugar certo, sem tocar no estado da interface.
    let mut estado_convertido = estado.clone();
    for (indice, pagina_doc) in finais.iter().enumerate() {
        let Some(origem) = pagina_doc.origem else {
            continue;
        };
        let pagina_id = paginas[&((origem + 1) as u32)];
        let caixa = conteudo::caixa_pagina(&doc, pagina_id);
        // Desfaz o giro extra da página: item volta pra
        // orientação exibida original, depois pro conteúdo.
        let desfazer = |area: Retangulo| {
            let area = girar_retangulo(
                area,
                pagina_doc.largura,
                pagina_doc.altura,
                -pagina_doc.rotacao,
            );
            caixa.para_conteudo(area)
        };
        for campo in estado_convertido
            .campos
            .iter_mut()
            .filter(|c| c.pagina == indice)
        {
            campo.area = desfazer(campo.area);
        }
        for bloco in estado_convertido
            .blocos
            .iter_mut()
            .filter(|b| b.pagina == indice)
        {
            bloco.area = desfazer(bloco.area);
        }
        for caixinha in estado_convertido
            .caixinhas
            .iter_mut()
            .filter(|c| c.pagina == indice)
        {
            caixinha.area = desfazer(caixinha.area);
        }
        for imagem in estado_convertido
            .imagens
            .iter_mut()
            .filter(|i| i.pagina == indice)
        {
            imagem.area = desfazer(imagem.area);
            imagem.cobrir_original = imagem.cobrir_original.map(desfazer);
            if let Some(original) = &mut imagem.original {
                original.area = desfazer(original.area);
            }
            imagem.rotacao -= pagina_doc.rotacao + caixa.rotacao;
        }
    }
    let estado = &estado_convertido;
    // Assinatura digital no original: avisa no relatório.
    let assinatura_digital = paginas.values().any(|pagina_id| {
        doc.get_object(*pagina_id)
            .and_then(|o| o.as_dict())
            .ok()
            .and_then(|d| d.get(b"Annots").ok())
            .map(|a| conteudo::resolver(&doc, a).clone())
            .and_then(|a| a.as_array().ok().cloned())
            .map(|itens| {
                itens.iter().any(|item| {
                    let dict = conteudo::dicionario(&doc, item);
                    dict.get(b"FT")
                        .and_then(|o| o.as_name())
                        .map(|n| n == b"Sig")
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false)
    });
    let mut relatorio = Relatorio {
        assinatura_digital,
        protecao_aplicada: match (&protecao_original, opcoes.protecao) {
            (None, _) => ProtecaoAplicada::NaoCifrado,
            (Some(_), EscolhaProtecao::RecifrarMesmaSenha) => ProtecaoAplicada::Recifrada,
            (Some(_), EscolhaProtecao::SemSenha) => ProtecaoAplicada::RemovidaExplicita,
        },
        algoritmo_cifra: protecao_original
            .as_ref()
            .map(|protecao| protecao.info().algoritmo),
        ..Relatorio::default()
    };
    // Nomes de recurso já usados no documento: os novos (BPE…)
    // nunca colidem ao reeditar a própria cópia.
    let mut nomes_ocupados: std::collections::HashSet<String> = std::collections::HashSet::new();
    for pagina_id in paginas.values() {
        let recursos = conteudo::recursos_pagina(&doc, *pagina_id);
        for categoria in [b"Font".as_slice(), b"XObject".as_slice()] {
            if let Ok(cat) = recursos.get(categoria) {
                for (nome, _) in conteudo::dicionario(&doc, cat).iter() {
                    nomes_ocupados.insert(String::from_utf8_lossy(nome).to_string());
                }
            }
        }
    }
    let mut fontes = Fontes::new(estado, nomes_ocupados.clone());
    let mut extras: Vec<PaginaExtra> = Vec::new();
    // Conteúdo desenhado sobre página em branco inserida:
    // (índice final, ops, imagens registradas).
    let mut brancas: Vec<PaginaBranca> = Vec::new();
    // Fluxos de conteúdo antigos das páginas reconstruídas: saem
    // do arquivo se ninguém mais apontar pra eles (senão os bytes
    // da página antiga — imagem inline apagada, por exemplo —
    // ficam órfãos na cópia).
    let mut fluxos_antigos: Vec<ObjectId> = Vec::new();

    for (indice, pagina_doc) in finais.iter().enumerate() {
        if let Some(progresso) = &opcoes.progresso {
            progresso(indice, total_final);
        }
        let pagina_id_opt = pagina_doc
            .origem
            .and_then(|origem| paginas.get(&((origem + 1) as u32)).copied());
        let (largura_pag, altura_pag) = match pagina_id_opt {
            Some(pagina_id) => conteudo::tamanho_pagina(&doc, pagina_id),
            None => (pagina_doc.largura, pagina_doc.altura),
        };
        let mut recursos = match pagina_id_opt {
            Some(pagina_id) => conteudo::recursos_pagina(&doc, pagina_id),
            None => Dictionary::new(),
        };
        let mut nomes_imagens: Vec<(String, ObjectId)> = Vec::new();

        let blocos_pagina: Vec<(usize, &crate::modelo::Bloco)> = estado
            .blocos
            .iter()
            .enumerate()
            .filter(|(_, b)| b.pagina == indice)
            .collect();
        let editados: Vec<usize> = blocos_pagina
            .iter()
            .filter(|(_, b)| b.foi_editado())
            .map(|(i, _)| *i)
            .collect();
        relatorio.blocos_editados += editados.len();

        let imagens_originais: Vec<&crate::modelo::Imagem> = estado
            .imagens
            .iter()
            .filter(|i| i.pagina == indice && i.original.is_some())
            .collect();
        let reconstruir = !editados.is_empty() || !imagens_originais.is_empty();

        // Grupos do desenho original (parse uma vez por página mexida).
        let grupos = if reconstruir {
            // Fluxo ilegível: aborta sem apagar a página calado.
            match pagina_id_opt {
                Some(pagina_id) => conteudo::grupos_da_pagina_resultado(&doc, pagina_id)
                    .map_err(|_| textos.pagina_ilegivell.to_string())?,
                None => Vec::new(),
            }
        } else {
            Vec::new()
        };

        // Imagem inline da página reconstruída vira XObject com os
        // mesmos bytes/filtro, registrada pelo nome gerado na
        // extração — a invocação que já está nos grupos passa a
        // apontar pra ela. Apagada/substituída não materializa.
        if reconstruir {
            for grupo in &grupos {
                let (Some(inline), Some(recurso)) = (&grupo.inline, &grupo.recurso) else {
                    continue;
                };
                let dispensavel = imagens_originais
                    .iter()
                    .find(|imagem| {
                        imagem.original.as_ref().map(|original| original.ocorrencia)
                            == Some(grupo.ordem)
                    })
                    .map(|imagem| imagem.apagada || (imagem.substituir && !imagem.rgba.is_empty()))
                    .unwrap_or(false);
                if dispensavel {
                    continue;
                }
                let id = doc.add_object(Object::Stream(inline.para_xobject()));
                nomes_imagens.push((recurso.clone(), id));
                nomes_ocupados.insert(recurso.clone());
            }
        }

        // Imagem original apagada/substituída em todas as
        // ocorrências: o recurso sai dos recursos da página e o
        // objeto vira candidato a órfão — senão os bytes da imagem
        // "apagada" continuam dentro da cópia. Só quando a
        // ocorrência foi achada no fluxo (senão a invocação
        // sobrevive e precisa do recurso).
        if reconstruir {
            let dispensada = |ordem: usize| {
                imagens_originais.iter().any(|imagem| {
                    imagem.original.as_ref().map(|original| original.ocorrencia) == Some(ordem)
                        && (imagem.apagada || (imagem.substituir && !imagem.rgba.is_empty()))
                })
            };
            let mut removidos: Vec<String> = Vec::new();
            for imagem in &imagens_originais {
                let Some(original) = &imagem.original else {
                    continue;
                };
                if original.recurso.is_empty()
                    || !dispensada(original.ocorrencia)
                    || removidos.contains(&original.recurso)
                {
                    continue;
                }
                let achada = grupos
                    .iter()
                    .any(|g| g.tipo == Tipo::Imagem && g.ordem == original.ocorrencia);
                let sobrevive = grupos.iter().any(|g| {
                    g.tipo == Tipo::Imagem
                        && g.recurso.as_deref() == Some(original.recurso.as_str())
                        && !dispensada(g.ordem)
                });
                if achada && !sobrevive {
                    removidos.push(original.recurso.clone());
                }
            }
            if !removidos.is_empty() {
                if let Ok(xobjects) = recursos.get(b"XObject") {
                    let mut xobjects = conteudo::dicionario(&doc, xobjects);
                    for nome in &removidos {
                        if let Ok(Object::Reference(id)) = xobjects.get(nome.as_bytes()) {
                            fluxos_antigos.push(*id);
                        }
                        xobjects.remove(nome.as_bytes());
                    }
                    recursos.set("XObject", Object::Dictionary(xobjects));
                }
            }
        }

        // Fonte e altura nova de cada bloco editado.
        struct Editado {
            indice: usize,
            fonte: FontePronta,
            /// Fontes dos trechos com estilo próprio.
            fontes_trechos: Vec<((bool, bool), FontePronta)>,
            linhas: Vec<reflow::LinhaQuebrada>,
            delta: f64,
        }
        let mut editado_info: Vec<Editado> = Vec::new();
        for &i in &editados {
            let bloco = &estado.blocos[i];
            let recurso_original = grupos
                .iter()
                .find(|g| g.tipo == Tipo::Texto && dentro(g, &bloco.area))
                .and_then(|g| g.recurso.clone());
            let fonte = fontes.para_bloco(&mut doc, &recursos, recurso_original.as_deref(), bloco);
            let linhas = reflow::quebrar_paragrafo_medido(
                &bloco.texto,
                bloco.area.largura,
                &bloco.formato,
                &|t| fonte.largura(t, &bloco.formato),
            );
            // Delta: altura nova (linhas × espaçamento escolhido)
            // menos altura original (linhas originais × simples).
            // Corrigir uma letra sem mudar linhas/espaçamento não
            // empurra; espaçamento maior empurra mesmo sem linha nova.
            let altura_linha = bloco.formato.altura_linha();
            let altura_original = bloco.formato_original.altura_linha_simples();
            let linhas_originais = (bloco.area.altura / altura_original).round().max(1.0);
            let delta = if bloco.texto.trim().is_empty() {
                -bloco.area.altura
            } else {
                linhas.len() as f64 * altura_linha - linhas_originais * altura_original
            };
            let mut fontes_trechos: Vec<((bool, bool), FontePronta)> = Vec::new();
            for trecho in &bloco.trechos {
                let chave = (trecho.negrito, trecho.italico);
                if !fontes_trechos.iter().any(|(c, _)| *c == chave) {
                    let mut formato = bloco.formato;
                    formato.negrito = trecho.negrito;
                    formato.italico = trecho.italico;
                    let pronta = fontes.para_trecho(&mut doc, bloco, &formato);
                    fontes_trechos.push((chave, pronta));
                }
            }
            editado_info.push(Editado {
                indice: i,
                fonte,
                fontes_trechos,
                linhas,
                delta,
            });
        }
        let deslocamento_antes = |y: f64, exceto: Option<usize>| -> f64 {
            editado_info
                .iter()
                .filter(|e| {
                    Some(e.indice) != exceto && estado.blocos[e.indice].area.baixo() <= y + 2.0
                })
                .map(|e| e.delta)
                .sum()
        };

        // Itens de página extra: (página, y ordenação, ops)
        let mut itens_extra: BTreeMap<usize, Vec<(f64, Vec<Operation>)>> = BTreeMap::new();
        let mut tela = Tela::new(altura_pag);
        let mut ops_base: Vec<Operation> = Vec::new();
        let mut inseriu_redesenho: Vec<usize> = Vec::new();

        // Redesenha um bloco editado (base + estouro), devolvendo ops
        // da parte que fica na página base.
        let redesenhar = |info: &Editado,
                          fontes: &mut Fontes,
                          itens_extra: &mut BTreeMap<usize, Vec<(f64, Vec<Operation>)>>|
         -> Vec<Operation> {
            let _ = fontes;
            let bloco = &estado.blocos[info.indice];
            let desloc = deslocamento_antes(bloco.area.y, Some(info.indice));
            let altura_linha = bloco.formato.altura_linha();
            let mut base = Tela::new(altura_pag);
            for (n, linha) in info.linhas.iter().enumerate() {
                let y = bloco.area.y + bloco.deslocamento.1 + desloc + n as f64 * altura_linha;
                let (pagina_extra, y_destino) = destino_item(y, altura_linha, altura_pag);
                let ultima = n + 1 == info.linhas.len();
                let recuo = if linha.primeira {
                    bloco
                        .formato
                        .recuo_primeira_linha
                        .clamp(0.0, (bloco.area.largura * 0.8).max(0.0))
                } else {
                    0.0
                };
                // Segmentos de estilo: negrito/itálico do meio
                // continua na cópia, cada um com sua fonte.
                let segmentos = crate::modelo::segmentos_linha(
                    &linha.texto,
                    linha.inicio,
                    &bloco.trechos,
                    &bloco.formato,
                );
                let largura_total: f64 = segmentos
                    .iter()
                    .map(|(texto, formato, _)| info.fonte.largura(texto, formato))
                    .sum();
                let dx = match bloco.formato.alinhamento {
                    crate::modelo::Alinhamento::Centro => {
                        ((bloco.area.largura - recuo - largura_total) / 2.0).max(0.0)
                    }
                    crate::modelo::Alinhamento::Direita => {
                        (bloco.area.largura - recuo - largura_total).max(0.0)
                    }
                    _ => 0.0,
                };
                let mut desloc_x = 0.0;
                for (texto, formato, _) in &segmentos {
                    let fonte_segmento = info
                        .fontes_trechos
                        .iter()
                        .find(|(chave, _)| *chave == (formato.negrito, formato.italico))
                        .map(|(_, f)| f)
                        .unwrap_or(&info.fonte);
                    let mut formato_desenho = *formato;
                    formato_desenho.alinhamento = crate::modelo::Alinhamento::Esquerda;
                    let desenho = LinhaDesenho {
                        x: bloco.area.x + bloco.deslocamento.0 + recuo + dx + desloc_x,
                        y_topo: y_destino,
                        largura: bloco.area.largura - recuo - dx - desloc_x,
                        linha: texto,
                        formato: &formato_desenho,
                        fonte: fonte_segmento,
                        ultima,
                    };
                    if pagina_extra == 0 {
                        base.texto(&desenho);
                    } else {
                        let mut t = Tela::new(altura_pag);
                        t.texto(&desenho);
                        itens_extra
                            .entry(pagina_extra)
                            .or_default()
                            .push((y, t.ops));
                    }
                    desloc_x += fonte_segmento.largura(texto, formato);
                }
            }
            base.ops
        };

        if reconstruir {
            // Ações sobre imagens originais, por ocorrência.
            let mut acoes_imagem: BTreeMap<usize, &crate::modelo::Imagem> = BTreeMap::new();
            for imagem in &imagens_originais {
                if let Some(orig) = &imagem.original {
                    acoes_imagem.insert(orig.ocorrencia, imagem);
                }
            }
            let mut imagens_tratadas: Vec<usize> = Vec::new();
            // Imagem mexida é edição por cima da página: vai pro
            // fim, depois do conteúdo original (linha não corta).
            let mut ops_imagens_por_cima: Vec<Operation> = Vec::new();

            for grupo in &grupos {
                // Grupo dentro de um bloco editado: sai (será redesenhado).
                let dono = editado_info.iter().find(|e| {
                    let bloco = &estado.blocos[e.indice];
                    grupo.tipo == Tipo::Texto && dentro(grupo, &bloco.area)
                });
                if let Some(info) = dono {
                    if !inseriu_redesenho.contains(&info.indice) {
                        inseriu_redesenho.push(info.indice);
                        let ops = redesenhar(info, &mut fontes, &mut itens_extra);
                        ops_base.extend(ops);
                    }
                    continue;
                }

                // Imagem original com ação do usuário.
                if grupo.tipo == Tipo::Imagem {
                    if let Some(imagem) = acoes_imagem.get(&grupo.ordem) {
                        imagens_tratadas.push(grupo.ordem);
                        relatorio.imagens_originais += 1;
                        if imagem.apagada {
                            continue; // some a invocação, objeto fica órfão
                        }
                        let mut ops = grupo.ops.clone();
                        if imagem.substituir && !imagem.rgba.is_empty() {
                            // Substituir: troca o recurso, mantém o lugar.
                            let nome = nome_livre(
                                &mut nomes_ocupados,
                                &format!("BPEIMG{indice}_sub{}", grupo.ordem),
                            );
                            let Some(id) = adicionar_imagem(&mut doc, imagem) else {
                                continue;
                            };
                            nomes_imagens.push((nome.clone(), id));
                            for op in ops.iter_mut() {
                                if op.operator == "Do" {
                                    op.operands = vec![Object::Name(nome.as_bytes().to_vec())];
                                }
                            }
                        }
                        // Mover/redimensionar: transforma a invocação
                        // do objeto original, sem recorte raster. E
                        // desce junto se um bloco acima cresceu.
                        let alvo = imagem
                            .area
                            .deslocado(0.0, deslocamento_antes(imagem.area.y, None));
                        if let Some(area_original) = grupo.area {
                            if (alvo.x - area_original.x).abs() > 0.5
                                || (alvo.y - area_original.y).abs() > 0.5
                                || (alvo.largura - area_original.largura).abs() > 0.5
                                || (alvo.altura - area_original.altura).abs() > 0.5
                                || ((imagem.rotacao % 360) + 360) % 360 != 0
                            {
                                ops = transformar_ops(
                                    ops,
                                    area_original,
                                    alvo,
                                    altura_pag,
                                    imagem.rotacao,
                                );
                            }
                        }
                        ops_imagens_por_cima.extend(ops);
                        continue;
                    }
                }

                // Conteúdo abaixo de bloco editado: desloca junto,
                // seja texto, linha, tabela, desenho ou imagem.
                let desloc = grupo
                    .area
                    .map(|a| deslocamento_antes(a.y, None))
                    .unwrap_or(0.0);
                if desloc.abs() < 0.5 || grupo.area.is_none() {
                    ops_base.extend(grupo.ops.iter().cloned());
                    continue;
                }
                let area = grupo.area.unwrap();
                let y_deslocado = area.y + desloc;
                let (pagina_extra, y_destino) = destino_item(y_deslocado, area.altura, altura_pag);
                if pagina_extra == 0 {
                    ops_base.extend(grupo.ops_deslocadas(desloc));
                } else {
                    let dy = y_destino - area.y;
                    itens_extra
                        .entry(pagina_extra)
                        .or_default()
                        .push((y_deslocado, grupo.ops_deslocadas(dy)));
                }
            }
            ops_base.extend(ops_imagens_por_cima);
            // Bloco editado sem grupo correspondente (ex. texto não
            // detectado no fluxo): cobre e redesenha por cima.
            for info in &editado_info {
                if !inseriu_redesenho.contains(&info.indice) {
                    let bloco = &estado.blocos[info.indice];
                    let mut cobertura = Tela::new(altura_pag);
                    cobertura.cobrir(bloco.area);
                    ops_base.extend(cobertura.ops);
                    let ops = redesenhar(info, &mut fontes, &mut itens_extra);
                    ops_base.extend(ops);
                }
            }
            // Imagem original não encontrada no fluxo: reserva antiga
            // (cobrir + raster, quando há pixels).
            for imagem in &imagens_originais {
                let ocorrencia = imagem.original.as_ref().map(|o| o.ocorrencia);
                if ocorrencia
                    .map(|o| imagens_tratadas.contains(&o))
                    .unwrap_or(false)
                {
                    continue;
                }
                if let Some(orig) = &imagem.original {
                    tela.cobrir(orig.area);
                }
                if !imagem.apagada && !imagem.rgba.is_empty() {
                    let nome = nome_livre(
                        &mut nomes_ocupados,
                        &format!("BPEIMG{indice}_reserva{}", ocorrencia.unwrap_or(0)),
                    );
                    if let Some(id) = adicionar_imagem(&mut doc, imagem) {
                        nomes_imagens.push((nome.clone(), id));
                        tela.imagem_rotacionada(
                            &nome,
                            imagem
                                .area
                                .deslocado(0.0, deslocamento_antes(imagem.area.y, None)),
                            imagem.rotacao,
                        );
                    }
                }
            }
        }

        let desloc_overlay = |y: f64| deslocamento_antes(y, None);
        // Tela de destino pra sobreposição (base ou extra).
        let rotear =
            |y: f64,
             altura_item: f64,
             desenhar: &dyn Fn(&mut Tela, f64),
             tela: &mut Tela,
             itens_extra: &mut BTreeMap<usize, Vec<(f64, Vec<Operation>)>>| {
                let (pagina_extra, y_destino) = destino_item(y, altura_item, altura_pag);
                if pagina_extra == 0 {
                    desenhar(tela, y_destino);
                } else {
                    let mut t = Tela::new(altura_pag);
                    desenhar(&mut t, y_destino);
                    itens_extra
                        .entry(pagina_extra)
                        .or_default()
                        .push((y, t.ops));
                }
            };

        // Campo apagado/mudado que veio preenchido: cobre o
        // valor original (sem fantasma na cópia).
        for campo in estado.campos.iter().filter(|c| {
            c.pagina == indice && c.texto != c.texto_original && !c.texto_original.is_empty()
        }) {
            let y = campo.area.y + desloc_overlay(campo.area.y);
            let area = campo.area;
            rotear(
                y,
                area.altura,
                &|t: &mut Tela, y_destino: f64| {
                    t.cobrir(Retangulo::new(area.x, y_destino, area.largura, area.altura));
                },
                &mut tela,
                &mut itens_extra,
            );
        }
        // --- Preencher: campos ---
        for campo in estado
            .campos
            .iter()
            .filter(|c| c.pagina == indice && !c.texto.is_empty())
        {
            relatorio.campos_preenchidos += 1;
            let fonte = fontes.para_campo(&mut doc, &campo.formato, &campo.texto);
            let y = campo.area.y + desloc_overlay(campo.area.y);
            // Texto longo encolhe até caber na linha (sem vazar da
            // margem); quebras de linha viram espaço no campo.
            let texto_limpo = campo.texto.replace(['\n', '\r', '\t'], " ");
            let mut formato = campo.formato;
            let largura_texto = fonte.largura(&texto_limpo, &formato);
            if largura_texto > campo.area.largura && largura_texto > 0.0 {
                formato.tamanho = (formato.tamanho * campo.area.largura / largura_texto).max(6.0);
            }
            let (x, largura, texto, formato) =
                (campo.area.x, campo.area.largura, texto_limpo, formato);
            rotear(
                y,
                campo.area.altura,
                &|t: &mut Tela, y_destino: f64| {
                    t.texto(&LinhaDesenho {
                        x,
                        y_topo: y_destino,
                        largura,
                        linha: &texto,
                        formato: &formato,
                        fonte: &fonte,
                        ultima: true,
                    })
                },
                &mut tela,
                &mut itens_extra,
            );
        }
        // --- Caixinhas: X ---
        for caixa in estado
            .caixinhas
            .iter()
            .filter(|c| c.pagina == indice && c.marcada)
        {
            let y = caixa.area.y + desloc_overlay(caixa.area.y);
            let area = caixa.area;
            rotear(
                y,
                area.altura,
                &|t: &mut Tela, y_destino: f64| {
                    let a = Retangulo::new(area.x, y_destino, area.largura, area.altura);
                    let cor = crate::modelo::Cor::AZUL_CANETA;
                    let folga = (a.largura.min(a.altura) * 0.16).max(0.6);
                    let espessura = (a.largura.min(a.altura) * 0.14).clamp(1.0, 2.2);
                    t.linha(
                        a.x + folga,
                        a.y + folga,
                        a.direita() - folga,
                        a.baixo() - folga,
                        cor,
                        espessura,
                    );
                    t.linha(
                        a.x + folga,
                        a.baixo() - folga,
                        a.direita() - folga,
                        a.y + folga,
                        cor,
                        espessura,
                    );
                },
                &mut tela,
                &mut itens_extra,
            );
        }
        // --- Imagens novas (assinatura, inseridas) ---
        for (n, imagem) in estado
            .imagens
            .iter()
            .filter(|i| i.pagina == indice && i.original.is_none())
            .enumerate()
        {
            if let Some(original_area) = imagem.cobrir_original {
                tela.cobrir(original_area.deslocado(0.0, desloc_overlay(original_area.y)));
            }
            if imagem.apagada {
                continue;
            }
            let nome = nome_livre(&mut nomes_ocupados, &format!("BPEIMG{indice}_{n}"));
            let Some(id) = adicionar_imagem(&mut doc, imagem) else {
                continue;
            };
            nomes_imagens.push((nome.clone(), id));
            let area = imagem.area.deslocado(0.0, desloc_overlay(imagem.area.y));
            let rotacao = imagem.rotacao;
            let sombra = imagem.sombra;
            let y = area.y;
            rotear(
                y,
                area.altura,
                &|t: &mut Tela, y_destino: f64| {
                    let destino = Retangulo::new(area.x, y_destino, area.largura, area.altura);
                    t.sombra(destino, sombra);
                    t.imagem_rotacionada(&nome, destino, rotacao)
                },
                &mut tela,
                &mut itens_extra,
            );
        }

        // Páginas extras desta página, itens em ordem de leitura.
        let maior_extra = itens_extra.keys().max().copied().unwrap_or(0);
        if maior_extra > 200 {
            return Err(ErroSalvar::Mensagem(
                textos.estouro_grande_demais.to_string(),
            ));
        }
        relatorio.paginas_novas += maior_extra;
        for pagina_extra in 1..=maior_extra {
            let mut itens = itens_extra.remove(&pagina_extra).unwrap_or_default();
            itens.sort_by(|a, b| a.0.total_cmp(&b.0));
            let ops: Vec<Operation> = itens.into_iter().flat_map(|(_, ops)| ops).collect();
            extras.push(PaginaExtra {
                apos_indice: indice,
                ops,
                largura: largura_pag,
                altura: altura_pag,
                caixa: match pagina_id_opt {
                    Some(pagina_id) => conteudo::caixa_pagina(&doc, pagina_id),
                    None => conteudo::CaixaPagina {
                        media: (largura_pag, altura_pag),
                        crop: (0.0, 0.0, largura_pag, altura_pag),
                        rotacao: 0,
                    },
                },
                recursos_base: recursos.clone(),
                nomes_imagens: nomes_imagens.clone(),
            });
        }

        match pagina_id_opt {
            Some(pagina_id) if reconstruir => {
                // Anotações abaixo do bloco editado descem junto;
                // widget de campo preenchido sai (o overlay já é o valor).
                ajustar_anotacoes(
                    &mut doc,
                    pagina_id,
                    altura_pag,
                    &|y| deslocamento_antes(y, None),
                    estado,
                    indice,
                );
                ops_base.extend(tela.ops);
                fluxos_antigos.extend(doc.get_page_contents(pagina_id));
                substituir_conteudo(
                    &mut doc,
                    pagina_id,
                    &recursos,
                    ops_base,
                    &fontes,
                    &nomes_imagens,
                    textos,
                )?;
            }
            Some(pagina_id) if !tela.ops.is_empty() || !nomes_imagens.is_empty() => {
                anexar_conteudo(
                    &mut doc,
                    pagina_id,
                    &recursos,
                    tela.ops,
                    &fontes,
                    &nomes_imagens,
                    textos,
                )?;
            }
            Some(_) => {}
            None => {
                if !tela.ops.is_empty() || !nomes_imagens.is_empty() {
                    brancas.push((indice, (tela.ops, nomes_imagens)));
                }
            }
        }
    }

    if !extras.is_empty() || estado.paginas_alteradas(total) {
        montar_paginas(
            &mut doc, &paginas, &finais, extras, brancas, &fontes, textos,
        )?;
    }
    relatorio.fontes = fontes.descricoes.clone();

    remover_orfaos(&mut doc, &fluxos_antigos);

    // Recifra por último, com a mesma chave/dicionário do
    // original: mesma senha (usuário e dono) e mesmas permissões.
    // Sem senha só chegou aqui por escolha explícita conferida.
    if let Some(protecao) = &protecao_original {
        if opcoes.protecao == EscolhaProtecao::RecifrarMesmaSenha {
            cifrado::recifrar(&mut doc, protecao)?;
        }
    }

    // Salva em temporário na mesma pasta e renomeia: destino
    // anterior nunca vira PDF parcial se algo falhar no meio.
    let pasta_destino = destino
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| Path::new(".").to_path_buf());
    let temporario = pasta_destino.join(format!(".bigpdfeditor-copia-{}.tmp", std::process::id()));
    let resultado = doc.save(&temporario).and_then(|_| {
        std::fs::File::open(&temporario).and_then(|f| f.sync_all())?;
        std::fs::rename(&temporario, destino)
    });
    if let Err(e) = resultado {
        let _ = std::fs::remove_file(&temporario);
        return Err(ErroSalvar::Mensagem(preencher(
            textos.nao_consegui_salvar_copia,
            &[("erro", &e.to_string())],
        )));
    }
    Ok(relatorio)
}

/// Grupo está dentro da área do bloco (centro dentro, com folga)?
fn dentro(grupo: &Grupo, area: &Retangulo) -> bool {
    let Some(a) = grupo.area else {
        return false;
    };
    let centro_x = a.x + a.largura / 2.0;
    let centro_y = a.y + a.altura / 2.0;
    centro_x >= area.x - 4.0
        && centro_x <= area.direita() + 4.0
        && centro_y >= area.y - 3.0
        && centro_y <= area.baixo() + 3.0
}

/// Envolve ops numa transformação que leva `de` pra `para`
/// (mover/redimensionar imagem pelo objeto original).
fn transformar_ops(
    ops: Vec<Operation>,
    de: Retangulo,
    para: Retangulo,
    altura_pagina: f64,
    rotacao: i64,
) -> Vec<Operation> {
    // Cantos em coordenadas do PDF (y pra cima). A rotação é
    // horária na folha: canto inferior-esquerdo da imagem vai
    // pro superior-esquerdo da caixa girada, e assim por diante.
    let de_bl = (de.x, altura_pagina - de.baixo());
    let de_br = (de.direita(), altura_pagina - de.baixo());
    let de_tl = (de.x, altura_pagina - de.y);
    let para_tl = (para.x, altura_pagina - para.y);
    let para_tr = (para.direita(), altura_pagina - para.y);
    let para_br = (para.direita(), altura_pagina - para.baixo());
    let para_bl = (para.x, altura_pagina - para.baixo());
    let (alvo_bl, alvo_br, alvo_tl) = match rotacao.rem_euclid(360) {
        90 => (para_tl, para_bl, para_tr),
        180 => (para_tr, para_tl, para_br),
        270 => (para_br, para_tr, para_bl),
        _ => (para_bl, para_br, para_tl),
    };
    let a = (alvo_br.0 - alvo_bl.0) / de.largura.max(0.01);
    let b = (alvo_br.1 - alvo_bl.1) / de.largura.max(0.01);
    let c = (alvo_tl.0 - alvo_bl.0) / de.altura.max(0.01);
    let d = (alvo_tl.1 - alvo_bl.1) / de.altura.max(0.01);
    let e = alvo_bl.0 - a * de_bl.0 - c * de_bl.1;
    let f = alvo_bl.1 - b * de_bl.0 - d * de_bl.1;
    let _ = de_br;
    let _ = de_tl;
    let mut novas = Vec::with_capacity(ops.len() + 3);
    novas.push(Operation::new("q", vec![]));
    novas.push(Operation::new(
        "cm",
        vec![real(a), real(b), real(c), real(d), real(e), real(f)],
    ));
    novas.extend(ops);
    novas.push(Operation::new("Q", vec![]));
    novas
}

fn nome_livre(ocupados: &mut std::collections::HashSet<String>, base: &str) -> String {
    let mut nome = base.to_string();
    let mut n = 1;
    while ocupados.contains(&nome) {
        nome = format!("{base}_{n}");
        n += 1;
    }
    ocupados.insert(nome.clone());
    nome
}

fn adicionar_imagem(doc: &mut Document, imagem: &crate::modelo::Imagem) -> Option<ObjectId> {
    // Ajustes/corte aplicados sem perda (Flate RGB + SMask).
    let (largura_px, altura_px, rgba) = imagem.pixels_ajustados();
    let total = (largura_px as usize).checked_mul(altura_px as usize)?;
    if total == 0 || rgba.len() < total.checked_mul(4)? {
        return None;
    }
    let mut rgb = Vec::with_capacity(total * 3);
    let mut alfa = Vec::with_capacity(total);
    let mut tem_alfa = false;
    for px in rgba.as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
        alfa.push(px[3]);
        if px[3] < 250 {
            tem_alfa = true;
        }
    }
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"XObject".to_vec()));
    dict.set("Subtype", Object::Name(b"Image".to_vec()));
    dict.set("Width", Object::Integer(largura_px as i64));
    dict.set("Height", Object::Integer(altura_px as i64));
    dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    dict.set("BitsPerComponent", Object::Integer(8));
    if tem_alfa {
        let mut mascara = Dictionary::new();
        mascara.set("Type", Object::Name(b"XObject".to_vec()));
        mascara.set("Subtype", Object::Name(b"Image".to_vec()));
        mascara.set("Width", Object::Integer(largura_px as i64));
        mascara.set("Height", Object::Integer(altura_px as i64));
        mascara.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
        mascara.set("BitsPerComponent", Object::Integer(8));
        let mut fluxo = Stream::new(mascara, alfa);
        let _ = fluxo.compress();
        let mascara_id = doc.add_object(Object::Stream(fluxo));
        dict.set("SMask", Object::Reference(mascara_id));
    }
    let mut fluxo = Stream::new(dict, rgb);
    let _ = fluxo.compress();
    Some(doc.add_object(Object::Stream(fluxo)))
}

/// Recursos da página + fontes/imagens novas registradas.
fn recursos_com(
    doc: &Document,
    base: &Dictionary,
    fontes: &Fontes,
    imagens: &[(String, ObjectId)],
) -> Dictionary {
    let mut recursos = base.clone();
    let mut fonte_dict = recursos
        .get(b"Font")
        .map(|f| conteudo::dicionario(doc, f))
        .unwrap_or_default();
    for (apelido, id) in &fontes.registradas {
        fonte_dict.set(apelido.as_str(), Object::Reference(*id));
    }
    recursos.set("Font", Object::Dictionary(fonte_dict));
    if !imagens.is_empty() {
        let mut xobj = recursos
            .get(b"XObject")
            .map(|x| conteudo::dicionario(doc, x))
            .unwrap_or_default();
        for (nome, id) in imagens {
            xobj.set(nome.as_str(), Object::Reference(*id));
        }
        recursos.set("XObject", Object::Dictionary(xobj));
    }
    recursos
}

fn fluxo_de(doc: &mut Document, ops: Vec<Operation>, textos: &Textos) -> Result<ObjectId, String> {
    let conteudo = Content { operations: ops };
    let bytes = conteudo
        .encode()
        .map_err(|e| preencher(textos.erro_gerar_copia, &[("erro", &e.to_string())]))?;
    let mut fluxo = Stream::new(Dictionary::new(), bytes);
    let _ = fluxo.compress();
    Ok(doc.add_object(Object::Stream(fluxo)))
}

fn anexar_conteudo(
    doc: &mut Document,
    pagina_id: ObjectId,
    base: &Dictionary,
    ops: Vec<Operation>,
    fontes: &Fontes,
    imagens: &[(String, ObjectId)],
    textos: &Textos,
) -> Result<(), String> {
    let fluxo_id = fluxo_de(doc, ops, textos)?;
    let recursos = recursos_com(doc, base, fontes, imagens);
    let antigo_bruto = doc
        .get_object(pagina_id)
        .and_then(|o| o.as_dict())
        .ok()
        .and_then(|d| d.get(b"Contents").ok().cloned())
        .unwrap_or(Object::Null);
    let antigo = match antigo_bruto {
        // /Contents apontando pra um array: resolve antes de anexar,
        // senão vira array aninhado inválido.
        Object::Reference(id) => match doc.get_object(id) {
            Ok(Object::Array(itens)) => Object::Array(itens.clone()),
            _ => Object::Reference(id),
        },
        outro => outro,
    };
    let pagina = doc
        .get_object_mut(pagina_id)
        .and_then(|o| o.as_dict_mut())
        .map_err(|_| textos.pagina_ilegivell.to_string())?;
    let novo = match antigo {
        Object::Array(mut itens) => {
            itens.push(Object::Reference(fluxo_id));
            Object::Array(itens)
        }
        Object::Null => Object::Reference(fluxo_id),
        outro => Object::Array(vec![outro, Object::Reference(fluxo_id)]),
    };
    pagina.set("Contents", novo);
    pagina.set("Resources", Object::Dictionary(recursos));
    Ok(())
}

fn substituir_conteudo(
    doc: &mut Document,
    pagina_id: ObjectId,
    base: &Dictionary,
    ops: Vec<Operation>,
    fontes: &Fontes,
    imagens: &[(String, ObjectId)],
    textos: &Textos,
) -> Result<(), String> {
    let fluxo_id = fluxo_de(doc, ops, textos)?;
    let recursos = recursos_com(doc, base, fontes, imagens);
    let pagina = doc
        .get_object_mut(pagina_id)
        .and_then(|o| o.as_dict_mut())
        .map_err(|_| textos.pagina_ilegivell.to_string())?;
    pagina.set("Contents", Object::Reference(fluxo_id));
    pagina.set("Resources", Object::Dictionary(recursos));
    Ok(())
}

/// Monta a lista final de páginas: ordem do estado (girar =
/// /Rotate somado, apagar = fora da lista, em branco = página
/// nova do mesmo tamanho), com as páginas de estouro logo depois
/// da página que estourou. Árvore achatada consistente.
fn montar_paginas(
    doc: &mut Document,
    paginas: &BTreeMap<u32, ObjectId>,
    finais: &[PaginaDoc],
    extras: Vec<PaginaExtra>,
    brancas: Vec<PaginaBranca>,
    fontes: &Fontes,
    textos: &Textos,
) -> Result<(), String> {
    let catalogo_id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .map_err(|_| textos.pdf_sem_catalogo.to_string())?;
    let catalogo = doc
        .get_object(catalogo_id)
        .and_then(|o| o.as_dict().cloned())
        .map_err(|_| textos.pdf_sem_catalogo.to_string())?;
    let pages_id = catalogo
        .get(b"Pages")
        .and_then(|o| o.as_reference())
        .map_err(|_| textos.pdf_sem_paginas.to_string())?;

    let mut extras_por_indice: BTreeMap<usize, Vec<ObjectId>> = BTreeMap::new();
    for extra in extras {
        let fluxo_id = fluxo_de(doc, extra.ops, textos)?;
        let recursos = recursos_com(doc, &extra.recursos_base, fontes, &extra.nomes_imagens);
        let mut pagina = Dictionary::new();
        pagina.set("Type", Object::Name(b"Page".to_vec()));
        pagina.set("Parent", Object::Reference(pages_id));
        pagina.set(
            "MediaBox",
            Object::Array(vec![
                real(0.0),
                real(0.0),
                real(extra.largura),
                real(extra.altura),
            ]),
        );
        if extra.caixa.rotacao != 0 {
            pagina.set("Rotate", Object::Integer(extra.caixa.rotacao));
        }
        pagina.set(
            "CropBox",
            Object::Array(vec![
                real(extra.caixa.crop.0),
                real(extra.caixa.crop.1),
                real(extra.caixa.crop.2),
                real(extra.caixa.crop.3),
            ]),
        );
        pagina.set("Resources", Object::Dictionary(recursos));
        pagina.set("Contents", Object::Reference(fluxo_id));
        let pagina_id = doc.add_object(Object::Dictionary(pagina));
        extras_por_indice
            .entry(extra.apos_indice)
            .or_default()
            .push(pagina_id);
    }

    let mut brancas_por_indice: BTreeMap<usize, ConteudoBranca> = BTreeMap::new();
    for (indice, (ops, imagens)) in brancas {
        brancas_por_indice.insert(indice, (ops, imagens));
    }

    let mut kids: Vec<Object> = Vec::new();
    for (indice, pagina_doc) in finais.iter().enumerate() {
        match pagina_doc.origem {
            Some(origem) => {
                let pagina_id = paginas[&((origem + 1) as u32)];
                // Giro extra soma no /Rotate que a página já tinha.
                if pagina_doc.rotacao != 0 {
                    let caixa = conteudo::caixa_pagina(doc, pagina_id);
                    let giro = ((caixa.rotacao + pagina_doc.rotacao) % 360 + 360) % 360;
                    if let Ok(pagina) = doc.get_object_mut(pagina_id).and_then(|o| o.as_dict_mut())
                    {
                        pagina.set("Rotate", Object::Integer(giro));
                    }
                }
                kids.push(Object::Reference(pagina_id));
            }
            None => {
                let mut pagina = Dictionary::new();
                pagina.set("Type", Object::Name(b"Page".to_vec()));
                pagina.set("Parent", Object::Reference(pages_id));
                pagina.set(
                    "MediaBox",
                    Object::Array(vec![
                        real(0.0),
                        real(0.0),
                        real(pagina_doc.largura),
                        real(pagina_doc.altura),
                    ]),
                );
                pagina.set(
                    "CropBox",
                    Object::Array(vec![
                        real(0.0),
                        real(0.0),
                        real(pagina_doc.largura),
                        real(pagina_doc.altura),
                    ]),
                );
                if pagina_doc.rotacao != 0 {
                    pagina.set("Rotate", Object::Integer(pagina_doc.rotacao));
                }
                if let Some((ops, imagens)) = brancas_por_indice.remove(&indice) {
                    let fluxo_id = fluxo_de(doc, ops, textos)?;
                    let recursos = recursos_com(doc, &Dictionary::new(), fontes, &imagens);
                    pagina.set("Resources", Object::Dictionary(recursos));
                    pagina.set("Contents", Object::Reference(fluxo_id));
                }
                let pagina_id = doc.add_object(Object::Dictionary(pagina));
                kids.push(Object::Reference(pagina_id));
            }
        }
        if let Some(novas) = extras_por_indice.get(&indice) {
            for nova in novas {
                kids.push(Object::Reference(*nova));
            }
        }
    }
    let total = kids.len() as i64;
    for kid in &kids {
        if let Object::Reference(id) = kid {
            if let Ok(pagina) = doc.get_object_mut(*id).and_then(|o| o.as_dict_mut()) {
                pagina.set("Parent", Object::Reference(pages_id));
            }
        }
    }
    let pages = doc
        .get_object_mut(pages_id)
        .and_then(|o| o.as_dict_mut())
        .map_err(|_| textos.lista_paginas_ilegivell.to_string())?;
    pages.set("Kids", Object::Array(kids));
    pages.set("Count", Object::Integer(total));
    Ok(())
}

/// Anotações da página reconstruída: as que estão abaixo de um
/// bloco editado descem junto; widget de campo que foi preenchido
/// (ou caixinha marcada) sai, porque o valor já está achatado no
/// desenho e o widget antigo duplicaria/apontaria errado.
fn ajustar_anotacoes(
    doc: &mut Document,
    pagina_id: ObjectId,
    altura_pagina: f64,
    deslocamento: &dyn Fn(f64) -> f64,
    estado: &Estado,
    indice: usize,
) {
    let anotacoes = {
        let Ok(pagina) = doc.get_object(pagina_id).and_then(|o| o.as_dict()) else {
            return;
        };
        let Ok(bruto) = pagina.get(b"Annots") else {
            return;
        };
        match conteudo::resolver(doc, bruto).as_array() {
            Ok(itens) => itens.clone(),
            Err(_) => return,
        }
    };
    let preenchidos: Vec<Retangulo> = estado
        .campos
        .iter()
        .filter(|c| c.pagina == indice && !c.texto.is_empty())
        .map(|c| c.area)
        .chain(
            estado
                .caixinhas
                .iter()
                .filter(|c| c.pagina == indice && c.marcada)
                .map(|c| c.area),
        )
        .collect();
    let mut novas: Vec<Object> = Vec::new();
    for item in anotacoes {
        let dict = conteudo::dicionario(doc, &item);
        let rect = dict
            .get(b"Rect")
            .ok()
            .and_then(|r| conteudo::resolver(doc, r).as_array().ok().cloned())
            .filter(|v| v.len() == 4)
            .map(|v| {
                (
                    conteudo::numero(&v[0]),
                    conteudo::numero(&v[1]),
                    conteudo::numero(&v[2]),
                    conteudo::numero(&v[3]),
                )
            });
        let Some((x1, y1, x2, y2)) = rect else {
            novas.push(item);
            continue;
        };
        // Área na tela (topo-esquerda, coordenadas do conteúdo).
        let area = Retangulo::new(
            x1.min(x2),
            altura_pagina - y1.max(y2),
            (x2 - x1).abs(),
            (y2 - y1).abs(),
        );
        let eh_widget = dict
            .get(b"Subtype")
            .and_then(|o| o.as_name())
            .map(|n| n == b"Widget")
            .unwrap_or(false);
        if eh_widget
            && preenchidos.iter().any(|p| {
                (p.x - area.x).abs() < 6.0
                    && (p.y - area.y).abs() < 6.0
                    && (p.largura - area.largura).abs() < 12.0
            })
        {
            continue;
        }
        let delta = deslocamento(area.y);
        if delta.abs() < 0.5 {
            novas.push(item);
            continue;
        }
        // Desce delta: no PDF (y pra cima), subtrai.
        let novo_rect = Object::Array(vec![real(x1), real(y1 - delta), real(x2), real(y2 - delta)]);
        match &item {
            Object::Reference(id) => {
                if let Ok(alvo) = doc.get_object_mut(*id).and_then(|o| o.as_dict_mut()) {
                    alvo.set("Rect", novo_rect);
                }
                novas.push(item);
            }
            Object::Dictionary(d) => {
                let mut d = d.clone();
                d.set("Rect", novo_rect);
                novas.push(Object::Dictionary(d));
            }
            _ => novas.push(item),
        }
    }
    if let Ok(pagina) = doc.get_object_mut(pagina_id).and_then(|o| o.as_dict_mut()) {
        if novas.is_empty() {
            pagina.remove(b"Annots");
        } else {
            pagina.set("Annots", Object::Array(novas));
        }
    }
}

/// Remove objetos da lista que ninguém mais referencia (nem o
/// trailer, nem outro objeto). Referência em qualquer lugar
/// segura o objeto: na dúvida, fica.
fn remover_orfaos(doc: &mut Document, candidatos: &[ObjectId]) {
    fn referencia(objeto: &Object, alvo: ObjectId, profundidade: usize) -> bool {
        if profundidade > 32 {
            return true;
        }
        match objeto {
            Object::Reference(id) => *id == alvo,
            Object::Array(itens) => itens
                .iter()
                .any(|item| referencia(item, alvo, profundidade + 1)),
            Object::Dictionary(dict) => dict
                .iter()
                .any(|(_, valor)| referencia(valor, alvo, profundidade + 1)),
            Object::Stream(fluxo) => fluxo
                .dict
                .iter()
                .any(|(_, valor)| referencia(valor, alvo, profundidade + 1)),
            _ => false,
        }
    }
    for &candidato in candidatos {
        if doc
            .trailer
            .iter()
            .any(|(_, valor)| referencia(valor, candidato, 0))
        {
            continue;
        }
        let referenciado = doc
            .objects
            .iter()
            .any(|(id, objeto)| *id != candidato && referencia(objeto, candidato, 0));
        if !referenciado {
            doc.objects.remove(&candidato);
        }
    }
}
