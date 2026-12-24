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
use crate::conteudo::{self, Tipo};
use crate::copia_desenho::{Fontes, LinhaDesenho, Tela};
use crate::fonte::FontePronta;
use crate::idioma::{Idioma, preencher};
use crate::modelo::{Estado, Modo, PaginaDoc, Retangulo, girar_retangulo};
use crate::reflow;
use lopdf::content::Operation;
use lopdf::{Dictionary, Object, ObjectId};
use std::collections::BTreeMap;
use std::path::Path;

mod recursos_paginas;
use recursos_paginas::*;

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
    if let (Ok(a), Ok(b)) = (original.canonicalize(), destino.canonicalize())
        && a == b
    {
        return Err(ErroSalvar::Mensagem(textos.copia_nao_original.to_string()));
    }
    if original == destino {
        return Err(ErroSalvar::Mensagem(textos.copia_nao_original.to_string()));
    }
    // Hardlink: caminho diferente, mesmo arquivo — também é o original.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(a), Ok(b)) = (std::fs::metadata(original), std::fs::metadata(destino))
            && a.dev() == b.dev()
            && a.ino() == b.ino()
        {
            return Err(ErroSalvar::Mensagem(textos.copia_nao_original.to_string()));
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
    // Objeto de cada página final: duplicada (mesma origem de
    // novo) ganha clone ANTES de desenhar qualquer edição, senão
    // as duas desenham no mesmo objeto e se misturam na cópia.
    let mut ids_finais: Vec<Option<ObjectId>> = Vec::with_capacity(finais.len());
    {
        let mut vistos: std::collections::HashMap<usize, ObjectId> =
            std::collections::HashMap::new();
        for pagina_doc in &finais {
            match pagina_doc.origem {
                Some(origem) => {
                    let original_id = paginas[&((origem + 1) as u32)];
                    match vistos.entry(origem) {
                        std::collections::hash_map::Entry::Occupied(_) => {
                            ids_finais.push(Some(clonar_pagina(&mut doc, original_id)));
                        }
                        std::collections::hash_map::Entry::Vacant(vaga) => {
                            vaga.insert(original_id);
                            ids_finais.push(Some(original_id));
                        }
                    }
                }
                None => ids_finais.push(None),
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
        let pagina_id_opt = ids_finais[indice];
        let (largura_pag, altura_pag) = match pagina_id_opt {
            Some(pagina_id) => conteudo::tamanho_pagina(&doc, pagina_id),
            None => (pagina_doc.largura, pagina_doc.altura),
        };
        let mut recursos = match pagina_id_opt {
            Some(pagina_id) => conteudo::recursos_pagina(&doc, pagina_id),
            None => Dictionary::new(),
        };
        let mut nomes_imagens: Vec<(String, ObjectId)> = Vec::new();

        // Bloco vale nas duas páginas quando arrastado entre
        // elas: na de origem omite o original e reflui; na de
        // destino só desenha (sem duplicar).
        let blocos_pagina: Vec<(usize, &crate::modelo::Bloco)> = estado
            .blocos
            .iter()
            .enumerate()
            .filter(|(_, b)| b.pagina == indice || b.pagina_original == indice)
            .collect();
        let editados: Vec<usize> = blocos_pagina
            .iter()
            .filter(|(_, b)| b.foi_editado())
            .map(|(i, _)| *i)
            .collect();
        relatorio.blocos_editados += editados
            .iter()
            .filter(|&&i| estado.blocos[i].pagina_original == indice)
            .count();

        let imagens_originais: Vec<&crate::modelo::Imagem> = estado
            .imagens
            .iter()
            .filter(|i| {
                i.original
                    .as_ref()
                    .map(|o| o.pagina == indice)
                    .unwrap_or(false)
            })
            .collect();
        // Linha do documento mexida/apagada também reconstrói:
        // o grupo original sai do fluxo e a forma redesenha
        // no lugar (sem duplicar o traço).
        let formas_mexidas: Vec<usize> = estado
            .formas
            .iter()
            .filter(|f| {
                f.original
                    .as_ref()
                    .map(|o| o.pagina == indice)
                    .unwrap_or(false)
                    && f.original_mexida()
            })
            .filter_map(|f| f.original.as_ref().map(|o| o.ocorrencia))
            .collect();
        // Campo que veio preenchido e mudou: reconstrói pra
        // omitir o valor antigo do fluxo. Só cobrir com
        // branco deixava o texto antigo extraível sob a
        // cobertura — reabrir a cópia duplicava sobreposto.
        let campos_com_valor_antigo: Vec<&crate::modelo::Campo> = estado
            .campos
            .iter()
            .filter(|c| {
                c.pagina_original == indice
                    && c.texto != c.texto_original
                    && !c.texto_original.is_empty()
            })
            .collect();
        let reconstruir = !editados.is_empty()
            || !imagens_originais.is_empty()
            || !formas_mexidas.is_empty()
            || !campos_com_valor_antigo.is_empty();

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
            if !removidos.is_empty()
                && let Ok(xobjects) = recursos.get(b"XObject")
            {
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
                .find(|g| g.tipo == Tipo::Texto && grupo_da_area(g, &bloco.area))
                .and_then(|g| g.recurso.clone());
            let fonte = fontes.para_bloco(&mut doc, &recursos, recurso_original.as_deref(), bloco);
            let linhas = reflow::quebrar_paragrafo_medido(
                &bloco.texto,
                reflow::largura_bloco(bloco),
                &bloco.formato,
                &|t| fonte.largura(t, &bloco.formato),
            );
            // Delta: altura nova (linhas × espaçamento escolhido)
            // menos altura original (linhas originais × simples).
            // Corrigir uma letra sem mudar linhas/espaçamento não
            // empurra; espaçamento maior empurra mesmo sem linha nova.
            let delta = if bloco.pagina == indice && bloco.pagina_original != indice {
                // Chegando de outra página: desenha aqui sem
                // empurrar o conteúdo desta página.
                0.0
            } else {
                // Mesma conta da prévia (reflow::delta_empurra):
                // inserido não empurra, vazio puxa a área,
                // quebra nova empurra uma altura de linha.
                reflow::delta_empurra(bloco, linhas.len())
            };
            let mut fontes_trechos: Vec<((bool, bool), FontePronta)> = Vec::new();
            for trecho in &bloco.trechos {
                let chave = (trecho.negrito, trecho.italico);
                if !fontes_trechos.iter().any(|(c, _)| *c == chave) {
                    let mut formato = bloco.formato.clone();
                    formato.negrito = trecho.negrito;
                    formato.italico = trecho.italico;
                    // Recurso original com o estilo do trecho,
                    // dentro da área do bloco.
                    let recurso_trecho = grupos
                        .iter()
                        .filter(|g| g.tipo == Tipo::Texto && grupo_da_area(g, &bloco.area))
                        .find_map(|g| {
                            let nome = g.recurso.as_deref()?;
                            let original = crate::fonte::analisar_original(&doc, &recursos, nome)?;
                            (original.negrito == trecho.negrito
                                && original.italico == trecho.italico)
                                .then(|| nome.to_string())
                        });
                    let texto_trecho: String = bloco
                        .texto
                        .chars()
                        .skip(trecho.inicio)
                        .take(trecho.fim.saturating_sub(trecho.inicio))
                        .collect();
                    let pronta = fontes.para_trecho(
                        &mut doc,
                        &recursos,
                        recurso_trecho.as_deref(),
                        bloco,
                        &formato,
                        &texto_trecho,
                    );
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
                        .clamp(0.0, (bloco.largura_atual() * 0.8).max(0.0))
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
                        ((bloco.largura_atual() - recuo - largura_total) / 2.0).max(0.0)
                    }
                    crate::modelo::Alinhamento::Direita => {
                        (bloco.largura_atual() - recuo - largura_total).max(0.0)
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
                    let mut formato_desenho = formato.clone();
                    formato_desenho.alinhamento = crate::modelo::Alinhamento::Esquerda;
                    let desenho = LinhaDesenho {
                        x: bloco.area.x + bloco.deslocamento.0 + recuo + dx + desloc_x,
                        y_topo: y_destino,
                        largura: bloco.largura_atual() - recuo - dx - desloc_x,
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
            let mut deslocador = Deslocador::novo();

            for grupo in &grupos {
                // Linha do documento que virou elemento mexido/
                // apagado: o desenho original sai; a forma
                // redesenha por cima no lugar novo.
                if grupo.tipo == Tipo::Caminho && formas_mexidas.contains(&grupo.ordem) {
                    let estruturais = ops_estruturais(grupo);
                    deslocador.registrar(&estruturais);
                    ops_base.extend(estruturais);
                    continue;
                }
                // Valor antigo de campo alterado: sai do fluxo
                // (o novo entra na sobreposição), sem fantasma
                // sob cobertura pra duplicar ao reabrir.
                if grupo.tipo == Tipo::Texto
                    && campos_com_valor_antigo
                        .iter()
                        .any(|campo| grupo_da_area(grupo, &campo.area))
                {
                    let estruturais = ops_estruturais(grupo);
                    deslocador.registrar(&estruturais);
                    ops_base.extend(estruturais);
                    continue;
                }
                // Grupo dentro de um bloco editado: sai (será redesenhado).
                let dono = editado_info.iter().find(|e| {
                    let bloco = &estado.blocos[e.indice];
                    // Caixa inserida não é dona de texto nenhum:
                    // o que está embaixo dela continua na cópia.
                    // Bloco chegando de outra página também não
                    // é dono do texto daqui.
                    !bloco.eh_inserido()
                        && bloco.pagina_original == indice
                        && grupo.tipo == Tipo::Texto
                        && grupo_da_area(grupo, &bloco.area)
                });
                if let Some(info) = dono {
                    if !inseriu_redesenho.contains(&info.indice) {
                        inseriu_redesenho.push(info.indice);
                        // Arrastado pra outra página: aqui só
                        // omite; quem desenha é a página destino.
                        if estado.blocos[info.indice].pagina == indice {
                            let ops = redesenhar(info, &mut fontes, &mut itens_extra);
                            let ctm = conteudo::ctm_final_ops(&ops_base);
                            ops_base.extend(neutralizar_ctm(ops, ctm));
                        }
                    }
                    let estruturais = ops_estruturais(grupo);
                    deslocador.registrar(&estruturais);
                    ops_base.extend(estruturais);
                    continue;
                }

                // Imagem original com ação do usuário.
                if grupo.tipo == Tipo::Imagem
                    && let Some(imagem) = acoes_imagem.get(&grupo.ordem)
                {
                    imagens_tratadas.push(grupo.ordem);
                    relatorio.imagens_originais += 1;
                    if imagem.apagada || imagem.pagina != indice {
                        // Apagada ou arrastada pra outra página:
                        // some a invocação aqui; quem desenha é
                        // a página destino (sem cópia).
                        let estruturais = ops_estruturais(grupo);
                        deslocador.registrar(&estruturais);
                        ops_base.extend(estruturais);
                        continue;
                    }
                    // Ops do grupo vivem no espaço do usuário
                    // dele (flip/escala do Skia); pra mover em
                    // coordenadas da página, neutraliza a CTM
                    // do grupo antes de transformar.
                    let mut ops = neutralizar_ctm(grupo.ops.clone(), grupo.ctm);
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
                    if let Some(area_original) = grupo.area
                        && ((alvo.x - area_original.x).abs() > 0.5
                            || (alvo.y - area_original.y).abs() > 0.5
                            || (alvo.largura - area_original.largura).abs() > 0.5
                            || (alvo.altura - area_original.altura).abs() > 0.5
                            || ((imagem.rotacao % 360) + 360) % 360 != 0)
                    {
                        ops = transformar_ops(ops, area_original, alvo, altura_pag, imagem.rotacao);
                    }
                    ops_imagens_por_cima.extend(ops);
                    let estruturais = ops_estruturais(grupo);
                    deslocador.registrar(&estruturais);
                    ops_base.extend(estruturais);
                    continue;
                }

                // Conteúdo abaixo de bloco editado: desloca junto,
                // seja texto, linha, tabela, desenho ou imagem.
                let desloc = grupo
                    .area
                    .map(|a| deslocamento_antes(a.y, None))
                    .unwrap_or(0.0);
                if grupo.area.is_none() {
                    deslocador.registrar(&grupo.ops);
                    ops_base.extend(grupo.ops.iter().cloned());
                    continue;
                }
                let area = grupo.area.unwrap();
                // Recorte da imagem original mexida/apagada:
                // não pode continuar recortando no lugar velho.
                if grupo.tipo == Tipo::Recorte
                    && acoes_imagem.values().any(|imagem| {
                        imagem.original.as_ref().is_some_and(|orig| {
                            (orig.area.x - area.x).abs() < 1.0
                                && (orig.area.y - area.y).abs() < 1.0
                                && (orig.area.largura - area.largura).abs() < 1.0
                                && (orig.area.altura - area.altura).abs() < 1.0
                        }) && (imagem.apagada
                            || imagem.pagina != indice
                            || imagem
                                .original
                                .as_ref()
                                .is_some_and(|orig| imagem.area != orig.area))
                    })
                {
                    let estruturais = ops_estruturais(grupo);
                    deslocador.registrar(&estruturais);
                    ops_base.extend(estruturais);
                    continue;
                }
                // Moldura (imagem/recorte) que contém o bloco
                // editado estica junto com o crescimento dele,
                // senão o texto novo vaza pra fora da moldura.
                let delta_dentro: f64 = if matches!(grupo.tipo, Tipo::Imagem | Tipo::Recorte) {
                    editado_info
                        .iter()
                        .filter(|e| {
                            let bloco = &estado.blocos[e.indice];
                            bloco.pagina_original == indice
                                && bloco.area.x >= area.x - 4.0
                                && bloco.area.direita() <= area.direita() + 4.0
                                && bloco.area.y >= area.y - 4.0
                                && bloco.area.baixo() <= area.baixo() + 4.0
                        })
                        .map(|e| e.delta)
                        .sum()
                } else {
                    0.0
                };
                if delta_dentro.abs() > 0.5 && grupo.tipo == Tipo::Recorte {
                    let fator = (area.altura + delta_dentro) / area.altura.max(0.01);
                    let ops: Vec<Operation> = grupo
                        .ops
                        .iter()
                        .map(|op| {
                            let mut op = op.clone();
                            if op.operator == "re"
                                && let Some(h) = op.operands.get_mut(3)
                            {
                                let valor = match h {
                                    Object::Integer(n) => *n as f64,
                                    Object::Real(n) => *n,
                                    _ => 0.0,
                                };
                                *h = Object::Real(valor * fator);
                            }
                            op
                        })
                        .collect();
                    deslocador.ajustar(desloc, &mut ops_base);
                    deslocador.registrar(&ops);
                    ops_base.extend(ops);
                    continue;
                }
                if delta_dentro.abs() > 0.5 && grupo.tipo == Tipo::Imagem {
                    // Escala o cm da invocação no espaço do
                    // usuário dela (flip/escala do Skia): altura
                    // cresce pelo delta e a origem desce junto.
                    // transformar_ops assume coordenadas da
                    // página e encolhia a moldura.
                    let fator = (area.altura + delta_dentro) / area.altura.max(0.01);
                    let mut ops = grupo.ops.clone();
                    for op in ops.iter_mut() {
                        if op.operator == "cm" && op.operands.len() == 6 {
                            let numero = |o: &Object| match o {
                                Object::Integer(n) => *n as f64,
                                Object::Real(n) => *n,
                                _ => 0.0,
                            };
                            let d = numero(&op.operands[3]);
                            let f = numero(&op.operands[5]);
                            // Passo do usuário derivado do cm
                            // da imagem (o passo do grupo já é
                            // o de depois desse cm).
                            let passo_y = d / -area.altura.max(0.01);
                            op.operands[3] = Object::Real(d * fator);
                            op.operands[5] = Object::Real(f + passo_y * delta_dentro);
                            break;
                        }
                    }
                    deslocador.ajustar(desloc, &mut ops_base);
                    deslocador.registrar(&ops);
                    ops_base.extend(ops);
                    continue;
                }
                let y_deslocado = area.y + desloc;
                let (pagina_extra, y_destino) = destino_item(y_deslocado, area.altura, altura_pag);
                // Grupo que já nasceu passando do limite
                // (recorte da folha inteira do Skia) e não foi
                // empurrado fica onde está — mandar pra página
                // extra criava página em branco no fim.
                if pagina_extra == 0 || desloc.abs() <= 0.5 {
                    deslocador.ajustar(desloc, &mut ops_base);
                    deslocador.registrar(&grupo.ops);
                    ops_base.extend(grupo.ops.iter().cloned());
                } else {
                    let dy = y_destino - area.y;
                    itens_extra
                        .entry(pagina_extra)
                        .or_default()
                        .push((y_deslocado, grupo.ops_deslocadas(dy)));
                    let estruturais = ops_estruturais(grupo);
                    deslocador.registrar(&estruturais);
                    ops_base.extend(estruturais);
                }
            }
            deslocador.ajustar(0.0, &mut ops_base);
            let ctm = conteudo::ctm_final_ops(&ops_base);
            ops_base.extend(neutralizar_ctm(ops_imagens_por_cima, ctm));
            // Bloco editado sem grupo correspondente (ex. texto não
            // detectado no fluxo): cobre e redesenha por cima.
            for info in &editado_info {
                if !inseriu_redesenho.contains(&info.indice) {
                    let bloco = &estado.blocos[info.indice];
                    if !bloco.eh_inserido() && bloco.pagina_original == indice {
                        let mut cobertura = Tela::new(altura_pag);
                        cobertura.cobrir(bloco.area);
                        let ctm = conteudo::ctm_final_ops(&ops_base);
                        ops_base.extend(neutralizar_ctm(cobertura.ops, ctm));
                    }
                    if bloco.pagina == indice {
                        let ops = redesenhar(info, &mut fontes, &mut itens_extra);
                        let ctm = conteudo::ctm_final_ops(&ops_base);
                        ops_base.extend(neutralizar_ctm(ops, ctm));
                    }
                }
            }
            // Imagem original não encontrada no fluxo: reserva antiga
            // (cobrir + raster, quando há pixels).
            for imagem in &imagens_originais {
                if imagem.pagina != indice {
                    continue;
                }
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
            c.pagina_original == indice
                && c.texto != c.texto_original
                && !c.texto_original.is_empty()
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
            // Texto arrastado sai na posição nova; a linha
            // impressa do formulário fica onde estava. Em
            // outra página, sem refluxo da origem.
            let desloc_campo = if campo.pagina == campo.pagina_original {
                desloc_overlay(campo.area.y)
            } else {
                0.0
            };
            let y = campo.area.y + campo.deslocamento.1 + desloc_campo;
            // Texto longo encolhe até caber na linha (sem vazar da
            // margem); quebras de linha viram espaço no campo.
            let texto_limpo = campo.texto.replace(['\n', '\r', '\t'], " ");
            let mut formato = campo.formato.clone();
            let largura_texto = fonte.largura(&texto_limpo, &formato);
            if largura_texto > campo.area.largura && largura_texto > 0.0 {
                formato.tamanho = (formato.tamanho * campo.area.largura / largura_texto).max(6.0);
            }
            let (x, largura, texto, formato) = (
                campo.area.x + campo.deslocamento.0,
                campo.area.largura,
                texto_limpo,
                formato,
            );
            // Base assentada na linha impressa, igual à tela:
            // o topo que o desenho espera é base - 0,9*tamanho.
            let y_topo_campo = campo.base_texto() + desloc_campo - campo.formato.tamanho * 0.9;
            rotear(
                y,
                campo.area.altura,
                &|t: &mut Tela, y_destino: f64| {
                    t.texto(&LinhaDesenho {
                        x,
                        y_topo: y_destino + (y_topo_campo - y),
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
        // --- Caixinhas: número digitado ou X ---
        for caixa in estado
            .caixinhas
            .iter()
            .filter(|c| c.pagina == indice && !c.texto.is_empty())
        {
            let formato = crate::modelo::Formatacao {
                tamanho: caixa.area.altura * 1.1,
                cor: crate::modelo::Cor::AZUL_CANETA,
                alinhamento: crate::modelo::Alinhamento::Centro,
                negrito: true,
                ..Default::default()
            };
            let fonte = fontes.para_campo(&mut doc, &formato, &caixa.texto);
            let y = caixa.area.y + desloc_overlay(caixa.area.y);
            let area = caixa.area;
            let texto = caixa.texto.clone();
            rotear(
                y,
                area.altura,
                &|t: &mut Tela, y_destino: f64| {
                    t.texto(&LinhaDesenho {
                        x: area.x - 6.0,
                        y_topo: y_destino,
                        largura: area.largura + 12.0,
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
        for caixa in estado
            .caixinhas
            .iter()
            .filter(|c| c.pagina == indice && c.marcada)
        {
            let y = caixa.area.y + desloc_overlay(caixa.area.y);
            let area = caixa.area;
            let largura_vao = caixa.largura_vao;
            rotear(
                y,
                area.altura,
                &|t: &mut Tela, y_destino: f64| {
                    let a = Retangulo::new(area.x, y_destino, area.largura, area.altura);
                    let cor = crate::modelo::Cor::AZUL_CANETA;
                    // Mesmo X quadrado da tela.
                    let (x_area, espessura) = crate::modelo::area_x_caixinha(a, largura_vao);
                    t.linha(
                        x_area.x,
                        x_area.y,
                        x_area.direita(),
                        x_area.baixo(),
                        cor,
                        espessura,
                    );
                    t.linha(
                        x_area.x,
                        x_area.baixo(),
                        x_area.direita(),
                        x_area.y,
                        cor,
                        espessura,
                    );
                },
                &mut tela,
                &mut itens_extra,
            );
        }
        // Cobertura do original (inline) na página de
        // origem, mesmo com a imagem em outra página.
        for imagem in estado
            .imagens
            .iter()
            .filter(|i| i.cobrir_pagina.map(|p| p == indice).unwrap_or(false) && i.pagina != indice)
        {
            if let Some(original_area) = imagem.cobrir_original
                && (!imagem.rgba.is_empty() || imagem.apagada)
            {
                tela.cobrir(original_area.deslocado(0.0, desloc_overlay(original_area.y)));
            }
        }
        // --- Imagens novas (assinatura, inseridas) e original
        // arrastada de outra página (desenha aqui, uma vez) ---
        for (n, imagem) in estado
            .imagens
            .iter()
            .filter(|i| {
                i.pagina == indice
                    && (i.original.is_none()
                        || i.original
                            .as_ref()
                            .map(|o| o.pagina != indice)
                            .unwrap_or(false))
            })
            .enumerate()
        {
            if let Some(original_area) = imagem.cobrir_original
                && imagem.cobrir_pagina.map(|p| p == indice).unwrap_or(true)
            {
                tela.cobrir(original_area.deslocado(0.0, desloc_overlay(original_area.y)));
            }
            if imagem.apagada {
                continue;
            }
            let nome = nome_livre(&mut nomes_ocupados, &format!("BPEIMG{indice}_{n}"));
            // Sem pixels (original de outra página): reaproveita
            // o objeto XObject da página de origem, registrado
            // nos recursos desta — mover, não duplicar nem sumir.
            let id = match adicionar_imagem(&mut doc, imagem) {
                Some(id) => id,
                None => {
                    let Some(original) = &imagem.original else {
                        continue;
                    };
                    if original.recurso.is_empty() {
                        continue;
                    }
                    let Some(origem_doc) = finais.get(original.pagina).and_then(|p| p.origem)
                    else {
                        continue;
                    };
                    let Some(origem_id) = paginas.get(&((origem_doc + 1) as u32)) else {
                        continue;
                    };
                    let recursos_origem = conteudo::recursos_pagina(&doc, *origem_id);
                    let Ok(xobjects) = recursos_origem.get(b"XObject") else {
                        continue;
                    };
                    let xobjects = conteudo::dicionario(&doc, xobjects);
                    let Ok(Object::Reference(id)) = xobjects.get(original.recurso.as_bytes())
                    else {
                        continue;
                    };
                    *id
                }
            };
            nomes_imagens.push((nome.clone(), id));
            let area = imagem.area.deslocado(0.0, desloc_overlay(imagem.area.y));
            let rotacao = imagem.rotacao;
            let sombra = (
                imagem.sombra,
                imagem.sombra_deslocamento(),
                imagem.sombra_suavidade,
            );
            let y = area.y;
            rotear(
                y,
                area.altura,
                &|t: &mut Tela, y_destino: f64| {
                    let destino = Retangulo::new(area.x, y_destino, area.largura, area.altura);
                    t.sombra(destino, sombra.0, sombra.1.0, sombra.1.1, sombra.2);
                    t.imagem_rotacionada(&nome, destino, rotacao)
                },
                &mut tela,
                &mut itens_extra,
            );
        }

        // --- Formas do usuário ---
        for forma in estado
            .formas
            .iter()
            .filter(|f| f.pagina == indice && !f.apagada)
            // Linha do documento ainda no lugar já está no
            // fluxo original: redesenhar duplicaria o traço.
            .filter(|f| f.original.is_none() || f.original_mexida())
        {
            let forma = forma.clone();
            let y = forma.area.y + desloc_overlay(forma.area.y);
            rotear(
                y,
                forma.area.altura,
                &|t: &mut Tela, y_destino: f64| {
                    let mut destino = forma.clone();
                    destino.area.y = y_destino;
                    t.forma(&destino);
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
                let ctm = conteudo::ctm_final_ops(&ops_base);
                ops_base.extend(neutralizar_ctm(tela.ops, ctm));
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
            &mut doc,
            &paginas,
            &finais,
            &ids_finais,
            extras,
            brancas,
            &fontes,
            textos,
        )?;
    }
    relatorio.fontes = fontes.descricoes.clone();

    remover_orfaos(&mut doc, &fluxos_antigos);

    // Recifra por último, com a mesma chave/dicionário do
    // original: mesma senha (usuário e dono) e mesmas permissões.
    // Sem senha só chegou aqui por escolha explícita conferida.
    if let Some(protecao) = &protecao_original
        && opcoes.protecao == EscolhaProtecao::RecifrarMesmaSenha
    {
        cifrado::recifrar(&mut doc, protecao)?;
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
