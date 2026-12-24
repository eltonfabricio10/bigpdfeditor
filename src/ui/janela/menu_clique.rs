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

pub(super) type ItemMenu = (
    String,
    Option<&'static str>,
    bool,
    Box<dyn Fn(&Compartilhado, &Tela)>,
);

pub(in super::super) fn item(
    rotulo: &str,
    atalho: Option<&'static str>,
    sensivel: bool,
    acao: impl Fn(&Compartilhado, &Tela) + 'static,
) -> ItemMenu {
    (rotulo.to_string(), atalho, sensivel, Box::new(acao))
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
                _ => status(&widgets, app.borrow().textos().pdf_nao_permite_alteracao),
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
                if !a.pode_preencher() && !a.pode_modificar() {
                    let aviso = a.textos().pdf_nao_permite_alteracao;
                    drop(a);
                    status(&widgets, aviso);
                    return;
                }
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
                    _ => {
                        // Branco: texto colado vira campo de texto
                        // movível no meio da página.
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
                        });
                        a.selecao = Selecao::Campo(a.estado.campos.len() - 1);
                    }
                }
                drop(a);
                atualizar(&app, &widgets);
            }
            _ => status(&widgets, app.borrow().textos().pdf_nao_permite_alteracao),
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
    if !a.pode_modificar() && !a.pode_preencher() {
        let aviso = a.textos().pdf_nao_permite_alteracao;
        drop(a);
        status(widgets, aviso);
        return;
    }
    a.registrar();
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
    a.selecao_area = None;
    a.selecao = Selecao::Nenhuma;
    drop(a);
    atualizar(app, widgets);
}

pub(in super::super) fn mostrar_menu_clique(app: &Compartilhado, widgets: &Tela, x: f64, y: f64) {
    flush_editor(app, widgets);
    let (ox, oy) = origem_visual(app, widgets);
    // Dentro do retângulo de seleção: menu da seleção.
    let dentro_selecao = {
        let a = app.borrow();
        a.selecao_area
            .as_ref()
            .map(|sel| !sel.vazia())
            .unwrap_or(false)
    };
    let selecao = if dentro_selecao {
        Selecao::Nenhuma
    } else {
        super::super::clique::selecionar_alvo(app, widgets, x - ox, y - oy)
    };
    let (
        textos,
        pode_preencher,
        pode_modificar,
        texto_alvo,
        bloco_editado,
        bloco_inserido,
        tem_preenchimento,
    ) = {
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
        let bloco_editado = match selecao {
            Selecao::Bloco(i) => a
                .estado
                .blocos
                .get(i)
                .map(|b| b.foi_editado())
                .unwrap_or(false),
            _ => false,
        };
        let bloco_inserido = match selecao {
            Selecao::Bloco(i) => a
                .estado
                .blocos
                .get(i)
                .map(|b| b.eh_inserido())
                .unwrap_or(false),
            _ => false,
        };
        // Excluir preenchimento só acende com valor pra
        // excluir: texto, texto deslocado ou X marcado.
        let tem_preenchimento = match selecao {
            Selecao::Campo(i) => {
                a.estado.campos.get(i).map(|c| {
                    !c.texto.is_empty()
                        || c.deslocamento != (0.0, 0.0)
                        || c.pagina != c.pagina_original
                }) == Some(true)
            }
            Selecao::Caixinha(i) => a
                .estado
                .caixinhas
                .get(i)
                .map(|c| c.marcada || !c.texto.is_empty())
                .unwrap_or(false),
            _ => false,
        };
        (
            a.textos(),
            a.pode_preencher(),
            a.pode_modificar(),
            texto_alvo,
            bloco_editado,
            bloco_inserido,
            tem_preenchimento,
        )
    };
    let mut itens: Vec<ItemMenu> = Vec::new();
    if dentro_selecao {
        itens.push(item(textos.copiar, Some("Ctrl+C"), true, |app, widgets| {
            copiar_selecao(app, widgets)
        }));
        itens.push(item(
            textos.apagar_selecionados,
            Some("Delete"),
            pode_modificar || pode_preencher,
            apagar_selecao,
        ));
        itens.push(item(
            textos.limpar_selecao,
            Some("Esc"),
            true,
            |app, widgets| {
                app.borrow_mut().selecao_area = None;
                atualizar(app, widgets);
            },
        ));
    }
    match selecao {
        Selecao::Campo(_) => {
            itens.push(item(textos.preencher, None, pode_preencher, editar_selecao));
            itens.push(item(
                textos.data_de_hoje,
                None,
                pode_preencher,
                inserir_data,
            ));
            itens.push(item(
                textos.assinatura,
                None,
                pode_preencher,
                inserir_assinatura,
            ));
            itens.push(item(
                textos.excluir_preenchimento,
                Some("Delete"),
                pode_preencher && tem_preenchimento,
                |app, widgets| aplicar_barra(app, widgets, AcaoBarra::ExcluirPreenchimento),
            ));
            let texto = texto_alvo.clone();
            itens.push(item(
                textos.copiar_texto,
                Some("Ctrl+C"),
                !texto.is_empty(),
                move |_, widgets| copiar_para_area(widgets, &texto),
            ));
        }
        Selecao::Caixinha(_) => {
            itens.push(item(
                textos.excluir_preenchimento,
                Some("Delete"),
                pode_preencher && tem_preenchimento,
                |app, widgets| aplicar_barra(app, widgets, AcaoBarra::ExcluirPreenchimento),
            ));
        }
        Selecao::Bloco(_) => {
            itens.push(item(
                textos.editar_texto,
                None,
                pode_modificar,
                editar_selecao,
            ));
            let texto = texto_alvo.clone();
            itens.push(item(
                textos.copiar_texto,
                Some("Ctrl+C"),
                !texto.is_empty(),
                move |_, widgets| copiar_para_area(widgets, &texto),
            ));
            for (rotulo, tipo) in [
                (textos.centro_horizontal, 0u8),
                (textos.centro_vertical, 1),
                (textos.margem_esquerda, 2),
                (textos.margem_direita, 3),
            ] {
                itens.push(item(
                    &format!("{}: {rotulo}", textos.alinhar_na_folha),
                    None,
                    pode_modificar,
                    move |app, widgets| aplicar_barra(app, widgets, AcaoBarra::AlinharFolha(tipo)),
                ));
            }
            // Excluir o bloco inteiro sempre — intacto,
            // editado ou caixa inserida.
            itens.push(item(
                if bloco_inserido {
                    textos.apagar_caixa_texto
                } else {
                    textos.apagar_bloco
                },
                Some("Delete"),
                pode_modificar,
                apagar_bloco,
            ));
            if bloco_editado && !bloco_inserido {
                itens.push(item(
                    textos.restaurar_texto_original,
                    None,
                    pode_modificar,
                    |app, widgets| {
                        let mut a = app.borrow_mut();
                        if let Selecao::Bloco(i) = a.selecao {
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
                ));
            }
        }
        Selecao::Imagem(_) | Selecao::ImagemOriginal(_) => {
            itens.push(item(
                textos.cortar_imagem,
                None,
                pode_modificar,
                |app, widgets| aplicar_barra(app, widgets, AcaoBarra::CortarImagem),
            ));
            itens.push(item(
                textos.girar_direita,
                None,
                pode_modificar,
                |app, widgets| girar_imagem(app, widgets, 90),
            ));
            itens.push(item(
                textos.substituir_imagem,
                None,
                pode_modificar,
                escolher_imagem,
            ));
            itens.push(item(
                textos.apagar_imagem,
                Some("Delete"),
                pode_modificar,
                apagar_imagem,
            ));
            for (rotulo, tipo) in [
                (textos.centro_horizontal, 0u8),
                (textos.centro_vertical, 1),
                (textos.margem_esquerda, 2),
                (textos.margem_direita, 3),
            ] {
                itens.push(item(
                    &format!("{}: {rotulo}", textos.alinhar_na_folha),
                    None,
                    pode_modificar,
                    move |app, widgets| aplicar_barra(app, widgets, AcaoBarra::AlinharFolha(tipo)),
                ));
            }
            // Propriedades por último (decisão do Elton).
            itens.push(item(textos.propriedades, None, true, |app, widgets| {
                // Abre de verdade: lateral visível, aba
                // Propriedades na frente (antes só trocava o
                // texto de status e parecia morto).
                {
                    let mut a = app.borrow_mut();
                    a.config.painel_oculto = false;
                    let _ = a.config.salvar();
                }
                let textos = app.borrow().textos();
                widgets.barra.mostrar_propriedades(textos);
                atualizar(app, widgets);
            }));
        }
        Selecao::Forma(_) => {
            itens.push(item(
                textos.apagar_forma,
                Some("Delete"),
                pode_modificar,
                apagar_forma,
            ));
        }
        Selecao::Nenhuma if dentro_selecao => {}
        Selecao::Nenhuma => {
            itens.push(item(
                textos.inserir_caixa_texto,
                None,
                pode_modificar,
                inserir_caixa_texto,
            ));
            itens.push(item(
                textos.inserir_imagem,
                None,
                pode_preencher,
                escolher_imagem,
            ));
            itens.push(item(
                textos.inserir_pagina_branco,
                None,
                pode_modificar,
                inserir_pagina_branco,
            ));
            itens.push(item(
                textos.duplicar_pagina,
                None,
                pode_modificar,
                duplicar_pagina,
            ));
            itens.push(item(
                textos.girar_pagina,
                None,
                pode_modificar,
                girar_pagina,
            ));
            for (rotulo, tipo) in [
                (textos.retangulo, bigpdfeditor::modelo::TipoForma::Retangulo),
                (textos.elipse, bigpdfeditor::modelo::TipoForma::Elipse),
                (textos.linha_forma, bigpdfeditor::modelo::TipoForma::Linha),
                (textos.seta, bigpdfeditor::modelo::TipoForma::Seta),
                (textos.triangulo, bigpdfeditor::modelo::TipoForma::Triangulo),
            ] {
                itens.push(item(
                    &format!("{}: {rotulo}", textos.inserir_forma),
                    None,
                    pode_modificar,
                    move |app, widgets| inserir_forma(app, widgets, tipo),
                ));
            }
            itens.push(item(
                textos.colar,
                Some("Ctrl+V"),
                pode_preencher || pode_modificar,
                colar_area_transferencia,
            ));
        }
    }

    let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    caixa.set_margin_top(6);
    caixa.set_margin_bottom(6);
    caixa.set_margin_start(6);
    caixa.set_margin_end(6);
    let popover = gtk4::Popover::new();
    popover.set_parent(&widgets.area);
    popover.set_has_arrow(false);
    popover.set_pointing_to(Some(&gtk4::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    let textos = app.borrow().textos();
    for (rotulo, atalho, sensivel, acao) in itens {
        let linha = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        // Ícone Tabler em cada item, igual ao menu principal.
        let icone = if rotulo == textos.copiar || rotulo == textos.copiar_texto {
            "copy"
        } else if rotulo == textos.apagar_selecionados
            || rotulo == textos.apagar_imagem
            || rotulo == textos.apagar_bloco
            || rotulo == textos.excluir_preenchimento
        {
            "trash"
        } else if rotulo == textos.limpar_selecao {
            "eraser"
        } else if rotulo == textos.data_de_hoje {
            "calendar"
        } else if rotulo == textos.assinatura {
            "signature"
        } else if rotulo == textos.inserir_caixa_texto {
            "cursor-text"
        } else if rotulo == textos.inserir_imagem || rotulo == textos.substituir_imagem {
            "photo"
        } else if rotulo == textos.apagar_caixa_texto || rotulo == textos.apagar_forma {
            "trash"
        } else if rotulo.contains(textos.retangulo) {
            "square"
        } else if rotulo.contains(textos.elipse) {
            "circle"
        } else if rotulo.contains(textos.seta) {
            "arrow-narrow-right"
        } else if rotulo.contains(textos.triangulo) {
            "triangle"
        } else if rotulo.contains(textos.linha_forma) {
            "line"
        } else if rotulo == textos.duplicar_pagina {
            "copy-plus"
        } else if rotulo == textos.inserir_pagina_branco {
            "files"
        } else if rotulo == textos.girar_pagina || rotulo == textos.girar_direita {
            "rotate-clockwise"
        } else if rotulo == textos.cortar_imagem {
            "crop"
        } else if rotulo == textos.propriedades {
            "info-circle"
        } else if rotulo == textos.colar {
            "clipboard"
        } else if rotulo.contains(textos.centro_horizontal) {
            "layout-align-center"
        } else if rotulo.contains(textos.centro_vertical) {
            "layout-align-middle"
        } else if rotulo.contains(textos.margem_esquerda) {
            "layout-align-left"
        } else if rotulo.contains(textos.margem_direita) {
            "layout-align-right"
        } else if rotulo == textos.restaurar_texto_original {
            "arrow-back-up"
        } else if rotulo == textos.preencher {
            "forms"
        } else {
            // Editar texto.
            "pencil"
        };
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
        botao.connect_clicked(move |_| {
            popover2.popdown();
            acao(&app, &widgets);
        });
        caixa.append(&botao);
    }
    popover.set_child(Some(&caixa));
    popover.connect_closed(|p| p.unparent());
    popover.popup();
}

/// Menu Editar → Copiar: seleção de área, senão o texto do
/// parágrafo/campo selecionado.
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
    let texto = {
        let a = app.borrow();
        match a.selecao {
            Selecao::Bloco(i) => a.estado.blocos.get(i).map(|b| b.texto.clone()),
            Selecao::Campo(i) => a.estado.campos.get(i).map(|c| c.texto.clone()),
            _ => None,
        }
    };
    if let Some(texto) = texto.filter(|t| !t.is_empty()) {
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
