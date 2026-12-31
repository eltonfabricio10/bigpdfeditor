#![allow(unused_imports)]
use super::*;

pub(super) fn quebrar_interno(
    texto: &str,
    largura: f64,
    formato: &Formatacao,
    medir: &dyn Fn(&str) -> f64,
) -> Vec<LinhaQuebrada> {
    // Margem de segurança pra nunca vazar da margem no PDF final.
    // A primeira linha de cada parágrafo perde o recuo da largura.
    let recuo = formato
        .recuo_primeira_linha
        .clamp(0.0, (largura * 0.8).max(0.0));
    let limite_de = |primeira: bool| {
        let util = if primeira { largura - recuo } else { largura };
        // Justificado enche a largura inteira por desenho:
        // margem de segurança aqui requebrava a linha cheia
        // original ao reabrir a cópia (Socorro - virava
        // Socorro / - SPX). Natural cabendo, o esticão só
        // distribui o resto.
        if formato.alinhamento == crate::modelo::Alinhamento::Justificado {
            util.max(formato.tamanho)
        } else {
            (util * 0.98).max(formato.tamanho)
        }
    };
    let largura_espaco = medir(" ");
    let mut linhas = Vec::new();
    // Sem \r (o comum), quebra direto no texto original.
    let normalizado: std::borrow::Cow<'_, str> = if texto.contains('\r') {
        texto.replace("\r\n", "\n").replace('\r', "\n").into()
    } else {
        texto.into()
    };
    let mut desloc_paragrafo = 0usize;
    for paragrafo in normalizado.split('\n') {
        let inicio_paragrafo = desloc_paragrafo;
        desloc_paragrafo += paragrafo.chars().count() + 1;
        if paragrafo.is_empty() {
            linhas.push(LinhaQuebrada {
                texto: String::new(),
                primeira: true,
                inicio: inicio_paragrafo,
            });
            continue;
        }
        let mut primeira = true;
        let mut atual = String::new();
        let mut atual_inicio = inicio_paragrafo;
        let mut largura_atual = 0.0;
        let mut pos_palavra = inicio_paragrafo;
        for palavra in paragrafo.split([' ', '\t', '\u{00a0}']) {
            let inicio_palavra = pos_palavra;
            pos_palavra += palavra.chars().count() + 1;
            if palavra.is_empty() {
                continue;
            }
            // Palavra gigante: corta em pedaços que cabem.
            let mut resto = palavra;
            // Início do pedaço que ainda não foi pra linha: os
            // cortes (gigante ou hífen) consomem a palavra por
            // partes e cada parte nasce no índice dela.
            let mut inicio_resto = inicio_palavra;
            loop {
                // Palavra gigante: medir o resto inteiro a cada
                // pedaço viraria O(n²). Corta direto.
                if resto.chars().take(4097).count() > 4096 {
                    if !atual.is_empty() {
                        linhas.push(LinhaQuebrada {
                            texto: std::mem::take(&mut atual),
                            primeira,
                            inicio: atual_inicio,
                        });
                        primeira = false;
                        largura_atual = 0.0;
                    }
                    let corte =
                        maior_pedaco_medido(resto, limite_de(primeira), formato.tamanho, medir);
                    let (pedaco, sobra) = resto.split_at(corte);
                    linhas.push(LinhaQuebrada {
                        texto: pedaco.to_string(),
                        primeira,
                        inicio: inicio_resto,
                    });
                    primeira = false;
                    inicio_resto += pedaco.chars().count();
                    resto = sobra;
                    if resto.is_empty() {
                        break;
                    }
                    continue;
                }
                let largura_resto = medir(resto);
                let extra = if atual.is_empty() {
                    largura_resto
                } else {
                    largura_espaco + largura_resto
                };
                if largura_atual + extra <= limite_de(primeira) {
                    if atual.is_empty() {
                        atual_inicio = inicio_resto;
                    } else {
                        atual.push(' ');
                    }
                    atual.push_str(resto);
                    largura_atual += extra;
                    break;
                }
                // Quebra depois de hífen, igual ao editor: o
                // Pango quebra palavra composta no hífen que
                // couber na linha; o guloso de só-espaço jogava
                // a palavra inteira pra linha seguinte e a cópia
                // quebrava em ponto diferente do que o editor
                // mostrava.
                if let Some((pedaco, sobra)) = corte_no_hifen(
                    resto,
                    largura_atual,
                    if atual.is_empty() {
                        0.0
                    } else {
                        largura_espaco
                    },
                    limite_de(primeira),
                    medir,
                ) {
                    if atual.is_empty() {
                        atual_inicio = inicio_resto;
                    } else {
                        atual.push(' ');
                    }
                    atual.push_str(pedaco);
                    linhas.push(LinhaQuebrada {
                        texto: std::mem::take(&mut atual),
                        primeira,
                        inicio: atual_inicio,
                    });
                    primeira = false;
                    largura_atual = 0.0;
                    inicio_resto += pedaco.chars().count();
                    resto = sobra;
                    continue;
                }
                if !atual.is_empty() {
                    linhas.push(LinhaQuebrada {
                        texto: std::mem::take(&mut atual),
                        primeira,
                        inicio: atual_inicio,
                    });
                    primeira = false;
                    largura_atual = 0.0;
                    continue;
                }
                // Nem sozinha cabe: corta o maior pedaço possível.
                let corte = maior_pedaco_medido(resto, limite_de(primeira), formato.tamanho, medir);
                let (pedaco, sobra) = resto.split_at(corte);
                linhas.push(LinhaQuebrada {
                    texto: pedaco.to_string(),
                    primeira,
                    inicio: inicio_resto,
                });
                primeira = false;
                inicio_resto += pedaco.chars().count();
                resto = sobra;
                if resto.is_empty() {
                    break;
                }
            }
        }
        linhas.push(LinhaQuebrada {
            texto: atual,
            primeira,
            inicio: atual_inicio,
        });
        // Espaço no fim do parágrafo também ocupa linha:
        // ir adicionando espaço depois do texto faz o cursor
        // do editor descer pra linha nova quando enche a
        // largura. Ignorar esses espaços na conta deixava a
        // caixa do editor com a altura antiga e o TextView
        // rolava o texto pra cima em vez de o bloco crescer
        // pra baixo (foto/relato registrado). Conta as linhas
        // visuais que os espaços finais criam, mesma conta
        // pra altura do editor, moldura e empurrão.
        let espacos_finais = paragrafo
            .chars()
            .rev()
            .take_while(|c| matches!(c, ' ' | '\t' | '\u{00a0}'))
            .count();
        if espacos_finais > 0 {
            let limite = limite_de(primeira);
            let total = largura_atual + espacos_finais as f64 * largura_espaco;
            if limite > 0.0 && total > limite {
                let extras = ((total - limite) / limite).floor() as usize + 1;
                for _ in 0..extras {
                    linhas.push(LinhaQuebrada {
                        texto: String::new(),
                        primeira: false,
                        inicio: inicio_paragrafo + paragrafo.chars().count(),
                    });
                }
            }
        }
    }
    if linhas.is_empty() {
        linhas.push(LinhaQuebrada {
            texto: String::new(),
            primeira: true,
            inicio: 0,
        });
    }
    linhas
}

/// Maior pedaço de `resto` que termina num hífen (ou travessão)
/// e cabe na linha junto do que já tem: `gasto_atual` é a tinta
/// da linha atual e `espaco_ate` o espaço antes da palavra (0
/// quando a linha começa nela). `None` quando não há hífen que
/// preste — pedaço vazio, sobra vazia ou nada que caiba — e aí
/// vale a quebra por espaço/palavra inteira de sempre.
fn corte_no_hifen<'a>(
    resto: &'a str,
    gasto_atual: f64,
    espaco_ate: f64,
    limite: f64,
    medir: &dyn Fn(&str) -> f64,
) -> Option<(&'a str, &'a str)> {
    // Índices logo depois de cada hífen, do maior pro menor: o
    // primeiro que cabe é o pedaço (poucos candidatos por
    // palavra, não é a linha inteira de novo).
    let mut cortes: Vec<usize> = resto
        .char_indices()
        .filter_map(|(i, c)| {
            if matches!(c, '-' | '–' | '—') {
                Some(i + c.len_utf8())
            } else {
                None
            }
        })
        .collect();
    cortes.reverse();
    for corte in cortes {
        if corte == 0 || corte >= resto.len() {
            continue;
        }
        let pedaco = &resto[..corte];
        let sobra = &resto[corte..];
        if sobra.trim().is_empty() {
            continue;
        }
        if gasto_atual + espaco_ate + medir(pedaco) <= limite {
            return Some((pedaco, sobra));
        }
    }
    None
}

fn maior_pedaco_medido(
    palavra: &str,
    limite: f64,
    tamanho: f64,
    medir: &dyn Fn(&str) -> f64,
) -> usize {
    // Busca binária só no começo da palavra: nenhum caractere é
    // mais estreito que ~0,2 do tamanho, então o pedaço que cabe
    // tem teto de caracteres conhecido. Palavra colada enorme não
    // vira O(n²).
    let teto_chars = ((limite / (tamanho.max(1.0) * 0.2)).ceil() as usize + 2).max(1);
    let limites: Vec<usize> = palavra
        .char_indices()
        .take(teto_chars)
        .map(|(i, c)| i + c.len_utf8())
        .collect();
    if limites.is_empty() {
        return 0;
    }
    if limites.len() < teto_chars && medir(palavra) <= limite {
        return palavra.len();
    }
    let (mut baixo, mut alto) = (0usize, limites.len());
    while baixo < alto {
        let meio = (baixo + alto).div_ceil(2);
        if medir(&palavra[..limites[meio - 1]]) <= limite {
            baixo = meio;
        } else {
            alto = meio - 1;
        }
    }
    if baixo == 0 {
        limites[0]
    } else {
        limites[baixo - 1]
    }
}
