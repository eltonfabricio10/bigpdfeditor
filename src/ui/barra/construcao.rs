//! Parte de `barra.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::icones;
use super::*;
use bigpdfeditor::idioma::{Textos, preencher};
use bigpdfeditor::modelo::{Alinhamento, Cor, Familia, Formatacao, Retangulo, TipoForma};
use gtk4::prelude::*;
use std::rc::Rc;

impl Barra {
    pub fn new(textos: &Textos, ao_agir: Rc<dyn Fn(AcaoBarra)>) -> Rc<Barra> {
        // Respiro consistente: título, abas e grupos sem texto
        // colado; botão com largura natural, sem esticar.
        let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
        caixa.add_css_class("painel-lateral");
        caixa.set_size_request(200, -1);

        let titulo = gtk4::Label::new(Some(textos.documento));
        titulo.add_css_class("title-4");
        titulo.set_xalign(0.0);
        caixa.append(&titulo);

        // Abas de grupo dentro do contexto (Geometria, Cor...):
        // o contexto troca sozinho pelo clique, como sempre; a
        // aba organiza as opções daquele contexto.
        // Todas no topo, na horizontal, logo abaixo do título
        // do contexto; a ativa destacada, conteúdo troca
        // embaixo (montar_abas monta a faixa).
        let faixa_abas = gtk4::Box::new(gtk4::Orientation::Horizontal, 2);
        faixa_abas.add_css_class("faixa-abas");
        caixa.append(&faixa_abas);
        let area_aba = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        caixa.append(&area_aba);
        let mut conteudos_aba = Vec::new();
        let mut cabecalhos = Vec::new();
        for _ in 0..5 {
            conteudos_aba.push(gtk4::Box::new(gtk4::Orientation::Vertical, 16));
            let cabecalho = gtk4::Button::new();
            cabecalho.add_css_class("aba-grupo");
            // As abas dividem a largura por igual; nome
            // longo encurta com reticências na largura mínima
            // (nome inteiro no tooltip, montar_abas).
            cabecalho.set_hexpand(true);
            cabecalhos.push(cabecalho);
        }

        pub(super) fn grupo() -> gtk4::Box {
            gtk4::Box::new(gtk4::Orientation::Vertical, 12)
        }
        pub(super) fn sem_esticar<W: IsA<gtk4::Widget>>(widget: &W) {
            widget.set_halign(gtk4::Align::Start);
        }

        // --- Fonte (campo e parágrafo) ---
        let grupo_fonte = grupo();
        let rotulo_fonte = etiqueta(textos.fonte);
        grupo_fonte.append(&rotulo_fonte);
        // Lista real do sistema entra no primeiro mostrar
        // (Pango/fontconfig, uma vez só), com busca: em máquina
        // com centenas de fontes, rolar sem buscar não serve.
        let fonte = gtk4::DropDown::new(None::<gtk4::StringList>, None::<gtk4::Expression>);
        fonte.set_enable_search(true);
        // Sem a expressão, a busca digita mas não filtra.
        fonte.set_expression(Some(gtk4::PropertyExpression::new(
            gtk4::StringObject::static_type(),
            None::<gtk4::Expression>,
            "string",
        )));
        fonte.set_tooltip_text(Some(textos.fonte));
        sem_esticar(&fonte);
        grupo_fonte.append(&fonte);
        let rotulo_fonte_original = etiqueta("");
        rotulo_fonte_original.add_css_class("dim-label");
        rotulo_fonte_original.set_wrap(false);
        rotulo_fonte_original.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        rotulo_fonte_original.set_max_width_chars(24);
        grupo_fonte.append(&rotulo_fonte_original);

        // Tamanho nomeado, −/+ sem lupa (lupa é zoom, na barra
        // de cima): o "11" solto era lido como zoom.
        let rotulo_tamanho = etiqueta(textos.tamanho_padrao_rotulo);
        rotulo_tamanho.set_margin_top(6);
        grupo_fonte.append(&rotulo_tamanho);
        let linha_tamanho = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let menor = icones::botao("minus", textos.diminuir_fonte);
        let tamanho = gtk4::Label::new(Some("11"));
        tamanho.set_width_chars(4);
        tamanho.set_xalign(0.5);
        tamanho.set_tooltip_text(Some(textos.tamanho_padrao_rotulo));
        let maior = icones::botao("plus", textos.aumentar_fonte);
        linha_tamanho.append(&menor);
        linha_tamanho.append(&tamanho);
        linha_tamanho.append(&maior);
        grupo_fonte.append(&linha_tamanho);

        let linha_estilo = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        linha_estilo.set_margin_top(6);
        let negrito = botao_alternar("bold", textos.negrito);
        let italico = botao_alternar("italic", textos.italico);
        let sublinhado = botao_alternar("underline", textos.sublinhado);
        linha_estilo.append(&negrito);
        linha_estilo.append(&italico);
        linha_estilo.append(&sublinhado);
        grupo_fonte.append(&linha_estilo);

        let linha_alinhamento = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let alinhamentos = [
            botao_alternar("align-left", textos.alinhar_esquerda),
            botao_alternar("align-center", textos.centralizar),
            botao_alternar("align-right", textos.alinhar_direita),
            botao_alternar("align-left-justified", textos.justificar),
        ];
        for (i, botao) in alinhamentos.iter().enumerate() {
            if i > 0 {
                botao.set_group(Some(&alinhamentos[0]));
            }
            linha_alinhamento.append(botao);
        }
        grupo_fonte.append(&linha_alinhamento);

        // --- Cor (campo e parágrafo) ---
        let grupo_cor = grupo();
        let rotulo_cor = etiqueta(textos.cor_padrao_rotulo);
        grupo_cor.append(&rotulo_cor);
        let linha_cores = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        linha_cores.append(&icones::imagem("palette", 16));
        let mut cores = Vec::new();
        for (nome, cor) in [
            (textos.preto, Cor::PRETO),
            (textos.azul_caneta, Cor::AZUL_CANETA),
            (
                textos.vermelho,
                Cor {
                    r: 0.8,
                    g: 0.1,
                    b: 0.1,
                },
            ),
            (
                textos.verde,
                Cor {
                    r: 0.1,
                    g: 0.5,
                    b: 0.2,
                },
            ),
        ] {
            let botao = gtk4::Button::new();
            botao.set_tooltip_text(Some(nome));
            botao.add_css_class("flat");
            let classe = format!("amostra-{}", cor.para_hex().trim_start_matches('#'));
            botao.add_css_class(&classe);
            botao.set_size_request(20, 20);
            botao.set_valign(gtk4::Align::Center);
            let provedor = gtk4::CssProvider::new();
            provedor.load_from_data(&format!(
                ".{classe} {{ background: {}; border-radius: 50%; min-width: 16px; min-height: 16px; border: none; padding: 0; }}",
                cor.para_hex()
            ));
            if let Some(tela) = gtk4::gdk::Display::default() {
                gtk4::style_context_add_provider_for_display(
                    &tela,
                    &provedor,
                    gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
                );
            }
            let agir = ao_agir.clone();
            botao.connect_clicked(move |_| agir(AcaoBarra::Cor(cor)));
            linha_cores.append(&botao);
            cores.push(botao);
        }
        let outra_cor = gtk4::ColorDialogButton::new(Some(gtk4::ColorDialog::new()));
        outra_cor.set_tooltip_text(Some(textos.outra_cor));
        linha_cores.append(&outra_cor);
        grupo_cor.append(&linha_cores);

        // --- Parágrafo: espaçamento e recuo ---
        let grupo_paragrafo = grupo();
        let rotulo_espacamento = etiqueta(textos.espacamento_linhas);
        grupo_paragrafo.append(&rotulo_espacamento);
        let espacamento = gtk4::DropDown::from_strings(&["1", "1,15", "1,5", "2"]);
        espacamento.set_tooltip_text(Some(textos.espacamento_linhas));
        sem_esticar(&espacamento);
        grupo_paragrafo.append(&espacamento);
        let recuo = gtk4::CheckButton::with_label(textos.recuo_primeira_linha);
        sem_esticar(&recuo);
        grupo_paragrafo.append(&recuo);
        let botao_apagar_bloco = botao_nomeado("trash", textos.apagar_bloco);
        grupo_paragrafo.append(&botao_apagar_bloco);

        // --- Dados (preencher) ---
        // Data e Assinatura moram na barra de cima, não aqui.
        let grupo_dados = grupo();
        let aplicar_todos = gtk4::Button::with_label(textos.aplicar_todos);
        aplicar_todos.set_tooltip_text(Some(textos.aplicar_todos_dica));
        sem_esticar(&aplicar_todos);
        grupo_dados.append(&aplicar_todos);
        let botao_dado = gtk4::Button::new();
        botao_dado.add_css_class("suggested-action");
        sem_esticar(&botao_dado);
        grupo_dados.append(&botao_dado);
        let rotulo_dados = etiqueta(textos.dados_guardados);
        rotulo_dados.set_margin_top(6);
        grupo_dados.append(&rotulo_dados);
        let mut botoes_dados = Vec::new();
        for _ in 0..4 {
            let botao = botao_nomeado("forms", "");
            grupo_dados.append(&botao);
            botoes_dados.push(botao);
        }
        let botao_excluir_preenchimento = botao_nomeado("trash", textos.excluir_preenchimento);
        grupo_dados.append(&botao_excluir_preenchimento);

        // --- Imagem: geometria ---
        let grupo_geometria = grupo();
        let botao_girar_esq = botao_nomeado("rotate", textos.girar_esquerda);
        let botao_girar_dir = botao_nomeado("rotate-clockwise", textos.girar_direita);
        let rotulo_largura_cm = etiqueta(textos.largura_cm);
        rotulo_largura_cm.set_margin_top(6);
        let largura_cm = gtk4::SpinButton::with_range(0.1, 200.0, 0.1);
        largura_cm.set_digits(1);
        sem_esticar(&largura_cm);
        let rotulo_altura_cm = etiqueta(textos.altura_cm);
        let altura_cm = gtk4::SpinButton::with_range(0.1, 200.0, 0.1);
        altura_cm.set_digits(1);
        sem_esticar(&altura_cm);
        let manter_proporcao = gtk4::CheckButton::with_label(textos.manter_proporcao);
        manter_proporcao.set_active(true);
        sem_esticar(&manter_proporcao);
        let botao_cortar = botao_nomeado("photo", textos.cortar_imagem);
        let botao_confirmar_corte = botao_nomeado("photo", textos.confirmar_corte);
        let botao_cancelar_corte = botao_nomeado("x", textos.cancelar_corte);
        let rotulo_pos_x = etiqueta(textos.posicao_x_cm);
        rotulo_pos_x.set_margin_top(6);
        let pos_x_cm = gtk4::SpinButton::with_range(0.0, 100.0, 0.1);
        pos_x_cm.set_digits(1);
        sem_esticar(&pos_x_cm);
        let rotulo_pos_y = etiqueta(textos.posicao_y_cm);
        let pos_y_cm = gtk4::SpinButton::with_range(0.0, 100.0, 0.1);
        pos_y_cm.set_digits(1);
        sem_esticar(&pos_y_cm);
        let botao_substituir = botao_nomeado("photo", textos.substituir_imagem);
        let botao_apagar = botao_nomeado("x", textos.apagar_imagem);
        for widget in [
            botao_girar_esq.clone().upcast::<gtk4::Widget>(),
            botao_girar_dir.clone().upcast(),
            rotulo_largura_cm.clone().upcast(),
            largura_cm.clone().upcast(),
            rotulo_altura_cm.clone().upcast(),
            altura_cm.clone().upcast(),
            manter_proporcao.clone().upcast(),
            rotulo_pos_x.clone().upcast(),
            pos_x_cm.clone().upcast(),
            rotulo_pos_y.clone().upcast(),
            pos_y_cm.clone().upcast(),
            botao_substituir.clone().upcast(),
            botao_apagar.clone().upcast(),
        ] {
            grupo_geometria.append(&widget);
        }

        // --- Imagem: cor e efeitos ---
        let grupo_cor_imagem = grupo();
        let grupo_efeitos = grupo();
        let mut rotulos_ajustes = Vec::new();
        let mut ajustes = Vec::new();
        for (indice, (rotulo, minimo, maximo, valor)) in [
            (textos.brilho, -100.0, 100.0, 0.0),
            (textos.contraste, -100.0, 100.0, 0.0),
            (textos.saturacao, 0.0, 200.0, 100.0),
            (textos.transparencia, 0.0, 100.0, 0.0),
            (textos.sombra, 0.0, 100.0, 0.0),
            (textos.sombra_distancia, 0.0, 40.0, 8.0),
            (textos.sombra_direcao, 0.0, 360.0, 45.0),
            (textos.sombra_suavidade, 0.0, 100.0, 0.0),
        ]
        .into_iter()
        .enumerate()
        {
            let etiqueta_ajuste = etiqueta(rotulo);
            if indice > 0 && indice != 4 {
                etiqueta_ajuste.set_margin_top(6);
            }
            rotulos_ajustes.push(etiqueta_ajuste);
            let escala =
                gtk4::Scale::with_range(gtk4::Orientation::Horizontal, minimo, maximo, 1.0);
            escala.set_value(valor);
            escala.set_draw_value(true);
            escala.set_value_pos(gtk4::PositionType::Right);
            escala.set_hexpand(true);
            ajustes.push(escala);
        }
        for indice in 0..4 {
            grupo_cor_imagem.append(&rotulos_ajustes[indice]);
            grupo_cor_imagem.append(&ajustes[indice]);
        }
        for indice in 4..8 {
            grupo_efeitos.append(&rotulos_ajustes[indice]);
            grupo_efeitos.append(&ajustes[indice]);
        }
        let preto_branco = gtk4::CheckButton::with_label(textos.preto_branco);
        sem_esticar(&preto_branco);
        grupo_cor_imagem.append(&preto_branco);
        let botao_voltar_original = botao_nomeado("arrow-back-up", textos.voltar_original);
        grupo_cor_imagem.append(&botao_voltar_original);

        // --- Imagem: propriedades ---
        let grupo_propriedades = grupo();
        let rotulo_propriedades = etiqueta(textos.propriedades);
        grupo_propriedades.append(&rotulo_propriedades);
        let propriedades = etiqueta("");
        propriedades.add_css_class("dim-label");
        propriedades.set_wrap(true);
        grupo_propriedades.append(&propriedades);

        // --- Imagem: corte (aba própria) ---
        // Dimensões novas ao vivo + Confirmar/Cancelar
        // nomeados; entrar pelo botão, sair confirmando ou
        // cancelando (Enter/Esc continuam valendo).
        let grupo_corte = grupo();
        let dimensoes_corte = etiqueta("");
        dimensoes_corte.set_wrap(true);
        grupo_corte.append(&dimensoes_corte);
        grupo_corte.append(&botao_cortar);
        grupo_corte.append(&botao_confirmar_corte);
        grupo_corte.append(&botao_cancelar_corte);

        // --- Documento: página e layout ---
        let grupo_pagina = grupo();
        let botao_inserir_caixa_texto = botao_nomeado("cursor-text", textos.inserir_caixa_texto);
        let botao_inserir_imagem = botao_nomeado("photo", textos.inserir_imagem);
        let botao_girar_pagina = botao_nomeado("rotate-clockwise", textos.girar_pagina);
        let botao_inserir_pagina = botao_nomeado("files", textos.inserir_pagina_branco);
        let botao_apagar_pagina = botao_nomeado("file-minus", textos.apagar_pagina);
        let botao_duplicar_pagina = botao_nomeado("copy-plus", textos.duplicar_pagina);
        grupo_pagina.append(&botao_inserir_caixa_texto);
        grupo_pagina.append(&botao_inserir_imagem);
        grupo_pagina.append(&botao_girar_pagina);
        grupo_pagina.append(&botao_inserir_pagina);
        grupo_pagina.append(&botao_duplicar_pagina);
        grupo_pagina.append(&botao_apagar_pagina);
        let rotulo_formas = etiqueta(textos.inserir_forma);
        grupo_pagina.append(&rotulo_formas);
        let mut botoes_formas = Vec::new();
        for (icone, rotulo) in [
            ("square", textos.retangulo),
            ("circle", textos.elipse),
            ("line", textos.linha_forma),
            ("arrow-narrow-right", textos.seta),
            ("triangle", textos.triangulo),
        ] {
            let botao = botao_nomeado(icone, rotulo);
            grupo_pagina.append(&botao);
            botoes_formas.push(botao);
        }
        // --- Forma selecionada: preenchimento, espessura, apagar
        // (cor da borda usa o grupo Cor, aba própria) ---
        let grupo_forma = grupo();
        let rotulo_preenchimento = etiqueta(textos.preenchimento);
        grupo_forma.append(&rotulo_preenchimento);
        let linha_preenchimento = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let preenchimento_ligado = gtk4::CheckButton::with_label(textos.preenchimento);
        linha_preenchimento.append(&preenchimento_ligado);
        let cor_preenchimento = gtk4::ColorDialogButton::new(Some(gtk4::ColorDialog::new()));
        cor_preenchimento.set_tooltip_text(Some(textos.preenchimento));
        linha_preenchimento.append(&cor_preenchimento);
        grupo_forma.append(&linha_preenchimento);
        let rotulo_espessura = etiqueta(textos.espessura_borda);
        grupo_forma.append(&rotulo_espessura);
        let espessura_forma = gtk4::SpinButton::with_range(0.5, 12.0, 0.5);
        espessura_forma.set_digits(1);
        espessura_forma.set_value(2.0);
        sem_esticar(&espessura_forma);
        grupo_forma.append(&espessura_forma);
        let botao_apagar_forma = botao_nomeado("trash", textos.apagar_forma);
        grupo_forma.append(&botao_apagar_forma);
        let mut botoes_selecao = Vec::new();
        for (icone, rotulo) in [
            ("copy", textos.copiar),
            ("trash", textos.apagar_selecionados),
            ("x", textos.limpar_selecao),
        ] {
            let botao = botao_nomeado(icone, rotulo);
            botao.set_visible(false);
            grupo_pagina.append(&botao);
            botoes_selecao.push(botao);
        }

        let grupo_layout = grupo();
        let rotulo_layout = etiqueta(textos.layout_pagina);
        grupo_layout.append(&rotulo_layout);
        let mut rotulos_margens = Vec::new();
        let mut margens_cm = Vec::new();
        for (indice, rotulo) in [
            textos.margem_superior_cm,
            textos.margem_inferior_cm,
            textos.margem_esquerda_cm,
            textos.margem_direita_cm,
        ]
        .into_iter()
        .enumerate()
        {
            let etiqueta_margem = etiqueta(rotulo);
            if indice > 0 {
                etiqueta_margem.set_margin_top(6);
            }
            grupo_layout.append(&etiqueta_margem);
            rotulos_margens.push(etiqueta_margem);
            let spin = gtk4::SpinButton::with_range(0.0, 10.0, 0.1);
            spin.set_digits(1);
            spin.set_value(2.0);
            sem_esticar(&spin);
            grupo_layout.append(&spin);
            margens_cm.push(spin);
        }

        // --- Posição: alinhar na folha (imagem e parágrafo) ---
        let grupo_posicao = grupo();
        let rotulo_alinhar_folha = etiqueta(textos.alinhar_na_folha);
        grupo_posicao.append(&rotulo_alinhar_folha);
        let mut botoes_alinhar = Vec::new();
        for (icone, rotulo) in [
            ("align-center", textos.centro_horizontal),
            ("align-center", textos.centro_vertical),
            ("align-left", textos.margem_esquerda),
            ("align-right", textos.margem_direita),
            ("align-left", textos.topo_folha),
            ("align-left", textos.base_folha),
        ] {
            let botao = botao_nomeado(icone, rotulo);
            grupo_posicao.append(&botao);
            botoes_alinhar.push(botao);
        }

        let barra = Rc::new(Barra {
            caixa,
            titulo,
            faixa_abas,
            area_aba,
            cabecalhos,
            aba_atual: std::cell::Cell::new(0),
            grupo_fonte,
            grupo_cor,
            grupo_dados,
            grupo_paragrafo,
            grupo_geometria,
            grupo_cor_imagem,
            grupo_efeitos,
            grupo_propriedades,
            grupo_corte,
            grupo_pagina,
            grupo_layout,
            grupo_posicao,
            grupo_forma,
            conteudos_aba,
            contexto_atual: std::cell::Cell::new(None),
            abas_lembradas: std::cell::Cell::new([0; 6]),
            rotulo_alinhar_folha,
            botoes_alinhar,
            rotulo_layout,
            rotulos_margens,
            margens_cm,
            fonte,
            rotulo_fonte,
            rotulo_fonte_original,
            fonte_detectada: std::cell::RefCell::new(None),
            familia_detectada: std::cell::Cell::new(Familia::SemSerifa),
            fontes_sistema: std::cell::RefCell::new(None),
            rotulo_tamanho,
            menor,
            maior,
            rotulo_cor,
            cores,
            outra_cor,
            tamanho,
            negrito,
            italico,
            sublinhado,
            alinhamentos,
            aplicar_todos,
            botao_dado,
            rotulo_dados,
            botoes_dados,
            botao_excluir_preenchimento,
            botao_apagar_bloco,
            rotulo_espacamento,
            espacamento,
            recuo,
            botao_inserir_imagem,
            botao_inserir_caixa_texto,
            botao_substituir,
            botao_apagar,
            botao_girar_esq,
            botao_girar_dir,
            rotulo_largura_cm,
            largura_cm,
            rotulo_altura_cm,
            altura_cm,
            manter_proporcao,
            botao_cortar,
            botao_confirmar_corte,
            botao_cancelar_corte,
            dimensoes_corte,
            rotulos_ajustes,
            ajustes,
            preto_branco,
            botao_voltar_original,
            rotulo_propriedades,
            propriedades,
            rotulo_pos_x,
            pos_x_cm,
            rotulo_pos_y,
            pos_y_cm,
            botao_girar_pagina,
            botao_apagar_pagina,
            botao_inserir_pagina,
            botao_duplicar_pagina,
            botoes_selecao,
            botoes_formas,
            rotulo_preenchimento,
            preenchimento_ligado,
            cor_preenchimento,
            rotulo_espessura,
            espessura_forma,
            botao_apagar_forma,
            atualizando: std::cell::Cell::new(false),
        });

        // Campo em cm: digitar "5,5" ou "5.5" e Enter aplica
        // na hora (sem isso o spin descartava o texto e
        // parecia que cm não fazia nada).
        fn ligar_spin_cm<F: Fn(f64) + 'static>(spin: &gtk4::SpinButton, ao_mudar: F) {
            spin.connect_input(|spin| {
                let texto = spin.text().replace(',', ".");
                Some(texto.trim().parse::<f64>().map_err(|_| ()))
            });
            spin.connect_value_changed(move |spin| ao_mudar(spin.value()));
        }
        // Ligações (ignoram mudanças feitas por `mostrar`).
        for (i, cabecalho) in barra.cabecalhos.iter().enumerate() {
            let barra2 = barra.clone();
            let agir_aba = ao_agir.clone();
            cabecalho.connect_clicked(move |_| {
                if barra2.atualizando.get() || barra2.aba_atual.get() == i {
                    return;
                }
                barra2.trazer_aba(i);
                if let Some(contexto) = barra2.contexto_atual.get() {
                    let mut lembradas = barra2.abas_lembradas.get();
                    lembradas[Barra::indice_contexto(contexto)] = i;
                    barra2.abas_lembradas.set(lembradas);
                }
                agir_aba(AcaoBarra::AbaMudou);
            });
        }
        {
            let barra = barra.clone();
            let agir = ao_agir.clone();
            let fonte_widget = barra.fonte.clone();
            fonte_widget.connect_selected_notify(move |fonte| {
                if barra.atualizando.get() {
                    return;
                }
                // 0 = fonte detectada do PDF (voltar é um
                // clique); depois as fontes reais do sistema,
                // escolhidas pelo nome.
                let indice = fonte.selected() as usize;
                let desloc = usize::from(barra.fonte_detectada.borrow().is_some());
                if desloc == 1 && indice == 0 {
                    agir(AcaoBarra::Fonte(barra.familia_detectada.get(), None));
                    return;
                }
                let escolhida = barra
                    .fontes_sistema
                    .borrow()
                    .as_ref()
                    .and_then(|lista| lista.get(indice - desloc).cloned());
                if let Some((nome, mono)) = escolhida {
                    let familia = if mono {
                        Familia::Mono
                    } else {
                        bigpdfeditor::fonte::inferir_estilo(&nome).0
                    };
                    agir(AcaoBarra::Fonte(familia, Some(nome)));
                }
            });
        }
        {
            let agir = ao_agir.clone();
            barra
                .menor
                .connect_clicked(move |_| agir(AcaoBarra::Tamanho(-1.0)));
            let agir = ao_agir.clone();
            barra
                .maior
                .connect_clicked(move |_| agir(AcaoBarra::Tamanho(1.0)));
        }
        {
            let agir = ao_agir.clone();
            let barra2 = barra.clone();
            barra.outra_cor.connect_rgba_notify(move |botao| {
                if barra2.atualizando.get() {
                    return;
                }
                let rgba = botao.rgba();
                agir(AcaoBarra::Cor(Cor {
                    r: rgba.red() as f64,
                    g: rgba.green() as f64,
                    b: rgba.blue() as f64,
                }));
            });
        }
        for (botao, acao) in [
            (barra.negrito.clone(), AcaoBarra::Negrito),
            (barra.italico.clone(), AcaoBarra::Italico),
            (barra.sublinhado.clone(), AcaoBarra::Sublinhado),
        ] {
            let barra = barra.clone();
            let agir = ao_agir.clone();
            botao.connect_toggled(move |_| {
                if !barra.atualizando.get() {
                    agir(acao.clone());
                }
            });
        }
        let valores = [
            Alinhamento::Esquerda,
            Alinhamento::Centro,
            Alinhamento::Direita,
            Alinhamento::Justificado,
        ];
        for (botao, valor) in barra.alinhamentos.clone().iter().zip(valores) {
            let barra = barra.clone();
            let agir = ao_agir.clone();
            botao.connect_toggled(move |botao| {
                if !barra.atualizando.get() && botao.is_active() {
                    agir(AcaoBarra::Alinhamento(valor));
                }
            });
        }
        {
            let barra = barra.clone();
            let agir = ao_agir.clone();
            barra
                .espacamento
                .clone()
                .connect_selected_notify(move |drop| {
                    if barra.atualizando.get() {
                        return;
                    }
                    let valor = ESPACAMENTOS
                        .get(drop.selected() as usize)
                        .copied()
                        .unwrap_or(1.0);
                    agir(AcaoBarra::Espacamento(valor));
                });
        }
        {
            let barra = barra.clone();
            let agir = ao_agir.clone();
            barra.recuo.clone().connect_toggled(move |botao| {
                if !barra.atualizando.get() {
                    agir(AcaoBarra::RecuoPrimeiraLinha(botao.is_active()));
                }
            });
        }
        {
            let barra = barra.clone();
            let agir = ao_agir.clone();
            barra
                .manter_proporcao
                .clone()
                .connect_toggled(move |botao| {
                    if !barra.atualizando.get() {
                        agir(AcaoBarra::ManterProporcao(botao.is_active()));
                    }
                });
        }
        for (spin, largura) in [
            (barra.largura_cm.clone(), true),
            (barra.altura_cm.clone(), false),
        ] {
            let barra = barra.clone();
            let agir = ao_agir.clone();
            ligar_spin_cm(&spin, move |valor| {
                if !barra.atualizando.get() {
                    agir(AcaoBarra::TamanhoImagemCm(largura, valor));
                }
            });
        }
        for (i, escala) in barra.ajustes.iter().enumerate() {
            let barra2 = barra.clone();
            let agir = ao_agir.clone();
            escala.connect_value_changed(move |escala| {
                if !barra2.atualizando.get() {
                    // Distância (pt) e direção (graus) vão
                    // crus; o resto é porcentagem.
                    let valor = match i {
                        5 | 6 => escala.value(),
                        _ => escala.value() / 100.0,
                    };
                    agir(AcaoBarra::AjusteImagem(i as u8, valor));
                }
            });
        }
        {
            let barra2 = barra.clone();
            let agir = ao_agir.clone();
            barra.preto_branco.clone().connect_toggled(move |botao| {
                if !barra2.atualizando.get() {
                    agir(AcaoBarra::PretoBranco(botao.is_active()));
                }
            });
        }
        for (spin, x) in [
            (barra.pos_x_cm.clone(), true),
            (barra.pos_y_cm.clone(), false),
        ] {
            let barra2 = barra.clone();
            let agir = ao_agir.clone();
            ligar_spin_cm(&spin, move |valor| {
                if !barra2.atualizando.get() {
                    agir(AcaoBarra::PosicaoImagemCm(x, valor));
                }
            });
        }
        for (botao, acao) in [
            (barra.aplicar_todos.clone(), AcaoBarra::AplicarEmTodos),
            (barra.botao_dado.clone(), AcaoBarra::DadoGuardado),
            (
                barra.botao_excluir_preenchimento.clone(),
                AcaoBarra::ExcluirPreenchimento,
            ),
            (barra.botao_apagar_bloco.clone(), AcaoBarra::ApagarBloco),
            (barra.botao_inserir_imagem.clone(), AcaoBarra::InserirImagem),
            (
                barra.botao_inserir_caixa_texto.clone(),
                AcaoBarra::InserirCaixaTexto,
            ),
            (barra.botao_substituir.clone(), AcaoBarra::SubstituirImagem),
            (barra.botao_apagar.clone(), AcaoBarra::ApagarImagem),
            (barra.botao_girar_esq.clone(), AcaoBarra::GirarImagem(-90)),
            (barra.botao_girar_dir.clone(), AcaoBarra::GirarImagem(90)),
            (barra.botao_cortar.clone(), AcaoBarra::CortarImagem),
            (
                barra.botao_confirmar_corte.clone(),
                AcaoBarra::ConfirmarCorte,
            ),
            (barra.botao_cancelar_corte.clone(), AcaoBarra::CancelarCorte),
            (
                barra.botao_voltar_original.clone(),
                AcaoBarra::VoltarOriginal,
            ),
            (barra.botao_girar_pagina.clone(), AcaoBarra::GirarPagina),
            (barra.botao_apagar_pagina.clone(), AcaoBarra::ApagarPagina),
            (
                barra.botao_inserir_pagina.clone(),
                AcaoBarra::InserirPaginaBranco,
            ),
            (
                barra.botao_duplicar_pagina.clone(),
                AcaoBarra::DuplicarPagina,
            ),
        ] {
            let agir = ao_agir.clone();
            botao.connect_clicked(move |_| agir(acao.clone()));
        }
        for (botao, acao) in barra.botoes_selecao.iter().cloned().zip([
            AcaoBarra::CopiarSelecao,
            AcaoBarra::ApagarSelecao,
            AcaoBarra::LimparSelecao,
        ]) {
            let agir = ao_agir.clone();
            botao.connect_clicked(move |_| agir(acao.clone()));
        }
        for (i, botao) in barra.botoes_alinhar.iter().enumerate() {
            let agir = ao_agir.clone();
            botao.connect_clicked(move |_| agir(AcaoBarra::AlinharFolha(i as u8)));
        }
        for (i, spin) in barra.margens_cm.iter().enumerate() {
            let barra2 = barra.clone();
            let agir = ao_agir.clone();
            ligar_spin_cm(spin, move |valor| {
                if !barra2.atualizando.get() {
                    agir(AcaoBarra::MargemCm(i as u8, valor));
                }
            });
        }
        for (botao, tipo) in barra.botoes_formas.iter().cloned().zip([
            TipoForma::Retangulo,
            TipoForma::Elipse,
            TipoForma::Linha,
            TipoForma::Seta,
            TipoForma::Triangulo,
        ]) {
            let agir = ao_agir.clone();
            botao.connect_clicked(move |_| agir(AcaoBarra::InserirForma(tipo)));
        }
        {
            let agir = ao_agir.clone();
            barra
                .botao_apagar_forma
                .connect_clicked(move |_| agir(AcaoBarra::ApagarForma));
            let barra2 = barra.clone();
            let agir = ao_agir.clone();
            barra.espessura_forma.connect_value_changed(move |spin| {
                if !barra2.atualizando.get() {
                    agir(AcaoBarra::EspessuraForma(spin.value()));
                }
            });
            let barra2 = barra.clone();
            let agir = ao_agir.clone();
            barra.preenchimento_ligado.connect_toggled(move |check| {
                if barra2.atualizando.get() {
                    return;
                }
                let cor = if check.is_active() {
                    let rgba = barra2.cor_preenchimento.rgba();
                    Some(Cor {
                        r: rgba.red() as f64,
                        g: rgba.green() as f64,
                        b: rgba.blue() as f64,
                    })
                } else {
                    None
                };
                agir(AcaoBarra::PreenchimentoForma(cor));
            });
            let barra2 = barra.clone();
            let agir = ao_agir.clone();
            barra.cor_preenchimento.connect_rgba_notify(move |botao| {
                if barra2.atualizando.get() || !barra2.preenchimento_ligado.is_active() {
                    return;
                }
                let rgba = botao.rgba();
                agir(AcaoBarra::PreenchimentoForma(Some(Cor {
                    r: rgba.red() as f64,
                    g: rgba.green() as f64,
                    b: rgba.blue() as f64,
                })));
            });
        }
        for (i, botao) in barra.botoes_dados.iter().enumerate() {
            let agir = ao_agir.clone();
            botao.connect_clicked(move |_| agir(AcaoBarra::DadoNomeado(i)));
        }
        barra
    }
}
