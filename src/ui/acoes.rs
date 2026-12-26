//! Ações: data, assinatura, imagem, salvar cópia e configurações.

use super::janela::{Compartilhado, Selecao, Tela, atualizar, flush_editor, status};
use bigpdfeditor::idioma::preencher;
use bigpdfeditor::modelo::{alinhar_na_folha as alinhar_na_folha_modelo, *};
use bigpdfeditor::{assinatura, data};
use gtk4::prelude::*;
use std::path::PathBuf;

mod formas;
pub(super) use formas::*;
mod paginas_ajustes;
pub(super) use paginas_ajustes::*;
mod salvar_config;
pub(super) use salvar_config::*;
mod configuracoes;
pub(super) use configuracoes::abrir_configuracoes;

// ---------------------------------------------------------------------
// Data, assinatura e imagem
// ---------------------------------------------------------------------

/// Adiciona a data ao texto que já está no campo, sem apagar
/// nada: no cursor de quem está editando (seleção não é
/// substituída — entra depois dela), ou no fim do texto.
/// Espaço só onde precisa: "Cidade:" vira "Cidade: 25/12/2026",
/// texto já com espaço no fim não ganha outro, e antes de
/// pontuação não entra espaço. Devolve o texto novo e a
/// posição do cursor (em caracteres) logo depois da data.
fn adicionar_data(texto: &str, posicao: Option<usize>, data: &str) -> (String, usize) {
    let total = texto.chars().count();
    let posicao = posicao.unwrap_or(total).min(total);
    let corte = texto
        .char_indices()
        .nth(posicao)
        .map(|(i, _)| i)
        .unwrap_or(texto.len());
    let (antes, depois) = texto.split_at(corte);
    let espaco_antes = match antes.chars().last() {
        Some(c) if !c.is_whitespace() && c != '(' => " ",
        _ => "",
    };
    let espaco_depois = match depois.chars().next() {
        Some(c) if !c.is_whitespace() && !",.;:!?)]".contains(c) => " ",
        _ => "",
    };
    let novo = format!("{antes}{espaco_antes}{data}{espaco_depois}{depois}");
    let cursor = posicao + espaco_antes.chars().count() + data.chars().count();
    (novo, cursor)
}

pub(super) fn inserir_data(app: &Compartilhado, widgets: &Tela) {
    // Cursor/seleção do editor antes do flush: a data entra
    // ali, sem apagar o que já estava (nem o selecionado).
    let posicao_editor = {
        let a = app.borrow();
        match a.selecao {
            Selecao::Campo(_) if a.editando_campo => {
                let entrada = &widgets.entrada;
                let posicao = match gtk4::prelude::EditableExt::selection_bounds(entrada) {
                    Some((inicio, fim)) if inicio != fim => fim.max(inicio),
                    _ => gtk4::prelude::EditableExt::position(entrada),
                };
                Some(posicao.max(0) as usize)
            }
            _ => None,
        }
    };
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
    let (novo, cursor) = adicionar_data(&a.estado.campos[i].texto, posicao_editor, &hoje);
    a.estado.campos[i].texto = novo;
    // Quem estava editando continua editando, cursor logo
    // depois da data que entrou.
    let editando = a.editando_campo;
    drop(a);
    atualizar(app, widgets);
    super::janela::focar_selecao(app, widgets);
    if editando {
        let app = app.clone();
        let widgets = widgets.clone();
        gtk4::glib::idle_add_local_once(move || {
            let a = app.borrow();
            if matches!(a.selecao, Selecao::Campo(_)) && a.editando_campo {
                gtk4::prelude::EditableExt::set_position(&widgets.entrada, cursor as i32);
            }
        });
    }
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
    let pixbuf =
        gtk4::gdk_pixbuf::Pixbuf::from_file_at_scale(caminho, TETO_PIXELS, TETO_PIXELS, true)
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
    // Trocar a seleção sem fechar o editor perdia a
    // digitação pendente e deixava flag de edição órfã.
    flush_editor(app, widgets);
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
            // Inserir cancela corte armado e seleção velha.
            a.cortando = None;
            a.estado.imagens.push(Imagem {
                pagina,
                area: Retangulo::new(base.0, base.1, largura, altura),
                largura_px,
                altura_px,
                rgba: rgba.into(),
                original: None,
                cobrir_original: None,
                cobrir_pagina: None,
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
                sombra_distancia: 8.0,
                sombra_direcao: 45.0,
                sombra_suavidade: 0.0,
            });
            let nova = a.estado.imagens.len() - 1;
            a.selecionar_unico(Selecao::Imagem(nova));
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
    flush_editor(app, widgets);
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

/// Teto de pixels por lado de imagem que entra (arquivo,
/// assinatura e colar): foto gigante não estoura a memória
/// nem o tick do slider; na folha ela tem centenas de pontos.
pub(super) const TETO_PIXELS: i32 = 2000;

/// Pixels de bytes de imagem (colar da área de transferência),
/// com o mesmo teto de 2000 px/lado do arquivo inserido.
pub(super) fn pixels_de_bytes(bytes: &gtk4::glib::Bytes) -> Result<(u32, u32, Vec<u8>), String> {
    let carregador = gtk4::gdk_pixbuf::PixbufLoader::new();
    // Pede a redução proporcional já na decodificação (o
    // set_size direto esticaria pra 2000×2000); o
    // scale_simple abaixo é o cinto se o formato ignorar.
    carregador.connect_size_prepared(|carregador, largura, altura| {
        if largura > TETO_PIXELS || altura > TETO_PIXELS {
            let escala =
                (TETO_PIXELS as f64 / largura as f64).min(TETO_PIXELS as f64 / altura as f64);
            carregador.set_size(
                ((largura as f64 * escala).round() as i32).max(1),
                ((altura as f64 * escala).round() as i32).max(1),
            );
        }
    });
    carregador.write(bytes).map_err(|e| e.to_string())?;
    carregador.close().map_err(|e| e.to_string())?;
    let pixbuf = carregador
        .pixbuf()
        .ok_or_else(|| "imagem inválida".to_string())?;
    let pixbuf = if pixbuf.width() > TETO_PIXELS || pixbuf.height() > TETO_PIXELS {
        let escala = (TETO_PIXELS as f64 / pixbuf.width() as f64)
            .min(TETO_PIXELS as f64 / pixbuf.height() as f64);
        let (w, h) = (
            ((pixbuf.width() as f64 * escala).round() as i32).max(1),
            ((pixbuf.height() as f64 * escala).round() as i32).max(1),
        );
        pixbuf
            .scale_simple(w, h, gtk4::gdk_pixbuf::InterpType::Bilinear)
            .unwrap_or(pixbuf)
    } else {
        pixbuf
    };
    let (largura, altura) = (pixbuf.width().max(0) as u32, pixbuf.height().max(0) as u32);
    let canais = pixbuf.n_channels() as usize;
    let passo = pixbuf.rowstride() as usize;
    let pixels = unsafe { pixbuf.pixels() };
    let mut rgba = Vec::with_capacity(largura as usize * altura as usize * 4);
    for y in 0..altura as usize {
        for x in 0..largura as usize {
            let origem = y * passo + x * canais;
            let alfa = if canais >= 4 { pixels[origem + 3] } else { 255 };
            rgba.extend_from_slice(&[pixels[origem], pixels[origem + 1], pixels[origem + 2], alfa]);
        }
    }
    Ok((largura, altura, rgba))
}

fn inserir_imagem(app: &Compartilhado, widgets: &Tela, caminho: PathBuf) {
    match ler_pixels(&caminho) {
        Ok((largura_px, altura_px, rgba)) => {
            inserir_pixels(app, widgets, largura_px, altura_px, rgba)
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

/// Insere pixels como imagem colocada (arquivo ou colar):
/// substitui a selecionada, senão entra no centro da página.
pub(super) fn inserir_pixels(
    app: &Compartilhado,
    widgets: &Tela,
    largura_px: u32,
    altura_px: u32,
    rgba: Vec<u8>,
) {
    flush_editor(app, widgets);
    {
        {
            let mut a = app.borrow_mut();
            // Substituir imagem original exige modificar;
            // imagem nova/colocada é preenchimento. Colar
            // imagem sem permissão não entra.
            let substitui_original = match a.selecao {
                Selecao::ImagemOriginal(_) => true,
                Selecao::Imagem(i) => a
                    .estado
                    .imagens
                    .get(i)
                    .map(|img| img.original.is_some())
                    .unwrap_or(false),
                _ => false,
            };
            let permitido = if substitui_original {
                a.pode_modificar()
            } else {
                a.pode_preencher() || a.pode_modificar()
            };
            if !permitido {
                let aviso = a.textos().pdf_nao_permite_alteracao;
                drop(a);
                status(widgets, aviso);
                return;
            }
            a.registrar();
            // Se uma imagem estava selecionada, esta substitui ela.
            let (area, cobrir, cobrir_pagina, original, substituir) = match a.selecao {
                Selecao::Imagem(i) => {
                    let antiga = a.estado.imagens[i].clone();
                    a.estado.imagens[i].apagada = true;
                    let substituir = antiga.original.is_some();
                    (
                        antiga.area,
                        antiga.cobrir_original,
                        antiga.cobrir_pagina,
                        antiga.original,
                        substituir,
                    )
                }
                Selecao::ImagemOriginal(i) => {
                    let original = a.imagens_originais[i].clone();
                    let area = original.area;
                    let pagina_original = original.pagina;
                    let original = if original.recurso.is_empty() {
                        None
                    } else {
                        Some(original)
                    };
                    (area, Some(area), Some(pagina_original), original, true)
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
                cobrir_pagina,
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
                sombra_distancia: 8.0,
                sombra_direcao: 45.0,
                sombra_suavidade: 0.0,
            });
            a.cortando = None;
            let nova = a.estado.imagens.len() - 1;
            a.selecionar_unico(Selecao::Imagem(nova));
            a.superficies_imagem.clear();
            a.superficies_imagem_ordem.clear();
            drop(a);
            atualizar(app, widgets);
        }
    }
}

pub(super) fn apagar_imagem(app: &Compartilhado, widgets: &Tela) {
    let mut a = app.borrow_mut();
    let permitido = match a.selecao {
        Selecao::ImagemOriginal(_) => a.pode_modificar(),
        Selecao::Imagem(i) => {
            if a.estado
                .imagens
                .get(i)
                .map(|img| img.original.is_some())
                .unwrap_or(false)
            {
                a.pode_modificar()
            } else {
                a.pode_preencher() || a.pode_modificar()
            }
        }
        _ => true,
    };
    if !permitido {
        let aviso = a.textos().pdf_nao_permite_alteracao;
        drop(a);
        status(widgets, aviso);
        return;
    }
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
                let pagina_original = original.pagina;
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
                    cobrir_pagina: Some(pagina_original),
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
        _ => unreachable!(),
    }
    a.cortando = None;
    a.selecionar_unico(Selecao::Nenhuma);
    drop(a);
    atualizar(app, widgets);
}

// ---------------------------------------------------------------------
// Imagem selecionada: girar, centralizar, tamanho exato em cm
// ---------------------------------------------------------------------

/// Índice da imagem selecionada no estado, materializando a
/// original com recorte raster da página quando preciso:
/// sem pixel, a cobertura branca do original deixava a
/// imagem branca ao mexer (tamanho/posição/ajuste em cm).
/// Quem chama já registrou no histórico.
fn imagem_selecionada(a: &mut super::janela::App) -> Option<usize> {
    match a.selecao {
        Selecao::Imagem(i) => a.estado.imagens.get(i).map(|_| i),
        Selecao::ImagemOriginal(i) => {
            let original = a.imagens_originais.get(i).cloned()?;
            // Já materializada antes? Reusa.
            if let Some(pos) = a.estado.imagens.iter().position(|img| {
                img.original
                    .as_ref()
                    .map(|o| o.pagina == original.pagina && o.ocorrencia == original.ocorrencia)
                    .unwrap_or(false)
                    && !img.apagada
            }) {
                a.selecao_area = None;
                a.selecao = Selecao::Imagem(pos);
                return Some(pos);
            }
            let area = original.area;
            let pagina_original = original.pagina;
            let recorte = super::clique::recortar_imagem_original(a, original.pagina, area, area);
            let (largura_px, altura_px, rgba) = match &recorte {
                Some(img) => (img.largura_px, img.altura_px, img.rgba.clone()),
                None => (0, 0, std::sync::Arc::from([] as [u8; 0])),
            };
            a.estado.imagens.push(Imagem {
                pagina: original.pagina,
                area,
                largura_px,
                altura_px,
                rgba,
                original: if original.recurso.is_empty() {
                    None
                } else {
                    Some(original)
                },
                // Sem pixel não cobre: cobrir de branco sem
                // desenhar por cima apagava a imagem da tela.
                cobrir_original: recorte.map(|_| area),
                cobrir_pagina: Some(pagina_original),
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
                sombra_distancia: 8.0,
                sombra_direcao: 45.0,
                sombra_suavidade: 0.0,
            });
            let pos = a.estado.imagens.len() - 1;
            a.selecao_area = None;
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
    // Girar com corte armado: o retângulo do corte não
    // vale na orientação nova — cancela o corte.
    a.cortando = None;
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
    a.cortando = None;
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
    if a.documento.is_none() || !a.pode_modificar() {
        return;
    }
    let pt = (cm.clamp(0.0, 10.0)) * 72.0 / 2.54;
    let atual = match qual {
        0 => a.estado.margens.cima,
        1 => a.estado.margens.baixo,
        2 => a.estado.margens.esquerda,
        _ => a.estado.margens.direita,
    };
    if (atual - pt).abs() < f64::EPSILON {
        return;
    }
    a.retrato_publico();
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
    a.cortando = None;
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

#[cfg(test)]
mod testes;
