//! Parte de `cifrado.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::modelo::Modo;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use std::collections::HashSet;
use std::fmt;

pub fn info(doc: &Document) -> Result<Option<InfoCifrado>, ErroCifrado> {
    Ok(dicionario_cifra(doc)?.map(|d| InfoCifrado {
        algoritmo: d
            .filtro_fluxo
            .algoritmo()
            .or_else(|| d.filtro_texto.algoritmo())
            .or_else(|| d.filtro_anexos.algoritmo())
            .unwrap_or(AlgoritmoCifra::Nenhum),
        versao: d.versao,
        revisao: d.revisao,
        permissoes: d.permissoes,
        criptografa_metadados: d.criptografa_metadados,
    }))
}

pub fn eh_cifrado(doc: &Document) -> bool {
    // lopdf 0.48 tira o /Encrypt do trailer quando descriptografa
    // sozinho na leitura; o estado guarda que era cifrado.
    doc.trailer.get(b"Encrypt").is_ok() || doc.encryption_state.is_some()
}

/// Carrega o documento preservando `/ObjStm` cifrado: o reader do
/// lopdf tenta expandir o ObjStm na leitura, falha nos bytes
/// cifrados e descarta o objeto inteiro — com ele vão catálogo,
/// páginas ou Info que moram lá dentro. O filtro renomeia o tipo
/// do ObjStm que não abre pra `BPEObjStm`, o reader o mantém como
/// fluxo comum e [`descriptografar`] expande depois de abrir.
/// ObjStm em claro continua expandindo na leitura, como sempre.
pub fn carregar_documento(caminho: &std::path::Path) -> Result<Document, String> {
    carregar_filtrado(caminho, false)
}

/// Igual, mas pra LEITURA de estrutura (detecção): descarta os
/// bytes de imagem embutida, fonte embutida, anexo e metadados —
/// a detecção só precisa dos dicionários e do fluxo de conteúdo.
/// Num PDF escaneado de 182 MB isso corta o RSS da detecção de
/// ~2x o arquivo pra perto do buffer de leitura. NUNCA usar pra
/// salvar: a cópia sairia sem as imagens.
pub fn carregar_documento_leve(caminho: &std::path::Path) -> Result<Document, String> {
    carregar_filtrado(caminho, true)
}

pub(super) fn carregar_filtrado(caminho: &std::path::Path, leve: bool) -> Result<Document, String> {
    pub(super) fn filtrar(
        id: ObjectId,
        objeto: &mut Object,
        leve: bool,
    ) -> Option<(ObjectId, Object)> {
        if let Object::Stream(fluxo) = objeto {
            let tipo = fluxo
                .dict
                .get(b"Type")
                .and_then(|o| o.as_name())
                .map(|nome| nome.to_vec())
                .unwrap_or_default();
            if tipo == b"ObjStm" {
                let copia = fluxo.clone();
                if lopdf::ObjectStream::new(&copia).is_err() {
                    fluxo.dict.set("Type", Object::Name(b"BPEObjStm".to_vec()));
                }
            } else if leve {
                let subtipo = fluxo
                    .dict
                    .get(b"Subtype")
                    .and_then(|o| o.as_name())
                    .map(|nome| nome.to_vec())
                    .unwrap_or_default();
                let descartavel = subtipo == b"Image"
                    || tipo == b"EmbeddedFile"
                    || tipo == b"Metadata"
                    || fluxo.dict.get(b"Length1").is_ok();
                if descartavel {
                    // Antes de descartar: cobertura opaca de
                    // imagem pequena (SMask de moldura
                    // transparente) fica no dicionário, pra
                    // detecção saber que ela não rouba clique
                    // do texto de dentro.
                    if subtipo == b"Image"
                        && fluxo.content.len() < 512_000
                        && let Ok(bytes) = fluxo.decompressed_content()
                        && !bytes.is_empty()
                    {
                        let passo = (bytes.len() / 4096).max(1);
                        let mut total = 0usize;
                        let mut opacos = 0usize;
                        let mut i = 0;
                        while i < bytes.len() {
                            total += 1;
                            if bytes[i] > 32 {
                                opacos += 1;
                            }
                            i += passo;
                        }
                        fluxo.dict.set(
                            "BPECobertura",
                            Object::Real(opacos as f64 / total.max(1) as f64),
                        );
                    }
                    fluxo.content = Vec::new();
                    fluxo.dict.set("Length", Object::Integer(0));
                }
            }
        }
        // O lopdf ignora o retorno pros objetos normais (insere o
        // próprio objeto) e só usa pros de dentro de ObjStm, que
        // nunca são fluxos. Clonar fluxo grande aqui duplicava o
        // documento inteiro na memória (RSS 2x o arquivo).
        match objeto {
            Object::Stream(fluxo) if fluxo.content.len() > 4096 => Some((id, Object::Null)),
            _ => Some((id, objeto.clone())),
        }
    }
    pub(super) fn completo(id: ObjectId, objeto: &mut Object) -> Option<(ObjectId, Object)> {
        filtrar(id, objeto, false)
    }
    pub(super) fn leve_fn(id: ObjectId, objeto: &mut Object) -> Option<(ObjectId, Object)> {
        filtrar(id, objeto, true)
    }
    let filtro: fn(ObjectId, &mut Object) -> Option<(ObjectId, Object)> =
        if leve { leve_fn } else { completo };
    // lopdf 0.48 descriptografa sozinho na leitura (senha vazia
    // ou a fornecida) e, sem senha utilizável, nem entrega os
    // objetos. Quem manda na cifra aqui é este módulo
    // (permissões, recifrar igual, metadados, filtros), então o
    // `/Encrypt` do trailer é neutralizado nos bytes antes de
    // ler e restaurado depois: os objetos chegam cifrados,
    // como no lopdf antigo, e `descriptografar` faz o resto.
    let bytes = std::fs::read(caminho).map_err(|e| e.to_string())?;
    let mut bytes = bytes;
    if neutralizar_encrypt(&mut bytes) {
        let mut doc =
            Document::load_mem_with_options(&bytes, lopdf::LoadOptions::with_filter(filtro))
                .map_err(|e| e.to_string())?;
        if let Ok(valor) = doc.trailer.get(b"BPEEncr").cloned() {
            doc.trailer.remove(b"BPEEncr");
            doc.trailer.set("Encrypt", valor);
        }
        Ok(doc)
    } else {
        Document::load_with_options(caminho, lopdf::LoadOptions::with_filter(filtro))
            .map_err(|e| e.to_string())
    }
}

/// Renomeia `/Encrypt` do trailer (referência ou dicionário
/// direto) pra `/BPEEncr`, mesmo tamanho, sem mexer em
/// offsets. Só casa o padrão de trailer; texto comum da
/// página não é tocado.
pub(super) fn neutralizar_encrypt(bytes: &mut [u8]) -> bool {
    let padrao = b"/Encrypt";
    let mut achou = false;
    let mut i = 0;
    while i + padrao.len() <= bytes.len() {
        if &bytes[i..i + padrao.len()] == padrao {
            let depois = &bytes[i + padrao.len()..];
            let mut j = 0;
            while j < depois.len() && depois[j].is_ascii_whitespace() {
                j += 1;
            }
            let referencia = {
                let mut k = j;
                while k < depois.len() && depois[k].is_ascii_digit() {
                    k += 1;
                }
                k > j
                    && depois[k..].starts_with(b" ")
                    && depois[k + 1..]
                        .iter()
                        .take_while(|c| c.is_ascii_digit())
                        .count()
                        > 0
            };
            if referencia || depois[j..].starts_with(b"<<") {
                bytes[i..i + padrao.len()].copy_from_slice(b"/BPEEncr");
                achou = true;
            }
            i += padrao.len();
        } else {
            i += 1;
        }
    }
    achou
}
