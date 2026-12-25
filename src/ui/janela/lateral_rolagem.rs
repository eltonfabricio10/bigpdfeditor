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

/// Recoloca a divisória na largura de abertura (260–280),
/// salvo se ele arrastou a divisória nesta abertura — aí a
/// largura da sessão manda. É o conserto da lateral
/// gigante: painel escondido fazia a divisória ir pro fim
/// e, ao mostrar (documento aberto depois do arranque,
/// lateral reaberta, janela maximizada), o painel pegava a
/// largura natural do conteúdo, sem teto nenhum.
pub(in super::super) fn recolocar_lateral_abertura(app: &Compartilhado, widgets: &Tela) {
    if widgets.painel_arrastado.get() || !widgets.painel.is_visible() {
        return;
    }
    let total = widgets.divisoria.width();
    if total < 640 {
        return;
    }
    let abertura = app
        .borrow()
        .config
        .painel_abertura()
        .clamp(260, 280.min((total - 320).max(260)));
    let painel_inicio = widgets
        .divisoria
        .start_child()
        .map(|f| f == widgets.painel.clone().upcast::<gtk4::Widget>())
        .unwrap_or(false);
    let posicao = if painel_inicio {
        abertura
    } else {
        (total - abertura).max(320)
    };
    if widgets.divisoria.position() != posicao {
        widgets.divisoria.set_position(posicao);
    }
}

/// Agenda a recolocação depois da alocação real (idle e
/// respiros curtos pro configure tardio do compositor ao
/// maximizar). Arrasto dele no meio cancela pelo flag.
fn agendar_recolocar_lateral(app: &Compartilhado, widgets: &Tela) {
    for atraso in [0u64, 150, 500] {
        let app = app.clone();
        let widgets = widgets.clone();
        gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(atraso), move || {
            recolocar_lateral_abertura(&app, &widgets);
        });
    }
}

pub(in super::super) fn aplicar_lateral(app: &Compartilhado, widgets: &Tela, tem_doc: bool) {
    let (esquerda, oculto, largura_painel) = {
        let a = app.borrow();
        (
            a.config.painel_esquerda,
            a.config.painel_oculto,
            a.config.painel_abertura(),
        )
    };
    let painel_eh_inicio = widgets
        .divisoria
        .start_child()
        .map(|f| f == widgets.painel.clone().upcast::<gtk4::Widget>())
        .unwrap_or(false);
    if esquerda != painel_eh_inicio {
        // Troca de lado sem perder documento nem edição: só
        // reparenta os dois filhos do divisor.
        let largura = if widgets.painel.width() > 0 {
            widgets.painel.width()
        } else {
            largura_painel
        }
        .clamp(180, 420.min((widgets.divisoria.width() - 320).max(180)));
        widgets.divisoria.set_start_child(None::<&gtk4::Widget>);
        widgets.divisoria.set_end_child(None::<&gtk4::Widget>);
        if esquerda {
            widgets.divisoria.set_start_child(Some(&widgets.painel));
            widgets.divisoria.set_end_child(Some(&widgets.sobreposicao));
            widgets.divisoria.set_resize_start_child(false);
            widgets.divisoria.set_resize_end_child(true);
            widgets.divisoria.set_position(largura);
        } else {
            widgets
                .divisoria
                .set_start_child(Some(&widgets.sobreposicao));
            widgets.divisoria.set_end_child(Some(&widgets.painel));
            widgets.divisoria.set_resize_start_child(true);
            widgets.divisoria.set_resize_end_child(false);
            let total = widgets.divisoria.width().max(640);
            widgets.divisoria.set_position((total - largura).max(320));
        }
    }
    let vai_mostrar = tem_doc && !oculto;
    let estava_visivel = widgets.painel.is_visible();
    if vai_mostrar && !estava_visivel {
        // Abertura nova: largura volta pro sensato, arrasto
        // da abertura anterior não vaza pra esta.
        widgets.painel_arrastado.set(false);
    }
    widgets.painel.set_visible(vai_mostrar);
    if vai_mostrar && !widgets.painel_arrastado.get() {
        // Agora (posição antes da alocação) e depois dela:
        // zoom, dropdown, maximizar ou abrir documento não
        // podem deixar a lateral fora de 260–280.
        recolocar_lateral_abertura(app, widgets);
        if !estava_visivel {
            agendar_recolocar_lateral(app, widgets);
        }
    }
    widgets.botao_lateral.set_sensitive(tem_doc);
    let textos = app.borrow().textos();
    widgets.botao_lateral.set_tooltip_text(Some(if oculto {
        textos.mostrar_lateral
    } else {
        textos.ocultar_lateral
    }));
    if widgets.botao_lateral.is_active() == oculto {
        widgets.botao_lateral.set_active(!oculto);
    }
}

/// Barra horizontal só quando a folha passa da largura
/// vista: a margem de baixo da folha/camada (que impede a
/// folha desenhada de cobrir a barra) só existe nesse
/// caso — sem folha larga, sem faixa morta no rodapé.
/// Vertical continua sempre, margem direita fixa.
pub(in super::super) fn ajustar_margem_horizontal(widgets: &Tela) {
    let hadj = widgets.rolagem.hadjustment();
    let precisa = hadj.page_size() > 0.0 && hadj.upper() > hadj.page_size() + 1.0;
    let margem = if precisa { LARGURA_BARRA_ROLAGEM } else { 0 };
    if widgets.area.margin_bottom() != margem {
        widgets.area.set_margin_bottom(margem);
        widgets.camada.set_margin_bottom(margem);
    }
}

pub(in super::super) fn alternar_lateral(app: &Compartilhado, widgets: &Tela) {
    {
        let mut a = app.borrow_mut();
        if a.documento.is_none() {
            return;
        }
        a.config.painel_oculto = !a.config.painel_oculto;
        let _ = a.config.salvar();
    }
    atualizar(app, widgets);
}

/// Guarda tamanho/maximizada/largura do painel nas
/// configurações do programa. Escrita pequena e rara.
pub(in super::super) fn guardar_geometria(app: &Compartilhado, widgets: &Tela) {
    if let Some(fonte) = widgets.geometria_agendada.replace(None) {
        fonte.remove();
    }
    let (largura, altura) = widgets.janela.default_size();
    let maximizada = widgets.janela.is_maximized();
    let painel = if widgets.painel.is_visible() && widgets.painel.width() > 0 {
        widgets.painel.width()
    } else {
        0
    };
    let mut a = app.borrow_mut();
    if (640..=7680).contains(&largura) {
        a.config.janela_largura = largura;
    }
    if (480..=4320).contains(&altura) {
        a.config.janela_altura = altura;
    }
    a.config.janela_maximizada = maximizada;
    // Nunca guarda lateral exagerada: arrastar alarga na
    // sessão, mas o guardado fica no teto de abertura —
    // config antiga larga não se perpetua regravando.
    a.config.painel_largura = if painel >= 180 {
        painel.clamp(260, 280)
    } else {
        a.config.painel_abertura()
    };
    let _ = a.config.salvar();
}

pub(in super::super) fn agendar_geometria(app: &Compartilhado, widgets: &Tela) {
    if let Some(fonte) = widgets.geometria_agendada.replace(None) {
        fonte.remove();
    }
    let app = app.clone();
    let widgets2 = widgets.clone();
    let fonte =
        gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
            widgets2.geometria_agendada.set(None);
            guardar_geometria(&app, &widgets2);
        });
    widgets.geometria_agendada.set(Some(fonte));
}

pub(in super::super) fn desfazer(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let mut paginas_mudaram = false;
    let mut a = app.borrow_mut();
    // Fecha o retrato pendente da digitação antes de desfazer.
    a.retrato_pendente = false;
    if let Some(anterior) = {
        let atual = a.estado.clone();
        a.historico.desfazer(&atual)
    } {
        let paginas_antes = a.estado.paginas.clone();
        a.estado = anterior;
        // Tela voltou a diferir do arquivo no disco.
        a.original_desatualizado = true;
        a.selecao = Selecao::Nenhuma;
        a.superficies_imagem.clear();
        a.superficies_imagem_ordem.clear();
        if a.estado.paginas != paginas_antes {
            paginas_mudaram = true;
            // Página voltou/saiu: detecção e cache por índice
            // final não valem mais; redetecta a atual sem duplicar.
            a.sincronizar_paginas();
            a.cache.clear();
            a.cache_ordem.clear();
            a.paginas_detectadas.clear();
            a.imagens_originais.clear();
            a.caminhos.clear();
        }
    }
    drop(a);
    detectar_pagina(app, Some(widgets), false);
    atualizar(app, widgets);
    if paginas_mudaram {
        status_documento(app, widgets);
    }
}

pub(in super::super) fn refazer(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let mut paginas_mudaram = false;
    let mut a = app.borrow_mut();
    a.retrato_pendente = false;
    if let Some(proximo) = {
        let atual = a.estado.clone();
        a.historico.refazer(&atual)
    } {
        let paginas_antes = a.estado.paginas.clone();
        a.estado = proximo;
        a.original_desatualizado = true;
        a.selecao = Selecao::Nenhuma;
        a.superficies_imagem.clear();
        a.superficies_imagem_ordem.clear();
        if a.estado.paginas != paginas_antes {
            paginas_mudaram = true;
            a.sincronizar_paginas();
            a.cache.clear();
            a.cache_ordem.clear();
            a.paginas_detectadas.clear();
            a.imagens_originais.clear();
            a.caminhos.clear();
        }
    }
    drop(a);
    detectar_pagina(app, Some(widgets), false);
    atualizar(app, widgets);
    if paginas_mudaram {
        status_documento(app, widgets);
    }
}

pub(in super::super) fn mudar_pagina(app: &Compartilhado, widgets: &Tela, delta: i64) {
    let atual = app.borrow().pagina as i64;
    ir_para_pagina(app, widgets, atual + delta);
}

/// Rola até a página (contínuo: não troca de tela, só rola).
pub(in super::super) fn ir_para_pagina(app: &Compartilhado, widgets: &Tela, destino: i64) {
    flush_editor(app, widgets);
    let (nova, origem_y) = {
        let mut a = app.borrow_mut();
        let total = a.total_paginas();
        if total == 0 {
            return;
        }
        let nova = destino.clamp(0, total as i64 - 1) as usize;
        a.pagina = nova;
        a.retrato_pendente = false;
        (nova, a.origem_pagina(nova).1)
    };
    if detectar_pagina_em(app, Some(widgets), nova, false) {
        status(widgets, app.borrow().textos().detectando_pagina);
    }
    atualizar(app, widgets);
    let vadj = widgets.rolagem.vadjustment();
    vadj.set_value((origem_y - MARGEM_FOLHA / 2.0).clamp(
        vadj.lower(),
        (vadj.upper() - vadj.page_size()).max(vadj.lower()),
    ));
    pre_renderizar_vizinhas(app, widgets);
    // A altura total pode ainda não incluir página recém-inserida
    // neste instante; reaplica no idle pra rolar até ela de fato.
    let widgets2 = widgets.clone();
    gtk4::glib::idle_add_local_once(move || {
        let vadj = widgets2.rolagem.vadjustment();
        vadj.set_value((origem_y - MARGEM_FOLHA / 2.0).clamp(
            vadj.lower(),
            (vadj.upper() - vadj.page_size()).max(vadj.lower()),
        ));
    });
}

/// Rolagem contínua: indicador acompanha e a página que entra
/// na tela é detectada/pré-renderizada (só visíveis/vizinhas).
pub(in super::super) fn acompanhar_rolagem(app: &Compartilhado, widgets: &Tela) {
    // Reentrância: mexer em widget (set_value da rolagem,
    // set_size_request do fluxo, grab_focus) emite
    // value-changed na hora, às vezes com outro caminho
    // segurando borrow do estado — era o panic
    // "RefCell already borrowed" rolando com editor aberto.
    // Se o estado está emprestado, reagenda uma vez no idle
    // em vez de emprestar de novo.
    let vadj = widgets.rolagem.vadjustment();
    let y = vadj.value() + vadj.page_size() / 3.0;
    let (nova, total) = match app.try_borrow() {
        Ok(a) => {
            if a.documento.is_none() {
                return;
            }
            (a.pagina_em_y(y), a.tamanhos.len())
        }
        Err(_) => {
            reagendar_rolagem(app, widgets);
            return;
        }
    };
    let mudou = match app.try_borrow_mut() {
        Ok(mut a) => {
            if a.pagina == nova {
                false
            } else {
                a.pagina = nova;
                true
            }
        }
        Err(_) => {
            reagendar_rolagem(app, widgets);
            return;
        }
    };
    if mudou {
        atualizar(app, widgets);
        detectar_pagina_em(app, Some(widgets), nova, false);
        if nova + 1 < total {
            detectar_pagina_em(app, Some(widgets), nova + 1, false);
        }
        pre_renderizar_vizinhas(app, widgets);
    }
}

/// Reagenda acompanhar_rolagem no idle, uma vez só: quando o
/// callback de rolagem chega com o estado emprestado por outro
/// caminho, o indicador/detecção alcançam no próximo respiro
/// em vez de derrubar o app.
pub(in super::super) fn reagendar_rolagem(app: &Compartilhado, widgets: &Tela) {
    if widgets.rolagem_agendada.replace(true) {
        return;
    }
    let app = app.clone();
    let widgets = widgets.clone();
    gtk4::glib::idle_add_local_once(move || {
        widgets.rolagem_agendada.set(false);
        acompanhar_rolagem(&app, &widgets);
    });
}

/// Zoom anda de 5 em 5 pontos percentuais (100, 105, 110…)
/// nos botões, atalhos e Ctrl+roda — sem pulo estranho.
pub(in super::super) fn mudar_zoom(app: &Compartilhado, widgets: &Tela, passo: f64) {
    let atual = app.borrow().zoom;
    definir_zoom(app, widgets, atual + passo);
}

/// Ajustar à largura: a página atual cabe inteira na
/// largura vista (sem rolagem horizontal), na grade de 5%
/// pra baixo pra não estourar por arredondamento.
pub(in super::super) fn ajustar_zoom_largura(app: &Compartilhado, widgets: &Tela) {
    let vista = widgets.rolagem.hadjustment().page_size();
    let largura_pagina = app.borrow().tamanho_pagina().0;
    if vista <= 0.0 || largura_pagina <= 0.0 || app.borrow().documento.is_none() {
        return;
    }
    let bruto = (vista - MARGEM_FOLHA * 2.0) / largura_pagina;
    let na_grade = (bruto * 20.0).floor() / 20.0;
    definir_zoom(app, widgets, na_grade.max(0.3));
    // Folha centrada e sem sobra horizontal: volta pro início.
    let hadj = widgets.rolagem.hadjustment();
    hadj.set_value(hadj.lower());
}

/// Zoom pelos botões/lupas/atalhos: ancora no centro da
/// vista — o ponto no meio da tela continua no meio, a
/// página não sai do lugar.
pub(in super::super) fn definir_zoom(app: &Compartilhado, widgets: &Tela, zoom: f64) -> f64 {
    let centro = (
        widgets.rolagem.hadjustment().page_size() / 2.0,
        widgets.rolagem.vadjustment().page_size() / 2.0,
    );
    definir_zoom_no_ponto(app, widgets, zoom, centro)
}

/// Zoom ancorado num ponto da tela (centro nos botões,
/// cursor no Ctrl+roda): o ponto do documento sob a âncora
/// volta pra debaixo dela depois da alocação nova.
pub(in super::super) fn definir_zoom_no_ponto(
    app: &Compartilhado,
    widgets: &Tela,
    zoom: f64,
    ancora: (f64, f64),
) -> f64 {
    // Ponto (página + pt) sob a âncora, no zoom antigo.
    let ancora_doc = {
        let a = app.borrow();
        if a.documento.is_none() {
            None
        } else {
            let (ox, oy) = origem_visual(app, widgets);
            let pagina = a.pagina_em_y(ancora.1 - oy);
            let (px, py) = a.origem_pagina(pagina);
            Some((
                pagina,
                (ancora.0 - ox - px) / a.zoom,
                (ancora.1 - oy - py) / a.zoom,
                a.largura_maxima(),
            ))
        }
    };
    let mut a = app.borrow_mut();
    let (largura, altura) = a.tamanho_pagina();
    // Teto pelo tamanho da página: renderizar não pode explodir.
    let teto = (6000.0 / largura.max(altura).max(1.0)).min(4.0);
    // Grade de 5%: qualquer caminho cai em múltiplo de 5.
    let zoom = (zoom * 20.0).round() / 20.0;
    a.zoom = zoom.clamp(0.3, teto.max(0.3));
    let aplicado = a.zoom;
    drop(a);
    atualizar(app, widgets);
    if let Some((pagina, ponto_x, ponto_y, largura_max)) = ancora_doc {
        let (origem_x, origem_y) = app.borrow().origem_pagina(pagina);
        // Reancora JÁ, no mesmo turno: antes era no idle e o
        // quadro intermediário saía com a rolagem velha — a
        // folha pulava e voltava a cada clique da roda
        // (pisca-pisca). Upper novo é o tamanho do conteúdo
        // no zoom aplicado; a alocação confirma depois.
        let (conteudo_x, conteudo_y) = app.borrow().tamanho_conteudo();
        let hadj = widgets.rolagem.hadjustment();
        let vadj = widgets.rolagem.vadjustment();
        hadj.set_upper(conteudo_x.max(hadj.page_size()));
        vadj.set_upper(conteudo_y.max(vadj.page_size()));
        let centro_x = ((hadj.page_size() - conteudo_x) / 2.0).max(0.0);
        let _ = largura_max;
        hadj.set_value((centro_x + origem_x + ponto_x * aplicado - ancora.0).clamp(
            hadj.lower(),
            (hadj.upper() - hadj.page_size()).max(hadj.lower()),
        ));
        vadj.set_value((origem_y + ponto_y * aplicado - ancora.1).clamp(
            vadj.lower(),
            (vadj.upper() - vadj.page_size()).max(vadj.lower()),
        ));
    }
    // Na roda, pré-renderizar vizinhas a cada clique só
    // queimava CPU em zooms intermediários; quem chama no
    // fim do gesto é o debounce da roda.
    if !app.borrow().zoom_previa {
        pre_renderizar_vizinhas(app, widgets);
    }
    aplicado
}

#[cfg(test)]
pub(in super::super) fn rolagem_ancorada(
    cursor: f64,
    ponto_pt: f64,
    zoom: f64,
    centro: f64,
) -> f64 {
    centro + MARGEM_FOLHA + ponto_pt * zoom - cursor
}

/// Texto digitado entra no estado agora, sem esperar o debounce:
/// salvar/trocar de modo/página/desfazer nunca perdem as últimas
/// letras.
/// Tags de negrito/itálico do editor de parágrafo: trecho com
/// estilo próprio continua com o estilo digitando.
pub(in super::super) fn tag_editor(buffer: &gtk4::TextBuffer, nome: &str) -> gtk4::TextTag {
    if let Some(tag) = buffer.tag_table().lookup(nome) {
        return tag;
    }
    let tag = gtk4::TextTag::new(Some(nome));
    if nome == "bpe-negrito" {
        tag.set_weight(700);
    } else {
        tag.set_style(gtk4::pango::Style::Italic);
    }
    buffer.tag_table().add(&tag);
    tag
}

/// Tamanho absoluto (px da folha) no editor de parágrafo:
/// tag só de tamanho, sem achatar negrito/itálico dos trechos
/// nem passar pela escala de texto/DPI do sistema — clicar
/// pra editar não aumenta mais o texto.
pub(in super::super) fn aplicar_tamanho_absoluto(buffer: &gtk4::TextBuffer, tamanho_px: f64) {
    let tag = match buffer.tag_table().lookup("bpe-tamanho") {
        Some(tag) => tag,
        None => {
            let tag = gtk4::TextTag::new(Some("bpe-tamanho"));
            buffer.tag_table().add(&tag);
            tag
        }
    };
    // font-desc com tamanho ABSOLUTO (px do dispositivo):
    // tag.set_size é em pontos e o GTK converte pela escala
    // do sistema (12pt virava 16px) — era o texto aumentando
    // ao clicar. Só o tamanho vai na descrição; família/peso/
    // estilo continuam do CSS e dos trechos.
    let mut desc = gtk4::pango::FontDescription::new();
    desc.set_absolute_size(tamanho_px.max(1.0) * gtk4::pango::SCALE as f64);
    tag.set_font_desc(Some(&desc));
    let (inicio, fim) = buffer.bounds();
    buffer.apply_tag(&tag, &inicio, &fim);
}

pub(in super::super) fn aplicar_trechos_editor(
    buffer: &gtk4::TextBuffer,
    trechos: &[TrechoEstilo],
    estilo_face: (bool, bool),
    tamanho_px: f64,
    zoom: f64,
    tamanho_base: f64,
) {
    // Face embutida já negrito/itálico: a tag continua
    // marcando o trecho (o modelo lê a presença dela), mas
    // sem pedir o estilo de novo — sintético por cima
    // sobrepunha a letra estreita no editor.
    tag_editor(buffer, "bpe-negrito").set_weight(if estilo_face.0 { 400 } else { 700 });
    tag_editor(buffer, "bpe-italico").set_style(if estilo_face.1 {
        gtk4::pango::Style::Normal
    } else {
        gtk4::pango::Style::Italic
    });
    let (inicio, fim) = buffer.bounds();
    buffer.remove_all_tags(&inicio, &fim);
    // Tags de trecho (cor/tamanho/elevação) levam os valores
    // no nome em milésimos: ler de volta não depende de zoom
    // nem perde precisão de cor.
    let nome_trecho = |trecho: &TrechoEstilo| {
        let cor = trecho.cor.map_or_else(
            || "x".to_string(),
            |c| {
                format!(
                    "{}_{}_{}",
                    (c.r * 1000.0).round() as i64,
                    (c.g * 1000.0).round() as i64,
                    (c.b * 1000.0).round() as i64
                )
            },
        );
        let tamanho = trecho.tamanho.map_or_else(
            || "x".to_string(),
            |t| format!("{}", (t * 1000.0).round() as i64),
        );
        // Elevação com deslocamento: negativa no nome
        // ("...-15400--3619") quebrava a leitura de volta e
        // o trecho perdia o tamanho — ÇÕ/COMBINADAS saíam
        // no tamanho base ao sair da edição (vídeo).
        format!(
            "bpe-trecho-{}-{}-{}",
            cor,
            tamanho,
            (trecho.elevacao * 1000.0).round() as i64 + 1_000_000
        )
    };
    let usados: Vec<String> = trechos
        .iter()
        .filter(|t| t.cor.is_some() || t.tamanho.is_some() || t.elevacao.abs() > 0.01)
        .map(nome_trecho)
        .collect();
    // Limpa tags de trecho de blocos anteriores.
    let mut velhas: Vec<gtk4::TextTag> = Vec::new();
    buffer.tag_table().foreach(|tag| {
        if let Some(nome) = tag.name()
            && nome.starts_with("bpe-trecho-")
            && !usados.iter().any(|u| u == nome.as_str())
        {
            velhas.push(tag.clone());
        }
    });
    for tag in velhas {
        buffer.tag_table().remove(&tag);
    }
    for trecho in trechos {
        let de = buffer.iter_at_offset(trecho.inicio as i32);
        let ate = buffer.iter_at_offset(trecho.fim as i32);
        if trecho.negrito {
            buffer.apply_tag(&tag_editor(buffer, "bpe-negrito"), &de, &ate);
        }
        if trecho.italico {
            buffer.apply_tag(&tag_editor(buffer, "bpe-italico"), &de, &ate);
        }
        if trecho.cor.is_some() || trecho.tamanho.is_some() || trecho.elevacao.abs() > 0.01 {
            let nome = nome_trecho(trecho);
            let tag = match buffer.tag_table().lookup(&nome) {
                Some(tag) => tag,
                None => {
                    let tag = gtk4::TextTag::new(Some(&nome));
                    buffer.tag_table().add(&tag);
                    tag
                }
            };
            if let Some(cor) = trecho.cor {
                tag.set_foreground_rgba(Some(&gtk4::gdk::RGBA::new(
                    cor.r as f32,
                    cor.g as f32,
                    cor.b as f32,
                    1.0,
                )));
            }
            if let Some(tamanho) = trecho.tamanho
                && tamanho_base > 0.0
            {
                let mut desc = gtk4::pango::FontDescription::new();
                desc.set_absolute_size(
                    (tamanho_px * tamanho / tamanho_base).max(1.0) * gtk4::pango::SCALE as f64,
                );
                tag.set_font_desc(Some(&desc));
            }
            if trecho.elevacao.abs() > 0.01 {
                tag.set_rise((trecho.elevacao * zoom * gtk4::pango::SCALE as f64) as i32);
            }
            // Acima da tag de tamanho do bloco.
            let total = buffer.tag_table().size();
            if total > 0 {
                tag.set_priority(total - 1);
            }
            buffer.apply_tag(&tag, &de, &ate);
        }
    }
}

/// Tc/Tw herdados no editor de parágrafo via Pango:
/// `letter-spacing` geral = Tc; nos espaços, Tc+Tw (Tw é o
/// extra depois do espaço, igual ao PDF). Tags próprias,
/// fora da leitura de trechos de estilo.
pub(in super::super) fn aplicar_espacamento_editor(
    buffer: &gtk4::TextBuffer,
    espacamento_letras_px: f64,
    espacamento_palavras_px: f64,
) {
    let escala = gtk4::pango::SCALE as f64;
    let tag = |nome: &str, valor_px: f64| {
        let tag = match buffer.tag_table().lookup(nome) {
            Some(tag) => tag,
            None => {
                let tag = gtk4::TextTag::new(Some(nome));
                buffer.tag_table().add(&tag);
                tag
            }
        };
        // GtkTextTag não aceita letter-spacing negativo
        // (panic): kern apertado entra pelo tamanho do
        // editor em posicionar, aqui só o positivo.
        tag.set_letter_spacing(((valor_px * escala).round() as i32).max(0));
        tag
    };
    let geral = tag("bpe-espaco-letras", espacamento_letras_px);
    let palavras = tag(
        "bpe-espaco-palavras",
        espacamento_letras_px + espacamento_palavras_px,
    );
    let (inicio, fim) = buffer.bounds();
    if espacamento_letras_px.abs() > 0.01 {
        buffer.apply_tag(&geral, &inicio, &fim);
    }
    if espacamento_palavras_px.abs() > 0.01 {
        let texto = buffer.text(&inicio, &fim, false);
        for (i, c) in texto.chars().enumerate() {
            if c == ' ' {
                let de = buffer.iter_at_offset(i as i32);
                let ate = buffer.iter_at_offset(i as i32 + 1);
                buffer.apply_tag(&palavras, &de, &ate);
            }
        }
    }
}

pub(in super::super) fn ler_trechos_editor(buffer: &gtk4::TextBuffer) -> Vec<TrechoEstilo> {
    let total = buffer.char_count().max(0) as usize;
    let mut trechos = Vec::new();
    let mut atual: Option<TrechoEstilo> = None;
    for i in 0..total {
        let iter = buffer.iter_at_offset(i as i32);
        let negrito = iter.has_tag(&tag_editor(buffer, "bpe-negrito"));
        let italico = iter.has_tag(&tag_editor(buffer, "bpe-italico"));
        // Cor/tamanho/elevação codificados no nome da tag.
        let (mut cor, mut tamanho, mut elevacao) = (None, None, 0.0);
        for tag in iter.tags() {
            let Some(nome) = tag.name() else { continue };
            let Some(resto) = nome.strip_prefix("bpe-trecho-") else {
                continue;
            };
            let partes: Vec<&str> = resto.rsplitn(3, '-').collect();
            if partes.len() != 3 {
                continue;
            }
            elevacao = (partes[0].parse::<i64>().unwrap_or(1_000_000) - 1_000_000) as f64 / 1000.0;
            if partes[1] != "x" {
                tamanho = partes[1].parse::<i64>().ok().map(|v| v as f64 / 1000.0);
            }
            if partes[2] != "x" {
                let canais: Vec<i64> = partes[2]
                    .split('_')
                    .filter_map(|v| v.parse().ok())
                    .collect();
                if canais.len() == 3 {
                    cor = Some(bigpdfeditor::modelo::Cor {
                        r: canais[0] as f64 / 1000.0,
                        g: canais[1] as f64 / 1000.0,
                        b: canais[2] as f64 / 1000.0,
                    });
                }
            }
        }
        let tem_estilo =
            negrito || italico || cor.is_some() || tamanho.is_some() || elevacao != 0.0;
        match atual {
            Some(mut trecho)
                if trecho.negrito == negrito
                    && trecho.italico == italico
                    && trecho.cor == cor
                    && trecho.tamanho == tamanho
                    && trecho.elevacao == elevacao =>
            {
                trecho.fim = i + 1;
                atual = Some(trecho);
            }
            _ => {
                if let Some(trecho) = atual.take()
                    && (trecho.negrito
                        || trecho.italico
                        || trecho.cor.is_some()
                        || trecho.tamanho.is_some()
                        || trecho.elevacao != 0.0)
                {
                    trechos.push(trecho);
                }
                atual = Some(TrechoEstilo {
                    inicio: i,
                    fim: i + 1,
                    negrito,
                    italico,
                    cor,
                    tamanho,
                    elevacao,
                });
                let _ = tem_estilo;
            }
        }
    }
    if let Some(trecho) = atual
        && (trecho.negrito
            || trecho.italico
            || trecho.cor.is_some()
            || trecho.tamanho.is_some()
            || trecho.elevacao != 0.0)
    {
        trechos.push(trecho);
    }
    trechos
}

pub(in super::super) fn flush_editor(app: &Compartilhado, widgets: &Tela) {
    // Lê o editor sem segurar borrow: ler widget pode emitir
    // sinal, e sinal com borrow segurado é o panic de
    // reentrância que derrubava o app rolando.
    // Só quem está editando de verdade escreve no modelo.
    // Editor escondido guarda o texto do bloco/campo anterior;
    // despejar isso no selecionado (1 clique move, sem editar)
    // colava texto que ninguém copiou — relato do Elton no
    // botão direito, que chama flush antes de abrir o menu.
    let (selecao, editando_bloco, editando_campo) = {
        let a = app.borrow();
        (a.selecao, a.editando_bloco, a.editando_campo)
    };
    let mut trechos_editor: Vec<TrechoEstilo> = Vec::new();
    let texto_editor = match selecao {
        Selecao::Bloco(_) if editando_bloco => {
            let buffer = widgets.texto.buffer();
            let (inicio, fim) = buffer.bounds();
            trechos_editor = ler_trechos_editor(&buffer);
            Some(buffer.text(&inicio, &fim, false).to_string())
        }
        Selecao::Campo(_) if editando_campo => Some(widgets.entrada.text().to_string()),
        _ => None,
    };
    let Some(texto) = texto_editor else { return };
    let mut a = app.borrow_mut();
    match selecao {
        // Abrir e sair sem digitar não é edição: trechos
        // lidos de volta só diferem pelo arredondamento em
        // milésimos das tags — sem isto o documento ganhava
        // o ponto de alterado e a moldura mudava (Aula 29).
        Selecao::Bloco(i)
            if a.estado.blocos.get(i).map(|b| &b.texto) != Some(&texto)
                || !a
                    .estado
                    .blocos
                    .get(i)
                    .is_some_and(|b| trechos_equivalentes(&b.trechos, &trechos_editor)) =>
        {
            a.retrato();
            if let Some(bloco) = a.estado.blocos.get_mut(i) {
                bloco.texto = texto;
                bloco.trechos = trechos_editor;
            }
            a.retrato_pendente = false;
        }
        Selecao::Campo(i) if a.estado.campos.get(i).map(|c| &c.texto) != Some(&texto) => {
            a.retrato();
            if let Some(campo) = a.estado.campos.get_mut(i) {
                campo.texto = texto;
            }
            a.retrato_pendente = false;
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------
// Atualização da tela
// ---------------------------------------------------------------------

/// Menu Página → Margens: mostra a lateral no cartão Layout
/// do Documento, sem seleção no caminho.
pub(in super::super) fn mostrar_margens(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let textos = {
        let mut a = app.borrow_mut();
        if a.documento.is_none() {
            return;
        }
        a.selecao = Selecao::Nenhuma;
        a.config.painel_oculto = false;
        let _ = a.config.salvar();
        a.textos()
    };
    widgets.barra.mostrar_layout(textos);
    atualizar(app, widgets);
}

/// Menu Ver → lateral esquerda/direita (mesma escolha das
/// Configurações, valendo na hora).
pub(in super::super) fn definir_lado_lateral(app: &Compartilhado, widgets: &Tela, esquerda: bool) {
    {
        let mut a = app.borrow_mut();
        a.config.painel_esquerda = esquerda;
        let _ = a.config.salvar();
    }
    atualizar(app, widgets);
}

/// Menu Ver → Tema (mesma escolha das Configurações).
pub(in super::super) fn definir_tema(
    app: &Compartilhado,
    widgets: &Tela,
    tema: bigpdfeditor::config::Tema,
) {
    icones::aplicar_tema(tema);
    {
        let mut a = app.borrow_mut();
        a.config.tema = tema;
        let _ = a.config.salvar();
    }
    atualizar(app, widgets);
}
