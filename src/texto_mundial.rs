//! Texto mundial sem virar "?": runs por script/fonte, moldagem
//! (shaping) e ordem visual corretas pra árabe/hebraico misturado
//! com latim, CJK, emoji e afins.
//!
//! Como funciona, sem crate nova:
//! - **Bidi e script via Pango** (`gtk4::pango`, reexportado pelo
//!   gtk4 que já é dependência): níveis de incorporação com
//!   `pango_log2vis_get_embedding_levels` e runs de script com
//!   `pango::ScriptIter`. A reordenação visual (regra L2 do
//!   UAX #9) é aplicada sobre os runs.
//! - **Fonte de reserva por caractere via fontconfig**
//!   (`fc-match -s ...:charset=XXXX:outline=true`): a fonte
//!   preferida do estilo vence quando cobre; senão, a primeira
//!   candidata com contorno vetorial que realmente cobre o
//!   caractere (conferido no cmap dela, não só na promessa do
//!   fontconfig). Fonte só de bitmap/cor (emoji colorido) é
//!   pulada em favor de uma com contorno — o emoji sai
//!   monocromático, mas sai, e extrai certo.
//! - **Moldagem via HarfBuzz** (o motor que o próprio Pango usa),
//!   chamado direto no arquivo da fonte escolhida: é o único
//!   jeito de saber com certeza que o GID moldado pertence àquela
//!   fonte que vai ser embutida em subset (o Pango não expõe o
//!   arquivo da fonte de cada run, e o crate `pangocairo` não vem
//!   com o gtk4). Formas contextuais do árabe, ligaturas, marcas
//!   combinantes e sequências de emoji saem do HarfBuzz.
//! - **Desenho** (`copia_desenho`): runs em ordem visual, cada um
//!   com sua fonte embutida em subset, ajustes `TJ` pra avanço
//!   moldado exato, `ToUnicode` por cluster e `ActualText` com o
//!   texto lógico da linha — extração devolve o texto na ordem
//!   de leitura, sem "?".

use crate::fonte::{Codificador, FontePronta};
use crate::fonte_sistema::{
    embutir_glifos, estilo_fc, familia_fc, ler_fonte, localizar_sistema, FonteSistema,
};
use crate::modelo::Familia;
use gtk4::pango::{self, Script};
use lopdf::{Document, ObjectId};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

// ---------------------------------------------------------------------
// HarfBuzz via FFI (libharfbuzz já vem com o Pango/GTK).

#[allow(non_camel_case_types)]
mod hb {
    use std::ffi::{c_char, c_int, c_uint, c_void};
    pub enum hb_blob_t {}
    pub enum hb_face_t {}
    pub enum hb_font_t {}
    pub enum hb_buffer_t {}

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct hb_glyph_info_t {
        pub codepoint: u32,
        pub mask: u32,
        pub cluster: u32,
        pub var1: u32,
        pub var2: u32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct hb_glyph_position_t {
        pub x_advance: i32,
        pub y_advance: i32,
        pub x_offset: i32,
        pub y_offset: i32,
        pub var: u32,
    }

    #[link(name = "harfbuzz")]
    extern "C" {
        pub fn hb_blob_create(
            data: *const c_char,
            length: c_uint,
            mode: c_int,
            user_data: *mut c_void,
            destroy: Option<extern "C" fn(*mut c_void)>,
        ) -> *mut hb_blob_t;
        pub fn hb_blob_destroy(blob: *mut hb_blob_t);
        pub fn hb_face_create(blob: *mut hb_blob_t, index: c_uint) -> *mut hb_face_t;
        pub fn hb_face_destroy(face: *mut hb_face_t);
        pub fn hb_face_get_upem(face: *mut hb_face_t) -> c_uint;
        pub fn hb_font_create(face: *mut hb_face_t) -> *mut hb_font_t;
        pub fn hb_font_destroy(font: *mut hb_font_t);
        pub fn hb_font_set_scale(font: *mut hb_font_t, x_scale: c_int, y_scale: c_int);
        pub fn hb_buffer_create() -> *mut hb_buffer_t;
        pub fn hb_buffer_destroy(buffer: *mut hb_buffer_t);
        pub fn hb_buffer_add_utf8(
            buffer: *mut hb_buffer_t,
            text: *const c_char,
            text_length: c_int,
            item_offset: c_uint,
            item_length: c_int,
        );
        pub fn hb_buffer_set_direction(buffer: *mut hb_buffer_t, direction: c_int);
        pub fn hb_buffer_set_script(buffer: *mut hb_buffer_t, script: u32);
        pub fn hb_buffer_set_cluster_level(buffer: *mut hb_buffer_t, level: c_int);
        pub fn hb_buffer_guess_segment_properties(buffer: *mut hb_buffer_t);
        pub fn hb_shape(
            font: *mut hb_font_t,
            buffer: *mut hb_buffer_t,
            features: *const c_void,
            num_features: c_uint,
        );
        pub fn hb_buffer_get_glyph_infos(
            buffer: *mut hb_buffer_t,
            length: *mut c_uint,
        ) -> *const hb_glyph_info_t;
        pub fn hb_buffer_get_glyph_positions(
            buffer: *mut hb_buffer_t,
            length: *mut c_uint,
        ) -> *const hb_glyph_position_t;
    }
}

/// Um glifo moldado, antes de saber o código do PDF.
#[derive(Clone, Debug)]
struct GlifoMoldado {
    gid: u16,
    /// Texto Unicode do cluster (pode ser vários caracteres:
    /// ligatura, sequência de emoji, letra + marca).
    cluster: String,
    /// Avanço em fração do tamanho da fonte.
    avanco: f64,
    desloc_x: f64,
    desloc_y: f64,
}

/// Tag ISO 15924 do script pro HarfBuzz (0 = adivinhar do texto).
fn tag_script(script: Script) -> u32 {
    let tag: &[u8; 4] = match script {
        Script::Arabic => b"Arab",
        Script::Armenian => b"Armn",
        Script::Bengali => b"Beng",
        Script::Bopomofo => b"Bopo",
        Script::Cherokee => b"Cher",
        Script::Coptic => b"Copt",
        Script::Cyrillic => b"Cyrl",
        Script::Devanagari => b"Deva",
        Script::Ethiopic => b"Ethi",
        Script::Georgian => b"Geor",
        Script::Greek => b"Grek",
        Script::Gujarati => b"Gujr",
        Script::Gurmukhi => b"Guru",
        Script::Han => b"Hani",
        Script::Hangul => b"Hang",
        Script::Hebrew => b"Hebr",
        Script::Hiragana => b"Hira",
        Script::Kannada => b"Knda",
        Script::Katakana => b"Kana",
        Script::Khmer => b"Khmr",
        Script::Lao => b"Laoo",
        Script::Latin => b"Latn",
        Script::Malayalam => b"Mlym",
        Script::Mongolian => b"Mong",
        Script::Myanmar => b"Mymr",
        Script::Oriya => b"Orya",
        Script::Sinhala => b"Sinh",
        Script::Syriac => b"Syrc",
        Script::Tamil => b"Taml",
        Script::Telugu => b"Telu",
        Script::Thaana => b"Thaa",
        Script::Thai => b"Thai",
        _ => return 0,
    };
    u32::from_be_bytes(*tag)
}

/// Molda um run (texto lógico, uma fonte, uma direção) com o
/// HarfBuzz sobre o arquivo da fonte. Glifos saem em ordem visual
/// dentro do run (RTL já vem invertido do HarfBuzz).
fn moldar_run(
    fonte: &FonteSistema,
    texto: &str,
    rtl: bool,
    script: Script,
) -> Option<Vec<GlifoMoldado>> {
    if texto.is_empty() {
        return Some(Vec::new());
    }
    unsafe {
        let blob = hb::hb_blob_create(
            fonte.bytes().as_ptr() as *const std::ffi::c_char,
            fonte.bytes().len() as u32,
            1, // HB_MEMORY_MODE_READONLY
            std::ptr::null_mut(),
            None,
        );
        if blob.is_null() {
            return None;
        }
        let face = hb::hb_face_create(blob, fonte.indice());
        hb::hb_blob_destroy(blob);
        if face.is_null() {
            return None;
        }
        let upem = hb::hb_face_get_upem(face);
        let font = hb::hb_font_create(face);
        let buffer = hb::hb_buffer_create();
        let resultado = (|| {
            if font.is_null() || buffer.is_null() || upem == 0 {
                return None;
            }
            hb::hb_font_set_scale(font, upem as i32, upem as i32);
            hb::hb_buffer_add_utf8(
                buffer,
                texto.as_ptr() as *const std::ffi::c_char,
                texto.len() as i32,
                0,
                -1,
            );
            // HB_DIRECTION_LTR=4, RTL=5.
            hb::hb_buffer_set_direction(buffer, if rtl { 5 } else { 4 });
            let tag = tag_script(script);
            if tag != 0 {
                hb::hb_buffer_set_script(buffer, tag);
            }
            // Cluster por caractere quando dá (ToUnicode fino);
            // ligatura/sequência continua um cluster só.
            hb::hb_buffer_set_cluster_level(buffer, 1);
            hb::hb_buffer_guess_segment_properties(buffer);
            // guess pode trocar a direção se o texto for neutro:
            // reafirma a direção do nível bidi.
            hb::hb_buffer_set_direction(buffer, if rtl { 5 } else { 4 });
            hb::hb_shape(font, buffer, std::ptr::null(), 0);
            let mut total: u32 = 0;
            let infos = hb::hb_buffer_get_glyph_infos(buffer, &mut total);
            let mut total_pos: u32 = 0;
            let posicoes = hb::hb_buffer_get_glyph_positions(buffer, &mut total_pos);
            if infos.is_null() || posicoes.is_null() || total != total_pos {
                return None;
            }
            let infos = std::slice::from_raw_parts(infos, total as usize);
            let posicoes = std::slice::from_raw_parts(posicoes, total as usize);
            // Cluster de cada glifo: do seu offset até o próximo
            // offset distinto, na ordem lógica do texto.
            let mut limites: Vec<usize> = infos.iter().map(|i| i.cluster as usize).collect();
            limites.sort();
            limites.dedup();
            let cluster_texto = |inicio: usize| -> String {
                let fim = limites
                    .iter()
                    .copied()
                    .filter(|l| *l > inicio)
                    .min()
                    .unwrap_or(texto.len());
                texto.get(inicio..fim).unwrap_or("").to_string()
            };
            let escala = 1.0 / upem as f64;
            Some(
                infos
                    .iter()
                    .zip(posicoes.iter())
                    .map(|(info, pos)| GlifoMoldado {
                        gid: info.codepoint.min(0xFFFF) as u16,
                        cluster: cluster_texto(info.cluster as usize),
                        avanco: pos.x_advance as f64 * escala,
                        desloc_x: pos.x_offset as f64 * escala,
                        desloc_y: pos.y_offset as f64 * escala,
                    })
                    .collect(),
            )
        })();
        if !buffer.is_null() {
            hb::hb_buffer_destroy(buffer);
        }
        if !font.is_null() {
            hb::hb_font_destroy(font);
        }
        hb::hb_face_destroy(face);
        resultado
    }
}

// ---------------------------------------------------------------------
// Resolução de fonte por caractere (fontconfig + cache).

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Estilo {
    familia: u8,
    negrito: bool,
    italico: bool,
}

impl Estilo {
    fn de(familia: Familia, negrito: bool, italico: bool) -> Self {
        Estilo {
            familia: match familia {
                Familia::SemSerifa => 0,
                Familia::ComSerifa => 1,
                Familia::Mono => 2,
            },
            negrito,
            italico,
        }
    }
    fn familia(&self) -> Familia {
        match self.familia {
            1 => Familia::ComSerifa,
            2 => Familia::Mono,
            _ => Familia::SemSerifa,
        }
    }
}

type CacheFontesArquivo = Mutex<HashMap<(PathBuf, u32), Option<Arc<FonteSistema>>>>;

fn cache_fontes_arquivo() -> &'static CacheFontesArquivo {
    static CACHE: OnceLock<CacheFontesArquivo> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn fonte_do_arquivo(caminho: &PathBuf, indice: u32) -> Option<Arc<FonteSistema>> {
    let chave = (caminho.clone(), indice);
    if let Ok(cache) = cache_fontes_arquivo().lock() {
        if let Some(fonte) = cache.get(&chave) {
            return fonte.clone();
        }
    }
    let fonte = std::fs::read(caminho).ok().and_then(|bytes| {
        let nome = caminho
            .file_stem()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        ler_fonte(bytes, nome, indice).map(Arc::new)
    });
    if let Ok(mut cache) = cache_fontes_arquivo().lock() {
        cache.insert(chave, fonte.clone());
    }
    fonte
}

fn cache_preferida() -> &'static Mutex<HashMap<Estilo, Option<Arc<FonteSistema>>>> {
    static CACHE: OnceLock<Mutex<HashMap<Estilo, Option<Arc<FonteSistema>>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn fonte_preferida(estilo: Estilo) -> Option<Arc<FonteSistema>> {
    if let Ok(cache) = cache_preferida().lock() {
        if let Some(fonte) = cache.get(&estilo) {
            return fonte.clone();
        }
    }
    let fonte = localizar_sistema(estilo.familia(), estilo.negrito, estilo.italico).map(Arc::new);
    if let Ok(mut cache) = cache_preferida().lock() {
        cache.insert(estilo, fonte.clone());
    }
    fonte
}

type CacheCandidatos = Mutex<HashMap<(char, Estilo, bool), Vec<(PathBuf, u32)>>>;

fn cache_candidatos() -> &'static CacheCandidatos {
    static CACHE: OnceLock<CacheCandidatos> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Candidatas do fontconfig pra um caractere, em ordem de
/// preferência: só com contorno vetorial, ou coloridas primeiro
/// (`cor`, pra emoji). Com cache: fc-match é subprocesso e texto
/// com centenas de caracteres distintos não pode pagar um por
/// caractere.
fn candidatos_char(c: char, estilo: Estilo, cor: bool) -> Vec<(PathBuf, u32)> {
    if let Ok(cache) = cache_candidatos().lock() {
        if let Some(lista) = cache.get(&(c, estilo, cor)) {
            return lista.clone();
        }
    }
    let (familia, _) = familia_fc(estilo.familia());
    let padrao = format!(
        "{familia}:style={}:charset={:x}:{}",
        estilo_fc(estilo.negrito, estilo.italico),
        c as u32,
        if cor { "color=true" } else { "outline=true" }
    );
    let mut lista: Vec<(PathBuf, u32)> = Vec::new();
    if let Ok(saida) = std::process::Command::new("fc-match")
        .args(["-s", "-f", "%{file}\t%{index}\n", &padrao])
        .output()
    {
        for linha in String::from_utf8_lossy(&saida.stdout).lines() {
            let mut partes = linha.split('\t');
            if let Some(caminho) = partes.next() {
                let caminho = caminho.trim();
                if caminho.is_empty() {
                    continue;
                }
                let indice = partes
                    .next()
                    .and_then(|i| i.trim().parse().ok())
                    .unwrap_or(0);
                let item = (PathBuf::from(caminho), indice);
                if !lista.contains(&item) {
                    lista.push(item);
                }
            }
            if lista.len() >= 24 {
                break;
            }
        }
    }
    if let Ok(mut cache) = cache_candidatos().lock() {
        cache.insert((c, estilo, cor), lista.clone());
    }
    lista
}

/// Representante do bloco Unicode pra cache de candidatas:
/// caracteres do mesmo bloco quase sempre resolvem pras mesmas
/// fontes, e fc-match por caractere distinto sairia caro num
/// texto CJK longo. Se nenhuma candidata do representante cobrir
/// o caractere de verdade, tenta o caractere exato.
fn representante_bloco(c: char) -> char {
    match c as u32 {
        0x3400..=0x4DBF => '\u{3400}',
        0x4E00..=0x9FFF | 0xF900..=0xFAFF => '中',
        0x20000..=0x2FA1F => '\u{20000}',
        0x3040..=0x309F => 'あ',
        0x30A0..=0x30FF => 'ア',
        0xAC00..=0xD7AF => '한',
        0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF => 'ع',
        0x0590..=0x05FF => 'א',
        0x0900..=0x097F => 'अ',
        0x1F300..=0x1FAFF => '😀',
        _ => c,
    }
}

/// Fontes com contorno que realmente cobrem o caractere, em
/// ordem: preferida do estilo primeiro, depois fontconfig.
fn fontes_que_cobrem(c: char, estilo: Estilo) -> Vec<Arc<FonteSistema>> {
    let mut fontes: Vec<Arc<FonteSistema>> = Vec::new();
    if let Some(preferida) = fonte_preferida(estilo) {
        if preferida.glifo(c).is_some() {
            fontes.push(preferida);
        }
    }
    let representante = representante_bloco(c);
    let mut candidatas = candidatos_char(representante, estilo, false);
    if representante != c
        && !candidatas.iter().any(|(caminho, indice)| {
            fonte_do_arquivo(caminho, *indice)
                .map(|f| f.glifo(c).is_some())
                .unwrap_or(false)
        })
    {
        candidatas = candidatos_char(c, estilo, false);
    }
    for (caminho, indice) in candidatas {
        if fontes.len() >= 6 {
            break;
        }
        if let Some(fonte) = fonte_do_arquivo(&caminho, indice) {
            // Restrita (fsType) não embute; sbix é bitmap, o
            // "contorno" glyf dela costuma ser vazio — quem
            // desenha é o caminho colorido.
            if fonte.glifo(c).is_some()
                && !fonte.restrita()
                && !fonte.tem_sbix()
                && !fontes
                    .iter()
                    .any(|f| f.nome == fonte.nome && f.indice() == fonte.indice())
            {
                fontes.push(fonte);
            }
        }
    }
    fontes
}

/// A fonte que desenha o caractere nesse estilo: contorno
/// vetorial primeiro, bitmap colorido (emoji) se for o que há.
pub fn fonte_para_char(
    c: char,
    familia: Familia,
    negrito: bool,
    italico: bool,
) -> Option<Arc<FonteSistema>> {
    let estilo = Estilo::de(familia, negrito, italico);
    fontes_que_cobrem(c, estilo)
        .into_iter()
        .next()
        .or_else(|| fonte_cor_para_char(c, estilo))
}

/// Fonte de bitmap colorido (CBDT) que cobre o caractere, se
/// houver no sistema (Noto Color Emoji e afins). Candidatas com
/// cache pelo representante do bloco (emoji distinto não paga
/// fc-match um por um); se nenhuma cobrir, tenta o exato.
fn fonte_cor_para_char(c: char, estilo: Estilo) -> Option<Arc<FonteSistema>> {
    let representante = representante_bloco(c);
    let mut candidatas = candidatos_char(representante, estilo, true);
    let eh_cor = |f: &FonteSistema| {
        (f.tipo() == crate::subset_fonte::TipoFonte::BitmapCor || f.tem_sbix())
            && !f.restrita()
            && f.glifo(c).is_some()
    };
    let cobre = |lista: &[(PathBuf, u32)]| {
        lista.iter().any(|(caminho, indice)| {
            fonte_do_arquivo(caminho, *indice)
                .map(|f| eh_cor(&f))
                .unwrap_or(false)
        })
    };
    if representante != c && !cobre(&candidatas) {
        candidatas = candidatos_char(c, estilo, true);
    }
    for (caminho, indice) in candidatas {
        if let Some(fonte) = fonte_do_arquivo(&caminho, indice) {
            if eh_cor(&fonte) {
                return Some(fonte);
            }
        }
    }
    None
}

/// Apresentação emoji: faixa de emoji, ou símbolo seguido de
/// seletor de variação/keycap/tom de pele/ZWJ. Nesses casos a
/// fonte colorida vence a de contorno, se houver.
fn apresentacao_emoji(c: char, proximo: Option<char>) -> bool {
    let codigo = c as u32;
    if matches!(codigo, 0x1F000..=0x1FAFF | 0x2600..=0x27BF) {
        return true;
    }
    matches!(
        proximo.map(|p| p as u32),
        Some(0xFE0F | 0x20E3 | 0x1F3FB..=0x1F3FF | 0x200D)
    ) && (c.is_ascii_digit() || matches!(c, '#' | '*' | '©' | '®' | '™'))
}

fn chave_fonte(fonte: &FonteSistema) -> String {
    format!("{}#{}", fonte.nome, fonte.indice())
}

// ---------------------------------------------------------------------
// Segmentação: bidi (Pango) + script (Pango) + fonte por caractere.

/// Níveis bidi por caractere do texto (Pango, UAX #9).
/// Atenção: `pango_log2vis_get_embedding_levels` devolve um
/// nível por caractere Unicode, não por byte.
fn niveis_bidi(texto: &str) -> Vec<u8> {
    let base = match pango::find_base_dir(texto) {
        pango::Direction::Rtl | pango::Direction::WeakRtl => pango::ffi::PANGO_DIRECTION_RTL,
        _ => pango::ffi::PANGO_DIRECTION_LTR,
    };
    unsafe {
        let mut base_dir = base;
        let niveis = pango::ffi::pango_log2vis_get_embedding_levels(
            texto.as_ptr() as *const std::ffi::c_char,
            texto.len() as i32,
            &mut base_dir,
        );
        if niveis.is_null() {
            return vec![0; texto.chars().count()];
        }
        let copia = std::slice::from_raw_parts(niveis, texto.chars().count()).to_vec();
        gtk4::glib::ffi::g_free(niveis as *mut std::ffi::c_void);
        copia
    }
}

/// Script de cada caractere (Pango ScriptIter sobre o texto).
fn scripts_do_texto(texto: &str, caracteres: &[(usize, char)]) -> Vec<Script> {
    let mut scripts = vec![Script::Common; caracteres.len()];
    let com_nul = format!("{texto}\0");
    let Ok(gstr) = gtk4::glib::GStr::from_str_with_nul(&com_nul) else {
        return scripts;
    };
    let base = gstr.as_str().as_ptr() as usize;
    let mut iter = pango::ScriptIter::new(gstr);
    loop {
        let (inicio, fim, script) = iter.range();
        let inicio = inicio.as_str().as_ptr() as usize - base;
        let fim = fim.as_str().as_ptr() as usize - base;
        for (i, (pos, _)) in caracteres.iter().enumerate() {
            if *pos >= inicio && *pos < fim {
                scripts[i] = script;
            }
        }
        if !iter.next_range() {
            break;
        }
    }
    scripts
}

/// Caractere que gruda no anterior: marca combinante, ZWJ/ZWNJ,
/// seletor de variação, modificador de emoji, keycap.
fn gruda_no_anterior(c: char) -> bool {
    let codigo = c as u32;
    matches!(codigo,
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x05BF
        | 0x05C1..=0x05C2 | 0x05C4..=0x05C7 | 0x0610..=0x061A
        | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4
        | 0x06E7..=0x06E8 | 0x06EA..=0x06ED | 0x0711 | 0x0730..=0x074A
        | 0x07A6..=0x07B0 | 0x07EB..=0x07F3 | 0x0816..=0x0819
        | 0x081B..=0x0823 | 0x0825..=0x0827 | 0x0829..=0x082D
        | 0x0859..=0x085B | 0x08D3..=0x08E1 | 0x08E3..=0x0902
        | 0x093A | 0x093C | 0x0941..=0x0948 | 0x094D | 0x0951..=0x0957
        | 0x0962..=0x0963 | 0x0981 | 0x09BC | 0x09C1..=0x09C4
        | 0x09CD | 0x09E2..=0x09E3 | 0x0A01..=0x0A02 | 0x0A3C
        | 0x0A41..=0x0A42 | 0x0A47..=0x0A48 | 0x0A4B..=0x0A4D
        | 0x0A51 | 0x0A70..=0x0A71 | 0x0A75 | 0x0A81..=0x0A82
        | 0x0ABC | 0x0AC1..=0x0AC5 | 0x0AC7..=0x0AC8 | 0x0ACD
        | 0x0AE2..=0x0AE3 | 0x0B01 | 0x0B3C | 0x0B3F | 0x0B41..=0x0B44
        | 0x0B4D | 0x0B56 | 0x0B62..=0x0B63 | 0x0B82 | 0x0BC0 | 0x0BCD
        | 0x0C3E..=0x0C40 | 0x0C46..=0x0C48 | 0x0C4A..=0x0C4D
        | 0x0C55..=0x0C56 | 0x0C62..=0x0C63 | 0x0C81 | 0x0CBC | 0x0CBF
        | 0x0CC6 | 0x0CCC..=0x0CCD | 0x0CE2..=0x0CE3 | 0x0D01
        | 0x0D41..=0x0D44 | 0x0D4D | 0x0D62..=0x0D63 | 0x0DCA
        | 0x0DD2..=0x0DD4 | 0x0DD6 | 0x0E31 | 0x0E34..=0x0E3A
        | 0x0E47..=0x0E4E | 0x0EB1 | 0x0EB4..=0x0EB9 | 0x0EBB..=0x0EBC
        | 0x0EC8..=0x0ECD | 0x0F18..=0x0F19 | 0x0F35 | 0x0F37 | 0x0F39
        | 0x0F71..=0x0F7E | 0x0F80..=0x0F84 | 0x0F86..=0x0F87
        | 0x0F8D..=0x0F97 | 0x0F99..=0x0FBC | 0x0FC6 | 0x102D..=0x1030
        | 0x1032..=0x1037 | 0x1039..=0x103A | 0x103D..=0x103E
        | 0x1058..=0x1059 | 0x105E..=0x1060 | 0x1071..=0x1074
        | 0x1082 | 0x1085..=0x1086 | 0x108D | 0x109D | 0x1160..=0x11FF
        | 0x135D..=0x135F | 0x1712..=0x1714 | 0x1732..=0x1734
        | 0x1752..=0x1753 | 0x1772..=0x1773 | 0x17B4..=0x17B5
        | 0x17B7..=0x17BD | 0x17C6 | 0x17C9..=0x17D3 | 0x17DD
        | 0x180B..=0x180E | 0x18A9 | 0x1920..=0x1922 | 0x1927..=0x1928
        | 0x1932 | 0x1939..=0x193B | 0x1A17..=0x1A18 | 0x1A1B | 0x1A56
        | 0x1A58..=0x1A5E | 0x1A60 | 0x1A62 | 0x1A65..=0x1A6C
        | 0x1A73..=0x1A7C | 0x1A7F | 0x1AB0..=0x1ABE | 0x1B00..=0x1B03
        | 0x1B34 | 0x1B36..=0x1B3A | 0x1B3C | 0x1B42 | 0x1B6B..=0x1B73
        | 0x1B80..=0x1B81 | 0x1BA2..=0x1BA5 | 0x1BA8..=0x1BA9 | 0x1BAB
        | 0x1BE6 | 0x1BE8..=0x1BE9 | 0x1BED | 0x1BEF..=0x1BF1
        | 0x1C2C..=0x1C33 | 0x1C36..=0x1C37 | 0x1CD0..=0x1CD2
        | 0x1CD4..=0x1CE0 | 0x1CE2..=0x1CE8 | 0x1CED | 0x1CF4
        | 0x1CF8..=0x1CF9 | 0x1DC0..=0x1DF5 | 0x1DFC..=0x1DFF
        | 0x200C..=0x200D | 0x20D0..=0x20F0 | 0x2CEF..=0x2CF1
        | 0x2D7F | 0x2DE0..=0x2DFF | 0x302A..=0x302D | 0x3099..=0x309A
        | 0xA66F..=0xA672 | 0xA674..=0xA67D | 0xA69E..=0xA69F
        | 0xA6F0..=0xA6F1 | 0xA802 | 0xA806 | 0xA80B | 0xA825..=0xA826
        | 0xA8C4 | 0xA8E0..=0xA8F1 | 0xA926..=0xA92D | 0xA947..=0xA951
        | 0xA980..=0xA982 | 0xA9B3 | 0xA9B6..=0xA9B9 | 0xA9BC
        | 0xA9E5 | 0xAA29..=0xAA2E | 0xAA31..=0xAA32 | 0xAA35..=0xAA36
        | 0xAA43 | 0xAA4C | 0xAA7C | 0xAAB0 | 0xAAB2..=0xAAB4
        | 0xAAB7..=0xAAB8 | 0xAABE..=0xAABF | 0xAAC1 | 0xAAEC..=0xAAED
        | 0xAAF6 | 0xABE5 | 0xABE8 | 0xABED | 0xFB1E | 0xFE00..=0xFE0F
        | 0xFE20..=0xFE2F | 0x101FD | 0x102E0 | 0x10376..=0x1037A
        | 0x10A01..=0x10A03 | 0x10A05..=0x10A06 | 0x10A0C..=0x10A0F
        | 0x10A38..=0x10A3A | 0x10A3F | 0x10AE5..=0x10AE6
        | 0x11001 | 0x11038..=0x11046 | 0x11070 | 0x11073 | 0x1107F..=0x11081
        | 0x110B3..=0x110B6 | 0x110B9..=0x110BA | 0x11100..=0x11102
        | 0x11127..=0x1112B | 0x1112D..=0x11134 | 0x11173 | 0x11180..=0x11181
        | 0x111B6..=0x111BE | 0x111CA..=0x111CC | 0x1122F..=0x11231
        | 0x11234 | 0x11236..=0x11237 | 0x112DF | 0x112E3..=0x112EA
        | 0x11300..=0x11301 | 0x1133C | 0x11340 | 0x11366..=0x1136C
        | 0x11370..=0x11374 | 0x11438..=0x1143F | 0x11442..=0x11444
        | 0x11446 | 0x114B3..=0x114B8 | 0x114BA | 0x114BF..=0x114C0
        | 0x114C2..=0x114C3 | 0x115B2..=0x115B5 | 0x115BC..=0x115BD
        | 0x115BF..=0x115C0 | 0x115DC..=0x115DD | 0x11633..=0x1163A
        | 0x1163D | 0x1163F..=0x11640 | 0x116AB | 0x116AD
        | 0x116B0..=0x116B5 | 0x116B7 | 0x1171D..=0x1171F
        | 0x11722..=0x11725 | 0x11727..=0x1172B | 0x11C30..=0x11C36
        | 0x11C38..=0x11C3D | 0x11C3F | 0x11C92..=0x11CA7
        | 0x11CAA..=0x11CB0 | 0x11CB2..=0x11CB3 | 0x11CB5..=0x11CB6
        | 0x16AF0..=0x16AF4 | 0x16B30..=0x16B36 | 0x16F8F..=0x16F92
        | 0x1BC9D..=0x1BC9E | 0x1BCA0..=0x1BCA3 | 0x1D167..=0x1D169
        | 0x1D173..=0x1D182 | 0x1D185..=0x1D18B | 0x1D1AA..=0x1D1AD
        | 0x1D242..=0x1D244 | 0x1DA00..=0x1DA36 | 0x1DA3B..=0x1DA6C
        | 0x1DA75 | 0x1DA84 | 0x1DA9B..=0x1DA9F | 0x1DAA1..=0x1DAAF
        | 0x1E8D0..=0x1E8D6 | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F
        | 0xE0100..=0xE01EF)
        || pango::is_zero_width(c)
}

/// Texto com moldagem de verdade (não é só trocar de fonte):
/// RTL, script complexo, marca combinante, sequência de emoji.
pub fn precisa_shaping(texto: &str) -> bool {
    texto.chars().any(|c| {
        pango::unichar_direction(c) == pango::Direction::Rtl
            || gruda_no_anterior(c)
            || matches!(c as u32, 0x0590..=0x08FF | 0x0900..=0x0D7F | 0x0E00..=0x0E7F
                | 0x0F00..=0x0FFF | 0x1000..=0x109F | 0x1780..=0x17FF
                | 0x1800..=0x18AF | 0x1F1E6..=0x1F1FF | 0xFB1D..=0xFDFF
                | 0xFE70..=0xFEFF)
    })
}

/// Run moldado em ordem visual (API de prova/teste e base do desenho).
#[derive(Clone, Debug)]
pub struct RunMoldado {
    pub fonte_nome: String,
    pub rtl: bool,
    pub nivel: u8,
    /// Trecho lógico do run.
    pub texto: String,
    /// (GID, texto do cluster, avanço em fração do tamanho).
    pub glifos: Vec<(u16, String, f64)>,
}

struct Segmento {
    texto: String,
    nivel: u8,
    fonte: Arc<FonteSistema>,
    glifos: Vec<GlifoMoldado>,
}

fn sanitizar(texto: &str) -> String {
    texto
        .chars()
        .map(|c| if c.is_control() && c != ' ' { ' ' } else { c })
        .collect()
}

/// Segmenta e molda o texto; devolve os segmentos em ordem visual.
/// `decisoes`: fonte já escolhida pra um segmento (chave texto+
/// nível), pra desenho repetir a escolha da embutida.
fn moldar_segmentos(
    texto: &str,
    estilo: Estilo,
    decisoes: &mut HashMap<String, String>,
    registrar_decisoes: bool,
) -> Option<Vec<Segmento>> {
    let texto = sanitizar(texto);
    if texto.trim().is_empty() {
        // Só espaço: um run na fonte preferida, se houver.
        let fonte = fonte_preferida(estilo)?;
        let glifos = moldar_run(&fonte, &texto, false, Script::Common)?;
        return Some(vec![Segmento {
            texto,
            nivel: 0,
            fonte,
            glifos,
        }]);
    }
    let caracteres: Vec<(usize, char)> = texto.char_indices().collect();
    let niveis = niveis_bidi(&texto);
    let scripts = scripts_do_texto(&texto, &caracteres);
    // Fonte por caractere.
    let preferida = fonte_preferida(estilo);
    let mut fontes: Vec<Option<Arc<FonteSistema>>> = vec![None; caracteres.len()];
    for (i, (_, c)) in caracteres.iter().enumerate() {
        if gruda_no_anterior(*c) && i > 0 {
            continue; // herda do anterior, abaixo
        }
        let proximo = caracteres.get(i + 1).map(|(_, p)| *p);
        if apresentacao_emoji(*c, proximo) {
            if let Some(cor) = fonte_cor_para_char(*c, estilo) {
                fontes[i] = Some(cor);
                continue;
            }
        }
        if let Some(fonte) = &preferida {
            if fonte.glifo(*c).is_some() {
                fontes[i] = Some(fonte.clone());
                continue;
            }
        }
        fontes[i] = fontes_que_cobrem(*c, estilo)
            .into_iter()
            .next()
            .or_else(|| fonte_cor_para_char(*c, estilo));
    }
    // Neutros/marcas: herdam a fonte vizinha que cobre; marca
    // herda a anterior mesmo sem cobertura própria (o HarfBuzz
    // compõe; se virar .notdef, a troca de fonte do run resolve).
    for i in 0..caracteres.len() {
        if fontes[i].is_some() {
            continue;
        }
        let c = caracteres[i].1;
        let anterior = (0..i).rev().find_map(|j| fontes[j].clone());
        let seguinte = (i + 1..caracteres.len()).find_map(|j| fontes[j].clone());
        fontes[i] = if gruda_no_anterior(c) {
            anterior.or(seguinte)
        } else if let Some(fonte) = &anterior {
            if fonte.glifo(c).is_some() {
                anterior
            } else if let Some(fonte) = &preferida {
                if fonte.glifo(c).is_some() {
                    preferida.clone()
                } else {
                    seguinte
                }
            } else {
                seguinte
            }
        } else if let Some(fonte) = &preferida {
            if fonte.glifo(c).is_some() {
                preferida.clone()
            } else {
                seguinte
            }
        } else {
            seguinte
        };
    }
    // Sem fonte pra algum caractere: usa a preferida (vai virar
    // .notdef visível, não "?") ou desiste se nem ela existe.
    let reserva = preferida
        .clone()
        .or_else(|| fontes.iter().flatten().next().cloned())?;
    for fonte in fontes.iter_mut() {
        if fonte.is_none() {
            *fonte = Some(reserva.clone());
        }
    }
    // Agrupa em runs (nível + script resolvido + fonte).
    let mut script_resolvido = scripts.clone();
    let mut ultimo = Script::Common;
    for script in script_resolvido.iter_mut() {
        if matches!(script, Script::Common | Script::Inherited) {
            *script = ultimo;
        } else {
            ultimo = *script;
        }
    }
    let mut ultimo = Script::Common;
    for script in script_resolvido.iter_mut().rev() {
        if matches!(script, Script::Common | Script::Inherited) {
            *script = ultimo;
        } else {
            ultimo = *script;
        }
    }
    struct RunBruto {
        inicio: usize,
        fim: usize,
        nivel: u8,
        script: Script,
        fonte: Arc<FonteSistema>,
    }
    let mut runs: Vec<RunBruto> = Vec::new();
    for (i, (pos, c)) in caracteres.iter().enumerate() {
        let nivel = niveis.get(i).copied().unwrap_or(0);
        let fonte = fontes[i].clone().unwrap();
        let fim = pos + c.len_utf8();
        match runs.last_mut() {
            Some(run)
                if run.nivel == nivel
                    && run.script == script_resolvido[i]
                    && chave_fonte(&run.fonte) == chave_fonte(&fonte) =>
            {
                run.fim = fim;
            }
            _ => runs.push(RunBruto {
                inicio: *pos,
                fim,
                nivel,
                script: script_resolvido[i],
                fonte,
            }),
        }
    }
    // Molda cada run; .notdef inesperado tenta outra fonte que
    // cobre o caractere do cluster (sequência de emoji, por ex.).
    let mut segmentos: Vec<Segmento> = Vec::new();
    for run in runs {
        let trecho = texto[run.inicio..run.fim].to_string();
        let rtl = run.nivel % 2 == 1;
        let chave_decisao = format!("{}\u{1}{}", run.nivel, trecho);
        let mut fonte = run.fonte.clone();
        if let Some(nome) = decisoes.get(&chave_decisao) {
            // Repete a fonte decidida na embutida, se ela cobre o run.
            if let Some(alternativa) = trecho.chars().find(|c| !c.is_whitespace()).and_then(|c| {
                fontes_que_cobrem(c, estilo)
                    .into_iter()
                    .find(|f| chave_fonte(f) == *nome)
            }) {
                fonte = alternativa;
            }
        }
        let mut glifos = moldar_run(&fonte, &trecho, rtl, run.script)?;
        let tem_notdef = |glifos: &[GlifoMoldado]| {
            glifos.iter().any(|g| {
                g.gid == 0
                    && g.cluster
                        .chars()
                        .any(|c| !c.is_whitespace() && !gruda_no_anterior(c))
            })
        };
        if tem_notdef(&glifos) && !decisoes.contains_key(&chave_decisao) {
            if let Some(c) = glifos
                .iter()
                .find(|g| g.gid == 0)
                .and_then(|g| g.cluster.chars().next())
            {
                for alternativa in fontes_que_cobrem(c, estilo) {
                    if chave_fonte(&alternativa) == chave_fonte(&fonte) {
                        continue;
                    }
                    if let Some(novos) = moldar_run(&alternativa, &trecho, rtl, run.script) {
                        if !tem_notdef(&novos) {
                            fonte = alternativa;
                            glifos = novos;
                            break;
                        }
                    }
                }
            }
        }
        if registrar_decisoes {
            decisoes.insert(chave_decisao, chave_fonte(&fonte));
        }
        segmentos.push(Segmento {
            texto: trecho,
            nivel: run.nivel,
            fonte,
            glifos,
        });
    }
    // Ordem visual: regra L2 do UAX #9 sobre os runs.
    let nivel_max = segmentos.iter().map(|s| s.nivel).max().unwrap_or(0);
    let nivel_min_impar = segmentos
        .iter()
        .map(|s| s.nivel)
        .filter(|n| n % 2 == 1)
        .min();
    if let Some(min_impar) = nivel_min_impar {
        for nivel in (min_impar..=nivel_max).rev() {
            let mut i = 0;
            while i < segmentos.len() {
                if segmentos[i].nivel >= nivel {
                    let inicio = i;
                    while i < segmentos.len() && segmentos[i].nivel >= nivel {
                        i += 1;
                    }
                    segmentos[inicio..i].reverse();
                } else {
                    i += 1;
                }
            }
        }
    }
    Some(segmentos)
}

/// Molda o texto e devolve os runs em ordem visual (prova/teste).
pub fn moldar_texto(
    texto: &str,
    familia: Familia,
    negrito: bool,
    italico: bool,
) -> Option<Vec<RunMoldado>> {
    let segmentos = moldar_segmentos(
        texto,
        Estilo::de(familia, negrito, italico),
        &mut HashMap::new(),
        true,
    )?;
    Some(
        segmentos
            .into_iter()
            .map(|s| RunMoldado {
                fonte_nome: s.fonte.nome.clone(),
                rtl: s.nivel % 2 == 1,
                nivel: s.nivel,
                texto: s.texto,
                glifos: s
                    .glifos
                    .into_iter()
                    .map(|g| (g.gid, g.cluster, g.avanco))
                    .collect(),
            })
            .collect(),
    )
}

/// Largura moldada do texto, em fração do tamanho da fonte.
pub fn largura_moldada(texto: &str, familia: Familia, negrito: bool, italico: bool) -> Option<f64> {
    let segmentos = moldar_segmentos(
        texto,
        Estilo::de(familia, negrito, italico),
        &mut HashMap::new(),
        true,
    )?;
    Some(
        segmentos
            .iter()
            .flat_map(|s| s.glifos.iter())
            .map(|g| g.avanco)
            .sum(),
    )
}

// ---------------------------------------------------------------------
// Fonte mundial pronta (embutida) e desenho.

/// Uma fonte embutida do conjunto mundial.
struct FonteRun {
    apelido: String,
    chave: String,
    /// GID original -> código do PDF.
    mapa_glifo: HashMap<u16, u16>,
    /// Bytes por código: 2 (Type0) ou 1 (Type3 colorida).
    bytes_codigo: u8,
}

/// Conjunto de fontes embutidas + decisões de moldagem, pronto
/// pra desenhar qualquer linha dos textos que o geraram.
pub struct MundialPronto {
    fontes: Vec<FonteRun>,
    estilo: Estilo,
    decisoes: Mutex<HashMap<String, String>>,
    cache_largura: Mutex<HashMap<String, f64>>,
}

/// Glifo pronto pra desenhar na cópia.
pub(crate) struct GlifoVisual {
    pub(crate) codigo: u16,
    pub(crate) n_bytes: u8,
    /// Cluster é espaço (pra justificar distribuindo nele).
    pub(crate) espaco: bool,
    /// Avanço moldado (fração do tamanho).
    pub(crate) avanco: f64,
    /// Largura declarada no /W (fração), pra ajuste TJ.
    pub(crate) largura_w: f64,
    pub(crate) desloc_x: f64,
    pub(crate) desloc_y: f64,
}

/// Run em ordem visual, pronto pra desenhar.
pub(crate) struct RunVisual {
    pub(crate) apelido: String,
    pub(crate) glifos: Vec<GlifoVisual>,
}

impl MundialPronto {
    fn fonte_run(&self, chave: &str) -> Option<&FonteRun> {
        self.fontes.iter().find(|f| f.chave == chave)
    }

    /// Runs visuais da linha, com códigos do PDF.
    pub(crate) fn moldar_visual(&self, linha: &str) -> Option<Vec<RunVisual>> {
        let segmentos = {
            let mut decisoes = self.decisoes.lock().ok()?;
            moldar_segmentos(linha, self.estilo, &mut decisoes, false)?
        };
        let mut runs = Vec::new();
        for segmento in segmentos {
            let chave = chave_fonte(&segmento.fonte);
            // Fonte colorida pode vir em partes (Type3 de 1 byte):
            // escolhe a parte que tem os glifos do segmento.
            let fonte_run = self
                .fontes
                .iter()
                .filter(|f| f.chave == chave)
                .find(|f| {
                    segmento
                        .glifos
                        .iter()
                        .all(|g| g.gid == 0 || f.mapa_glifo.contains_key(&g.gid))
                })
                .or_else(|| self.fonte_run(&chave));
            let Some(fonte_run) = fonte_run else {
                continue;
            };
            let glifos = segmento
                .glifos
                .iter()
                .map(|g| {
                    // Glifo fora do subset (linha diferente da
                    // embutida): cai pro glifo do cmap do cluster,
                    // se ele entrou; senão .notdef.
                    let codigo = fonte_run
                        .mapa_glifo
                        .get(&g.gid)
                        .copied()
                        .or_else(|| {
                            g.cluster.chars().next().and_then(|c| {
                                segmento
                                    .fonte
                                    .glifo(c)
                                    .and_then(|gid| fonte_run.mapa_glifo.get(&gid).copied())
                            })
                        })
                        .unwrap_or(0);
                    GlifoVisual {
                        codigo,
                        n_bytes: fonte_run.bytes_codigo,
                        espaco: g.cluster == " ",
                        avanco: g.avanco,
                        largura_w: segmento.fonte.largura_glifo(g.gid),
                        desloc_x: g.desloc_x,
                        desloc_y: g.desloc_y,
                    }
                })
                .collect();
            runs.push(RunVisual {
                apelido: fonte_run.apelido.clone(),
                glifos,
            });
        }
        Some(runs)
    }

    /// Largura moldada em fração do tamanho (com cache: a quebra
    /// de linha mede muito).
    pub fn largura(&self, texto: &str) -> f64 {
        if let Ok(cache) = self.cache_largura.lock() {
            if let Some(largura) = cache.get(texto) {
                return *largura;
            }
        }
        let largura = self
            .decisoes
            .lock()
            .ok()
            .and_then(|mut decisoes| moldar_segmentos(texto, self.estilo, &mut decisoes, false))
            .map(|segmentos| {
                segmentos
                    .iter()
                    .flat_map(|s| s.glifos.iter())
                    .map(|g| g.avanco)
                    .sum()
            })
            .unwrap_or_else(|| texto.chars().count() as f64 * 0.5);
        if let Ok(mut cache) = self.cache_largura.lock() {
            if cache.len() < 4096 {
                cache.insert(texto.to_string(), largura);
            }
        }
        largura
    }

    /// Dá pra desenhar esse texto com as fontes embutidas?
    /// (.notdef de caractere sem fonte no sistema não derruba:
    /// o resto sai certo e o buraco é visível, não um "?".)
    pub fn cobre(&self, texto: &str) -> bool {
        let texto: String = texto
            .chars()
            .filter(|c| !matches!(c, '\n' | '\r' | '\t'))
            .collect();
        let segmentos =
            self.decisoes.lock().ok().and_then(|mut decisoes| {
                moldar_segmentos(&texto, self.estilo, &mut decisoes, false)
            });
        let Some(segmentos) = segmentos else {
            return false;
        };
        segmentos.iter().all(|segmento| {
            let chave = chave_fonte(&segmento.fonte);
            match self.fonte_run(&chave) {
                Some(fonte_run) => segmento
                    .glifos
                    .iter()
                    .all(|g| g.gid == 0 || fonte_run.mapa_glifo.contains_key(&g.gid)),
                None => false,
            }
        })
    }

    /// Códigos concatenados (só faz sentido com uma fonte só;
    /// o desenho de verdade é run a run em `copia_desenho`).
    pub fn codificar(&self, texto: &str) -> Vec<u8> {
        self.moldar_visual(texto)
            .map(|runs| {
                runs.iter()
                    .flat_map(|run| run.glifos.iter())
                    .flat_map(|g| g.codigo.to_be_bytes())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Resultado de embutir o conjunto mundial.
pub struct MundialEmbutido {
    pub pronta: FontePronta,
    /// (apelido, objeto) de cada fonte, pra registrar nos recursos.
    pub registradas: Vec<(String, ObjectId)>,
    /// Descrições `sistema|nome|kb`, uma por fonte.
    pub descricoes: Vec<String>,
}

/// Embute as fontes necessárias pros `textos` (união do estilo),
/// cada uma em subset só com os glifos moldados usados.
/// `apelidos`: nomes de recurso disponíveis, um por fonte.
pub fn embutir_mundial(
    doc: &mut Document,
    familia: Familia,
    negrito: bool,
    italico: bool,
    textos: &[String],
    apelidos: &[String],
) -> Option<MundialEmbutido> {
    let estilo = Estilo::de(familia, negrito, italico);
    let mut decisoes: HashMap<String, String> = HashMap::new();
    // Por fonte: glifos usados + ToUnicode por glifo.
    struct Coleta {
        fonte: Arc<FonteSistema>,
        glifos: BTreeSet<u16>,
        tounicode: BTreeMap<u16, String>,
    }
    let mut coletas: BTreeMap<String, Coleta> = BTreeMap::new();
    let mut sem_fonte = false;
    for texto in textos {
        for linha in texto.split('\n') {
            let segmentos = moldar_segmentos(linha, estilo, &mut decisoes, true)?;
            for segmento in segmentos {
                let chave = chave_fonte(&segmento.fonte);
                let coleta = coletas.entry(chave).or_insert_with(|| Coleta {
                    fonte: segmento.fonte.clone(),
                    glifos: BTreeSet::new(),
                    tounicode: BTreeMap::new(),
                });
                for glifo in &segmento.glifos {
                    if glifo.gid == 0
                        && glifo
                            .cluster
                            .chars()
                            .any(|c| !c.is_whitespace() && !c.is_control())
                    {
                        // Sem fonte no sistema: sai .notdef +
                        // ActualText, e o status avisa (descricao).
                        sem_fonte = true;
                    }
                    if glifo.gid != 0 {
                        coleta.glifos.insert(glifo.gid);
                        coleta
                            .tounicode
                            .entry(glifo.gid)
                            .or_insert_with(|| glifo.cluster.clone());
                    }
                }
                // Também o glifo sem moldagem de cada caractere:
                // reserva pro desenho de linha quebrada diferente.
                // Na fonte colorida não: imagem de reserva custa
                // KBs e sequência de emoji não quebra no meio.
                if segmento.fonte.tipo() == crate::subset_fonte::TipoFonte::BitmapCor
                    || segmento.fonte.tem_sbix()
                {
                    continue;
                }
                for c in segmento.texto.chars() {
                    if let Some(gid) = segmento.fonte.glifo(c) {
                        coleta.glifos.insert(gid);
                        coleta.tounicode.entry(gid).or_insert_with(|| c.to_string());
                    }
                }
            }
        }
    }
    if coletas.is_empty() {
        return None;
    }
    // Apelidos necessários: 1 por fonte vetorial, 1 por parte de
    // 200 glifos de fonte colorida (Type3 é código de 1 byte).
    let necessarios: usize = coletas
        .values()
        .map(|coleta| {
            if coleta.fonte.tipo() == crate::subset_fonte::TipoFonte::BitmapCor
                || coleta.fonte.tem_sbix()
            {
                coleta.glifos.len().div_ceil(200).max(1)
            } else {
                1
            }
        })
        .sum();
    if necessarios > apelidos.len() {
        return None;
    }
    let mut fontes_run = Vec::new();
    let mut registradas = Vec::new();
    let mut descricoes = Vec::new();
    let primeiro_apelido = apelidos[0].clone();
    let mut apelidos = apelidos.iter();
    for (chave, coleta) in coletas {
        if coleta.fonte.tipo() == crate::subset_fonte::TipoFonte::BitmapCor
            || coleta.fonte.tem_sbix()
        {
            let glifos: Vec<u16> = coleta.glifos.iter().copied().collect();
            for parte in glifos.chunks(200) {
                let apelido = apelidos.next()?;
                let embutida = embutir_fonte_cor(doc, &coleta.fonte, parte, &coleta.tounicode)?;
                registradas.push((apelido.clone(), embutida.id));
                if !descricoes.contains(&embutida.descricao) {
                    descricoes.push(embutida.descricao.clone());
                }
                fontes_run.push(FonteRun {
                    apelido: apelido.clone(),
                    chave: chave.clone(),
                    mapa_glifo: embutida.mapa_glifo,
                    bytes_codigo: 1,
                });
            }
        } else {
            let apelido = apelidos.next()?;
            let embutida = embutir_glifos(doc, &coleta.fonte, &coleta.glifos, &coleta.tounicode)?;
            registradas.push((apelido.clone(), embutida.id));
            if !descricoes.contains(&embutida.descricao) {
                descricoes.push(embutida.descricao.clone());
            }
            fontes_run.push(FonteRun {
                apelido: apelido.clone(),
                chave,
                mapa_glifo: embutida.mapa_glifo,
                bytes_codigo: 2,
            });
        }
    }
    if sem_fonte {
        descricoes.push("semfonte".to_string());
    }
    let pronta = FontePronta {
        apelido: primeiro_apelido,
        codificador: Codificador::Mundial(Arc::new(MundialPronto {
            fontes: fontes_run,
            estilo,
            decisoes: Mutex::new(decisoes),
            cache_largura: Mutex::new(HashMap::new()),
        })),
        larguras: None,
        descricao: descricoes.first().cloned().unwrap_or_default(),
    };
    Some(MundialEmbutido {
        pronta,
        registradas,
        descricoes,
    })
}

// ---------------------------------------------------------------------
// Emoji colorido (CBDT/CBLC) embutido como fonte Type3 com imagem
// por glifo: é o caminho quando nenhuma fonte de contorno cobre o
// emoji (sequências ZWJ, bandeira, tom de pele, keycap) ou quando
// a apresentação é emoji e há fonte colorida no sistema.

struct ImagemGlifoCor {
    png: Vec<u8>,
    /// Métricas já em espaço de glifo (1000 por em).
    largura: f64,
    altura: f64,
    bearing_x: f64,
    bearing_y: f64,
}

fn u16be_local(b: &[u8], pos: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(pos)?, *b.get(pos + 1)?]))
}
fn u32be_local(b: &[u8], pos: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *b.get(pos)?,
        *b.get(pos + 1)?,
        *b.get(pos + 2)?,
        *b.get(pos + 3)?,
    ]))
}

/// Extrai o PNG e as métricas de um glifo colorido: CBDT
/// (maior strike) ou, sem CBDT, sbix (Apple Color Emoji e afins).
fn imagem_glifo_cor(fonte: &FonteSistema, gid: u16) -> Option<ImagemGlifoCor> {
    let sfnt = crate::subset_fonte::ler_sfnt(fonte.bytes(), fonte.indice()).ok()?;
    if sfnt.tabela(fonte.bytes(), b"CBLC").is_none() {
        return imagem_glifo_sbix(fonte, &sfnt, gid);
    }
    let cblc = sfnt.tabela(fonte.bytes(), b"CBLC")?;
    let cbdt = sfnt.tabela(fonte.bytes(), b"CBDT")?;
    let total_strikes = u32be_local(cblc, 4)? as usize;
    let mut melhor: Option<ImagemGlifoCor> = None;
    let mut melhor_ppem = 0f64;
    for strike in 0..total_strikes {
        let base = 8 + strike * 48;
        let array_offset = u32be_local(cblc, base)? as usize;
        let total_subtabelas = u32be_local(cblc, base + 8)? as usize;
        let inicio_glifo = u16be_local(cblc, base + 40)?;
        let fim_glifo = u16be_local(cblc, base + 42)?;
        let ppem_y = *cblc.get(base + 45)? as f64;
        if gid < inicio_glifo || gid > fim_glifo || ppem_y <= 0.0 || ppem_y <= melhor_ppem {
            continue;
        }
        for sub in 0..total_subtabelas {
            let entrada = array_offset + sub * 8;
            let primeiro = u16be_local(cblc, entrada)?;
            let ultimo = u16be_local(cblc, entrada + 2)?;
            if gid < primeiro || gid > ultimo {
                continue;
            }
            let adicional = u32be_local(cblc, entrada + 4)? as usize;
            let sub_base = array_offset + adicional;
            let formato_indice = u16be_local(cblc, sub_base)?;
            let formato_imagem = u16be_local(cblc, sub_base + 2)?;
            let dados_offset = u32be_local(cblc, sub_base + 4)? as usize;
            // Offset e tamanho da imagem do glifo no CBDT.
            let (img_inicio, img_fim, metricas_grandes) = match formato_indice {
                1 => {
                    let i = (gid - primeiro) as usize;
                    let a = u32be_local(cblc, sub_base + 8 + i * 4)? as usize;
                    let b = u32be_local(cblc, sub_base + 8 + (i + 1) * 4)? as usize;
                    (dados_offset + a, dados_offset + b, None)
                }
                3 => {
                    let i = (gid - primeiro) as usize;
                    let a = u16be_local(cblc, sub_base + 8 + i * 2)? as usize;
                    let b = u16be_local(cblc, sub_base + 8 + (i + 1) * 2)? as usize;
                    (dados_offset + a, dados_offset + b, None)
                }
                2 | 5 => {
                    let tamanho = u32be_local(cblc, sub_base + 8)? as usize;
                    let metricas = cblc.get(sub_base + 12..sub_base + 20)?;
                    let indice = if formato_indice == 2 {
                        (gid - primeiro) as usize
                    } else {
                        let total = u32be_local(cblc, sub_base + 20)? as usize;
                        let mut achado = None;
                        for i in 0..total {
                            if u16be_local(cblc, sub_base + 24 + i * 2)? == gid {
                                achado = Some(i);
                                break;
                            }
                        }
                        achado?
                    };
                    let a = dados_offset + indice * tamanho;
                    (a, a + tamanho, Some(metricas.to_vec()))
                }
                4 => {
                    let total = u32be_local(cblc, sub_base + 8)? as usize;
                    let mut achado = None;
                    for i in 0..total {
                        let g = u16be_local(cblc, sub_base + 12 + i * 6)?;
                        if g == gid {
                            let a = u16be_local(cblc, sub_base + 12 + i * 6 + 2)? as usize;
                            let b = if i + 1 < total {
                                u16be_local(cblc, sub_base + 12 + (i + 1) * 6 + 2)? as usize
                            } else {
                                a
                            };
                            achado = Some((dados_offset + a, dados_offset + b));
                            break;
                        }
                    }
                    let (a, b) = achado?;
                    (a, b, None)
                }
                _ => continue,
            };
            if img_fim <= img_inicio || img_fim > cbdt.len() {
                continue;
            }
            let dados = &cbdt[img_inicio..img_fim];
            // Métricas + PNG conforme o formato da imagem.
            let (altura_px, largura_px, bearing_x, bearing_y, png) = match formato_imagem {
                17 => {
                    // SmallGlyphMetrics (5 bytes) + PNG com tamanho.
                    let altura = *dados.first()? as f64;
                    let largura = *dados.get(1)? as f64;
                    let bx = *dados.get(2)? as i8 as f64;
                    let by = *dados.get(3)? as i8 as f64;
                    let tamanho_png = u32be_local(dados, 5)? as usize;
                    let png = dados.get(9..9 + tamanho_png)?.to_vec();
                    (altura, largura, bx, by, png)
                }
                18 => {
                    // BigGlyphMetrics (8 bytes) + PNG com tamanho.
                    let altura = *dados.first()? as f64;
                    let largura = *dados.get(1)? as f64;
                    let bx = *dados.get(2)? as i8 as f64;
                    let by = *dados.get(3)? as i8 as f64;
                    let tamanho_png = u32be_local(dados, 8)? as usize;
                    let png = dados.get(12..12 + tamanho_png)?.to_vec();
                    (altura, largura, bx, by, png)
                }
                19 => {
                    // Só PNG; métricas vêm do índice (formato 2/5).
                    let metricas = metricas_grandes?;
                    let altura = *metricas.first()? as f64;
                    let largura = *metricas.get(1)? as f64;
                    let bx = *metricas.get(2)? as i8 as f64;
                    let by = *metricas.get(3)? as i8 as f64;
                    let tamanho_png = u32be_local(dados, 0)? as usize;
                    let png = dados.get(4..4 + tamanho_png)?.to_vec();
                    (altura, largura, bx, by, png)
                }
                _ => continue,
            };
            let escala = 1000.0 / ppem_y;
            melhor = Some(ImagemGlifoCor {
                png,
                largura: largura_px * escala,
                altura: altura_px * escala,
                bearing_x: bearing_x * escala,
                bearing_y: bearing_y * escala,
            });
            melhor_ppem = ppem_y;
        }
    }
    melhor
}

/// Glifo `sbix`: strikes com PNG/JPEG por glifo. Métricas:
/// originOffsetX/Y em unidades da fonte; o tamanho em pixels
/// sai do próprio PNG (decodificado depois) e a escala é
/// ppem -> 1000/em, igual ao CBDT. `dupe` aponta pra outro
/// glifo (segue, com teto); `flip`/mask não entram.
fn imagem_glifo_sbix(
    fonte: &FonteSistema,
    sfnt: &crate::subset_fonte::Sfnt,
    gid: u16,
) -> Option<ImagemGlifoCor> {
    let sbix = sfnt.tabela(fonte.bytes(), b"sbix")?;
    let total_strikes = u32be_local(sbix, 4)? as usize;
    if total_strikes == 0 || total_strikes > 64 {
        return None;
    }
    // Nº de glifos pra validar os offsets do strike.
    let maxp = sfnt.tabela(fonte.bytes(), b"maxp")?;
    let total_glifos = u16be_local(maxp, 4)? as usize;
    let mut melhor: Option<ImagemGlifoCor> = None;
    let mut melhor_ppem = 0f64;
    for strike in 0..total_strikes {
        let base_strike = u32be_local(sbix, 8 + strike * 4)? as usize;
        let ppem = u16be_local(sbix, base_strike)? as f64;
        if ppem <= 0.0 || ppem <= melhor_ppem {
            continue;
        }
        // Offsets dos dados de cada glifo, relativos ao strike.
        let offset_glifo = |g: u16| -> Option<(usize, usize)> {
            let i = g as usize;
            if i >= total_glifos {
                return None;
            }
            let a = u32be_local(sbix, base_strike + 4 + i * 4)? as usize;
            let b = u32be_local(sbix, base_strike + 4 + (i + 1) * 4)? as usize;
            Some((base_strike + a, base_strike + b))
        };
        let mut atual = gid;
        let mut dados = None;
        for _ in 0..8 {
            let (inicio, fim) = offset_glifo(atual)?;
            if fim <= inicio || fim > sbix.len() || fim - inicio < 8 {
                break;
            }
            let registro = &sbix[inicio..fim];
            let tipo = &registro[4..8];
            if tipo == b"dupe" {
                atual = u16be_local(registro, 8)?;
                continue;
            }
            if tipo == b"png " || tipo == b"jpg " {
                dados = Some(registro.to_vec());
            }
            break;
        }
        let Some(registro) = dados else { continue };
        let origem_x = i16::from_be_bytes([registro[0], registro[1]]) as f64;
        let origem_y = i16::from_be_bytes([registro[2], registro[3]]) as f64;
        let png = registro[8..].to_vec();
        // Tamanho em pixels do cabeçalho PNG (IHDR) ou JPEG (SOF):
        // sem ele não dá pra escalar; decodificar aqui custaria
        // o pixbuf duas vezes.
        let (largura_px, altura_px) = tamanho_imagem(&png)?;
        let escala = 1000.0 / ppem;
        // originOffset: deslocamento da origem do glifo até o
        // canto inferior esquerdo da imagem, em unidades da
        // fonte (upem da fonte, não 1000). Bearing no espaço
        // 1000/em: x = origem_x, y(topo) = origem_y + altura.
        let upem = fonte.unidades_em();
        melhor = Some(ImagemGlifoCor {
            png,
            largura: largura_px * escala,
            altura: altura_px * escala,
            bearing_x: origem_x * 1000.0 / upem,
            bearing_y: origem_y * 1000.0 / upem + altura_px * escala,
        });
        melhor_ppem = ppem;
    }
    melhor
}

/// (largura, altura) em pixels de PNG ou JPEG, pelo cabeçalho.
fn tamanho_imagem(dados: &[u8]) -> Option<(f64, f64)> {
    if dados.starts_with(b"\x89PNG") && dados.len() >= 24 {
        let largura = u32be_local(dados, 16)? as f64;
        let altura = u32be_local(dados, 20)? as f64;
        return Some((largura, altura));
    }
    if dados.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2usize;
        while i + 9 < dados.len() {
            if dados[i] != 0xFF {
                return None;
            }
            let marcador = dados[i + 1];
            let tamanho = u16be_local(dados, i + 2)? as usize;
            if (0xC0..=0xCF).contains(&marcador) && marcador != 0xC4 && marcador != 0xC8 {
                let altura = u16be_local(dados, i + 5)? as f64;
                let largura = u16be_local(dados, i + 7)? as f64;
                return Some((largura, altura));
            }
            i += 2 + tamanho;
        }
    }
    None
}

/// Decodifica o PNG do glifo (gdk-pixbuf, que já vem com o GTK)
/// em planos RGB e alfa separados, prontos pro PDF.
type PngDecodificado = (i32, i32, Vec<u8>, Option<Vec<u8>>);

fn decodificar_png(png: &[u8]) -> Option<PngDecodificado> {
    use gtk4::gdk_pixbuf::prelude::PixbufLoaderExt;
    let loader = gtk4::gdk_pixbuf::PixbufLoader::new();
    loader.write(png).ok()?;
    loader.close().ok()?;
    let pixbuf = loader.pixbuf()?;
    // Strike de emoji vem grande (109px+): 96px basta pro
    // tamanho de campo/bloco e corta o peso da cópia.
    let pixbuf = if pixbuf.width() > 96 || pixbuf.height() > 96 {
        let escala = 96.0 / pixbuf.width().max(pixbuf.height()) as f64;
        pixbuf
            .scale_simple(
                ((pixbuf.width() as f64 * escala) as i32).max(1),
                ((pixbuf.height() as f64 * escala) as i32).max(1),
                gtk4::gdk_pixbuf::InterpType::Bilinear,
            )
            .unwrap_or(pixbuf)
    } else {
        pixbuf
    };
    let (largura, altura) = (pixbuf.width(), pixbuf.height());
    let canais = pixbuf.n_channels() as usize;
    let rowstride = pixbuf.rowstride() as usize;
    let pixels = pixbuf.read_pixel_bytes();
    let mut rgb = Vec::with_capacity((largura * altura * 3) as usize);
    let mut alfa = Vec::with_capacity((largura * altura) as usize);
    for y in 0..altura as usize {
        for x in 0..largura as usize {
            let pos = y * rowstride + x * canais;
            let px = pixels.get(pos..pos + canais)?;
            match canais {
                4 => {
                    rgb.extend_from_slice(&px[0..3]);
                    alfa.push(px[3]);
                }
                3 => {
                    rgb.extend_from_slice(px);
                    alfa.push(255);
                }
                1 => {
                    rgb.extend_from_slice(&[px[0], px[0], px[0]]);
                    alfa.push(255);
                }
                _ => return None,
            }
        }
    }
    let tem_alfa = alfa.iter().any(|a| *a != 255);
    Some((
        largura,
        altura,
        rgb,
        if tem_alfa { Some(alfa) } else { None },
    ))
}

/// Fonte colorida embutida (Type3), pronta pra referenciar.
pub struct EmbutidaCor {
    pub id: ObjectId,
    /// GID original -> código de 1 byte do Type3.
    pub mapa_glifo: HashMap<u16, u16>,
    pub descricao: String,
    pub tamanho_embutido: usize,
}

/// Embute até 200 glifos de uma fonte CBDT como Type3: cada
/// glifo é uma imagem XObject (RGB + SMask) desenhada no
/// CharProc, com Widths e ToUnicode como qualquer fonte.
pub fn embutir_fonte_cor(
    doc: &mut Document,
    fonte: &FonteSistema,
    glifos: &[u16],
    tounicode: &BTreeMap<u16, String>,
) -> Option<EmbutidaCor> {
    use lopdf::{Dictionary, Object, Stream, StringFormat};
    if glifos.is_empty() || glifos.len() > 200 {
        return None;
    }
    // Glifo sem bitmap (ZWJ/espaço de reserva, por ex.) fica fora
    // do Type3: quem desenha cai no .notdef de avanço zero dele.
    let glifos_com_imagem: Vec<(u16, ImagemGlifoCor)> = glifos
        .iter()
        .filter_map(|gid| imagem_glifo_cor(fonte, *gid).map(|img| (*gid, img)))
        .collect();
    if glifos_com_imagem.is_empty() {
        return None;
    }
    let glifos: Vec<u16> = glifos_com_imagem.iter().map(|(gid, _)| *gid).collect();
    let glifos = &glifos[..];
    let mut mapa_glifo = HashMap::new();
    let mut char_procs = Dictionary::new();
    let mut xobjects = Dictionary::new();
    let mut diferencas: Vec<Object> = vec![Object::Integer(1)];
    let mut larguras: Vec<Object> = Vec::new();
    let mut caixa = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut tamanho_embutido = 0usize;
    for (i, gid) in glifos.iter().enumerate() {
        let codigo = (i + 1) as u16;
        mapa_glifo.insert(*gid, codigo);
        let nome_glifo = format!("g{codigo}");
        diferencas.push(Object::Name(nome_glifo.as_bytes().to_vec()));
        let largura = fonte.largura_glifo(*gid) * 1000.0;
        larguras.push(Object::Real(largura as f32));
        let imagem = &glifos_com_imagem[i].1;
        let (px_largura, px_altura, rgb, alfa) = decodificar_png(&imagem.png)?;
        // Imagem XObject (+ SMask do alfa).
        let mut dict_imagem = Dictionary::new();
        dict_imagem.set("Type", Object::Name(b"XObject".to_vec()));
        dict_imagem.set("Subtype", Object::Name(b"Image".to_vec()));
        dict_imagem.set("Width", Object::Integer(px_largura as i64));
        dict_imagem.set("Height", Object::Integer(px_altura as i64));
        dict_imagem.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
        dict_imagem.set("BitsPerComponent", Object::Integer(8));
        dict_imagem.set("Interpolate", Object::Boolean(true));
        if let Some(alfa) = alfa {
            let mut dict_smask = Dictionary::new();
            dict_smask.set("Type", Object::Name(b"XObject".to_vec()));
            dict_smask.set("Subtype", Object::Name(b"Image".to_vec()));
            dict_smask.set("Width", Object::Integer(px_largura as i64));
            dict_smask.set("Height", Object::Integer(px_altura as i64));
            dict_smask.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
            dict_smask.set("BitsPerComponent", Object::Integer(8));
            let mut smask = Stream::new(dict_smask, alfa);
            let _ = smask.compress();
            tamanho_embutido += smask.content.len();
            let smask_id = doc.add_object(Object::Stream(smask));
            dict_imagem.set("SMask", Object::Reference(smask_id));
        }
        let mut fluxo_imagem = Stream::new(dict_imagem, rgb);
        let _ = fluxo_imagem.compress();
        tamanho_embutido += fluxo_imagem.content.len();
        let imagem_id = doc.add_object(Object::Stream(fluxo_imagem));
        let nome_imagem = format!("Im{codigo}");
        xobjects.set(nome_imagem.as_bytes(), Object::Reference(imagem_id));
        // CharProc: d0 (largura + caixa) e a imagem no lugar.
        // d0, não d1: com d1 o poppler (Splash) descarta imagem
        // dentro de CharProc Type3 e o emoji some; com d0 rende
        // a imagem nas cores dela (provado em teste).
        let x = imagem.bearing_x;
        let y = imagem.bearing_y - imagem.altura;
        caixa[0] = caixa[0].min(x);
        caixa[1] = caixa[1].min(y);
        caixa[2] = caixa[2].max(x + imagem.largura);
        caixa[3] = caixa[3].max(y + imagem.altura);
        let proc_texto = format!(
            "{largura:.1} 0 {x:.1} {y:.1} {:.1} {:.1} d0\nq {:.1} 0 0 {:.1} {x:.1} {y:.1} cm /{nome_imagem} Do Q\n",
            x + imagem.largura,
            y + imagem.altura,
            imagem.largura,
            imagem.altura,
        );
        let mut fluxo_proc = Stream::new(Dictionary::new(), proc_texto.into_bytes());
        let _ = fluxo_proc.compress();
        let proc_id = doc.add_object(Object::Stream(fluxo_proc));
        char_procs.set(nome_glifo.as_bytes(), Object::Reference(proc_id));
    }
    // ToUnicode código -> cluster.
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<00> <FF>\nendcodespacerange\n",
    );
    let entradas: Vec<String> = glifos
        .iter()
        .filter_map(|gid| {
            let codigo = mapa_glifo[gid];
            tounicode.get(gid).map(|texto| {
                let destino: String = texto.encode_utf16().map(|u| format!("{u:04X}")).collect();
                format!("<{codigo:02X}> <{destino}>")
            })
        })
        .collect();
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
    let _ = StringFormat::Hexadecimal;

    let mut encoding = Dictionary::new();
    encoding.set("Type", Object::Name(b"Encoding".to_vec()));
    encoding.set("Differences", Object::Array(diferencas));
    let mut recursos = Dictionary::new();
    recursos.set("XObject", Object::Dictionary(xobjects));
    recursos.set(
        "ProcSet",
        Object::Array(vec![
            Object::Name(b"PDF".to_vec()),
            Object::Name(b"ImageC".to_vec()),
        ]),
    );
    let mut tipo3 = Dictionary::new();
    tipo3.set("Type", Object::Name(b"Font".to_vec()));
    tipo3.set("Subtype", Object::Name(b"Type3".to_vec()));
    tipo3.set("Name", Object::Name(fonte.nome.as_bytes().to_vec()));
    tipo3.set(
        "FontBBox",
        Object::Array(caixa.iter().map(|v| Object::Real(*v as f32)).collect()),
    );
    tipo3.set(
        "FontMatrix",
        Object::Array(vec![
            Object::Real(0.001),
            Object::Integer(0),
            Object::Integer(0),
            Object::Real(0.001),
            Object::Integer(0),
            Object::Integer(0),
        ]),
    );
    tipo3.set("CharProcs", Object::Dictionary(char_procs));
    tipo3.set("Encoding", Object::Dictionary(encoding));
    tipo3.set("FirstChar", Object::Integer(1));
    tipo3.set("LastChar", Object::Integer(glifos.len() as i64));
    tipo3.set("Widths", Object::Array(larguras));
    tipo3.set("Resources", Object::Dictionary(recursos));
    tipo3.set("ToUnicode", Object::Reference(cmap_id));
    let id = doc.add_object(Object::Dictionary(tipo3));
    Some(EmbutidaCor {
        id,
        mapa_glifo,
        descricao: format!(
            "sistema|{}|{}|subset",
            fonte.nome,
            (tamanho_embutido / 1024).max(1)
        ),
        tamanho_embutido,
    })
}
