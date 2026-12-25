//! Parte de `janela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::acoes::{
    abrir_configuracoes, alinhar_na_folha, apagar_campo, apagar_forma, apagar_imagem,
    apagar_pagina, duplicar_pagina, escolher_imagem, escolher_salvar, escolher_salvar_original,
    girar_imagem, girar_pagina, inserir_assinatura, inserir_caixa_texto, inserir_data,
    inserir_forma, inserir_pagina_branco, tamanho_imagem_cm,
};
use super::super::barra::{AcaoBarra, Barra, ContextoPainel, PainelExtras, RECUO_PT};
use super::super::clique::{
    atualizar_arrasto, clicar_folha, comecar_arrasto, editando_no_ponto, proximo_campo,
    selecionar_palavra_editor,
};
use super::super::dialogos::{
    abrir_com_confirmacao, confirmar_fechamento, confirmar_saida, pedir_senha,
};
use super::super::tela::{desenhar, deslocamento_em, guardar_cache, renderizar_pagina};
use super::*;
use super::{icones, motor};
use bigpdfeditor::config::Config;
use bigpdfeditor::historico::Historico;
use bigpdfeditor::idioma::{Idioma, Textos, preencher};
use bigpdfeditor::modelo::TipoForma;
use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf, reflow};
use gtk4::cairo;
use gtk4::glib::variant::StaticVariantType;
use gtk4::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;

mod menu;
use menu::*;
mod folha;
use folha::*;
mod editores_botoes;
use editores_botoes::*;
mod atalhos;
use atalhos::*;

pub(in super::super) fn ligar(app: &Compartilhado, widgets: &Tela, botoes: Botoes) {
    ligar_menu(app, widgets);
    ligar_folha(app, widgets);
    ligar_editores_botoes(app, widgets, &botoes);
    ligar_atalhos(app, widgets);
}
