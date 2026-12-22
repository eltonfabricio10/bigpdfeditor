//! Painel lateral de edição: fixo ao lado da folha, criado uma
//! vez e reutilizado. Mostra só o que serve pro que está
//! selecionado — preencher e editar texto não se misturam.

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
    DataHoje,
    Assinatura,
    DadoGuardado,
    InserirImagem,
    SubstituirImagem,
    ApagarImagem,
}

/// O que está selecionado: decide a seção do painel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ContextoPainel {
    Campo,
    Paragrafo,
    Imagem,
    Nada,
}

pub struct Barra {
    pub caixa: gtk4::Box,
    titulo: gtk4::Label,
    secao_formato: gtk4::Box,
    secao_campo: gtk4::Box,
    secao_imagem: gtk4::Box,
    secao_documento: gtk4::Box,
    fonte: gtk4::DropDown,
    rotulo_fonte: gtk4::Label,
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
    botao_data: gtk4::Button,
    botao_assinatura: gtk4::Button,
    botao_dado: gtk4::Button,
    botao_inserir_imagem: gtk4::Button,
    botao_substituir: gtk4::Button,
    botao_apagar: gtk4::Button,
    atualizando: std::cell::Cell<bool>,
}

fn botao_alternar(icone: &str, dica: &str) -> gtk4::ToggleButton {
    let botao = gtk4::ToggleButton::new();
    botao.set_child(Some(&icones::imagem(icone, 16)));
    botao.set_tooltip_text(Some(dica));
    botao
}

fn botao_nomeado(icone: &str, rotulo: &str) -> gtk4::Button {
    let caixa = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    caixa.append(&icones::imagem(icone, 16));
    let texto = gtk4::Label::new(Some(rotulo));
    texto.set_xalign(0.0);
    caixa.append(&texto);
    let botao = gtk4::Button::new();
    botao.set_child(Some(&caixa));
    botao
}

fn rotulo_botao(botao: &gtk4::Button, rotulo: &str) {
    if let Some(caixa) = botao.child().and_downcast::<gtk4::Box>() {
        if let Some(texto) = caixa.last_child().and_downcast::<gtk4::Label>() {
            texto.set_text(rotulo);
        }
    }
}

impl Barra {
    pub fn new(textos: &Textos, ao_agir: Rc<dyn Fn(AcaoBarra)>) -> Rc<Barra> {
        let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        caixa.add_css_class("painel-lateral");
        caixa.set_size_request(216, -1);
        caixa.set_margin_start(10);
        caixa.set_margin_end(10);
        caixa.set_margin_top(10);
        caixa.set_margin_bottom(10);

        let titulo = gtk4::Label::new(Some(textos.documento));
        titulo.add_css_class("title-4");
        titulo.set_xalign(0.0);
        caixa.append(&titulo);

        // --- Formatação (campo e parágrafo) ---
        let secao_formato = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        let rotulo_fonte = gtk4::Label::new(Some(textos.fonte));
        rotulo_fonte.set_xalign(0.0);
        secao_formato.append(&rotulo_fonte);
        let fonte =
            gtk4::DropDown::from_strings(&[textos.sem_serifa, textos.com_serifa, textos.mono]);
        fonte.set_tooltip_text(Some(textos.fonte));
        secao_formato.append(&fonte);

        let linha_tamanho = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
        let menor = icones::botao("zoom-out", textos.diminuir_fonte);
        let tamanho = gtk4::Label::new(Some("11"));
        tamanho.set_width_chars(4);
        tamanho.set_xalign(0.5);
        let maior = icones::botao("zoom-in", textos.aumentar_fonte);
        linha_tamanho.append(&menor);
        linha_tamanho.append(&tamanho);
        linha_tamanho.append(&maior);
        secao_formato.append(&linha_tamanho);

        let linha_cores = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
        linha_cores.append(&icones::imagem("palette", 16));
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
            linha_cores.append(&botao);
            cores.push(botao);
        }
        let outra_cor = gtk4::ColorButton::new();
        outra_cor.set_tooltip_text(Some(textos.outra_cor));
        linha_cores.append(&outra_cor);
        secao_formato.append(&linha_cores);

        let linha_estilo = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
        let negrito = botao_alternar("bold", textos.negrito);
        let italico = botao_alternar("italic", textos.italico);
        let sublinhado = botao_alternar("underline", textos.sublinhado);
        linha_estilo.append(&negrito);
        linha_estilo.append(&italico);
        linha_estilo.append(&sublinhado);
        secao_formato.append(&linha_estilo);

        let linha_alinhamento = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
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
            linha_alinhamento.append(botao);
        }
        secao_formato.append(&linha_alinhamento);

        let aplicar_todos = gtk4::Button::with_label(textos.aplicar_todos);
        aplicar_todos.set_tooltip_text(Some(textos.aplicar_todos_dica));
        secao_formato.append(&aplicar_todos);
        caixa.append(&secao_formato);

        // --- Preencher (campo) ---
        let secao_campo = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        let botao_data = botao_nomeado("calendar", textos.data_de_hoje);
        let botao_assinatura = botao_nomeado("signature", textos.assinatura_guardada);
        let botao_dado = gtk4::Button::new();
        botao_dado.add_css_class("suggested-action");
        secao_campo.append(&botao_data);
        secao_campo.append(&botao_assinatura);
        secao_campo.append(&botao_dado);
        caixa.append(&secao_campo);

        // --- Imagem ---
        let secao_imagem = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        let botao_substituir = botao_nomeado("photo", textos.substituir_imagem);
        let botao_apagar = botao_nomeado("x", textos.apagar_imagem);
        secao_imagem.append(&botao_substituir);
        secao_imagem.append(&botao_apagar);
        caixa.append(&secao_imagem);

        // --- Nada selecionado: o básico do documento ---
        let secao_documento = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        let botao_inserir_imagem = botao_nomeado("photo", textos.inserir_imagem);
        secao_documento.append(&botao_inserir_imagem);
        caixa.append(&secao_documento);

        let barra = Rc::new(Barra {
            caixa,
            titulo,
            secao_formato,
            secao_campo,
            secao_imagem,
            secao_documento,
            fonte,
            rotulo_fonte,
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
            botao_data,
            botao_assinatura,
            botao_dado,
            botao_inserir_imagem,
            botao_substituir,
            botao_apagar,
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
        for (botao, acao) in [
            (barra.aplicar_todos.clone(), AcaoBarra::AplicarEmTodos),
            (barra.botao_data.clone(), AcaoBarra::DataHoje),
            (barra.botao_assinatura.clone(), AcaoBarra::Assinatura),
            (barra.botao_dado.clone(), AcaoBarra::DadoGuardado),
            (barra.botao_inserir_imagem.clone(), AcaoBarra::InserirImagem),
            (barra.botao_substituir.clone(), AcaoBarra::SubstituirImagem),
            (barra.botao_apagar.clone(), AcaoBarra::ApagarImagem),
        ] {
            let agir = ao_agir.clone();
            botao.connect_clicked(move |_| agir(acao));
        }
        barra
    }

    /// Troca todos os textos do painel pro idioma dado, sem
    /// recriar widget nenhum.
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
        self.rotulo_fonte.set_text(textos.fonte);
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
        rotulo_botao(&self.botao_data, textos.data_de_hoje);
        rotulo_botao(&self.botao_assinatura, textos.assinatura_guardada);
        rotulo_botao(&self.botao_inserir_imagem, textos.inserir_imagem);
        rotulo_botao(&self.botao_substituir, textos.substituir_imagem);
        rotulo_botao(&self.botao_apagar, textos.apagar_imagem);
    }

    /// Mostra a seção do que está selecionado, com a formatação
    /// real, sem disparar ações. Preencher não mostra ferramenta
    /// de parágrafo e vice-versa.
    pub fn mostrar(
        &self,
        textos: &Textos,
        formato: &Formatacao,
        contexto: ContextoPainel,
        dado_guardado: Option<&str>,
    ) {
        self.titulo.set_text(match contexto {
            ContextoPainel::Campo => textos.preencher,
            ContextoPainel::Paragrafo => textos.editar_texto,
            ContextoPainel::Imagem => textos.imagem,
            ContextoPainel::Nada => textos.documento,
        });
        let formato_visivel = matches!(contexto, ContextoPainel::Campo | ContextoPainel::Paragrafo);
        self.secao_formato.set_visible(formato_visivel);
        self.secao_campo
            .set_visible(contexto == ContextoPainel::Campo);
        self.secao_imagem
            .set_visible(contexto == ContextoPainel::Imagem);
        self.secao_documento
            .set_visible(contexto == ContextoPainel::Nada);
        self.italico
            .set_visible(contexto == ContextoPainel::Paragrafo);
        self.sublinhado
            .set_visible(contexto == ContextoPainel::Paragrafo);
        for botao in &self.alinhamentos {
            botao.set_visible(contexto == ContextoPainel::Paragrafo);
        }
        self.aplicar_todos
            .set_visible(contexto == ContextoPainel::Campo);
        match dado_guardado {
            Some(rotulo) => {
                self.botao_dado.set_label(rotulo);
                self.botao_dado.set_visible(true);
            }
            None => self.botao_dado.set_visible(false),
        }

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
        }
        self.atualizando.set(false);
    }
}
