//! Parte de `mod.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::sync::{Mutex, OnceLock};

// ---------------------------------------------------------------------
// FFI libintl (glibc): bindtextdomain + gettext, sem crate nova.
// ---------------------------------------------------------------------

unsafe extern "C" {
    pub(super) fn bindtextdomain(dominio: *const c_char, pasta: *const c_char) -> *mut c_char;
    pub(super) fn bind_textdomain_codeset(
        dominio: *const c_char,
        codificacao: *const c_char,
    ) -> *mut c_char;
    pub(super) fn textdomain(dominio: *const c_char) -> *mut c_char;
    pub(super) fn gettext(msgid: *const c_char) -> *mut c_char;
    pub(super) fn setlocale(categoria: c_int, locale: *const c_char) -> *mut c_char;
}

pub(super) const LC_MESSAGES: c_int = 5;
pub(super) const DOMINIO: &str = "bigpdfeditor";

/// Pastas de locale, na ordem: variável própria, ao lado do
/// executável instalado, `~/.local/share/locale`,
/// `/usr/share/locale` e a do projeto (rodar pelo cargo).
pub(super) fn pastas_locale() -> Vec<std::path::PathBuf> {
    let mut pastas = Vec::new();
    if let Ok(pasta) = std::env::var("BIGPDFEDITOR_LOCALEDIR") {
        pastas.push(pasta.into());
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(pai) = exe.parent()
    {
        pastas.push(pai.join("../share/locale"));
        pastas.push(pai.join("locale"));
    }
    if let Ok(casa) = std::env::var("HOME") {
        pastas.push(std::path::PathBuf::from(casa).join(".local/share/locale"));
    }
    pastas.push("/usr/share/locale".into());
    if let Some(dev) = option_env!("BIGPDFEDITOR_LOCALEDIR_DEV") {
        pastas.push(dev.into());
    }
    pastas.push("locale".into());
    pastas
}

/// Aponta o gettext pro idioma pedido. `LANGUAGE` manda na
/// escolha do catálogo mesmo sem o locale instalado no sistema;
/// `setlocale` faz o libintl reler os catálogos.
pub(super) fn ativar(idioma: Idioma) {
    let dominio = CString::new(DOMINIO).unwrap();
    *catalogo_atual().lock().unwrap_or_else(|e| e.into_inner()) = std::collections::HashMap::new();
    for pasta in pastas_locale() {
        let catalogo = pasta
            .join(idioma.pasta_locale())
            .join("LC_MESSAGES")
            .join("bigpdfeditor.mo");
        if catalogo.exists() {
            if let Ok(pasta_c) = CString::new(pasta.to_string_lossy().as_bytes()) {
                unsafe { bindtextdomain(dominio.as_ptr(), pasta_c.as_ptr()) };
            }
            if let Some(mapa) = ler_mo(&catalogo) {
                *catalogo_atual().lock().unwrap_or_else(|e| e.into_inner()) = mapa;
            }
            break;
        }
    }
    let utf8 = CString::new("UTF-8").unwrap();
    // FIXME: Audit that the environment access only happens in single-threaded code.
    unsafe { std::env::set_var("LANGUAGE", idioma.pasta_locale()) };
    // Sem o locale do idioma instalado, setlocale("") cai em C
    // e o libintl ignora LANGUAGE. C.UTF-8 existe em todo Linux
    // atual e deixa o LANGUAGE escolher o catálogo.
    let c_utf8 = CString::new("C.UTF-8").unwrap();
    unsafe {
        if setlocale(LC_MESSAGES, c_utf8.as_ptr()).is_null() {
            let vazio = CString::new("").unwrap();
            setlocale(LC_MESSAGES, vazio.as_ptr());
        }
        bind_textdomain_codeset(dominio.as_ptr(), utf8.as_ptr());
        textdomain(dominio.as_ptr());
    }
}

pub(super) fn catalogo_atual() -> &'static Mutex<std::collections::HashMap<String, String>> {
    pub(super) static CATALOGO: OnceLock<Mutex<std::collections::HashMap<String, String>>> =
        OnceLock::new();
    CATALOGO.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// Leitura direta do `.mo` (formato gettext): cabeçalho +
/// tabelas de msgid/msgstr. Só entra quando a glibc não entrega
/// a tradução por falta do locale gerado na máquina.
pub(super) fn ler_mo(
    caminho: &std::path::Path,
) -> Option<std::collections::HashMap<String, String>> {
    let dados = std::fs::read(caminho).ok()?;
    let u32_em = |pos: usize| -> Option<u32> {
        dados
            .get(pos..pos + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    // Magia do .mo (little-endian); a invertida é rara e o
    // msgfmt daqui gera esta.
    if u32_em(0)? != 0x9504_12de {
        return None;
    }
    let total = u32_em(8)? as usize;
    let tabela_id = u32_em(12)? as usize;
    let tabela_str = u32_em(16)? as usize;
    let texto_em = |tabela: usize, i: usize| -> Option<String> {
        let tamanho = u32_em(tabela + i * 8)? as usize;
        let inicio = u32_em(tabela + i * 8 + 4)? as usize;
        let fatia = dados.get(inicio..inicio + tamanho)?;
        Some(String::from_utf8_lossy(fatia).into_owned())
    };
    let mut mapa = std::collections::HashMap::new();
    for i in 0..total {
        if let (Some(id), Some(str_)) = (texto_em(tabela_id, i), texto_em(tabela_str, i))
            && !id.is_empty()
            && !str_.is_empty()
        {
            mapa.insert(id, str_);
        }
    }
    Some(mapa)
}

pub(super) fn traduzir(msgid: &str) -> &'static str {
    let Ok(c) = CString::new(msgid) else {
        return Box::leak(msgid.to_string().into_boxed_str());
    };
    let bruto = unsafe { gettext(c.as_ptr()) };
    if !bruto.is_null() {
        let texto = unsafe { CStr::from_ptr(bruto) }
            .to_string_lossy()
            .into_owned();
        if texto != msgid {
            return Box::leak(texto.into_boxed_str());
        }
    }
    // Glibc devolveu o msgid: ou não há tradução, ou o locale
    // do idioma não está gerado. O .mo lido direto decide.
    if let Some(texto) = catalogo_atual()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(msgid)
    {
        return Box::leak(texto.clone().into_boxed_str());
    }
    Box::leak(msgid.to_string().into_boxed_str())
}

pub(super) fn t(msgid: &'static str) -> &'static str {
    traduzir(msgid)
}

/// Com contexto (`msgctxt`): "Font" é fonte da barra e fonte
/// padrão nas Configurações — mesma palavra, entradas separadas.
pub(super) fn tc(contexto: &str, msgid: &'static str) -> &'static str {
    // Tradução encontrada vem sem o contexto; sem tradução, o
    // gettext devolve "contexto\u{4}msgid" e aí vale o msgid.
    let traduzido = traduzir(&format!("{contexto}\u{4}{msgid}"));
    match traduzido.split_once('\u{4}') {
        Some((_, resto)) => Box::leak(resto.to_string().into_boxed_str()),
        None => traduzido,
    }
}
