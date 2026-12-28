//! Parte de `janela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::acoes::{
    abrir_configuracoes, alinhar_na_folha, apagar_bloco, apagar_forma, apagar_imagem,
    apagar_pagina, duplicar_pagina, escolher_imagem, escolher_salvar, girar_imagem, girar_pagina,
    inserir_assinatura, inserir_caixa_texto, inserir_data, inserir_forma, inserir_pagina_branco,
    tamanho_imagem_cm,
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

// ---------------------------------------------------------------------
// Menu de clique (botão direito) na folha
// ---------------------------------------------------------------------

mod itens;
pub(super) use itens::{AlvoMenu, ContextoMenu, ItemDecidido, itens_do_alvo};

/// Linha do menu: item com ícone próprio (antes o ícone era
/// adivinhado comparando o rótulo traduzido — rótulo igual
/// ou contido em outro trocava o ícone) ou separador.
type AcaoMenu = Box<dyn Fn(&Compartilhado, &Tela)>;

pub(super) enum ItemMenu {
    Item {
        rotulo: String,
        icone: &'static str,
        atalho: Option<&'static str>,
        sensivel: bool,
        acao: AcaoMenu,
    },
    Separador,
}

fn item(
    rotulo: &str,
    icone: &'static str,
    atalho: Option<&'static str>,
    sensivel: bool,
    acao: impl Fn(&Compartilhado, &Tela) + 'static,
) -> ItemMenu {
    ItemMenu::Item {
        rotulo: rotulo.to_string(),
        icone,
        atalho,
        sensivel,
        acao: Box::new(acao),
    }
}

pub(in super::super) fn copiar_para_area(widgets: &Tela, texto: &str) {
    widgets.area.clipboard().set_text(texto);
}

/// Colar da área de transferência: imagem vira imagem colocada;
/// texto vai pro campo/parágrafo selecionado. Sem nada colável,
/// aviso curto — nunca silêncio.
pub(in super::super) fn colar_area_transferencia(app: &Compartilhado, widgets: &Tela) {
    let clipboard = widgets.area.clipboard();
    let formatos = clipboard.formats();
    if formatos.contains_type(gtk4::gdk::Texture::static_type()) {
        let app = app.clone();
        let widgets = widgets.clone();
        clipboard.read_texture_async(None::<&gtk4::gio::Cancellable>, move |resultado| {
            match resultado {
                Ok(Some(textura)) => {
                    let bytes = textura.save_to_png_bytes();
                    match super::super::acoes::pixels_de_bytes(&bytes) {
                        Ok((largura, altura, rgba)) => super::super::acoes::inserir_pixels(
                            &app, &widgets, largura, altura, rgba,
                        ),
                        Err(erro) => status(&widgets, &erro),
                    }
                }
                _ => status(&widgets, app.borrow().textos().nada_para_colar),
            }
        });
        return;
    }
    let app = app.clone();
    let widgets = widgets.clone();
    clipboard.read_text_async(None::<&gtk4::gio::Cancellable>, move |resultado| {
        match resultado {
            Ok(Some(texto)) if !texto.trim().is_empty() => {
                flush_editor(&app, &widgets);
                let mut a = app.borrow_mut();
                // Colar respeita a permissão do alvo/mesa:
                // campo é preencher, bloco/caixa é modificar.
                let permitido = match a.selecao {
                    Selecao::Campo(_) => a.pode_preencher(),
                    Selecao::Bloco(_) => a.pode_modificar(),
                    _ if a.mesa == Mesa::Editar => a.pode_modificar(),
                    _ => a.pode_preencher(),
                };
                if !permitido {
                    let aviso = a.textos().pdf_nao_permite_alteracao;
                    drop(a);
                    status(&widgets, aviso);
                    return;
                }
                // Colar o mesmo texto por cima: sem passo
                // fantasma no desfazer.
                let igual = match a.selecao {
                    Selecao::Campo(i) => a
                        .estado
                        .campos
                        .get(i)
                        .is_some_and(|c| c.texto == texto.trim()),
                    Selecao::Bloco(i) => a
                        .estado
                        .blocos
                        .get(i)
                        .is_some_and(|b| b.texto == texto.trim()),
                    _ => false,
                };
                if igual {
                    drop(a);
                    atualizar(&app, &widgets);
                    return;
                }
                a.cortando = None;
                a.selecao_area = None;
                a.registrar();
                match a.selecao {
                    Selecao::Campo(i) => {
                        if let Some(campo) = a.estado.campos.get_mut(i) {
                            campo.texto = texto.trim().to_string();
                        }
                    }
                    Selecao::Bloco(i) => {
                        if let Some(bloco) = a.estado.blocos.get_mut(i) {
                            bloco.texto = texto.trim().to_string();
                            bloco.trechos.clear();
                        }
                    }
                    _ if a.mesa == Mesa::Editar => {
                        // Branco na mesa Editar: caixa de texto
                        // inserida, não campo de preencher.
                        let (largura_pag, altura_pag) = a.tamanho_pagina();
                        let pagina = a.pagina;
                        let margens = a.estado.margens;
                        let mut formato = a.config.formato_padrao.clone();
                        formato.cor = Cor::PRETO;
                        let mut bloco = Bloco::caixa_texto_no_ponto(
                            pagina,
                            (margens.esquerda, altura_pag / 2.0),
                            (largura_pag, altura_pag),
                            formato,
                        );
                        bloco.texto = texto.trim().to_string();
                        a.estado.blocos.push(bloco);
                        let nova = a.estado.blocos.len() - 1;
                        a.selecionar_unico(Selecao::Bloco(nova));
                    }
                    _ => {
                        // Branco na mesa Preencher: texto colado
                        // vira campo movível no meio da página.
                        let (largura_pag, altura_pag) = a.tamanho_pagina();
                        let pagina = a.pagina;
                        let margens = a.estado.margens;
                        let formato_padrao = a.config.formato_padrao.clone();
                        a.estado.campos.push(Campo {
                            pagina,
                            pagina_original: pagina,
                            area: Retangulo::new(
                                margens.esquerda,
                                altura_pag / 2.0,
                                (largura_pag - margens.esquerda - margens.direita).max(72.0),
                                16.0,
                            ),
                            rotulo: String::new(),
                            texto: texto.trim().to_string(),
                            formato: formato_padrao,
                            texto_original: String::new(),
                            deslocamento: (0.0, 0.0),
                            apagado: false,
                            valor_no_fluxo: false,
                        });
                        let nova = a.estado.campos.len() - 1;
                        a.selecionar_unico(Selecao::Campo(nova));
                    }
                }
                drop(a);
                atualizar(&app, &widgets);
            }
            _ => status(&widgets, app.borrow().textos().nada_para_colar),
        }
    });
}

/// Menu de contexto nomeado conforme onde clicou: só ações que
/// o programa já tem. Permissão do PDF desabilita o que não
/// pode (visível, sem silêncio). Esc fecha (Popover autohide).
/// Copiar seleção de área: imagem única copia a imagem;
/// senão texto dos parágrafos/campos selecionados.
pub(in super::super) fn copiar_selecao(app: &Compartilhado, widgets: &Tela) {
    let (texto, imagem) = {
        let a = app.borrow();
        let Some(sel) = &a.selecao_area else { return };
        let mut partes: Vec<String> = Vec::new();
        for &i in &sel.blocos {
            if let Some(b) = a.estado.blocos.get(i)
                && !b.texto.trim().is_empty()
            {
                partes.push(b.texto.clone());
            }
        }
        for &i in &sel.campos {
            if let Some(c) = a.estado.campos.get(i)
                && !c.texto.trim().is_empty()
            {
                partes.push(c.texto.clone());
            }
        }
        let imagem = if partes.is_empty() && sel.imagens.len() == 1 {
            a.estado.imagens.get(sel.imagens[0]).and_then(|img| {
                if img.rgba.is_empty() {
                    None
                } else {
                    Some((img.largura_px, img.altura_px, img.rgba.clone()))
                }
            })
        } else {
            None
        };
        (partes.join("\n"), imagem)
    };
    if let Some((largura, altura, rgba)) = imagem {
        let bytes = gtk4::glib::Bytes::from(&rgba[..]);
        let textura = gtk4::gdk::MemoryTexture::new(
            largura as i32,
            altura as i32,
            gtk4::gdk::MemoryFormat::R8g8b8a8,
            &bytes,
            largura as usize * 4,
        );
        widgets.area.clipboard().set_texture(&textura);
    } else if !texto.is_empty() {
        copiar_para_area(widgets, &texto);
    }
}

/// Apagar selecionados: desfazível, permissão do PDF manda
/// com aviso curto. Parágrafo apagado sai da cópia como nas
/// outras edições; campo limpa o preenchido; imagem some.
pub(in super::super) fn apagar_selecao(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    let Some(sel) = a.selecao_area.clone() else {
        return;
    };
    if sel.vazia() {
        return;
    }
    // Apagar seleção respeita a permissão de cada categoria:
    // bloco/forma/original é modificar, campo/caixinha é
    // preencher. Sem a permissão da categoria presente,
    // nada apaga (não apaga metade calado).
    let precisa_modificar =
        !sel.blocos.is_empty() || !sel.formas.is_empty() || !sel.originais.is_empty();
    let precisa_preencher = !sel.campos.is_empty() || !sel.caixinhas.is_empty();
    if (precisa_modificar && !a.pode_modificar())
        || (precisa_preencher && !a.pode_preencher())
        || (!a.pode_modificar() && !a.pode_preencher())
    {
        let aviso = a.textos().pdf_nao_permite_alteracao;
        drop(a);
        status(widgets, aviso);
        return;
    }
    a.registrar();
    for &i in &sel.caixinhas {
        if let Some(caixa) = a.estado.caixinhas.get_mut(i) {
            caixa.marcada = false;
            caixa.texto.clear();
        }
    }
    // Caixa inserida sai da lista; bloco do documento vira
    // lápide (cópia omite, desfazer volta) mas a área some
    // de vez da tela — igual ao Excluir bloco.
    let mut inseridas: Vec<usize> = sel
        .blocos
        .iter()
        .copied()
        .filter(|&i| {
            a.estado
                .blocos
                .get(i)
                .map(|b| b.eh_inserido())
                .unwrap_or(false)
        })
        .collect();
    inseridas.sort_unstable_by(|x, y| y.cmp(x));
    for &i in &sel.blocos {
        if let Some(b) = a.estado.blocos.get_mut(i)
            && !b.eh_inserido()
        {
            b.texto = String::new();
            b.trechos.clear();
            b.deslocamento = (0.0, 0.0);
            b.largura_extra = 0.0;
        }
    }
    for i in inseridas {
        if i < a.estado.blocos.len() {
            a.estado.blocos.remove(i);
        }
    }
    for &i in &sel.campos {
        if let Some(c) = a.estado.campos.get_mut(i) {
            // Mesmo reset do Excluir preenchimento.
            c.texto = String::new();
            c.deslocamento = (0.0, 0.0);
            c.pagina = c.pagina_original;
        }
    }
    for &i in &sel.imagens {
        if let Some(img) = a.estado.imagens.get_mut(i) {
            img.apagada = true;
        }
    }
    for &i in &sel.formas {
        if let Some(forma) = a.estado.formas.get_mut(i) {
            forma.apagada = true;
        }
    }
    for &i in &sel.originais {
        if let Some(original) = a.imagens_originais.get(i).cloned() {
            a.estado.imagens.push(Imagem {
                pagina: original.pagina,
                area: original.area,
                largura_px: 0,
                altura_px: 0,
                rgba: std::sync::Arc::from([] as [u8; 0]),
                original: Some(original.clone()),
                cobrir_original: Some(original.area),
                cobrir_pagina: Some(original.pagina),
                substituir: false,
                apagada: true,
                rotacao: 0,
                brilho: 0.0,
                contraste: 0.0,
                saturacao: 1.0,
                preto_branco: false,
                transparencia: 0.0,
                corte: None,
                sombra: 0.0,
                sombra_distancia: 8.0,
                sombra_direcao: 45.0,
                sombra_suavidade: 0.0,
            });
        }
    }
    a.cortando = None;
    a.selecionar_unico(Selecao::Nenhuma);
    drop(a);
    atualizar(app, widgets);
}

pub(in super::super) fn mostrar_menu_clique(app: &Compartilhado, widgets: &Tela, x: f64, y: f64) {
    flush_editor(app, widgets);
    let (ox, oy) = origem_visual(app, widgets);
    // Menu da seleção só com o clique DENTRO do retângulo
    // dela: fora, o clique direito acerta o alvo de baixo
    // (antes qualquer clique direito com seleção aberta
    // mostrava o menu da seleção, mesmo longe dela).
    let dentro_selecao = {
        let a = app.borrow();
        match a.selecao_area.as_ref().filter(|sel| !sel.vazia()) {
            Some(sel) => {
                let pagina = a.pagina_em_y(y - oy);
                let (px, py) = a.origem_pagina(sel.pagina);
                let ponto = ((x - ox - px) / a.zoom, (y - oy - py) / a.zoom);
                pagina == sel.pagina && sel.retangulo.contem(ponto.0, ponto.1)
            }
            None => false,
        }
    };
    let selecao = if dentro_selecao {
        Selecao::Nenhuma
    } else {
        super::super::clique::selecionar_alvo(app, widgets, x - ox, y - oy)
    };
    let (textos, contexto, texto_alvo) = {
        let a = app.borrow();
        if a.documento.is_none() {
            return;
        }
        let texto_alvo = match selecao {
            Selecao::Campo(i) => a
                .estado
                .campos
                .get(i)
                .map(|c| c.texto.clone())
                .unwrap_or_default(),
            Selecao::Bloco(i) => a
                .estado
                .blocos
                .get(i)
                .map(|b| b.texto.clone())
                .unwrap_or_default(),
            _ => String::new(),
        };
        // Seleção de área: copiar só com texto ou imagem
        // única copiável; apagar pede a permissão de cada
        // categoria presente (igual ao apagar_selecao).
        let (selecao_tem_texto, selecao_imagem_copiavel, apagar_permitido) =
            match a.selecao_area.as_ref().filter(|_| dentro_selecao) {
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
                    let permitido = (!precisa_modificar || a.pode_modificar())
                        && (!precisa_preencher || a.pode_preencher())
                        && (a.pode_modificar() || a.pode_preencher());
                    (tem_texto, imagem_copiavel, permitido)
                }
                None => (false, false, false),
            };
        let contexto = ContextoMenu {
            pode_preencher: a.pode_preencher(),
            pode_modificar: a.pode_modificar(),
            tem_texto: dentro_selecao && selecao_tem_texto || !texto_alvo.is_empty(),
            tem_preenchimento: match selecao {
                // Excluir preenchimento só com valor pra
                // excluir: texto, texto deslocado ou X marcado.
                Selecao::Campo(i) => a.estado.campos.get(i).is_some_and(|c| {
                    !c.texto.is_empty()
                        || c.deslocamento != (0.0, 0.0)
                        || c.pagina != c.pagina_original
                }),
                Selecao::Caixinha(i) => a
                    .estado
                    .caixinhas
                    .get(i)
                    .is_some_and(|c| c.marcada || !c.texto.is_empty()),
                _ => false,
            },
            bloco_editado: match selecao {
                Selecao::Bloco(i) => a.estado.blocos.get(i).is_some_and(|b| b.foi_editado()),
                _ => false,
            },
            bloco_inserido: match selecao {
                Selecao::Bloco(i) => a.estado.blocos.get(i).is_some_and(|b| b.eh_inserido()),
                _ => false,
            },
            imagem_do_documento: match selecao {
                Selecao::ImagemOriginal(_) => true,
                Selecao::Imagem(i) => a
                    .estado
                    .imagens
                    .get(i)
                    .is_some_and(|img| img.original.is_some()),
                _ => false,
            },
            imagem_copiavel: dentro_selecao && selecao_imagem_copiavel
                || match selecao {
                    Selecao::Imagem(i) => a
                        .estado
                        .imagens
                        .get(i)
                        .is_some_and(|img| !img.rgba.is_empty()),
                    _ => false,
                },
            apagar_selecao_permitido: apagar_permitido,
            branco_eh_editar: a.mesa == Mesa::Editar,
        };
        (a.textos(), contexto, texto_alvo)
    };
    let alvo = if dentro_selecao {
        AlvoMenu::SelecaoArea
    } else {
        match selecao {
            Selecao::Campo(_) => AlvoMenu::Campo,
            Selecao::Caixinha(_) => AlvoMenu::Caixinha,
            Selecao::Bloco(_) => AlvoMenu::Bloco,
            Selecao::Imagem(_) | Selecao::ImagemOriginal(_) => AlvoMenu::Imagem,
            Selecao::Forma(_) => AlvoMenu::Forma,
            Selecao::Nenhuma => AlvoMenu::Branco,
        }
    };
    // Destrutivo separado do resto por uma linha, quando
    // há item antes dele no mesmo menu.
    let destrutivo = |decidido: ItemDecidido| {
        matches!(
            decidido,
            ItemDecidido::ApagarSelecionados
                | ItemDecidido::ExcluirPreenchimento
                | ItemDecidido::ApagarCampo
                | ItemDecidido::ApagarBloco
                | ItemDecidido::ApagarCaixaTexto
                | ItemDecidido::ApagarImagem
        )
    };
    let mut itens: Vec<ItemMenu> = Vec::new();
    let mut separou = false;
    for (decidido, sensivel) in itens_do_alvo(alvo, &contexto) {
        if destrutivo(decidido) && !itens.is_empty() && !separou {
            itens.push(ItemMenu::Separador);
            separou = true;
        }
        let texto = texto_alvo.clone();
        itens.push(match decidido {
            ItemDecidido::Copiar => item(textos.copiar, "copy", Some("Ctrl+C"), sensivel, {
                move |app, widgets| {
                    if dentro_selecao {
                        copiar_selecao(app, widgets)
                    } else {
                        copiar_atual(app, widgets)
                    }
                }
            }),
            ItemDecidido::ApagarSelecionados => item(
                textos.apagar_selecionados,
                "trash",
                Some("Delete"),
                sensivel,
                apagar_selecao,
            ),
            ItemDecidido::LimparSelecao => item(
                textos.limpar_selecao,
                "eraser",
                Some("Esc"),
                sensivel,
                |app, widgets| {
                    app.borrow_mut().selecao_area = None;
                    atualizar(app, widgets);
                },
            ),
            ItemDecidido::Preencher => {
                item(textos.preencher, "forms", None, sensivel, editar_selecao)
            }
            ItemDecidido::DataHoje => item(
                textos.data_de_hoje,
                "calendar",
                None,
                sensivel,
                inserir_data,
            ),
            ItemDecidido::MarcarCaixinha => item(
                textos.marcar_caixinha,
                "forms",
                None,
                sensivel,
                |app, widgets| aplicar_barra(app, widgets, AcaoBarra::AlternarCaixinha),
            ),
            ItemDecidido::CopiarTexto => item(
                textos.copiar_texto,
                "copy",
                Some("Ctrl+C"),
                sensivel,
                move |_, widgets| copiar_para_area(widgets, &texto),
            ),
            ItemDecidido::Colar => item(
                textos.colar,
                "clipboard",
                Some("Ctrl+V"),
                sensivel,
                colar_area_transferencia,
            ),
            ItemDecidido::ExcluirPreenchimento => item(
                textos.excluir_preenchimento,
                "trash",
                Some("Delete"),
                sensivel,
                |app, widgets| aplicar_barra(app, widgets, AcaoBarra::ExcluirPreenchimento),
            ),
            // Excluir o campo inteiro, como o Editar exclui o
            // bloco — faltava no Preencher.
            ItemDecidido::ApagarCampo => item(
                textos.apagar_campo,
                "trash",
                Some("Shift+Delete"),
                sensivel,
                |app, widgets| aplicar_barra(app, widgets, AcaoBarra::ApagarCampo),
            ),
            ItemDecidido::EditarTexto => item(
                textos.editar_texto,
                "pencil",
                None,
                sensivel,
                editar_selecao,
            ),
            ItemDecidido::RestaurarOriginal => item(
                textos.restaurar_texto_original,
                "arrow-back-up",
                None,
                sensivel,
                |app, widgets| {
                    let mut a = app.borrow_mut();
                    if let Selecao::Bloco(i) = a.selecao
                        && a.estado.blocos.get(i).is_some_and(|b| {
                            b.texto != b.texto_original
                                || b.formato != b.formato_original
                                || b.trechos != b.trechos_originais
                                || b.deslocamento != (0.0, 0.0)
                        })
                    {
                        a.registrar();
                        if let Some(bloco) = a.estado.blocos.get_mut(i) {
                            bloco.texto = bloco.texto_original.clone();
                            bloco.formato = bloco.formato_original.clone();
                            bloco.trechos = bloco.trechos_originais.clone();
                            bloco.deslocamento = (0.0, 0.0);
                        }
                    }
                    drop(a);
                    atualizar(app, widgets);
                },
            ),
            ItemDecidido::ApagarBloco => item(
                textos.apagar_bloco,
                "trash",
                Some("Delete"),
                sensivel,
                apagar_bloco,
            ),
            ItemDecidido::ApagarCaixaTexto => item(
                textos.apagar_caixa_texto,
                "trash",
                Some("Delete"),
                sensivel,
                apagar_bloco,
            ),
            ItemDecidido::CortarImagem => item(
                textos.cortar_imagem,
                "crop",
                None,
                sensivel,
                |app, widgets| aplicar_barra(app, widgets, AcaoBarra::CortarImagem),
            ),
            ItemDecidido::GirarDireita => item(
                textos.girar_direita,
                "rotate-clockwise",
                None,
                sensivel,
                |app, widgets| girar_imagem(app, widgets, 90),
            ),
            ItemDecidido::SubstituirImagem => item(
                textos.substituir_imagem,
                "photo",
                None,
                sensivel,
                escolher_imagem,
            ),
            ItemDecidido::ApagarImagem => item(
                textos.apagar_imagem,
                "trash",
                Some("Delete"),
                sensivel,
                apagar_imagem,
            ),
            // Propriedades por último (decisão de produto).
            ItemDecidido::Propriedades => {
                item(
                    textos.propriedades,
                    "info-circle",
                    None,
                    sensivel,
                    |app, widgets| {
                        // Abre de verdade: lateral visível, aba
                        // Propriedades na frente (antes só trocava o
                        // texto de status e parecia morto).
                        {
                            let mut nova = app.borrow().config.clone();
                            nova.painel_oculto = false;
                            if nova.salvar().is_ok() {
                                app.borrow_mut().config = nova;
                            } else {
                                app.borrow_mut().config.painel_oculto = false;
                            }
                        }
                        let textos = app.borrow().textos();
                        widgets.barra.mostrar_propriedades(textos);
                        atualizar(app, widgets);
                    },
                )
            }
            ItemDecidido::ApagarForma => item(
                textos.apagar_forma,
                "trash",
                Some("Delete"),
                sensivel,
                apagar_forma,
            ),
            ItemDecidido::InserirCaixaTexto => item(
                textos.inserir_caixa_texto,
                "cursor-text",
                None,
                sensivel,
                inserir_caixa_texto,
            ),
            ItemDecidido::InserirImagem => item(
                textos.inserir_imagem,
                "photo",
                None,
                sensivel,
                escolher_imagem,
            ),
            ItemDecidido::InserirPaginaBranco => item(
                textos.inserir_pagina_branco,
                "files",
                None,
                sensivel,
                inserir_pagina_branco,
            ),
        });
    }

    let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    caixa.set_margin_top(6);
    caixa.set_margin_bottom(6);
    caixa.set_margin_start(6);
    caixa.set_margin_end(6);
    caixa.add_css_class("menu-itens");
    // Menu abre neutro: sem item destacado/pressionado. O
    // popover nasce sob o ponteiro (perto da borda de baixo,
    // o último item fica embaixo dele) e o soltar do botão
    // direito vazava como clique rápido nesse item. A
    // classe segura hover/active/focus até o ponteiro se
    // mexer de verdade dentro do menu, e a guarda abaixo
    // ignora clique sem movimento logo após abrir.
    caixa.add_css_class("sem-hover");
    let abertura = std::time::Instant::now();
    let mexeu = Rc::new(Cell::new(false));
    {
        let caixa2 = caixa.clone();
        let mexeu2 = mexeu.clone();
        let movimento = gtk4::EventControllerMotion::new();
        movimento.connect_motion(move |_, _, _| {
            mexeu2.set(true);
            caixa2.remove_css_class("sem-hover");
        });
        caixa.add_controller(movimento);
    }
    ligar_setas_menu(&caixa);
    let popover = gtk4::Popover::new();
    popover.set_direction(if app.borrow().idioma.direita_para_esquerda() {
        gtk4::TextDirection::Rtl
    } else {
        gtk4::TextDirection::Ltr
    });
    popover.set_parent(&widgets.area);
    // Bico triangular apontando pro botão/ponto (preferência de produto).
    super::super::icones::com_bico(&popover);
    popover.set_pointing_to(Some(&gtk4::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    for linha_menu in itens {
        let ItemMenu::Item {
            rotulo,
            icone,
            atalho,
            sensivel,
            acao,
        } = linha_menu
        else {
            caixa.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
            continue;
        };
        let linha = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        linha.append(&icones::imagem(icone, 16));
        let nome = gtk4::Label::new(Some(&rotulo));
        nome.set_xalign(0.0);
        nome.set_hexpand(true);
        linha.append(&nome);
        if let Some(atalho) = atalho {
            let dica = gtk4::Label::new(Some(atalho));
            dica.add_css_class("dim-label");
            linha.append(&dica);
        }
        let botao = gtk4::Button::new();
        botao.set_child(Some(&linha));
        botao.add_css_class("flat");
        botao.set_sensitive(sensivel);
        let app = app.clone();
        let widgets = widgets.clone();
        let popover2 = popover.clone();
        let mexeu2 = mexeu.clone();
        botao.connect_clicked(move |_| {
            // Clique fantasma da abertura: sem movimento do
            // ponteiro dentro do menu e colado no abrir, é o
            // soltar do botão direito vazando pro item que
            // nasceu embaixo dele — ignora, sem fechar.
            if !mexeu2.get() && abertura.elapsed() < std::time::Duration::from_millis(400) {
                return;
            }
            popover2.popdown();
            acao(&app, &widgets);
        });
        caixa.append(&botao);
    }
    popover.set_child(Some(&caixa));
    popover.connect_closed(|p| p.unparent());
    popover.popup();
    // Foco na caixa (invisível), pra seta do teclado entrar
    // no menu sem destacar item nenhum.
    caixa.set_focusable(true);
    caixa.grab_focus();
    // Nada de focar o primeiro item: menu neutro, foco só
    // entra pela seta do teclado ou pelo ponteiro mexendo.
    // O enter sintético pode chegar depois do popup e
    // reacender o item sob o ponteiro: limpa no idle
    // enquanto ninguém mexeu lá dentro.
    let popover2 = popover.clone();
    let caixa2 = caixa.clone();
    let mexeu2 = mexeu.clone();
    gtk4::glib::idle_add_local_once(move || {
        if !popover2.is_visible() || mexeu2.get() {
            return;
        }
        let mut filho = caixa2.first_child();
        while let Some(atual) = filho {
            if let Ok(botao) = atual.clone().downcast::<gtk4::Button>() {
                botao.unset_state_flags(gtk4::StateFlags::PRELIGHT | gtk4::StateFlags::ACTIVE);
            }
            filho = atual.next_sibling();
        }
    });
}

/// Menu Editar → Copiar: seleção de área, senão o texto do
/// parágrafo/campo selecionado ou a imagem colocada
/// selecionada (a seleção de área com uma imagem já
/// copiava a imagem; a imagem sozinha, não).
pub(in super::super) fn copiar_atual(app: &Compartilhado, widgets: &Tela) {
    if app
        .borrow()
        .selecao_area
        .as_ref()
        .map(|sel| !sel.vazia())
        .unwrap_or(false)
    {
        copiar_selecao(app, widgets);
        return;
    }
    let (texto, imagem) = {
        let a = app.borrow();
        match a.selecao {
            Selecao::Bloco(i) => (a.estado.blocos.get(i).map(|b| b.texto.clone()), None),
            Selecao::Campo(i) => (a.estado.campos.get(i).map(|c| c.texto.clone()), None),
            Selecao::Imagem(i) => (
                None,
                a.estado.imagens.get(i).and_then(|img| {
                    if img.rgba.is_empty() {
                        None
                    } else {
                        Some((img.largura_px, img.altura_px, img.rgba.clone()))
                    }
                }),
            ),
            _ => (None, None),
        }
    };
    if let Some((largura, altura, rgba)) = imagem {
        let bytes = gtk4::glib::Bytes::from(&rgba[..]);
        let textura = gtk4::gdk::MemoryTexture::new(
            largura as i32,
            altura as i32,
            gtk4::gdk::MemoryFormat::R8g8b8a8,
            &bytes,
            largura as usize * 4,
        );
        widgets.area.clipboard().set_texture(&textura);
    } else if let Some(texto) = texto.filter(|t| !t.is_empty()) {
        copiar_para_area(widgets, &texto);
    }
}

/// Menu Editar → Apagar seleção: seleção de área, senão o
/// elemento selecionado — forma, bloco de texto ou imagem
/// (o Delete da folha faz o mesmo).
pub(in super::super) fn apagar_atual(app: &Compartilhado, widgets: &Tela) {
    if app
        .borrow()
        .selecao_area
        .as_ref()
        .map(|sel| !sel.vazia())
        .unwrap_or(false)
    {
        apagar_selecao(app, widgets);
    } else if matches!(app.borrow().selecao, Selecao::Forma(_)) {
        apagar_forma(app, widgets);
    } else if matches!(app.borrow().selecao, Selecao::Bloco(_)) {
        apagar_bloco(app, widgets);
    } else if matches!(
        app.borrow().selecao,
        Selecao::Campo(_) | Selecao::Caixinha(_)
    ) {
        // Delete no campo/caixinha exclui o preenchimento,
        // não a linha nem a caixinha.
        aplicar_barra(app, widgets, AcaoBarra::ExcluirPreenchimento);
    } else {
        apagar_imagem(app, widgets);
    }
}
