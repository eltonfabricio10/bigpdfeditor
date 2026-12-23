//! Parte de `subset_fonte.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

impl ExecutorCff<'_> {
    /// Executa um glifo: devolve as trocas dos callsubr dele e
    /// o seac do endchar, se houver (base, acento).
    pub(super) fn executar_glifo(
        &mut self,
        charstring: &[u8],
        fd: usize,
    ) -> Result<ResultadoGlifo, String> {
        let mut estado = EstadoCs {
            pilha: Vec::new(),
            hastes: 0,
            transiente: vec![None; 32],
            seac: None,
        };
        let mut trocas = Vec::new();
        self.executar(charstring, fd, &mut estado, Some(&mut trocas), 0, true)?;
        Ok((trocas, estado.seac))
    }

    pub(super) fn executar(
        &mut self,
        charstring: &[u8],
        fd: usize,
        estado: &mut EstadoCs,
        mut trocas: Option<&mut Vec<TrocaSubr>>,
        profundidade: usize,
        eh_glifo: bool,
    ) -> Result<(), String> {
        if profundidade > 64 {
            return Err("sub-rotina CFF recursiva demais".into());
        }
        let bias_local = bias_subr(self.faces[fd].subrs_locais.len());
        let mut i = 0usize;
        while i < charstring.len() {
            self.passos += 1;
            if self.passos > 4_000_000 {
                return Err("charstrings CFF complexos demais pro subset".into());
            }
            let b = charstring[i];
            match b {
                28 => {
                    let valor = i16be(charstring, i + 1).ok_or("charstring truncado")? as f64;
                    estado.empilhar(ValorCs::literal(i, i + 3, valor))?;
                    i += 3;
                }
                255 => {
                    // Fixo 16.16.
                    let bruto = u32be(charstring, i + 1).ok_or("charstring truncado")? as i32;
                    estado.empilhar(ValorCs::literal(i, i + 5, bruto as f64 / 65536.0))?;
                    i += 5;
                }
                32..=246 => {
                    estado.empilhar(ValorCs::literal(i, i + 1, b as f64 - 139.0))?;
                    i += 1;
                }
                247..=250 => {
                    let prox = *charstring.get(i + 1).ok_or("charstring truncado")? as f64;
                    estado.empilhar(ValorCs::literal(
                        i,
                        i + 2,
                        (b as f64 - 247.0) * 256.0 + prox + 108.0,
                    ))?;
                    i += 2;
                }
                251..=254 => {
                    let prox = *charstring.get(i + 1).ok_or("charstring truncado")? as f64;
                    estado.empilhar(ValorCs::literal(
                        i,
                        i + 2,
                        -(b as f64 - 251.0) * 256.0 - prox - 108.0,
                    ))?;
                    i += 2;
                }
                // Operador de escape (12 xx). Aritmética e pilha
                // executam de verdade (valor + origem literal):
                // coordenada calculada é comum e não derruba o
                // subset; só índice de callsubr calculado derruba,
                // porque renumerar mudaria o valor calculado.
                12 => {
                    let segundo = *charstring.get(i + 1).ok_or("charstring truncado")?;
                    match segundo {
                        // and/or/eq: dois operandos, um resultado.
                        3 | 4 | 15 => {
                            let b = estado.desempilhar()?;
                            let a = estado.desempilhar()?;
                            let valor = match (a.valor, b.valor) {
                                (Some(a), Some(b)) => Some(match segundo {
                                    3 => f64::from(a != 0.0 && b != 0.0),
                                    4 => f64::from(a != 0.0 || b != 0.0),
                                    _ => f64::from(a == b),
                                }),
                                _ => None,
                            };
                            estado.empilhar(ValorCs::calculado(valor))?;
                        }
                        // not/abs/neg/sqrt.
                        5 | 9 | 14 | 26 => {
                            let a = estado.desempilhar()?;
                            let valor = a.valor.map(|a| match segundo {
                                5 => f64::from(a == 0.0),
                                9 => a.abs(),
                                14 => -a,
                                _ => a.max(0.0).sqrt(),
                            });
                            estado.empilhar(ValorCs::calculado(valor))?;
                        }
                        // add/sub/div/mul.
                        10 | 11 | 12 | 24 => {
                            let b = estado.desempilhar()?;
                            let a = estado.desempilhar()?;
                            let valor = match (a.valor, b.valor) {
                                (Some(a), Some(b)) => match segundo {
                                    10 => Some(a + b),
                                    11 => Some(a - b),
                                    12 if b != 0.0 => Some(a / b),
                                    24 => Some(a * b),
                                    _ => None,
                                },
                                _ => None,
                            };
                            estado.empilhar(ValorCs::calculado(valor))?;
                        }
                        // drop.
                        18 => {
                            estado.desempilhar()?;
                        }
                        // put: valor índice put (array transiente).
                        20 => {
                            let indice = estado.desempilhar()?;
                            let valor = estado.desempilhar()?;
                            if let Some(indice) = indice.inteiro()
                                && let Some(posicao) = estado.transiente.get_mut(indice as usize)
                            {
                                *posicao = Some(valor);
                            }
                        }
                        // get: índice get -> valor guardado.
                        21 => {
                            let indice = estado.desempilhar()?;
                            let valor = indice
                                .inteiro()
                                .and_then(|n| estado.transiente.get(n as usize).copied())
                                .flatten()
                                .unwrap_or_else(|| ValorCs::calculado(None));
                            estado.empilhar(valor)?;
                        }
                        // ifelse: s1 s2 v1 v2 -> s1 se v1<=v2, senão s2.
                        22 => {
                            let v2 = estado.desempilhar()?;
                            let v1 = estado.desempilhar()?;
                            let s2 = estado.desempilhar()?;
                            let s1 = estado.desempilhar()?;
                            let escolhido = match (v1.valor, v2.valor) {
                                (Some(v1), Some(v2)) => {
                                    if v1 <= v2 {
                                        s1
                                    } else {
                                        s2
                                    }
                                }
                                _ => ValorCs::calculado(None),
                            };
                            estado.empilhar(escolhido)?;
                        }
                        // random: valor desconhecido (nunca literal).
                        23 => estado.empilhar(ValorCs::calculado(None))?,
                        // dup.
                        27 => {
                            let topo = *estado.pilha.last().ok_or("dup com pilha vazia")?;
                            estado.empilhar(topo)?;
                        }
                        // exch.
                        28 => {
                            let b = estado.desempilhar()?;
                            let a = estado.desempilhar()?;
                            estado.empilhar(b)?;
                            estado.empilhar(a)?;
                        }
                        // index: copia o n-ésimo abaixo do topo.
                        29 => {
                            let n = estado.desempilhar()?;
                            let n = n.inteiro().unwrap_or(0).max(0) as usize;
                            let copia = estado
                                .pilha
                                .len()
                                .checked_sub(n + 1)
                                .and_then(|pos| estado.pilha.get(pos).copied())
                                .unwrap_or_else(|| ValorCs::calculado(None));
                            estado.empilhar(copia)?;
                        }
                        // roll: gira os n do topo j posições.
                        30 => {
                            let j = estado.desempilhar()?;
                            let n = estado.desempilhar()?;
                            let n = n.inteiro().unwrap_or(0).max(0) as usize;
                            let j = j.inteiro().unwrap_or(0);
                            if n > 1 && n <= estado.pilha.len() {
                                let inicio = estado.pilha.len() - n;
                                let giro = j.rem_euclid(n as i64) as usize;
                                estado.pilha[inicio..].rotate_right(giro);
                            }
                        }
                        // vstem3/hstem3: hastes contam pra máscara.
                        1 | 2 => {
                            estado.hastes += estado.pilha.len() / 2;
                            estado.pilha.clear();
                        }
                        // store/load (array PostScript): fora do
                        // Type2 de fonte real; não prova, inteira.
                        8 | 13 => {
                            return Err("charstring com store/load não entra no subset".into());
                        }
                        // Demais (sbw, flex, dotsection...):
                        // consomem a pilha.
                        _ => estado.pilha.clear(),
                    }
                    i += 2;
                }
                // hstem/vstem/hstemhm/vstemhm: pares de operandos
                // (ímpar = largura na frente).
                1 | 3 | 18 | 23 => {
                    estado.hastes += estado.pilha.len() / 2;
                    estado.pilha.clear();
                    i += 1;
                }
                // hintmask/cntrmask: operandos pendentes são
                // hastes novas; depois vêm os bytes da máscara.
                19 | 20 => {
                    estado.hastes += estado.pilha.len() / 2;
                    let mascara = estado.hastes.div_ceil(8);
                    if i + 1 + mascara > charstring.len() {
                        return Err("hintmask truncado".into());
                    }
                    estado.pilha.clear();
                    i += 1 + mascara;
                }
                // callsubr/callgsubr.
                10 | 29 => {
                    let global = b == 29;
                    let operando = estado.desempilhar()?;
                    let valor = operando
                        .inteiro()
                        .ok_or("callsubr sem operando inteiro conhecido")?;
                    // Índice calculado: renumerar a sub-rotina
                    // mudaria o valor que a aritmética produz.
                    let (inicio, fim) = operando
                        .origem
                        .ok_or("callsubr com índice calculado não entra no subset")?;
                    let bias = if global { self.bias_global } else { bias_local };
                    let indice = valor + bias;
                    if indice < 0 {
                        return Err("callsubr fora do intervalo".into());
                    }
                    let indice = indice as usize;
                    if let Some(trocas) = trocas.as_deref_mut() {
                        // Literal duplicado (dup/get) troca uma vez só.
                        if !trocas.iter().any(|t| t.0 == inicio && t.1 == fim) {
                            trocas.push((inicio, fim, global, indice));
                        }
                    }
                    let (dados, primeira) = if global {
                        let dados = *self
                            .subrs_globais
                            .get(indice)
                            .ok_or("callgsubr fora das sub-rotinas globais")?;
                        let primeira = self.globais_usadas.insert((indice, fd));
                        (dados, primeira)
                    } else {
                        let dados = *self.faces[fd]
                            .subrs_locais
                            .get(indice)
                            .ok_or("callsubr fora das sub-rotinas locais")?;
                        let primeira = self.locais_usadas[fd].insert(indice);
                        (dados, primeira)
                    };
                    // Trocas da sub-rotina moram no executor; pra
                    // não emprestar self duas vezes, executa com
                    // vetor temporário e guarda no fim.
                    let mut temporario = Vec::new();
                    let destino = if primeira {
                        Some(&mut temporario)
                    } else {
                        None
                    };
                    self.executar(dados, fd, estado, destino, profundidade + 1, false)?;
                    if primeira {
                        if global {
                            self.trocas_globais.insert((indice, fd), temporario);
                        } else {
                            self.trocas_locais.insert((fd, indice), temporario);
                        }
                    }
                    i += 1;
                }
                // return: volta pra quem chamou.
                11 => return Ok(()),
                // endchar: 4/5 operandos é a forma seac
                // ([largura] asb adx ady bchar achar): referencia
                // base e acento pelo código StandardEncoding.
                // Quem chama inclui os dois glifos no subset e o
                // seac continua valendo (código -> nome -> SID,
                // independente da ordem nova dos glifos).
                14 => {
                    if eh_glifo && (estado.pilha.len() == 4 || estado.pilha.len() == 5) {
                        let n = estado.pilha.len();
                        let achar = estado.pilha[n - 1].inteiro();
                        let bchar = estado.pilha[n - 2].inteiro();
                        match (bchar, achar) {
                            (Some(bchar), Some(achar)) => estado.seac = Some((bchar, achar)),
                            _ => return Err("seac sem código conhecido não entra no subset".into()),
                        }
                    }
                    estado.pilha.clear();
                    i += 1;
                }
                // Demais operadores de desenho: consomem a pilha.
                4..=9 | 13 | 21 | 22 | 24..=27 | 30 | 31 => {
                    estado.pilha.clear();
                    i += 1;
                }
                _ => {
                    return Err(format!("operador Type2 reservado ({b}) no charstring"));
                }
            }
        }
        Ok(())
    }
}

/// Charset original: GID -> SID (fonte por nome) ou CID (CID-keyed).
/// Charsets pré-definidos do CFF (offset 0/1/2 no Top DICT):
/// SIDs na ordem dos glifos, tabelas da especificação Adobe.
/// ISOAdobe é 0..=228; Expert e ExpertSubset são estas listas.
pub(super) const CHARSET_EXPERT: &[u16] = &[
    0, 1, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 13, 14, 15, 99, 239, 240, 241, 242,
    243, 244, 245, 246, 247, 248, 27, 28, 249, 250, 251, 252, 253, 254, 255, 256, 257, 258, 259,
    260, 261, 262, 263, 264, 265, 266, 109, 110, 267, 268, 269, 270, 271, 272, 273, 274, 275, 276,
    277, 278, 279, 280, 281, 282, 283, 284, 285, 286, 287, 288, 289, 290, 291, 292, 293, 294, 295,
    296, 297, 298, 299, 300, 301, 302, 303, 304, 305, 306, 307, 308, 309, 310, 311, 312, 313, 314,
    315, 316, 317, 318, 158, 155, 163, 319, 320, 321, 322, 323, 324, 325, 326, 150, 164, 169, 327,
    328, 329, 330, 331, 332, 333, 334, 335, 336, 337, 338, 339, 340, 341, 342, 343, 344, 345, 346,
    347, 348, 349, 350, 351, 352, 353, 354, 355, 356, 357, 358, 359, 360, 361, 362, 363, 364, 365,
    366, 367, 368, 369, 370, 371, 372, 373, 374, 375, 376, 377, 378,
];
pub(super) const CHARSET_EXPERT_SUBSET: &[u16] = &[
    0, 1, 231, 232, 235, 236, 237, 238, 13, 14, 15, 99, 239, 240, 241, 242, 243, 244, 245, 246,
    247, 248, 27, 28, 249, 250, 251, 253, 254, 255, 256, 257, 258, 259, 260, 261, 262, 263, 264,
    265, 266, 109, 110, 267, 268, 269, 270, 272, 300, 301, 302, 305, 314, 315, 158, 155, 163, 320,
    321, 322, 323, 324, 325, 326, 150, 164, 169, 327, 328, 329, 330, 331, 332, 333, 334, 335, 336,
    337, 338, 339, 340, 341, 342, 343, 344, 345, 346,
];
/// StandardEncoding: código -> SID (-1 = sem glifo). É a tabela
/// que o `seac` usa pra referenciar base e acento pelo código.
pub(super) const STANDARD_ENCODING_SID: &[i16] = &[
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50,
    51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74,
    75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 96,
    97, 98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 0, 111, 112, 113, 114, 0,
    115, 116, 117, 118, 119, 120, 121, 122, 0, 123, 0, 124, 125, 126, 127, 128, 129, 130, 131, 0,
    132, 133, 0, 134, 135, 136, 137, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 138, 0, 139,
    0, 0, 0, 0, 140, 141, 142, 143, 0, 0, 0, 0, 0, 144, 0, 0, 0, 145, 0, 0, 146, 147, 148, 149, 0,
    0, 0, 0,
];

pub(super) fn ler_charset(
    cff: &[u8],
    offset: usize,
    total_glifos: usize,
) -> Result<Vec<u16>, String> {
    if offset <= 2 {
        // Pré-definido: a lista padrão, cortada no nº de glifos.
        let lista: Vec<u16> = match offset {
            0 => (0..=228u16).collect(),
            1 => CHARSET_EXPERT.to_vec(),
            _ => CHARSET_EXPERT_SUBSET.to_vec(),
        };
        if total_glifos > lista.len() {
            return Err("charset pré-definido menor que o nº de glifos".into());
        }
        return Ok(lista[..total_glifos].to_vec());
    }
    let formato = *cff.get(offset).ok_or("charset fora do CFF")?;
    let mut valores = vec![0u16; total_glifos];
    match formato {
        0 => {
            for (gid, valor) in valores.iter_mut().enumerate().skip(1) {
                *valor = u16be(cff, offset + 1 + (gid - 1) * 2).ok_or("charset truncado")?;
            }
        }
        1 | 2 => {
            let mut gid = 1usize;
            let mut pos = offset + 1;
            while gid < total_glifos {
                let primeiro = u16be(cff, pos).ok_or("charset truncado")?;
                let restantes = if formato == 1 {
                    *cff.get(pos + 2).ok_or("charset truncado")? as usize
                } else {
                    u16be(cff, pos + 2).ok_or("charset truncado")? as usize
                };
                pos += if formato == 1 { 3 } else { 4 };
                for k in 0..=restantes {
                    if gid >= total_glifos {
                        break;
                    }
                    valores[gid] = primeiro
                        .checked_add(k as u16)
                        .ok_or("charset estoura u16")?;
                    gid += 1;
                }
            }
        }
        _ => return Err(format!("formato de charset CFF {formato} desconhecido")),
    }
    Ok(valores)
}

/// FDSelect original: GID -> índice do FD.
pub(super) fn ler_fdselect(
    cff: &[u8],
    offset: usize,
    total_glifos: usize,
) -> Result<Vec<u8>, String> {
    let formato = *cff.get(offset).ok_or("FDSelect fora do CFF")?;
    let mut fds = vec![0u8; total_glifos];
    match formato {
        0 => {
            for (gid, fd) in fds.iter_mut().enumerate() {
                *fd = *cff.get(offset + 1 + gid).ok_or("FDSelect truncado")?;
            }
        }
        3 => {
            let faixas = u16be(cff, offset + 1).ok_or("FDSelect truncado")? as usize;
            let mut pos = offset + 3;
            let mut anterior: Option<(usize, u8)> = None;
            for _ in 0..faixas {
                let primeiro = u16be(cff, pos).ok_or("FDSelect truncado")? as usize;
                let fd = *cff.get(pos + 2).ok_or("FDSelect truncado")?;
                if let Some((inicio, fd_anterior)) = anterior {
                    for fd in &mut fds[inicio..primeiro.min(total_glifos)] {
                        *fd = fd_anterior;
                    }
                }
                anterior = Some((primeiro, fd));
                pos += 3;
            }
            let sentinela = u16be(cff, pos).ok_or("FDSelect truncado")? as usize;
            if let Some((inicio, fd_anterior)) = anterior {
                for fd in &mut fds[inicio..sentinela.min(total_glifos)] {
                    *fd = fd_anterior;
                }
            }
        }
        _ => return Err(format!("formato de FDSelect {formato} desconhecido")),
    }
    Ok(fds)
}

/// Uma "face" do CFF: dicionário privado + sub-rotinas locais.
/// Fonte por nome tem uma só; CID-keyed tem uma por FD usado.
pub(super) struct FaceCff<'a> {
    /// Entradas do FontDict (CID) ou vazio (por nome).
    pub(super) font_dict: Vec<EntradaDict>,
    pub(super) privado: Vec<EntradaDict>,
    pub(super) subrs_locais: Vec<&'a [u8]>,
}

pub(super) fn ler_privado<'a>(
    cff: &'a [u8],
    dict: &[EntradaDict],
) -> Result<(Vec<EntradaDict>, Vec<&'a [u8]>), String> {
    let privado = entrada(dict, (18, None)).ok_or("sem dicionário privado no CFF")?;
    let tamanho = inteiro_de(privado, 0).ok_or("Private sem tamanho")? as usize;
    let offset = inteiro_de(privado, 1).ok_or("Private sem offset")? as usize;
    let dados = cff
        .get(offset..offset.checked_add(tamanho).ok_or("Private fora do CFF")?)
        .ok_or("Private fora do CFF")?;
    let entradas = ler_dict(dados).ok_or("dicionário privado ilegível")?;
    let subrs = match entrada(&entradas, (19, None)) {
        Some(subrs) => {
            let desloc = inteiro_de(subrs, 0).ok_or("Subrs sem offset")? as usize;
            let (entradas_subr, _) =
                ler_index(cff, offset + desloc).ok_or("sub-rotinas locais ilegíveis")?;
            entradas_subr
        }
        None => Vec::new(),
    };
    Ok((entradas, subrs))
}
