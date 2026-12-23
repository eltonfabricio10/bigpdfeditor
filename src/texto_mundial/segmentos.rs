//! Parte de `texto_mundial.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::fonte::{Codificador, FontePronta};
use crate::fonte_sistema::{
    FonteSistema, embutir_glifos, estilo_fc, familia_fc, ler_fonte, localizar_formatacao,
};
use crate::modelo::Familia;
use gtk4::pango::{self, Script};
use lopdf::{Document, ObjectId};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

// ---------------------------------------------------------------------
// Segmentação: bidi (Pango) + script (Pango) + fonte por caractere.

/// Níveis bidi por caractere do texto (Pango, UAX #9).
/// Atenção: `pango_log2vis_get_embedding_levels` devolve um
/// nível por caractere Unicode, não por byte.
pub(super) fn niveis_bidi(texto: &str) -> Vec<u8> {
    let base = match pango::find_base_dir(texto) {
        pango::Direction::Rtl | pango::Direction::WeakRtl => pango::ffi::PANGO_DIRECTION_RTL,
        _ => pango::ffi::PANGO_DIRECTION_LTR,
    };
    unsafe {
        let mut base_dir = base;
        let niveis = pango::ffi::pango_log2vis_get_embedding_levels(
            texto.as_ptr() as *const std::ffi::c_char,
            texto.len() as i32,
            &mut base_dir,
        );
        if niveis.is_null() {
            return vec![0; texto.chars().count()];
        }
        let copia = std::slice::from_raw_parts(niveis, texto.chars().count()).to_vec();
        gtk4::glib::ffi::g_free(niveis as *mut std::ffi::c_void);
        copia
    }
}

/// Script de cada caractere (Pango ScriptIter sobre o texto).
pub(super) fn scripts_do_texto(texto: &str, caracteres: &[(usize, char)]) -> Vec<Script> {
    let mut scripts = vec![Script::Common; caracteres.len()];
    let com_nul = format!("{texto}\0");
    let Ok(gstr) = gtk4::glib::GStr::from_str_with_nul(&com_nul) else {
        return scripts;
    };
    let base = gstr.as_str().as_ptr() as usize;
    let mut iter = pango::ScriptIter::new(gstr);
    loop {
        let (inicio, fim, script) = iter.range();
        let inicio = inicio.as_str().as_ptr() as usize - base;
        let fim = fim.as_str().as_ptr() as usize - base;
        for (i, (pos, _)) in caracteres.iter().enumerate() {
            if *pos >= inicio && *pos < fim {
                scripts[i] = script;
            }
        }
        if !iter.next_range() {
            break;
        }
    }
    scripts
}

/// Caractere que gruda no anterior: marca combinante, ZWJ/ZWNJ,
/// seletor de variação, modificador de emoji, keycap.
pub(super) fn gruda_no_anterior(c: char) -> bool {
    let codigo = c as u32;
    matches!(codigo,
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x05BF
        | 0x05C1..=0x05C2 | 0x05C4..=0x05C7 | 0x0610..=0x061A
        | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4
        | 0x06E7..=0x06E8 | 0x06EA..=0x06ED | 0x0711 | 0x0730..=0x074A
        | 0x07A6..=0x07B0 | 0x07EB..=0x07F3 | 0x0816..=0x0819
        | 0x081B..=0x0823 | 0x0825..=0x0827 | 0x0829..=0x082D
        | 0x0859..=0x085B | 0x08D3..=0x08E1 | 0x08E3..=0x0902
        | 0x093A | 0x093C | 0x0941..=0x0948 | 0x094D | 0x0951..=0x0957
        | 0x0962..=0x0963 | 0x0981 | 0x09BC | 0x09C1..=0x09C4
        | 0x09CD | 0x09E2..=0x09E3 | 0x0A01..=0x0A02 | 0x0A3C
        | 0x0A41..=0x0A42 | 0x0A47..=0x0A48 | 0x0A4B..=0x0A4D
        | 0x0A51 | 0x0A70..=0x0A71 | 0x0A75 | 0x0A81..=0x0A82
        | 0x0ABC | 0x0AC1..=0x0AC5 | 0x0AC7..=0x0AC8 | 0x0ACD
        | 0x0AE2..=0x0AE3 | 0x0B01 | 0x0B3C | 0x0B3F | 0x0B41..=0x0B44
        | 0x0B4D | 0x0B56 | 0x0B62..=0x0B63 | 0x0B82 | 0x0BC0 | 0x0BCD
        | 0x0C3E..=0x0C40 | 0x0C46..=0x0C48 | 0x0C4A..=0x0C4D
        | 0x0C55..=0x0C56 | 0x0C62..=0x0C63 | 0x0C81 | 0x0CBC | 0x0CBF
        | 0x0CC6 | 0x0CCC..=0x0CCD | 0x0CE2..=0x0CE3 | 0x0D01
        | 0x0D41..=0x0D44 | 0x0D4D | 0x0D62..=0x0D63 | 0x0DCA
        | 0x0DD2..=0x0DD4 | 0x0DD6 | 0x0E31 | 0x0E34..=0x0E3A
        | 0x0E47..=0x0E4E | 0x0EB1 | 0x0EB4..=0x0EB9 | 0x0EBB..=0x0EBC
        | 0x0EC8..=0x0ECD | 0x0F18..=0x0F19 | 0x0F35 | 0x0F37 | 0x0F39
        | 0x0F71..=0x0F7E | 0x0F80..=0x0F84 | 0x0F86..=0x0F87
        | 0x0F8D..=0x0F97 | 0x0F99..=0x0FBC | 0x0FC6 | 0x102D..=0x1030
        | 0x1032..=0x1037 | 0x1039..=0x103A | 0x103D..=0x103E
        | 0x1058..=0x1059 | 0x105E..=0x1060 | 0x1071..=0x1074
        | 0x1082 | 0x1085..=0x1086 | 0x108D | 0x109D | 0x1160..=0x11FF
        | 0x135D..=0x135F | 0x1712..=0x1714 | 0x1732..=0x1734
        | 0x1752..=0x1753 | 0x1772..=0x1773 | 0x17B4..=0x17B5
        | 0x17B7..=0x17BD | 0x17C6 | 0x17C9..=0x17D3 | 0x17DD
        | 0x180B..=0x180E | 0x18A9 | 0x1920..=0x1922 | 0x1927..=0x1928
        | 0x1932 | 0x1939..=0x193B | 0x1A17..=0x1A18 | 0x1A1B | 0x1A56
        | 0x1A58..=0x1A5E | 0x1A60 | 0x1A62 | 0x1A65..=0x1A6C
        | 0x1A73..=0x1A7C | 0x1A7F | 0x1AB0..=0x1ABE | 0x1B00..=0x1B03
        | 0x1B34 | 0x1B36..=0x1B3A | 0x1B3C | 0x1B42 | 0x1B6B..=0x1B73
        | 0x1B80..=0x1B81 | 0x1BA2..=0x1BA5 | 0x1BA8..=0x1BA9 | 0x1BAB
        | 0x1BE6 | 0x1BE8..=0x1BE9 | 0x1BED | 0x1BEF..=0x1BF1
        | 0x1C2C..=0x1C33 | 0x1C36..=0x1C37 | 0x1CD0..=0x1CD2
        | 0x1CD4..=0x1CE0 | 0x1CE2..=0x1CE8 | 0x1CED | 0x1CF4
        | 0x1CF8..=0x1CF9 | 0x1DC0..=0x1DF5 | 0x1DFC..=0x1DFF
        | 0x200C..=0x200D | 0x20D0..=0x20F0 | 0x2CEF..=0x2CF1
        | 0x2D7F | 0x2DE0..=0x2DFF | 0x302A..=0x302D | 0x3099..=0x309A
        | 0xA66F..=0xA672 | 0xA674..=0xA67D | 0xA69E..=0xA69F
        | 0xA6F0..=0xA6F1 | 0xA802 | 0xA806 | 0xA80B | 0xA825..=0xA826
        | 0xA8C4 | 0xA8E0..=0xA8F1 | 0xA926..=0xA92D | 0xA947..=0xA951
        | 0xA980..=0xA982 | 0xA9B3 | 0xA9B6..=0xA9B9 | 0xA9BC
        | 0xA9E5 | 0xAA29..=0xAA2E | 0xAA31..=0xAA32 | 0xAA35..=0xAA36
        | 0xAA43 | 0xAA4C | 0xAA7C | 0xAAB0 | 0xAAB2..=0xAAB4
        | 0xAAB7..=0xAAB8 | 0xAABE..=0xAABF | 0xAAC1 | 0xAAEC..=0xAAED
        | 0xAAF6 | 0xABE5 | 0xABE8 | 0xABED | 0xFB1E | 0xFE00..=0xFE0F
        | 0xFE20..=0xFE2F | 0x101FD | 0x102E0 | 0x10376..=0x1037A
        | 0x10A01..=0x10A03 | 0x10A05..=0x10A06 | 0x10A0C..=0x10A0F
        | 0x10A38..=0x10A3A | 0x10A3F | 0x10AE5..=0x10AE6
        | 0x11001 | 0x11038..=0x11046 | 0x11070 | 0x11073 | 0x1107F..=0x11081
        | 0x110B3..=0x110B6 | 0x110B9..=0x110BA | 0x11100..=0x11102
        | 0x11127..=0x1112B | 0x1112D..=0x11134 | 0x11173 | 0x11180..=0x11181
        | 0x111B6..=0x111BE | 0x111CA..=0x111CC | 0x1122F..=0x11231
        | 0x11234 | 0x11236..=0x11237 | 0x112DF | 0x112E3..=0x112EA
        | 0x11300..=0x11301 | 0x1133C | 0x11340 | 0x11366..=0x1136C
        | 0x11370..=0x11374 | 0x11438..=0x1143F | 0x11442..=0x11444
        | 0x11446 | 0x114B3..=0x114B8 | 0x114BA | 0x114BF..=0x114C0
        | 0x114C2..=0x114C3 | 0x115B2..=0x115B5 | 0x115BC..=0x115BD
        | 0x115BF..=0x115C0 | 0x115DC..=0x115DD | 0x11633..=0x1163A
        | 0x1163D | 0x1163F..=0x11640 | 0x116AB | 0x116AD
        | 0x116B0..=0x116B5 | 0x116B7 | 0x1171D..=0x1171F
        | 0x11722..=0x11725 | 0x11727..=0x1172B | 0x11C30..=0x11C36
        | 0x11C38..=0x11C3D | 0x11C3F | 0x11C92..=0x11CA7
        | 0x11CAA..=0x11CB0 | 0x11CB2..=0x11CB3 | 0x11CB5..=0x11CB6
        | 0x16AF0..=0x16AF4 | 0x16B30..=0x16B36 | 0x16F8F..=0x16F92
        | 0x1BC9D..=0x1BC9E | 0x1BCA0..=0x1BCA3 | 0x1D167..=0x1D169
        | 0x1D173..=0x1D182 | 0x1D185..=0x1D18B | 0x1D1AA..=0x1D1AD
        | 0x1D242..=0x1D244 | 0x1DA00..=0x1DA36 | 0x1DA3B..=0x1DA6C
        | 0x1DA75 | 0x1DA84 | 0x1DA9B..=0x1DA9F | 0x1DAA1..=0x1DAAF
        | 0x1E8D0..=0x1E8D6 | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F
        | 0xE0100..=0xE01EF)
        || pango::is_zero_width(c)
}

/// Texto com moldagem de verdade (não é só trocar de fonte):
/// RTL, script complexo, marca combinante, sequência de emoji.
pub fn precisa_shaping(texto: &str) -> bool {
    texto.chars().any(|c| {
        pango::unichar_direction(c) == pango::Direction::Rtl
            || gruda_no_anterior(c)
            || matches!(c as u32, 0x0590..=0x08FF | 0x0900..=0x0D7F | 0x0E00..=0x0E7F
                | 0x0F00..=0x0FFF | 0x1000..=0x109F | 0x1780..=0x17FF
                | 0x1800..=0x18AF | 0x1F1E6..=0x1F1FF | 0xFB1D..=0xFDFF
                | 0xFE70..=0xFEFF)
    })
}

/// Run moldado em ordem visual (API de prova/teste e base do desenho).
#[derive(Clone, Debug)]
pub struct RunMoldado {
    pub fonte_nome: String,
    pub rtl: bool,
    pub nivel: u8,
    /// Trecho lógico do run.
    pub texto: String,
    /// (GID, texto do cluster, avanço em fração do tamanho).
    pub glifos: Vec<(u16, String, f64)>,
}

pub(super) struct Segmento {
    pub(super) texto: String,
    pub(super) nivel: u8,
    pub(super) fonte: Arc<FonteSistema>,
    pub(super) glifos: Vec<GlifoMoldado>,
}

pub(super) fn sanitizar(texto: &str) -> String {
    texto
        .chars()
        .map(|c| if c.is_control() && c != ' ' { ' ' } else { c })
        .collect()
}

/// Segmenta e molda o texto; devolve os segmentos em ordem visual.
/// `decisoes`: fonte já escolhida pra um segmento (chave texto+
/// nível), pra desenho repetir a escolha da embutida.
pub(super) fn moldar_segmentos(
    texto: &str,
    estilo: &Estilo,
    decisoes: &mut HashMap<String, String>,
    registrar_decisoes: bool,
) -> Option<Vec<Segmento>> {
    let texto = sanitizar(texto);
    if texto.trim().is_empty() {
        // Só espaço: um run na fonte preferida, se houver.
        let fonte = fonte_preferida(estilo)?;
        let glifos = moldar_run(&fonte, &texto, false, Script::Common)?;
        return Some(vec![Segmento {
            texto,
            nivel: 0,
            fonte,
            glifos,
        }]);
    }
    let caracteres: Vec<(usize, char)> = texto.char_indices().collect();
    let niveis = niveis_bidi(&texto);
    let scripts = scripts_do_texto(&texto, &caracteres);
    // Fonte por caractere.
    let preferida = fonte_preferida(estilo);
    let mut fontes: Vec<Option<Arc<FonteSistema>>> = vec![None; caracteres.len()];
    for (i, (_, c)) in caracteres.iter().enumerate() {
        if gruda_no_anterior(*c) && i > 0 {
            continue; // herda do anterior, abaixo
        }
        let proximo = caracteres.get(i + 1).map(|(_, p)| *p);
        if apresentacao_emoji(*c, proximo)
            && let Some(cor) = fonte_cor_para_char(*c, estilo)
        {
            fontes[i] = Some(cor);
            continue;
        }
        if let Some(fonte) = &preferida
            && fonte.glifo(*c).is_some()
        {
            fontes[i] = Some(fonte.clone());
            continue;
        }
        fontes[i] = fontes_que_cobrem(*c, estilo)
            .into_iter()
            .next()
            .or_else(|| fonte_cor_para_char(*c, estilo));
    }
    // Neutros/marcas: herdam a fonte vizinha que cobre; marca
    // herda a anterior mesmo sem cobertura própria (o HarfBuzz
    // compõe; se virar .notdef, a troca de fonte do run resolve).
    for i in 0..caracteres.len() {
        if fontes[i].is_some() {
            continue;
        }
        let c = caracteres[i].1;
        let anterior = (0..i).rev().find_map(|j| fontes[j].clone());
        let seguinte = (i + 1..caracteres.len()).find_map(|j| fontes[j].clone());
        fontes[i] = if gruda_no_anterior(c) {
            anterior.or(seguinte)
        } else if let Some(fonte) = &anterior {
            if fonte.glifo(c).is_some() {
                anterior
            } else if let Some(fonte) = &preferida {
                if fonte.glifo(c).is_some() {
                    preferida.clone()
                } else {
                    seguinte
                }
            } else {
                seguinte
            }
        } else if let Some(fonte) = &preferida {
            if fonte.glifo(c).is_some() {
                preferida.clone()
            } else {
                seguinte
            }
        } else {
            seguinte
        };
    }
    // Sem fonte pra algum caractere: usa a preferida (vai virar
    // .notdef visível, não "?") ou desiste se nem ela existe.
    let reserva = preferida
        .clone()
        .or_else(|| fontes.iter().flatten().next().cloned())?;
    for fonte in fontes.iter_mut() {
        if fonte.is_none() {
            *fonte = Some(reserva.clone());
        }
    }
    // Agrupa em runs (nível + script resolvido + fonte).
    let mut script_resolvido = scripts.clone();
    let mut ultimo = Script::Common;
    for script in script_resolvido.iter_mut() {
        if matches!(script, Script::Common | Script::Inherited) {
            *script = ultimo;
        } else {
            ultimo = *script;
        }
    }
    let mut ultimo = Script::Common;
    for script in script_resolvido.iter_mut().rev() {
        if matches!(script, Script::Common | Script::Inherited) {
            *script = ultimo;
        } else {
            ultimo = *script;
        }
    }
    pub(super) struct RunBruto {
        inicio: usize,
        fim: usize,
        nivel: u8,
        script: Script,
        fonte: Arc<FonteSistema>,
    }
    let mut runs: Vec<RunBruto> = Vec::new();
    for (i, (pos, c)) in caracteres.iter().enumerate() {
        let nivel = niveis.get(i).copied().unwrap_or(0);
        let fonte = fontes[i].clone().unwrap();
        let fim = pos + c.len_utf8();
        match runs.last_mut() {
            Some(run)
                if run.nivel == nivel
                    && run.script == script_resolvido[i]
                    && chave_fonte(&run.fonte) == chave_fonte(&fonte) =>
            {
                run.fim = fim;
            }
            _ => runs.push(RunBruto {
                inicio: *pos,
                fim,
                nivel,
                script: script_resolvido[i],
                fonte,
            }),
        }
    }
    // Molda cada run; .notdef inesperado tenta outra fonte que
    // cobre o caractere do cluster (sequência de emoji, por ex.).
    let mut segmentos: Vec<Segmento> = Vec::new();
    for run in runs {
        let trecho = texto[run.inicio..run.fim].to_string();
        let rtl = run.nivel % 2 == 1;
        let chave_decisao = format!("{}\u{1}{}", run.nivel, trecho);
        let mut fonte = run.fonte.clone();
        if let Some(nome) = decisoes.get(&chave_decisao) {
            // Repete a fonte decidida na embutida, se ela cobre o run.
            if let Some(alternativa) = trecho.chars().find(|c| !c.is_whitespace()).and_then(|c| {
                fontes_que_cobrem(c, estilo)
                    .into_iter()
                    .find(|f| chave_fonte(f) == *nome)
            }) {
                fonte = alternativa;
            }
        }
        let mut glifos = moldar_run(&fonte, &trecho, rtl, run.script)?;
        let tem_notdef = |glifos: &[GlifoMoldado]| {
            glifos.iter().any(|g| {
                g.gid == 0
                    && g.cluster
                        .chars()
                        .any(|c| !c.is_whitespace() && !gruda_no_anterior(c))
            })
        };
        if tem_notdef(&glifos)
            && !decisoes.contains_key(&chave_decisao)
            && let Some(c) = glifos
                .iter()
                .find(|g| g.gid == 0)
                .and_then(|g| g.cluster.chars().next())
        {
            for alternativa in fontes_que_cobrem(c, estilo) {
                if chave_fonte(&alternativa) == chave_fonte(&fonte) {
                    continue;
                }
                if let Some(novos) = moldar_run(&alternativa, &trecho, rtl, run.script)
                    && !tem_notdef(&novos)
                {
                    fonte = alternativa;
                    glifos = novos;
                    break;
                }
            }
        }
        if registrar_decisoes {
            decisoes.insert(chave_decisao, chave_fonte(&fonte));
        }
        segmentos.push(Segmento {
            texto: trecho,
            nivel: run.nivel,
            fonte,
            glifos,
        });
    }
    // Ordem visual: regra L2 do UAX #9 sobre os runs.
    let nivel_max = segmentos.iter().map(|s| s.nivel).max().unwrap_or(0);
    let nivel_min_impar = segmentos
        .iter()
        .map(|s| s.nivel)
        .filter(|n| n % 2 == 1)
        .min();
    if let Some(min_impar) = nivel_min_impar {
        for nivel in (min_impar..=nivel_max).rev() {
            let mut i = 0;
            while i < segmentos.len() {
                if segmentos[i].nivel >= nivel {
                    let inicio = i;
                    while i < segmentos.len() && segmentos[i].nivel >= nivel {
                        i += 1;
                    }
                    segmentos[inicio..i].reverse();
                } else {
                    i += 1;
                }
            }
        }
    }
    Some(segmentos)
}

/// Molda o texto e devolve os runs em ordem visual (prova/teste).
pub fn moldar_texto(
    texto: &str,
    familia: Familia,
    negrito: bool,
    italico: bool,
) -> Option<Vec<RunMoldado>> {
    let segmentos = moldar_segmentos(
        texto,
        &Estilo::de(familia, None, negrito, italico),
        &mut HashMap::new(),
        true,
    )?;
    Some(
        segmentos
            .into_iter()
            .map(|s| RunMoldado {
                fonte_nome: s.fonte.nome.clone(),
                rtl: s.nivel % 2 == 1,
                nivel: s.nivel,
                texto: s.texto,
                glifos: s
                    .glifos
                    .into_iter()
                    .map(|g| (g.gid, g.cluster, g.avanco))
                    .collect(),
            })
            .collect(),
    )
}

/// Largura moldada do texto, em fração do tamanho da fonte.
pub fn largura_moldada(
    texto: &str,
    familia: Familia,
    nome: Option<&str>,
    negrito: bool,
    italico: bool,
) -> Option<f64> {
    let segmentos = moldar_segmentos(
        texto,
        &Estilo::de(familia, nome, negrito, italico),
        &mut HashMap::new(),
        true,
    )?;
    Some(
        segmentos
            .iter()
            .flat_map(|s| s.glifos.iter())
            .map(|g| g.avanco)
            .sum(),
    )
}
