//! Menu principal (hambúrguer e barra clássica), separado
//! dos editores: um assunto por módulo.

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

mod grupos;
use grupos::*;
mod hover;
use hover::*;

/// Interface da direita pra esquerda (árabe/hebraico):
/// submenu abre pra esquerda e a seta de abrir espelha.
fn rtl(app: &Compartilhado) -> bool {
    app.borrow().idioma.direita_para_esquerda()
}

/// Rótulo com mnemônico (Alt+letra): primeira letra ainda
/// livre neste menu ganha o sublinhado, sem repetir.
fn com_mnemonico(rotulo: &str, usados: &mut std::collections::HashSet<char>) -> String {
    for (i, c) in rotulo.char_indices() {
        if c.is_alphanumeric() && usados.insert(c.to_lowercase().next().unwrap_or(c)) {
            let mut saida = String::with_capacity(rotulo.len() + 1);
            saida.push_str(&rotulo[..i]);
            saida.push('_');
            saida.push_str(&rotulo[i..]);
            return saida;
        }
    }
    rotulo.to_string()
}

/// Botões de um menu (filhos diretos da caixa), na ordem.
pub(crate) fn botoes_menu(caixa: &gtk4::Box) -> Vec<gtk4::Button> {
    let mut lista = Vec::new();
    let mut filho = caixa.first_child();
    while let Some(atual) = filho {
        if let Ok(botao) = atual.clone().downcast::<gtk4::Button>() {
            lista.push(botao);
        }
        filho = atual.next_sibling();
    }
    lista
}

/// Foco no primeiro item aceso do menu (teclado).
pub(crate) fn focar_primeiro_menu(popover: &gtk4::Popover) {
    // Teclado selecionando: destaque de hover liberado.
    liberar_hover(popover);
    if let Some(caixa) = popover.child().and_downcast::<gtk4::Box>()
        && let Some(botao) = botoes_menu(&caixa).iter().find(|b| b.is_sensitive())
    {
        botao.grab_focus();
    }
}

/// Setas cima/baixo e Home/End dentro de um menu: foco
/// anda entre os itens acesos, girando nas pontas.
pub(crate) fn ligar_setas_menu(caixa: &gtk4::Box) {
    let caixa2 = caixa.clone();
    let teclas = gtk4::EventControllerKey::new();
    teclas.connect_key_pressed(move |_, tecla, _, _| {
        let botoes: Vec<gtk4::Button> = botoes_menu(&caixa2)
            .into_iter()
            .filter(|b| b.is_sensitive())
            .collect();
        if botoes.is_empty() {
            return gtk4::glib::Propagation::Proceed;
        }
        let atual = botoes.iter().position(|b| b.has_focus());
        let destino = match tecla {
            gtk4::gdk::Key::Down => atual.map(|i| (i + 1) % botoes.len()).unwrap_or(0),
            gtk4::gdk::Key::Up => atual
                .map(|i| (i + botoes.len() - 1) % botoes.len())
                .unwrap_or(botoes.len() - 1),
            gtk4::gdk::Key::Home => 0,
            gtk4::gdk::Key::End => botoes.len() - 1,
            _ => return gtk4::glib::Propagation::Proceed,
        };
        botoes[destino].grab_focus();
        gtk4::glib::Propagation::Stop
    });
    caixa.add_controller(teclas);
}

/// Submenu (grupo do hambúrguer, Zoom, Tema): abre no hover
/// do item, reaproveita o mesmo popover, fecha os vizinhos.
fn abrir_submenu(
    app: &Compartilhado,
    widgets: &Tela,
    botao: &gtk4::Button,
    itens: &[ItemMenuPrincipal],
    celula: &Rc<RefCell<Option<gtk4::Popover>>>,
) {
    abrir_submenu_foco(app, widgets, botao, itens, celula, false);
}

fn abrir_submenu_foco(
    app: &Compartilhado,
    widgets: &Tela,
    botao: &gtk4::Button,
    itens: &[ItemMenuPrincipal],
    celula: &Rc<RefCell<Option<gtk4::Popover>>>,
    focar: bool,
) {
    // Botão fora da janela (menu pai já fechou/remontou):
    // abrir submenu aqui é o segfault do realize fora de
    // toplevel. Sem janela por trás, não abre nada.
    if botao.native().is_none() {
        return;
    }
    let novo = celula.borrow().is_none();
    let sub = celula
        .borrow_mut()
        .get_or_insert_with(|| popover_itens(app, widgets, itens.to_vec()))
        .clone();
    if novo {
        // RTL: submenu abre pra esquerda, não pra fora da tela.
        sub.set_position(if rtl(app) {
            gtk4::PositionType::Left
        } else {
            gtk4::PositionType::Right
        });
        // Fechou, sai da lista e desgruda do botão: submenu
        // velho acumulado na lista era fechado de novo a cada
        // varredura, já sem pai na janela.
        let widgets2 = widgets.clone();
        sub.connect_closed(move |p| {
            if let Ok(mut subs) = widgets2.menu_hover.subs.try_borrow_mut() {
                subs.retain(|s| s != p);
            }
            p.unparent();
        });
    }
    if sub.parent().is_none() {
        sub.set_parent(botao);
    }
    if !widgets.menu_hover.subs.borrow().contains(&sub) {
        widgets.menu_hover.subs.borrow_mut().push(sub.clone());
    }
    // Fecha os vizinhos, nunca o pai: Exibir/Inserir do
    // hambúrguer são submenu e contêm Zoom/Tema/Forma.
    fechar_subs(widgets, Some(&sub), Some(sub.upcast_ref::<gtk4::Widget>()));
    if !sub.is_visible() && botao.native().is_some() {
        registrar_popup_menu();
        sub.popup();
    }
    if focar {
        focar_primeiro_menu(&sub);
    } else if sub.is_visible() {
        // Hover/clique no grupo só abre o submenu: nenhum
        // item selecionado até o ponteiro mexer lá dentro.
        abrir_sem_selecao(&sub, botao);
    }
}

/// Item aceso? Item com submenu (Inserir forma, Zoom,
/// Tema) acende só se algum subitem acender — antes ele
/// nascia sempre aceso, mesmo sem documento, com os
/// vizinhos apagados (foto registrada).
fn item_habilitado(widgets: &Tela, item: &ItemMenuPrincipal) -> bool {
    if !item.subitens.is_empty() {
        return item
            .subitens
            .iter()
            .any(|sub| item_habilitado(widgets, sub));
    }
    let nome = item
        .acao
        .split_once("::")
        .map(|(n, _)| n)
        .unwrap_or(item.acao);
    widgets
        .acoes_menu
        .borrow()
        .iter()
        .find(|(n, _)| n == nome)
        .map(|(_, acao)| acao.is_enabled())
        .unwrap_or(true)
}

/// Popover com os itens de um grupo: ícone Tabler, nome,
/// atalho à direita, marca ✓ nas escolhas (tema/lado).
fn popover_itens(
    app: &Compartilhado,
    widgets: &Tela,
    itens: Vec<ItemMenuPrincipal>,
) -> gtk4::Popover {
    let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    caixa.add_css_class("menu-itens");
    caixa.set_margin_top(6);
    caixa.set_margin_bottom(6);
    caixa.set_margin_start(6);
    caixa.set_margin_end(6);
    let popover = gtk4::Popover::new();
    // Bico triangular apontando pro botão/ponto (preferência de produto).
    super::super::icones::com_bico(&popover);
    let direita_esquerda = rtl(app);
    let direcao = if direita_esquerda {
        gtk4::TextDirection::Rtl
    } else {
        gtk4::TextDirection::Ltr
    };
    popover.set_direction(direcao);
    caixa.set_direction(direcao);
    ligar_setas_menu(&caixa);
    vigiar_hover(&caixa);
    let mut mnemonicos = std::collections::HashSet::new();
    for item in itens {
        let linha = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        // Marca das escolhas com estado (tema, lado da lateral).
        let (nome_acao, alvo) = match item.acao.split_once("::") {
            Some((nome, alvo)) => (nome, Some(alvo)),
            None => (item.acao, None),
        };
        let marcado = widgets
            .acoes_menu
            .borrow()
            .iter()
            .find(|(nome, _)| nome == nome_acao)
            .and_then(|(_, acao)| {
                alvo.map(|alvo| {
                    acao.state()
                        .and_then(|estado| estado.get::<String>())
                        .as_deref()
                        == Some(alvo)
                })
            })
            .unwrap_or(false);
        let habilitado = item_habilitado(widgets, &item);
        let marca = gtk4::Label::new(Some(if marcado { "✓" } else { " " }));
        marca.set_width_chars(1);
        linha.append(&marca);
        linha.append(&icones::imagem(item.icone, 16));
        let nome = gtk4::Label::new(Some(&com_mnemonico(&item.rotulo, &mut mnemonicos)));
        nome.set_use_underline(true);
        nome.set_xalign(0.0);
        nome.set_hexpand(true);
        linha.append(&nome);
        if let Some(atalho) = item.atalho {
            let dica = gtk4::Label::new(Some(atalho));
            dica.add_css_class("dim-label");
            linha.append(&dica);
        }
        if !item.subitens.is_empty() {
            linha.append(&icones::imagem(
                if direita_esquerda {
                    "chevron-left"
                } else {
                    "chevron-right"
                },
                14,
            ));
        }
        let botao = gtk4::Button::new();
        botao.set_child(Some(&linha));
        botao.add_css_class("flat");
        botao.set_sensitive(habilitado);
        nome.set_mnemonic_widget(Some(&botao));
        // Hover no item: com submenu abre o submenu, sem
        // submenu fecha o submenu vizinho que estiver aberto.
        let celula_sub: Rc<RefCell<Option<gtk4::Popover>>> = Rc::new(RefCell::new(None));
        {
            let app2 = app.clone();
            let widgets2 = widgets.clone();
            let botao2 = botao.clone();
            let subitens = item.subitens.clone();
            let celula2 = celula_sub.clone();
            ligar_hover_intencao(&botao, move || {
                if subitens.is_empty() {
                    // Fecha o submenu vizinho, nunca o menu
                    // que contém este item.
                    fechar_subs(&widgets2, None, Some(botao2.upcast_ref::<gtk4::Widget>()));
                } else {
                    abrir_submenu(&app2, &widgets2, &botao2, &subitens, &celula2);
                }
            });
        }
        {
            // Teclado: seta pra fora abre o submenu focando
            // o primeiro item; seta pra dentro volta um
            // nível (ou troca de grupo na barra clássica).
            // Em RTL as setas espelham.
            let app2 = app.clone();
            let widgets2 = widgets.clone();
            let popover2 = popover.clone();
            let subitens = item.subitens.clone();
            let celula2 = celula_sub.clone();
            let botao_tecla = botao.clone();
            let teclas = gtk4::EventControllerKey::new();
            teclas.connect_key_pressed(move |_, tecla, _, _| {
                let abrir = if direita_esquerda {
                    gtk4::gdk::Key::Left
                } else {
                    gtk4::gdk::Key::Right
                };
                let voltar = if direita_esquerda {
                    gtk4::gdk::Key::Right
                } else {
                    gtk4::gdk::Key::Left
                };
                if tecla == abrir && !subitens.is_empty() {
                    cancelar_hover_pendente();
                    abrir_submenu_foco(&app2, &widgets2, &botao_tecla, &subitens, &celula2, true);
                    return gtk4::glib::Propagation::Stop;
                }
                if tecla == voltar || (tecla == abrir && subitens.is_empty()) {
                    // Barra clássica: esquerda/direita troca
                    // de grupo com o menu aberto.
                    let classicos = widgets2.menu_hover.classicos.borrow();
                    if let Some(indice) = classicos.iter().position(|p| *p == popover2) {
                        let total = classicos.len();
                        let destino = if tecla == abrir {
                            (indice + 1) % total
                        } else {
                            (indice + total - 1) % total
                        };
                        let proximo = classicos[destino].clone();
                        drop(classicos);
                        cancelar_hover_pendente();
                        abrir_topo(&widgets2, &proximo);
                        focar_primeiro_menu(&proximo);
                        return gtk4::glib::Propagation::Stop;
                    }
                    drop(classicos);
                    if tecla == voltar {
                        // Submenu: fecha este nível e devolve
                        // o foco pro item que o abriu.
                        let pai = popover2.parent();
                        popover2.popdown();
                        if let Some(pai) = pai {
                            pai.grab_focus();
                        }
                        return gtk4::glib::Propagation::Stop;
                    }
                }
                gtk4::glib::Propagation::Proceed
            });
            botao.add_controller(teclas);
        }
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        let popover2 = popover.clone();
        botao.connect_clicked(move |botao| {
            cancelar_hover_pendente();
            if !item.subitens.is_empty() {
                abrir_submenu(&app2, &widgets2, botao, &item.subitens, &celula_sub);
                return;
            }
            fechar_subs(&widgets2, None, None);
            popover2.popdown();
            // Item de submenu fecha o menu inteiro, não só
            // o submenu (senão Esc fecha o menu em vez de
            // cancelar o modo armado, ex.: forma).
            fechar_topo(&widgets2, None);
            fechar_hamburguer(&widgets2);
            let (nome, alvo) = match item.acao.split_once("::") {
                Some((nome, alvo)) => (nome, Some(alvo.to_variant())),
                None => (item.acao, None),
            };
            let _ = gtk4::prelude::WidgetExt::activate_action(
                &widgets2.janela,
                &format!("win.{nome}"),
                alvo.as_ref(),
            );
        });
        caixa.append(&botao);
    }
    popover.set_child(Some(&caixa));
    popover
}

/// Monta os dois jeitos do menu: botão hambúrguer (grupos
/// que abrem pro lado) e barra clássica (Arquivo|Editar|…
/// no topo). Qual aparece é a escolha guardada.
/// Devolve se remontou (menu aberto não se remonta por
/// baixo do clique — quem chamou não grava a assinatura).
pub(crate) fn montar_menus(app: &Compartilhado, widgets: &Tela) -> bool {
    // Menu aberto não se remonta por baixo do clique.
    let aberto = widgets
        .menu
        .popover()
        .map(|p| p.is_visible())
        .unwrap_or(false)
        || widgets
            .menu_hover
            .classicos
            .borrow()
            .iter()
            .any(|popover| popover.is_visible())
        || widgets
            .menu_hover
            .subs
            .borrow()
            .iter()
            .any(|sub| sub.is_visible());
    if aberto {
        return false;
    }
    cancelar_hover_pendente();
    // Nenhum menu visível: submenu que sobrou na lista é de
    // montagem velha, pendurado em botão que vai sumir na
    // remontagem. Solta todos antes de trocar os botões.
    for sub in widgets.menu_hover.subs.borrow_mut().drain(..) {
        sub.unparent();
    }
    let (textos, lateral_oculta, classica) = {
        let a = app.borrow();
        (a.textos(), a.config.painel_oculto, a.config.barra_classica)
    };
    let direita_esquerda = rtl(app);
    let direcao = if direita_esquerda {
        gtk4::TextDirection::Rtl
    } else {
        gtk4::TextDirection::Ltr
    };
    let grupos = grupos_menu(textos, lateral_oculta);
    // Hambúrguer: lista de grupos, cada um abre pro lado.
    let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    caixa.add_css_class("menu-itens");
    caixa.set_margin_top(6);
    caixa.set_margin_bottom(6);
    caixa.set_margin_start(6);
    caixa.set_margin_end(6);
    caixa.set_direction(direcao);
    ligar_setas_menu(&caixa);
    vigiar_hover(&caixa);
    let mut mnemonicos = std::collections::HashSet::new();
    for (rotulo, icone, itens) in &grupos {
        let linha = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        linha.append(&icones::imagem(icone, 16));
        let nome = gtk4::Label::new(Some(&com_mnemonico(rotulo, &mut mnemonicos)));
        nome.set_use_underline(true);
        nome.set_xalign(0.0);
        nome.set_hexpand(true);
        linha.append(&nome);
        linha.append(&icones::imagem(
            if direita_esquerda {
                "chevron-left"
            } else {
                "chevron-right"
            },
            14,
        ));
        let botao = gtk4::Button::new();
        botao.set_child(Some(&linha));
        botao.add_css_class("flat");
        nome.set_mnemonic_widget(Some(&botao));
        // Grupo sem nenhum item aceso (Inserir/Página sem
        // documento) apaga junto, em vez de abrir submenu
        // todo apagado.
        botao.set_sensitive(itens.iter().any(|item| item_habilitado(widgets, item)));
        let itens = itens.clone();
        let celula_sub: Rc<RefCell<Option<gtk4::Popover>>> = Rc::new(RefCell::new(None));
        {
            // Grupo abre pro lado no hover, igual ao clique.
            let app2 = app.clone();
            let widgets2 = widgets.clone();
            let botao2 = botao.clone();
            let itens2 = itens.clone();
            let celula2 = celula_sub.clone();
            ligar_hover_intencao(&botao, move || {
                abrir_submenu(&app2, &widgets2, &botao2, &itens2, &celula2);
            });
        }
        {
            let app2 = app.clone();
            let widgets2 = widgets.clone();
            let botao_tecla = botao.clone();
            let itens_tecla = itens.clone();
            let celula_tecla = celula_sub.clone();
            let teclas = gtk4::EventControllerKey::new();
            teclas.connect_key_pressed(move |_, tecla, _, _| {
                let abrir = if direita_esquerda {
                    gtk4::gdk::Key::Left
                } else {
                    gtk4::gdk::Key::Right
                };
                if tecla == abrir {
                    cancelar_hover_pendente();
                    abrir_submenu_foco(
                        &app2,
                        &widgets2,
                        &botao_tecla,
                        &itens_tecla,
                        &celula_tecla,
                        true,
                    );
                    return gtk4::glib::Propagation::Stop;
                }
                gtk4::glib::Propagation::Proceed
            });
            botao.add_controller(teclas);
        }
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        botao.connect_clicked(move |botao| {
            cancelar_hover_pendente();
            abrir_submenu(&app2, &widgets2, botao, &itens, &celula_sub);
        });
        caixa.append(&botao);
    }
    let popover = gtk4::Popover::new();
    // Bico triangular apontando pro botão/ponto (preferência de produto).
    super::super::icones::com_bico(&popover);
    popover.set_direction(direcao);
    popover.set_child(Some(&caixa));
    // Sem controlador de hover no hambúrguer nem no popover
    // dele: aberto no clique, fica aberto até segundo
    // clique, Esc ou clique fora. Abrir marca o instante
    // pro grupo que nascer embaixo do ponteiro parado não
    // abrir o submenu sozinho.
    let caixa_show = caixa.clone();
    popover.connect_show(move |_| {
        registrar_popup_menu();
        // Nasce sem grupo selecionado: destaque só quando
        // o ponteiro se mexer dentro da lista.
        caixa_show.add_css_class("sem-hover");
    });
    widgets.menu.set_popover(Some(&popover));
    // Barra clássica: um botão nomeado por grupo, botão
    // comum sem setinha (MenuButton desenha seta feia).
    // Solta os popovers antes dos botões sumirem, senão o
    // GTK reclama de botão finalizando com filho dentro.
    for popover in widgets.menu_hover.classicos.borrow_mut().drain(..) {
        popover.unparent();
    }
    while let Some(filho) = widgets.barra_classica.first_child() {
        widgets.barra_classica.remove(&filho);
    }
    let mut mnemonicos_topo = std::collections::HashSet::new();
    for (rotulo, _icone, itens) in grupos {
        let botao = gtk4::Button::with_mnemonic(&com_mnemonico(&rotulo, &mut mnemonicos_topo));
        botao.add_css_class("flat");
        botao.set_sensitive(itens.iter().any(|item| item_habilitado(widgets, item)));
        let popover = popover_itens(app, widgets, itens);
        popover.set_parent(&botao);
        widgets
            .menu_hover
            .classicos
            .borrow_mut()
            .push(popover.clone());
        ligar_hover_botao_topo(widgets, &botao, &popover);
        {
            // Teclado no topo: setas andam entre os grupos
            // (com menu aberto, trocam o menu junto), baixo
            // abre focando o primeiro item.
            let widgets2 = widgets.clone();
            let popover2 = popover.clone();
            let botao_tecla = botao.clone();
            let teclas = gtk4::EventControllerKey::new();
            teclas.connect_key_pressed(move |_, tecla, _, _| {
                let botoes = botoes_menu(&widgets2.barra_classica);
                let Some(atual) = botoes.iter().position(|b| *b == botao_tecla) else {
                    return gtk4::glib::Propagation::Proceed;
                };
                let algum_aberto = widgets2
                    .menu_hover
                    .classicos
                    .borrow()
                    .iter()
                    .any(|p| p.is_visible());
                let (avancar, voltar) = if direita_esquerda {
                    (gtk4::gdk::Key::Left, gtk4::gdk::Key::Right)
                } else {
                    (gtk4::gdk::Key::Right, gtk4::gdk::Key::Left)
                };
                let destino = match tecla {
                    tecla if tecla == avancar => Some((atual + 1) % botoes.len()),
                    tecla if tecla == voltar => Some((atual + botoes.len() - 1) % botoes.len()),
                    gtk4::gdk::Key::Home => Some(0),
                    gtk4::gdk::Key::End => Some(botoes.len() - 1),
                    _ => None,
                };
                if let Some(destino) = destino {
                    botoes[destino].grab_focus();
                    if algum_aberto
                        && let Some(proximo) =
                            widgets2.menu_hover.classicos.borrow().get(destino).cloned()
                    {
                        cancelar_hover_pendente();
                        abrir_topo(&widgets2, &proximo);
                    }
                    return gtk4::glib::Propagation::Stop;
                }
                if tecla == gtk4::gdk::Key::Down {
                    cancelar_hover_pendente();
                    abrir_topo(&widgets2, &popover2);
                    focar_primeiro_menu(&popover2);
                    return gtk4::glib::Propagation::Stop;
                }
                gtk4::glib::Propagation::Proceed
            });
            botao.add_controller(teclas);
        }
        // Clique alterna, igual ao MenuButton de antes.
        let widgets2 = widgets.clone();
        let popover2 = popover.clone();
        botao.connect_clicked(move |_| {
            cancelar_hover_pendente();
            if popover2.is_visible() {
                fechar_subs(&widgets2, None, None);
                popover2.popdown();
            } else {
                abrir_topo(&widgets2, &popover2);
            }
        });
        widgets.barra_classica.append(&botao);
    }
    widgets.barra_classica.set_visible(classica);
    widgets.menu.set_visible(!classica);
    true
}
