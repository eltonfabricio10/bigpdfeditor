//! Ajustes de imagem: brilho, contraste, saturação, preto e
//! branco, transparência e corte. Mesma conta na prévia e na
//! cópia salva.

use crate::modelo::Imagem;

/// Aplica corte + ajustes, devolvendo (largura, altura, RGBA).
pub fn aplicar(imagem: &Imagem) -> (u32, u32, Vec<u8>) {
    let (largura, altura) = (imagem.largura_px.max(1), imagem.altura_px.max(1));
    if imagem.rgba.len() < (largura * altura * 4) as usize {
        return (largura, altura, imagem.rgba.to_vec());
    }
    // Corte relativo -> pixels.
    let (x0, y0, x1, y1) = match imagem.corte {
        Some(corte) => {
            let x0 = (corte.x.clamp(0.0, 1.0) * largura as f64) as u32;
            let y0 = (corte.y.clamp(0.0, 1.0) * altura as f64) as u32;
            let x1 = ((corte.x + corte.largura).clamp(0.0, 1.0) * largura as f64).ceil() as u32;
            let y1 = ((corte.y + corte.altura).clamp(0.0, 1.0) * altura as f64).ceil() as u32;
            (
                x0.min(largura - 1),
                y0.min(altura - 1),
                x1.clamp(x0 + 1, largura),
                y1.clamp(y0 + 1, altura),
            )
        }
        None => (0, 0, largura, altura),
    };
    let (nova_largura, nova_altura) = (x1 - x0, y1 - y0);
    let mut saida = Vec::with_capacity((nova_largura * nova_altura * 4) as usize);
    let brilho = imagem.brilho.clamp(-1.0, 1.0);
    let contraste = imagem.contraste.clamp(-1.0, 1.0);
    let fator_contraste = (1.0 + contraste) / (1.0 - contraste).max(0.01);
    let saturacao = imagem.saturacao.clamp(0.0, 2.0);
    let alfa = (1.0 - imagem.transparencia.clamp(0.0, 1.0)) as f32;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * largura + x) * 4) as usize;
            let (mut r, mut g, mut b) = (
                imagem.rgba[i] as f64 / 255.0,
                imagem.rgba[i + 1] as f64 / 255.0,
                imagem.rgba[i + 2] as f64 / 255.0,
            );
            // Brilho e contraste.
            for canal in [&mut r, &mut g, &mut b] {
                *canal = ((*canal - 0.5) * fator_contraste + 0.5 + brilho).clamp(0.0, 1.0);
            }
            // Saturação / preto e branco (luminância Rec. 601).
            let cinza = 0.299 * r + 0.587 * g + 0.114 * b;
            if imagem.preto_branco {
                r = cinza;
                g = cinza;
                b = cinza;
            } else {
                r = (cinza + (r - cinza) * saturacao).clamp(0.0, 1.0);
                g = (cinza + (g - cinza) * saturacao).clamp(0.0, 1.0);
                b = (cinza + (b - cinza) * saturacao).clamp(0.0, 1.0);
            }
            saida.push((r * 255.0).round() as u8);
            saida.push((g * 255.0).round() as u8);
            saida.push((b * 255.0).round() as u8);
            saida.push((imagem.rgba[i + 3] as f32 * alfa).round() as u8);
        }
    }
    (nova_largura, nova_altura, saida)
}
