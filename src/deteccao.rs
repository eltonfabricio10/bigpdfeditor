//! Detecção a partir das linhas de texto extraídas do PDF:
//! campos de preencher (rótulo: ___), caixinhas (☐ opção) e
//! blocos de parágrafo pro modo Editar.
//!
//! Duas colunas: a calha central é achada por histograma de
//! intervalos vazios (faixa vertical sem texto, com linhas dos
//! dois lados começando alinhadas e se sobrepondo em y). Com
//! calha, rótulo só associa dentro da própria coluna, bloco de
//! parágrafo não mistura lados e a ordem de Tab é coluna
//! esquerda de cima a baixo, depois a direita. Elemento que
//! atravessa a página (título, observações) separa faixas: o que
//! está acima dele vem antes, o que está abaixo, depois.
//!
//! Confiança: rótulo com ":" curto e alinhado é sinal forte;
//! título de seção seguido de parágrafo, rótulo já preenchido
//! (texto à direita na mesma linha) e frase comum não viram
//! campo. Onde não detectar, o usuário clica na folha e cria.

use crate::memoria_padroes::{MemoriaPadroes, Padrao};

use crate::modelo::{Bloco, Caixinha, Campo, Formatacao, LinhaTexto, Retangulo};

const MARGEM_DIREITA: f64 = 36.0;

/// Em que lado da calha um elemento está.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coluna {
    Esquerda,
    Direita,
    /// Atravessa a calha (título, campo de largura total).
    Abrangente,
}

/// Calhas detectadas entre colunas de texto (duas ou mais).
#[derive(Clone, Debug, PartialEq)]
pub struct Colunas {
    /// Intervalo vertical vazio achado no histograma. Em ficha só
    /// de rótulos ele é mais largo que a calha visual (rótulo é
    /// curto); quem manda na associação é `inicio_direita`.
    pub calha: (f64, f64),
    /// x onde as linhas da coluna esquerda costumam começar.
    pub inicio_esquerda: f64,
    /// x onde as linhas da coluna direita costumam começar.
    pub inicio_direita: f64,
    /// Começo de cada coluna, da esquerda pra direita
    /// (`inicio_esquerda` e `inicio_direita` são os dois primeiros).
    pub inicios: Vec<f64>,
}

impl Colunas {
    /// Índice da coluna do elemento, ou `None` se ele atravessa
    /// uma calha (abrangente).
    pub fn indice_coluna(&self, area: &Retangulo) -> Option<usize> {
        let atravessa = self.inicios[1..]
            .iter()
            .any(|inicio| area.x < inicio - 48.0 && area.direita() > inicio + 48.0);
        if atravessa {
            return None;
        }
        // Célula pode começar um pouco antes do cabeçalho da
        // coluna (cabeçalho recuado dentro da célula).
        let indice = self
            .inicios
            .iter()
            .rposition(|inicio| {
                area.x >= inicio - 18.0
                    || (area.x >= inicio - 28.0 && area.direita() > inicio + 60.0)
            })
            .unwrap_or(0);
        Some(indice)
    }

    pub fn coluna(&self, area: &Retangulo) -> Coluna {
        match self.indice_coluna(area) {
            None => Coluna::Abrangente,
            Some(0) => Coluna::Esquerda,
            Some(_) => Coluna::Direita,
        }
    }

    /// Até onde um campo da coluna esquerda pode ir sem invadir
    /// o texto da coluna direita.
    pub fn limite_esquerda(&self) -> f64 {
        self.inicio_direita - 12.0
    }

    /// Até onde um campo desta coluna pode ir (antes da próxima).
    pub fn limite_da_coluna(&self, indice: usize) -> Option<f64> {
        self.inicios.get(indice + 1).map(|inicio| inicio - 12.0)
    }
}

/// Maior agrupamento de começos de linha alinhados (janela de
/// 14pt): devolve (quantidade, menor x do agrupamento).
fn agrupamento_de_comecos(areas: &[Retangulo], preferir_maior: bool) -> (usize, f64) {
    let mut melhor = (0usize, 0.0f64);
    for area in areas {
        let dentro: Vec<f64> = areas
            .iter()
            .map(|a| a.x)
            .filter(|x| *x >= area.x - 2.0 && *x <= area.x + 14.0)
            .collect();
        let inicio = dentro.iter().copied().fold(f64::MAX, f64::min);
        // Empate: do lado esquerdo vale o agrupamento mais perto
        // da calha (maior x); do direito, o mais perto (menor x).
        // É o que separa a 2ª da 3ª coluna.
        let empate_melhor = dentro.len() == melhor.0
            && ((preferir_maior && inicio > melhor.1) || (!preferir_maior && inicio < melhor.1));
        if dentro.len() > melhor.0 || empate_melhor {
            melhor = (dentro.len(), inicio);
        }
    }
    melhor
}

/// Acha a calha entre duas colunas, se houver evidência bastante:
/// faixa vertical vazia perto do centro (18pt, ou 12pt com
/// evidência forte: 3+ pares na mesma altura e começos alinhados
/// dos dois lados), linhas dos dois lados (2+ alinhadas, ou 1 só
/// de um lado com 4+ alinhadas do outro e par na mesma altura —
/// coluna pequena de verdade), lados se sobrepondo em y e (6+
/// linhas no total ou 2+ pares na mesma altura). Coluna direita
/// estreita (começo até 85% da página) entra com 3+ começos
/// alinhados dela. Sem isso, é coluna única — não inventa divisão.
pub fn detectar_colunas(linhas: &[LinhaTexto], largura_pagina: f64) -> Option<Colunas> {
    let areas: Vec<Retangulo> = linhas.iter().map(|l| l.area).collect();
    detectar_colunas_areas(&areas, largura_pagina)
}

pub(crate) fn detectar_colunas_areas(areas: &[Retangulo], largura_pagina: f64) -> Option<Colunas> {
    if largura_pagina < 200.0 {
        return None;
    }
    // Linha larga demais atravessa a calha (título, parágrafo de
    // coluna única): não vota no histograma. Linha curta demais
    // é ruído (número de página no meio da calha).
    let elegiveis: Vec<Retangulo> = areas
        .iter()
        .copied()
        .filter(|a| a.largura >= 20.0 && a.largura <= largura_pagina * 0.46 && a.altura <= 36.0)
        .collect();
    if elegiveis.len() < 4 {
        return None;
    }
    // Histograma de intervalos: mescla os intervalos ocupados e
    // olha os vazios entre eles.
    let mut intervalos: Vec<(f64, f64)> = elegiveis.iter().map(|a| (a.x, a.direita())).collect();
    intervalos.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut mesclados: Vec<(f64, f64)> = Vec::new();
    for intervalo in intervalos {
        match mesclados.last_mut() {
            Some(ultimo) if intervalo.0 <= ultimo.1 + 2.0 => {
                ultimo.1 = ultimo.1.max(intervalo.1);
            }
            _ => mesclados.push(intervalo),
        }
    }

    let mut candidatas: Vec<(f64, (f64, f64), f64, f64)> = Vec::new();
    for par in mesclados.windows(2) {
        let calha = (par[0].1, par[1].0);
        let largura_calha = calha.1 - calha.0;
        let centro = (calha.0 + calha.1) / 2.0;
        if largura_calha < 12.0 || centro < largura_pagina * 0.20 || centro > largura_pagina * 0.85
        {
            continue;
        }
        let esquerda: Vec<Retangulo> = elegiveis
            .iter()
            .copied()
            .filter(|a| a.direita() <= calha.0 + 2.0)
            .collect();
        let direita: Vec<Retangulo> = elegiveis
            .iter()
            .copied()
            .filter(|a| a.x >= calha.1 - 2.0)
            .collect();
        if esquerda.is_empty() || direita.is_empty() {
            continue;
        }
        let (grupo_esq, inicio_esquerda) = agrupamento_de_comecos(&esquerda, true);
        let (grupo_dir, inicio_direita) = agrupamento_de_comecos(&direita, false);
        let alinhado =
            |grupo: usize, total: usize| grupo >= 2 && (grupo >= 3 || grupo * 2 >= total);
        // Coluna pequena: 1 linha de um lado só vale com o outro
        // lado forte (4+ alinhadas) — o par na mesma altura é
        // conferido abaixo.
        let coluna_pequena =
            (esquerda.len() == 1 && grupo_dir >= 4) || (direita.len() == 1 && grupo_esq >= 4);
        if !coluna_pequena
            && (!alinhado(grupo_esq, esquerda.len()) || !alinhado(grupo_dir, direita.len()))
        {
            continue;
        }
        if inicio_esquerda > largura_pagina * 0.62
            || inicio_direita < largura_pagina * 0.25
            || inicio_direita - inicio_esquerda < 60.0
        {
            continue;
        }
        // Direita estreita (ex.: coluna de datas): só com 3+
        // começos alinhados dela, senão é valor solto à direita.
        if inicio_direita > largura_pagina * 0.78 && grupo_dir < 3 {
            continue;
        }
        // Os lados precisam coexistir na mesma faixa vertical;
        // bloco em cima e outro embaixo não é duas colunas.
        let faixa = |lado: &[Retangulo]| {
            (
                lado.iter().map(|a| a.y).fold(f64::MAX, f64::min),
                lado.iter().map(|a| a.baixo()).fold(f64::MIN, f64::max),
            )
        };
        let (topo_esq, baixo_esq) = faixa(&esquerda);
        let (topo_dir, baixo_dir) = faixa(&direita);
        let sobreposicao = baixo_esq.min(baixo_dir) - topo_esq.max(topo_dir);
        if sobreposicao < 18.0 && !coluna_pequena {
            continue;
        }
        let pares_mesma_altura = esquerda
            .iter()
            .filter(|e| direita.iter().any(|d| (d.y - e.y).abs() <= 8.0))
            .count();
        if esquerda.len() + direita.len() < 6 && pares_mesma_altura < 2 && !coluna_pequena {
            continue;
        }
        // Coluna pequena não é fileira de caixinhas: na altura da
        // linha única só pode haver ela e o par do outro lado.
        if coluna_pequena {
            let y_unica = if esquerda.len() == 1 {
                esquerda[0].y
            } else {
                direita[0].y
            };
            let na_altura = elegiveis
                .iter()
                .filter(|a| (a.y - y_unica).abs() <= 8.0)
                .count();
            if na_altura != 2 || pares_mesma_altura < 1 {
                continue;
            }
        }
        // Calha estreita (12-18pt) e coluna pequena pedem prova
        // a mais: pares na mesma altura.
        if largura_calha < 18.0 && !(pares_mesma_altura >= 3 && grupo_esq >= 3 && grupo_dir >= 3) {
            continue;
        }
        if coluna_pequena && (pares_mesma_altura < 1 || largura_calha < 18.0) {
            continue;
        }
        // Calha larga vale até um teto; perto do centro e com
        // começos alinhados dos dois lados vale mais. Isso evita
        // confundir o vão rótulo→valor com a calha de verdade.
        let pontos = largura_calha.min(48.0) - (centro - largura_pagina / 2.0).abs() * 0.15
            + grupo_esq.min(grupo_dir) as f64 * 4.0;
        candidatas.push((pontos, calha, inicio_esquerda, inicio_direita));
    }
    // Aceita as calhas mais confiantes que não brigam entre si:
    // duas colunas é o caso comum, três também sai daqui.
    candidatas.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut aceitas: Vec<((f64, f64), f64, f64)> = Vec::new();
    for (_, calha, inicio_antes, inicio_depois) in candidatas {
        let briga = aceitas.iter().any(|(_, antes, depois)| {
            (inicio_depois - depois).abs() <= 80.0
                || (inicio_antes < depois - 18.0 && inicio_depois > antes + 18.0)
        });
        if !briga {
            aceitas.push((calha, inicio_antes, inicio_depois));
        }
    }
    aceitas.sort_by(|a, b| a.2.total_cmp(&b.2));
    let (calha, inicio_esquerda, inicio_direita) = *aceitas.first()?;
    if inicio_esquerda > largura_pagina * 0.35 {
        return None;
    }
    let mut inicios = vec![inicio_esquerda];
    inicios.extend(aceitas.iter().map(|(_, _, depois)| *depois));
    Some(Colunas {
        calha,
        inicio_esquerda,
        inicio_direita,
        inicios,
    })
}

/// Ordena pra leitura/Tab: sem colunas, cima→baixo; com colunas,
/// esquerda de cima a baixo e depois direita, respeitando
/// faixas separadas por elemento abrangente e o trecho em que
/// só uma coluna existe (acima/abaixo da outra).
pub(crate) fn ordenar_por_coluna<T>(
    itens: &mut [T],
    colunas: Option<&Colunas>,
    area: impl Fn(&T) -> Retangulo,
) {
    let Some(colunas) = colunas else {
        itens.sort_by(|a, b| {
            let (a, b) = (area(a), area(b));
            a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
        });
        return;
    };
    let areas: Vec<Retangulo> = itens.iter().map(&area).collect();
    let esquerda: Vec<Retangulo> = areas
        .iter()
        .copied()
        .filter(|a| colunas.indice_coluna(a) == Some(0))
        .collect();
    let direita: Vec<Retangulo> = areas
        .iter()
        .copied()
        .filter(|a| matches!(colunas.indice_coluna(a), Some(i) if i > 0))
        .collect();
    if esquerda.is_empty() || direita.is_empty() {
        itens.sort_by(|a, b| {
            let (a, b) = (area(a), area(b));
            a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
        });
        return;
    }
    let inicio_banda = esquerda
        .iter()
        .map(|a| a.y)
        .fold(f64::MAX, f64::min)
        .max(direita.iter().map(|a| a.y).fold(f64::MAX, f64::min));
    let fim_banda = esquerda
        .iter()
        .map(|a| a.baixo())
        .fold(f64::MIN, f64::max)
        .min(direita.iter().map(|a| a.baixo()).fold(f64::MIN, f64::max));
    // Elemento abrangente largo separa a página em trechos:
    // colunas acima dele, ele, colunas abaixo dele.
    let separadores: Vec<f64> = areas
        .iter()
        .filter(|a| {
            colunas.coluna(a) == Coluna::Abrangente
                && a.largura > (colunas.inicio_direita - colunas.inicio_esquerda) * 1.2
        })
        .map(|a| a.y + a.altura / 2.0)
        .collect();
    let chave = |a: Retangulo| {
        let centro_y = a.y + a.altura / 2.0;
        let trecho = separadores.iter().filter(|s| **s < a.y - 2.0).count();
        let faixa = if centro_y < inicio_banda {
            0
        } else if centro_y > fim_banda {
            2
        } else {
            1
        };
        let coluna = if faixa == 1 {
            colunas.indice_coluna(&a).unwrap_or(colunas.inicios.len())
        } else {
            0
        };
        (trecho, faixa, coluna)
    };
    itens.sort_by(|a, b| {
        let (a, b) = (area(a), area(b));
        chave(a)
            .cmp(&chave(b))
            .then(a.y.total_cmp(&b.y))
            .then(a.x.total_cmp(&b.x))
    });
}

mod caixinhas;
pub(crate) use caixinhas::*;
mod campos_blocos;
pub use campos_blocos::*;
