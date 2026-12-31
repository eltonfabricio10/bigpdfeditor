//! Marcador de bloco redesenhado na cópia (/BPE): texto
//! exato (Enter incluso), âncoras, área, tamanho,
//! espaçamento e alinhamento. Reabrir a cópia relê o
//! bloco separado do vizinho sobreposto e com a quebra
//! preservada — pela geometria sozinha, bloco movido
//! sobre a vizinha fundia com ela e o Enter entre linhas
//! relia como espaço. Leitores externos ignoram.

#![allow(unused_imports)]
use super::*;
use crate::modelo::Bloco;

/// Envolve as ops do redesenho no marcador do bloco.
pub(super) fn envolver_marcador(
    bloco: &Bloco,
    area_desenho: Option<Retangulo>,
    ancoras_desenhadas: &[(f64, f64)],
    base_ops: Vec<Operation>,
) -> Vec<Operation> {
    if base_ops.is_empty() || bloco.texto.trim().is_empty() {
        return base_ops;
    }
    let mut texto_marcador: Vec<u8> = vec![0xFE, 0xFF];
    for unidade in bloco.texto.encode_utf16() {
        texto_marcador.extend_from_slice(&unidade.to_be_bytes());
    }
    let mut propriedades = Dictionary::new();
    propriedades.set(
        "ActualText",
        Object::String(texto_marcador.clone(), lopdf::StringFormat::Hexadecimal),
    );
    propriedades.set(
        "BPETexto",
        Object::String(texto_marcador, lopdf::StringFormat::Hexadecimal),
    );
    let ancoras: Vec<Object> = if !ancoras_desenhadas.is_empty() {
        ancoras_desenhadas
            .iter()
            .flat_map(|(x, base_y)| [Object::Real(*x), Object::Real(*base_y)])
            .collect()
    } else {
        bloco
            .ancoras_linhas
            .iter()
            .flat_map(|(x, base_y)| {
                [
                    Object::Real(x + bloco.deslocamento.0),
                    Object::Real(base_y + bloco.deslocamento.1),
                ]
            })
            .collect()
    };
    propriedades.set("BPEAncoras", Object::Array(ancoras));
    if let Some(area) = area_desenho {
        propriedades.set(
            "BPEArea",
            Object::Array(vec![
                Object::Real(area.x),
                Object::Real(area.y),
                Object::Real(area.largura),
                Object::Real(area.altura),
            ]),
        );
    }
    propriedades.set("BPETamanho", Object::Real(bloco.formato.tamanho));
    propriedades.set(
        "BPEEspacamento",
        Object::Real(bloco.formato.espacamento_linhas),
    );
    propriedades.set(
        "BPEAlinhamento",
        Object::Integer(match bloco.formato.alinhamento {
            crate::modelo::Alinhamento::Esquerda => 0,
            crate::modelo::Alinhamento::Centro => 1,
            crate::modelo::Alinhamento::Direita => 2,
            crate::modelo::Alinhamento::Justificado => 3,
        }),
    );
    let mut ops = vec![Operation::new(
        "BDC",
        vec![
            Object::Name(b"BPE".to_vec()),
            Object::Dictionary(propriedades),
        ],
    )];
    ops.extend(base_ops);
    ops.push(Operation::new("EMC", vec![]));
    ops
}

/// Texto do marcador /BPE de uma op BDC, se for ele.
pub(super) fn texto_marcador_op(op: &Operation) -> Option<String> {
    if op.operator != "BDC"
        || !op
            .operands
            .first()
            .and_then(|o| o.as_name().ok())
            .is_some_and(|nome| nome == b"BPE")
    {
        return None;
    }
    let propriedades = op.operands.get(1).and_then(|o| o.as_dict().ok())?;
    let Ok(Object::String(bytes, _)) = propriedades.get(b"BPETexto") else {
        return None;
    };
    let unidades: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|par| u16::from_be_bytes(*par))
        .collect();
    Some(
        String::from_utf16_lossy(&unidades)
            .trim_start_matches('\u{feff}')
            .to_string(),
    )
}

/// Caixa do marcador justa na tinta da linha redesenhada
/// (ver uso em `pagina_reconstruir`).
pub(super) fn caixa_tinta(bloco: &Bloco, x_linha: f64, y: f64, largura_total: f64) -> Retangulo {
    // Área do marcador justa na tinta, não na
    // caixa da linha (base-0,75tam, altura
    // 1,15tam): B5 com Enter relia y994 h132 pra
    // tinta de h112 e a seleção sobrava em volta.
    // Topo/fundo vêm da tinta original medida
    // contra a base (caligrafia: topo ~0,67tam,
    // fundo ~0); sem âncora, o padrão da tinta.
    let (topo_tinta, fundo_tinta) = if bloco.ancoras_linhas.is_empty()
        || bloco.formato_original.tamanho <= 0.0
    {
        (0.67, 0.08)
    } else {
        let tam = bloco.formato_original.tamanho;
        (
            ((bloco.ancoras_linhas[0].1 - bloco.area.y) / tam).clamp(0.45, 0.9),
            ((bloco.area.baixo() - bloco.ancoras_linhas.last().unwrap().1) / tam).clamp(0.02, 0.4),
        )
    };
    Retangulo::new(
        x_linha,
        y + (0.75 - topo_tinta) * bloco.formato.tamanho,
        largura_total.max(1.0),
        (topo_tinta + fundo_tinta) * bloco.formato.tamanho,
    )
}
