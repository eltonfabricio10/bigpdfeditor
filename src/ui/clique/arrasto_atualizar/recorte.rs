//! Parte de `arrasto_atualizar.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

/// Recorta a região da imagem original da página renderizada em
/// alta resolução, pra poder mover/redimensionar/substituir.
pub(in super::super::super) fn recortar_imagem_original(
    a: &App,
    pagina: usize,
    area_original: Retangulo,
    nova_area: Retangulo,
) -> Option<Imagem> {
    let documento = a.documento.as_ref()?;
    // Pixels puros do objeto primeiro: recorte da página
    // renderizada assa dentro dela o que está por cima
    // (imagem da frente ia junto ao mexer na de trás).
    let (origem_pura, rotacao_pura) = match a.estado.paginas.get(pagina) {
        Some(doc) => (doc.origem, doc.rotacao),
        None => (Some(pagina), 0),
    };
    if rotacao_pura == 0
        && let Some(origem) = origem_pura
        && let Some((largura_px, altura_px, rgba)) = documento.pixels_imagem(origem, area_original)
    {
        // Nativo pequeno (logo de 10 px posto grande) borrava
        // com halo ao ampliar: sobe pro tamanho de tela pelo
        // vizinho mais próximo, borda seca igual ao original.
        let (largura_px, altura_px, rgba) = {
            let alvo_l = ((area_original.largura * 2.0) as u32).clamp(1, 3000);
            let alvo_a = ((area_original.altura * 2.0) as u32).clamp(1, 3000);
            if largura_px >= alvo_l && altura_px >= alvo_a {
                (largura_px, altura_px, rgba)
            } else {
                let mut ampliada = Vec::with_capacity((alvo_l * alvo_a * 4) as usize);
                for y in 0..alvo_a {
                    let sy = (y as u64 * altura_px as u64 / alvo_a as u64) as u32;
                    for x in 0..alvo_l {
                        let sx = (x as u64 * largura_px as u64 / alvo_l as u64) as u32;
                        let o = ((sy * largura_px + sx) * 4) as usize;
                        ampliada.extend_from_slice(&rgba[o..o + 4]);
                    }
                }
                (alvo_l, alvo_a, ampliada)
            }
        };
        return Some(Imagem {
            pagina,
            area: nova_area,
            largura_px,
            altura_px,
            rgba: rgba.into(),
            original: None,
            cobrir_original: Some(area_original),
            cobrir_pagina: Some(pagina),
            substituir: false,
            apagada: false,
            rotacao: 0,
            brilho: 0.0,
            contraste: 0.0,
            saturacao: 1.0,
            preto_branco: false,
            transparencia: 0.0,
            corte: None,
            sombra: 0.0,
            sombra_distancia: 8.0,
            sombra_direcao: 45.0,
            sombra_suavidade: 0.0,
        });
    }
    let zoom = 2.0;
    // Página final pode estar girada/inserida: renderiza a
    // original e gira igual à folha.
    let (origem, rotacao) = match a.estado.paginas.get(pagina) {
        Some(doc) => (doc.origem?, doc.rotacao),
        None => (pagina, 0),
    };
    let mut superficie =
        girar_superficie(renderizar_pagina(documento, origem, zoom, 1.0)?, rotacao);
    let (x0, y0) = (
        (area_original.x * zoom) as i32,
        (area_original.y * zoom) as i32,
    );
    let (largura, altura) = (
        (area_original.largura * zoom) as i32,
        (area_original.altura * zoom) as i32,
    );
    if largura <= 0 || altura <= 0 {
        return None;
    }
    let passo = superficie.stride();
    let dados = superficie.data().ok()?;
    let mut rgba = Vec::with_capacity((largura * altura * 4) as usize);
    for y in 0..altura {
        for x in 0..largura {
            let origem = ((y0 + y) * passo + (x0 + x) * 4) as usize;
            if origem + 3 < dados.len() {
                // BGRA pré-multiplicado -> RGBA.
                rgba.extend_from_slice(&[dados[origem + 2], dados[origem + 1], dados[origem], 255]);
            } else {
                rgba.extend_from_slice(&[255, 255, 255, 255]);
            }
        }
    }
    Some(Imagem {
        pagina,
        area: nova_area,
        largura_px: largura as u32,
        altura_px: altura as u32,
        rgba: rgba.into(),
        original: None,
        cobrir_original: Some(area_original),
        cobrir_pagina: Some(pagina),
        substituir: false,
        apagada: false,
        rotacao: 0,
        brilho: 0.0,
        contraste: 0.0,
        saturacao: 1.0,
        preto_branco: false,
        transparencia: 0.0,
        corte: None,
        sombra: 0.0,
        sombra_distancia: 8.0,
        sombra_direcao: 45.0,
        sombra_suavidade: 0.0,
    })
}
