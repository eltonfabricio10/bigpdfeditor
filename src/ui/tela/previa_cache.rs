//! Parte de `tela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

pub(in super::super) fn renderizar_pagina(
    documento: &motor::Documento,
    pagina: usize,
    zoom: f64,
    escala: f64,
) -> Option<cairo::ImageSurface> {
    // Bitmap BGRA do PDFium direto pra superfície Cairo, com o
    // teto de pixels dentro do motor. Renderiza na resolução
    // do dispositivo (escala Wayland) e marca a superfície:
    // tamanho lógico continua pt×zoom, sem borrão ampliado.
    let escala = escala.clamp(1.0, 3.0);
    let superficie = documento.superficie(pagina, zoom * escala)?;
    superficie.set_device_scale(escala, escala);
    Some(superficie)
}

pub(super) fn folha_em_branco(
    largura: f64,
    altura: f64,
    zoom: f64,
    escala: f64,
) -> Option<cairo::ImageSurface> {
    let escala = escala.clamp(1.0, 3.0);
    if largura * zoom * escala > 6000.0 || altura * zoom * escala > 6000.0 {
        return None;
    }
    let w = (largura * zoom * escala).ceil().max(1.0) as i32;
    let h = (altura * zoom * escala).ceil().max(1.0) as i32;
    let superficie = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
    let contexto = cairo::Context::new(&superficie).ok()?;
    contexto.set_source_rgb(1.0, 1.0, 1.0);
    contexto.paint().ok()?;
    superficie.set_device_scale(escala, escala);
    superficie.flush();
    Some(superficie)
}

/// Gira a página renderizada (giro extra da página, horário).
pub(in super::super) fn girar_superficie(
    superficie: cairo::ImageSurface,
    graus: i64,
) -> cairo::ImageSurface {
    let graus = graus.rem_euclid(360);
    if graus == 0 {
        return superficie;
    }
    let escala = superficie.device_scale();
    let (w, h) = (superficie.width(), superficie.height());
    let (nw, nh) = if graus == 180 { (w, h) } else { (h, w) };
    let Ok(nova) = cairo::ImageSurface::create(cairo::Format::ARgb32, nw, nh) else {
        return superficie;
    };
    // Cairo posiciona em unidades lógicas quando a superfície tem escala
    // de dispositivo. A origem da rotação deve usar essas mesmas unidades.
    let nova_escala = if graus == 180 {
        escala
    } else {
        (escala.1, escala.0)
    };
    nova.set_device_scale(nova_escala.0, nova_escala.1);
    let (largura_logica, altura_logica) = (nw as f64 / nova_escala.0, nh as f64 / nova_escala.1);
    if let Ok(contexto) = cairo::Context::new(&nova) {
        contexto.set_source_rgb(1.0, 1.0, 1.0);
        let _ = contexto.paint();
        match graus {
            90 => {
                contexto.translate(largura_logica, 0.0);
                contexto.rotate(std::f64::consts::FRAC_PI_2);
            }
            180 => {
                contexto.translate(largura_logica, altura_logica);
                contexto.rotate(std::f64::consts::PI);
            }
            _ => {
                contexto.translate(0.0, altura_logica);
                contexto.rotate(-std::f64::consts::FRAC_PI_2);
            }
        }
        let _ = contexto.set_source_surface(&superficie, 0.0, 0.0);
        let _ = contexto.paint();
    }
    nova.flush();
    nova
}

// O stride inclui o preenchimento de cada linha. Multiplicar em i32
// antes da conversão podia estourar em superfícies grandes.
fn bytes_superficie(superficie: &cairo::ImageSurface) -> usize {
    (superficie.stride().max(0) as usize).saturating_mul(superficie.height().max(0) as usize)
}

pub(in super::super) fn guardar_cache(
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
    // Limite de memória: descarta as mais antigas. Total
    // somado uma vez e descontado a cada despejo.
    let mut total: usize = a.cache.values().map(|s| bytes_superficie(s)).sum();
    while total > LIMITE_CACHE_BYTES && a.cache_ordem.len() > 1 {
        // Descarta a mais antiga que não é a página/zoom na tela;
        // zooms velhos da mesma página também saem.
        let atual = (a.pagina, (a.zoom * a.escala_tela * 100.0) as i32);
        let Some(posicao) = a.cache_ordem.iter().position(|&c| c != atual) else {
            break;
        };
        let Some(velha) = a.cache_ordem.remove(posicao) else {
            break;
        };
        if let Some(superficie) = a.cache.remove(&velha) {
            total -= bytes_superficie(&superficie);
        }
    }
}

/// Guarda a prévia de uma imagem colocada com teto de bytes:
/// passou do limite, despeja a prévia mais antiga (nunca a que
/// acabou de entrar — ela está sendo desenhada). Imagem
/// despejada só refaz a prévia quando voltar à tela.
pub(in super::super) fn guardar_superficie_imagem(
    a: &mut App,
    indice: usize,
    superficie: cairo::ImageSurface,
    alvo: u32,
) {
    if !a.superficies_imagem.contains_key(&indice) {
        a.superficies_imagem_ordem.push_back(indice);
    }
    a.superficies_imagem.insert(indice, (superficie, alvo));
    let mut total: usize = a
        .superficies_imagem
        .values()
        .map(|(s, _)| bytes_superficie(s))
        .sum();
    while total > LIMITE_SUPERFICIES_IMAGEM_BYTES && a.superficies_imagem_ordem.len() > 1 {
        let Some(posicao) = a.superficies_imagem_ordem.iter().position(|&i| i != indice) else {
            break;
        };
        let Some(velha) = a.superficies_imagem_ordem.remove(posicao) else {
            break;
        };
        if let Some((superficie, _)) = a.superficies_imagem.remove(&velha) {
            total -= bytes_superficie(&superficie);
        }
    }
}

/// Cor dominante de uma linha de pixels (BGRA pré-multiplicado,
/// alfa cheio porque a página é pintada sobre branco) e que
/// fração da linha foge dela — linha de texto tem muita fuga,
/// linha de fundo quase nenhuma, borda vertical pouquíssima.
pub(super) fn cor_dominante_linha(linha: &[u8], passo_x: usize) -> ((f64, f64, f64), f64) {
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
pub(super) fn cor_fundo_perto(
    superficie: &mut cairo::ImageSurface,
    topo: f64,
    pe: f64,
    zoom: f64,
) -> Option<(f64, f64, f64)> {
    superficie.flush();
    let fator = superficie.device_scale().0.max(0.1);
    let (largura_px, altura_px, passo) =
        (superficie.width(), superficie.height(), superficie.stride());
    if largura_px <= 0 || altura_px <= 0 || passo <= 0 {
        return None;
    }
    let dados = superficie.data().ok()?;
    let passo_x = ((largura_px / 256).max(1)) as usize;
    let mut melhor: Option<(f64, (f64, f64, f64))> = None;
    for y_pt in [topo - 4.0, pe + 4.0] {
        let y = (y_pt * zoom * fator).round() as i32;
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

/// Fundo em faixas horizontais dentro da área: pauta com
/// faixa cinza atrás do verso não pode virar buraco branco
/// ao editar — a cobertura pinta faixa a faixa com a cor
/// dominante de cada uma. Devolve (deslocamento do topo da
/// faixa, altura, cor), relativo ao topo da área.
/// (deslocamento, altura, cor) de cada faixa de fundo.
pub(super) type FaixasCor = Vec<(f64, f64, (f64, f64, f64))>;

pub(super) fn cores_fundo_faixas(
    superficie: &mut cairo::ImageSurface,
    esquerda: f64,
    direita: f64,
    topo: f64,
    pe: f64,
    zoom: f64,
    fundo: (f64, f64, f64),
) -> FaixasCor {
    superficie.flush();
    let fator = superficie.device_scale().0.max(0.1);
    let (largura_px, altura_px, passo) =
        (superficie.width(), superficie.height(), superficie.stride());
    if largura_px <= 0 || altura_px <= 0 || passo <= 0 || pe <= topo {
        return Vec::new();
    }
    let Ok(dados) = superficie.data() else {
        return Vec::new();
    };
    let passo_x = ((largura_px / 256).max(1)) as usize;
    let faixa: f64 = 6.0;
    let mut resultado = Vec::new();
    let mut y = topo;
    while y < pe {
        let altura_faixa = faixa.min(pe - y);
        let y_px = ((y + altura_faixa / 2.0) * zoom * fator).round() as i32;
        if y_px >= 0 && y_px < altura_px {
            // Só o trecho x do bloco: amostrar a página
            // inteira pegava a margem branca e a faixa
            // cinza da pauta virava buraco branco.
            let x0 = ((esquerda * zoom * fator).round() as i32).clamp(0, largura_px);
            let x1 = ((direita * zoom * fator).round() as i32).clamp(x0, largura_px);
            let inicio = (y_px * passo + x0 * 4) as usize;
            let fim = (y_px * passo + x1 * 4) as usize;
            if fim > inicio
                && let Some(linha) = dados.get(inicio..fim)
            {
                // Faixa densa de texto (título grosso):
                // pular a faixa deixava a faixa do meio do
                // original aparecendo por baixo do editor
                // (Aula 29 espremido). Cor dominante da
                // faixa cobre igual; pauta cinza continua
                // dominante atrás do verso.
                let (cor, fuga) = cor_dominante_linha(linha, passo_x);
                // Fuga alta = faixa é o próprio texto
                // denso; dominante seria a cor da letra e
                // pintava uma faixa azul. Fundo de perto
                // cobre; pauta cinza tem fuga baixa e
                // mantém a cor dela.
                // Faixa do topo do título grosso: dominante
                // é a cor da letra (azul) com fuga baixa —
                // pintava a barra azul sobre o 999. Cor longe
                // do fundo de perto não é fundo: é letra.
                let distancia_fundo = ((cor.0 - fundo.0).powi(2)
                    + (cor.1 - fundo.1).powi(2)
                    + (cor.2 - fundo.2).powi(2))
                .sqrt();
                let cor = if fuga > 0.3 || distancia_fundo > 0.35 {
                    fundo
                } else {
                    cor
                };
                resultado.push((y - topo, altura_faixa, cor));
            }
        }
        y += faixa;
    }
    resultado
}

/// Une retângulos que se sobrepõem num só. Furos de
/// blocos apagados vizinhos (com a folga do topo/descida
/// da letra) se sobrepunham e, no recorte EvenOdd, a
/// sobreposição contava ímpar e pintava de novo: eram os
/// pontinhos/tirinhas do texto apagado que sobravam.
pub(super) fn unir_retangulos(areas: Vec<Retangulo>) -> Vec<Retangulo> {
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
pub(super) fn preparar_previa(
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
    let fator = superficie.device_scale().0.max(0.1);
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
            let y = (y_pt * zoom * fator).round() as i32;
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
            linha.set_device_scale(fator, fator);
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
pub(super) fn pintar_fundo(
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
        let fator = faixa.linha.device_scale().0.max(0.1);
        contexto.save().ok();
        contexto.translate(MARGEM_FOLHA, topo);
        contexto.scale(1.0, (pe - topo) * fator);
        let _ = contexto.set_source_surface(&faixa.linha, 0.0, 0.0);
        contexto.source().set_filter(cairo::Filter::Nearest);
        contexto.rectangle(0.0, 0.0, largura * zoom, 1.0 / fator);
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

#[cfg(test)]
mod testes_superficies {
    use super::*;

    #[test]
    fn rotacao_preserva_pixels_em_escala_alta() {
        let superficie = cairo::ImageSurface::create(cairo::Format::ARgb32, 8, 4).unwrap();
        superficie.set_device_scale(2.0, 2.0);
        {
            let contexto = cairo::Context::new(&superficie).unwrap();
            contexto.set_source_rgb(1.0, 0.0, 0.0);
            contexto.paint().unwrap();
            contexto.set_source_rgb(0.0, 0.0, 1.0);
            contexto.rectangle(0.0, 0.0, 2.0, 2.0);
            contexto.fill().unwrap();
        }
        let mut girada = girar_superficie(superficie, 90);
        assert_eq!((girada.width(), girada.height()), (4, 8));
        assert_eq!(girada.device_scale(), (2.0, 2.0));
        girada.flush();
        let dados = girada.data().unwrap();
        let passo = 16;
        // A metade esquerda azul vira a metade superior.
        assert_eq!(
            u32::from_ne_bytes(dados[0..4].try_into().unwrap()),
            0xff0000ff
        );
        assert_eq!(
            u32::from_ne_bytes(dados[4 * passo..4 * passo + 4].try_into().unwrap()),
            0xffff0000
        );
    }
}
