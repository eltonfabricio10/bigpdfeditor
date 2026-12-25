//! Parte de `editores.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

pub(in super::super::super) fn posicionar_editores(app: &Compartilhado, widgets: &Tela) {
    // Fotografia e solta o borrow antes de mexer em widget
    // (sinal reentrante com borrow segurado derrubava o app).
    // Não esconder o editor em uso: esconder derruba o foco e a
    // digitação seguinte (Enter, próxima palavra) cai no vazio.
    pub(in super::super::super) enum Foto {
        Campo {
            pos: (i32, i32, i32, i32),
            texto: String,
            css: String,
            tamanho_px: f64,
            alinhamento: f32,
        },
        Bloco {
            pos: (i32, i32, i32, i32),
            texto: String,
            css: String,
            tamanho_px: f64,
            recuo_px: i32,
            justificacao: gtk4::Justification,
            trechos: Vec<TrechoEstilo>,
        },
        Nenhum,
    }
    let foto = {
        let a = app.borrow();
        let (ox, oy) = origem_visual(app, widgets);
        match a.selecao {
            Selecao::Campo(i) if a.editando_campo => match a.estado.campos.get(i) {
                Some(campo) => {
                    let area = campo
                        .area_texto()
                        .deslocado(0.0, deslocamento_em(&a, campo.pagina, campo.area.y));
                    // Linha de base igual digitando e depois de
                    // sair: o desenho final põe a base em
                    // campo.y + 0,9*tamanho; o Entry centra o
                    // texto na caixa, então a caixa do editor é
                    // a altura da linha, deslocada pra base cair
                    // no mesmo lugar (sem pulo ao sair).
                    let formato = campo.formato.clone();
                    // Altura da linha do campo, nada vazando
                    // abaixo da linha do formulário; base do
                    // texto no mesmo lugar digitando e depois.
                    // Caixa do editor EXATAMENTE na área
                    // reconhecida (borda alinhada ao fundo
                    // azul). Quem sobe é o texto dentro dela,
                    // via padding-bottom no CSS — deslocar a
                    // caixa inteira deixava a borda fora do
                    // fundo (foto do Elton).
                    let _ = &formato;
                    Foto::Campo {
                        pos: posicao_editor(a.origem_pagina(campo.pagina), (ox, oy), area, a.zoom),
                        texto: campo.texto.clone(),
                        css: css_editor(
                            &campo.formato,
                            a.zoom,
                            None,
                            // -2px: o Entry assenta o glifo 2px
                            // abaixo do desenho final (medido
                            // em screenshot, digitando x final).
                            campo.base_texto()
                                - (campo.area_texto().y + campo.formato.tamanho * 0.9)
                                - 2.0 / a.zoom,
                        ),
                        tamanho_px: (campo.formato.tamanho * a.zoom).max(1.0),
                        alinhamento: match campo.formato.alinhamento {
                            Alinhamento::Centro => 0.5,
                            Alinhamento::Direita => 1.0,
                            _ => 0.0,
                        },
                    }
                }
                None => Foto::Nenhum,
            },
            Selecao::Bloco(i) if a.editando_bloco => match a.estado.blocos.get(i) {
                Some(bloco) => {
                    // Clicar pra editar não aumenta o campo
                    // demarcado: abre do tamanho do bloco
                    // original; só cresce com linha nova de
                    // verdade no texto editado.
                    let altura_editor =
                        super::super::super::tela::altura_editor_bloco(&a, i, bloco);
                    // Linha única (célula de tabela): a caixa do
                    // trecho é a largura exata do texto e a fonte
                    // da tela pode ser um fio mais larga — sem
                    // folga, a última letra cortava ao clicar.
                    let folga = if !bloco.texto.contains('\n') {
                        (bloco.formato.tamanho * 0.6).max(8.0 / a.zoom)
                    } else {
                        0.0
                    };
                    let area = Retangulo::new(
                        bloco.area.x + bloco.deslocamento.0 - 1.0 / a.zoom,
                        // TextView põe a 1ª linha ~2px abaixo do
                        // topo da caixa: sobe 2px pra abrir sobre
                        // o texto original, sem deslocar pra baixo.
                        bloco.area.y - 2.0 / a.zoom
                            + bloco.deslocamento.1
                            + deslocamento_em(&a, bloco.pagina, bloco.area.y),
                        reflow::largura_bloco(bloco) + 2.0 / a.zoom + folga,
                        altura_editor,
                    );
                    Foto::Bloco {
                        pos: posicao_editor(a.origem_pagina(bloco.pagina), (ox, oy), area, a.zoom),
                        texto: bloco.texto.clone(),
                        // Trecho misto: estilo é por trecho
                        // (tags), não o do primeiro achatando tudo.
                        css: css_editor(
                            &{
                                let mut f = bloco.formato.clone();
                                if !bloco.trechos.is_empty() {
                                    f.negrito = false;
                                    f.italico = false;
                                }
                                f
                            },
                            a.zoom,
                            bloco
                                .fonte_original
                                .as_ref()
                                .and_then(|nome| a.fontes_tela.get(nome)),
                            0.0,
                        ),
                        recuo_px: (bloco.formato.recuo_primeira_linha * a.zoom).round() as i32,
                        justificacao: match bloco.formato.alinhamento {
                            Alinhamento::Centro => gtk4::Justification::Center,
                            Alinhamento::Direita => gtk4::Justification::Right,
                            Alinhamento::Justificado => gtk4::Justification::Fill,
                            Alinhamento::Esquerda => gtk4::Justification::Left,
                        },
                        // 0,965 só na equivalente (Liberation é
                        // ~3,5% mais larga que a Helvetica do PDF;
                        // sem o ajuste a linha quebra de novo).
                        // Com a fonte do próprio PDF (embutida ou
                        // família exata) ou a escolhida pelo nome,
                        // o tamanho é o real: encolher 3,5%
                        // quebrava a identidade ao clicar.
                        tamanho_px: (bloco.formato.tamanho
                            * a.zoom
                            * if bloco.formato.nome_fonte.is_some()
                                || bloco
                                    .fonte_original
                                    .as_ref()
                                    .and_then(|nome| a.fontes_tela.get(nome))
                                    .is_some_and(|f| {
                                        !matches!(
                                            f,
                                            bigpdfeditor::fonte_tela::FonteTela::Equivalente
                                        )
                                    })
                            {
                                1.0
                            } else {
                                0.965
                            })
                        .max(1.0),
                        trechos: bloco.trechos.clone(),
                    }
                }
                None => Foto::Nenhum,
            },
            _ => Foto::Nenhum,
        }
    };
    match foto {
        Foto::Campo {
            pos,
            texto,
            css,
            tamanho_px,
            alinhamento,
        } => {
            // Tamanho absoluto no Entry: pt*zoom em px de
            // verdade, sem escala de texto do sistema.
            let attrs = gtk4::pango::AttrList::new();
            attrs.insert(gtk4::pango::AttrSize::new_size_absolute(
                (tamanho_px * gtk4::pango::SCALE as f64) as i32,
            ));
            widgets.entrada.set_attributes(&attrs);
            posicionar_na_camada(widgets, &widgets.entrada, pos);
            gtk4::prelude::EditableExt::set_alignment(&widgets.entrada, alinhamento);
            if widgets.entrada.text() != texto {
                widgets.sincronizando.set(true);
                widgets.entrada.set_text(&texto);
                widgets.sincronizando.set(false);
                // Reabrir/trocar de campo: cursor no fim, sem
                // seleção — texto existente fica pra continuar,
                // a primeira tecla não apaga tudo.
                gtk4::prelude::EditableExt::set_position(&widgets.entrada, -1);
            }
            widgets.provedor_editor.load_from_data(&css);
            widgets.texto.set_visible(false);
            widgets.entrada.set_visible(true);
            widgets.entrada.queue_resize();
        }
        Foto::Bloco {
            pos,
            texto,
            css,
            tamanho_px,
            recuo_px,
            justificacao,
            trechos,
        } => {
            posicionar_na_camada(widgets, &widgets.texto, pos);
            widgets.texto.set_right_margin(0);
            widgets.texto.set_indent(recuo_px);
            widgets.texto.set_justification(justificacao);
            let buffer = widgets.texto.buffer();
            let (inicio, fim) = buffer.bounds();
            if buffer.text(&inicio, &fim, false) != texto {
                widgets.sincronizando.set(true);
                buffer.set_text(&texto);
                widgets.sincronizando.set(false);
            }
            // Sempre: reabrir o mesmo texto não pode herdar
            // tags do bloco anterior nem perder os trechos.
            aplicar_trechos_editor(&buffer, &trechos);
            aplicar_tamanho_absoluto(&buffer, tamanho_px);
            widgets.provedor_editor.load_from_data(&css);
            widgets.entrada.set_visible(false);
            widgets.texto.set_visible(true);
            widgets.texto.queue_resize();
        }
        Foto::Nenhum => {
            widgets.entrada.set_visible(false);
            widgets.texto.set_visible(false);
        }
    }
    mostrar_sugestao(app, widgets);
}
