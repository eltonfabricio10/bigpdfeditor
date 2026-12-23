//! Fonte do sistema embutida na cópia: localizar via fontconfig,
//! parsear cmap/larguras e montar Type0 com ToUnicode.
//!
//! A fonte escolhida é embutida em **subset** (só os glifos
//! usados, ver `subset_fonte`): TTF vira `CIDFontType2`/
//! `FontFile2`, OTF/CFF vira `CIDFontType0`/`FontFile3`
//! (`CIDFontType0C`) — sem trocar a fonte por outra em silêncio
//! quando a escolhida é CFF. Se o subset falhar, embute a mesma
//! fonte inteira e sinaliza em `InfoEmbutida`.

use crate::fonte::{Codificador, FontePronta};
use crate::modelo::Familia;
use crate::subset_fonte::{self, ResultadoSubset, TipoFonte};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

/// Fonte do sistema parseada na mão (cmap + larguras), TTF ou
/// OTF/CFF, inclusive face de coleção (.ttc).
#[derive(Clone)]
pub struct FonteSistema {
    pub nome: String,
    bytes: Arc<Vec<u8>>,
    indice: u32,
    tipo: TipoFonte,
    mapa: Arc<HashMap<char, u16>>,
    larguras_glifo: Arc<Vec<u16>>,
    unidades_em: f64,
    caixa: [i16; 4],
    ascendente: i16,
    descendente: i16,
    /// OS/2 fsType (permissão de embutir/subset), se houver.
    fs_type: Option<u16>,
    /// Caractere -> código do PDF, quando já embutida em subset
    /// (GID remapeado). Sem isso, código = GID original.
    codigos: Option<Arc<HashMap<char, u16>>>,
}

impl FonteSistema {
    /// GID original do caractere, se a fonte cobre.
    pub fn glifo(&self, c: char) -> Option<u16> {
        self.mapa.get(&c).copied().filter(|g| *g != 0)
    }
    /// Código a escrever no PDF pro caractere (subset ou GID).
    pub fn codigo(&self, c: char) -> Option<u16> {
        match &self.codigos {
            Some(codigos) => codigos.get(&c).copied(),
            None => self.glifo(c),
        }
    }
    /// Largura em fração do tamanho da fonte.
    pub fn largura(&self, c: char) -> f64 {
        self.largura_glifo(self.glifo(c).unwrap_or(0))
    }
    /// Largura de um GID em fração do tamanho da fonte.
    pub fn largura_glifo(&self, gid: u16) -> f64 {
        let largura = self
            .larguras_glifo
            .get(gid as usize)
            .copied()
            .unwrap_or((self.unidades_em / 2.0) as u16);
        largura as f64 / self.unidades_em
    }
    pub fn unidades_em(&self) -> f64 {
        self.unidades_em
    }
    pub fn tamanho_bytes(&self) -> usize {
        self.bytes.len()
    }
    pub fn tipo(&self) -> TipoFonte {
        self.tipo
    }
    pub fn indice(&self) -> u32 {
        self.indice
    }
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub(crate) fn mapa(&self) -> &HashMap<char, u16> {
        &self.mapa
    }
    pub(crate) fn fs_type(&self) -> Option<u16> {
        self.fs_type
    }
    /// OS/2 fsType restrito: a fonte proíbe embutir (regra dela,
    /// não limite nosso). Quem escolhe candidata pula esta.
    pub fn restrita(&self) -> bool {
        self.fs_type.map(|f| f & 0x0002 != 0).unwrap_or(false)
    }
    /// Tem tabela `sbix` (bitmap colorido, ex. Apple Color Emoji)?
    pub fn tem_sbix(&self) -> bool {
        subset_fonte::ler_sfnt(&self.bytes, self.indice)
            .map(|sfnt| sfnt.tabelas.contains_key(b"sbix"))
            .unwrap_or(false)
    }
    /// Cópia barata (Arc) com os códigos do subset embutido.
    pub(crate) fn com_codigos(&self, codigos: HashMap<char, u16>) -> FonteSistema {
        let mut copia = self.clone();
        copia.codigos = Some(Arc::new(codigos));
        copia
    }
}

// Leitores com limite: fonte truncada/corrompida devolve None,
// nunca derruba o app ao salvar.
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

/// Parseia uma fonte TTF (glyf). OTF/CFF aqui devolve `None` —
/// pra aceitar os dois, use `ler_fonte`.
pub fn ler_ttf(bytes: Vec<u8>, nome: String) -> Option<FonteSistema> {
    let fonte = ler_fonte(bytes, nome, 0)?;
    if fonte.tipo == TipoFonte::Glyf {
        Some(fonte)
    } else {
        None
    }
}

/// Parseia TTF ou OTF/CFF (face `indice` se for coleção .ttc).
/// Fonte só de bitmap/cor (emoji colorido sem contorno) devolve
/// `None`: não embute como texto vetorial.
pub fn ler_fonte(bytes: Vec<u8>, nome: String, indice: u32) -> Option<FonteSistema> {
    let tipo = subset_fonte::tipo_fonte(&bytes, indice)?;
    let sfnt = subset_fonte::ler_sfnt(&bytes, indice).ok()?;
    let head = sfnt.tabela(&bytes, b"head")?;
    let unidades_em = u16be(head, 18)? as f64;
    if unidades_em <= 0.0 {
        return None;
    }
    let caixa = [
        i16be(head, 36)?,
        i16be(head, 38)?,
        i16be(head, 40)?,
        i16be(head, 42)?,
    ];
    let hhea = sfnt.tabela(&bytes, b"hhea")?;
    let ascendente = i16be(hhea, 4)?;
    let descendente = i16be(hhea, 6)?;
    let metricas = u16be(hhea, 34)? as usize;
    if metricas == 0 {
        return None;
    }
    let maxp = sfnt.tabela(&bytes, b"maxp")?;
    let total_glifos = u16be(maxp, 4)? as usize;
    let hmtx = sfnt.tabela(&bytes, b"hmtx")?;
    let mut larguras_glifo = Vec::with_capacity(total_glifos);
    for g in 0..total_glifos {
        let indice_metrica = g.min(metricas - 1);
        larguras_glifo.push(u16be(hmtx, indice_metrica * 4)?);
    }
    // CFF2 (fonte variável) não embute em PDF: rejeita aqui pra
    // o chamador cair pra próxima candidata, não pra fonte errada.
    if tipo == TipoFonte::Cff {
        let cff = sfnt.tabela(&bytes, b"CFF ")?;
        if cff.first() != Some(&1) {
            return None;
        }
    }
    let fs_type = sfnt.tabela(&bytes, b"OS/2").and_then(|os2| u16be(os2, 8));
    let cmap = sfnt.tabela(&bytes, b"cmap")?;
    let mapa = ler_cmap(cmap)?;
    Some(FonteSistema {
        nome,
        bytes: Arc::new(bytes),
        indice,
        tipo,
        mapa: Arc::new(mapa),
        larguras_glifo: Arc::new(larguras_glifo),
        unidades_em,
        caixa,
        ascendente,
        descendente,
        fs_type,
        codigos: None,
    })
}

fn ler_cmap(cmap: &[u8]) -> Option<HashMap<char, u16>> {
    let subtabelas = u16be(cmap, 2)? as usize;
    let mut melhor: Option<usize> = None;
    let mut melhor_pontos = -1i32;
    for i in 0..subtabelas {
        let pos = 4 + i * 8;
        let plataforma = u16be(cmap, pos)?;
        let codificacao = u16be(cmap, pos + 2)?;
        let desloc = u32be(cmap, pos + 4)? as usize;
        let Some(formato) = u16be(cmap, desloc) else {
            continue;
        };
        let pontos = match (plataforma, codificacao, formato) {
            (3, 10, 12) => 5,
            (0, _, 12) => 4,
            (3, 1, 4) => 3,
            (0, _, 4) => 2,
            (_, _, 4) => 1,
            (_, _, 12) => 1,
            _ => 0,
        };
        if pontos > melhor_pontos {
            melhor_pontos = pontos;
            melhor = Some(desloc);
        }
    }
    let base = melhor?;
    let formato = u16be(cmap, base)?;
    let mut mapa = HashMap::new();
    match formato {
        4 => {
            let segmentos = u16be(cmap, base + 6)? as usize / 2;
            if segmentos > 8192 {
                return None;
            }
            let fim = base + 14;
            let inicio = fim + 2 * segmentos + 2;
            let delta = inicio + 2 * segmentos;
            let faixa = delta + 2 * segmentos;
            for s in 0..segmentos {
                let codigo_fim = u16be(cmap, fim + s * 2)? as u32;
                let codigo_inicio = u16be(cmap, inicio + s * 2)? as u32;
                let delta_id = i16be(cmap, delta + s * 2)? as i32;
                let faixa_id = u16be(cmap, faixa + s * 2)? as usize;
                if codigo_inicio == 0xFFFF || codigo_inicio > codigo_fim {
                    continue;
                }
                for codigo in codigo_inicio..=codigo_fim.min(0xFFFE) {
                    let glifo = if faixa_id == 0 {
                        ((codigo as i32 + delta_id) & 0xFFFF) as u16
                    } else {
                        let pos = faixa + s * 2 + faixa_id + (codigo - codigo_inicio) as usize * 2;
                        let Some(g) = u16be(cmap, pos) else {
                            continue;
                        };
                        if g == 0 {
                            0
                        } else {
                            ((g as i32 + delta_id) & 0xFFFF) as u16
                        }
                    };
                    if glifo != 0
                        && let Some(c) = char::from_u32(codigo)
                    {
                        mapa.insert(c, glifo);
                    }
                }
            }
        }
        12 => {
            let grupos = u32be(cmap, base + 12)? as usize;
            if grupos > 65536 {
                return None;
            }
            for g in 0..grupos {
                let pos = base + 16 + g * 12;
                let inicio = u32be(cmap, pos)?;
                let fim = u32be(cmap, pos + 4)?;
                let glifo_inicio = u32be(cmap, pos + 8)?;
                if fim < inicio {
                    continue;
                }
                for codigo in inicio..=fim.min(inicio.saturating_add(0xFFFF)) {
                    let glifo = glifo_inicio + (codigo - inicio);
                    if glifo > 0xFFFF {
                        continue;
                    }
                    if let Some(c) = char::from_u32(codigo) {
                        mapa.insert(c, glifo as u16);
                    }
                }
            }
        }
        _ => return None,
    }
    if mapa.is_empty() { None } else { Some(mapa) }
}

/// Nome de família pro fontconfig e base do arquivo conhecido.
pub(crate) fn familia_fc(familia: Familia) -> (&'static str, &'static str) {
    match familia {
        Familia::SemSerifa => ("Liberation Sans", "LiberationSans"),
        Familia::ComSerifa => ("Liberation Serif", "LiberationSerif"),
        Familia::Mono => ("Liberation Mono", "LiberationMono"),
    }
}

pub fn estilo_fc(negrito: bool, italico: bool) -> &'static str {
    match (negrito, italico) {
        (true, true) => "Bold Italic",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (false, false) => "Regular",
    }
}

/// Localiza a fonte do sistema equivalente via fontconfig,
/// com caminhos conhecidos de reserva (Arch e Debian).
/// A primeira que parseia vence — inclusive se for OTF/CFF:
/// nada de pular pra outra família em silêncio.
pub fn localizar_sistema(familia: Familia, negrito: bool, italico: bool) -> Option<FonteSistema> {
    let (nome_familia, arquivo) = familia_fc(familia);
    let estilo = estilo_fc(negrito, italico);
    let mut candidatos: Vec<(PathBuf, u32)> = Vec::new();
    if let Ok(saida) = std::process::Command::new("fc-match")
        .args([
            "-f",
            "%{file}\t%{index}",
            &format!("{nome_familia}:style={estilo}"),
        ])
        .output()
    {
        let texto = String::from_utf8_lossy(&saida.stdout);
        let mut partes = texto.trim().split('\t');
        if let Some(caminho) = partes.next()
            && !caminho.is_empty()
        {
            let indice = partes
                .next()
                .and_then(|i| i.trim().parse().ok())
                .unwrap_or(0);
            candidatos.push((PathBuf::from(caminho), indice));
        }
    }
    let sufixo = match (negrito, italico) {
        (true, true) => "BoldItalic",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (false, false) => "Regular",
    };
    for pasta in [
        "/usr/share/fonts/liberation",
        "/usr/share/fonts/truetype/liberation",
        "/usr/share/fonts/TTF",
        "/usr/share/fonts/dejavu",
        "/usr/share/fonts/truetype/dejavu",
        "/usr/share/fonts/opentype/liberation",
    ] {
        candidatos.push((PathBuf::from(format!("{pasta}/{arquivo}-{sufixo}.ttf")), 0));
        candidatos.push((PathBuf::from(format!("{pasta}/{arquivo}-{sufixo}.otf")), 0));
    }
    // DejaVu de reserva.
    let dejavu = match familia {
        Familia::SemSerifa => "DejaVuSans",
        Familia::ComSerifa => "DejaVuSerif",
        Familia::Mono => "DejaVuSansMono",
    };
    let sufixo_dejavu = match (negrito, italico) {
        (true, true) => "-BoldOblique",
        (true, false) => "-Bold",
        (false, true) => "-Oblique",
        (false, false) => "",
    };
    for pasta in [
        "/usr/share/fonts/dejavu",
        "/usr/share/fonts/truetype/dejavu",
    ] {
        candidatos.push((
            PathBuf::from(format!("{pasta}/{dejavu}{sufixo_dejavu}.ttf")),
            0,
        ));
    }
    for (caminho, indice) in candidatos {
        if let Ok(bytes) = std::fs::read(&caminho) {
            let nome = caminho
                .file_stem()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| nome_familia.to_string());
            if let Some(fonte) = ler_fonte(bytes, nome, indice) {
                return Some(fonte);
            }
        }
    }
    None
}

/// Localiza uma fonte do sistema pelo nome da família
/// (escolhida no seletor). Só aceita se o fontconfig devolver
/// exatamente essa família — substituir por outra em silêncio
/// faria a escolha virar mentira na cópia.
pub fn localizar_por_nome(nome: &str, negrito: bool, italico: bool) -> Option<FonteSistema> {
    let nome = nome.trim();
    if nome.is_empty() || nome.contains([':', '=', '\n']) {
        return None;
    }
    let estilo = estilo_fc(negrito, italico);
    let saida = std::process::Command::new("fc-match")
        .args([
            "-f",
            "%{family}\t%{file}\t%{index}",
            &format!("{nome}:style={estilo}"),
        ])
        .output()
        .ok()?;
    let texto = String::from_utf8_lossy(&saida.stdout);
    let mut partes = texto.trim().split('\t');
    let familias = partes.next()?;
    let exata = familias
        .split(',')
        .any(|familia| familia.trim().eq_ignore_ascii_case(nome));
    if !exata {
        return None;
    }
    let caminho = partes.next().filter(|c| !c.is_empty())?;
    let indice = partes
        .next()
        .and_then(|i| i.trim().parse().ok())
        .unwrap_or(0);
    let bytes = std::fs::read(caminho).ok()?;
    ler_fonte(bytes, nome.to_string(), indice)
}

/// A fonte que a formatação pede: nome escolhido primeiro,
/// família genérica equivalente quando não há nome.
pub fn localizar_formatacao(
    familia: Familia,
    nome: Option<&str>,
    negrito: bool,
    italico: bool,
) -> Option<FonteSistema> {
    match nome {
        Some(nome) => localizar_por_nome(nome, negrito, italico),
        None => localizar_sistema(familia, negrito, italico),
    }
}

/// O que aconteceu ao embutir: subset ou inteira sinalizada.
#[derive(Clone, Debug)]
pub struct InfoEmbutida {
    pub subset: bool,
    /// Motivo do fallback pra inteira, se foi o caso.
    pub motivo_fallback: Option<String>,
    /// Bytes do arquivo de fonte embutido (antes de comprimir).
    pub tamanho_embutido: usize,
    /// Bytes da face original completa.
    pub tamanho_original: usize,
}

/// Fonte embutida no documento, pronta pra referenciar.
pub struct Embutida {
    pub id: ObjectId,
    /// GID original -> código do PDF (CID).
    pub mapa_glifo: HashMap<u16, u16>,
    /// `sistema|nome|kb` (kb do que foi embutido).
    pub descricao: String,
    pub info: InfoEmbutida,
}

fn nome_base_pdf(nome: &str, subset: bool) -> String {
    let limpo: String = nome
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let limpo = if limpo.is_empty() {
        "FonteSistema".to_string()
    } else {
        limpo
    };
    if subset {
        // Etiqueta de subset: 6 maiúsculas + '+' (spec do PDF).
        format!("BIGPDF+{limpo}")
    } else {
        limpo
    }
}

/// Embute `fonte` com só os `glifos` usados (subset; inteira
/// sinalizada se o subset falhar). `tounicode`: GID original ->
/// texto Unicode daquele glifo (cluster, no texto moldado).
pub fn embutir_glifos(
    doc: &mut Document,
    fonte: &FonteSistema,
    glifos: &BTreeSet<u16>,
    tounicode: &BTreeMap<u16, String>,
) -> Option<Embutida> {
    let mut glifos = glifos.clone();
    glifos.insert(0);
    let pares_cmap: Vec<(char, u16)> = fonte
        .mapa()
        .iter()
        .filter(|(_, gid)| glifos.contains(gid))
        .map(|(c, gid)| (*c, *gid))
        .collect();
    // Permissão da fonte (OS/2 fsType): restrita não embute;
    // "sem subset" embute inteira, sinalizado.
    if fonte.tipo() == TipoFonte::BitmapCor {
        return None; // emoji colorido embute como Type3 (texto_mundial)
    }
    let fs_type = fonte.fs_type().unwrap_or(0);
    if fonte.restrita() {
        return None;
    }
    let resultado = if fs_type & 0x0100 != 0 {
        subset_fonte::inteira_sinalizada(
            fonte.bytes(),
            fonte.indice(),
            "fonte não permite subset (OS/2 fsType)",
        )
    } else {
        subset_fonte::subset_ou_inteira(
            fonte.bytes(),
            fonte.indice(),
            &glifos,
            &pares_cmap,
            &fonte.nome,
        )
    }
    .ok()?;
    let (mapa_glifo, info) = match &resultado {
        ResultadoSubset::Subset(subset) => (
            subset.mapa_glifo.clone(),
            InfoEmbutida {
                subset: true,
                motivo_fallback: None,
                tamanho_embutido: subset.bytes.len(),
                tamanho_original: subset.tamanho_original,
            },
        ),
        ResultadoSubset::Inteira {
            bytes,
            motivo,
            tamanho_original,
            ..
        } => {
            // Inteira: código = GID, salvo CFF CID-keyed, onde o
            // código é o CID do charset. Sem saber o mapa, não
            // embute errado: devolve None pro chamador trocar.
            let mapa = subset_fonte::mapa_inteira(fonte.bytes(), fonte.indice())?;
            let mapa = if mapa.is_empty() {
                glifos.iter().map(|gid| (*gid, *gid)).collect()
            } else {
                mapa
            };
            (
                mapa,
                InfoEmbutida {
                    subset: false,
                    motivo_fallback: Some(motivo.clone()),
                    tamanho_embutido: bytes.len(),
                    tamanho_original: *tamanho_original,
                },
            )
        }
    };
    let tipo = resultado.tipo();
    let bytes_embutidos = resultado.bytes().to_vec();
    let nome_base = nome_base_pdf(&fonte.nome, info.subset);
    let escala = 1000.0 / fonte.unidades_em;

    // Arquivo da fonte (subset ou inteira, comprimido).
    let mut arquivo = Stream::new(Dictionary::new(), bytes_embutidos.clone());
    match tipo {
        TipoFonte::Glyf => {
            arquivo
                .dict
                .set("Length1", Object::Integer(bytes_embutidos.len() as i64));
        }
        TipoFonte::Cff => {
            arquivo
                .dict
                .set("Subtype", Object::Name(b"CIDFontType0C".to_vec()));
        }
        TipoFonte::BitmapCor => return None,
    }
    let _ = arquivo.compress();
    let arquivo_id = doc.add_object(Object::Stream(arquivo));

    let mut descritor = Dictionary::new();
    descritor.set("Type", Object::Name(b"FontDescriptor".to_vec()));
    descritor.set("FontName", Object::Name(nome_base.as_bytes().to_vec()));
    descritor.set("Flags", Object::Integer(4));
    descritor.set(
        "FontBBox",
        Object::Array(
            fonte
                .caixa
                .iter()
                .map(|v| Object::Real(*v as f64 * escala))
                .collect(),
        ),
    );
    descritor.set("ItalicAngle", Object::Integer(0));
    descritor.set("Ascent", Object::Real(fonte.ascendente as f64 * escala));
    descritor.set("Descent", Object::Real(fonte.descendente as f64 * escala));
    descritor.set("CapHeight", Object::Integer(700));
    descritor.set("StemV", Object::Integer(80));
    descritor.set(
        match tipo {
            TipoFonte::Glyf => "FontFile2",
            TipoFonte::Cff => "FontFile3",
            TipoFonte::BitmapCor => return None,
        },
        Object::Reference(arquivo_id),
    );
    let descritor_id = doc.add_object(Object::Dictionary(descritor));

    // Larguras dos glifos usados, pelo código do PDF.
    let mut larguras_w: Vec<Object> = Vec::new();
    let mut codigos_ordenados: Vec<(u16, u16)> = glifos
        .iter()
        .filter_map(|gid| mapa_glifo.get(gid).map(|codigo| (*codigo, *gid)))
        .collect();
    codigos_ordenados.sort();
    codigos_ordenados.dedup();
    for (codigo, gid) in &codigos_ordenados {
        larguras_w.push(Object::Integer(*codigo as i64));
        larguras_w.push(Object::Array(vec![Object::Real(
            fonte.largura_glifo(*gid) * 1000.0,
        )]));
    }
    let mut cid_info = Dictionary::new();
    cid_info.set(
        "Registry",
        Object::String(b"Adobe".to_vec(), lopdf::StringFormat::Literal),
    );
    cid_info.set(
        "Ordering",
        Object::String(b"Identity".to_vec(), lopdf::StringFormat::Literal),
    );
    cid_info.set("Supplement", Object::Integer(0));

    let mut descendente = Dictionary::new();
    descendente.set("Type", Object::Name(b"Font".to_vec()));
    descendente.set(
        "Subtype",
        Object::Name(match tipo {
            TipoFonte::Glyf => b"CIDFontType2".to_vec(),
            TipoFonte::Cff => b"CIDFontType0".to_vec(),
            TipoFonte::BitmapCor => return None,
        }),
    );
    descendente.set("BaseFont", Object::Name(nome_base.as_bytes().to_vec()));
    descendente.set("CIDSystemInfo", Object::Dictionary(cid_info));
    descendente.set("FontDescriptor", Object::Reference(descritor_id));
    descendente.set("DW", Object::Integer(1000));
    descendente.set("W", Object::Array(larguras_w));
    if tipo == TipoFonte::Glyf {
        descendente.set("CIDToGIDMap", Object::Name(b"Identity".to_vec()));
    }
    let descendente_id = doc.add_object(Object::Dictionary(descendente));

    // ToUnicode: código -> texto do glifo.
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let mut entradas: Vec<String> = Vec::new();
    let mut codigos_vistos = BTreeSet::new();
    for (gid, texto) in tounicode {
        if *gid == 0 || texto.is_empty() {
            continue;
        }
        if let Some(codigo) = mapa_glifo.get(gid)
            && codigos_vistos.insert(*codigo)
        {
            let destino: String = texto.encode_utf16().map(|u| format!("{u:04X}")).collect();
            entradas.push(format!("<{codigo:04X}> <{destino}>"));
        }
    }
    entradas.sort();
    for pedaco in entradas.chunks(100) {
        cmap.push_str(&format!("{} beginbfchar\n", pedaco.len()));
        for linha in pedaco {
            cmap.push_str(linha);
            cmap.push('\n');
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    let mut fluxo_cmap = Stream::new(Dictionary::new(), cmap.into_bytes());
    let _ = fluxo_cmap.compress();
    let cmap_id = doc.add_object(Object::Stream(fluxo_cmap));

    let mut tipo0 = Dictionary::new();
    tipo0.set("Type", Object::Name(b"Font".to_vec()));
    tipo0.set("Subtype", Object::Name(b"Type0".to_vec()));
    tipo0.set("BaseFont", Object::Name(nome_base.as_bytes().to_vec()));
    tipo0.set("Encoding", Object::Name(b"Identity-H".to_vec()));
    tipo0.set(
        "DescendantFonts",
        Object::Array(vec![Object::Reference(descendente_id)]),
    );
    tipo0.set("ToUnicode", Object::Reference(cmap_id));
    let tipo0_id = doc.add_object(Object::Dictionary(tipo0));

    // O status ao salvar mostra subset x inteira: o 4º campo
    // carrega isso (antes só nome e KB — não dava pra saber).
    let descricao = format!(
        "sistema|{}|{}|{}",
        fonte.nome,
        (info.tamanho_embutido / 1024).max(1),
        if info.subset { "subset" } else { "inteira" }
    );
    Some(Embutida {
        id: tipo0_id,
        mapa_glifo,
        descricao,
        info,
    })
}

/// Embute a fonte do sistema no documento e devolve a fonte pronta.
/// `texto_usado`: caracteres que vão ser desenhados (subset,
/// ToUnicode e larguras só deles, pra cópia não inchar à toa).
pub fn embutir_sistema(
    doc: &mut Document,
    familia: Familia,
    negrito: bool,
    italico: bool,
    texto_usado: &str,
) -> Option<(ObjectId, FontePronta)> {
    embutir_sistema_detalhado(doc, familia, negrito, italico, texto_usado)
        .map(|(id, pronta, _)| (id, pronta))
}

/// Igual a `embutir_sistema`, com o detalhe subset/inteira.
pub fn embutir_sistema_detalhado(
    doc: &mut Document,
    familia: Familia,
    negrito: bool,
    italico: bool,
    texto_usado: &str,
) -> Option<(ObjectId, FontePronta, InfoEmbutida)> {
    embutir_formatacao_detalhado(doc, familia, None, negrito, italico, texto_usado)
}

/// Embute a fonte da formatação (nome escolhido ou família).
pub fn embutir_formatacao(
    doc: &mut Document,
    familia: Familia,
    nome: Option<&str>,
    negrito: bool,
    italico: bool,
    texto_usado: &str,
) -> Option<(ObjectId, FontePronta)> {
    embutir_formatacao_detalhado(doc, familia, nome, negrito, italico, texto_usado)
        .map(|(id, pronta, _)| (id, pronta))
}

/// Igual, embutindo a fonte do sistema escolhida pelo nome
/// quando há nome (seletor da lateral).
pub fn embutir_formatacao_detalhado(
    doc: &mut Document,
    familia: Familia,
    nome: Option<&str>,
    negrito: bool,
    italico: bool,
    texto_usado: &str,
) -> Option<(ObjectId, FontePronta, InfoEmbutida)> {
    let fonte = localizar_formatacao(familia, nome, negrito, italico)?;
    let (glifos, pares) = subset_fonte::pares_do_texto(texto_usado, fonte.mapa());
    // Cobre tudo que não é estrutura (quebra/tab)?
    let cobre = texto_usado
        .chars()
        .filter(|c| !matches!(c, '\n' | '\r' | '\t'))
        .all(|c| fonte.glifo(c).is_some());
    if !cobre {
        return None;
    }
    let tounicode: BTreeMap<u16, String> =
        pares.iter().map(|(c, gid)| (*gid, c.to_string())).collect();
    let embutida = embutir_glifos(doc, &fonte, &glifos, &tounicode)?;
    let codigos: HashMap<char, u16> = pares
        .iter()
        .filter_map(|(c, gid)| embutida.mapa_glifo.get(gid).map(|codigo| (*c, *codigo)))
        .collect();
    let pronta = FontePronta {
        apelido: String::new(),
        codificador: Codificador::Glifos(Arc::new(fonte.com_codigos(codigos))),
        larguras: None,
        descricao: embutida.descricao.clone(),
    };
    Some((embutida.id, pronta, embutida.info))
}
