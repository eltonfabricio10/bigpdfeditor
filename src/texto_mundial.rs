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

use crate::fonte_sistema::{FonteSistema, estilo_fc, familia_fc, ler_fonte, localizar_formatacao};
use crate::modelo::Familia;
use gtk4::pango::Script;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

mod segmentos;
pub use segmentos::*;
mod embutir;
pub use embutir::*;
mod cor;
pub use cor::*;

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
    unsafe extern "C" {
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

#[derive(Clone, PartialEq, Eq, Hash)]
struct Estilo {
    familia: u8,
    /// Fonte do sistema escolhida pelo nome: preferida quando
    /// cobre o caractere, reserva por script só no que faltar.
    nome: Option<String>,
    negrito: bool,
    italico: bool,
}

impl Estilo {
    fn de(familia: Familia, nome: Option<&str>, negrito: bool, italico: bool) -> Self {
        Estilo {
            familia: match familia {
                Familia::SemSerifa => 0,
                Familia::ComSerifa => 1,
                Familia::Mono => 2,
            },
            nome: nome.map(|n| n.to_string()),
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
    if let Ok(cache) = cache_fontes_arquivo().lock()
        && let Some(fonte) = cache.get(&chave)
    {
        return fonte.clone();
    }
    let fonte = std::fs::read(caminho).ok().and_then(|bytes| {
        let nome = caminho
            .file_stem()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        ler_fonte(bytes, nome, indice).map(Arc::new)
    });
    if let Ok(mut cache) = cache_fontes_arquivo().lock() {
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert(chave, fonte.clone());
    }
    fonte
}

fn cache_preferida() -> &'static Mutex<HashMap<Estilo, Option<Arc<FonteSistema>>>> {
    static CACHE: OnceLock<Mutex<HashMap<Estilo, Option<Arc<FonteSistema>>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn fonte_preferida(estilo: &Estilo) -> Option<Arc<FonteSistema>> {
    if let Ok(cache) = cache_preferida().lock()
        && let Some(fonte) = cache.get(estilo)
    {
        return fonte.clone();
    }
    let fonte = localizar_formatacao(
        estilo.familia(),
        estilo.nome.as_deref(),
        estilo.negrito,
        estilo.italico,
    )
    .map(Arc::new);
    if let Ok(mut cache) = cache_preferida().lock() {
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert(estilo.clone(), fonte.clone());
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
fn candidatos_char(c: char, estilo: &Estilo, cor: bool) -> Vec<(PathBuf, u32)> {
    if let Ok(cache) = cache_candidatos().lock()
        && let Some(lista) = cache.get(&(c, estilo.clone(), cor))
    {
        return lista.clone();
    }
    let (generica, _) = familia_fc(estilo.familia());
    let familia = estilo.nome.as_deref().unwrap_or(generica);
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
        if cache.len() > 4096 {
            cache.clear();
        }
        cache.insert((c, estilo.clone(), cor), lista.clone());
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
fn fontes_que_cobrem(c: char, estilo: &Estilo) -> Vec<Arc<FonteSistema>> {
    let mut fontes: Vec<Arc<FonteSistema>> = Vec::new();
    if let Some(preferida) = fonte_preferida(estilo)
        && preferida.glifo(c).is_some()
    {
        fontes.push(preferida);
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
    let estilo = Estilo::de(familia, None, negrito, italico);
    fontes_que_cobrem(c, &estilo)
        .into_iter()
        .next()
        .or_else(|| fonte_cor_para_char(c, &estilo))
}

/// Fonte de bitmap colorido (CBDT) que cobre o caractere, se
/// houver no sistema (Noto Color Emoji e afins). Candidatas com
/// cache pelo representante do bloco (emoji distinto não paga
/// fc-match um por um); se nenhuma cobrir, tenta o exato.
fn fonte_cor_para_char(c: char, estilo: &Estilo) -> Option<Arc<FonteSistema>> {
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
        if let Some(fonte) = fonte_do_arquivo(&caminho, indice)
            && eh_cor(&fonte)
        {
            return Some(fonte);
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
