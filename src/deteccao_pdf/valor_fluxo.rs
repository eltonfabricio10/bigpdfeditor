//! Valor/X já desenhados na página (cópia preenchida
//! reaberta) voltam como campo/caixinha, não como texto
//! solto com campo vazio por cima.

#![allow(unused_imports)]
use super::*;
use crate::conteudo::Tipo;
use crate::modelo::{Caixinha, Campo, LinhaTexto};

/// Trecho de uma linha impressa com brancos que cai dentro
/// do campo: só os caracteres cuja posição estimada está
/// sobre o branco, sem underscore nem pontuação da moldura.
/// Linha da foto ("____ ( ____ ), telefone ____.") vazia
/// devolve vazio nos três campos; cópia preenchida fundida
/// na mesma linha devolve só o valor de cada branco, nunca
/// o rótulo impresso ("telefone") nem o parêntese.
fn trecho_no_branco(linha: &LinhaTexto, campo: &Campo) -> String {
    let texto = linha.texto.trim_start();
    let formato = crate::modelo::Formatacao {
        tamanho: linha.tamanho,
        ..crate::modelo::Formatacao::default()
    };
    let medida_total = crate::reflow::largura_texto(texto.trim_end(), &formato);
    let escala = if medida_total > 0.0 {
        (linha.area.largura / medida_total).clamp(0.5, 2.0)
    } else {
        1.0
    };
    let mut trecho = String::new();
    let mut prefixo = String::new();
    for c in texto.chars() {
        let antes = crate::reflow::largura_texto(&prefixo, &formato) * escala;
        prefixo.push(c);
        let depois = crate::reflow::largura_texto(&prefixo, &formato) * escala;
        let centro = linha.area.x + (antes + depois) / 2.0;
        if centro >= campo.area.x - 2.0 && centro <= campo.area.direita() + 2.0 {
            trecho.push(c);
        }
    }
    // Valor fundido antes dos underscores que sobraram:
    // "(19 __________ )" — o 19 foi desenhado no começo do
    // branco e a linha relida junta ele ao impresso, antes
    // do grupo de underscores que virou campo. Dentro de
    // parêntese/colchete, o que está entre a abertura e o
    // branco é valor; rótulo impresso ("telefone") fica
    // fora de parêntese e não entra.
    {
        let caracteres: Vec<char> = texto.chars().collect();
        let mut i = 0;
        let mut fim_anterior = 0usize;
        while i < caracteres.len() {
            if caracteres[i] != '_' {
                i += 1;
                continue;
            }
            let inicio = i;
            while i < caracteres.len() && caracteres[i] == '_' {
                i += 1;
            }
            let prefixo: String = caracteres[..inicio].iter().collect();
            let x_grupo = linha.area.x + crate::reflow::largura_texto(&prefixo, &formato) * escala;
            let ate_fim: String = caracteres[..i].iter().collect();
            let x_fim = linha.area.x + crate::reflow::largura_texto(&ate_fim, &formato) * escala;
            let sobrepoe = x_fim > campo.area.x + 4.0 && x_grupo < campo.area.direita() - 4.0;
            if sobrepoe {
                // Texto antes do branco só é valor se estiver
                // desenhado SOBRE o branco (cópia preenchida:
                // "Maria ____", o valor ocupa o começo do
                // branco e os underscores que sobram vêm
                // depois). Rótulo impresso ("Eu, ____,")
                // termina antes do branco começar — capturar
                // ele fazia a edição abrir já com o rótulo
                // copiado dentro da caixa (foto registrada).
                // Sem a escala da linha: na cópia preenchida
                // o texto fundido é mais largo que a linha
                // impressa e a escala comprimia as posições,
                // escondendo o valor sobre o branco ("19"
                // dentro dos parênteses). A métrica da fonte
                // no tamanho da linha posiciona o bastante,
                // com a folga de 4pt dos dois lados.
                let sobre_branco = |de: usize, ate: usize| {
                    let x_de = linha.area.x
                        + crate::reflow::largura_texto(
                            &caracteres[..de].iter().collect::<String>(),
                            &formato,
                        );
                    let x_ate = linha.area.x
                        + crate::reflow::largura_texto(
                            &caracteres[..ate].iter().collect::<String>(),
                            &formato,
                        );
                    x_ate > campo.area.x + 4.0 && x_de < campo.area.direita() - 4.0
                };
                let esquerda: String = caracteres[fim_anterior..inicio].iter().collect();
                if let Some(pos) = esquerda.rfind(['(', '[']) {
                    let dentro = esquerda[pos + 1..]
                        .trim()
                        .trim_matches(|c| matches!(c, ')' | ']' | ',' | '.' | ':' | ';'))
                        .trim();
                    let inicio_dentro = fim_anterior + esquerda[..=pos].chars().count();
                    if dentro.chars().any(|c| c.is_alphanumeric())
                        && sobre_branco(inicio_dentro, inicio)
                    {
                        return dentro.to_string();
                    }
                } else if fim_anterior == 0 {
                    // Valor fundido no começo da linha, antes
                    // do primeiro branco ("Maria ____"): sem
                    // ":" e sobre o branco é valor; "Eu, ____"
                    // é rótulo impresso e fica fora.
                    let esquerda = esquerda.trim();
                    if !esquerda.is_empty()
                        && !esquerda.ends_with(':')
                        && esquerda.chars().any(|c| c.is_alphabetic())
                        && sobre_branco(0, inicio)
                    {
                        return esquerda.to_string();
                    }
                }
                break;
            }
            fim_anterior = i;
        }
    }
    trecho
        .replace('_', " ")
        .trim()
        .trim_matches(|c| matches!(c, '(' | ')' | '[' | ']' | ',' | '.' | ':' | ';'))
        .trim()
        .to_string()
}

pub(super) fn reconhecer(
    campos: &mut [Campo],
    caixinhas: &mut [Caixinha],
    linhas: &[LinhaTexto],
    grupos: &[crate::conteudo::Grupo],
    largura_pagina: f64,
) {
    // Valor já desenhado dentro do campo (cópia preenchida
    // reaberta): volta como valor do campo, não como texto
    // solto — senão clicar no campo abre vazio e digitar
    // duplica por cima do valor que já estava lá.
    let areas_originais: Vec<Retangulo> = campos.iter().map(|c| c.area).collect();
    for campo in campos.iter_mut().filter(|c| c.texto.is_empty()) {
        let mut partes: Vec<String> = Vec::new();
        let mut contribuintes: Vec<usize> = Vec::new();
        let mut de_linha_impressa = false;
        for (indice_linha, linha) in linhas.iter().enumerate() {
            let centro_y = linha.area.y + linha.area.altura / 2.0;
            if centro_y < campo.area.y - 2.0 || centro_y > campo.area.baixo() + 2.0 {
                continue;
            }
            // Campo encolhe na detecção por causa do valor
            // à direita (limite vira o valor): a linha do
            // valor começa depois do campo detectado.
            if linha.area.direita() < campo.area.x + 4.0
                || linha.area.x > campo.area.direita() + 24.0
            {
                continue;
            }
            // Linha impressa com brancos ("____ ( ____ ),
            // telefone ____."): o valor, se houver, é só o
            // trecho sobre este branco. A linha inteira como
            // valor redesenhava rótulo/parêntese/traço por
            // cima do impresso e esticava o campo pela linha
            // toda (foto registrada).
            if linha.texto.contains("___") {
                let trecho = trecho_no_branco(linha, campo);
                if !trecho.is_empty()
                    && !trecho.eq_ignore_ascii_case(&campo.rotulo)
                    && trecho.chars().any(|c| c.is_alphanumeric())
                {
                    partes.push(trecho);
                    contribuintes.push(indice_linha);
                    de_linha_impressa = true;
                }
                continue;
            }
            let mut texto = linha.texto.trim().to_string();
            let mut do_rotulo = false;
            // Linha fundida "Nome: Maria": tira o rótulo.
            if let Some(pos) = texto.find(':') {
                let (antes, depois) = texto.split_at(pos + 1);
                if antes
                    .trim_end_matches(':')
                    .trim()
                    .eq_ignore_ascii_case(&campo.rotulo)
                    && linha.area.x < campo.area.x
                {
                    texto = depois.trim().to_string();
                    do_rotulo = true;
                }
            }
            if texto.is_empty()
                || texto.chars().all(|c| c == '_' || c == ' ')
                || texto.eq_ignore_ascii_case(&campo.rotulo)
                // Rótulo da outra coluna na mesma altura não
                // é valor deste campo.
                || (texto.ends_with(':') && texto.split_whitespace().count() <= 3)
                || texto.starts_with('[')
                || texto.starts_with('(')
            {
                continue;
            }
            if linha.area.x >= campo.area.x - 4.0 || do_rotulo || !partes.is_empty() {
                partes.push(texto);
                contribuintes.push(indice_linha);
            }
        }
        if !partes.is_empty() && !de_linha_impressa {
            // Campo começa onde o valor começa (linha
            // impressa), não colado no rótulo: mover o
            // campo descolava o valor da linha.
            let x_valor = contribuintes
                .iter()
                .map(|&i| &linhas[i])
                .filter(|l| {
                    let cy = l.area.y + l.area.altura / 2.0;
                    cy >= campo.area.y - 2.0
                        && cy <= campo.area.baixo() + 2.0
                        && l.area.x >= campo.area.x - 4.0
                        && !l.texto.trim().ends_with(':')
                })
                .map(|l| l.area.x)
                .fold(f64::MAX, f64::min);
            if x_valor < f64::MAX {
                campo.area.largura = (campo.area.direita() - x_valor).max(36.0);
                campo.area.x = x_valor;
            }
            // Campo volta ao tamanho útil (valor + folga).
            let direita_valor = contribuintes
                .iter()
                .map(|&i| &linhas[i])
                .filter(|l| {
                    let cy = l.area.y + l.area.altura / 2.0;
                    cy >= campo.area.y - 2.0 && cy <= campo.area.baixo() + 2.0
                })
                .map(|l| l.area.direita())
                .fold(campo.area.direita(), f64::max);
            // Folga sem invadir o branco vizinho na mesma
            // linha: campo relido largo demais cobria o
            // próximo campo da linha de telefone.
            let limite_vizinho = areas_originais
                .iter()
                .filter(|a| (a.y - campo.area.y).abs() < 8.0 && a.x > campo.area.x + 4.0)
                .map(|a| a.x - 4.0)
                .fold(largura_pagina - 40.0, f64::min);
            campo.area.largura = (direita_valor + 60.0 - campo.area.x)
                .min(limite_vizinho - campo.area.x)
                .max(campo.area.largura.min(limite_vizinho - campo.area.x));
        }
        if !partes.is_empty() {
            campo.texto = partes.join(" ");
            campo.texto_original = campo.texto.clone();
            campo.valor_no_fluxo = true;
        }
    }
    // Número desenhado dentro da caixinha (cópia numerada
    // reaberta): volta como texto da caixinha — sem isto
    // numerar/ordenar sumia ao reabrir.
    for caixa in caixinhas.iter_mut().filter(|c| c.texto.is_empty()) {
        let centro = (
            caixa.area.x + caixa.area.largura / 2.0,
            caixa.area.y + caixa.area.altura / 2.0,
        );
        for linha in linhas {
            let texto = linha.texto.trim();
            if texto.is_empty()
                || texto.chars().count() > 4
                || !texto.chars().all(|c| c.is_alphanumeric())
            {
                continue;
            }
            let cx = linha.area.x + linha.area.largura / 2.0;
            let cy = linha.area.y + linha.area.altura / 2.0;
            if (cx - centro.0).abs() <= caixa.area.largura.max(caixa.area.altura)
                && (cy - centro.1).abs() <= caixa.area.altura * 0.75
            {
                caixa.texto = texto.to_string();
                caixa.texto_original = texto.to_string();
                caixa.marcada = false;
                break;
            }
        }
    }
    // X desenhado dentro da caixinha (cópia marcada
    // reaberta): volta marcada, não desmarcada com X
    // fantasma que marcaria de novo por cima.
    for caixa in caixinhas.iter_mut().filter(|c| !c.marcada) {
        let centro = (
            caixa.area.x + caixa.area.largura / 2.0,
            caixa.area.y + caixa.area.altura / 2.0,
        );
        let (mut desce, mut sobe) = (false, false);
        for grupo in grupos.iter().filter(|g| g.tipo == Tipo::Caminho) {
            for seg in &grupo.segmentos {
                let (dx, dy) = (seg.x2 - seg.x1, seg.y2 - seg.y1);
                if dx.abs() < caixa.area.altura * 0.22 || dy.abs() < caixa.area.altura * 0.35 {
                    continue;
                }
                let meio = ((seg.x1 + seg.x2) / 2.0, (seg.y1 + seg.y2) / 2.0);
                if (meio.0 - centro.0).abs() > caixa.area.largura.max(caixa.area.altura)
                    || (meio.1 - centro.1).abs() > caixa.area.altura
                {
                    continue;
                }
                if dx * dy > 0.0 {
                    desce = true;
                } else {
                    sobe = true;
                }
            }
        }
        if desce && sobe {
            caixa.marcada = true;
            caixa.marcada_original = true;
        }
    }
}
