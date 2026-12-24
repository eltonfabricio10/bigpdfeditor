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

use super::janela::{App, LIMITE_CACHE_BYTES, MARGEM_FOLHA};
use super::motor;
use bigpdfeditor::modelo::*;
use bigpdfeditor::reflow;
use gtk4::cairo;

mod desenho_pagina;
pub(super) use desenho_pagina::*;
mod texto_imagem;
pub(super) use texto_imagem::*;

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
    let linhas =
        reflow::quebrar_paragrafo(&bloco.texto, reflow::largura_bloco(bloco), &bloco.formato).len();
    reflow::delta_empurra(bloco, linhas)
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

pub(super) fn delta_bruto_bloco(bloco: &Bloco) -> f64 {
    delta_bloco(bloco)
}

/// Altura do editor preservando a quebra de quando abriu:
/// apagar a última letra não encolhe a caixa editando.
pub(super) fn altura_editor_bloco(a: &App, indice: usize, bloco: &Bloco) -> f64 {
    let altura = reflow::altura_editor_bloco(bloco);
    if a.editando_bloco
        && a.selecao == super::janela::Selecao::Bloco(indice)
        && let Some((i, _, congelada)) = a.edicao_congelada
        && i == indice
    {
        altura.max(congelada)
    } else {
        altura
    }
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
        .filter(|(_, bloco)| pagina.map(|p| bloco.pagina_original == p).unwrap_or(true))
        .filter_map(|(indice, bloco)| {
            let mut delta = delta_bloco(bloco);
            // Editando e encolheu (apagar a última letra
            // apaga a quebra de linha): o vizinho não sobe
            // por trás do editor. Delta congela no valor de
            // quando abriu e só vale ao fechar; crescer
            // continua empurrando ao vivo.
            if a.editando_bloco && a.selecao == super::janela::Selecao::Bloco(indice) {
                let piso = match a.edicao_congelada {
                    Some((j, congelado, _)) if j == indice => congelado,
                    _ => 0.0,
                };
                // Bloco vazio editando: quebra até as linhas
                // originais não empurra; além, só o excesso.
                delta = delta.max(piso).max(reflow::excesso_quebras_vazio(bloco));
            }
            // Abaixo de meio ponto a cópia também não desloca o
            // desenho; a tela fica consistente com o fundo.
            (delta.abs() > 0.5).then_some(DeltaBloco {
                indice,
                // Refluxo é na página de origem, mesmo se o
                // bloco foi arrastado pra outra.
                pagina: bloco.pagina_original,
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
    /// Áreas de bloco apagado na página original: a faixa não
    /// pinta essa fonte (senão dois apagados seguidos deixavam
    /// pontinhos do texto do vizinho apagado na tela).
    apagadas: Vec<Retangulo>,
    /// Cor de fundo dominante perto dos cortes (pro vão sem
    /// faixa limpa, pro pé da folha ao encolher e pras coberturas
    /// por cima do fundo deslocado).
    fundo: (f64, f64, f64),
    faixas: Vec<FaixaFundo>,
}

pub(super) fn renderizar_pagina(
    documento: &motor::Documento,
    pagina: usize,
    zoom: f64,
) -> Option<cairo::ImageSurface> {
    // Bitmap BGRA do PDFium direto pra superfície Cairo, com o
    // teto de pixels dentro do motor.
    documento.superficie(pagina, zoom)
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

/// Une retângulos que se sobrepõem num só. Furos de
/// blocos apagados vizinhos (com a folga do topo/descida
/// da letra) se sobrepunham e, no recorte EvenOdd, a
/// sobreposição contava ímpar e pintava de novo: eram os
/// pontinhos/tirinhas do texto apagado que sobravam.
fn unir_retangulos(areas: Vec<Retangulo>) -> Vec<Retangulo> {
    let mut areas = areas;
    loop {
        areas.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        let mut unidas: Vec<Retangulo> = Vec::new();
        let mut juntou = false;
        for area in areas {
            // Sobrepõe ou encosta (borda com borda também
            // conta no EvenOdd).
            let alvo = unidas.iter_mut().find(|u| {
                u.x <= area.direita()
                    && area.x <= u.direita()
                    && u.y <= area.baixo()
                    && area.y <= u.baixo()
            });
            match alvo {
                Some(ultima) => {
                    let x = ultima.x.min(area.x);
                    let y = ultima.y.min(area.y);
                    let direita = ultima.direita().max(area.direita());
                    let baixo = ultima.baixo().max(area.baixo());
                    *ultima = Retangulo::new(x, y, direita - x, baixo - y);
                    juntou = true;
                }
                None => unidas.push(area),
            }
        }
        areas = unidas;
        // União pode virar ponte entre duas que não se
        // tocavam: repete até nenhuma juntar.
        if !juntou {
            return areas;
        }
    }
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
    apagadas: Vec<Retangulo>,
) -> Previa {
    let segmentos = segmentos_de(cortes, altura_pagina);
    let mut previa = Previa {
        segmentos,
        apagadas,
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
                if corte.delta > 0.5
                    && fuga <= 0.03
                    && let Some(linha) = linha_px(corte.y + dy as f64)
                {
                    escolhidas.push((
                        corte.y + acumulado,
                        corte.y + acumulado + corte.delta,
                        linha.to_vec(),
                    ));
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
    // Fundo inteiro primeiro: recorte de bloco apagado nas
    // faixas mostra fundo da folha, não o cinza de trás.
    contexto.rectangle(MARGEM_FOLHA, MARGEM_FOLHA, largura * zoom, altura * zoom);
    let _ = contexto.fill();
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
        // Recorta a fonte de bloco apagado desta faixa, com
        // folga pro topo/descida da letra. Furos unidos
        // antes: sobrepostos, o EvenOdd pintava a
        // sobreposição de volta (pontinhos do apagado).
        // Segundo clip intersecta com o da faixa, então
        // furo que passa da faixa não pinta fora dela.
        let furos = unir_retangulos(
            previa
                .apagadas
                .iter()
                .filter(|area| area.baixo() > segmento.y0 && area.y < segmento.y1)
                .map(|area| {
                    Retangulo::new(
                        area.x - 4.0,
                        area.y - 16.0 + segmento.desloc,
                        area.largura + 8.0,
                        area.altura + 32.0,
                    )
                })
                .collect(),
        );
        if !furos.is_empty() {
            contexto.rectangle(MARGEM_FOLHA, topo, largura * zoom, pe - topo);
            for furo in &furos {
                contexto.rectangle(
                    MARGEM_FOLHA + furo.x * zoom,
                    y_tela(furo.y),
                    furo.largura * zoom,
                    furo.altura * zoom,
                );
            }
            contexto.set_fill_rule(cairo::FillRule::EvenOdd);
            contexto.clip();
            contexto.set_fill_rule(cairo::FillRule::Winding);
        }
        // Origem da superfície no pixel inteiro: origem
        // fracionária reamostra a faixa e deixa fio de cabelo
        // na costura entre segmentos.
        let _ = contexto.set_source_surface(
            superficie,
            MARGEM_FOLHA,
            topo - (segmento.y0 * zoom).round(),
        );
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
                MARGEM_FOLHA + (restauracao.desloc_topo * zoom).round(),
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
            // Bordas no pixel inteiro, sem fio de antialias.
            let (x0, y0) = (
                (MARGEM_FOLHA + area.x * zoom).floor(),
                (MARGEM_FOLHA + area.y * zoom).floor(),
            );
            let (x1, y1) = (
                (MARGEM_FOLHA + area.direita() * zoom).ceil(),
                (MARGEM_FOLHA + area.baixo() * zoom).ceil(),
            );
            contexto.rectangle(x0, y0, x1 - x0, y1 - y0);
            let _ = contexto.fill();
        }
    }
    contexto.restore().ok();
}
