//! Salvar a cópia achatada, sem tocar o original.
//!
//! Como funciona:
//! - Preencher: desenha por cima (texto nas linhas, X, assinatura/
//!   imagem) num fluxo novo, achatado.
//! - Editar: reconstrói o fluxo de conteúdo da página. O parágrafo
//!   editado sai e é redesenhado requebrado na margem; o
//!   conteúdo abaixo só é deslocado pelo crescimento/
//!   encolhimento quando o terreno é seguro (coluna única
//!   empilhada, sem obstáculo — `reflow::delta_empurra`), e o
//!   que estoura o pé da folha continua em página nova.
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
use std::path::Path;

mod marcador;
use marcador::*;
mod pagina_preparo;
use pagina_preparo::*;
mod pagina_reconstruir;
use pagina_reconstruir::*;
mod pagina_overlay;
use pagina_overlay::*;
mod pagina_finalizar;
use pagina_finalizar::*;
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

/// Pra onde vai um item deslocado: (página extra 0=base, y no
/// topo). `topo`/`fundo` são os limites VISÍVEIS da folha em
/// coordenadas do conteúdo (CropBox deslocado: o fundo visível
/// não é o pé do MediaBox — item empurrado pra faixa recortada
/// sumia da folha exibida sem ir pra página extra). Na página
/// extra, que herda CropBox+Rotate, o item nasce em
/// `topo + margem`, dentro da área visível dela.
fn destino_item(
    y_deslocado: f64,
    altura_item: f64,
    topo: f64,
    fundo: f64,
    margem_baixo: f64,
) -> (usize, f64) {
    let topo_extra = topo + MARGEM_TOPO_EXTRA;
    if !y_deslocado.is_finite() || !altura_item.is_finite() {
        return (0, topo_extra);
    }
    let limite = fundo - margem_baixo;
    if y_deslocado + altura_item <= limite {
        return (0, y_deslocado);
    }
    let utilizavel = (limite - topo_extra).max(50.0);
    let excesso = (y_deslocado - limite).max(0.0);
    // Teto: coordenada absurda não vira bilhões de páginas.
    let mut pagina = (1 + (excesso / utilizavel).floor() as usize).min(201);
    let mut y = topo_extra + excesso % utilizavel;
    if y + altura_item > limite && altura_item <= utilizavel {
        pagina += 1;
        y = topo_extra;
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
            || !estado.formas.is_empty()
            || !estado.imagens.is_empty()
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
    // Cor de fundo das coberturas (foto original mexida, bloco
    // editado sem grupo no fluxo): mesma amostragem da tela,
    // sobre a página original renderizada pelo PDFium. Sem o
    // motor, as coberturas seguem brancas, como sempre foram.
    let fundos = crate::cor_fundo::carregar(original, opcoes.senha, &finais, estado);
    // Assinatura digital no original: avisa no relatório.
    let assinatura_digital = tem_assinatura_digital(&doc, &paginas);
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
    // Widgets de campo achatado, pra limpar o valor do
    // AcroForm no fim (senão duplicava: overlay + /V).
    let mut widgets_removidos: Vec<WidgetRemovido> = Vec::new();

    for (indice, pagina_doc) in finais.iter().enumerate() {
        if let Some(progresso) = &opcoes.progresso {
            progresso(indice, total_final);
        }
        let pagina_id_opt = ids_finais[indice];
        let PreparoPagina {
            largura_pag,
            altura_pag,
            topo_visivel,
            fundo_visivel,
            recursos,
            mut nomes_imagens,
            editados,
            imagens_originais,
            formas_mexidas,
            campos_com_valor_antigo,
            reconstruir,
            grupos,
            areas_limpas_form,
        } = preparar_pagina(
            &mut doc,
            estado,
            indice,
            pagina_doc,
            pagina_id_opt,
            textos,
            &mut nomes_ocupados,
            &mut relatorio,
        )?;
        let Reconstruido {
            mut itens_extra,
            mut tela,
            ops_base,
            editado_info,
        } = reconstruir_pagina(
            &mut doc,
            estado,
            indice,
            &mut fontes,
            &mut nomes_ocupados,
            &mut relatorio,
            largura_pag,
            altura_pag,
            topo_visivel,
            fundo_visivel,
            &recursos,
            &mut nomes_imagens,
            &editados,
            &imagens_originais,
            &formas_mexidas,
            &campos_com_valor_antigo,
            reconstruir,
            &grupos,
            &areas_limpas_form,
            &fundos,
        );
        desenhar_overlay(
            &mut doc,
            estado,
            indice,
            &finais,
            &paginas,
            &mut fontes,
            &mut nomes_ocupados,
            &mut relatorio,
            altura_pag,
            topo_visivel,
            fundo_visivel,
            &mut nomes_imagens,
            &areas_limpas_form,
            &mut itens_extra,
            &mut tela,
            &editado_info,
        );
        finalizar_pagina(
            &mut doc,
            estado,
            indice,
            textos,
            &fontes,
            &mut relatorio,
            &mut extras,
            &mut brancas,
            &mut widgets_removidos,
            pagina_id_opt,
            largura_pag,
            altura_pag,
            &recursos,
            nomes_imagens,
            reconstruir,
            &mut itens_extra,
            tela,
            ops_base,
            &editado_info,
        )?;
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

    // Valor achatado não sobra no AcroForm/XFA/AP, e página
    // excluída (ou fluxo antigo de página reconstruída, imagem
    // apagada) não deixa órfão recuperável na cópia: coleta
    // tudo que ficou inalcançável, preservando o compartilhado.
    achatar_campos_removidos(&mut doc, &widgets_removidos);
    let sobreviventes: std::collections::HashSet<ObjectId> =
        doc.get_pages().values().copied().collect();
    let excluidas: Vec<ObjectId> = paginas
        .values()
        .copied()
        .filter(|id| !sobreviventes.contains(id))
        .collect();
    coletar_lixo(&mut doc, &excluidas);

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
    // Temporário único reservado com create_new: symlink
    // plantado com nome previsível não desvia a cópia.
    let modo = {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(destino)
                .map(|m| m.permissions().mode() & 0o777)
                .unwrap_or(0o600)
        }
        #[cfg(not(unix))]
        {
            0o600
        }
    };
    let (temporario, mut arquivo) =
        crate::arquivo::temporario_unico(&pasta_destino, "bigpdfeditor-copia", modo).map_err(
            |e| {
                ErroSalvar::Mensagem(preencher(
                    textos.nao_consegui_salvar_copia,
                    &[("erro", &e.to_string())],
                ))
            },
        )?;
    let resultado = doc
        .save_to(&mut arquivo)
        .map_err(std::io::Error::other)
        .and_then(|_| arquivo.sync_all())
        .and_then(|_| {
            drop(arquivo);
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
