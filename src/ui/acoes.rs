//! Ações: data, assinatura, imagem, salvar cópia e configurações.

use super::janela::{
    atualizar, detectar_pagina, flush_editor, retraduzir, status, Compartilhado, Selecao, Tela,
};
use bigpdfeditor::cifrado::{ErroCifrado, EscolhaProtecao, ProtecaoAplicada};
use bigpdfeditor::idioma::{preencher, TODOS};
use bigpdfeditor::modelo::{alinhar_na_folha as alinhar_na_folha_modelo, *};
use bigpdfeditor::pdf_copia::{ErroSalvar, OpcoesSalvar};
use bigpdfeditor::{assinatura, data, pdf_copia};
use gtk4::prelude::*;
use std::path::PathBuf;

// ---------------------------------------------------------------------
// Data, assinatura e imagem
// ---------------------------------------------------------------------

pub(super) fn inserir_data(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    if a.documento.is_none() {
        status(widgets, a.textos().abra_pdf_primeiro);
        return;
    }
    if !a
        .documento
        .as_ref()
        .map(|d| d.pode_preencher)
        .unwrap_or(false)
    {
        status(widgets, a.textos().pdf_nao_permite_alteracao);
        return;
    }
    // Só preenche o campo aberto/selecionado: sem campo, o
    // botão fica desabilitado e nada é inventado na folha.
    let Selecao::Campo(i) = a.selecao else {
        return;
    };
    if a.estado.campos.get(i).is_none() {
        return;
    }
    let hoje = data::hoje(a.config.formato_data_em_uso());
    a.registrar();
    a.estado.campos[i].texto = hoje;
    drop(a);
    atualizar(app, widgets);
    super::janela::focar_selecao(app, widgets);
}

/// Rótulo de assinatura nos idiomas principais (documento
/// pode estar em outra língua que a da interface).
fn rotulo_assinatura(rotulo: &str) -> bool {
    let r = rotulo.to_lowercase();
    [
        "assinatura",
        "signature",
        "firma",
        "unterschrift",
        "handtekening",
        "подпись",
        "签名",
        "署名",
        "التوقيع",
        "חתימה",
    ]
    .iter()
    .any(|p| r.contains(p))
}

fn ler_pixels(caminho: &PathBuf) -> Result<(u32, u32, Vec<u8>), String> {
    // Teto de 2000 px por lado: foto de celular como assinatura
    // não pode estourar a memória; na folha ela tem ~180 pt.
    let pixbuf = gtk4::gdk_pixbuf::Pixbuf::from_file_at_scale(caminho, 2000, 2000, true)
        .map_err(|e| e.to_string())?;
    let (largura, altura) = (pixbuf.width().max(0) as u32, pixbuf.height().max(0) as u32);
    let canais = pixbuf.n_channels() as usize;
    let passo = pixbuf.rowstride() as usize;
    let pixels = unsafe { pixbuf.pixels() };
    let capacidade = (largura as usize)
        .checked_mul(altura as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "imagem grande demais".to_string())?;
    let mut rgba = Vec::with_capacity(capacidade);
    for y in 0..altura as usize {
        for x in 0..largura as usize {
            let origem = y * passo + x * canais;
            let (r, g, b) = (pixels[origem], pixels[origem + 1], pixels[origem + 2]);
            let alfa = if canais >= 4 { pixels[origem + 3] } else { 255 };
            rgba.extend_from_slice(&[r, g, b, alfa]);
        }
    }
    Ok((largura, altura, rgba))
}

pub(super) fn inserir_assinatura(app: &Compartilhado, widgets: &Tela) {
    if app.borrow().documento.is_none() {
        status(widgets, app.borrow().textos().abra_pdf_primeiro);
        return;
    }
    if !app
        .borrow()
        .documento
        .as_ref()
        .map(|d| d.pode_preencher)
        .unwrap_or(false)
    {
        status(widgets, app.borrow().textos().pdf_nao_permite_alteracao);
        return;
    }
    let caminho = app.borrow().config.assinatura.clone();
    if caminho.is_empty() {
        status(widgets, app.borrow().textos().nenhuma_assinatura);
        abrir_configuracoes(app, widgets);
        return;
    }
    match ler_pixels(&PathBuf::from(&caminho)) {
        Ok((largura_px, altura_px, mut rgba)) => {
            assinatura::branco_para_transparente(&mut rgba);
            let mut a = app.borrow_mut();
            a.registrar();
            // Perto do campo Assinatura, se houver; senão no pé da página.
            let pagina = a.pagina;
            let base = a
                .estado
                .campos
                .iter()
                .find(|c| c.pagina == pagina && rotulo_assinatura(&c.rotulo))
                .map(|c| (c.area.x, c.area.y - 46.0))
                .unwrap_or((150.0, 700.0));
            let (largura_pag, altura_pag) = a.tamanho_pagina();
            let mut largura = 180.0_f64.min(largura_pag - 40.0);
            let mut altura = largura * altura_px as f64 / largura_px.max(1) as f64;
            if altura > altura_pag - 80.0 {
                altura = altura_pag - 80.0;
                largura = altura * largura_px as f64 / altura_px.max(1) as f64;
            }
            let base = (
                base.0.clamp(0.0, (largura_pag - largura).max(0.0)),
                base.1.clamp(0.0, (altura_pag - altura).max(0.0)),
            );
            a.estado.imagens.push(Imagem {
                pagina,
                area: Retangulo::new(base.0, base.1, largura, altura),
                largura_px,
                altura_px,
                rgba: rgba.into(),
                original: None,
                cobrir_original: None,
                substituir: false,
                apagada: false,
                rotacao: 0,
                brilho: 0.0,
                contraste: 0.0,
                saturacao: 1.0,
                preto_branco: false,
                transparencia: 0.0,
                corte: None,
                sombra: 0.0,
            });
            a.selecao = Selecao::Imagem(a.estado.imagens.len() - 1);
            drop(a);
            atualizar(app, widgets);
            status(widgets, app.borrow().textos().assinatura_colocada);
        }
        Err(erro) => status(
            widgets,
            &preencher(
                app.borrow().textos().nao_consegui_ler_imagem,
                &[("erro", &erro)],
            ),
        ),
    }
}

pub(super) fn escolher_imagem(app: &Compartilhado, widgets: &Tela) {
    if app.borrow().documento.is_none() {
        status(widgets, app.borrow().textos().abra_pdf_primeiro);
        return;
    }
    if !app
        .borrow()
        .documento
        .as_ref()
        .map(|d| d.pode_preencher)
        .unwrap_or(false)
    {
        status(widgets, app.borrow().textos().pdf_nao_permite_alteracao);
        return;
    }
    let textos = app.borrow().textos();
    let app2 = app.clone();
    let widgets2 = widgets.clone();
    let widgets3 = widgets.clone();
    super::dialogos::abrir_arquivo(
        &widgets.janela,
        textos.inserir_imagem,
        textos.inserir,
        &[(textos.imagens, &["image/png", "image/jpeg"])],
        None,
        move |caminho| inserir_imagem(&app2, &widgets2, caminho),
        move |erro| status(&widgets3, &erro),
    );
}

fn inserir_imagem(app: &Compartilhado, widgets: &Tela, caminho: PathBuf) {
    match ler_pixels(&caminho) {
        Ok((largura_px, altura_px, rgba)) => {
            let mut a = app.borrow_mut();
            a.registrar();
            // Se uma imagem estava selecionada, esta substitui ela.
            let (area, cobrir, original, substituir) = match a.selecao {
                Selecao::Imagem(i) => {
                    let antiga = a.estado.imagens[i].clone();
                    a.estado.imagens[i].apagada = true;
                    let substituir = antiga.original.is_some();
                    (
                        antiga.area,
                        antiga.cobrir_original,
                        antiga.original,
                        substituir,
                    )
                }
                Selecao::ImagemOriginal(i) => {
                    let original = a.imagens_originais[i].clone();
                    let area = original.area;
                    let original = if original.recurso.is_empty() {
                        None
                    } else {
                        Some(original)
                    };
                    (area, Some(area), original, true)
                }
                _ => (
                    {
                        let (largura_pag, altura_pag) = a.tamanho_pagina();
                        let mut largura = 220.0_f64.min(largura_pag - 60.0);
                        let mut altura = largura * altura_px as f64 / largura_px.max(1) as f64;
                        if altura > altura_pag - 120.0 {
                            altura = altura_pag - 120.0;
                            largura = altura * largura_px as f64 / altura_px.max(1) as f64;
                        }
                        Retangulo::new(
                            ((largura_pag - largura) / 2.0).max(0.0),
                            ((altura_pag - altura) / 2.0).max(0.0),
                            largura,
                            altura,
                        )
                    },
                    None,
                    None,
                    false,
                ),
            };
            let pagina = match a.selecao {
                Selecao::Imagem(i) => a.estado.imagens.get(i).map(|img| img.pagina),
                Selecao::ImagemOriginal(i) => a.imagens_originais.get(i).map(|o| o.pagina),
                _ => None,
            }
            .unwrap_or(a.pagina);
            a.estado.imagens.push(Imagem {
                pagina,
                area,
                largura_px,
                altura_px,
                rgba: rgba.into(),
                original,
                cobrir_original: cobrir,
                substituir,
                apagada: false,
                rotacao: 0,
                brilho: 0.0,
                contraste: 0.0,
                saturacao: 1.0,
                preto_branco: false,
                transparencia: 0.0,
                corte: None,
                sombra: 0.0,
            });
            a.selecao = Selecao::Imagem(a.estado.imagens.len() - 1);
            a.superficies_imagem.clear();
            drop(a);
            atualizar(app, widgets);
        }
        Err(erro) => status(
            widgets,
            &preencher(
                app.borrow().textos().nao_consegui_ler_imagem,
                &[("erro", &erro)],
            ),
        ),
    }
}

pub(super) fn apagar_imagem(app: &Compartilhado, widgets: &Tela) {
    let mut a = app.borrow_mut();
    match a.selecao {
        Selecao::Imagem(_) | Selecao::ImagemOriginal(_) => a.registrar(),
        _ => {
            status(widgets, a.textos().selecione_imagem_apagar);
            return;
        }
    }
    match a.selecao {
        Selecao::Imagem(i) => {
            if let Some(imagem) = a.estado.imagens.get_mut(i) {
                imagem.apagada = true;
            }
        }
        Selecao::ImagemOriginal(i) => {
            if let Some(original) = a.imagens_originais.get(i).cloned() {
                let area = original.area;
                a.estado.imagens.push(Imagem {
                    pagina: original.pagina,
                    area,
                    largura_px: 0,
                    altura_px: 0,
                    rgba: std::sync::Arc::from([] as [u8; 0]),
                    original: if original.recurso.is_empty() {
                        None
                    } else {
                        Some(original)
                    },
                    cobrir_original: Some(area),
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
                });
            }
        }
        _ => unreachable!(),
    }
    a.selecao = Selecao::Nenhuma;
    drop(a);
    atualizar(app, widgets);
}

// ---------------------------------------------------------------------
// Imagem selecionada: girar, centralizar, tamanho exato em cm
// ---------------------------------------------------------------------

/// Índice da imagem selecionada no estado, materializando a
/// original pelo objeto (sem recorte raster) quando preciso.
/// Quem chama já registrou no histórico.
fn imagem_selecionada(a: &mut super::janela::App) -> Option<usize> {
    match a.selecao {
        Selecao::Imagem(i) => a.estado.imagens.get(i).map(|_| i),
        Selecao::ImagemOriginal(i) => {
            let original = a.imagens_originais.get(i).cloned()?;
            // Já materializada antes? Reusa.
            if let Some(pos) = a.estado.imagens.iter().position(|img| {
                img.pagina == original.pagina
                    && img
                        .original
                        .as_ref()
                        .map(|o| o.ocorrencia == original.ocorrencia)
                        .unwrap_or(false)
                    && !img.apagada
            }) {
                a.selecao = Selecao::Imagem(pos);
                return Some(pos);
            }
            let area = original.area;
            a.estado.imagens.push(Imagem {
                pagina: original.pagina,
                area,
                largura_px: 0,
                altura_px: 0,
                rgba: std::sync::Arc::from([] as [u8; 0]),
                original: if original.recurso.is_empty() {
                    None
                } else {
                    Some(original)
                },
                cobrir_original: Some(area),
                substituir: false,
                apagada: false,
                rotacao: 0,
                brilho: 0.0,
                contraste: 0.0,
                saturacao: 1.0,
                preto_branco: false,
                transparencia: 0.0,
                corte: None,
                sombra: 0.0,
            });
            let pos = a.estado.imagens.len() - 1;
            a.selecao = Selecao::Imagem(pos);
            Some(pos)
        }
        _ => None,
    }
}

fn permissao_modificar(app: &Compartilhado, widgets: &Tela) -> bool {
    let a = app.borrow();
    if a.documento.is_none() {
        status(widgets, a.textos().abra_pdf_primeiro);
        return false;
    }
    if !a.pode_modificar() {
        status(widgets, a.textos().pdf_nao_permite_alteracao);
        return false;
    }
    true
}

pub(super) fn girar_imagem(app: &Compartilhado, widgets: &Tela, graus: i64) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    let mut a = app.borrow_mut();
    a.registrar();
    let Some(i) = imagem_selecionada(&mut a) else {
        return;
    };
    let (largura_pag, altura_pag) = a
        .tamanhos
        .get(a.estado.imagens[i].pagina)
        .copied()
        .unwrap_or((595.0, 842.0));
    let imagem = &mut a.estado.imagens[i];
    imagem.rotacao = ((imagem.rotacao + graus) % 360 + 360) % 360;
    // Caixa envolvente troca largura/altura, centro fica.
    let (cx, cy) = (
        imagem.area.x + imagem.area.largura / 2.0,
        imagem.area.y + imagem.area.altura / 2.0,
    );
    let (largura, altura) = (imagem.area.altura, imagem.area.largura);
    imagem.area = Retangulo::new(
        (cx - largura / 2.0).clamp(0.0, (largura_pag - largura).max(0.0)),
        (cy - altura / 2.0).clamp(0.0, (altura_pag - altura).max(0.0)),
        largura,
        altura,
    );
    drop(a);
    atualizar(app, widgets);
}

/// Alinhamento automático na folha (centro/margens/topo/base)
/// pra imagem e parágrafo, com as margens do layout.
pub(super) fn alinhar_na_folha(app: &Compartilhado, widgets: &Tela, tipo: u8) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    a.registrar();
    let margens = a.estado.margens;
    match a.selecao {
        Selecao::Imagem(_) | Selecao::ImagemOriginal(_) => {
            let Some(i) = imagem_selecionada(&mut a) else {
                return;
            };
            let pagina = a
                .tamanhos
                .get(a.estado.imagens[i].pagina)
                .copied()
                .unwrap_or((595.0, 842.0));
            let area = a.estado.imagens[i].area;
            a.estado.imagens[i].area = alinhar_na_folha_modelo(area, pagina, margens, tipo);
        }
        Selecao::Bloco(i) => {
            let Some(bloco) = a.estado.blocos.get(i) else {
                return;
            };
            let pagina = a
                .tamanhos
                .get(bloco.pagina)
                .copied()
                .unwrap_or((595.0, 842.0));
            let atual = bloco
                .area
                .deslocado(bloco.deslocamento.0, bloco.deslocamento.1);
            let nova = alinhar_na_folha_modelo(atual, pagina, margens, tipo);
            let bloco = &mut a.estado.blocos[i];
            bloco.deslocamento = (nova.x - bloco.area.x, nova.y - bloco.area.y);
        }
        _ => return,
    }
    drop(a);
    atualizar(app, widgets);
}

/// Margem do layout em cm: vale pros alinhamentos e aperta o
/// refluxo dos parágrafos já editados (abrir não muda nada).
pub(super) fn margem_layout(app: &Compartilhado, widgets: &Tela, qual: u8, cm: f64) {
    let mut a = app.borrow_mut();
    if a.documento.is_none() {
        return;
    }
    a.retrato_publico();
    let pt = (cm.clamp(0.0, 10.0)) * 72.0 / 2.54;
    match qual {
        0 => a.estado.margens.cima = pt,
        1 => a.estado.margens.baixo = pt,
        2 => a.estado.margens.esquerda = pt,
        _ => a.estado.margens.direita = pt,
    }
    let margens = a.estado.margens;
    let tamanhos = a.tamanhos.clone();
    for bloco in a.estado.blocos.iter_mut().filter(|b| b.foi_editado()) {
        if let Some(pagina) = tamanhos.get(bloco.pagina) {
            let util = (pagina.0 - margens.esquerda - margens.direita).max(72.0);
            if bloco.area.largura > util {
                bloco.area.largura = util;
            }
        }
    }
    drop(a);
    atualizar(app, widgets);
}

pub(super) fn tamanho_imagem_cm(app: &Compartilhado, widgets: &Tela, largura: bool, cm: f64) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    let mut a = app.borrow_mut();
    // Spin emite vários sinais: um retrato só por sequência.
    a.retrato_publico();
    let Some(i) = imagem_selecionada(&mut a) else {
        return;
    };
    let (largura_pag, altura_pag) = a
        .tamanhos
        .get(a.estado.imagens[i].pagina)
        .copied()
        .unwrap_or((595.0, 842.0));
    let manter = a.manter_proporcao;
    let imagem = &mut a.estado.imagens[i];
    let novo = (cm * 72.0 / 2.54).max(4.0);
    if largura {
        let proporcao = if imagem.area.largura > 0.0 {
            imagem.area.altura / imagem.area.largura
        } else {
            1.0
        };
        imagem.area.largura = novo.min(largura_pag.max(4.0));
        if manter {
            imagem.area.altura = (imagem.area.largura * proporcao).min(altura_pag.max(4.0));
        }
    } else {
        let proporcao = if imagem.area.altura > 0.0 {
            imagem.area.largura / imagem.area.altura
        } else {
            1.0
        };
        imagem.area.altura = novo.min(altura_pag.max(4.0));
        if manter {
            imagem.area.largura = (imagem.area.altura * proporcao).min(largura_pag.max(4.0));
        }
    }
    imagem.area.x = imagem
        .area
        .x
        .clamp(0.0, (largura_pag - imagem.area.largura).max(0.0));
    imagem.area.y = imagem
        .area
        .y
        .clamp(0.0, (altura_pag - imagem.area.altura).max(0.0));
    drop(a);
    atualizar(app, widgets);
}

// ---------------------------------------------------------------------
// Página atual: girar, apagar, inserir em branco
// ---------------------------------------------------------------------

fn deslocar_indices(a: &mut super::janela::App, depois_de: usize, delta: i64) {
    let ajustar = |pagina: &mut usize| {
        if *pagina > depois_de {
            *pagina = (*pagina as i64 + delta).max(0) as usize;
        }
    };
    for campo in &mut a.estado.campos {
        ajustar(&mut campo.pagina);
    }
    for caixinha in &mut a.estado.caixinhas {
        ajustar(&mut caixinha.pagina);
    }
    for bloco in &mut a.estado.blocos {
        ajustar(&mut bloco.pagina);
    }
    for imagem in &mut a.estado.imagens {
        ajustar(&mut imagem.pagina);
        if let Some(original) = &mut imagem.original {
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

pub(super) fn girar_pagina(app: &Compartilhado, widgets: &Tela) {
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
    }
    for caixinha in a.estado.caixinhas.iter_mut().filter(|c| c.pagina == pagina) {
        caixinha.area = girar(caixinha.area);
    }
    for bloco in a.estado.blocos.iter_mut().filter(|b| b.pagina == pagina) {
        bloco.area = girar(bloco.area);
    }
    for imagem in a.estado.imagens.iter_mut().filter(|i| i.pagina == pagina) {
        imagem.area = girar(imagem.area);
        imagem.cobrir_original = imagem.cobrir_original.map(girar);
        if let Some(original) = &mut imagem.original {
            original.area = girar(original.area);
        }
        imagem.rotacao = ((imagem.rotacao + 90) % 360 + 360) % 360;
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
    a.selecao = Selecao::Nenhuma;
    a.normalizar_paginas();
    a.cache.clear();
    a.cache_ordem.clear();
    drop(a);
    atualizar(app, widgets);
}

pub(super) fn inserir_pagina_branco(app: &Compartilhado, widgets: &Tela) {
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
    a.selecao = Selecao::Nenhuma;
    a.paginas_detectadas.insert(pagina + 1);
    a.cache.clear();
    a.cache_ordem.clear();
    drop(a);
    atualizar(app, widgets);
    super::janela::ir_para_pagina(app, widgets, (pagina + 1) as i64);
}

pub(super) fn apagar_pagina(app: &Compartilhado, widgets: &Tela) {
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
                .any(|c| c.pagina == pagina && c.marcada)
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
        super::dialogos::confirmar(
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

fn apagar_pagina_agora(app: &Compartilhado, widgets: &Tela, pagina: usize) {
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
    a.imagens_originais.retain(|o| o.pagina != pagina);
    a.caminhos.retain(|c| c.pagina != pagina);
    a.paginas_detectadas.remove(&pagina);
    a.estado.paginas.remove(pagina);
    deslocar_indices(&mut a, pagina, -1);
    a.pagina = pagina.min(a.estado.paginas.len().saturating_sub(1));
    a.selecao = Selecao::Nenhuma;
    a.normalizar_paginas();
    a.cache.clear();
    a.cache_ordem.clear();
    a.superficies_imagem.clear();
    drop(a);
    detectar_pagina(app, Some(widgets), false);
    atualizar(app, widgets);
}

// ---------------------------------------------------------------------
// Ajustes, corte, sombra e posição da imagem
// ---------------------------------------------------------------------

fn preparar_ajuste(a: &mut super::janela::App, i: usize) {
    // Original sem pixels: materializa pelo recorte da página
    // pra ajustar/cortar; na cópia vira objeto novo sem perda
    // (Flate), no lugar do original.
    if a.estado.imagens[i].rgba.is_empty() && a.estado.imagens[i].original.is_some() {
        let pagina = a.estado.imagens[i].pagina;
        let area = a.estado.imagens[i].area;
        if let Some(previa) = super::clique::recortar_imagem_original(a, pagina, area, area) {
            a.estado.imagens[i].largura_px = previa.largura_px;
            a.estado.imagens[i].altura_px = previa.altura_px;
            a.estado.imagens[i].rgba = previa.rgba;
            a.estado.imagens[i].substituir = true;
        }
    }
    a.superficies_imagem.remove(&i);
}

pub(super) fn ajustar_imagem(app: &Compartilhado, widgets: &Tela, tipo: u8, valor: f64) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    let mut a = app.borrow_mut();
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
        _ => imagem.sombra = valor.clamp(0.0, 1.0),
    }
    drop(a);
    atualizar(app, widgets);
}

pub(super) fn preto_branco_imagem(app: &Compartilhado, widgets: &Tela, ligado: bool) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    let mut a = app.borrow_mut();
    a.registrar();
    let Some(i) = imagem_selecionada(&mut a) else {
        return;
    };
    preparar_ajuste(&mut a, i);
    a.estado.imagens[i].preto_branco = ligado;
    drop(a);
    atualizar(app, widgets);
}

pub(super) fn voltar_original_imagem(app: &Compartilhado, widgets: &Tela) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    let mut a = app.borrow_mut();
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
    imagem.corte = None;
    a.superficies_imagem.remove(&i);
    drop(a);
    atualizar(app, widgets);
}

pub(super) fn iniciar_corte(app: &Compartilhado, widgets: &Tela) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    let mut a = app.borrow_mut();
    let Some(i) = imagem_selecionada(&mut a) else {
        return;
    };
    preparar_ajuste(&mut a, i);
    let area = a.estado.imagens[i].area;
    a.cortando = Some(Retangulo::new(
        area.x + area.largura * 0.05,
        area.y + area.altura * 0.05,
        area.largura * 0.9,
        area.altura * 0.9,
    ));
    drop(a);
    atualizar(app, widgets);
}

pub(super) fn confirmar_corte(app: &Compartilhado, widgets: &Tela) {
    let mut a = app.borrow_mut();
    let Some(corte_area) = a.cortando.take() else {
        return;
    };
    let Some(i) = imagem_selecionada(&mut a) else {
        return;
    };
    a.registrar();
    let area = a.estado.imagens[i].area;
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
    a.superficies_imagem.remove(&i);
    drop(a);
    atualizar(app, widgets);
}

pub(super) fn cancelar_corte(app: &Compartilhado, widgets: &Tela) {
    app.borrow_mut().cortando = None;
    atualizar(app, widgets);
}

pub(super) fn posicao_imagem_cm(app: &Compartilhado, widgets: &Tela, x: bool, cm: f64) {
    if !permissao_modificar(app, widgets) {
        return;
    }
    let mut a = app.borrow_mut();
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

// ---------------------------------------------------------------------
// Salvar cópia (em outra thread; a tela não trava)
// ---------------------------------------------------------------------

pub(super) fn escolher_salvar(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    if app.borrow().salvando {
        return;
    }
    let (caminho_original, pode, cifrado) = {
        let a = app.borrow();
        // Permissão pelo que o estado de fato faz (bloco editado
        // ou imagem original mexida exige modificar), igual ao
        // salvamento — modo Editar sem edição não bloqueia.
        let precisa_modificar = a.estado.blocos.iter().any(|b| b.foi_editado())
            || a.estado.imagens.iter().any(|i| i.original.is_some())
            || a.estado.paginas_alteradas(a.tamanhos_originais.len());
        let pode = match &a.documento {
            Some(doc) if precisa_modificar => doc.pode_modificar,
            Some(doc) => doc.pode_preencher,
            _ => false,
        };
        (a.caminho.clone(), pode, a.cifrado)
    };
    let Some(original) = caminho_original else {
        status(widgets, app.borrow().textos().abra_pdf_primeiro);
        return;
    };
    if !pode {
        status(widgets, app.borrow().textos().pdf_nao_permite_alteracao);
        return;
    }
    if cifrado {
        // Escolha clara antes de salvar: mesma senha ou sem senha.
        let app = app.clone();
        let widgets2 = widgets.clone();
        super::dialogos::escolher_protecao(&app.clone(), &widgets2.clone(), move |escolha| {
            escolher_destino(&app, &widgets2, original.clone(), escolha);
        });
        return;
    }
    escolher_destino(app, widgets, original, EscolhaProtecao::RecifrarMesmaSenha);
}

fn escolher_destino(
    app: &Compartilhado,
    widgets: &Tela,
    original: PathBuf,
    escolha: EscolhaProtecao,
) {
    let textos = app.borrow().textos();
    let nome = original
        .file_stem()
        .map(|n| format!("{}{}.pdf", n.to_string_lossy(), textos.sufixo_copia))
        .unwrap_or_else(|| format!("copia{}.pdf", textos.sufixo_copia));
    let pasta_config = app.borrow().config.pasta_copia.clone();
    let pasta = if pasta_config.is_empty() {
        original.parent().map(|p| p.to_path_buf())
    } else {
        Some(PathBuf::from(pasta_config))
    };
    let app2 = app.clone();
    let widgets2 = widgets.clone();
    let widgets3 = widgets.clone();
    super::dialogos::salvar_arquivo(
        &widgets.janela,
        textos.salvar_copia,
        textos.salvar_copia,
        &[(textos.documentos_pdf, &["application/pdf"])],
        pasta.as_deref(),
        &nome,
        move |destino| salvar_copia(&app2, &widgets2, original.clone(), destino, escolha),
        move |erro| status(&widgets3, &erro),
    );
}

fn salvar_copia(
    app: &Compartilhado,
    widgets: &Tela,
    original: PathBuf,
    destino: PathBuf,
    escolha: EscolhaProtecao,
) {
    flush_editor(app, widgets);
    app.borrow_mut().salvando = true;
    atualizar(app, widgets);
    // Garante que todas as páginas visitadas entraram no estado.
    detectar_pagina(app, None, true);
    let (estado, idioma, mut senha) = {
        let a = app.borrow();
        (
            a.estado.clone(),
            a.idioma,
            a.senha.as_ref().map(|s| s.copia()),
        )
    };
    // Permissão pelo que a cópia de fato faz.
    let modo = if estado.blocos.iter().any(|b| b.foi_editado())
        || estado.imagens.iter().any(|i| i.original.is_some())
        || !estado.paginas.is_empty()
    {
        Modo::Editar
    } else {
        Modo::Preencher
    };
    let textos = idioma.textos();
    status(widgets, textos.salvando_copia);
    let (envia, recebe) = std::sync::mpsc::channel();
    let (envia_progresso, recebe_progresso) = std::sync::mpsc::channel::<usize>();
    std::thread::spawn(move || {
        let ultimo = std::sync::atomic::AtomicUsize::new(usize::MAX);
        let progresso = std::sync::Arc::new(move |pagina: usize, total: usize| {
            let percentual = (pagina * 100).checked_div(total).unwrap_or(100);
            if ultimo.swap(percentual, std::sync::atomic::Ordering::Relaxed) != percentual {
                let _ = envia_progresso.send(percentual);
            }
        });
        let senha_texto = senha
            .as_ref()
            .and_then(|bytes| std::str::from_utf8(bytes).ok().map(|s| s.to_string()));
        let resultado = pdf_copia::salvar_copia_opcoes(
            &original,
            &destino,
            &estado,
            idioma,
            OpcoesSalvar {
                senha: senha_texto.as_deref(),
                modo,
                protecao: escolha,
                progresso: Some(progresso),
            },
        )
        .map(|relatorio| (destino, relatorio));
        // Senha zerada assim que o salvamento termina.
        if let Some(bytes) = &mut senha {
            for byte in bytes.iter_mut() {
                *byte = 0;
            }
        }
        let _ = envia.send(resultado);
    });
    let widgets = widgets.clone();
    let app = app.clone();
    gtk4::glib::timeout_add_local(std::time::Duration::from_millis(60), move || {
        // Andamento em arquivo grande: percentual no status.
        while let Ok(percentual) = recebe_progresso.try_recv() {
            status(
                &widgets,
                &format!("{} {percentual}%", textos.salvando_copia),
            );
        }
        match recebe.try_recv() {
            Ok(Ok((destino, relatorio))) => {
                {
                    let mut a = app.borrow_mut();
                    a.salvando = false;
                    a.alterado = false;
                }
                atualizar(&app, &widgets);
                // Confirmação curta; só aviso que protege entra
                // junto (assinatura digital, caractere sem fonte,
                // fonte que não pôde ir na cópia, senha da cópia).
                let mut mensagem = textos.copia_salva.to_string();
                for codigo in &relatorio.fontes {
                    let aviso = descrever_fonte(textos, codigo);
                    if !aviso.is_empty() {
                        mensagem.push(' ');
                        mensagem.push_str(&aviso);
                    }
                }
                if relatorio.assinatura_digital {
                    mensagem.push(' ');
                    mensagem.push_str(textos.assinatura_digital_aviso);
                }
                match relatorio.protecao_aplicada {
                    ProtecaoAplicada::Recifrada => {
                        mensagem = textos.copia_recifrada.to_string();
                    }
                    ProtecaoAplicada::RemovidaExplicita => {
                        mensagem = textos.copia_sem_senha.to_string();
                    }
                    ProtecaoAplicada::NaoCifrado => {}
                }
                let _ = destino;
                status(&widgets, &mensagem);
                gtk4::glib::ControlFlow::Break
            }
            Ok(Err(erro)) => {
                app.borrow_mut().salvando = false;
                atualizar(&app, &widgets);
                status(&widgets, &traduzir_erro_salvar(textos, &erro));
                gtk4::glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => gtk4::glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                app.borrow_mut().salvando = false;
                atualizar(&app, &widgets);
                gtk4::glib::ControlFlow::Break
            }
        }
    });
}

/// Aviso de fonte, se houver, no idioma da interface.
fn descrever_fonte(textos: &bigpdfeditor::idioma::Textos, codigo: &str) -> String {
    // Rotina de fonte não interessa a quem usa; só o aviso de
    // que algo não saiu como devia.
    match codigo.split('|').collect::<Vec<_>>().as_slice() {
        ["restrita", ..] => textos.fonte_restrita.to_string(),
        ["semfonte"] => textos.caractere_sem_fonte.to_string(),
        _ => String::new(),
    }
}

/// Erro de salvamento em linguagem clara, no idioma da tela:
/// permissão, senha e esquema não suportado são regra do
/// documento, e o texto diz isso sem jargão.
fn traduzir_erro_salvar(textos: &bigpdfeditor::idioma::Textos, erro: &ErroSalvar) -> String {
    match erro {
        ErroSalvar::Mensagem(mensagem) => mensagem.clone(),
        ErroSalvar::Cifrado(ErroCifrado::SemPermissao { .. }) => {
            textos.pdf_nao_permite_alteracao.to_string()
        }
        ErroSalvar::Cifrado(ErroCifrado::SemSenhaExigeDono) => {
            textos.sem_senha_exige_dono.to_string()
        }
        ErroSalvar::Cifrado(ErroCifrado::SenhaIncorreta) => textos.senha_incorreta.to_string(),
        ErroSalvar::Cifrado(ErroCifrado::SenhaNecessaria) => {
            textos.senha_necessaria_salvar.to_string()
        }
        ErroSalvar::Cifrado(ErroCifrado::NaoSuportado(motivo)) => {
            preencher(textos.protecao_nao_suportada, &[("motivo", motivo)])
        }
        ErroSalvar::Cifrado(ErroCifrado::Malformado(motivo)) => {
            preencher(textos.protecao_nao_suportada, &[("motivo", motivo)])
        }
        ErroSalvar::Cifrado(ErroCifrado::NaoCifrado) => textos.pdf_cifrado.to_string(),
    }
}

// ---------------------------------------------------------------------
// Configurações do programa (não do documento): Meus dados,
// Padrões e Programa. Acessível com ou sem PDF aberto.
// ---------------------------------------------------------------------

pub(super) fn abrir_configuracoes(app: &Compartilhado, widgets: &Tela) {
    let (config, textos) = {
        let a = app.borrow();
        (a.config.clone(), a.textos())
    };
    let janela = gtk4::Window::new();
    janela.set_title(Some(textos.configuracoes));
    janela.set_transient_for(Some(&widgets.janela));
    janela.set_modal(true);
    janela.set_default_size(520, 560);
    if app.borrow().idioma.direita_para_esquerda() {
        janela.set_direction(gtk4::TextDirection::Rtl);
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
        ($titulo:expr) => {{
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
            super::dialogos::abrir_arquivo(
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
    // Fonte/tamanho/cor padrão dos campos novos.
    let etiqueta_fonte = gtk4::Label::new(Some(textos.fonte_padrao_rotulo));
    etiqueta_fonte.set_xalign(0.0);
    grade.attach(&etiqueta_fonte, 0, linha.get(), 1, 1);
    let escolha_fonte =
        gtk4::DropDown::from_strings(&[textos.sem_serifa, textos.com_serifa, textos.mono]);
    escolha_fonte.set_selected(match config.formato_padrao.familia {
        Familia::SemSerifa => 0,
        Familia::ComSerifa => 1,
        Familia::Mono => 2,
    });
    grade.attach(&escolha_fonte, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
    let etiqueta_tamanho = gtk4::Label::new(Some(textos.tamanho_padrao_rotulo));
    etiqueta_tamanho.set_xalign(0.0);
    grade.attach(&etiqueta_tamanho, 0, linha.get(), 1, 1);
    let escolha_tamanho = gtk4::SpinButton::with_range(6.0, 72.0, 0.5);
    escolha_tamanho.set_value(config.formato_padrao.tamanho);
    grade.attach(&escolha_tamanho, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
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

    let formato_mostrado = config.formato_data_em_uso().to_string();
    let formato_era_padrao = config.formato_data.trim().is_empty();
    let formato_data = campo_texto(textos.formato_data, &formato_mostrado);
    formato_data.set_tooltip_text(Some(textos.formato_data_dica));
    let pasta_copia = campo_texto(textos.pasta_copias, &config.pasta_copia);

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
    grade.attach(&escolha_idioma, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
    // Posição da barra lateral: esquerda ou direita, na hora.
    let etiqueta_lateral = gtk4::Label::new(Some(textos.posicao_lateral));
    etiqueta_lateral.set_xalign(0.0);
    grade.attach(&etiqueta_lateral, 0, linha.get(), 1, 1);
    let escolha_lateral =
        gtk4::DropDown::from_strings(&[textos.lado_direito, textos.lado_esquerdo]);
    escolha_lateral.set_selected(if config.painel_esquerda { 1 } else { 0 });
    grade.attach(&escolha_lateral, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);

    let salvar = gtk4::Button::with_label(textos.salvar_configuracoes);
    salvar.add_css_class("suggested-action");
    grade.attach(&salvar, 0, linha.get(), 2, 1);

    // Rolagem se a janela ficar pequena ou o idioma for comprido.
    let rolagem = gtk4::ScrolledWindow::new();
    rolagem.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Automatic);
    rolagem.set_child(Some(&grade));

    let app2 = app.clone();
    let widgets2 = widgets.clone();
    let janela2 = janela.clone();
    salvar.connect_clicked(move |_| {
        let mut a = app2.borrow_mut();
        a.config.nome = nome.text().to_string();
        a.config.endereco = endereco.text().to_string();
        a.config.telefone = telefone.text().to_string();
        a.config.cidade = cidade.text().to_string();
        a.config.assinatura = assinatura.text().to_string();
        let formato_digitado = formato_data.text().to_string();
        a.config.formato_data = if formato_era_padrao && formato_digitado == formato_mostrado {
            String::new()
        } else {
            formato_digitado
        };
        a.config.pasta_copia = pasta_copia.text().to_string();
        a.config.formato_padrao.familia = match escolha_fonte.selected() {
            1 => Familia::ComSerifa,
            2 => Familia::Mono,
            _ => Familia::SemSerifa,
        };
        a.config.formato_padrao.tamanho = escolha_tamanho.value();
        let rgba = escolha_cor.rgba();
        a.config.formato_padrao.cor = Cor {
            r: rgba.red() as f64,
            g: rgba.green() as f64,
            b: rgba.blue() as f64,
        };
        a.config.idioma = match escolha_idioma.selected() {
            0 => None,
            n => TODOS.get((n - 1) as usize).copied(),
        };
        a.config.painel_esquerda = escolha_lateral.selected() == 1;
        a.idioma = a.config.idioma_em_uso();
        let resultado = a.config.salvar();
        let textos = a.textos();
        drop(a);
        // Aplica o idioma na hora, sem reabrir nem redesenhar a folha.
        retraduzir(&app2, &widgets2);
        atualizar(&app2, &widgets2);
        match resultado {
            Ok(()) => {
                status(&widgets2, textos.configuracoes_salvas);
                janela2.close();
            }
            // Não salvou: a janela fica aberta com o digitado,
            // em vez de fechar e perder tudo calado.
            Err(erro) => status(
                &widgets2,
                &preencher(textos.erro_salvar_config, &[("erro", &erro.to_string())]),
            ),
        }
    });

    janela.set_child(Some(&rolagem));
    janela.present();
}
