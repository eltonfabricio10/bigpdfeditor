//! Parte de `janela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::acoes::{
    abrir_configuracoes, alinhar_na_folha, apagar_forma, apagar_imagem, apagar_pagina,
    duplicar_pagina, escolher_imagem, escolher_salvar, girar_imagem, girar_pagina,
    inserir_assinatura, inserir_data, inserir_forma, inserir_pagina_branco, tamanho_imagem_cm,
};
use super::super::barra::{AcaoBarra, Barra, ContextoPainel, PainelExtras, RECUO_PT};
use super::super::clique::{atualizar_arrasto, clicar_folha, comecar_arrasto, proximo_campo};
use super::super::dialogos::{
    abrir_com_confirmacao, confirmar_fechamento, confirmar_saida, pedir_senha,
};
use super::super::tela::{desenhar, deslocamento_em, guardar_cache, renderizar_pagina};
use super::*;
use super::{icones, motor};
use bigpdfeditor::config::Config;
use bigpdfeditor::historico::Historico;
use bigpdfeditor::idioma::{Idioma, Textos, preencher};
use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf, reflow};
use gtk4::cairo;
use gtk4::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;

pub struct JanelaApp {
    pub(super) app: Compartilhado,
    pub(super) widgets: Tela,
}

impl JanelaApp {
    pub fn apresentar(&self) {
        self.widgets.janela.present();
    }
    pub fn abrir_arquivo(&self, caminho: PathBuf) {
        self.widgets.janela.present();
        abrir_com_confirmacao(&self.app, &self.widgets, caminho);
    }
}

pub fn construir(
    aplicativo: &libadwaita::Application,
    arquivo_inicial: Option<PathBuf>,
) -> JanelaApp {
    instalar_css();
    let config = Config::carregar();
    icones::aplicar_tema(config.tema);
    let idioma = config.idioma_em_uso();
    aplicar_locale(idioma);
    let textos = idioma.textos();
    let app: Compartilhado = Rc::new(RefCell::new(App {
        config,
        idioma,
        estado: Estado::default(),
        historico: Historico::new(),
        documento: None,
        caminho: None,
        pagina: 0,
        tamanhos: Vec::new(),
        tamanhos_originais: Vec::new(),
        fontes_tela: HashMap::new(),
        fontes_temp: Vec::new(),
        fontes_registradas: HashMap::new(),
        manter_proporcao: true,
        cortando: None,
        inserindo_caixa_texto: false,
        inserindo_forma: None,
        guia: None,
        hover: None,
        mostrar_margens: false,
        margem_hover: None,
        selecao_area: None,
        espaco: false,
        zoom: 1.0,
        zoom_previa: false,
        escala_tela: 1.0,
        selecao: Selecao::Nenhuma,
        mesa: Mesa::Preencher,
        editando_bloco: false,
        edicao_congelada: None,
        editando_campo: false,
        paginas_detectadas: HashSet::new(),
        detectando: HashSet::new(),
        imagens_originais: Vec::new(),
        cache: HashMap::new(),
        cache_ordem: VecDeque::new(),
        superficies_imagem: HashMap::new(),
        superficies_imagem_ordem: VecDeque::new(),
        retrato_pendente: false,
        arrasto: None,
        alterado: false,
        original_desatualizado: false,
        impressao_original: None,
        salvando: false,
        senha: None,
        cifrado: false,
        caminhos: Vec::new(),
    }));

    let janela = libadwaita::ApplicationWindow::new(aplicativo);
    janela.set_title(Some("BigPDFEditor"));
    // Ícone da janela/taskbar: casa com o .desktop instalado
    // (Wayland usa o application_id; X11, o nome do ícone).
    janela.set_icon_name(Some("br.bigpdfeditor.Editor"));
    // Geometria guardada do programa, restaurada antes de
    // mostrar pra não piscar nem pular. Posição é do
    // compositor (Wayland): tamanho e maximizada são nossos.
    let (geo_largura, geo_altura, geo_maximizada, geo_painel) = {
        let a = app.borrow();
        (
            if a.config.janela_largura > 0 {
                a.config.janela_largura
            } else {
                1100
            },
            if a.config.janela_altura > 0 {
                a.config.janela_altura
            } else {
                800
            },
            a.config.janela_maximizada,
            a.config.painel_abertura(),
        )
    };
    janela.set_default_size(geo_largura, geo_altura);
    if geo_maximizada {
        janela.maximize();
    }

    // --- Barra de título separada da barra de ferramentas
    // (decisão do Elton em 2026-12-23: misturar as duas ficou
    // ruim). Título do documento em cima; ferramentas na
    // linha de baixo, nesta ordem: Menu | Abrir | Salvar
    // cópia | Desfazer/Refazer | Data | Assinatura | lupa −
    // percentual lupa + | página atual/total |
    // mostrar/ocultar lateral. Tudo nomeado ou com dica.
    // Configurações e Inserir imagem moram no menu.
    let cabecalho = libadwaita::HeaderBar::new();
    let titulo = libadwaita::WindowTitle::new("BigPDFEditor", "");
    cabecalho.set_title_widget(Some(&titulo));
    let ferramentas = gtk4::Box::new(gtk4::Orientation::Horizontal, 2);
    ferramentas.set_margin_start(6);
    ferramentas.set_margin_end(6);
    ferramentas.set_margin_top(2);
    ferramentas.set_margin_bottom(2);
    let barra_classica = gtk4::Box::new(gtk4::Orientation::Horizontal, 2);
    barra_classica.set_margin_start(6);
    barra_classica.set_visible(app.borrow().config.barra_classica);
    let menu = gtk4::MenuButton::new();
    // Igual aos outros botões da barra: sem fundo parado,
    // fundo só no hover/clique/aberto.
    menu.add_css_class("flat");
    menu.set_visible(!app.borrow().config.barra_classica);
    menu.set_icon_name("open-menu-symbolic");
    menu.set_tooltip_text(Some(textos.menu));
    let abrir = icones::botao("folder-open", textos.abrir_pdf_dica);
    let salvar = icones::botao("device-floppy", textos.salvar_copia_dica);
    let desfazer = icones::botao("arrow-back-up", textos.desfazer_dica);
    let refazer = icones::botao("arrow-forward-up", textos.refazer_dica);
    // Seletor de mesa: dois botões ligados, nomeados, estado
    // visível. Preencher é o uso pesado: nasce nela.
    let mesa_preencher = gtk4::ToggleButton::with_label(textos.preencher);
    let mesa_editar = gtk4::ToggleButton::with_label(textos.menu_editar);
    mesa_editar.set_group(Some(&mesa_preencher));
    mesa_preencher.set_active(true);
    mesa_preencher.set_tooltip_text(Some(textos.preencher));
    mesa_editar.set_tooltip_text(Some(textos.editar_texto));
    let mesas = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    mesas.add_css_class("linked");
    mesas.append(&mesa_preencher);
    mesas.append(&mesa_editar);
    let (botao_data, rotulo_data) = botao_texto("calendar", textos.data_de_hoje);
    let (botao_assinatura, rotulo_assinatura) = botao_texto("signature", textos.assinatura);
    let zoom_menos = icones::botao("zoom-out", textos.diminuir_zoom);
    // Percentual entre as lupas vira dropdown de zooms
    // (decisão do Elton): lupa−, [100% ▾], lupa+. O texto
    // mostra o zoom atual, mesmo fora da lista; largura
    // fixa pra barra não dançar quando o número muda.
    let rotulo_zoom = gtk4::MenuButton::new();
    rotulo_zoom.set_label("100%");
    rotulo_zoom.set_always_show_arrow(true);
    rotulo_zoom.add_css_class("flat");
    rotulo_zoom.set_size_request(82, -1);
    rotulo_zoom.set_tooltip_text(Some(textos.zoom));
    let zoom_mais = icones::botao("zoom-in", textos.aumentar_zoom);
    let anterior = icones::botao("chevron-left", textos.pagina_anterior);
    let entrada_pagina = gtk4::Entry::new();
    entrada_pagina.set_width_chars(4);
    entrada_pagina.set_max_width_chars(5);
    entrada_pagina.set_tooltip_text(Some(textos.ir_para_pagina));
    entrada_pagina.set_visible(false);
    let rotulo_pagina = gtk4::Label::new(Some(textos.sem_documento));
    let proxima = icones::botao("chevron-right", textos.proxima_pagina);
    // Mostrar/ocultar a lateral (F9), com nome na dica.
    let botao_lateral = gtk4::ToggleButton::new();
    // Sem fundo parado, igual ao hambúrguer: o estado ligado
    // (painel visível) não pinta fundo, só hover/clique.
    botao_lateral.add_css_class("flat");
    botao_lateral.add_css_class("lateral-alternar");
    botao_lateral.set_child(Some(&icones::imagem("layout-sidebar", 18)));
    botao_lateral.set_tooltip_text(Some(textos.ocultar_lateral));
    let separador = || gtk4::Separator::new(gtk4::Orientation::Vertical);
    ferramentas.append(&menu);
    ferramentas.append(&separador());
    ferramentas.append(&abrir);
    ferramentas.append(&salvar);
    ferramentas.append(&separador());
    ferramentas.append(&mesas);
    ferramentas.append(&separador());
    ferramentas.append(&desfazer);
    ferramentas.append(&refazer);
    ferramentas.append(&separador());
    ferramentas.append(&botao_data);
    ferramentas.append(&botao_assinatura);
    ferramentas.append(&separador());
    ferramentas.append(&zoom_menos);
    ferramentas.append(&rotulo_zoom);
    ferramentas.append(&zoom_mais);
    ferramentas.append(&separador());
    ferramentas.append(&anterior);
    ferramentas.append(&entrada_pagina);
    ferramentas.append(&rotulo_pagina);
    ferramentas.append(&proxima);
    // Lateral encostada na direita da linha de ferramentas.
    let espaco_ferramentas = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    espaco_ferramentas.set_hexpand(true);
    ferramentas.append(&espaco_ferramentas);
    ferramentas.append(&botao_lateral);
    let acao_salvar = gtk4::gio::SimpleAction::new("salvar", None);
    let acao_fechar = gtk4::gio::SimpleAction::new("fechar", None);

    // --- Folha ---
    let area = gtk4::DrawingArea::new();
    // Focável pra digitar número na caixinha selecionada e
    // atalhos depois de clicar na folha.
    area.set_focusable(true);
    area.set_accessible_role(gtk4::AccessibleRole::Document);
    let entrada = gtk4::Entry::new();
    entrada.set_enable_undo(false);
    entrada.add_css_class("campo-folha");
    // Campo de edição: ponteiro vira cursor de texto.
    entrada.set_cursor_from_name(Some("text"));
    entrada.set_visible(false);
    let texto = gtk4::TextView::new();
    texto.buffer().set_enable_undo(false);
    texto.add_css_class("bloco-folha");
    texto.set_cursor_from_name(Some("text"));
    texto.set_wrap_mode(gtk4::WrapMode::WordChar);
    texto.set_pixels_below_lines(0);
    texto.set_pixels_above_lines(0);
    // Sem margem interna: a largura útil do editor é a do bloco
    // (a margem direita dinâmica em posicionar_editores reserva
    // os 2% de segurança do reflow, pra quebrar igual à cópia).
    texto.set_left_margin(0);
    texto.set_right_margin(0);
    texto.set_top_margin(0);
    texto.set_bottom_margin(0);
    texto.set_visible(false);
    let sugestao = gtk4::Button::new();
    sugestao.add_css_class("suggested-action");
    sugestao.set_visible(false);

    // Rolagem contínua sem estourar: dentro da rolagem vai só
    // um espaço vazio com o tamanho total do fluxo (1.000
    // páginas = centenas de milhares de px — desenhar isso
    // numa superfície só quebra). A folha de verdade é uma
    // área do tamanho da janela por cima, desenhando só as
    // páginas visíveis deslocadas pela rolagem.
    let fixo = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    fixo.set_halign(gtk4::Align::Center);
    fixo.set_valign(gtk4::Align::Start);

    let rolagem = gtk4::ScrolledWindow::new();
    rolagem.add_css_class("fundo-folha");
    // Vertical sempre visível, sem overlay que some no
    // hover. Horizontal só quando a folha passa da largura
    // vista (zoom grande); Shift+roda também rola de lado.
    rolagem.set_overlay_scrolling(false);
    rolagem.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Always);
    rolagem.set_child(Some(&fixo));
    rolagem.set_vexpand(true);
    rolagem.set_hexpand(true);

    let sobreposicao = gtk4::Overlay::new();
    sobreposicao.set_child(Some(&rolagem));
    sobreposicao.add_overlay(&area);
    // Editores/barra/sugestão numa camada de posição absoluta:
    // o tamanho é o da caixa do campo/parágrafo (nunca o
    // natural de uma letra) e a posição acompanha a rolagem
    // grudada no documento, inclusive parcialmente fora da
    // tela, sem pular pra dentro.
    // Layout próprio de alocação exata: GtkFixed alocava o
    // tamanho natural do Entry e a borda do campo crescia
    // ao editar, passando da área reconhecida.
    let camada_layout = CamadaExataLayout::new();
    let camada = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    camada.set_layout_manager(Some(camada_layout.clone()));
    camada.set_can_target(false);
    for (nome, editor) in [
        ("entrada", entrada.upcast_ref::<gtk4::Widget>()),
        ("texto", texto.upcast_ref::<gtk4::Widget>()),
        ("sugestao", sugestao.upcast_ref::<gtk4::Widget>()),
    ] {
        editor.set_widget_name(nome);
        editor.set_halign(gtk4::Align::Fill);
        editor.set_valign(gtk4::Align::Fill);
        camada.append(editor);
    }
    // A folha desenhada para antes das barras de rolagem: sem
    // isto ela pintava por cima e a barra "não existia" (era o
    // caso da horizontal, coberta no rodapé).
    // Direita reserva a barra vertical (sempre). Rodapé só
    // reserva quando a horizontal aparece de verdade —
    // atualizar() liga/desliga a margem; sem folha larga,
    // nada de faixa morta embaixo.
    area.set_margin_end(LARGURA_BARRA_ROLAGEM);
    camada.set_margin_end(LARGURA_BARRA_ROLAGEM);
    sobreposicao.add_overlay(&camada);
    // A folha é o documento: coordenadas do PDF, sempre esquerda→direita,
    // mesmo com a interface em árabe/hebraico.
    sobreposicao.set_direction(gtk4::TextDirection::Ltr);
    // Sem documento: página de estado do Libadwaita, fundo do
    // tema, ícone discreto e botão de abrir. Nada de cinza morto.
    let botao_vazio = gtk4::Button::with_label(textos.abrir_pdf);
    botao_vazio.add_css_class("suggested-action");
    botao_vazio.add_css_class("pill");
    botao_vazio.set_halign(gtk4::Align::Center);
    let vazio = libadwaita::StatusPage::builder()
        .title(textos.tela_vazia_titulo)
        .description(textos.tela_vazia_texto)
        .paintable(&icones::textura_app())
        .child(&botao_vazio)
        .build();
    vazio.add_css_class("tela-vazia");
    sobreposicao.add_overlay(&vazio);

    let status = gtk4::Label::new(Some(textos.abra_pdf_comecar));
    status.set_accessible_role(gtk4::AccessibleRole::Status);
    status.update_property(&[gtk4::accessible::Property::Label(textos.abra_pdf_comecar)]);
    status.set_halign(gtk4::Align::Start);
    status.set_wrap(true);
    status.set_xalign(0.0);
    status.set_margin_start(8);
    status.set_margin_top(3);
    status.set_margin_bottom(3);

    // Painel lateral de edição, à direita da folha. Sem
    // documento ele some e a tela vazia fica limpa.
    let app_barra = app.clone();
    let widgets_ref: Rc<RefCell<Option<Tela>>> = Rc::new(RefCell::new(None));
    let widgets_barra = widgets_ref.clone();
    let barra = Barra::new(
        textos,
        Rc::new(move |acao| {
            if let Some(widgets) = widgets_barra.borrow().as_ref() {
                aplicar_barra(&app_barra, widgets, acao);
            }
        }),
    );
    let painel = gtk4::ScrolledWindow::new();
    painel.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::Automatic);
    painel.set_child(Some(&barra.caixa));
    painel.set_visible(false);
    // Divisória ajustável: folha cresce, painel guarda a
    // largura dele (restaurada da geometria do programa).
    let meio = gtk4::Paned::new(gtk4::Orientation::Horizontal);
    // Lado escolhido manda, mesmo em árabe/hebraico.
    meio.set_direction(gtk4::TextDirection::Ltr);
    sobreposicao.set_hexpand(true);
    painel.set_size_request(180, -1);
    let (geo_esquerda, geo_oculto) = {
        let a = app.borrow();
        (a.config.painel_esquerda, a.config.painel_oculto)
    };
    // Painel restaurado nunca espreme a folha abaixo do
    // mínimo: geometria guardada de janela maior (maximizada)
    // com painel largo deixava a folha com 65px, overlay
    // medido abaixo do mínimo (warning) e clique sem alvo.
    // Lateral é apoio: abertura no máximo 280px, mesmo com
    // config antiga envenenada larga (360 se regravava).
    let geo_painel = geo_painel.clamp(260, 280.min((geo_largura - 320).max(260)));
    if geo_esquerda {
        meio.set_start_child(Some(&painel));
        meio.set_end_child(Some(&sobreposicao));
        meio.set_resize_start_child(false);
        meio.set_resize_end_child(true);
        meio.set_position(geo_painel);
    } else {
        meio.set_start_child(Some(&sobreposicao));
        meio.set_end_child(Some(&painel));
        meio.set_resize_start_child(true);
        meio.set_resize_end_child(false);
        meio.set_position((geo_largura - geo_painel).max(320));
    }
    // Divisor arrastável, mas nenhum filho encolhe abaixo do
    // mínimo dele (folha 320, painel 180): shrink ligado
    // deixava arrastar a folha pra uma fatia inutilizável.
    meio.set_shrink_start_child(false);
    meio.set_shrink_end_child(false);
    sobreposicao.set_size_request(320, -1);
    botao_lateral.set_active(!geo_oculto);
    let conteudo = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    meio.set_vexpand(true);
    conteudo.append(&meio);
    conteudo.append(&status);

    let visao = libadwaita::ToolbarView::new();
    visao.add_top_bar(&cabecalho);
    visao.add_top_bar(&barra_classica);
    visao.add_top_bar(&ferramentas);
    visao.set_content(Some(&conteudo));
    janela.set_content(Some(&visao));

    let provedor_editor = gtk4::CssProvider::new();
    if let Some(tela) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &tela,
            &provedor_editor,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
    let widgets: Tela = Rc::new(Widgets {
        cabecalho: cabecalho.clone(),
        titulo,
        ferramentas: ferramentas.clone(),
        abrir: abrir.clone(),
        salvar: salvar.clone(),
        anterior: anterior.clone(),
        proxima: proxima.clone(),
        zoom_menos: zoom_menos.clone(),
        rotulo_zoom,
        zoom_mais: zoom_mais.clone(),
        menu,
        barra_classica: barra_classica.clone(),
        acao_salvar,
        acao_fechar,
        acoes_menu: RefCell::new(Vec::new()),
        menu_estado: Cell::new(None),
        menu_hover: MenuHover {
            subs: RefCell::new(Vec::new()),
            classicos: RefCell::new(Vec::new()),
        },
        botao_lateral: botao_lateral.clone(),
        camada,
        camada_layout,
        rotulo_data,
        rotulo_assinatura,
        mesa_preencher: mesa_preencher.clone(),
        mesa_editar: mesa_editar.clone(),
        botao_data: botao_data.clone(),
        botao_assinatura: botao_assinatura.clone(),
        vazio,
        botao_vazio,
        janela,
        area,
        fixo,
        sobreposicao,
        rolagem,
        provedor_editor,
        painel,
        divisoria: meio.clone(),
        geometria_agendada: Cell::new(None),
        barra,
        entrada,
        texto,
        sugestao,
        rotulo_pagina,
        entrada_pagina,
        status,
        desfazer,
        refazer,
        sincronizando: Cell::new(false),
        rolagem_agendada: Cell::new(false),
        painel_arrastado: Cell::new(false),
        timer_borda: std::cell::RefCell::new(None),
    });
    *widgets_ref.borrow_mut() = Some(widgets.clone());

    ligar(
        &app,
        &widgets,
        Botoes {
            abrir,
            salvar,
            anterior,
            proxima,
            zoom_menos,
            zoom_mais,
            botao_data,
            botao_assinatura,
        },
    );

    for (botao, mesa) in [
        (&widgets.mesa_preencher, Mesa::Preencher),
        (&widgets.mesa_editar, Mesa::Editar),
    ] {
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        botao.connect_toggled(move |botao| {
            if !botao.is_active() || app2.borrow().mesa == mesa {
                return;
            }
            // Trocar de mesa fecha a edição aberta e limpa a
            // seleção: alvo da outra mesa não fica pendurado.
            flush_editor(&app2, &widgets2);
            {
                let mut a = app2.borrow_mut();
                a.mesa = mesa;
                a.selecao = Selecao::Nenhuma;
                a.editando_bloco = false;
                a.editando_campo = false;
                a.hover = None;
                a.selecao_area = None;
                a.inserindo_caixa_texto = false;
                a.inserindo_forma = None;
                a.cortando = None;
            }
            atualizar(&app2, &widgets2);
        });
    }

    retraduzir(&app, &widgets);
    atualizar(&app, &widgets);
    widgets.janela.present();
    // Largura da lateral: aplicar_lateral recoloca a
    // divisória em toda abertura (documento aberto depois,
    // lateral reaberta, maximizada tardia), não só no
    // arranque — timer de arranque era o furo: abrir o PDF
    // depois dos 900ms deixava a lateral gigante.

    if let Some(caminho) = arquivo_inicial {
        abrir_documento(&app, &widgets, caminho);
    }
    JanelaApp { app, widgets }
}

pub(in super::super) struct Botoes {
    pub(super) abrir: gtk4::Button,
    pub(super) salvar: gtk4::Button,
    pub(super) anterior: gtk4::Button,
    pub(super) proxima: gtk4::Button,
    pub(super) zoom_menos: gtk4::Button,
    pub(super) zoom_mais: gtk4::Button,
    pub(super) botao_data: gtk4::Button,
    pub(super) botao_assinatura: gtk4::Button,
}

pub(in super::super) fn rotulo_com_icone(icone: &str, texto: &str) -> (gtk4::Box, gtk4::Label) {
    let caixa = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    caixa.append(&icones::imagem(icone, 16));
    let rotulo = gtk4::Label::new(Some(texto));
    caixa.append(&rotulo);
    (caixa, rotulo)
}

pub(in super::super) fn botao_texto(icone: &str, texto: &str) -> (gtk4::Button, gtk4::Label) {
    let botao = gtk4::Button::new();
    let (caixa, rotulo) = rotulo_com_icone(icone, texto);
    botao.set_child(Some(&caixa));
    botao.add_css_class("flat");
    (botao, rotulo)
}

mod idioma_css;
pub(in super::super) use idioma_css::{aplicar_direcao, aplicar_locale, instalar_css, retraduzir};
