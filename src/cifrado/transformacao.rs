//! Parte de `cifrado.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::modelo::Modo;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use std::collections::HashSet;
use std::fmt;

// ---------------------------------------------------------------------
// Transformar strings e fluxos do documento inteiro
// ---------------------------------------------------------------------

pub(super) struct PlanoCifra {
    pub(super) filtro_fluxo: Filtro,
    pub(super) filtro_texto: Filtro,
    pub(super) filtro_anexos: Filtro,
    pub(super) objeto_encrypt: Option<ObjectId>,
    pub(super) criptografa_metadados: bool,
    pub(super) cifrar: bool,
}

pub(super) fn transformar(
    doc: &mut Document,
    chave: &[u8],
    plano: &PlanoCifra,
) -> Result<(), ErroCifrado> {
    let PlanoCifra {
        filtro_fluxo,
        filtro_texto,
        filtro_anexos,
        objeto_encrypt,
        criptografa_metadados,
        cifrar,
    } = *plano;
    let metadados_id = id_metadados(doc);
    let anexos = ids_anexos(doc);
    let mut objstms: Vec<ObjectId> = Vec::new();
    let mut xrefs: Vec<ObjectId> = Vec::new();
    let ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    for id in ids {
        if Some(id) == objeto_encrypt {
            continue;
        }
        let Some(objeto) = doc.objects.get_mut(&id) else {
            continue;
        };
        match objeto {
            Object::Stream(fluxo) => {
                let tipo = fluxo
                    .dict
                    .get(b"Type")
                    .and_then(|o| o.as_name())
                    .map(|n| n.to_vec())
                    .unwrap_or_default();
                if tipo == b"XRef" {
                    // Fluxo de xref nunca é cifrado; quem escreve
                    // gera outro. Ao descriptografar, sai do caminho.
                    if !cifrar {
                        xrefs.push(id);
                    }
                    continue;
                }
                if tipo == b"ObjStm" || tipo == b"BPEObjStm" {
                    if cifrar {
                        // Não deveria existir (foi expandido), mas
                        // se existir, cifra o conteúdo e pronto:
                        // quem escreve nem o grava.
                        let novo =
                            transformar_dados(filtro_fluxo, chave, id, &fluxo.content, true)?;
                        fluxo.set_content(novo);
                    } else {
                        objstms.push(id);
                    }
                    continue;
                }
                if Some(id) == metadados_id && !criptografa_metadados {
                    continue;
                }
                let filtro = if anexos.contains(&id) {
                    filtro_anexos
                } else {
                    filtro_fluxo
                };
                transformar_fluxo(fluxo, chave, id, filtro, filtro_texto, cifrar)?;
            }
            outro => {
                transformar_objeto(outro, chave, id, filtro_texto, cifrar)?;
            }
        }
    }
    if !cifrar {
        for id in xrefs {
            doc.objects.remove(&id);
        }
        // ObjStm: descriptografa, expande os objetos de dentro
        // (strings deles cifradas com o id de cada um) e remove.
        for id in objstms {
            let Some(Object::Stream(mut fluxo)) = doc.objects.remove(&id) else {
                continue;
            };
            let claro = transformar_dados(filtro_fluxo, chave, id, &fluxo.content, false)?;
            fluxo.set_content(claro);
            let expandido = lopdf::ObjectStream::new(&fluxo)
                .map_err(|e| ErroCifrado::Malformado(format!("ObjStm ilegível: {e}")))?;
            for (interno_id, interno) in expandido.objects {
                // String dentro de ObjStm não é cifrada à parte:
                // quem cifra é o fluxo do ObjStm, já aberto acima.
                doc.objects.entry(interno_id).or_insert(interno);
                if interno_id.0 > doc.max_id {
                    doc.max_id = interno_id.0;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn id_metadados(doc: &Document) -> Option<ObjectId> {
    let catalogo_id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .ok()?;
    let catalogo = doc.get_object(catalogo_id).and_then(|o| o.as_dict()).ok()?;
    catalogo
        .get(b"Metadata")
        .and_then(|o| o.as_reference())
        .ok()
}

/// Fluxos de arquivo embutido (valores de `/EF`), que usam o
/// filtro de anexos (`/EFF`) em vez do de fluxo.
pub(super) fn ids_anexos(doc: &Document) -> HashSet<ObjectId> {
    pub(super) fn coletar_dict(
        dict: &Dictionary,
        saida: &mut HashSet<ObjectId>,
        profundidade: usize,
    ) {
        if profundidade > 16 {
            return;
        }
        for (chave, valor) in dict.iter() {
            if chave == b"EF"
                && let Object::Dictionary(ef) = valor
            {
                for (_, alvo) in ef.iter() {
                    if let Object::Reference(id) = alvo {
                        saida.insert(*id);
                    }
                }
            }
            coletar(valor, saida, profundidade + 1);
        }
    }
    pub(super) fn coletar(objeto: &Object, saida: &mut HashSet<ObjectId>, profundidade: usize) {
        if profundidade > 16 {
            return;
        }
        match objeto {
            Object::Dictionary(dict) => coletar_dict(dict, saida, profundidade),
            Object::Array(itens) => {
                for item in itens {
                    coletar(item, saida, profundidade + 1);
                }
            }
            Object::Stream(fluxo) => coletar_dict(&fluxo.dict, saida, profundidade),
            _ => {}
        }
    }
    let mut saida = HashSet::new();
    for objeto in doc.objects.values() {
        coletar(objeto, &mut saida, 0);
    }
    saida
}

pub(super) fn transformar_fluxo(
    fluxo: &mut Stream,
    chave: &[u8],
    id: ObjectId,
    filtro: Filtro,
    filtro_texto: Filtro,
    cifrar: bool,
) -> Result<(), ErroCifrado> {
    // /Filter [/Crypt …] com DecodeParms /Name: este fluxo usa o
    // filtro nomeado (em geral /Identity nos metadados), não o
    // /StmF. Ao descriptografar, o Crypt sai da lista; ao recifrar
    // ele já não está lá e o /StmF assume — equivalente.
    let mut filtro_efetivo = filtro;
    if !cifrar && let Some(nome) = filtro_crypt_do_fluxo(fluxo) {
        filtro_efetivo = if nome == b"Identity" {
            Filtro::Nenhum
        } else {
            // Nome de filtro do /CF: sem o dicionário aqui, o
            // único caso real além de Identity é o próprio
            // filtro de fluxo. Qualquer outro é recusado na
            // leitura do /Encrypt? Não — recusa tipada aqui.
            return Err(ErroCifrado::NaoSuportado(format!(
                "fluxo com filtro Crypt {}",
                String::from_utf8_lossy(&nome)
            )));
        };
        remover_filtro_crypt(fluxo);
    }
    let novo = transformar_dados(filtro_efetivo, chave, id, &fluxo.content, cifrar)?;
    fluxo.set_content(novo);
    // Strings do dicionário do fluxo seguem o filtro de texto.
    let mut objeto = Object::Dictionary(std::mem::take(&mut fluxo.dict));
    let resultado = transformar_objeto(&mut objeto, chave, id, filtro_texto, cifrar);
    if let Object::Dictionary(dict) = objeto {
        fluxo.dict = dict;
    }
    resultado
}

/// Nome do filtro Crypt se o fluxo começa com `/Filter /Crypt`
/// (ou `[/Crypt …]`), com o `/Name` dos DecodeParms.
pub(super) fn filtro_crypt_do_fluxo(fluxo: &Stream) -> Option<Vec<u8>> {
    let filtros: Vec<Vec<u8>> = match fluxo.dict.get(b"Filter") {
        Ok(Object::Name(nome)) => vec![nome.clone()],
        Ok(Object::Array(itens)) => itens
            .iter()
            .filter_map(|o| o.as_name().ok().map(|n| n.to_vec()))
            .collect(),
        _ => return None,
    };
    if filtros.first().map(|f| f.as_slice()) != Some(b"Crypt".as_slice()) {
        return None;
    }
    let parms: Vec<Option<Dictionary>> = match fluxo.dict.get(b"DecodeParms") {
        Ok(Object::Dictionary(dict)) => vec![Some(dict.clone())],
        Ok(Object::Array(itens)) => itens
            .iter()
            .map(|item| match item {
                Object::Dictionary(dict) => Some(dict.clone()),
                _ => None,
            })
            .collect(),
        _ => vec![None],
    };
    match parms.first().cloned().flatten() {
        Some(dict) => dict
            .get(b"Name")
            .and_then(|o| o.as_name())
            .map(|n| n.to_vec())
            .ok()
            .or_else(|| Some(b"Identity".to_vec())),
        None => Some(b"Identity".to_vec()),
    }
}

pub(super) fn remover_filtro_crypt(fluxo: &mut Stream) {
    let filtros: Vec<Object> = match fluxo.dict.get(b"Filter") {
        Ok(Object::Array(itens)) => itens[1..].to_vec(),
        _ => Vec::new(),
    };
    let parms: Vec<Object> = match fluxo.dict.get(b"DecodeParms") {
        Ok(Object::Array(itens)) => itens[1..].to_vec(),
        _ => Vec::new(),
    };
    if filtros.is_empty() {
        fluxo.dict.remove(b"Filter");
        fluxo.dict.remove(b"DecodeParms");
    } else if filtros.len() == 1 {
        fluxo.dict.set("Filter", filtros[0].clone());
        match parms.first() {
            Some(Object::Dictionary(_)) => fluxo.dict.set("DecodeParms", parms[0].clone()),
            _ => {
                fluxo.dict.remove(b"DecodeParms");
            }
        }
    } else {
        fluxo.dict.set("Filter", Object::Array(filtros));
        if parms.iter().any(|p| matches!(p, Object::Dictionary(_))) {
            fluxo.dict.set("DecodeParms", Object::Array(parms));
        } else {
            fluxo.dict.remove(b"DecodeParms");
        }
    }
}

/// Strings dentro de dicionário/array (recursivo, com teto).
pub(super) fn transformar_objeto(
    objeto: &mut Object,
    chave: &[u8],
    id: ObjectId,
    filtro: Filtro,
    cifrar: bool,
) -> Result<(), ErroCifrado> {
    pub(super) fn interno(
        objeto: &mut Object,
        chave: &[u8],
        id: ObjectId,
        filtro: Filtro,
        cifrar: bool,
        profundidade: usize,
    ) -> Result<(), ErroCifrado> {
        if profundidade > 64 {
            return Err(ErroCifrado::Malformado(
                "objeto aninhado demais".to_string(),
            ));
        }
        match objeto {
            Object::String(bytes, formato) => {
                let novo = transformar_dados(filtro, chave, id, bytes, cifrar)?;
                *bytes = novo;
                if cifrar {
                    *formato = StringFormat::Hexadecimal;
                }
                Ok(())
            }
            Object::Dictionary(dict) => {
                // Dicionário de assinatura: o `/Contents` (a
                // assinatura em si) NÃO é cifrado, nos dois
                // sentidos (ISO 32000) — cifrar quebra a
                // assinatura e descriptografar o que já está em
                // claro corrompe os bytes dela.
                let assinatura = eh_dicionario_assinatura(dict);
                for (chave_dict, valor) in dict.iter_mut() {
                    if assinatura && chave_dict == b"Contents" {
                        continue;
                    }
                    interno(valor, chave, id, filtro, cifrar, profundidade + 1)?;
                }
                Ok(())
            }
            Object::Array(itens) => {
                for item in itens.iter_mut() {
                    interno(item, chave, id, filtro, cifrar, profundidade + 1)?;
                }
                Ok(())
            }
            Object::Stream(fluxo) => {
                // Fluxo dentro de objeto (não-indireto não existe no
                // PDF, mas o lopdf permite): trata como fluxo.
                let novo = transformar_dados(filtro, chave, id, &fluxo.content, cifrar)?;
                fluxo.set_content(novo);
                let mut objeto_dict = Object::Dictionary(std::mem::take(&mut fluxo.dict));
                let resultado = interno(
                    &mut objeto_dict,
                    chave,
                    id,
                    filtro,
                    cifrar,
                    profundidade + 1,
                );
                if let Object::Dictionary(dict) = objeto_dict {
                    fluxo.dict = dict;
                }
                resultado
            }
            _ => Ok(()),
        }
    }
    interno(objeto, chave, id, filtro, cifrar, 0)
}

/// Dicionário de assinatura digital (`/Type /Sig` ou
/// `/DocTimeStamp`, ou `/Filter` do handler com `/ByteRange`
/// e `/Contents`): o `/Contents` dele fica fora da cifra.
fn eh_dicionario_assinatura(dict: &Dictionary) -> bool {
    let tem_contents = matches!(dict.get(b"Contents"), Ok(Object::String(..)));
    let tem_byte_range = matches!(dict.get(b"ByteRange"), Ok(Object::Array(_)));
    if !tem_contents || !tem_byte_range {
        return false;
    }
    let tipo = dict.get(b"Type").and_then(|o| o.as_name()).ok();
    matches!(tipo, Some(b"Sig" | b"DocTimeStamp"))
        || dict.get(b"Filter").and_then(|o| o.as_name()).is_ok()
}

pub(super) fn transformar_dados(
    filtro: Filtro,
    chave: &[u8],
    id: ObjectId,
    dados: &[u8],
    cifrar: bool,
) -> Result<Vec<u8>, ErroCifrado> {
    match filtro {
        Filtro::Nenhum => Ok(dados.to_vec()),
        Filtro::Rc4 => {
            let chave_objeto = chave_objeto_antiga(chave, id, false);
            Ok(primitivas::rc4(&chave_objeto, dados))
        }
        Filtro::AesV2 => {
            let chave_objeto = chave_objeto_antiga(chave, id, true);
            aes_objeto(&chave_objeto, dados, cifrar)
        }
        Filtro::AesV3 => aes_objeto(chave, dados, cifrar),
    }
}

pub(super) fn chave_objeto_antiga(chave: &[u8], id: ObjectId, aes: bool) -> Vec<u8> {
    let mut entrada = Vec::with_capacity(chave.len() + 9);
    entrada.extend_from_slice(chave);
    entrada.extend_from_slice(&id.0.to_le_bytes()[..3]);
    entrada.extend_from_slice(&id.1.to_le_bytes()[..2]);
    if aes {
        entrada.extend_from_slice(b"sAlT");
    }
    let digest = primitivas::md5(&entrada);
    digest[..(chave.len() + 5).min(16)].to_vec()
}

pub(super) fn aes_objeto(chave: &[u8], dados: &[u8], cifrar: bool) -> Result<Vec<u8>, ErroCifrado> {
    if cifrar {
        let iv = aleatorio(16)?;
        let mut saida = iv.clone();
        saida.extend_from_slice(&primitivas::aes_cbc_cifrar(chave, &iv, dados));
        Ok(saida)
    } else {
        if dados.is_empty() {
            // Produtor que deixa string vazia sem cifrar.
            return Ok(Vec::new());
        }
        if dados.len() < 32 || !dados.len().is_multiple_of(16) {
            return Err(ErroCifrado::Malformado(
                "dados AES com tamanho inválido".to_string(),
            ));
        }
        primitivas::aes_cbc_decifrar(chave, &dados[..16], &dados[16..])
            .ok_or_else(|| ErroCifrado::Malformado("preenchimento AES inválido".to_string()))
    }
}

pub(super) fn aleatorio(n: usize) -> Result<Vec<u8>, ErroCifrado> {
    use std::io::Read;
    let mut buffer = vec![0u8; n];
    let mut arquivo = std::fs::File::open("/dev/urandom")
        .map_err(|e| ErroCifrado::Malformado(format!("sem aleatoriedade: {e}")))?;
    arquivo
        .read_exact(&mut buffer)
        .map_err(|e| ErroCifrado::Malformado(format!("sem aleatoriedade: {e}")))?;
    Ok(buffer)
}
