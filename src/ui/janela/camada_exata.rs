//! Camada absoluta dos editores sobre a folha.
//!
//! `GtkFixed` aloca o tamanho natural do filho: `size_request`
//! é só o mínimo. Num campo reconhecido de 16 px, o `GtkEntry`
//! natural (fonte + padding + borda) media 22 px e a borda
//! crescia pra baixo ao editar (foto registrada, campo
//! EXPERIENCIA PROFISSIONAL). Aqui quem manda é a caixa
//! reconhecida: posição e tamanho exatos, sem crescer.

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;

/// (x, y, tamanho exato) — sem tamanho, usa o natural
/// (botão de sugestão, cujo rótulo manda na largura).
type Posicao = (i32, i32, Option<(i32, i32)>);

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct CamadaExataLayout {
        pub posicoes: RefCell<HashMap<String, Posicao>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CamadaExataLayout {
        const NAME: &'static str = "BigPdfEditorCamadaExataLayout";
        type Type = super::CamadaExataLayout;
        type ParentType = gtk4::LayoutManager;
    }

    impl ObjectImpl for CamadaExataLayout {}

    impl LayoutManagerImpl for CamadaExataLayout {
        fn measure(
            &self,
            _widget: &gtk4::Widget,
            _orientation: gtk4::Orientation,
            _for_size: i32,
        ) -> (i32, i32, i32, i32) {
            // A camada é overlay da folha: não pede tamanho
            // próprio nem empurra a janela.
            (0, 0, -1, -1)
        }

        fn allocate(&self, widget: &gtk4::Widget, _width: i32, _height: i32, _baseline: i32) {
            let posicoes = self.posicoes.borrow();
            let mut filho = widget.first_child();
            while let Some(atual) = filho {
                filho = atual.next_sibling();
                if !atual.is_visible() {
                    continue;
                }
                let Some(&(x, y, tamanho)) = posicoes.get(&atual.widget_name().to_string()) else {
                    continue;
                };
                let (largura, altura) = match tamanho {
                    Some(tamanho) => tamanho,
                    None => {
                        let (_, natural, _, _) = atual.measure(gtk4::Orientation::Horizontal, -1);
                        let (_, natural_altura, _, _) =
                            atual.measure(gtk4::Orientation::Vertical, natural);
                        (natural, natural_altura)
                    }
                };
                let transform = gtk4::gsk::Transform::new()
                    .translate(&gtk4::graphene::Point::new(x as f32, y as f32));
                atual.allocate(largura.max(1), altura.max(1), -1, Some(transform));
            }
        }
    }
}

glib::wrapper! {
    pub struct CamadaExataLayout(ObjectSubclass<imp::CamadaExataLayout>)
        @extends gtk4::LayoutManager;
}

impl Default for CamadaExataLayout {
    fn default() -> Self {
        Self::new()
    }
}

impl CamadaExataLayout {
    pub fn new() -> Self {
        glib::Object::new()
    }

    /// Posição e tamanho exatos da caixa reconhecida.
    pub fn definir_exato(&self, widget: &gtk4::Widget, pos: (i32, i32, i32, i32)) {
        self.imp().posicoes.borrow_mut().insert(
            widget.widget_name().to_string(),
            (pos.0, pos.1, Some((pos.2.max(1), pos.3.max(1)))),
        );
        self.layout_changed();
    }

    /// Só a posição; o tamanho é o natural do widget.
    pub fn definir_posicao(&self, widget: &gtk4::Widget, pos: (i32, i32)) {
        self.imp()
            .posicoes
            .borrow_mut()
            .insert(widget.widget_name().to_string(), (pos.0, pos.1, None));
        self.layout_changed();
    }
}
