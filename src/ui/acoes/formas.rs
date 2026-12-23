//! Formas do usuário: inserir, ajustar e apagar.

#![allow(unused_imports)]
use super::super::janela::{
    Compartilhado, Selecao, Tela, atualizar, flush_editor, focar_selecao, status,
};
use super::*;
use bigpdfeditor::modelo::*;
use gtk4::prelude::*;

pub(in super::super) fn inserir_forma(app: &Compartilhado, widgets: &Tela, tipo: TipoForma) {
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    if a.documento.is_none() {
        status(widgets, a.textos().abra_pdf_primeiro);
        return;
    }
    if !a.pode_modificar() {
        status(widgets, a.textos().pdf_nao_permite_alteracao);
        return;
    }
    let pagina = a.pagina;
    let (largura, altura) = a.tamanho_pagina();
    a.registrar();
    a.estado
        .formas
        .push(Forma::nova(pagina, tipo, (largura / 2.0, altura / 2.0)));
    a.selecao = Selecao::Forma(a.estado.formas.len() - 1);
    drop(a);
    atualizar(app, widgets);
}

/// Caixa de texto nova: nasce no centro da página já
/// selecionada e digitando; depois 1 clique move (alças de
/// largura) e 2 cliques edita, como bloco do documento.
pub(in super::super) fn inserir_caixa_texto(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    if a.documento.is_none() {
        status(widgets, a.textos().abra_pdf_primeiro);
        return;
    }
    if !a.pode_modificar() {
        status(widgets, a.textos().pdf_nao_permite_alteracao);
        return;
    }
    let pagina = a.pagina;
    let (largura, altura) = a.tamanho_pagina();
    // Formato padrão é do preencher (azul caneta); caixa de
    // texto é texto do documento: nasce preta.
    let mut formato = a.config.formato_padrao.clone();
    formato.cor = Cor::PRETO;
    a.registrar();
    a.estado.blocos.push(Bloco::caixa_texto(
        pagina,
        (largura / 2.0, altura / 2.0),
        formato,
    ));
    a.selecao = Selecao::Bloco(a.estado.blocos.len() - 1);
    a.editando_bloco = true;
    drop(a);
    atualizar(app, widgets);
    focar_selecao(app, widgets);
}

/// Apagar a caixa de texto inserida selecionada: sai da
/// lista (não é texto do documento pra restaurar).
pub(in super::super) fn apagar_caixa_texto(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    if !a.pode_modificar() {
        status(widgets, a.textos().pdf_nao_permite_alteracao);
        return;
    }
    if let Selecao::Bloco(i) = a.selecao
        && a.estado.blocos.get(i).map(|b| b.eh_inserido()) == Some(true)
    {
        a.registrar();
        a.estado.blocos.remove(i);
        a.selecao = Selecao::Nenhuma;
        a.editando_bloco = false;
    }
    drop(a);
    atualizar(app, widgets);
}

pub(in super::super) fn apagar_forma(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    if !a.pode_modificar() {
        status(widgets, a.textos().pdf_nao_permite_alteracao);
        return;
    }
    if let Selecao::Forma(i) = a.selecao
        && i < a.estado.formas.len()
    {
        a.registrar();
        if a.estado.formas[i].original.is_some() {
            // Linha do documento: lápide, pra cópia omitir o
            // original e o desfazer trazer de volta.
            a.estado.formas[i].apagada = true;
        } else {
            a.estado.formas.remove(i);
        }
        a.selecao = Selecao::Nenhuma;
    }
    drop(a);
    atualizar(app, widgets);
}

/// Ajuste da forma selecionada (cor da borda, preenchimento,
/// espessura): retrato coalescido como os sliders de imagem.
pub(in super::super) fn ajustar_forma(
    app: &Compartilhado,
    widgets: &Tela,
    mudar: impl FnOnce(&mut Forma),
) {
    let mut a = app.borrow_mut();
    if !a.pode_modificar() {
        status(widgets, a.textos().pdf_nao_permite_alteracao);
        return;
    }
    if let Selecao::Forma(i) = a.selecao
        && i < a.estado.formas.len()
    {
        a.retrato_publico();
        mudar(&mut a.estado.formas[i]);
    }
    drop(a);
    atualizar(app, widgets);
}
