//! Fonte do parágrafo na tela: a mesma do documento quando der.
//!
//! Prioridade é do PDF: 1) fonte embutida no próprio PDF,
//! aproveitável (programa completo ou subset com cmap cobrindo
//! o texto) e com licença que permite, carregada
//! temporariamente só pra edição; 2) família exata instalada no
//! sistema (nome real do PDF, com peso/itálico — o banco de
//! fontes é o fontconfig do sistema, não há banco no app);
//! 3) equivalente da classe, sem fingir que é a mesma. Caractere sem glifo na
//! fonte exata/embutida cai pra equivalente só naquele
//! caractere (lista de famílias do Pango/CSS), sem trocar o
//! resto nem mudar tamanho/cor. Ao salvar, a regra da cópia não
//! muda: original quando cobre, equivalente embutida quando não.
//!
//! Licença: fonte embutida com OS/2 fsType restrito (proíbe uso
//! fora do documento) não é extraída pra tela — usa equivalente.

use crate::modelo::Familia;
use lopdf::{Document, Object};
use std::path::Path;

/// Nome real sem a etiqueta de subset (`ABCDEF+Arial` -> `Arial`).
pub fn nome_limpo(base_font: &str) -> String {
    let nome = base_font.rsplit('+').next().unwrap_or(base_font);
    nome.trim().to_string()
}

/// Família candidata a partir do nome real: tira sufixo de
/// estilo (`Arial-BoldMT` -> `Arial`, `TimesNewRomanPS-ItalicMT`
/// -> `TimesNewRomanPS`) e separa CamelCase (`TimesNewRoman` ->
/// `Times New Roman`).
pub fn familia_candidata(base_font: &str) -> String {
    let nome = nome_limpo(base_font);
    let base = nome
        .split(['-', ','])
        .next()
        .unwrap_or(&nome)
        .trim()
        .trim_end_matches("MT")
        .trim_end_matches("PS");
    let mut saida = String::new();
    let chars: Vec<char> = base.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if i > 0
            && c.is_ascii_uppercase()
            && (chars[i - 1].is_ascii_lowercase()
                || (i + 1 < chars.len() && chars[i + 1].is_ascii_lowercase()))
            && chars[i - 1] != ' '
        {
            saida.push(' ');
        }
        saida.push(*c);
    }
    saida.trim().to_string()
}

fn normalizar(nome: &str) -> String {
    nome.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// A família que o fontconfig devolveu é a exata pedida?
/// (fc-match sempre devolve alguma; só vale se for a mesma.)
pub fn familia_exata(pedida: &str, devolvida: &str) -> bool {
    let pedida = normalizar(pedida);
    !pedida.is_empty() && devolvida.split(',').any(|f| normalizar(f.trim()) == pedida)
}

/// Família exata instalada no sistema, se houver (fontconfig).
/// Devolve o nome da família como o sistema a chama.
pub fn sistema_exata(base_font: &str, negrito: bool, italico: bool) -> Option<String> {
    let candidata = familia_candidata(base_font);
    if candidata.is_empty() {
        return None;
    }
    let estilo = crate::fonte_sistema::estilo_fc(negrito, italico);
    let saida = std::process::Command::new("fc-match")
        .args(["-f", "%{family}", &format!("{candidata}:style={estilo}")])
        .output()
        .ok()?;
    let familia = String::from_utf8_lossy(&saida.stdout).trim().to_string();
    if familia_exata(&candidata, &familia) {
        Some(
            familia
                .split(',')
                .next()
                .unwrap_or(&familia)
                .trim()
                .to_string(),
        )
    } else {
        None
    }
}

/// Fonte embutida extraível pra tela.
pub struct EmbutidaTela {
    pub bytes: Vec<u8>,
    /// "ttf" (FontFile2) ou "otf" (FontFile3/CIDFontType0C pode
    /// ser CFF puro, que o Pango não carrega sozinho).
    pub extensao: &'static str,
    /// Caracteres que o cmap da fonte cobre (subset: só os dela).
    pub cobertura: std::collections::HashSet<char>,
}

/// Extrai o programa da fonte embutida do recurso `recurso` da
/// página `pagina` (índice original). `None` quando não há
/// fonte embutida, ela não parseia, o cmap não cobre o texto do
/// bloco ou a licença (fsType restrito) veda uso fora do PDF.
pub fn extrair_embutida(
    caminho: &Path,
    senha: Option<&str>,
    pagina: usize,
    recurso: &str,
    texto: &str,
) -> Option<EmbutidaTela> {
    let mut doc = crate::cifrado::carregar_documento(caminho).ok()?;
    if crate::cifrado::eh_cifrado(&doc) {
        crate::cifrado::descriptografar(&mut doc, senha.unwrap_or("")).ok()?;
    }
    extrair_embutida_doc(&doc, pagina, recurso, texto)
}

pub fn extrair_embutida_doc(
    doc: &Document,
    pagina: usize,
    recurso: &str,
    texto: &str,
) -> Option<EmbutidaTela> {
    let paginas = doc.get_pages();
    let pagina_id = *paginas.get(&((pagina + 1) as u32))?;
    let recursos = crate::conteudo::recursos_pagina(doc, pagina_id);
    let fontes = recursos
        .get(b"Font")
        .map(|f| crate::conteudo::dicionario(doc, f))
        .unwrap_or_default();
    let objeto = fontes.get(recurso.as_bytes()).ok()?;
    let dict = crate::conteudo::dicionario(doc, objeto);
    // Type0: o descritor mora no descendente CIDFont.
    let alvo = if dict
        .get(b"Subtype")
        .and_then(|o| o.as_name())
        .map(|n| n == b"Type0")
        .unwrap_or(false)
    {
        let descendentes = dict.get(b"DescendantFonts").ok()?;
        let itens = crate::conteudo::resolver(doc, descendentes)
            .as_array()
            .ok()?;
        crate::conteudo::dicionario(doc, itens.first()?)
    } else {
        dict
    };
    let descritor = alvo
        .get(b"FontDescriptor")
        .map(|d| crate::conteudo::dicionario(doc, d))
        .ok()?;
    let (bytes, extensao) = ["FontFile2", "FontFile3", "FontFile"]
        .iter()
        .find_map(|nome| {
            let objeto = descritor.get(nome.as_bytes()).ok()?;
            let fluxo = crate::conteudo::resolver(doc, objeto).as_stream().ok()?;
            let bytes = fluxo.decompressed_content().ok()?;
            let extensao = if *nome == "FontFile2" { "ttf" } else { "otf" };
            Some((bytes, extensao))
        })?;
    if bytes.is_empty() || bytes.len() > 64 * 1024 * 1024 {
        return None;
    }
    // Parseia: sem cmap aproveitável não serve pra tela (subset
    // sem cmap não mapeia caractere -> glifo fora do PDF).
    let fonte = crate::fonte_sistema::ler_fonte(bytes.clone(), "embutida".into(), 0)?;
    // Licença: fsType restrito veda uso fora do documento.
    if fonte.restrita() {
        return None;
    }
    let cobertura: std::collections::HashSet<char> = texto
        .chars()
        .filter(|c| !c.is_whitespace())
        .filter(|c| fonte.glifo(*c).is_some())
        .collect();
    let precisos: std::collections::HashSet<char> =
        texto.chars().filter(|c| !c.is_whitespace()).collect();
    // Aproveitável se cobre o texto sendo editado (quase todo:
    // caractere solto sem glifo cai no fallback por caractere).
    if precisos.is_empty() || cobertura.len() * 2 < precisos.len() {
        return None;
    }
    Some(EmbutidaTela {
        bytes,
        extensao,
        cobertura,
    })
}

/// De onde veio a fonte de tela escolhida.
#[derive(Clone, Debug, PartialEq)]
pub enum FonteTela {
    /// Família exata instalada no sistema.
    SistemaExata(String),
    /// Fonte embutida carregada temporariamente (nome da família
    /// como o Pango a conhece depois de carregar o arquivo).
    Embutida(String),
    /// Equivalente da classe (nome real mostrado na lateral).
    Equivalente,
}

impl FonteTela {
    /// Lista de famílias pro editor/prévia: exata primeiro,
    /// equivalente de reserva pro caractere sem glifo.
    pub fn familias_css(&self, familia: Familia) -> String {
        match self {
            FonteTela::SistemaExata(nome) | FonteTela::Embutida(nome) => {
                format!("\"{}\", \"{}\"", nome.replace('"', ""), familia.nome_tela())
            }
            FonteTela::Equivalente => format!("\"{}\"", familia.nome_tela()),
        }
    }
    pub fn familia_principal(&self, familia: Familia) -> String {
        match self {
            FonteTela::SistemaExata(nome) | FonteTela::Embutida(nome) => nome.clone(),
            FonteTela::Equivalente => familia.nome_tela().to_string(),
        }
    }
}

/// Escolha pura (testável sem sistema): prioridade é do PDF —
/// embutida aproveitável vence, depois família exata do
/// sistema, senão equivalente.
pub fn escolher(sistema: Option<String>, embutida: Option<String>) -> FonteTela {
    if let Some(nome) = embutida {
        FonteTela::Embutida(nome)
    } else if let Some(nome) = sistema {
        FonteTela::SistemaExata(nome)
    } else {
        FonteTela::Equivalente
    }
}

// Object importado só pro tipo do descritor resolvido.
#[allow(dead_code)]
fn _tipo(_: &Object) {}
