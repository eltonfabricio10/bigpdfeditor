//! Assinatura guardada: fundo branco vira transparente.
//! Trabalha nos pixels RGBA, sem depender de biblioteca de imagem.

/// Torna transparente o que é branco/claro, com transição suave
/// pra borda do traço não ficar serrilhada.
pub fn branco_para_transparente(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let (r, g, b) = (px[0] as f64, px[1] as f64, px[2] as f64);
        // Quanto mais claro e menos saturado, mais fundo é.
        let minimo = r.min(g).min(b);
        let saturacao = r.max(g).max(b) - minimo;
        // Fundo é branco quase puro e sem cor. Traço cinza de
        // lápis (min ~180) continua opaco; só o branco some,
        // com transição suave entre 200 e 250.
        let fundo =
            ((minimo - 200.0) / 50.0).clamp(0.0, 1.0) * (1.0 - (saturacao / 80.0).clamp(0.0, 1.0));
        let alfa = ((1.0 - fundo) * 255.0).round() as u8;
        px[3] = px[3].min(alfa);
    }
}
