//! Janela principal: folha em duas mesas (Preencher só
//! acerta campo/caixinha; Editar só bloco, imagem do
//! documento e forma; imagem colocada mexe nas duas) e painel
//! lateral de edição ao lado da folha.
//!
//! Desempenho: só a página atual é desenhada; páginas renderizadas
//! ficam num cache com limite; vizinhas são pré-renderizadas em
//! outra thread; digitar redesenha só a folha (debounce no Editar);
//! widgets são reutilizados, nunca recriados por clique.

use super::acoes::{
    ajustar_forma, alinhar_na_folha, apagar_forma, apagar_imagem, apagar_pagina, duplicar_pagina,
    escolher_imagem, girar_imagem, girar_pagina, inserir_pagina_branco, tamanho_imagem_cm,
};
use super::barra::{AcaoBarra, Barra, RECUO_PT};
use super::{icones, motor};
use bigpdfeditor::config::Config;
use bigpdfeditor::deteccao_pdf;
use bigpdfeditor::historico::Historico;
use bigpdfeditor::idioma::{Idioma, Textos};
use bigpdfeditor::modelo::*;
use gtk4::cairo;
use gtk4::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;

mod camada_exata;
pub(super) use camada_exata::CamadaExataLayout;
mod construcao;
pub(crate) use construcao::*;
mod ligacoes;
pub(super) use ligacoes::*;
mod lateral_rolagem;
pub(super) use lateral_rolagem::*;
mod atualizacao;
pub(super) use atualizacao::*;
mod editores;
pub(super) use editores::*;
mod menu_principal;
pub(super) use menu_principal::{ligar_setas_menu, montar_menus};
mod documento;
pub(super) use documento::*;
mod menu_clique;
pub(super) use menu_clique::*;

pub(super) const MARGEM_FOLHA: f64 = 24.0;
/// Faixa reservada pra barra de rolagem vertical, à direita da
/// folha desenhada.
const LARGURA_BARRA_ROLAGEM: i32 = 16;
/// Respiro entre folhas na rolagem contínua.
pub(super) const RESPIRO_FOLHA: f64 = 24.0;
pub(super) const LIMITE_CACHE_BYTES: usize = 192 * 1024 * 1024;
/// Teto das prévias de imagem colocada (superfícies em
/// resolução de tela): sem teto, documento com muita imagem
/// grande em zoom alto segurava tudo na memória.
pub(super) const LIMITE_SUPERFICIES_IMAGEM_BYTES: usize = 128 * 1024 * 1024;

/// Duas mesas separadas (decisão de produto, 2026-12-25,
/// revertendo a mesa única): Preencher só acerta campo e
/// caixinha; Editar só acerta bloco homogêneo, imagem do
/// documento e forma. Imagem colocada (assinatura/inserida)
/// mexe nas duas, porque assinatura é do preencher e
/// imagem inserida é do editar. Nada mistura clique.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mesa {
    Preencher,
    Editar,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Selecao {
    Nenhuma,
    Campo(usize),
    Caixinha(usize),
    Bloco(usize),
    Imagem(usize),
    ImagemOriginal(usize), // índice em imagens_originais
    Forma(usize),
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

/// Corte armado: imagem dona do corte + retângulo atual.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Corte {
    pub(super) imagem: usize,
    pub(super) area: Retangulo,
}

fn mesma_rajada_digitacao(
    anterior: Option<(Selecao, std::time::Instant)>,
    alvo: Selecao,
    agora: std::time::Instant,
) -> bool {
    anterior.is_some_and(|(ultimo_alvo, instante)| {
        ultimo_alvo == alvo
            && agora
                .checked_duration_since(instante)
                .is_some_and(|intervalo| intervalo < std::time::Duration::from_millis(700))
    })
}

pub(super) struct App {
    pub(super) config: Config,
    pub(super) idioma: Idioma,
    pub(super) estado: Estado,
    pub(super) historico: Historico,
    pub(super) documento: Option<motor::Documento>,
    pub(super) caminho: Option<PathBuf>,
    pub(super) pagina: usize,
    /// Tamanho (pt) de cada página, pra rolagem contínua:
    /// alturas certas desde a abertura, sem pulo de barra.
    pub(super) tamanhos: Vec<(f64, f64)>,
    /// Tamanhos na ordem original (antes de girar/apagar/inserir).
    pub(super) tamanhos_originais: Vec<(f64, f64)>,
    /// Fonte de tela resolvida por nome original (cache do documento).
    pub(super) fontes_tela: HashMap<String, bigpdfeditor::fonte_tela::FonteTela>,
    /// Arquivos temporários de fonte embutida registrados no
    /// fontconfig. Vivem até o processo fechar: o Pango guarda
    /// a família apontando pro arquivo, e apagar no meio (trocar
    /// de documento) fazia o próximo registro disparar
    /// `failed to create cairo scaled font ... file not found`
    /// e a letra cair na fonte feia (log registrado, Poemas).
    pub(super) fontes_temp: Vec<PathBuf>,
    /// Fonte embutida já registrada, pelo hash dos bytes:
    /// (família como o Pango a conhece, negrito da face,
    /// itálico da face). Mesmo conteúdo não reescreve nem
    /// registra de novo — arquivo registrado nunca muda.
    pub(super) fontes_registradas: HashMap<u64, (String, bool, bool)>,
    pub(super) manter_proporcao: bool,
    /// Modo recortar imagem: qual imagem e a área do corte
    /// em pontos da página. O índice viaja junto: trocar a
    /// seleção no meio não pode jogar o corte noutra imagem.
    pub(super) cortando: Option<Corte>,
    /// Inserir caixa de texto armado: cursor de texto na
    /// folha, próximo clique cria a caixa onde clicou.
    /// Esc cancela; não nasce no centro.
    pub(super) inserindo_caixa_texto: bool,
    /// Inserir forma armado: cursor de mira na folha,
    /// próximo clique coloca a forma onde clicou.
    /// Esc cancela; não nasce no centro.
    pub(super) inserindo_forma: Option<TipoForma>,
    /// Guia de encaixe ao arrastar: (página, x, y) em pt.
    pub(super) guia: Option<(usize, Option<f64>, Option<f64>)>,
    /// Demarcação só no hover: (tipo, índice) sob o mouse.
    /// 0 campo, 1 caixinha, 2 parágrafo.
    pub(super) hover: Option<(u8, usize)>,
    /// Linhas de margem na folha (só no grupo Layout).
    pub(super) mostrar_margens: bool,
    /// Linha de margem sob o mouse: 0 cima, 1 baixo, 2 esquerda,
    /// 3 direita (nome + medida acompanhando).
    pub(super) margem_hover: Option<u8>,
    /// Seleção por retângulo arrastado no branco da folha.
    pub(super) selecao_area: Option<SelecaoArea>,
    /// Espaço segurado: arrastar rola a folha (pan).
    pub(super) espaco: bool,
    pub(super) zoom: f64,
    /// Ctrl+roda em andamento: desenho usa a superfície do
    /// zoom anterior escalada (prévia) e o render exato só
    /// entra quando a roda para — sem pisca-pisca.
    pub(super) zoom_previa: bool,
    /// Escala do dispositivo (Wayland 125%/200%): a folha
    /// renderiza nessa resolução e o editor já é nítido —
    /// sem isso a página borrava ampliada e parecia de outro
    /// tamanho que o texto editando.
    pub(super) escala_tela: f64,
    pub(super) selecao: Selecao,
    pub(super) mesa: Mesa,
    /// Bloco em edição de texto (2 cliques). 1 clique só
    /// seleciona pra mover/esticar, sem abrir o editor.
    pub(super) editando_bloco: bool,
    /// (bloco, delta, altura) ao começar a editar: apagar a
    /// última letra apaga a quebra de linha e o vizinho subia
    /// por trás do editor. Congela até fechar; crescer ainda
    /// empurra ao vivo.
    pub(super) edicao_congelada: Option<(usize, f64, f64)>,
    /// Aviso de sobreposição no rodapé está ativo (bloco
    /// selecionado cresceu, empurrão recusado e ficou sobre
    /// o vizinho): some quando encolhe, desfaz ou troca de
    /// bloco. Sobreposição silenciosa não pode.
    pub(super) aviso_sobreposicao: bool,
    /// Campo em digitação (2 cliques ou Tab). 1 clique só
    /// seleciona pra mover. Caixinha marca em 1 clique.
    pub(super) editando_campo: bool,
    pub(super) paginas_detectadas: HashSet<usize>,
    /// Páginas com detecção em andamento noutra thread (arquivo grande).
    pub(super) detectando: HashSet<usize>,
    pub(super) imagens_originais: Vec<ImagemOriginal>,
    pub(super) cache: HashMap<(usize, i32), cairo::ImageSurface>,
    pub(super) cache_ordem: VecDeque<(usize, i32)>,
    /// Prévia de imagem em resolução de tela: (superfície, alvo
    /// em px pra que ela foi gerada). Zoom além do alvo refaz.
    pub(super) superficies_imagem: HashMap<usize, (cairo::ImageSurface, u32)>,
    /// Ordem de entrada das prévias, pra despejar a mais antiga
    /// quando passa do teto de bytes.
    pub(super) superficies_imagem_ordem: VecDeque<usize>,
    pub(super) retrato_pendente: bool,
    /// Última alteração digitada, para agrupar apenas uma rajada no histórico.
    ultima_digitacao: Option<(Selecao, std::time::Instant)>,
    pub(super) arrasto: Option<Arrasto>,
    /// Mudou desde abrir/salvar: fechar ou abrir outro avisa antes.
    pub(super) alterado: bool,
    /// A tela difere do arquivo original no disco: salvar
    /// cópia zera `alterado`, mas o original continua velho —
    /// só abertura e salvar-no-original desligam isto.
    pub(super) original_desatualizado: bool,
    /// Impressão do original na abertura (dev/ino/tamanho/
    /// mtime): salvar no original recusa se mudou por fora.
    pub(super) impressao_original: Option<bigpdfeditor::salvamento::ImpressaoArquivo>,
    pub(super) salvando: bool,
    /// Senha do documento cifrado, só em memória (zerável).
    pub(super) senha: Option<SenhaGuardada>,
    /// Documento atual é cifrado (detecção confirmou).
    pub(super) cifrado: bool,
    /// Desenho vetorial original das páginas detectadas (prévia).
    pub(super) caminhos: Vec<deteccao_pdf::CaminhoOriginal>,
}

/// Itens dentro do retângulo de seleção (uma página).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SelecaoArea {
    pub(super) pagina: usize,
    pub(super) retangulo: Retangulo,
    pub(super) blocos: Vec<usize>,
    pub(super) campos: Vec<usize>,
    pub(super) imagens: Vec<usize>,
    pub(super) originais: Vec<usize>,
    /// Formas inseridas e linhas do documento pegas pelo
    /// retângulo (linha só vira elemento assim, não no clique).
    pub(super) formas: Vec<usize>,
    pub(super) caixinhas: Vec<usize>,
}
impl SelecaoArea {
    pub(super) fn vazia(&self) -> bool {
        self.blocos.is_empty()
            && self.campos.is_empty()
            && self.imagens.is_empty()
            && self.originais.is_empty()
            && self.formas.is_empty()
            && self.caixinhas.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum TipoArrasto {
    Imagem,
    Bloco(usize),
    Campo(usize),
    Forma(usize),
    /// Arrastar a folha pra rolar (pan).
    Folha,
    /// Arrastar linha de margem: 0 cima, 1 baixo, 2 esquerda,
    /// 3 direita.
    Margem(u8),
    /// Desenhando retângulo de seleção no branco.
    SelecaoArea,
    /// Arrastando o retângulo de seleção (move os itens).
    MoverSelecao,
    /// Arrastando dentro da edição: seleciona texto no
    /// editor aberto (mover bloco/campo só fora da edição).
    SelecionarEditor,
}

pub(super) struct Arrasto {
    pub(super) tipo: TipoArrasto,
    pub(super) area_inicial: Retangulo,
    pub(super) redimensionando: bool,
    /// Alça pega: direção (x, y) em -1/0/1 (canto ou lateral).
    pub(super) alca: (i8, i8),
    pub(super) mexeu: bool,
    pub(super) pagina_inicial: usize,
    /// Deslocamento inicial do bloco/campo arrastado.
    pub(super) desloc_inicial: (f64, f64),
    /// Rolagem inicial (pan): ajustes horizontal/vertical.
    pub(super) rolagem_inicial: (f64, f64),
    /// Onde o arrasto começou, em coordenadas da área.
    pub(super) inicio: (f64, f64),
    /// Último deslocamento do gesto (px), pra rolagem na borda.
    pub(super) ultimo: (f64, f64),
    /// Quanto a rolagem automática já andou neste arrasto (px):
    /// o item continua grudado no cursor enquanto a folha rola.
    pub(super) extra_rolagem: (f64, f64),
    /// Posições iniciais ao mover seleção: (tipo, índice, x, y)
    /// tipo 0 bloco (desloc), 1 campo (desloc), 2 imagem (área).
    pub(super) mover_inicial: Vec<(u8, usize, f64, f64)>,
}

/// Menu só abre no clique, hambúrguer e clássica (decisão
/// de produto); hover só dentro do menu aberto — item abre
/// submenu e, na clássica, vizinho troca com menu aberto.
/// `subs` guarda os submenus abertos pra fechar os vizinhos
/// ao trocar.
pub(super) struct MenuHover {
    pub(super) subs: RefCell<Vec<gtk4::Popover>>,
    /// Popovers da barra clássica (botão comum, sem setinha
    /// de MenuButton): guardados pra trocar/fechar.
    pub(super) classicos: RefCell<Vec<gtk4::Popover>>,
}

/// (lateral oculta, esquerda, tema, barra clássica,
/// habilitação de cada ação do menu).
pub(super) type AssinaturaMenu = (bool, bool, u8, bool, Vec<bool>);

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
    /// Título do documento na barra de título (separada das
    /// ferramentas, que moram na linha de baixo).
    pub(super) titulo: libadwaita::WindowTitle,
    pub(super) ferramentas: gtk4::Box,
    pub(super) abrir: gtk4::Button,
    pub(super) salvar: gtk4::Button,
    pub(super) anterior: gtk4::Button,
    pub(super) proxima: gtk4::Button,
    pub(super) zoom_menos: gtk4::Button,
    /// Percentual entre as lupas: dropdown de zooms, o
    /// texto é sempre o zoom atual de verdade.
    pub(super) rotulo_zoom: gtk4::MenuButton,
    pub(super) zoom_mais: gtk4::Button,
    pub(super) menu: gtk4::MenuButton,
    /// Barra de menu clássica (alternativa ao botão menu).
    pub(super) barra_classica: gtk4::Box,
    pub(super) acao_salvar: gtk4::gio::SimpleAction,
    pub(super) acao_fechar: gtk4::gio::SimpleAction,
    /// Ações do menu agrupado, pra habilitar pelo contexto.
    pub(super) acoes_menu: RefCell<Vec<(String, gtk4::gio::SimpleAction)>>,
    /// Assinatura do menu em uso (lateral oculta, esquerda,
    /// tema, barra clássica, habilitação de cada ação):
    /// só remonta quando muda, sem derrubar o foco.
    pub(super) menu_estado: RefCell<Option<AssinaturaMenu>>,
    pub(super) menu_hover: MenuHover,
    pub(super) botao_lateral: gtk4::ToggleButton,
    /// Camada absoluta sobre a folha (editores, barra flutuante
    /// e sugestão): posição em coordenadas do documento, sem o
    /// Overlay encolher o editor pro tamanho natural nem
    /// prender a posição dentro da tela ao rolar.
    pub(super) camada: gtk4::Box,
    /// Layout da camada: aloca a caixa exata reconhecida
    /// (GtkFixed alocava o natural e a borda crescia).
    pub(super) camada_layout: CamadaExataLayout,
    pub(super) rotulo_data: gtk4::Label,
    pub(super) rotulo_assinatura: gtk4::Label,
    pub(super) mesa_preencher: gtk4::ToggleButton,
    pub(super) mesa_editar: gtk4::ToggleButton,
    pub(super) botao_data: gtk4::Button,
    pub(super) botao_assinatura: gtk4::Button,
    pub(super) vazio: libadwaita::StatusPage,
    pub(super) botao_vazio: gtk4::Button,
    /// Verdadeiro enquanto a tela sincroniza o editor com o estado:
    /// o sinal `changed` disparado pelo set_text não é digitação.
    pub(super) sincronizando: Cell<bool>,
    /// Bloco dono do texto que está no buffer do editor:
    /// buffer do bloco em edição nunca é resetado pela
    /// sincronização (reset jogava cursor e seleção pro
    /// fim ao apagar letra no meio do parágrafo).
    pub(super) buffer_bloco: Cell<Option<usize>>,
    /// Marcas nas quebras duras de exibição dentro do
    /// buffer: andam com a digitação e dizem exatamente
    /// quais \n voltam a espaço no modelo — Enter digitado
    /// não tem marca e fica Enter.
    pub(super) buffer_quebras: RefCell<Vec<gtk4::TextMark>>,
    /// Verdadeiro quando já há um acompanhar_rolagem reagendado
    /// no idle (callback reentrante não empilha reagendamentos).
    pub(super) rolagem_agendada: Cell<bool>,
    /// Ele arrastou a divisória nesta abertura da lateral:
    /// largura da sessão manda (pode passar de 280) até a
    /// lateral fechar/reabrir. Sem arrasto, abertura fica
    /// sempre entre 260 e 280px.
    pub(super) painel_arrastado: Cell<bool>,
    /// Timer da rolagem automática ao arrastar perto da borda.
    pub(super) timer_borda: std::cell::RefCell<Option<gtk4::glib::SourceId>>,
}

pub(super) type Compartilhado = Rc<RefCell<App>>;
pub(super) type Tela = Rc<Widgets>;
type AcaoJanela = fn(&Compartilhado, &Tela);

impl App {
    /// Estado inicial limpo: construção da janela e testes
    /// nascem do mesmo lugar.
    pub(super) fn novo(config: Config, idioma: Idioma) -> Self {
        Self {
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
            aviso_sobreposicao: false,
            editando_campo: false,
            paginas_detectadas: HashSet::new(),
            detectando: HashSet::new(),
            imagens_originais: Vec::new(),
            cache: HashMap::new(),
            cache_ordem: VecDeque::new(),
            superficies_imagem: HashMap::new(),
            superficies_imagem_ordem: VecDeque::new(),
            retrato_pendente: false,
            ultima_digitacao: None,
            arrasto: None,
            alterado: false,
            original_desatualizado: false,
            impressao_original: None,
            salvando: false,
            senha: None,
            cifrado: false,
            caminhos: Vec::new(),
        }
    }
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
        self.original_desatualizado = true;
    }
    pub(super) fn retrato_publico(&mut self) {
        self.retrato();
    }
    /// Abre um passo de histórico ao trocar de alvo ou retomar a digitação.
    fn retrato_digitacao(&mut self) {
        let agora = std::time::Instant::now();
        let mesma_rajada = mesma_rajada_digitacao(self.ultima_digitacao, self.selecao, agora);
        if !mesma_rajada {
            self.retrato_pendente = false;
        }
        self.retrato();
        self.ultima_digitacao = Some((self.selecao, agora));
    }
    fn retrato(&mut self) {
        if !self.retrato_pendente {
            self.historico.registrar(&self.estado);
            self.retrato_pendente = true;
        }
        self.alterado = true;
        self.original_desatualizado = true;
    }
    /// Reset único da interação (seleção, área, corte,
    /// inserção armada, edição aberta, arrasto, hover):
    /// fechar/abrir documento e ação estrutural passam por
    /// aqui, pra modo armado de um documento não vazar
    /// pro próximo nem sobreviver a página mexida.
    pub(super) fn limpar_interacao(&mut self) {
        self.ultima_digitacao = None;
        self.retrato_pendente = false;
        self.selecao = Selecao::Nenhuma;
        self.selecao_area = None;
        self.cortando = None;
        self.inserindo_caixa_texto = false;
        self.inserindo_forma = None;
        self.editando_bloco = false;
        self.editando_campo = false;
        self.edicao_congelada = None;
        self.aviso_sobreposicao = false;
        self.hover = None;
        self.guia = None;
        self.margem_hover = None;
        self.arrasto = None;
        self.espaco = false;
    }
    /// Seleção única nova manda: a seleção de área velha
    /// morre junto (senão Delete/Ctrl+C agiam nela, não no
    /// item clicado) e flag de edição do alvo anterior não
    /// fica pendurada. Quem entra digitando liga a flag
    /// depois de chamar isto.
    pub(super) fn selecionar_unico(&mut self, selecao: Selecao) {
        self.selecao_area = None;
        self.selecao = selecao;
        self.editando_bloco = false;
        self.editando_campo = false;
    }
    /// Flag de edição sem o alvo dela é lixo: bloqueava
    /// Delete/Ctrl+C/V/Z como se estivesse digitando.
    pub(super) fn normalizar_edicao(&mut self) {
        if !matches!(self.selecao, Selecao::Bloco(_)) {
            self.editando_bloco = false;
        }
        if !matches!(self.selecao, Selecao::Campo(_)) {
            self.editando_campo = false;
        }
    }
    /// Área do corte só vale pra imagem dona dele.
    pub(super) fn area_corte(&self, imagem: usize) -> Option<Retangulo> {
        self.cortando
            .filter(|corte| corte.imagem == imagem)
            .map(|corte| corte.area)
    }
    pub(super) fn textos(&self) -> &'static Textos {
        self.idioma.textos()
    }
    fn formato_selecionado(&self) -> Option<Formatacao> {
        match self.selecao {
            Selecao::Campo(i) => self.estado.campos.get(i).map(|c| c.formato.clone()),
            Selecao::Bloco(i) => self.estado.blocos.get(i).map(|b| b.formato.clone()),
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
    /// Limpa só a resolução por documento. Os arquivos
    /// registrados ficam: família de subset sem tabela de
    /// nomes é o nome do arquivo, e layout/CSS antigo ainda
    /// aponta pra ela — apagar aqui era o warning
    /// `file not found` do Pango ao registrar a próxima.
    pub(super) fn limpar_fontes_tela(&mut self) {
        self.fontes_tela.clear();
    }
    /// Fecha o processo: aí sim apaga os temporários.
    pub(super) fn apagar_fontes_temp(&mut self) {
        for caminho in self.fontes_temp.drain(..) {
            let _ = std::fs::remove_file(caminho);
        }
        self.fontes_registradas.clear();
    }
}

// ---------------------------------------------------------------------
// Barra de formatação
// ---------------------------------------------------------------------

/// Caixa do texto: a conta mora no modelo
/// (`transformar_caixa_texto`), a mesma que detecta a
/// opção atual pro painel vir selecionado.
fn transformar_caixa(texto: &str, tipo: u8) -> String {
    bigpdfeditor::modelo::transformar_caixa_texto(texto, tipo)
}

/// Troca a caixa do bloco/campo selecionado — ou só do
/// trecho selecionado dentro dele, quando há seleção no
/// editor. Desfazer volta; vizinho e quebra não se mexem
/// além do reflow normal do próprio bloco.
fn aplicar_caixa(app: &Compartilhado, widgets: &Tela, tipo: u8) {
    // Seleção do editor antes do flush, que a perderia.
    // Offsets em caracteres; quebra de exibição troca 1:1
    // com o espaço do modelo, então o trecho casa.
    let trecho_bloco = widgets
        .texto
        .buffer()
        .selection_bounds()
        .map(|(de, ate)| (de.offset() as usize, ate.offset() as usize));
    let trecho_campo = widgets.entrada.selection_bounds();
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    let permitido = match a.selecao {
        Selecao::Campo(_) => a.pode_preencher(),
        Selecao::Bloco(_) => a.pode_modificar(),
        _ => false,
    };
    if !permitido {
        if matches!(a.selecao, Selecao::Campo(_) | Selecao::Bloco(_)) {
            status(widgets, a.textos().pdf_nao_permite_alteracao);
        }
        return;
    }
    let aplicar_trecho = |texto: &str, trecho: Option<(usize, usize)>| -> String {
        match trecho {
            Some((de, ate)) if de < ate => {
                let chars: Vec<char> = texto.chars().collect();
                let de = de.min(chars.len());
                let ate = ate.min(chars.len());
                if de >= ate {
                    return transformar_caixa(texto, tipo);
                }
                let antes: String = chars[..de].iter().collect();
                let meio: String = chars[de..ate].iter().collect();
                let depois: String = chars[ate..].iter().collect();
                format!("{antes}{}{depois}", transformar_caixa(&meio, tipo))
            }
            _ => transformar_caixa(texto, tipo),
        }
    };
    let mudou = match a.selecao {
        Selecao::Bloco(i) => a
            .estado
            .blocos
            .get(i)
            .map(|b| aplicar_trecho(&b.texto, trecho_bloco) != b.texto)
            .unwrap_or(false),
        Selecao::Campo(i) => a
            .estado
            .campos
            .get(i)
            .map(|c| {
                aplicar_trecho(
                    &c.texto,
                    trecho_campo.map(|(de, ate)| (de as usize, ate as usize)),
                ) != c.texto
            })
            .unwrap_or(false),
        _ => false,
    };
    if mudou {
        a.registrar();
        match a.selecao {
            Selecao::Bloco(i) => {
                if let Some(bloco) = a.estado.blocos.get_mut(i) {
                    bloco.texto = aplicar_trecho(&bloco.texto.clone(), trecho_bloco);
                }
            }
            Selecao::Campo(i) => {
                if let Some(campo) = a.estado.campos.get_mut(i) {
                    campo.texto = aplicar_trecho(
                        &campo.texto.clone(),
                        trecho_campo.map(|(de, ate)| (de as usize, ate as usize)),
                    );
                }
            }
            _ => {}
        }
        a.retrato_pendente = false;
    }
    drop(a);
    atualizar(app, widgets);
    focar_selecao(app, widgets);
}

fn aplicar_barra(app: &Compartilhado, widgets: &Tela, acao: AcaoBarra) {
    // Ações nomeadas do painel lateral, cada uma no seu tipo de
    // seleção — sem misturar preencher com editar texto.
    match acao {
        AcaoBarra::SubstituirImagem => {
            return escolher_imagem(app, widgets);
        }
        AcaoBarra::ApagarImagem => return apagar_imagem(app, widgets),
        AcaoBarra::GirarImagem(graus) => return girar_imagem(app, widgets, graus),
        AcaoBarra::AlinharFolha(tipo) => return alinhar_na_folha(app, widgets, tipo),
        AcaoBarra::MargemCm(qual, cm) => {
            return super::acoes::margem_layout(app, widgets, qual, cm);
        }
        AcaoBarra::TamanhoImagemCm(largura, cm) => {
            return tamanho_imagem_cm(app, widgets, largura, cm);
        }
        AcaoBarra::AjusteImagem(tipo, valor) => {
            return super::acoes::ajustar_imagem(app, widgets, tipo, valor);
        }
        AcaoBarra::PretoBranco(ligado) => {
            return super::acoes::preto_branco_imagem(app, widgets, ligado);
        }
        AcaoBarra::VoltarOriginal => return super::acoes::voltar_original_imagem(app, widgets),
        AcaoBarra::CortarImagem => return super::acoes::iniciar_corte(app, widgets),
        AcaoBarra::ConfirmarCorte => return super::acoes::confirmar_corte(app, widgets),
        AcaoBarra::CancelarCorte => return super::acoes::cancelar_corte(app, widgets),
        AcaoBarra::PosicaoImagemCm(x, cm) => {
            return super::acoes::posicao_imagem_cm(app, widgets, x, cm);
        }
        AcaoBarra::ManterProporcao(manter) => {
            app.borrow_mut().manter_proporcao = manter;
            return;
        }
        AcaoBarra::GirarPagina => return girar_pagina(app, widgets),
        AcaoBarra::ApagarPagina => return apagar_pagina(app, widgets),
        AcaoBarra::InserirPaginaBranco => return inserir_pagina_branco(app, widgets),
        AcaoBarra::DuplicarPagina => return duplicar_pagina(app, widgets),
        AcaoBarra::ApagarForma => return apagar_forma(app, widgets),
        AcaoBarra::ApagarCampo => return super::acoes::apagar_campo(app, widgets),
        AcaoBarra::AlternarCaixinha => {
            // Mesmo gesto do clique na caixinha: marca o X
            // (ou tira o número), com o padrão aprendido.
            let mut a = app.borrow_mut();
            if !a.pode_preencher() {
                status(widgets, a.textos().pdf_nao_permite_alteracao);
                return;
            }
            if let Selecao::Caixinha(i) = a.selecao
                && a.estado.caixinhas.get(i).is_some()
            {
                a.registrar();
                if a.estado.caixinhas[i].texto.is_empty() {
                    a.estado.caixinhas[i].marcada = !a.estado.caixinhas[i].marcada;
                } else {
                    a.estado.caixinhas[i].texto.clear();
                    a.estado.caixinhas[i].marcada = false;
                }
                if a.estado.caixinhas[i].marcada && a.estado.caixinhas[i].largura_vao > 0.0 {
                    let mut padroes = bigpdfeditor::memoria_padroes::MemoriaPadroes::carregar();
                    padroes.registrar(bigpdfeditor::memoria_padroes::Padrao::CaixinhaApertada);
                }
            }
            drop(a);
            return atualizar(app, widgets);
        }
        AcaoBarra::ApagarBloco => return super::acoes::apagar_bloco(app, widgets),
        AcaoBarra::Caixa(tipo) => return aplicar_caixa(app, widgets, tipo),
        AcaoBarra::PreenchimentoForma(cor) => {
            return ajustar_forma(app, widgets, move |f| f.preenchimento = cor);
        }
        AcaoBarra::EspessuraForma(valor) => {
            return ajustar_forma(app, widgets, move |f| f.espessura = valor.clamp(0.5, 12.0));
        }
        AcaoBarra::Cor(cor) if matches!(app.borrow().selecao, Selecao::Forma(_)) => {
            return ajustar_forma(app, widgets, move |f| f.cor_borda = cor);
        }
        AcaoBarra::AbaMudou => return atualizar(app, widgets),
        AcaoBarra::CopiarSelecao => return copiar_selecao(app, widgets),
        AcaoBarra::ApagarSelecao => return apagar_selecao(app, widgets),
        AcaoBarra::LimparSelecao => {
            app.borrow_mut().selecao_area = None;
            return atualizar(app, widgets);
        }
        AcaoBarra::DadoGuardado | AcaoBarra::DadoNomeado(_) | AcaoBarra::ExcluirPreenchimento => {
            flush_editor(app, widgets);
            let mut a = app.borrow_mut();
            if !a.pode_preencher() {
                status(widgets, a.textos().pdf_nao_permite_alteracao);
                return;
            }
            // Caixinha: excluir preenchimento desmarca o X,
            // mantendo caixinha e rótulo no lugar.
            if matches!(acao, AcaoBarra::ExcluirPreenchimento)
                && let Selecao::Caixinha(i) = a.selecao
            {
                if a.estado
                    .caixinhas
                    .get(i)
                    .map(|c| c.marcada || !c.texto.is_empty())
                    .unwrap_or(false)
                {
                    a.registrar();
                    a.estado.caixinhas[i].marcada = false;
                    a.estado.caixinhas[i].texto.clear();
                    a.retrato_pendente = false;
                }
                drop(a);
                atualizar(app, widgets);
                return;
            }
            if let Selecao::Campo(i) = a.selecao {
                let valor =
                    match acao {
                        AcaoBarra::ExcluirPreenchimento => Some(String::new()),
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
                    // Excluir preenchimento apaga só o valor e
                    // devolve o campo à linha: texto arrastado
                    // pra longe/outra página não deixa campo
                    // vazio fantasma deslocado. Formato (cor/
                    // fonte escolhidas) fica.
                    let excluir =
                        valor.is_empty() && matches!(acao, AcaoBarra::ExcluirPreenchimento);
                    let mudou = a.estado.campos.get(i).map(|c| {
                        c.texto != valor
                            || (excluir
                                && (c.deslocamento != (0.0, 0.0) || c.pagina != c.pagina_original))
                    }) == Some(true);
                    if mudou {
                        a.registrar();
                        let campo = &mut a.estado.campos[i];
                        campo.texto = valor;
                        if excluir {
                            campo.deslocamento = (0.0, 0.0);
                            campo.pagina = campo.pagina_original;
                        }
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
    // Sem mudança de verdade, sem passo fantasma no
    // desfazer nem ponto de alterado.
    let formato_antes = a.formato_selecionado();
    let aplicar = |formato: &mut Formatacao| match &acao {
        AcaoBarra::Fonte(familia, nome) => {
            formato.familia = *familia;
            formato.nome_fonte = nome.clone();
        }
        AcaoBarra::Tamanho(delta) => formato.tamanho = (formato.tamanho + *delta).clamp(6.0, 72.0),
        AcaoBarra::Cor(cor) => formato.cor = *cor,
        AcaoBarra::Negrito => formato.negrito = !formato.negrito,
        AcaoBarra::Italico => formato.italico = !formato.italico,
        AcaoBarra::Sublinhado => formato.sublinhado = !formato.sublinhado,
        AcaoBarra::Alinhamento(alinhamento) => formato.alinhamento = *alinhamento,
        AcaoBarra::Espacamento(valor) => formato.espacamento_linhas = *valor,
        AcaoBarra::RecuoPrimeiraLinha(ligado) => {
            formato.recuo_primeira_linha = if *ligado { RECUO_PT } else { 0.0 }
        }
        _ => {}
    };
    match acao {
        AcaoBarra::AplicarEmTodos => {
            if let Selecao::Campo(i) = a.selecao
                && let Some(formato) = a.estado.campos.get(i).map(|c| c.formato.clone())
            {
                // Sem campo mudando, sem passo fantasma no
                // desfazer nem ponto de alterado; o padrão
                // guardado ainda atualiza (configuração).
                let muda = a.estado.campos.iter().any(|c| c.formato != formato);
                if muda {
                    a.registrar();
                }
                // Formato escolhido exato em todos, tamanho
                // inclusive: nada de teto automático resetando
                // o que ele acabou de ajustar.
                a.estado.aplicar_formato_em_todos_campos(&formato);
                // Só cor/estilo viram padrão; fonte e tamanho
                // são sempre do PDF, não se guardam.
                a.config.formato_padrao.cor = formato.cor;
                a.config.formato_padrao.negrito = formato.negrito;
                a.config.formato_padrao.italico = formato.italico;
                a.config.formato_padrao.sublinhado = formato.sublinhado;
                a.config.formato_padrao.alinhamento = formato.alinhamento;
                let _ = a.config.salvar();
            }
        }
        _ => {
            let mut novo = formato_antes.clone().unwrap_or_default();
            aplicar(&mut novo);
            if Some(&novo) != formato_antes.as_ref() {
                a.registrar();
                match a.selecao {
                    Selecao::Campo(i) => {
                        if let Some(campo) = a.estado.campos.get_mut(i) {
                            campo.formato = novo;
                        }
                    }
                    Selecao::Bloco(i) => {
                        if let Some(bloco) = a.estado.blocos.get_mut(i) {
                            bloco.formato = novo;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    drop(a);
    atualizar(app, widgets);
}

#[cfg(test)]
mod testes_interacao {
    use super::*;

    #[test]
    fn caixa_do_texto_quatro_opcoes() {
        assert_eq!(transformar_caixa("São José", 0), "SÃO JOSÉ");
        assert_eq!(transformar_caixa("SÃO JOSÉ", 1), "são josé");
        assert_eq!(
            transformar_caixa("o rio subiu. a fé move.", 2),
            "O rio subiu. A fé move."
        );
        assert_eq!(
            transformar_caixa("nossa senhora aparecida", 3),
            "Nossa Senhora Aparecida"
        );
    }

    fn app_sujo() -> App {
        let mut a = App::novo(Config::default(), Idioma::PtBr);
        a.selecao = Selecao::Imagem(2);
        a.selecao_area = Some(SelecaoArea {
            pagina: 0,
            retangulo: Retangulo::new(0.0, 0.0, 10.0, 10.0),
            blocos: vec![0],
            campos: Vec::new(),
            imagens: Vec::new(),
            originais: Vec::new(),
            formas: Vec::new(),
            caixinhas: Vec::new(),
        });
        a.cortando = Some(Corte {
            imagem: 2,
            area: Retangulo::new(1.0, 1.0, 5.0, 5.0),
        });
        a.inserindo_caixa_texto = true;
        a.editando_bloco = true;
        a.editando_campo = true;
        a
    }

    #[test]
    fn selecao_unica_mata_area_velha_e_flags_orfas() {
        let mut a = app_sujo();
        a.selecionar_unico(Selecao::Campo(0));
        assert!(a.selecao_area.is_none());
        assert!(!a.editando_bloco && !a.editando_campo);
        assert_eq!(a.selecao, Selecao::Campo(0));
    }

    #[test]
    fn limpar_interacao_nao_deixa_modo_armado() {
        let mut a = app_sujo();
        a.limpar_interacao();
        assert_eq!(a.selecao, Selecao::Nenhuma);
        assert!(a.selecao_area.is_none());
        assert!(a.cortando.is_none());
        assert!(!a.inserindo_caixa_texto);
        assert!(a.inserindo_forma.is_none());
        assert!(!a.editando_bloco && !a.editando_campo);
    }

    #[test]
    fn corte_so_vale_pra_imagem_dona() {
        let a = app_sujo();
        assert_eq!(a.area_corte(2), Some(Retangulo::new(1.0, 1.0, 5.0, 5.0)));
        assert_eq!(a.area_corte(0), None);
    }

    #[test]
    fn flag_de_edicao_sem_alvo_limpa() {
        let mut a = app_sujo();
        a.selecao = Selecao::Imagem(1);
        a.normalizar_edicao();
        assert!(!a.editando_bloco && !a.editando_campo);
        a.selecao = Selecao::Bloco(0);
        a.editando_bloco = true;
        a.normalizar_edicao();
        assert!(a.editando_bloco);
    }
}

#[cfg(test)]
mod testes_bico {
    use gtk4::prelude::*;

    #[test]
    fn menu_abre_com_bico_triangular() {
        // Sem display (CI seca) não há GTK: pula sem falhar.
        if gtk4::init().is_err() {
            return;
        }
        // Popover próprio com o bico ligado.
        let popover = gtk4::Popover::new();
        super::super::icones::com_bico(&popover);
        assert!(popover.has_arrow());
        // DropDown do GTK nasce sem bico no popover interno;
        // o ajudante liga igual aos menus próprios.
        let dropdown = gtk4::DropDown::from_strings(&["a", "b"]);
        super::super::icones::com_bico_dropdown(&dropdown);
        let mut filho = dropdown.first_child();
        let mut achou = false;
        while let Some(widget) = filho {
            if let Ok(pop) = widget.clone().downcast::<gtk4::Popover>() {
                achou = true;
                assert!(pop.has_arrow());
            }
            filho = widget.next_sibling();
        }
        assert!(achou, "DropDown sem popover interno");
    }
}

#[cfg(test)]
mod testes_zoom;

#[cfg(test)]
mod testes_rajada {
    use super::{Selecao, mesma_rajada_digitacao};
    use std::time::{Duration, Instant};

    #[test]
    fn pausa_e_troca_de_alvo_separam_passos() {
        let inicio = Instant::now();
        let anterior = Some((Selecao::Bloco(1), inicio));
        assert!(mesma_rajada_digitacao(
            anterior,
            Selecao::Bloco(1),
            inicio + Duration::from_millis(699)
        ));
        assert!(!mesma_rajada_digitacao(
            anterior,
            Selecao::Bloco(1),
            inicio + Duration::from_millis(700)
        ));
        assert!(!mesma_rajada_digitacao(anterior, Selecao::Campo(1), inicio));
        assert!(!mesma_rajada_digitacao(None, Selecao::Bloco(1), inicio));
    }
}
