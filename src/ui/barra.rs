//! Barra de formatação enxuta: uma só, criada uma vez e reutilizada.
//! Ela só muda de lugar: flutuando sobre o texto ou fixa no topo.

use super::icones;
use bigpdfeditor::idioma::Textos;
use bigpdfeditor::modelo::{Alinhamento, Cor, Familia, Formatacao};
use gtk4::prelude::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug)]
pub enum AcaoBarra {
    Fonte(Familia),
    Tamanho(f64),
    Cor(Cor),
    Negrito,
    Italico,
    Sublinhado,
    Alinhamento(Alinhamento),
    AplicarEmTodos,
}

pub struct Barra {
    pub caixa: gtk4::Box,
    fonte: gtk4::DropDown,
    menor: gtk4::Button,
    maior: gtk4::Button,
    cores: Vec<gtk4::Button>,
    outra_cor: gtk4::ColorButton,
    tamanho: gtk4::Label,
    negrito: gtk4::ToggleButton,
    italico: gtk4::ToggleButton,
    sublinhado: gtk4::ToggleButton,
    alinhamentos: [gtk4::ToggleButton; 4],
    aplicar_todos: gtk4::Button,
    atualizando: std::cell::Cell<bool>,
}

fn botao_alternar(icone: &str, dica: &str) -> gtk4::ToggleButton {
    let botao = gtk4::ToggleButton::new();
    botao.set_child(Some(&icones::imagem(icone, 16)));
    botao.set_tooltip_text(Some(dica));
    botao.add_css_class("flat");
    botao
}

impl Barra {
    pub fn new(textos: &Textos, ao_agir: Rc<dyn Fn(AcaoBarra)>) -> Rc<Barra> {
        let caixa = gtk4::Box::new(gtk4::Orientation::Horizontal, 2);
        caixa.add_css_class("barra-formatacao");
        caixa.set_margin_top(4);
        caixa.set_margin_bottom(4);
        caixa.set_margin_start(6);
        caixa.set_margin_end(6);

        caixa.append(&icones::imagem("typography", 16));
        let fonte =
            gtk4::DropDown::from_strings(&[textos.sem_serifa, textos.com_serifa, textos.mono]);
        fonte.set_tooltip_text(Some(textos.fonte));
        caixa.append(&fonte);

        let menor = icones::botao("zoom-out", textos.diminuir_fonte);
        let tamanho = gtk4::Label::new(Some("11"));
        tamanho.set_width_chars(4);
        let maior = icones::botao("zoom-in", textos.aumentar_fonte);
        caixa.append(&menor);
        caixa.append(&tamanho);
        caixa.append(&maior);

        caixa.append(&gtk4::Separator::new(gtk4::Orientation::Vertical));
        caixa.append(&icones::imagem("palette", 16));
        let mut cores = Vec::new();
        for (nome, cor) in [
            (textos.preto, Cor::PRETO),
            (textos.azul_caneta, Cor::AZUL_CANETA),
            (
                textos.vermelho,
                Cor {
                    r: 0.8,
                    g: 0.1,
                    b: 0.1,
                },
            ),
            (
                textos.verde,
                Cor {
                    r: 0.1,
                    g: 0.5,
                    b: 0.2,
                },
            ),
        ] {
            let botao = gtk4::Button::new();
            botao.set_tooltip_text(Some(nome));
            botao.add_css_class("flat");
            botao.add_css_class("amostra-cor");
            botao.set_size_request(20, 20);
            botao.set_valign(gtk4::Align::Center);
            let provedor = gtk4::CssProvider::new();
            provedor.load_from_data(&format!(
                ".amostra-cor {{ background: {}; border-radius: 50%; min-width: 16px; min-height: 16px; border: none; padding: 0; }}",
                cor.para_hex()
            ));
            botao
                .style_context()
                .add_provider(&provedor, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
            let agir = ao_agir.clone();
            botao.connect_clicked(move |_| agir(AcaoBarra::Cor(cor)));
            caixa.append(&botao);
            cores.push(botao);
        }
        let outra_cor = gtk4::ColorButton::new();
        outra_cor.set_tooltip_text(Some(textos.outra_cor));
        caixa.append(&outra_cor);

        caixa.append(&gtk4::Separator::new(gtk4::Orientation::Vertical));
        let negrito = botao_alternar("bold", textos.negrito);
        let italico = botao_alternar("italic", textos.italico);
        let sublinhado = botao_alternar("underline", textos.sublinhado);
        caixa.append(&negrito);
        caixa.append(&italico);
        caixa.append(&sublinhado);

        caixa.append(&gtk4::Separator::new(gtk4::Orientation::Vertical));
        let alinhamentos = [
            botao_alternar("align-left", textos.alinhar_esquerda),
            botao_alternar("align-center", textos.centralizar),
            botao_alternar("align-right", textos.alinhar_direita),
            botao_alternar("align-left-justified", textos.justificar),
        ];
        for (i, botao) in alinhamentos.iter().enumerate() {
            if i > 0 {
                botao.set_group(Some(&alinhamentos[0]));
            }
            caixa.append(botao);
        }

        let aplicar_todos = gtk4::Button::with_label(textos.aplicar_todos);
        aplicar_todos.set_tooltip_text(Some(textos.aplicar_todos_dica));
        aplicar_todos.add_css_class("flat");
        caixa.append(&aplicar_todos);

        let barra = Rc::new(Barra {
            caixa,
            fonte,
            menor,
            maior,
            cores,
            outra_cor,
            tamanho,
            negrito,
            italico,
            sublinhado,
            alinhamentos,
            aplicar_todos,
            atualizando: std::cell::Cell::new(false),
        });

        // Ligações (ignoram mudanças feitas por `mostrar`).
        {
            let barra = barra.clone();
            let agir = ao_agir.clone();
            let fonte_widget = barra.fonte.clone();
            fonte_widget.connect_selected_notify(move |fonte| {
                if barra.atualizando.get() {
                    return;
                }
                let familia = match fonte.selected() {
                    1 => Familia::ComSerifa,
                    2 => Familia::Mono,
                    _ => Familia::SemSerifa,
                };
                agir(AcaoBarra::Fonte(familia));
            });
        }
        {
            let agir = ao_agir.clone();
            barra
                .menor
                .connect_clicked(move |_| agir(AcaoBarra::Tamanho(-1.0)));
            let agir = ao_agir.clone();
            barra
                .maior
                .connect_clicked(move |_| agir(AcaoBarra::Tamanho(1.0)));
        }
        {
            let agir = ao_agir.clone();
            barra.outra_cor.connect_color_set(move |botao| {
                let rgba = botao.rgba();
                agir(AcaoBarra::Cor(Cor {
                    r: rgba.red() as f64,
                    g: rgba.green() as f64,
                    b: rgba.blue() as f64,
                }));
            });
        }
        for (botao, acao) in [
            (barra.negrito.clone(), AcaoBarra::Negrito),
            (barra.italico.clone(), AcaoBarra::Italico),
            (barra.sublinhado.clone(), AcaoBarra::Sublinhado),
        ] {
            let barra = barra.clone();
            let agir = ao_agir.clone();
            botao.connect_toggled(move |_| {
                if !barra.atualizando.get() {
                    agir(acao);
                }
            });
        }
        let valores = [
            Alinhamento::Esquerda,
            Alinhamento::Centro,
            Alinhamento::Direita,
            Alinhamento::Justificado,
        ];
        for (botao, valor) in barra.alinhamentos.clone().iter().zip(valores) {
            let barra = barra.clone();
            let agir = ao_agir.clone();
            botao.connect_toggled(move |botao| {
                if !barra.atualizando.get() && botao.is_active() {
                    agir(AcaoBarra::Alinhamento(valor));
                }
            });
        }
        {
            let agir = ao_agir.clone();
            barra
                .aplicar_todos
                .connect_clicked(move |_| agir(AcaoBarra::AplicarEmTodos));
        }
        barra
    }

    /// Troca todos os textos da barra pro idioma dado, sem recriar
    /// widget nenhum (a barra continua sendo uma só).
    pub fn retraduzir(&self, textos: &Textos) {
        self.atualizando.set(true);
        let selecionada = self.fonte.selected();
        self.fonte.set_model(Some(&gtk4::StringList::new(&[
            textos.sem_serifa,
            textos.com_serifa,
            textos.mono,
        ])));
        self.fonte.set_selected(selecionada);
        self.atualizando.set(false);
        self.fonte.set_tooltip_text(Some(textos.fonte));
        self.menor.set_tooltip_text(Some(textos.diminuir_fonte));
        self.maior.set_tooltip_text(Some(textos.aumentar_fonte));
        for (botao, nome) in self.cores.iter().zip([
            textos.preto,
            textos.azul_caneta,
            textos.vermelho,
            textos.verde,
        ]) {
            botao.set_tooltip_text(Some(nome));
        }
        self.outra_cor.set_tooltip_text(Some(textos.outra_cor));
        self.negrito.set_tooltip_text(Some(textos.negrito));
        self.italico.set_tooltip_text(Some(textos.italico));
        self.sublinhado.set_tooltip_text(Some(textos.sublinhado));
        for (botao, dica) in self.alinhamentos.iter().zip([
            textos.alinhar_esquerda,
            textos.centralizar,
            textos.alinhar_direita,
            textos.justificar,
        ]) {
            botao.set_tooltip_text(Some(dica));
        }
        self.aplicar_todos.set_label(textos.aplicar_todos);
        self.aplicar_todos
            .set_tooltip_text(Some(textos.aplicar_todos_dica));
    }

    /// Mostra a formatação atual sem disparar ações.
    pub fn mostrar(&self, formato: &Formatacao, contexto_campo: bool) {
        self.caixa.set_sensitive(true);
        self.atualizando.set(true);
        self.outra_cor.set_rgba(&gtk4::gdk::RGBA::new(
            formato.cor.r as f32,
            formato.cor.g as f32,
            formato.cor.b as f32,
            1.0,
        ));
        self.fonte.set_selected(match formato.familia {
            Familia::SemSerifa => 0,
            Familia::ComSerifa => 1,
            Familia::Mono => 2,
        });
        // Valor real do parágrafo, inclusive quebrado (10,5):
        // arredondar aqui fazia parecer que o clique mudou.
        let tamanho = formato.tamanho;
        self.tamanho.set_text(&if (tamanho.fract()).abs() < 0.01 {
            format!("{}", tamanho.round() as i64)
        } else {
            format!("{tamanho:.1}").replace('.', ",")
        });
        self.negrito.set_active(formato.negrito);
        self.italico.set_active(formato.italico);
        self.sublinhado.set_active(formato.sublinhado);
        let ativo = match formato.alinhamento {
            Alinhamento::Esquerda => 0,
            Alinhamento::Centro => 1,
            Alinhamento::Direita => 2,
            Alinhamento::Justificado => 3,
        };
        for (i, botao) in self.alinhamentos.iter().enumerate() {
            botao.set_active(i == ativo);
            botao.set_visible(!contexto_campo);
        }
        self.italico.set_visible(!contexto_campo);
        self.sublinhado.set_visible(!contexto_campo);
        self.aplicar_todos.set_visible(contexto_campo);
        self.atualizando.set(false);
    }
}
