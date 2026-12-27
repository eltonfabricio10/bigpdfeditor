//! Parte de `barra.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::icones;
use super::*;
use bigpdfeditor::idioma::{Textos, preencher};
use bigpdfeditor::modelo::{Alinhamento, Cor, Familia, Formatacao, Retangulo, TipoForma};
use gtk4::prelude::*;
use std::rc::Rc;

mod ligacoes;
use ligacoes::ligar_sinais;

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
        faixa_abas.set_accessible_role(gtk4::AccessibleRole::TabList);
        caixa.append(&faixa_abas);
        let area_aba = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        caixa.append(&area_aba);
        let mut conteudos_aba = Vec::new();
        let mut cabecalhos = Vec::new();
        for _ in 0..5 {
            let conteudo = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
            conteudo.set_accessible_role(gtk4::AccessibleRole::TabPanel);
            conteudos_aba.push(conteudo);
            let cabecalho = gtk4::Button::new();
            cabecalho.set_accessible_role(gtk4::AccessibleRole::Tab);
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
        icones::com_bico_dropdown(&fonte);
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

        // Caixa do texto (case): AA aa Aa Aa, rótulo curto
        // no botão e nome inteiro na dica.
        let linha_caixa = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        linha_caixa.set_margin_top(6);
        let botoes_caixa = [
            botao_caixa("AA", textos.caixa_maiusculas),
            botao_caixa("aa", textos.caixa_minusculas),
            botao_caixa("Aa", textos.caixa_frase),
            botao_caixa("Aa", textos.caixa_titulo),
        ];
        for botao in &botoes_caixa {
            linha_caixa.append(botao);
        }
        grupo_fonte.append(&linha_caixa);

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
        icones::com_bico_dropdown(&espacamento);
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
        // Caixinha vazia: sem isto a aba dela nascia vazia
        // (só o Excluir, escondido sem preenchimento).
        let botao_marcar_caixinha = botao_nomeado("forms", textos.marcar_caixinha);
        grupo_dados.append(&botao_marcar_caixinha);
        let botao_apagar_campo = botao_nomeado("trash", textos.apagar_campo);
        grupo_dados.append(&botao_apagar_campo);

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
        // Documento: só operação de página. Inserir caixa/
        // imagem/forma mora no menu Inserir e no clique
        // direito no ponto — repetir aqui era duplicação.
        let grupo_pagina = grupo();
        let botao_girar_pagina = botao_nomeado("rotate-clockwise", textos.girar_pagina);
        let botao_inserir_pagina = botao_nomeado("files", textos.inserir_pagina_branco);
        let botao_apagar_pagina = botao_nomeado("file-minus", textos.apagar_pagina);
        let botao_duplicar_pagina = botao_nomeado("copy-plus", textos.duplicar_pagina);
        grupo_pagina.append(&botao_girar_pagina);
        grupo_pagina.append(&botao_inserir_pagina);
        grupo_pagina.append(&botao_duplicar_pagina);
        grupo_pagina.append(&botao_apagar_pagina);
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
            ("layout-align-center", textos.centro_horizontal),
            ("layout-align-middle", textos.centro_vertical),
            ("layout-align-left", textos.margem_esquerda),
            ("layout-align-right", textos.margem_direita),
            ("layout-align-top", textos.topo_folha),
            ("layout-align-bottom", textos.base_folha),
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
            abas_lembradas: std::cell::Cell::new([0; 7]),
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
            botoes_caixa,
            alinhamentos,
            aplicar_todos,
            botao_dado,
            rotulo_dados,
            botoes_dados,
            botao_excluir_preenchimento,
            botao_marcar_caixinha,
            botao_apagar_campo,
            botao_apagar_bloco,
            rotulo_espacamento,
            espacamento,
            recuo,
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
            rotulo_preenchimento,
            preenchimento_ligado,
            cor_preenchimento,
            rotulo_espessura,
            espessura_forma,
            botao_apagar_forma,
            atualizando: std::cell::Cell::new(false),
        });

        ligar_sinais(&barra, &ao_agir);
        barra
    }
}
