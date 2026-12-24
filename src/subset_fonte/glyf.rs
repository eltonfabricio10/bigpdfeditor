//! Parte de `subset_fonte.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

// Subset TrueType (glyf).

/// Componentes de um glifo composto: (posição das flags, GID).
pub(super) fn componentes_composto(glifo: &[u8]) -> Option<Vec<(usize, u16)>> {
    if i16be(glifo, 0)? >= 0 {
        return Some(Vec::new());
    }
    let mut componentes = Vec::new();
    let mut pos = 10usize;
    loop {
        let flags = u16be(glifo, pos)?;
        let gid = u16be(glifo, pos + 2)?;
        componentes.push((pos, gid));
        pos += 4;
        pos += if flags & 0x0001 != 0 { 4 } else { 2 }; // argumentos
        if flags & 0x0008 != 0 {
            pos += 2; // escala
        } else if flags & 0x0040 != 0 {
            pos += 4; // escala x/y
        } else if flags & 0x0080 != 0 {
            pos += 8; // 2x2
        }
        if flags & 0x0020 == 0 {
            break;
        }
        if componentes.len() > 1024 {
            return None;
        }
    }
    Some(componentes)
}

/// Reescreve um glifo pro subset: componentes remapeados e
/// instruções de hinting fora (as tabelas de hinting não vão).
pub(super) fn reescrever_glifo(glifo: &[u8], mapa: &HashMap<u16, u16>) -> Option<Vec<u8>> {
    let contornos = i16be(glifo, 0)?;
    if contornos >= 0 {
        // Simples: cabeçalho + fim dos contornos + resto, sem instruções.
        let cabecalho = 10 + contornos as usize * 2;
        let instrucoes = u16be(glifo, cabecalho)? as usize;
        let resto = glifo.get(cabecalho + 2 + instrucoes..)?;
        let mut novo = glifo.get(..cabecalho)?.to_vec();
        por_u16(&mut novo, 0);
        novo.extend_from_slice(resto);
        Some(novo)
    } else {
        let componentes = componentes_composto(glifo)?;
        // Fim dos componentes: recalcula andando de novo.
        let mut pos = 10usize;
        let mut tem_instrucoes = false;
        for _ in &componentes {
            let flags = u16be(glifo, pos)?;
            tem_instrucoes |= flags & 0x0100 != 0;
            pos += 4;
            pos += if flags & 0x0001 != 0 { 4 } else { 2 };
            if flags & 0x0008 != 0 {
                pos += 2;
            } else if flags & 0x0040 != 0 {
                pos += 4;
            } else if flags & 0x0080 != 0 {
                pos += 8;
            }
        }
        let fim = if tem_instrucoes {
            let instrucoes = u16be(glifo, pos)? as usize;
            pos + 2 + instrucoes
        } else {
            pos
        };
        let mut novo = glifo.get(..fim.min(glifo.len()))?.to_vec();
        for (posicao, gid) in &componentes {
            let flags = u16be(&novo, *posicao)? & !0x0100;
            novo[*posicao..*posicao + 2].copy_from_slice(&flags.to_be_bytes());
            let novo_gid = mapa.get(gid).copied()?;
            novo[*posicao + 2..*posicao + 4].copy_from_slice(&novo_gid.to_be_bytes());
        }
        if tem_instrucoes {
            novo.truncate(pos);
        }
        Some(novo)
    }
}

pub(super) fn subset_glyf(
    bytes: &[u8],
    sfnt: &Sfnt,
    glifos: &BTreeSet<u16>,
    cmap_pares: &[(char, u16)],
    nome: &str,
    negrito: bool,
    italico: bool,
) -> Result<Subset, String> {
    let head = sfnt.tabela(bytes, b"head").ok_or("sem tabela head")?;
    let formato_loca = i16be(head, 50).ok_or("head truncada")?;
    let maxp = sfnt.tabela(bytes, b"maxp").ok_or("sem tabela maxp")?;
    let total_glifos = u16be(maxp, 4).ok_or("maxp truncada")?;
    let loca = sfnt.tabela(bytes, b"loca").ok_or("sem tabela loca")?;
    let glyf = sfnt.tabela(bytes, b"glyf").ok_or("sem tabela glyf")?;
    let desloc_glifo = |gid: u16| -> Option<(usize, usize)> {
        let (inicio, fim) = if formato_loca == 0 {
            (
                u16be(loca, gid as usize * 2)? as usize * 2,
                u16be(loca, gid as usize * 2 + 2)? as usize * 2,
            )
        } else {
            (
                u32be(loca, gid as usize * 4)? as usize,
                u32be(loca, gid as usize * 4 + 4)? as usize,
            )
        };
        if fim < inicio || fim > glyf.len() {
            return None;
        }
        Some((inicio, fim))
    };
    // Fecho: usados + .notdef + componentes recursivos.
    let mut usados: BTreeSet<u16> = glifos.clone();
    usados.insert(0);
    let mut pilha: Vec<u16> = usados.iter().copied().collect();
    while let Some(gid) = pilha.pop() {
        if gid >= total_glifos {
            return Err(format!("glifo {gid} fora da fonte"));
        }
        let (inicio, fim) = desloc_glifo(gid).ok_or("loca/glyf ilegível")?;
        if fim > inicio {
            for (_, componente) in
                componentes_composto(&glyf[inicio..fim]).ok_or("glifo composto ilegível")?
            {
                if usados.insert(componente) {
                    pilha.push(componente);
                }
            }
        }
    }
    let ordem: Vec<u16> = usados.iter().copied().collect();
    let mapa: HashMap<u16, u16> = ordem
        .iter()
        .enumerate()
        .map(|(novo, antigo)| (*antigo, novo as u16))
        .collect();
    // Nova glyf/loca.
    let mut nova_glyf = Vec::new();
    let mut deslocamentos = Vec::with_capacity(ordem.len() + 1);
    for gid in &ordem {
        deslocamentos.push(nova_glyf.len());
        let (inicio, fim) = desloc_glifo(*gid).ok_or("loca/glyf ilegível")?;
        if fim > inicio {
            let reescrito = reescrever_glifo(&glyf[inicio..fim], &mapa).ok_or("glifo ilegível")?;
            nova_glyf.extend_from_slice(&reescrito);
            while nova_glyf.len() % 4 != 0 {
                nova_glyf.push(0);
            }
        }
    }
    deslocamentos.push(nova_glyf.len());
    let loca_curta = nova_glyf.len() <= 0x1_FFFE;
    let mut nova_loca = Vec::new();
    for desloc in &deslocamentos {
        if loca_curta {
            por_u16(&mut nova_loca, (desloc / 2) as u16);
        } else {
            por_u32(&mut nova_loca, *desloc as u32);
        }
    }
    let mut nova_head = head.to_vec();
    if nova_head.len() < 54 {
        return Err("head truncada".into());
    }
    nova_head[50..52].copy_from_slice(&(if loca_curta { 0i16 } else { 1i16 }).to_be_bytes());
    let mut nova_hhea = sfnt
        .tabela(bytes, b"hhea")
        .ok_or("sem tabela hhea")?
        .to_vec();
    if nova_hhea.len() < 36 {
        return Err("hhea truncada".into());
    }
    nova_hhea[34..36].copy_from_slice(&(ordem.len() as u16).to_be_bytes());
    let mut nova_maxp = maxp.to_vec();
    nova_maxp[4..6].copy_from_slice(&(ordem.len() as u16).to_be_bytes());
    let cmap_novo: Vec<(char, u16)> = cmap_pares
        .iter()
        .filter_map(|(c, gid)| mapa.get(gid).map(|novo| (*c, *novo)))
        .collect();
    let mut tabelas: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"cmap", montar_cmap(&cmap_novo)),
        (*b"glyf", nova_glyf),
        (*b"head", nova_head),
        (*b"hhea", nova_hhea),
        (*b"hmtx", montar_hmtx(sfnt, bytes, &ordem)?),
        (*b"loca", nova_loca),
        (*b"maxp", nova_maxp),
        (*b"name", montar_name(nome, negrito, italico)),
        (*b"post", montar_post(sfnt.tabela(bytes, b"post"))),
    ];
    if let Some(os2) = sfnt.tabela(bytes, b"OS/2") {
        tabelas.push((*b"OS/2", ajustar_os2(os2, &cmap_novo)));
    }
    Ok(Subset {
        bytes: montar_sfnt(0x0001_0000, tabelas),
        tipo: TipoFonte::Glyf,
        mapa_glifo: mapa,
        ordem,
        tamanho_original: tamanho_face(sfnt),
    })
}
