//! Parte de `pdf_copia.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::conteudo::Grupo;
use crate::idioma::Textos;
use crate::modelo::{Campo, Imagem};
use lopdf::Document;
use std::collections::{BTreeMap, HashSet};

#[allow(clippy::too_many_arguments)]
pub(super) fn desenhar_overlay(
    doc: &mut Document,
    estado: &Estado,
    indice: usize,
    finais: &[PaginaDoc],
    paginas: &BTreeMap<u32, ObjectId>,
    fontes: &mut Fontes,
    nomes_ocupados: &mut HashSet<String>,
    relatorio: &mut Relatorio,
    altura_pag: f64,
    topo_visivel: f64,
    fundo_visivel: f64,
    nomes_imagens: &mut Vec<(String, ObjectId)>,
    areas_limpas_form: &[Retangulo],
    itens_extra: &mut BTreeMap<usize, Vec<(f64, Vec<Operation>)>>,
    tela: &mut Tela,
    editado_info: &[Editado],
) {
    let desloc_overlay = |y: f64| deslocamento_antes(estado, editado_info, y, None);
    // Tela de destino pra sobreposição (base ou extra).
    let rotear = |y: f64,
                  altura_item: f64,
                  desenhar: &dyn Fn(&mut Tela, f64),
                  tela: &mut Tela,
                  itens_extra: &mut BTreeMap<usize, Vec<(f64, Vec<Operation>)>>| {
        let (pagina_extra, y_destino) =
            destino_item(y, altura_item, topo_visivel, fundo_visivel, 0.0);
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

    // Campo mudado que veio preenchido cobre o valor
    // original; campo excluído inteiro cobre a área mesmo
    // vazio (linha/retângulo/widget não viram fantasma).
    for campo in estado.campos.iter().filter(|c| {
        c.pagina_original == indice
            && (c.apagado
                || ((c.texto != c.texto_original || c.deslocamento != (0.0, 0.0))
                    && !c.texto_original.is_empty()))
            && !areas_limpas_form.contains(&c.area)
    }) {
        let y = campo.area.y + desloc_overlay(campo.area.y);
        let area = campo.area;
        rotear(
            y,
            area.altura,
            &|t: &mut Tela, y_destino: f64| {
                t.cobrir(Retangulo::new(area.x, y_destino, area.largura, area.altura));
            },
            tela,
            itens_extra,
        );
    }
    // --- Preencher: campos ---
    for campo in estado.campos.iter().filter(|c| {
        c.pagina == indice
            && !c.texto.is_empty()
            // Valor já desenhado na página e intacto: desenhar
            // de novo duplicava (cópia reaberta e salva).
            && !(c.valor_no_fluxo
                && c.texto == c.texto_original
                && c.deslocamento == (0.0, 0.0)
                && c.pagina == c.pagina_original)
    }) {
        relatorio.campos_preenchidos += 1;
        let fonte = fontes.para_campo(doc, &campo.formato, &campo.texto);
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
        // margem); quebras de linha viram espaço no campo. Mesma
        // conta da tela (`tamanho_campo_cabendo`).
        let texto_limpo = campo.texto.replace(['\n', '\r', '\t'], " ");
        let largura_texto = fonte.largura(&texto_limpo, &campo.formato);
        let formato =
            crate::modelo::tamanho_campo_cabendo(&campo.formato, campo.area.largura, largura_texto);
        // Mesmo respiro de 2 pt da tela: a cópia desenhava
        // colada na borda esquerda.
        let (x, largura, texto, formato) = (
            campo.area_texto().x + crate::modelo::RESPIRO_CAMPO,
            campo.area.largura,
            texto_limpo,
            formato,
        );
        // Base assentada na linha impressa, igual à tela e
        // independente do tamanho (inclusive encolhido pra
        // caber na largura): topo = base - 0,9*tamanho final.
        let y_topo_campo = campo.base_texto() + desloc_campo - formato.tamanho * 0.75;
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
                    elevacao: 0.0,
                    tamanho_base: 0.0,
                })
            },
            tela,
            itens_extra,
        );
    }
    // --- Caixinhas: número digitado ou X ---
    for caixa in estado
        .caixinhas
        .iter()
        .filter(|c| c.pagina == indice && !c.texto.is_empty() && c.texto != c.texto_original)
    {
        let formato = crate::modelo::Formatacao {
            tamanho: caixa.area.altura * 1.1,
            cor: crate::modelo::Cor::AZUL_CANETA,
            alinhamento: crate::modelo::Alinhamento::Centro,
            negrito: true,
            ..Default::default()
        };
        let fonte = fontes.para_campo(doc, &formato, &caixa.texto);
        let y = caixa.area.y + desloc_overlay(caixa.area.y);
        let area = caixa.area;
        let texto = caixa.texto.clone();
        rotear(
            y,
            area.altura,
            &|t: &mut Tela, y_destino: f64| {
                // Base do número em 0,88 da altura da caixinha,
                // igual à tela (antes saía em 0,825 — um pouco
                // mais alto no arquivo do que na tela).
                t.texto(&LinhaDesenho {
                    x: area.x - 6.0,
                    y_topo: y_destino + area.altura * 0.88 - formato.tamanho * 0.75,
                    largura: area.largura + 12.0,
                    linha: &texto,
                    formato: &formato,
                    fonte: &fonte,
                    ultima: true,
                    elevacao: 0.0,
                    tamanho_base: 0.0,
                })
            },
            tela,
            itens_extra,
        );
    }
    // Desmarcou X que já estava desenhado: cobre só a área
    // do X (colchetes ficam).
    for caixa in estado.caixinhas.iter().filter(|c| {
        c.pagina == indice
            && ((c.marcada_original && !c.marcada && c.texto.is_empty())
                || (!c.texto_original.is_empty() && c.texto != c.texto_original))
    }) {
        let y = caixa.area.y + desloc_overlay(caixa.area.y);
        let area = caixa.area;
        let largura_vao = caixa.largura_vao;
        rotear(
            y,
            area.altura,
            &|t: &mut Tela, y_destino: f64| {
                let a = Retangulo::new(area.x, y_destino, area.largura, area.altura);
                let (x_area, _) = crate::modelo::area_x_caixinha(a, largura_vao);
                t.cobrir(x_area.expandido(1.0));
            },
            tela,
            itens_extra,
        );
    }
    for caixa in estado
        .caixinhas
        .iter()
        .filter(|c| c.pagina == indice && c.marcada && !c.marcada_original)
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
            tela,
            itens_extra,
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
            tela.cobrir_perto(original_area.deslocado(0.0, desloc_overlay(original_area.y)));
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
            tela.cobrir_perto(original_area.deslocado(0.0, desloc_overlay(original_area.y)));
        }
        if imagem.apagada {
            continue;
        }
        let nome = nome_livre(nomes_ocupados, &format!("BPEIMG{indice}_{n}"));
        // Sem pixels (original de outra página): reaproveita
        // o objeto XObject da página de origem, registrado
        // nos recursos desta — mover, não duplicar nem sumir.
        let id = match adicionar_imagem(doc, imagem) {
            Some(id) => id,
            None => {
                let Some(original) = &imagem.original else {
                    continue;
                };
                if original.recurso.is_empty() {
                    continue;
                }
                let Some(origem_doc) = finais.get(original.pagina).and_then(|p| p.origem) else {
                    continue;
                };
                let Some(origem_id) = paginas.get(&((origem_doc + 1) as u32)) else {
                    continue;
                };
                let recursos_origem = conteudo::recursos_pagina(doc, *origem_id);
                let Ok(xobjects) = recursos_origem.get(b"XObject") else {
                    continue;
                };
                let xobjects = conteudo::dicionario(doc, xobjects);
                let Ok(Object::Reference(id)) = xobjects.get(original.recurso.as_bytes()) else {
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
            tela,
            itens_extra,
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
            tela,
            itens_extra,
        );
    }
}
