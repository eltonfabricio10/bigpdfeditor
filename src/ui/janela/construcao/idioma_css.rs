//! Retradução, locale e CSS (parte de `construcao.rs`).

#![allow(unused_imports)]
use super::super::super::acoes::{
    abrir_configuracoes, alinhar_na_folha, apagar_forma, apagar_imagem, apagar_pagina,
    duplicar_pagina, escolher_imagem, escolher_salvar, girar_imagem, girar_pagina,
    inserir_assinatura, inserir_data, inserir_forma, inserir_pagina_branco, tamanho_imagem_cm,
};
use super::super::super::barra::{AcaoBarra, Barra, ContextoPainel, PainelExtras, RECUO_PT};
use super::super::super::clique::{
    atualizar_arrasto, clicar_folha, comecar_arrasto, proximo_campo,
};
use super::super::super::dialogos::{
    abrir_com_confirmacao, confirmar_fechamento, confirmar_saida, pedir_senha,
};
use super::super::super::tela::{desenhar, deslocamento_em, guardar_cache, renderizar_pagina};
use super::super::*;
use super::super::{icones, motor};
use bigpdfeditor::config::Config;
use bigpdfeditor::historico::Historico;
use bigpdfeditor::idioma::{Idioma, Textos, preencher};
use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf, reflow};
use gtk4::cairo;
use gtk4::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;

/// Aplica o idioma na interface inteira, sem recriar a janela nem
/// redesenhar o documento: só textos, dicas e direção de leitura.
/// A folha continua esquerda→direita (coordenadas do PDF).
pub(in super::super::super) fn retraduzir(app: &Compartilhado, widgets: &Tela) {
    let (idioma, textos) = {
        let a = app.borrow();
        (a.idioma, a.textos())
    };
    aplicar_locale(idioma);
    let direcao = if idioma.direita_para_esquerda() {
        gtk4::TextDirection::Rtl
    } else {
        gtk4::TextDirection::Ltr
    };
    gtk4::Widget::set_default_direction(direcao);
    for raiz in [
        widgets.cabecalho.clone().upcast::<gtk4::Widget>(),
        widgets.barra_classica.clone().upcast::<gtk4::Widget>(),
        widgets.ferramentas.clone().upcast::<gtk4::Widget>(),
        widgets.status.clone().upcast::<gtk4::Widget>(),
    ] {
        aplicar_direcao(&raiz, direcao);
    }
    widgets.sobreposicao.set_direction(gtk4::TextDirection::Ltr);
    widgets.barra.caixa.set_direction(gtk4::TextDirection::Ltr);
    widgets.abrir.set_tooltip_text(Some(textos.abrir_pdf_dica));
    widgets
        .salvar
        .set_tooltip_text(Some(textos.salvar_copia_dica));
    widgets
        .desfazer
        .set_tooltip_text(Some(textos.desfazer_dica));
    widgets.refazer.set_tooltip_text(Some(textos.refazer_dica));
    widgets
        .anterior
        .set_tooltip_text(Some(textos.pagina_anterior));
    widgets
        .proxima
        .set_tooltip_text(Some(textos.proxima_pagina));
    widgets
        .zoom_menos
        .set_tooltip_text(Some(textos.diminuir_zoom));
    widgets
        .zoom_mais
        .set_tooltip_text(Some(textos.aumentar_zoom));
    widgets.rotulo_zoom.set_tooltip_text(Some(textos.zoom));
    widgets
        .entrada_pagina
        .set_tooltip_text(Some(textos.ir_para_pagina));
    widgets.menu.set_tooltip_text(Some(textos.menu));
    *widgets.menu_estado.borrow_mut() = None;
    widgets
        .botao_data
        .set_tooltip_text(Some(textos.data_de_hoje));
    widgets
        .botao_assinatura
        .set_tooltip_text(Some(textos.assinatura));
    // Setas de página espelham em árabe/hebraico.
    let rtl = idioma.direita_para_esquerda();
    widgets.anterior.set_child(Some(&icones::imagem(
        if rtl { "chevron-right" } else { "chevron-left" },
        18,
    )));
    widgets.proxima.set_child(Some(&icones::imagem(
        if rtl { "chevron-left" } else { "chevron-right" },
        18,
    )));
    widgets.mesa_preencher.set_label(textos.preencher);
    widgets.mesa_editar.set_label(textos.menu_editar);
    widgets
        .mesa_preencher
        .set_tooltip_text(Some(textos.preencher));
    widgets
        .mesa_editar
        .set_tooltip_text(Some(textos.menu_editar));
    widgets.rotulo_data.set_text(textos.data_de_hoje);
    widgets.rotulo_assinatura.set_text(textos.assinatura);
    widgets.vazio.set_title(textos.tela_vazia_titulo);
    widgets.vazio.set_description(Some(textos.tela_vazia_texto));
    widgets.botao_vazio.set_label(textos.abrir_pdf);
    // Nome acessível acompanha o idioma (tooltip sozinho
    // não nomeia botão de ícone pro leitor de tela).
    for (botao, nome) in [
        (&widgets.abrir, textos.abrir_pdf_dica),
        (&widgets.salvar, textos.salvar_copia_dica),
        (&widgets.desfazer, textos.desfazer_dica),
        (&widgets.refazer, textos.refazer_dica),
        (&widgets.anterior, textos.pagina_anterior),
        (&widgets.proxima, textos.proxima_pagina),
        (&widgets.zoom_menos, textos.diminuir_zoom),
        (&widgets.zoom_mais, textos.aumentar_zoom),
        (&widgets.botao_data, textos.data_de_hoje),
        (&widgets.botao_assinatura, textos.assinatura),
    ] {
        botao.update_property(&[gtk4::accessible::Property::Label(nome)]);
    }
    widgets
        .menu
        .update_property(&[gtk4::accessible::Property::Label(textos.menu)]);
    widgets
        .rotulo_zoom
        .update_property(&[gtk4::accessible::Property::Label(textos.zoom)]);
    widgets
        .entrada_pagina
        .update_property(&[gtk4::accessible::Property::Label(textos.ir_para_pagina)]);
    widgets
        .botao_lateral
        .update_property(&[gtk4::accessible::Property::Label(
            if app.borrow().config.painel_oculto {
                textos.mostrar_lateral
            } else {
                textos.ocultar_lateral
            },
        )]);
    widgets.barra.retraduzir(textos);
}

pub(in super::super::super) fn aplicar_direcao(
    widget: &gtk4::Widget,
    direcao: gtk4::TextDirection,
) {
    widget.set_direction(direcao);
    let mut filho = widget.first_child();
    while let Some(atual) = filho {
        aplicar_direcao(&atual, direcao);
        filho = atual.next_sibling();
    }
}

/// Locale do sistema pro GTK traduzir as caixas dele (abrir/salvar).
/// Melhor esforço: se o locale não estiver instalado, o GTK fica
/// no idioma do sistema e o resto da interface obedece igual.
pub(in super::super::super) fn aplicar_locale(idioma: Idioma) {
    let locale = match idioma {
        Idioma::PtBr => "pt_BR.UTF-8",
        Idioma::En => "en_US.UTF-8",
        Idioma::Es => "es_ES.UTF-8",
        Idioma::Fr => "fr_FR.UTF-8",
        Idioma::De => "de_DE.UTF-8",
        Idioma::It => "it_IT.UTF-8",
        Idioma::Nl => "nl_NL.UTF-8",
        Idioma::Ru => "ru_RU.UTF-8",
        Idioma::ZhCn => "zh_CN.UTF-8",
        Idioma::Ja => "ja_JP.UTF-8",
        Idioma::Ar => "ar_EG.UTF-8",
        Idioma::He => "he_IL.UTF-8",
    };
    // Sem set_var("LANGUAGE"): mexer no ambiente com thread de
    // detecção/render rodando é corrida com getenv alheio. O
    // setlocale abaixo basta pro GTK quando o locale está
    // instalado; sem ele, as caixas do GTK ficam no idioma do
    // sistema (melhor esforço, como já era sem locale).
    if let Ok(c) = std::ffi::CString::new(locale) {
        unsafe {
            // LC_ALL = 6 no glibc.
            libc_setlocale(6, c.as_ptr());
        }
    }
}

unsafe extern "C" {
    #[link_name = "setlocale"]
    pub(in super::super::super) fn libc_setlocale(
        categoria: i32,
        locale: *const std::ffi::c_char,
    ) -> *mut std::ffi::c_char;
}

pub(in super::super::super) fn instalar_css() {
    pub(super) static UMA_VEZ: std::sync::Once = std::sync::Once::new();
    UMA_VEZ.call_once(|| {
        let provedor = gtk4::CssProvider::new();
        // Barra flutua sobre a folha: fundo tem que ser sólido.
        // `@card_bg_color` é translúcido no tema escuro (cartão
        // sobre a janela) e o texto da página vazava atrás;
        // `@popover_bg_color` é sólido nos dois temas.
        provedor.load_from_data(
        ".painel-lateral { background-color: @sidebar_bg_color; color: @sidebar_fg_color; padding: 16px; } \
         .painel-lateral button { padding: 8px 12px; min-height: 20px; } \
         .painel-lateral entry, .painel-lateral dropdown > button, \
         .painel-lateral spinbutton { padding: 6px 10px; min-height: 20px; } \
         .painel-lateral notebook > header tab { padding: 8px 12px; } \
         .painel-lateral checkbutton { padding: 6px 4px; } \
         .painel-lateral box, .painel-lateral grid, .painel-lateral notebook, \
         .painel-lateral stack, .painel-lateral scrolledwindow, \
         .painel-lateral viewport, .painel-lateral paned { background: transparent; } \
         .painel-lateral .faixa-abas { background-color: alpha(@window_fg_color, 0.06); \
           border-radius: 10px; padding: 3px; } \
         .painel-lateral .faixa-abas button.aba-grupo { background: transparent; \
           box-shadow: none; border: none; border-radius: 8px; padding: 6px 4px; \
           min-height: 24px; font-size: 0.92em; color: @window_fg_color; } \
         .painel-lateral .faixa-abas button.aba-grupo:hover { \
           background-color: alpha(@window_fg_color, 0.07); } \
         .painel-lateral .faixa-abas button.aba-grupo.aba-ativa { \
           background-color: @window_bg_color; color: @window_fg_color; \
           font-weight: bold; box-shadow: 0 1px 4px alpha(black, 0.18); } \
         .painel-lateral .botao-acao { padding: 8px 12px; } \
         paned > separator { min-width: 6px; background-color: alpha(@window_fg_color, 0.18); } \
         scrollbar.vertical { min-width: 14px; } \
         scrollbar.vertical slider { min-width: 10px; } \
         scrollbar.horizontal { min-height: 14px; } \
         scrollbar.horizontal slider { min-height: 10px; } \
         .campo-folha { background: rgba(120,170,255,0.15); border: 1px solid rgba(60,110,220,0.7); \
         border-radius: 2px; padding: 0 2px; min-height: 0; outline: none; box-shadow: none; } \
         .bloco-folha { background: transparent; border: none; \
         border-radius: 2px; padding: 0; outline: none; box-shadow: none; } \
         .bloco-folha text { background: transparent; } \
         .campo-folha:focus-visible, .bloco-folha:focus-visible { \
           outline: 2px solid @accent_bg_color; outline-offset: 1px; } \
         .fundo-folha, .fundo-folha viewport { background: #8c8f93; } \
         .tela-vazia { background-color: @window_bg_color; color: @window_fg_color; } \
         .menu-itens button { border-radius: 8px; padding: 6px 10px; } \
         .menu-itens button:hover { background-color: alpha(@accent_bg_color, 0.28); } \
         .menu-itens.sem-hover button:hover, \
         .menu-itens.sem-hover button:active, \
         .menu-itens.sem-hover button:focus { background-color: transparent; } \
         popover.menu button { border-radius: 8px; padding: 6px 10px; } \
         popover.menu button:hover { background-color: alpha(@accent_bg_color, 0.28); \
           color: @window_fg_color; } \
         popover.menu button:active { background-color: alpha(@accent_bg_color, 0.45); } \
         menubar > item:hover { background-color: alpha(@accent_bg_color, 0.28); \
           border-radius: 8px; } \
         headerbar.cabecalho-app { min-height: 36px; padding: 0 6px; } \
         headerbar.cabecalho-app .title { font-size: 0.95em; font-weight: 600; \
           color: alpha(@window_fg_color, 0.82); } \
         headerbar.cabecalho-app .subtitle { font-size: 0.82em; \
           color: alpha(@window_fg_color, 0.55); } \
         .barra-menus { padding: 2px 10px 0 10px; } \
         .barra-menus button { background: transparent; box-shadow: none; \
           border: none; border-radius: 8px; padding: 5px 12px; \
           min-height: 26px; font-weight: normal; \
           color: alpha(@window_fg_color, 0.86); } \
         .barra-menus button:hover { \
           background-color: alpha(@window_fg_color, 0.08); \
           color: @window_fg_color; } \
         .barra-menus button:active, .barra-menus button:checked { \
           background-color: alpha(@accent_bg_color, 0.22); \
           color: @window_fg_color; } \
         .barra-ferramentas { padding: 3px 10px 6px 10px; } \
         .grupo-ferramentas { background-color: alpha(@window_fg_color, 0.05); \
           border-radius: 10px; padding: 2px; } \
         .grupo-ferramentas button { background: transparent; box-shadow: none; \
           border: none; border-radius: 8px; padding: 4px 8px; \
           min-width: 32px; min-height: 28px; } \
         .grupo-ferramentas button:hover { \
           background-color: alpha(@window_fg_color, 0.09); } \
         .grupo-ferramentas button:active { \
           background-color: alpha(@window_fg_color, 0.16); } \
         .grupo-ferramentas button:disabled { opacity: 0.38; } \
         .grupo-ferramentas .zoom-percentual { font-weight: 600; \
           font-variant-numeric: tabular-nums; } \
         .grupo-ferramentas entry.pagina-atual { background: transparent; \
           box-shadow: none; border: none; border-radius: 8px; \
           padding: 4px 2px; min-height: 28px; font-weight: 600; \
           font-variant-numeric: tabular-nums; } \
         .grupo-ferramentas entry.pagina-atual:focus { \
           background-color: alpha(@window_fg_color, 0.09); } \
         .grupo-ferramentas .pagina-total { \
           color: alpha(@window_fg_color, 0.62); padding: 0 2px; \
           font-variant-numeric: tabular-nums; } \
         .mesas { background-color: alpha(@window_fg_color, 0.07); \
           border-radius: 10px; padding: 2px; } \
         .mesas button.mesa-botao { background: transparent; box-shadow: none; \
           border: none; border-radius: 8px; padding: 5px 16px; \
           min-height: 28px; font-weight: normal; \
           color: alpha(@window_fg_color, 0.66); } \
         .mesas button.mesa-botao:hover { \
           background-color: alpha(@window_fg_color, 0.08); \
           color: @window_fg_color; } \
         .mesas button.mesa-botao:checked { \
           background-color: @accent_bg_color; color: @accent_fg_color; \
           font-weight: bold; box-shadow: 0 1px 4px alpha(black, 0.22); } \
         .mesas button.mesa-botao:checked:hover { \
           background-color: @accent_bg_color; } \
         button.lateral-alternar, button.lateral-alternar:checked { \
           background: transparent; box-shadow: none; } \
         button.lateral-alternar:hover { \
           background-color: alpha(@window_fg_color, 0.08); } \
         button.lateral-alternar:active { \
           background-color: alpha(@window_fg_color, 0.16); }",
    );
        if let Some(tela) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &tela,
                &provedor,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    });
}
