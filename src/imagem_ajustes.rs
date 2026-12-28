//! Ajustes de imagem: brilho, contraste, saturação, preto e
//! branco, transparência e corte. Mesma conta na prévia e na
//! cópia salva — a prévia roda em resolução de tela
//! ([`aplicar_previa`]) e a cópia reduz a foto pra ~300 dpi
//! do tamanho posto na página ([`aplicar_copia`], decisão de
//! produto em 2026-12-23: sem perda pesava 7,2 MB).
//!
//! Desempenho medido (avaliação libvips, 2026-12-23): sem
//! ajuste/corte o loop é pulado (identidade custava 108 ms no
//! teto real de 2000 px) e o resto é LUT inteiro de 256
//! entradas + saturação em ponto fixo no lugar de f64 por
//! pixel (127 ms → 47 ms em 1 thread no teto real, erro
//! máximo de 1/255 contra a conta em f64).

use crate::modelo::Imagem;

/// Limites do corte em pixels: (x0, y0, x1, y1).
fn limites_corte(imagem: &Imagem, largura: u32, altura: u32) -> (u32, u32, u32, u32) {
    match imagem.corte {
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
    }
}

/// Sem ajuste de pixel nenhum (sombra não é pixel: é desenho).
fn sem_ajuste(imagem: &Imagem) -> bool {
    imagem.brilho.abs() <= 0.001
        && imagem.contraste.abs() <= 0.001
        && (imagem.saturacao - 1.0).abs() <= 0.001
        && !imagem.preto_branco
        && imagem.transparencia.abs() <= 0.001
}

/// Tabelas do ajuste: brilho/contraste afim por canal e alfa,
/// 256 entradas em ponto fixo ×16 (a precisão extra mantém
/// o erro ≤ 1/255 mesmo com saturação alta); saturação ×256.
struct Tabelas {
    canal: [u16; 256],
    alfa: [u8; 256],
    saturacao_q8: i32,
    preto_branco: bool,
}

impl Tabelas {
    fn novas(imagem: &Imagem) -> Tabelas {
        let brilho = imagem.brilho.clamp(-1.0, 1.0);
        let contraste = imagem.contraste.clamp(-1.0, 1.0);
        let fator = (1.0 + contraste) / (1.0 - contraste).max(0.01);
        let alfa = 1.0 - imagem.transparencia.clamp(0.0, 1.0);
        let mut canal = [0u16; 256];
        let mut tabela_alfa = [0u8; 256];
        for (i, entrada) in canal.iter_mut().enumerate() {
            let v = i as f64 / 255.0;
            *entrada =
                (((v - 0.5) * fator + 0.5 + brilho).clamp(0.0, 1.0) * 255.0 * 16.0).round() as u16;
            tabela_alfa[i] = (i as f64 * alfa).round() as u8;
        }
        Tabelas {
            canal,
            alfa: tabela_alfa,
            saturacao_q8: (imagem.saturacao.clamp(0.0, 2.0) * 256.0).round() as i32,
            preto_branco: imagem.preto_branco,
        }
    }

    #[inline]
    fn pixel(&self, r: u8, g: u8, b: u8, a: u8) -> [u8; 4] {
        let (r, g, b) = (
            self.canal[r as usize] as i32,
            self.canal[g as usize] as i32,
            self.canal[b as usize] as i32,
        );
        // Luminância Rec. 601 em ponto fixo sobre os canais
        // ×16 (19595+38470+7471 = 65536).
        let cinza = (19595 * r + 38470 * g + 7471 * b + 32768) >> 16;
        let (r, g, b) = if self.preto_branco {
            (cinza, cinza, cinza)
        } else if self.saturacao_q8 == 256 {
            (r, g, b)
        } else {
            let ajustar = |canal: i32| {
                (cinza + (((canal - cinza) * self.saturacao_q8) >> 8)).clamp(0, 255 * 16)
            };
            (ajustar(r), ajustar(g), ajustar(b))
        };
        let sair = |canal: i32| ((canal + 8) >> 4).clamp(0, 255) as u8;
        [sair(r), sair(g), sair(b), self.alfa[a as usize]]
    }
}

/// Aplica corte + ajustes, devolvendo (largura, altura, RGBA).
/// Resolução cheia: é o caminho da cópia salva.
pub fn aplicar(imagem: &Imagem) -> (u32, u32, Vec<u8>) {
    let (largura, altura) = (imagem.largura_px.max(1), imagem.altura_px.max(1));
    if imagem.rgba.len() < (largura * altura * 4) as usize {
        return (largura, altura, imagem.rgba.to_vec());
    }
    let (x0, y0, x1, y1) = limites_corte(imagem, largura, altura);
    let (nova_largura, nova_altura) = (x1 - x0, y1 - y0);
    if sem_ajuste(imagem) {
        // Identidade: só copia as linhas do corte, sem loop
        // de ajuste por pixel.
        if x0 == 0 && x1 == largura && y0 == 0 && y1 == altura {
            return (largura, altura, imagem.rgba.to_vec());
        }
        let mut saida = Vec::with_capacity((nova_largura * nova_altura * 4) as usize);
        for y in y0..y1 {
            let inicio = ((y * largura + x0) * 4) as usize;
            saida.extend_from_slice(&imagem.rgba[inicio..inicio + (nova_largura * 4) as usize]);
        }
        return (nova_largura, nova_altura, saida);
    }
    let tabelas = Tabelas::novas(imagem);
    let mut saida = Vec::with_capacity((nova_largura * nova_altura * 4) as usize);
    for y in y0..y1 {
        let linha = ((y * largura + x0) * 4) as usize;
        for pixel in imagem.rgba[linha..linha + (nova_largura * 4) as usize]
            .as_chunks::<4>()
            .0
        {
            saida.extend_from_slice(&tabelas.pixel(pixel[0], pixel[1], pixel[2], pixel[3]));
        }
    }
    (nova_largura, nova_altura, saida)
}

/// Prévia em resolução de tela: reduz a região do corte pra
/// no máximo `max_largura`×`max_altura` (média de área com
/// amostragem limitada) e só então aplica os ajustes — tick
/// de slider não paga a resolução cheia. A cópia continua
/// cheia via [`aplicar`]; quem chama guarda o alvo da tela.
pub fn aplicar_previa(imagem: &Imagem, max_largura: u32, max_altura: u32) -> (u32, u32, Vec<u8>) {
    reduzir(imagem, max_largura, max_altura, true)
}

/// Cópia salva: foto reduzida pra ~300 dpi do tamanho posto
/// na página (área em pt × 300/72), média de área cheia.
/// Só reduz, nunca amplia: imagem já menor que o alvo sai
/// como está. Máscara de transparência de verdade
/// (assinatura) não reduz — borda do traço não degrada;
/// transparência uniforme reduz normal, o alfa é constante.
pub fn aplicar_copia(imagem: &Imagem) -> (u32, u32, Vec<u8>) {
    let (mut largura_pt, mut altura_pt) = (imagem.area.largura, imagem.area.altura);
    if matches!(imagem.rotacao.rem_euclid(360), 90 | 270) {
        std::mem::swap(&mut largura_pt, &mut altura_pt);
    }
    let alvo = |pt: f64| ((pt.max(1.0) * 300.0 / 72.0).round() as u32).max(1);
    if mascara_transparencia(imagem) {
        return aplicar(imagem);
    }
    reduzir(imagem, alvo(largura_pt), alvo(altura_pt), false)
}

/// Alfa variando de verdade (assinatura/recorte): tem pixel
/// transparente e pixel (quase) opaco ao mesmo tempo.
fn mascara_transparencia(imagem: &Imagem) -> bool {
    let (mut minimo, mut maximo) = (255u8, 0u8);
    for px in imagem.rgba.as_chunks::<4>().0 {
        minimo = minimo.min(px[3]);
        maximo = maximo.max(px[3]);
        if minimo < 250 && maximo >= 250 {
            return true;
        }
    }
    false
}

fn reduzir(
    imagem: &Imagem,
    max_largura: u32,
    max_altura: u32,
    amostra_limitada: bool,
) -> (u32, u32, Vec<u8>) {
    let (largura, altura) = (imagem.largura_px.max(1), imagem.altura_px.max(1));
    if imagem.rgba.len() < (largura * altura * 4) as usize {
        return (largura, altura, imagem.rgba.to_vec());
    }
    let (x0, y0, x1, y1) = limites_corte(imagem, largura, altura);
    let (corte_largura, corte_altura) = (x1 - x0, y1 - y0);
    let max_largura = max_largura.max(1);
    let max_altura = max_altura.max(1);
    if corte_largura <= max_largura && corte_altura <= max_altura {
        return aplicar(imagem);
    }
    let escala =
        (max_largura as f64 / corte_largura as f64).min(max_altura as f64 / corte_altura as f64);
    let nova_largura = ((corte_largura as f64 * escala).round() as u32).clamp(1, max_largura);
    let nova_altura = ((corte_altura as f64 * escala).round() as u32).clamp(1, max_altura);
    let tabelas = (!sem_ajuste(imagem)).then(|| Tabelas::novas(imagem));
    let mut saida = Vec::with_capacity((nova_largura * nova_altura * 4) as usize);
    for oy in 0..nova_altura {
        // Bloco de origem deste pixel de saída.
        let by0 = y0 + (oy as u64 * corte_altura as u64 / nova_altura as u64) as u32;
        let by1 = (y0 + ((oy as u64 + 1) * corte_altura as u64 / nova_altura as u64) as u32)
            .max(by0 + 1)
            .min(y1);
        for ox in 0..nova_largura {
            let bx0 = x0 + (ox as u64 * corte_largura as u64 / nova_largura as u64) as u32;
            let bx1 = (x0 + ((ox as u64 + 1) * corte_largura as u64 / nova_largura as u64) as u32)
                .max(bx0 + 1)
                .min(x1);
            // Média do bloco. Prévia amostra no máximo 4×4
            // pontos (tick de slider); cópia média cheia.
            let passo_x = if amostra_limitada {
                ((bx1 - bx0) / 4).max(1)
            } else {
                1
            };
            let passo_y = if amostra_limitada {
                ((by1 - by0) / 4).max(1)
            } else {
                1
            };
            let (mut soma, mut n) = ([0u32; 4], 0u32);
            let mut y = by0;
            while y < by1 {
                let mut x = bx0;
                while x < bx1 {
                    let i = ((y * largura + x) * 4) as usize;
                    for (canal, valor) in soma.iter_mut().zip(&imagem.rgba[i..i + 4]) {
                        *canal += *valor as u32;
                    }
                    n += 1;
                    x += passo_x;
                }
                y += passo_y;
            }
            let media = [
                (soma[0] / n) as u8,
                (soma[1] / n) as u8,
                (soma[2] / n) as u8,
                (soma[3] / n) as u8,
            ];
            match &tabelas {
                Some(tabelas) => {
                    saida.extend_from_slice(&tabelas.pixel(media[0], media[1], media[2], media[3]))
                }
                None => saida.extend_from_slice(&media),
            }
        }
    }
    (nova_largura, nova_altura, saida)
}
