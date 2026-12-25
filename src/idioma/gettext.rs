//! Parte de `mod.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use std::sync::{Mutex, OnceLock};

// ---------------------------------------------------------------------
// Catálogo gettext lido direto do `.mo`, sem libintl nem ambiente:
// trocar de idioma com thread de detecção/render rodando não pode
// mexer em variável de ambiente (`set_var` é unsafe por isso —
// getenv de outra thread lê o ambiente sem trava). O mapa lido
// aqui é o mesmo catálogo que o libintl entregaria; sem `.mo`,
// vale o msgid, igual a antes.
// ---------------------------------------------------------------------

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

/// Carrega o catálogo do idioma pedido pro mapa atual.
/// Só leitura de arquivo + trava: seguro com outras threads
/// rodando, sem tocar em ambiente nem locale do processo.
pub(super) fn ativar(idioma: Idioma) {
    *catalogo_atual().lock().unwrap_or_else(|e| e.into_inner()) = std::collections::HashMap::new();
    for pasta in pastas_locale() {
        let catalogo = pasta
            .join(idioma.pasta_locale())
            .join("LC_MESSAGES")
            .join("bigpdfeditor.mo");
        if catalogo.exists() {
            if let Some(mapa) = ler_mo(&catalogo) {
                *catalogo_atual().lock().unwrap_or_else(|e| e.into_inner()) = mapa;
            }
            break;
        }
    }
}

pub(super) fn catalogo_atual() -> &'static Mutex<std::collections::HashMap<String, String>> {
    pub(super) static CATALOGO: OnceLock<Mutex<std::collections::HashMap<String, String>>> =
        OnceLock::new();
    CATALOGO.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// Leitura direta do `.mo` (formato gettext): cabeçalho +
/// tabelas de msgid/msgstr. Não depende de locale gerado na
/// máquina nem do libintl.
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
    // No `.mo`, a chave é "contexto\u{4}msgid"; sem tradução,
    // `traduzir` devolve a chave e aí vale o msgid.
    let traduzido = traduzir(&format!("{contexto}\u{4}{msgid}"));
    match traduzido.split_once('\u{4}') {
        Some((_, resto)) => Box::leak(resto.to_string().into_boxed_str()),
        None => traduzido,
    }
}
