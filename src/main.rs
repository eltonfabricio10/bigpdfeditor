mod ui;

use gtk4::prelude::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

fn main() -> gtk4::glib::ExitCode {
    // Arquivo local é o caso do app: sem depender do gvfs, a caixa
    // de abrir/salvar funciona mesmo em sistema enxuto sem ele.
    if std::env::var_os("GIO_USE_VFS").is_none() {
        std::env::set_var("GIO_USE_VFS", "local");
    }
    let aplicativo = libadwaita::Application::builder()
        .application_id("br.bigpdfeditor.Editor")
        .flags(gtk4::gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    // Uma janela só: clicar no ícone de novo traz a mesma pra
    // frente; abrir outro arquivo usa a mesma janela (com aviso
    // se houver edição não salva).
    let janela: Rc<RefCell<Option<ui::janela::JanelaApp>>> = Rc::new(RefCell::new(None));
    let inicial: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(
        std::env::args_os()
            .nth(1)
            .filter(|a| !a.to_string_lossy().starts_with('-'))
            .map(PathBuf::from),
    ));
    {
        let janela = janela.clone();
        let inicial = inicial.clone();
        aplicativo.connect_activate(move |aplicativo| {
            let mut guardada = janela.borrow_mut();
            match guardada.as_ref() {
                Some(existente) => existente.apresentar(),
                None => {
                    *guardada = Some(ui::janela::construir(
                        aplicativo,
                        inicial.borrow_mut().take(),
                    ));
                }
            }
        });
    }
    {
        let janela = janela.clone();
        aplicativo.connect_open(move |aplicativo, arquivos, _| {
            let caminho = arquivos.first().and_then(|f| f.path());
            let mut guardada = janela.borrow_mut();
            match (guardada.as_ref(), caminho) {
                (Some(existente), Some(caminho)) => existente.abrir_arquivo(caminho),
                (Some(existente), None) => existente.apresentar(),
                (None, caminho) => {
                    *guardada = Some(ui::janela::construir(aplicativo, caminho));
                }
            }
        });
    }
    aplicativo.run_with_args(&["bigpdfeditor"])
}
