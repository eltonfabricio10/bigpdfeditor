//! Painel lateral de edição: fixo ao lado da folha, criado uma
//! vez e reutilizado. Mostra só o que serve pro que está
//! selecionado — preencher e editar texto não se misturam.
//! Todo número/controle tem nome: lupa é só zoom (barra de
//! cima); aqui tamanho de fonte é "Tamanho" com −/+.

use super::icones;
use bigpdfeditor::modelo::{Alinhamento, Cor, Familia, Retangulo};
use gtk4::prelude::*;

mod construcao;
mod mostrar;

#[derive(Clone, Debug)]
pub enum AcaoBarra {
    /// Família genérica + nome da fonte do sistema escolhida
    /// (`None` = voltar pra detectada/genérica).
    Fonte(Familia, Option<String>),
    Tamanho(f64),
    Cor(Cor),
    Negrito,
    Italico,
    Sublinhado,
    /// Caixa do texto: 0 maiúsculas, 1 minúsculas,
    /// 2 primeira letra maiúscula, 3 título.
    Caixa(u8),
    Alinhamento(Alinhamento),
    AplicarEmTodos,
    DadoGuardado,
    /// Dado guardado nomeado: 0 nome, 1 endereço, 2 telefone, 3 cidade.
    DadoNomeado(usize),
    ExcluirPreenchimento,
    /// Marcar a caixinha selecionada (vazia).
    AlternarCaixinha,
    ApagarCampo,
    ApagarBloco,
    Espacamento(f64),
    RecuoPrimeiraLinha(bool),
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
    DuplicarPagina,
    PreenchimentoForma(Option<Cor>),
    EspessuraForma(f64),
    ApagarForma,
    /// Aba de grupo trocou: folha pode precisar mostrar/esconder
    /// as linhas de margem (grupo Layout).
    AbaMudou,
    CopiarSelecao,
    ApagarSelecao,
    LimparSelecao,
}

/// O que está selecionado: decide a seção do painel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ContextoPainel {
    Campo,
    Caixinha,
    Paragrafo,
    Imagem,
    Forma,
    Nada,
    /// Mesa Preencher sem seleção: dados guardados, sem
    /// controles de documento/inserir da mesa Editar.
    Preencher,
}

/// Ajustes da imagem selecionada pro painel.
pub type AjustesImagem = (
    f64,
    f64,
    f64,
    bool,
    f64,
    f64,
    f64,
    f64,
    f64,
    u32,
    u32,
    i64,
    bool,
);

/// Dados extras pro painel além da formatação.
#[derive(Default)]
pub struct PainelExtras {
    /// (índice, rótulo, valor) dos dados guardados preenchidos.
    pub dados: Vec<(usize, String, String)>,
    pub campo_tem_texto: bool,
    pub eh_campo: bool,
    /// Caixinha selecionada ainda sem marca nem número.
    pub caixinha_vazia: bool,
    /// Bloco selecionado é caixa inserida (rótulo do apagar).
    pub bloco_inserido: bool,
    /// Imagem selecionada é do documento (original ou
    /// substituta): substituir/apagar pede modificar.
    pub imagem_do_documento: bool,
    pub imagem_area: Option<Retangulo>,
    /// Área do corte em andamento (novas dimensões ao vivo
    /// na aba Recortar); `None` fora do modo corte.
    pub corte_area: Option<Retangulo>,
    /// (brilho, contraste, saturação, preto/branco,
    /// transparência, sombra, px largura, px altura, rotação,
    /// cortando)
    pub imagem_ajustes: Option<AjustesImagem>,
    pub fonte_original: Option<String>,
    pub fonte_familia: Option<Familia>,
    /// Margens do layout (pt): cima, baixo, esquerda, direita.
    pub margens: (f64, f64, f64, f64),
    pub selecao_area: bool,
    /// Copiar/apagar da seleção de área acesos de verdade
    /// (mesma decisão pura do menu de clique direito).
    pub selecao_copiar: bool,
    pub selecao_apagar: bool,
    /// (espessura, preenchimento) da forma selecionada.
    pub forma: Option<(f64, Option<Cor>)>,
    /// Permissão do PDF: a lateral apaga (desabilita) o que
    /// ele não deixa fazer, igual ao menu — nada aceso
    /// fingindo que funciona.
    pub pode_modificar: bool,
    pub pode_preencher: bool,
    /// Caixa atual do bloco/trecho selecionado (0 AA,
    /// 1 aa, 2 frase, 3 título), pra opção vir
    /// selecionada no painel; `None` = mista sem padrão,
    /// nenhuma acende.
    pub caixa_atual: Option<u8>,
}

/// Fontes reais do sistema: (nome, monoespaçada).
pub type FontesSistema = std::rc::Rc<Vec<(String, bool)>>;

pub struct Barra {
    pub caixa: gtk4::Box,
    titulo: gtk4::Label,
    faixa_abas: gtk4::Box,
    area_aba: gtk4::Box,
    cabecalhos: Vec<gtk4::Button>,
    aba_atual: std::cell::Cell<usize>,
    grupo_fonte: gtk4::Box,
    grupo_cor: gtk4::Box,
    grupo_dados: gtk4::Box,
    grupo_paragrafo: gtk4::Box,
    grupo_geometria: gtk4::Box,
    grupo_cor_imagem: gtk4::Box,
    grupo_efeitos: gtk4::Box,
    grupo_propriedades: gtk4::Box,
    grupo_corte: gtk4::Box,
    grupo_pagina: gtk4::Box,
    grupo_layout: gtk4::Box,
    grupo_posicao: gtk4::Box,
    grupo_forma: gtk4::Box,
    conteudos_aba: Vec<gtk4::Box>,
    contexto_atual: std::cell::Cell<Option<ContextoPainel>>,
    abas_lembradas: std::cell::Cell<[usize; 7]>,
    rotulo_alinhar_folha: gtk4::Label,
    botoes_alinhar: Vec<gtk4::Button>,
    rotulo_layout: gtk4::Label,
    rotulos_margens: Vec<gtk4::Label>,
    margens_cm: Vec<gtk4::SpinButton>,
    fonte: gtk4::DropDown,
    rotulo_fonte: gtk4::Label,
    rotulo_fonte_original: gtk4::Label,
    fonte_detectada: std::cell::RefCell<Option<String>>,
    familia_detectada: std::cell::Cell<Familia>,
    /// Fontes reais do sistema (nome, monoespaçada), lidas uma
    /// vez só via Pango/fontconfig — sem banco de fontes no
    /// app e sem travar a lateral a cada clique.
    fontes_sistema: std::cell::RefCell<Option<FontesSistema>>,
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
    botoes_caixa: [gtk4::ToggleButton; 4],
    alinhamentos: [gtk4::ToggleButton; 4],
    aplicar_todos: gtk4::Button,
    botao_dado: gtk4::Button,
    rotulo_dados: gtk4::Label,
    botoes_dados: Vec<gtk4::Button>,
    botao_excluir_preenchimento: gtk4::Button,
    botao_marcar_caixinha: gtk4::Button,
    botao_apagar_campo: gtk4::Button,
    botao_apagar_bloco: gtk4::Button,
    rotulo_espacamento: gtk4::Label,
    espacamento: gtk4::DropDown,
    recuo: gtk4::CheckButton,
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
    dimensoes_corte: gtk4::Label,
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
    botao_duplicar_pagina: gtk4::Button,
    botoes_selecao: Vec<gtk4::Button>,
    rotulo_preenchimento: gtk4::Label,
    preenchimento_ligado: gtk4::CheckButton,
    cor_preenchimento: gtk4::ColorDialogButton,
    rotulo_espessura: gtk4::Label,
    espessura_forma: gtk4::SpinButton,
    botao_apagar_forma: gtk4::Button,
    atualizando: std::cell::Cell<bool>,
}

fn botao_alternar(icone: &str, dica: &str) -> gtk4::ToggleButton {
    let botao = gtk4::ToggleButton::new();
    botao.set_child(Some(&icones::imagem(icone, 16)));
    botao.set_tooltip_text(Some(dica));
    botao.update_property(&[gtk4::accessible::Property::Label(dica)]);
    botao
}

/// Botão de caixa do texto: rótulo curto (AA/aa/Aa) no
/// botão, nome inteiro na dica e no acessível.
fn botao_caixa(rotulo: &str, dica: &str) -> gtk4::ToggleButton {
    let botao = gtk4::ToggleButton::with_label(rotulo);
    botao.set_tooltip_text(Some(dica));
    botao.update_property(&[gtk4::accessible::Property::Label(dica)]);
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
    // Largura uniforme do cartão: botões de ação todos com a
    // mesma largura (a do cartão), ícone+texto à esquerda —
    // largura natural variando por rótulo ficava desalinhado.
    botao.add_css_class("botao-acao");
    botao.set_halign(gtk4::Align::Fill);
    botao.set_hexpand(true);
    botao
}

fn rotulo_botao(botao: &gtk4::Button, rotulo: &str) {
    if let Some(caixa) = botao.child().and_downcast::<gtk4::Box>()
        && let Some(texto) = caixa.last_child().and_downcast::<gtk4::Label>()
    {
        texto.set_text(rotulo);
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
