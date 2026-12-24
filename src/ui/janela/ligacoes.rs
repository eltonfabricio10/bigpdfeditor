//! Parte de `janela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::acoes::{
    abrir_configuracoes, alinhar_na_folha, apagar_forma, apagar_imagem, apagar_pagina,
    duplicar_pagina, escolher_imagem, escolher_salvar, escolher_salvar_original, girar_imagem,
    girar_pagina, inserir_assinatura, inserir_caixa_texto, inserir_data, inserir_forma,
    inserir_pagina_branco, tamanho_imagem_cm,
};
use super::super::barra::{AcaoBarra, Barra, ContextoPainel, PainelExtras, RECUO_PT};
use super::super::clique::{
    atualizar_arrasto, clicar_folha, comecar_arrasto, editando_no_ponto, proximo_campo,
    selecionar_palavra_editor,
};
use super::super::dialogos::{
    abrir_com_confirmacao, confirmar_fechamento, confirmar_saida, pedir_senha,
};
use super::super::tela::{desenhar, deslocamento_em, guardar_cache, renderizar_pagina};
use super::*;
use super::{icones, motor};
use bigpdfeditor::config::Config;
use bigpdfeditor::historico::Historico;
use bigpdfeditor::idioma::{Idioma, Textos, preencher};
use bigpdfeditor::modelo::TipoForma;
use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf, reflow};
use gtk4::cairo;
use gtk4::glib::variant::StaticVariantType;
use gtk4::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;

pub(in super::super) fn ligar(app: &Compartilhado, widgets: &Tela, botoes: Botoes) {
    // Ações do menu agrupado (Arquivo|Editar|Inserir|Página|
    // Ver|Programa): cada recurso com nome, sem botão
    // só-ícone pra adivinhar. Habilitação pelo contexto fica
    // em `atualizar`, via `widgets.acoes_menu`.
    {
        let grupo = gtk4::gio::SimpleActionGroup::new();
        let acoes: [(&str, AcaoJanela); 31] = [
            ("abrir", escolher_abrir),
            ("configuracoes", abrir_configuracoes),
            ("sobre", mostrar_sobre),
            ("atalhos", |app, widgets| mostrar_ajuda(app, widgets, true)),
            ("como-usar", |app, widgets| {
                mostrar_ajuda(app, widgets, false)
            }),
            ("fechar", fechar_documento),
            // Sair fecha a janela: o aviso de edição não salva
            // do close-request vale igual.
            ("sair", |_, widgets| widgets.janela.close()),
            ("lateral", alternar_lateral),
            ("desfazer", desfazer),
            ("refazer", refazer),
            ("copiar", copiar_atual),
            ("apagar-selecao", apagar_atual),
            ("inserir-caixa-texto", inserir_caixa_texto),
            ("inserir-imagem", escolher_imagem),
            ("pagina-branco", inserir_pagina_branco),
            ("data", inserir_data),
            ("assinatura", inserir_assinatura),
            ("girar-pagina", girar_pagina),
            ("duplicar-pagina", duplicar_pagina),
            ("apagar-pagina", apagar_pagina),
            ("margens", mostrar_margens),
            ("zoom-mais", |app, widgets| mudar_zoom(app, widgets, 0.05)),
            ("zoom-menos", |app, widgets| mudar_zoom(app, widgets, -0.05)),
            ("zoom-100", |app, widgets| {
                definir_zoom(app, widgets, 1.0);
            }),
            ("salvar", escolher_salvar),
            ("salvar-original", escolher_salvar_original),
            ("forma-retangulo", |app, widgets| {
                inserir_forma(app, widgets, TipoForma::Retangulo)
            }),
            ("forma-elipse", |app, widgets| {
                inserir_forma(app, widgets, TipoForma::Elipse)
            }),
            ("forma-linha", |app, widgets| {
                inserir_forma(app, widgets, TipoForma::Linha)
            }),
            ("forma-seta", |app, widgets| {
                inserir_forma(app, widgets, TipoForma::Seta)
            }),
            ("forma-triangulo", |app, widgets| {
                inserir_forma(app, widgets, TipoForma::Triangulo)
            }),
        ];
        for (nome, funcao) in acoes {
            let acao = match nome {
                "fechar" => widgets.acao_fechar.clone(),
                "salvar" => widgets.acao_salvar.clone(),
                _ => gtk4::gio::SimpleAction::new(nome, None),
            };
            let app2 = app.clone();
            let widgets2 = widgets.clone();
            acao.connect_activate(move |_, _| funcao(&app2, &widgets2));
            grupo.add_action(&acao);
            widgets
                .acoes_menu
                .borrow_mut()
                .push((nome.to_string(), acao));
        }
        // Escolhas com marca no menu: lado da lateral e tema.
        let lado = gtk4::gio::SimpleAction::new_stateful(
            "lateral-lado",
            Some(&String::static_variant_type()),
            &if app.borrow().config.painel_esquerda {
                "esquerda"
            } else {
                "direita"
            }
            .to_variant(),
        );
        {
            let app2 = app.clone();
            let widgets2 = widgets.clone();
            lado.connect_activate(move |acao, valor| {
                if let Some(valor) = valor.and_then(|v| v.get::<String>()) {
                    acao.set_state(&valor.to_variant());
                    definir_lado_lateral(&app2, &widgets2, valor == "esquerda");
                }
            });
        }
        grupo.add_action(&lado);
        widgets
            .acoes_menu
            .borrow_mut()
            .push(("lateral-lado".to_string(), lado));
        let tema = gtk4::gio::SimpleAction::new_stateful(
            "tema",
            Some(&String::static_variant_type()),
            &match app.borrow().config.tema {
                bigpdfeditor::config::Tema::Automatico => "automatico",
                bigpdfeditor::config::Tema::Claro => "claro",
                bigpdfeditor::config::Tema::Escuro => "escuro",
            }
            .to_variant(),
        );
        {
            let app2 = app.clone();
            let widgets2 = widgets.clone();
            tema.connect_activate(move |acao, valor| {
                if let Some(valor) = valor.and_then(|v| v.get::<String>()) {
                    acao.set_state(&valor.to_variant());
                    definir_tema(
                        &app2,
                        &widgets2,
                        match valor.as_str() {
                            "claro" => bigpdfeditor::config::Tema::Claro,
                            "escuro" => bigpdfeditor::config::Tema::Escuro,
                            _ => bigpdfeditor::config::Tema::Automatico,
                        },
                    );
                }
            });
        }
        grupo.add_action(&tema);
        widgets
            .acoes_menu
            .borrow_mut()
            .push(("tema".to_string(), tema));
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
            super::super::clique::atualizar_hover(&app_hover, &widgets_hover, x - ox, y - oy);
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
            // Editor escondido não escreve: texto velho dele
            // não pode cair no campo só selecionado.
            if a.editando_campo
                && let Selecao::Campo(i) = a.selecao
            {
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
            if let Selecao::Campo(i) = a.selecao
                && let Some(campo) = a.estado.campos.get(i).cloned()
                && let Some(valor) = a.config.sugestao(&campo.rotulo).map(|s| s.to_string())
            {
                a.retrato();
                a.estado.campos[i].texto = valor;
                a.retrato_pendente = false;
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
                    // Debounce pode disparar depois de trocar de
                    // bloco: só escreve se ainda está editando.
                    if a.editando_bloco
                        && let Selecao::Bloco(i) = a.selecao
                        && a.estado.blocos.get(i).map(|b| &b.texto) != Some(&texto)
                    {
                        a.retrato();
                        if let Some(bloco) = a.estado.blocos.get_mut(i) {
                            bloco.texto = texto;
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
        ($botao:expr_2021, $acao:expr_2021) => {{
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
            if let Ok(arquivo) = valor.get::<gtk4::gio::File>()
                && let Some(caminho) = arquivo.path()
            {
                abrir_com_confirmacao(&app, &widgets2, caminho);
                return true;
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
    ligar_botao!(botoes.botao_data, inserir_data);
    ligar_botao!(botoes.botao_assinatura, inserir_assinatura);
    ligar_botao!(widgets.desfazer, desfazer);
    ligar_botao!(widgets.refazer, refazer);
    for (botao, delta) in [(&botoes.anterior, -1i64), (&botoes.proxima, 1i64)] {
        let app = app.clone();
        let widgets2 = widgets.clone();
        botao.connect_clicked(move |_| mudar_pagina(&app, &widgets2, delta));
    }
    for (botao, passo) in [(&botoes.zoom_menos, -0.05f64), (&botoes.zoom_mais, 0.05f64)] {
        let app = app.clone();
        let widgets2 = widgets.clone();
        botao.connect_clicked(move |_| mudar_zoom(&app, &widgets2, passo));
    }
    // Dropdown do percentual: lista de zooms pronta, o
    // atual marcado com ✓ mesmo fora da lista (lupas e
    // Ctrl+roda andam de 5 em 5 e o texto acompanha).
    // Reconstrói a cada abertura, pra marca ser a de agora.
    {
        let popover = gtk4::Popover::new();
        popover.set_has_arrow(false);
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        let popover2 = popover.clone();
        popover.connect_show(move |_| {
            let atual = (app2.borrow().zoom * 100.0).round() as i64;
            let mut niveis: Vec<i64> = vec![50, 75, 100, 125, 150, 200, 300];
            if !niveis.contains(&atual) {
                niveis.push(atual);
                niveis.sort_unstable();
            }
            let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
            caixa.add_css_class("menu-itens");
            caixa.set_margin_top(6);
            caixa.set_margin_bottom(6);
            caixa.set_margin_start(6);
            caixa.set_margin_end(6);
            for nivel in niveis {
                let linha = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
                let marca = gtk4::Label::new(Some(if nivel == atual { "✓" } else { " " }));
                marca.set_width_chars(1);
                linha.append(&marca);
                let nome = gtk4::Label::new(Some(&format!("{nivel}%")));
                nome.set_xalign(0.0);
                nome.set_hexpand(true);
                linha.append(&nome);
                let botao = gtk4::Button::new();
                botao.set_child(Some(&linha));
                botao.add_css_class("flat");
                let app3 = app2.clone();
                let widgets3 = widgets2.clone();
                let popover3 = popover2.clone();
                botao.connect_clicked(move |_| {
                    popover3.popdown();
                    definir_zoom(&app3, &widgets3, nivel as f64 / 100.0);
                });
                caixa.append(&botao);
            }
            popover2.set_child(Some(&caixa));
        });
        widgets.rotulo_zoom.set_popover(Some(&popover));
    }
    // Atalhos.
    {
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
            let digitando = widgets2.entrada.has_focus()
                || widgets2.texto.has_focus()
                || app.borrow().editando_bloco
                || app.borrow().editando_campo;
            if ctrl {
                match tecla {
                    gtk4::gdk::Key::c if !digitando => copiar_atual(&app, &widgets2),
                    gtk4::gdk::Key::z if shift => refazer(&app, &widgets2),
                    gtk4::gdk::Key::z => desfazer(&app, &widgets2),
                    gtk4::gdk::Key::y => refazer(&app, &widgets2),
                    gtk4::gdk::Key::o => escolher_abrir(&app, &widgets2),
                    gtk4::gdk::Key::q => widgets2.janela.close(),
                    // Shift+S antes do S puro: Ctrl+Shift+S é
                    // salvar no original, não salvar cópia.
                    gtk4::gdk::Key::s if shift => escolher_salvar_original(&app, &widgets2),
                    gtk4::gdk::Key::s => escolher_salvar(&app, &widgets2),
                    gtk4::gdk::Key::plus | gtk4::gdk::Key::equal => {
                        mudar_zoom(&app, &widgets2, 0.05)
                    }
                    gtk4::gdk::Key::minus => mudar_zoom(&app, &widgets2, -0.05),
                    gtk4::gdk::Key::_0 => {
                        definir_zoom(&app, &widgets2, 1.0);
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
                    drop(a);
                    atualizar(&app, &widgets2);
                    return gtk4::glib::Propagation::Stop;
                }
            }
            if tecla == gtk4::gdk::Key::space && !digitando {
                app.borrow_mut().espaco = true;
                widgets2.area.set_cursor_from_name(Some("grab"));
                return gtk4::glib::Propagation::Stop;
            }
            match tecla {
                gtk4::gdk::Key::F9 => {
                    alternar_lateral(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Return | gtk4::gdk::Key::KP_Enter
                    if app.borrow().cortando.is_some() =>
                {
                    super::super::acoes::confirmar_corte(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Escape
                    if app.borrow().inserindo_caixa_texto
                        || app.borrow().inserindo_forma.is_some() =>
                {
                    super::super::acoes::cancelar_inserir_caixa_texto(&app, &widgets2);
                    super::super::acoes::cancelar_inserir_forma(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Escape if app.borrow().cortando.is_some() => {
                    super::super::acoes::cancelar_corte(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Escape => {
                    flush_editor(&app, &widgets2);
                    {
                        let mut a = app.borrow_mut();
                        a.selecao = Selecao::Nenhuma;
                        a.selecao_area = None;
                    }
                    atualizar(&app, &widgets2);
                    widgets2.area.grab_focus();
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
                super::super::acoes::cancelar_inserir_caixa_texto(&app, &widgets2);
                super::super::acoes::cancelar_inserir_forma(&app, &widgets2);
                return gtk4::glib::Propagation::Stop;
            }
            if app.borrow().cortando.is_none() {
                return gtk4::glib::Propagation::Proceed;
            }
            match tecla {
                gtk4::gdk::Key::Return | gtk4::gdk::Key::KP_Enter => {
                    super::super::acoes::confirmar_corte(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                gtk4::gdk::Key::Escape => {
                    super::super::acoes::cancelar_corte(&app, &widgets2);
                    gtk4::glib::Propagation::Stop
                }
                _ => gtk4::glib::Propagation::Proceed,
            }
        });
        widgets.janela.add_controller(teclas_corte);
    }
}
