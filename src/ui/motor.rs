//! Camada da interface sobre o motor PDFium
//! (`bigpdfeditor::pdfium`): abrir, tamanho, renderizar no
//! Cairo, linhas e imagens da página. Substitui a antiga
//! ligação antiga com o Poppler-GLib — nenhum link com ele sobra.
//!
//! Se a `libpdfium.so` faltar, abrir devolve o erro curto em
//! português do motor e a janela mostra no status, sem crash:
//! o resto do programa (configurações, menu) continua de pé.

use bigpdfeditor::modelo::Retangulo;
use bigpdfeditor::pdfium::{self, Trecho};
use std::path::Path;

pub struct Documento {
    interno: pdfium::Documento,
    pub paginas: usize,
    pub pode_modificar: bool,
    pub pode_preencher: bool,
}

impl Documento {
    pub fn abrir_com_senha(caminho: &Path, senha: Option<&str>) -> Result<Documento, String> {
        let interno = pdfium::Documento::abrir(caminho, senha)?;
        let permissoes = interno.permissoes();
        Ok(Documento {
            paginas: interno.numero_paginas(),
            pode_modificar: permissoes.modificar,
            // Quem pode modificar pode preencher; o bit próprio
            // de preencher vale sozinho (formulário liberado).
            pode_preencher: permissoes.preencher || permissoes.modificar,
            interno,
        })
    }

    pub fn tamanho_pagina(&self, indice: usize) -> (f64, f64) {
        self.interno
            .tamanho_pagina(indice)
            .unwrap_or((595.0, 842.0))
    }

    /// Página renderizada como superfície Cairo no zoom dado
    /// (pixels = pontos × zoom). `None` se o tamanho estoura o
    /// teto ou o motor não renderizou — a folha mostra branco
    /// em vez de travar.
    pub fn superficie(&self, indice: usize, zoom: f64) -> Option<gtk4::cairo::ImageSurface> {
        let (largura, altura) = self.tamanho_pagina(indice);
        if largura * zoom > 6000.0 || altura * zoom > 6000.0 {
            return None;
        }
        let w = (largura * zoom).ceil().max(1.0) as u32;
        let h = (altura * zoom).ceil().max(1.0) as u32;
        let bitmap = self.interno.renderizar(indice, w, h).ok()?;
        let passo = gtk4::cairo::Format::ARgb32
            .stride_for_width(w)
            .unwrap_or(w as i32 * 4);
        let mut dados = vec![0u8; (passo * h as i32) as usize];
        // PDFium entrega BGRA; Cairo ARgb32 em little-endian é
        // BGRA pré-multiplicado — fundo branco opaco, alfa 255,
        // então a cópia linha a linha já é a superfície certa.
        let copia = (w as usize * 4).min(bitmap.stride);
        for y in 0..h as usize {
            let origem = y * bitmap.stride;
            let destino = y * passo as usize;
            if origem + copia <= bitmap.bgra.len() && destino + copia <= dados.len() {
                dados[destino..destino + copia]
                    .copy_from_slice(&bitmap.bgra[origem..origem + copia]);
            }
        }
        let superficie = gtk4::cairo::ImageSurface::create_for_data(
            dados,
            gtk4::cairo::Format::ARgb32,
            w as i32,
            h as i32,
            passo,
        )
        .ok()?;
        superficie.flush();
        Some(superficie)
    }

    /// Trechos de texto da página com fonte/tamanho/cor reais.
    pub fn trechos(&self, indice: usize) -> Vec<Trecho> {
        self.interno.trechos(indice).unwrap_or_default()
    }

    /// Pixels puros da imagem original na área (sem o que está
    /// por cima dela na página).
    pub fn pixels_imagem(&self, indice: usize, area: Retangulo) -> Option<(u32, u32, Vec<u8>)> {
        self.interno.pixels_imagem(indice, area).ok().flatten()
    }

    /// Áreas das imagens que já estão na página.
    pub fn imagens(&self, indice: usize) -> Vec<Retangulo> {
        self.interno
            .imagens(indice)
            .unwrap_or_default()
            .into_iter()
            .map(|imagem| imagem.area)
            .collect()
    }
}
