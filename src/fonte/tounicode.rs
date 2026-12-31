use std::collections::HashMap;

pub fn ler_tounicode(texto: &str) -> HashMap<char, Vec<u8>> {
    let mut mapa = HashMap::new();
    let hex = |s: &str| -> Option<Vec<u8>> {
        let s = s.trim().trim_matches(|c| c == '<' || c == '>');
        if s.is_empty() || !s.len().is_multiple_of(2) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
            .collect()
    };
    let unicode_de = |bytes: &[u8]| -> Option<char> {
        // UTF-16BE
        if !bytes.len().is_multiple_of(2) {
            return None;
        }
        let unidades: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_be_bytes([p[0], p[1]]))
            .collect();
        String::from_utf16(&unidades).ok()?.chars().next()
    };
    for linha in texto.lines() {
        let linha = linha.trim();
        // <XXXX> <YYYY> [<ZZZZ> <WWWW> ...]  (bfrange com array, ISO 32000-1 §9.10.3)
        if let (Some(abre), Some(fecha)) = (linha.find('['), linha.rfind(']'))
            && abre < fecha
        {
            let prefixo: Vec<&str> = linha[..abre].split_whitespace().collect();
            if prefixo.len() == 2
                && prefixo[0].starts_with('<')
                && prefixo[1].starts_with('<')
                && let (Some(inicio), Some(fim)) = (hex(prefixo[0]), hex(prefixo[1]))
            {
                let valor = |b: &[u8]| b.iter().fold(0u32, |a, x| (a << 8) | *x as u32);
                let (a, b) = (valor(&inicio), valor(&fim));
                let destinos: Vec<&str> = linha[abre + 1..fecha].split_whitespace().collect();
                for (desloc, item) in destinos.iter().enumerate() {
                    let codigo = a + desloc as u32;
                    if codigo > b || desloc > 4096 {
                        break;
                    }
                    if let Some(destino) = hex(item)
                        && let Some(c) = unicode_de(&destino)
                    {
                        let bytes: Vec<u8> = (0..inicio.len())
                            .rev()
                            .map(|i| (codigo >> (i * 8)) as u8)
                            .collect();
                        mapa.insert(c, bytes);
                    }
                }
            }
            continue;
        }
        let partes: Vec<&str> = linha.split_whitespace().collect();
        // <XXXX> <YYYY>  (bfchar)
        if partes.len() == 2
            && partes[0].starts_with('<')
            && let (Some(codigo), Some(destino)) = (hex(partes[0]), hex(partes[1]))
            && let Some(c) = unicode_de(&destino)
        {
            mapa.insert(c, codigo);
        }
        // <XXXX> <YYYY> <ZZZZ>  (bfrange sequencial)
        if partes.len() == 3
            && partes[0].starts_with('<')
            && partes[2].starts_with('<')
            && let (Some(inicio), Some(fim), Some(destino)) =
                (hex(partes[0]), hex(partes[1]), hex(partes[2]))
        {
            let valor = |b: &[u8]| b.iter().fold(0u32, |a, x| (a << 8) | *x as u32);
            let (a, b) = (valor(&inicio), valor(&fim));
            if let Some(primeiro) = unicode_de(&destino) {
                for desloc in 0..=(b.saturating_sub(a)).min(4096) {
                    if let Some(c) = char::from_u32(primeiro as u32 + desloc) {
                        let codigo = a + desloc;
                        let bytes: Vec<u8> = (0..inicio.len())
                            .rev()
                            .map(|i| (codigo >> (i * 8)) as u8)
                            .collect();
                        mapa.insert(c, bytes);
                    }
                }
            }
        }
    }
    mapa
}

/// Nome de glifo comum -> caractere (latim básico e acentos pt-BR).
pub fn caractere_do_glifo(nome: &str) -> Option<char> {
    let nome = nome.split('.').next().unwrap_or(nome);
    if nome.chars().count() == 1 {
        return nome.chars().next();
    }
    if let Some(hex) = nome.strip_prefix("uni")
        && hex.len() == 4
    {
        return u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
    }
    let tabela: &[(&str, char)] = &[
        ("space", ' '),
        ("exclam", '!'),
        ("quotedbl", '"'),
        ("numbersign", '#'),
        ("dollar", '$'),
        ("percent", '%'),
        ("ampersand", '&'),
        ("quotesingle", '\''),
        ("parenleft", '('),
        ("parenright", ')'),
        ("asterisk", '*'),
        ("plus", '+'),
        ("comma", ','),
        ("hyphen", '-'),
        ("period", '.'),
        ("slash", '/'),
        ("colon", ':'),
        ("semicolon", ';'),
        ("less", '<'),
        ("equal", '='),
        ("greater", '>'),
        ("question", '?'),
        ("at", '@'),
        ("bracketleft", '['),
        ("backslash", '\\'),
        ("bracketright", ']'),
        ("underscore", '_'),
        ("braceleft", '{'),
        ("bar", '|'),
        ("braceright", '}'),
        ("Euro", '€'),
        ("bullet", '•'),
        ("endash", '–'),
        ("emdash", '—'),
        ("zero", '0'),
        ("one", '1'),
        ("two", '2'),
        ("three", '3'),
        ("four", '4'),
        ("five", '5'),
        ("six", '6'),
        ("seven", '7'),
        ("eight", '8'),
        ("nine", '9'),
        ("asciicircum", '^'),
        ("grave", '`'),
        ("asciitilde", '~'),
        ("quoteleft", '‘'),
        ("quoteright", '’'),
        ("quotedblleft", '“'),
        ("quotedblright", '”'),
    ];
    if let Some((_, c)) = tabela.iter().find(|(n, _)| *n == nome) {
        return Some(*c);
    }
    // Acentos: aacute, ccedilla, atilde, ecircumflex, odieresis...
    let acentos: &[(&str, u32)] = &[
        ("grave", 0x0300),
        ("acute", 0x0301),
        ("circumflex", 0x0302),
        ("tilde", 0x0303),
        ("dieresis", 0x0308),
        ("cedilla", 0x0327),
        ("ring", 0x030A),
    ];
    for (sufixo, combinante) in acentos {
        if let Some(base) = nome.strip_suffix(sufixo)
            && base.chars().count() == 1
        {
            let letra = base.chars().next()?;
            // Compõe via tabela direta dos casos latinos comuns.
            return compor(letra, *combinante);
        }
    }
    None
}

fn compor(letra: char, combinante: u32) -> Option<char> {
    // Latin-1: vogais acentuadas e cedilha têm código próprio.
    let base = match (letra, combinante) {
        ('A', 0x0300) => 0xC0,
        ('A', 0x0301) => 0xC1,
        ('A', 0x0302) => 0xC2,
        ('A', 0x0303) => 0xC3,
        ('A', 0x0308) => 0xC4,
        ('A', 0x030A) => 0xC5,
        ('C', 0x0327) => 0xC7,
        ('E', 0x0300) => 0xC8,
        ('E', 0x0301) => 0xC9,
        ('E', 0x0302) => 0xCA,
        ('E', 0x0308) => 0xCB,
        ('I', 0x0300) => 0xCC,
        ('I', 0x0301) => 0xCD,
        ('I', 0x0302) => 0xCE,
        ('I', 0x0308) => 0xCF,
        ('N', 0x0303) => 0xD1,
        ('O', 0x0300) => 0xD2,
        ('O', 0x0301) => 0xD3,
        ('O', 0x0302) => 0xD4,
        ('O', 0x0303) => 0xD5,
        ('O', 0x0308) => 0xD6,
        ('U', 0x0300) => 0xD9,
        ('U', 0x0301) => 0xDA,
        ('U', 0x0302) => 0xDB,
        ('U', 0x0308) => 0xDC,
        ('a', 0x0300) => 0xE0,
        ('a', 0x0301) => 0xE1,
        ('a', 0x0302) => 0xE2,
        ('a', 0x0303) => 0xE3,
        ('a', 0x0308) => 0xE4,
        ('a', 0x030A) => 0xE5,
        ('c', 0x0327) => 0xE7,
        ('e', 0x0300) => 0xE8,
        ('e', 0x0301) => 0xE9,
        ('e', 0x0302) => 0xEA,
        ('e', 0x0308) => 0xEB,
        ('i', 0x0300) => 0xEC,
        ('i', 0x0301) => 0xED,
        ('i', 0x0302) => 0xEE,
        ('i', 0x0308) => 0xEF,
        ('n', 0x0303) => 0xF1,
        ('o', 0x0300) => 0xF2,
        ('o', 0x0301) => 0xF3,
        ('o', 0x0302) => 0xF4,
        ('o', 0x0303) => 0xF5,
        ('o', 0x0308) => 0xF6,
        ('u', 0x0300) => 0xF9,
        ('u', 0x0301) => 0xFA,
        ('u', 0x0302) => 0xFB,
        ('u', 0x0308) => 0xFC,
        _ => return None,
    };
    char::from_u32(base)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ler_tounicode_suporta_bfrange_em_array() {
        let cmap = "\
            1 beginbfrange\n\
            <0001> <0003> [<0041> <0049> <00C7>]\n\
            endbfrange\n\
            1 beginbfchar\n\
            <0004> <0020>\n\
            endbfchar\n";
        let mapa = ler_tounicode(cmap);
        assert_eq!(mapa.get(&'A'), Some(&vec![0x00, 0x01]));
        assert_eq!(mapa.get(&'I'), Some(&vec![0x00, 0x02]));
        assert_eq!(mapa.get(&'Ç'), Some(&vec![0x00, 0x03]));
        assert_eq!(mapa.get(&' '), Some(&vec![0x00, 0x04]));
    }
}
