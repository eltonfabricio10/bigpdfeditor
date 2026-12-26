//! Parte de `ligacoes.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

pub(super) fn ligar_menu(app: &Compartilhado, widgets: &Tela) {
    // Ações do menu agrupado (Arquivo|Editar|Inserir|Página|
    // Ver|Programa): cada recurso com nome, sem botão
    // só-ícone pra adivinhar. Habilitação pelo contexto fica
    // em `atualizar`, via `widgets.acoes_menu`.
    {
        let grupo = gtk4::gio::SimpleActionGroup::new();
        let acoes: [(&str, AcaoJanela); 32] = [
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
            ("colar", colar_area_transferencia),
            ("apagar-selecao", apagar_atual),
            ("apagar-campo", apagar_campo),
            ("inserir-caixa-texto", inserir_caixa_texto),
            ("inserir-imagem", escolher_imagem),
            ("pagina-branco", inserir_pagina_branco),
            ("girar-pagina", girar_pagina),
            ("duplicar-pagina", duplicar_pagina),
            ("apagar-pagina", apagar_pagina),
            ("margens", mostrar_margens),
            ("zoom-mais", |app, widgets| mudar_zoom(app, widgets, 0.05)),
            ("zoom-menos", |app, widgets| mudar_zoom(app, widgets, -0.05)),
            ("zoom-100", |app, widgets| {
                definir_zoom(app, widgets, 1.0);
            }),
            ("zoom-largura", ajustar_zoom_largura),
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
}
