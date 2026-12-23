//! Qual escritor salva a cópia — um caminho por salvamento,
//! nunca os dois misturados no mesmo arquivo:
//!
//! - **PDFium** (`trocar_textos` + `salvar_copia`): só edição
//!   simples de trecho — texto trocado no lugar, mesma
//!   formatação e posição, sem mais nada no estado (sem campo
//!   preenchido, caixinha marcada, imagem, página mexida nem
//!   documento cifrado). A fonte subset original é preservada
//!   byte a byte no objeto; é o caminho de corrigir uma palavra
//!   da tabela mantendo fonte, tamanho, cor e lugar.
//! - **Escritor atual** (`pdf_copia`): todo o resto — preencher
//!   campo/caixinha/data/assinatura, reflow de parágrafo
//!   empurrando o resto, imagem mover/cortar/sombra, página
//!   girar/inserir/apagar, documento cifrado (recifrar com a
//!   mesma senha) e edição simples cuja letra nova não existe
//!   na fonte subset. Nesse último caso o aviso volta pra tela:
//!   a letra sai na fonte equivalente, nunca some em silêncio.
//!
//! Permissão e "nunca sobrescrever o original" valem nos dois:
//! o PDFium recusa o próprio original e aqui a permissão de
//! modificar é conferida antes da troca; o escritor atual já
//! confere as duas coisas por dentro.

use crate::idioma::Idioma;
use crate::modelo::{Estado, Modo};
use crate::pdf_copia::{self, ErroSalvar, OpcoesSalvar, Relatorio};
use crate::pdfium::{self, EdicaoTrecho, ErroTroca};
use std::path::Path;

/// Aviso curto pra tela quando o caminho não foi o ideal.
#[derive(Clone, Debug, PartialEq)]
pub enum AvisoSalvar {
    /// Letra nova fora da fonte subset: saiu na equivalente.
    FonteEquivalente(Vec<char>),
    /// Motor PDFium indisponível: salvou pelo escritor atual.
    MotorIndisponivel,
}

/// Qual caminho um estado tomaria (pra prova e diagnóstico).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaminhoSalvar {
    Pdfium,
    Atual,
}

/// O estado é só edição simples de trecho? Devolve os blocos
/// editados se for; `None` se qualquer outra coisa entrou.
fn edicoes_simples(estado: &Estado) -> Option<Vec<usize>> {
    if !estado.paginas.is_empty()
        || !estado.imagens.is_empty()
        || estado.caixinhas.iter().any(|c| c.marcada)
        || estado
            .campos
            .iter()
            .any(|c| c.texto != c.texto_original || c.deslocamento != (0.0, 0.0))
    {
        return None;
    }
    let editados: Vec<usize> = estado
        .blocos
        .iter()
        .enumerate()
        .filter(|(_, bloco)| bloco.foi_editado())
        .map(|(i, _)| i)
        .collect();
    if editados.is_empty() {
        return None;
    }
    let simples = editados.iter().all(|&i| {
        let bloco = &estado.blocos[i];
        // Só o texto mudou: formatação, trechos de estilo e
        // posição são os originais, e é uma linha só (parágrafo
        // que quebra/empurra é reflow, caminho do escritor atual).
        bloco.texto != bloco.texto_original
            && bloco.formato == bloco.formato_original
            && bloco.trechos == bloco.trechos_originais
            && bloco.deslocamento == (0.0, 0.0)
            && !bloco.texto.trim().is_empty()
            && !bloco.texto.contains('\n')
            && !bloco.texto_original.contains('\n')
    });
    simples.then_some(editados)
}

/// Casa cada bloco editado com o trecho único do PDFium de
/// mesmo texto e área sobreposta. Ambíguo ou sem par: `None`
/// (escritor atual resolve, sem chute).
fn casar_trechos(
    documento: &pdfium::Documento,
    estado: &Estado,
    editados: &[usize],
) -> Option<Vec<EdicaoTrecho>> {
    let mut edicoes = Vec::new();
    let mut paginas: Vec<(usize, Vec<pdfium::Trecho>)> = Vec::new();
    for &i in editados {
        let bloco = &estado.blocos[i];
        if !paginas.iter().any(|(p, _)| *p == bloco.pagina) {
            paginas.push((bloco.pagina, documento.trechos(bloco.pagina).ok()?));
        }
        let trechos = &paginas.iter().find(|(p, _)| *p == bloco.pagina).unwrap().1;
        let candidatos: Vec<&pdfium::Trecho> = trechos
            .iter()
            .filter(|trecho| {
                trecho.texto.trim() == bloco.texto_original.trim()
                    && trecho.area.sobreposicao(&bloco.area)
                        > 0.5 * trecho.area.area().min(bloco.area.area())
            })
            .collect();
        let [trecho] = candidatos.as_slice() else {
            return None;
        };
        edicoes.push(EdicaoTrecho {
            pagina: bloco.pagina,
            indice_objeto: trecho.indice_objeto,
            novo_texto: bloco.texto.clone(),
        });
    }
    Some(edicoes)
}

/// Salva a cópia pelo caminho certo pro estado (ver o topo do
/// módulo). `cifrado` é o que a detecção confirmou na abertura:
/// documento cifrado sempre vai pelo escritor atual, que
/// recifra com a mesma senha/permissões.
pub fn salvar_copia(
    original: &Path,
    destino: &Path,
    estado: &Estado,
    idioma: Idioma,
    opcoes: OpcoesSalvar<'_>,
    cifrado: bool,
) -> Result<(Relatorio, Option<AvisoSalvar>, CaminhoSalvar), ErroSalvar> {
    let modo = opcoes.modo;
    let pelo_atual = |aviso: Option<AvisoSalvar>| {
        pdf_copia::salvar_copia_opcoes(original, destino, estado, idioma, opcoes.clone())
            .map(|relatorio| (relatorio, aviso, CaminhoSalvar::Atual))
    };
    if cifrado || modo != Modo::Editar {
        return pelo_atual(None);
    }
    let Some(editados) = edicoes_simples(estado) else {
        return pelo_atual(None);
    };
    if !pdfium::disponivel() {
        return pelo_atual(Some(AvisoSalvar::MotorIndisponivel));
    }
    let mut documento = match pdfium::Documento::abrir(original, opcoes.senha) {
        Ok(documento) => documento,
        Err(_) => return pelo_atual(Some(AvisoSalvar::MotorIndisponivel)),
    };
    // Permissão manda também aqui: sem modificar, recusa igual
    // ao escritor atual (a tela já barra antes, isto é o cinto).
    if !documento.permissoes().modificar {
        return pelo_atual(None);
    }
    let Some(edicoes) = casar_trechos(&documento, estado, &editados) else {
        return pelo_atual(None);
    };
    match documento.trocar_textos(&edicoes) {
        Ok(()) => {}
        Err(ErroTroca::FaltamCaracteres(faltantes)) => {
            let letras: Vec<char> = faltantes
                .iter()
                .flat_map(|item| item.caracteres.iter().copied())
                .collect();
            return pelo_atual(Some(AvisoSalvar::FonteEquivalente(letras)));
        }
        Err(ErroTroca::Falha(_)) => return pelo_atual(None),
    }
    documento
        .salvar_copia(destino)
        .map_err(ErroSalvar::Mensagem)?;
    let relatorio = Relatorio {
        blocos_editados: edicoes.len(),
        fontes: vec!["pdfium|subset-preservada".to_string()],
        // Assinatura digital não sobrevive a edição nenhuma,
        // nem à troca no lugar: o aviso continua valendo.
        assinatura_digital: tem_assinatura_digital(original),
        ..Relatorio::default()
    };
    Ok((relatorio, None, CaminhoSalvar::Pdfium))
}

/// O original tem campo de assinatura digital (`/FT /Sig`)?
/// Mesma conferência do escritor atual, pra o aviso não sumir
/// quando a cópia sai pelo PDFium.
fn tem_assinatura_digital(original: &Path) -> bool {
    let Ok(doc) = crate::cifrado::carregar_documento_leve(original) else {
        return false;
    };
    doc.get_pages().values().any(|pagina_id| {
        doc.get_object(*pagina_id)
            .and_then(|o| o.as_dict())
            .ok()
            .and_then(|d| d.get(b"Annots").ok())
            .map(|a| crate::conteudo::resolver(&doc, a).clone())
            .and_then(|a| a.as_array().ok().cloned())
            .map(|itens| {
                itens.iter().any(|item| {
                    crate::conteudo::dicionario(&doc, item)
                        .get(b"FT")
                        .and_then(|o| o.as_name())
                        .map(|n| n == b"Sig")
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false)
    })
}
