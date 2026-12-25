//! Clique e arrasto na folha: selecionar campo/bloco/imagem,
//! Tab entre campos, arrastar imagem. Área em branco não cria
//! nada: editor só abre onde já tem campo, texto ou imagem.

use super::janela::{
    App, Compartilhado, Selecao, Tela, atualizar, cursor_no_clique, flush_editor, focar_selecao,
    focar_selecao_rolando, status,
};

use super::tela::{deslocamento_em, deslocamentos_blocos};

use bigpdfeditor::modelo::*;

use bigpdfeditor::reflow;

use gtk4::prelude::*;

mod arrasto_comeco;

pub(super) use arrasto_comeco::*;

mod arrasto_atualizar;

pub(super) use arrasto_atualizar::*;

// ---------------------------------------------------------------------
// Clique e arrasto na folha
// ---------------------------------------------------------------------

/// Clique na folha contínua -> (página, x pt, y pt).
fn para_pdf(a: &App, x_tela: f64, y_tela: f64) -> (usize, f64, f64) {
    let pagina = a.pagina_em_y(y_tela);
    let (ox, oy) = a.origem_pagina(pagina);
    (pagina, (x_tela - ox) / a.zoom, (y_tela - oy) / a.zoom)
}

/// Ponto (coordenadas da área) dentro do editor aberto:
/// dentro da edição, clique e arrasto são do texto —
/// selecionar, cursor, palavra no clique duplo. Mover o
/// bloco/campo só fora da edição (1 clique seleciona).
pub(super) fn editando_no_ponto(app: &Compartilhado, widgets: &Tela, x: f64, y: f64) -> bool {
    let editor: &gtk4::Widget = {
        let a = app.borrow();
        if a.editando_bloco && matches!(a.selecao, Selecao::Bloco(_)) {
            widgets.texto.upcast_ref()
        } else if a.editando_campo && matches!(a.selecao, Selecao::Campo(_)) {
            widgets.entrada.upcast_ref()
        } else {
            return false;
        }
    };
    if !editor.is_visible() {
        return false;
    }
    let Some((ex, ey)) = editor.translate_coordinates(&widgets.area, 0.0, 0.0) else {
        return false;
    };
    let alocacao = editor.allocation();
    x >= ex && x < ex + alocacao.width() as f64 && y >= ey && y < ey + alocacao.height() as f64
}

/// Posição de caractere sob o ponto (coordenadas da área)
/// no editor aberto. A camada dos editores não recebe
/// ponteiro (senão cobre a folha), então quem traduz
/// clique/arrasto em cursor/seleção é a folha.
fn posicao_no_editor(app: &Compartilhado, widgets: &Tela, x: f64, y: f64) -> Option<i32> {
    let a = app.borrow();
    if a.editando_bloco && matches!(a.selecao, Selecao::Bloco(_)) {
        drop(a);
        let (ex, ey) = widgets
            .texto
            .translate_coordinates(&widgets.area, 0.0, 0.0)?;
        let iter = widgets
            .texto
            .iter_at_location((x - ex).max(0.0) as i32, (y - ey).max(0.0) as i32)?;
        Some(iter.offset())
    } else if a.editando_campo && matches!(a.selecao, Selecao::Campo(_)) {
        drop(a);
        let (ex, _) = widgets
            .entrada
            .translate_coordinates(&widgets.area, 0.0, 0.0)?;
        let texto = widgets.entrada.text().to_string();
        let layout = widgets.entrada.create_pango_layout(Some(&texto));
        if let Some(attrs) = widgets.entrada.attributes() {
            layout.set_attributes(Some(&attrs));
        }
        let (_, indice, _) = layout.xy_to_index(((x - ex) * gtk4::pango::SCALE as f64) as i32, 0);
        Some(
            texto[..(indice.max(0) as usize).min(texto.len())]
                .chars()
                .count() as i32,
        )
    } else {
        None
    }
}

/// Âncora oposta da seleção atual (pro Shift+clique
/// estender a partir dela, como num editor comum).
fn ancora_selecao_atual(app: &Compartilhado, widgets: &Tela) -> Option<i32> {
    let a = app.borrow();
    if a.editando_bloco && matches!(a.selecao, Selecao::Bloco(_)) {
        drop(a);
        let buffer = widgets.texto.buffer();
        let (inicio, fim) = buffer.selection_bounds()?;
        let cursor = buffer.iter_at_mark(&buffer.get_insert()).offset();
        Some(if cursor == fim.offset() {
            inicio.offset()
        } else {
            fim.offset()
        })
    } else if a.editando_campo && matches!(a.selecao, Selecao::Campo(_)) {
        drop(a);
        let (inicio, fim) = gtk4::prelude::EditableExt::selection_bounds(&widgets.entrada)?;
        let cursor = gtk4::prelude::EditableExt::position(&widgets.entrada);
        Some(if cursor == fim { inicio } else { fim })
    } else {
        None
    }
}

/// Põe o cursor no ponto e devolve a âncora da seleção
/// que o arrasto vai estender.
pub(super) fn ancorar_selecao_editor(
    app: &Compartilhado,
    widgets: &Tela,
    x: f64,
    y: f64,
    estender: bool,
) -> Option<i32> {
    if estender && let Some(ancora) = ancora_selecao_atual(app, widgets) {
        estender_selecao_editor(app, widgets, ancora, x, y);
        return Some(ancora);
    }
    let posicao = posicao_no_editor(app, widgets, x, y)?;
    // Clicar dentro da edição também foca o editor (sem
    // rolar a folha): sem foco, Delete/Ctrl+C caíam nos
    // atalhos da janela e apagavam o bloco inteiro.
    {
        let a = app.borrow();
        let editor: Option<&gtk4::Widget> = if a.editando_bloco {
            Some(widgets.texto.upcast_ref())
        } else if a.editando_campo {
            Some(widgets.entrada.upcast_ref())
        } else {
            None
        };
        if let Some(editor) = editor
            && !editor.has_focus()
        {
            let (h, v) = (
                widgets.rolagem.hadjustment().value(),
                widgets.rolagem.vadjustment().value(),
            );
            editor.grab_focus();
            widgets.rolagem.hadjustment().set_value(h);
            widgets.rolagem.vadjustment().set_value(v);
        }
    }
    let a = app.borrow();
    if a.editando_bloco {
        let buffer = widgets.texto.buffer();
        buffer.place_cursor(&buffer.iter_at_offset(posicao));
    } else if a.editando_campo {
        gtk4::prelude::EditableExt::set_position(&widgets.entrada, posicao);
        gtk4::prelude::EditableExt::select_region(&widgets.entrada, posicao, posicao);
    }
    Some(posicao)
}

/// Estende a seleção da âncora até o ponto do arrasto.
pub(super) fn estender_selecao_editor(
    app: &Compartilhado,
    widgets: &Tela,
    ancora: i32,
    x: f64,
    y: f64,
) {
    let Some(posicao) = posicao_no_editor(app, widgets, x, y) else {
        return;
    };
    let a = app.borrow();
    if a.editando_bloco {
        let buffer = widgets.texto.buffer();
        // insert = ponta do cursor (onde o arrasto está),
        // bound = âncora onde começou.
        buffer.select_range(
            &buffer.iter_at_offset(posicao),
            &buffer.iter_at_offset(ancora),
        );
    } else if a.editando_campo {
        gtk4::prelude::EditableExt::select_region(&widgets.entrada, ancora, posicao);
    }
}

/// Clique duplo dentro da edição seleciona a palavra;
/// triplo, o parágrafo (bloco) ou tudo (campo).
pub(super) fn selecionar_palavra_editor(
    app: &Compartilhado,
    widgets: &Tela,
    x: f64,
    y: f64,
    n_press: i32,
) {
    let Some(posicao) = posicao_no_editor(app, widgets, x, y) else {
        return;
    };
    let a = app.borrow();
    if a.editando_bloco {
        let buffer = widgets.texto.buffer();
        if n_press >= 3 {
            let mut inicio = buffer.iter_at_offset(posicao);
            inicio.set_line_offset(0);
            let mut fim = inicio;
            fim.forward_to_line_end();
            buffer.select_range(&fim, &inicio);
            return;
        }
        let mut inicio = buffer.iter_at_offset(posicao);
        if !inicio.starts_word() {
            inicio.backward_word_start();
        }
        let mut fim = buffer.iter_at_offset(posicao);
        if !fim.ends_word() {
            fim.forward_word_end();
        }
        if inicio.offset() < fim.offset() {
            buffer.select_range(&fim, &inicio);
        }
    } else if a.editando_campo {
        let texto = widgets.entrada.text().to_string();
        if n_press >= 3 {
            gtk4::prelude::EditableExt::select_region(
                &widgets.entrada,
                0,
                texto.chars().count() as i32,
            );
            return;
        }
        let chars: Vec<char> = texto.chars().collect();
        let mut inicio = (posicao.max(0) as usize).min(chars.len());
        while inicio > 0 && (chars[inicio - 1].is_alphanumeric() || chars[inicio - 1] == '_') {
            inicio -= 1;
        }
        let mut fim = (posicao.max(0) as usize).min(chars.len());
        while fim < chars.len() && (chars[fim].is_alphanumeric() || chars[fim] == '_') {
            fim += 1;
        }
        if inicio < fim {
            gtk4::prelude::EditableExt::select_region(&widgets.entrada, inicio as i32, fim as i32);
        }
    }
}

mod alvo;
pub(super) use alvo::*;
mod clicar;
pub(super) use clicar::*;
mod hover_geometria;
pub(super) use hover_geometria::*;
