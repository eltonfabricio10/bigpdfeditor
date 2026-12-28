//! Formas do usuário: inserir, ajustar e apagar.

#![allow(unused_imports)]
use super::super::janela::{
    Compartilhado, Selecao, Tela, atualizar, flush_editor, focar_selecao, status, status_documento,
};
use super::*;
use bigpdfeditor::modelo::*;
use gtk4::prelude::*;

/// Inserir forma arma o modo, igual à caixa de texto:
/// cursor de mira na folha e o próximo clique coloca a
/// forma onde o mouse clicou (não nasce no centro).
/// Esc cancela.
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
    a.inserindo_forma = Some(tipo);
    a.inserindo_caixa_texto = false;
    a.cortando = None;
    a.selecionar_unico(Selecao::Nenhuma);
    let dica = a.textos().clique_folha_forma;
    drop(a);
    widgets.area.set_cursor_from_name(Some("crosshair"));
    widgets.area.grab_focus();
    atualizar(app, widgets);
    status(widgets, dica);
}

/// Clique na folha com o modo armado: coloca a forma
/// centrada no ponto clicado, já selecionada, presa
/// dentro da página. Fora da página cancela sem criar.
pub(in super::super) fn colocar_forma(
    app: &Compartilhado,
    widgets: &Tela,
    pagina: usize,
    x: f64,
    y: f64,
) {
    let mut a = app.borrow_mut();
    let Some(tipo) = a.inserindo_forma.take() else {
        return;
    };
    let tamanho = a.tamanhos.get(pagina).copied().unwrap_or((595.0, 842.0));
    if !(0.0..=tamanho.0).contains(&x) || !(0.0..=tamanho.1).contains(&y) {
        drop(a);
        widgets.area.set_cursor_from_name(None);
        atualizar(app, widgets);
        status_documento(app, widgets);
        return;
    }
    a.registrar();
    a.pagina = pagina;
    let mut forma = Forma::nova(pagina, tipo, (x, y));
    forma.area.x = forma.area.x.min((tamanho.0 - forma.area.largura).max(0.0));
    forma.area.y = forma.area.y.min((tamanho.1 - forma.area.altura).max(0.0));
    a.estado.formas.push(forma);
    let nova = a.estado.formas.len() - 1;
    a.selecionar_unico(Selecao::Forma(nova));
    drop(a);
    widgets.area.set_cursor_from_name(None);
    atualizar(app, widgets);
    status_documento(app, widgets);
}

/// Esc com o modo armado: desarma, cursor volta ao normal.
pub(in super::super) fn cancelar_inserir_forma(app: &Compartilhado, widgets: &Tela) {
    app.borrow_mut().inserindo_forma = None;
    widgets.area.set_cursor_from_name(None);
    atualizar(app, widgets);
    status_documento(app, widgets);
}

/// Inserir caixa de texto arma o modo: cursor de texto na
/// folha e o próximo clique cria a caixa onde o mouse
/// clicou (não nasce no centro). Esc cancela.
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
    a.inserindo_caixa_texto = true;
    a.inserindo_forma = None;
    a.cortando = None;
    a.selecionar_unico(Selecao::Nenhuma);
    let dica = a.textos().clique_folha_caixa_texto;
    drop(a);
    widgets.area.set_cursor_from_name(Some("text"));
    widgets.area.grab_focus();
    atualizar(app, widgets);
    status(widgets, dica);
}

/// Clique na folha com o modo armado: cria a caixa no ponto
/// clicado, já selecionada e digitando. Fora da página
/// cancela sem criar nada.
pub(in super::super) fn colocar_caixa_texto(
    app: &Compartilhado,
    widgets: &Tela,
    pagina: usize,
    x: f64,
    y: f64,
) {
    let mut a = app.borrow_mut();
    a.inserindo_caixa_texto = false;
    let tamanho = a.tamanhos.get(pagina).copied().unwrap_or((595.0, 842.0));
    if !(0.0..=tamanho.0).contains(&x) || !(0.0..=tamanho.1).contains(&y) {
        drop(a);
        widgets.area.set_cursor_from_name(None);
        atualizar(app, widgets);
        status_documento(app, widgets);
        return;
    }
    // Formato padrão é do preencher (azul caneta); caixa de
    // texto é texto do documento: nasce preta.
    let mut formato = a.config.formato_padrao.clone();
    formato.cor = Cor::PRETO;
    a.registrar();
    a.pagina = pagina;
    a.estado.blocos.push(Bloco::caixa_texto_no_ponto(
        pagina,
        (x, y),
        tamanho,
        formato,
    ));
    let nova = a.estado.blocos.len() - 1;
    a.selecionar_unico(Selecao::Bloco(nova));
    a.editando_bloco = true;
    drop(a);
    widgets.area.set_cursor_from_name(None);
    atualizar(app, widgets);
    status_documento(app, widgets);
    focar_selecao(app, widgets);
}

/// Esc com o modo armado: desarma, cursor volta ao normal.
pub(in super::super) fn cancelar_inserir_caixa_texto(app: &Compartilhado, widgets: &Tela) {
    app.borrow_mut().inserindo_caixa_texto = false;
    widgets.area.set_cursor_from_name(None);
    atualizar(app, widgets);
    status_documento(app, widgets);
}

/// Excluir o bloco de texto selecionado inteiro — original
/// do documento ou caixa inserida. Caixa sai da lista; bloco
/// original fica como lápide vazia (texto apagado, original
/// guardado): a cópia omite o texto do fluxo, sem fantasma, e
/// o desfazer traz de volta. Na tela some de vez, área junto:
/// sem clique, hover, moldura nem retângulo (ver
/// `Bloco::apagado`). Antes só existia "excluir texto
/// editado" (que na verdade restaurava o original) e bloco
/// intacto não tinha como excluir.
pub(in super::super) fn apagar_bloco(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    if !a.pode_modificar() {
        status(widgets, a.textos().pdf_nao_permite_alteracao);
        return;
    }
    if let Selecao::Bloco(i) = a.selecao
        && i < a.estado.blocos.len()
    {
        a.registrar();
        if a.estado.blocos[i].eh_inserido() {
            a.estado.blocos.remove(i);
        } else {
            let bloco = &mut a.estado.blocos[i];
            bloco.texto = String::new();
            bloco.trechos.clear();
            bloco.deslocamento = (0.0, 0.0);
            bloco.largura_extra = 0.0;
        }
        a.selecionar_unico(Selecao::Nenhuma);
        a.hover = None;
    }
    drop(a);
    atualizar(app, widgets);
}

/// Excluir o campo de preencher inteiro (não só o
/// preenchimento): some da tela com a área, a cópia cobre
/// valor/linha original e tira o widget AcroForm, sem
/// fantasma; desfazer traz de volta. Faltava no Preencher
/// (o Editar já tinha excluir bloco) — pedido registrado.
pub(in super::super) fn apagar_campo(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    if !a.pode_modificar() {
        status(widgets, a.textos().pdf_nao_permite_alteracao);
        return;
    }
    if let Selecao::Campo(i) = a.selecao
        && a.estado.campos.get(i).is_some_and(|c| !c.apagado)
    {
        a.registrar();
        a.estado.campos[i].excluir_campo();
        a.selecionar_unico(Selecao::Nenhuma);
        a.hover = None;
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
            // Campo vazio apoiado nessa linha some junto:
            // sem a linha, ele vira faixa azul fantasma.
            // Campo preenchido fica (texto é do usuário).
            let linha = a.estado.formas[i].clone();
            a.estado.campos.retain(|campo| {
                let sobre = campo.pagina == linha.pagina
                    && campo.texto.is_empty()
                    && campo.texto_original.is_empty()
                    && campo.area.x < linha.area.direita()
                    && campo.area.direita() > linha.area.x
                    && campo.area.y < linha.area.baixo() + 6.0
                    && campo.area.baixo() > linha.area.y - 6.0;
                !sobre
            });
        } else {
            a.estado.formas.remove(i);
        }
        a.selecionar_unico(Selecao::Nenhuma);
        a.hover = None;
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
        // Cor/espessura igual: sem retrato fantasma.
        let antes = a.estado.formas[i].clone();
        let mut depois = antes.clone();
        mudar(&mut depois);
        if depois != antes {
            a.retrato_publico();
            a.estado.formas[i] = depois;
        }
    }
    drop(a);
    atualizar(app, widgets);
}
