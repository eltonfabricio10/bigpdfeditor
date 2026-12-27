//! Parte de `ligacoes.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

pub(super) fn ligar_atalhos(app: &Compartilhado, widgets: &Tela) {
    // Atalhos.
    {
        let app_foco = app.clone();
        let widgets_foco = widgets.clone();
        let app_solta = app.clone();
        let widgets_solta = widgets.clone();
        let app = app.clone();
        let widgets2 = widgets.clone();
        let teclas = gtk4::EventControllerKey::new();
        teclas.connect_key_pressed(move |_, tecla, _, estado| {
            let ctrl = estado.contains(gtk4::gdk::ModifierType::CONTROL_MASK);
            let shift = estado.contains(gtk4::gdk::ModifierType::SHIFT_MASK);
            let tecla = tecla.to_lower();
            // Digitando num editor, Ctrl+C/Delete são do texto.
            // Editando conta mesmo se o foco piscou pra fora:
            // Delete não pode apagar o bloco que está aberto.
            // Controle da lateral focado (spin, entrada, lista)
            // também é digitação: Delete ali é do controle,
            // não apaga o selecionado da folha.
            let foco = gtk4::prelude::GtkWindowExt::focus(
                &widgets2.janela.clone().upcast::<gtk4::Window>(),
            );
            // Editor da folha focado mas sem estar editando
            // (1 clique seleciona pra mover) não é digitação:
            // Delete aí exclui o bloco, não o texto dele.
            let editando = app.borrow().editando_bloco || app.borrow().editando_campo;
            let controle_texto = foco.as_ref().is_some_and(|w| {
                (w.is::<gtk4::Entry>()
                    || w.is::<gtk4::SpinButton>()
                    || w.is::<gtk4::TextView>()
                    || w.is::<gtk4::DropDown>())
                    && (editando
                        || !(w == &widgets2.texto.clone().upcast::<gtk4::Widget>()
                            || w == &widgets2.entrada.clone().upcast::<gtk4::Widget>()))
            });
            // Editor da folha focado (campo/parágrafo aberto):
            // Ctrl+Z/Y ali desfaz/refaz o DOCUMENTO (com flush
            // antes, dentro de desfazer/refazer) — antes não
            // fazia nada, o editor engolia e o documento não
            // desfazia. Controle da lateral continua com o
            // desfazer dele mesmo.
            let foco_editor_folha = foco.as_ref().is_some_and(|w| {
                w == &widgets2.texto.clone().upcast::<gtk4::Widget>()
                    || w == &widgets2.entrada.clone().upcast::<gtk4::Widget>()
            });
            let botao_focado = foco.as_ref().is_some_and(|w| {
                w.is::<gtk4::Button>() || w.is::<gtk4::CheckButton>() || w.is::<gtk4::Scale>()
            });
            let digitando = controle_texto || editando;
            if ctrl {
                match tecla {
                    gtk4::gdk::Key::c if !digitando => copiar_atual(&app, &widgets2),
                    gtk4::gdk::Key::v if !digitando => {
                        super::super::menu_clique::colar_area_transferencia(&app, &widgets2)
                    }
                    // Digitando na folha, Ctrl+Z/Y desfaz/
                    // refaz o documento; digitando num
                    // controle da lateral, é do controle.
                    gtk4::gdk::Key::z if shift && (!digitando || foco_editor_folha) => {
                        refazer(&app, &widgets2)
                    }
                    gtk4::gdk::Key::z if !digitando || foco_editor_folha => {
                        desfazer(&app, &widgets2)
                    }
                    gtk4::gdk::Key::y if !digitando || foco_editor_folha => {
                        refazer(&app, &widgets2)
                    }
                    gtk4::gdk::Key::o => escolher_abrir(&app, &widgets2),
                    gtk4::gdk::Key::q => widgets2.janela.close(),
                    // Shift+S antes do S puro: Ctrl+Shift+S é
                    // salvar no original, não salvar cópia.
                    gtk4::gdk::Key::s if shift => escolher_salvar_original(&app, &widgets2),
                    gtk4::gdk::Key::s => escolher_salvar(&app, &widgets2),
                    gtk4::gdk::Key::plus | gtk4::gdk::Key::equal | gtk4::gdk::Key::KP_Add => {
                        mudar_zoom(&app, &widgets2, 0.05)
                    }
                    gtk4::gdk::Key::minus | gtk4::gdk::Key::KP_Subtract => {
                        mudar_zoom(&app, &widgets2, -0.05)
                    }
                    gtk4::gdk::Key::_0 | gtk4::gdk::Key::KP_0 => {
                        definir_zoom(&app, &widgets2, 1.0);
                    }
                    gtk4::gdk::Key::_2 | gtk4::gdk::Key::KP_2 => {
                        ajustar_zoom_largura(&app, &widgets2)
                    }
                    _ => return gtk4::glib::Propagation::Proceed,
                }
                return gtk4::glib::Propagation::Stop;
            }
            // Caixinha selecionada: digitar põe número/texto
            // dentro dos parênteses (troca o X); Backspace
            // apaga o último caractere.
            let selecao_atual = app.borrow().selecao;
            if !digitando && let Selecao::Caixinha(i) = selecao_atual {
                let caractere = tecla.name().and_then(|nome| {
                    let nome = nome.strip_prefix("KP_").unwrap_or(&nome);
                    let mut chars = nome.chars();
                    match (chars.next(), chars.next()) {
                        (Some(c), None) if c.is_alphanumeric() => Some(c),
                        _ => None,
                    }
                });
                if caractere.is_some() || tecla == gtk4::gdk::Key::BackSpace {
                    let mut a = app.borrow_mut();
                    if a.pode_preencher() && a.estado.caixinhas.get(i).is_some() {
                        // Sem mudança (texto cheio, Backspace
                        // no vazio): sem passo fantasma.
                        let muda = match caractere {
                            Some(_) => {
                                a.estado.caixinhas[i].texto.chars().count() < 4
                                    || a.estado.caixinhas[i].marcada
                            }
                            None => !a.estado.caixinhas[i].texto.is_empty(),
                        };
                        if muda {
                            a.registrar();
                            let caixa = &mut a.estado.caixinhas[i];
                            if let Some(c) = caractere {
                                if caixa.texto.chars().count() < 4 {
                                    caixa.texto.push(c);
                                }
                                caixa.marcada = false;
                            } else {
                                caixa.texto.pop();
                            }
                            a.retrato_pendente = false;
                        }
                    }
                    drop(a);
                    atualizar(&app, &widgets2);
                    return gtk4::glib::Propagation::Stop;
                }
            }
            // Espaço em botão focado ativa o botão (padrão
            // GTK); pan com Espaço é da folha.
            if tecla == gtk4::gdk::Key::space && !digitando && !botao_focado {
                app.borrow_mut().espaco = true;
                widgets2.area.set_cursor_from_name(Some("grab"));
                return gtk4::glib::Propagation::Stop;
            }
            // Tab com campo só selecionado (1 clique) também
            // pula pro próximo campo digitando — antes só
            // digitando, e o Tab caía no foco do GTK.
            if (tecla == gtk4::gdk::Key::Tab || tecla == gtk4::gdk::Key::ISO_Left_Tab)
                && !digitando
                && matches!(app.borrow().selecao, Selecao::Campo(_))
            {
                proximo_campo(&app, &widgets2, shift);
                return gtk4::glib::Propagation::Stop;
            }
            match tecla {
                gtk4::gdk::Key::F1 => {
                    mostrar_ajuda(&app, &widgets2, false);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::F9 => {
                    alternar_lateral(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Return | gtk4::gdk::Key::KP_Enter
                    if app.borrow().cortando.is_some() =>
                {
                    super::super::super::acoes::confirmar_corte(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Escape
                    if app.borrow().inserindo_caixa_texto
                        || app.borrow().inserindo_forma.is_some() =>
                {
                    super::super::super::acoes::cancelar_inserir_caixa_texto(&app, &widgets2);
                    super::super::super::acoes::cancelar_inserir_forma(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Escape if app.borrow().cortando.is_some() => {
                    super::super::super::acoes::cancelar_corte(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Escape => {
                    flush_editor(&app, &widgets2);
                    app.borrow_mut().limpar_interacao();
                    atualizar(&app, &widgets2);
                    widgets2.area.grab_focus();
                    gtk4::glib::Propagation::Stop
                }
                // Shift+Delete no campo exclui o campo inteiro;
                // Delete sozinho exclui só o preenchimento.
                gtk4::gdk::Key::Delete if !digitando && shift => {
                    if matches!(app.borrow().selecao, Selecao::Campo(_)) {
                        apagar_campo(&app, &widgets2);
                    } else {
                        apagar_atual(&app, &widgets2);
                    }
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Delete if !digitando => {
                    if app
                        .borrow()
                        .selecao_area
                        .as_ref()
                        .map(|s| !s.vazia())
                        .unwrap_or(false)
                    {
                        apagar_selecao(&app, &widgets2);
                    } else {
                        // Delete apaga o selecionado (forma,
                        // caixa, imagem), igual ao menu.
                        apagar_atual(&app, &widgets2);
                    }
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
        teclas.connect_key_released(move |_, tecla, _, _| {
            if tecla.to_lower() == gtk4::gdk::Key::space {
                app_solta.borrow_mut().espaco = false;
                widgets_solta.area.set_cursor_from_name(None);
            }
        });
        widgets.janela.add_controller(teclas);
        // Janela perdeu o foco com Espaço segurado: o
        // key-release nunca chega e todo arrasto virava pan
        // (selecionar "parava de funcionar") até apertar
        // Espaço de novo. Desativou, limpa o estado.
        widgets.janela.connect_is_active_notify(move |janela| {
            if !janela.is_active() {
                app_foco.borrow_mut().espaco = false;
                widgets_foco.area.set_cursor_from_name(None);
            }
        });
    }
    // Ctrl+Z/Y digitando na folha: captura ANTES do editor
    // (TextView/Entry engolem a tecla no caminho de bolha).
    // A regra é o documento, não o texto: desfazer/refazer
    // o parágrafo editado, mesmo com cursor no meio do
    // texto. O undo do texto (conta de caracteres) fica
    // fora: o usuário não ganha nada com ele e o documento
    // não salvaria a edição intermediária.
    {
        let app = app.clone();
        let widgets2 = widgets.clone();
        let teclas_editor = gtk4::EventControllerKey::new();
        teclas_editor.set_propagation_phase(gtk4::PropagationPhase::Capture);
        teclas_editor.connect_key_pressed(move |_, tecla, _, estado| {
            if !estado.contains(gtk4::gdk::ModifierType::CONTROL_MASK) {
                return gtk4::glib::Propagation::Proceed;
            }
            let tecla = tecla.to_lower();
            if tecla != gtk4::gdk::Key::z && tecla != gtk4::gdk::Key::y {
                return gtk4::glib::Propagation::Proceed;
            }
            let foco = gtk4::prelude::GtkWindowExt::focus(
                &widgets2.janela.clone().upcast::<gtk4::Window>(),
            );
            let foco_editor = foco.as_ref().is_some_and(|w| {
                w == &widgets2.texto.clone().upcast::<gtk4::Widget>()
                    || w == &widgets2.entrada.clone().upcast::<gtk4::Widget>()
            });
            let editando = app.borrow().editando_bloco || app.borrow().editando_campo;
            if !foco_editor || !editando {
                return gtk4::glib::Propagation::Proceed;
            }
            let shift = estado.contains(gtk4::gdk::ModifierType::SHIFT_MASK);
            // Commita o texto do editor antes de desfazer,
            // senão a edição em andamento nunca era salva
            // (o flush acontece dentro de desfazer).
            flush_editor(&app, &widgets2);
            if tecla == gtk4::gdk::Key::y || shift {
                refazer(&app, &widgets2);
            } else {
                desfazer(&app, &widgets2);
            }
            gtk4::glib::Propagation::Stop
        });
        widgets.janela.add_controller(teclas_editor);
    }
    // Corte ativo: Enter confirma e Esc cancela SEMPRE, mesmo
    // com foco em botão/campo da lateral (que consumia o
    // Enter antes de chegar na janela — funcionava só às
    // vezes). Fase de captura, só essas duas teclas.
    {
        let app = app.clone();
        let widgets2 = widgets.clone();
        let teclas_corte = gtk4::EventControllerKey::new();
        teclas_corte.set_propagation_phase(gtk4::PropagationPhase::Capture);
        teclas_corte.connect_key_pressed(move |_, tecla, _, _| {
            if tecla == gtk4::gdk::Key::Escape
                && (app.borrow().inserindo_caixa_texto || app.borrow().inserindo_forma.is_some())
            {
                super::super::super::acoes::cancelar_inserir_caixa_texto(&app, &widgets2);
                super::super::super::acoes::cancelar_inserir_forma(&app, &widgets2);
                return gtk4::glib::Propagation::Stop;
            }
            if app.borrow().cortando.is_none() {
                return gtk4::glib::Propagation::Proceed;
            }
            match tecla {
                gtk4::gdk::Key::Return | gtk4::gdk::Key::KP_Enter => {
                    super::super::super::acoes::confirmar_corte(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Escape => {
                    super::super::super::acoes::cancelar_corte(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                _ => gtk4::glib::Propagation::Proceed,
            }
        });
        widgets.janela.add_controller(teclas_corte);
    }
}
