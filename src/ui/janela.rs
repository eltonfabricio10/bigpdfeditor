//! Janela principal: folha numa mesa só (o clique decide:
//! campo preenche, parágrafo reescreve, imagem move) e painel
//! lateral de edição ao lado da folha.
//!
//! Desempenho: só a página atual é desenhada; páginas renderizadas
//! ficam num cache com limite; vizinhas são pré-renderizadas em
//! outra thread; digitar redesenha só a folha (debounce no Editar);
//! widgets são reutilizados, nunca recriados por clique.

use super::acoes::{
    abrir_configuracoes, alinhar_na_folha, apagar_imagem, apagar_pagina, escolher_imagem,
    escolher_salvar, girar_imagem, girar_pagina, inserir_assinatura, inserir_data,
    inserir_pagina_branco, tamanho_imagem_cm,
};
use super::barra::{AcaoBarra, Barra, ContextoPainel, PainelExtras, RECUO_PT};
use super::clique::{atualizar_arrasto, clicar_folha, comecar_arrasto, proximo_campo};
use super::dialogos::{abrir_com_confirmacao, confirmar_fechamento, confirmar_saida, pedir_senha};
use super::tela::{desenhar, deslocamento_em, guardar_cache, renderizar_pagina};
use super::{icones, poppler};
use bigpdfeditor::config::Config;
use bigpdfeditor::historico::Historico;
use bigpdfeditor::idioma::{preencher, Idioma, Textos};
use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf, reflow};
use gtk4::cairo;
use gtk4::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;

pub(super) const MARGEM_FOLHA: f64 = 24.0;
/// Faixa reservada pra barra de rolagem vertical, à direita da
/// folha desenhada.
const LARGURA_BARRA_ROLAGEM: i32 = 16;
/// Respiro entre folhas na rolagem contínua.
pub(super) const RESPIRO_FOLHA: f64 = 24.0;
pub(super) const LIMITE_CACHE_BYTES: usize = 192 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Selecao {
    Nenhuma,
    Campo(usize),
    Bloco(usize),
    Imagem(usize),
    ImagemOriginal(usize), // índice em imagens_originais
}

/// Senha do PDF guardada só em memória, zerada ao trocar de
/// documento/fechar. Nunca vai pra configuração, log ou arquivo.
pub(super) struct SenhaGuardada(Vec<u8>);

impl SenhaGuardada {
    pub(super) fn nova(senha: String) -> Self {
        Self(senha.into_bytes())
    }
    /// Cópia pros fios de salvar/pré-renderizar (quem recebe zera).
    pub(super) fn copia(&self) -> Vec<u8> {
        self.0.clone()
    }
}

impl Drop for SenhaGuardada {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

pub(super) struct App {
    pub(super) config: Config,
    pub(super) idioma: Idioma,
    pub(super) estado: Estado,
    pub(super) historico: Historico,
    pub(super) documento: Option<poppler::Documento>,
    pub(super) caminho: Option<PathBuf>,
    pub(super) pagina: usize,
    /// Tamanho (pt) de cada página, pra rolagem contínua:
    /// alturas certas desde a abertura, sem pulo de barra.
    pub(super) tamanhos: Vec<(f64, f64)>,
    /// Tamanhos na ordem original (antes de girar/apagar/inserir).
    pub(super) tamanhos_originais: Vec<(f64, f64)>,
    /// Fonte de tela resolvida por nome original (cache do documento).
    pub(super) fontes_tela: HashMap<String, bigpdfeditor::fonte_tela::FonteTela>,
    /// Arquivos temporários de fonte embutida (apagados ao fechar).
    pub(super) fontes_temp: Vec<PathBuf>,
    pub(super) manter_proporcao: bool,
    /// Modo cortar imagem: área do corte em pontos da página.
    pub(super) cortando: Option<Retangulo>,
    /// Guia de encaixe ao arrastar: (página, x, y) em pt.
    pub(super) guia: Option<(usize, Option<f64>, Option<f64>)>,
    /// Demarcação só no hover: (tipo, índice) sob o mouse.
    /// 0 campo, 1 caixinha, 2 parágrafo.
    pub(super) hover: Option<(u8, usize)>,
    pub(super) zoom: f64,
    pub(super) selecao: Selecao,
    pub(super) paginas_detectadas: HashSet<usize>,
    /// Páginas com detecção em andamento noutra thread (arquivo grande).
    pub(super) detectando: HashSet<usize>,
    pub(super) imagens_originais: Vec<ImagemOriginal>,
    pub(super) cache: HashMap<(usize, i32), cairo::ImageSurface>,
    pub(super) cache_ordem: VecDeque<(usize, i32)>,
    pub(super) superficies_imagem: HashMap<usize, cairo::ImageSurface>,
    pub(super) retrato_pendente: bool,
    pub(super) arrasto: Option<Arrasto>,
    /// Mudou desde abrir/salvar: fechar ou abrir outro avisa antes.
    pub(super) alterado: bool,
    pub(super) salvando: bool,
    /// Senha do documento cifrado, só em memória (zerável).
    pub(super) senha: Option<SenhaGuardada>,
    /// Documento atual é cifrado (detecção confirmou).
    pub(super) cifrado: bool,
    /// Desenho vetorial original das páginas detectadas (prévia).
    pub(super) caminhos: Vec<deteccao_pdf::CaminhoOriginal>,
}

pub(super) struct Arrasto {
    pub(super) area_inicial: Retangulo,
    pub(super) redimensionando: bool,
    /// Alça pega: direção (x, y) em -1/0/1 (canto ou lateral).
    pub(super) alca: (i8, i8),
    pub(super) mexeu: bool,
}

pub(super) struct Widgets {
    pub(super) janela: libadwaita::ApplicationWindow,
    pub(super) area: gtk4::DrawingArea,
    pub(super) fixo: gtk4::Box,
    pub(super) sobreposicao: gtk4::Overlay,
    pub(super) rolagem: gtk4::ScrolledWindow,
    pub(super) provedor_editor: gtk4::CssProvider,
    pub(super) painel: gtk4::ScrolledWindow,
    pub(super) divisoria: gtk4::Paned,
    /// Debounce da geometria: fonte do timeout pendente.
    pub(super) geometria_agendada: Cell<Option<gtk4::glib::SourceId>>,
    pub(super) barra: Rc<Barra>,
    pub(super) entrada: gtk4::Entry,
    pub(super) texto: gtk4::TextView,
    pub(super) sugestao: gtk4::Button,
    pub(super) rotulo_pagina: gtk4::Label,
    pub(super) entrada_pagina: gtk4::Entry,
    pub(super) status: gtk4::Label,
    pub(super) desfazer: gtk4::Button,
    pub(super) refazer: gtk4::Button,
    pub(super) cabecalho: libadwaita::HeaderBar,
    pub(super) linha2: gtk4::Box,
    pub(super) abrir: gtk4::Button,
    pub(super) salvar: gtk4::Button,
    pub(super) configuracoes: gtk4::Button,
    pub(super) anterior: gtk4::Button,
    pub(super) proxima: gtk4::Button,
    pub(super) zoom_menos: gtk4::Button,
    pub(super) rotulo_zoom: gtk4::Label,
    pub(super) zoom_mais: gtk4::Button,
    pub(super) menu: gtk4::MenuButton,
    pub(super) acao_salvar: gtk4::gio::SimpleAction,
    pub(super) acao_fechar: gtk4::gio::SimpleAction,
    pub(super) acao_apagar: gtk4::gio::SimpleAction,
    pub(super) botao_lateral: gtk4::ToggleButton,
    /// Camada absoluta sobre a folha (editores, barra flutuante
    /// e sugestão): posição em coordenadas do documento, sem o
    /// Overlay encolher o editor pro tamanho natural nem
    /// prender a posição dentro da tela ao rolar.
    pub(super) camada: gtk4::Fixed,
    pub(super) rotulo_data: gtk4::Label,
    pub(super) rotulo_assinatura: gtk4::Label,
    pub(super) rotulo_imagem: gtk4::Label,
    pub(super) botao_data: gtk4::Button,
    pub(super) botao_assinatura: gtk4::Button,
    pub(super) botao_imagem: gtk4::Button,
    pub(super) vazio: libadwaita::StatusPage,
    pub(super) botao_vazio: gtk4::Button,
    /// Verdadeiro enquanto a tela sincroniza o editor com o estado:
    /// o sinal `changed` disparado pelo set_text não é digitação.
    pub(super) sincronizando: Cell<bool>,
    /// Verdadeiro quando já há um acompanhar_rolagem reagendado
    /// no idle (callback reentrante não empilha reagendamentos).
    pub(super) rolagem_agendada: Cell<bool>,
}

pub(super) type Compartilhado = Rc<RefCell<App>>;
pub(super) type Tela = Rc<Widgets>;
type AcaoJanela = fn(&Compartilhado, &Tela);

impl App {
    pub(super) fn tamanho_pagina(&self) -> (f64, f64) {
        self.tamanhos
            .get(self.pagina)
            .copied()
            .unwrap_or((595.0, 842.0))
    }
    pub(super) fn largura_maxima(&self) -> f64 {
        self.tamanhos.iter().map(|t| t.0).fold(595.0, f64::max)
    }
    /// Origem (px na folha contínua) do canto da página:
    /// centrada na horizontal entre as folhas, empilhada na
    /// vertical com respiro.
    pub(super) fn origem_pagina(&self, pagina: usize) -> (f64, f64) {
        let largura = self.tamanhos.get(pagina).map(|t| t.0).unwrap_or(595.0);
        let x = MARGEM_FOLHA + (self.largura_maxima() - largura) * self.zoom / 2.0;
        let y = MARGEM_FOLHA
            + self
                .tamanhos
                .iter()
                .take(pagina)
                .map(|t| t.1 * self.zoom + RESPIRO_FOLHA)
                .sum::<f64>();
        (x, y)
    }
    pub(super) fn tamanho_conteudo(&self) -> (f64, f64) {
        if self.tamanhos.is_empty() {
            let (l, a) = self.tamanho_pagina();
            return (
                l * self.zoom + MARGEM_FOLHA * 2.0,
                a * self.zoom + MARGEM_FOLHA * 2.0,
            );
        }
        let largura = self.largura_maxima() * self.zoom + MARGEM_FOLHA * 2.0;
        let altura = MARGEM_FOLHA * 2.0
            + self.tamanhos.iter().map(|t| t.1 * self.zoom).sum::<f64>()
            + RESPIRO_FOLHA * (self.tamanhos.len() - 1) as f64;
        (largura, altura)
    }
    /// Página sob um y da folha contínua (clique/rolagem).
    pub(super) fn pagina_em_y(&self, y_tela: f64) -> usize {
        let mut y = MARGEM_FOLHA;
        for (i, t) in self.tamanhos.iter().enumerate() {
            let baixo = y + t.1 * self.zoom;
            if y_tela < baixo + RESPIRO_FOLHA / 2.0 {
                return i;
            }
            y = baixo + RESPIRO_FOLHA;
        }
        self.tamanhos.len().saturating_sub(1)
    }
    pub(super) fn registrar(&mut self) {
        let estado = self.estado.clone();
        self.historico.registrar(&estado);
        self.alterado = true;
    }
    pub(super) fn retrato_publico(&mut self) {
        self.retrato();
    }
    fn retrato(&mut self) {
        if !self.retrato_pendente {
            self.historico.registrar(&self.estado);
            self.retrato_pendente = true;
        }
        self.alterado = true;
    }
    pub(super) fn textos(&self) -> &'static Textos {
        self.idioma.textos()
    }
    fn formato_selecionado(&self) -> Option<Formatacao> {
        match self.selecao {
            Selecao::Campo(i) => self.estado.campos.get(i).map(|c| c.formato),
            Selecao::Bloco(i) => self.estado.blocos.get(i).map(|b| b.formato),
            _ => None,
        }
    }
    pub(super) fn total_paginas(&self) -> usize {
        self.tamanhos.len()
    }
    /// Garante a lista de páginas finais no estado (pra girar/
    /// apagar/inserir); identidade vira lista vazia de novo.
    pub(super) fn garantir_paginas(&mut self) {
        if self.estado.paginas.is_empty() {
            self.estado.paginas = self
                .tamanhos_originais
                .iter()
                .enumerate()
                .map(|(i, t)| PaginaDoc::original(i, t.0, t.1))
                .collect();
        }
    }
    pub(super) fn sincronizar_paginas(&mut self) {
        if self.estado.paginas.is_empty() {
            self.tamanhos = self.tamanhos_originais.clone();
        } else {
            self.tamanhos = self
                .estado
                .paginas
                .iter()
                .map(|p| (p.largura, p.altura))
                .collect();
        }
        if self.pagina >= self.tamanhos.len() {
            self.pagina = self.tamanhos.len().saturating_sub(1);
        }
    }
    pub(super) fn normalizar_paginas(&mut self) {
        let identidade = self.estado.paginas.len() == self.tamanhos_originais.len()
            && self
                .estado
                .paginas
                .iter()
                .enumerate()
                .all(|(i, p)| p.origem == Some(i) && ((p.rotacao % 360) + 360) % 360 == 0);
        if identidade {
            self.estado.paginas.clear();
        }
        self.sincronizar_paginas();
    }
    pub(super) fn pode_modificar(&self) -> bool {
        self.documento
            .as_ref()
            .map(|d| d.pode_modificar)
            .unwrap_or(false)
    }
    pub(super) fn pode_preencher(&self) -> bool {
        self.documento
            .as_ref()
            .map(|d| d.pode_preencher)
            .unwrap_or(false)
    }
    /// Apaga fontes temporárias e limpa o cache de fonte de tela.
    pub(super) fn limpar_fontes_tela(&mut self) {
        for caminho in self.fontes_temp.drain(..) {
            let _ = std::fs::remove_file(caminho);
        }
        self.fontes_tela.clear();
    }
}

/// Janela viva do app: reutilizada ao clicar no ícone de novo ou
/// abrir outro arquivo, em vez de empilhar janelas.
pub struct JanelaApp {
    app: Compartilhado,
    widgets: Tela,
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
        manter_proporcao: true,
        cortando: None,
        guia: None,
        hover: None,
        zoom: 1.0,
        selecao: Selecao::Nenhuma,
        paginas_detectadas: HashSet::new(),
        detectando: HashSet::new(),
        imagens_originais: Vec::new(),
        cache: HashMap::new(),
        cache_ordem: VecDeque::new(),
        superficies_imagem: HashMap::new(),
        retrato_pendente: false,
        arrasto: None,
        alterado: false,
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
            if a.config.painel_largura > 0 {
                a.config.painel_largura
            } else {
                238
            },
        )
    };
    janela.set_default_size(geo_largura, geo_altura);
    if geo_maximizada {
        janela.maximize();
    }

    // --- Barra superior ---
    let cabecalho = libadwaita::HeaderBar::new();
    let abrir = icones::botao("folder-open", textos.abrir_pdf_dica);
    let salvar = icones::botao("device-floppy", textos.salvar_copia_dica);
    let desfazer = icones::botao("arrow-back-up", textos.desfazer_dica);
    let refazer = icones::botao("arrow-forward-up", textos.refazer_dica);
    cabecalho.pack_start(&abrir);
    cabecalho.pack_start(&salvar);
    cabecalho.pack_start(&desfazer);
    cabecalho.pack_start(&refazer);

    let titulo = gtk4::Label::new(Some("BigPDFEditor"));
    titulo.add_css_class("title");
    cabecalho.set_title_widget(Some(&titulo));

    let configuracoes = icones::botao("settings", textos.configuracoes);
    cabecalho.pack_end(&configuracoes);
    // Mostrar/ocultar a lateral (F9), com nome na dica.
    let botao_lateral = gtk4::ToggleButton::new();
    botao_lateral.set_child(Some(&icones::imagem("layout-sidebar", 18)));
    botao_lateral.set_tooltip_text(Some(textos.ocultar_lateral));
    cabecalho.pack_end(&botao_lateral);
    // Menu simples dos recursos, com nome em cada item: botão
    // só-ícone sem identificação (o X de apagar imagem) saiu.
    let menu = gtk4::MenuButton::new();
    menu.set_icon_name("open-menu-symbolic");
    menu.set_tooltip_text(Some(textos.menu));
    menu.set_menu_model(Some(&modelo_menu(textos)));
    cabecalho.pack_end(&menu);
    let acao_salvar = gtk4::gio::SimpleAction::new("salvar", None);
    let acao_fechar = gtk4::gio::SimpleAction::new("fechar", None);
    let acao_apagar = gtk4::gio::SimpleAction::new("apagar-imagem", None);

    // --- Segunda linha: páginas, zoom e ações rápidas ---
    let linha2 = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
    linha2.set_margin_start(8);
    linha2.set_margin_end(8);
    linha2.set_margin_top(4);
    linha2.set_margin_bottom(4);
    let anterior = icones::botao("chevron-left", textos.pagina_anterior);
    let entrada_pagina = gtk4::Entry::new();
    entrada_pagina.set_width_chars(5);
    entrada_pagina.set_max_width_chars(6);
    entrada_pagina.set_tooltip_text(Some(textos.ir_para_pagina));
    entrada_pagina.set_visible(false);
    let rotulo_pagina = gtk4::Label::new(Some(textos.sem_documento));
    let proxima = icones::botao("chevron-right", textos.proxima_pagina);
    let zoom_menos = icones::botao("zoom-out", textos.diminuir_zoom);
    // Percentual entre as lupas, agrupado: lupa-, 100%, lupa+.
    // Largura fixa pra barra não dançar quando o número muda.
    let rotulo_zoom = gtk4::Label::new(Some("100%"));
    rotulo_zoom.set_width_chars(5);
    rotulo_zoom.set_xalign(0.5);
    rotulo_zoom.set_tooltip_text(Some(textos.zoom));
    let zoom_mais = icones::botao("zoom-in", textos.aumentar_zoom);
    let (botao_data, rotulo_data) = botao_texto("calendar", textos.data_de_hoje);
    let (botao_assinatura, rotulo_assinatura) = botao_texto("signature", textos.assinatura);
    let (botao_imagem, rotulo_imagem) = botao_texto("photo", textos.inserir_imagem);
    linha2.append(&anterior);
    linha2.append(&entrada_pagina);
    linha2.append(&rotulo_pagina);
    linha2.append(&proxima);
    linha2.append(&gtk4::Separator::new(gtk4::Orientation::Vertical));
    linha2.append(&zoom_menos);
    linha2.append(&rotulo_zoom);
    linha2.append(&zoom_mais);
    linha2.append(&gtk4::Separator::new(gtk4::Orientation::Vertical));
    linha2.append(&botao_data);
    linha2.append(&botao_assinatura);
    linha2.append(&botao_imagem);

    // --- Folha ---
    let area = gtk4::DrawingArea::new();
    let entrada = gtk4::Entry::new();
    entrada.set_enable_undo(false);
    entrada.add_css_class("campo-folha");
    entrada.set_visible(false);
    let texto = gtk4::TextView::new();
    texto.buffer().set_enable_undo(false);
    texto.add_css_class("bloco-folha");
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
    // Barra de rolagem visível de verdade: sem overlay que some
    // no hover, vertical sempre com documento, horizontal só
    // quando o zoom passa da largura.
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
    let camada = gtk4::Fixed::new();
    camada.set_can_target(false);
    for editor in [
        entrada.upcast_ref::<gtk4::Widget>(),
        texto.upcast_ref::<gtk4::Widget>(),
        sugestao.upcast_ref::<gtk4::Widget>(),
    ] {
        editor.set_halign(gtk4::Align::Fill);
        editor.set_valign(gtk4::Align::Fill);
        camada.put(editor, 0.0, 0.0);
    }
    // A folha desenhada para antes da barra de rolagem: sem
    // isto ela pintava por cima da barra e ela "não existia".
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
    status.set_halign(gtk4::Align::Start);
    status.set_wrap(true);
    status.set_xalign(0.0);
    status.set_margin_start(8);
    status.set_margin_top(3);
    status.set_margin_bottom(3);

    let rolagem_linha2 = gtk4::ScrolledWindow::new();
    rolagem_linha2.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Never);
    rolagem_linha2.set_propagate_natural_height(true);
    rolagem_linha2.set_child(Some(&linha2));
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
    // Divisor arrastável de verdade: filhos podem encolher até
    // o mínimo deles (folha 320, painel 180).
    meio.set_shrink_start_child(true);
    meio.set_shrink_end_child(true);
    sobreposicao.set_size_request(320, -1);
    botao_lateral.set_active(!geo_oculto);
    let conteudo = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    meio.set_vexpand(true);
    conteudo.append(&rolagem_linha2);
    conteudo.append(&meio);
    conteudo.append(&status);

    let visao = libadwaita::ToolbarView::new();
    visao.add_top_bar(&cabecalho);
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
        linha2: linha2.clone(),
        abrir: abrir.clone(),
        salvar: salvar.clone(),
        configuracoes: configuracoes.clone(),
        anterior: anterior.clone(),
        proxima: proxima.clone(),
        zoom_menos: zoom_menos.clone(),
        rotulo_zoom,
        zoom_mais: zoom_mais.clone(),
        menu,
        acao_salvar,
        acao_fechar,
        acao_apagar,
        botao_lateral: botao_lateral.clone(),
        camada,
        rotulo_data,
        rotulo_assinatura,
        rotulo_imagem,
        botao_data: botao_data.clone(),
        botao_assinatura: botao_assinatura.clone(),
        botao_imagem: botao_imagem.clone(),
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
    });
    *widgets_ref.borrow_mut() = Some(widgets.clone());

    ligar(
        &app,
        &widgets,
        Botoes {
            abrir,
            salvar,
            configuracoes,
            anterior,
            proxima,
            zoom_menos,
            zoom_mais,
            botao_data,
            botao_assinatura,
            botao_imagem,
        },
    );

    retraduzir(&app, &widgets);
    atualizar(&app, &widgets);
    widgets.janela.present();

    if let Some(caminho) = arquivo_inicial {
        abrir_documento(&app, &widgets, caminho);
    }
    JanelaApp { app, widgets }
}

struct Botoes {
    abrir: gtk4::Button,
    salvar: gtk4::Button,
    configuracoes: gtk4::Button,
    anterior: gtk4::Button,
    proxima: gtk4::Button,
    zoom_menos: gtk4::Button,
    zoom_mais: gtk4::Button,
    botao_data: gtk4::Button,
    botao_assinatura: gtk4::Button,
    botao_imagem: gtk4::Button,
}

fn rotulo_com_icone(icone: &str, texto: &str) -> (gtk4::Box, gtk4::Label) {
    let caixa = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    caixa.append(&icones::imagem(icone, 16));
    let rotulo = gtk4::Label::new(Some(texto));
    caixa.append(&rotulo);
    (caixa, rotulo)
}

fn botao_texto(icone: &str, texto: &str) -> (gtk4::Button, gtk4::Label) {
    let botao = gtk4::Button::new();
    let (caixa, rotulo) = rotulo_com_icone(icone, texto);
    botao.set_child(Some(&caixa));
    botao.add_css_class("flat");
    (botao, rotulo)
}

/// Aplica o idioma na interface inteira, sem recriar a janela nem
/// redesenhar o documento: só textos, dicas e direção de leitura.
/// A folha continua esquerda→direita (coordenadas do PDF).
pub(super) fn retraduzir(app: &Compartilhado, widgets: &Tela) {
    let (idioma, textos) = {
        let a = app.borrow();
        (a.idioma, a.textos())
    };
    aplicar_locale(idioma);
    let direcao = if idioma.direita_para_esquerda() {
        gtk4::TextDirection::Rtl
    } else {
        gtk4::TextDirection::Ltr
    };
    gtk4::Widget::set_default_direction(direcao);
    for raiz in [
        widgets.cabecalho.clone().upcast::<gtk4::Widget>(),
        widgets.linha2.clone().upcast::<gtk4::Widget>(),
        widgets.status.clone().upcast::<gtk4::Widget>(),
    ] {
        aplicar_direcao(&raiz, direcao);
    }
    widgets.sobreposicao.set_direction(gtk4::TextDirection::Ltr);
    widgets.barra.caixa.set_direction(gtk4::TextDirection::Ltr);
    widgets.abrir.set_tooltip_text(Some(textos.abrir_pdf_dica));
    widgets
        .salvar
        .set_tooltip_text(Some(textos.salvar_copia_dica));
    widgets
        .desfazer
        .set_tooltip_text(Some(textos.desfazer_dica));
    widgets.refazer.set_tooltip_text(Some(textos.refazer_dica));
    widgets
        .configuracoes
        .set_tooltip_text(Some(textos.configuracoes));
    widgets
        .anterior
        .set_tooltip_text(Some(textos.pagina_anterior));
    widgets
        .proxima
        .set_tooltip_text(Some(textos.proxima_pagina));
    widgets
        .zoom_menos
        .set_tooltip_text(Some(textos.diminuir_zoom));
    widgets
        .zoom_mais
        .set_tooltip_text(Some(textos.aumentar_zoom));
    widgets.rotulo_zoom.set_tooltip_text(Some(textos.zoom));
    widgets.menu.set_tooltip_text(Some(textos.menu));
    widgets.menu.set_menu_model(Some(&modelo_menu(textos)));
    widgets
        .botao_data
        .set_tooltip_text(Some(textos.data_de_hoje));
    widgets
        .botao_assinatura
        .set_tooltip_text(Some(textos.assinatura));
    widgets
        .botao_imagem
        .set_tooltip_text(Some(textos.inserir_imagem));
    // Setas de página espelham em árabe/hebraico.
    let rtl = idioma.direita_para_esquerda();
    widgets.anterior.set_child(Some(&icones::imagem(
        if rtl { "chevron-right" } else { "chevron-left" },
        18,
    )));
    widgets.proxima.set_child(Some(&icones::imagem(
        if rtl { "chevron-left" } else { "chevron-right" },
        18,
    )));
    widgets.rotulo_data.set_text(textos.data_de_hoje);
    widgets.rotulo_assinatura.set_text(textos.assinatura);
    widgets.rotulo_imagem.set_text(textos.inserir_imagem);
    widgets.vazio.set_title(textos.tela_vazia_titulo);
    widgets.vazio.set_description(Some(textos.tela_vazia_texto));
    widgets.botao_vazio.set_label(textos.abrir_pdf);
    widgets.barra.retraduzir(textos);
}

fn aplicar_direcao(widget: &gtk4::Widget, direcao: gtk4::TextDirection) {
    widget.set_direction(direcao);
    let mut filho = widget.first_child();
    while let Some(atual) = filho {
        aplicar_direcao(&atual, direcao);
        filho = atual.next_sibling();
    }
}

/// Locale do sistema pro GTK traduzir as caixas dele (abrir/salvar).
/// Melhor esforço: se o locale não estiver instalado, o GTK fica
/// no idioma do sistema e o resto da interface obedece igual.
fn aplicar_locale(idioma: Idioma) {
    let locale = match idioma {
        Idioma::PtBr => "pt_BR.UTF-8",
        Idioma::En => "en_US.UTF-8",
        Idioma::Es => "es_ES.UTF-8",
        Idioma::Fr => "fr_FR.UTF-8",
        Idioma::De => "de_DE.UTF-8",
        Idioma::It => "it_IT.UTF-8",
        Idioma::Nl => "nl_NL.UTF-8",
        Idioma::Ru => "ru_RU.UTF-8",
        Idioma::ZhCn => "zh_CN.UTF-8",
        Idioma::Ja => "ja_JP.UTF-8",
        Idioma::Ar => "ar_EG.UTF-8",
        Idioma::He => "he_IL.UTF-8",
    };
    std::env::set_var("LANGUAGE", idioma.codigo().replace('-', "_"));
    if let Ok(c) = std::ffi::CString::new(locale) {
        unsafe {
            // LC_ALL = 6 no glibc.
            libc_setlocale(6, c.as_ptr());
        }
    }
}

extern "C" {
    #[link_name = "setlocale"]
    fn libc_setlocale(categoria: i32, locale: *const std::ffi::c_char) -> *mut std::ffi::c_char;
}

fn instalar_css() {
    static UMA_VEZ: std::sync::Once = std::sync::Once::new();
    UMA_VEZ.call_once(|| {
        let provedor = gtk4::CssProvider::new();
        // Barra flutua sobre a folha: fundo tem que ser sólido.
        // `@card_bg_color` é translúcido no tema escuro (cartão
        // sobre a janela) e o texto da página vazava atrás;
        // `@popover_bg_color` é sólido nos dois temas.
        provedor.load_from_data(
        ".painel-lateral { background-color: @sidebar_bg_color; color: @sidebar_fg_color; } \
         paned > separator { min-width: 6px; background-color: alpha(@window_fg_color, 0.18); } \
         scrollbar.vertical { min-width: 14px; } \
         scrollbar.vertical slider { min-width: 10px; } \
         .campo-folha { background: rgba(120,170,255,0.15); border: 1px solid rgba(60,110,220,0.7); \
         border-radius: 3px; padding: 0 2px; min-height: 0; } \
         .bloco-folha { background: rgba(255,170,80,0.10); border: 1px solid rgba(210,110,20,0.85); \
         border-radius: 3px; } \
         .bloco-folha text { background: transparent; } \
         .fundo-folha, .fundo-folha viewport { background: #8c8f93; } \
         .tela-vazia { background-color: @window_bg_color; color: @window_fg_color; }",
    );
        if let Some(tela) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &tela,
                &provedor,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    });
}

// ---------------------------------------------------------------------
// Ligações de sinais
// ---------------------------------------------------------------------

fn ligar(app: &Compartilhado, widgets: &Tela, botoes: Botoes) {
    // Ações do menu simples: cada recurso com nome, sem botão
    // só-ícone pra adivinhar.
    {
        let grupo = gtk4::gio::SimpleActionGroup::new();
        let acoes: [(&str, AcaoJanela); 5] = [
            ("abrir", escolher_abrir),
            ("configuracoes", abrir_configuracoes),
            ("sobre", mostrar_sobre),
            ("fechar", fechar_documento),
            ("lateral", alternar_lateral),
        ];
        for (nome, funcao) in acoes {
            let acao = if nome == "fechar" {
                widgets.acao_fechar.clone()
            } else {
                gtk4::gio::SimpleAction::new(nome, None)
            };
            let app2 = app.clone();
            let widgets2 = widgets.clone();
            acao.connect_activate(move |_, _| funcao(&app2, &widgets2));
            grupo.add_action(&acao);
        }
        for (acao, funcao) in [
            (
                widgets.acao_salvar.clone(),
                escolher_salvar as fn(&Compartilhado, &Tela),
            ),
            (
                widgets.acao_apagar.clone(),
                apagar_imagem as fn(&Compartilhado, &Tela),
            ),
        ] {
            let app2 = app.clone();
            let widgets2 = widgets.clone();
            acao.connect_activate(move |_, _| funcao(&app2, &widgets2));
            grupo.add_action(&acao);
        }
        widgets.janela.insert_action_group("win", Some(&grupo));
    }
    // Desenho da folha.
    {
        let app = app.clone();
        let widgets2 = widgets.clone();
        widgets.area.set_draw_func(move |_, contexto, _, _| {
            desenhar(&app, contexto, origem_visual(&app, &widgets2));
        });
    }
    // Hover: demarcação aparece só sob o mouse (selecionado
    // continua demarcado). Só redesenha quando o alvo muda.
    {
        let app_hover = app.clone();
        let widgets_hover = widgets.clone();
        let movimento = gtk4::EventControllerMotion::new();
        movimento.connect_motion(move |_, x, y| {
            let (ox, oy) = origem_visual(&app_hover, &widgets_hover);
            super::clique::atualizar_hover(&app_hover, &widgets_hover, x - ox, y - oy);
        });
        let app = app.clone();
        let widgets2 = widgets.clone();
        movimento.connect_leave(move |_| {
            if app.borrow_mut().hover.take().is_some() {
                widgets2.area.queue_draw();
            }
        });
        widgets.area.add_controller(movimento);
    }
    // Clique na folha.
    {
        let app = app.clone();
        let widgets2 = widgets.clone();
        let clique = gtk4::GestureClick::new();
        clique.connect_pressed(move |_, _, x, y| {
            let (ox, oy) = origem_visual(&app, &widgets2);
            clicar_folha(&app, &widgets2, x - ox, y - oy);
        });
        widgets.area.add_controller(clique);
    }
    // Arrastar imagem (mover/redimensionar).
    {
        let app_inicio = app.clone();
        let widgets2 = widgets.clone();
        let arrasto = gtk4::GestureDrag::new();
        let widgets_inicio = widgets.clone();
        arrasto.connect_drag_begin(move |_, x, y| {
            let (ox, oy) = origem_visual(&app_inicio, &widgets_inicio);
            comecar_arrasto(&app_inicio, x - ox, y - oy);
        });
        let app2 = app.clone();
        let widgets3 = widgets.clone();
        arrasto.connect_drag_update(move |_, dx, dy| atualizar_arrasto(&app2, &widgets3, dx, dy));
        let app3 = app.clone();
        arrasto.connect_drag_end(move |_, _, _| {
            let mut a = app3.borrow_mut();
            a.guia = None;
            if let Some(arr) = a.arrasto.take() {
                if arr.mexeu {
                    a.retrato_pendente = false;
                }
            }
            drop(a);
            atualizar(&app3, &widgets2);
        });
        let app4 = app.clone();
        arrasto.connect_cancel(move |_, _| {
            let mut a = app4.borrow_mut();
            a.arrasto = None;
            a.guia = None;
        });
        widgets.area.add_controller(arrasto);
    }
    // Tema claro/escuro com o app aberto: ícones acompanham.
    {
        let widgets2 = widgets.clone();
        libadwaita::StyleManager::default().connect_dark_notify(move |_| {
            icones::atualizar_tema(widgets2.janela.upcast_ref::<gtk4::Widget>());
        });
    }
    // Geometria: redimensionar/maximizar/arrastar a divisória
    // guarda com debounce leve (nunca a cada pixel).
    {
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        widgets.janela.connect_default_width_notify(move |_| {
            agendar_geometria(&app2, &widgets2);
        });
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        widgets.janela.connect_default_height_notify(move |_| {
            agendar_geometria(&app2, &widgets2);
        });
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        widgets.janela.connect_maximized_notify(move |_| {
            agendar_geometria(&app2, &widgets2);
        });
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        widgets.divisoria.connect_position_notify(move |_| {
            agendar_geometria(&app2, &widgets2);
        });
    }
    // Fechar com edição não salva: pergunta antes de perder.
    {
        let app = app.clone();
        let widgets2 = widgets.clone();
        widgets.janela.connect_close_request(move |_| {
            guardar_geometria(&app, &widgets2);
            if app.borrow().alterado {
                confirmar_saida(&app, &widgets2);
                gtk4::glib::Propagation::Stop
            } else {
                gtk4::glib::Propagation::Proceed
            }
        });
    }
    {
        let app = app.clone();
        let widgets2 = widgets.clone();
        widgets
            .rolagem
            .vadjustment()
            .connect_value_changed(move |_| acompanhar_rolagem(&app, &widgets2));
    }
    // Barra flutuante e editores acompanham a rolagem.
    for ajuste in [widgets.rolagem.hadjustment(), widgets.rolagem.vadjustment()] {
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        ajuste.connect_value_changed(move |_| {
            widgets2.area.queue_draw();
            posicionar_editores(&app2, &widgets2);
        });
    }
    // Ctrl+roda sobre a folha: zoom ancorado no cursor. Sem
    // Ctrl, a roda rola normal (não intercepta). Só na área da
    // folha — painel/configurações não dão zoom.
    {
        let cursor = Rc::new(Cell::new((0.0f64, 0.0f64)));
        let movimento = gtk4::EventControllerMotion::new();
        let cursor2 = cursor.clone();
        movimento.connect_motion(move |_, x, y| cursor2.set((x, y)));
        widgets.sobreposicao.add_controller(movimento);
        let roda = gtk4::EventControllerScroll::new(
            gtk4::EventControllerScrollFlags::VERTICAL
                | gtk4::EventControllerScrollFlags::HORIZONTAL,
        );
        roda.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let app = app.clone();
        let widgets2 = widgets.clone();
        roda.connect_scroll(move |controle, _dx, dy| {
            let estado = controle.current_event_state();
            if !estado.contains(gtk4::gdk::ModifierType::CONTROL_MASK) {
                // A folha cobre a área de rolagem: roda sem Ctrl
                // rola o fluxo (Shift = horizontal).
                if dy != 0.0 || _dx != 0.0 {
                    let horizontal = estado.contains(gtk4::gdk::ModifierType::SHIFT_MASK);
                    let ajuste = if horizontal {
                        widgets2.rolagem.hadjustment()
                    } else {
                        widgets2.rolagem.vadjustment()
                    };
                    let delta = if dy != 0.0 { dy } else { _dx };
                    ajuste.set_value((ajuste.value() + delta * 90.0).clamp(
                        ajuste.lower(),
                        (ajuste.upper() - ajuste.page_size()).max(ajuste.lower()),
                    ));
                    return gtk4::glib::Propagation::Stop;
                }
                return gtk4::glib::Propagation::Proceed;
            }
            if dy == 0.0 {
                return gtk4::glib::Propagation::Proceed;
            }
            let (cx, cy) = cursor.get();
            // Ponto (página + pt) sob o cursor, no zoom antigo.
            let (zoom_antigo, pagina, ponto_x, ponto_y, largura_max) = {
                let a = app.borrow();
                if a.documento.is_none() {
                    return gtk4::glib::Propagation::Proceed;
                }
                let (ox, oy) = origem_visual(&app, &widgets2);
                let pagina = a.pagina_em_y(cy - oy);
                let (px, py) = a.origem_pagina(pagina);
                (
                    a.zoom,
                    pagina,
                    (cx - ox - px) / a.zoom,
                    (cy - oy - py) / a.zoom,
                    a.largura_maxima(),
                )
            };
            let fator = (-dy * 0.12).exp().clamp(0.5, 2.0);
            let zoom_novo = definir_zoom(&app, &widgets2, zoom_antigo * fator);
            let (origem_x, origem_y) = app.borrow().origem_pagina(pagina);
            // Reancora depois da alocação nova, sem roubar o foco.
            let widgets3 = widgets2.clone();
            gtk4::glib::idle_add_local_once(move || {
                let hadj = widgets3.rolagem.hadjustment();
                let vadj = widgets3.rolagem.vadjustment();
                let conteudo_x = largura_max * zoom_novo + MARGEM_FOLHA * 2.0;
                let centro_x = ((hadj.page_size() - conteudo_x) / 2.0).max(0.0);
                hadj.set_value((centro_x + origem_x + ponto_x * zoom_novo - cx).clamp(
                    hadj.lower(),
                    (hadj.upper() - hadj.page_size()).max(hadj.lower()),
                ));
                vadj.set_value((origem_y + ponto_y * zoom_novo - cy).clamp(
                    vadj.lower(),
                    (vadj.upper() - vadj.page_size()).max(vadj.lower()),
                ));
            });
            gtk4::glib::Propagation::Stop
        });
        widgets.sobreposicao.add_controller(roda);
    }
    // Campo de preencher: digitar, Tab, sugestão.
    {
        let app_entrada = app.clone();
        let widgets_entrada = widgets.clone();
        widgets.entrada.connect_changed(move |entrada| {
            if widgets_entrada.sincronizando.get() {
                return;
            }
            let app = &app_entrada;
            let widgets2 = &widgets_entrada;
            let mut a = app.borrow_mut();
            if let Selecao::Campo(i) = a.selecao {
                let texto = entrada.text().to_string();
                if a.estado.campos.get(i).map(|c| &c.texto) != Some(&texto) {
                    a.retrato();
                    if let Some(campo) = a.estado.campos.get_mut(i) {
                        campo.texto = texto;
                    }
                }
            }
            drop(a);
            widgets2.area.queue_draw();
            mostrar_sugestao(app, widgets2);
        });
        let app_teclas = app.clone();
        let widgets_teclas = widgets.clone();
        let teclas = gtk4::EventControllerKey::new();
        teclas.connect_key_pressed(move |_, tecla, _, estado| {
            let app = &app_teclas;
            let widgets2 = &widgets_teclas;
            if tecla == gtk4::gdk::Key::Return || tecla == gtk4::gdk::Key::KP_Enter {
                proximo_campo(app, widgets2, false);
                return gtk4::glib::Propagation::Stop;
            }
            if tecla == gtk4::gdk::Key::Tab || tecla == gtk4::gdk::Key::ISO_Left_Tab {
                let voltar = estado.contains(gtk4::gdk::ModifierType::SHIFT_MASK);
                proximo_campo(app, widgets2, voltar);
                return gtk4::glib::Propagation::Stop;
            }
            gtk4::glib::Propagation::Proceed
        });
        widgets.entrada.add_controller(teclas);
        let app = app.clone();
        let widgets2 = widgets.clone();
        widgets.sugestao.connect_clicked(move |_| {
            let mut a = app.borrow_mut();
            if let Selecao::Campo(i) = a.selecao {
                if let Some(campo) = a.estado.campos.get(i).cloned() {
                    if let Some(valor) = a.config.sugestao(&campo.rotulo).map(|s| s.to_string()) {
                        a.retrato();
                        a.estado.campos[i].texto = valor;
                        a.retrato_pendente = false;
                    }
                }
            }
            drop(a);
            atualizar(&app, &widgets2);
            focar_selecao(&app, &widgets2);
        });
    }
    // Bloco de editar: digitar com debounce (Enter só quebra a linha,
    // que é o comportamento natural do TextView sem respiro extra).
    {
        let app = app.clone();
        let widgets2 = widgets.clone();
        let pendente: Rc<RefCell<Option<gtk4::glib::SourceId>>> = Rc::new(RefCell::new(None));
        widgets.texto.buffer().connect_changed(move |buffer| {
            if widgets2.sincronizando.get() {
                return;
            }
            if let Some(id) = pendente.borrow_mut().take() {
                id.remove();
            }
            let app = app.clone();
            let widgets2 = widgets2.clone();
            let buffer = buffer.clone();
            let pendente2 = pendente.clone();
            let id =
                gtk4::glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
                    *pendente2.borrow_mut() = None;
                    let (inicio, fim) = buffer.bounds();
                    let texto = buffer.text(&inicio, &fim, false).to_string();
                    let mut a = app.borrow_mut();
                    if let Selecao::Bloco(i) = a.selecao {
                        if a.estado.blocos.get(i).map(|b| &b.texto) != Some(&texto) {
                            a.retrato();
                            if let Some(bloco) = a.estado.blocos.get_mut(i) {
                                bloco.texto = texto;
                            }
                        }
                    }
                    drop(a);
                    posicionar_editores(&app, &widgets2);
                    widgets2.area.queue_draw();
                    gtk4::glib::ControlFlow::Break
                });
            *pendente.borrow_mut() = Some(id);
        });
    }
    // Botões.
    macro_rules! ligar_botao {
        ($botao:expr, $acao:expr) => {{
            let app = app.clone();
            let widgets2 = widgets.clone();
            $botao.connect_clicked(move |_| {
                let acao: fn(&Compartilhado, &Tela) = $acao;
                acao(&app, &widgets2);
            });
        }};
    }
    ligar_botao!(botoes.abrir, escolher_abrir);
    {
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        widgets
            .botao_vazio
            .connect_clicked(move |_| escolher_abrir(&app2, &widgets2));
        // Arrastar um PDF pra janela abre ele (com a mesma
        // confirmação se houver edição não salva).
        let soltar =
            gtk4::DropTarget::new(gtk4::gio::File::static_type(), gtk4::gdk::DragAction::COPY);
        let app = app.clone();
        let widgets2 = widgets.clone();
        soltar.connect_drop(move |_, valor, _, _| {
            if let Ok(arquivo) = valor.get::<gtk4::gio::File>() {
                if let Some(caminho) = arquivo.path() {
                    abrir_com_confirmacao(&app, &widgets2, caminho);
                    return true;
                }
            }
            false
        });
        widgets.janela.add_controller(soltar);
    }
    {
        let app = app.clone();
        let widgets2 = widgets.clone();
        widgets.entrada_pagina.connect_activate(move |entrada| {
            if let Ok(numero) = entrada.text().trim().parse::<i64>() {
                ir_para_pagina(&app, &widgets2, numero - 1);
            }
            atualizar(&app, &widgets2);
        });
    }
    {
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        widgets.botao_lateral.connect_clicked(move |_| {
            alternar_lateral(&app2, &widgets2);
        });
    }
    ligar_botao!(botoes.salvar, escolher_salvar);
    ligar_botao!(botoes.configuracoes, abrir_configuracoes);
    ligar_botao!(botoes.botao_data, inserir_data);
    ligar_botao!(botoes.botao_assinatura, inserir_assinatura);
    ligar_botao!(botoes.botao_imagem, escolher_imagem);
    ligar_botao!(widgets.desfazer, desfazer);
    ligar_botao!(widgets.refazer, refazer);
    for (botao, delta) in [(&botoes.anterior, -1i64), (&botoes.proxima, 1i64)] {
        let app = app.clone();
        let widgets2 = widgets.clone();
        botao.connect_clicked(move |_| mudar_pagina(&app, &widgets2, delta));
    }
    for (botao, fator) in [(&botoes.zoom_menos, 0.8f64), (&botoes.zoom_mais, 1.25f64)] {
        let app = app.clone();
        let widgets2 = widgets.clone();
        botao.connect_clicked(move |_| mudar_zoom(&app, &widgets2, fator));
    }
    // Atalhos.
    {
        let app = app.clone();
        let widgets2 = widgets.clone();
        let teclas = gtk4::EventControllerKey::new();
        teclas.connect_key_pressed(move |_, tecla, _, estado| {
            let ctrl = estado.contains(gtk4::gdk::ModifierType::CONTROL_MASK);
            let shift = estado.contains(gtk4::gdk::ModifierType::SHIFT_MASK);
            let tecla = tecla.to_lower();
            if ctrl {
                match tecla {
                    gtk4::gdk::Key::z if shift => refazer(&app, &widgets2),
                    gtk4::gdk::Key::z => desfazer(&app, &widgets2),
                    gtk4::gdk::Key::y => refazer(&app, &widgets2),
                    gtk4::gdk::Key::o => escolher_abrir(&app, &widgets2),
                    gtk4::gdk::Key::s => escolher_salvar(&app, &widgets2),
                    gtk4::gdk::Key::plus | gtk4::gdk::Key::equal => {
                        mudar_zoom(&app, &widgets2, 1.25)
                    }
                    gtk4::gdk::Key::minus => mudar_zoom(&app, &widgets2, 0.8),
                    gtk4::gdk::Key::_0 => {
                        definir_zoom(&app, &widgets2, 1.0);
                    }
                    _ => return gtk4::glib::Propagation::Proceed,
                }
                return gtk4::glib::Propagation::Stop;
            }
            // Digitando num editor, Delete/PageUp são do texto.
            let digitando = widgets2.entrada.has_focus() || widgets2.texto.has_focus();
            match tecla {
                gtk4::gdk::Key::F9 => {
                    alternar_lateral(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Return | gtk4::gdk::Key::KP_Enter
                    if app.borrow().cortando.is_some() =>
                {
                    super::acoes::confirmar_corte(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Escape if app.borrow().cortando.is_some() => {
                    super::acoes::cancelar_corte(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Escape => {
                    flush_editor(&app, &widgets2);
                    app.borrow_mut().selecao = Selecao::Nenhuma;
                    atualizar(&app, &widgets2);
                    widgets2.area.grab_focus();
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Delete if !digitando => {
                    apagar_imagem(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Page_Down if !digitando => {
                    mudar_pagina(&app, &widgets2, 1);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Page_Up if !digitando => {
                    mudar_pagina(&app, &widgets2, -1);
                    gtk4::glib::Propagation::Stop
                }
                _ => gtk4::glib::Propagation::Proceed,
            }
        });
        widgets.janela.add_controller(teclas);
    }
}

/// Lateral: lado (esquerda/direita), oculta ou não, largura.
/// Sem documento some sempre; oculta, a folha ganha o espaço.
pub(super) fn aplicar_lateral(app: &Compartilhado, widgets: &Tela, tem_doc: bool) {
    let (esquerda, oculto, largura_painel) = {
        let a = app.borrow();
        (
            a.config.painel_esquerda,
            a.config.painel_oculto,
            if a.config.painel_largura > 0 {
                a.config.painel_largura
            } else {
                238
            },
        )
    };
    let painel_eh_inicio = widgets
        .divisoria
        .start_child()
        .map(|f| f == widgets.painel.clone().upcast::<gtk4::Widget>())
        .unwrap_or(false);
    if esquerda != painel_eh_inicio {
        // Troca de lado sem perder documento nem edição: só
        // reparenta os dois filhos do divisor.
        let largura = if widgets.painel.width() > 0 {
            widgets.painel.width()
        } else {
            largura_painel
        };
        widgets.divisoria.set_start_child(None::<&gtk4::Widget>);
        widgets.divisoria.set_end_child(None::<&gtk4::Widget>);
        if esquerda {
            widgets.divisoria.set_start_child(Some(&widgets.painel));
            widgets.divisoria.set_end_child(Some(&widgets.sobreposicao));
            widgets.divisoria.set_resize_start_child(false);
            widgets.divisoria.set_resize_end_child(true);
            widgets.divisoria.set_position(largura);
        } else {
            widgets
                .divisoria
                .set_start_child(Some(&widgets.sobreposicao));
            widgets.divisoria.set_end_child(Some(&widgets.painel));
            widgets.divisoria.set_resize_start_child(true);
            widgets.divisoria.set_resize_end_child(false);
            let total = widgets.divisoria.width().max(640);
            widgets.divisoria.set_position((total - largura).max(320));
        }
    }
    widgets.painel.set_visible(tem_doc && !oculto);
    widgets.botao_lateral.set_sensitive(tem_doc);
    let textos = app.borrow().textos();
    widgets.botao_lateral.set_tooltip_text(Some(if oculto {
        textos.mostrar_lateral
    } else {
        textos.ocultar_lateral
    }));
    if widgets.botao_lateral.is_active() == oculto {
        widgets.botao_lateral.set_active(!oculto);
    }
}

fn alternar_lateral(app: &Compartilhado, widgets: &Tela) {
    {
        let mut a = app.borrow_mut();
        if a.documento.is_none() {
            return;
        }
        a.config.painel_oculto = !a.config.painel_oculto;
        let _ = a.config.salvar();
    }
    atualizar(app, widgets);
}

/// Guarda tamanho/maximizada/largura do painel nas
/// configurações do programa. Escrita pequena e rara.
fn guardar_geometria(app: &Compartilhado, widgets: &Tela) {
    if let Some(fonte) = widgets.geometria_agendada.replace(None) {
        fonte.remove();
    }
    let (largura, altura) = widgets.janela.default_size();
    let maximizada = widgets.janela.is_maximized();
    let painel = if widgets.painel.is_visible() && widgets.painel.width() > 0 {
        widgets.painel.width()
    } else {
        0
    };
    let mut a = app.borrow_mut();
    if (640..=7680).contains(&largura) {
        a.config.janela_largura = largura;
    }
    if (480..=4320).contains(&altura) {
        a.config.janela_altura = altura;
    }
    a.config.janela_maximizada = maximizada;
    if (180..=640).contains(&painel) {
        a.config.painel_largura = painel;
    }
    let _ = a.config.salvar();
}

fn agendar_geometria(app: &Compartilhado, widgets: &Tela) {
    if let Some(fonte) = widgets.geometria_agendada.replace(None) {
        fonte.remove();
    }
    let app = app.clone();
    let widgets2 = widgets.clone();
    let fonte =
        gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
            widgets2.geometria_agendada.set(None);
            guardar_geometria(&app, &widgets2);
        });
    widgets.geometria_agendada.set(Some(fonte));
}

fn desfazer(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    // Fecha o retrato pendente da digitação antes de desfazer.
    a.retrato_pendente = false;
    if let Some(anterior) = {
        let atual = a.estado.clone();
        a.historico.desfazer(&atual)
    } {
        let paginas_antes = a.estado.paginas.clone();
        a.estado = anterior;
        a.selecao = Selecao::Nenhuma;
        a.superficies_imagem.clear();
        if a.estado.paginas != paginas_antes {
            // Página voltou/saiu: detecção e cache por índice
            // final não valem mais; redetecta a atual sem duplicar.
            a.sincronizar_paginas();
            a.cache.clear();
            a.cache_ordem.clear();
            a.paginas_detectadas.clear();
            a.imagens_originais.clear();
            a.caminhos.clear();
        }
    }
    drop(a);
    detectar_pagina(app, Some(widgets), false);
    atualizar(app, widgets);
}

fn refazer(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    a.retrato_pendente = false;
    if let Some(proximo) = {
        let atual = a.estado.clone();
        a.historico.refazer(&atual)
    } {
        let paginas_antes = a.estado.paginas.clone();
        a.estado = proximo;
        a.selecao = Selecao::Nenhuma;
        a.superficies_imagem.clear();
        if a.estado.paginas != paginas_antes {
            a.sincronizar_paginas();
            a.cache.clear();
            a.cache_ordem.clear();
            a.paginas_detectadas.clear();
            a.imagens_originais.clear();
            a.caminhos.clear();
        }
    }
    drop(a);
    detectar_pagina(app, Some(widgets), false);
    atualizar(app, widgets);
}

fn mudar_pagina(app: &Compartilhado, widgets: &Tela, delta: i64) {
    let atual = app.borrow().pagina as i64;
    ir_para_pagina(app, widgets, atual + delta);
}

/// Rola até a página (contínuo: não troca de tela, só rola).
pub(super) fn ir_para_pagina(app: &Compartilhado, widgets: &Tela, destino: i64) {
    flush_editor(app, widgets);
    let (nova, origem_y) = {
        let mut a = app.borrow_mut();
        let total = a.total_paginas();
        if total == 0 {
            return;
        }
        let nova = destino.clamp(0, total as i64 - 1) as usize;
        a.pagina = nova;
        a.retrato_pendente = false;
        (nova, a.origem_pagina(nova).1)
    };
    if detectar_pagina_em(app, Some(widgets), nova, false) {
        status(widgets, app.borrow().textos().detectando_pagina);
    }
    atualizar(app, widgets);
    let vadj = widgets.rolagem.vadjustment();
    vadj.set_value((origem_y - MARGEM_FOLHA / 2.0).clamp(
        vadj.lower(),
        (vadj.upper() - vadj.page_size()).max(vadj.lower()),
    ));
    pre_renderizar_vizinhas(app, widgets);
}

/// Rolagem contínua: indicador acompanha e a página que entra
/// na tela é detectada/pré-renderizada (só visíveis/vizinhas).
fn acompanhar_rolagem(app: &Compartilhado, widgets: &Tela) {
    // Reentrância: mexer em widget (set_value da rolagem,
    // set_size_request do fluxo, grab_focus) emite
    // value-changed na hora, às vezes com outro caminho
    // segurando borrow do estado — era o panic
    // "RefCell already borrowed" rolando com editor aberto.
    // Se o estado está emprestado, reagenda uma vez no idle
    // em vez de emprestar de novo.
    let vadj = widgets.rolagem.vadjustment();
    let y = vadj.value() + vadj.page_size() / 3.0;
    let (nova, total) = match app.try_borrow() {
        Ok(a) => {
            if a.documento.is_none() {
                return;
            }
            (a.pagina_em_y(y), a.tamanhos.len())
        }
        Err(_) => {
            reagendar_rolagem(app, widgets);
            return;
        }
    };
    let mudou = match app.try_borrow_mut() {
        Ok(mut a) => {
            if a.pagina == nova {
                false
            } else {
                a.pagina = nova;
                true
            }
        }
        Err(_) => {
            reagendar_rolagem(app, widgets);
            return;
        }
    };
    if mudou {
        atualizar(app, widgets);
        detectar_pagina_em(app, Some(widgets), nova, false);
        if nova + 1 < total {
            detectar_pagina_em(app, Some(widgets), nova + 1, false);
        }
        pre_renderizar_vizinhas(app, widgets);
    }
}

/// Reagenda acompanhar_rolagem no idle, uma vez só: quando o
/// callback de rolagem chega com o estado emprestado por outro
/// caminho, o indicador/detecção alcançam no próximo respiro
/// em vez de derrubar o app.
fn reagendar_rolagem(app: &Compartilhado, widgets: &Tela) {
    if widgets.rolagem_agendada.replace(true) {
        return;
    }
    let app = app.clone();
    let widgets = widgets.clone();
    gtk4::glib::idle_add_local_once(move || {
        widgets.rolagem_agendada.set(false);
        acompanhar_rolagem(&app, &widgets);
    });
}

fn mudar_zoom(app: &Compartilhado, widgets: &Tela, fator: f64) {
    let atual = app.borrow().zoom;
    definir_zoom(app, widgets, atual * fator);
}

fn definir_zoom(app: &Compartilhado, widgets: &Tela, zoom: f64) -> f64 {
    let mut a = app.borrow_mut();
    let (largura, altura) = a.tamanho_pagina();
    // Teto pelo tamanho da página: renderizar não pode explodir.
    let teto = (6000.0 / largura.max(altura).max(1.0)).min(4.0);
    a.zoom = zoom.clamp(0.3, teto.max(0.3));
    let aplicado = a.zoom;
    drop(a);
    atualizar(app, widgets);
    pre_renderizar_vizinhas(app, widgets);
    aplicado
}

#[cfg(test)]
fn rolagem_ancorada(cursor: f64, ponto_pt: f64, zoom: f64, centro: f64) -> f64 {
    centro + MARGEM_FOLHA + ponto_pt * zoom - cursor
}

/// Texto digitado entra no estado agora, sem esperar o debounce:
/// salvar/trocar de modo/página/desfazer nunca perdem as últimas
/// letras.
/// Tags de negrito/itálico do editor de parágrafo: trecho com
/// estilo próprio continua com o estilo digitando.
fn tag_editor(buffer: &gtk4::TextBuffer, nome: &str) -> gtk4::TextTag {
    if let Some(tag) = buffer.tag_table().lookup(nome) {
        return tag;
    }
    let tag = gtk4::TextTag::new(Some(nome));
    if nome == "bpe-negrito" {
        tag.set_weight(700);
    } else {
        tag.set_style(gtk4::pango::Style::Italic);
    }
    buffer.tag_table().add(&tag);
    tag
}

fn aplicar_trechos_editor(buffer: &gtk4::TextBuffer, trechos: &[TrechoEstilo]) {
    let (inicio, fim) = buffer.bounds();
    buffer.remove_all_tags(&inicio, &fim);
    for trecho in trechos {
        let de = buffer.iter_at_offset(trecho.inicio as i32);
        let ate = buffer.iter_at_offset(trecho.fim as i32);
        if trecho.negrito {
            buffer.apply_tag(&tag_editor(buffer, "bpe-negrito"), &de, &ate);
        }
        if trecho.italico {
            buffer.apply_tag(&tag_editor(buffer, "bpe-italico"), &de, &ate);
        }
    }
}

fn ler_trechos_editor(buffer: &gtk4::TextBuffer) -> Vec<TrechoEstilo> {
    let total = buffer.char_count().max(0) as usize;
    let mut trechos = Vec::new();
    let mut atual: Option<TrechoEstilo> = None;
    for i in 0..total {
        let iter = buffer.iter_at_offset(i as i32);
        let negrito = iter.has_tag(&tag_editor(buffer, "bpe-negrito"));
        let italico = iter.has_tag(&tag_editor(buffer, "bpe-italico"));
        match atual {
            Some(mut trecho) if trecho.negrito == negrito && trecho.italico == italico => {
                trecho.fim = i + 1;
                atual = Some(trecho);
            }
            _ => {
                if let Some(trecho) = atual.take() {
                    if trecho.negrito || trecho.italico {
                        trechos.push(trecho);
                    }
                }
                atual = Some(TrechoEstilo {
                    inicio: i,
                    fim: i + 1,
                    negrito,
                    italico,
                });
            }
        }
    }
    if let Some(trecho) = atual {
        if trecho.negrito || trecho.italico {
            trechos.push(trecho);
        }
    }
    trechos
}

pub(super) fn flush_editor(app: &Compartilhado, widgets: &Tela) {
    // Lê o editor sem segurar borrow: ler widget pode emitir
    // sinal, e sinal com borrow segurado é o panic de
    // reentrância que derrubava o app rolando.
    let selecao = app.borrow().selecao;
    let mut trechos_editor: Vec<TrechoEstilo> = Vec::new();
    let texto_editor = match selecao {
        Selecao::Bloco(_) => {
            let buffer = widgets.texto.buffer();
            let (inicio, fim) = buffer.bounds();
            trechos_editor = ler_trechos_editor(&buffer);
            Some(buffer.text(&inicio, &fim, false).to_string())
        }
        Selecao::Campo(_) => Some(widgets.entrada.text().to_string()),
        _ => None,
    };
    let Some(texto) = texto_editor else { return };
    let mut a = app.borrow_mut();
    match selecao {
        Selecao::Bloco(i)
            if a.estado.blocos.get(i).map(|b| &b.texto) != Some(&texto)
                || a.estado.blocos.get(i).map(|b| &b.trechos) != Some(&trechos_editor) =>
        {
            a.retrato();
            if let Some(bloco) = a.estado.blocos.get_mut(i) {
                bloco.texto = texto;
                bloco.trechos = trechos_editor;
            }
            a.retrato_pendente = false;
        }
        Selecao::Campo(i) if a.estado.campos.get(i).map(|c| &c.texto) != Some(&texto) => {
            a.retrato();
            if let Some(campo) = a.estado.campos.get_mut(i) {
                campo.texto = texto;
            }
            a.retrato_pendente = false;
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------
// Atualização da tela
// ---------------------------------------------------------------------

pub(super) fn atualizar(app: &Compartilhado, widgets: &Tela) {
    resolver_fonte_tela(app, widgets);
    // Fotografia do estado e solta o borrow ANTES de mexer em
    // widget: set_size_request/set_text emitem sinais na hora
    // (rolagem muda, foco muda) e callback com borrow segurado
    // era o panic "RefCell already borrowed".
    let foto = {
        let a = app.borrow();
        let (largura_tela, altura_tela) = a.tamanho_conteudo();
        let total = a.total_paginas();
        let rotulo = if a.documento.is_some() {
            preencher(a.textos().pagina_de, &[("total", &total.to_string())])
        } else {
            a.textos().sem_documento.to_string()
        };
        let formato = a.formato_selecionado().unwrap_or(a.config.formato_padrao);
        let contexto = match a.selecao {
            Selecao::Campo(_) => ContextoPainel::Campo,
            Selecao::Bloco(_) => ContextoPainel::Paragrafo,
            Selecao::Imagem(_) | Selecao::ImagemOriginal(_) => ContextoPainel::Imagem,
            Selecao::Nenhuma => ContextoPainel::Nada,
        };
        let dado_guardado = match a.selecao {
            Selecao::Campo(i) => a.estado.campos.get(i).and_then(|campo| {
                if campo.texto.is_empty() {
                    a.config
                        .sugestao(&campo.rotulo)
                        .map(|valor| preencher(a.textos().usar_valor, &[("valor", valor)]))
                } else {
                    None
                }
            }),
            _ => None,
        };
        let textos = a.textos();
        let extras = {
            let dados = [
                (0usize, textos.nome_guardado, &a.config.nome),
                (1, textos.endereco_guardado, &a.config.endereco),
                (2, textos.telefone_guardado, &a.config.telefone),
                (3, textos.cidade_guardada, &a.config.cidade),
            ]
            .into_iter()
            .filter(|(_, _, valor)| !valor.trim().is_empty())
            .map(|(i, rotulo, valor)| (i, rotulo.to_string(), valor.clone()))
            .collect();
            let (campo_tem_texto, imagem_area, fonte_original) = match a.selecao {
                Selecao::Campo(i) => (
                    a.estado
                        .campos
                        .get(i)
                        .map(|c| !c.texto.is_empty())
                        .unwrap_or(false),
                    None,
                    None,
                ),
                Selecao::Bloco(i) => (
                    false,
                    None,
                    a.estado
                        .blocos
                        .get(i)
                        .and_then(|b| b.fonte_original.clone()),
                ),
                Selecao::Imagem(i) => (false, a.estado.imagens.get(i).map(|img| img.area), None),
                Selecao::ImagemOriginal(i) => {
                    (false, a.imagens_originais.get(i).map(|o| o.area), None)
                }
                Selecao::Nenhuma => (false, None, None),
            };
            let imagem_ajustes = match a.selecao {
                Selecao::Imagem(i) => a.estado.imagens.get(i).map(|img| {
                    (
                        img.brilho,
                        img.contraste,
                        img.saturacao,
                        img.preto_branco,
                        img.transparencia,
                        img.sombra,
                        img.largura_px,
                        img.altura_px,
                        img.rotacao,
                        a.cortando.is_some(),
                    )
                }),
                Selecao::ImagemOriginal(_) => Some((
                    0.0,
                    0.0,
                    1.0,
                    false,
                    0.0,
                    0.0,
                    0,
                    0,
                    0,
                    a.cortando.is_some(),
                )),
                _ => None,
            };
            PainelExtras {
                dados,
                campo_tem_texto,
                imagem_area,
                imagem_ajustes,
                fonte_original,
                margens: (
                    a.estado.margens.cima,
                    a.estado.margens.baixo,
                    a.estado.margens.esquerda,
                    a.estado.margens.direita,
                ),
            }
        };
        (
            largura_tela,
            altura_tela,
            a.documento.is_some(),
            total,
            a.pagina,
            rotulo,
            format!("{}%", (a.zoom * 100.0).round() as i64),
            a.historico.pode_desfazer(),
            a.historico.pode_refazer(),
            a.salvando,
            matches!(a.selecao, Selecao::Imagem(_) | Selecao::ImagemOriginal(_)),
            formato,
            contexto,
            dado_guardado,
            textos,
            extras,
        )
    };
    let (
        largura_tela,
        altura_tela,
        tem_doc,
        total,
        pagina,
        rotulo,
        rotulo_zoom,
        pode_desfazer,
        pode_refazer,
        salvando,
        imagem_selecionada,
        formato,
        contexto,
        dado_guardado,
        textos,
        extras,
    ) = foto;
    widgets
        .fixo
        .set_size_request(largura_tela as i32, altura_tela as i32);
    widgets.area.queue_draw();
    widgets.entrada_pagina.set_visible(tem_doc);
    if tem_doc && !widgets.entrada_pagina.has_focus() {
        widgets.entrada_pagina.set_text(&(pagina + 1).to_string());
    }
    widgets.rotulo_pagina.set_text(&rotulo);
    widgets.rotulo_zoom.set_text(&rotulo_zoom);
    widgets.vazio.set_visible(!tem_doc);
    widgets.desfazer.set_sensitive(pode_desfazer);
    widgets.refazer.set_sensitive(pode_refazer);
    widgets.salvar.set_sensitive(tem_doc && !salvando);
    widgets
        .botao_data
        .set_sensitive(tem_doc && contexto == ContextoPainel::Campo);
    widgets.botao_assinatura.set_sensitive(tem_doc);
    widgets.botao_imagem.set_sensitive(tem_doc);
    widgets.anterior.set_sensitive(tem_doc && pagina > 0);
    widgets.proxima.set_sensitive(tem_doc && pagina + 1 < total);
    widgets.zoom_menos.set_sensitive(tem_doc);
    widgets.rotulo_zoom.set_sensitive(tem_doc);
    widgets.zoom_mais.set_sensitive(tem_doc);
    widgets.acao_salvar.set_enabled(tem_doc && !salvando);
    widgets.acao_fechar.set_enabled(tem_doc);
    widgets.acao_apagar.set_enabled(imagem_selecionada);
    // Painel lateral só com documento; sem documento, tela
    // vazia limpa. Seção e valores sempre do que está
    // selecionado.
    aplicar_lateral(app, widgets, tem_doc);
    widgets.barra.mostrar(
        textos,
        &formato,
        contexto,
        dado_guardado.as_deref(),
        &extras,
    );
    posicionar_editores(app, widgets);
    widgets.area.queue_draw();
}

/// Origem visual do fluxo contínuo dentro da janela: já conta
/// folha centrada e rolagem. Coordenada da folha + isto =
/// coordenada na janela; clique faz o caminho inverso.
/// Conta pelos ajustes de rolagem, não pela alocação do fluxo:
/// no sinal de rolagem a alocação ainda é a antiga, e editor/
/// barra posicionados por ela descolavam do texto ao rolar.
pub(super) fn origem_visual(app: &Compartilhado, widgets: &Tela) -> (f64, f64) {
    let (largura_conteudo, _) = app.borrow().tamanho_conteudo();
    let hadj = widgets.rolagem.hadjustment();
    let vadj = widgets.rolagem.vadjustment();
    let centro_x = ((hadj.page_size() - largura_conteudo) / 2.0).max(0.0);
    (centro_x - hadj.value(), -vadj.value())
}

/// CSS do editor sobre a folha: fonte, tamanho, cor e peso reais
/// do que vai salvar — inclusive no tema escuro, onde o texto
/// herdaria branco sobre a folha branca.
fn css_editor(
    formato: &Formatacao,
    zoom: f64,
    fonte_tela: Option<&bigpdfeditor::fonte_tela::FonteTela>,
) -> String {
    // Prioridade é do PDF: fonte embutida/exata primeiro,
    // equivalente de reserva pro caractere sem glifo.
    let familias = match fonte_tela {
        Some(fonte) => fonte.familias_css(formato.familia),
        None => format!("\"{}\"", formato.familia.nome_tela()),
    };
    let reserva = match formato.familia {
        Familia::SemSerifa => "Sans",
        Familia::ComSerifa => "Serif",
        Familia::Mono => "Monospace",
    };
    format!(
        ".bloco-folha, .bloco-folha text, .campo-folha {{ \
         font-family: {}, {}; font-size: {}px; line-height: {}px; \
         color: {}; font-weight: {}; font-style: {}; \
         text-decoration: {}; padding: 0; }}",
        familias,
        reserva,
        (formato.tamanho * zoom).max(1.0),
        (formato.altura_linha() * zoom).max(1.0),
        formato.cor.para_hex(),
        if formato.negrito { "bold" } else { "normal" },
        if formato.italico { "italic" } else { "normal" },
        if formato.sublinhado {
            "underline"
        } else {
            "none"
        },
    )
}

/// Resolve a fonte de tela do parágrafo selecionado, uma vez
/// por fonte/documento (cache): embutida do PDF primeiro,
/// família exata do sistema depois, equivalente por último.
fn resolver_fonte_tela(app: &Compartilhado, widgets: &Tela) {
    let pedido = {
        let a = app.borrow();
        let Selecao::Bloco(i) = a.selecao else {
            return;
        };
        let Some(bloco) = a.estado.blocos.get(i) else {
            return;
        };
        let Some(nome) = bloco.fonte_original.clone() else {
            return;
        };
        if a.fontes_tela.contains_key(&nome) {
            return;
        }
        let origem = a
            .estado
            .paginas
            .get(bloco.pagina)
            .and_then(|p| p.origem)
            .unwrap_or(bloco.pagina);
        (
            nome,
            bloco.fonte_recurso.clone(),
            origem,
            bloco.texto_original.clone(),
            bloco.formato.negrito,
            bloco.formato.italico,
            a.caminho.clone(),
            a.senha.as_ref().map(|s| s.copia()),
        )
    };
    let (nome, recurso, origem, texto, negrito, italico, caminho, mut senha) = pedido;
    // 1) Embutida no PDF, se aproveitável e a licença permitir.
    let mut embutida_nome: Option<String> = None;
    if let (Some(caminho), Some(recurso)) = (&caminho, &recurso) {
        let senha_texto = senha
            .as_ref()
            .and_then(|b| std::str::from_utf8(b).ok().map(|s| s.to_string()));
        if let Some(embutida) = bigpdfeditor::fonte_tela::extrair_embutida(
            caminho,
            senha_texto.as_deref(),
            origem,
            recurso,
            &texto,
        ) {
            // Arquivo temporário seguro, fora do projeto, só pra
            // edição; apagado ao fechar/trocar de documento.
            let temporario = std::env::temp_dir().join(format!(
                "bigpdfeditor-fonte-{}-{}.{}",
                std::process::id(),
                nome.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>(),
                embutida.extensao
            ));
            let escreveu = std::fs::write(&temporario, &embutida.bytes).is_ok();
            if escreveu {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(
                        &temporario,
                        std::fs::Permissions::from_mode(0o600),
                    );
                }
                // Nome da família como o sistema lê do arquivo.
                let familia = std::process::Command::new("fc-query")
                    .args(["-f", "%{family}", temporario.to_string_lossy().as_ref()])
                    .output()
                    .ok()
                    .and_then(|saida| {
                        let texto = String::from_utf8_lossy(&saida.stdout)
                            .trim()
                            .split(',')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        (!texto.is_empty()).then_some(texto)
                    });
                let carregou = familia.is_some()
                    && widgets
                        .texto
                        .pango_context()
                        .font_map()
                        .map(|mapa| {
                            // FFI fontconfig+PangoFT2: registra a
                            // fonte embutida só neste processo
                            // (pango_font_map_add_font_file só
                            // existe no Pango >= 1.56).
                            use gtk4::glib::translate::ToGlibPtr;
                            let caminho =
                                std::ffi::CString::new(temporario.to_string_lossy().as_bytes());
                            match caminho {
                                Ok(caminho) => unsafe {
                                    #[link(name = "fontconfig")]
                                    extern "C" {
                                        fn FcConfigAppFontAddFile(
                                            config: *mut std::ffi::c_void,
                                            file: *const u8,
                                        ) -> i32;
                                    }
                                    #[link(name = "pangoft2-1.0")]
                                    extern "C" {
                                        fn pango_fc_font_map_config_changed(
                                            map: *mut std::ffi::c_void,
                                        );
                                    }
                                    let ok = FcConfigAppFontAddFile(
                                        std::ptr::null_mut(),
                                        caminho.as_ptr() as *const u8,
                                    ) != 0;
                                    if ok {
                                        pango_fc_font_map_config_changed(
                                            <gtk4::pango::FontMap as ToGlibPtr<
                                                *mut gtk4::pango::ffi::PangoFontMap,
                                            >>::to_glib_none(
                                                &mapa
                                            )
                                            .0
                                                as *mut std::ffi::c_void,
                                        );
                                    }
                                    ok
                                },
                                Err(_) => false,
                            }
                        })
                        .unwrap_or(false);
                if carregou {
                    embutida_nome = familia;
                    app.borrow_mut().fontes_temp.push(temporario);
                } else {
                    let _ = std::fs::remove_file(&temporario);
                }
            }
        }
    }
    if let Some(bytes) = &mut senha {
        bytes.fill(0);
    }
    // 2) Família exata do sistema (fontconfig é o banco).
    let sistema = if embutida_nome.is_none() {
        bigpdfeditor::fonte_tela::sistema_exata(&nome, negrito, italico)
    } else {
        None
    };
    let escolhida = bigpdfeditor::fonte_tela::escolher(sistema, embutida_nome);
    app.borrow_mut().fontes_tela.insert(nome, escolhida);
}

/// Alocação do editor sobre a folha: x/y podem ser negativos
/// (rolagem tirou o editor da tela), largura/altura nunca —
/// tamanho negativo era o warning do GtkEntry ao rolar.
fn alocacao_editor(x: f64, y: f64, largura: f64, altura: f64) -> (i32, i32, i32, i32) {
    (
        x.round() as i32,
        y.round() as i32,
        (largura.round() as i32).max(1),
        (altura.round() as i32).max(1),
    )
}

/// Posição do editor na camada, em coordenadas da janela da
/// folha: origem da página + área do campo/parágrafo vezes o
/// zoom + origem visual (folha centrada e rolagem). Rolar muda
/// só a origem visual, igual ao desenho da folha — editor e
/// texto andam juntos, sem deslocamento relativo.
fn posicao_editor(
    origem_pagina: (f64, f64),
    origem_visual: (f64, f64),
    area: Retangulo,
    zoom: f64,
) -> (i32, i32, i32, i32) {
    alocacao_editor(
        origem_pagina.0 + area.x * zoom + origem_visual.0,
        origem_pagina.1 + area.y * zoom + origem_visual.1,
        area.largura * zoom,
        area.altura * zoom,
    )
}

/// Põe o widget na camada absoluta com o tamanho da caixa:
/// tamanho pedido explícito (o natural encolhia o editor pra
/// uma letra) e posição livre, inclusive negativa.
fn posicionar_na_camada(
    widgets: &Tela,
    widget: &impl IsA<gtk4::Widget>,
    pos: (i32, i32, i32, i32),
) {
    let widget = widget.as_ref();
    widget.set_size_request(pos.2.max(1), pos.3.max(1));
    widgets.camada.move_(widget, pos.0 as f64, pos.1 as f64);
}

fn posicionar_editores(app: &Compartilhado, widgets: &Tela) {
    // Fotografia e solta o borrow antes de mexer em widget
    // (sinal reentrante com borrow segurado derrubava o app).
    // Não esconder o editor em uso: esconder derruba o foco e a
    // digitação seguinte (Enter, próxima palavra) cai no vazio.
    enum Foto {
        Campo {
            pos: (i32, i32, i32, i32),
            texto: String,
            css: String,
            alinhamento: f32,
        },
        Bloco {
            pos: (i32, i32, i32, i32),
            texto: String,
            css: String,
            margem_direita: i32,
            recuo_px: i32,
            justificacao: gtk4::Justification,
            trechos: Vec<TrechoEstilo>,
        },
        Nenhum,
    }
    let foto = {
        let a = app.borrow();
        let (ox, oy) = origem_visual(app, widgets);
        match a.selecao {
            Selecao::Campo(i) => match a.estado.campos.get(i) {
                Some(campo) => {
                    let area = campo
                        .area
                        .deslocado(0.0, deslocamento_em(&a, campo.pagina, campo.area.y));
                    // Linha de base igual digitando e depois de
                    // sair: o desenho final põe a base em
                    // campo.y + 0,9*tamanho; o Entry centra o
                    // texto na caixa, então a caixa do editor é
                    // a altura da linha, deslocada pra base cair
                    // no mesmo lugar (sem pulo ao sair).
                    let formato = campo.formato;
                    // Altura da linha do campo, nada vazando
                    // abaixo da linha do formulário; base do
                    // texto no mesmo lugar digitando e depois.
                    let area = Retangulo::new(
                        area.x,
                        area.y + formato.tamanho * 0.05 - 1.0,
                        area.largura,
                        area.altura,
                    );
                    Foto::Campo {
                        pos: posicao_editor(a.origem_pagina(campo.pagina), (ox, oy), area, a.zoom),
                        texto: campo.texto.clone(),
                        css: css_editor(&campo.formato, a.zoom, None),
                        alinhamento: match campo.formato.alinhamento {
                            Alinhamento::Centro => 0.5,
                            Alinhamento::Direita => 1.0,
                            _ => 0.0,
                        },
                    }
                }
                None => Foto::Nenhum,
            },
            Selecao::Bloco(i) => match a.estado.blocos.get(i) {
                Some(bloco) => {
                    // Clicar pra editar não aumenta o campo
                    // demarcado: abre do tamanho do bloco
                    // original; só cresce com linha nova de
                    // verdade no texto editado.
                    let altura_editor = reflow::altura_editor(
                        &bloco.texto,
                        bloco.area.largura,
                        &bloco.formato,
                        bloco.area.altura,
                        bloco.foi_editado(),
                    );
                    let area = Retangulo::new(
                        bloco.area.x + bloco.deslocamento.0,
                        bloco.area.y
                            + bloco.deslocamento.1
                            + deslocamento_em(&a, bloco.pagina, bloco.area.y),
                        bloco.area.largura,
                        altura_editor,
                    );
                    Foto::Bloco {
                        pos: posicao_editor(a.origem_pagina(bloco.pagina), (ox, oy), area, a.zoom),
                        texto: bloco.texto.clone(),
                        css: css_editor(
                            &bloco.formato,
                            a.zoom,
                            bloco
                                .fonte_original
                                .as_ref()
                                .and_then(|nome| a.fontes_tela.get(nome)),
                        ),
                        recuo_px: (bloco.formato.recuo_primeira_linha * a.zoom).round() as i32,
                        justificacao: match bloco.formato.alinhamento {
                            Alinhamento::Centro => gtk4::Justification::Center,
                            Alinhamento::Direita => gtk4::Justification::Right,
                            Alinhamento::Justificado => gtk4::Justification::Fill,
                            Alinhamento::Esquerda => gtk4::Justification::Left,
                        },
                        // Quebra igual ao reflow: limite de 98% da
                        // largura (+1px da borda de cada lado já
                        // está fora da área de texto do GTK).
                        margem_direita: (bloco.area.largura * 0.02 * a.zoom).ceil() as i32,
                        trechos: bloco.trechos.clone(),
                    }
                }
                None => Foto::Nenhum,
            },
            _ => Foto::Nenhum,
        }
    };
    match foto {
        Foto::Campo {
            pos,
            texto,
            css,
            alinhamento,
        } => {
            posicionar_na_camada(widgets, &widgets.entrada, pos);
            gtk4::prelude::EditableExt::set_alignment(&widgets.entrada, alinhamento);
            if widgets.entrada.text() != texto {
                widgets.sincronizando.set(true);
                widgets.entrada.set_text(&texto);
                widgets.sincronizando.set(false);
            }
            widgets.provedor_editor.load_from_data(&css);
            widgets.texto.set_visible(false);
            widgets.entrada.set_visible(true);
            widgets.entrada.queue_resize();
        }
        Foto::Bloco {
            pos,
            texto,
            css,
            margem_direita,
            recuo_px,
            justificacao,
            trechos,
        } => {
            posicionar_na_camada(widgets, &widgets.texto, pos);
            widgets.texto.set_right_margin(margem_direita);
            widgets.texto.set_indent(recuo_px);
            widgets.texto.set_justification(justificacao);
            let buffer = widgets.texto.buffer();
            let (inicio, fim) = buffer.bounds();
            if buffer.text(&inicio, &fim, false) != texto {
                widgets.sincronizando.set(true);
                buffer.set_text(&texto);
                widgets.sincronizando.set(false);
                aplicar_trechos_editor(&buffer, &trechos);
            }
            widgets.provedor_editor.load_from_data(&css);
            widgets.entrada.set_visible(false);
            widgets.texto.set_visible(true);
            widgets.texto.queue_resize();
        }
        Foto::Nenhum => {
            widgets.entrada.set_visible(false);
            widgets.texto.set_visible(false);
        }
    }
    mostrar_sugestao(app, widgets);
}

fn mostrar_sugestao(app: &Compartilhado, widgets: &Tela) {
    let foto = {
        let a = app.borrow();
        let mut foto = None;
        if let Selecao::Campo(i) = a.selecao {
            if let Some(campo) = a.estado.campos.get(i) {
                if campo.texto.is_empty() {
                    if let Some(valor) = a.config.sugestao(&campo.rotulo) {
                        let rotulo = preencher(a.textos().usar_valor, &[("valor", valor)]);
                        let area = campo
                            .area
                            .deslocado(0.0, deslocamento_em(&a, campo.pagina, campo.area.y));
                        let (ox, oy) = origem_visual(app, widgets);
                        let abaixo = Retangulo::new(
                            area.x,
                            area.baixo() + 4.0 / a.zoom,
                            (area.largura * a.zoom).max(120.0) / a.zoom,
                            32.0 / a.zoom,
                        );
                        foto = Some((
                            rotulo,
                            posicao_editor(a.origem_pagina(campo.pagina), (ox, oy), abaixo, a.zoom),
                        ));
                    }
                }
            }
        }
        foto
    };
    match foto {
        Some((rotulo, pos)) => {
            widgets.sugestao.set_label(&rotulo);
            posicionar_na_camada(widgets, &widgets.sugestao, pos);
            widgets.sugestao.set_visible(true);
            widgets.sugestao.queue_resize();
        }
        None => widgets.sugestao.set_visible(false),
    }
}

pub(super) fn focar_selecao(app: &Compartilhado, widgets: &Tela) {
    // Depois do clique/layout: focar na hora pode perder pro gesto
    // que ainda está terminando, e a digitação cai no vazio.
    let app = app.clone();
    let widgets = widgets.clone();
    gtk4::glib::idle_add_local_once(move || {
        // Solta o borrow antes de rolar/focar: set_value emite
        // value-changed na hora e o callback de rolagem precisa
        // do estado — segurar borrow aqui era o panic.
        let selecao = app.borrow().selecao;
        // Rola até o editor: Tab/zoom não podem deixar o foco
        // fora da vista.
        let editor = match selecao {
            Selecao::Campo(_) => Some(widgets.entrada.upcast_ref::<gtk4::Widget>()),
            Selecao::Bloco(_) => Some(widgets.texto.upcast_ref::<gtk4::Widget>()),
            _ => None,
        };
        if let Some(editor) = editor {
            if let Some((x, y)) = editor.translate_coordinates(&widgets.fixo, 0.0, 0.0) {
                let (largura, altura) = (editor.width() as f64, editor.height() as f64);
                for (ajuste, posicao, tamanho) in [
                    (widgets.rolagem.hadjustment(), x, largura),
                    (widgets.rolagem.vadjustment(), y, altura),
                ] {
                    let pagina = ajuste.page_size();
                    if posicao < ajuste.value() {
                        ajuste.set_value((posicao - 40.0).max(ajuste.lower()));
                    } else if posicao + tamanho > ajuste.value() + pagina {
                        ajuste.set_value(
                            (posicao + tamanho - pagina + 40.0).min(ajuste.upper() - pagina),
                        );
                    }
                }
            }
        }
        match selecao {
            Selecao::Campo(_) => {
                widgets.entrada.grab_focus();
                widgets.entrada.set_position(-1);
            }
            Selecao::Bloco(_) => {
                widgets.texto.grab_focus();
            }
            _ => {}
        }
    });
}

/// Menu simples dos recursos que o programa já tem, cada um
/// com nome (e atalho onde já existe). Nada de suíte.
fn modelo_menu(textos: &Textos) -> gtk4::gio::Menu {
    fn item(rotulo: &str, acao: &str, atalho: Option<&str>) -> gtk4::gio::MenuItem {
        let item = gtk4::gio::MenuItem::new(Some(rotulo), Some(acao));
        if let Some(atalho) = atalho {
            item.set_attribute_value("accel", Some(&atalho.to_variant()));
        }
        item
    }
    let menu = gtk4::gio::Menu::new();
    let arquivo = gtk4::gio::Menu::new();
    arquivo.append_item(&item(textos.abrir_pdf, "win.abrir", Some("<Control>o")));
    arquivo.append_item(&item(textos.salvar_copia, "win.salvar", Some("<Control>s")));
    arquivo.append_item(&item(textos.fechar_documento, "win.fechar", None));
    menu.append_section(None, &arquivo);
    let edicao = gtk4::gio::Menu::new();
    edicao.append_item(&item(
        textos.apagar_imagem,
        "win.apagar-imagem",
        Some("Delete"),
    ));
    menu.append_section(None, &edicao);
    let programa = gtk4::gio::Menu::new();
    programa.append_item(&item(textos.mostrar_lateral, "win.lateral", Some("F9")));
    programa.append_item(&item(textos.configuracoes, "win.configuracoes", None));
    programa.append_item(&item(textos.sobre, "win.sobre", None));
    menu.append_section(None, &programa);
    menu
}

/// Fecha o documento e volta pra tela vazia. Com edição não
/// salva, pergunta antes — nunca perde trabalho calado.
fn fechar_documento(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    if app.borrow().documento.is_none() {
        return;
    }
    if app.borrow().alterado {
        confirmar_fechamento(app, widgets);
        return;
    }
    limpar_documento(app, widgets);
}

pub(super) fn limpar_documento(app: &Compartilhado, widgets: &Tela) {
    {
        let mut a = app.borrow_mut();
        a.documento = None;
        a.caminho = None;
        a.estado = Estado::default();
        a.historico.limpar();
        a.pagina = 0;
        a.tamanhos.clear();
        a.tamanhos_originais.clear();
        a.limpar_fontes_tela();
        a.selecao = Selecao::Nenhuma;
        a.paginas_detectadas.clear();
        a.detectando.clear();
        a.imagens_originais.clear();
        a.cache.clear();
        a.cache_ordem.clear();
        a.superficies_imagem.clear();
        a.caminhos.clear();
        a.retrato_pendente = false;
        a.alterado = false;
        a.salvando = false;
        a.senha = None;
        a.cifrado = false;
    }
    let textos = app.borrow().textos();
    atualizar(app, widgets);
    status(widgets, textos.abra_pdf_comecar);
}

fn mostrar_sobre(app: &Compartilhado, widgets: &Tela) {
    let textos = app.borrow().textos();
    let sobre = libadwaita::AboutWindow::builder()
        .transient_for(&widgets.janela)
        .modal(true)
        .application_name("BigPDFEditor")
        .application_icon("br.bigpdfeditor.Editor")
        .version(env!("CARGO_PKG_VERSION"))
        .comments(textos.sobre_texto)
        .license_type(gtk4::License::Gpl20)
        .build();
    sobre.present();
}

pub(super) fn status(widgets: &Tela, mensagem: &str) {
    widgets.status.set_text(mensagem);
}

// ---------------------------------------------------------------------
// Abrir documento e detectar campos/blocos da página
// ---------------------------------------------------------------------

fn escolher_abrir(app: &Compartilhado, widgets: &Tela) {
    let textos = app.borrow().textos();
    let titulo = textos
        .abrir_pdf_dica
        .split(" (")
        .next()
        .unwrap_or("PDF")
        .trim()
        .to_string();
    let pasta = app
        .borrow()
        .caminho
        .as_ref()
        .and_then(|c| c.parent().map(|p| p.to_path_buf()));
    let app2 = app.clone();
    let widgets2 = widgets.clone();
    let app3 = app.clone();
    let widgets3 = widgets.clone();
    super::dialogos::abrir_arquivo(
        &widgets.janela,
        &titulo,
        textos.abrir,
        &[(textos.documentos_pdf, &["application/pdf"])],
        pasta.as_deref(),
        move |caminho| abrir_com_confirmacao(&app2, &widgets2, caminho),
        move |erro| {
            status(
                &widgets3,
                &preencher(
                    app3.borrow().textos().nao_consegui_abrir_pdf,
                    &[("mensagem", &erro)],
                ),
            )
        },
    );
}

pub(super) fn abrir_documento(app: &Compartilhado, widgets: &Tela, caminho: PathBuf) {
    abrir_documento_senha(app, widgets, caminho, None);
}

pub(super) fn abrir_documento_senha(
    app: &Compartilhado,
    widgets: &Tela,
    caminho: PathBuf,
    senha: Option<String>,
) {
    match poppler::Documento::abrir_com_senha(&caminho, senha.as_deref()) {
        Ok(documento) => {
            let paginas = documento.paginas;
            let (pode_modificar, pode_preencher) =
                (documento.pode_modificar, documento.pode_preencher);
            let tamanhos: Vec<(f64, f64)> =
                (0..paginas).map(|i| documento.tamanho_pagina(i)).collect();
            let mut a = app.borrow_mut();
            a.limpar_fontes_tela();
            a.tamanhos_originais = tamanhos.clone();
            a.tamanhos = tamanhos;
            a.documento = Some(documento);
            a.caminho = Some(caminho.clone());
            a.estado = Estado::default();
            a.historico.limpar();
            a.pagina = 0;
            a.selecao = Selecao::Nenhuma;
            a.paginas_detectadas.clear();
            a.detectando.clear();
            a.imagens_originais.clear();
            a.cache.clear();
            a.cache_ordem.clear();
            a.superficies_imagem.clear();
            a.retrato_pendente = false;
            a.alterado = false;
            a.salvando = false;
            // Senha fica só em memória (zerada ao trocar/fechar);
            // cifrado/caminhos a detecção confirma já já.
            a.senha = senha.map(SenhaGuardada::nova);
            a.cifrado = false;
            a.caminhos.clear();
            // Zoom que cabe na janela e rolagem no começo da folha.
            let (largura_pag, _) = a.tamanho_pagina();
            let largura_janela = widgets.janela.width().max(700) as f64;
            a.zoom = ((largura_janela - 80.0) / largura_pag).clamp(0.3, 1.0);
            drop(a);
            widgets.rolagem.hadjustment().set_value(0.0);
            widgets.rolagem.vadjustment().set_value(0.0);
            let detectando = detectar_pagina(app, Some(widgets), false);
            atualizar(app, widgets);
            pre_renderizar_vizinhas(app, widgets);
            let nome = caminho
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let textos = app.borrow().textos();
            let modelo = if detectando {
                textos.detectando_pagina
            } else if !pode_modificar && !pode_preencher {
                textos.pdf_sem_permissao
            } else {
                textos.pdf_aberto
            };
            status(
                widgets,
                &preencher(
                    modelo,
                    &[("nome", &nome), ("paginas", &paginas.to_string())],
                ),
            );
        }
        Err(erro) => {
            let protegido = {
                let e = erro.to_lowercase();
                e.contains("password") || e.contains("encrypted") || e.contains("senha")
            };
            if protegido && senha.is_none() {
                pedir_senha(app, widgets, caminho);
            } else if protegido {
                status(widgets, app.borrow().textos().senha_incorreta);
                pedir_senha(app, widgets, caminho);
            } else {
                status(
                    widgets,
                    &preencher(
                        app.borrow().textos().nao_consegui_abrir_pdf,
                        &[("mensagem", &erro)],
                    ),
                );
            }
        }
    }
}

/// Acima disto a detecção roda noutra thread: carregar a
/// estrutura de um PDF escaneado de 182 MB levava ~1 s com a
/// janela congelada; a página já aparece e os campos chegam.
const LIMITE_DETECCAO_SYNC: u64 = 16 * 1024 * 1024;

/// Detecta campos/caixinhas/blocos/imagens da página atual, uma
/// vez. Devolve `true` se foi pra outra thread (status de
/// "detectando" é de quem chamou). `forcar_sync` é pro salvar,
/// que precisa do estado completo antes de escrever a cópia.
pub(super) fn detectar_pagina(
    app: &Compartilhado,
    widgets: Option<&Tela>,
    forcar_sync: bool,
) -> bool {
    let pagina = app.borrow().pagina;
    detectar_pagina_em(app, widgets, pagina, forcar_sync)
}

pub(super) fn detectar_pagina_em(
    app: &Compartilhado,
    widgets: Option<&Tela>,
    pagina: usize,
    forcar_sync: bool,
) -> bool {
    let (
        pagina,
        origem,
        rotacao,
        tamanho_origem,
        linhas,
        largura,
        imagens_poppler,
        formato,
        caminho,
        senha,
    ) = {
        let mut a = app.borrow_mut();
        if a.documento.is_none() || a.paginas_detectadas.contains(&pagina) {
            return false;
        }
        if a.detectando.contains(&pagina) && !forcar_sync {
            return true;
        }
        // Página final -> original; em branco não detecta nada.
        let (origem, rotacao) = match a.estado.paginas.get(pagina) {
            Some(doc) => match doc.origem {
                Some(origem) => (origem, doc.rotacao),
                None => {
                    a.paginas_detectadas.insert(pagina);
                    return false;
                }
            },
            None => (pagina, 0),
        };
        let documento = a.documento.as_ref().unwrap();
        (
            pagina,
            origem,
            rotacao,
            documento.tamanho_pagina(origem),
            documento.linhas(origem),
            documento.tamanho_pagina(origem).0,
            documento.imagens(origem),
            a.config.formato_padrao,
            a.caminho.clone(),
            a.senha.as_ref().map(|s| s.copia()),
        )
    };
    let grande = caminho
        .as_ref()
        .and_then(|c| std::fs::metadata(c).ok())
        .map(|m| m.len() > LIMITE_DETECCAO_SYNC)
        .unwrap_or(false);
    if grande && !forcar_sync {
        if let (Some(caminho), Some(widgets)) = (caminho.clone(), widgets) {
            app.borrow_mut().detectando.insert(pagina);
            let (envia, recebe) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut senha = senha;
                let senha_texto = senha
                    .as_ref()
                    .and_then(|b| std::str::from_utf8(b).ok().map(|s| s.to_string()));
                let mut blocos = deteccao::blocos(origem, &linhas);
                let mut detectados = deteccao_pdf::detectar_completo(
                    &caminho,
                    senha_texto.as_deref(),
                    origem,
                    &linhas,
                    largura,
                    formato,
                    &mut blocos,
                );
                transformar_deteccao(
                    &mut detectados,
                    &mut blocos,
                    pagina,
                    rotacao,
                    tamanho_origem,
                );
                if let Some(bytes) = &mut senha {
                    for byte in bytes.iter_mut() {
                        *byte = 0;
                    }
                }
                let _ = envia.send((caminho, detectados, blocos));
            });
            let app = app.clone();
            let widgets = widgets.clone();
            gtk4::glib::timeout_add_local(
                std::time::Duration::from_millis(60),
                move || match recebe.try_recv() {
                    Ok((caminho, detectados, blocos)) => {
                        let atual = {
                            let mut a = app.borrow_mut();
                            a.detectando.remove(&pagina);
                            if a.caminho.as_ref() == Some(&caminho) {
                                let imagens_poppler: Vec<Retangulo> = imagens_poppler
                                    .iter()
                                    .map(|area| {
                                        girar_retangulo(
                                            *area,
                                            tamanho_origem.0,
                                            tamanho_origem.1,
                                            rotacao,
                                        )
                                    })
                                    .collect();
                                aplicar_deteccao(
                                    &mut a,
                                    pagina,
                                    detectados,
                                    blocos,
                                    &imagens_poppler,
                                );
                                a.pagina == pagina
                            } else {
                                false
                            }
                        };
                        atualizar(&app, &widgets);
                        if atual {
                            status(&widgets, "");
                        }
                        gtk4::glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => gtk4::glib::ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        app.borrow_mut().detectando.remove(&pagina);
                        gtk4::glib::ControlFlow::Break
                    }
                },
            );
            return true;
        }
    }
    // Caminho síncrono (arquivo comum, ou salvar exigindo).
    let mut senha = senha;
    let senha_texto = senha
        .as_ref()
        .and_then(|b| std::str::from_utf8(b).ok().map(|s| s.to_string()));
    let (detectados, blocos) = match &caminho {
        Some(caminho) => {
            let mut blocos = deteccao::blocos(origem, &linhas);
            let mut detectados = deteccao_pdf::detectar_completo(
                caminho,
                senha_texto.as_deref(),
                origem,
                &linhas,
                largura,
                formato,
                &mut blocos,
            );
            transformar_deteccao(
                &mut detectados,
                &mut blocos,
                pagina,
                rotacao,
                tamanho_origem,
            );
            (detectados, blocos)
        }
        None => {
            let (campos, caixinhas) =
                deteccao::campos_e_caixinhas(origem, &linhas, largura, formato);
            (
                deteccao_pdf::Detectados {
                    campos,
                    caixinhas,
                    imagens: Vec::new(),
                    caminhos: Vec::new(),
                    cifrado: false,
                },
                deteccao::blocos(origem, &linhas),
            )
        }
    };
    let (mut detectados, mut blocos) = (detectados, blocos);
    if caminho.is_none() {
        transformar_deteccao(
            &mut detectados,
            &mut blocos,
            pagina,
            rotacao,
            tamanho_origem,
        );
    }
    if let Some(bytes) = &mut senha {
        for byte in bytes.iter_mut() {
            *byte = 0;
        }
    }
    let mut a = app.borrow_mut();
    a.detectando.remove(&pagina);
    let imagens_poppler: Vec<Retangulo> = imagens_poppler
        .iter()
        .map(|area| girar_retangulo(*area, tamanho_origem.0, tamanho_origem.1, rotacao))
        .collect();
    aplicar_deteccao(&mut a, pagina, detectados, blocos, &imagens_poppler);
    false
}

/// Detecção roda na orientação original; itens entram na
/// página final, girados junto com ela.
fn transformar_deteccao(
    detectados: &mut deteccao_pdf::Detectados,
    blocos: &mut [Bloco],
    pagina_final: usize,
    rotacao: i64,
    tamanho_origem: (f64, f64),
) {
    let girar =
        |area: Retangulo| girar_retangulo(area, tamanho_origem.0, tamanho_origem.1, rotacao);
    for campo in &mut detectados.campos {
        campo.pagina = pagina_final;
        campo.area = girar(campo.area);
    }
    for caixinha in &mut detectados.caixinhas {
        caixinha.pagina = pagina_final;
        caixinha.area = girar(caixinha.area);
    }
    for imagem in &mut detectados.imagens {
        imagem.pagina = pagina_final;
        imagem.area = girar(imagem.area);
    }
    for caminho in &mut detectados.caminhos {
        caminho.pagina = pagina_final;
        caminho.area = girar(caminho.area);
        for faixa in &mut caminho.faixas {
            *faixa = girar(*faixa);
        }
    }
    for bloco in blocos.iter_mut() {
        bloco.pagina = pagina_final;
        bloco.area = girar(bloco.area);
    }
}

/// Aplica o resultado da detecção sem duplicar o que o usuário
/// já criou enquanto ela rodava noutra thread.
fn aplicar_deteccao(
    a: &mut App,
    pagina: usize,
    detectados: deteccao_pdf::Detectados,
    blocos: Vec<Bloco>,
    imagens_poppler: &[Retangulo],
) {
    if a.paginas_detectadas.contains(&pagina) {
        return;
    }
    a.cifrado = detectados.cifrado;
    if !a.caminhos.iter().any(|c| c.pagina == pagina) {
        a.caminhos.extend(detectados.caminhos);
    }
    for campo in detectados.campos {
        let sobrepoe = a.estado.campos.iter().any(|existente| {
            existente.pagina == pagina
                && existente.area.sobreposicao(&campo.area)
                    > 0.5 * existente.area.area().min(campo.area.area())
        });
        if !sobrepoe {
            a.estado.campos.push(campo);
        }
    }
    for caixinha in detectados.caixinhas {
        let centro = (
            caixinha.area.x + caixinha.area.largura / 2.0,
            caixinha.area.y + caixinha.area.altura / 2.0,
        );
        let existe = a.estado.caixinhas.iter().any(|existente| {
            existente.pagina == pagina
                && centro.0 >= existente.area.x
                && centro.0 <= existente.area.direita()
                && centro.1 >= existente.area.y
                && centro.1 <= existente.area.baixo()
        });
        if !existe {
            a.estado.caixinhas.push(caixinha);
        }
    }
    for bloco in blocos {
        let existe = a.estado.blocos.iter().any(|existente| {
            existente.pagina == pagina
                && existente.texto_original == bloco.texto_original
                && existente.area.sobreposicao(&bloco.area)
                    > 0.5 * existente.area.area().min(bloco.area.area())
        });
        if !existe {
            a.estado.blocos.push(bloco);
        }
    }
    if detectados.imagens.is_empty() {
        // Reserva: imagem que o fluxo não expõe (inline, por exemplo).
        for area in imagens_poppler {
            a.imagens_originais.push(ImagemOriginal {
                pagina,
                area: *area,
                recurso: String::new(),
                ocorrencia: usize::MAX,
            });
        }
    } else {
        for imagem in detectados.imagens {
            let existe = a.imagens_originais.iter().any(|existente| {
                existente.pagina == pagina && existente.ocorrencia == imagem.ocorrencia
            });
            if !existe {
                a.imagens_originais.push(imagem);
            }
        }
    }
    a.paginas_detectadas.insert(pagina);
}

/// Pré-renderiza páginas vizinhas em outra thread (cache quente).
fn pre_renderizar_vizinhas(app: &Compartilhado, widgets: &Tela) {
    if !app.borrow().estado.paginas.is_empty() {
        // Ordem final difere da original: cache é por índice
        // final e só a visível renderiza (arquivo grande leve).
        return;
    }
    let (caminho, pagina, zoom, total, senha) = {
        let a = app.borrow();
        match (&a.caminho, &a.documento) {
            (Some(c), Some(d)) => (
                c.clone(),
                a.pagina,
                a.zoom,
                d.paginas,
                a.senha.as_ref().map(|s| s.copia()),
            ),
            _ => return,
        }
    };
    let vizinhas: Vec<usize> = [pagina.wrapping_sub(1), pagina + 1]
        .into_iter()
        .filter(|&p| p < total)
        .filter(|&p| !app.borrow().cache.contains_key(&(p, (zoom * 100.0) as i32)))
        .collect();
    if vizinhas.is_empty() {
        return;
    }
    let caminho_carimbo = caminho.clone();
    let (envia, recebe) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut senha = senha;
        let senha_texto = senha
            .as_ref()
            .and_then(|bytes| std::str::from_utf8(bytes).ok().map(|s| s.to_string()));
        if let Ok(documento) = poppler::Documento::abrir_com_senha(&caminho, senha_texto.as_deref())
        {
            for p in vizinhas {
                if let Some(superficie) = renderizar_pagina(&documento, p, zoom) {
                    // Superfície Cairo é segura pra transferir entre threads
                    // quando ninguém mais a usa (documentação do Cairo).
                    struct Enviavel(cairo::ImageSurface);
                    unsafe impl Send for Enviavel {}
                    let _ = envia.send((p, Enviavel(superficie)));
                }
            }
        }
        if let Some(bytes) = &mut senha {
            for byte in bytes.iter_mut() {
                *byte = 0;
            }
        }
    });
    let app = app.clone();
    let widgets = widgets.clone();
    gtk4::glib::timeout_add_local(std::time::Duration::from_millis(60), move || {
        let mut continuar = true;
        loop {
            match recebe.try_recv() {
                Ok((p, superficie)) => {
                    let mut a = app.borrow_mut();
                    // Só entra se ainda é o mesmo documento; a chave
                    // usa o zoom da renderização, não o atual.
                    if a.caminho.as_ref() == Some(&caminho_carimbo) {
                        guardar_cache(&mut a, p, zoom, superficie.0);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    continuar = false;
                    break;
                }
            }
        }
        if continuar {
            gtk4::glib::ControlFlow::Continue
        } else {
            widgets.area.queue_draw();
            gtk4::glib::ControlFlow::Break
        }
    });
}
// ---------------------------------------------------------------------
// Barra de formatação
// ---------------------------------------------------------------------

fn aplicar_barra(app: &Compartilhado, widgets: &Tela, acao: AcaoBarra) {
    // Ações nomeadas do painel lateral, cada uma no seu tipo de
    // seleção — sem misturar preencher com editar texto.
    match acao {
        AcaoBarra::InserirImagem | AcaoBarra::SubstituirImagem => {
            return escolher_imagem(app, widgets)
        }
        AcaoBarra::ApagarImagem => return apagar_imagem(app, widgets),
        AcaoBarra::GirarImagem(graus) => return girar_imagem(app, widgets, graus),
        AcaoBarra::AlinharFolha(tipo) => return alinhar_na_folha(app, widgets, tipo),
        AcaoBarra::MargemCm(qual, cm) => {
            return super::acoes::margem_layout(app, widgets, qual, cm)
        }
        AcaoBarra::TamanhoImagemCm(largura, cm) => {
            return tamanho_imagem_cm(app, widgets, largura, cm)
        }
        AcaoBarra::AjusteImagem(tipo, valor) => {
            return super::acoes::ajustar_imagem(app, widgets, tipo, valor)
        }
        AcaoBarra::PretoBranco(ligado) => {
            return super::acoes::preto_branco_imagem(app, widgets, ligado)
        }
        AcaoBarra::VoltarOriginal => return super::acoes::voltar_original_imagem(app, widgets),
        AcaoBarra::CortarImagem => return super::acoes::iniciar_corte(app, widgets),
        AcaoBarra::ConfirmarCorte => return super::acoes::confirmar_corte(app, widgets),
        AcaoBarra::CancelarCorte => return super::acoes::cancelar_corte(app, widgets),
        AcaoBarra::PosicaoImagemCm(x, cm) => {
            return super::acoes::posicao_imagem_cm(app, widgets, x, cm)
        }
        AcaoBarra::ManterProporcao(manter) => {
            app.borrow_mut().manter_proporcao = manter;
            return;
        }
        AcaoBarra::GirarPagina => return girar_pagina(app, widgets),
        AcaoBarra::ApagarPagina => return apagar_pagina(app, widgets),
        AcaoBarra::InserirPaginaBranco => return inserir_pagina_branco(app, widgets),
        AcaoBarra::DadoGuardado | AcaoBarra::DadoNomeado(_) | AcaoBarra::LimparCampo => {
            flush_editor(app, widgets);
            let mut a = app.borrow_mut();
            if !a.pode_preencher() {
                status(widgets, a.textos().pdf_nao_permite_alteracao);
                return;
            }
            if let Selecao::Campo(i) = a.selecao {
                let valor =
                    match acao {
                        AcaoBarra::LimparCampo => Some(String::new()),
                        AcaoBarra::DadoNomeado(indice) => {
                            let valor = match indice {
                                0 => &a.config.nome,
                                1 => &a.config.endereco,
                                2 => &a.config.telefone,
                                _ => &a.config.cidade,
                            };
                            (!valor.trim().is_empty()).then(|| valor.clone())
                        }
                        _ => a.estado.campos.get(i).and_then(|campo| {
                            a.config.sugestao(&campo.rotulo).map(|v| v.to_string())
                        }),
                    };
                if let Some(valor) = valor {
                    if a.estado.campos.get(i).map(|c| &c.texto) != Some(&valor) {
                        a.registrar();
                        a.estado.campos[i].texto = valor;
                        a.retrato_pendente = false;
                    }
                }
            }
            drop(a);
            atualizar(app, widgets);
            focar_selecao(app, widgets);
            return;
        }
        _ => {}
    }
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    if !matches!(a.selecao, Selecao::Campo(_) | Selecao::Bloco(_)) {
        drop(a);
        atualizar(app, widgets);
        return;
    }
    // Permissão por ação: campo exige preencher, parágrafo exige modificar.
    let permitido = match a.selecao {
        Selecao::Campo(_) => a.pode_preencher(),
        Selecao::Bloco(_) => a.pode_modificar(),
        _ => false,
    };
    if !permitido {
        status(widgets, a.textos().pdf_nao_permite_alteracao);
        return;
    }
    a.registrar();
    let aplicar = |formato: &mut Formatacao| match acao {
        AcaoBarra::Fonte(familia) => formato.familia = familia,
        AcaoBarra::Tamanho(delta) => formato.tamanho = (formato.tamanho + delta).clamp(6.0, 72.0),
        AcaoBarra::Cor(cor) => formato.cor = cor,
        AcaoBarra::Negrito => formato.negrito = !formato.negrito,
        AcaoBarra::Italico => formato.italico = !formato.italico,
        AcaoBarra::Sublinhado => formato.sublinhado = !formato.sublinhado,
        AcaoBarra::Alinhamento(alinhamento) => formato.alinhamento = alinhamento,
        AcaoBarra::Espacamento(valor) => formato.espacamento_linhas = valor,
        AcaoBarra::RecuoPrimeiraLinha(ligado) => {
            formato.recuo_primeira_linha = if ligado { RECUO_PT } else { 0.0 }
        }
        _ => {}
    };
    match acao {
        AcaoBarra::AplicarEmTodos => {
            if let Selecao::Campo(i) = a.selecao {
                if let Some(formato) = a.estado.campos.get(i).map(|c| c.formato) {
                    for campo in a.estado.campos.iter_mut() {
                        campo.formato = formato;
                    }
                    a.config.formato_padrao = formato;
                    let _ = a.config.salvar();
                }
            }
        }
        _ => match a.selecao {
            Selecao::Campo(i) => {
                if let Some(campo) = a.estado.campos.get_mut(i) {
                    aplicar(&mut campo.formato);
                }
            }
            Selecao::Bloco(i) => {
                if let Some(bloco) = a.estado.blocos.get_mut(i) {
                    aplicar(&mut bloco.formato);
                }
            }
            _ => {}
        },
    }
    drop(a);
    atualizar(app, widgets);
}

#[cfg(test)]
mod testes_zoom {
    use super::{alocacao_editor, posicao_editor, rolagem_ancorada};
    use bigpdfeditor::modelo::Retangulo;

    #[test]
    fn editor_fora_da_tela_sem_tamanho_negativo() {
        // Rolando com editor aberto, y fica muito negativo
        // (editor acima da tela): posição pode, tamanho nunca.
        // Era o GtkEntry com tamanho mínimo -1090 no log real.
        let (x, y, largura, altura) = alocacao_editor(120.0, -1090.0, 300.0, 22.0);
        assert_eq!((x, y), (120, -1090));
        assert_eq!((largura, altura), (300, 22));
        // Conta degenerada também não gera tamanho negativo.
        let (_, _, largura, altura) = alocacao_editor(0.0, 0.0, -5.0, 0.0);
        assert!(largura >= 1 && altura >= 1);
    }

    #[test]
    fn editor_abranga_o_paragrafo_inteiro() {
        // Parágrafo de 370x45pt em zoom 1: a caixa do editor é
        // a do bloco inteiro, nunca a de uma letra.
        let area = Retangulo::new(56.0, 445.0, 370.0, 45.0);
        let (_, _, largura, altura) = posicao_editor((24.0, 24.0), (223.0, 0.0), area, 1.0);
        assert_eq!((largura, altura), (370, 45));
        // Zoom 2 dobra a caixa junto com a folha.
        let (_, _, largura, altura) = posicao_editor((24.0, 24.0), (100.0, 0.0), area, 2.0);
        assert_eq!((largura, altura), (740, 90));
        // Campo curto legítimo continua curto: sem largura
        // mínima arbitrária deformando data/caixinha.
        let curto = Retangulo::new(56.0, 100.0, 80.0, 18.0);
        let (_, _, largura, _) = posicao_editor((24.0, 24.0), (0.0, 0.0), curto, 1.0);
        assert_eq!(largura, 80);
    }

    #[test]
    fn editor_grudado_ao_rolar() {
        // Rolar muda só a origem visual: editor e texto descem
        // o mesmo tanto, sem deslocamento relativo.
        let area = Retangulo::new(56.0, 445.0, 370.0, 45.0);
        let antes = posicao_editor((24.0, 24.0), (223.0, 0.0), area, 1.0);
        let rolou = posicao_editor((24.0, 24.0), (223.0, -213.0), area, 1.0);
        assert_eq!(antes.0, rolou.0);
        assert_eq!(antes.1 - rolou.1, 213);
        assert_eq!((antes.2, antes.3), (rolou.2, rolou.3));
        // Parcialmente fora da tela: posição negativa de
        // verdade (corta na borda), tamanho intacto — não pula
        // pra dentro nem encolhe.
        let fora = posicao_editor((24.0, 24.0), (223.0, -500.0), area, 1.0);
        assert!(fora.1 < 0);
        assert_eq!((fora.2, fora.3), (370, 45));
    }

    #[test]
    fn ponto_sob_cursor_fica_sob_cursor() {
        // Cursor em 400, ponto 200pt, zoom 1 -> 2, sem centro:
        // rolagem nova põe o ponto de volta em 400.
        let rolagem = rolagem_ancorada(400.0, 200.0, 2.0, 0.0);
        let visual = super::MARGEM_FOLHA + 200.0 * 2.0 - rolagem;
        assert!((visual - 400.0).abs() < 0.001);
        // Com folha centrada (centro 100), idem.
        let rolagem = rolagem_ancorada(400.0, 200.0, 2.0, 100.0);
        let visual = 100.0 + super::MARGEM_FOLHA + 200.0 * 2.0 - rolagem;
        assert!((visual - 400.0).abs() < 0.001);
    }
}
