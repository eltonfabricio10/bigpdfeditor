//! Hover de intenção e abrir/fechar dos menus
//! (hambúrguer, barra clássica e submenus).

use super::super::Tela;
use gtk4::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

// Menu de verdade (decisão de produto): hambúrguer e barra
// clássica só abrem no clique; com um menu aberto, passar
// o mouse pro vizinho troca; fecha no segundo clique, no
// Esc ou clicando fora. Hover sozinho não abre nem fecha
// nada — abrir/fechar no hover fazia o menu sumir e o
// Sobre abrir sozinho na mão dele. Submenu dentro do menu
// aberto abre no hover do item, como sempre.

/// Respiro de intenção do hover (decisão de produto: estava
/// instantâneo demais): submenu só abre e vizinho da
/// clássica só troca depois de ~300 ms parado no item.
/// Varredura rápida por cima não pisca nada; sair do item
/// ou entrar em outro cancela o que estava agendado.
/// Clique continua imediato e cancela o pendente.
const HOVER_INTENCAO_MS: u64 = 300;

thread_local! {
    static HOVER_PENDENTE: Cell<Option<gtk4::glib::SourceId>> = const { Cell::new(None) };
    /// Quando o último popover de menu abriu e quando o
    /// ponteiro se mexeu pela última vez num item de menu:
    /// separa o `enter` sintético (popover nascendo embaixo
    /// do ponteiro parado) da entrada de verdade (ponteiro
    /// atravessando pro vizinho).
    static ULTIMO_POPUP: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    static ULTIMO_MOVIMENTO: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
}

/// Popover de menu vai abrir: marca o instante pra o
/// `enter` sintético do item que nascer embaixo do
/// ponteiro parado não agendar abertura sozinha.
pub(super) fn registrar_popup_menu() {
    ULTIMO_POPUP.with(|c| c.set(Some(std::time::Instant::now())));
}

/// Entrada de verdade no item (ponteiro atravessou), e não
/// o item nascendo embaixo do ponteiro parado: sintético
/// chega colado na abertura do popover, sem movimento
/// nenhum depois dela. Atravessar pro vizinho com um
/// submenu aberto não gera `motion` no botão vizinho — o
/// popover aberto segura o ponteiro (grab) e só o `enter`
/// chega, com o botão acendendo — então quem agenda a
/// troca é o `enter`, com essa guarda.
fn entrada_real() -> bool {
    let popup = ULTIMO_POPUP.with(|c| c.get());
    match popup {
        None => true,
        Some(quando) => {
            quando.elapsed() >= std::time::Duration::from_millis(70)
                || ULTIMO_MOVIMENTO
                    .with(|c| c.get())
                    .is_some_and(|movimento| movimento > quando)
        }
    }
}

/// Caixa de itens do popover, se for a nossa.
fn caixa_itens(popover: &gtk4::Popover) -> Option<gtk4::Box> {
    popover.child().and_downcast::<gtk4::Box>()
}

/// Vigia a caixa: o primeiro movimento real do ponteiro
/// dentro dela devolve o destaque de hover. Ligar uma vez
/// por caixa, na montagem.
pub(super) fn vigiar_hover(caixa: &gtk4::Box) {
    let caixa2 = caixa.clone();
    let movimento = gtk4::EventControllerMotion::new();
    movimento.connect_motion(move |_, _, _| {
        caixa2.remove_css_class("sem-hover");
    });
    caixa.add_controller(movimento);
}

/// Menu que abriu pelo hover/clique no grupo nasce sem
/// item selecionado: o popover abrindo embaixo/perto do
/// ponteiro parado pode acender um item que o ponteiro
/// nem tocou (foto registrada: hover no Arquivo, Sair já
/// azul). A classe segura o destaque até o ponteiro se
/// mexer dentro do menu; o foco volta pro botão do grupo,
/// pra nenhum item ficar focado também. Teclado não passa
/// por aqui: quem foca item tira a classe antes.
pub(super) fn abrir_sem_selecao(popover: &gtk4::Popover, botao: &gtk4::Button) {
    let Some(caixa) = caixa_itens(popover) else {
        return;
    };
    caixa.add_css_class("sem-hover");
    for item in super::botoes_menu(&caixa) {
        item.unset_state_flags(gtk4::StateFlags::PRELIGHT);
    }
    botao.grab_focus();
    // O `enter` sintético do popover nascendo pode chegar
    // depois do popup e reacender/focar item: confere no
    // idle, mas só enquanto ninguém mexeu o ponteiro lá
    // dentro nem focou pelo teclado (os dois tiram a
    // classe, e aí este idle não rouba nada).
    let popover2 = popover.clone();
    let botao2 = botao.clone();
    gtk4::glib::idle_add_local_once(move || {
        if !popover2.is_visible() {
            return;
        }
        let Some(caixa) = caixa_itens(&popover2) else {
            return;
        };
        if !caixa.has_css_class("sem-hover") {
            return;
        }
        for item in super::botoes_menu(&caixa) {
            item.unset_state_flags(gtk4::StateFlags::PRELIGHT);
        }
        if super::botoes_menu(&caixa).iter().any(|b| b.has_focus()) {
            botao2.grab_focus();
        }
    });
}

/// Teclado entrou no menu: destaque liberado de novo.
pub(super) fn liberar_hover(popover: &gtk4::Popover) {
    if let Some(caixa) = caixa_itens(popover) {
        caixa.remove_css_class("sem-hover");
    }
}

pub(super) fn cancelar_hover_pendente() {
    HOVER_PENDENTE.with(|pendente| {
        if let Some(id) = pendente.take() {
            id.remove();
        }
    });
}

fn agendar_hover(acao: impl FnOnce() + 'static) {
    cancelar_hover_pendente();
    let id = gtk4::glib::timeout_add_local_once(
        std::time::Duration::from_millis(HOVER_INTENCAO_MS),
        move || {
            HOVER_PENDENTE.with(|pendente| pendente.set(None));
            acao();
        },
    );
    HOVER_PENDENTE.with(|pendente| pendente.set(Some(id)));
}

/// Hover de intenção de verdade. Popover que abre embaixo
/// do ponteiro parado dispara `enter` no item que nasceu
/// ali (era o Tema abrindo sozinho ao clicar Exibir, sem o
/// mouse ter ido até ele): esse `enter` sintético não
/// agenda nada — só movimento real dentro do item agenda
/// nesse caso. Já atravessar pro item/grupo vizinho com um
/// submenu aberto agenda no `enter` (o `motion` não chega
/// no vizinho, o popover aberto segura o ponteiro), e ao
/// vencer o respiro o ponteiro ainda tem que estar dentro.
/// Sair cancela: passar rápido e ir embora não abre
/// atrasado.
pub(super) fn ligar_hover_intencao(botao: &gtk4::Button, acao: impl Fn() + 'static) {
    let movimento = gtk4::EventControllerMotion::new();
    // (entrou, já agendou nesta entrada)
    let estado = Rc::new(Cell::new((false, false)));
    let acao = Rc::new(acao);
    let agendar = {
        let estado = estado.clone();
        let acao = acao.clone();
        move || {
            let (entrou, agendou) = estado.get();
            if entrou && !agendou {
                estado.set((true, true));
                let estado2 = estado.clone();
                let acao = acao.clone();
                agendar_hover(move || {
                    if estado2.get().0 {
                        acao();
                    }
                });
            }
        }
    };
    {
        let estado = estado.clone();
        let agendar = agendar.clone();
        movimento.connect_enter(move |_, _, _| {
            estado.set((true, false));
            if entrada_real() {
                agendar();
            }
        });
    }
    movimento.connect_motion(move |_, _, _| {
        ULTIMO_MOVIMENTO.with(|c| c.set(Some(std::time::Instant::now())));
        agendar();
    });
    movimento.connect_leave(move |_| {
        estado.set((false, false));
        cancelar_hover_pendente();
    });
    botao.add_controller(movimento);
}

/// Fecha os submenus abertos, menos `exceto` e menos os
/// ancestrais de `manter`. Ancestral é o popover que contém
/// o botão do submenu/item: no hambúrguer, Exibir é submenu
/// e Zoom é submenu dentro dele — fechar Exibir ao abrir
/// Zoom soltava o botão da janela e o popup do Zoom caía
/// em segfault (realize fora de toplevel). Fecha do mais
/// fundo pro mais raso, pra nenhum pai sumir antes do filho.
pub(super) fn fechar_subs(
    widgets: &Tela,
    exceto: Option<&gtk4::Popover>,
    manter: Option<&gtk4::Widget>,
) {
    // Tira da lista antes de fechar: popdown dispara callback
    // que volta aqui — segurar o borrow era panic ao clicar
    // item de submenu (forma/zoom/tema).
    let subs: Vec<gtk4::Popover> = widgets.menu_hover.subs.borrow_mut().drain(..).collect();
    let ancestral = |sub: &gtk4::Popover| {
        let mut atual = manter.and_then(|m| m.parent());
        while let Some(widget) = atual {
            if widget == *sub.upcast_ref::<gtk4::Widget>() {
                return true;
            }
            atual = widget.parent();
        }
        false
    };
    let (ficam, fecham): (Vec<_>, Vec<_>) = subs
        .into_iter()
        .partition(|sub| Some(sub) == exceto || ancestral(sub));
    widgets.menu_hover.subs.borrow_mut().extend(ficam);
    for sub in fecham.into_iter().rev() {
        if sub.is_visible() {
            sub.popdown();
        }
    }
}

/// Fecha os menus de topo da barra clássica. O hambúrguer
/// fica fora: quem fecha ele é o próprio MenuButton
/// (segundo clique, Esc, clique fora) ou ação escolhida.
pub(super) fn fechar_topo(widgets: &Tela, exceto: Option<&gtk4::Popover>) {
    for popover in widgets.menu_hover.classicos.borrow().iter() {
        if Some(popover) != exceto && popover.is_visible() {
            popover.popdown();
        }
    }
}

pub(super) fn fechar_hamburguer(widgets: &Tela) {
    if let Some(popover) = widgets.menu.popover()
        && popover.is_visible()
    {
        popover.popdown();
    }
}

pub(super) fn abrir_topo(widgets: &Tela, popover: &gtk4::Popover) {
    fechar_subs(widgets, None, None);
    fechar_topo(widgets, Some(popover));
    // Popover sem janela por trás (menu remontado) não abre:
    // popup assim é o realize fora de toplevel do segfault.
    if !popover.is_visible() && popover.parent().is_some_and(|p| p.native().is_some()) {
        registrar_popup_menu();
        popover.popup();
    }
    // Hover no vizinho (ou clique no grupo) só abre: item
    // nenhum selecionado até o ponteiro mexer lá dentro.
    // Quem abre pelo teclado foca o primeiro item logo
    // depois, e isso libera o destaque de novo.
    if popover.is_visible()
        && let Some(botao) = popover.parent().and_downcast::<gtk4::Button>()
    {
        abrir_sem_selecao(popover, &botao);
    }
}

/// Barra clássica: hover só troca pro vizinho quando já tem
/// menu aberto; com tudo fechado, passar o mouse não abre.
pub(super) fn ligar_hover_botao_topo(
    widgets: &Tela,
    botao: &gtk4::Button,
    popover: &gtk4::Popover,
) {
    let widgets2 = widgets.clone();
    let popover2 = popover.clone();
    ligar_hover_intencao(botao, move || {
        let algum_aberto = widgets2
            .menu_hover
            .classicos
            .borrow()
            .iter()
            .any(|p| p.is_visible());
        if algum_aberto && !popover2.is_visible() {
            abrir_topo(&widgets2, &popover2);
        }
    });
}
