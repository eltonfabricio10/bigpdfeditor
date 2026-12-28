//! Subset próprio de fonte do sistema, enxuto e sem dependência nova.
//!
//! Dois caminhos, conforme o contorno da fonte escolhida:
//! - **TrueType (`glyf`)**: só os glifos usados (+ `.notdef` e
//!   componentes de compostos, recursivo), GIDs remapeados e
//!   compactos, tabelas mínimas (`head/hhea/maxp/hmtx/loca/glyf/
//!   cmap/post` formato 3/`name` mínimo/`OS/2` copiado), instruções
//!   de hinting removidas (sem `fpgm/prep/cvt`), checksums e
//!   `checkSumAdjustment` corretos. Bytes = TTF completo, pronto
//!   pra `FontFile2`/`CIDFontType2` com CID = GID novo.
//! - **CFF/OTF (`CFF `)**: subset CFF de verdade — CharStrings só
//!   dos glifos usados, sub-rotinas locais/globais só as alcançadas
//!   (com renumeração e bias recalculado), charset/FDSelect
//!   reconstruídos, strings só as usadas, dicionários reescritos
//!   com offsets novos. Bytes = CFF puro, pronto pra
//!   `FontFile3`/`CIDFontType0C` em `CIDFontType0`. Fonte CID-keyed
//!   mantém os CIDs originais no charset (código do PDF = CID
//!   original); fonte por nome usa CID = GID novo. Nada de trocar
//!   a fonte escolhida por outra em silêncio: se o subset não der,
//!   o chamador recebe a fonte inteira **sinalizada** no enum.
//!
//! Coleções (`.ttc`) são aceitas pelo índice da face; os offsets
//! das tabelas numa coleção são absolutos no arquivo.

use std::collections::{BTreeMap, BTreeSet, HashMap};

mod glyf;
use glyf::*;
mod cff_dict;
use cff_dict::*;
mod cff_executor;
use cff_executor::*;
mod cff_subset;
use cff_subset::*;

/// Tipo de contorno da fonte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoFonte {
    /// TrueType com tabela `glyf`.
    Glyf,
    /// OpenType com tabela `CFF ` (contorno Type2).
    Cff,
    /// Fonte de bitmap colorido (`CBDT`/`CBLC`, emoji colorido):
    /// sem contorno; embute como Type3 com imagem por glifo
    /// (ver `texto_mundial`), não como subset vetorial.
    BitmapCor,
}

/// Resultado de um subset bem-sucedido.
#[derive(Clone, Debug)]
pub struct Subset {
    /// Glyf: TTF completo. Cff: CFF puro (sem invólucro SFNT).
    pub bytes: Vec<u8>,
    pub tipo: TipoFonte,
    /// GID original -> código a escrever no PDF (CID).
    /// Glyf e CFF por nome: GID novo compacto. CFF CID-keyed:
    /// CID original, preservado no charset.
    pub mapa_glifo: HashMap<u16, u16>,
    /// GIDs originais na ordem nova (posição = GID novo).
    pub ordem: Vec<u16>,
    /// Tamanho da face original (arquivo, ou face da coleção).
    pub tamanho_original: usize,
}

/// Subset ou, se ele falhar, a fonte inteira — sempre sinalizado,
/// nunca trocando de fonte nem quebrando o salvamento.
#[derive(Clone, Debug)]
pub enum ResultadoSubset {
    Subset(Subset),
    Inteira {
        /// Glyf: TTF completo da face. Cff: CFF puro original.
        bytes: Vec<u8>,
        tipo: TipoFonte,
        /// Por que o subset não deu (texto curto, em português).
        motivo: String,
        tamanho_original: usize,
    },
}

impl ResultadoSubset {
    pub fn bytes(&self) -> &[u8] {
        match self {
            ResultadoSubset::Subset(s) => &s.bytes,
            ResultadoSubset::Inteira { bytes, .. } => bytes,
        }
    }
    pub fn tipo(&self) -> TipoFonte {
        match self {
            ResultadoSubset::Subset(s) => s.tipo,
            ResultadoSubset::Inteira { tipo, .. } => *tipo,
        }
    }
    pub fn eh_subset(&self) -> bool {
        matches!(self, ResultadoSubset::Subset(_))
    }
    /// Código do PDF pra um GID original. No subset, o remapeado;
    /// na inteira, o próprio GID (CID-keyed: ver `mapa_inteira`).
    pub fn codigo(&self, gid_original: u16) -> Option<u16> {
        match self {
            ResultadoSubset::Subset(s) => s.mapa_glifo.get(&gid_original).copied(),
            ResultadoSubset::Inteira { .. } => Some(gid_original),
        }
    }
}

// ---------------------------------------------------------------------
// Leitores/escritores big-endian com limite (fonte quebrada = erro,
// nunca pânico).

fn u16be(b: &[u8], pos: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(pos)?, *b.get(pos + 1)?]))
}
fn i16be(b: &[u8], pos: usize) -> Option<i16> {
    Some(i16::from_be_bytes([*b.get(pos)?, *b.get(pos + 1)?]))
}
fn u32be(b: &[u8], pos: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *b.get(pos)?,
        *b.get(pos + 1)?,
        *b.get(pos + 2)?,
        *b.get(pos + 3)?,
    ]))
}
fn por_u16(v: &mut Vec<u8>, valor: u16) {
    v.extend_from_slice(&valor.to_be_bytes());
}
fn por_i16(v: &mut Vec<u8>, valor: i16) {
    v.extend_from_slice(&valor.to_be_bytes());
}
fn por_u32(v: &mut Vec<u8>, valor: u32) {
    v.extend_from_slice(&valor.to_be_bytes());
}

/// Checksum SFNT: soma de u32 big-endian com padding de zeros.
fn checksum(dados: &[u8]) -> u32 {
    let mut soma: u32 = 0;
    let mut i = 0;
    while i < dados.len() {
        let mut palavra = [0u8; 4];
        let fim = (i + 4).min(dados.len());
        palavra[..fim - i].copy_from_slice(&dados[i..fim]);
        soma = soma.wrapping_add(u32::from_be_bytes(palavra));
        i += 4;
    }
    soma
}

/// Confere o `checkSumAdjustment` de um SFNT completo: a soma do
/// arquivo inteiro tem que dar a constante mágica.
pub fn verificar_checksum_sfnt(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && checksum(bytes) == 0xB1B0_AFBA
}

// ---------------------------------------------------------------------
// Estrutura SFNT (TTF/OTF/TTC).

pub(crate) struct Sfnt {
    pub(crate) versao: u32,
    /// tag -> (deslocamento absoluto, tamanho)
    pub(crate) tabelas: HashMap<[u8; 4], (usize, usize)>,
}

impl Sfnt {
    pub(crate) fn tabela<'a>(&self, bytes: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
        let (desloc, tamanho) = self.tabelas.get(tag)?;
        bytes.get(*desloc..desloc.checked_add(*tamanho)?)
    }
}

/// Deslocamento da face `indice` (0 fora de coleção).
pub fn desloc_face(bytes: &[u8], indice: u32) -> Option<usize> {
    if bytes.get(0..4) == Some(b"ttcf".as_slice()) {
        let total = u32be(bytes, 8)?;
        if indice >= total {
            return None;
        }
        u32be(bytes, 12 + indice as usize * 4).map(|v| v as usize)
    } else if indice == 0 {
        Some(0)
    } else {
        None
    }
}

pub(crate) fn ler_sfnt(bytes: &[u8], indice: u32) -> Result<Sfnt, String> {
    let base = desloc_face(bytes, indice).ok_or("face inexistente na coleção")?;
    let versao = u32be(bytes, base).ok_or("arquivo de fonte truncado")?;
    if versao != 0x0001_0000 && versao != 0x4F54_544F && versao != 0x7472_7565 {
        return Err(format!("formato de fonte não suportado ({versao:#010x})"));
    }
    let total = u16be(bytes, base + 4).ok_or("arquivo de fonte truncado")? as usize;
    let mut tabelas = HashMap::new();
    for i in 0..total {
        let pos = base + 12 + i * 16;
        let tag: [u8; 4] = bytes
            .get(pos..pos + 4)
            .and_then(|t| t.try_into().ok())
            .ok_or("diretório de tabelas truncado")?;
        let desloc = u32be(bytes, pos + 8).ok_or("diretório de tabelas truncado")? as usize;
        let tamanho = u32be(bytes, pos + 12).ok_or("diretório de tabelas truncado")? as usize;
        if desloc.checked_add(tamanho).is_none_or(|f| f > bytes.len()) {
            return Err("tabela fora do arquivo".into());
        }
        tabelas.insert(tag, (desloc, tamanho));
    }
    Ok(Sfnt { versao, tabelas })
}

/// Tipo de contorno da face, se for fonte de contorno embutível.
/// Fonte só de bitmap/cor (`CBDT`, `sbix`, sem `glyf`/`CFF `)
/// devolve `None`: não dá pra embutir como texto vetorial.
pub fn tipo_fonte(bytes: &[u8], indice: u32) -> Option<TipoFonte> {
    let sfnt = ler_sfnt(bytes, indice).ok()?;
    if sfnt.tabelas.contains_key(b"glyf") {
        Some(TipoFonte::Glyf)
    } else if sfnt.tabelas.contains_key(b"CFF ") {
        Some(TipoFonte::Cff)
    } else if (sfnt.tabelas.contains_key(b"CBDT") && sfnt.tabelas.contains_key(b"CBLC"))
        || sfnt.tabelas.contains_key(b"sbix")
    {
        // Bitmap colorido (CBDT ou sbix): Type3 com imagem.
        Some(TipoFonte::BitmapCor)
    } else {
        None
    }
}

/// Tamanho aproximado da face (soma das tabelas + diretório).
fn tamanho_face(sfnt: &Sfnt) -> usize {
    12 + sfnt.tabelas.len() * 16 + sfnt.tabelas.values().map(|(_, t)| t).sum::<usize>()
}

/// Monta um SFNT completo a partir das tabelas, com diretório,
/// checksums e `checkSumAdjustment` corretos.
fn montar_sfnt(versao: u32, mut tabelas: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    tabelas.sort_by_key(|a| a.0);
    let total = tabelas.len();
    let mut potencia = 1usize;
    let mut seletor = 0u16;
    while potencia * 2 <= total {
        potencia *= 2;
        seletor += 1;
    }
    let mut saida = Vec::new();
    por_u32(&mut saida, versao);
    por_u16(&mut saida, total as u16);
    por_u16(&mut saida, (potencia * 16) as u16);
    por_u16(&mut saida, seletor);
    por_u16(&mut saida, ((total - potencia) * 16) as u16);
    let inicio_diretorio = saida.len();
    saida.resize(inicio_diretorio + total * 16, 0);
    let mut registros = Vec::new();
    for (tag, dados) in &tabelas {
        while saida.len() % 4 != 0 {
            saida.push(0);
        }
        let desloc = saida.len();
        // O checksum da `head` é calculado com o ajuste zerado.
        let mut para_checksum = dados.clone();
        if tag == b"head" && para_checksum.len() >= 12 {
            para_checksum[8..12].copy_from_slice(&[0, 0, 0, 0]);
        }
        registros.push((*tag, checksum(&para_checksum), desloc, dados.len()));
        saida.extend_from_slice(dados);
    }
    for (i, (tag, soma, desloc, tamanho)) in registros.iter().enumerate() {
        let pos = inicio_diretorio + i * 16;
        saida[pos..pos + 4].copy_from_slice(tag);
        saida[pos + 4..pos + 8].copy_from_slice(&soma.to_be_bytes());
        saida[pos + 8..pos + 12].copy_from_slice(&(*desloc as u32).to_be_bytes());
        saida[pos + 12..pos + 16].copy_from_slice(&(*tamanho as u32).to_be_bytes());
    }
    // checkSumAdjustment na head, se houver.
    if let Some((_, _, desloc, tamanho)) = registros.iter().find(|(tag, ..)| tag == b"head")
        && *tamanho >= 12
    {
        let pos = desloc + 8;
        saida[pos..pos + 4].copy_from_slice(&[0, 0, 0, 0]);
        let ajuste = 0xB1B0_AFBAu32.wrapping_sub(checksum(&saida));
        saida[pos..pos + 4].copy_from_slice(&ajuste.to_be_bytes());
    }
    saida
}

/// Extrai uma face da coleção como SFNT autônomo (todas as
/// tabelas, offsets refeitos). Fora de coleção, devolve cópia
/// refeita igual. `DSIG` sai: a assinatura não vale mais.
pub fn extrair_face(bytes: &[u8], indice: u32) -> Option<Vec<u8>> {
    let sfnt = ler_sfnt(bytes, indice).ok()?;
    let mut tabelas = Vec::new();
    for tag in sfnt.tabelas.keys() {
        if tag == b"DSIG" {
            continue;
        }
        tabelas.push((*tag, sfnt.tabela(bytes, tag)?.to_vec()));
    }
    Some(montar_sfnt(sfnt.versao, tabelas))
}

/// Renomeia a família de um SFNT pra um nome único: subsets
/// diferentes da mesma família (Arial-Bold de trechos
/// diferentes, um sem o glifo do I) registrados no fontconfig
/// pelo mesmo nome colidem — Pango/Cairo escolhem qualquer
/// um e a letra que falta no escolhido vira borrão no
/// editor e □ na prévia (fotos registradas). Com família única
/// por conteúdo, editor e prévia usam exatamente o subset
/// extraído. `None` se não é SFNT (CFF puro).
pub fn renomear_familia(bytes: &[u8], familia_unica: &str) -> Option<Vec<u8>> {
    let sfnt = ler_sfnt(bytes, 0).ok()?;
    let mut tabelas = Vec::new();
    for tag in sfnt.tabelas.keys() {
        if tag == b"DSIG" {
            continue;
        }
        if tag == b"name" {
            tabelas.push((*tag, montar_name(familia_unica, false, false)));
        } else {
            tabelas.push((*tag, sfnt.tabela(bytes, tag)?.to_vec()));
        }
    }
    if !sfnt.tabelas.contains_key(b"name") {
        tabelas.push((*b"name", montar_name(familia_unica, false, false)));
    }
    Some(montar_sfnt(sfnt.versao, tabelas))
}

// ---------------------------------------------------------------------
// Tabelas comuns reconstruídas (cmap/name/post/OS/2/hmtx).

fn montar_cmap(pares: &[(char, u16)]) -> Vec<u8> {
    // Format 12, grupos coalescidos de (caractere, GID) consecutivos.
    let mut ordenados: Vec<(u32, u16)> = pares.iter().map(|(c, g)| (*c as u32, *g)).collect();
    ordenados.sort();
    ordenados.dedup();
    let mut grupos: Vec<(u32, u32, u32)> = Vec::new();
    for (codigo, gid) in ordenados {
        let continua = match grupos.last() {
            Some((inicio, fim, gid_inicio)) => {
                codigo == fim + 1 && gid as u32 == gid_inicio + (codigo - inicio)
            }
            None => false,
        };
        if continua {
            grupos.last_mut().unwrap().1 = codigo;
        } else {
            grupos.push((codigo, codigo, gid as u32));
        }
    }
    let mut sub = Vec::new();
    por_u16(&mut sub, 12);
    por_u16(&mut sub, 0);
    por_u32(&mut sub, (16 + grupos.len() * 12) as u32);
    por_u32(&mut sub, 0);
    por_u32(&mut sub, grupos.len() as u32);
    for (inicio, fim, gid) in &grupos {
        por_u32(&mut sub, *inicio);
        por_u32(&mut sub, *fim);
        por_u32(&mut sub, *gid);
    }
    let mut cmap = Vec::new();
    por_u16(&mut cmap, 0);
    por_u16(&mut cmap, 2);
    // (3,10) e (0,4) apontando pra mesma subtabela.
    por_u16(&mut cmap, 3);
    por_u16(&mut cmap, 10);
    por_u32(&mut cmap, 20);
    por_u16(&mut cmap, 0);
    por_u16(&mut cmap, 4);
    por_u32(&mut cmap, 20);
    cmap.extend_from_slice(&sub);
    cmap
}

fn nome_limpo(nome: &str) -> String {
    let limpo: String = nome
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | ' '))
        .collect();
    let limpo = limpo.trim().to_string();
    if limpo.is_empty() {
        "FonteSistema".to_string()
    } else {
        limpo
    }
}

/// Família sem o sufixo de estilo que o nome já carrega
/// (`LiberationSerif-Bold` -> `LiberationSerif`): quem diz o
/// estilo é o par negrito/itálico, não o nome grudado.
fn familia_sem_estilo(nome: &str) -> String {
    let mut familia = nome_limpo(nome);
    loop {
        let mut tirou = false;
        for estilo in [
            "BoldItalic",
            "BoldOblique",
            "Italic",
            "Oblique",
            "Regular",
            "Bold",
        ] {
            for separador in ['-', ' '] {
                let sufixo = format!("{separador}{estilo}");
                if familia.len() > sufixo.len() && familia.ends_with(&sufixo) {
                    familia.truncate(familia.len() - sufixo.len());
                    tirou = true;
                }
            }
        }
        if !tirou {
            break;
        }
    }
    let familia = familia.trim().to_string();
    if familia.is_empty() {
        "FonteSistema".to_string()
    } else {
        familia
    }
}

/// Tabela `name` mínima com o estilo de verdade: ID1 família,
/// ID2 subfamília, ID4 nome completo e ID6 PostScript
/// (`DejaVu Serif` / `Bold` / `DejaVu Serif Bold` /
/// `DejaVuSerif-Bold`). Gravar `Regular` sempre fazia o
/// PDFium reler a cópia como peso normal mesmo em negrito —
/// ele lê peso/estilo do nome, não de OS/2/head.
fn montar_name(nome: &str, negrito: bool, italico: bool) -> Vec<u8> {
    let familia = familia_sem_estilo(nome);
    let estilo = match (negrito, italico) {
        (true, true) => "Bold Italic",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (false, false) => "Regular",
    };
    let completo = if estilo == "Regular" {
        familia.clone()
    } else {
        format!("{familia} {estilo}")
    };
    let postscript_base: String = familia.chars().filter(|c| *c != ' ').collect();
    let postscript = match (negrito, italico) {
        (true, true) => format!("{postscript_base}-BoldItalic"),
        (true, false) => format!("{postscript_base}-Bold"),
        (false, true) => format!("{postscript_base}-Italic"),
        (false, false) => postscript_base,
    };
    let registros: [(u16, &str); 4] =
        [(1, &familia), (2, estilo), (4, &completo), (6, &postscript)];
    let mut tabela = Vec::new();
    por_u16(&mut tabela, 0);
    por_u16(&mut tabela, registros.len() as u16);
    por_u16(&mut tabela, (6 + registros.len() * 12) as u16);
    let mut textos = Vec::new();
    for (id, texto) in &registros {
        let utf16: Vec<u8> = texto.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        por_u16(&mut tabela, 3);
        por_u16(&mut tabela, 1);
        por_u16(&mut tabela, 0x0409);
        por_u16(&mut tabela, *id);
        por_u16(&mut tabela, utf16.len() as u16);
        por_u16(&mut tabela, textos.len() as u16);
        textos.extend_from_slice(&utf16);
    }
    tabela.extend_from_slice(&textos);
    tabela
}

fn montar_post(original: Option<&[u8]>) -> Vec<u8> {
    // Formato 3: sem nomes de glifo.
    let mut post = vec![0u8; 32];
    post[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
    if let Some(orig) = original
        && orig.len() >= 16
    {
        post[4..16].copy_from_slice(&orig[4..16]);
    }
    post
}

fn ajustar_os2(original: &[u8], pares: &[(char, u16)]) -> Vec<u8> {
    let mut os2 = original.to_vec();
    if os2.len() >= 68 && !pares.is_empty() {
        let menor = pares.iter().map(|(c, _)| *c as u32).min().unwrap_or(0);
        let maior = pares.iter().map(|(c, _)| *c as u32).max().unwrap_or(0);
        os2[64..66].copy_from_slice(&(menor.min(0xFFFF) as u16).to_be_bytes());
        os2[66..68].copy_from_slice(&(maior.min(0xFFFF) as u16).to_be_bytes());
    }
    os2
}

/// Avanço e lsb originais de um GID, pela `hmtx`/`hhea`.
fn metrica_horizontal(sfnt: &Sfnt, bytes: &[u8], gid: u16) -> Option<(u16, i16)> {
    let hhea = sfnt.tabela(bytes, b"hhea")?;
    let metricas = u16be(hhea, 34)? as usize;
    if metricas == 0 {
        return None;
    }
    let hmtx = sfnt.tabela(bytes, b"hmtx")?;
    let gid = gid as usize;
    if gid < metricas {
        Some((u16be(hmtx, gid * 4)?, i16be(hmtx, gid * 4 + 2)?))
    } else {
        let avanco = u16be(hmtx, (metricas - 1) * 4)?;
        let lsb = i16be(hmtx, metricas * 4 + (gid - metricas) * 2).unwrap_or(0);
        Some((avanco, lsb))
    }
}

fn montar_hmtx(sfnt: &Sfnt, bytes: &[u8], ordem: &[u16]) -> Result<Vec<u8>, String> {
    let mut hmtx = Vec::with_capacity(ordem.len() * 4);
    for gid in ordem {
        let (avanco, lsb) = metrica_horizontal(sfnt, bytes, *gid).ok_or("hmtx/hhea ilegível")?;
        por_u16(&mut hmtx, avanco);
        por_i16(&mut hmtx, lsb);
    }
    Ok(hmtx)
}

// ---------------------------------------------------------------------
// ---------------------------------------------------------------------
// API pública.

/// Subset pelos GIDs usados. `cmap_pares` (caractere -> GID
/// original) alimenta a `cmap` do TTF/OTF resultante; no CFF puro
/// ela não existe (quem embute usa ToUnicode). `nome` é a
/// família e `negrito`/`italico` o estilo da face: os dois vão
/// pra tabela `name` refeita, pra cópia reler com o estilo.
pub fn subset_por_glifos(
    bytes: &[u8],
    indice: u32,
    glifos: &BTreeSet<u16>,
    cmap_pares: &[(char, u16)],
    nome: &str,
    negrito: bool,
    italico: bool,
) -> Result<Subset, String> {
    let sfnt = ler_sfnt(bytes, indice)?;
    if sfnt.tabelas.contains_key(b"glyf") {
        subset_glyf(bytes, &sfnt, glifos, cmap_pares, nome, negrito, italico)
    } else if sfnt.tabelas.contains_key(b"CFF ") {
        subset_cff(bytes, &sfnt, glifos)
    } else {
        Err("fonte sem contorno vetorial (bitmap/cor) não embute como texto".into())
    }
}

/// Subset ou fonte inteira sinalizada. A inteira nunca é outra
/// fonte: é a mesma face, completa (TTF refeito ou CFF puro).
pub fn subset_ou_inteira(
    bytes: &[u8],
    indice: u32,
    glifos: &BTreeSet<u16>,
    cmap_pares: &[(char, u16)],
    nome: &str,
    negrito: bool,
    italico: bool,
) -> Result<ResultadoSubset, String> {
    match subset_por_glifos(bytes, indice, glifos, cmap_pares, nome, negrito, italico) {
        Ok(subset) => Ok(ResultadoSubset::Subset(subset)),
        Err(motivo) => inteira_sinalizada(bytes, indice, &motivo),
    }
}

/// A face inteira, sinalizada com o motivo (fallback do subset
/// ou permissão da fonte que veda subset).
pub fn inteira_sinalizada(
    bytes: &[u8],
    indice: u32,
    motivo: &str,
) -> Result<ResultadoSubset, String> {
    let sfnt = ler_sfnt(bytes, indice)?;
    let tipo = if sfnt.tabelas.contains_key(b"glyf") {
        TipoFonte::Glyf
    } else if sfnt.tabelas.contains_key(b"CFF ") {
        TipoFonte::Cff
    } else {
        return Err(motivo.to_string());
    };
    let bytes_inteira = match tipo {
        TipoFonte::Glyf => extrair_face(bytes, indice)
            .ok_or_else(|| "não deu pra extrair a face inteira".to_string())?,
        TipoFonte::Cff => sfnt
            .tabela(bytes, b"CFF ")
            .ok_or("sem tabela CFF")?
            .to_vec(),
        TipoFonte::BitmapCor => {
            return Err("fonte de bitmap colorido não embute inteira como vetor".into());
        }
    };
    Ok(ResultadoSubset::Inteira {
        bytes: bytes_inteira,
        tipo,
        motivo: motivo.to_string(),
        tamanho_original: tamanho_face(&sfnt),
    })
}

/// Mapa GID original -> CID quando a fonte vai inteira: no CFF
/// CID-keyed o código é o CID do charset; nos demais, o próprio
/// GID. Devolve `None` se não der pra saber (charset pré-definido).
pub fn mapa_inteira(bytes: &[u8], indice: u32) -> Option<HashMap<u16, u16>> {
    let sfnt = ler_sfnt(bytes, indice).ok()?;
    if !sfnt.tabelas.contains_key(b"CFF ") {
        return Some(HashMap::new()); // identidade
    }
    let cff = sfnt.tabela(bytes, b"CFF ")?;
    if cff.len() < 4 || cff[0] != 1 {
        return None;
    }
    let mut pos = cff[2] as usize;
    let (_, usados) = ler_index(cff, pos)?;
    pos += usados;
    let (top_dicts, usados) = ler_index(cff, pos)?;
    pos += usados;
    let _ = pos;
    let top = ler_dict(top_dicts.first()?)?;
    if entrada(&top, (12, Some(30))).is_none() {
        return Some(HashMap::new()); // por nome: CID = GID
    }
    let offset_charstrings = inteiro_de(entrada(&top, (17, None))?, 0)? as usize;
    let (charstrings, _) = ler_index(cff, offset_charstrings)?;
    let offset_charset = entrada(&top, (15, None))
        .and_then(|e| inteiro_de(e, 0))
        .unwrap_or(0) as usize;
    let charset = ler_charset(cff, offset_charset, charstrings.len()).ok()?;
    Some(
        charset
            .iter()
            .enumerate()
            .map(|(gid, cid)| (gid as u16, *cid))
            .collect(),
    )
}

/// Veste um subset CFF puro num invólucro OTF completo
/// (`head/hhea/maxp/hmtx/cmap/name/post/OS/2` refeitos pros
/// glifos do subset) — pra validar com ferramentas de fonte e
/// pra quem preferir embutir `FontFile3`/`OpenType`.
pub fn envolver_cff_otf(
    bytes_original: &[u8],
    indice: u32,
    subset: &Subset,
    cmap_pares: &[(char, u16)],
    nome: &str,
    negrito: bool,
    italico: bool,
) -> Option<Vec<u8>> {
    if subset.tipo != TipoFonte::Cff {
        return None;
    }
    let sfnt = ler_sfnt(bytes_original, indice).ok()?;
    let mut head = sfnt.tabela(bytes_original, b"head")?.to_vec();
    if head.len() < 54 {
        return None;
    }
    head[50..52].copy_from_slice(&0i16.to_be_bytes());
    let mut hhea = sfnt.tabela(bytes_original, b"hhea")?.to_vec();
    if hhea.len() < 36 {
        return None;
    }
    hhea[34..36].copy_from_slice(&(subset.ordem.len() as u16).to_be_bytes());
    let mut maxp = Vec::new();
    por_u32(&mut maxp, 0x0000_5000);
    por_u16(&mut maxp, subset.ordem.len() as u16);
    let cmap_novo: Vec<(char, u16)> = cmap_pares
        .iter()
        .filter_map(|(c, gid)| {
            subset
                .ordem
                .iter()
                .position(|g| g == gid)
                .map(|novo| (*c, novo as u16))
        })
        .collect();
    let mut tabelas: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"CFF ", subset.bytes.clone()),
        (*b"cmap", montar_cmap(&cmap_novo)),
        (*b"head", head),
        (*b"hhea", hhea),
        (
            *b"hmtx",
            montar_hmtx(&sfnt, bytes_original, &subset.ordem).ok()?,
        ),
        (*b"maxp", maxp),
        (*b"name", montar_name(nome, negrito, italico)),
        (*b"post", montar_post(sfnt.tabela(bytes_original, b"post"))),
    ];
    if let Some(os2) = sfnt.tabela(bytes_original, b"OS/2") {
        tabelas.push((*b"OS/2", ajustar_os2(os2, &cmap_novo)));
    }
    Some(montar_sfnt(0x4F54_544F, tabelas))
}

/// Agrupa pares (caractere, GID) a partir de um texto e do mapa
/// caractere -> GID da fonte. Atalho pros chamadores.
pub fn pares_do_texto(texto: &str, mapa: &HashMap<char, u16>) -> (BTreeSet<u16>, Vec<(char, u16)>) {
    let mut glifos = BTreeSet::new();
    let mut pares: BTreeMap<char, u16> = BTreeMap::new();
    for c in texto.chars() {
        if let Some(gid) = mapa.get(&c)
            && *gid != 0
        {
            glifos.insert(*gid);
            pares.insert(c, *gid);
        }
    }
    (glifos, pares.into_iter().collect())
}
