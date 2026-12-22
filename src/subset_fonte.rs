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
    if let Some((_, _, desloc, tamanho)) = registros.iter().find(|(tag, ..)| tag == b"head") {
        if *tamanho >= 12 {
            let pos = desloc + 8;
            saida[pos..pos + 4].copy_from_slice(&[0, 0, 0, 0]);
            let ajuste = 0xB1B0_AFBAu32.wrapping_sub(checksum(&saida));
            saida[pos..pos + 4].copy_from_slice(&ajuste.to_be_bytes());
        }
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

fn montar_name(nome: &str) -> Vec<u8> {
    let familia = nome_limpo(nome);
    let postscript: String = familia.chars().filter(|c| *c != ' ').collect();
    let registros: [(u16, &str); 4] = [
        (1, &familia),
        (2, "Regular"),
        (4, &familia),
        (6, &postscript),
    ];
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
    if let Some(orig) = original {
        if orig.len() >= 16 {
            post[4..16].copy_from_slice(&orig[4..16]);
        }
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
// Subset TrueType (glyf).

/// Componentes de um glifo composto: (posição das flags, GID).
fn componentes_composto(glifo: &[u8]) -> Option<Vec<(usize, u16)>> {
    if i16be(glifo, 0)? >= 0 {
        return Some(Vec::new());
    }
    let mut componentes = Vec::new();
    let mut pos = 10usize;
    loop {
        let flags = u16be(glifo, pos)?;
        let gid = u16be(glifo, pos + 2)?;
        componentes.push((pos, gid));
        pos += 4;
        pos += if flags & 0x0001 != 0 { 4 } else { 2 }; // argumentos
        if flags & 0x0008 != 0 {
            pos += 2; // escala
        } else if flags & 0x0040 != 0 {
            pos += 4; // escala x/y
        } else if flags & 0x0080 != 0 {
            pos += 8; // 2x2
        }
        if flags & 0x0020 == 0 {
            break;
        }
        if componentes.len() > 1024 {
            return None;
        }
    }
    Some(componentes)
}

/// Reescreve um glifo pro subset: componentes remapeados e
/// instruções de hinting fora (as tabelas de hinting não vão).
fn reescrever_glifo(glifo: &[u8], mapa: &HashMap<u16, u16>) -> Option<Vec<u8>> {
    let contornos = i16be(glifo, 0)?;
    if contornos >= 0 {
        // Simples: cabeçalho + fim dos contornos + resto, sem instruções.
        let cabecalho = 10 + contornos as usize * 2;
        let instrucoes = u16be(glifo, cabecalho)? as usize;
        let resto = glifo.get(cabecalho + 2 + instrucoes..)?;
        let mut novo = glifo.get(..cabecalho)?.to_vec();
        por_u16(&mut novo, 0);
        novo.extend_from_slice(resto);
        Some(novo)
    } else {
        let componentes = componentes_composto(glifo)?;
        // Fim dos componentes: recalcula andando de novo.
        let mut pos = 10usize;
        let mut tem_instrucoes = false;
        for _ in &componentes {
            let flags = u16be(glifo, pos)?;
            tem_instrucoes |= flags & 0x0100 != 0;
            pos += 4;
            pos += if flags & 0x0001 != 0 { 4 } else { 2 };
            if flags & 0x0008 != 0 {
                pos += 2;
            } else if flags & 0x0040 != 0 {
                pos += 4;
            } else if flags & 0x0080 != 0 {
                pos += 8;
            }
        }
        let fim = if tem_instrucoes {
            let instrucoes = u16be(glifo, pos)? as usize;
            pos + 2 + instrucoes
        } else {
            pos
        };
        let mut novo = glifo.get(..fim.min(glifo.len()))?.to_vec();
        for (posicao, gid) in &componentes {
            let flags = u16be(&novo, *posicao)? & !0x0100;
            novo[*posicao..*posicao + 2].copy_from_slice(&flags.to_be_bytes());
            let novo_gid = mapa.get(gid).copied()?;
            novo[*posicao + 2..*posicao + 4].copy_from_slice(&novo_gid.to_be_bytes());
        }
        if tem_instrucoes {
            novo.truncate(pos);
        }
        Some(novo)
    }
}

fn subset_glyf(
    bytes: &[u8],
    sfnt: &Sfnt,
    glifos: &BTreeSet<u16>,
    cmap_pares: &[(char, u16)],
    nome: &str,
) -> Result<Subset, String> {
    let head = sfnt.tabela(bytes, b"head").ok_or("sem tabela head")?;
    let formato_loca = i16be(head, 50).ok_or("head truncada")?;
    let maxp = sfnt.tabela(bytes, b"maxp").ok_or("sem tabela maxp")?;
    let total_glifos = u16be(maxp, 4).ok_or("maxp truncada")?;
    let loca = sfnt.tabela(bytes, b"loca").ok_or("sem tabela loca")?;
    let glyf = sfnt.tabela(bytes, b"glyf").ok_or("sem tabela glyf")?;
    let desloc_glifo = |gid: u16| -> Option<(usize, usize)> {
        let (inicio, fim) = if formato_loca == 0 {
            (
                u16be(loca, gid as usize * 2)? as usize * 2,
                u16be(loca, gid as usize * 2 + 2)? as usize * 2,
            )
        } else {
            (
                u32be(loca, gid as usize * 4)? as usize,
                u32be(loca, gid as usize * 4 + 4)? as usize,
            )
        };
        if fim < inicio || fim > glyf.len() {
            return None;
        }
        Some((inicio, fim))
    };
    // Fecho: usados + .notdef + componentes recursivos.
    let mut usados: BTreeSet<u16> = glifos.clone();
    usados.insert(0);
    let mut pilha: Vec<u16> = usados.iter().copied().collect();
    while let Some(gid) = pilha.pop() {
        if gid >= total_glifos {
            return Err(format!("glifo {gid} fora da fonte"));
        }
        let (inicio, fim) = desloc_glifo(gid).ok_or("loca/glyf ilegível")?;
        if fim > inicio {
            for (_, componente) in
                componentes_composto(&glyf[inicio..fim]).ok_or("glifo composto ilegível")?
            {
                if usados.insert(componente) {
                    pilha.push(componente);
                }
            }
        }
    }
    let ordem: Vec<u16> = usados.iter().copied().collect();
    let mapa: HashMap<u16, u16> = ordem
        .iter()
        .enumerate()
        .map(|(novo, antigo)| (*antigo, novo as u16))
        .collect();
    // Nova glyf/loca.
    let mut nova_glyf = Vec::new();
    let mut deslocamentos = Vec::with_capacity(ordem.len() + 1);
    for gid in &ordem {
        deslocamentos.push(nova_glyf.len());
        let (inicio, fim) = desloc_glifo(*gid).ok_or("loca/glyf ilegível")?;
        if fim > inicio {
            let reescrito = reescrever_glifo(&glyf[inicio..fim], &mapa).ok_or("glifo ilegível")?;
            nova_glyf.extend_from_slice(&reescrito);
            while nova_glyf.len() % 4 != 0 {
                nova_glyf.push(0);
            }
        }
    }
    deslocamentos.push(nova_glyf.len());
    let loca_curta = nova_glyf.len() <= 0x1_FFFE;
    let mut nova_loca = Vec::new();
    for desloc in &deslocamentos {
        if loca_curta {
            por_u16(&mut nova_loca, (desloc / 2) as u16);
        } else {
            por_u32(&mut nova_loca, *desloc as u32);
        }
    }
    let mut nova_head = head.to_vec();
    if nova_head.len() < 54 {
        return Err("head truncada".into());
    }
    nova_head[50..52].copy_from_slice(&(if loca_curta { 0i16 } else { 1i16 }).to_be_bytes());
    let mut nova_hhea = sfnt
        .tabela(bytes, b"hhea")
        .ok_or("sem tabela hhea")?
        .to_vec();
    if nova_hhea.len() < 36 {
        return Err("hhea truncada".into());
    }
    nova_hhea[34..36].copy_from_slice(&(ordem.len() as u16).to_be_bytes());
    let mut nova_maxp = maxp.to_vec();
    nova_maxp[4..6].copy_from_slice(&(ordem.len() as u16).to_be_bytes());
    let cmap_novo: Vec<(char, u16)> = cmap_pares
        .iter()
        .filter_map(|(c, gid)| mapa.get(gid).map(|novo| (*c, *novo)))
        .collect();
    let mut tabelas: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"cmap", montar_cmap(&cmap_novo)),
        (*b"glyf", nova_glyf),
        (*b"head", nova_head),
        (*b"hhea", nova_hhea),
        (*b"hmtx", montar_hmtx(sfnt, bytes, &ordem)?),
        (*b"loca", nova_loca),
        (*b"maxp", nova_maxp),
        (*b"name", montar_name(nome)),
        (*b"post", montar_post(sfnt.tabela(bytes, b"post"))),
    ];
    if let Some(os2) = sfnt.tabela(bytes, b"OS/2") {
        tabelas.push((*b"OS/2", ajustar_os2(os2, &cmap_novo)));
    }
    Ok(Subset {
        bytes: montar_sfnt(0x0001_0000, tabelas),
        tipo: TipoFonte::Glyf,
        mapa_glifo: mapa,
        ordem,
        tamanho_original: tamanho_face(sfnt),
    })
}

// ---------------------------------------------------------------------
// Subset CFF (Type2).

/// Bias de sub-rotina conforme a quantidade (spec CFF).
fn bias_subr(total: usize) -> i64 {
    if total < 1240 {
        107
    } else if total < 33900 {
        1131
    } else {
        32768
    }
}

/// INDEX do CFF: devolve as entradas e o tamanho total ocupado.
fn ler_index(dados: &[u8], pos: usize) -> Option<(Vec<&[u8]>, usize)> {
    let total = u16be(dados, pos)? as usize;
    if total == 0 {
        return Some((Vec::new(), 2));
    }
    let tamanho_offset = *dados.get(pos + 2)? as usize;
    if !(1..=4).contains(&tamanho_offset) {
        return None;
    }
    let mut offsets = Vec::with_capacity(total + 1);
    for i in 0..=total {
        let inicio = pos + 3 + i * tamanho_offset;
        let fatia = dados.get(inicio..inicio + tamanho_offset)?;
        offsets.push(fatia.iter().fold(0usize, |a, b| (a << 8) | *b as usize));
    }
    let base = pos + 3 + (total + 1) * tamanho_offset;
    let mut entradas = Vec::with_capacity(total);
    for i in 0..total {
        if offsets[i] == 0 || offsets[i + 1] < offsets[i] {
            return None;
        }
        entradas.push(dados.get(base + offsets[i] - 1..base + offsets[i + 1] - 1)?);
    }
    Some((entradas, base - pos + offsets[total] - 1))
}

fn montar_index(entradas: &[&[u8]]) -> Vec<u8> {
    let mut saida = Vec::new();
    por_u16(&mut saida, entradas.len() as u16);
    if entradas.is_empty() {
        return saida;
    }
    let total_dados: usize = entradas.iter().map(|e| e.len()).sum();
    let tamanho_offset = if total_dados < 0xFF {
        1
    } else if total_dados < 0xFFFF {
        2
    } else if total_dados < 0xFF_FFFF {
        3
    } else {
        4
    };
    saida.push(tamanho_offset as u8);
    let mut offset = 1usize;
    for entrada in entradas {
        saida.extend_from_slice(&offset.to_be_bytes()[8 - tamanho_offset..]);
        offset += entrada.len();
    }
    saida.extend_from_slice(&offset.to_be_bytes()[8 - tamanho_offset..]);
    for entrada in entradas {
        saida.extend_from_slice(entrada);
    }
    saida
}

#[derive(Clone, Debug)]
struct Operando {
    bruto: Vec<u8>,
    inteiro: Option<i64>,
}

#[derive(Clone, Debug)]
struct EntradaDict {
    operandos: Vec<Operando>,
    /// (operador, segundo byte se escape 12)
    op: (u8, Option<u8>),
}

fn inteiro_dict(valor: i64) -> Operando {
    // Sempre 5 bytes (operador 29): tamanho estável pra layout.
    let mut bruto = vec![29u8];
    bruto.extend_from_slice(&(valor as i32).to_be_bytes());
    Operando {
        bruto,
        inteiro: Some(valor),
    }
}

fn ler_dict(dados: &[u8]) -> Option<Vec<EntradaDict>> {
    let mut entradas = Vec::new();
    let mut operandos: Vec<Operando> = Vec::new();
    let mut i = 0usize;
    while i < dados.len() {
        let b = dados[i];
        match b {
            28 => {
                let valor = i16be(dados, i + 1)? as i64;
                operandos.push(Operando {
                    bruto: dados[i..i + 3].to_vec(),
                    inteiro: Some(valor),
                });
                i += 3;
            }
            29 => {
                let valor = u32be(dados, i + 1)? as i32 as i64;
                operandos.push(Operando {
                    bruto: dados[i..i + 5].to_vec(),
                    inteiro: Some(valor),
                });
                i += 5;
            }
            30 => {
                // Real em nibbles, termina em 0xF.
                let inicio = i;
                i += 1;
                loop {
                    let byte = *dados.get(i)?;
                    i += 1;
                    if byte & 0x0F == 0x0F || byte >> 4 == 0x0F {
                        break;
                    }
                }
                operandos.push(Operando {
                    bruto: dados[inicio..i].to_vec(),
                    inteiro: None,
                });
            }
            32..=246 => {
                operandos.push(Operando {
                    bruto: vec![b],
                    inteiro: Some(b as i64 - 139),
                });
                i += 1;
            }
            247..=250 => {
                let valor = (b as i64 - 247) * 256 + *dados.get(i + 1)? as i64 + 108;
                operandos.push(Operando {
                    bruto: dados[i..i + 2].to_vec(),
                    inteiro: Some(valor),
                });
                i += 2;
            }
            251..=254 => {
                let valor = -(b as i64 - 251) * 256 - *dados.get(i + 1)? as i64 - 108;
                operandos.push(Operando {
                    bruto: dados[i..i + 2].to_vec(),
                    inteiro: Some(valor),
                });
                i += 2;
            }
            12 => {
                let segundo = *dados.get(i + 1)?;
                entradas.push(EntradaDict {
                    operandos: std::mem::take(&mut operandos),
                    op: (12, Some(segundo)),
                });
                i += 2;
            }
            0..=21 => {
                entradas.push(EntradaDict {
                    operandos: std::mem::take(&mut operandos),
                    op: (b, None),
                });
                i += 1;
            }
            _ => return None,
        }
    }
    if operandos.is_empty() {
        Some(entradas)
    } else {
        None
    }
}

fn montar_dict(entradas: &[EntradaDict]) -> Vec<u8> {
    let mut saida = Vec::new();
    for entrada in entradas {
        for operando in &entrada.operandos {
            saida.extend_from_slice(&operando.bruto);
        }
        saida.push(entrada.op.0);
        if let Some(segundo) = entrada.op.1 {
            saida.push(segundo);
        }
    }
    saida
}

fn entrada(dict: &[EntradaDict], op: (u8, Option<u8>)) -> Option<&EntradaDict> {
    dict.iter().find(|e| e.op == op)
}

fn inteiro_de(entrada: &EntradaDict, indice: usize) -> Option<i64> {
    entrada.operandos.get(indice)?.inteiro
}

/// Troca de operando de callsubr/callgsubr num CharString:
/// (início, fim, é_global, índice antigo da sub-rotina).
type TrocaSubr = (usize, usize, bool, usize);

fn codificar_numero_charstring(valor: i64) -> Vec<u8> {
    if (-107..=107).contains(&valor) {
        vec![(valor + 139) as u8]
    } else if (108..=1131).contains(&valor) {
        let v = valor - 108;
        vec![(247 + v / 256) as u8, (v % 256) as u8]
    } else if (-1131..=-108).contains(&valor) {
        let v = -valor - 108;
        vec![(251 + v / 256) as u8, (v % 256) as u8]
    } else {
        let mut saida = vec![28u8];
        saida.extend_from_slice(&(valor as i16).to_be_bytes());
        saida
    }
}

/// Aplica as trocas de índice de sub-rotina num CharString.
fn aplicar_trocas(
    charstring: &[u8],
    trocas: &[TrocaSubr],
    mapa_local: &HashMap<usize, usize>,
    mapa_global: &HashMap<usize, usize>,
    bias_local_novo: i64,
    bias_global_novo: i64,
) -> Result<Vec<u8>, String> {
    let mut saida = Vec::with_capacity(charstring.len());
    let mut pos = 0usize;
    for (inicio, fim, global, antigo) in trocas {
        let (mapa, bias) = if *global {
            (mapa_global, bias_global_novo)
        } else {
            (mapa_local, bias_local_novo)
        };
        let novo = mapa.get(antigo).ok_or("sub-rotina chamada não mapeada")?;
        saida.extend_from_slice(&charstring[pos..*inicio]);
        saida.extend_from_slice(&codificar_numero_charstring(*novo as i64 - bias));
        pos = *fim;
    }
    saida.extend_from_slice(&charstring[pos..]);
    Ok(saida)
}

/// Executor abstrato de CharString Type2 pro subset CFF.
///
/// Por que executar em vez de só varrer tokens: o tamanho da
/// máscara de `hintmask`/`cntrmask` depende das hastes declaradas
/// até ali — e haste pode ser declarada dentro de sub-rotina
/// (global ou local) chamada antes, assim como a máscara pode
/// estar dentro da sub-rotina com as hastes declaradas no glifo.
/// Sem seguir as chamadas com pilha e contagem de hastes vivas, a
/// varredura desalinha e o subset cai pra fonte inteira (CJK de
/// 300 ideogramas e o ¾/Ñ da Nimbus provaram). Executando, o
/// fecho de sub-rotinas alcançadas e as trocas de índice saem do
/// mesmo passeio, com o contexto certo em cada ponto.
///
/// Sub-rotina global pode chamar local: o local é o do FD do
/// glifo que chamou, então a global entra duplicada por contexto
/// de FD quando preciso. Cada cópia executa quantas vezes for
/// chamada (o efeito em hastes/pilha importa em cada chamada);
/// as trocas dela só se registram na primeira execução.
struct ExecutorCff<'a> {
    faces: &'a [FaceCff<'a>],
    subrs_globais: &'a [&'a [u8]],
    bias_global: i64,
    locais_usadas: Vec<BTreeSet<usize>>,
    globais_usadas: BTreeSet<(usize, usize)>,
    trocas_locais: HashMap<(usize, usize), Vec<TrocaSubr>>,
    trocas_globais: HashMap<(usize, usize), Vec<TrocaSubr>>,
    passos: usize,
}

/// Valor na pilha do CharString: valor (se conhecido) e origem
/// literal (trecho do CharString), se ele é um número escrito
/// que só foi movido (dup/exch/index/roll/put/get). Índice de
/// callsubr com origem dá pra renumerar trocando o literal;
/// índice calculado por aritmética não — esse cai pra inteira.
#[derive(Clone, Copy)]
struct ValorCs {
    origem: Option<(usize, usize)>,
    valor: Option<f64>,
}

impl ValorCs {
    fn literal(inicio: usize, fim: usize, valor: f64) -> Self {
        Self {
            origem: Some((inicio, fim)),
            valor: Some(valor),
        }
    }
    fn calculado(valor: Option<f64>) -> Self {
        Self {
            origem: None,
            valor,
        }
    }
    fn inteiro(&self) -> Option<i64> {
        self.valor
            .filter(|v| v.is_finite() && v.fract() == 0.0 && v.abs() < 1e9)
            .map(|v| v as i64)
    }
}

/// Estado vivo da execução de um glifo (atravessa sub-rotinas).
struct EstadoCs {
    pilha: Vec<ValorCs>,
    /// Hastes declaradas até aqui (tamanho da máscara).
    hastes: usize,
    /// Array transiente do put/get (32 posições na norma).
    transiente: Vec<Option<ValorCs>>,
    /// seac achado no endchar: (código da base, código do acento).
    seac: Option<(i64, i64)>,
}

impl EstadoCs {
    fn empilhar(&mut self, valor: ValorCs) -> Result<(), String> {
        if self.pilha.len() > 1024 {
            return Err("pilha de CharString grande demais".into());
        }
        self.pilha.push(valor);
        Ok(())
    }
    fn desempilhar(&mut self) -> Result<ValorCs, String> {
        self.pilha
            .pop()
            .ok_or_else(|| "pilha de CharString vazia".to_string())
    }
}

type ResultadoGlifo = (Vec<TrocaSubr>, Option<(i64, i64)>);

impl ExecutorCff<'_> {
    /// Executa um glifo: devolve as trocas dos callsubr dele e
    /// o seac do endchar, se houver (base, acento).
    fn executar_glifo(&mut self, charstring: &[u8], fd: usize) -> Result<ResultadoGlifo, String> {
        let mut estado = EstadoCs {
            pilha: Vec::new(),
            hastes: 0,
            transiente: vec![None; 32],
            seac: None,
        };
        let mut trocas = Vec::new();
        self.executar(charstring, fd, &mut estado, Some(&mut trocas), 0, true)?;
        Ok((trocas, estado.seac))
    }

    fn executar(
        &mut self,
        charstring: &[u8],
        fd: usize,
        estado: &mut EstadoCs,
        mut trocas: Option<&mut Vec<TrocaSubr>>,
        profundidade: usize,
        eh_glifo: bool,
    ) -> Result<(), String> {
        if profundidade > 64 {
            return Err("sub-rotina CFF recursiva demais".into());
        }
        let bias_local = bias_subr(self.faces[fd].subrs_locais.len());
        let mut i = 0usize;
        while i < charstring.len() {
            self.passos += 1;
            if self.passos > 4_000_000 {
                return Err("charstrings CFF complexos demais pro subset".into());
            }
            let b = charstring[i];
            match b {
                28 => {
                    let valor = i16be(charstring, i + 1).ok_or("charstring truncado")? as f64;
                    estado.empilhar(ValorCs::literal(i, i + 3, valor))?;
                    i += 3;
                }
                255 => {
                    // Fixo 16.16.
                    let bruto = u32be(charstring, i + 1).ok_or("charstring truncado")? as i32;
                    estado.empilhar(ValorCs::literal(i, i + 5, bruto as f64 / 65536.0))?;
                    i += 5;
                }
                32..=246 => {
                    estado.empilhar(ValorCs::literal(i, i + 1, b as f64 - 139.0))?;
                    i += 1;
                }
                247..=250 => {
                    let prox = *charstring.get(i + 1).ok_or("charstring truncado")? as f64;
                    estado.empilhar(ValorCs::literal(
                        i,
                        i + 2,
                        (b as f64 - 247.0) * 256.0 + prox + 108.0,
                    ))?;
                    i += 2;
                }
                251..=254 => {
                    let prox = *charstring.get(i + 1).ok_or("charstring truncado")? as f64;
                    estado.empilhar(ValorCs::literal(
                        i,
                        i + 2,
                        -(b as f64 - 251.0) * 256.0 - prox - 108.0,
                    ))?;
                    i += 2;
                }
                // Operador de escape (12 xx). Aritmética e pilha
                // executam de verdade (valor + origem literal):
                // coordenada calculada é comum e não derruba o
                // subset; só índice de callsubr calculado derruba,
                // porque renumerar mudaria o valor calculado.
                12 => {
                    let segundo = *charstring.get(i + 1).ok_or("charstring truncado")?;
                    match segundo {
                        // and/or/eq: dois operandos, um resultado.
                        3 | 4 | 15 => {
                            let b = estado.desempilhar()?;
                            let a = estado.desempilhar()?;
                            let valor = match (a.valor, b.valor) {
                                (Some(a), Some(b)) => Some(match segundo {
                                    3 => f64::from(a != 0.0 && b != 0.0),
                                    4 => f64::from(a != 0.0 || b != 0.0),
                                    _ => f64::from(a == b),
                                }),
                                _ => None,
                            };
                            estado.empilhar(ValorCs::calculado(valor))?;
                        }
                        // not/abs/neg/sqrt.
                        5 | 9 | 14 | 26 => {
                            let a = estado.desempilhar()?;
                            let valor = a.valor.map(|a| match segundo {
                                5 => f64::from(a == 0.0),
                                9 => a.abs(),
                                14 => -a,
                                _ => a.max(0.0).sqrt(),
                            });
                            estado.empilhar(ValorCs::calculado(valor))?;
                        }
                        // add/sub/div/mul.
                        10 | 11 | 12 | 24 => {
                            let b = estado.desempilhar()?;
                            let a = estado.desempilhar()?;
                            let valor = match (a.valor, b.valor) {
                                (Some(a), Some(b)) => match segundo {
                                    10 => Some(a + b),
                                    11 => Some(a - b),
                                    12 if b != 0.0 => Some(a / b),
                                    24 => Some(a * b),
                                    _ => None,
                                },
                                _ => None,
                            };
                            estado.empilhar(ValorCs::calculado(valor))?;
                        }
                        // drop.
                        18 => {
                            estado.desempilhar()?;
                        }
                        // put: valor índice put (array transiente).
                        20 => {
                            let indice = estado.desempilhar()?;
                            let valor = estado.desempilhar()?;
                            if let Some(indice) = indice.inteiro() {
                                if let Some(posicao) = estado.transiente.get_mut(indice as usize) {
                                    *posicao = Some(valor);
                                }
                            }
                        }
                        // get: índice get -> valor guardado.
                        21 => {
                            let indice = estado.desempilhar()?;
                            let valor = indice
                                .inteiro()
                                .and_then(|n| estado.transiente.get(n as usize).copied())
                                .flatten()
                                .unwrap_or_else(|| ValorCs::calculado(None));
                            estado.empilhar(valor)?;
                        }
                        // ifelse: s1 s2 v1 v2 -> s1 se v1<=v2, senão s2.
                        22 => {
                            let v2 = estado.desempilhar()?;
                            let v1 = estado.desempilhar()?;
                            let s2 = estado.desempilhar()?;
                            let s1 = estado.desempilhar()?;
                            let escolhido = match (v1.valor, v2.valor) {
                                (Some(v1), Some(v2)) => {
                                    if v1 <= v2 {
                                        s1
                                    } else {
                                        s2
                                    }
                                }
                                _ => ValorCs::calculado(None),
                            };
                            estado.empilhar(escolhido)?;
                        }
                        // random: valor desconhecido (nunca literal).
                        23 => estado.empilhar(ValorCs::calculado(None))?,
                        // dup.
                        27 => {
                            let topo = *estado.pilha.last().ok_or("dup com pilha vazia")?;
                            estado.empilhar(topo)?;
                        }
                        // exch.
                        28 => {
                            let b = estado.desempilhar()?;
                            let a = estado.desempilhar()?;
                            estado.empilhar(b)?;
                            estado.empilhar(a)?;
                        }
                        // index: copia o n-ésimo abaixo do topo.
                        29 => {
                            let n = estado.desempilhar()?;
                            let n = n.inteiro().unwrap_or(0).max(0) as usize;
                            let copia = estado
                                .pilha
                                .len()
                                .checked_sub(n + 1)
                                .and_then(|pos| estado.pilha.get(pos).copied())
                                .unwrap_or_else(|| ValorCs::calculado(None));
                            estado.empilhar(copia)?;
                        }
                        // roll: gira os n do topo j posições.
                        30 => {
                            let j = estado.desempilhar()?;
                            let n = estado.desempilhar()?;
                            let n = n.inteiro().unwrap_or(0).max(0) as usize;
                            let j = j.inteiro().unwrap_or(0);
                            if n > 1 && n <= estado.pilha.len() {
                                let inicio = estado.pilha.len() - n;
                                let giro = j.rem_euclid(n as i64) as usize;
                                estado.pilha[inicio..].rotate_right(giro);
                            }
                        }
                        // vstem3/hstem3: hastes contam pra máscara.
                        1 | 2 => {
                            estado.hastes += estado.pilha.len() / 2;
                            estado.pilha.clear();
                        }
                        // store/load (array PostScript): fora do
                        // Type2 de fonte real; não prova, inteira.
                        8 | 13 => {
                            return Err("charstring com store/load não entra no subset".into());
                        }
                        // Demais (sbw, flex, dotsection...):
                        // consomem a pilha.
                        _ => estado.pilha.clear(),
                    }
                    i += 2;
                }
                // hstem/vstem/hstemhm/vstemhm: pares de operandos
                // (ímpar = largura na frente).
                1 | 3 | 18 | 23 => {
                    estado.hastes += estado.pilha.len() / 2;
                    estado.pilha.clear();
                    i += 1;
                }
                // hintmask/cntrmask: operandos pendentes são
                // hastes novas; depois vêm os bytes da máscara.
                19 | 20 => {
                    estado.hastes += estado.pilha.len() / 2;
                    let mascara = estado.hastes.div_ceil(8);
                    if i + 1 + mascara > charstring.len() {
                        return Err("hintmask truncado".into());
                    }
                    estado.pilha.clear();
                    i += 1 + mascara;
                }
                // callsubr/callgsubr.
                10 | 29 => {
                    let global = b == 29;
                    let operando = estado.desempilhar()?;
                    let valor = operando
                        .inteiro()
                        .ok_or("callsubr sem operando inteiro conhecido")?;
                    // Índice calculado: renumerar a sub-rotina
                    // mudaria o valor que a aritmética produz.
                    let (inicio, fim) = operando
                        .origem
                        .ok_or("callsubr com índice calculado não entra no subset")?;
                    let bias = if global { self.bias_global } else { bias_local };
                    let indice = valor + bias;
                    if indice < 0 {
                        return Err("callsubr fora do intervalo".into());
                    }
                    let indice = indice as usize;
                    if let Some(trocas) = trocas.as_deref_mut() {
                        // Literal duplicado (dup/get) troca uma vez só.
                        if !trocas.iter().any(|t| t.0 == inicio && t.1 == fim) {
                            trocas.push((inicio, fim, global, indice));
                        }
                    }
                    let (dados, primeira) = if global {
                        let dados = *self
                            .subrs_globais
                            .get(indice)
                            .ok_or("callgsubr fora das sub-rotinas globais")?;
                        let primeira = self.globais_usadas.insert((indice, fd));
                        (dados, primeira)
                    } else {
                        let dados = *self.faces[fd]
                            .subrs_locais
                            .get(indice)
                            .ok_or("callsubr fora das sub-rotinas locais")?;
                        let primeira = self.locais_usadas[fd].insert(indice);
                        (dados, primeira)
                    };
                    // Trocas da sub-rotina moram no executor; pra
                    // não emprestar self duas vezes, executa com
                    // vetor temporário e guarda no fim.
                    let mut temporario = Vec::new();
                    let destino = if primeira {
                        Some(&mut temporario)
                    } else {
                        None
                    };
                    self.executar(dados, fd, estado, destino, profundidade + 1, false)?;
                    if primeira {
                        if global {
                            self.trocas_globais.insert((indice, fd), temporario);
                        } else {
                            self.trocas_locais.insert((fd, indice), temporario);
                        }
                    }
                    i += 1;
                }
                // return: volta pra quem chamou.
                11 => return Ok(()),
                // endchar: 4/5 operandos é a forma seac
                // ([largura] asb adx ady bchar achar): referencia
                // base e acento pelo código StandardEncoding.
                // Quem chama inclui os dois glifos no subset e o
                // seac continua valendo (código -> nome -> SID,
                // independente da ordem nova dos glifos).
                14 => {
                    if eh_glifo && (estado.pilha.len() == 4 || estado.pilha.len() == 5) {
                        let n = estado.pilha.len();
                        let achar = estado.pilha[n - 1].inteiro();
                        let bchar = estado.pilha[n - 2].inteiro();
                        match (bchar, achar) {
                            (Some(bchar), Some(achar)) => estado.seac = Some((bchar, achar)),
                            _ => return Err("seac sem código conhecido não entra no subset".into()),
                        }
                    }
                    estado.pilha.clear();
                    i += 1;
                }
                // Demais operadores de desenho: consomem a pilha.
                4..=9 | 13 | 21 | 22 | 24..=27 | 30 | 31 => {
                    estado.pilha.clear();
                    i += 1;
                }
                _ => {
                    return Err(format!("operador Type2 reservado ({b}) no charstring"));
                }
            }
        }
        Ok(())
    }
}

/// Charset original: GID -> SID (fonte por nome) ou CID (CID-keyed).
/// Charsets pré-definidos do CFF (offset 0/1/2 no Top DICT):
/// SIDs na ordem dos glifos, tabelas da especificação Adobe.
/// ISOAdobe é 0..=228; Expert e ExpertSubset são estas listas.
const CHARSET_EXPERT: &[u16] = &[
    0, 1, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 13, 14, 15, 99, 239, 240, 241, 242,
    243, 244, 245, 246, 247, 248, 27, 28, 249, 250, 251, 252, 253, 254, 255, 256, 257, 258, 259,
    260, 261, 262, 263, 264, 265, 266, 109, 110, 267, 268, 269, 270, 271, 272, 273, 274, 275, 276,
    277, 278, 279, 280, 281, 282, 283, 284, 285, 286, 287, 288, 289, 290, 291, 292, 293, 294, 295,
    296, 297, 298, 299, 300, 301, 302, 303, 304, 305, 306, 307, 308, 309, 310, 311, 312, 313, 314,
    315, 316, 317, 318, 158, 155, 163, 319, 320, 321, 322, 323, 324, 325, 326, 150, 164, 169, 327,
    328, 329, 330, 331, 332, 333, 334, 335, 336, 337, 338, 339, 340, 341, 342, 343, 344, 345, 346,
    347, 348, 349, 350, 351, 352, 353, 354, 355, 356, 357, 358, 359, 360, 361, 362, 363, 364, 365,
    366, 367, 368, 369, 370, 371, 372, 373, 374, 375, 376, 377, 378,
];
const CHARSET_EXPERT_SUBSET: &[u16] = &[
    0, 1, 231, 232, 235, 236, 237, 238, 13, 14, 15, 99, 239, 240, 241, 242, 243, 244, 245, 246,
    247, 248, 27, 28, 249, 250, 251, 253, 254, 255, 256, 257, 258, 259, 260, 261, 262, 263, 264,
    265, 266, 109, 110, 267, 268, 269, 270, 272, 300, 301, 302, 305, 314, 315, 158, 155, 163, 320,
    321, 322, 323, 324, 325, 326, 150, 164, 169, 327, 328, 329, 330, 331, 332, 333, 334, 335, 336,
    337, 338, 339, 340, 341, 342, 343, 344, 345, 346,
];
/// StandardEncoding: código -> SID (-1 = sem glifo). É a tabela
/// que o `seac` usa pra referenciar base e acento pelo código.
const STANDARD_ENCODING_SID: &[i16] = &[
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50,
    51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74,
    75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 96,
    97, 98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 0, 111, 112, 113, 114, 0,
    115, 116, 117, 118, 119, 120, 121, 122, 0, 123, 0, 124, 125, 126, 127, 128, 129, 130, 131, 0,
    132, 133, 0, 134, 135, 136, 137, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 138, 0, 139,
    0, 0, 0, 0, 140, 141, 142, 143, 0, 0, 0, 0, 0, 144, 0, 0, 0, 145, 0, 0, 146, 147, 148, 149, 0,
    0, 0, 0,
];

fn ler_charset(cff: &[u8], offset: usize, total_glifos: usize) -> Result<Vec<u16>, String> {
    if offset <= 2 {
        // Pré-definido: a lista padrão, cortada no nº de glifos.
        let lista: Vec<u16> = match offset {
            0 => (0..=228u16).collect(),
            1 => CHARSET_EXPERT.to_vec(),
            _ => CHARSET_EXPERT_SUBSET.to_vec(),
        };
        if total_glifos > lista.len() {
            return Err("charset pré-definido menor que o nº de glifos".into());
        }
        return Ok(lista[..total_glifos].to_vec());
    }
    let formato = *cff.get(offset).ok_or("charset fora do CFF")?;
    let mut valores = vec![0u16; total_glifos];
    match formato {
        0 => {
            for (gid, valor) in valores.iter_mut().enumerate().skip(1) {
                *valor = u16be(cff, offset + 1 + (gid - 1) * 2).ok_or("charset truncado")?;
            }
        }
        1 | 2 => {
            let mut gid = 1usize;
            let mut pos = offset + 1;
            while gid < total_glifos {
                let primeiro = u16be(cff, pos).ok_or("charset truncado")?;
                let restantes = if formato == 1 {
                    *cff.get(pos + 2).ok_or("charset truncado")? as usize
                } else {
                    u16be(cff, pos + 2).ok_or("charset truncado")? as usize
                };
                pos += if formato == 1 { 3 } else { 4 };
                for k in 0..=restantes {
                    if gid >= total_glifos {
                        break;
                    }
                    valores[gid] = primeiro
                        .checked_add(k as u16)
                        .ok_or("charset estoura u16")?;
                    gid += 1;
                }
            }
        }
        _ => return Err(format!("formato de charset CFF {formato} desconhecido")),
    }
    Ok(valores)
}

/// FDSelect original: GID -> índice do FD.
fn ler_fdselect(cff: &[u8], offset: usize, total_glifos: usize) -> Result<Vec<u8>, String> {
    let formato = *cff.get(offset).ok_or("FDSelect fora do CFF")?;
    let mut fds = vec![0u8; total_glifos];
    match formato {
        0 => {
            for (gid, fd) in fds.iter_mut().enumerate() {
                *fd = *cff.get(offset + 1 + gid).ok_or("FDSelect truncado")?;
            }
        }
        3 => {
            let faixas = u16be(cff, offset + 1).ok_or("FDSelect truncado")? as usize;
            let mut pos = offset + 3;
            let mut anterior: Option<(usize, u8)> = None;
            for _ in 0..faixas {
                let primeiro = u16be(cff, pos).ok_or("FDSelect truncado")? as usize;
                let fd = *cff.get(pos + 2).ok_or("FDSelect truncado")?;
                if let Some((inicio, fd_anterior)) = anterior {
                    for fd in &mut fds[inicio..primeiro.min(total_glifos)] {
                        *fd = fd_anterior;
                    }
                }
                anterior = Some((primeiro, fd));
                pos += 3;
            }
            let sentinela = u16be(cff, pos).ok_or("FDSelect truncado")? as usize;
            if let Some((inicio, fd_anterior)) = anterior {
                for fd in &mut fds[inicio..sentinela.min(total_glifos)] {
                    *fd = fd_anterior;
                }
            }
        }
        _ => return Err(format!("formato de FDSelect {formato} desconhecido")),
    }
    Ok(fds)
}

/// Uma "face" do CFF: dicionário privado + sub-rotinas locais.
/// Fonte por nome tem uma só; CID-keyed tem uma por FD usado.
struct FaceCff<'a> {
    /// Entradas do FontDict (CID) ou vazio (por nome).
    font_dict: Vec<EntradaDict>,
    privado: Vec<EntradaDict>,
    subrs_locais: Vec<&'a [u8]>,
}

fn ler_privado<'a>(
    cff: &'a [u8],
    dict: &[EntradaDict],
) -> Result<(Vec<EntradaDict>, Vec<&'a [u8]>), String> {
    let privado = entrada(dict, (18, None)).ok_or("sem dicionário privado no CFF")?;
    let tamanho = inteiro_de(privado, 0).ok_or("Private sem tamanho")? as usize;
    let offset = inteiro_de(privado, 1).ok_or("Private sem offset")? as usize;
    let dados = cff
        .get(offset..offset.checked_add(tamanho).ok_or("Private fora do CFF")?)
        .ok_or("Private fora do CFF")?;
    let entradas = ler_dict(dados).ok_or("dicionário privado ilegível")?;
    let subrs = match entrada(&entradas, (19, None)) {
        Some(subrs) => {
            let desloc = inteiro_de(subrs, 0).ok_or("Subrs sem offset")? as usize;
            let (entradas_subr, _) =
                ler_index(cff, offset + desloc).ok_or("sub-rotinas locais ilegíveis")?;
            entradas_subr
        }
        None => Vec::new(),
    };
    Ok((entradas, subrs))
}

fn subset_cff(bytes: &[u8], sfnt: &Sfnt, glifos: &BTreeSet<u16>) -> Result<Subset, String> {
    let cff = sfnt.tabela(bytes, b"CFF ").ok_or("sem tabela CFF")?;
    if cff.len() < 4 || cff[0] != 1 {
        return Err("CFF2 ou CFF ilegível não entra no subset".into());
    }
    let tamanho_cabecalho = cff[2] as usize;
    let mut pos = tamanho_cabecalho;
    let (nomes, usados) = ler_index(cff, pos).ok_or("Name INDEX ilegível")?;
    pos += usados;
    let (top_dicts, usados) = ler_index(cff, pos).ok_or("Top DICT INDEX ilegível")?;
    pos += usados;
    if top_dicts.len() != 1 {
        return Err("CFF com mais de uma fonte não entra no subset".into());
    }
    let (strings, usados) = ler_index(cff, pos).ok_or("String INDEX ilegível")?;
    pos += usados;
    let (subrs_globais, _) = ler_index(cff, pos).ok_or("Global Subr INDEX ilegível")?;
    let top = ler_dict(top_dicts[0]).ok_or("Top DICT ilegível")?;
    if entrada(&top, (12, Some(20))).is_some() || entrada(&top, (12, Some(23))).is_some() {
        return Err("CFF sintético/multiple-master não entra no subset".into());
    }
    let cid_keyed = entrada(&top, (12, Some(30))).is_some();
    let offset_charstrings = entrada(&top, (17, None))
        .and_then(|e| inteiro_de(e, 0))
        .ok_or("Top DICT sem CharStrings")? as usize;
    let (charstrings, _) =
        ler_index(cff, offset_charstrings).ok_or("CharStrings INDEX ilegível")?;
    let total_glifos = charstrings.len();
    if total_glifos == 0 {
        return Err("CFF sem glifos".into());
    }
    let offset_charset = entrada(&top, (15, None))
        .and_then(|e| inteiro_de(e, 0))
        .unwrap_or(0) as usize;
    let charset = ler_charset(cff, offset_charset, total_glifos)?;
    // Faces (FDs) e FDSelect.
    let (mut faces, fd_por_glifo): (Vec<FaceCff>, Vec<u8>) = if cid_keyed {
        let offset_fdarray = entrada(&top, (12, Some(36)))
            .and_then(|e| inteiro_de(e, 0))
            .ok_or("fonte CID sem FDArray")? as usize;
        let (font_dicts, _) = ler_index(cff, offset_fdarray).ok_or("FDArray ilegível")?;
        let mut faces = Vec::new();
        for dados in &font_dicts {
            let font_dict = ler_dict(dados).ok_or("FontDict ilegível")?;
            let (privado, subrs_locais) = ler_privado(cff, &font_dict)?;
            faces.push(FaceCff {
                font_dict,
                privado,
                subrs_locais,
            });
        }
        let fds = match entrada(&top, (12, Some(37))).and_then(|e| inteiro_de(e, 0)) {
            Some(offset) => ler_fdselect(cff, offset as usize, total_glifos)?,
            None => vec![0u8; total_glifos],
        };
        (faces, fds)
    } else {
        let (privado, subrs_locais) = ler_privado(cff, &top)?;
        (
            vec![FaceCff {
                font_dict: Vec::new(),
                privado,
                subrs_locais,
            }],
            vec![0u8; total_glifos],
        )
    };
    // Glifos usados (+ .notdef). O fecho executa os CharStrings
    // abstratamente (pilha + hastes vivas através das chamadas)
    // e expande o conjunto com base/acento de seac, recursivo.
    let mut usados_set: BTreeSet<u16> = glifos.clone();
    usados_set.insert(0);
    for gid in &usados_set {
        if *gid as usize >= total_glifos {
            return Err(format!("glifo {gid} fora da fonte"));
        }
    }
    let bias_global_antigo = bias_subr(subrs_globais.len());
    let mut executor = ExecutorCff {
        faces: &faces,
        subrs_globais: &subrs_globais,
        bias_global: bias_global_antigo,
        locais_usadas: vec![BTreeSet::new(); faces.len()],
        globais_usadas: BTreeSet::new(),
        trocas_locais: HashMap::new(),
        trocas_globais: HashMap::new(),
        passos: 0,
    };
    let mut trocas_por_gid: HashMap<u16, Vec<TrocaSubr>> = HashMap::new();
    let mut fila: Vec<u16> = usados_set.iter().copied().collect();
    while let Some(gid) = fila.pop() {
        if trocas_por_gid.contains_key(&gid) {
            continue;
        }
        let fd = fd_por_glifo[gid as usize] as usize;
        if fd >= faces.len() {
            return Err("FDSelect aponta pra FD inexistente".into());
        }
        let (trocas, seac) = executor.executar_glifo(charstrings[gid as usize], fd)?;
        trocas_por_gid.insert(gid, trocas);
        if let Some((bchar, achar)) = seac {
            if cid_keyed {
                return Err("seac em fonte CID-keyed não entra no subset".into());
            }
            for codigo in [bchar, achar] {
                let sid = usize::try_from(codigo)
                    .ok()
                    .and_then(|c| STANDARD_ENCODING_SID.get(c).copied())
                    .filter(|sid| *sid >= 0)
                    .ok_or("seac referencia código sem glifo na StandardEncoding")?
                    as u16;
                let alvo = charset
                    .iter()
                    .position(|valor| *valor == sid)
                    .ok_or("seac referencia glifo fora do charset")?
                    as u16;
                if usados_set.insert(alvo) {
                    fila.push(alvo);
                }
            }
        }
    }
    let ExecutorCff {
        locais_usadas,
        globais_usadas,
        trocas_locais,
        trocas_globais,
        ..
    } = executor;
    // Ordem nova compacta (com os glifos do seac dentro).
    let ordem: Vec<u16> = usados_set.iter().copied().collect();
    let trocas_glifos: Vec<Vec<TrocaSubr>> = ordem
        .iter()
        .map(|gid| trocas_por_gid.get(gid).cloned().unwrap_or_default())
        .collect();
    // Código do PDF: CID original (CID-keyed) ou GID novo (por nome).
    let mapa_glifo: HashMap<u16, u16> = ordem
        .iter()
        .enumerate()
        .map(|(novo, antigo)| {
            let codigo = if cid_keyed {
                charset[*antigo as usize]
            } else {
                novo as u16
            };
            (*antigo, codigo)
        })
        .collect();
    // FDs realmente usados, remapeados.
    let mut fds_usados: Vec<u8> = ordem
        .iter()
        .map(|gid| fd_por_glifo[*gid as usize])
        .collect();
    fds_usados.sort();
    fds_usados.dedup();
    let mapa_fd: HashMap<u8, u8> = fds_usados
        .iter()
        .enumerate()
        .map(|(novo, antigo)| (*antigo, novo as u8))
        .collect();
    // Mapas de renumeração de sub-rotinas.
    let mapa_global_ctx: HashMap<(usize, usize), usize> = globais_usadas
        .iter()
        .enumerate()
        .map(|(novo, contexto)| (*contexto, novo))
        .collect();
    let mapas_globais_por_fd: Vec<HashMap<usize, usize>> = (0..faces.len())
        .map(|fd| {
            globais_usadas
                .iter()
                .filter(|(_, contexto_fd)| *contexto_fd == fd)
                .map(|(global, _)| (*global, mapa_global_ctx[&(*global, fd)]))
                .collect()
        })
        .collect();
    let bias_global_novo = bias_subr(globais_usadas.len());
    let mapas_locais: Vec<HashMap<usize, usize>> = locais_usadas
        .iter()
        .map(|usadas| {
            usadas
                .iter()
                .enumerate()
                .map(|(novo, antigo)| (*antigo, novo))
                .collect()
        })
        .collect();
    // Strings usadas (SIDs): charset por nome + operandos SID dos
    // dicionários. Operador desconhecido => mantém strings inteiras.
    let ops_sid_top: &[(u8, Option<u8>)] = &[
        (0, None),
        (1, None),
        (2, None),
        (3, None),
        (4, None),
        (12, Some(21)),
        (12, Some(22)),
    ];
    let ops_conhecidos_top: &[(u8, Option<u8>)] = &[
        (0, None),
        (1, None),
        (2, None),
        (3, None),
        (4, None),
        (5, None),
        (13, None),
        (14, None),
        (15, None),
        (16, None),
        (17, None),
        (18, None),
        (12, Some(1)),
        (12, Some(2)),
        (12, Some(3)),
        (12, Some(4)),
        (12, Some(5)),
        (12, Some(6)),
        (12, Some(7)),
        (12, Some(8)),
        (12, Some(20)),
        (12, Some(21)),
        (12, Some(22)),
        (12, Some(30)),
        (12, Some(31)),
        (12, Some(32)),
        (12, Some(34)),
        (12, Some(35)),
        (12, Some(36)),
        (12, Some(37)),
        (12, Some(38)),
    ];
    let mut sids_usados: BTreeSet<i64> = BTreeSet::new();
    let mut strings_inteiras = false;
    for entrada_dict in &top {
        if !ops_conhecidos_top.contains(&entrada_dict.op) {
            strings_inteiras = true;
        }
        if ops_sid_top.contains(&entrada_dict.op) {
            if let Some(sid) = inteiro_de(entrada_dict, 0) {
                sids_usados.insert(sid);
            }
        }
        if entrada_dict.op == (12, Some(30)) {
            for indice in 0..2 {
                if let Some(sid) = inteiro_de(entrada_dict, indice) {
                    sids_usados.insert(sid);
                }
            }
        }
    }
    for fd in &fds_usados {
        for entrada_dict in &faces[*fd as usize].font_dict {
            if matches!(
                entrada_dict.op,
                (12, Some(21)) | (12, Some(22)) | (12, Some(38))
            ) {
                if let Some(sid) = inteiro_de(entrada_dict, 0) {
                    sids_usados.insert(sid);
                }
            }
        }
    }
    if !cid_keyed {
        for gid in &ordem {
            sids_usados.insert(charset[*gid as usize] as i64);
        }
    }
    let sids_custom: Vec<i64> = sids_usados
        .iter()
        .copied()
        .filter(|sid| *sid >= 391)
        .collect();
    for sid in &sids_custom {
        if (*sid as usize) - 391 >= strings.len() {
            strings_inteiras = true;
        }
    }
    let mapa_sid: HashMap<i64, i64> = if strings_inteiras {
        HashMap::new()
    } else {
        sids_custom
            .iter()
            .enumerate()
            .map(|(novo, antigo)| (*antigo, 391 + novo as i64))
            .collect()
    };
    let remapear_sid = |sid: i64| -> i64 {
        if strings_inteiras || sid < 391 {
            sid
        } else {
            mapa_sid.get(&sid).copied().unwrap_or(sid)
        }
    };
    let novas_strings: Vec<&[u8]> = if strings_inteiras {
        strings.clone()
    } else {
        sids_custom
            .iter()
            .map(|sid| strings[(*sid as usize) - 391])
            .collect()
    };
    // CharStrings e sub-rotinas reescritos (índices novos).
    let mut novos_charstrings: Vec<Vec<u8>> = Vec::with_capacity(ordem.len());
    for (posicao, gid) in ordem.iter().enumerate() {
        let fd = fd_por_glifo[*gid as usize] as usize;
        novos_charstrings.push(aplicar_trocas(
            charstrings[*gid as usize],
            &trocas_glifos[posicao],
            &mapas_locais[fd],
            &mapas_globais_por_fd[fd],
            bias_subr(locais_usadas[fd].len()),
            bias_global_novo,
        )?);
    }
    let vazio: Vec<TrocaSubr> = Vec::new();
    let novas_globais: Vec<Vec<u8>> = globais_usadas
        .iter()
        .map(|(indice, fd)| {
            aplicar_trocas(
                subrs_globais[*indice],
                trocas_globais.get(&(*indice, *fd)).unwrap_or(&vazio),
                &mapas_locais[*fd],
                &mapas_globais_por_fd[*fd],
                bias_subr(locais_usadas[*fd].len()),
                bias_global_novo,
            )
        })
        .collect::<Result<_, _>>()?;
    // Por FD usado: privado (com Subrs refeito) + INDEX local.
    struct FaceNova {
        font_dict: Vec<EntradaDict>,
        privado: Vec<EntradaDict>,
        subrs: Vec<Vec<u8>>,
    }
    let mut faces_novas: Vec<FaceNova> = Vec::new();
    for fd in &fds_usados {
        let fd = *fd as usize;
        let subrs: Vec<Vec<u8>> = locais_usadas[fd]
            .iter()
            .map(|indice| {
                aplicar_trocas(
                    faces[fd].subrs_locais[*indice],
                    trocas_locais.get(&(fd, *indice)).unwrap_or(&vazio),
                    &mapas_locais[fd],
                    &mapas_globais_por_fd[fd],
                    bias_subr(locais_usadas[fd].len()),
                    bias_global_novo,
                )
            })
            .collect::<Result<_, _>>()?;
        // Privado: copia, tirando o Subrs (volta com offset novo).
        let privado: Vec<EntradaDict> = faces[fd]
            .privado
            .iter()
            .filter(|e| e.op != (19, None))
            .cloned()
            .collect();
        let mut font_dict: Vec<EntradaDict> = faces[fd]
            .font_dict
            .iter()
            .filter(|e| e.op != (18, None))
            .cloned()
            .collect();
        for entrada_dict in &mut font_dict {
            if matches!(
                entrada_dict.op,
                (12, Some(21)) | (12, Some(22)) | (12, Some(38))
            ) {
                if let Some(sid) = inteiro_de(entrada_dict, 0) {
                    entrada_dict.operandos = vec![inteiro_dict(remapear_sid(sid))];
                }
            }
        }
        faces_novas.push(FaceNova {
            font_dict,
            privado,
            subrs,
        });
    }
    // Charset novo (formato 0) e FDSelect novo (formato 0).
    let mut novo_charset = vec![0u8];
    for gid in ordem.iter().skip(1) {
        let valor = if cid_keyed {
            charset[*gid as usize]
        } else {
            remapear_sid(charset[*gid as usize] as i64) as u16
        };
        por_u16(&mut novo_charset, valor);
    }
    let mut novo_fdselect = vec![0u8];
    for gid in &ordem {
        novo_fdselect.push(mapa_fd[&fd_por_glifo[*gid as usize]]);
    }
    // Layout: offsets em operandos de 5 bytes, tamanhos estáveis.
    // Monta as peças com offsets zerados pra medir, depois remonta.
    let montar_pecas = |off_charset: usize,
                        off_charstrings: usize,
                        off_fdselect: usize,
                        off_fdarray: usize,
                        privados: &[(usize, usize)]|
     -> (Vec<u8>, Vec<u8>, Vec<Vec<u8>>) {
        // Top DICT novo.
        let mut novo_top: Vec<EntradaDict> = Vec::new();
        for entrada_dict in &top {
            match entrada_dict.op {
                (13, None) | (14, None) | (16, None) => {} // UniqueID/XUID/Encoding fora
                (15, None) => novo_top.push(EntradaDict {
                    operandos: vec![inteiro_dict(off_charset as i64)],
                    op: (15, None),
                }),
                (17, None) => novo_top.push(EntradaDict {
                    operandos: vec![inteiro_dict(off_charstrings as i64)],
                    op: (17, None),
                }),
                (18, None) => {
                    if !cid_keyed {
                        let (tamanho, offset) = privados[0];
                        novo_top.push(EntradaDict {
                            operandos: vec![
                                inteiro_dict(tamanho as i64),
                                inteiro_dict(offset as i64),
                            ],
                            op: (18, None),
                        });
                    }
                }
                (12, Some(34)) => novo_top.push(EntradaDict {
                    operandos: vec![inteiro_dict(ordem.len() as i64)],
                    op: (12, Some(34)),
                }),
                (12, Some(36)) => novo_top.push(EntradaDict {
                    operandos: vec![inteiro_dict(off_fdarray as i64)],
                    op: (12, Some(36)),
                }),
                (12, Some(37)) => novo_top.push(EntradaDict {
                    operandos: vec![inteiro_dict(off_fdselect as i64)],
                    op: (12, Some(37)),
                }),
                (12, Some(30)) => {
                    let mut operandos = entrada_dict.operandos.clone();
                    for indice in 0..2.min(operandos.len()) {
                        if let Some(sid) = operandos[indice].inteiro {
                            operandos[indice] = inteiro_dict(remapear_sid(sid));
                        }
                    }
                    novo_top.push(EntradaDict {
                        operandos,
                        op: entrada_dict.op,
                    });
                }
                op if ops_sid_top.contains(&op) => {
                    let mut operandos = entrada_dict.operandos.clone();
                    if let Some(sid) = operandos.first().and_then(|o| o.inteiro) {
                        operandos[0] = inteiro_dict(remapear_sid(sid));
                    }
                    novo_top.push(EntradaDict { operandos, op });
                }
                _ => novo_top.push(entrada_dict.clone()),
            }
        }
        if entrada(&novo_top, (15, None)).is_none() {
            novo_top.push(EntradaDict {
                operandos: vec![inteiro_dict(off_charset as i64)],
                op: (15, None),
            });
        }
        let top_bytes = montar_dict(&novo_top);
        // FontDicts (CID) com Private refeito.
        let mut font_dicts_bytes: Vec<Vec<u8>> = Vec::new();
        if cid_keyed {
            for (i, face) in faces_novas.iter().enumerate() {
                let mut dict = face.font_dict.clone();
                let (tamanho, offset) = privados[i];
                dict.push(EntradaDict {
                    operandos: vec![inteiro_dict(tamanho as i64), inteiro_dict(offset as i64)],
                    op: (18, None),
                });
                font_dicts_bytes.push(montar_dict(&dict));
            }
        }
        // Privados com Subrs (offset relativo ao início do privado).
        let mut privados_bytes: Vec<Vec<u8>> = Vec::new();
        for face in &faces_novas {
            let mut dict = face.privado.clone();
            if !face.subrs.is_empty() {
                // Tamanho do privado com a entrada Subrs (5+1 bytes).
                let tamanho = montar_dict(&dict).len() + 6;
                dict.push(EntradaDict {
                    operandos: vec![inteiro_dict(tamanho as i64)],
                    op: (19, None),
                });
            }
            privados_bytes.push(montar_dict(&dict));
        }
        (
            top_bytes,
            montar_index(
                &font_dicts_bytes
                    .iter()
                    .map(|d| d.as_slice())
                    .collect::<Vec<_>>(),
            ),
            privados_bytes,
        )
    };
    // Primeira passada pra medir (offsets zerados têm o mesmo tamanho).
    let privados_zerados: Vec<(usize, usize)> = faces_novas.iter().map(|_| (0, 0)).collect();
    let (top_medida, fdarray_medida, privados_medidos) =
        montar_pecas(0, 0, 0, 0, &privados_zerados);
    let nome_index = montar_index(&nomes[..1.min(nomes.len())]);
    let top_index_tamanho = montar_index(&[top_medida.as_slice()]).len();
    let string_index = montar_index(&novas_strings);
    let global_index = montar_index(
        &novas_globais
            .iter()
            .map(|d| d.as_slice())
            .collect::<Vec<_>>(),
    );
    let charstrings_index = montar_index(
        &novos_charstrings
            .iter()
            .map(|d| d.as_slice())
            .collect::<Vec<_>>(),
    );
    let mut cursor = tamanho_cabecalho
        + nome_index.len()
        + top_index_tamanho
        + string_index.len()
        + global_index.len();
    let off_charset = cursor;
    cursor += novo_charset.len();
    let off_charstrings = cursor;
    cursor += charstrings_index.len();
    let (off_fdselect, off_fdarray) = if cid_keyed {
        let fdselect = cursor;
        cursor += novo_fdselect.len();
        let fdarray = cursor;
        cursor += fdarray_medida.len();
        (fdselect, fdarray)
    } else {
        (0, 0)
    };
    // Privados + sub-rotinas locais, um bloco por face usada.
    let mut privados: Vec<(usize, usize)> = Vec::new();
    let mut blocos_privados: Vec<Vec<u8>> = Vec::new();
    for (i, face) in faces_novas.iter().enumerate() {
        let privado_bytes = &privados_medidos[i];
        privados.push((privado_bytes.len(), cursor));
        let mut bloco = privado_bytes.clone();
        if !face.subrs.is_empty() {
            bloco.extend_from_slice(&montar_index(
                &face.subrs.iter().map(|d| d.as_slice()).collect::<Vec<_>>(),
            ));
        }
        cursor += bloco.len();
        blocos_privados.push(bloco);
    }
    let (top_bytes, fdarray_bytes, _) = montar_pecas(
        off_charset,
        off_charstrings,
        off_fdselect,
        off_fdarray,
        &privados,
    );
    debug_assert_eq!(top_bytes.len(), top_medida.len());
    debug_assert_eq!(fdarray_bytes.len(), fdarray_medida.len());
    let mut saida = Vec::with_capacity(cursor);
    saida.extend_from_slice(&cff[..tamanho_cabecalho]);
    saida.extend_from_slice(&nome_index);
    saida.extend_from_slice(&montar_index(&[top_bytes.as_slice()]));
    saida.extend_from_slice(&string_index);
    saida.extend_from_slice(&global_index);
    saida.extend_from_slice(&novo_charset);
    saida.extend_from_slice(&charstrings_index);
    if cid_keyed {
        saida.extend_from_slice(&novo_fdselect);
        saida.extend_from_slice(&fdarray_bytes);
    }
    for bloco in &blocos_privados {
        saida.extend_from_slice(bloco);
    }
    let _ = &mut faces;
    Ok(Subset {
        bytes: saida,
        tipo: TipoFonte::Cff,
        mapa_glifo,
        ordem,
        tamanho_original: tamanho_face(sfnt),
    })
}

// ---------------------------------------------------------------------
// API pública.

/// Subset pelos GIDs usados. `cmap_pares` (caractere -> GID
/// original) alimenta a `cmap` do TTF/OTF resultante; no CFF puro
/// ela não existe (quem embute usa ToUnicode).
pub fn subset_por_glifos(
    bytes: &[u8],
    indice: u32,
    glifos: &BTreeSet<u16>,
    cmap_pares: &[(char, u16)],
    nome: &str,
) -> Result<Subset, String> {
    let sfnt = ler_sfnt(bytes, indice)?;
    if sfnt.tabelas.contains_key(b"glyf") {
        subset_glyf(bytes, &sfnt, glifos, cmap_pares, nome)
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
) -> Result<ResultadoSubset, String> {
    match subset_por_glifos(bytes, indice, glifos, cmap_pares, nome) {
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
        (*b"name", montar_name(nome)),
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
        if let Some(gid) = mapa.get(&c) {
            if *gid != 0 {
                glifos.insert(*gid);
                pares.insert(c, *gid);
            }
        }
    }
    (glifos, pares.into_iter().collect())
}
