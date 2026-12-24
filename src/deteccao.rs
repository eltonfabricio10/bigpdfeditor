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

/// Caixinha de texto: (rótulo, já marcada, prefixo da marca,
/// vão interno em caracteres dentro do prefixo). Em "( )" o
/// vão é o espaço entre os parênteses: demarcação e X moram
/// ali, nunca cobrindo os parênteses.
fn eh_caixinha(texto: &str) -> Option<(&str, bool, &str, (usize, usize))> {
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
fn area_caixinha_texto(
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
    // Só parênteses limitam o X: colchete/marcador mantêm o
    // X grande de caneta. O vão livre inclui o respiro dos
    // glifos, não só o espaço entre eles.
    let largura_vao = if prefixo.starts_with('(') {
        (x1 - x0) + linha.tamanho * 0.18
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
fn caixinhas_na_linha(linha: &LinhaTexto, colada_ok: bool) -> Vec<(String, bool, Retangulo, f64)> {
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
fn rotulos_caixinha(linha: &LinhaTexto) -> Vec<(String, Retangulo)> {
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

/// Campos e caixinhas de uma página, já em ordem de Tab
/// (coluna esquerda inteira, depois a direita).
pub fn campos_e_caixinhas(
    pagina: usize,
    linhas: &[LinhaTexto],
    largura_pagina: f64,
    formato_padrao: Formatacao,
) -> (Vec<Campo>, Vec<Caixinha>) {
    campos_e_caixinhas_com_padroes(
        pagina,
        linhas,
        largura_pagina,
        formato_padrao,
        &MemoriaPadroes::default(),
    )
}

/// Igual, reaproveitando padrões aprendidos de outros arquivos.
pub fn campos_e_caixinhas_com_padroes(
    pagina: usize,
    linhas: &[LinhaTexto],
    largura_pagina: f64,
    formato_padrao: Formatacao,
    padroes: &MemoriaPadroes,
) -> (Vec<Campo>, Vec<Caixinha>) {
    let colunas = detectar_colunas(linhas, largura_pagina);
    let mut campos = Vec::new();
    let mut caixinhas = Vec::new();
    for (indice, linha) in linhas.iter().enumerate() {
        let texto = linha.texto.trim();
        if texto.is_empty() {
            continue;
        }
        let da_linha = caixinhas_na_linha(linha, padroes.conhece(Padrao::CaixinhaApertada));
        if !da_linha.is_empty() {
            for (rotulo, marcada, area, largura_vao) in da_linha {
                caixinhas.push(Caixinha {
                    pagina,
                    rotulo,
                    area,
                    marcada,
                    texto: String::new(),
                    largura_vao,
                });
            }
            continue;
        }
        // "Nome:" / "Endereço:" / "Telefone:" -> campo à direita do rótulo.
        let Some((rotulo, true)) = rotulo_valido(texto) else {
            continue;
        };
        // Linha larga de parágrafo terminando em ":" não é rótulo;
        // rótulo curto em formulário denso (linhas coladas) é.
        if rotulo.chars().count() > 40
            || (linha.area.largura > 220.0 && parte_de_paragrafo(linhas, indice))
        {
            continue;
        }
        let minha_coluna = colunas.as_ref().and_then(|c| c.indice_coluna(&linha.area));
        // Próxima linha da mesma coluna: caixinha logo abaixo é
        // título de grupo; parágrafo logo abaixo é título de
        // seção. Nenhum dos dois é campo.
        let proxima = linhas
            .iter()
            .filter(|l| !l.texto.trim().is_empty() && l.area.y > linha.area.y + 2.0)
            .filter(|l| match (&colunas, minha_coluna) {
                (Some(c), Some(minha)) => {
                    c.indice_coluna(&l.area) == Some(minha) || c.indice_coluna(&l.area).is_none()
                }
                _ => true,
            })
            .min_by(|a, b| a.area.y.total_cmp(&b.area.y));
        if let Some(proxima) = proxima {
            let gap = proxima.area.y - linha.area.baixo();
            if (-2.0..30.0).contains(&gap) {
                if eh_caixinha(proxima.texto.trim()).is_some() {
                    continue;
                }
                let cara_de_paragrafo = proxima.texto.split_whitespace().count() >= 6
                    && proxima.area.largura > 220.0_f64.max(linha.area.largura * 3.0)
                    && (proxima.area.x - linha.area.x).abs() < 24.0;
                if cara_de_paragrafo {
                    continue;
                }
            }
        }
        // Limite do campo: margem da página, calha (se o rótulo é
        // da esquerda) e qualquer texto na mesma altura à direita
        // (valor já preenchido, rótulo da outra coluna, caixinha
        // de opção na mesma linha).
        let x = linha.area.direita() + 6.0;
        let mut limite = largura_pagina - MARGEM_DIREITA;
        if let Some(c) = &colunas
            && let Some(indice) = c.indice_coluna(&linha.area)
            && let Some(limite_coluna) = c.limite_da_coluna(indice)
        {
            limite = limite.min(limite_coluna);
        }
        let mut opcao_na_linha = false;
        for outra in linhas {
            if outra.area.x < linha.area.direita() + 4.0 {
                continue;
            }
            let centro = outra.area.y + outra.area.altura / 2.0;
            let meu_centro = linha.area.y + linha.area.altura / 2.0;
            if (centro - meu_centro).abs() < linha.area.altura.max(10.0) * 0.75 {
                if eh_caixinha(outra.texto.trim()).is_some() {
                    opcao_na_linha = true;
                }
                limite = limite.min(outra.area.x - 8.0);
            }
        }
        if opcao_na_linha || limite - x < 36.0 {
            continue;
        }
        campos.push(Campo {
            pagina,
            pagina_original: pagina,
            rotulo,
            area: Retangulo::new(x, linha.area.y - 2.0, limite - x, linha.tamanho + 2.0),
            texto: String::new(),
            texto_original: String::new(),
            formato: Formatacao {
                tamanho: linha.tamanho.clamp(6.0, 72.0),
                ..formato_padrao.clone()
            },
            deslocamento: (0.0, 0.0),
        });
    }
    ordenar_por_coluna(&mut campos, colunas.as_ref(), |c| c.area);
    ordenar_por_coluna(&mut caixinhas, colunas.as_ref(), |c| c.area);
    (campos, caixinhas)
}

/// Linha de item de lista com marcador ("- item", "• item"):
/// cada item é uma unidade com o recuo dele. Juntar os itens
/// num bloco só achatava o recuo pra margem do cabeçalho ao
/// clicar pra editar — e juntava ou não conforme a largura da
/// linha mais longa, então duas listas iguais na mesma página
/// eram reconhecidas de jeitos diferentes.
fn eh_item_marcador(texto: &str) -> bool {
    let t = texto.trim_start();
    let mut chars = t.chars();
    match chars.next() {
        Some('-' | '–' | '—' | '•') => {
            matches!(chars.next(), Some(' ' | '\t' | '\u{00a0}'))
        }
        _ => false,
    }
}

/// Agrupa linhas vizinhas em blocos de parágrafo: mesma coluna,
/// espaçamento parecido, tamanho de fonte parecido. Com duas
/// colunas, cada lado agrupa sozinho e os blocos saem em ordem
/// de leitura (esquerda inteira, depois direita).
pub fn blocos(pagina: usize, linhas: &[LinhaTexto]) -> Vec<Bloco> {
    blocos_com_padroes(pagina, linhas, &MemoriaPadroes::default())
}

/// Igual, reaproveitando padrões aprendidos de outros arquivos.
pub fn blocos_com_padroes(
    pagina: usize,
    linhas: &[LinhaTexto],
    padroes: &MemoriaPadroes,
) -> Vec<Bloco> {
    // Sem largura da página aqui: estima pela direita do conteúdo.
    let largura_estimada = linhas
        .iter()
        .map(|l| l.area.direita())
        .fold(0.0f64, f64::max)
        + MARGEM_DIREITA;
    let colunas = detectar_colunas(linhas, largura_estimada);
    let uteis: Vec<&LinhaTexto> = linhas
        .iter()
        .filter(|l| !l.texto.trim().is_empty() && eh_caixinha(l.texto.trim()).is_none())
        .collect();
    // Faixas abrangentes (título/parágrafo de largura total)
    // impedem juntar parágrafo de um lado através delas.
    let abrangentes: Vec<Retangulo> = match &colunas {
        Some(c) => uteis
            .iter()
            .map(|l| l.area)
            .filter(|a| c.coluna(a) == Coluna::Abrangente)
            .collect(),
        None => Vec::new(),
    };

    let total_colunas = colunas.as_ref().map(|c| c.inicios.len()).unwrap_or(1);
    let mut resultado: Vec<Bloco> = Vec::new();
    // (x da 1ª linha, menor x, maior direita, nº linhas,
    // margens (x, direita) de cada linha pro justificado)
    type MetaBloco = (f64, f64, f64, usize, Vec<(f64, f64)>);
    let mut metas: Vec<MetaBloco> = Vec::new();
    // Um lado por coluna; o último lado é o dos abrangentes.
    for indice in 0..=total_colunas {
        let mut do_lado: Vec<&LinhaTexto> = uteis
            .iter()
            .copied()
            .filter(|l| match &colunas {
                Some(c) => {
                    c.indice_coluna(&l.area) == Some(indice)
                        || (indice == total_colunas && c.indice_coluna(&l.area).is_none())
                }
                None => indice == 0,
            })
            .collect();
        do_lado.sort_by(|a, b| {
            a.area
                .y
                .total_cmp(&b.area.y)
                .then(a.area.x.total_cmp(&b.area.x))
        });
        // Último bloco aberto deste lado (não o último da lista:
        // é isso que misturava as colunas), com quantas linhas ele
        // já tem (recuo de primeira linha só vale na segunda).
        let mut aberto: Option<(usize, usize)> = None;
        let mut ultima_linha: Option<&LinhaTexto> = None;
        for linha in do_lado {
            let junta = aberto
                .and_then(|(i, n)| resultado.get(i).map(|b| (b, n)))
                .map(|(b, n_linhas)| {
                    let gap = linha.area.y - b.area.baixo();
                    let separador_entre = abrangentes
                        .iter()
                        .any(|a| a.y >= b.area.baixo() - 2.0 && a.baixo() <= linha.area.y + 2.0);
                    // Alinhado, ou segunda linha voltando do recuo
                    // da primeira (parágrafo recuado).
                    let alinhado = (linha.area.x - b.area.x).abs() < 24.0
                        || (n_linhas == 1
                            && linha.area.x < b.area.x
                            && b.area.x - linha.area.x <= 48.0
                            && (linha.area.direita() - b.area.direita()).abs() <= 64.0);
                    // Célula de tabela (linha curta sobre linha
                    // curta) não junta: cada célula é unidade.
                    // Mas parágrafo em coluna estreita (três
                    // colunas) também é "curto" na página e
                    // enche a coluna dele: esse junta.
                    let enche_coluna = colunas
                        .as_ref()
                        .and_then(|c| c.indice_coluna(&linha.area).map(|i| (c, i)))
                        .map(|(c, i)| {
                            let inicio = c.inicios[i];
                            let fim = c
                                .inicios
                                .get(i + 1)
                                .copied()
                                .unwrap_or(largura_estimada - MARGEM_DIREITA);
                            linha.area.largura > (fim - inicio) * 0.6
                        })
                        .unwrap_or(false);
                    let celula = !enche_coluna
                        && linha.area.largura < largura_estimada * 0.35
                        && b.area.largura < largura_estimada * 0.35
                        && ultima_linha
                            .map(|l| l.area.largura < largura_estimada * 0.35)
                            .unwrap_or(false);
                    // Item de lista com marcador nunca gruda no
                    // bloco anterior (cabeçalho ou item de cima):
                    // abre bloco próprio, no recuo dele. A linha
                    // de continuação do item (sem marcador) é
                    // que junta nele.
                    !eh_item_marcador(&linha.texto)
                        && !celula
                        && gap >= -2.0
                        // Caixa do trecho é só a tinta (x-height):
                        // entrelinha de 1,5 corpo vira vão de
                        // ~0,75 corpo entre caixas. Título logo
                        // acima do parágrafo tem vão maior que
                        // isso e não pode grudar no bloco.
                        && gap < linha.tamanho * 0.95
                        && alinhado
                        && (linha.tamanho - b.formato.tamanho).abs() < 1.5
                        && !separador_entre
                });
            if junta == Some(true) {
                let (indice, n_linhas) = aberto.unwrap();
                aberto = Some((indice, n_linhas + 1));
                // Quebra de verdade: linha anterior terminou
                // antes da margem (item de lista, linha curta)
                // ou a nova começa item numerado/marcador.
                // Isso é Enter, não espaço — abrir pra editar
                // mantém cada item na sua linha.
                // Curta em relação à largura do próprio bloco,
                // não à margem da página: parágrafo que não
                // enche a folha quebrava cada linha com Enter
                // e a frase vinha picada ao clicar.
                let direita_bloco = metas.get(indice).map(|m| m.2).unwrap_or(0.0);
                let anterior_curta = ultima_linha
                    .map(|l| l.area.direita() < direita_bloco - l.tamanho * 4.0)
                    .unwrap_or(false);
                let novo_item = {
                    let t = linha.texto.trim_start();
                    let digitos: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
                    let numerado =
                        !digitos.is_empty() && t[digitos.len()..].starts_with(['.', ')']) && {
                            // "1. item" sempre; "1.item" só com o
                            // padrão de lista já aprendido, pra
                            // "1.5 kg" não virar item.
                            let depois = &t[digitos.len() + 1..];
                            depois.starts_with([' ', '\t'])
                                || (padroes.conhece(Padrao::ListaNumerada)
                                    && depois.chars().next().is_some_and(|c| c.is_alphabetic()))
                        };
                    numerado || t.starts_with(['•', '-', '–'])
                };
                let b = &mut resultado[indice];
                if anterior_curta || novo_item {
                    if !b.texto_original.ends_with('\n') {
                        b.texto_original.push('\n');
                    }
                } else if !b.texto_original.ends_with(' ') {
                    b.texto_original.push(' ');
                }
                b.texto_original.push_str(linha.texto.trim());
                b.texto = b.texto_original.clone();
                if linha.area.x < b.area.x {
                    b.area.largura += b.area.x - linha.area.x;
                    b.area.x = linha.area.x;
                }
                b.area.largura = b.area.largura.max(linha.area.direita() - b.area.x);
                b.area.altura = linha.area.baixo() - b.area.y;
                if let Some(meta) = metas.get_mut(indice) {
                    meta.1 = meta.1.min(linha.area.x);
                    meta.2 = meta.2.max(linha.area.direita());
                    meta.3 += 1;
                    meta.4.push((linha.area.x, linha.area.direita()));
                }
            } else {
                let formato = Formatacao {
                    tamanho: linha.tamanho,
                    cor: crate::modelo::Cor::PRETO,
                    ..Formatacao::default()
                };
                resultado.push(Bloco {
                    pagina,
                    pagina_original: pagina,
                    area: linha.area,
                    texto_original: linha.texto.trim().to_string(),
                    texto: linha.texto.trim().to_string(),
                    formato: formato.clone(),
                    formato_original: formato,
                    fonte_original: None,
                    fonte_recurso: None,
                    trechos: Vec::new(),
                    trechos_originais: Vec::new(),
                    deslocamento: (0.0, 0.0),
                    largura_extra: 0.0,
                });
                metas.push((
                    linha.area.x,
                    linha.area.x,
                    linha.area.direita(),
                    1,
                    vec![(linha.area.x, linha.area.direita())],
                ));
                aberto = Some((resultado.len() - 1, 1));
            }
            ultima_linha = Some(linha);
        }
    }
    // Recuo e alinhamento reais do parágrafo: abrir pra
    // editar não perde nenhum dos dois.
    for (bloco, meta) in resultado.iter_mut().zip(metas.iter()) {
        if meta.3 > 1 && meta.0 - meta.1 > 8.0 {
            bloco.formato.recuo_primeira_linha = meta.0 - meta.1;
        }
        // Item de lista: o recuo dele é a posição, não
        // alinhamento — heurística de centro/direita deslocava
        // o item ao abrir pra editar.
        // Justificado: linhas (menos a última) encostam na
        // mesma margem direita e esquerda — abrir pra editar
        // mantinha esquerda e o parágrafo desjustificava.
        let justificado = meta.4.len() >= 3 && {
            let corpo = &meta.4[..meta.4.len() - 1];
            let direita = corpo.iter().map(|l| l.1).fold(f64::MIN, f64::max);
            let esquerda = corpo.iter().skip(1).map(|l| l.0).fold(f64::MAX, f64::min);
            direita - meta.1 > 200.0
                && corpo.iter().all(|l| direita - l.1 <= 2.5)
                && corpo.iter().skip(1).all(|l| l.0 - esquerda <= 2.5)
        };
        let centro = (meta.1 + meta.2) / 2.0;
        if justificado && !eh_item_marcador(&bloco.texto_original) {
            bloco.formato.alinhamento = crate::modelo::Alinhamento::Justificado;
        } else if eh_item_marcador(&bloco.texto_original) {
            bloco.formato.alinhamento = crate::modelo::Alinhamento::Esquerda;
        } else if meta.1 > largura_estimada * 0.45 {
            bloco.formato.alinhamento = crate::modelo::Alinhamento::Direita;
        } else if (centro - largura_estimada / 2.0).abs() < largura_estimada * 0.08
            && meta.1 > largura_estimada * 0.18
        {
            bloco.formato.alinhamento = crate::modelo::Alinhamento::Centro;
        }
        bloco.formato_original = bloco.formato.clone();
    }
    // Linha que começa com caixinha ficou fora dos blocos
    // (senão editar arrastava a caixinha junto), mas o rótulo
    // depois dela é texto editável como qualquer outro:
    // "[x] Hidráulica" — clicar em Hidráulica abre editar,
    // clicar na caixinha marca.
    for linha in linhas
        .iter()
        .filter(|l| eh_caixinha(l.texto.trim()).is_some())
    {
        for (rotulo, area) in rotulos_caixinha(linha) {
            let formato = Formatacao {
                tamanho: linha.tamanho,
                cor: crate::modelo::Cor::PRETO,
                ..Formatacao::default()
            };
            resultado.push(Bloco {
                pagina,
                pagina_original: pagina,
                area,
                texto_original: rotulo.clone(),
                texto: rotulo,
                formato: formato.clone(),
                formato_original: formato,
                fonte_original: None,
                fonte_recurso: None,
                trechos: Vec::new(),
                trechos_originais: Vec::new(),
                deslocamento: (0.0, 0.0),
                largura_extra: 0.0,
            });
        }
    }
    ordenar_por_coluna(&mut resultado, colunas.as_ref(), |b| b.area);
    resultado
}

/// Padrões que esta página confirma por repetição: três ou
/// mais "()" apertados, ou três ou mais itens numerados com
/// espaço. Só o tipo do padrão sai daqui — nenhum texto.
pub fn padroes_confirmados(linhas: &[LinhaTexto]) -> Vec<Padrao> {
    let mut apertadas = 0usize;
    let mut numerados = 0usize;
    for linha in linhas {
        let texto = linha.texto.trim();
        apertadas += texto.matches("()").count() + texto.matches("[]").count();
        let digitos: String = texto.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digitos.is_empty()
            && texto[digitos.len()..].starts_with(['.', ')'])
            && texto[digitos.len() + 1..].starts_with([' ', '\t'])
        {
            numerados += 1;
        }
    }
    let mut confirmados = Vec::new();
    if apertadas >= 3 {
        confirmados.push(Padrao::CaixinhaApertada);
    }
    if numerados >= 3 {
        confirmados.push(Padrao::ListaNumerada);
    }
    confirmados
}
