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
    /// Estilo da face (OS/2/head/post ao parsear; quem localiza
    /// pelo fontconfig carimba o estilo pedido e conferido).
    /// É ele que vai pro nome da fonte na cópia — sem isso o
    /// negrito/itálico escolhidos sumiam ao reabrir.
    negrito: bool,
    italico: bool,
    /// OS/2 usWeightClass da face (100..1000).
    peso: u16,
    /// Altura-x / altura de caixa em fração do em
    /// (OS/2 sxHeight/sCapHeight), 0 = não declarado.
    altura_x: f64,
    altura_caixa: f64,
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
    /// Caminho inverso do cmap: qual caractere desenha este
    /// GID (reparo de CID sem ToUnicode quando a `post` não
    /// guarda nome de glifo). Empate fica com o menor código
    /// imprimível.
    pub fn caractere_do_gid(&self, gid: u16) -> Option<char> {
        if gid == 0 {
            return None;
        }
        self.mapa
            .iter()
            .filter(|(c, g)| **g == gid && !c.is_control())
            .map(|(c, _)| *c)
            .min()
    }
    /// O caractere tem glifo de verdade pra desenhar fora do
    /// PDF? cmap apontando pra glifo vazio (loca com início =
    /// fim) ou avanço apagado passa no `glifo()` mas vira
    /// borrão/□ no editor — subset de gerador que só guarda
    /// o desenho de parte dos caracteres do cmap.
    pub fn glifo_desenhavel(&self, c: char) -> bool {
        let Some(gid) = self.glifo(c) else {
            return false;
        };
        if !c.is_whitespace() && self.largura_glifo(gid) < 0.05 {
            return false;
        }
        // Sem glyf (CFF/bitmap) não dá pra conferir contorno
        // aqui; com glyf, contorno vazio não desenha.
        let Ok(sfnt) = subset_fonte::ler_sfnt(&self.bytes, self.indice) else {
            return false;
        };
        if !sfnt.tabelas.contains_key(b"glyf") {
            return true;
        }
        let Some(head) = sfnt.tabela(&self.bytes, b"head") else {
            return false;
        };
        let Some(loca) = sfnt.tabela(&self.bytes, b"loca") else {
            return false;
        };
        let formato_longo = i16be(head, 50).unwrap_or(0) != 0;
        let deslocamento = |g: usize| -> Option<u32> {
            if formato_longo {
                let p = g * 4;
                Some(u32::from_be_bytes([
                    *loca.get(p)?,
                    *loca.get(p + 1)?,
                    *loca.get(p + 2)?,
                    *loca.get(p + 3)?,
                ]))
            } else {
                Some(u16be(loca, g * 2)? as u32 * 2)
            }
        };
        match (deslocamento(gid as usize), deslocamento(gid as usize + 1)) {
            (Some(inicio), Some(fim)) => fim > inicio,
            _ => false,
        }
    }
    /// Caixa de tinta do glifo (x_min, x_max) em fração do
    /// em, pelo cabeçalho do `glyf`. Sem glyf (CFF/bitmap)
    /// ou glifo vazio: `None`. É o respiro lateral real do
    /// caractere novo na equivalente — centrar pelo avanço
    /// deslocava o título quando o "!" (avanço largo, tinta
    /// estreita) entrava fora do subset.
    pub fn caixa_glifo(&self, c: char) -> Option<(f64, f64)> {
        let gid = self.glifo(c)? as usize;
        let sfnt = subset_fonte::ler_sfnt(&self.bytes, self.indice).ok()?;
        let glyf = sfnt.tabela(&self.bytes, b"glyf")?;
        let head = sfnt.tabela(&self.bytes, b"head")?;
        let loca = sfnt.tabela(&self.bytes, b"loca")?;
        let formato_longo = i16be(head, 50).unwrap_or(0) != 0;
        let deslocamento = |g: usize| -> Option<usize> {
            if formato_longo {
                let p = g * 4;
                Some(u32::from_be_bytes([
                    *loca.get(p)?,
                    *loca.get(p + 1)?,
                    *loca.get(p + 2)?,
                    *loca.get(p + 3)?,
                ]) as usize)
            } else {
                Some(u16be(loca, g * 2)? as usize * 2)
            }
        };
        let inicio = deslocamento(gid)?;
        if deslocamento(gid + 1)? <= inicio {
            return None;
        }
        let x_min = i16be(glyf, inicio + 2)? as f64 / self.unidades_em;
        let x_max = i16be(glyf, inicio + 6)? as f64 / self.unidades_em;
        (x_max > x_min).then_some((x_min, x_max))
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
    /// A face é negrito de verdade (não só o pedido)?
    pub fn negrito(&self) -> bool {
        self.negrito
    }
    /// A face é itálico/oblíqua de verdade?
    pub fn italico(&self) -> bool {
        self.italico
    }
    /// Peso real da face (OS/2 usWeightClass).
    pub fn peso(&self) -> u16 {
        self.peso
    }
    /// Altura-x em fração do em (0 = não declarada).
    pub fn altura_x(&self) -> f64 {
        self.altura_x
    }
    /// Altura de caixa (cap height) em fração do em.
    pub fn altura_caixa(&self) -> f64 {
        self.altura_caixa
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
    /// Algum caractere visível com avanço (quase) zero no
    /// hmtx? Subset de alguns geradores apaga o avanço de
    /// parte dos glifos porque o PDF guarda as larguras no
    /// /Widths — o original renderiza certo, mas quem usa o
    /// programa da fonte fora do PDF (editor na tela) vê a
    /// letra sobreposta na seguinte ou sumindo (caso W/H/J/I
    /// registrado). Combinante e largura-zero de verdade não
    /// contam; letra/pontuação real não é tão estreita.
    pub fn avanco_quebrado(&self) -> bool {
        self.mapa.iter().any(|(c, gid)| {
            !c.is_whitespace()
                && !c.is_control()
                && !matches!(
                    *c,
                    '\u{00ad}'
                        | '\u{061c}'
                        | '\u{180e}'
                        | '\u{200b}'..='\u{200f}'
                        | '\u{202a}'..='\u{202e}'
                        | '\u{2060}'..='\u{2064}'
                        | '\u{feff}'
                        | '\u{0300}'..='\u{036f}'
                        | '\u{1ab0}'..='\u{1aff}'
                        | '\u{1dc0}'..='\u{1dff}'
                        | '\u{20d0}'..='\u{20ff}'
                        | '\u{fe00}'..='\u{fe0f}'
                        | '\u{fe20}'..='\u{fe2f}'
                )
                && self.largura_glifo(*gid) < 0.05
        })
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
    // Estilo da face pelas tabelas dela: OS/2 fsSelection
    // (bit0 itálico, bit5 negrito) e usWeightClass, head
    // macStyle (bit0 negrito, bit1 itálico) e post
    // italicAngle. Nome de arquivo/família não manda aqui —
    // "Archivo Black" regular continua regular.
    let os2 = sfnt.tabela(&bytes, b"OS/2");
    let fs_selection = os2.and_then(|os2| u16be(os2, 62)).unwrap_or(0);
    let peso = os2.and_then(|os2| u16be(os2, 4)).unwrap_or(400);
    let mac_style = u16be(head, 44).unwrap_or(0);
    let angulo_italico = sfnt
        .tabela(&bytes, b"post")
        .and_then(|post| u32be(post, 4))
        .map(|v| v as i32)
        .unwrap_or(0);
    let negrito = fs_selection & 0x0020 != 0 || peso >= 600 || mac_style & 0x0001 != 0;
    let italico = fs_selection & 0x0001 != 0 || mac_style & 0x0002 != 0 || angulo_italico != 0;
    let cmap = sfnt.tabela(&bytes, b"cmap")?;
    let mapa = ler_cmap(cmap)?;
    let altura_x = os2
        .and_then(|os2| u16be(os2, 86))
        .map(|v| v as i16)
        .filter(|v| *v > 0)
        .map(|v| v as f64 / unidades_em)
        .unwrap_or(0.0);
    let altura_caixa = os2
        .and_then(|os2| u16be(os2, 88))
        .map(|v| v as i16)
        .filter(|v| *v > 0)
        .map(|v| v as f64 / unidades_em)
        .unwrap_or(0.0);
    Some(FonteSistema {
        nome,
        negrito,
        italico,
        peso,
        altura_x,
        altura_caixa,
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

mod localizar;
pub use localizar::*;
mod embutir;
pub use embutir::*;
mod semelhante;
pub use semelhante::*;
