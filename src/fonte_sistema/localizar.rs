//! Parte de `fonte_sistema.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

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

/// O estilo que o fontconfig devolveu é o pedido? fc-match
/// sempre devolve alguma fonte: pedir `DejaVu Serif:style=Italic`
/// sem o itálico instalado devolve a regular (Book) — embutir
/// essa calado fazia a escolha virar mentira na cópia. Mesmo
/// critério do `sistema_exata` da tela, nos dois sentidos:
/// estilo a mais também não é o pedido.
pub(super) fn estilo_confere(devolvido: &str, negrito: bool, italico: bool) -> bool {
    // O estilo pode vir com nomes alternativos separados por
    // vírgula (`Black,Regular` numa família que já é o peso):
    // basta um nome conferir com o pedido.
    devolvido.split(',').any(|nome| {
        let nome = nome.to_lowercase();
        let negrito_devolvido =
            nome.contains("bold") || nome.contains("black") || nome.contains("heavy");
        let italico_devolvido = nome.contains("italic") || nome.contains("oblique");
        negrito_devolvido == negrito && italico_devolvido == italico
    })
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
            "%{style}\t%{file}\t%{index}",
            &format!("{nome_familia}:style={estilo}"),
        ])
        .output()
    {
        let texto = String::from_utf8_lossy(&saida.stdout);
        let mut partes = texto.trim().split('\t');
        // Estilo devolvido diferente do pedido não entra:
        // os caminhos conhecidos abaixo são do estilo certo.
        let estilo_ok = partes
            .next()
            .is_some_and(|devolvido| estilo_confere(devolvido, negrito, italico));
        if estilo_ok
            && let Some(caminho) = partes.next()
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
            if let Some(mut fonte) = ler_fonte(bytes, nome, indice) {
                // Candidatas são do estilo pedido (fontconfig
                // conferido ou caminho com o sufixo dele).
                fonte.negrito = negrito;
                fonte.italico = italico;
                return Some(fonte);
            }
        }
    }
    None
}

/// Localiza uma fonte do sistema pelo nome da família
/// (escolhida no seletor). Só aceita se o fontconfig devolver
/// exatamente essa família **e esse estilo** — substituir por
/// outra família, ou embutir a regular calado quando o
/// itálico não está instalado, faria a escolha virar mentira
/// na cópia.
pub fn localizar_por_nome(nome: &str, negrito: bool, italico: bool) -> Option<FonteSistema> {
    let nome = nome.trim();
    if nome.is_empty() || nome.contains([':', '=', '\n']) {
        return None;
    }
    let estilo = estilo_fc(negrito, italico);
    let saida = std::process::Command::new("fc-match")
        .args([
            "-f",
            "%{family}\t%{style}\t%{file}\t%{index}",
            &format!("{nome}:style={estilo}"),
        ])
        .output()
        .ok()?;
    let texto = String::from_utf8_lossy(&saida.stdout);
    let mut partes = texto.trim().split('\t');
    let familias = partes.next()?;
    // Mesma família escrita de outro jeito (`Arial` pedido,
    // `Arial MT` devolvido) é exata; clone métrico com nome
    // próprio continua não sendo.
    let exata = familias
        .split(',')
        .any(|familia| crate::fonte_tela::mesma_familia(familia.trim(), nome));
    if !exata {
        return None;
    }
    if !partes
        .next()
        .is_some_and(|devolvido| estilo_confere(devolvido, negrito, italico))
    {
        return None;
    }
    let caminho = partes.next().filter(|c| !c.is_empty())?;
    let indice = partes
        .next()
        .and_then(|i| i.trim().parse().ok())
        .unwrap_or(0);
    let bytes = std::fs::read(caminho).ok()?;
    let mut fonte = ler_fonte(bytes, nome.to_string(), indice)?;
    fonte.negrito = negrito;
    fonte.italico = italico;
    Some(fonte)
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
