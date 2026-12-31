//! Marcador de bloco redesenhado: reler a cópia separa o
//! bloco movido do vizinho sobreposto e preserva o Enter
//! entre linhas. Pela geometria sozinha, bloco movido
//! sobre a vizinha fundia com ela na redetecção e a
//! quebra explícita relia como espaço.

#![allow(unused_imports)]
use super::*;
use crate::modelo::{Alinhamento, Bloco};

fn normalizar(texto: &str) -> String {
    texto.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn alinhamento(codigo: i64) -> Alinhamento {
    match codigo {
        1 => Alinhamento::Centro,
        2 => Alinhamento::Direita,
        3 => Alinhamento::Justificado,
        _ => Alinhamento::Esquerda,
    }
}

/// Aplica os marcadores da página aos blocos detectados:
/// bloco fundido com vizinho pica, pedaços do marcador
/// espalhados em blocos vizinhos voltam pra ele, e o
/// texto/âncoras/alinhamento são os gravados.
pub(super) fn aplicar_marcadores_lista(
    blocos: &mut Vec<Bloco>,
    marcadores: &[conteudo::MarcadorBloco],
    pagina: usize,
) {
    for marcador in marcadores {
        let texto_norm = normalizar(&marcador.texto);
        if texto_norm.is_empty() {
            continue;
        }
        let area_marcador = marcador.area;
        let sobrepoe_marcador =
            |bloco: &Bloco| area_marcador.is_none_or(|area| bloco.area.sobreposicao(&area) > 0.0);
        // Já relido exato: só confirma texto/âncora/quebra.
        if let Some(bloco) = blocos.iter_mut().find(|b| {
            b.pagina == pagina && normalizar(&b.texto) == texto_norm && sobrepoe_marcador(b)
        }) {
            bloco.texto = marcador.texto.clone();
            bloco.texto_original = marcador.texto.clone();
            if let Some(area) = area_marcador {
                bloco.area = area;
            }
            if !marcador.ancoras.is_empty() {
                bloco.ancoras_linhas = marcador.ancoras.clone();
            }
            if marcador.tamanho > 0.0 {
                bloco.formato.tamanho = marcador.tamanho;
                bloco.formato_original.tamanho = marcador.tamanho;
            }
            bloco.formato.alinhamento = alinhamento(marcador.alinhamento);
            bloco.formato_original.alinhamento = bloco.formato.alinhamento;
            if marcador.espacamento_linhas > 0.0 {
                bloco.formato.espacamento_linhas = marcador.espacamento_linhas;
                bloco.formato_original.espacamento_linhas = marcador.espacamento_linhas;
            }
            bloco.quebras_originais = marcador
                .texto
                .chars()
                .enumerate()
                .filter(|(_, c)| *c == '\n')
                .map(|(i, _)| i)
                .collect();
            bloco.marcado = true;
            continue;
        }
        // Marcador antigo de parágrafo inteiro (cópia da
        // época do bloco inteiro com trechos dentro): se a
        // partição por estilo já representa o texto dele em
        // segmentos vizinhos, o marcador não desfaz a
        // partição nem apaga o estilo de cada segmento.
        {
            let mut contidos: Vec<&Bloco> = blocos
                .iter()
                .filter(|b| {
                    b.pagina == pagina
                        && sobrepoe_marcador(b)
                        && normalizar(&b.texto).chars().count() > 2
                        && texto_norm.contains(&normalizar(&b.texto))
                })
                .collect();
            contidos.sort_by(|a, b| {
                a.area
                    .y
                    .total_cmp(&b.area.y)
                    .then(a.area.x.total_cmp(&b.area.x))
            });
            // Ordem de leitura por linha: segmento da mesma
            // linha ordena por x, não pelo y da tinta.
            contidos.sort_by(|a, b| {
                let faixa = |bloco: &Bloco| (bloco.area.y / 10.0).round();
                faixa(a)
                    .total_cmp(&faixa(b))
                    .then(a.area.x.total_cmp(&b.area.x))
            });
            // Só pula marcador sem Enter (parágrafo inteiro
            // antigo) representado por segmentos de estilos
            // diferentes: marcador com Enter é estrutura que
            // o usuário fez e reúne como antes, e segmento
            // do mesmo estilo partido por vão também.
            let estilos_diferentes = contidos.windows(2).any(|par| {
                par[0].formato.negrito != par[1].formato.negrito
                    || par[0].formato.italico != par[1].formato.italico
                    || (par[0].formato.tamanho - par[1].formato.tamanho).abs() > 0.5
                    || par[0].fonte_original != par[1].fonte_original
            });
            if contidos.len() >= 2 && !marcador.texto.contains('\n') && estilos_diferentes {
                let junto = contidos
                    .iter()
                    .map(|b| normalizar(&b.texto))
                    .collect::<Vec<_>>()
                    .join(" ");
                if junto == texto_norm {
                    continue;
                }
            }
        }
        // Modelo pro bloco do marcador: o bloco que contém
        // o texto dele, ou um pedaço dele, ou o vizinho
        // sobreposto (formato/fonte de onde ele estava).
        let modelo = blocos
            .iter()
            .filter(|b| b.pagina == pagina && sobrepoe_marcador(b))
            .max_by(|a, b| {
                let pontos = |bloco: &Bloco| {
                    let norm = normalizar(&bloco.texto);
                    if norm.contains(&texto_norm) || texto_norm.contains(&norm) {
                        2
                    } else {
                        1
                    }
                };
                pontos(a).cmp(&pontos(b))
            })
            .cloned();
        let Some(modelo) = modelo else { continue };
        // Tira do caminho o que é do marcador: bloco inteiro
        // contido nele some; bloco que contém o marcador (ou
        // uma linha dele) perde só esse pedaço e fica o
        // vizinho, com a área recortada pra fora do marcador.
        let linhas_marcador: Vec<String> = marcador
            .texto
            .split('\n')
            .map(normalizar)
            .filter(|l| l.chars().count() > 2)
            .collect();
        let mut restantes: Vec<Bloco> = Vec::new();
        for mut bloco in blocos.drain(..) {
            if bloco.pagina != pagina || !sobrepoe_marcador(&bloco) {
                restantes.push(bloco);
                continue;
            }
            let norm = normalizar(&bloco.texto);
            if texto_norm.contains(&norm) && norm.chars().count() > 2 {
                continue;
            }
            let mut texto = bloco.texto.clone();
            let mut mexeu = false;
            if normalizar(&texto).contains(&texto_norm) {
                // Fundido na mesma linha: corta o trecho do
                // marcador pelo texto normalizado e mantém
                // antes/depois como vizinho.
                let norm_texto = normalizar(&texto);
                if let Some(pos) = norm_texto.find(&texto_norm) {
                    let antes = norm_texto[..pos].trim().to_string();
                    let depois = norm_texto[pos + texto_norm.len()..].trim().to_string();
                    texto = [antes, depois]
                        .into_iter()
                        .filter(|p| !p.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                    mexeu = true;
                }
            } else {
                for linha in &linhas_marcador {
                    if normalizar(&texto).contains(linha) {
                        let norm_texto = normalizar(&texto);
                        if let Some(pos) = norm_texto.find(linha) {
                            let antes = norm_texto[..pos].trim().to_string();
                            let depois = norm_texto[pos + linha.len()..].trim().to_string();
                            texto = [antes, depois]
                                .into_iter()
                                .filter(|p| !p.is_empty())
                                .collect::<Vec<_>>()
                                .join(" ");
                            mexeu = true;
                        }
                    }
                }
            }
            if mexeu {
                if texto.trim().is_empty() {
                    continue;
                }
                // Área do vizinho recortada pra fora do
                // marcador quando eles dividem a faixa: sem
                // isso a seleção do vizinho cobre o bloco
                // movido e o clique acerta o errado.
                if let Some(area) = area_marcador {
                    let mesma_faixa = bloco.area.y < area.baixo() && area.y < bloco.area.baixo();
                    if mesma_faixa && bloco.area.x < area.x && bloco.area.direita() > area.x {
                        bloco.area.largura = (area.x - 4.0 - bloco.area.x).max(10.0);
                    } else if mesma_faixa
                        && bloco.area.x < area.direita()
                        && bloco.area.direita() > area.direita()
                    {
                        let novo_x = area.direita() + 4.0;
                        bloco.area.largura = (bloco.area.direita() - novo_x).max(10.0);
                        bloco.area.x = novo_x;
                    }
                }
                bloco.texto = texto.clone();
                bloco.texto_original = texto;
                bloco.quebras_originais.clear();
                bloco.ancoras_linhas.clear();
                bloco.marcado = false;
            }
            restantes.push(bloco);
        }
        *blocos = restantes;
        let mut novo = modelo;
        novo.texto = marcador.texto.clone();
        novo.texto_original = marcador.texto.clone();
        if let Some(area) = area_marcador {
            novo.area = area;
        }
        if marcador.tamanho > 0.0 {
            novo.formato.tamanho = marcador.tamanho;
            novo.formato_original.tamanho = marcador.tamanho;
        }
        novo.formato.alinhamento = alinhamento(marcador.alinhamento);
        novo.formato_original.alinhamento = novo.formato.alinhamento;
        if marcador.espacamento_linhas > 0.0 {
            novo.formato.espacamento_linhas = marcador.espacamento_linhas;
            novo.formato_original.espacamento_linhas = marcador.espacamento_linhas;
        }
        novo.ancoras_linhas = marcador.ancoras.clone();
        novo.quebras_originais = marcador
            .texto
            .chars()
            .enumerate()
            .filter(|(_, c)| *c == '\n')
            .map(|(i, _)| i)
            .collect();
        novo.trechos.clear();
        novo.trechos_originais.clear();
        novo.deslocamento = (0.0, 0.0);
        novo.largura_extra = 0.0;
        novo.marcado = true;
        blocos.push(novo);
    }
}

/// Aplica os marcadores de bloco redesenhado da página.
/// Chamar DEPOIS da segmentação homogênea
/// (`pdfium::aplicar_fonte_real`): antes dela o marcador
/// cortava o bloco-mãe multilinha e a segmentação casava
/// glifos do vizinho no texto cortado. Depois, os pedaços
/// já são unidades e o marcador só separa o fundido,
/// junta os pedaços dele e restaura texto/quebra/âncora.
pub fn aplicar_marcadores_pagina(
    caminho: &Path,
    senha: Option<&str>,
    pagina: usize,
    blocos: &mut Vec<crate::modelo::Bloco>,
) {
    let marcadores = marcadores_pagina(caminho, senha, pagina);
    aplicar_marcadores(blocos, &marcadores, pagina);
}

/// Marcadores /BPE da página, pra detecção saber antes das
/// linhas que o bloco de cima é redesenho atual e não
/// cobertura antiga sobre a vizinha.
pub fn marcadores_pagina(
    caminho: &Path,
    senha: Option<&str>,
    pagina: usize,
) -> Vec<conteudo::MarcadorBloco> {
    let Some((doc, _)) = carregar(caminho, senha) else {
        return Vec::new();
    };
    let paginas = doc.get_pages();
    let Some(&pagina_id) = paginas.get(&(pagina as u32 + 1)) else {
        return Vec::new();
    };
    conteudo::marcadores_da_pagina(&doc, pagina_id)
}

/// Aplica marcadores já lidos (mesma leitura serve pras
/// linhas e pros blocos, sem reler o arquivo).
pub fn aplicar_marcadores(
    blocos: &mut Vec<crate::modelo::Bloco>,
    marcadores: &[conteudo::MarcadorBloco],
    pagina: usize,
) {
    if !marcadores.is_empty() {
        aplicar_marcadores_lista(blocos, marcadores, pagina);
    }
}
