//! Painel lateral de edição: fixo ao lado da folha, criado uma
//! vez e reutilizado. Mostra só o que serve pro que está
//! selecionado — preencher e editar texto não se misturam.
//! Todo número/controle tem nome: lupa é só zoom (barra de
//! cima); aqui tamanho de fonte é "Tamanho" com −/+.

use super::icones;
use bigpdfeditor::idioma::{preencher, Textos};
use bigpdfeditor::modelo::{Alinhamento, Cor, Familia, Formatacao, Retangulo};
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
    DadoGuardado,
    /// Dado guardado nomeado: 0 nome, 1 endereço, 2 telefone, 3 cidade.
    DadoNomeado(usize),
    LimparCampo,
    Espacamento(f64),
    RecuoPrimeiraLinha(bool),
    InserirImagem,
    SubstituirImagem,
    ApagarImagem,
    GirarImagem(i64),
    TamanhoImagemCm(bool, f64), // true = largura
    ManterProporcao(bool),
    /// Ajuste de imagem: 0 brilho, 1 contraste, 2 saturação,
    /// 3 transparência, 4 sombra (valor já na escala do modelo).
    AjusteImagem(u8, f64),
    PretoBranco(bool),
    VoltarOriginal,
    CortarImagem,
    ConfirmarCorte,
    CancelarCorte,
    PosicaoImagemCm(bool, f64),
    /// Alinhar na folha: 0 centro H, 1 centro V, 2 margem
    /// esquerda, 3 margem direita, 4 topo, 5 base.
    AlinharFolha(u8),
    /// Margem do layout em cm: 0 cima, 1 baixo, 2 esquerda, 3 direita.
    MargemCm(u8, f64),
    GirarPagina,
    ApagarPagina,
    InserirPaginaBranco,
}

/// O que está selecionado: decide a seção do painel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ContextoPainel {
    Campo,
    Paragrafo,
    Imagem,
    Nada,
}

/// Ajustes da imagem selecionada pro painel.
pub type AjustesImagem = (f64, f64, f64, bool, f64, f64, u32, u32, i64, bool);

/// Dados extras pro painel além da formatação.
#[derive(Default)]
pub struct PainelExtras {
    /// (índice, rótulo, valor) dos dados guardados preenchidos.
    pub dados: Vec<(usize, String, String)>,
    pub campo_tem_texto: bool,
    pub imagem_area: Option<Retangulo>,
    /// (brilho, contraste, saturação, preto/branco,
    /// transparência, sombra, px largura, px altura, rotação,
    /// cortando)
    pub imagem_ajustes: Option<AjustesImagem>,
    pub fonte_original: Option<String>,
    /// Margens do layout (pt): cima, baixo, esquerda, direita.
    pub margens: (f64, f64, f64, f64),
}

pub struct Barra {
    pub caixa: gtk4::Box,
    titulo: gtk4::Label,
    secao_formato: gtk4::Box,
    secao_campo: gtk4::Box,
    secao_paragrafo: gtk4::Box,
    secao_imagem: gtk4::Box,
    secao_documento: gtk4::Box,
    secao_alinhamento: gtk4::Box,
    rotulo_alinhar_folha: gtk4::Label,
    botoes_alinhar: Vec<gtk4::Button>,
    rotulo_layout: gtk4::Label,
    rotulos_margens: Vec<gtk4::Label>,
    margens_cm: Vec<gtk4::SpinButton>,
    fonte: gtk4::DropDown,
    rotulo_fonte: gtk4::Label,
    rotulo_fonte_original: gtk4::Label,
    rotulo_tamanho: gtk4::Label,
    menor: gtk4::Button,
    maior: gtk4::Button,
    rotulo_cor: gtk4::Label,
    cores: Vec<gtk4::Button>,
    outra_cor: gtk4::ColorDialogButton,
    tamanho: gtk4::Label,
    negrito: gtk4::ToggleButton,
    italico: gtk4::ToggleButton,
    sublinhado: gtk4::ToggleButton,
    alinhamentos: [gtk4::ToggleButton; 4],
    aplicar_todos: gtk4::Button,
    botao_dado: gtk4::Button,
    rotulo_dados: gtk4::Label,
    botoes_dados: Vec<gtk4::Button>,
    botao_limpar: gtk4::Button,
    rotulo_espacamento: gtk4::Label,
    espacamento: gtk4::DropDown,
    recuo: gtk4::CheckButton,
    botao_inserir_imagem: gtk4::Button,
    botao_substituir: gtk4::Button,
    botao_apagar: gtk4::Button,
    botao_girar_esq: gtk4::Button,
    botao_girar_dir: gtk4::Button,
    rotulo_largura_cm: gtk4::Label,
    largura_cm: gtk4::SpinButton,
    rotulo_altura_cm: gtk4::Label,
    altura_cm: gtk4::SpinButton,
    manter_proporcao: gtk4::CheckButton,
    botao_cortar: gtk4::Button,
    botao_confirmar_corte: gtk4::Button,
    botao_cancelar_corte: gtk4::Button,
    rotulos_ajustes: Vec<gtk4::Label>,
    ajustes: Vec<gtk4::Scale>,
    preto_branco: gtk4::CheckButton,
    botao_voltar_original: gtk4::Button,
    rotulo_propriedades: gtk4::Label,
    propriedades: gtk4::Label,
    rotulo_pos_x: gtk4::Label,
    pos_x_cm: gtk4::SpinButton,
    rotulo_pos_y: gtk4::Label,
    pos_y_cm: gtk4::SpinButton,
    botao_girar_pagina: gtk4::Button,
    botao_apagar_pagina: gtk4::Button,
    botao_inserir_pagina: gtk4::Button,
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
    texto.set_wrap(true);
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

fn etiqueta(texto: &str) -> gtk4::Label {
    let rotulo = gtk4::Label::new(Some(texto));
    rotulo.set_xalign(0.0);
    rotulo
}

/// Valores enxutos de espaçamento entre linhas.
pub const ESPACAMENTOS: [f64; 4] = [1.0, 1.15, 1.5, 2.0];
/// Recuo da primeira linha quando ligado: 1,25 cm em pontos.
pub const RECUO_PT: f64 = 35.43;

impl Barra {
    pub fn new(textos: &Textos, ao_agir: Rc<dyn Fn(AcaoBarra)>) -> Rc<Barra> {
        let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        caixa.add_css_class("painel-lateral");
        caixa.set_size_request(180, -1);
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
        let rotulo_fonte = etiqueta(textos.fonte);
        secao_formato.append(&rotulo_fonte);
        let fonte =
            gtk4::DropDown::from_strings(&[textos.sem_serifa, textos.com_serifa, textos.mono]);
        fonte.set_tooltip_text(Some(textos.fonte));
        secao_formato.append(&fonte);
        let rotulo_fonte_original = etiqueta("");
        rotulo_fonte_original.add_css_class("dim-label");
        rotulo_fonte_original.set_wrap(true);
        secao_formato.append(&rotulo_fonte_original);

        // Tamanho nomeado, −/+ sem lupa (lupa é zoom, na barra
        // de cima): o "11" solto era lido como zoom.
        let rotulo_tamanho = etiqueta(textos.tamanho_padrao_rotulo);
        secao_formato.append(&rotulo_tamanho);
        let linha_tamanho = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
        let menor = icones::botao("minus", textos.diminuir_fonte);
        let tamanho = gtk4::Label::new(Some("11"));
        tamanho.set_width_chars(4);
        tamanho.set_xalign(0.5);
        tamanho.set_tooltip_text(Some(textos.tamanho_padrao_rotulo));
        let maior = icones::botao("plus", textos.aumentar_fonte);
        linha_tamanho.append(&menor);
        linha_tamanho.append(&tamanho);
        linha_tamanho.append(&maior);
        secao_formato.append(&linha_tamanho);

        let rotulo_cor = etiqueta(textos.cor_padrao_rotulo);
        secao_formato.append(&rotulo_cor);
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
            let classe = format!("amostra-{}", cor.para_hex().trim_start_matches('#'));
            botao.add_css_class(&classe);
            botao.set_size_request(20, 20);
            botao.set_valign(gtk4::Align::Center);
            let provedor = gtk4::CssProvider::new();
            provedor.load_from_data(&format!(
                ".{classe} {{ background: {}; border-radius: 50%; min-width: 16px; min-height: 16px; border: none; padding: 0; }}",
                cor.para_hex()
            ));
            if let Some(tela) = gtk4::gdk::Display::default() {
                gtk4::style_context_add_provider_for_display(
                    &tela,
                    &provedor,
                    gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
                );
            }
            let agir = ao_agir.clone();
            botao.connect_clicked(move |_| agir(AcaoBarra::Cor(cor)));
            linha_cores.append(&botao);
            cores.push(botao);
        }
        let outra_cor = gtk4::ColorDialogButton::new(Some(gtk4::ColorDialog::new()));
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

        // --- Parágrafo: espaçamento e recuo ---
        let secao_paragrafo = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        let rotulo_espacamento = etiqueta(textos.espacamento_linhas);
        secao_paragrafo.append(&rotulo_espacamento);
        let espacamento = gtk4::DropDown::from_strings(&["1", "1,15", "1,5", "2"]);
        espacamento.set_tooltip_text(Some(textos.espacamento_linhas));
        secao_paragrafo.append(&espacamento);
        let recuo = gtk4::CheckButton::with_label(textos.recuo_primeira_linha);
        secao_paragrafo.append(&recuo);
        caixa.append(&secao_paragrafo);

        // --- Preencher (campo) ---
        // Data e Assinatura moram na barra de cima, não aqui.
        let secao_campo = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        let botao_dado = gtk4::Button::new();
        botao_dado.add_css_class("suggested-action");
        secao_campo.append(&botao_dado);
        let rotulo_dados = etiqueta(textos.dados_guardados);
        secao_campo.append(&rotulo_dados);
        let mut botoes_dados = Vec::new();
        for _ in 0..4 {
            let botao = botao_nomeado("forms", "");
            secao_campo.append(&botao);
            botoes_dados.push(botao);
        }
        let botao_limpar = botao_nomeado("eraser", textos.limpar_campo);
        secao_campo.append(&botao_limpar);
        caixa.append(&secao_campo);

        // --- Imagem ---
        let secao_imagem = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        let botao_girar_esq = botao_nomeado("rotate", textos.girar_esquerda);
        let botao_girar_dir = botao_nomeado("rotate-clockwise", textos.girar_direita);
        let rotulo_largura_cm = etiqueta(textos.largura_cm);
        let largura_cm = gtk4::SpinButton::with_range(0.1, 200.0, 0.1);
        largura_cm.set_digits(1);
        let rotulo_altura_cm = etiqueta(textos.altura_cm);
        let altura_cm = gtk4::SpinButton::with_range(0.1, 200.0, 0.1);
        altura_cm.set_digits(1);
        let manter_proporcao = gtk4::CheckButton::with_label(textos.manter_proporcao);
        manter_proporcao.set_active(true);
        let botao_cortar = botao_nomeado("photo", textos.cortar_imagem);
        let botao_confirmar_corte = botao_nomeado("photo", textos.confirmar_corte);
        let botao_cancelar_corte = botao_nomeado("x", textos.cancelar_corte);
        let mut rotulos_ajustes = Vec::new();
        let mut ajustes = Vec::new();
        for (rotulo, minimo, maximo, valor) in [
            (textos.brilho, -100.0, 100.0, 0.0),
            (textos.contraste, -100.0, 100.0, 0.0),
            (textos.saturacao, 0.0, 200.0, 100.0),
            (textos.transparencia, 0.0, 100.0, 0.0),
            (textos.sombra, 0.0, 100.0, 0.0),
        ] {
            rotulos_ajustes.push(etiqueta(rotulo));
            let escala =
                gtk4::Scale::with_range(gtk4::Orientation::Horizontal, minimo, maximo, 1.0);
            escala.set_value(valor);
            escala.set_draw_value(true);
            escala.set_value_pos(gtk4::PositionType::Right);
            ajustes.push(escala);
        }
        let preto_branco = gtk4::CheckButton::with_label(textos.preto_branco);
        let botao_voltar_original = botao_nomeado("arrow-back-up", textos.voltar_original);
        let rotulo_propriedades = etiqueta(textos.propriedades);
        let propriedades = etiqueta("");
        propriedades.add_css_class("dim-label");
        propriedades.set_wrap(true);
        let rotulo_pos_x = etiqueta(textos.posicao_x_cm);
        let pos_x_cm = gtk4::SpinButton::with_range(0.0, 100.0, 0.1);
        pos_x_cm.set_digits(1);
        let rotulo_pos_y = etiqueta(textos.posicao_y_cm);
        let pos_y_cm = gtk4::SpinButton::with_range(0.0, 100.0, 0.1);
        pos_y_cm.set_digits(1);
        let botao_substituir = botao_nomeado("photo", textos.substituir_imagem);
        let botao_apagar = botao_nomeado("x", textos.apagar_imagem);
        for widget in [
            botao_girar_esq.clone().upcast::<gtk4::Widget>(),
            botao_girar_dir.clone().upcast(),
            rotulo_largura_cm.clone().upcast(),
            largura_cm.clone().upcast(),
            rotulo_altura_cm.clone().upcast(),
            altura_cm.clone().upcast(),
            manter_proporcao.clone().upcast(),
            botao_cortar.clone().upcast(),
            botao_confirmar_corte.clone().upcast(),
            botao_cancelar_corte.clone().upcast(),
        ] {
            secao_imagem.append(&widget);
        }
        for (rotulo, escala) in rotulos_ajustes.iter().zip(ajustes.iter()) {
            secao_imagem.append(rotulo);
            secao_imagem.append(escala);
        }
        secao_imagem.append(&preto_branco);
        secao_imagem.append(&botao_voltar_original);
        secao_imagem.append(&rotulo_propriedades);
        secao_imagem.append(&propriedades);
        secao_imagem.append(&rotulo_pos_x);
        secao_imagem.append(&pos_x_cm);
        secao_imagem.append(&rotulo_pos_y);
        secao_imagem.append(&pos_y_cm);
        secao_imagem.append(&botao_substituir);
        secao_imagem.append(&botao_apagar);
        caixa.append(&secao_imagem);

        // --- Nada selecionado: o básico do documento ---
        let secao_documento = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        let botao_inserir_imagem = botao_nomeado("photo", textos.inserir_imagem);
        let botao_girar_pagina = botao_nomeado("rotate-clockwise", textos.girar_pagina);
        let botao_inserir_pagina = botao_nomeado("file-plus", textos.inserir_pagina_branco);
        let botao_apagar_pagina = botao_nomeado("trash", textos.apagar_pagina);
        secao_documento.append(&botao_inserir_imagem);
        secao_documento.append(&botao_girar_pagina);
        secao_documento.append(&botao_inserir_pagina);
        secao_documento.append(&botao_apagar_pagina);
        // Layout da página: margens em cm pros alinhamentos e
        // pro refluxo do parágrafo editado.
        let rotulo_layout = etiqueta(textos.layout_pagina);
        secao_documento.append(&rotulo_layout);
        let mut rotulos_margens = Vec::new();
        let mut margens_cm = Vec::new();
        for rotulo in [
            textos.margem_superior_cm,
            textos.margem_inferior_cm,
            textos.margem_esquerda_cm,
            textos.margem_direita_cm,
        ] {
            let etiqueta_margem = etiqueta(rotulo);
            secao_documento.append(&etiqueta_margem);
            rotulos_margens.push(etiqueta_margem);
            let spin = gtk4::SpinButton::with_range(0.0, 10.0, 0.1);
            spin.set_digits(1);
            spin.set_value(2.0);
            secao_documento.append(&spin);
            margens_cm.push(spin);
        }
        caixa.append(&secao_documento);

        // --- Alinhar na folha (imagem e parágrafo) ---
        let secao_alinhamento = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        let rotulo_alinhar_folha = etiqueta(textos.alinhar_na_folha);
        secao_alinhamento.append(&rotulo_alinhar_folha);
        let mut botoes_alinhar = Vec::new();
        for (icone, rotulo) in [
            ("align-center", textos.centro_horizontal),
            ("align-center", textos.centro_vertical),
            ("align-left", textos.margem_esquerda),
            ("align-right", textos.margem_direita),
            ("align-left", textos.topo_folha),
            ("align-left", textos.base_folha),
        ] {
            let botao = botao_nomeado(icone, rotulo);
            secao_alinhamento.append(&botao);
            botoes_alinhar.push(botao);
        }
        caixa.append(&secao_alinhamento);

        let barra = Rc::new(Barra {
            caixa,
            titulo,
            secao_formato,
            secao_campo,
            secao_paragrafo,
            secao_imagem,
            secao_documento,
            secao_alinhamento,
            rotulo_alinhar_folha,
            botoes_alinhar,
            rotulo_layout,
            rotulos_margens,
            margens_cm,
            fonte,
            rotulo_fonte,
            rotulo_fonte_original,
            rotulo_tamanho,
            menor,
            maior,
            rotulo_cor,
            cores,
            outra_cor,
            tamanho,
            negrito,
            italico,
            sublinhado,
            alinhamentos,
            aplicar_todos,
            botao_dado,
            rotulo_dados,
            botoes_dados,
            botao_limpar,
            rotulo_espacamento,
            espacamento,
            recuo,
            botao_inserir_imagem,
            botao_substituir,
            botao_apagar,
            botao_girar_esq,
            botao_girar_dir,
            rotulo_largura_cm,
            largura_cm,
            rotulo_altura_cm,
            altura_cm,
            manter_proporcao,
            botao_cortar,
            botao_confirmar_corte,
            botao_cancelar_corte,
            rotulos_ajustes,
            ajustes,
            preto_branco,
            botao_voltar_original,
            rotulo_propriedades,
            propriedades,
            rotulo_pos_x,
            pos_x_cm,
            rotulo_pos_y,
            pos_y_cm,
            botao_girar_pagina,
            botao_apagar_pagina,
            botao_inserir_pagina,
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
            let barra2 = barra.clone();
            barra.outra_cor.connect_rgba_notify(move |botao| {
                if barra2.atualizando.get() {
                    return;
                }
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
            let barra = barra.clone();
            let agir = ao_agir.clone();
            barra
                .espacamento
                .clone()
                .connect_selected_notify(move |drop| {
                    if barra.atualizando.get() {
                        return;
                    }
                    let valor = ESPACAMENTOS
                        .get(drop.selected() as usize)
                        .copied()
                        .unwrap_or(1.0);
                    agir(AcaoBarra::Espacamento(valor));
                });
        }
        {
            let barra = barra.clone();
            let agir = ao_agir.clone();
            barra.recuo.clone().connect_toggled(move |botao| {
                if !barra.atualizando.get() {
                    agir(AcaoBarra::RecuoPrimeiraLinha(botao.is_active()));
                }
            });
        }
        {
            let barra = barra.clone();
            let agir = ao_agir.clone();
            barra
                .manter_proporcao
                .clone()
                .connect_toggled(move |botao| {
                    if !barra.atualizando.get() {
                        agir(AcaoBarra::ManterProporcao(botao.is_active()));
                    }
                });
        }
        for (spin, largura) in [
            (barra.largura_cm.clone(), true),
            (barra.altura_cm.clone(), false),
        ] {
            let barra = barra.clone();
            let agir = ao_agir.clone();
            spin.connect_value_changed(move |spin| {
                if !barra.atualizando.get() {
                    agir(AcaoBarra::TamanhoImagemCm(largura, spin.value()));
                }
            });
        }
        for (i, escala) in barra.ajustes.iter().enumerate() {
            let barra2 = barra.clone();
            let agir = ao_agir.clone();
            escala.connect_value_changed(move |escala| {
                if !barra2.atualizando.get() {
                    let valor = match i {
                        0 | 1 => escala.value() / 100.0,
                        2 => escala.value() / 100.0,
                        _ => escala.value() / 100.0,
                    };
                    agir(AcaoBarra::AjusteImagem(i as u8, valor));
                }
            });
        }
        {
            let barra2 = barra.clone();
            let agir = ao_agir.clone();
            barra.preto_branco.clone().connect_toggled(move |botao| {
                if !barra2.atualizando.get() {
                    agir(AcaoBarra::PretoBranco(botao.is_active()));
                }
            });
        }
        for (spin, x) in [
            (barra.pos_x_cm.clone(), true),
            (barra.pos_y_cm.clone(), false),
        ] {
            let barra2 = barra.clone();
            let agir = ao_agir.clone();
            spin.connect_value_changed(move |spin| {
                if !barra2.atualizando.get() {
                    agir(AcaoBarra::PosicaoImagemCm(x, spin.value()));
                }
            });
        }
        for (botao, acao) in [
            (barra.aplicar_todos.clone(), AcaoBarra::AplicarEmTodos),
            (barra.botao_dado.clone(), AcaoBarra::DadoGuardado),
            (barra.botao_limpar.clone(), AcaoBarra::LimparCampo),
            (barra.botao_inserir_imagem.clone(), AcaoBarra::InserirImagem),
            (barra.botao_substituir.clone(), AcaoBarra::SubstituirImagem),
            (barra.botao_apagar.clone(), AcaoBarra::ApagarImagem),
            (barra.botao_girar_esq.clone(), AcaoBarra::GirarImagem(-90)),
            (barra.botao_girar_dir.clone(), AcaoBarra::GirarImagem(90)),
            (barra.botao_cortar.clone(), AcaoBarra::CortarImagem),
            (
                barra.botao_confirmar_corte.clone(),
                AcaoBarra::ConfirmarCorte,
            ),
            (barra.botao_cancelar_corte.clone(), AcaoBarra::CancelarCorte),
            (
                barra.botao_voltar_original.clone(),
                AcaoBarra::VoltarOriginal,
            ),
            (barra.botao_girar_pagina.clone(), AcaoBarra::GirarPagina),
            (barra.botao_apagar_pagina.clone(), AcaoBarra::ApagarPagina),
            (
                barra.botao_inserir_pagina.clone(),
                AcaoBarra::InserirPaginaBranco,
            ),
        ] {
            let agir = ao_agir.clone();
            botao.connect_clicked(move |_| agir(acao));
        }
        for (i, botao) in barra.botoes_alinhar.iter().enumerate() {
            let agir = ao_agir.clone();
            botao.connect_clicked(move |_| agir(AcaoBarra::AlinharFolha(i as u8)));
        }
        for (i, spin) in barra.margens_cm.iter().enumerate() {
            let barra2 = barra.clone();
            let agir = ao_agir.clone();
            spin.connect_value_changed(move |spin| {
                if !barra2.atualizando.get() {
                    agir(AcaoBarra::MargemCm(i as u8, spin.value()));
                }
            });
        }
        for (i, botao) in barra.botoes_dados.iter().enumerate() {
            let agir = ao_agir.clone();
            botao.connect_clicked(move |_| agir(AcaoBarra::DadoNomeado(i)));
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
        self.rotulo_tamanho.set_text(textos.tamanho_padrao_rotulo);
        self.tamanho
            .set_tooltip_text(Some(textos.tamanho_padrao_rotulo));
        self.rotulo_cor.set_text(textos.cor_padrao_rotulo);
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
        self.rotulo_dados.set_text(textos.dados_guardados);
        rotulo_botao(&self.botao_limpar, textos.limpar_campo);
        self.rotulo_espacamento.set_text(textos.espacamento_linhas);
        self.espacamento
            .set_tooltip_text(Some(textos.espacamento_linhas));
        self.recuo.set_label(Some(textos.recuo_primeira_linha));
        rotulo_botao(&self.botao_inserir_imagem, textos.inserir_imagem);
        rotulo_botao(&self.botao_substituir, textos.substituir_imagem);
        rotulo_botao(&self.botao_apagar, textos.apagar_imagem);
        rotulo_botao(&self.botao_girar_esq, textos.girar_esquerda);
        rotulo_botao(&self.botao_girar_dir, textos.girar_direita);
        self.rotulo_alinhar_folha.set_text(textos.alinhar_na_folha);
        for (botao, rotulo) in self.botoes_alinhar.iter().zip([
            textos.centro_horizontal,
            textos.centro_vertical,
            textos.margem_esquerda,
            textos.margem_direita,
            textos.topo_folha,
            textos.base_folha,
        ]) {
            rotulo_botao(botao, rotulo);
        }
        self.rotulo_layout.set_text(textos.layout_pagina);
        for (rotulo, texto) in self.rotulos_margens.iter().zip([
            textos.margem_superior_cm,
            textos.margem_inferior_cm,
            textos.margem_esquerda_cm,
            textos.margem_direita_cm,
        ]) {
            rotulo.set_text(texto);
        }
        self.rotulo_largura_cm.set_text(textos.largura_cm);
        self.rotulo_altura_cm.set_text(textos.altura_cm);
        self.manter_proporcao
            .set_label(Some(textos.manter_proporcao));
        rotulo_botao(&self.botao_cortar, textos.cortar_imagem);
        rotulo_botao(&self.botao_confirmar_corte, textos.confirmar_corte);
        rotulo_botao(&self.botao_cancelar_corte, textos.cancelar_corte);
        for (rotulo, texto) in self.rotulos_ajustes.iter().zip([
            textos.brilho,
            textos.contraste,
            textos.saturacao,
            textos.transparencia,
            textos.sombra,
        ]) {
            rotulo.set_text(texto);
        }
        self.preto_branco.set_label(Some(textos.preto_branco));
        rotulo_botao(&self.botao_voltar_original, textos.voltar_original);
        self.rotulo_propriedades.set_text(textos.propriedades);
        self.rotulo_pos_x.set_text(textos.posicao_x_cm);
        self.rotulo_pos_y.set_text(textos.posicao_y_cm);
        rotulo_botao(&self.botao_girar_pagina, textos.girar_pagina);
        rotulo_botao(&self.botao_apagar_pagina, textos.apagar_pagina);
        rotulo_botao(&self.botao_inserir_pagina, textos.inserir_pagina_branco);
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
        extras: &PainelExtras,
    ) {
        self.titulo.set_text(match contexto {
            ContextoPainel::Campo => textos.preencher,
            ContextoPainel::Paragrafo => textos.editar_texto,
            ContextoPainel::Imagem => textos.imagem,
            ContextoPainel::Nada => textos.documento,
        });
        let formato_visivel = matches!(contexto, ContextoPainel::Campo | ContextoPainel::Paragrafo);
        self.secao_formato.set_visible(formato_visivel);
        self.secao_paragrafo
            .set_visible(contexto == ContextoPainel::Paragrafo);
        self.secao_campo
            .set_visible(contexto == ContextoPainel::Campo);
        self.secao_imagem
            .set_visible(contexto == ContextoPainel::Imagem);
        self.secao_documento
            .set_visible(contexto == ContextoPainel::Nada);
        self.secao_alinhamento.set_visible(matches!(
            contexto,
            ContextoPainel::Imagem | ContextoPainel::Paragrafo
        ));
        // Itálico/sublinhado/alinhamento valem pros dois; campo
        // não tem justificado (linha única).
        self.italico.set_visible(formato_visivel);
        self.sublinhado.set_visible(formato_visivel);
        for (i, botao) in self.alinhamentos.iter().enumerate() {
            botao.set_visible(formato_visivel && (contexto == ContextoPainel::Paragrafo || i < 3));
        }
        self.aplicar_todos
            .set_visible(contexto == ContextoPainel::Campo);
        match &extras.fonte_original {
            Some(nome) if contexto == ContextoPainel::Paragrafo => {
                self.rotulo_fonte_original
                    .set_text(&preencher(textos.fonte_original, &[("nome", nome)]));
                self.rotulo_fonte_original.set_visible(true);
            }
            _ => self.rotulo_fonte_original.set_visible(false),
        }
        match dado_guardado {
            Some(rotulo) => {
                self.botao_dado.set_label(rotulo);
                self.botao_dado.set_visible(true);
            }
            None => self.botao_dado.set_visible(false),
        }
        // Dados guardados nomeados: só os preenchidos viram botão.
        self.rotulo_dados.set_visible(!extras.dados.is_empty());
        for (i, botao) in self.botoes_dados.iter().enumerate() {
            match extras.dados.iter().find(|(indice, _, _)| *indice == i) {
                Some((_, rotulo, valor)) => {
                    rotulo_botao(botao, &format!("{rotulo}: {valor}"));
                    botao.set_tooltip_text(Some(valor));
                    botao.set_visible(true);
                }
                None => botao.set_visible(false),
            }
        }
        self.botao_limpar.set_visible(extras.campo_tem_texto);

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
        let esp = ESPACAMENTOS
            .iter()
            .position(|v| (v - formato.espacamento_linhas).abs() < 0.01)
            .unwrap_or(0);
        self.espacamento.set_selected(esp as u32);
        self.recuo.set_active(formato.recuo_primeira_linha > 0.5);
        if let Some(area) = extras.imagem_area {
            self.largura_cm.set_value(area.largura * 2.54 / 72.0);
            self.altura_cm.set_value(area.altura * 2.54 / 72.0);
            self.pos_x_cm.set_value(area.x * 2.54 / 72.0);
            self.pos_y_cm.set_value(area.y * 2.54 / 72.0);
        }
        if let Some((brilho, contraste, saturacao, pb, transp, sombra, px, py, rotacao, cortando)) =
            extras.imagem_ajustes
        {
            let valores = [
                brilho * 100.0,
                contraste * 100.0,
                saturacao * 100.0,
                transp * 100.0,
                sombra * 100.0,
            ];
            for (escala, valor) in self.ajustes.iter().zip(valores) {
                escala.set_value(valor);
            }
            self.preto_branco.set_active(pb);
            self.botao_cortar.set_visible(!cortando);
            self.botao_confirmar_corte.set_visible(cortando);
            self.botao_cancelar_corte.set_visible(cortando);
            self.propriedades.set_text(&format!(
                "{}\n{}",
                preencher(
                    textos.dimensoes_px,
                    &[("largura", &px.to_string()), ("altura", &py.to_string()),],
                ),
                preencher(textos.rotacao_graus, &[("graus", &rotacao.to_string())],)
            ));
        }
        for (spin, pt) in self.margens_cm.iter().zip([
            extras.margens.0,
            extras.margens.1,
            extras.margens.2,
            extras.margens.3,
        ]) {
            spin.set_value(pt * 2.54 / 72.0);
        }
        self.atualizando.set(false);
    }
}
