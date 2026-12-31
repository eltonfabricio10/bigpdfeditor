//! Regressão do I quadrado (currículo OnlyOffice, 2026-12-25):
//! gerador omite o CID do I no ToUnicode, PDFium devolve o CID
//! como caractere de controle e o editor mostrava □. O reparo
//! recupera a letra pela identidade do glifo na fonte embutida
//! (CIDToGIDMap + nome na `post`). PDF sintético com a mesma
//! estrutura; o arquivo real nunca entra no repositório.

use bigpdfeditor::fonte_sistema;
use bigpdfeditor::pdfium;
use lopdf::{Dictionary, Document, Object, Stream, StringFormat};
use std::path::PathBuf;
use std::process::Command;

fn fc_match(padrao: &str) -> Option<PathBuf> {
    let saida = Command::new("fc-match")
        .args(["-f", "%{file}", padrao])
        .output()
        .ok()?;
    let caminho = String::from_utf8_lossy(&saida.stdout).trim().to_string();
    if caminho.is_empty() {
        None
    } else {
        Some(PathBuf::from(caminho))
    }
}

/// PDF Type0/Identity-H com códigos pequenos (I = CID 5, igual
/// ao arquivo real) e ToUnicode sem o I.
fn pdf_sem_tounicode_do_i(destino: &std::path::Path, cid_map_incompleto: bool) -> Option<()> {
    let caminho_fonte = fc_match("Liberation Sans:style=Bold")?;
    let bytes = std::fs::read(&caminho_fonte).ok()?;
    let fonte = fonte_sistema::ler_fonte(bytes.clone(), "Liberation Sans".into(), 0)?;
    let texto = "EXPERIENCIA PROFISSIONAL:";
    // Código de cada caractere: ordem de aparição, I forçado a 5.
    let mut codigos: Vec<(char, u16)> = Vec::new();
    let mut proximo = 1u16;
    for c in texto.chars() {
        if codigos.iter().any(|(x, _)| *x == c) {
            continue;
        }
        let codigo = if c == 'I' {
            5
        } else {
            if proximo == 5 {
                proximo += 1;
            }
            let codigo = proximo;
            proximo += 1;
            codigo
        };
        codigos.push((c, codigo));
    }
    let maior = codigos.iter().map(|(_, n)| *n).max().unwrap();
    let mut cid_para_gid = vec![0u16; maior as usize + 1];
    for (c, codigo) in &codigos {
        cid_para_gid[*codigo as usize] = fonte.glifo(*c)?;
    }
    let hex: String = texto
        .chars()
        .map(|c| {
            let codigo = codigos.iter().find(|(x, _)| *x == c).unwrap().1;
            format!("{codigo:04X}")
        })
        .collect();
    // ToUnicode com todos, menos o I.
    let mut linhas = String::new();
    let mut total = 0;
    for (c, codigo) in &codigos {
        if *c == 'I' {
            continue;
        }
        linhas.push_str(&format!("<{codigo:04X}> <{:04X}>\n", *c as u32));
        total += 1;
    }
    let tounicode = format!(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n\
         {total} beginbfchar\n{linhas}endbfchar\nendcmap\n\
         CMapName currentdict /CMap defineresource pop\nend\nend\n"
    );

    let mut doc = Document::with_version("1.7");
    let mut fluxo_fonte = Stream::new(Dictionary::new(), bytes);
    fluxo_fonte.dict.set("Length1", Object::Integer(0));
    let fonte_id = doc.add_object(fluxo_fonte);
    let mut descritor = Dictionary::new();
    descritor.set("Type", Object::Name(b"FontDescriptor".to_vec()));
    descritor.set(
        "FontName",
        Object::Name(b"BAAAAA+Liberation#20Sans-Bold".to_vec()),
    );
    descritor.set("Flags", Object::Integer(32));
    descritor.set(
        "FontBBox",
        Object::Array(vec![
            Object::Integer(-500),
            Object::Integer(-300),
            Object::Integer(1500),
            Object::Integer(1000),
        ]),
    );
    descritor.set("Ascent", Object::Integer(900));
    descritor.set("Descent", Object::Integer(-300));
    descritor.set("CapHeight", Object::Integer(700));
    descritor.set("StemV", Object::Integer(80));
    descritor.set("FontFile2", Object::Reference(fonte_id));
    let descritor_id = doc.add_object(descritor);
    let mut mapa_bytes: Vec<u8> = cid_para_gid
        .iter()
        .flat_map(|gid| gid.to_be_bytes())
        .collect();
    if cid_map_incompleto {
        // CID 5 (I) continua mapeado, mas o fluxo termina no meio
        // do próximo GID: bytes ímpares/truncados não podem causar
        // panic nem descartar os pares completos anteriores.
        mapa_bytes.truncate(13);
    }
    let mapa_id = doc.add_object(Stream::new(Dictionary::new(), mapa_bytes));
    let mut descendente = Dictionary::new();
    descendente.set("Type", Object::Name(b"Font".to_vec()));
    descendente.set("Subtype", Object::Name(b"CIDFontType2".to_vec()));
    descendente.set(
        "BaseFont",
        Object::Name(b"BAAAAA+Liberation#20Sans-Bold".to_vec()),
    );
    let mut sistema = Dictionary::new();
    sistema.set(
        "Registry",
        Object::String(b"Adobe".to_vec(), StringFormat::Literal),
    );
    sistema.set(
        "Ordering",
        Object::String(b"Identity".to_vec(), StringFormat::Literal),
    );
    sistema.set("Supplement", Object::Integer(0));
    descendente.set("CIDSystemInfo", Object::Dictionary(sistema));
    descendente.set("FontDescriptor", Object::Reference(descritor_id));
    descendente.set("CIDToGIDMap", Object::Reference(mapa_id));
    descendente.set("DW", Object::Integer(600));
    let descendente_id = doc.add_object(descendente);
    let tounicode_id = doc.add_object(Stream::new(Dictionary::new(), tounicode.into_bytes()));
    let mut tipo0 = Dictionary::new();
    tipo0.set("Type", Object::Name(b"Font".to_vec()));
    tipo0.set("Subtype", Object::Name(b"Type0".to_vec()));
    tipo0.set(
        "BaseFont",
        Object::Name(b"BAAAAA+Liberation#20Sans-Bold".to_vec()),
    );
    tipo0.set("Encoding", Object::Name(b"Identity-H".to_vec()));
    tipo0.set(
        "DescendantFonts",
        Object::Array(vec![Object::Reference(descendente_id)]),
    );
    tipo0.set("ToUnicode", Object::Reference(tounicode_id));
    let tipo0_id = doc.add_object(tipo0);

    let conteudo = format!("BT /F1 12 Tf 85 700 Td <{hex}> Tj ET\n");
    let conteudo_id = doc.add_object(Stream::new(Dictionary::new(), conteudo.into_bytes()));
    let mut fontes = Dictionary::new();
    fontes.set("F1", Object::Reference(tipo0_id));
    let mut recursos = Dictionary::new();
    recursos.set("Font", Object::Dictionary(fontes));
    let mut pagina = Dictionary::new();
    pagina.set("Type", Object::Name(b"Page".to_vec()));
    pagina.set(
        "MediaBox",
        Object::Array(vec![
            Object::Integer(0),
            Object::Integer(0),
            Object::Integer(595),
            Object::Integer(842),
        ]),
    );
    pagina.set("Resources", Object::Dictionary(recursos));
    pagina.set("Contents", Object::Reference(conteudo_id));
    let pagina_id = doc.add_object(pagina);
    let mut paginas = Dictionary::new();
    paginas.set("Type", Object::Name(b"Pages".to_vec()));
    paginas.set("Kids", Object::Array(vec![Object::Reference(pagina_id)]));
    paginas.set("Count", Object::Integer(1));
    let paginas_id = doc.add_object(paginas);
    if let Ok(dict) = doc.get_object_mut(pagina_id).and_then(|o| o.as_dict_mut()) {
        dict.set("Parent", Object::Reference(paginas_id));
    }
    let mut catalogo = Dictionary::new();
    catalogo.set("Type", Object::Name(b"Catalog".to_vec()));
    catalogo.set("Pages", Object::Reference(paginas_id));
    let catalogo_id = doc.add_object(catalogo);
    doc.trailer.set("Root", Object::Reference(catalogo_id));
    doc.save(destino).ok()?;
    Some(())
}

#[test]
fn i_sem_tounicode_reconhece_como_i() {
    if !pdfium::disponivel() {
        eprintln!("sem PDFium: pulando");
        return;
    }
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-reparo-tounicode-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    let caminho = pasta.join("sem-tounicode.pdf");
    if pdf_sem_tounicode_do_i(&caminho, false).is_none() {
        eprintln!("sem Liberation Sans Bold: pulando");
        return;
    }
    let documento = pdfium::Documento::abrir(&caminho, None).unwrap();
    let trechos = documento.trechos(0).unwrap();
    let textos: Vec<&str> = trechos.iter().map(|t| t.texto.as_str()).collect();
    assert!(
        textos
            .iter()
            .any(|t| t.contains("EXPERIENCIA PROFISSIONAL:")),
        "I sem ToUnicode não recuperou: {textos:?}"
    );
    assert!(
        textos
            .iter()
            .all(|t| !t.chars().any(|c| (c as u32) < 0x20 && c != '\n')),
        "sobrou caractere de controle: {textos:?}"
    );
}

#[test]
fn cidtogidmap_truncado_preserva_pares_completos() {
    if !pdfium::disponivel() {
        eprintln!("sem PDFium: pulando");
        return;
    }
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-cidmap-incompleto-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    let caminho = pasta.join("cidmap-incompleto.pdf");
    if pdf_sem_tounicode_do_i(&caminho, true).is_none() {
        eprintln!("sem Liberation Sans Bold: pulando");
        return;
    }
    let documento = pdfium::Documento::abrir(&caminho, None).unwrap();
    let trechos = documento.trechos(0).unwrap();
    assert!(
        trechos
            .iter()
            .any(|t| t.texto.contains("EXPERIENCIA PROFISSIONAL:")),
        "CIDToGIDMap incompleto descartou os pares válidos: {:?}",
        trechos.iter().map(|t| &t.texto).collect::<Vec<_>>()
    );
}
