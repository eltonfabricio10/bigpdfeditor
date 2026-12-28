//! Clique e arrasto na folha: selecionar campo/bloco/imagem,
//! Tab entre campos, arrastar imagem. Área em branco não cria
//! nada: editor só abre onde já tem campo, texto ou imagem.

use super::janela::{
    App, Compartilhado, Mesa, Selecao, Tela, atualizar, cursor_no_clique, flush_editor,
    focar_selecao, focar_selecao_rolando, status,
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
    let Some((ex, ey)) = origem_editor_area(widgets, editor) else {
        return false;
    };
    let alocacao = editor.allocation();
    if ponto_no_editor(
        x,
        y,
        (ex, ey),
        (alocacao.width() as f64, alocacao.height() as f64),
    ) {
        return true;
    }
    // A caixa do editor não coincide com a área do bloco
    // (correção de tinta, ancoragem por alinhamento): a
    // faixa do bloco fora do editor também é edição —
    // sem isto, arrastar dali movia o bloco no meio da
    // edição ou virava retângulo de seleção.
    let a = app.borrow();
    let (pagina, px, py) = para_pdf(&a, x, y);
    match a.selecao {
        Selecao::Bloco(i) if a.editando_bloco => a.estado.blocos.get(i).is_some_and(|bloco| {
            bloco.pagina == pagina
                && bloco
                    .area
                    .deslocado(
                        bloco.deslocamento.0,
                        bloco.deslocamento.1 + deslocamento_em(&a, bloco.pagina, bloco.area.y),
                    )
                    .contem(px, py)
        }),
        Selecao::Campo(i) if a.editando_campo => a.estado.campos.get(i).is_some_and(|campo| {
            campo.pagina == pagina
                && campo_contem(
                    campo,
                    deslocamento_em(&a, campo.pagina, campo.area.y),
                    px,
                    py,
                )
        }),
        _ => false,
    }
}

/// Ponto do gesto (coordenadas da área, já com o centro
/// da folha e a rolagem) dentro da caixa visual do editor.
fn ponto_no_editor(x: f64, y: f64, origem: (f64, f64), tamanho: (f64, f64)) -> bool {
    x >= origem.0 && x < origem.0 + tamanho.0 && y >= origem.1 && y < origem.1 + tamanho.1
}

/// Posição do cursor (em caracteres) a partir do
/// `xy_to_index` do Pango: o índice é o começo do caractere
/// sob o ponto e `trailing` diz quantos caracteres somar —
/// clicar na metade direita da letra põe o cursor depois
/// dela. Ignorar o `trailing` fazia o cursor andar uma
/// letra pra trás sozinho (relato registrado editando campo).
pub(super) fn posicao_do_clique(texto: &str, indice: i32, trailing: i32) -> i32 {
    let base = texto[..(indice.max(0) as usize).min(texto.len())]
        .chars()
        .count() as i32;
    (base + trailing.max(0)).min(texto.chars().count() as i32)
}

/// Posição de caractere sob o ponto (coordenadas da área)
/// no editor aberto. A camada dos editores não recebe
/// ponteiro (senão cobre a folha), então quem traduz
/// clique/arrasto em cursor/seleção é a folha.
/// Origem visual do editor em coordenadas da área da
/// folha — as mesmas coordenadas que o gesto entrega
/// (centro da folha e rolagem já dentro). Descontar a
/// origem visual aqui deslocava a caixa pelo centro:
/// com a folha centrada, o ponto dentro da edição caía
/// "fora" dela e arrastar movia o bloco em vez de
/// selecionar o texto (relato registrado).
fn origem_editor_area(widgets: &Tela, editor: &gtk4::Widget) -> Option<(f64, f64)> {
    editor.translate_coordinates(&widgets.area, 0.0, 0.0)
}

/// Posição de caractere no editor de bloco, clampada:
/// `iter_at_location` devolve None fora da tinta (direita
/// do fim da linha, esquerda de linha centrada, abaixo da
/// última linha) e a seleção não ancorava nem estendia —
/// "tem hora que vai e tem hora que não" conforme onde o
/// arrasto começava. Fora da tinta, vale o início/fim da
/// linha mais perto do ponto.
pub(super) fn posicao_texto_clampada(texto: &gtk4::TextView, local_x: i32, local_y: i32) -> i32 {
    if let Some(iter) = texto.iter_at_location(local_x.max(0), local_y.max(0)) {
        return iter.offset();
    }
    let (mut linha, _) = texto.line_at_y(local_y.max(0));
    linha.set_line_offset(0);
    let inicio = linha;
    let mut fim = linha;
    fim.forward_to_line_end();
    let ret_inicio = texto.iter_location(&inicio);
    if local_x < ret_inicio.x() {
        return inicio.offset();
    }
    fim.offset()
}

fn posicao_no_editor(app: &Compartilhado, widgets: &Tela, x: f64, y: f64) -> Option<i32> {
    let a = app.borrow();
    if a.editando_bloco && matches!(a.selecao, Selecao::Bloco(_)) {
        drop(a);
        let (ex, ey) = origem_editor_area(widgets, widgets.texto.upcast_ref())?;
        Some(posicao_texto_clampada(
            &widgets.texto,
            (x - ex) as i32,
            (y - ey) as i32,
        ))
    } else if a.editando_campo && matches!(a.selecao, Selecao::Campo(_)) {
        drop(a);
        let (ex, _) = origem_editor_area(widgets, widgets.entrada.upcast_ref())?;
        let texto = widgets.entrada.text().to_string();
        let layout = widgets.entrada.create_pango_layout(Some(&texto));
        if let Some(attrs) = widgets.entrada.attributes() {
            layout.set_attributes(Some(&attrs));
        }
        let (_, indice, trailing) =
            layout.xy_to_index(((x - ex) * gtk4::pango::SCALE as f64) as i32, 0);
        Some(posicao_do_clique(&texto, indice, trailing))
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

#[cfg(test)]
mod tests {
    use super::{ponto_no_editor, posicao_do_clique};

    #[test]
    fn arrastar_dentro_da_edicao_com_folha_centrada_seleciona() {
        // Folha centrada: editor visual em x=360..640 (centro
        // de ~190px já dentro). O ponto do gesto no meio do
        // texto tem que contar como dentro da edição —
        // descontar o centro de novo jogava a caixa pra
        // 170..450 e o arrasto movia o bloco.
        assert!(ponto_no_editor(500.0, 255.0, (360.0, 245.0), (280.0, 20.0)));
        assert!(ponto_no_editor(639.0, 264.0, (360.0, 245.0), (280.0, 20.0)));
        assert!(!ponto_no_editor(
            359.0,
            255.0,
            (360.0, 245.0),
            (280.0, 20.0)
        ));
        assert!(!ponto_no_editor(
            500.0,
            266.0,
            (360.0, 245.0),
            (280.0, 20.0)
        ));
    }

    #[test]
    fn cursor_onde_clicar_sem_andar_pra_tras() {
        // Metade esquerda da letra: cursor antes dela.
        assert_eq!(posicao_do_clique("Maria", 0, 0), 0);
        // Metade direita do "M": cursor depois, não antes.
        assert_eq!(posicao_do_clique("Maria", 0, 1), 1);
        assert_eq!(posicao_do_clique("Maria", 2, 1), 3);
        // Fim do texto e além: para no fim.
        assert_eq!(posicao_do_clique("Maria", 5, 0), 5);
        assert_eq!(posicao_do_clique("Maria", 99, 1), 5);
        // Acento: índice em bytes, posição em caracteres.
        assert_eq!(posicao_do_clique("São", 1, 1), 2);
        assert_eq!(posicao_do_clique("São", 3, 1), 3);
    }
}
