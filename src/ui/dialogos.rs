//! Diálogos de confirmação e senha: nunca perder trabalho calado.

use super::janela::{
    Compartilhado, Tela, abrir_documento, abrir_documento_senha, flush_editor, limpar_documento,
};
use gtk4::prelude::*;
use std::path::PathBuf;
use std::rc::Rc;

/// Janela modal simples de confirmação, nos textos do idioma.
pub(super) fn confirmar(
    widgets: &Tela,
    titulo: &str,
    texto: &str,
    botao_perigo: &str,
    botao_ficar: &str,
    ao_confirmar: impl Fn() + 'static,
) {
    let janela = gtk4::Window::new();
    janela.set_title(Some(titulo));
    janela.set_transient_for(Some(&widgets.janela));
    janela.set_modal(true);
    janela.set_resizable(false);
    let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    caixa.set_margin_start(18);
    caixa.set_margin_end(18);
    caixa.set_margin_top(18);
    caixa.set_margin_bottom(18);
    let rotulo = gtk4::Label::new(Some(texto));
    rotulo.set_wrap(true);
    rotulo.set_max_width_chars(52);
    caixa.append(&rotulo);
    let botoes = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    botoes.set_halign(gtk4::Align::End);
    let ficar = gtk4::Button::with_label(botao_ficar);
    let perigo = gtk4::Button::with_label(botao_perigo);
    perigo.add_css_class("destructive-action");
    botoes.append(&ficar);
    botoes.append(&perigo);
    caixa.append(&botoes);
    janela.set_child(Some(&caixa));
    {
        let janela = janela.clone();
        ficar.connect_clicked(move |_| janela.close());
    }
    {
        let janela = janela.clone();
        perigo.connect_clicked(move |_| {
            janela.close();
            ao_confirmar();
        });
    }
    janela.present();
    ficar.grab_focus();
}

pub(super) fn confirmar_saida(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    if !app.borrow().alterado {
        app.borrow_mut().alterado = false;
        widgets.janela.close();
        return;
    }
    let textos = app.borrow().textos();
    let app = app.clone();
    let widgets2 = widgets.clone();
    confirmar(
        widgets,
        textos.alteracoes_nao_salvas_titulo,
        textos.alteracoes_nao_salvas_texto,
        textos.sair_sem_salvar,
        textos.continuar_editando,
        move || {
            app.borrow_mut().alterado = false;
            widgets2.janela.close();
        },
    );
}

pub(super) fn abrir_com_confirmacao(app: &Compartilhado, widgets: &Tela, caminho: PathBuf) {
    flush_editor(app, widgets);
    if !app.borrow().alterado {
        abrir_documento(app, widgets, caminho);
        return;
    }
    let textos = app.borrow().textos();
    let app = app.clone();
    let widgets2 = widgets.clone();
    confirmar(
        widgets,
        textos.alteracoes_nao_salvas_titulo,
        textos.alteracoes_nao_salvas_texto,
        textos.abrir_outro_sem_salvar,
        textos.continuar_editando,
        move || abrir_documento(&app, &widgets2, caminho.clone()),
    );
}

/// PDF com senha: pede a senha e tenta de novo com ela.
pub(super) fn pedir_senha(app: &Compartilhado, widgets: &Tela, caminho: PathBuf) {
    let textos = app.borrow().textos();
    let janela = gtk4::Window::new();
    janela.set_title(Some(textos.pdf_senha_titulo));
    janela.set_transient_for(Some(&widgets.janela));
    janela.set_modal(true);
    janela.set_resizable(false);
    let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    caixa.set_margin_start(18);
    caixa.set_margin_end(18);
    caixa.set_margin_top(18);
    caixa.set_margin_bottom(18);
    let rotulo = gtk4::Label::new(Some(textos.pdf_senha_texto));
    rotulo.set_wrap(true);
    rotulo.set_max_width_chars(52);
    caixa.append(&rotulo);
    let entrada = gtk4::PasswordEntry::new();
    entrada.set_placeholder_text(Some(textos.senha));
    entrada.set_show_peek_icon(true);
    caixa.append(&entrada);
    let botoes = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    botoes.set_halign(gtk4::Align::End);
    let cancelar = gtk4::Button::with_label(textos.cancelar);
    let abrir = gtk4::Button::with_label(textos.abrir);
    abrir.add_css_class("suggested-action");
    botoes.append(&cancelar);
    botoes.append(&abrir);
    caixa.append(&botoes);
    janela.set_child(Some(&caixa));
    {
        let janela = janela.clone();
        cancelar.connect_clicked(move |_| janela.close());
    }
    let app = app.clone();
    let widgets2 = widgets.clone();
    #[allow(clippy::type_complexity)]
    let tentar: Rc<dyn Fn(&gtk4::PasswordEntry, &gtk4::Window)> =
        Rc::new(move |entrada, janela| {
            let senha = entrada.text().to_string();
            janela.close();
            abrir_documento_senha(&app, &widgets2, caminho.clone(), Some(senha));
        });
    {
        let janela = janela.clone();
        let entrada2 = entrada.clone();
        let tentar = tentar.clone();
        abrir.connect_clicked(move |_| tentar(&entrada2, &janela));
    }
    {
        let janela = janela.clone();
        entrada.connect_activate(move |entrada| tentar(entrada, &janela));
    }
    janela.present();
    entrada.grab_focus();
}

/// PDF cifrado ao salvar: escolha clara antes de salvar —
/// recifrar com a mesma senha/permissões (padrão) ou sem senha.
/// Cancelar não salva nada. `original` troca o texto de
/// "como a cópia deve ser salva" pelo do original.
pub(super) fn escolher_protecao(
    app: &Compartilhado,
    widgets: &Tela,
    original: bool,
    ao_escolher: impl Fn(bigpdfeditor::cifrado::EscolhaProtecao) + 'static,
) {
    use bigpdfeditor::cifrado::EscolhaProtecao;
    let textos = app.borrow().textos();
    let janela = gtk4::Window::new();
    janela.set_title(Some(textos.protecao_titulo));
    janela.set_transient_for(Some(&widgets.janela));
    janela.set_modal(true);
    janela.set_resizable(false);
    if app.borrow().idioma.direita_para_esquerda() {
        janela.set_direction(gtk4::TextDirection::Rtl);
    }
    let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    caixa.set_margin_start(18);
    caixa.set_margin_end(18);
    caixa.set_margin_top(18);
    caixa.set_margin_bottom(18);
    let rotulo = gtk4::Label::new(Some(if original {
        textos.protecao_texto_original
    } else {
        textos.protecao_texto
    }));
    rotulo.set_wrap(true);
    rotulo.set_max_width_chars(52);
    caixa.append(&rotulo);
    let recifrar = gtk4::Button::with_label(textos.protecao_recifrar);
    recifrar.add_css_class("suggested-action");
    let sem_senha = gtk4::Button::with_label(textos.protecao_sem_senha);
    let cancelar = gtk4::Button::with_label(textos.cancelar);
    caixa.append(&recifrar);
    caixa.append(&sem_senha);
    caixa.append(&cancelar);
    janela.set_child(Some(&caixa));
    let ao_escolher = Rc::new(ao_escolher);
    {
        let janela = janela.clone();
        cancelar.connect_clicked(move |_| janela.close());
    }
    for (botao, escolha) in [
        (recifrar, EscolhaProtecao::RecifrarMesmaSenha),
        (sem_senha, EscolhaProtecao::SemSenha),
    ] {
        let janela = janela.clone();
        let ao_escolher = ao_escolher.clone();
        botao.connect_clicked(move |_| {
            janela.close();
            ao_escolher(escolha);
        });
    }
    janela.present();
    cancelar.grab_focus();
}

/// Fechar documento com edição não salva: pergunta antes.
pub(super) fn confirmar_fechamento(app: &Compartilhado, widgets: &Tela) {
    let textos = app.borrow().textos();
    let app = app.clone();
    let widgets2 = widgets.clone();
    confirmar(
        widgets,
        textos.alteracoes_nao_salvas_titulo,
        textos.alteracoes_nao_salvas_texto,
        textos.fechar_sem_salvar,
        textos.continuar_editando,
        move || limpar_documento(&app, &widgets2),
    );
}

// ---------------------------------------------------------------------
// Diálogo de arquivo novo (GtkFileDialog, GTK 4.10+)
// ---------------------------------------------------------------------

fn filtros_dialogo(filtros: &[(&str, &[&str])]) -> gtk4::gio::ListStore {
    let loja = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
    for (nome, mimes) in filtros {
        let filtro = gtk4::FileFilter::new();
        filtro.set_name(Some(nome));
        for mime in *mimes {
            filtro.add_mime_type(mime);
        }
        loja.append(&filtro);
    }
    loja
}

fn dialogo_arquivo(
    titulo: &str,
    rotulo_aceitar: &str,
    filtros: &[(&str, &[&str])],
    pasta_inicial: Option<&std::path::Path>,
) -> gtk4::FileDialog {
    let dialogo = gtk4::FileDialog::builder()
        .title(titulo)
        .accept_label(rotulo_aceitar)
        .modal(true)
        .build();
    if !filtros.is_empty() {
        dialogo.set_filters(Some(&filtros_dialogo(filtros)));
    }
    if let Some(pasta) = pasta_inicial {
        let pasta = if pasta.is_absolute() {
            pasta.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|atual| atual.join(pasta))
                .unwrap_or_else(|_| pasta.to_path_buf())
        };
        dialogo.set_initial_folder(Some(&gtk4::gio::File::for_path(pasta)));
    }
    dialogo
}

/// Cancelar não é erro: não faz nada nem marca alterado.
fn resultado_dialogo(
    resultado: Result<gtk4::gio::File, gtk4::glib::Error>,
    ao_escolher: impl FnOnce(PathBuf),
    ao_erro: impl FnOnce(String),
) {
    match resultado {
        Ok(arquivo) => {
            if let Some(caminho) = arquivo.path() {
                ao_escolher(caminho);
            }
        }
        Err(erro) => {
            let cancelado = matches!(
                erro.kind::<gtk4::DialogError>(),
                Some(gtk4::DialogError::Dismissed | gtk4::DialogError::Cancelled)
            );
            if !cancelado {
                ao_erro(erro.message().to_string());
            }
        }
    }
}

pub(super) fn abrir_arquivo(
    janela: &impl IsA<gtk4::Window>,
    titulo: &str,
    rotulo_aceitar: &str,
    filtros: &[(&str, &[&str])],
    pasta_inicial: Option<&std::path::Path>,
    ao_escolher: impl FnOnce(PathBuf) + 'static,
    ao_erro: impl FnOnce(String) + 'static,
) {
    let dialogo = dialogo_arquivo(titulo, rotulo_aceitar, filtros, pasta_inicial);
    dialogo.open(
        Some(janela.as_ref()),
        gtk4::gio::Cancellable::NONE,
        move |r| resultado_dialogo(r, ao_escolher, ao_erro),
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn salvar_arquivo(
    janela: &impl IsA<gtk4::Window>,
    titulo: &str,
    rotulo_aceitar: &str,
    filtros: &[(&str, &[&str])],
    pasta_inicial: Option<&std::path::Path>,
    nome_inicial: &str,
    ao_escolher: impl FnOnce(PathBuf) + 'static,
    ao_erro: impl FnOnce(String) + 'static,
) {
    let dialogo = dialogo_arquivo(titulo, rotulo_aceitar, filtros, pasta_inicial);
    dialogo.set_initial_name(Some(nome_inicial));
    dialogo.save(
        Some(janela.as_ref()),
        gtk4::gio::Cancellable::NONE,
        move |r| resultado_dialogo(r, ao_escolher, ao_erro),
    );
}

/// Escolher uma pasta (Configurações). Cancelar não muda nada.
pub(super) fn escolher_pasta(
    janela: &impl IsA<gtk4::Window>,
    titulo: &str,
    rotulo_aceitar: &str,
    pasta_inicial: Option<&std::path::Path>,
    ao_escolher: impl FnOnce(PathBuf) + 'static,
    ao_cancelar: impl FnOnce() + 'static,
) {
    let dialogo = dialogo_arquivo(titulo, rotulo_aceitar, &[], pasta_inicial);
    dialogo.select_folder(
        Some(janela.as_ref()),
        gtk4::gio::Cancellable::NONE,
        move |r| match r {
            Ok(arquivo) => {
                if let Some(caminho) = arquivo.path() {
                    ao_escolher(caminho);
                } else {
                    ao_cancelar();
                }
            }
            Err(_) => ao_cancelar(),
        },
    );
}
