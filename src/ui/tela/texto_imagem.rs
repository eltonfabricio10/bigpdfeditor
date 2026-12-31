//! Parte de `tela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::janela::{App, Compartilhado, LIMITE_CACHE_BYTES, MARGEM_FOLHA, Selecao};
use super::super::motor;
use super::*;
use bigpdfeditor::modelo::*;
use bigpdfeditor::reflow;
use gtk4::cairo;
use std::collections::HashMap;

/// Raio do canto da moldura: só um arredondado leve na
/// tela (2px em qualquer zoom), preso à caixa pra nunca
/// virar pílula nem cortar letra em bloco baixo.
pub(in super::super) fn raio_canto_moldura(largura: f64, altura: f64, zoom: f64) -> f64 {
    (2.0 / zoom.max(0.1))
        .min(largura / 2.0)
        .min(altura / 2.0)
        .max(0.0)
}

/// Retângulo de moldura/hover/seleção com cantos
/// levemente arredondados.
pub(in super::super) fn retangulo_arredondado(
    contexto: &cairo::Context,
    x: f64,
    y: f64,
    largura: f64,
    altura: f64,
    zoom: f64,
) {
    let raio = raio_canto_moldura(largura, altura, zoom);
    if raio < 0.5 {
        contexto.rectangle(x, y, largura, altura);
        return;
    }
    contexto.new_sub_path();
    contexto.arc(
        x + largura - raio,
        y + raio,
        raio,
        -std::f64::consts::FRAC_PI_2,
        0.0,
    );
    contexto.arc(
        x + largura - raio,
        y + altura - raio,
        raio,
        0.0,
        std::f64::consts::FRAC_PI_2,
    );
    contexto.arc(
        x + raio,
        y + altura - raio,
        raio,
        std::f64::consts::FRAC_PI_2,
        std::f64::consts::PI,
    );
    contexto.arc(
        x + raio,
        y + raio,
        raio,
        std::f64::consts::PI,
        1.5 * std::f64::consts::PI,
    );
    contexto.close_path();
}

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
    margens: Margens,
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
    let linhas = reflow::linhas_do_bloco(
        bloco,
        reflow::limitar_largura_margens(
            bloco,
            reflow::largura_bloco_com(bloco, &medir_tela),
            margens,
        ),
        &formato_medida,
        &|t| reflow::largura_texto(t, &formato_medida) * escala,
    );
    let total = linhas.len();
    let linhas_originais = reflow::linhas_texto_original(bloco);
    for (i, linha) in linhas.iter().enumerate() {
        let y =
            bloco.area.y + bloco.deslocamento.1 + desloc + i as f64 * bloco.formato.altura_linha();
        // Linha que cruza a margem de baixo continua na página
        // nova da cópia; na folha ela some em vez de invadir o
        // rodapé.
        // Linha de estouro aparece na margem de baixo em
        // vez de sumir cortada no pé da página (vídeo
        // registrado): na cópia ela continua na página nova,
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
            i + 1 == total && !reflow::justificado_continua(bloco),
        );
        // Mesma âncora da cópia: prévia na tinta/base
        // originais, sem pular ao clicar/mover.
        let largura_original = linhas_originais
            .get(i)
            .map(|t| reflow::largura_texto(t, &formato_medida) * escala)
            .unwrap_or(largura_total);
        // Centro/direita pela tinta, igual à cópia:
        // caractere novo fora do subset desenha na reserva,
        // cujo avanço não é a tinta ("!" deslocava o centro
        // na prévia e pulava ao salvar).
        let tinta = if matches!(
            bloco.formato.alinhamento,
            Alinhamento::Centro | Alinhamento::Direita
        ) && linhas_originais.len() == 1
            && i == 0
            && !bloco.ancoras_linhas.is_empty()
        {
            let respiro_original = bloco.area.x - bloco.ancoras_linhas[0].0;
            let direito_original =
                bloco.ancoras_linhas[0].0 + largura_original - bloco.area.direita();
            let original = &linhas_originais[0];
            let respiro = |c: char, formato: &Formatacao| {
                let sem_glifo = fonte_tela.is_some_and(|nome| {
                    reflow::fonte_registrada_publica(nome)
                        .is_some_and(|fonte| fonte.glifo(c).is_none())
                });
                let _ = contexto.save();
                contexto.select_font_face(
                    if sem_glifo {
                        formato.familia.nome_tela()
                    } else {
                        fonte_tela.unwrap_or_else(|| formato.nome_tela_fonte())
                    },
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
                contexto.set_font_matrix(cairo::Matrix::new(
                    formato.tamanho * formato.escala_horizontal.clamp(0.1, 4.0),
                    0.0,
                    0.0,
                    formato.tamanho,
                    0.0,
                    0.0,
                ));
                let extents = contexto.text_extents(&c.to_string()).ok();
                let _ = contexto.restore();
                extents.map(|e| (e.x_bearing(), e.x_advance() - e.x_bearing() - e.width()))
            };
            let esquerdo = segmentos.first().and_then(|(texto, formato, _, _)| {
                if texto.chars().next() == original.chars().next() {
                    Some(respiro_original)
                } else {
                    texto
                        .chars()
                        .next()
                        .and_then(|c| respiro(c, formato))
                        .map(|r| r.0)
                }
            });
            let direito = segmentos.last().and_then(|(texto, formato, _, _)| {
                if texto.chars().last() == original.chars().last() {
                    Some(direito_original)
                } else {
                    texto
                        .chars()
                        .last()
                        .and_then(|c| respiro(c, formato))
                        .map(|r| r.1)
                }
            });
            match (esquerdo, direito) {
                (Some(esquerdo), Some(direito)) => Some((
                    bloco.area.largura,
                    respiro_original,
                    largura_total - esquerdo - direito,
                    esquerdo,
                )),
                _ => None,
            }
        } else {
            None
        };
        let (x_linha, y_linha) = if bloco.foi_editado()
            && !bloco.texto.contains('\n')
            && linhas_originais.len() == 1
            && i == 0
            && !bloco.eh_inserido()
            && bloco.largura_extra == 0.0
        {
            // Mantém o texto alinhado com a mesma moldura
            // exibida ao sair da edição (`area_bloco_com_margens`),
            // usando a largura real medida no Cairo para que
            // glifos fora do subset não desloquem o texto
            // para fora da caixa.
            let area_moldura = reflow::area_bloco_com_margens(bloco, margens);
            let largura_real: f64 = segmentos
                .iter()
                .map(|(texto, formato, _, _)| {
                    largura_segmento_cairo(contexto, texto, formato, fonte_tela, estilo_face)
                })
                .sum();
            let x = x_alinhado_na_moldura(
                area_moldura.x,
                area_moldura.largura,
                bloco.formato.alinhamento,
                largura_real,
            );
            let y_base =
                match reflow::ancora_linha_tinta(bloco, i, largura_real, largura_original, tinta) {
                    Some((_, base_y)) => base_y + desloc - bloco.formato.tamanho * 0.75,
                    None => y,
                };
            (x, y_base)
        } else {
            match reflow::ancora_linha_tinta(bloco, i, largura_total, largura_original, tinta) {
                Some((x, base_y)) => (x, base_y + desloc - bloco.formato.tamanho * 0.75),
                None => (geo_x + recuo + dx, y),
            }
        };
        let mut desloc_x = 0.0;
        for (texto, formato, _, elevacao) in &segmentos {
            let mut formato_desenho = formato.clone();
            formato_desenho.alinhamento = Alinhamento::Esquerda;
            formato_desenho.espacamento_palavras += extra_espaco;
            desloc_x += desenhar_linha_texto_fonte_base(
                contexto,
                x_linha + desloc_x,
                y_linha - elevacao,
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

fn x_alinhado_na_moldura(
    area_x: f64,
    area_largura: f64,
    alinhamento: Alinhamento,
    largura_texto: f64,
) -> f64 {
    match alinhamento {
        Alinhamento::Centro => area_x + (area_largura - largura_texto) / 2.0,
        Alinhamento::Direita => area_x + area_largura - largura_texto,
        _ => area_x,
    }
}

/// Largura exata (em pontos da folha) que `mostrar_espacado_fonte`
/// vai avançar no Cairo, incluindo troca de face para glifos fora
/// do subset e espaçamento entre letras/palavras.
fn largura_segmento_cairo(
    contexto: &cairo::Context,
    linha: &str,
    formato: &Formatacao,
    fonte_tela: Option<&str>,
    estilo_face: (bool, bool),
) -> f64 {
    if linha.is_empty() {
        return 0.0;
    }
    let sem_glifo = |c: char| {
        fonte_tela.is_some_and(|nome| {
            reflow::fonte_registrada_publica(nome).is_some_and(|fonte| fonte.glifo(c).is_none())
        })
    };
    let escala_h = formato.escala_horizontal.clamp(0.1, 4.0);
    let _ = contexto.save();
    contexto.select_font_face(
        fonte_tela.unwrap_or_else(|| formato.nome_tela_fonte()),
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
    contexto.set_font_matrix(cairo::Matrix::new(
        formato.tamanho * escala_h,
        0.0,
        0.0,
        formato.tamanho,
        0.0,
        0.0,
    ));
    let largura = if formato.espacamento_letras.abs() < 0.01
        && formato.espacamento_palavras.abs() < 0.01
        && !linha.chars().any(sem_glifo)
    {
        contexto
            .text_extents(linha)
            .map(|e| e.x_advance())
            .unwrap_or(0.0)
    } else {
        let mut cx = 0.0;
        let caracteres: Vec<char> = linha.chars().collect();
        for (i, &c) in caracteres.iter().enumerate() {
            let texto = c.to_string();
            let falta = sem_glifo(c);
            if falta {
                contexto.select_font_face(
                    formato.familia.nome_tela(),
                    cairo::FontSlant::Normal,
                    if formato.negrito {
                        cairo::FontWeight::Bold
                    } else {
                        cairo::FontWeight::Normal
                    },
                );
                contexto.set_font_matrix(cairo::Matrix::new(
                    formato.tamanho * escala_h,
                    0.0,
                    0.0,
                    formato.tamanho,
                    0.0,
                    0.0,
                ));
            }
            let avanco = contexto
                .text_extents(&texto)
                .map(|e| e.x_advance())
                .unwrap_or(formato.tamanho * 0.5);
            if falta && let Some(nome) = fonte_tela {
                contexto.select_font_face(
                    nome,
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
                contexto.set_font_matrix(cairo::Matrix::new(
                    formato.tamanho * escala_h,
                    0.0,
                    0.0,
                    formato.tamanho,
                    0.0,
                    0.0,
                ));
            }
            let entre_letras =
                c != ' ' && caracteres.get(i + 1).is_some_and(|proximo| *proximo != ' ');
            cx += avanco
                + if entre_letras {
                    formato.espacamento_letras
                } else {
                    0.0
                }
                + if c == ' ' {
                    formato.espacamento_palavras
                } else {
                    0.0
                };
        }
        cx
    };
    let _ = contexto.restore();
    largura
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
    let caracteres: Vec<char> = linha.chars().collect();
    for (i, &c) in caracteres.iter().enumerate() {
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
        // ("t est e de edi t ar", vídeo registrado).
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
        // Kern/espaçamento de letras só entre letras da
        // palavra, igual ao redesenho da cópia (TJ): depois
        // do espaço e no fim da linha não aperta.
        let entre_letras = c != ' ' && caracteres.get(i + 1).is_some_and(|proximo| *proximo != ' ');
        cx += avanco
            + if entre_letras {
                formato.espacamento_letras
            } else {
                0.0
            }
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
mod testes;
