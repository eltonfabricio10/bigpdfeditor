//! Valor/X já desenhados na página (cópia preenchida
//! reaberta) voltam como campo/caixinha, não como texto
//! solto com campo vazio por cima.

#![allow(unused_imports)]
use super::*;
use crate::conteudo::Tipo;
use crate::modelo::{Caixinha, Campo, LinhaTexto};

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
    for campo in campos.iter_mut().filter(|c| c.texto.is_empty()) {
        let mut partes: Vec<String> = Vec::new();
        for linha in linhas {
            let centro_y = linha.area.y + linha.area.altura / 2.0;
            if centro_y < campo.area.y - 2.0 || centro_y > campo.area.baixo() + 2.0 {
                continue;
            }
            // Campo encolhe na detecção por causa do valor
            // à direita (limite vira o valor): a linha do
            // valor começa depois do campo detectado.
            if linha.area.direita() < campo.area.x + 4.0
                || linha.area.x > campo.area.direita() + 120.0
            {
                continue;
            }
            let mut texto = linha.texto.trim().to_string();
            let mut do_rotulo = false;
            // Linha fundida "Nome: Elton": tira o rótulo.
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
            }
        }
        if !partes.is_empty() {
            // Campo começa onde o valor começa (linha
            // impressa), não colado no rótulo: mover o
            // campo descolava o valor da linha.
            let x_valor = linhas
                .iter()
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
            let direita_valor = linhas
                .iter()
                .filter(|l| {
                    let cy = l.area.y + l.area.altura / 2.0;
                    cy >= campo.area.y - 2.0 && cy <= campo.area.baixo() + 2.0
                })
                .map(|l| l.area.direita())
                .fold(campo.area.direita(), f64::max);
            campo.area.largura = (direita_valor + 60.0 - campo.area.x)
                .min(largura_pagina - 40.0 - campo.area.x)
                .max(campo.area.largura);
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
