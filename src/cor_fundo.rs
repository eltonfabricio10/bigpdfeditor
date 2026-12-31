//! Cor de fundo das coberturas — a conta única da tela e da
//! cópia.
//!
//! Cobertura é o retângulo que apaga o original (foto que foi
//! movida, texto sob o bloco editado, X desmarcado): tem de ser
//! pintado com a cor do fundo que estava ali, senão parágrafo
//! dentro de célula colorida vira buraco branco. A tela amostra
//! a página renderizada (superfície Cairo); a cópia amostra a
//! página ORIGINAL renderizada pelo PDFium. Mesmos algoritmos,
//! duas entradas: BGRA de página inteira com largura, altura,
//! stride e a escala (pixels por ponto × fator de dispositivo).
//! A cópia só usava branco — o buraco branco aparecia no
//! arquivo salvo e não na tela.

use crate::modelo::{Bloco, Estado, Imagem, PaginaDoc};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

pub type Cor = (f64, f64, f64);

/// (deslocamento do topo, altura, cor) de cada faixa de fundo.
pub type FaixasCor = Vec<(f64, f64, Cor)>;

pub const BRANCO: Cor = (1.0, 1.0, 1.0);

/// Escala da amostragem na cópia (pixels por ponto). A tela
/// amostra no zoom em que o usuário está; a cor dominante de
/// um fundo liso não depende da resolução, então a cópia usa
/// uma resolução fixa de referência (144 dpi).
const ZOOM_AMOSTRA: f64 = 2.0;

/// Cor dominante de uma linha de pixels (BGRA pré-multiplicado,
/// alfa cheio porque a página é pintada sobre branco) e que
/// fração da linha foge dela — linha de texto tem muita fuga,
/// linha de fundo quase nenhuma, borda vertical pouquíssima.
pub fn cor_dominante_linha(linha: &[u8], passo_x: usize) -> (Cor, f64) {
    // Baldes de 4 bits por canal: fundo de verdade concentra,
    // antialias de letra espalha. Só os baldes tocados entram
    // na lista — zerar 4096 baldes por linha custava mais que
    // amostrar a linha.
    let mut amostras: Vec<(u8, u8, u8)> = Vec::new();
    let mut baldes: Vec<(usize, u32, u64, u64, u64)> = Vec::new();
    for px in linha.as_chunks::<4>().0.iter().step_by(passo_x.max(1)) {
        let (b, g, r) = (px[0], px[1], px[2]);
        amostras.push((r, g, b));
        let chave = (((r >> 4) as usize) << 8) | (((g >> 4) as usize) << 4) | (b >> 4) as usize;
        match baldes.iter_mut().find(|balde| balde.0 == chave) {
            Some(balde) => {
                balde.1 += 1;
                balde.2 += r as u64;
                balde.3 += g as u64;
                balde.4 += b as u64;
            }
            None => baldes.push((chave, 1, r as u64, g as u64, b as u64)),
        }
    }
    if amostras.is_empty() {
        return ((1.0, 1.0, 1.0), 0.0);
    }
    let &(_, n, sr, sg, sb) = baldes.iter().max_by_key(|b| b.1).unwrap();
    let cor = (
        sr as f64 / n as f64,
        sg as f64 / n as f64,
        sb as f64 / n as f64,
    );
    let fuga = amostras
        .iter()
        .filter(|&&(r, g, b)| {
            (r as f64 - cor.0).abs() > 36.0
                || (g as f64 - cor.1).abs() > 36.0
                || (b as f64 - cor.2).abs() > 36.0
        })
        .count();
    (
        (cor.0 / 255.0, cor.1 / 255.0, cor.2 / 255.0),
        fuga as f64 / amostras.len() as f64,
    )
}

/// Cor de fundo perto de uma área (linha logo acima ou logo
/// abaixo dela, a mais limpa das duas). É a cor da cobertura
/// que apaga o texto/imagem original: parágrafo dentro de
/// célula colorida não pode virar buraco branco ao editar.
/// `topo`/`pe` em pontos da folha como exibida; `zoom × fator`
/// converte ponto em pixel.
#[allow(clippy::too_many_arguments)] // Interface de buffer: dimensões, stride e escala são explícitos.
pub fn cor_fundo_perto_em(
    dados: &[u8],
    largura_px: i32,
    altura_px: i32,
    passo: usize,
    fator: f64,
    zoom: f64,
    topo: f64,
    pe: f64,
) -> Option<Cor> {
    if largura_px <= 0 || altura_px <= 0 || passo == 0 {
        return None;
    }
    let passo_x = ((largura_px / 256).max(1)) as usize;
    let mut melhor: Option<(f64, Cor)> = None;
    for y_pt in [topo - 4.0, pe + 4.0] {
        let y = (y_pt * zoom * fator).round() as i32;
        if y < 0 || y >= altura_px {
            continue;
        }
        let inicio = y as usize * passo;
        let Some(linha) = dados.get(inicio..inicio + (largura_px * 4) as usize) else {
            continue;
        };
        let (cor, fuga) = cor_dominante_linha(linha, passo_x);
        if melhor.map(|(f, _)| fuga < f).unwrap_or(true) {
            melhor = Some((fuga, cor));
        }
    }
    // Linha dominada por desenho não é fundo confiável.
    melhor.filter(|(fuga, _)| *fuga <= 0.5).map(|(_, cor)| cor)
}

/// Fundo em faixas horizontais dentro da área: pauta com faixa
/// cinza atrás do verso não pode virar buraco branco ao editar
/// — a cobertura pinta faixa a faixa com a cor dominante de
/// cada uma. Devolve (deslocamento do topo da faixa, altura,
/// cor), relativo ao topo da área.
#[allow(clippy::too_many_arguments)]
pub fn cores_fundo_faixas_em(
    dados: &[u8],
    largura_px: i32,
    altura_px: i32,
    passo: usize,
    fator: f64,
    esquerda: f64,
    direita: f64,
    topo: f64,
    pe: f64,
    zoom: f64,
    fundo: Cor,
) -> FaixasCor {
    if largura_px <= 0 || altura_px <= 0 || passo == 0 || pe <= topo {
        return Vec::new();
    }
    let passo_x = ((largura_px / 256).max(1)) as usize;
    let faixa: f64 = 6.0;
    let mut resultado = Vec::new();
    let mut y = topo;
    while y < pe {
        let altura_faixa = faixa.min(pe - y);
        let y_px = ((y + altura_faixa / 2.0) * zoom * fator).round() as i32;
        if y_px >= 0 && y_px < altura_px {
            // Só o trecho x do bloco: amostrar a página inteira
            // pegava a margem branca e a faixa cinza da pauta
            // virava buraco branco.
            let x0 = ((esquerda * zoom * fator).round() as i32).clamp(0, largura_px);
            let x1 = ((direita * zoom * fator).round() as i32).clamp(x0, largura_px);
            let inicio = y_px as usize * passo + x0 as usize * 4;
            let fim = y_px as usize * passo + x1 as usize * 4;
            if fim > inicio
                && let Some(linha) = dados.get(inicio..fim)
            {
                // Faixa densa de texto (título grosso): cor
                // dominante da faixa cobre igual. Fuga alta =
                // a faixa é o próprio texto denso: a dominante
                // seria a cor da letra. Cor longe do fundo de
                // perto também não é fundo: é letra.
                let (cor, fuga) = cor_dominante_linha(linha, passo_x);
                let distancia_fundo = ((cor.0 - fundo.0).powi(2)
                    + (cor.1 - fundo.1).powi(2)
                    + (cor.2 - fundo.2).powi(2))
                .sqrt();
                let cor = if fuga > 0.3 || distancia_fundo > 0.35 {
                    fundo
                } else {
                    cor
                };
                resultado.push((y - topo, altura_faixa, cor));
            }
        }
        y += faixa;
    }
    resultado
}

/// Página renderizada em BGRA (PDFium na cópia, Cairo na tela),
/// na escala `zoom × fator` pixels por ponto.
pub struct PaginaRenderizada {
    dados: Vec<u8>,
    largura_px: i32,
    altura_px: i32,
    passo: usize,
    fator: f64,
    zoom: f64,
}

impl PaginaRenderizada {
    pub fn new(
        dados: Vec<u8>,
        largura_px: i32,
        altura_px: i32,
        passo: usize,
        fator: f64,
        zoom: f64,
    ) -> Self {
        Self {
            dados,
            largura_px,
            altura_px,
            passo,
            fator,
            zoom,
        }
    }

    /// Página do documento aberto no PDFium, como exibida (giro
    /// e recorte da página aplicados pelo motor, igual à tela),
    /// em `zoom` pixels por ponto.
    pub fn do_pdfium(
        documento: &crate::pdfium::Documento,
        pagina: usize,
        zoom: f64,
    ) -> Option<Self> {
        let (largura, altura) = documento.tamanho_pagina(pagina).ok()?;
        let largura_px = (largura * zoom).ceil().max(1.0) as u32;
        let altura_px = (altura * zoom).ceil().max(1.0) as u32;
        let bitmap = documento.renderizar(pagina, largura_px, altura_px).ok()?;
        Some(Self::new(
            bitmap.bgra,
            bitmap.largura as i32,
            bitmap.altura as i32,
            bitmap.stride,
            1.0,
            // Escala real: o motor pode arredondar o tamanho em
            // pixels; a conta usa a que saiu, não a pedida.
            bitmap.largura as f64 / largura.max(1.0),
        ))
    }

    pub fn cor_fundo_perto(&self, topo: f64, pe: f64) -> Option<Cor> {
        cor_fundo_perto_em(
            &self.dados,
            self.largura_px,
            self.altura_px,
            self.passo,
            self.fator,
            self.zoom,
            topo,
            pe,
        )
    }

    pub fn cores_fundo_faixas(
        &self,
        esquerda: f64,
        direita: f64,
        topo: f64,
        pe: f64,
        fundo: Cor,
    ) -> FaixasCor {
        cores_fundo_faixas_em(
            &self.dados,
            self.largura_px,
            self.altura_px,
            self.passo,
            self.fator,
            esquerda,
            direita,
            topo,
            pe,
            self.zoom,
            fundo,
        )
    }
}

/// Fundos das páginas da cópia: página final → renderização da
/// página ORIGINAL de onde ela vem. Só as páginas com cobertura
/// que a tela pinta com cor amostrada são renderizadas; sem o
/// motor, fica vazio e a cobertura é branca (como era).
#[derive(Default)]
pub struct Fundos {
    paginas: HashMap<usize, Arc<PaginaRenderizada>>,
}

impl Fundos {
    pub fn da_pagina(&self, indice: usize) -> Option<Arc<PaginaRenderizada>> {
        self.paginas.get(&indice).cloned()
    }
}

/// Renderiza, no PDFium, as páginas originais das páginas finais
/// que têm cobertura com cor amostrada. Falha ao abrir ou
/// renderizar não impede o salvamento: a cobertura dessa
/// página sai branca.
pub fn carregar(
    original: &Path,
    senha: Option<&str>,
    finais: &[PaginaDoc],
    estado: &Estado,
) -> Fundos {
    // Só abre o motor se alguma página tem cobertura pintada
    // com cor amostrada: preencher campos não precisa disso.
    if !finais
        .iter()
        .enumerate()
        .any(|(indice, _)| precisa_fundo(estado, indice))
    {
        return Fundos::default();
    }
    let mut paginas = HashMap::new();
    if !crate::pdfium::disponivel() {
        return Fundos { paginas };
    }
    let Ok(documento) = crate::pdfium::Documento::abrir(original, senha) else {
        return Fundos { paginas };
    };
    for (indice, pagina_doc) in finais.iter().enumerate() {
        let Some(origem) = pagina_doc.origem else {
            continue;
        };
        if !precisa_fundo(estado, indice) {
            continue;
        }
        if let Some(pagina) = PaginaRenderizada::do_pdfium(&documento, origem, ZOOM_AMOSTRA) {
            paginas.insert(indice, Arc::new(pagina));
        }
    }
    Fundos { paginas }
}

/// Há cobertura nesta página final que a tela pinta com cor
/// amostrada? Foto original mexida/apagada (cor perto dela) ou
/// bloco editado sem grupo no fluxo (cor por faixa).
fn precisa_fundo(estado: &Estado, indice: usize) -> bool {
    fn imagem_mexida(imagem: &Imagem, indice: usize) -> bool {
        (imagem.cobrir_original.is_some() || imagem.original.is_some())
            && (imagem.pagina == indice
                || imagem.cobrir_pagina == Some(indice)
                || imagem
                    .original
                    .as_ref()
                    .map(|o| o.pagina == indice)
                    .unwrap_or(false))
    }
    fn bloco_editado(bloco: &Bloco, indice: usize) -> bool {
        !bloco.eh_inserido() && bloco.foi_editado() && bloco.pagina_original == indice
    }
    estado.imagens.iter().any(|i| imagem_mexida(i, indice))
        || estado.blocos.iter().any(|b| bloco_editado(b, indice))
}
