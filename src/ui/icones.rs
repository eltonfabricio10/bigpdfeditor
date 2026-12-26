//! Ícones Tabler (outline, MIT — ver THIRD-PARTY-LICENSES.md),
//! embutidos no binário. Só os necessários, carregados uma vez e
//! reutilizados; a cor segue o tema trocando `currentColor`.

use gtk4::gdk_pixbuf::Pixbuf;
use gtk4::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;

macro_rules! icone {
    ($nome:literal) => {
        (
            $nome,
            include_str!(concat!("../../assets/icons/", $nome, ".svg")),
        )
    };
}

const ICONES: &[(&str, &str)] = &[
    icone!("folder-open"),
    icone!("file-upload"),
    icone!("device-floppy"),
    icone!("arrow-back-up"),
    icone!("arrow-forward-up"),
    icone!("forms"),
    icone!("pencil"),
    icone!("calendar"),
    icone!("signature"),
    icone!("x"),
    icone!("bold"),
    icone!("italic"),
    icone!("underline"),
    icone!("align-left"),
    icone!("align-center"),
    icone!("align-right"),
    icone!("align-left-justified"),
    icone!("photo"),
    icone!("settings"),
    icone!("zoom-in"),
    icone!("zoom-out"),
    icone!("chevron-left"),
    icone!("chevron-right"),
    icone!("typography"),
    icone!("palette"),
    icone!("file-text"),
    icone!("minus"),
    icone!("plus"),
    icone!("rotate"),
    icone!("rotate-clockwise"),
    icone!("trash"),
    icone!("eraser"),
    icone!("layout-sidebar"),
    icone!("layout-sidebar-right"),
    icone!("eye"),
    icone!("eye-off"),
    icone!("sun-moon"),
    icone!("sun"),
    icone!("moon"),
    icone!("crop"),
    icone!("ruler"),
    icone!("sparkles"),
    icone!("info-circle"),
    icone!("user"),
    icone!("arrows-move"),
    icone!("layout"),
    icone!("folder"),
    icone!("file-x"),
    icone!("logout"),
    icone!("copy"),
    icone!("file-minus"),
    icone!("frame"),
    icone!("search"),
    icone!("restore"),
    icone!("help-circle"),
    icone!("clipboard"),
    icone!("layout-align-center"),
    icone!("layout-align-middle"),
    icone!("layout-align-left"),
    icone!("layout-align-right"),
    icone!("layout-align-top"),
    icone!("layout-align-bottom"),
    icone!("drag-drop"),
    icone!("files"),
    icone!("copy-plus"),
    icone!("square"),
    icone!("circle"),
    icone!("line"),
    icone!("arrow-narrow-right"),
    icone!("triangle"),
    icone!("cursor-text"),
    icone!("keyboard"),
    icone!("book-2"),
];

thread_local! {
    static CACHE: RefCell<HashMap<(String, bool), Pixbuf>> = RefCell::new(HashMap::new());
}

fn tema_escuro() -> bool {
    libadwaita::StyleManager::default().is_dark()
}

fn pixbuf_icone(nome: &str) -> Pixbuf {
    let escuro = tema_escuro();
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(p) = cache.get(&(nome.to_string(), escuro)) {
            return p.clone();
        }
        let svg = ICONES
            .iter()
            .find(|(n, _)| *n == nome)
            .map(|(_, s)| *s)
            .unwrap_or("");
        let cor = if escuro { "#f6f5f4" } else { "#2e3436" };
        let svg = svg.replace("currentColor", cor);
        // Sem librsvg o app não pode cair: ícone vira espaço vazio
        // e os botões continuam usáveis pela dica.
        let pixbuf = gtk4::gdk_pixbuf::PixbufLoader::with_type("svg")
            .ok()
            .and_then(|carregador| {
                carregador.set_size(128, 128);
                let _ = carregador.write(svg.as_bytes());
                let _ = carregador.close();
                carregador.pixbuf()
            })
            .unwrap_or_else(|| {
                gtk4::gdk_pixbuf::Pixbuf::new(gtk4::gdk_pixbuf::Colorspace::Rgb, true, 8, 1, 1)
                    .expect("pixbuf mínimo")
            });
        cache.insert((nome.to_string(), escuro), pixbuf.clone());
        pixbuf
    })
}

/// Imagem do ícone na cor do tema, tamanho em pixels.
/// Bico triangular do menu aberto (gosto do Elton: "eu
/// quero que seja assim"): todo popover do programa abre
/// com a setinha apontando pro botão/ponto clicado, em
/// qualquer tema e em RTL — quem desenha e posiciona é o
/// GTK, virando o lado perto da borda sem cortar o canto.
pub fn com_bico(popover: &gtk4::Popover) {
    popover.set_has_arrow(true);
}

/// DropDown do GTK nasce sem bico no popover interno dele
/// (provado em teste): liga a setinha igual aos menus
/// próprios, pra abrir tudo do mesmo jeito.
pub fn com_bico_dropdown(dropdown: &gtk4::DropDown) {
    let mut filho = dropdown.first_child();
    while let Some(widget) = filho {
        if let Ok(popover) = widget.clone().downcast::<gtk4::Popover>() {
            com_bico(&popover);
        }
        filho = widget.next_sibling();
    }
}

pub fn imagem(nome: &str, tamanho: i32) -> gtk4::Image {
    let pixbuf = pixbuf_icone(nome);
    let imagem = gtk4::Image::from_pixbuf(Some(&pixbuf));
    imagem.set_pixel_size(tamanho);
    // Ícone nunca é alvo: clique no meio dele tem que
    // chegar no botão (aba só com ícone não trocava).
    imagem.set_can_target(false);
    // Nome guardado pra trocar a cor quando o tema muda com o app aberto.
    imagem.set_widget_name(&format!("icone:{nome}:{tamanho}"));
    imagem
}

/// Ícone do aplicativo (o que o Elton mandou), embutido pra
/// tela vazia mostrar a cara do app sem depender de instalado.
pub fn textura_app() -> gtk4::gdk::Texture {
    let svg = include_str!("../../data/icons/hicolor/scalable/apps/br.bigpdfeditor.Editor.svg");
    let pixbuf = gtk4::gdk_pixbuf::PixbufLoader::with_type("svg")
        .ok()
        .and_then(|carregador| {
            carregador.set_size(256, 256);
            let _ = carregador.write(svg.as_bytes());
            let _ = carregador.close();
            carregador.pixbuf()
        })
        .unwrap_or_else(|| pixbuf_icone("file-text"));
    gtk4::gdk::Texture::for_pixbuf(&pixbuf)
}

/// Botão só com ícone e dica (já traduzida por quem chama).
pub fn botao(nome: &str, dica: &str) -> gtk4::Button {
    let botao = gtk4::Button::new();
    botao.set_child(Some(&imagem(nome, 18)));
    botao.set_tooltip_text(Some(dica));
    botao.update_property(&[gtk4::accessible::Property::Label(dica)]);
    botao.add_css_class("flat");
    botao
}

/// Recarrega os ícones de uma árvore de widgets na cor do tema
/// atual (troca claro/escuro com o app aberto).
pub fn atualizar_tema(raiz: &gtk4::Widget) {
    if let Some(imagem) = raiz.downcast_ref::<gtk4::Image>() {
        let nome = imagem.widget_name();
        if let Some(resto) = nome.strip_prefix("icone:")
            && let Some((icone, tamanho)) = resto.rsplit_once(':')
        {
            let tamanho: i32 = tamanho.parse().unwrap_or(18);
            imagem.set_from_pixbuf(Some(&pixbuf_icone(icone)));
            imagem.set_pixel_size(tamanho);
        }
    }
    let mut filho = raiz.first_child();
    while let Some(atual) = filho {
        atualizar_tema(&atual);
        filho = atual.next_sibling();
    }
}

/// Tema escolhido nas Configurações: automático segue o sistema.
pub fn aplicar_tema(tema: bigpdfeditor::config::Tema) {
    use bigpdfeditor::config::Tema;
    libadwaita::StyleManager::default().set_color_scheme(match tema {
        Tema::Automatico => libadwaita::ColorScheme::Default,
        Tema::Claro => libadwaita::ColorScheme::ForceLight,
        Tema::Escuro => libadwaita::ColorScheme::ForceDark,
    });
}
