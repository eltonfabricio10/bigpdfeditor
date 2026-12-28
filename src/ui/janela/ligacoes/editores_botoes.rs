//! Parte de `ligacoes.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

pub(super) fn ligar_editores_botoes(app: &Compartilhado, widgets: &Tela, botoes: &Botoes) {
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
            // Aplicar também exige pode_preencher, não só
            // mostrar: permissão do PDF manda nos dois.
            if a.pode_preencher()
                && let Selecao::Campo(i) = a.selecao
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
    // Seleção dentro do editor muda a caixa atual do
    // painel na hora (opção de caixa selecionada reflete
    // o trecho, não só o bloco inteiro).
    {
        let app_sel = app.clone();
        let widgets_sel = widgets.clone();
        widgets
            .texto
            .buffer()
            .connect_notify_local(Some("selection-bound"), move |_, _| {
                if !widgets_sel.sincronizando.get() {
                    atualizar(&app_sel, &widgets_sel);
                }
            });
        // Campo de preencher sem notify de seleção:
        // atualizar no meio da digitação relia o valor
        // antigo do estado e apagava a letra recém-
        // digitada (arnês: telefone/declaração/ficha).
        // A caixa do campo inteiro atualiza ao trocar de
        // campo, pelo atualizar normal.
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
            // Visual imediato, sem esperar o debounce: a
            // moldura estica na mesma tecla (relato: atraso
            // entre digitar e a borda esticar). Texto vai pro
            // modelo já, com retrato só na primeira tecla da
            // rajada; o caminho pesado (aviso, painel) fica
            // no throttle abaixo.
            let primeira = pendente.borrow().is_none();
            {
                let (inicio, fim) = buffer.bounds();
                let texto = buffer.text(&inicio, &fim, false).to_string();
                let mut a = app.borrow_mut();
                if a.editando_bloco
                    && let Selecao::Bloco(i) = a.selecao
                    && let Some(bloco) = a.estado.blocos.get(i)
                {
                    let texto = modelo_do_buffer(&widgets2, i, bloco, &texto);
                    if bloco.texto != texto {
                        if primeira {
                            a.retrato();
                        }
                        if let Some(bloco) = a.estado.blocos.get_mut(i) {
                            bloco.texto = bigpdfeditor::modelo::aplicar_case_original(
                                &bloco.texto_original,
                                &texto,
                            );
                        }
                    }
                }
            }
            posicionar_editores(&app, &widgets2);
            widgets2.area.queue_draw();
            // Throttle, não debounce que reinicia: segurando
            // a tecla (muitos 9), reiniciar a cada tecla
            // adiava pra sempre. Com um disparo pendente,
            // ele lê o texto mais novo quando cair.
            if pendente.borrow().is_some() {
                return;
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
                        && let Some(bloco) = a.estado.blocos.get(i)
                    {
                        // Quebra dura da abertura é exibição:
                        // volta a espaço no modelo, senão a
                        // primeira tecla picava o parágrafo.
                        let texto = modelo_do_buffer(&widgets2, i, bloco, &texto);
                        if bloco.texto != texto {
                            a.retrato();
                            if let Some(bloco) = a.estado.blocos.get_mut(i) {
                                bloco.texto = bigpdfeditor::modelo::aplicar_case_original(
                                    &bloco.texto_original,
                                    &texto,
                                );
                            }
                        }
                    }
                    drop(a);
                    posicionar_editores(&app, &widgets2);
                    atualizar_aviso_sobreposicao(&app, &widgets2);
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
            let total = app.borrow().total_paginas() as i64;
            match entrada.text().trim().parse::<i64>() {
                Ok(numero) if (1..=total).contains(&numero) => {
                    ir_para_pagina(&app, &widgets2, numero - 1);
                }
                _ => {
                    atualizar(&app, &widgets2);
                    status(&widgets2, app.borrow().textos().pagina_invalida);
                    return;
                }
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
        // Bico triangular apontando pro botão (preferência de produto).
        super::super::super::icones::com_bico(&popover);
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
            ligar_setas_menu(&caixa);
            // Ajustar à largura primeiro, depois os percentuais.
            {
                let textos = app2.borrow().textos();
                let linha = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
                let marca = gtk4::Label::new(Some(" "));
                marca.set_width_chars(1);
                linha.append(&marca);
                let nome = gtk4::Label::new(Some(textos.ajustar_largura));
                nome.set_xalign(0.0);
                nome.set_hexpand(true);
                linha.append(&nome);
                let dica = gtk4::Label::new(Some("Ctrl+2"));
                dica.add_css_class("dim-label");
                linha.append(&dica);
                let botao = gtk4::Button::new();
                botao.set_child(Some(&linha));
                botao.add_css_class("flat");
                let app3 = app2.clone();
                let widgets3 = widgets2.clone();
                let popover3 = popover2.clone();
                botao.connect_clicked(move |_| {
                    popover3.popdown();
                    ajustar_zoom_largura(&app3, &widgets3);
                });
                caixa.append(&botao);
                caixa.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
            }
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
            popover2.set_direction(if app2.borrow().idioma.direita_para_esquerda() {
                gtk4::TextDirection::Rtl
            } else {
                gtk4::TextDirection::Ltr
            });
            popover2.set_child(Some(&caixa));
        });
        widgets.rotulo_zoom.set_popover(Some(&popover));
    }
}
