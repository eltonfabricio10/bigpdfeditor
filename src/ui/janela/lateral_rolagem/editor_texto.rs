//! Tags/trechos/flush do editor de texto (parte de `lateral_rolagem.rs`).

//! Parte de `janela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::super::acoes::{
    abrir_configuracoes, alinhar_na_folha, apagar_forma, apagar_imagem, apagar_pagina,
    duplicar_pagina, escolher_imagem, escolher_salvar, girar_imagem, girar_pagina,
    inserir_assinatura, inserir_data, inserir_forma, inserir_pagina_branco, tamanho_imagem_cm,
};
use super::super::super::barra::{AcaoBarra, Barra, ContextoPainel, PainelExtras, RECUO_PT};
use super::super::super::clique::{
    atualizar_arrasto, clicar_folha, comecar_arrasto, proximo_campo,
};
use super::super::super::dialogos::{
    abrir_com_confirmacao, confirmar_fechamento, confirmar_saida, pedir_senha,
};
use super::super::super::tela::{desenhar, deslocamento_em, guardar_cache, renderizar_pagina};
use super::super::*;
use super::super::{icones, motor};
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

/// Texto digitado entra no estado agora, sem esperar o debounce:
/// salvar/trocar de modo/página/desfazer nunca perdem as últimas
/// letras.
/// Tags de negrito/itálico do editor de parágrafo: trecho com
/// estilo próprio continua com o estilo digitando.
pub(in super::super::super) fn tag_editor(buffer: &gtk4::TextBuffer, nome: &str) -> gtk4::TextTag {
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
pub(in super::super::super) fn aplicar_tamanho_absoluto(
    buffer: &gtk4::TextBuffer,
    tamanho_px: f64,
) {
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
    // Sem hífen inventado na quebra por caractere do
    // título de uma linha: o excesso desce limpo, igual
    // à prévia/cópia (foto registrada).
    tag.set_insert_hyphens(false);
    let (inicio, fim) = buffer.bounds();
    buffer.apply_tag(&tag, &inicio, &fim);
}

pub(in super::super::super) fn aplicar_trechos_editor(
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

/// Recuo só da primeira linha de verdade: o indent da
/// vista vale pra primeira linha de CADA parágrafo, e a
/// abertura com quebra dura faz cada linha original virar
/// um parágrafo — todas ganhavam o recuo, a largura útil
/// encolhia e a última palavra caía órfã na margem
/// esquerda (foto registrada, Aula 29). Tag de indent só no
/// primeiro parágrafo; Enter novo não herda recuo.
pub(in super::super::super) fn aplicar_recuo_editor(buffer: &gtk4::TextBuffer, recuo_px: i32) {
    let tag = match buffer.tag_table().lookup("bpe-recuo") {
        Some(tag) => tag,
        None => {
            let tag = gtk4::TextTag::new(Some("bpe-recuo"));
            buffer.tag_table().add(&tag);
            tag
        }
    };
    tag.set_indent(recuo_px);
    if recuo_px == 0 {
        return;
    }
    let (inicio, fim) = buffer.bounds();
    let texto = buffer.text(&inicio, &fim, false);
    let primeiro_fim = texto.find('\n').map(|pos| texto[..pos].chars().count());
    let ate = match primeiro_fim {
        Some(n) => buffer.iter_at_offset(n as i32),
        None => fim,
    };
    buffer.apply_tag(&tag, &inicio, &ate);
}

/// Tc/Tw herdados no editor de parágrafo via Pango:
/// `letter-spacing` geral = Tc; nos espaços, Tc+Tw (Tw é o
/// extra depois do espaço, igual ao PDF). Tags próprias,
/// fora da leitura de trechos de estilo.
pub(in super::super::super) fn aplicar_espacamento_editor(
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

/// Extra do justificado por espaço ao abrir (medido em
/// `reflow::distribuicao_justificada`): tag própria por
/// posição, somando Tc/Tw herdados. Fora da leitura de
/// trechos, igual às tags de espaçamento.
pub(in super::super::super) fn aplicar_justificado_editor(
    buffer: &gtk4::TextBuffer,
    extras: &[(usize, f64)],
    base_px: f64,
    zoom: f64,
) {
    if extras.is_empty() {
        return;
    }
    let escala = gtk4::pango::SCALE as f64;
    for (pos, extra_pt) in extras {
        let nome = format!("bpe-justificado-{pos}");
        let tag = match buffer.tag_table().lookup(&nome) {
            Some(tag) => tag,
            None => {
                let tag = gtk4::TextTag::new(Some(&nome));
                buffer.tag_table().add(&tag);
                tag
            }
        };
        tag.set_letter_spacing((((base_px + extra_pt * zoom) * escala).round() as i32).max(0));
        let de = buffer.iter_at_offset(*pos as i32);
        let ate = buffer.iter_at_offset(*pos as i32 + 1);
        buffer.apply_tag(&tag, &de, &ate);
    }
}

pub(in super::super::super) fn ler_trechos_editor(buffer: &gtk4::TextBuffer) -> Vec<TrechoEstilo> {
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

/// Posições atuais das quebras de exibição no buffer,
/// pelas marcas que andam com a digitação.
pub(in super::super::super) fn posicoes_quebras_editor(widgets: &Tela) -> Vec<usize> {
    let buffer = widgets.texto.buffer();
    widgets
        .buffer_quebras
        .borrow()
        .iter()
        .map(|marca| buffer.iter_at_mark(marca).offset().max(0) as usize)
        .collect()
}

/// Texto do modelo a partir do buffer: com marcas do
/// bloco dono, só as quebras de exibição voltam a espaço.
pub(in super::super::super) fn modelo_do_buffer(
    widgets: &Tela,
    indice: usize,
    bloco: &Bloco,
    texto: &str,
) -> String {
    if widgets.buffer_bloco.get() == Some(indice) {
        bigpdfeditor::reflow::texto_do_editor_marcas(texto, &posicoes_quebras_editor(widgets))
    } else {
        bigpdfeditor::reflow::texto_do_editor(bloco, texto)
    }
}

/// Recria as marcas de quebra de exibição depois de trocar
/// o texto do buffer (abrir outro bloco, desfazer).
pub(in super::super::super) fn marcar_quebras_editor(widgets: &Tela, posicoes: &[usize]) {
    let buffer = widgets.texto.buffer();
    for marca in widgets.buffer_quebras.borrow_mut().drain(..) {
        buffer.delete_mark(&marca);
    }
    let marcas = posicoes
        .iter()
        .map(|pos| buffer.create_mark(None, &buffer.iter_at_offset(*pos as i32), true))
        .collect();
    *widgets.buffer_quebras.borrow_mut() = marcas;
}

pub(in super::super::super) fn flush_editor(app: &Compartilhado, widgets: &Tela) {
    // Lê o editor sem segurar borrow: ler widget pode emitir
    // sinal, e sinal com borrow segurado é o panic de
    // reentrância que derrubava o app rolando.
    // Só quem está editando de verdade escreve no modelo.
    // Editor escondido guarda o texto do bloco/campo anterior;
    // despejar isso no selecionado (1 clique move, sem editar)
    // colava texto que ninguém copiou — relato registrado no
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
    // Quebra dura da abertura é exibição, não edição:
    // abrir e sair sem digitar continua no-op.
    let texto = match selecao {
        Selecao::Bloco(i) if editando_bloco => app
            .borrow()
            .estado
            .blocos
            .get(i)
            .map(|bloco| modelo_do_buffer(widgets, i, bloco, &texto))
            .unwrap_or(texto),
        _ => texto,
    };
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
                bloco.texto =
                    bigpdfeditor::modelo::aplicar_case_original(&bloco.texto_original, &texto);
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
