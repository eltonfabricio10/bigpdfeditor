//! Parte de `deteccao.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

/// Caixinha de texto: (rótulo, já marcada, prefixo da marca,
/// vão interno em caracteres dentro do prefixo). Em "( )" o
/// vão é o espaço entre os parênteses: demarcação e X moram
/// ali, nunca cobrindo os parênteses.
pub(super) fn eh_caixinha(texto: &str) -> Option<(&str, bool, &str, (usize, usize))> {
    for marca in ['☐', '□', '▢', '○'] {
        if let Some(resto) = texto.strip_prefix(marca) {
            return Some((resto.trim(), false, &texto[..marca.len_utf8()], (0, 1)));
        }
    }
    for marca in ['☑', '☒', '☓'] {
        if let Some(resto) = texto.strip_prefix(marca) {
            return Some((resto.trim(), true, &texto[..marca.len_utf8()], (0, 1)));
        }
    }
    // "[ ] Sim" / "( ) Não" / "[X] Aceito" / "(  )" com espaços
    let mut chars = texto.char_indices();
    if let Some((_, abre)) = chars.next() {
        let fecha = match abre {
            '(' => ')',
            '[' => ']',
            _ => '\0',
        };
        if fecha != '\0' {
            let resto = &texto[abre.len_utf8()..];
            let espacos = resto.len() - resto.trim_start_matches(' ').len();
            let depois = &resto[espacos..];
            let (conteudo, marcada) = if espacos > 0 {
                (espacos, false)
            } else if depois.starts_with(['x', 'X']) {
                (1, true)
            } else {
                (0, false)
            };
            if resto[conteudo..].starts_with(fecha) {
                let fim = abre.len_utf8() + conteudo + fecha.len_utf8();
                return Some((
                    texto[fim..].trim(),
                    marcada,
                    &texto[..fim],
                    (1, 1 + conteudo.max(1)),
                ));
            }
        }
    }
    None
}

/// Área do X dentro do vão da marca, calibrada pela largura
/// real da linha (métrica da fonte do documento, não chute).
pub(super) fn area_caixinha_texto(
    linha: &LinhaTexto,
    antes: &str,
    prefixo: &str,
    vao: (usize, usize),
) -> (Retangulo, f64) {
    let formato = Formatacao {
        tamanho: linha.tamanho,
        ..Formatacao::default()
    };
    let texto = linha.texto.trim();
    let medida_total = crate::reflow::largura_texto(texto, &formato);
    let escala = if medida_total > 0.0 && linha.area.largura > 0.0 {
        (linha.area.largura / medida_total).clamp(0.5, 2.0)
    } else {
        1.0
    };
    let chars: Vec<char> = prefixo.chars().collect();
    let base = antes.to_string();
    let antes: String = format!("{base}{}", chars.iter().take(vao.0).collect::<String>());
    let dentro: String = format!("{base}{}", chars.iter().take(vao.1).collect::<String>());
    let x0 = linha.area.x + crate::reflow::largura_texto(&antes, &formato) * escala;
    let x1 = linha.area.x + crate::reflow::largura_texto(&dentro, &formato) * escala;
    // Sem espaço ("()"): vão virtual do tamanho de um espaço.
    let (x0, x1) = if x1 - x0 < 2.0 {
        let meio = (x0 + x1) / 2.0;
        let metade = linha.tamanho * 0.14;
        (meio - metade, meio + metade)
    } else {
        (x0, x1)
    };
    // X bem visível preenchendo o vão (Elton: estava
    // minúsculo): altura quase a da letra e largura generosa
    // centrada no vão — o respiro lateral dos parênteses/
    // colchetes absorve sem o X estourar pra cima deles.
    // Largura presa ao vão interno (espaço + respiro dos
    // parênteses/colchetes): mais larga que isso o X monta
    // em cima da marca. Altura quase a da letra.
    // Teto é o vão + respiro curto: passar disso monta o X
    // em cima dos colchetes/parênteses (foto do Elton).
    let teto = x1 - x0 + linha.tamanho * 0.1;
    let largura = (x1 - x0 + linha.tamanho * 0.2)
        .clamp(linha.tamanho * 0.42, linha.tamanho * 0.72)
        .min(teto.max(linha.tamanho * 0.3));
    let altura = linha.tamanho * 0.84;
    // Centrado na altura da letra, não na caixa da linha:
    // centrar na caixa jogava o X pro canto inferior do vão
    // (foto do Elton).
    // Parênteses e colchetes limitam o X: ele fica dentro
    // do vão sem encostar (foto do Elton no "[ ]"). O vão
    // dos parênteses inclui o respiro dos glifos; o do
    // colchete é o interior entre as hastes, sem respiro.
    let largura_vao = if prefixo.starts_with('(') {
        (x1 - x0) + linha.tamanho * 0.18
    } else if prefixo.starts_with('[') {
        x1 - x0
    } else {
        0.0
    };
    (
        Retangulo::new(
            (x0 + x1) / 2.0 - largura / 2.0,
            linha.area.y + linha.tamanho * 0.5 - altura / 2.0,
            largura,
            altura,
        ),
        largura_vao,
    )
}

/// Todas as caixinhas de uma linha, em qualquer posição:
/// "( ) Sim ( ) Não", "Aceita? ( ) Sim", "Sim ( )". Antes só
/// a do começo da linha era detectada e as outras não
/// marcavam. Devolve (rótulo, marcada, área do vão).
pub(super) fn caixinhas_na_linha(
    linha: &LinhaTexto,
    colada_ok: bool,
) -> Vec<(String, bool, Retangulo, f64)> {
    let texto = linha.texto.trim();
    // Deslocamento do trim inicial dentro da área da linha é
    // desprezível (espaços); a calibração pela largura total
    // em area_caixinha_texto absorve.
    let mut achadas: Vec<(usize, usize, bool, (usize, usize))> = Vec::new();
    let bytes = texto.as_bytes();
    let mut i = 0;
    while i < texto.len() {
        let resto = &texto[i..];
        let mut c = resto.chars();
        let Some(ch) = c.next() else { break };
        let antes_ok = i == 0 || bytes[i - 1] == b' ';
        // Padrão aprendido: "()" colado na palavra também é
        // caixinha ("Sim()Não"); sem aprender, não inventa.
        let colada = colada_ok && (ch == '(' || ch == '[');
        if antes_ok && ['☐', '□', '▢', '○', '☑', '☒', '☓'].contains(&ch) {
            let marcada = ['☑', '☒', '☓'].contains(&ch);
            achadas.push((i, i + ch.len_utf8(), marcada, (0, 1)));
            i += ch.len_utf8();
            continue;
        }
        if (antes_ok || colada) && (ch == '(' || ch == '[') {
            let fecha = if ch == '(' { ')' } else { ']' };
            let dentro = &resto[ch.len_utf8()..];
            let espacos = dentro.len() - dentro.trim_start_matches(' ').len();
            let (conteudo, marcada) = if espacos > 0 && espacos <= 6 {
                (espacos, false)
            } else if dentro.starts_with(['x', 'X']) {
                (1, true)
            } else {
                (0, false)
            };
            if dentro[conteudo..].starts_with(fecha) {
                let fim = i + ch.len_utf8() + conteudo + fecha.len_utf8();
                achadas.push((i, fim, marcada, (1, 1 + conteudo.max(1))));
                i = fim;
                continue;
            }
        }
        i += ch.len_utf8();
    }
    achadas
        .iter()
        .enumerate()
        .map(|(n, &(inicio, fim, marcada, vao))| {
            let proxima = achadas.get(n + 1).map(|a| a.0).unwrap_or(texto.len());
            let depois = texto[fim..proxima].trim().trim_end_matches([';', ',']);
            let rotulo = if !depois.is_empty() {
                depois.to_string()
            } else {
                let anterior = if n == 0 { 0 } else { achadas[n - 1].1 };
                texto[anterior..inicio].trim().to_string()
            };
            let (area, largura_vao) =
                area_caixinha_texto(linha, &texto[..inicio], &texto[inicio..fim], vao);
            (
                if rotulo.is_empty() {
                    "Opção".to_string()
                } else {
                    rotulo
                },
                marcada,
                area,
                largura_vao,
            )
        })
        .collect()
}

/// Rótulos depois de cada caixinha da linha, com a área só
/// do rótulo: "[ ] Elétrica [ ] Hidráulica" -> dois rótulos
/// editáveis, sem os colchetes. Clicar no rótulo abre
/// editar; clicar na caixinha marca (prioridade dela).
pub(super) fn rotulos_caixinha(linha: &LinhaTexto) -> Vec<(String, Retangulo)> {
    let texto = linha.texto.trim();
    // Fins das marcas, na ordem.
    let mut fins: Vec<(usize, usize)> = Vec::new(); // (fim da marca, início da próxima)
    let bytes = texto.as_bytes();
    let mut i = 0;
    while i < texto.len() {
        let resto = &texto[i..];
        let Some(ch) = resto.chars().next() else {
            break;
        };
        let antes_ok = i == 0 || bytes[i - 1] == b' ';
        if antes_ok && ['☐', '□', '▢', '○', '☑', '☒', '☓'].contains(&ch) {
            fins.push((i + ch.len_utf8(), i));
            i += ch.len_utf8();
            continue;
        }
        if antes_ok && (ch == '(' || ch == '[') {
            let fecha = if ch == '(' { ')' } else { ']' };
            let dentro = &resto[ch.len_utf8()..];
            let espacos = dentro.len() - dentro.trim_start_matches(' ').len();
            let conteudo = if espacos > 0 && espacos <= 6 {
                espacos
            } else if dentro.starts_with(['x', 'X']) {
                1
            } else {
                0
            };
            if dentro[conteudo..].starts_with(fecha) {
                let fim = i + ch.len_utf8() + conteudo + fecha.len_utf8();
                fins.push((fim, i));
                i = fim;
                continue;
            }
        }
        i += ch.len_utf8();
    }
    // Calibração igual à área da caixinha.
    let formato = Formatacao {
        tamanho: linha.tamanho,
        ..Formatacao::default()
    };
    let medida_total = crate::reflow::largura_texto(texto, &formato);
    let escala = if medida_total > 0.0 && linha.area.largura > 0.0 {
        (linha.area.largura / medida_total).clamp(0.5, 2.0)
    } else {
        1.0
    };
    let x_de =
        |prefixo: &str| linha.area.x + crate::reflow::largura_texto(prefixo, &formato) * escala;
    let mut rotulos = Vec::new();
    for (n, &(fim, _)) in fins.iter().enumerate() {
        let limite = fins.get(n + 1).map(|f| f.1).unwrap_or(texto.len());
        let bruto = &texto[fim..limite];
        let rotulo = bruto.trim().trim_end_matches([';', ',']).trim();
        if rotulo.is_empty() {
            continue;
        }
        let inicio = fim + (bruto.len() - bruto.trim_start().len());
        let x = x_de(&texto[..inicio]);
        let largura = (crate::reflow::largura_texto(rotulo, &formato) * escala).max(8.0);
        rotulos.push((
            rotulo.to_string(),
            Retangulo::new(x, linha.area.y, largura, linha.area.altura),
        ));
    }
    rotulos
}

/// Texto que pode ser rótulo de campo: curto, poucas palavras,
/// sem cara de frase. Devolve o rótulo sem ":" e se tinha ":".
pub(crate) fn rotulo_valido(texto: &str) -> Option<(String, bool)> {
    let texto = texto.trim();
    let (rotulo, dois_pontos) = match texto.strip_suffix(':') {
        Some(resto) => (resto.trim(), true),
        None => (texto, false),
    };
    let caracteres = rotulo.chars().count();
    if caracteres == 0 || caracteres > 48 {
        return None;
    }
    if rotulo.split_whitespace().count() > 6 {
        return None;
    }
    if !rotulo.chars().any(|c| c.is_alphabetic()) {
        return None;
    }
    // Frase de parágrafo não é rótulo.
    if rotulo.ends_with(['.', ';', ',', '?', '!']) || rotulo.contains("__") {
        return None;
    }
    if eh_caixinha(rotulo).is_some() {
        return None;
    }
    Some((rotulo.to_string(), dois_pontos))
}

/// A linha faz parte de um parágrafo (vizinha alinhada a uma
/// entrelinha de distância)? Então não é rótulo solto.
pub(crate) fn partes_de_paragrafo(linhas: &[LinhaTexto]) -> Vec<bool> {
    (0..linhas.len())
        .map(|i| parte_de_paragrafo(linhas, i))
        .collect()
}

pub(crate) fn parte_de_paragrafo(linhas: &[LinhaTexto], indice: usize) -> bool {
    let linha = &linhas[indice];
    linhas.iter().enumerate().any(|(i, outra)| {
        if i == indice || outra.texto.trim().is_empty() {
            return false;
        }
        let gap = if outra.area.baixo() <= linha.area.y + 2.0 {
            linha.area.y - outra.area.baixo()
        } else if linha.area.baixo() <= outra.area.y + 2.0 {
            outra.area.y - linha.area.baixo()
        } else {
            return false;
        };
        gap < linha.tamanho.max(outra.tamanho) * 0.9
            && (outra.area.x - linha.area.x).abs() < 24.0
            && (outra.tamanho - linha.tamanho).abs() < 1.5
            && outra.area.largura > linha.area.largura * 0.6
    })
}
