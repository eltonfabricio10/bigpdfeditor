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

/// Renomeia `/Encrypt` pra `/BPEEncr`, mesmo tamanho, sem
/// mexer em offsets — SÓ a chave real do dicionário do
/// trailer (tabela xref) ou do dicionário do fluxo xref,
/// seguindo a cadeia `startxref`/`/Prev`/`/XRefStm`.
///
/// A varredura antiga casava `/Encrypt 12 0 R` em qualquer
/// lugar do arquivo: texto da página, anexo embutido ou
/// metadado com esse trecho saíam renomeados (conteúdo
/// corrompido) e um PDF sem cifra era tratado como cifrado.
/// Aqui quem manda é a estrutura: fora do dicionário do
/// trailer/xref, nenhum byte é tocado. Nome com escape hex
/// (`/Enc#72ypt`) também é a chave real: renomeia e completa
/// com espaços até o tamanho original do token.
pub(super) fn neutralizar_encrypt(bytes: &mut [u8]) -> bool {
    let Some(inicial) = offset_startxref(bytes) else {
        return false;
    };
    let mut fila = vec![inicial];
    let mut visitados: HashSet<usize> = HashSet::new();
    let mut achou = false;
    while let Some(offset) = fila.pop() {
        if offset >= bytes.len() || !visitados.insert(offset) || visitados.len() > 64 {
            continue;
        }
        let Some(info) = dicionario_xref(bytes, offset) else {
            continue;
        };
        if let Some((inicio, fim)) = info.encrypt {
            // `/BPEEncr` + espaços até o fim do token original:
            // mesmo tamanho, offsets intactos.
            let novo = b"/BPEEncr";
            bytes[inicio..inicio + novo.len()].copy_from_slice(novo);
            for byte in &mut bytes[inicio + novo.len()..fim] {
                *byte = b' ';
            }
            achou = true;
        }
        if let Some(prev) = info.prev {
            fila.push(prev);
        }
        if let Some(xrefstm) = info.xrefstm {
            fila.push(xrefstm);
        }
    }
    achou
}

/// Último `startxref` do arquivo e o offset que ele aponta.
fn offset_startxref(bytes: &[u8]) -> Option<usize> {
    let padrao = b"startxref";
    let posicao = bytes
        .windows(padrao.len())
        .rposition(|janela| janela == padrao)?;
    let mut i = posicao + padrao.len();
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let inicio = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == inicio {
        return None;
    }
    std::str::from_utf8(&bytes[inicio..i]).ok()?.parse().ok()
}

struct InfoXref {
    /// Span (início, fim) do token da chave `/Encrypt`.
    encrypt: Option<(usize, usize)>,
    prev: Option<usize>,
    xrefstm: Option<usize>,
}

/// Dicionário do trailer/xref no offset dado: tabela xref
/// (`xref … trailer <<…>>`) ou fluxo xref (`n g obj <<…>>
/// stream`, só com `/Type /XRef`). Qualquer outra coisa no
/// offset não é trailer e não é tocada.
fn dicionario_xref(bytes: &[u8], offset: usize) -> Option<InfoXref> {
    let i = pular_espacos(bytes, offset);
    if bytes[i..].starts_with(b"xref") {
        // Tabela xref: entradas são números e n/f; o primeiro
        // `trailer` depois do offset é o de verdade.
        let resto = &bytes[i..];
        let posicao = resto.windows(7).position(|janela| janela == b"trailer")?;
        let dict_inicio = pular_espacos(bytes, i + posicao + 7);
        let (entradas, _) = analisar_dicionario(bytes, dict_inicio, 0)?;
        return Some(info_das_entradas(&entradas));
    }
    // Fluxo xref: objeto indireto cujo dicionário é /Type /XRef.
    let (_, depois_numero) = analisar_numero(bytes, i)?;
    let j = pular_espacos(bytes, depois_numero);
    let (_, depois_geracao) = analisar_numero(bytes, j)?;
    let k = pular_espacos(bytes, depois_geracao);
    if !bytes[k..].starts_with(b"obj") {
        return None;
    }
    let dict_inicio = pular_espacos(bytes, k + 3);
    let (entradas, _) = analisar_dicionario(bytes, dict_inicio, 0)?;
    let eh_xref = entradas.iter().any(|(chave, _, valor)| {
        chave == b"Type" && matches!(valor, ValorBruto::Nome(nome) if nome == b"XRef")
    });
    if !eh_xref {
        return None;
    }
    Some(info_das_entradas(&entradas))
}

fn info_das_entradas(entradas: &EntradasBrutas) -> InfoXref {
    let mut info = InfoXref {
        encrypt: None,
        prev: None,
        xrefstm: None,
    };
    for (chave, span, valor) in entradas {
        match (chave.as_slice(), valor) {
            (b"Encrypt", ValorBruto::Referencia | ValorBruto::Dicionario) => {
                info.encrypt = Some(*span);
            }
            (b"Prev", ValorBruto::Inteiro(n)) if *n >= 0 => info.prev = Some(*n as usize),
            (b"XRefStm", ValorBruto::Inteiro(n)) if *n >= 0 => info.xrefstm = Some(*n as usize),
            _ => {}
        }
    }
    info
}

/// Entradas de um dicionário bruto: chave, span do token e valor.
type EntradasBrutas = Vec<(Vec<u8>, (usize, usize), ValorBruto)>;

enum ValorBruto {
    Nome(Vec<u8>),
    Inteiro(i64),
    Referencia,
    Dicionario,
    Outro,
}

fn pular_espacos(bytes: &[u8], mut i: usize) -> usize {
    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'%' {
            while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
            }
        } else {
            return i;
        }
    }
}

fn eh_delimitador(byte: u8) -> bool {
    byte.is_ascii_whitespace()
        || matches!(
            byte,
            b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
        )
}

/// Token de nome `/…` a partir de `i`: nome decodificado
/// (escape `#xx`) e o fim do token.
fn analisar_nome(bytes: &[u8], i: usize) -> Option<(Vec<u8>, usize)> {
    if bytes.get(i) != Some(&b'/') {
        return None;
    }
    let mut nome = Vec::new();
    let mut j = i + 1;
    while j < bytes.len() && !eh_delimitador(bytes[j]) {
        if bytes[j] == b'#'
            && j + 2 < bytes.len()
            && let (Some(alto), Some(baixo)) = (hex(bytes[j + 1]), hex(bytes[j + 2]))
        {
            nome.push(alto * 16 + baixo);
            j += 3;
        } else {
            nome.push(bytes[j]);
            j += 1;
        }
    }
    Some((nome, j))
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Número (inteiro ou real) a partir de `i`.
fn analisar_numero(bytes: &[u8], i: usize) -> Option<(ValorBruto, usize)> {
    let mut j = i;
    if j < bytes.len() && matches!(bytes[j], b'+' | b'-') {
        j += 1;
    }
    let inicio_digitos = j;
    let mut real = false;
    while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
        if bytes[j] == b'.' {
            if real {
                break;
            }
            real = true;
        }
        j += 1;
    }
    if j == inicio_digitos {
        return None;
    }
    if real {
        return Some((ValorBruto::Outro, j));
    }
    let valor: i64 = std::str::from_utf8(&bytes[i..j]).ok()?.parse().ok()?;
    // Referência indireta: `n g R`.
    let k = pular_espacos(bytes, j);
    if let Some((ValorBruto::Inteiro(_), depois_geracao)) = analisar_numero(bytes, k) {
        let m = pular_espacos(bytes, depois_geracao);
        if bytes.get(m) == Some(&b'R')
            && bytes.get(m + 1).map(|b| eh_delimitador(*b)).unwrap_or(true)
        {
            return Some((ValorBruto::Referencia, m + 1));
        }
    }
    Some((ValorBruto::Inteiro(valor), j))
}

/// Valor qualquer do dicionário, só pra atravessar sem se
/// perder em string/array/dicionário aninhado. Devolve o
/// tipo resumido e o fim do valor.
fn analisar_valor(bytes: &[u8], i: usize, profundidade: usize) -> Option<(ValorBruto, usize)> {
    if profundidade > 32 {
        return None;
    }
    let i = pular_espacos(bytes, i);
    match *bytes.get(i)? {
        b'<' if bytes.get(i + 1) == Some(&b'<') => {
            let (_, fim) = analisar_dicionario(bytes, i, profundidade + 1)?;
            Some((ValorBruto::Dicionario, fim))
        }
        b'<' => {
            // String hexadecimal.
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != b'>' {
                j += 1;
            }
            Some((ValorBruto::Outro, (j + 1).min(bytes.len())))
        }
        b'[' => {
            let mut j = i + 1;
            loop {
                j = pular_espacos(bytes, j);
                match bytes.get(j) {
                    Some(b']') => return Some((ValorBruto::Outro, j + 1)),
                    Some(_) => {
                        let (_, fim) = analisar_valor(bytes, j, profundidade + 1)?;
                        j = fim;
                    }
                    None => return None,
                }
            }
        }
        b'(' => {
            // String literal com parênteses aninhados e escapes.
            let mut j = i + 1;
            let mut nivel = 1usize;
            while j < bytes.len() && nivel > 0 {
                match bytes[j] {
                    b'\\' => j += 1,
                    b'(' => nivel += 1,
                    b')' => nivel -= 1,
                    _ => {}
                }
                j += 1;
            }
            Some((ValorBruto::Outro, j))
        }
        b'/' => {
            let (nome, fim) = analisar_nome(bytes, i)?;
            Some((ValorBruto::Nome(nome), fim))
        }
        b'+' | b'-' | b'0'..=b'9' | b'.' => analisar_numero(bytes, i),
        _ => {
            // Palavra-chave (true/false/null/…): atravessa o token.
            let mut j = i;
            while j < bytes.len() && !eh_delimitador(bytes[j]) {
                j += 1;
            }
            if j == i {
                None
            } else {
                Some((ValorBruto::Outro, j))
            }
        }
    }
}

/// Dicionário `<< /Chave valor … >>` a partir de `i`:
/// entradas (chave decodificada, span do token da chave,
/// valor resumido) e o fim do dicionário.
fn analisar_dicionario(
    bytes: &[u8],
    i: usize,
    profundidade: usize,
) -> Option<(EntradasBrutas, usize)> {
    if profundidade > 32 || !bytes[i..].starts_with(b"<<") {
        return None;
    }
    let mut entradas = Vec::new();
    let mut j = i + 2;
    loop {
        j = pular_espacos(bytes, j);
        if bytes[j..].starts_with(b">>") {
            return Some((entradas, j + 2));
        }
        let (chave, fim_chave) = analisar_nome(bytes, j)?;
        let (valor, fim_valor) = analisar_valor(bytes, fim_chave, profundidade + 1)?;
        entradas.push((chave, (j, fim_chave), valor));
        j = fim_valor;
    }
}
