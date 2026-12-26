//! Parte de `ligacoes.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

pub(super) fn ligar_folha(app: &Compartilhado, widgets: &Tela) {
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
            super::super::super::clique::atualizar_hover(
                &app_hover,
                &widgets_hover,
                x - ox,
                y - oy,
            );
        });
        let app = app.clone();
        let widgets2 = widgets.clone();
        movimento.connect_leave(move |_| {
            let mut a = app.borrow_mut();
            let tinha_hover = a.hover.take().is_some();
            // Saiu da folha sem arrastar: cursor normal, sem
            // seta dupla grudada. Arrastando, mantém até soltar.
            let sem_arrasto = a.arrasto.is_none();
            let armado_caixa = a.inserindo_caixa_texto;
            let armado_forma = a.inserindo_forma.is_some();
            drop(a);
            if sem_arrasto {
                widgets2.area.set_cursor_from_name(if armado_caixa {
                    Some("text")
                } else if armado_forma {
                    Some("crosshair")
                } else {
                    None
                });
            }
            if tinha_hover {
                widgets2.area.queue_draw();
            }
        });
        widgets.area.add_controller(movimento);
    }
    // Clique na folha.
    {
        let app_menu = app.clone();
        let widgets_menu = widgets.clone();
        let app = app.clone();
        let widgets2 = widgets.clone();
        let clique = gtk4::GestureClick::new();
        clique.set_button(1);
        clique.connect_pressed(move |_, n_press, x, y| {
            // Dentro da edição o clique é do texto: cursor
            // e seleção são do arrasto (comecar_arrasto),
            // palavra/parágrafo no clique duplo/triplo aqui
            // — depois do gesto de arrastar ancorar, senão
            // ele apaga a palavra selecionada.
            if editando_no_ponto(&app, &widgets2, x, y) {
                if n_press >= 2 {
                    let app = app.clone();
                    let widgets2 = widgets2.clone();
                    gtk4::glib::timeout_add_local_once(
                        std::time::Duration::from_millis(0),
                        move || selecionar_palavra_editor(&app, &widgets2, x, y, n_press),
                    );
                }
                return;
            }
            let (ox, oy) = origem_visual(&app, &widgets2);
            clicar_folha(&app, &widgets2, x - ox, y - oy, n_press);
        });
        widgets.area.add_controller(clique);
        // Botão direito: menu de clique nomeado conforme o alvo.
        let menu = gtk4::GestureClick::new();
        menu.set_button(3);
        menu.connect_pressed(move |_, _, x, y| {
            mostrar_menu_clique(&app_menu, &widgets_menu, x, y);
        });
        widgets.area.add_controller(menu);
    }
    // Arrastar na folha: imagem/texto/campo movem, branco
    // rola a folha (pan). Botão do meio sempre rola.
    for (botao, forcar_folha) in [(1u32, false), (2u32, true)] {
        let app_inicio = app.clone();
        let widgets_inicio = widgets.clone();
        let app2 = app.clone();
        let widgets3 = widgets.clone();
        let app3 = app.clone();
        let widgets2 = widgets.clone();
        let app4 = app.clone();
        let widgets4 = widgets.clone();
        let arrasto = gtk4::GestureDrag::new();
        arrasto.set_button(botao);
        arrasto.connect_drag_begin(move |gesto, x, y| {
            let (ox, oy) = origem_visual(&app_inicio, &widgets_inicio);
            if !comecar_arrasto(
                &app_inicio,
                &widgets_inicio,
                x - ox,
                y - oy,
                (x, y),
                forcar_folha,
                gesto
                    .current_event_state()
                    .contains(gtk4::gdk::ModifierType::SHIFT_MASK),
            ) {
                // Inserindo caixa/forma ou sem documento:
                // nega a sequência da folha.
                gesto.set_state(gtk4::EventSequenceState::Denied);
            }
        });
        arrasto.connect_drag_update(move |_, dx, dy| {
            atualizar_arrasto(&app2, &widgets3, dx, dy);
            verificar_borda_arrasto(&app2, &widgets3);
        });
        arrasto.connect_drag_end(move |_, _, _| {
            parar_timer_borda(&widgets2);
            let mut a = app3.borrow_mut();
            a.guia = None;
            if let Some(arr) = a.arrasto.take()
                && arr.mexeu
                && arr.tipo != TipoArrasto::Folha
            {
                a.retrato_pendente = false;
                // Voltou exatamente pra onde estava (alça ida
                // e volta): sem passo vazio no desfazer e,
                // se era a única mudança, sem marcar alterado.
                let estado = a.estado.clone();
                if a.historico.descartar_se_igual(&estado) && !a.historico.pode_desfazer() {
                    a.alterado = false;
                }
            }
            drop(a);
            widgets2.area.set_cursor_from_name(None);
            atualizar(&app3, &widgets2);
        });
        arrasto.connect_cancel(move |_, _| {
            parar_timer_borda(&widgets4);
            let mut a = app4.borrow_mut();
            a.arrasto = None;
            a.guia = None;
            drop(a);
            widgets4.area.set_cursor_from_name(None);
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
            // Maximizar depois de abrir não joga o resto da
            // janela pra lateral.
            let app3 = app2.clone();
            let widgets3 = widgets2.clone();
            gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || {
                recolocar_lateral_abertura(&app3, &widgets3)
            });
        });
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        widgets.divisoria.connect_position_notify(move |_| {
            agendar_geometria(&app2, &widgets2);
        });
    }
    // Arrastar a divisória é escolha dele na sessão: marca
    // pra recolocação de abertura não brigar com a mão dele.
    // Só conta perto da alça (posição da divisória).
    {
        let widgets2 = widgets.clone();
        let arrasto = gtk4::GestureDrag::new();
        arrasto.set_button(1);
        arrasto.set_propagation_phase(gtk4::PropagationPhase::Capture);
        arrasto.connect_drag_begin(move |_, x, _| {
            let alca = widgets2.divisoria.position() as f64;
            if (x - alca).abs() <= 10.0 {
                widgets2.painel_arrastado.set(true);
            }
        });
        widgets.divisoria.add_controller(arrasto);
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
                // Processo fechando: temporários de fonte podem
                // sair (durante a vida, nunca — Pango aponta
                // pra eles).
                app.borrow_mut().apagar_fontes_temp();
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
    // Redimensionar a janela pode fazer a barra horizontal
    // aparecer/sumir sem passar por atualizar().
    {
        let widgets2 = widgets.clone();
        widgets
            .rolagem
            .hadjustment()
            .connect_page_size_notify(move |_| ajustar_margem_horizontal(&widgets2));
        let widgets2 = widgets.clone();
        widgets
            .rolagem
            .hadjustment()
            .connect_upper_notify(move |_| ajustar_margem_horizontal(&widgets2));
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
        // Geração do gesto de zoom: render exato só quando a
        // roda para (debounce), prévia escalada enquanto gira.
        let gesto_zoom = Rc::new(Cell::new(0u64));
        let resto_roda = Rc::new(Cell::new(0.0f64));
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
            if app.borrow().documento.is_none() {
                return gtk4::glib::Propagation::Proceed;
            }
            // Um clique da roda = 5 pontos; roda suave
            // acumula o resto até completar um clique.
            let acumulado = resto_roda.get() + dy;
            let passos = acumulado.trunc();
            resto_roda.set(acumulado - passos);
            if passos == 0.0 {
                return gtk4::glib::Propagation::Stop;
            }
            let zoom_antigo = app.borrow().zoom;
            app.borrow_mut().zoom_previa = true;
            // Ancorado no cursor: ponto sob ele fica sob ele.
            definir_zoom_no_ponto(&app, &widgets2, zoom_antigo - passos * 0.05, (cx, cy));
            let geracao = gesto_zoom.get().wrapping_add(1);
            gesto_zoom.set(geracao);
            let gesto2 = gesto_zoom.clone();
            let app2 = app.clone();
            let widgets3 = widgets2.clone();
            gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(160), move || {
                if gesto2.get() == geracao {
                    app2.borrow_mut().zoom_previa = false;
                    widgets3.area.queue_draw();
                    pre_renderizar_vizinhas(&app2, &widgets3);
                }
            });
            gtk4::glib::Propagation::Stop
        });
        widgets.sobreposicao.add_controller(roda);
    }
}
