//! Desenho da folha e cache de páginas renderizadas.
//!
//! Prévia fiel no Editar: quando um parágrafo editado cresce ou
//! encolhe, o fundo da folha não é mais a página original parada.
//! A página renderizada é pintada em faixas horizontais cortadas
//! logo abaixo de cada parágrafo editado; cada faixa desce (ou
//! sobe) o mesmo delta que a cópia salva aplica ao conteúdo
//! abaixo dele — linha, tabela, desenho vetorial e imagem
//! original descem junto na tela, igual à cópia. O vão que abre
//! é preenchido com o fundo amostrado da própria página (faixa
//! esticada da linha mais limpa perto do corte, pra cor de fundo
//! e borda vertical continuarem; senão a cor dominante).
//!
//! Por que não gerar a página modificada pelo caminho da cópia?
//! A API pública de `pdf_copia` só salva o documento inteiro num
//! arquivo (`salvar_copia(original, destino, estado)`): não há
//! gerar uma página só em memória. Usá-la a cada digitação
//! custaria carregar e regravar o PDF inteiro (e deixar cópia do
//! documento em arquivo temporário) pra mostrar uma página. A
//! faixa deslocada é instantânea, não aloca superfície nova nem
//! espera thread: digitar continua só com o debounce de 120 ms.
//! Se um dia `pdf_copia` expuser "página modificada em memória",
//! a prévia pode trocar a faixa por essa renderização exata.

use super::janela::{App, Compartilhado, Selecao, LIMITE_CACHE_BYTES, MARGEM_FOLHA};
use super::poppler;
use bigpdfeditor::modelo::*;
use bigpdfeditor::reflow;
use gtk4::cairo;
use std::collections::HashMap;

/// Margem de baixo onde a cópia manda o conteúdo que estourou
/// pra página nova (mesmo valor de `pdf_copia`). Na prévia, o
/// conteúdo deslocado que cruza essa linha some da folha, igual
/// à primeira página da cópia.
const MARGEM_BAIXO: f64 = 36.0;

/// Quanto um bloco editado empurra o conteúdo abaixo dele.
/// Mesma conta da cópia salva: diferença de linhas vezes a
/// altura da linha (corrigir uma letra sem mudar o nº de linhas
/// não empurra nada); apagar o texto inteiro puxa tudo pela
/// altura original do bloco.
pub(super) fn delta_bloco(bloco: &Bloco) -> f64 {
    if !bloco.foi_editado() {
        return 0.0;
    }
    if bloco.texto.trim().is_empty() {
        return -bloco.area.altura;
    }
    let altura_linha = bloco.formato.altura_linha();
    if !altura_linha.is_finite() || altura_linha <= 0.0 || !bloco.area.altura.is_finite() {
        return 0.0;
    }
    let linhas_novas =
        reflow::quebrar_paragrafo(&bloco.texto, bloco.area.largura, &bloco.formato).len() as f64;
    let altura_original = bloco.formato_original.altura_linha_simples();
    let linhas_originais = (bloco.area.altura / altura_original).round().max(1.0);
    let delta = linhas_novas * altura_linha - linhas_originais * altura_original;
    if delta.is_finite() {
        delta
    } else {
        0.0
    }
}

/// Um bloco editado que empurra o resto da página.
#[derive(Clone, Copy, Debug, PartialEq)]
struct DeltaBloco {
    indice: usize,
    pagina: usize,
    /// Pé do bloco na página original.
    baixo: f64,
    delta: f64,
}

fn deltas_editados(a: &App) -> Vec<DeltaBloco> {
    deltas_editados_em(a, None)
}

/// Só os deltas de uma página: desenhar a folha não pode
/// requebrar o texto de parágrafo editado de outra página.
fn deltas_da_pagina(a: &App, pagina: usize) -> Vec<DeltaBloco> {
    deltas_editados_em(a, Some(pagina))
}

fn deltas_editados_em(a: &App, pagina: Option<usize>) -> Vec<DeltaBloco> {
    a.estado
        .blocos
        .iter()
        .enumerate()
        .filter(|(_, bloco)| pagina.map(|p| bloco.pagina == p).unwrap_or(true))
        .filter_map(|(indice, bloco)| {
            let delta = delta_bloco(bloco);
            // Abaixo de meio ponto a cópia também não desloca o
            // desenho; a tela fica consistente com o fundo.
            (delta.abs() > 0.5).then_some(DeltaBloco {
                indice,
                pagina: bloco.pagina,
                baixo: bloco.area.baixo(),
                delta,
            })
        })
        .collect()
}

/// Quanto um ponto da página se desloca por causa dos blocos
/// editados acima dele — o mesmo critério da cópia: bloco cujo
/// pé está acima do ponto (com 2 pt de folga) empurra o ponto.
fn deslocamento_deltas(deltas: &[DeltaBloco], y: f64, exceto: Option<usize>) -> f64 {
    deltas
        .iter()
        .filter(|d| Some(d.indice) != exceto && d.baixo <= y + 2.0)
        .map(|d| d.delta)
        .sum()
}

/// Corte horizontal na página renderizada: abaixo dele, tudo
/// desce `delta` (acumulado com os cortes acima).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Corte {
    y: f64,
    delta: f64,
}

fn cortes_de(deltas: &[DeltaBloco], altura_pagina: f64) -> Vec<Corte> {
    let mut cortes: Vec<Corte> = deltas
        .iter()
        .map(|d| Corte {
            // Corta no pé do parágrafo: o pé já é a caixa do
            // texto (descida de letra dentro), e linha colada
            // logo abaixo dele desce junto, como na cópia
            // (que desloca conteúdo a partir de `baixo - 2`).
            y: d.baixo.clamp(0.0, altura_pagina.max(0.0)),
            delta: d.delta,
        })
        .collect();
    cortes.sort_by(|a, b| a.y.total_cmp(&b.y));
    cortes
}

/// Faixa horizontal da página original e quanto ela desce.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Segmento {
    y0: f64,
    y1: f64,
    desloc: f64,
}

fn segmentos_de(cortes: &[Corte], altura_pagina: f64) -> Vec<Segmento> {
    let mut segmentos = Vec::with_capacity(cortes.len() + 1);
    let mut inicio = 0.0;
    let mut acumulado = 0.0;
    for corte in cortes {
        if corte.y > inicio {
            segmentos.push(Segmento {
                y0: inicio,
                y1: corte.y,
                desloc: acumulado,
            });
            inicio = corte.y;
        }
        acumulado += corte.delta;
    }
    if altura_pagina > inicio {
        segmentos.push(Segmento {
            y0: inicio,
            y1: altura_pagina,
            desloc: acumulado,
        });
    }
    segmentos
}

/// Faixa de fundo esticada pra preencher o vão de um corte que
/// cresceu: uma linha de pixels da própria página perto do
/// corte, esticada na vertical. Mantém cor de fundo que muda
/// na horizontal (célula colorida, margem branca) e faz borda
/// vertical atravessar o vão em vez de quebrar.
struct FaixaFundo {
    /// Destino em pontos da página (topo e pé do vão).
    y0: f64,
    y1: f64,
    linha: cairo::ImageSurface,
}

/// Item original que atravessa um corte sem descer na cópia
/// (imagem, borda de tabela, moldura): restaurado no lugar a
/// partir da página original, e o fantasma que as faixas
/// deslocaram pra baixo dele é coberto com fundo. Imagem
/// restaura a área inteira; desenho vetorial restaura só as
/// faixas dos segmentos (o interior da moldura continua
/// deslocando, como na cópia).
struct Restauracao {
    faixas: Vec<Retangulo>,
    desloc_topo: f64,
    desloc_pe: f64,
    /// Cobrir a faixa fantasma inteira (vetorial) ou só o rabo
    /// abaixo dela (imagem, pra não apagar o que desceu certo).
    cobrir_inteiro: bool,
}

/// Tudo que a pintura do fundo precisa quando há prévia ativa.
struct Previa {
    segmentos: Vec<Segmento>,
    /// Cor de fundo dominante perto dos cortes (pro vão sem
    /// faixa limpa, pro pé da folha ao encolher e pras coberturas
    /// por cima do fundo deslocado).
    fundo: (f64, f64, f64),
    faixas: Vec<FaixaFundo>,
}

pub(super) fn renderizar_pagina(
    documento: &poppler::Documento,
    pagina: usize,
    zoom: f64,
) -> Option<cairo::ImageSurface> {
    let (largura, altura) = documento.tamanho_pagina(pagina);
    // Teto de pixels: página gigante/zoom extremo não pode alocar
    // centenas de MB nem travar a tela.
    if largura * zoom > 6000.0 || altura * zoom > 6000.0 {
        return None;
    }
    let w = (largura * zoom).ceil().max(1.0) as i32;
    let h = (altura * zoom).ceil().max(1.0) as i32;
    let superficie = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
    let contexto = cairo::Context::new(&superficie).ok()?;
    contexto.set_source_rgb(1.0, 1.0, 1.0);
    contexto.paint().ok()?;
    contexto.scale(zoom, zoom);
    documento.renderizar(pagina, &contexto);
    superficie.flush();
    Some(superficie)
}

fn folha_em_branco(largura: f64, altura: f64, zoom: f64) -> Option<cairo::ImageSurface> {
    if largura * zoom > 6000.0 || altura * zoom > 6000.0 {
        return None;
    }
    let w = (largura * zoom).ceil().max(1.0) as i32;
    let h = (altura * zoom).ceil().max(1.0) as i32;
    let superficie = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
    let contexto = cairo::Context::new(&superficie).ok()?;
    contexto.set_source_rgb(1.0, 1.0, 1.0);
    contexto.paint().ok()?;
    superficie.flush();
    Some(superficie)
}

/// Gira a página renderizada (giro extra da página, horário).
pub(super) fn girar_superficie(superficie: cairo::ImageSurface, graus: i64) -> cairo::ImageSurface {
    let graus = graus.rem_euclid(360);
    if graus == 0 {
        return superficie;
    }
    let (w, h) = (superficie.width(), superficie.height());
    let (nw, nh) = if graus == 180 { (w, h) } else { (h, w) };
    let Ok(nova) = cairo::ImageSurface::create(cairo::Format::ARgb32, nw, nh) else {
        return superficie;
    };
    if let Ok(contexto) = cairo::Context::new(&nova) {
        contexto.set_source_rgb(1.0, 1.0, 1.0);
        let _ = contexto.paint();
        match graus {
            90 => {
                contexto.translate(nw as f64, 0.0);
                contexto.rotate(std::f64::consts::FRAC_PI_2);
            }
            180 => {
                contexto.translate(nw as f64, nh as f64);
                contexto.rotate(std::f64::consts::PI);
            }
            _ => {
                contexto.translate(0.0, nh as f64);
                contexto.rotate(-std::f64::consts::FRAC_PI_2);
            }
        }
        let _ = contexto.set_source_surface(&superficie, 0.0, 0.0);
        let _ = contexto.paint();
    }
    nova.flush();
    nova
}

pub(super) fn guardar_cache(
    a: &mut App,
    pagina: usize,
    zoom: f64,
    superficie: cairo::ImageSurface,
) {
    let chave = (pagina, (zoom * 100.0) as i32);
    if !a.cache.contains_key(&chave) {
        a.cache_ordem.push_back(chave);
    }
    a.cache.insert(chave, superficie);
    // Limite de memória: descarta as mais antigas.
    loop {
        let total: usize = a
            .cache
            .values()
            .map(|s| (s.width() * s.height() * 4) as usize)
            .sum();
        if total <= LIMITE_CACHE_BYTES || a.cache_ordem.len() <= 1 {
            break;
        }
        // Descarta a mais antiga que não é a página/zoom na tela;
        // zooms velhos da mesma página também saem.
        let atual = (a.pagina, (a.zoom * 100.0) as i32);
        match a.cache_ordem.iter().position(|&c| c != atual) {
            Some(posicao) => {
                if let Some(velha) = a.cache_ordem.remove(posicao) {
                    a.cache.remove(&velha);
                }
            }
            None => break,
        }
    }
}

/// Cor dominante de uma linha de pixels (BGRA pré-multiplicado,
/// alfa cheio porque a página é pintada sobre branco) e que
/// fração da linha foge dela — linha de texto tem muita fuga,
/// linha de fundo quase nenhuma, borda vertical pouquíssima.
fn cor_dominante_linha(linha: &[u8], passo_x: usize) -> ((f64, f64, f64), f64) {
    // Baldes de 4 bits por canal: fundo de verdade concentra,
    // antialias de letra espalha. Só os baldes tocados entram
    // na lista — zerar 4096 baldes por linha custava mais que
    // amostrar a linha.
    let mut amostras: Vec<(u8, u8, u8)> = Vec::new();
    let mut baldes: Vec<(usize, u32, u64, u64, u64)> = Vec::new();
    for px in linha.as_chunks::<4>().0.iter().step_by(passo_x.max(1)) {
        let (b, g, r) = (px[0], px[1], px[2]);
        amostras.push((r, g, b));
        let chave = (((r >> 4) as usize) << 8) | (((g >> 4) as usize) << 4) | (b >> 4) as usize;
        match baldes.iter_mut().find(|balde| balde.0 == chave) {
            Some(balde) => {
                balde.1 += 1;
                balde.2 += r as u64;
                balde.3 += g as u64;
                balde.4 += b as u64;
            }
            None => baldes.push((chave, 1, r as u64, g as u64, b as u64)),
        }
    }
    if amostras.is_empty() {
        return ((1.0, 1.0, 1.0), 0.0);
    }
    let &(_, n, sr, sg, sb) = baldes.iter().max_by_key(|b| b.1).unwrap();
    let cor = (
        sr as f64 / n as f64,
        sg as f64 / n as f64,
        sb as f64 / n as f64,
    );
    let fuga = amostras
        .iter()
        .filter(|&&(r, g, b)| {
            (r as f64 - cor.0).abs() > 36.0
                || (g as f64 - cor.1).abs() > 36.0
                || (b as f64 - cor.2).abs() > 36.0
        })
        .count();
    (
        (cor.0 / 255.0, cor.1 / 255.0, cor.2 / 255.0),
        fuga as f64 / amostras.len() as f64,
    )
}

/// Cor de fundo perto de uma área (linha logo acima ou logo
/// abaixo dela, a mais limpa das duas). É a cor da cobertura
/// que apaga o texto/imagem original: parágrafo dentro de
/// célula colorida não pode virar buraco branco — ou da cor
/// mediana da página — ao editar.
fn cor_fundo_perto(
    superficie: &mut cairo::ImageSurface,
    topo: f64,
    pe: f64,
    zoom: f64,
) -> Option<(f64, f64, f64)> {
    superficie.flush();
    let (largura_px, altura_px, passo) =
        (superficie.width(), superficie.height(), superficie.stride());
    if largura_px <= 0 || altura_px <= 0 || passo <= 0 {
        return None;
    }
    let dados = superficie.data().ok()?;
    let passo_x = ((largura_px / 256).max(1)) as usize;
    let mut melhor: Option<(f64, (f64, f64, f64))> = None;
    for y_pt in [topo - 4.0, pe + 4.0] {
        let y = (y_pt * zoom).round() as i32;
        if y < 0 || y >= altura_px {
            continue;
        }
        let inicio = (y * passo) as usize;
        let Some(linha) = dados.get(inicio..inicio + (largura_px * 4) as usize) else {
            continue;
        };
        let (cor, fuga) = cor_dominante_linha(linha, passo_x);
        if melhor.map(|(f, _)| fuga < f).unwrap_or(true) {
            melhor = Some((fuga, cor));
        }
    }
    // Linha dominada por desenho não é fundo confiável.
    melhor.filter(|(fuga, _)| *fuga <= 0.5).map(|(_, cor)| cor)
}

/// Prepara a prévia a partir da página renderizada: segmentos,
/// cor de fundo e faixas de fundo pros vãos. Amostra só algumas
/// linhas perto dos cortes — custo desprezível perto de pintar
/// a página, e nada fica guardado entre desenhos (sem cache pra
/// invalidar, sem superfície extra na memória).
fn preparar_previa(
    superficie: &mut cairo::ImageSurface,
    cortes: &[Corte],
    altura_pagina: f64,
    zoom: f64,
) -> Previa {
    let segmentos = segmentos_de(cortes, altura_pagina);
    let mut previa = Previa {
        segmentos,
        fundo: (1.0, 1.0, 1.0),
        faixas: Vec::new(),
    };
    if cortes.is_empty() {
        return previa;
    }
    superficie.flush();
    let (largura_px, altura_px, passo) =
        (superficie.width(), superficie.height(), superficie.stride());
    if largura_px <= 0 || altura_px <= 0 || passo <= 0 {
        return previa;
    }
    // Linhas candidatas a fundo, por corte, e a linha escolhida
    // pra esticar em cada vão. Guardamos os pixels crus da
    // escolhida pra montar a faixinha depois de soltar os dados.
    let mut fundos: Vec<(f64, f64, f64)> = Vec::new();
    let mut escolhidas: Vec<(f64, f64, Vec<u8>)> = Vec::new();
    {
        let Ok(dados) = superficie.data() else {
            return previa;
        };
        let linha_px = |y_pt: f64| -> Option<&[u8]> {
            let y = (y_pt * zoom).round() as i32;
            if y < 0 || y >= altura_px {
                return None;
            }
            let inicio = (y * passo) as usize;
            dados.get(inicio..inicio + (largura_px * 4) as usize)
        };
        let passo_x = ((largura_px / 256).max(1)) as usize;
        let mut acumulado = 0.0;
        for corte in cortes {
            // Procura a linha mais limpa num raio de 6 pt do
            // corte: é o fundo que a cópia mostraria no vão.
            let mut melhor: Option<(f64, (f64, f64, f64), i32)> = None;
            // Da mais perto pra mais longe: linha limpa na
            // primeira tentativa encerra a busca (o caso comum
            // é o vão em branco logo abaixo do parágrafo).
            for dy in [0i32, -1, 1, -2, 2, -3, 3, -4, 4, -5, 5, -6, 6] {
                let Some(linha) = linha_px(corte.y + dy as f64) else {
                    continue;
                };
                let (cor, fuga) = cor_dominante_linha(linha, passo_x);
                let melhor_que = match &melhor {
                    None => true,
                    Some((fuga_melhor, _, dy_melhor)) => {
                        fuga < *fuga_melhor - 0.001
                            || ((fuga - *fuga_melhor).abs() <= 0.001 && dy.abs() < dy_melhor.abs())
                    }
                };
                if melhor_que {
                    melhor = Some((fuga, cor, dy));
                }
                if fuga == 0.0 {
                    break;
                }
            }
            if let Some((fuga, cor, dy)) = melhor {
                fundos.push(cor);
                // Só estica linha quase limpa: linha com texto
                // esticada viraria borrão vertical embaixo de
                // cada letra. Borda vertical (fuga de ~1%)
                // passa e continua atravessando o vão, como na
                // cópia, onde a borda é um desenho só.
                if corte.delta > 0.5 && fuga <= 0.03 {
                    if let Some(linha) = linha_px(corte.y + dy as f64) {
                        escolhidas.push((
                            corte.y + acumulado,
                            corte.y + acumulado + corte.delta,
                            linha.to_vec(),
                        ));
                    }
                }
            }
            acumulado += corte.delta;
        }
    }
    if !fundos.is_empty() {
        // Mediana por canal: um corte sobre fundo estranho não
        // pinta a folha inteira da cor errada.
        let mediana = |indice: usize| {
            let mut valores: Vec<f64> = fundos.iter().map(|c| [c.0, c.1, c.2][indice]).collect();
            valores.sort_by(|a, b| a.total_cmp(b));
            valores[valores.len() / 2]
        };
        previa.fundo = (mediana(0), mediana(1), mediana(2));
    }
    for (y0, y1, pixels) in escolhidas {
        let passo_faixa = cairo::Format::ARgb32
            .stride_for_width(largura_px as u32)
            .unwrap_or(largura_px * 4);
        let mut dados = vec![0u8; passo_faixa as usize];
        let copia = pixels.len().min(dados.len());
        dados[..copia].copy_from_slice(&pixels[..copia]);
        if let Ok(linha) = cairo::ImageSurface::create_for_data(
            dados,
            cairo::Format::ARgb32,
            largura_px,
            1,
            passo_faixa,
        ) {
            previa.faixas.push(FaixaFundo { y0, y1, linha });
        }
    }
    previa
}

/// Pinta a página (sombra + fundo). Sem prévia, é a página
/// original inteira; com prévia, são as faixas deslocadas, os
/// vãos com fundo da própria página e as imagens originais que
/// atravessam um corte restauradas no lugar (na cópia, imagem
/// cujo topo está acima do parágrafo não desce — é um objeto
/// só, não pode ser cortada ao meio na tela).
#[allow(clippy::too_many_arguments)]
fn pintar_fundo(
    contexto: &cairo::Context,
    superficie: &cairo::ImageSurface,
    previa: Option<&Previa>,
    restauracoes: &[Restauracao],
    ocultar: &[Retangulo],
    largura: f64,
    altura: f64,
    zoom: f64,
) {
    contexto.set_source_rgba(0.0, 0.0, 0.0, 0.35);
    contexto.rectangle(
        MARGEM_FOLHA + 3.0,
        MARGEM_FOLHA + 4.0,
        largura * zoom,
        altura * zoom,
    );
    let _ = contexto.fill();

    let Some(previa) = previa else {
        let _ = contexto.set_source_surface(superficie, MARGEM_FOLHA, MARGEM_FOLHA);
        contexto.rectangle(MARGEM_FOLHA, MARGEM_FOLHA, largura * zoom, altura * zoom);
        let _ = contexto.fill();
        return;
    };

    // Fronteiras arredondadas pro pixel: faixa e vão vizinhos
    // dividem a mesma fronteira, sem costura de antialias.
    let y_tela = |y_pt: f64| (MARGEM_FOLHA + y_pt * zoom).round();
    contexto.save().ok();
    contexto.rectangle(MARGEM_FOLHA, MARGEM_FOLHA, largura * zoom, altura * zoom);
    contexto.clip();
    // Fundo só onde nenhuma faixa cobre: vão de crescimento e
    // pé que sobra ao encolher mostram fundo, não a página
    // velha — sem repintar a folha inteira por baixo.
    let limite = altura - MARGEM_BAIXO;
    contexto.set_source_rgb(previa.fundo.0, previa.fundo.1, previa.fundo.2);
    let mut coberto_ate = 0.0f64;
    for segmento in &previa.segmentos {
        let topo = (segmento.y0 + segmento.desloc).clamp(0.0, altura);
        let mut pe = (segmento.y1 + segmento.desloc).clamp(0.0, altura);
        if segmento.desloc > 0.5 {
            pe = pe.min(limite.max(0.0));
        }
        if topo > coberto_ate {
            contexto.rectangle(
                MARGEM_FOLHA,
                y_tela(coberto_ate),
                largura * zoom,
                y_tela(topo) - y_tela(coberto_ate),
            );
            let _ = contexto.fill();
        }
        coberto_ate = coberto_ate.max(pe);
    }
    if coberto_ate < altura {
        contexto.rectangle(
            MARGEM_FOLHA,
            y_tela(coberto_ate),
            largura * zoom,
            y_tela(altura) - y_tela(coberto_ate),
        );
        let _ = contexto.fill();
    }
    for faixa in &previa.faixas {
        // Vão que passa da margem de baixo é rodapé: fundo
        // sólido, sem esticar borda pra onde o conteúdo que
        // estourou não vai aparecer.
        let (topo, pe) = (y_tela(faixa.y0), y_tela(faixa.y1.min(limite)));
        if pe <= topo {
            continue;
        }
        contexto.save().ok();
        contexto.translate(MARGEM_FOLHA, topo);
        contexto.scale(1.0, pe - topo);
        let _ = contexto.set_source_surface(&faixa.linha, 0.0, 0.0);
        contexto.source().set_filter(cairo::Filter::Nearest);
        contexto.rectangle(0.0, 0.0, largura * zoom, 1.0);
        let _ = contexto.fill();
        contexto.restore().ok();
    }
    for segmento in &previa.segmentos {
        let topo = y_tela(segmento.y0 + segmento.desloc);
        let mut pe = y_tela(segmento.y1 + segmento.desloc);
        if segmento.desloc > 0.5 {
            // Estourou a margem de baixo: na cópia esse conteúdo
            // foi pra página nova, então some da folha aqui
            // também em vez de ficar espremido no rodapé.
            pe = pe.min(y_tela(limite));
        }
        if pe <= topo {
            continue;
        }
        contexto.save().ok();
        contexto.rectangle(MARGEM_FOLHA, topo, largura * zoom, pe - topo);
        contexto.clip();
        let _ = contexto.set_source_surface(superficie, MARGEM_FOLHA, topo - segmento.y0 * zoom);
        let _ = contexto.paint();
        contexto.restore().ok();
    }
    for restauracao in restauracoes {
        // Fantasma deslocado: as faixas desceram a parte de
        // baixo do item, mas na cópia ele inteiro ficou no
        // lugar. Cobre o fantasma e repinta o original.
        let rabo = restauracao.desloc_pe - restauracao.desloc_topo;
        if rabo > 0.5 {
            contexto.set_source_rgb(previa.fundo.0, previa.fundo.1, previa.fundo.2);
            for faixa in &restauracao.faixas {
                if restauracao.cobrir_inteiro {
                    contexto.rectangle(
                        MARGEM_FOLHA + faixa.x * zoom,
                        MARGEM_FOLHA + (faixa.y + restauracao.desloc_pe) * zoom,
                        faixa.largura * zoom,
                        faixa.altura * zoom,
                    );
                } else {
                    contexto.rectangle(
                        MARGEM_FOLHA + faixa.x * zoom,
                        MARGEM_FOLHA + (faixa.baixo() + restauracao.desloc_topo) * zoom,
                        faixa.largura * zoom,
                        rabo * zoom,
                    );
                }
                let _ = contexto.fill();
            }
        }
        for faixa in &restauracao.faixas {
            contexto.save().ok();
            contexto.rectangle(
                MARGEM_FOLHA + faixa.x * zoom,
                MARGEM_FOLHA + (faixa.y + restauracao.desloc_topo) * zoom,
                faixa.largura * zoom,
                faixa.altura * zoom,
            );
            contexto.clip();
            let _ = contexto.set_source_surface(
                superficie,
                MARGEM_FOLHA,
                MARGEM_FOLHA + restauracao.desloc_topo * zoom,
            );
            let _ = contexto.paint();
            contexto.restore().ok();
        }
    }
    // Item empurrado que cruza a margem de baixo foi inteiro
    // pra página nova da cópia: some inteiro da folha, não
    // fica cortado no rodapé.
    if !ocultar.is_empty() {
        contexto.set_source_rgb(previa.fundo.0, previa.fundo.1, previa.fundo.2);
        for area in ocultar {
            contexto.rectangle(
                MARGEM_FOLHA + area.x * zoom,
                MARGEM_FOLHA + area.y * zoom,
                area.largura * zoom,
                area.altura * zoom,
            );
            let _ = contexto.fill();
        }
    }
    contexto.restore().ok();
}

// ---------------------------------------------------------------------
// Desenho da folha
// ---------------------------------------------------------------------

/// Rolagem contínua: desenha só as páginas visíveis no recorte
/// atual (mais nada — arquivo de 1.000 páginas não renderiza o
/// documento inteiro). Fora da tela, a altura certa já está no
/// tamanho do conteúdo, então a barra não pula.
pub(super) fn desenhar(app: &Compartilhado, contexto: &cairo::Context, origem: (f64, f64)) {
    contexto.set_source_rgb(0.55, 0.56, 0.58);
    let _ = contexto.paint();
    contexto.translate(origem.0, origem.1);
    let paginas: Vec<usize> = {
        let a = app.borrow();
        if a.documento.is_none() {
            return;
        }
        let (_, y0, _, y1) = contexto.clip_extents().unwrap_or((0.0, 0.0, 0.0, 0.0));
        (0..a.tamanhos.len())
            .filter(|&p| {
                let (_, oy) = a.origem_pagina(p);
                let baixo = oy + a.tamanhos[p].1 * a.zoom;
                baixo >= y0 && oy <= y1
            })
            .collect()
    };
    for pagina in paginas {
        let (ox, oy) = app.borrow().origem_pagina(pagina);
        contexto.save().ok();
        contexto.translate(ox - MARGEM_FOLHA, oy - MARGEM_FOLHA);
        desenhar_pagina(app, contexto, pagina);
        contexto.restore().ok();
    }
}

fn desenhar_pagina(app: &Compartilhado, contexto: &cairo::Context, pagina: usize) {
    let mut a = app.borrow_mut();
    let (largura, altura) = a.tamanhos.get(pagina).copied().unwrap_or((595.0, 842.0));
    let zoom = a.zoom;
    let chave = (pagina, (zoom * 100.0) as i32);
    if !a.cache.contains_key(&chave) {
        let superficie = {
            let pagina_doc = a.estado.paginas.get(pagina).copied();
            match pagina_doc {
                Some(doc) if doc.origem.is_none() => folha_em_branco(doc.largura, doc.altura, zoom),
                Some(doc) => {
                    let documento = a.documento.as_ref().unwrap();
                    renderizar_pagina(documento, doc.origem.unwrap_or(pagina), zoom)
                        .map(|s| girar_superficie(s, doc.rotacao))
                }
                None => {
                    let documento = a.documento.as_ref().unwrap();
                    renderizar_pagina(documento, pagina, zoom)
                }
            }
        };
        if let Some(superficie) = superficie {
            guardar_cache(&mut a, pagina, zoom, superficie);
        }
    }

    // Deltas dos parágrafos editados desta página, calculados
    // uma vez por desenho e reusados no fundo e em tudo que vai
    // por cima (antes cada campo/caixinha requebrava o texto).
    let deltas = deltas_da_pagina(&a, pagina);
    let cortes = cortes_de(&deltas, altura);
    let desloc_em = |y: f64| deslocamento_deltas(&deltas, y, None);
    let deslocamentos: HashMap<usize, f64> = a
        .estado
        .blocos
        .iter()
        .enumerate()
        .filter(|(_, b)| b.pagina == pagina)
        .map(|(i, b)| (i, deslocamento_deltas(&deltas, b.area.y, Some(i))))
        .collect();
    let delta_proprio: HashMap<usize, f64> = deltas.iter().map(|d| (d.indice, d.delta)).collect();
    let limite = (altura - MARGEM_BAIXO).max(0.0);

    // Imagens originais que atravessam um corte sem descer na
    // cópia (topo acima do pé do parágrafo editado): o fundo em
    // faixas as cortaria ao meio, então são restauradas inteiras
    // no lugar depois das faixas. Se o usuário já mexeu nelas
    // (mover/apagar/substituir), quem manda é a imagem colocada.
    let atravessa_corte = |area: &Retangulo| {
        deltas
            .iter()
            .any(|d| area.y < d.baixo - 2.0 && area.baixo() > d.baixo)
    };
    let mut restauracoes: Vec<Restauracao> = Vec::new();
    if !cortes.is_empty() {
        for original in a
            .imagens_originais
            .iter()
            .filter(|o| o.pagina == pagina && atravessa_corte(&o.area))
            .filter(|o| !imagem_original_mexida(&a, o))
        {
            restauracoes.push(Restauracao {
                faixas: vec![original.area],
                desloc_topo: desloc_em(original.area.y),
                desloc_pe: desloc_em(original.area.baixo()),
                cobrir_inteiro: false,
            });
        }
        // Vetorial que atravessa o corte (borda de tabela
        // envolvendo o parágrafo): na cópia não desce, na tela
        // as faixas esticavam a borda. Restaura os segmentos.
        for caminho in a
            .caminhos
            .iter()
            .filter(|c| c.pagina == pagina && atravessa_corte(&c.area))
        {
            restauracoes.push(Restauracao {
                faixas: caminho.faixas.clone(),
                desloc_topo: desloc_em(caminho.area.y),
                desloc_pe: desloc_em(caminho.area.baixo()),
                cobrir_inteiro: true,
            });
        }
    }
    // Itens empurrados cruzando a margem de baixo: inteiro pra
    // página nova na cópia, inteiro fora da folha na prévia.
    let mut ocultar: Vec<Retangulo> = Vec::new();
    if !cortes.is_empty() {
        let mut considerar = |area: Retangulo| {
            let desloc = desloc_em(area.y);
            let deslocada = area.deslocado(0.0, desloc);
            if desloc > 0.5 && deslocada.baixo() > limite + 0.5 && deslocada.y < limite {
                ocultar.push(deslocada);
            }
        };
        for original in a
            .imagens_originais
            .iter()
            .filter(|o| o.pagina == pagina && !imagem_original_mexida(&a, o))
        {
            considerar(original.area);
        }
        for caminho in a.caminhos.iter().filter(|c| c.pagina == pagina) {
            considerar(caminho.area);
        }
        for bloco in a
            .estado
            .blocos
            .iter()
            .filter(|b| b.pagina == pagina && !b.foi_editado())
        {
            considerar(bloco.area);
        }
        for campo in a.estado.campos.iter().filter(|c| c.pagina == pagina) {
            considerar(campo.area);
        }
        for (_i, caixa) in a
            .estado
            .caixinhas
            .iter()
            .enumerate()
            .filter(|(_, c)| c.pagina == pagina)
        {
            considerar(caixa.area);
        }
    }

    // Áreas que vão precisar de cobertura com cor de fundo
    // local: bloco editado/selecionado e imagem original que
    // foi movida/apagada/substituída.
    let areas_cobertura_bloco: Vec<(usize, f64, f64)> = a
        .estado
        .blocos
        .iter()
        .enumerate()
        .filter(|(i, b)| b.pagina == pagina && (b.foi_editado() || a.selecao == Selecao::Bloco(*i)))
        .map(|(i, b)| (i, b.area.y, b.area.baixo()))
        .collect();
    let areas_cobertura_imagem: Vec<(usize, f64, f64)> = a
        .estado
        .imagens
        .iter()
        .enumerate()
        .filter(|(_, img)| img.pagina == pagina)
        .filter_map(|(i, img)| img.cobrir_original.map(|o| (i, o.y, o.baixo())))
        .collect();

    // Sombra + página renderizada (em faixas deslocadas quando
    // há parágrafo editado empurrando o resto).
    let (previa, cores_bloco, cores_imagem) = match a.cache.get_mut(&chave) {
        Some(superficie) => {
            let previa = if cortes.is_empty() {
                None
            } else {
                Some(preparar_previa(superficie, &cortes, altura, zoom))
            };
            let cores = |areas: &[(usize, f64, f64)],
                         superficie: &mut cairo::ImageSurface|
             -> HashMap<usize, (f64, f64, f64)> {
                areas
                    .iter()
                    .filter_map(|&(i, topo, pe)| {
                        cor_fundo_perto(superficie, topo, pe, zoom).map(|cor| (i, cor))
                    })
                    .collect()
            };
            let cores_bloco = cores(&areas_cobertura_bloco, superficie);
            let cores_imagem = cores(&areas_cobertura_imagem, superficie);
            (previa, cores_bloco, cores_imagem)
        }
        None => (None, HashMap::new(), HashMap::new()),
    };
    let fundo = previa.as_ref().map(|p| p.fundo).unwrap_or((1.0, 1.0, 1.0));
    if let Some(superficie) = a.cache.get(&chave) {
        pintar_fundo(
            contexto,
            superficie,
            previa.as_ref(),
            &restauracoes,
            &ocultar,
            largura,
            altura,
            zoom,
        );
    }

    // Daqui pra baixo, coordenadas em pontos do PDF, recortadas
    // na folha: edição que estourou não pinta no fundo cinza.
    contexto.save().ok();
    contexto.translate(MARGEM_FOLHA, MARGEM_FOLHA);
    contexto.scale(zoom, zoom);
    contexto.rectangle(0.0, 0.0, largura, altura);
    contexto.clip();

    // Cobre e redesenha blocos editados. Bloco não
    // editado empurrado já desceu no fundo em faixas — cobrir e
    // redesenhar duplicaria o texto dele.
    {
        for (i, bloco) in a.estado.blocos.iter().enumerate() {
            if bloco.pagina != pagina {
                continue;
            }
            let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
            let selecionado = a.selecao == Selecao::Bloco(i);
            if !bloco.foi_editado() && !selecionado {
                continue;
            }
            // Cobre o texto original onde ele está no fundo: na
            // posição deslocada pelos editados acima. Ao
            // encolher, cobre só até onde o bloco novo alcança —
            // abaixo disso o conteúdo que subiu já está no fundo
            // e não pode ser apagado pela cobertura.
            let delta = delta_proprio.get(&i).copied().unwrap_or(0.0);
            let altura_cobrir = (bloco.area.altura + delta.min(0.0)).max(0.0);
            let cor_cobertura = cores_bloco.get(&i).copied().unwrap_or(fundo);
            contexto.set_source_rgb(cor_cobertura.0, cor_cobertura.1, cor_cobertura.2);
            contexto.rectangle(
                bloco.area.x - 2.0,
                bloco.area.y + desloc - 2.0,
                bloco.area.largura + 4.0,
                altura_cobrir + 4.0,
            );
            let _ = contexto.fill();
            if !selecionado {
                let fonte_tela = bloco
                    .fonte_original
                    .as_ref()
                    .and_then(|nome| a.fontes_tela.get(nome))
                    .map(|f| f.familia_principal(bloco.formato.familia));
                desenhar_texto_bloco(contexto, bloco, desloc, limite, fonte_tela.as_deref());
            }
        }
    }
    {
        // Moldura dos blocos: contorno laranja tracejado, sem
        // fundo — bem diferente do fundo azul do preencher,
        // pra olhar e saber o que é o quê.
        for (i, bloco) in a.estado.blocos.iter().enumerate() {
            if bloco.pagina != pagina {
                continue;
            }
            let selecionado = a.selecao == Selecao::Bloco(i);
            if selecionado {
                // Uma caixa só: a borda do editor GTK já marca o
                // bloco; desenhar outra moldura aqui duplicava.
                continue;
            }
            if a.hover != Some((2, i)) {
                // Folha limpa fora do hover.
                continue;
            }
            contexto.set_source_rgba(0.85, 0.45, 0.1, 0.55);
            contexto.set_line_width(0.8);
            contexto.set_dash(&[4.0, 3.0], 0.0);
            let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
            let mut altura_bloco = if bloco.foi_editado() {
                reflow::altura(&bloco.texto, bloco.area.largura, &bloco.formato)
            } else {
                bloco.area.altura
            };
            // Bloco editado que estourou a margem de baixo
            // continua na página nova da cópia: a moldura para
            // na margem em vez de atravessar o rodapé.
            if bloco.foi_editado() {
                altura_bloco = altura_bloco.min((limite - (bloco.area.y + desloc)).max(0.0));
            }
            contexto.rectangle(
                bloco.area.x + bloco.deslocamento.0 - 2.0,
                bloco.area.y + bloco.deslocamento.1 + desloc - 2.0,
                bloco.area.largura + 4.0,
                altura_bloco + 4.0,
            );
            let _ = contexto.stroke();
            contexto.set_dash(&[], 0.0);
        }
        // Imagens originais selecionáveis, onde elas estão na
        // prévia (deslocadas junto com o resto, igual à cópia).
        for (i, original) in a.imagens_originais.iter().enumerate() {
            if original.pagina != pagina || imagem_original_mexida(&a, original) {
                continue;
            }
            let desloc = desloc_em(original.area.y);
            let area = original.area.deslocado(0.0, desloc);
            let selecionada = a.selecao == Selecao::ImagemOriginal(i);
            // Empurrada pra página nova na cópia: sem moldura
            // fantasma no rodapé (selecionada continua visível
            // pra não perder o objeto de vista).
            if !selecionada && desloc > 0.5 && area.baixo() > limite + 0.5 {
                continue;
            }
            contexto.set_source_rgba(0.25, 0.45, 0.9, if selecionada { 0.95 } else { 0.3 });
            contexto.set_line_width(if selecionada { 1.6 } else { 0.8 });
            contexto.rectangle(area.x, area.y, area.largura, area.altura);
            let _ = contexto.stroke();
            if selecionada {
                desenhar_alcas(contexto, area, a.zoom);
            }
        }
    }

    // Campos e caixinhas: fundo azul marca onde dá pra
    // preencher (parágrafo é contorno laranja, sem fundo);
    // texto/X preenchido sempre aparece.
    {
        for (i, campo) in a.estado.campos.iter().enumerate() {
            if campo.pagina != pagina {
                continue;
            }
            let selecionado = a.selecao == Selecao::Campo(i);
            let desloc = desloc_em(campo.area.y);
            let campo_area = campo.area.deslocado(0.0, desloc);
            // Empurrado pra além da margem de baixo, o campo foi
            // pra página nova na cópia: não fica no rodapé aqui.
            if desloc > 0.5 && campo_area.baixo() > limite + 0.5 {
                continue;
            }
            if campo.texto != campo.texto_original {
                // Apagou/mudou valor que veio no documento:
                // cobre o original pra não ficar fantasma.
                contexto.set_source_rgb(fundo.0, fundo.1, fundo.2);
                contexto.rectangle(
                    campo_area.x,
                    campo_area.y,
                    campo_area.largura,
                    campo_area.altura,
                );
                let _ = contexto.fill();
            }
            if selecionado || a.hover == Some((0, i)) {
                contexto.set_source_rgba(0.35, 0.55, 1.0, if selecionado { 0.22 } else { 0.14 });
                contexto.rectangle(
                    campo_area.x,
                    campo_area.y,
                    campo_area.largura,
                    campo_area.altura,
                );
                let _ = contexto.fill();
                contexto.set_source_rgba(0.25, 0.45, 0.9, 0.45);
                contexto.set_line_width(0.7);
                contexto.rectangle(
                    campo_area.x,
                    campo_area.y,
                    campo_area.largura,
                    campo_area.altura,
                );
                let _ = contexto.stroke();
            }
            if !campo.texto.is_empty() && !selecionado {
                desenhar_linha_texto(
                    contexto,
                    campo_area.x + 2.0,
                    campo_area.y,
                    campo_area.largura,
                    &campo.texto,
                    &campo.formato,
                    true,
                );
            }
        }
        for (i, caixa) in a
            .estado
            .caixinhas
            .iter()
            .enumerate()
            .filter(|(_, c)| c.pagina == pagina)
        {
            let desloc = desloc_em(caixa.area.y);
            let ar = caixa.area.deslocado(0.0, desloc);
            if desloc > 0.5 && ar.baixo() > limite + 0.5 {
                continue;
            }
            // Caixinha é preenchimento: fundo azul só no hover.
            if a.hover == Some((1, i)) {
                contexto.set_source_rgba(0.35, 0.55, 1.0, 0.18);
                contexto.rectangle(ar.x, ar.y, ar.largura, ar.altura);
                let _ = contexto.fill();
            }
            if !caixa.marcada {
                continue;
            }
            contexto.set_source_rgb(Cor::AZUL_CANETA.r, Cor::AZUL_CANETA.g, Cor::AZUL_CANETA.b);
            let folga = (ar.largura.min(ar.altura) * 0.16).max(0.6);
            contexto.set_line_width((ar.largura.min(ar.altura) * 0.14).clamp(1.0, 2.2));
            contexto.move_to(ar.x + folga, ar.y + folga);
            contexto.line_to(ar.direita() - folga, ar.baixo() - folga);
            contexto.move_to(ar.x + folga, ar.baixo() - folga);
            contexto.line_to(ar.direita() - folga, ar.y + folga);
            let _ = contexto.stroke();
        }
    }

    // Imagens colocadas/movidas.
    let imagens_pagina: Vec<(usize, Imagem)> = a
        .estado
        .imagens
        .iter()
        .enumerate()
        .filter(|(_, img)| img.pagina == pagina)
        .map(|(i, img)| (i, img.clone()))
        .collect();
    for (i, imagem) in &imagens_pagina {
        let desloc_area = desloc_em(imagem.area.y);
        let imagem = &Imagem {
            area: imagem.area.deslocado(0.0, desloc_area),
            ..imagem.clone()
        };
        if let Some(original) = imagem.cobrir_original {
            // Cobre onde a imagem original está no fundo: já
            // deslocada junto com o resto pela prévia. Se ela
            // atravessa um corte, o fundo mostra um pedaço no
            // lugar velho e outro no novo — cobre a união dos
            // dois, senão sobra fantasma da imagem movida.
            let desloc_topo = desloc_em(original.y);
            let desloc_pe = desloc_em(original.baixo());
            let cobertura = if (desloc_pe - desloc_topo).abs() > 0.5 {
                let topo = original.y + desloc_topo.min(desloc_pe);
                let pe = original.baixo() + desloc_topo.max(desloc_pe);
                Retangulo::new(original.x, topo, original.largura, pe - topo)
            } else {
                original.deslocado(0.0, desloc_topo)
            };
            let cor_cobertura = cores_imagem.get(i).copied().unwrap_or(fundo);
            contexto.set_source_rgb(cor_cobertura.0, cor_cobertura.1, cor_cobertura.2);
            // 1,5pt a mais de cada lado: sem isso sobrava a
            // linha suja da borda/antialias onde a imagem estava.
            contexto.rectangle(
                cobertura.x - 1.5,
                cobertura.y - 1.5,
                cobertura.largura + 3.0,
                cobertura.altura + 3.0,
            );
            let _ = contexto.fill();
        }
        if imagem.apagada {
            continue;
        }
        // Empurrada pra além da margem de baixo, foi pra página
        // nova na cópia (a cobertura acima já apagou o original).
        if desloc_area > 0.5 && imagem.area.baixo() > limite + 0.5 {
            continue;
        }
        if imagem.rgba.is_empty() {
            // Imagem original movida sem prévia: só a moldura.
            if a.selecao == Selecao::Imagem(*i) {
                contexto.set_source_rgba(0.25, 0.45, 0.9, 0.95);
                contexto.set_line_width(1.6);
                contexto.rectangle(
                    imagem.area.x,
                    imagem.area.y,
                    imagem.area.largura,
                    imagem.area.altura,
                );
                let _ = contexto.stroke();
                desenhar_alcas(contexto, imagem.area, a.zoom);
            }
            continue;
        }
        if imagem.sombra > 0.001 {
            let desloc = 4.0 + imagem.sombra.clamp(0.0, 1.0) * 8.0;
            let cinza = 1.0 - imagem.sombra.clamp(0.0, 1.0) * 0.45;
            contexto.set_source_rgb(cinza, cinza, cinza);
            contexto.rectangle(
                imagem.area.x + desloc,
                imagem.area.y + desloc,
                imagem.area.largura,
                imagem.area.altura,
            );
            let _ = contexto.fill();
        }
        let superficie = a
            .superficies_imagem
            .entry(*i)
            .or_insert_with(|| superficie_de_imagem(imagem));
        contexto.save().ok();
        let rotacao = ((imagem.rotacao % 360) + 360) % 360;
        if rotacao == 0 {
            contexto.translate(imagem.area.x, imagem.area.y);
            contexto.scale(
                imagem.area.largura / imagem.largura_px.max(1) as f64,
                imagem.area.altura / imagem.altura_px.max(1) as f64,
            );
        } else {
            // Gira em torno do centro da caixa envolvente; a
            // imagem sem giro tem largura/altura trocadas em 90/270.
            let (w, h) = if rotacao == 180 {
                (imagem.area.largura, imagem.area.altura)
            } else {
                (imagem.area.altura, imagem.area.largura)
            };
            contexto.translate(
                imagem.area.x + imagem.area.largura / 2.0,
                imagem.area.y + imagem.area.altura / 2.0,
            );
            contexto.rotate((rotacao as f64).to_radians());
            contexto.translate(-w / 2.0, -h / 2.0);
            contexto.scale(
                w / imagem.largura_px.max(1) as f64,
                h / imagem.altura_px.max(1) as f64,
            );
        }
        let _ = contexto.set_source_surface(superficie, 0.0, 0.0);
        let _ = contexto.paint();
        contexto.restore().ok();
        if a.selecao == Selecao::Imagem(*i) {
            contexto.set_source_rgba(0.25, 0.45, 0.9, 0.95);
            contexto.set_line_width(1.6);
            contexto.rectangle(
                imagem.area.x,
                imagem.area.y,
                imagem.area.largura,
                imagem.area.altura,
            );
            let _ = contexto.stroke();
            desenhar_alcas(contexto, imagem.area, a.zoom);
            if let Some(corte) = a.cortando {
                // Escurece o que sai, mostra o que fica.
                contexto.set_source_rgba(0.0, 0.0, 0.0, 0.45);
                contexto.rectangle(
                    imagem.area.x,
                    imagem.area.y,
                    imagem.area.largura,
                    corte.y - imagem.area.y,
                );
                let _ = contexto.fill();
                contexto.rectangle(
                    imagem.area.x,
                    corte.baixo(),
                    imagem.area.largura,
                    imagem.area.baixo() - corte.baixo(),
                );
                let _ = contexto.fill();
                contexto.rectangle(
                    imagem.area.x,
                    corte.y,
                    corte.x - imagem.area.x,
                    corte.altura,
                );
                let _ = contexto.fill();
                contexto.rectangle(
                    corte.direita(),
                    corte.y,
                    imagem.area.direita() - corte.direita(),
                    corte.altura,
                );
                let _ = contexto.fill();
                contexto.set_source_rgba(1.0, 1.0, 1.0, 0.95);
                contexto.set_line_width(1.6 / a.zoom.max(0.1));
                contexto.rectangle(corte.x, corte.y, corte.largura, corte.altura);
                let _ = contexto.stroke();
                desenhar_alcas(contexto, corte, a.zoom);
            }
        }
    }

    // Guias de encaixe do arrasto (centro/margens), discretas.
    if let Some((pagina_guia, guia_x, guia_y)) = a.guia {
        if pagina_guia == pagina {
            contexto.set_source_rgba(0.85, 0.2, 0.55, 0.75);
            contexto.set_line_width(1.0 / zoom.max(0.1));
            contexto.set_dash(&[5.0 / zoom.max(0.1), 4.0 / zoom.max(0.1)], 0.0);
            if let Some(x) = guia_x {
                contexto.move_to(x, 0.0);
                contexto.line_to(x, altura);
                let _ = contexto.stroke();
            }
            if let Some(y) = guia_y {
                contexto.move_to(0.0, y);
                contexto.line_to(largura, y);
                let _ = contexto.stroke();
            }
            contexto.set_dash(&[], 0.0);
        }
    }
    contexto.restore().ok();
}

/// Alças de redimensionar: 4 cantos + 4 laterais, brancas com
/// borda azul (visíveis em tema claro e escuro), tamanho fixo
/// na tela independente do zoom.
fn desenhar_alcas(contexto: &cairo::Context, area: Retangulo, zoom: f64) {
    let lado = 9.0 / zoom.max(0.1);
    let pontos = [
        (area.x, area.y),
        (area.x + area.largura / 2.0, area.y),
        (area.direita(), area.y),
        (area.direita(), area.y + area.altura / 2.0),
        (area.direita(), area.baixo()),
        (area.x + area.largura / 2.0, area.baixo()),
        (area.x, area.baixo()),
        (area.x, area.y + area.altura / 2.0),
    ];
    for (x, y) in pontos {
        contexto.set_source_rgb(1.0, 1.0, 1.0);
        contexto.rectangle(x - lado / 2.0, y - lado / 2.0, lado, lado);
        let _ = contexto.fill();
        contexto.set_source_rgb(0.25, 0.45, 0.9);
        contexto.set_line_width(1.2 / zoom.max(0.1));
        contexto.rectangle(x - lado / 2.0, y - lado / 2.0, lado, lado);
        let _ = contexto.stroke();
    }
}

/// Quanto um ponto da página se desloca por causa dos blocos
/// editados acima dele — o mesmo deslocamento que o salvamento
/// aplica a campos, caixinhas, imagens e conteúdo original, e
/// o mesmo que a prévia aplica ao fundo em faixas. Quem usa
/// isto pra posicionar editor/moldura/clique fica consistente
/// com o que a folha mostra.
pub(super) fn deslocamento_em(a: &App, pagina: usize, y: f64) -> f64 {
    deslocamento_deltas(&deltas_da_pagina(a, pagina), y, None)
}

/// Inverso do deslocamento: dado o y na folha deslocada (clique,
/// arrasto), o y original que, deslocado, cai ali. Iteração
/// curta porque o deslocamento é função em degraus.
pub(super) fn y_original(a: &App, pagina: usize, y_visual: f64) -> f64 {
    let mut y = y_visual - deslocamento_em(a, pagina, y_visual);
    for _ in 0..3 {
        y = y_visual - deslocamento_em(a, pagina, y);
    }
    y
}

/// Quanto cada bloco se desloca por causa dos editados acima dele.
pub(super) fn deslocamentos_blocos(a: &App) -> HashMap<usize, f64> {
    let deltas = deltas_editados(a);
    a.estado
        .blocos
        .iter()
        .enumerate()
        .map(|(i, bloco)| {
            let da_pagina: Vec<DeltaBloco> = deltas
                .iter()
                .copied()
                .filter(|d| d.pagina == bloco.pagina)
                .collect();
            (i, deslocamento_deltas(&da_pagina, bloco.area.y, Some(i)))
        })
        .collect()
}

/// O usuário já mexeu nesta imagem original (mover, apagar ou
/// substituir viram uma imagem colocada apontando pra ela)?
/// Nesse caso a moldura/restauração do original não aparece:
/// quem está na folha é a imagem colocada, uma vez só.
fn imagem_original_mexida(a: &App, original: &ImagemOriginal) -> bool {
    a.estado.imagens.iter().any(|imagem| {
        imagem.pagina == original.pagina
            && (imagem
                .original
                .as_ref()
                .map(|o| {
                    o.ocorrencia == original.ocorrencia
                        && (o.area.x - original.area.x).abs() < 1.0
                        && (o.area.y - original.area.y).abs() < 1.0
                })
                .unwrap_or(false)
                || imagem
                    .cobrir_original
                    .map(|cobrir| {
                        (cobrir.x - original.area.x).abs() < 1.0
                            && (cobrir.y - original.area.y).abs() < 1.0
                            && (cobrir.largura - original.area.largura).abs() < 1.0
                            && (cobrir.altura - original.area.altura).abs() < 1.0
                    })
                    .unwrap_or(false))
    })
}

fn desenhar_texto_bloco(
    contexto: &cairo::Context,
    bloco: &Bloco,
    desloc: f64,
    limite: f64,
    fonte_tela: Option<&str>,
) {
    let linhas = reflow::quebrar_paragrafo(&bloco.texto, bloco.area.largura, &bloco.formato);
    let total = linhas.len();
    for (i, linha) in linhas.iter().enumerate() {
        let y =
            bloco.area.y + bloco.deslocamento.1 + desloc + i as f64 * bloco.formato.altura_linha();
        // Linha que cruza a margem de baixo continua na página
        // nova da cópia; na folha ela some em vez de invadir o
        // rodapé.
        if y + bloco.formato.altura_linha() > limite + 0.5 {
            continue;
        }
        let recuo = if linha.primeira {
            bloco
                .formato
                .recuo_primeira_linha
                .clamp(0.0, (bloco.area.largura * 0.8).max(0.0))
        } else {
            0.0
        };
        // Segmentos de estilo na prévia, igual à cópia.
        let segmentos = segmentos_linha(&linha.texto, linha.inicio, &bloco.trechos, &bloco.formato);
        let largura_total: f64 = segmentos
            .iter()
            .map(|(texto, formato, _)| reflow::largura_texto(texto, formato))
            .sum();
        let dx = match bloco.formato.alinhamento {
            Alinhamento::Centro => ((bloco.area.largura - recuo - largura_total) / 2.0).max(0.0),
            Alinhamento::Direita => (bloco.area.largura - recuo - largura_total).max(0.0),
            _ => 0.0,
        };
        let mut desloc_x = 0.0;
        for (texto, formato, _) in &segmentos {
            let mut formato_desenho = *formato;
            formato_desenho.alinhamento = Alinhamento::Esquerda;
            desenhar_linha_texto_fonte(
                contexto,
                bloco.area.x + bloco.deslocamento.0 + recuo + dx + desloc_x,
                y,
                bloco.area.largura - recuo - dx - desloc_x,
                texto,
                &formato_desenho,
                i + 1 == total,
                fonte_tela,
            );
            desloc_x += reflow::largura_texto(texto, formato);
        }
    }
}

fn desenhar_linha_texto(
    contexto: &cairo::Context,
    x: f64,
    y_topo: f64,
    largura: f64,
    linha: &str,
    formato: &Formatacao,
    ultima: bool,
) {
    desenhar_linha_texto_fonte(contexto, x, y_topo, largura, linha, formato, ultima, None)
}

#[allow(clippy::too_many_arguments)]
fn desenhar_linha_texto_fonte(
    contexto: &cairo::Context,
    x: f64,
    y_topo: f64,
    largura: f64,
    linha: &str,
    formato: &Formatacao,
    ultima: bool,
    fonte_tela: Option<&str>,
) {
    if linha.is_empty() {
        return;
    }
    contexto.select_font_face(
        fonte_tela.unwrap_or_else(|| formato.familia.nome_tela()),
        if formato.italico {
            cairo::FontSlant::Italic
        } else {
            cairo::FontSlant::Normal
        },
        if formato.negrito {
            cairo::FontWeight::Bold
        } else {
            cairo::FontWeight::Normal
        },
    );
    contexto.set_font_size(formato.tamanho);
    contexto.set_source_rgb(formato.cor.r, formato.cor.g, formato.cor.b);
    let largura_texto = contexto
        .text_extents(linha)
        .map(|e| e.width())
        .unwrap_or_else(|_| reflow::largura_texto(linha, formato));
    let dx = match formato.alinhamento {
        Alinhamento::Esquerda | Alinhamento::Justificado => 0.0,
        Alinhamento::Centro => ((largura - largura_texto) / 2.0).max(0.0),
        Alinhamento::Direita => (largura - largura_texto).max(0.0),
    };
    let base = y_topo + formato.tamanho * 0.9;
    if formato.alinhamento == Alinhamento::Justificado && !ultima {
        // Justifica palavra por palavra.
        let palavras: Vec<&str> = linha.split(' ').collect();
        if palavras.len() > 1 {
            let soma: f64 = palavras
                .iter()
                .map(|p| contexto.text_extents(p).map(|e| e.width()).unwrap_or(0.0))
                .sum();
            let espaco = ((largura - soma) / (palavras.len() - 1) as f64).max(2.0);
            let mut cx = x;
            for palavra in palavras {
                contexto.move_to(cx, base);
                let _ = contexto.show_text(palavra);
                cx += contexto
                    .text_extents(palavra)
                    .map(|e| e.width())
                    .unwrap_or(0.0)
                    + espaco;
            }
        } else {
            contexto.move_to(x, base);
            let _ = contexto.show_text(linha);
        }
    } else {
        contexto.move_to(x + dx, base);
        let _ = contexto.show_text(linha);
    }
    if formato.sublinhado {
        contexto.set_line_width(0.7);
        contexto.move_to(x + dx, y_topo + formato.tamanho * 1.05);
        contexto.line_to(x + dx + largura_texto, y_topo + formato.tamanho * 1.05);
        let _ = contexto.stroke();
    }
}

fn superficie_de_imagem(imagem: &Imagem) -> cairo::ImageSurface {
    let (largura_px, altura_px, rgba) = imagem.pixels_ajustados();
    let imagem = &Imagem {
        largura_px,
        altura_px,
        rgba: rgba.into(),
        ..imagem.clone()
    };
    let largura = imagem.largura_px.max(1) as i32;
    let altura = imagem.altura_px.max(1) as i32;
    let passo = cairo::Format::ARgb32
        .stride_for_width(largura as u32)
        .unwrap_or(largura * 4);
    let mut dados = vec![0u8; (passo * altura) as usize];
    for y in 0..altura as usize {
        for x in 0..largura as usize {
            let origem = (y * largura as usize + x) * 4;
            let destino = y * passo as usize + x * 4;
            if origem + 3 < imagem.rgba.len() && destino + 3 < dados.len() {
                let (r, g, b, alfa) = (
                    imagem.rgba[origem] as u32,
                    imagem.rgba[origem + 1] as u32,
                    imagem.rgba[origem + 2] as u32,
                    imagem.rgba[origem + 3] as u32,
                );
                // Cairo ARgb32 é pré-multiplicado, ordem BGRA em little-endian.
                dados[destino] = (b * alfa / 255) as u8;
                dados[destino + 1] = (g * alfa / 255) as u8;
                dados[destino + 2] = (r * alfa / 255) as u8;
                dados[destino + 3] = alfa as u8;
            }
        }
    }
    cairo::ImageSurface::create_for_data(dados, cairo::Format::ARgb32, largura, altura, passo)
        .unwrap_or_else(|_| {
            cairo::ImageSurface::create(cairo::Format::ARgb32, 1, 1).expect("superfície mínima")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bloco(texto: &str, texto_original: &str) -> Bloco {
        let formato = Formatacao {
            tamanho: 12.0,
            cor: Cor::PRETO,
            ..Formatacao::default()
        };
        Bloco {
            pagina: 0,
            // Pé em 144; altura 36 = 2 linhas de 15 na conta da cópia.
            area: Retangulo::new(56.0, 108.0, 483.0, 36.0),
            texto_original: texto_original.to_string(),
            texto: texto.to_string(),
            formato,
            formato_original: formato,
            fonte_original: None,
            fonte_recurso: None,
            trechos: Vec::new(),
            trechos_originais: Vec::new(),
            deslocamento: (0.0, 0.0),
        }
    }

    #[test]
    fn delta_igual_conta_da_copia() {
        // Corrigir sem mudar o nº de linhas não empurra nada.
        assert_eq!(delta_bloco(&bloco("um\ndois!", "um\ndois")), 0.0);
        // Crescer 2 -> 5 linhas empurra 3 alturas de linha.
        assert_eq!(delta_bloco(&bloco("a\nb\nc\nd\ne", "a\nb")), 45.0);
        // Encolher 2 -> 1 puxa uma altura de linha.
        assert_eq!(delta_bloco(&bloco("só uma", "a\nb")), -15.0);
        // Apagar tudo puxa a altura original inteira.
        assert_eq!(delta_bloco(&bloco("", "a\nb")), -36.0);
        assert_eq!(delta_bloco(&bloco("   ", "a\nb")), -36.0);
        // Sem edição, sem delta.
        assert_eq!(delta_bloco(&bloco("a\nb", "a\nb")), 0.0);
    }

    #[test]
    fn deslocamento_usa_pe_do_bloco_como_copia() {
        let deltas = vec![DeltaBloco {
            indice: 0,
            pagina: 0,
            baixo: 144.0,
            delta: 45.0,
        }];
        assert_eq!(deslocamento_deltas(&deltas, 170.0, None), 45.0);
        assert_eq!(deslocamento_deltas(&deltas, 130.0, None), 0.0);
        // Folga de 2 pt igual à cópia: conteúdo logo abaixo desce.
        assert_eq!(deslocamento_deltas(&deltas, 142.0, None), 45.0);
        // O próprio bloco não se empurra.
        assert_eq!(deslocamento_deltas(&deltas, 170.0, Some(0)), 0.0);
    }

    #[test]
    fn segmentos_acumulam_cortes() {
        let cortes = vec![
            Corte {
                y: 146.0,
                delta: 45.0,
            },
            Corte {
                y: 300.0,
                delta: -15.0,
            },
        ];
        assert_eq!(
            segmentos_de(&cortes, 842.0),
            vec![
                Segmento {
                    y0: 0.0,
                    y1: 146.0,
                    desloc: 0.0
                },
                Segmento {
                    y0: 146.0,
                    y1: 300.0,
                    desloc: 45.0
                },
                Segmento {
                    y0: 300.0,
                    y1: 842.0,
                    desloc: 30.0
                },
            ]
        );
        // Dois cortes no mesmo lugar somam.
        let cortes = vec![
            Corte {
                y: 146.0,
                delta: 45.0,
            },
            Corte {
                y: 146.0,
                delta: 15.0,
            },
        ];
        assert_eq!(segmentos_de(&cortes, 842.0)[1].desloc, 60.0);
        // Corte além da folha é preso na folha.
        let deltas = vec![DeltaBloco {
            indice: 0,
            pagina: 0,
            baixo: 900.0,
            delta: 45.0,
        }];
        assert_eq!(cortes_de(&deltas, 842.0)[0].y, 842.0);
        // Corte no pé do bloco: linha colada abaixo desce junto.
        let deltas = vec![DeltaBloco {
            indice: 0,
            pagina: 0,
            baixo: 144.0,
            delta: 45.0,
        }];
        assert_eq!(cortes_de(&deltas, 842.0)[0].y, 144.0);
    }

    /// Página sintética 200x400: fundo, linhas horizontais e
    /// retângulos dados, pra conferir pixel a pixel onde cada
    /// coisa foi parar na prévia.
    fn pagina_sintetica(
        fundo: (f64, f64, f64),
        desenhos: &[((f64, f64, f64), Retangulo)],
    ) -> cairo::ImageSurface {
        let superficie = cairo::ImageSurface::create(cairo::Format::ARgb32, 200, 400).unwrap();
        let contexto = cairo::Context::new(&superficie).unwrap();
        contexto.set_source_rgb(fundo.0, fundo.1, fundo.2);
        let _ = contexto.paint();
        for (cor, area) in desenhos {
            contexto.set_source_rgb(cor.0, cor.1, cor.2);
            contexto.rectangle(area.x, area.y, area.largura, area.altura);
            let _ = contexto.fill();
        }
        superficie.flush();
        superficie
    }

    fn pintar_previa(
        original: &mut cairo::ImageSurface,
        cortes: &[Corte],
        restauracoes: &[Restauracao],
    ) -> cairo::ImageSurface {
        let previa = preparar_previa(original, cortes, 400.0, 1.0);
        let destino = cairo::ImageSurface::create(cairo::Format::ARgb32, 248, 448).unwrap();
        let contexto = cairo::Context::new(&destino).unwrap();
        contexto.set_source_rgb(0.55, 0.56, 0.58);
        let _ = contexto.paint();
        pintar_fundo(
            &contexto,
            original,
            Some(&previa),
            restauracoes,
            &[],
            200.0,
            400.0,
            1.0,
        );
        destino.flush();
        destino
    }

    /// Pixel em coordenadas da página (sem a margem da folha).
    fn pixel(superficie: &mut cairo::ImageSurface, x: i32, y: i32) -> (u8, u8, u8) {
        let passo = superficie.stride();
        let dados = superficie.data().unwrap();
        let i = ((y + MARGEM_FOLHA as i32) * passo + (x + MARGEM_FOLHA as i32) * 4) as usize;
        (dados[i + 2], dados[i + 1], dados[i])
    }

    fn perto(cor: (u8, u8, u8), esperado: (u8, u8, u8)) -> bool {
        (cor.0 as i32 - esperado.0 as i32).abs() <= 8
            && (cor.1 as i32 - esperado.1 as i32).abs() <= 8
            && (cor.2 as i32 - esperado.2 as i32).abs() <= 8
    }

    const PRETO: (f64, f64, f64) = (0.0, 0.0, 0.0);
    const BRANCO: (f64, f64, f64) = (1.0, 1.0, 1.0);

    #[test]
    fn linha_e_tabela_descem_junto_ao_crescer() {
        // Linha acima do corte (y=100), linha da "tabela" abaixo
        // (y=170) e borda vertical atravessando o corte.
        let mut original = pagina_sintetica(
            BRANCO,
            &[
                (PRETO, Retangulo::new(20.0, 99.0, 160.0, 2.0)),
                (PRETO, Retangulo::new(20.0, 169.0, 160.0, 2.0)),
                (PRETO, Retangulo::new(49.0, 100.0, 2.0, 200.0)),
            ],
        );
        let cortes = vec![Corte {
            y: 146.0,
            delta: 45.0,
        }];
        let mut tela = pintar_previa(&mut original, &cortes, &[]);
        // Acima do corte, nada se mexe.
        assert!(perto(pixel(&mut tela, 100, 100), (0, 0, 0)));
        // A linha de baixo desceu exatamente o delta.
        assert!(perto(pixel(&mut tela, 100, 215), (0, 0, 0)));
        assert!(perto(pixel(&mut tela, 100, 170), (255, 255, 255)));
        // O vão é fundo, e a borda vertical atravessa o vão.
        assert!(perto(pixel(&mut tela, 100, 180), (255, 255, 255)));
        assert!(perto(pixel(&mut tela, 50, 180), (0, 0, 0)));
    }

    #[test]
    fn encolher_puxa_pra_cima_e_limpa_o_pe() {
        let mut original = pagina_sintetica(
            BRANCO,
            &[
                (PRETO, Retangulo::new(20.0, 99.0, 160.0, 2.0)),
                (PRETO, Retangulo::new(20.0, 169.0, 160.0, 2.0)),
                (PRETO, Retangulo::new(20.0, 379.0, 160.0, 2.0)),
            ],
        );
        let cortes = vec![Corte {
            y: 146.0,
            delta: -30.0,
        }];
        let mut tela = pintar_previa(&mut original, &cortes, &[]);
        assert!(perto(pixel(&mut tela, 100, 100), (0, 0, 0)));
        assert!(perto(pixel(&mut tela, 100, 140), (0, 0, 0)));
        assert!(perto(pixel(&mut tela, 100, 170), (255, 255, 255)));
        // Rodapé subiu junto; o pé da folha é fundo, não a
        // página velha repetida.
        assert!(perto(pixel(&mut tela, 100, 350), (0, 0, 0)));
        assert!(perto(pixel(&mut tela, 100, 390), (255, 255, 255)));
    }

    #[test]
    fn estouro_some_na_margem_de_baixo() {
        // Altura 400, margem de baixo 36: limite em 364.
        let mut original = pagina_sintetica(
            BRANCO,
            &[
                (PRETO, Retangulo::new(20.0, 169.0, 160.0, 2.0)),
                (PRETO, Retangulo::new(20.0, 299.0, 160.0, 2.0)),
            ],
        );
        let cortes = vec![Corte {
            y: 146.0,
            delta: 150.0,
        }];
        let mut tela = pintar_previa(&mut original, &cortes, &[]);
        // Linha que ainda cabe desceu.
        assert!(perto(pixel(&mut tela, 100, 320), (0, 0, 0)));
        // Linha que estourou foi pra página nova: não aparece
        // espremida no rodapé nem atravessa a margem.
        assert!(perto(pixel(&mut tela, 100, 380), (255, 255, 255)));
        assert!(perto(pixel(&mut tela, 100, 395), (255, 255, 255)));
    }

    #[test]
    fn fundo_colorido_preenche_o_vao() {
        let fundo = (0.9, 0.85, 0.7);
        let mut original =
            pagina_sintetica(fundo, &[(PRETO, Retangulo::new(20.0, 169.0, 160.0, 2.0))]);
        let cortes = vec![Corte {
            y: 146.0,
            delta: 45.0,
        }];
        let mut tela = pintar_previa(&mut original, &cortes, &[]);
        let esperado = (230, 217, 179);
        assert!(perto(pixel(&mut tela, 100, 180), esperado));
        assert!(perto(pixel(&mut tela, 100, 215), (0, 0, 0)));
    }

    #[test]
    fn imagem_atravessando_corte_fica_inteira_no_lugar() {
        // Imagem vermelha com topo acima do pé do parágrafo:
        // na cópia ela não desce; na tela não pode partir.
        let area_imagem = Retangulo::new(140.0, 120.0, 40.0, 80.0);
        let mut original = pagina_sintetica(
            BRANCO,
            &[
                ((1.0, 0.0, 0.0), area_imagem),
                (PRETO, Retangulo::new(20.0, 169.0, 100.0, 2.0)),
            ],
        );
        let cortes = vec![Corte {
            y: 146.0,
            delta: 45.0,
        }];
        let restauracoes = vec![Restauracao {
            faixas: vec![area_imagem],
            desloc_topo: 0.0,
            desloc_pe: 45.0,
            cobrir_inteiro: false,
        }];
        let mut tela = pintar_previa(&mut original, &cortes, &restauracoes);
        // Inteira no lugar original, sem rabo deslocado embaixo.
        assert!(perto(pixel(&mut tela, 160, 130), (255, 0, 0)));
        assert!(perto(pixel(&mut tela, 160, 190), (255, 0, 0)));
        assert!(perto(pixel(&mut tela, 160, 220), (255, 255, 255)));
        // E o resto abaixo do parágrafo desceu normalmente.
        assert!(perto(pixel(&mut tela, 60, 215), (0, 0, 0)));
    }

    #[test]
    fn cor_de_cobertura_e_a_da_celula() {
        // Célula azul no meio da página branca: a cobertura do
        // parágrafo dentro dela tem que ser azul, não branca.
        let mut original = pagina_sintetica(
            BRANCO,
            &[((0.2, 0.4, 0.9), Retangulo::new(40.0, 100.0, 120.0, 80.0))],
        );
        // Linha amostrada atravessa a célula (120 de 200 px):
        // dominante é o azul da célula.
        let cor = cor_fundo_perto(&mut original, 120.0, 150.0, 1.0).unwrap();
        assert!(perto(
            (
                (cor.0 * 255.0) as u8,
                (cor.1 * 255.0) as u8,
                (cor.2 * 255.0) as u8
            ),
            (51, 102, 230)
        ));
        // Longe da célula, fundo branco.
        let cor = cor_fundo_perto(&mut original, 250.0, 280.0, 1.0).unwrap();
        assert!(perto(
            (
                (cor.0 * 255.0) as u8,
                (cor.1 * 255.0) as u8,
                (cor.2 * 255.0) as u8
            ),
            (255, 255, 255)
        ));
    }

    /// Medição manual: `cargo test --release --bin bigpdfeditor
    /// medir_previa -- --ignored --nocapture`. Compara pintar a
    /// página original com pintar a prévia em faixas (preparar +
    /// pintar), em A4 nos zooms usuais.
    #[test]
    #[ignore]
    fn medir_previa() {
        for zoom in [1.0f64, 1.5, 2.0, 4.0] {
            let (largura, altura) = (595.0, 842.0);
            let w = (largura * zoom) as i32;
            let h = (altura * zoom) as i32;
            let mut original = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).unwrap();
            {
                let contexto = cairo::Context::new(&original).unwrap();
                contexto.set_source_rgb(1.0, 1.0, 1.0);
                let _ = contexto.paint();
                contexto.scale(zoom, zoom);
                contexto.set_source_rgb(0.0, 0.0, 0.0);
                for i in 0..40 {
                    contexto.rectangle(56.0, 80.0 + i as f64 * 18.0, 483.0, 2.0);
                    let _ = contexto.fill();
                }
            }
            original.flush();
            let destino =
                cairo::ImageSurface::create(cairo::Format::ARgb32, w + 48, h + 48).unwrap();
            let cortes = vec![Corte {
                y: 146.0,
                delta: 45.0,
            }];
            let repeticoes = 200;
            let inicio = std::time::Instant::now();
            for _ in 0..repeticoes {
                let contexto = cairo::Context::new(&destino).unwrap();
                pintar_fundo(&contexto, &original, None, &[], &[], largura, altura, zoom);
                destino.flush();
            }
            let sem_previa = inicio.elapsed().as_secs_f64() * 1000.0 / repeticoes as f64;
            let inicio = std::time::Instant::now();
            for _ in 0..repeticoes {
                let previa = preparar_previa(&mut original, &cortes, altura, zoom);
                let contexto = cairo::Context::new(&destino).unwrap();
                pintar_fundo(
                    &contexto,
                    &original,
                    Some(&previa),
                    &[],
                    &[],
                    largura,
                    altura,
                    zoom,
                );
                destino.flush();
            }
            let com_previa = inicio.elapsed().as_secs_f64() * 1000.0 / repeticoes as f64;
            println!(
                "zoom {zoom}: fundo original {sem_previa:.3} ms, com previa {com_previa:.3} ms"
            );
        }
    }
}
