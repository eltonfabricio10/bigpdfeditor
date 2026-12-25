//! Parte de `conteudo.rs` quebrada por responsabilidade (módulo pequeno).
//!
//! Dicionário da página: recursos herdados dos pais, tamanho,
//! caixas (MediaBox/CropBox) e rotação — a ponte entre as
//! coordenadas do conteúdo e as da tela.

#![allow(unused_imports)]
use super::*;

use crate::modelo::Retangulo;

use lopdf::{Dictionary, Document, Object, ObjectId};

/// Recursos da página, mesclando os herdados dos pais por
/// categoria (o da página manda; o que falta vem do pai). Sem
/// isso, gravar os recursos na página apagava fonte/XObject
/// herdado do original.
pub fn recursos_pagina(doc: &Document, pagina_id: ObjectId) -> Dictionary {
    let mut mesclado = Dictionary::new();
    let mut atual = Some(pagina_id);
    for _ in 0..16 {
        let Some(id) = atual else { break };
        let Ok(dict) = doc.get_object(id).and_then(|o| o.as_dict()) else {
            break;
        };
        if let Ok(recursos) = dict.get(b"Resources") {
            let recursos = dicionario(doc, recursos);
            for (chave, valor) in recursos.iter() {
                if mesclado.get(chave).is_err() {
                    mesclado.set(chave.clone(), valor.clone());
                } else if let (Ok(atual_cat), Ok(nova_cat)) = (
                    mesclado.get(chave).map(|v| dicionario(doc, v)),
                    Ok::<Dictionary, ()>(dicionario(doc, valor)),
                ) {
                    // Categoria (Font/XObject/...): completa com o
                    // que só o pai tem.
                    let mut categoria = atual_cat;
                    for (nome, item) in nova_cat.iter() {
                        if categoria.get(nome).is_err() {
                            categoria.set(nome.clone(), item.clone());
                        }
                    }
                    mesclado.set(chave.clone(), Object::Dictionary(categoria));
                }
            }
        }
        atual = dict.get(b"Parent").and_then(|o| o.as_reference()).ok();
    }
    mesclado
}

pub fn tamanho_pagina(doc: &Document, pagina_id: ObjectId) -> (f64, f64) {
    let padrao = (595.0, 842.0);
    let mut atual = Some(pagina_id);
    for _ in 0..8 {
        let Some(id) = atual else { break };
        let Ok(dict) = doc.get_object(id).and_then(|o| o.as_dict()) else {
            break;
        };
        if let Ok(caixa) = dict.get(b"MediaBox")
            && let Ok(valores) = resolver(doc, caixa).as_array()
            && valores.len() == 4
        {
            let (x1, y1, x2, y2) = (
                numero(&valores[0]),
                numero(&valores[1]),
                numero(&valores[2]),
                numero(&valores[3]),
            );
            return ((x2 - x1).abs(), (y2 - y1).abs());
        }
        atual = dict.get(b"Parent").and_then(|o| o.as_reference()).ok();
    }
    padrao
}

/// Caixas e rotação da página: o que separa as coordenadas do
/// conteúdo (MediaBox, sem rotação) das da tela (CropBox exibido,
/// com Rotate aplicado — é assim que o motor PDFium entrega).
#[derive(Clone, Copy, Debug)]
pub struct CaixaPagina {
    pub media: (f64, f64),
    /// CropBox em coordenadas do PDF (x0, y0, x1, y1).
    pub crop: (f64, f64, f64, f64),
    pub rotacao: i64,
}

pub fn caixa_pagina(doc: &Document, pagina_id: ObjectId) -> CaixaPagina {
    let mut media = None;
    let mut crop = None;
    let mut rotacao = 0i64;
    let mut atual = Some(pagina_id);
    for _ in 0..8 {
        let Some(id) = atual else { break };
        let Ok(dict) = doc.get_object(id).and_then(|o| o.as_dict()) else {
            break;
        };
        let ler_caixa = |nome: &[u8]| -> Option<(f64, f64, f64, f64)> {
            let valores = resolver(doc, dict.get(nome).ok()?).as_array().ok()?;
            if valores.len() != 4 {
                return None;
            }
            Some((
                numero(&valores[0]),
                numero(&valores[1]),
                numero(&valores[2]),
                numero(&valores[3]),
            ))
        };
        if media.is_none() {
            media = ler_caixa(b"MediaBox");
        }
        if crop.is_none() {
            crop = ler_caixa(b"CropBox");
        }
        if rotacao == 0
            && let Ok(r) = dict.get(b"Rotate")
        {
            rotacao = numero(resolver(doc, r)) as i64;
        }
        atual = dict.get(b"Parent").and_then(|o| o.as_reference()).ok();
    }
    let media_caixa = media.unwrap_or((0.0, 0.0, 595.0, 842.0));
    CaixaPagina {
        media: (
            (media_caixa.2 - media_caixa.0).abs(),
            (media_caixa.3 - media_caixa.1).abs(),
        ),
        crop: crop.unwrap_or(media_caixa),
        rotacao: ((rotacao % 360) + 360) % 360,
    }
}

impl CaixaPagina {
    /// Tamanho da folha como exibida (com giro).
    pub fn tamanho_tela(&self) -> (f64, f64) {
        let (wc, hc) = self.crop_tamanho();
        if matches!(self.rotacao, 90 | 270) {
            (hc, wc)
        } else {
            (wc, hc)
        }
    }
    fn crop_tamanho(&self) -> (f64, f64) {
        (
            (self.crop.2 - self.crop.0).abs(),
            (self.crop.3 - self.crop.1).abs(),
        )
    }
    /// Área da tela (o que o usuário vê/clica) pras coordenadas do
    /// conteúdo, onde o desenho da cópia acontece.
    pub fn para_conteudo(&self, area: Retangulo) -> Retangulo {
        let (wc, hc) = self.crop_tamanho();
        let (x, y, w, h) = (area.x, area.y, area.largura, area.altura);
        let (xu, yu, wu, hu) = match self.rotacao {
            90 => (y, hc - x - w, h, w),
            180 => (wc - x - w, hc - y - h, w, h),
            270 => (wc - y - h, x, h, w),
            _ => (x, y, w, h),
        };
        Retangulo::new(xu + self.crop.0, yu + (self.media.1 - self.crop.3), wu, hu)
    }
    /// Área do conteúdo pras coordenadas da tela.
    pub fn para_tela(&self, area: Retangulo) -> Retangulo {
        let (wc, hc) = self.crop_tamanho();
        let xu = area.x - self.crop.0;
        let yu = area.y - (self.media.1 - self.crop.3);
        let (w, h) = (area.largura, area.altura);
        let (x, y, wt, ht) = match self.rotacao {
            90 => (hc - yu - h, xu, h, w),
            180 => (wc - xu - w, hc - yu - h, w, h),
            270 => (yu, wc - xu - w, h, w),
            _ => (xu, yu, w, h),
        };
        Retangulo::new(x, y, wt, ht)
    }
}
