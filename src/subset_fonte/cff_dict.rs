//! Parte de `subset_fonte.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

// ---------------------------------------------------------------------
// Subset CFF (Type2).

/// Bias de sub-rotina conforme a quantidade (spec CFF).
pub(super) fn bias_subr(total: usize) -> i64 {
    if total < 1240 {
        107
    } else if total < 33900 {
        1131
    } else {
        32768
    }
}

/// INDEX do CFF: devolve as entradas e o tamanho total ocupado.
pub(super) fn ler_index(dados: &[u8], pos: usize) -> Option<(Vec<&[u8]>, usize)> {
    let total = u16be(dados, pos)? as usize;
    if total == 0 {
        return Some((Vec::new(), 2));
    }
    let tamanho_offset = *dados.get(pos + 2)? as usize;
    if !(1..=4).contains(&tamanho_offset) {
        return None;
    }
    let mut offsets = Vec::with_capacity(total + 1);
    for i in 0..=total {
        let inicio = pos + 3 + i * tamanho_offset;
        let fatia = dados.get(inicio..inicio + tamanho_offset)?;
        offsets.push(fatia.iter().fold(0usize, |a, b| (a << 8) | *b as usize));
    }
    let base = pos + 3 + (total + 1) * tamanho_offset;
    let mut entradas = Vec::with_capacity(total);
    for i in 0..total {
        if offsets[i] == 0 || offsets[i + 1] < offsets[i] {
            return None;
        }
        entradas.push(dados.get(base + offsets[i] - 1..base + offsets[i + 1] - 1)?);
    }
    Some((entradas, base - pos + offsets[total] - 1))
}

pub(super) fn montar_index(entradas: &[&[u8]]) -> Vec<u8> {
    let mut saida = Vec::new();
    por_u16(&mut saida, entradas.len() as u16);
    if entradas.is_empty() {
        return saida;
    }
    let total_dados: usize = entradas.iter().map(|e| e.len()).sum();
    let tamanho_offset = if total_dados < 0xFF {
        1
    } else if total_dados < 0xFFFF {
        2
    } else if total_dados < 0xFF_FFFF {
        3
    } else {
        4
    };
    saida.push(tamanho_offset as u8);
    let mut offset = 1usize;
    for entrada in entradas {
        saida.extend_from_slice(&offset.to_be_bytes()[8 - tamanho_offset..]);
        offset += entrada.len();
    }
    saida.extend_from_slice(&offset.to_be_bytes()[8 - tamanho_offset..]);
    for entrada in entradas {
        saida.extend_from_slice(entrada);
    }
    saida
}

#[derive(Clone, Debug)]
pub(super) struct Operando {
    pub(super) bruto: Vec<u8>,
    pub(super) inteiro: Option<i64>,
}

#[derive(Clone, Debug)]
pub(super) struct EntradaDict {
    pub(super) operandos: Vec<Operando>,
    /// (operador, segundo byte se escape 12)
    pub(super) op: (u8, Option<u8>),
}

pub(super) fn inteiro_dict(valor: i64) -> Operando {
    // Sempre 5 bytes (operador 29): tamanho estável pra layout.
    let mut bruto = vec![29u8];
    bruto.extend_from_slice(&(valor as i32).to_be_bytes());
    Operando {
        bruto,
        inteiro: Some(valor),
    }
}

pub(super) fn ler_dict(dados: &[u8]) -> Option<Vec<EntradaDict>> {
    let mut entradas = Vec::new();
    let mut operandos: Vec<Operando> = Vec::new();
    let mut i = 0usize;
    while i < dados.len() {
        let b = dados[i];
        match b {
            28 => {
                let valor = i16be(dados, i + 1)? as i64;
                operandos.push(Operando {
                    bruto: dados[i..i + 3].to_vec(),
                    inteiro: Some(valor),
                });
                i += 3;
            }
            29 => {
                let valor = u32be(dados, i + 1)? as i32 as i64;
                operandos.push(Operando {
                    bruto: dados[i..i + 5].to_vec(),
                    inteiro: Some(valor),
                });
                i += 5;
            }
            30 => {
                // Real em nibbles, termina em 0xF.
                let inicio = i;
                i += 1;
                loop {
                    let byte = *dados.get(i)?;
                    i += 1;
                    if byte & 0x0F == 0x0F || byte >> 4 == 0x0F {
                        break;
                    }
                }
                operandos.push(Operando {
                    bruto: dados[inicio..i].to_vec(),
                    inteiro: None,
                });
            }
            32..=246 => {
                operandos.push(Operando {
                    bruto: vec![b],
                    inteiro: Some(b as i64 - 139),
                });
                i += 1;
            }
            247..=250 => {
                let valor = (b as i64 - 247) * 256 + *dados.get(i + 1)? as i64 + 108;
                operandos.push(Operando {
                    bruto: dados[i..i + 2].to_vec(),
                    inteiro: Some(valor),
                });
                i += 2;
            }
            251..=254 => {
                let valor = -(b as i64 - 251) * 256 - *dados.get(i + 1)? as i64 - 108;
                operandos.push(Operando {
                    bruto: dados[i..i + 2].to_vec(),
                    inteiro: Some(valor),
                });
                i += 2;
            }
            12 => {
                let segundo = *dados.get(i + 1)?;
                entradas.push(EntradaDict {
                    operandos: std::mem::take(&mut operandos),
                    op: (12, Some(segundo)),
                });
                i += 2;
            }
            0..=21 => {
                entradas.push(EntradaDict {
                    operandos: std::mem::take(&mut operandos),
                    op: (b, None),
                });
                i += 1;
            }
            _ => return None,
        }
    }
    if operandos.is_empty() {
        Some(entradas)
    } else {
        None
    }
}

pub(super) fn montar_dict(entradas: &[EntradaDict]) -> Vec<u8> {
    let mut saida = Vec::new();
    for entrada in entradas {
        for operando in &entrada.operandos {
            saida.extend_from_slice(&operando.bruto);
        }
        saida.push(entrada.op.0);
        if let Some(segundo) = entrada.op.1 {
            saida.push(segundo);
        }
    }
    saida
}

pub(super) fn entrada(dict: &[EntradaDict], op: (u8, Option<u8>)) -> Option<&EntradaDict> {
    dict.iter().find(|e| e.op == op)
}

pub(super) fn inteiro_de(entrada: &EntradaDict, indice: usize) -> Option<i64> {
    entrada.operandos.get(indice)?.inteiro
}

/// Troca de operando de callsubr/callgsubr num CharString:
/// (início, fim, é_global, índice antigo da sub-rotina).
pub(super) type TrocaSubr = (usize, usize, bool, usize);

pub(super) fn codificar_numero_charstring(valor: i64) -> Vec<u8> {
    if (-107..=107).contains(&valor) {
        vec![(valor + 139) as u8]
    } else if (108..=1131).contains(&valor) {
        let v = valor - 108;
        vec![(247 + v / 256) as u8, (v % 256) as u8]
    } else if (-1131..=-108).contains(&valor) {
        let v = -valor - 108;
        vec![(251 + v / 256) as u8, (v % 256) as u8]
    } else {
        let mut saida = vec![28u8];
        saida.extend_from_slice(&(valor as i16).to_be_bytes());
        saida
    }
}

/// Aplica as trocas de índice de sub-rotina num CharString.
pub(super) fn aplicar_trocas(
    charstring: &[u8],
    trocas: &[TrocaSubr],
    mapa_local: &HashMap<usize, usize>,
    mapa_global: &HashMap<usize, usize>,
    bias_local_novo: i64,
    bias_global_novo: i64,
) -> Result<Vec<u8>, String> {
    let mut saida = Vec::with_capacity(charstring.len());
    let mut pos = 0usize;
    for (inicio, fim, global, antigo) in trocas {
        let (mapa, bias) = if *global {
            (mapa_global, bias_global_novo)
        } else {
            (mapa_local, bias_local_novo)
        };
        let novo = mapa.get(antigo).ok_or("sub-rotina chamada não mapeada")?;
        saida.extend_from_slice(&charstring[pos..*inicio]);
        saida.extend_from_slice(&codificar_numero_charstring(*novo as i64 - bias));
        pos = *fim;
    }
    saida.extend_from_slice(&charstring[pos..]);
    Ok(saida)
}

/// Executor abstrato de CharString Type2 pro subset CFF.
///
/// Por que executar em vez de só varrer tokens: o tamanho da
/// máscara de `hintmask`/`cntrmask` depende das hastes declaradas
/// até ali — e haste pode ser declarada dentro de sub-rotina
/// (global ou local) chamada antes, assim como a máscara pode
/// estar dentro da sub-rotina com as hastes declaradas no glifo.
/// Sem seguir as chamadas com pilha e contagem de hastes vivas, a
/// varredura desalinha e o subset cai pra fonte inteira (CJK de
/// 300 ideogramas e o ¾/Ñ da Nimbus provaram). Executando, o
/// fecho de sub-rotinas alcançadas e as trocas de índice saem do
/// mesmo passeio, com o contexto certo em cada ponto.
///
/// Sub-rotina global pode chamar local: o local é o do FD do
/// glifo que chamou, então a global entra duplicada por contexto
/// de FD quando preciso. Cada cópia executa quantas vezes for
/// chamada (o efeito em hastes/pilha importa em cada chamada);
/// as trocas dela só se registram na primeira execução.
pub(super) struct ExecutorCff<'a> {
    pub(super) faces: &'a [FaceCff<'a>],
    pub(super) subrs_globais: &'a [&'a [u8]],
    pub(super) bias_global: i64,
    pub(super) locais_usadas: Vec<BTreeSet<usize>>,
    pub(super) globais_usadas: BTreeSet<(usize, usize)>,
    pub(super) trocas_locais: HashMap<(usize, usize), Vec<TrocaSubr>>,
    pub(super) trocas_globais: HashMap<(usize, usize), Vec<TrocaSubr>>,
    pub(super) passos: usize,
}

/// Valor na pilha do CharString: valor (se conhecido) e origem
/// literal (trecho do CharString), se ele é um número escrito
/// que só foi movido (dup/exch/index/roll/put/get). Índice de
/// callsubr com origem dá pra renumerar trocando o literal;
/// índice calculado por aritmética não — esse cai pra inteira.
#[derive(Clone, Copy)]
pub(super) struct ValorCs {
    pub(super) origem: Option<(usize, usize)>,
    pub(super) valor: Option<f64>,
}

impl ValorCs {
    pub(super) fn literal(inicio: usize, fim: usize, valor: f64) -> Self {
        Self {
            origem: Some((inicio, fim)),
            valor: Some(valor),
        }
    }
    pub(super) fn calculado(valor: Option<f64>) -> Self {
        Self {
            origem: None,
            valor,
        }
    }
    pub(super) fn inteiro(&self) -> Option<i64> {
        self.valor
            .filter(|v| v.is_finite() && v.fract() == 0.0 && v.abs() < 1e9)
            .map(|v| v as i64)
    }
}

/// Estado vivo da execução de um glifo (atravessa sub-rotinas).
pub(super) struct EstadoCs {
    pub(super) pilha: Vec<ValorCs>,
    /// Hastes declaradas até aqui (tamanho da máscara).
    pub(super) hastes: usize,
    /// Array transiente do put/get (32 posições na norma).
    pub(super) transiente: Vec<Option<ValorCs>>,
    /// seac achado no endchar: (código da base, código do acento).
    pub(super) seac: Option<(i64, i64)>,
}

impl EstadoCs {
    pub(super) fn empilhar(&mut self, valor: ValorCs) -> Result<(), String> {
        if self.pilha.len() > 1024 {
            return Err("pilha de CharString grande demais".into());
        }
        self.pilha.push(valor);
        Ok(())
    }
    pub(super) fn desempilhar(&mut self) -> Result<ValorCs, String> {
        self.pilha
            .pop()
            .ok_or_else(|| "pilha de CharString vazia".to_string())
    }
}

pub(super) type ResultadoGlifo = (Vec<TrocaSubr>, Option<(i64, i64)>);
