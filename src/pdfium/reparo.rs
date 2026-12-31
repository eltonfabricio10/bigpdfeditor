//! Reparo de texto sem ToUnicode: gerador que omite um CID do
//! ToUnicode (OnlyOffice omite o I do título em negrito no
//! currículo real) faz o PDFium devolver o próprio CID como
//! caractere de controle (U+0005) — no editor e na prévia vira
//! quadrado, embora a folha renderize a letra certa. A letra se
//! recupera da própria fonte embutida: CID -> GID pelo
//! CIDToGIDMap, GID -> nome do glifo pela tabela `post`, nome ->
//! caractere. Sem nome aproveitável, o texto fica como veio.

use std::collections::HashMap;
use std::path::Path;

use lopdf::{Dictionary, Document, Object};

use super::Trecho;

/// Caracteres que denunciam CID sem ToUnicode: controle que não
/// é espaço em branco de verdade, ou caractere de substituição U+FFFD.
fn precisa_reparo(texto: &str) -> bool {
    texto
        .chars()
        .any(|c| ((c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r')) || c == '\u{FFFD}')
}

pub(super) fn reparar_textos(trechos: &mut [Trecho], caminho: &Path, senha: Option<&str>) {
    if !trechos.iter().any(|t| precisa_reparo(&t.texto)) {
        return;
    }
    let Ok(mut doc) = crate::cifrado::carregar_documento(caminho) else {
        return;
    };
    if crate::cifrado::eh_cifrado(&doc)
        && crate::cifrado::descriptografar(&mut doc, senha.unwrap_or("")).is_err()
    {
        return;
    }
    let mut mapas: HashMap<String, HashMap<u32, char>> = HashMap::new();
    for trecho in trechos.iter_mut() {
        if !precisa_reparo(&trecho.texto) {
            continue;
        }
        let mapa = mapas
            .entry(trecho.fonte.nome_completo.clone())
            .or_insert_with(|| mapa_da_fonte(&doc, &trecho.fonte.nome_completo));
        if mapa.is_empty() {
            continue;
        }
        trecho.texto = trecho
            .texto
            .chars()
            .map(|c| {
                if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') {
                    mapa.get(&(c as u32)).copied().unwrap_or(c)
                } else {
                    c
                }
            })
            .collect();
    }
}

/// Nome de fonte do PDF com `#XX` decodificado
/// (`Liberation#20Sans-Bold` -> `Liberation Sans-Bold`), do
/// jeito que o PDFium entrega em `nome_completo`.
fn nome_decodificado(nome: &[u8]) -> String {
    let mut saida = Vec::with_capacity(nome.len());
    let mut i = 0;
    while i < nome.len() {
        if nome[i] == b'#'
            && i + 2 < nome.len()
            && let Ok(valor) =
                u8::from_str_radix(std::str::from_utf8(&nome[i + 1..i + 3]).unwrap_or(""), 16)
        {
            saida.push(valor);
            i += 3;
        } else {
            saida.push(nome[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&saida).into_owned()
}

/// CID -> caractere da fonte `nome_completo`, pela identidade
/// do glifo na fonte embutida. Vazio quando não dá pra saber.
fn mapa_da_fonte(doc: &Document, nome_completo: &str) -> HashMap<u32, char> {
    for objeto in doc.objects.values() {
        let dict = match objeto {
            Object::Dictionary(d) => d.clone(),
            Object::Stream(s) => s.dict.clone(),
            _ => continue,
        };
        let Some(base) = dict
            .get(b"BaseFont")
            .ok()
            .and_then(|o| o.as_name().ok())
            .map(nome_decodificado)
        else {
            continue;
        };
        if base != nome_decodificado(nome_completo.as_bytes()) {
            continue;
        }
        if let Some(mapa) = mapa_do_dict(doc, &dict)
            && !mapa.is_empty()
        {
            return mapa;
        }
    }
    HashMap::new()
}

fn mapa_do_dict(doc: &Document, dict: &Dictionary) -> Option<HashMap<u32, char>> {
    // Type0: CIDToGIDMap e descritor moram no descendente.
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
        dict.clone()
    };
    let descritor = alvo
        .get(b"FontDescriptor")
        .map(|d| crate::conteudo::dicionario(doc, d))
        .ok()?;
    let bytes_fonte = ["FontFile2", "FontFile3", "FontFile"]
        .iter()
        .find_map(|nome| {
            let objeto = descritor.get(nome.as_bytes()).ok()?;
            crate::conteudo::resolver(doc, objeto)
                .as_stream()
                .ok()?
                .decompressed_content()
                .ok()
        })?;
    let nomes = nomes_dos_glifos(&bytes_fonte).unwrap_or_default();
    // CID -> GID: fluxo CIDToGIDMap (u16 BE por CID) ou
    // Identity (CID = GID).
    let cid_para_gid: Vec<u16> = match alvo.get(b"CIDToGIDMap") {
        Ok(objeto) => match crate::conteudo::resolver(doc, objeto) {
            Object::Stream(fluxo) => fluxo
                .decompressed_content()
                .ok()?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| u16::from_be_bytes([p[0], p[1]]))
                .collect(),
            _ => (0..nomes.len().min(65536) as u16).collect(),
        },
        Err(_) => (0..nomes.len().min(65536) as u16).collect(),
    };
    let mut mapa = HashMap::new();
    for (cid, gid) in cid_para_gid.iter().enumerate() {
        if let Some(Some(nome)) = nomes.get(*gid as usize)
            && let Some(c) = crate::fonte::caractere_do_glifo(nome)
        {
            mapa.insert(cid as u32, c);
        }
    }
    // Complementa CIDs ausentes usando o cmap Unicode da fonte
    // embutida: cobre tanto `post` formato 3 (sem nomes) quanto
    // tabelas `post` formato 2 parciais onde só parte dos glifos
    // foi reconhecida pelo nome.
    if cid_para_gid
        .iter()
        .enumerate()
        .any(|(cid, _)| !mapa.contains_key(&(cid as u32)))
        && let Some(fonte) = crate::fonte_sistema::ler_fonte(bytes_fonte, String::new(), 0)
    {
        for (cid, gid) in cid_para_gid.iter().enumerate() {
            if !mapa.contains_key(&(cid as u32))
                && let Some(c) = fonte.caractere_do_gid(*gid)
            {
                mapa.insert(cid as u32, c);
            }
        }
    }
    Some(mapa)
}

/// Nome de cada glifo (índice = GID) pela tabela `post`.
/// Formato 2 guarda índice por glifo: < 258 é a ordem padrão
/// Mac, >= 258 é nome próprio guardado no fim da tabela.
/// Formato 1 é a ordem padrão pura; formato 3 não tem nome.
fn nomes_dos_glifos(bytes: &[u8]) -> Option<Vec<Option<String>>> {
    let sfnt = crate::subset_fonte::ler_sfnt(bytes, 0).ok()?;
    let post = sfnt.tabela(bytes, b"post")?;
    let formato = u32::from_be_bytes([*post.first()?, *post.get(1)?, *post.get(2)?, *post.get(3)?]);
    match formato {
        0x0001_0000 => Some(
            (0..258)
                .map(|i| nome_padrao(i).map(str::to_string))
                .collect(),
        ),
        0x0002_0000 => {
            let total = u16::from_be_bytes([*post.get(32)?, *post.get(33)?]) as usize;
            if total > 65536 {
                return None;
            }
            let mut indices = Vec::with_capacity(total);
            for i in 0..total {
                let pos = 34 + i * 2;
                indices.push(u16::from_be_bytes([*post.get(pos)?, *post.get(pos + 1)?]));
            }
            // Nomes próprios: sequências Pascal depois dos índices.
            let mut proprios: Vec<String> = Vec::new();
            let mut pos = 34 + total * 2;
            while pos < post.len() {
                let tamanho = post[pos] as usize;
                pos += 1;
                let fim = (pos + tamanho).min(post.len());
                proprios.push(String::from_utf8_lossy(&post[pos..fim]).into_owned());
                pos = fim;
            }
            Some(
                indices
                    .iter()
                    .map(|indice| {
                        if (*indice as usize) < 258 {
                            nome_padrao(*indice as usize).map(str::to_string)
                        } else {
                            proprios.get(*indice as usize - 258).cloned()
                        }
                    })
                    .collect(),
            )
        }
        _ => None,
    }
}

/// Ordem padrão Mac de nomes de glifo (índices da `post`),
/// parte que o `caractere_do_glifo` sabe traduzir: ASCII e
/// acentos Latin-1. Fora daqui, sem nome aproveitável.
fn nome_padrao(indice: usize) -> Option<&'static str> {
    const NOMES: &str = ".notdef .null nonmarkingreturn space exclam quotedbl \
        numbersign dollar percent ampersand quotesingle parenleft parenright \
        asterisk plus comma hyphen period slash zero one two three four five \
        six seven eight nine colon semicolon less equal greater question at \
        A B C D E F G H I J K L M N O P Q R S T U V W X Y Z bracketleft \
        backslash bracketright asciicircum underscore grave \
        a b c d e f g h i j k l m n o p q r s t u v w x y z braceleft bar \
        braceright asciitilde Adieresis Aring Ccedilla Eacute Ntilde \
        Odieresis Udieresis aacute agrave acircumflex adieresis atilde aring \
        ccedilla eacute egrave ecircumflex edieresis iacute igrave \
        icircumflex idieresis ntilde oacute ograve ocircumflex odieresis \
        otilde uacute ugrave ucircumflex udieresis";
    NOMES.split_whitespace().nth(indice)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ordem_padrao_letra_i() {
        // GID 44 da Liberation Sans-Bold é o I dos títulos do
        // currículo; índice 44 da post padrão é "I".
        assert_eq!(nome_padrao(44), Some("I"));
        assert_eq!(nome_padrao(36), Some("A"));
        assert_eq!(nome_padrao(100), Some("Ccedilla"));
        assert_eq!(nome_padrao(116), Some("iacute"));
        assert_eq!(nome_padrao(3), Some("space"));
    }

    #[test]
    fn nome_com_20_decodifica() {
        assert_eq!(
            nome_decodificado(b"BAAAAA+Liberation#20Sans-Bold"),
            "BAAAAA+Liberation Sans-Bold"
        );
    }
}
