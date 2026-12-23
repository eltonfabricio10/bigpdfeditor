//! Parte de `subset_fonte.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(super) fn subset_cff(
    bytes: &[u8],
    sfnt: &Sfnt,
    glifos: &BTreeSet<u16>,
) -> Result<Subset, String> {
    let cff = sfnt.tabela(bytes, b"CFF ").ok_or("sem tabela CFF")?;
    if cff.len() < 4 || cff[0] != 1 {
        return Err("CFF2 ou CFF ilegível não entra no subset".into());
    }
    let tamanho_cabecalho = cff[2] as usize;
    let mut pos = tamanho_cabecalho;
    let (nomes, usados) = ler_index(cff, pos).ok_or("Name INDEX ilegível")?;
    pos += usados;
    let (top_dicts, usados) = ler_index(cff, pos).ok_or("Top DICT INDEX ilegível")?;
    pos += usados;
    if top_dicts.len() != 1 {
        return Err("CFF com mais de uma fonte não entra no subset".into());
    }
    let (strings, usados) = ler_index(cff, pos).ok_or("String INDEX ilegível")?;
    pos += usados;
    let (subrs_globais, _) = ler_index(cff, pos).ok_or("Global Subr INDEX ilegível")?;
    let top = ler_dict(top_dicts[0]).ok_or("Top DICT ilegível")?;
    if entrada(&top, (12, Some(20))).is_some() || entrada(&top, (12, Some(23))).is_some() {
        return Err("CFF sintético/multiple-master não entra no subset".into());
    }
    let cid_keyed = entrada(&top, (12, Some(30))).is_some();
    let offset_charstrings = entrada(&top, (17, None))
        .and_then(|e| inteiro_de(e, 0))
        .ok_or("Top DICT sem CharStrings")? as usize;
    let (charstrings, _) =
        ler_index(cff, offset_charstrings).ok_or("CharStrings INDEX ilegível")?;
    let total_glifos = charstrings.len();
    if total_glifos == 0 {
        return Err("CFF sem glifos".into());
    }
    let offset_charset = entrada(&top, (15, None))
        .and_then(|e| inteiro_de(e, 0))
        .unwrap_or(0) as usize;
    let charset = ler_charset(cff, offset_charset, total_glifos)?;
    // Faces (FDs) e FDSelect.
    let (mut faces, fd_por_glifo): (Vec<FaceCff>, Vec<u8>) = if cid_keyed {
        let offset_fdarray = entrada(&top, (12, Some(36)))
            .and_then(|e| inteiro_de(e, 0))
            .ok_or("fonte CID sem FDArray")? as usize;
        let (font_dicts, _) = ler_index(cff, offset_fdarray).ok_or("FDArray ilegível")?;
        let mut faces = Vec::new();
        for dados in &font_dicts {
            let font_dict = ler_dict(dados).ok_or("FontDict ilegível")?;
            let (privado, subrs_locais) = ler_privado(cff, &font_dict)?;
            faces.push(FaceCff {
                font_dict,
                privado,
                subrs_locais,
            });
        }
        let fds = match entrada(&top, (12, Some(37))).and_then(|e| inteiro_de(e, 0)) {
            Some(offset) => ler_fdselect(cff, offset as usize, total_glifos)?,
            None => vec![0u8; total_glifos],
        };
        (faces, fds)
    } else {
        let (privado, subrs_locais) = ler_privado(cff, &top)?;
        (
            vec![FaceCff {
                font_dict: Vec::new(),
                privado,
                subrs_locais,
            }],
            vec![0u8; total_glifos],
        )
    };
    // Glifos usados (+ .notdef). O fecho executa os CharStrings
    // abstratamente (pilha + hastes vivas através das chamadas)
    // e expande o conjunto com base/acento de seac, recursivo.
    let mut usados_set: BTreeSet<u16> = glifos.clone();
    usados_set.insert(0);
    for gid in &usados_set {
        if *gid as usize >= total_glifos {
            return Err(format!("glifo {gid} fora da fonte"));
        }
    }
    let bias_global_antigo = bias_subr(subrs_globais.len());
    let mut executor = ExecutorCff {
        faces: &faces,
        subrs_globais: &subrs_globais,
        bias_global: bias_global_antigo,
        locais_usadas: vec![BTreeSet::new(); faces.len()],
        globais_usadas: BTreeSet::new(),
        trocas_locais: HashMap::new(),
        trocas_globais: HashMap::new(),
        passos: 0,
    };
    let mut trocas_por_gid: HashMap<u16, Vec<TrocaSubr>> = HashMap::new();
    let mut fila: Vec<u16> = usados_set.iter().copied().collect();
    while let Some(gid) = fila.pop() {
        if trocas_por_gid.contains_key(&gid) {
            continue;
        }
        let fd = fd_por_glifo[gid as usize] as usize;
        if fd >= faces.len() {
            return Err("FDSelect aponta pra FD inexistente".into());
        }
        let (trocas, seac) = executor.executar_glifo(charstrings[gid as usize], fd)?;
        trocas_por_gid.insert(gid, trocas);
        if let Some((bchar, achar)) = seac {
            if cid_keyed {
                return Err("seac em fonte CID-keyed não entra no subset".into());
            }
            for codigo in [bchar, achar] {
                let sid = usize::try_from(codigo)
                    .ok()
                    .and_then(|c| STANDARD_ENCODING_SID.get(c).copied())
                    .filter(|sid| *sid >= 0)
                    .ok_or("seac referencia código sem glifo na StandardEncoding")?
                    as u16;
                let alvo = charset
                    .iter()
                    .position(|valor| *valor == sid)
                    .ok_or("seac referencia glifo fora do charset")?
                    as u16;
                if usados_set.insert(alvo) {
                    fila.push(alvo);
                }
            }
        }
    }
    let ExecutorCff {
        locais_usadas,
        globais_usadas,
        trocas_locais,
        trocas_globais,
        ..
    } = executor;
    // Ordem nova compacta (com os glifos do seac dentro).
    let ordem: Vec<u16> = usados_set.iter().copied().collect();
    let trocas_glifos: Vec<Vec<TrocaSubr>> = ordem
        .iter()
        .map(|gid| trocas_por_gid.get(gid).cloned().unwrap_or_default())
        .collect();
    // Código do PDF: CID original (CID-keyed) ou GID novo (por nome).
    let mapa_glifo: HashMap<u16, u16> = ordem
        .iter()
        .enumerate()
        .map(|(novo, antigo)| {
            let codigo = if cid_keyed {
                charset[*antigo as usize]
            } else {
                novo as u16
            };
            (*antigo, codigo)
        })
        .collect();
    // FDs realmente usados, remapeados.
    let mut fds_usados: Vec<u8> = ordem
        .iter()
        .map(|gid| fd_por_glifo[*gid as usize])
        .collect();
    fds_usados.sort();
    fds_usados.dedup();
    let mapa_fd: HashMap<u8, u8> = fds_usados
        .iter()
        .enumerate()
        .map(|(novo, antigo)| (*antigo, novo as u8))
        .collect();
    // Mapas de renumeração de sub-rotinas.
    let mapa_global_ctx: HashMap<(usize, usize), usize> = globais_usadas
        .iter()
        .enumerate()
        .map(|(novo, contexto)| (*contexto, novo))
        .collect();
    let mapas_globais_por_fd: Vec<HashMap<usize, usize>> = (0..faces.len())
        .map(|fd| {
            globais_usadas
                .iter()
                .filter(|(_, contexto_fd)| *contexto_fd == fd)
                .map(|(global, _)| (*global, mapa_global_ctx[&(*global, fd)]))
                .collect()
        })
        .collect();
    let bias_global_novo = bias_subr(globais_usadas.len());
    let mapas_locais: Vec<HashMap<usize, usize>> = locais_usadas
        .iter()
        .map(|usadas| {
            usadas
                .iter()
                .enumerate()
                .map(|(novo, antigo)| (*antigo, novo))
                .collect()
        })
        .collect();
    // Strings usadas (SIDs): charset por nome + operandos SID dos
    // dicionários. Operador desconhecido => mantém strings inteiras.
    let ops_sid_top: &[(u8, Option<u8>)] = &[
        (0, None),
        (1, None),
        (2, None),
        (3, None),
        (4, None),
        (12, Some(21)),
        (12, Some(22)),
    ];
    let ops_conhecidos_top: &[(u8, Option<u8>)] = &[
        (0, None),
        (1, None),
        (2, None),
        (3, None),
        (4, None),
        (5, None),
        (13, None),
        (14, None),
        (15, None),
        (16, None),
        (17, None),
        (18, None),
        (12, Some(1)),
        (12, Some(2)),
        (12, Some(3)),
        (12, Some(4)),
        (12, Some(5)),
        (12, Some(6)),
        (12, Some(7)),
        (12, Some(8)),
        (12, Some(20)),
        (12, Some(21)),
        (12, Some(22)),
        (12, Some(30)),
        (12, Some(31)),
        (12, Some(32)),
        (12, Some(34)),
        (12, Some(35)),
        (12, Some(36)),
        (12, Some(37)),
        (12, Some(38)),
    ];
    let mut sids_usados: BTreeSet<i64> = BTreeSet::new();
    let mut strings_inteiras = false;
    for entrada_dict in &top {
        if !ops_conhecidos_top.contains(&entrada_dict.op) {
            strings_inteiras = true;
        }
        if ops_sid_top.contains(&entrada_dict.op)
            && let Some(sid) = inteiro_de(entrada_dict, 0)
        {
            sids_usados.insert(sid);
        }
        if entrada_dict.op == (12, Some(30)) {
            for indice in 0..2 {
                if let Some(sid) = inteiro_de(entrada_dict, indice) {
                    sids_usados.insert(sid);
                }
            }
        }
    }
    for fd in &fds_usados {
        for entrada_dict in &faces[*fd as usize].font_dict {
            if matches!(
                entrada_dict.op,
                (12, Some(21)) | (12, Some(22)) | (12, Some(38))
            ) && let Some(sid) = inteiro_de(entrada_dict, 0)
            {
                sids_usados.insert(sid);
            }
        }
    }
    if !cid_keyed {
        for gid in &ordem {
            sids_usados.insert(charset[*gid as usize] as i64);
        }
    }
    let sids_custom: Vec<i64> = sids_usados
        .iter()
        .copied()
        .filter(|sid| *sid >= 391)
        .collect();
    for sid in &sids_custom {
        if (*sid as usize) - 391 >= strings.len() {
            strings_inteiras = true;
        }
    }
    let mapa_sid: HashMap<i64, i64> = if strings_inteiras {
        HashMap::new()
    } else {
        sids_custom
            .iter()
            .enumerate()
            .map(|(novo, antigo)| (*antigo, 391 + novo as i64))
            .collect()
    };
    let remapear_sid = |sid: i64| -> i64 {
        if strings_inteiras || sid < 391 {
            sid
        } else {
            mapa_sid.get(&sid).copied().unwrap_or(sid)
        }
    };
    let novas_strings: Vec<&[u8]> = if strings_inteiras {
        strings.clone()
    } else {
        sids_custom
            .iter()
            .map(|sid| strings[(*sid as usize) - 391])
            .collect()
    };
    // CharStrings e sub-rotinas reescritos (índices novos).
    let mut novos_charstrings: Vec<Vec<u8>> = Vec::with_capacity(ordem.len());
    for (posicao, gid) in ordem.iter().enumerate() {
        let fd = fd_por_glifo[*gid as usize] as usize;
        novos_charstrings.push(aplicar_trocas(
            charstrings[*gid as usize],
            &trocas_glifos[posicao],
            &mapas_locais[fd],
            &mapas_globais_por_fd[fd],
            bias_subr(locais_usadas[fd].len()),
            bias_global_novo,
        )?);
    }
    let vazio: Vec<TrocaSubr> = Vec::new();
    let novas_globais: Vec<Vec<u8>> = globais_usadas
        .iter()
        .map(|(indice, fd)| {
            aplicar_trocas(
                subrs_globais[*indice],
                trocas_globais.get(&(*indice, *fd)).unwrap_or(&vazio),
                &mapas_locais[*fd],
                &mapas_globais_por_fd[*fd],
                bias_subr(locais_usadas[*fd].len()),
                bias_global_novo,
            )
        })
        .collect::<Result<_, _>>()?;
    // Por FD usado: privado (com Subrs refeito) + INDEX local.
    pub(super) struct FaceNova {
        font_dict: Vec<EntradaDict>,
        privado: Vec<EntradaDict>,
        subrs: Vec<Vec<u8>>,
    }
    let mut faces_novas: Vec<FaceNova> = Vec::new();
    for fd in &fds_usados {
        let fd = *fd as usize;
        let subrs: Vec<Vec<u8>> = locais_usadas[fd]
            .iter()
            .map(|indice| {
                aplicar_trocas(
                    faces[fd].subrs_locais[*indice],
                    trocas_locais.get(&(fd, *indice)).unwrap_or(&vazio),
                    &mapas_locais[fd],
                    &mapas_globais_por_fd[fd],
                    bias_subr(locais_usadas[fd].len()),
                    bias_global_novo,
                )
            })
            .collect::<Result<_, _>>()?;
        // Privado: copia, tirando o Subrs (volta com offset novo).
        let privado: Vec<EntradaDict> = faces[fd]
            .privado
            .iter()
            .filter(|e| e.op != (19, None))
            .cloned()
            .collect();
        let mut font_dict: Vec<EntradaDict> = faces[fd]
            .font_dict
            .iter()
            .filter(|e| e.op != (18, None))
            .cloned()
            .collect();
        for entrada_dict in &mut font_dict {
            if matches!(
                entrada_dict.op,
                (12, Some(21)) | (12, Some(22)) | (12, Some(38))
            ) && let Some(sid) = inteiro_de(entrada_dict, 0)
            {
                entrada_dict.operandos = vec![inteiro_dict(remapear_sid(sid))];
            }
        }
        faces_novas.push(FaceNova {
            font_dict,
            privado,
            subrs,
        });
    }
    // Charset novo (formato 0) e FDSelect novo (formato 0).
    let mut novo_charset = vec![0u8];
    for gid in ordem.iter().skip(1) {
        let valor = if cid_keyed {
            charset[*gid as usize]
        } else {
            remapear_sid(charset[*gid as usize] as i64) as u16
        };
        por_u16(&mut novo_charset, valor);
    }
    let mut novo_fdselect = vec![0u8];
    for gid in &ordem {
        novo_fdselect.push(mapa_fd[&fd_por_glifo[*gid as usize]]);
    }
    // Layout: offsets em operandos de 5 bytes, tamanhos estáveis.
    // Monta as peças com offsets zerados pra medir, depois remonta.
    let montar_pecas = |off_charset: usize,
                        off_charstrings: usize,
                        off_fdselect: usize,
                        off_fdarray: usize,
                        privados: &[(usize, usize)]|
     -> (Vec<u8>, Vec<u8>, Vec<Vec<u8>>) {
        // Top DICT novo.
        let mut novo_top: Vec<EntradaDict> = Vec::new();
        for entrada_dict in &top {
            match entrada_dict.op {
                (13, None) | (14, None) | (16, None) => {} // UniqueID/XUID/Encoding fora
                (15, None) => novo_top.push(EntradaDict {
                    operandos: vec![inteiro_dict(off_charset as i64)],
                    op: (15, None),
                }),
                (17, None) => novo_top.push(EntradaDict {
                    operandos: vec![inteiro_dict(off_charstrings as i64)],
                    op: (17, None),
                }),
                (18, None) => {
                    if !cid_keyed {
                        let (tamanho, offset) = privados[0];
                        novo_top.push(EntradaDict {
                            operandos: vec![
                                inteiro_dict(tamanho as i64),
                                inteiro_dict(offset as i64),
                            ],
                            op: (18, None),
                        });
                    }
                }
                (12, Some(34)) => novo_top.push(EntradaDict {
                    operandos: vec![inteiro_dict(ordem.len() as i64)],
                    op: (12, Some(34)),
                }),
                (12, Some(36)) => novo_top.push(EntradaDict {
                    operandos: vec![inteiro_dict(off_fdarray as i64)],
                    op: (12, Some(36)),
                }),
                (12, Some(37)) => novo_top.push(EntradaDict {
                    operandos: vec![inteiro_dict(off_fdselect as i64)],
                    op: (12, Some(37)),
                }),
                (12, Some(30)) => {
                    let mut operandos = entrada_dict.operandos.clone();
                    for indice in 0..2.min(operandos.len()) {
                        if let Some(sid) = operandos[indice].inteiro {
                            operandos[indice] = inteiro_dict(remapear_sid(sid));
                        }
                    }
                    novo_top.push(EntradaDict {
                        operandos,
                        op: entrada_dict.op,
                    });
                }
                op if ops_sid_top.contains(&op) => {
                    let mut operandos = entrada_dict.operandos.clone();
                    if let Some(sid) = operandos.first().and_then(|o| o.inteiro) {
                        operandos[0] = inteiro_dict(remapear_sid(sid));
                    }
                    novo_top.push(EntradaDict { operandos, op });
                }
                _ => novo_top.push(entrada_dict.clone()),
            }
        }
        if entrada(&novo_top, (15, None)).is_none() {
            novo_top.push(EntradaDict {
                operandos: vec![inteiro_dict(off_charset as i64)],
                op: (15, None),
            });
        }
        let top_bytes = montar_dict(&novo_top);
        // FontDicts (CID) com Private refeito.
        let mut font_dicts_bytes: Vec<Vec<u8>> = Vec::new();
        if cid_keyed {
            for (i, face) in faces_novas.iter().enumerate() {
                let mut dict = face.font_dict.clone();
                let (tamanho, offset) = privados[i];
                dict.push(EntradaDict {
                    operandos: vec![inteiro_dict(tamanho as i64), inteiro_dict(offset as i64)],
                    op: (18, None),
                });
                font_dicts_bytes.push(montar_dict(&dict));
            }
        }
        // Privados com Subrs (offset relativo ao início do privado).
        let mut privados_bytes: Vec<Vec<u8>> = Vec::new();
        for face in &faces_novas {
            let mut dict = face.privado.clone();
            if !face.subrs.is_empty() {
                // Tamanho do privado com a entrada Subrs (5+1 bytes).
                let tamanho = montar_dict(&dict).len() + 6;
                dict.push(EntradaDict {
                    operandos: vec![inteiro_dict(tamanho as i64)],
                    op: (19, None),
                });
            }
            privados_bytes.push(montar_dict(&dict));
        }
        (
            top_bytes,
            montar_index(
                &font_dicts_bytes
                    .iter()
                    .map(|d| d.as_slice())
                    .collect::<Vec<_>>(),
            ),
            privados_bytes,
        )
    };
    // Primeira passada pra medir (offsets zerados têm o mesmo tamanho).
    let privados_zerados: Vec<(usize, usize)> = faces_novas.iter().map(|_| (0, 0)).collect();
    let (top_medida, fdarray_medida, privados_medidos) =
        montar_pecas(0, 0, 0, 0, &privados_zerados);
    let nome_index = montar_index(&nomes[..1.min(nomes.len())]);
    let top_index_tamanho = montar_index(&[top_medida.as_slice()]).len();
    let string_index = montar_index(&novas_strings);
    let global_index = montar_index(
        &novas_globais
            .iter()
            .map(|d| d.as_slice())
            .collect::<Vec<_>>(),
    );
    let charstrings_index = montar_index(
        &novos_charstrings
            .iter()
            .map(|d| d.as_slice())
            .collect::<Vec<_>>(),
    );
    let mut cursor = tamanho_cabecalho
        + nome_index.len()
        + top_index_tamanho
        + string_index.len()
        + global_index.len();
    let off_charset = cursor;
    cursor += novo_charset.len();
    let off_charstrings = cursor;
    cursor += charstrings_index.len();
    let (off_fdselect, off_fdarray) = if cid_keyed {
        let fdselect = cursor;
        cursor += novo_fdselect.len();
        let fdarray = cursor;
        cursor += fdarray_medida.len();
        (fdselect, fdarray)
    } else {
        (0, 0)
    };
    // Privados + sub-rotinas locais, um bloco por face usada.
    let mut privados: Vec<(usize, usize)> = Vec::new();
    let mut blocos_privados: Vec<Vec<u8>> = Vec::new();
    for (i, face) in faces_novas.iter().enumerate() {
        let privado_bytes = &privados_medidos[i];
        privados.push((privado_bytes.len(), cursor));
        let mut bloco = privado_bytes.clone();
        if !face.subrs.is_empty() {
            bloco.extend_from_slice(&montar_index(
                &face.subrs.iter().map(|d| d.as_slice()).collect::<Vec<_>>(),
            ));
        }
        cursor += bloco.len();
        blocos_privados.push(bloco);
    }
    let (top_bytes, fdarray_bytes, _) = montar_pecas(
        off_charset,
        off_charstrings,
        off_fdselect,
        off_fdarray,
        &privados,
    );
    debug_assert_eq!(top_bytes.len(), top_medida.len());
    debug_assert_eq!(fdarray_bytes.len(), fdarray_medida.len());
    let mut saida = Vec::with_capacity(cursor);
    saida.extend_from_slice(&cff[..tamanho_cabecalho]);
    saida.extend_from_slice(&nome_index);
    saida.extend_from_slice(&montar_index(&[top_bytes.as_slice()]));
    saida.extend_from_slice(&string_index);
    saida.extend_from_slice(&global_index);
    saida.extend_from_slice(&novo_charset);
    saida.extend_from_slice(&charstrings_index);
    if cid_keyed {
        saida.extend_from_slice(&novo_fdselect);
        saida.extend_from_slice(&fdarray_bytes);
    }
    for bloco in &blocos_privados {
        saida.extend_from_slice(bloco);
    }
    let _ = &mut faces;
    Ok(Subset {
        bytes: saida,
        tipo: TipoFonte::Cff,
        mapa_glifo,
        ordem,
        tamanho_original: tamanho_face(sfnt),
    })
}
