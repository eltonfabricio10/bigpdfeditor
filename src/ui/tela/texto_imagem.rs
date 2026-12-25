//! Parte de `tela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::janela::{App, Compartilhado, LIMITE_CACHE_BYTES, MARGEM_FOLHA, Selecao};
use super::super::motor;
use super::*;
use bigpdfeditor::modelo::*;
use bigpdfeditor::reflow;
use gtk4::cairo;
use std::collections::HashMap;

pub(in super::super) fn desenhar_alcas(contexto: &cairo::Context, area: Retangulo, zoom: f64) {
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
pub(in super::super) fn deslocamento_em(a: &App, pagina: usize, y: f64) -> f64 {
    deslocamento_deltas(&deltas_da_pagina(a, pagina), y, None, None)
}

/// Quanto cada bloco se desloca por causa dos editados acima dele.
pub(in super::super) fn deslocamentos_blocos(a: &App) -> HashMap<usize, f64> {
    let deltas = deltas_editados(a);
    a.estado
        .blocos
        .iter()
        .enumerate()
        .map(|(i, bloco)| {
            if bloco.pagina != bloco.pagina_original {
                return (i, 0.0);
            }
            (
                i,
                deslocamento_deltas(&deltas, bloco.area.y, Some(i), Some(bloco.pagina_original)),
            )
        })
        .collect()
}

/// O usuário já mexeu nesta imagem original (mover, apagar ou
/// substituir viram uma imagem colocada apontando pra ela)?
/// Nesse caso a moldura/restauração do original não aparece:
/// quem está na folha é a imagem colocada, uma vez só.
pub(in super::super) fn imagem_original_mexida(a: &App, original: &ImagemOriginal) -> bool {
    // Identidade pela página de origem: imagem em outra
    // página (ou apagada) continua mexida aqui — o original
    // não reaparece nem volta a ser clicável pra duplicar.
    a.estado.imagens.iter().any(|imagem| {
        imagem
            .original
            .as_ref()
            .map(|o| {
                o.pagina == original.pagina
                    && o.ocorrencia == original.ocorrencia
                    && (o.area.x - original.area.x).abs() < 1.0
                    && (o.area.y - original.area.y).abs() < 1.0
            })
            .unwrap_or(false)
            || (imagem
                .cobrir_original
                .map(|cobrir| {
                    (cobrir.x - original.area.x).abs() < 1.0
                        && (cobrir.y - original.area.y).abs() < 1.0
                        && (cobrir.largura - original.area.largura).abs() < 1.0
                        && (cobrir.altura - original.area.altura).abs() < 1.0
                })
                .unwrap_or(false)
                && imagem
                    .cobrir_pagina
                    .map(|p| p == original.pagina)
                    .unwrap_or(imagem.pagina == original.pagina))
    })
}

pub(in super::super) fn desenhar_texto_bloco(
    contexto: &cairo::Context,
    bloco: &Bloco,
    desloc: f64,
    limite: f64,
    fonte_tela: Option<&str>,
    estilo_face: (bool, bool),
) {
    // Medir/quebrar com a fonte do documento quando ela é a
    // de tela: medir na genérica quebrava a prévia diferente
    // do original (condensada medida como largura normal).
    let mut formato_medida = bloco.formato.clone();
    if formato_medida.nome_fonte.is_none()
        && let Some(nome) = fonte_tela
    {
        formato_medida.nome_fonte = Some(nome.to_string());
    }
    let escala = reflow::escala_trechos(bloco, &formato_medida);
    // Medir largura/geometria na mesma fonte da quebra,
    // respeitando tamanho/estilo de cada trecho.
    let medir_tela = |t: &str, f: &Formatacao| {
        let mut f = f.clone();
        f.nome_fonte = formato_medida.nome_fonte.clone();
        reflow::largura_texto(t, &f)
    };
    let linhas = reflow::quebrar_paragrafo_medido(
        &bloco.texto,
        reflow::largura_bloco_com(bloco, &medir_tela),
        &formato_medida,
        &|t| reflow::largura_texto(t, &formato_medida) * escala,
    );
    let total = linhas.len();
    for (i, linha) in linhas.iter().enumerate() {
        let y =
            bloco.area.y + bloco.deslocamento.1 + desloc + i as f64 * bloco.formato.altura_linha();
        // Linha que cruza a margem de baixo continua na página
        // nova da cópia; na folha ela some em vez de invadir o
        // rodapé.
        // Linha de estouro aparece na margem de baixo em
        // vez de sumir cortada no pé da página (vídeo do
        // Elton): na cópia ela continua na página nova,
        // aqui o usuário vê que o texto existe. Só some
        // o que passaria da folha inteira.
        if y > limite + 36.0 {
            continue;
        }
        let recuo = if linha.primeira {
            bloco
                .formato
                .recuo_primeira_linha
                .clamp(0.0, (bloco.largura_atual() * 0.8).max(0.0))
        } else {
            0.0
        };
        // Segmentos de estilo na prévia, igual à cópia.
        let segmentos =
            segmentos_linha(&linha.texto, linha.inicio, &bloco.trechos, &formato_medida);
        let largura_total: f64 = segmentos
            .iter()
            .map(|(texto, formato, _, _)| reflow::largura_texto(texto, formato))
            .sum();
        // Mesma conta da cópia: centro/direita deslocam,
        // justificado distribui nos espaços (forçar
        // esquerda por segmento perdia a justificação).
        let (geo_x, geo_largura) = reflow::geometria_bloco_com(bloco, &medir_tela);
        let (dx, extra_espaco) = reflow::posicao_linha(
            bloco.formato.alinhamento,
            geo_largura - recuo,
            largura_total,
            linha.texto.matches(' ').count(),
            i + 1 == total,
        );
        let mut desloc_x = 0.0;
        for (texto, formato, _, elevacao) in &segmentos {
            let mut formato_desenho = formato.clone();
            formato_desenho.alinhamento = Alinhamento::Esquerda;
            formato_desenho.espacamento_palavras += extra_espaco;
            desloc_x += desenhar_linha_texto_fonte_base(
                contexto,
                geo_x + recuo + dx + desloc_x,
                y - elevacao,
                geo_largura - recuo - dx - desloc_x,
                texto,
                &formato_desenho,
                i + 1 == total,
                fonte_tela,
                estilo_face,
                bloco.formato.tamanho,
            );
        }
    }
}

/// Mostra a linha com Tc/Tw herdados: caractere a caractere
/// quando há espaçamento; caminho direto sem ele.
/// Caractere fora do subset embutido (! digitado no título)
/// desenhava □ na prévia: cai pra fonte reserva naquele
/// caractere, igual ao Pango no editor.
fn mostrar_espacado_fonte(
    contexto: &cairo::Context,
    x: f64,
    base: f64,
    linha: &str,
    formato: &Formatacao,
    fonte_tela: Option<&str>,
) -> f64 {
    let sem_glifo = |c: char| {
        fonte_tela.is_some_and(|nome| {
            reflow::fonte_registrada_publica(nome).is_some_and(|fonte| fonte.glifo(c).is_none())
        })
    };
    if formato.espacamento_letras.abs() < 0.01
        && formato.espacamento_palavras.abs() < 0.01
        && !linha.chars().any(sem_glifo)
    {
        contexto.move_to(x, base);
        let _ = contexto.show_text(linha);
        return contexto
            .text_extents(linha)
            .map(|e| e.x_advance())
            .unwrap_or(0.0);
    }
    let mut cx = x;
    for c in linha.chars() {
        let texto = c.to_string();
        if sem_glifo(c) {
            // Reserva é a família genérica: nome_tela_fonte
            // pode ser a própria embutida sem o glifo.
            contexto.select_font_face(
                formato.familia.nome_tela(),
                cairo::FontSlant::Normal,
                if formato.negrito {
                    cairo::FontWeight::Bold
                } else {
                    cairo::FontWeight::Normal
                },
            );
            // Trocar a face zera a matriz da fonte no Cairo:
            // sem reaplicar, o caractere reserva saía □.
            contexto.set_font_matrix(cairo::Matrix::new(
                formato.tamanho * formato.escala_horizontal.clamp(0.1, 4.0),
                0.0,
                0.0,
                formato.tamanho,
                0.0,
                0.0,
            ));
        }
        contexto.move_to(cx, base);
        let _ = contexto.show_text(&texto);
        // Avanço medido na face que desenhou: medir depois
        // de restaurar a embutida dava o avanço do .notdef
        // do subset e a letra nova saía espaçada na prévia
        // ("t est e de edi t ar", vídeo do Elton).
        let avanco = contexto
            .text_extents(&texto)
            .map(|e| e.x_advance())
            .unwrap_or(formato.tamanho * 0.5);
        if sem_glifo(c)
            && let Some(nome) = fonte_tela
        {
            contexto.select_font_face(nome, cairo::FontSlant::Normal, cairo::FontWeight::Normal);
            contexto.set_font_matrix(cairo::Matrix::new(
                formato.tamanho * formato.escala_horizontal.clamp(0.1, 4.0),
                0.0,
                0.0,
                formato.tamanho,
                0.0,
                0.0,
            ));
        }
        cx += avanco
            + formato.espacamento_letras
            + if c == ' ' {
                formato.espacamento_palavras
            } else {
                0.0
            };
    }
    cx - x
}

pub(in super::super) fn desenhar_linha_texto(
    contexto: &cairo::Context,
    x: f64,
    y_topo: f64,
    largura: f64,
    linha: &str,
    formato: &Formatacao,
    ultima: bool,
) -> f64 {
    desenhar_linha_texto_fonte(
        contexto,
        x,
        y_topo,
        largura,
        linha,
        formato,
        ultima,
        None,
        (false, false),
    )
}

#[allow(clippy::too_many_arguments)]
pub(in super::super) fn desenhar_linha_texto_fonte(
    contexto: &cairo::Context,
    x: f64,
    y_topo: f64,
    largura: f64,
    linha: &str,
    formato: &Formatacao,
    ultima: bool,
    fonte_tela: Option<&str>,
    estilo_face: (bool, bool),
) -> f64 {
    desenhar_linha_texto_fonte_base(
        contexto,
        x,
        y_topo,
        largura,
        linha,
        formato,
        ultima,
        fonte_tela,
        estilo_face,
        formato.tamanho,
    )
}

/// Igual, com a base assentada no tamanho do bloco: trecho
/// menor (small caps) compartilha a base da linha — base
/// por tamanho do trecho inclinava/escalonava as letras na
/// prévia (Aula 29).
#[allow(clippy::too_many_arguments)]
pub(in super::super) fn desenhar_linha_texto_fonte_base(
    contexto: &cairo::Context,
    x: f64,
    y_topo: f64,
    largura: f64,
    linha: &str,
    formato: &Formatacao,
    ultima: bool,
    fonte_tela: Option<&str>,
    estilo_face: (bool, bool),
    tamanho_base: f64,
) -> f64 {
    if linha.is_empty() {
        return 0.0;
    }
    contexto.select_font_face(
        fonte_tela.unwrap_or_else(|| formato.nome_tela_fonte()),
        // Face embutida já com o estilo: pedir de novo é
        // sintético por cima (letra estreita sobreposta).
        if formato.italico && !estilo_face.1 {
            cairo::FontSlant::Italic
        } else {
            cairo::FontSlant::Normal
        },
        if formato.negrito && !estilo_face.0 {
            cairo::FontWeight::Bold
        } else {
            cairo::FontWeight::Normal
        },
    );
    // Escala horizontal herdada (condensado/esticado) na
    // matriz da fonte: prévia com a largura da folha.
    let escala_h = formato.escala_horizontal.clamp(0.1, 4.0);
    contexto.set_font_matrix(cairo::Matrix::new(
        formato.tamanho * escala_h,
        0.0,
        0.0,
        formato.tamanho,
        0.0,
        0.0,
    ));
    contexto.set_source_rgb(formato.cor.r, formato.cor.g, formato.cor.b);
    let largura_texto = reflow::largura_texto(linha, formato);
    let dx = match formato.alinhamento {
        Alinhamento::Esquerda | Alinhamento::Justificado => 0.0,
        Alinhamento::Centro => ((largura - largura_texto) / 2.0).max(0.0),
        Alinhamento::Direita => (largura - largura_texto).max(0.0),
    };
    let base = reflow::base_linha(y_topo, tamanho_base);
    let avanco = if formato.alinhamento == Alinhamento::Justificado && !ultima {
        // Justifica palavra por palavra.
        let palavras: Vec<&str> = linha.split(' ').collect();
        if palavras.len() > 1 {
            let soma: f64 = palavras
                .iter()
                .map(|p| reflow::largura_texto(p, formato))
                .sum();
            let espaco = ((largura - soma) / (palavras.len() - 1) as f64).max(2.0);
            let mut cx = x;
            for palavra in palavras {
                let avanco_palavra =
                    mostrar_espacado_fonte(contexto, cx, base, palavra, formato, fonte_tela);
                cx += avanco_palavra + espaco;
            }
            cx - espaco - x
        } else {
            mostrar_espacado_fonte(contexto, x, base, linha, formato, fonte_tela)
        }
    } else {
        mostrar_espacado_fonte(contexto, x + dx, base, linha, formato, fonte_tela)
    };
    if formato.sublinhado {
        contexto.set_line_width(0.7);
        contexto.move_to(x + dx, y_topo + formato.tamanho * 1.05);
        contexto.line_to(x + dx + largura_texto, y_topo + formato.tamanho * 1.05);
        let _ = contexto.stroke();
    }
    // Avanço do que foi desenhado, não o medido na genérica:
    // trecho seguinte nascia deslocado e abria vão no meio
    // da palavra ('opa bl z' ao sair da edição).
    dx + avanco
}

/// Superfície da prévia em resolução de tela (alvo em pixels
/// da folha): ajuste de slider não paga a resolução cheia,
/// que só a cópia salva usa.
pub(in super::super) fn superficie_de_imagem(
    imagem: &Imagem,
    alvo_largura: u32,
    alvo_altura: u32,
) -> cairo::ImageSurface {
    let (largura_px, altura_px, rgba) = imagem.pixels_previa(alvo_largura, alvo_altura);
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

    pub(in super::super) fn bloco(texto: &str, texto_original: &str) -> Bloco {
        let formato = Formatacao {
            tamanho: 12.0,
            cor: Cor::PRETO,
            ..Formatacao::default()
        };
        Bloco {
            pagina: 0,
            pagina_original: 0,
            // Pé em 144; altura 36 = 2 linhas de 15 na conta da cópia.
            area: Retangulo::new(56.0, 108.0, 483.0, 36.0),
            texto_original: texto_original.to_string(),
            texto: texto.to_string(),
            formato: formato.clone(),
            formato_original: formato,
            fonte_original: None,
            fonte_recurso: None,
            trechos: Vec::new(),
            trechos_originais: Vec::new(),
            deslocamento: (0.0, 0.0),
            largura_extra: 0.0,
            ordem_desenho: usize::MAX,
            largura_pagina: 0.0,
        }
    }

    #[test]
    pub(in super::super) fn delta_igual_conta_da_copia() {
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
    pub(in super::super) fn deslocamento_usa_pe_do_bloco_como_copia() {
        let deltas = vec![DeltaBloco {
            indice: 0,
            pagina: 0,
            baixo: 144.0,
            delta: 45.0,
        }];
        assert_eq!(deslocamento_deltas(&deltas, 170.0, None, None), 45.0);
        assert_eq!(deslocamento_deltas(&deltas, 130.0, None, None), 0.0);
        // Folga de 2 pt igual à cópia: conteúdo logo abaixo desce.
        assert_eq!(deslocamento_deltas(&deltas, 142.0, None, None), 45.0);
        // O próprio bloco não se empurra.
        assert_eq!(deslocamento_deltas(&deltas, 170.0, Some(0), None), 0.0);
    }

    #[test]
    pub(in super::super) fn segmentos_acumulam_cortes() {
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
    pub(in super::super) fn pagina_sintetica(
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

    pub(in super::super) fn pintar_previa(
        original: &mut cairo::ImageSurface,
        cortes: &[Corte],
        restauracoes: &[Restauracao],
    ) -> cairo::ImageSurface {
        let previa = preparar_previa(original, cortes, 400.0, 1.0, Vec::new());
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
    pub(in super::super) fn pixel(
        superficie: &mut cairo::ImageSurface,
        x: i32,
        y: i32,
    ) -> (u8, u8, u8) {
        let passo = superficie.stride();
        let dados = superficie.data().unwrap();
        let i = ((y + MARGEM_FOLHA as i32) * passo + (x + MARGEM_FOLHA as i32) * 4) as usize;
        (dados[i + 2], dados[i + 1], dados[i])
    }

    pub(in super::super) fn perto(cor: (u8, u8, u8), esperado: (u8, u8, u8)) -> bool {
        (cor.0 as i32 - esperado.0 as i32).abs() <= 8
            && (cor.1 as i32 - esperado.1 as i32).abs() <= 8
            && (cor.2 as i32 - esperado.2 as i32).abs() <= 8
    }

    pub(in super::super) const PRETO: (f64, f64, f64) = (0.0, 0.0, 0.0);
    pub(in super::super) const BRANCO: (f64, f64, f64) = (1.0, 1.0, 1.0);

    #[test]
    pub(in super::super) fn linha_e_tabela_descem_junto_ao_crescer() {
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
    pub(in super::super) fn encolher_puxa_pra_cima_e_limpa_o_pe() {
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
    pub(in super::super) fn estouro_some_na_margem_de_baixo() {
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
    pub(in super::super) fn fundo_colorido_preenche_o_vao() {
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
    pub(in super::super) fn imagem_atravessando_corte_fica_inteira_no_lugar() {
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
    pub(in super::super) fn cor_de_cobertura_e_a_da_celula() {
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
    pub(in super::super) fn medir_previa() {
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
                let previa = preparar_previa(&mut original, &cortes, altura, zoom, Vec::new());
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
