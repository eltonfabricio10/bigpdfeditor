//! Parte de `acoes.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::janela::{
    Compartilhado, Selecao, Tela, atualizar, detectar_pagina, flush_editor, retraduzir, status,
    status_documento,
};
use super::*;
use bigpdfeditor::cifrado::{ErroCifrado, EscolhaProtecao, ProtecaoAplicada};
use bigpdfeditor::idioma::{TODOS, preencher};
use bigpdfeditor::modelo::{alinhar_na_folha as alinhar_na_folha_modelo, *};
use bigpdfeditor::pdf_copia::{ErroSalvar, OpcoesSalvar};
use bigpdfeditor::{assinatura, data, pdf_copia};
use gtk4::prelude::*;
use std::path::PathBuf;

pub(in super::super) fn deslocar_indices(
    a: &mut super::super::janela::App,
    depois_de: usize,
    delta: i64,
) {
    let ajustar = |pagina: &mut usize| {
        if *pagina > depois_de {
            *pagina = (*pagina as i64 + delta).max(0) as usize;
        }
    };
    for campo in &mut a.estado.campos {
        ajustar(&mut campo.pagina);
        ajustar(&mut campo.pagina_original);
    }
    for caixinha in &mut a.estado.caixinhas {
        ajustar(&mut caixinha.pagina);
    }
    for bloco in &mut a.estado.blocos {
        ajustar(&mut bloco.pagina);
        ajustar(&mut bloco.pagina_original);
    }
    for imagem in &mut a.estado.imagens {
        ajustar(&mut imagem.pagina);
        if let Some(original) = &mut imagem.original {
            ajustar(&mut original.pagina);
        }
    }
    for forma in &mut a.estado.formas {
        ajustar(&mut forma.pagina);
        if let Some(original) = &mut forma.original {
            ajustar(&mut original.pagina);
        }
    }
    for original in &mut a.imagens_originais {
        ajustar(&mut original.pagina);
    }
    for caminho in &mut a.caminhos {
        ajustar(&mut caminho.pagina);
    }
    a.paginas_detectadas = a
        .paginas_detectadas
        .iter()
        .map(|p| {
            if *p > depois_de {
                (*p as i64 + delta).max(0) as usize
            } else {
                *p
            }
        })
        .collect();
}

pub(in super::super) fn girar_pagina(app: &Compartilhado, widgets: &Tela) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    let pagina = a.pagina;
    a.registrar();
    a.garantir_paginas();
    let Some(doc) = a.estado.paginas.get_mut(pagina) else {
        return;
    };
    let (largura_antiga, altura_antiga) = (doc.largura, doc.altura);
    doc.rotacao = ((doc.rotacao + 90) % 360 + 360) % 360;
    std::mem::swap(&mut doc.largura, &mut doc.altura);
    // Edição/preenchimento já feitos acompanham o giro.
    let girar = |area: Retangulo| girar_retangulo(area, largura_antiga, altura_antiga, 90);
    for campo in a.estado.campos.iter_mut().filter(|c| c.pagina == pagina) {
        campo.area = girar(campo.area);
        campo.deslocamento = (-campo.deslocamento.1, campo.deslocamento.0);
    }
    for caixinha in a.estado.caixinhas.iter_mut().filter(|c| c.pagina == pagina) {
        caixinha.area = girar(caixinha.area);
    }
    for bloco in a.estado.blocos.iter_mut().filter(|b| b.pagina == pagina) {
        bloco.area = girar(bloco.area);
        bloco.deslocamento = (-bloco.deslocamento.1, bloco.deslocamento.0);
    }
    for imagem in a.estado.imagens.iter_mut().filter(|i| i.pagina == pagina) {
        imagem.area = girar(imagem.area);
        imagem.cobrir_original = imagem.cobrir_original.map(girar);
        if let Some(original) = &mut imagem.original {
            original.area = girar(original.area);
        }
        imagem.rotacao = ((imagem.rotacao + 90) % 360 + 360) % 360;
    }
    for forma in a.estado.formas.iter_mut().filter(|f| f.pagina == pagina) {
        forma.area = girar(forma.area);
        if let Some(original) = &mut forma.original {
            original.area = girar(original.area);
            for seg in &mut original.segmentos {
                *seg = (altura_antiga - seg.1, seg.0, altura_antiga - seg.3, seg.2);
            }
        }
    }
    for original in a
        .imagens_originais
        .iter_mut()
        .filter(|o| o.pagina == pagina)
    {
        original.area = girar(original.area);
    }
    for caminho in a.caminhos.iter_mut().filter(|c| c.pagina == pagina) {
        caminho.area = girar(caminho.area);
        for faixa in &mut caminho.faixas {
            *faixa = girar(*faixa);
        }
    }
    // Ação estrutural: seleção de área/corte/inserção
    // armada não sobrevive à página mexida.
    a.limpar_interacao();
    a.normalizar_paginas();
    a.cache.clear();
    a.cache_ordem.clear();
    drop(a);
    atualizar(app, widgets);
    status_documento(app, widgets);
}

pub(in super::super) fn inserir_pagina_branco(app: &Compartilhado, widgets: &Tela) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    let pagina = a.pagina;
    let (largura, altura) = a.tamanho_pagina();
    a.registrar();
    a.garantir_paginas();
    deslocar_indices(&mut a, pagina, 1);
    a.estado
        .paginas
        .insert(pagina + 1, PaginaDoc::em_branco(largura, altura));
    a.pagina = pagina + 1;
    // Ação estrutural limpa a interação inteira.
    a.limpar_interacao();
    a.paginas_detectadas.insert(pagina + 1);
    // Sem sincronizar, `tamanhos` continuava com o total
    // antigo: a página nova existia no estado mas a folha
    // contínua e o indicador nunca a mostravam ("não faz nada").
    a.sincronizar_paginas();
    a.pagina = pagina + 1;
    a.cache.clear();
    a.cache_ordem.clear();
    drop(a);
    atualizar(app, widgets);
    super::super::janela::ir_para_pagina(app, widgets, (pagina + 1) as i64);
    status_documento(app, widgets);
}

pub(in super::super) fn duplicar_pagina(app: &Compartilhado, widgets: &Tela) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    let pagina = a.pagina;
    if pagina >= a.total_paginas() {
        return;
    }
    a.registrar();
    a.garantir_paginas();
    // Originais/caminhos detectados da página acompanham a
    // cópia (clique na imagem original da duplicada acerta ela).
    let mut originais: Vec<_> = a
        .imagens_originais
        .iter()
        .filter(|o| o.pagina == pagina)
        .cloned()
        .collect();
    for original in &mut originais {
        original.pagina = pagina + 1;
    }
    let mut caminhos: Vec<_> = a
        .caminhos
        .iter()
        .filter(|c| c.pagina == pagina)
        .cloned()
        .collect();
    for caminho in &mut caminhos {
        caminho.pagina = pagina + 1;
    }
    let detectada = a.paginas_detectadas.contains(&pagina);
    deslocar_indices(&mut a, pagina, 1);
    if !a.estado.duplicar_pagina(pagina) {
        return;
    }
    a.imagens_originais.extend(originais);
    a.caminhos.extend(caminhos);
    if detectada {
        // Edições já vieram clonadas: redetectar duplicaria item.
        a.paginas_detectadas.insert(pagina + 1);
    }
    a.pagina = pagina + 1;
    // Ação estrutural limpa a interação inteira.
    a.limpar_interacao();
    a.sincronizar_paginas();
    a.pagina = pagina + 1;
    a.cache.clear();
    a.cache_ordem.clear();
    a.superficies_imagem.clear();
    a.superficies_imagem_ordem.clear();
    drop(a);
    atualizar(app, widgets);
    super::super::janela::ir_para_pagina(app, widgets, (pagina + 1) as i64);
    status_documento(app, widgets);
}

pub(in super::super) fn apagar_pagina(app: &Compartilhado, widgets: &Tela) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    flush_editor(app, widgets);
    let (total, pagina, tem_edicao, textos) = {
        let a = app.borrow();
        let pagina = a.pagina;
        let tem_edicao = a
            .estado
            .campos
            .iter()
            .any(|c| c.pagina == pagina && !c.texto.is_empty())
            || a.estado
                .caixinhas
                .iter()
                .any(|c| c.pagina == pagina && (c.marcada || !c.texto.is_empty()))
            || a.estado
                .blocos
                .iter()
                .any(|b| b.pagina == pagina && b.foi_editado())
            || a.estado.imagens.iter().any(|i| i.pagina == pagina);
        (a.total_paginas(), pagina, tem_edicao, a.textos())
    };
    if total <= 1 {
        status(widgets, textos.ultima_pagina);
        return;
    }
    let apagar = {
        let app = app.clone();
        let widgets = widgets.clone();
        move || apagar_pagina_agora(&app, &widgets, pagina)
    };
    if tem_edicao {
        super::super::dialogos::confirmar(
            widgets,
            textos.apagar_pagina_titulo,
            textos.apagar_pagina_texto,
            textos.apagar_pagina,
            textos.cancelar,
            apagar,
        );
    } else {
        apagar();
    }
}

pub(in super::super) fn apagar_pagina_agora(app: &Compartilhado, widgets: &Tela, pagina: usize) {
    let mut a = app.borrow_mut();
    if a.total_paginas() <= 1 || pagina >= a.total_paginas() {
        return;
    }
    a.registrar();
    a.garantir_paginas();
    a.estado.campos.retain(|c| c.pagina != pagina);
    a.estado.caixinhas.retain(|c| c.pagina != pagina);
    a.estado.blocos.retain(|b| b.pagina != pagina);
    a.estado.imagens.retain(|i| i.pagina != pagina);
    a.estado.formas.retain(|f| f.pagina != pagina);
    a.imagens_originais.retain(|o| o.pagina != pagina);
    a.caminhos.retain(|c| c.pagina != pagina);
    a.paginas_detectadas.remove(&pagina);
    a.estado.paginas.remove(pagina);
    deslocar_indices(&mut a, pagina, -1);
    a.pagina = pagina.min(a.estado.paginas.len().saturating_sub(1));
    // Ação estrutural limpa a interação inteira.
    a.limpar_interacao();
    a.normalizar_paginas();
    a.cache.clear();
    a.cache_ordem.clear();
    a.superficies_imagem.clear();
    a.superficies_imagem_ordem.clear();
    drop(a);
    detectar_pagina(app, Some(widgets), false);
    atualizar(app, widgets);
    status_documento(app, widgets);
}

// ---------------------------------------------------------------------
// Ajustes, corte, sombra e posição da imagem
// ---------------------------------------------------------------------

pub(in super::super) fn preparar_ajuste(a: &mut super::super::janela::App, i: usize) {
    // Original sem pixels: materializa pelo recorte da página
    // pra ajustar/cortar; na cópia vira objeto novo (Flate,
    // foto a ~300 dpi do posto), no lugar do original.
    if a.estado.imagens[i].rgba.is_empty() && a.estado.imagens[i].original.is_some() {
        let pagina = a.estado.imagens[i].pagina;
        let area = a.estado.imagens[i].area;
        if let Some(previa) = super::super::clique::recortar_imagem_original(a, pagina, area, area)
        {
            a.estado.imagens[i].largura_px = previa.largura_px;
            a.estado.imagens[i].altura_px = previa.altura_px;
            a.estado.imagens[i].rgba = previa.rgba;
            a.estado.imagens[i].substituir = true;
            if a.estado.imagens[i].cobrir_original.is_none()
                && let Some(original) = &a.estado.imagens[i].original
            {
                a.estado.imagens[i].cobrir_original = Some(original.area);
            }
        }
    }
    a.superficies_imagem.remove(&i);
    a.superficies_imagem_ordem.retain(|&x| x != i);
}

pub(in super::super) fn ajustar_imagem(app: &Compartilhado, widgets: &Tela, tipo: u8, valor: f64) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    let mut a = app.borrow_mut();
    // Valor igual ao atual: sem retrato fantasma nem
    // materialização à toa.
    if let Selecao::Imagem(i) = a.selecao
        && let Some(img) = a.estado.imagens.get(i)
    {
        let atual = match tipo {
            0 => img.brilho,
            1 => img.contraste,
            2 => img.saturacao,
            3 => img.transparencia,
            4 => img.sombra,
            5 => img.sombra_distancia,
            6 => img.sombra_direcao,
            _ => img.sombra_suavidade,
        };
        let alvo = match tipo {
            0 | 1 => valor.clamp(-1.0, 1.0),
            2 => valor.clamp(0.0, 2.0),
            5 => valor.clamp(0.0, 40.0),
            6 => valor.clamp(0.0, 360.0),
            _ => valor.clamp(0.0, 1.0),
        };
        if (atual - alvo).abs() < f64::EPSILON {
            return;
        }
    }
    a.cortando = None;
    // Retrato ANTES de materializar a original: cancelar/
    // desfazer volta ao estado sem materialização.
    a.retrato_publico();
    let Some(i) = imagem_selecionada(&mut a) else {
        return;
    };
    preparar_ajuste(&mut a, i);
    let imagem = &mut a.estado.imagens[i];
    match tipo {
        0 => imagem.brilho = valor.clamp(-1.0, 1.0),
        1 => imagem.contraste = valor.clamp(-1.0, 1.0),
        2 => imagem.saturacao = valor.clamp(0.0, 2.0),
        3 => imagem.transparencia = valor.clamp(0.0, 1.0),
        4 => imagem.sombra = valor.clamp(0.0, 1.0),
        5 => imagem.sombra_distancia = valor.clamp(0.0, 40.0),
        // 360 fica 360: rem_euclid jogava pro 0 e o slider
        // voltava pro início ao arrastar até o fim.
        6 => imagem.sombra_direcao = valor.clamp(0.0, 360.0),
        _ => imagem.sombra_suavidade = valor.clamp(0.0, 1.0),
    }
    drop(a);
    atualizar(app, widgets);
}

pub(in super::super) fn preto_branco_imagem(app: &Compartilhado, widgets: &Tela, ligado: bool) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    let mut a = app.borrow_mut();
    // Já está assim: sem passo fantasma (original sem
    // materializar nasce desligada).
    let ja = match a.selecao {
        Selecao::Imagem(i) => a
            .estado
            .imagens
            .get(i)
            .map(|img| img.preto_branco == ligado),
        Selecao::ImagemOriginal(_) => Some(!ligado),
        _ => None,
    };
    if ja == Some(true) {
        return;
    }
    a.cortando = None;
    a.registrar();
    let Some(i) = imagem_selecionada(&mut a) else {
        return;
    };
    preparar_ajuste(&mut a, i);
    a.estado.imagens[i].preto_branco = ligado;
    drop(a);
    atualizar(app, widgets);
}

pub(in super::super) fn voltar_original_imagem(app: &Compartilhado, widgets: &Tela) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    let mut a = app.borrow_mut();
    // Já está no original: sem passo fantasma.
    if let Selecao::Imagem(i) = a.selecao
        && let Some(img) = a.estado.imagens.get(i)
        && img.brilho == 0.0
        && img.contraste == 0.0
        && img.saturacao == 1.0
        && !img.preto_branco
        && img.transparencia == 0.0
        && img.sombra == 0.0
        && img.sombra_distancia == 8.0
        && img.sombra_direcao == 45.0
        && img.sombra_suavidade == 0.0
        && img.corte.is_none()
    {
        return;
    }
    a.cortando = None;
    a.registrar();
    let Some(i) = imagem_selecionada(&mut a) else {
        return;
    };
    let imagem = &mut a.estado.imagens[i];
    imagem.brilho = 0.0;
    imagem.contraste = 0.0;
    imagem.saturacao = 1.0;
    imagem.preto_branco = false;
    imagem.transparencia = 0.0;
    imagem.sombra = 0.0;
    imagem.sombra_distancia = 8.0;
    imagem.sombra_direcao = 45.0;
    imagem.sombra_suavidade = 0.0;
    imagem.corte = None;
    a.superficies_imagem.remove(&i);
    a.superficies_imagem_ordem.retain(|&x| x != i);
    drop(a);
    atualizar(app, widgets);
}

pub(in super::super) fn iniciar_corte(app: &Compartilhado, widgets: &Tela) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    let mut a = app.borrow_mut();
    // Materializar a original no corte entra no histórico
    // ANTES: cancelar o corte não deixa materialização
    // sem desfazer (nem ponto de alterado órfão).
    let materializa = match a.selecao {
        Selecao::ImagemOriginal(_) => true,
        Selecao::Imagem(i) => a
            .estado
            .imagens
            .get(i)
            .is_some_and(|img| img.rgba.is_empty() && img.original.is_some()),
        _ => false,
    };
    if materializa {
        a.registrar();
    }
    let Some(i) = imagem_selecionada(&mut a) else {
        return;
    };
    preparar_ajuste(&mut a, i);
    let area = a.estado.imagens[i].area;
    // Começa na imagem inteira: confirmar sem arrastar
    // não corta nada escondido. O índice da dona viaja
    // junto: confirmar aplica nela, não na seleção atual.
    a.cortando = Some(super::super::janela::Corte { imagem: i, area });
    a.selecao_area = None;
    drop(a);
    // Aba Recortar na frente: dimensões e botões na cara.
    let textos = app.borrow().textos();
    widgets.barra.mostrar_corte(textos);
    atualizar(app, widgets);
}

pub(in super::super) fn confirmar_corte(app: &Compartilhado, widgets: &Tela) {
    let mut a = app.borrow_mut();
    let Some(corte) = a.cortando.take() else {
        return;
    };
    // Aplica na imagem dona do corte, nunca na seleção
    // que porventura tenha mudado no meio.
    let i = corte.imagem;
    let corte_area = corte.area;
    if a.estado.imagens.get(i).is_none() {
        drop(a);
        atualizar(app, widgets);
        return;
    }
    a.selecao = Selecao::Imagem(i);
    let area = a.estado.imagens[i].area;
    // Confirmar sem arrastar (retângulo = imagem inteira)
    // não muda nada: sem passo fantasma.
    if corte_area == area {
        drop(a);
        atualizar(app, widgets);
        return;
    }
    a.registrar();
    // Corte relativo compõe com corte anterior.
    let anterior = a.estado.imagens[i]
        .corte
        .unwrap_or(Retangulo::new(0.0, 0.0, 1.0, 1.0));
    let rel_x = ((corte_area.x - area.x) / area.largura).clamp(0.0, 1.0);
    let rel_y = ((corte_area.y - area.y) / area.altura).clamp(0.0, 1.0);
    let rel_l = (corte_area.largura / area.largura).clamp(0.01, 1.0);
    let rel_a = (corte_area.altura / area.altura).clamp(0.01, 1.0);
    a.estado.imagens[i].corte = Some(Retangulo::new(
        anterior.x + rel_x * anterior.largura,
        anterior.y + rel_y * anterior.altura,
        rel_l * anterior.largura,
        rel_a * anterior.altura,
    ));
    a.estado.imagens[i].area = corte_area;
    // Sem cobrir, o original inteiro continuava no fundo e a
    // parte cortada voltava a aparecer ao clicar fora.
    if a.estado.imagens[i].cobrir_original.is_none()
        && let Some(original) = &a.estado.imagens[i].original
    {
        a.estado.imagens[i].cobrir_original = Some(original.area);
    }
    a.superficies_imagem.remove(&i);
    a.superficies_imagem_ordem.retain(|&x| x != i);
    drop(a);
    atualizar(app, widgets);
}

pub(in super::super) fn cancelar_corte(app: &Compartilhado, widgets: &Tela) {
    app.borrow_mut().cortando = None;
    atualizar(app, widgets);
}

pub(in super::super) fn posicao_imagem_cm(app: &Compartilhado, widgets: &Tela, x: bool, cm: f64) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    let mut a = app.borrow_mut();
    a.cortando = None;
    a.retrato_publico();
    let Some(i) = imagem_selecionada(&mut a) else {
        return;
    };
    let (largura_pag, altura_pag) = a
        .tamanhos
        .get(a.estado.imagens[i].pagina)
        .copied()
        .unwrap_or((595.0, 842.0));
    let imagem = &mut a.estado.imagens[i];
    if x {
        imagem.area.x = (cm * 72.0 / 2.54).clamp(0.0, (largura_pag - imagem.area.largura).max(0.0));
    } else {
        imagem.area.y = (cm * 72.0 / 2.54).clamp(0.0, (altura_pag - imagem.area.altura).max(0.0));
    }
    drop(a);
    atualizar(app, widgets);
}
