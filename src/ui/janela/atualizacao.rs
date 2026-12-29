//! Parte de `janela.rs` quebrada por responsabilidade (módulo pequeno).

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

// Mantém a navegação compacta em documentos extensos.
fn largura_entrada_pagina(total: usize) -> i32 {
    (total.max(1).ilog10() as i32 + 1).clamp(3, 6)
}

pub(in super::super) fn atualizar(app: &Compartilhado, widgets: &Tela) {
    // Bloco apagado não fica selecionado nem na lateral:
    // sumiu de vez, área junto. Editando ele (texto apagado
    // digitando) mantém, pra digitar de volta sem sair.
    {
        let mut a = app.borrow_mut();
        a.normalizar_edicao();
        if let Selecao::Bloco(i) = a.selecao
            && !a.editando_bloco
            && a.estado.blocos.get(i).map(|b| b.apagado()).unwrap_or(false)
        {
            a.selecao = Selecao::Nenhuma;
            if a.hover == Some((2, i)) {
                a.hover = None;
            }
        }
        // Congela delta/altura ao começar a editar: apagar a
        // última letra apaga a quebra e o vizinho subia por
        // trás do editor. Só vale ao fechar.
        if a.editando_bloco
            && let Selecao::Bloco(i) = a.selecao
        {
            if a.edicao_congelada.map(|(j, _, _)| j) != Some(i)
                && let Some(bloco) = a.estado.blocos.get(i)
            {
                let delta = super::super::tela::delta_bruto_bloco(&a, i);
                let altura = reflow::altura_editor_bloco(bloco);
                a.edicao_congelada = Some((i, delta, altura));
            }
        } else {
            a.edicao_congelada = None;
        }
    }
    resolver_fonte_tela(app, widgets);
    // Barra de título: nome do arquivo junto do programa
    // (• = edição não salva). Sem documento, só o programa.
    // Ferramentas moram na linha de baixo.
    let titulo = {
        let a = app.borrow();
        match a
            .caminho
            .as_ref()
            .and_then(|c| c.file_name())
            .map(|n| n.to_string_lossy().to_string())
        {
            Some(nome) if a.documento.is_some() => {
                if a.alterado {
                    format!("• {nome} — BigPDFEditor")
                } else {
                    format!("{nome} — BigPDFEditor")
                }
            }
            _ => "BigPDFEditor".to_string(),
        }
    };
    if widgets.titulo.title() != titulo {
        widgets.titulo.set_title(&titulo);
    }
    if widgets.janela.title().as_deref() != Some(&titulo) {
        widgets.janela.set_title(Some(&titulo));
    }
    // Fotografia do estado e solta o borrow ANTES de mexer em
    // widget: set_size_request/set_text emitem sinais na hora
    // (rolagem muda, foco muda) e callback com borrow segurado
    // era o panic "RefCell already borrowed".
    let foto = {
        let a = app.borrow();
        let (largura_tela, altura_tela) = a.tamanho_conteudo();
        let total = a.total_paginas();
        let rotulo = if a.documento.is_some() {
            preencher(a.textos().pagina_de, &[("total", &total.to_string())])
        } else {
            a.textos().sem_documento.to_string()
        };
        let formato = a
            .formato_selecionado()
            .unwrap_or_else(|| a.config.formato_padrao.clone());
        let contexto = match a.selecao {
            Selecao::Campo(_) => ContextoPainel::Campo,
            Selecao::Caixinha(_) => ContextoPainel::Caixinha,
            Selecao::Bloco(_) => ContextoPainel::Paragrafo,
            Selecao::Imagem(_) | Selecao::ImagemOriginal(_) => ContextoPainel::Imagem,
            Selecao::Forma(_) => ContextoPainel::Forma,
            Selecao::Nenhuma => {
                // Seleção de área e Layout moram no contexto
                // Documento (copiar/apagar/limpar e margens):
                // na mesa Preencher eles caíam nos dados
                // guardados apagados e sumiam da lateral.
                let selecao_area = a.selecao_area.as_ref().is_some_and(|sel| !sel.vazia());
                if a.mesa == Mesa::Preencher && !selecao_area && !widgets.barra.layout_ativo() {
                    ContextoPainel::Preencher
                } else {
                    ContextoPainel::Nada
                }
            }
        };
        // Dado guardado é preencher: sem a permissão, a
        // lateral nem oferece.
        let dado_guardado = match a.selecao {
            Selecao::Campo(i) if a.pode_preencher() => a.estado.campos.get(i).and_then(|campo| {
                if campo.texto.is_empty() {
                    a.config
                        .sugestao(&campo.rotulo)
                        .map(|valor| preencher(a.textos().usar_valor, &[("valor", valor)]))
                } else {
                    None
                }
            }),
            _ => None,
        };
        // Copiar/apagar da seleção de área: MESMA decisão
        // pura do menu de clique direito (itens.rs), pra
        // menu principal e lateral não acenderem sem poder
        // agir (área só de forma sem texto não copia; área
        // de bloco com só-preencher não apaga).
        let (tem_area, area_copiar, area_apagar) =
            match a.selecao_area.as_ref().filter(|sel| !sel.vazia()) {
                Some(sel) => {
                    let tem_texto = sel.blocos.iter().any(|&i| {
                        a.estado
                            .blocos
                            .get(i)
                            .is_some_and(|b| !b.texto.trim().is_empty())
                    }) || sel.campos.iter().any(|&i| {
                        a.estado
                            .campos
                            .get(i)
                            .is_some_and(|c| !c.texto.trim().is_empty())
                    });
                    let imagem_copiavel = sel.imagens.len() == 1
                        && a.estado
                            .imagens
                            .get(sel.imagens[0])
                            .is_some_and(|img| !img.rgba.is_empty());
                    let precisa_modificar = !sel.blocos.is_empty()
                        || !sel.formas.is_empty()
                        || !sel.originais.is_empty();
                    let precisa_preencher = !sel.campos.is_empty() || !sel.caixinhas.is_empty();
                    let ctx = ContextoMenu {
                        pode_preencher: a.pode_preencher(),
                        pode_modificar: a.pode_modificar(),
                        tem_texto,
                        imagem_copiavel,
                        apagar_selecao_permitido: (!precisa_modificar || a.pode_modificar())
                            && (!precisa_preencher || a.pode_preencher())
                            && (a.pode_modificar() || a.pode_preencher()),
                        ..Default::default()
                    };
                    let itens = itens_do_alvo(AlvoMenu::SelecaoArea, &ctx);
                    let aceso = |alvo| {
                        itens
                            .iter()
                            .find(|(item, _)| *item == alvo)
                            .map(|(_, sensivel)| *sensivel)
                            .unwrap_or(false)
                    };
                    (
                        true,
                        aceso(ItemDecidido::Copiar),
                        aceso(ItemDecidido::ApagarSelecionados),
                    )
                }
                None => (false, false, false),
            };
        // Salvar acende pelo critério da própria função
        // (contexto_salvar): o que o estado faz manda na
        // permissão exigida; sem documento, apagado.
        let precisa_modificar_salvar = a.estado.blocos.iter().any(|b| b.foi_editado())
            || a.estado
                .formas
                .iter()
                .any(|f| f.original.is_none() || f.original_mexida() || f.apagada)
            || a.estado
                .imagens
                .iter()
                .any(|i| i.original.is_some() || i.substituir)
            || a.estado.paginas_alteradas(a.tamanhos_originais.len());
        let pode_salvar = a.documento.is_some()
            && if precisa_modificar_salvar {
                a.pode_modificar()
            } else {
                a.pode_preencher()
            };
        let pode_salvar_original = pode_salvar && a.original_desatualizado;
        let textos = a.textos();
        let extras = {
            // Caixinha não usa dado guardado: lateral dela é
            // só o Excluir preenchimento.
            let dados = if matches!(a.selecao, Selecao::Caixinha(_)) {
                Vec::new()
            } else {
                [
                    (0usize, textos.nome_guardado, &a.config.nome),
                    (1, textos.endereco_guardado, &a.config.endereco),
                    (2, textos.telefone_guardado, &a.config.telefone),
                    (3, textos.cidade_guardada, &a.config.cidade),
                ]
                .into_iter()
                .filter(|(_, _, valor)| !valor.trim().is_empty())
                .map(|(i, rotulo, valor)| (i, rotulo.to_string(), valor.clone()))
                .collect()
            };
            let (campo_tem_texto, imagem_area, fonte_original, fonte_familia) = match a.selecao {
                Selecao::Campo(i) => {
                    let campo = a.estado.campos.get(i);
                    (
                        campo.map(|c| !c.texto.is_empty()).unwrap_or(false),
                        None,
                        // Campo: a herdada do documento (ou a
                        // escolhida) mora em `nome_fonte`; a
                        // genérica de tela nunca vira nome no
                        // painel.
                        campo.and_then(|c| c.formato.nome_fonte.clone()),
                        campo.map(|c| c.formato.familia),
                    )
                }
                Selecao::Bloco(i) => {
                    let bloco = a.estado.blocos.get(i);
                    (
                        false,
                        None,
                        // Parágrafo mostra a herdada do original;
                        // sem nome aproveitável no PDF, diz isso
                        // em vez de fingir a equivalente. Caixa
                        // inserida não tem original: nada a mostrar.
                        bloco.and_then(|b| {
                            if b.eh_inserido() {
                                None
                            } else {
                                Some(
                                    b.fonte_original
                                        .clone()
                                        .unwrap_or_else(|| textos.fonte_sem_nome.to_string()),
                                )
                            }
                        }),
                        bloco.map(|b| {
                            if b.eh_inserido() {
                                b.formato.familia
                            } else {
                                b.formato_original.familia
                            }
                        }),
                    )
                }
                Selecao::Imagem(i) => (
                    false,
                    a.estado.imagens.get(i).map(|img| img.area),
                    None,
                    None,
                ),
                Selecao::ImagemOriginal(i) => (
                    false,
                    a.imagens_originais.get(i).map(|o| o.area),
                    None,
                    None,
                ),
                // Botão Excluir preenchimento aparece com a
                // caixinha marcada (campo_tem_texto é o
                // "tem preenchimento" dos dois).
                Selecao::Caixinha(i) => (
                    a.estado
                        .caixinhas
                        .get(i)
                        .map(|c| c.marcada || !c.texto.is_empty())
                        .unwrap_or(false),
                    None,
                    None,
                    None,
                ),
                Selecao::Forma(_) | Selecao::Nenhuma => (false, None, None, None),
            };
            let imagem_ajustes = match a.selecao {
                Selecao::Imagem(i) => a.estado.imagens.get(i).map(|img| {
                    (
                        img.brilho,
                        img.contraste,
                        img.saturacao,
                        img.preto_branco,
                        img.transparencia,
                        img.sombra,
                        img.sombra_distancia,
                        img.sombra_direcao,
                        img.sombra_suavidade,
                        img.largura_px,
                        img.altura_px,
                        img.rotacao,
                        a.cortando.is_some(),
                    )
                }),
                Selecao::ImagemOriginal(_) => Some((
                    0.0,
                    0.0,
                    1.0,
                    false,
                    0.0,
                    0.0,
                    8.0,
                    45.0,
                    0.0,
                    0,
                    0,
                    0,
                    a.cortando.is_some(),
                )),
                _ => None,
            };
            // Caixa atual pro painel vir selecionado: trecho
            // selecionado no editor manda; sem trecho, o
            // bloco/campo inteiro. Trocar de bloco passa por
            // aqui e atualiza na hora.
            let caixa_atual = {
                let trecho = |texto: &str, faixa: Option<(usize, usize)>| -> String {
                    match faixa {
                        Some((de, ate)) if de < ate => {
                            texto.chars().skip(de).take(ate - de).collect()
                        }
                        _ => texto.to_string(),
                    }
                };
                match a.selecao {
                    Selecao::Bloco(i) => a.estado.blocos.get(i).and_then(|b| {
                        let faixa = if a.editando_bloco {
                            widgets
                                .texto
                                .buffer()
                                .selection_bounds()
                                .map(|(de, ate)| (de.offset() as usize, ate.offset() as usize))
                        } else {
                            None
                        };
                        caixa_do_texto(&trecho(&b.texto, faixa))
                    }),
                    Selecao::Campo(i) => a.estado.campos.get(i).and_then(|c| {
                        let faixa = if a.editando_campo {
                            widgets
                                .entrada
                                .selection_bounds()
                                .map(|(de, ate)| (de as usize, ate as usize))
                        } else {
                            None
                        };
                        caixa_do_texto(&trecho(&c.texto, faixa))
                    }),
                    _ => None,
                }
            };
            PainelExtras {
                caixa_atual,
                dados,
                campo_tem_texto,
                eh_campo: matches!(a.selecao, Selecao::Campo(_)),
                caixinha_vazia: match a.selecao {
                    Selecao::Caixinha(i) => a
                        .estado
                        .caixinhas
                        .get(i)
                        .is_some_and(|c| !c.marcada && c.texto.is_empty()),
                    _ => false,
                },
                bloco_inserido: match a.selecao {
                    Selecao::Bloco(i) => a.estado.blocos.get(i).is_some_and(|b| b.eh_inserido()),
                    _ => false,
                },
                imagem_do_documento: match a.selecao {
                    Selecao::ImagemOriginal(_) => true,
                    Selecao::Imagem(i) => a
                        .estado
                        .imagens
                        .get(i)
                        .is_some_and(|img| img.original.is_some()),
                    _ => false,
                },
                imagem_area,
                corte_area: a.cortando.map(|corte| corte.area),
                imagem_ajustes,
                fonte_original,
                fonte_familia,
                selecao_area: tem_area,
                selecao_copiar: area_copiar,
                selecao_apagar: area_apagar,
                pode_modificar: a.pode_modificar(),
                pode_preencher: a.pode_preencher(),
                forma: match a.selecao {
                    Selecao::Forma(i) => a
                        .estado
                        .formas
                        .get(i)
                        .map(|f| (f.espessura, f.preenchimento)),
                    _ => None,
                },
                margens: (
                    a.estado.margens.cima,
                    a.estado.margens.baixo,
                    a.estado.margens.esquerda,
                    a.estado.margens.direita,
                ),
            }
        };
        (
            largura_tela,
            altura_tela,
            a.documento.is_some(),
            total,
            a.pagina,
            rotulo,
            format!("{}%", (a.zoom * 100.0).round() as i64),
            a.historico.pode_desfazer(),
            a.historico.pode_refazer(),
            a.salvando,
            matches!(a.selecao, Selecao::Imagem(_) | Selecao::ImagemOriginal(_)),
            formato,
            contexto,
            dado_guardado,
            textos,
            extras,
            a.selecao_area
                .as_ref()
                .map(|sel| !sel.vazia())
                .unwrap_or(false),
            a.selecao != Selecao::Nenhuma,
            (
                a.pode_modificar(),
                a.pode_preencher(),
                // Copiar só acende com o que copiar: área
                // pela decisão pura, bloco/campo com texto
                // ou imagem colocada com pixel nosso.
                if tem_area {
                    area_copiar
                } else {
                    match a.selecao {
                        Selecao::Bloco(i) => a
                            .estado
                            .blocos
                            .get(i)
                            .map(|b| !b.texto.is_empty())
                            .unwrap_or(false),
                        Selecao::Campo(i) => a
                            .estado
                            .campos
                            .get(i)
                            .map(|c| !c.texto.is_empty())
                            .unwrap_or(false),
                        Selecao::Imagem(i) => a
                            .estado
                            .imagens
                            .get(i)
                            .is_some_and(|img| !img.rgba.is_empty()),
                        _ => false,
                    }
                },
                // Excluir selecionados acende pra todo alvo
                // que o Delete apaga, com a permissão dele:
                // campo/caixinha é preencher, o resto é
                // modificar, área é qualquer uma das duas.
                if tem_area {
                    area_apagar
                } else {
                    match a.selecao {
                        // Campo/caixinha: Delete limpa o
                        // preenchimento — sem valor, não acende.
                        Selecao::Campo(i) => {
                            a.pode_preencher()
                                && a.estado.campos.get(i).is_some_and(|c| {
                                    !c.texto.is_empty()
                                        || c.deslocamento != (0.0, 0.0)
                                        || c.pagina != c.pagina_original
                                })
                        }
                        Selecao::Caixinha(i) => {
                            a.pode_preencher()
                                && a.estado
                                    .caixinhas
                                    .get(i)
                                    .is_some_and(|c| c.marcada || !c.texto.is_empty())
                        }
                        // Imagem colocada é camada de preencher;
                        // a do documento pede modificar.
                        Selecao::Imagem(i) => {
                            if a.estado
                                .imagens
                                .get(i)
                                .is_some_and(|img| img.original.is_some())
                            {
                                a.pode_modificar()
                            } else {
                                // Colocada apaga com qualquer
                                // uma das duas (apagar_imagem).
                                a.pode_preencher() || a.pode_modificar()
                            }
                        }
                        Selecao::Bloco(_) | Selecao::Forma(_) | Selecao::ImagemOriginal(_) => {
                            a.pode_modificar()
                        }
                        Selecao::Nenhuma => false,
                    }
                },
                // Colar acende pela permissão do alvo, igual
                // ao colar_area_transferencia: campo é
                // preencher, bloco é modificar, branco segue
                // o que ele cria.
                match a.selecao {
                    Selecao::Campo(_) => a.pode_preencher(),
                    Selecao::Bloco(_) => a.pode_modificar(),
                    _ if a.mesa == Mesa::Editar => a.pode_modificar(),
                    _ => a.pode_preencher(),
                },
                // Inserir imagem com imagem do documento
                // selecionada substitui ela: pede modificar.
                // Sem isso (ou imagem colocada), é camada de
                // preencher.
                match a.selecao {
                    Selecao::ImagemOriginal(_) => a.pode_modificar(),
                    Selecao::Imagem(i)
                        if a.estado
                            .imagens
                            .get(i)
                            .is_some_and(|img| img.original.is_some()) =>
                    {
                        a.pode_modificar()
                    }
                    _ => a.pode_preencher(),
                },
                pode_salvar,
                pode_salvar_original,
            ),
            (
                a.config.painel_oculto,
                a.config.painel_esquerda,
                match a.config.tema {
                    bigpdfeditor::config::Tema::Automatico => 0u8,
                    bigpdfeditor::config::Tema::Claro => 1,
                    bigpdfeditor::config::Tema::Escuro => 2,
                },
                a.config.barra_classica,
            ),
        )
    };
    let (
        largura_tela,
        altura_tela,
        tem_doc,
        total,
        pagina,
        rotulo,
        rotulo_zoom,
        pode_desfazer,
        pode_refazer,
        salvando,
        imagem_selecionada,
        formato,
        contexto,
        dado_guardado,
        textos,
        extras,
        tem_selecao_area,
        tem_selecao,
        permissoes_menu,
        estado_menu,
    ) = foto;
    widgets
        .fixo
        .set_size_request(largura_tela as i32, altura_tela as i32);
    ajustar_margem_horizontal(widgets);
    widgets.area.queue_draw();
    widgets.entrada_pagina.set_visible(tem_doc);
    if tem_doc {
        let largura = largura_entrada_pagina(total);
        if widgets.entrada_pagina.width_chars() != largura {
            widgets.entrada_pagina.set_width_chars(largura);
            widgets.entrada_pagina.set_max_width_chars(largura.max(5));
        }
        if !widgets.entrada_pagina.has_focus() {
            let numero = (pagina + 1).to_string();
            if widgets.entrada_pagina.text().as_str() != numero {
                widgets.entrada_pagina.set_text(&numero);
            }
        }
    }
    widgets.rotulo_pagina.set_text(&rotulo);
    // Folha nomeada pro leitor de tela: página atual e
    // total, ou a tela vazia sem documento.
    let folha_acessivel = if tem_doc {
        format!("{} {} {}", textos.grupo_pagina, pagina + 1, rotulo)
    } else {
        textos.tela_vazia_titulo.to_string()
    };
    widgets
        .area
        .update_property(&[gtk4::accessible::Property::Label(&folha_acessivel)]);
    let (
        pode_modificar,
        pode_preencher,
        pode_copiar,
        pode_apagar,
        pode_colar,
        pode_inserir_imagem,
        pode_salvar,
        pode_salvar_original,
    ) = permissoes_menu;
    widgets.rotulo_zoom.set_label(&rotulo_zoom);
    widgets.vazio.set_visible(!tem_doc);
    widgets.desfazer.set_sensitive(pode_desfazer);
    widgets.refazer.set_sensitive(pode_refazer);
    widgets.salvar.set_sensitive(pode_salvar && !salvando);
    // Data/assinatura são preencher: sem a permissão do
    // PDF, apagam igual ao menu e à lateral.
    let mesa = app.borrow().mesa;
    widgets.mesa_preencher.set_active(mesa == Mesa::Preencher);
    widgets.mesa_editar.set_active(mesa == Mesa::Editar);
    // Data vale com campo selecionado e assinatura é
    // camada de preencher: a permissão e o alvo decidem,
    // sem gate de mesa (assinatura apagava na mesa Editar
    // mesmo a imagem colocada mexendo nas duas).
    widgets
        .botao_data
        .set_sensitive(tem_doc && pode_preencher && contexto == ContextoPainel::Campo);
    widgets
        .botao_assinatura
        .set_sensitive(tem_doc && pode_preencher);
    widgets.anterior.set_sensitive(tem_doc && pagina > 0);
    widgets.proxima.set_sensitive(tem_doc && pagina + 1 < total);
    let (zoom, teto_zoom) = {
        let a = app.borrow();
        (
            a.zoom,
            super::lateral_rolagem::limite_zoom(a.tamanho_pagina()),
        )
    };
    widgets.zoom_menos.set_sensitive(tem_doc && zoom > 0.3);
    widgets.rotulo_zoom.set_sensitive(tem_doc);
    widgets.zoom_mais.set_sensitive(tem_doc && zoom < teto_zoom);
    widgets.acao_salvar.set_enabled(pode_salvar && !salvando);
    widgets.acao_fechar.set_enabled(tem_doc);
    // Menu agrupado: item sem uso no contexto fica apagado,
    // visível — nada some nem finge que faz.
    let _ = (tem_selecao_area, tem_selecao, imagem_selecionada);
    for (nome, acao) in widgets.acoes_menu.borrow().iter() {
        // Sensibilidade igual à do clique direito e à
        // permissão do PDF: inserir caixa/forma/página e
        // mexer em página é modificar; imagem, assinatura
        // e data é preencher (data só com campo aberto).
        let ligado = match nome.as_str() {
            // Lateral mostrar/ocultar é preferência do
            // programa: vale sem documento também (antes
            // apagava junto com o resto, sem motivo).
            "abrir" | "configuracoes" | "sobre" | "atalhos" | "como-usar" | "tema"
            | "lateral-lado" | "lateral" | "sair" => true,
            "salvar" => pode_salvar && !salvando,
            "salvar-original" => pode_salvar_original && !salvando,
            "apagar-campo" => tem_doc && contexto == ContextoPainel::Campo && pode_modificar,
            "desfazer" => pode_desfazer,
            "refazer" => pode_refazer,
            "copiar" => tem_doc && pode_copiar,
            "colar" => tem_doc && pode_colar,
            "zoom-largura" => tem_doc,
            "apagar-selecao" => tem_doc && pode_apagar,
            // Inserir/página/margens pela permissão do PDF,
            // sem gate de mesa: o clique direito no branco
            // já oferecia caixa/página na mesa Preencher e
            // as ações funcionam; o menu principal apagava
            // os mesmos itens sem motivo.
            "inserir-caixa-texto"
            | "pagina-branco"
            | "girar-pagina"
            | "duplicar-pagina"
            | "apagar-pagina"
            | "margens" => pode_modificar,
            "inserir-imagem" => tem_doc && pode_inserir_imagem,
            nome if nome.starts_with("forma-") => pode_modificar,
            _ => tem_doc,
        };
        acao.set_enabled(ligado);
        // Marca de tema/lado acompanha a configuração (troca
        // pelas Configurações reflete no menu também).
        match nome.as_str() {
            "lateral-lado" => {
                acao.set_state(&if estado_menu.1 { "esquerda" } else { "direita" }.to_variant())
            }
            "tema" => acao.set_state(
                &match estado_menu.2 {
                    1 => "claro",
                    2 => "escuro",
                    _ => "automatico",
                }
                .to_variant(),
            ),
            _ => {}
        }
    }
    // Menu só remonta quando o estado dele muda (rótulos,
    // marcas e habilitação de cada item): remontar a cada
    // atualizar derrubava o foco de quem navegava nele.
    let assinatura_menu = (
        estado_menu.0,
        estado_menu.1,
        estado_menu.2,
        estado_menu.3,
        widgets
            .acoes_menu
            .borrow()
            .iter()
            .map(|(_, acao)| acao.is_enabled())
            .collect::<Vec<bool>>(),
    );
    if widgets.menu_estado.borrow().as_ref() != Some(&assinatura_menu) && montar_menus(app, widgets)
    {
        *widgets.menu_estado.borrow_mut() = Some(assinatura_menu);
    }
    // Painel lateral só com documento; sem documento, tela
    // vazia limpa. Seção e valores sempre do que está
    // selecionado.
    aplicar_lateral(app, widgets, tem_doc);
    widgets.barra.mostrar(
        textos,
        &formato,
        contexto,
        dado_guardado.as_deref(),
        &extras,
    );
    {
        let mostrar = tem_doc && widgets.barra.layout_ativo();
        let mut a = app.borrow_mut();
        if a.mostrar_margens != mostrar {
            a.mostrar_margens = mostrar;
            if !mostrar {
                a.margem_hover = None;
            }
        }
    }
    posicionar_editores(app, widgets);
    atualizar_aviso_sobreposicao(app, widgets);
    widgets.area.queue_draw();
}

pub(in super::super) fn parar_timer_borda(widgets: &Tela) {
    // Timer pode já ter terminado sozinho (Break) entre o
    // soltar e o cancelar: remover fonte morta derrubava o
    // programa inteiro ao arrastar a margem.
    if let Some(id) = widgets.timer_borda.borrow_mut().take()
        && gtk4::glib::MainContext::default()
            .find_source_by_id(&id)
            .is_some()
    {
        id.remove();
    }
}

/// Arrastando perto da borda, a folha rola sozinha (move com
/// rolagem): item grudado no cursor, atravessa páginas sem
/// soltar. Timer curto só enquanto está na zona da borda.
pub(in super::super) fn verificar_borda_arrasto(app: &Compartilhado, widgets: &Tela) {
    if widgets.timer_borda.borrow().is_some() {
        return;
    }
    let app = app.clone();
    let widgets2 = widgets.clone();
    let id = gtk4::glib::timeout_add_local(std::time::Duration::from_millis(16), move || {
        let (inicio, ultimo, mexeu) = {
            let a = app.borrow();
            match &a.arrasto {
                // Margem e pan não têm rolagem de borda: margem
                // é linha da folha, rolar junto mudava a medida.
                Some(arr) if matches!(arr.tipo, TipoArrasto::Margem(_) | TipoArrasto::Folha) => {
                    return gtk4::glib::ControlFlow::Break;
                }
                Some(arr) => (arr.inicio, arr.ultimo, arr.mexeu),
                None => return gtk4::glib::ControlFlow::Break,
            }
        };
        if !mexeu {
            return gtk4::glib::ControlFlow::Continue;
        }
        let hadj = widgets2.rolagem.hadjustment();
        let vadj = widgets2.rolagem.vadjustment();
        // inicio já é coordenada da área visível (gesto nela):
        // subtrair a rolagem de novo jogava o cursor pra cima
        // da tela em folha rolada e a página corria sozinha
        // até o topo ao arrastar imagem/margem.
        let visivel_x = inicio.0 + ultimo.0;
        let visivel_y = inicio.1 + ultimo.1;
        let largura = hadj.page_size();
        let altura = vadj.page_size();
        let vx = super::super::clique::velocidade_rolagem(visivel_x)
            - super::super::clique::velocidade_rolagem(largura - visivel_x);
        let vy = super::super::clique::velocidade_rolagem(visivel_y)
            - super::super::clique::velocidade_rolagem(altura - visivel_y);
        // velocidade_rolagem devolve magnitude; sinal pela borda.
        let passo_x = if visivel_x < largura / 2.0 {
            -vx.abs()
        } else {
            vx.abs()
        };
        let passo_y = if visivel_y < altura / 2.0 {
            -vy.abs()
        } else {
            vy.abs()
        };
        let passo_x = if super::super::clique::velocidade_rolagem(visivel_x) > 0.0
            || super::super::clique::velocidade_rolagem(largura - visivel_x) > 0.0
        {
            passo_x
        } else {
            0.0
        };
        let passo_y = if super::super::clique::velocidade_rolagem(visivel_y) > 0.0
            || super::super::clique::velocidade_rolagem(altura - visivel_y) > 0.0
        {
            passo_y
        } else {
            0.0
        };
        if passo_x == 0.0 && passo_y == 0.0 {
            *widgets2.timer_borda.borrow_mut() = None;
            return gtk4::glib::ControlFlow::Break;
        }
        // Extra só pelo que a rolagem andou de verdade:
        // abaixo da última página o ajuste já está no teto
        // e somar o passo inteiro acumulava deslocamento
        // fantasma — o bloco enroscava no fundo e não subia
        // de volta sem desfazer todo o excesso acumulado.
        let (h_antes, v_antes) = (hadj.value(), vadj.value());
        hadj.set_value((hadj.value() + passo_x).clamp(
            hadj.lower(),
            (hadj.upper() - hadj.page_size()).max(hadj.lower()),
        ));
        vadj.set_value((vadj.value() + passo_y).clamp(
            vadj.lower(),
            (vadj.upper() - vadj.page_size()).max(vadj.lower()),
        ));
        {
            let mut a = app.borrow_mut();
            if let Some(arr) = &mut a.arrasto {
                arr.extra_rolagem.0 += hadj.value() - h_antes;
                arr.extra_rolagem.1 += vadj.value() - v_antes;
            }
        }
        atualizar_arrasto(&app, &widgets2, ultimo.0, ultimo.1);
        gtk4::glib::ControlFlow::Continue
    });
    *widgets.timer_borda.borrow_mut() = Some(id);
}

/// Origem visual do fluxo contínuo dentro da janela: já conta
/// folha centrada e rolagem. Coordenada da folha + isto =
/// coordenada na janela; clique faz o caminho inverso.
/// Conta pelos ajustes de rolagem, não pela alocação do fluxo:
/// no sinal de rolagem a alocação ainda é a antiga, e editor/
/// barra posicionados por ela descolavam do texto ao rolar.
pub(in super::super) fn origem_visual(app: &Compartilhado, widgets: &Tela) -> (f64, f64) {
    let (largura_conteudo, _) = app.borrow().tamanho_conteudo();
    let hadj = widgets.rolagem.hadjustment();
    let vadj = widgets.rolagem.vadjustment();
    let centro_x = ((hadj.page_size() - largura_conteudo) / 2.0).max(0.0);
    (centro_x - hadj.value(), -vadj.value())
}

#[cfg(test)]
mod testes_largura_pagina {
    use super::largura_entrada_pagina;

    #[test]
    fn largura_acompanha_total_com_teto() {
        assert_eq!(largura_entrada_pagina(0), 3);
        assert_eq!(largura_entrada_pagina(999), 3);
        assert_eq!(largura_entrada_pagina(1000), 4);
        assert_eq!(largura_entrada_pagina(100_000), 6);
        assert_eq!(largura_entrada_pagina(usize::MAX), 6);
    }
}
