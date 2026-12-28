//! Configurações do programa, separadas do salvamento.

#![allow(unused_imports)]
use super::super::janela::{
    Compartilhado, Selecao, Tela, VistaDocumento, atualizar, detectar_pagina, flush_editor,
    recarregar_documento, retraduzir, status,
};
use super::*;
use bigpdfeditor::cifrado::{ErroCifrado, EscolhaProtecao, ProtecaoAplicada};
use bigpdfeditor::idioma::{TODOS, preencher};
use bigpdfeditor::modelo::{alinhar_na_folha as alinhar_na_folha_modelo, *};
use bigpdfeditor::pdf_copia::{ErroSalvar, OpcoesSalvar};
use bigpdfeditor::salvamento::{self, AvisoSalvar};
use bigpdfeditor::{assinatura, data};
use gtk4::prelude::*;
use std::path::PathBuf;

// Configurações do programa (não do documento): Meus dados,
// Padrões e Programa. Acessível com ou sem PDF aberto.
// ---------------------------------------------------------------------

pub(in super::super) fn abrir_configuracoes(app: &Compartilhado, widgets: &Tela) {
    let (config, textos) = {
        let a = app.borrow();
        (a.config.clone(), a.textos())
    };
    let janela = gtk4::Window::new();
    janela.set_title(Some(textos.configuracoes));
    janela.set_transient_for(Some(&widgets.janela));
    janela.set_modal(true);
    janela.set_default_size(520, 560);
    janela.set_direction(if app.borrow().idioma.direita_para_esquerda() {
        gtk4::TextDirection::Rtl
    } else {
        gtk4::TextDirection::Ltr
    });
    // Coerência do diálogo: tudo só vale ao salvar. O tema
    // é prévia ao vivo (pra ver a cor), mas Cancelar/fechar
    // sem salvar desfaz a prévia e volta ao tema guardado.
    let tema_original = config.tema;
    let salvou = std::rc::Rc::new(std::cell::Cell::new(false));
    {
        let salvou2 = salvou.clone();
        janela.connect_close_request(move |_| {
            if !salvou2.get() {
                super::super::icones::aplicar_tema(tema_original);
            }
            gtk4::glib::Propagation::Proceed
        });
    }

    let grade = gtk4::Grid::new();
    grade.set_row_spacing(8);
    grade.set_column_spacing(10);
    grade.set_margin_top(16);
    grade.set_margin_bottom(16);
    grade.set_margin_start(16);
    grade.set_margin_end(16);

    let linha = std::cell::Cell::new(0i32);
    macro_rules! grupo {
        ($titulo:expr_2021) => {{
            let rotulo = gtk4::Label::new(Some($titulo));
            rotulo.set_xalign(0.0);
            rotulo.add_css_class("title-4");
            rotulo.set_margin_top(if linha.get() == 0 { 0 } else { 12 });
            grade.attach(&rotulo, 0, linha.get(), 2, 1);
            linha.set(linha.get() + 1);
        }};
    }
    grupo!(textos.grupo_meus_dados);
    let campo_texto = |rotulo: &str, valor: &str| -> gtk4::Entry {
        let entrada = gtk4::Entry::new();
        entrada.set_text(valor);
        entrada.set_hexpand(true);
        let etiqueta = gtk4::Label::new(Some(rotulo));
        etiqueta.set_xalign(0.0);
        etiqueta.set_wrap(true);
        grade.attach(&etiqueta, 0, linha.get(), 1, 1);
        grade.attach(&entrada, 1, linha.get(), 1, 1);
        linha.set(linha.get() + 1);
        entrada
    };
    let nome = campo_texto(textos.nome_guardado, &config.nome);
    let endereco = campo_texto(textos.endereco_guardado, &config.endereco);
    let telefone = campo_texto(textos.telefone_guardado, &config.telefone);
    let cidade = campo_texto(textos.cidade_guardada, &config.cidade);
    let assinatura = campo_texto(textos.imagem_assinatura, &config.assinatura);
    {
        // Seletor de arquivo ao lado do caminho (digitar caminho
        // na mão é difícil pra leigo).
        let escolher = gtk4::Button::with_label("…");
        escolher.set_tooltip_text(Some(textos.imagem_assinatura));
        grade.attach(&escolher, 2, 5, 1, 1);
        let assinatura2 = assinatura.clone();
        let janela_ref = janela.clone();
        let textos2 = textos;
        escolher.connect_clicked(move |_| {
            let assinatura3 = assinatura2.clone();
            super::super::dialogos::abrir_arquivo(
                &janela_ref,
                textos2.imagem_assinatura,
                textos2.abrir,
                &[(textos2.imagens, &["image/png", "image/jpeg"])],
                None,
                move |caminho| {
                    assinatura3.set_text(&caminho.display().to_string());
                },
                |_| {},
            );
        });
    }
    // Mostra o formato em uso; se era o padrão do idioma e não
    // mexer, continua padrão (acompanha troca de idioma).
    let nota = gtk4::Label::new(Some(textos.nota_config));
    nota.set_wrap(true);
    nota.set_xalign(0.0);
    grade.attach(&nota, 0, linha.get(), 2, 1);
    linha.set(linha.get() + 1);

    grupo!(textos.grupo_padroes);
    // Cor padrão dos campos novos (fonte/tamanho herdam do PDF).
    let etiqueta_cor = gtk4::Label::new(Some(textos.cor_padrao_rotulo));
    etiqueta_cor.set_xalign(0.0);
    grade.attach(&etiqueta_cor, 0, linha.get(), 1, 1);
    let escolha_cor = gtk4::ColorDialogButton::new(Some(gtk4::ColorDialog::new()));
    escolha_cor.set_rgba(&gtk4::gdk::RGBA::new(
        config.formato_padrao.cor.r as f32,
        config.formato_padrao.cor.g as f32,
        config.formato_padrao.cor.b as f32,
        1.0,
    ));
    escolha_cor.set_halign(gtk4::Align::Start);
    grade.attach(&escolha_cor, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);

    // Formato da data: lista pronta com exemplo de hoje.
    // Primeiro item é o padrão do idioma (salva vazio).
    // Formato guardado fora da lista entra como item, sem perder.
    const FORMATOS_DATA: [&str; 7] = [
        "dd/mm/aaaa",
        "dd/mm/aa",
        "dd-mm-aaaa",
        "dd.mm.aaaa",
        "aaaa-mm-dd",
        "mm/dd/aaaa",
        "aaaa/mm/dd",
    ];
    let mut valores_data: Vec<String> = vec![String::new()];
    valores_data.extend(FORMATOS_DATA.iter().map(|f| f.to_string()));
    let guardado = config.formato_data.trim().to_string();
    if !guardado.is_empty() && !valores_data.contains(&guardado) {
        valores_data.push(guardado.clone());
    }
    let rotulos_data: Vec<String> = valores_data
        .iter()
        .map(|f| {
            if f.is_empty() {
                format!(
                    "{} ({})",
                    textos.padrao_idioma,
                    bigpdfeditor::data::hoje(config.formato_data_em_uso())
                )
            } else {
                format!("{} ({})", f, bigpdfeditor::data::hoje(f))
            }
        })
        .collect();
    let etiqueta_data = gtk4::Label::new(Some(textos.formato_data));
    etiqueta_data.set_xalign(0.0);
    etiqueta_data.set_wrap(true);
    grade.attach(&etiqueta_data, 0, linha.get(), 1, 1);
    let escolha_data =
        gtk4::DropDown::from_strings(&rotulos_data.iter().map(|r| r.as_str()).collect::<Vec<_>>());
    escolha_data.set_selected(
        valores_data
            .iter()
            .position(|f| *f == guardado)
            .unwrap_or(0) as u32,
    );
    super::super::icones::com_bico_dropdown(&escolha_data);
    grade.attach(&escolha_data, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);

    // Pasta das cópias: por padrão, mesma do original (vazio).
    // Desmarcar só libera o seletor; abrir é no botão.
    let linha_pasta = linha.get();
    let pasta_copia = campo_texto(textos.pasta_copias, &config.pasta_copia);
    let mesma_pasta = gtk4::CheckButton::with_label(textos.mesma_pasta_original);
    mesma_pasta.set_active(config.pasta_copia.trim().is_empty());
    grade.attach(&mesma_pasta, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
    let escolher_pasta = gtk4::Button::with_label(textos.escolher);
    grade.attach(&escolher_pasta, 2, linha_pasta, 1, 1);
    let aplicar_mesma = std::rc::Rc::new({
        let pasta = pasta_copia.clone();
        let botao = escolher_pasta.clone();
        move |mesma: bool| {
            pasta.set_sensitive(!mesma);
            botao.set_sensitive(!mesma);
        }
    });
    aplicar_mesma(mesma_pasta.is_active());
    {
        let pasta2 = pasta_copia.clone();
        let janela_ref = janela.clone();
        let textos2 = textos;
        let mesma2 = mesma_pasta.clone();
        let aplicar2 = aplicar_mesma.clone();
        let abrir_seletor = std::rc::Rc::new(move || {
            let atual = pasta2.text().to_string();
            let inicial = {
                let caminho = std::path::PathBuf::from(atual.trim());
                if caminho.is_dir() {
                    caminho
                } else {
                    gtk4::glib::home_dir()
                }
            };
            let pasta3 = pasta2.clone();
            let pasta4 = pasta2.clone();
            let mesma3 = mesma2.clone();
            let aplicar3 = aplicar2.clone();
            super::super::dialogos::escolher_pasta(
                &janela_ref,
                textos2.pasta_copias,
                textos2.escolher,
                Some(&inicial),
                move |caminho| {
                    pasta3.set_text(&caminho.display().to_string());
                },
                move || {
                    // Cancelou sem pasta: volta pra mesma do
                    // original, sem estado quebrado.
                    if pasta4.text().trim().is_empty() {
                        mesma3.set_active(true);
                        aplicar3(true);
                    }
                },
            );
        });
        let abrir2 = abrir_seletor.clone();
        escolher_pasta.connect_clicked(move |_| abrir2());
        // Desmarcar NÃO abre diálogo (decisão de produto):
        // primeiro desativa, depois clica no seletor quando
        // quiser. Cancelar o seletor sem pasta volta pra
        // mesma do original (callback acima).
        mesma_pasta.connect_toggled(move |caixa| {
            aplicar_mesma(caixa.is_active());
        });
    }

    grupo!(textos.grupo_programa);
    // Idioma: automático ou um dos principais, nome na própria língua.
    let etiqueta_idioma = gtk4::Label::new(Some(textos.idioma));
    etiqueta_idioma.set_xalign(0.0);
    grade.attach(&etiqueta_idioma, 0, linha.get(), 1, 1);
    let mut opcoes: Vec<&str> = vec![textos.idioma_automatico];
    opcoes.extend(TODOS.iter().map(|i| i.nome_nativo()));
    let escolha_idioma = gtk4::DropDown::from_strings(&opcoes);
    escolha_idioma.set_selected(match config.idioma {
        None => 0,
        Some(idioma) => TODOS.iter().position(|i| *i == idioma).unwrap_or(0) as u32 + 1,
    });
    super::super::icones::com_bico_dropdown(&escolha_idioma);
    grade.attach(&escolha_idioma, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
    // Posição da barra lateral: esquerda ou direita, na hora.
    let etiqueta_lateral = gtk4::Label::new(Some(textos.posicao_lateral));
    etiqueta_lateral.set_xalign(0.0);
    grade.attach(&etiqueta_lateral, 0, linha.get(), 1, 1);
    let escolha_lateral =
        gtk4::DropDown::from_strings(&[textos.lado_direito, textos.lado_esquerdo]);
    escolha_lateral.set_selected(if config.painel_esquerda { 1 } else { 0 });
    super::super::icones::com_bico_dropdown(&escolha_lateral);
    grade.attach(&escolha_lateral, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
    // Tema: automático segue o sistema; aqui é só prévia,
    // vale de verdade ao salvar (Cancelar desfaz).
    let etiqueta_tema = gtk4::Label::new(Some(textos.tema));
    etiqueta_tema.set_xalign(0.0);
    grade.attach(&etiqueta_tema, 0, linha.get(), 1, 1);
    let escolha_tema = gtk4::DropDown::from_strings(&[
        textos.idioma_automatico,
        textos.tema_claro,
        textos.tema_escuro,
    ]);
    escolha_tema.set_selected(match config.tema {
        bigpdfeditor::config::Tema::Automatico => 0,
        bigpdfeditor::config::Tema::Claro => 1,
        bigpdfeditor::config::Tema::Escuro => 2,
    });
    super::super::icones::com_bico_dropdown(&escolha_tema);
    grade.attach(&escolha_tema, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
    escolha_tema.connect_selected_notify(move |escolha| {
        // Prévia só: não grava nem muda a configuração.
        super::super::icones::aplicar_tema(match escolha.selected() {
            1 => bigpdfeditor::config::Tema::Claro,
            2 => bigpdfeditor::config::Tema::Escuro,
            _ => bigpdfeditor::config::Tema::Automatico,
        });
    });

    // Barra de menu clássica no topo, no lugar do botão menu.
    let barra_classica = gtk4::CheckButton::with_label(textos.mostrar_barra_classica);
    barra_classica.set_active(config.barra_classica);
    grade.attach(&barra_classica, 0, linha.get(), 2, 1);
    linha.set(linha.get() + 1);

    // Erro aparece dentro do diálogo: status da janela
    // principal fica atrás do modal e ninguém via o motivo.
    let rotulo_erro = gtk4::Label::new(None);
    rotulo_erro.set_wrap(true);
    rotulo_erro.set_xalign(0.0);
    rotulo_erro.add_css_class("error");
    rotulo_erro.set_visible(false);

    // Memória de padrões: só tipos de detecção aprendidos,
    // sem conteúdo de documento; apagar é um clique.
    let etiqueta_memoria = gtk4::Label::new(Some(textos.memoria_padroes));
    etiqueta_memoria.set_xalign(0.0);
    etiqueta_memoria.set_wrap(true);
    grade.attach(&etiqueta_memoria, 0, linha.get(), 1, 1);
    let apagar_memoria = gtk4::Button::with_label(textos.apagar_memoria_padroes);
    apagar_memoria
        .set_sensitive(!bigpdfeditor::memoria_padroes::MemoriaPadroes::carregar().vazia());
    grade.attach(&apagar_memoria, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
    // Apagar a memória também só vale ao salvar (antes
    // agia na hora, e Cancelar não desfazia): o clique só
    // marca pendente e apaga o botão.
    let apagar_memoria_pendente = std::rc::Rc::new(std::cell::Cell::new(false));
    {
        let pendente = apagar_memoria_pendente.clone();
        apagar_memoria.connect_clicked(move |botao| {
            pendente.set(true);
            botao.set_sensitive(false);
        });
    }

    grade.attach(&rotulo_erro, 0, linha.get(), 2, 1);
    linha.set(linha.get() + 1);
    let cancelar = gtk4::Button::with_label(textos.cancelar);
    let salvar = gtk4::Button::with_label(textos.salvar_configuracoes);
    salvar.add_css_class("suggested-action");
    let botoes = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    botoes.set_halign(gtk4::Align::End);
    botoes.append(&cancelar);
    botoes.append(&salvar);
    grade.attach(&botoes, 0, linha.get(), 2, 1);
    {
        let janela_cancelar = janela.clone();
        cancelar.connect_clicked(move |_| {
            // Fecha sem salvar: o close-request desfaz a
            // prévia do tema.
            janela_cancelar.close();
        });
    }

    // Rolagem se a janela ficar pequena ou o idioma for comprido.
    let rolagem = gtk4::ScrolledWindow::new();
    rolagem.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Automatic);
    rolagem.set_child(Some(&grade));

    let app2 = app.clone();
    let widgets2 = widgets.clone();
    let janela2 = janela.clone();
    let rotulo_salvar = rotulo_erro.clone();
    let salvou2 = salvou.clone();
    let apagar_memoria_salvar = apagar_memoria_pendente.clone();
    let botao_memoria_salvar = apagar_memoria.clone();
    salvar.connect_clicked(move |_| {
        // Grava primeiro, aplica só no sucesso: montar a
        // configuração nova numa cópia, salvar a cópia e só
        // então trocar a em uso. Erro não deixa metade
        // aplicada (idioma/cor/tema) com o diálogo aberto.
        let mut nova = app2.borrow().config.clone();
        nova.nome = nome.text().to_string();
        nova.endereco = endereco.text().to_string();
        nova.telefone = telefone.text().to_string();
        nova.cidade = cidade.text().to_string();
        nova.assinatura = assinatura.text().to_string();
        nova.formato_data = valores_data
            .get(escolha_data.selected() as usize)
            .cloned()
            .unwrap_or_default();
        nova.pasta_copia = if mesma_pasta.is_active() {
            String::new()
        } else {
            pasta_copia.text().to_string()
        };
        let rgba = escolha_cor.rgba();
        nova.formato_padrao.cor = Cor {
            r: rgba.red() as f64,
            g: rgba.green() as f64,
            b: rgba.blue() as f64,
        };
        nova.idioma = match escolha_idioma.selected() {
            0 => None,
            n => TODOS.get((n - 1) as usize).copied(),
        };
        nova.painel_esquerda = escolha_lateral.selected() == 1;
        nova.barra_classica = barra_classica.is_active();
        nova.tema = match escolha_tema.selected() {
            1 => bigpdfeditor::config::Tema::Claro,
            2 => bigpdfeditor::config::Tema::Escuro,
            _ => bigpdfeditor::config::Tema::Automatico,
        };
        match nova.salvar() {
            Ok(()) => {
                // Memória de padrões pendente apaga agora,
                // depois da configuração gravada.
                if apagar_memoria_salvar.get() {
                    match bigpdfeditor::memoria_padroes::MemoriaPadroes::apagar() {
                        Ok(()) => apagar_memoria_salvar.set(false),
                        Err(erro) => {
                            // Configuração já vale; só a
                            // memória ficou. Diálogo continua
                            // aberto pra tentar de novo.
                            botao_memoria_salvar.set_sensitive(true);
                            let textos = app2.borrow().textos();
                            let mensagem = preencher(
                                textos.erro_salvar_config,
                                &[("erro", &erro.to_string())],
                            );
                            rotulo_salvar.set_text(&mensagem);
                            rotulo_salvar.set_visible(true);
                            status(&widgets2, &mensagem);
                            return;
                        }
                    }
                }
                let cor_nova = nova.formato_padrao.cor;
                {
                    let mut a = app2.borrow_mut();
                    a.config = nova;
                    a.idioma = a.config.idioma_em_uso();
                    // Cor nova vale já nos campos ainda vazios
                    // do documento aberto; campo preenchido
                    // não muda. Entra no histórico/alterado:
                    // desfazer volta à cor anterior.
                    let muda = a
                        .estado
                        .campos
                        .iter()
                        .any(|c| c.texto.trim().is_empty() && c.formato.cor != cor_nova);
                    if muda {
                        a.registrar();
                        for campo in a.estado.campos.iter_mut() {
                            if campo.texto.trim().is_empty() {
                                campo.formato.cor = cor_nova;
                            }
                        }
                        a.retrato_pendente = false;
                    }
                }
                // Aplica o idioma na hora, sem reabrir.
                retraduzir(&app2, &widgets2);
                atualizar(&app2, &widgets2);
                salvou2.set(true);
                let textos = app2.borrow().textos();
                status(&widgets2, textos.configuracoes_salvas);
                janela2.close();
            }
            // Não gravou: nada foi aplicado, a janela fica
            // aberta com o digitado (a prévia do tema
            // continua só prévia até salvar ou cancelar).
            Err(erro) => {
                let textos = app2.borrow().textos();
                let mensagem = preencher(textos.erro_salvar_config, &[("erro", &erro.to_string())]);
                rotulo_salvar.set_text(&mensagem);
                rotulo_salvar.set_visible(true);
                status(&widgets2, &mensagem);
            }
        }
    });

    janela.set_child(Some(&rolagem));
    janela.present();
}
