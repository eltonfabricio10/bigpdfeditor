//! Parte de `pdf_copia.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::conteudo::Grupo;
use crate::idioma::Textos;
use crate::modelo::{Campo, Imagem};
use lopdf::Document;
use std::collections::{BTreeMap, HashSet};

#[allow(clippy::too_many_arguments)]
pub(super) fn finalizar_pagina(
    doc: &mut Document,
    estado: &Estado,
    indice: usize,
    textos: &Textos,
    fontes: &Fontes,
    relatorio: &mut Relatorio,
    extras: &mut Vec<PaginaExtra>,
    brancas: &mut Vec<PaginaBranca>,
    widgets_removidos: &mut Vec<WidgetRemovido>,
    pagina_id_opt: Option<ObjectId>,
    largura_pag: f64,
    altura_pag: f64,
    recursos: &Dictionary,
    nomes_imagens: Vec<(String, ObjectId)>,
    reconstruir: bool,
    itens_extra: &mut BTreeMap<usize, Vec<(f64, Vec<Operation>)>>,
    tela: Tela,
    mut ops_base: Vec<Operation>,
    editado_info: &[Editado],
) -> Result<(), ErroSalvar> {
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
                Some(pagina_id) => conteudo::caixa_pagina(doc, pagina_id),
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
            widgets_removidos.extend(ajustar_anotacoes(
                doc,
                pagina_id,
                altura_pag,
                &|y| deslocamento_antes(estado, editado_info, y, None),
                estado,
                indice,
            ));
            let ctm = conteudo::ctm_final_ops(&ops_base);
            ops_base.extend(neutralizar_ctm(tela.ops, ctm));
            equilibrar_marcadores_conteudo(&mut ops_base);
            substituir_conteudo(
                doc,
                pagina_id,
                recursos,
                ops_base,
                fontes,
                &nomes_imagens,
                textos,
            )?;
        }
        Some(pagina_id) if !tela.ops.is_empty() || !nomes_imagens.is_empty() => {
            // Preencher simples também achata: widget antigo
            // não fica duplicando o valor do overlay.
            widgets_removidos.extend(ajustar_anotacoes(
                doc,
                pagina_id,
                altura_pag,
                &|y| deslocamento_antes(estado, editado_info, y, None),
                estado,
                indice,
            ));
            anexar_conteudo(
                doc,
                pagina_id,
                recursos,
                tela.ops,
                fontes,
                &nomes_imagens,
                textos,
            )?;
        }
        Some(pagina_id) => {
            // Campo apagado sem overlay nenhum: o widget
            // ainda sai, senão o valor antigo voltava.
            widgets_removidos.extend(ajustar_anotacoes(
                doc,
                pagina_id,
                altura_pag,
                &|y| deslocamento_antes(estado, editado_info, y, None),
                estado,
                indice,
            ));
        }
        None => {
            // Página em branco inserida: bloco editado/caixa
            // de texto redesenha em ops_base — juntar os
            // dois, senão o texto some da cópia calado.
            let ctm = conteudo::ctm_final_ops(&ops_base);
            ops_base.extend(neutralizar_ctm(tela.ops, ctm));
            if !ops_base.is_empty() || !nomes_imagens.is_empty() {
                brancas.push((indice, (ops_base, nomes_imagens)));
            }
        }
    }
    Ok(())
}

/// A reconstrução por grupos pode separar um BDC/BMC do EMC original
/// que o fecha. Deixa o fluxo de marcação balanceado antes de serializar:
/// descarta fechamentos órfãos e fecha escopos ainda abertos no fim.
fn equilibrar_marcadores_conteudo(ops: &mut Vec<Operation>) {
    let mut profundidade = 0usize;
    let mut equilibradas = Vec::with_capacity(ops.len());
    for op in ops.drain(..) {
        match op.operator.as_str() {
            "BDC" | "BMC" => {
                profundidade += 1;
                equilibradas.push(op);
            }
            "EMC" if profundidade > 0 => {
                profundidade -= 1;
                equilibradas.push(op);
            }
            "EMC" => {}
            _ => equilibradas.push(op),
        }
    }
    equilibradas.extend((0..profundidade).map(|_| Operation::new("EMC", vec![])));
    *ops = equilibradas;
}

#[cfg(test)]
mod testes_marcadores_conteudo {
    use super::equilibrar_marcadores_conteudo;
    use lopdf::content::Operation;

    #[test]
    fn descarta_emc_orfao_e_fecha_marcador_aberto() {
        let mut ops = vec![
            Operation::new("BDC", vec![]),
            Operation::new("EMC", vec![]),
            Operation::new("EMC", vec![]),
            Operation::new("BMC", vec![]),
        ];
        equilibrar_marcadores_conteudo(&mut ops);
        assert_eq!(
            ops.iter()
                .map(|op| op.operator.as_str())
                .collect::<Vec<_>>(),
            ["BDC", "EMC", "BMC", "EMC"]
        );
    }
}
