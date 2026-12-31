//! Parte de `pdf_copia.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::conteudo::Grupo;
use crate::idioma::Textos;
use crate::modelo::{Campo, Imagem};
use lopdf::Document;
use std::collections::{BTreeMap, HashSet};

/// O que o preparo de uma página entrega pras fases seguintes.
pub(super) struct PreparoPagina<'a> {
    pub(super) largura_pag: f64,
    pub(super) altura_pag: f64,
    pub(super) topo_visivel: f64,
    pub(super) fundo_visivel: f64,
    pub(super) recursos: Dictionary,
    pub(super) nomes_imagens: Vec<(String, ObjectId)>,
    pub(super) editados: Vec<usize>,
    pub(super) imagens_originais: Vec<&'a Imagem>,
    pub(super) formas_mexidas: Vec<usize>,
    pub(super) campos_com_valor_antigo: Vec<&'a Campo>,
    pub(super) reconstruir: bool,
    pub(super) grupos: Vec<Grupo>,
    pub(super) areas_limpas_form: Vec<Retangulo>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn preparar_pagina<'a>(
    doc: &mut Document,
    estado: &'a Estado,
    indice: usize,
    pagina_doc: &PaginaDoc,
    pagina_id_opt: Option<ObjectId>,
    textos: &Textos,
    nomes_ocupados: &mut HashSet<String>,
    relatorio: &mut Relatorio,
) -> Result<PreparoPagina<'a>, ErroSalvar> {
    let (largura_pag, altura_pag) = match pagina_id_opt {
        Some(pagina_id) => conteudo::tamanho_pagina(doc, pagina_id),
        None => (pagina_doc.largura, pagina_doc.altura),
    };
    // Limites visíveis em coordenadas do conteúdo: com
    // CropBox deslocado (e Rotate, que não muda o eixo do
    // conteúdo), o reflow estoura no fundo do recorte, não
    // no pé do MediaBox.
    let (topo_visivel, fundo_visivel) = match pagina_id_opt {
        Some(pagina_id) => {
            let caixa = conteudo::caixa_pagina(doc, pagina_id);
            let topo = caixa.media.1 - caixa.crop.3;
            let fundo = caixa.media.1 - caixa.crop.1;
            if fundo > topo + 50.0 {
                (topo, fundo)
            } else {
                (0.0, altura_pag)
            }
        }
        None => (0.0, altura_pag),
    };
    let mut recursos = match pagina_id_opt {
        Some(pagina_id) => conteudo::recursos_pagina(doc, pagina_id),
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
                && (c.texto != c.texto_original
                    || c.deslocamento != (0.0, 0.0)
                    || c.apagado
                    || c.pagina != c.pagina_original)
                && !c.texto_original.is_empty()
        })
        .collect();
    let reconstruir = !editados.is_empty()
        || !imagens_originais.is_empty()
        || !formas_mexidas.is_empty()
        || !campos_com_valor_antigo.is_empty();

    // Grupos do desenho original (parse uma vez por página mexida).
    let mut grupos = if reconstruir {
        // Fluxo ilegível: aborta sem apagar a página calado.
        match pagina_id_opt {
            Some(pagina_id) => conteudo::grupos_da_pagina_resultado(doc, pagina_id)
                .map_err(|_| textos.pagina_ilegivell.to_string())?,
            None => Vec::new(),
        }
    } else {
        Vec::new()
    };

    // Texto editado/apagado que mora dentro de Form
    // XObject: sai do form (clone sem ele), não fica
    // extraível sob cobertura branca. Áreas limpas aqui
    // dispensam a cobertura depois.
    let mut areas_limpas_form: Vec<Retangulo> = Vec::new();
    if reconstruir {
        let areas_limpar: Vec<Retangulo> = editados
            .iter()
            .map(|&i| &estado.blocos[i])
            .filter(|b| b.pagina_original == indice && !b.eh_inserido())
            .map(|b| b.area)
            .chain(campos_com_valor_antigo.iter().map(|c| c.area))
            .collect();
        // Empurrão decidido aqui também: vizinho que mora
        // dentro do Form só desce se o clone do form
        // deslocar os grupos abaixo do corte (Poemas: o
        // delta era decidido e ninguém descia). Mesma
        // decisão da reconstrução (reflow::decidir_empurra).
        let obstaculos: Vec<Retangulo> = grupos
            .iter()
            .filter(|grupo| {
                matches!(
                    grupo.tipo,
                    Tipo::Imagem | Tipo::Caminho | Tipo::Formulario | Tipo::Outro
                )
            })
            .filter_map(|grupo| grupo.area)
            .collect();
        let empurroes: Vec<(Retangulo, f64)> = editados
            .iter()
            .filter(|&&i| {
                estado.blocos[i].pagina_original == indice && estado.blocos[i].pagina == indice
            })
            .map(|&i| {
                let bloco = &estado.blocos[i];
                let linhas = crate::reflow::linhas_bloco_com_margens(bloco, estado.margens);
                let delta = crate::reflow::delta_empurra(
                    estado,
                    i,
                    linhas,
                    (largura_pag, altura_pag),
                    &obstaculos,
                );
                (bloco.area, delta)
            })
            .filter(|(_, delta)| delta.abs() > 0.5)
            .collect();
        if !areas_limpar.is_empty() {
            let mut recursos_antigos_form: Vec<String> = Vec::new();
            for grupo in grupos.iter_mut().filter(|g| g.tipo == Tipo::Formulario) {
                let sobrepoe = grupo
                    .area
                    .map(|a| areas_limpar.iter().any(|alvo| a.sobreposicao(alvo) > 0.5))
                    .unwrap_or(true);
                if !sobrepoe {
                    continue;
                }
                let limpo = limpar_texto_form(
                    doc,
                    &recursos,
                    grupo,
                    &areas_limpar,
                    &empurroes,
                    altura_pag,
                    nomes_ocupados,
                    indice,
                )
                .map_err(|erro| {
                    ErroSalvar::Mensagem(preencher(textos.erro_gerar_copia, &[("erro", &erro)]))
                })?;
                if let Some(limpo) = limpo {
                    if let Some(antigo) = grupo.recurso.clone() {
                        recursos_antigos_form.push(antigo);
                    }
                    for op in grupo.ops.iter_mut() {
                        if op.operator == "Do" {
                            op.operands = vec![Object::Name(limpo.nome_novo.as_bytes().to_vec())];
                        }
                    }
                    grupo.recurso = Some(limpo.nome_novo.clone());
                    nomes_imagens.push((limpo.nome_novo, limpo.id));
                    areas_limpas_form.extend(areas_limpar.iter().copied());
                }
            }
            // Recurso do form antigo que ninguém mais invoca
            // sai dos recursos: senão o texto removido
            // continuava alcançável pelo dicionário.
            for antigo in recursos_antigos_form {
                let ainda_invocado = grupos.iter().any(|g| {
                    g.ops.iter().any(|op| {
                        op.operator == "Do"
                            && op
                                .operands
                                .first()
                                .and_then(|o| o.as_name().ok())
                                .map(|n| n == antigo.as_bytes())
                                .unwrap_or(false)
                    })
                });
                if !ainda_invocado && let Ok(xobjects) = recursos.get(b"XObject") {
                    let mut xobjects = conteudo::dicionario(doc, xobjects);
                    xobjects.remove(antigo.as_bytes());
                    recursos.set("XObject", Object::Dictionary(xobjects));
                }
            }
        }
    }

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
            let mut xobjects = conteudo::dicionario(doc, xobjects);
            for nome in &removidos {
                xobjects.remove(nome.as_bytes());
            }
            recursos.set("XObject", Object::Dictionary(xobjects));
        }
    }

    Ok(PreparoPagina {
        largura_pag,
        altura_pag,
        topo_visivel,
        fundo_visivel,
        recursos,
        nomes_imagens,
        editados,
        imagens_originais,
        formas_mexidas,
        campos_com_valor_antigo,
        reconstruir,
        grupos,
        areas_limpas_form,
    })
}
