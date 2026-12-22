//! Herança fiel ao clicar pra editar: tamanho exato em pt,
//! família/peso/estilo e cor exata do trecho original — nada
//! de preto padrão nem tamanho aproximado da caixa da linha.
//! Dados fictícios.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf};
use lopdf::{Dictionary, Document, Object, Stream};

fn pdf_fontes_variadas(caminho: &std::path::Path) {
    let conteudo = "\
BT /F1 10.5 Tf 0.8 0.1 0.2 rg 56 760 Td (Serifada colorida para editar uma palavra aqui.) Tj ET
BT /F2 14 Tf 0 0 0.7 rg 56 700 Td (Sem serifa negrito azul de teste.) Tj ET
BT /F3 12 Tf 0 0.5 0 rg 56 640 Td (Mono verde para conferir a letra.) Tj ET
BT /F4 11 Tf 0 0.6 0.8 0.1 k 56 580 Td (Italica CMYK sem salto visual.) Tj ET
BT /F5 18 Tf 0.3 g 56 520 Td (Grande cinza de titulo.) Tj ET
";
    let mut doc = Document::with_version("1.5");
    let bases = [
        "Times-Roman",
        "Helvetica-Bold",
        "Courier",
        "Times-Italic",
        "Helvetica",
    ];
    let mut fontes = Dictionary::new();
    for (i, base) in bases.iter().enumerate() {
        let mut fonte = Dictionary::new();
        fonte.set("Type", Object::Name(b"Font".to_vec()));
        fonte.set("Subtype", Object::Name(b"Type1".to_vec()));
        fonte.set("BaseFont", Object::Name(base.as_bytes().to_vec()));
        fonte.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
        let id = doc.add_object(Object::Dictionary(fonte));
        fontes.set(format!("F{}", i + 1), Object::Reference(id));
    }
    let fluxo_id = doc.add_object(Object::Stream(Stream::new(
        Dictionary::new(),
        conteudo.as_bytes().to_vec(),
    )));
    let mut recursos = Dictionary::new();
    recursos.set("Font", Object::Dictionary(fontes));
    let pages_id = doc.new_object_id();
    let mut pagina = Dictionary::new();
    pagina.set("Type", Object::Name(b"Page".to_vec()));
    pagina.set("Parent", Object::Reference(pages_id));
    pagina.set(
        "MediaBox",
        Object::Array(vec![
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(595.0),
            Object::Real(842.0),
        ]),
    );
    pagina.set("Resources", Object::Dictionary(recursos));
    pagina.set("Contents", Object::Reference(fluxo_id));
    let pagina_id = doc.add_object(Object::Dictionary(pagina));
    let mut pages = Dictionary::new();
    pages.set("Type", Object::Name(b"Pages".to_vec()));
    pages.set("Kids", Object::Array(vec![Object::Reference(pagina_id)]));
    pages.set("Count", Object::Integer(1));
    doc.objects.insert(pages_id, Object::Dictionary(pages));
    let mut catalogo = Dictionary::new();
    catalogo.set("Type", Object::Name(b"Catalog".to_vec()));
    catalogo.set("Pages", Object::Reference(pages_id));
    let catalogo_id = doc.add_object(Object::Dictionary(catalogo));
    doc.trailer.set("Root", Object::Reference(catalogo_id));
    doc.save(caminho).unwrap();
}

fn linha(texto: &str, y_baseline: f64, tamanho: f64) -> LinhaTexto {
    // y do topo como o Poppler entrega (aproximado de propósito:
    // a herança tem que corrigir pro tamanho exato do fluxo).
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(56.0, 842.0 - y_baseline - tamanho * 0.85, 380.0, tamanho),
        tamanho: tamanho * 1.15,
    }
}

#[test]
fn clicar_para_editar_herda_tamanho_tipo_e_cor() {
    let pasta = std::env::temp_dir().join(format!("bigpdfeditor-heranca-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    let caminho = pasta.join("fontes.pdf");
    pdf_fontes_variadas(&caminho);
    let linhas = vec![
        linha(
            "Serifada colorida para editar uma palavra aqui.",
            760.0,
            10.5,
        ),
        linha("Sem serifa negrito azul de teste.", 700.0, 14.0),
        linha("Mono verde para conferir a letra.", 640.0, 12.0),
        linha("Italica CMYK sem salto visual.", 580.0, 11.0),
        linha("Grande cinza de titulo.", 520.0, 18.0),
    ];
    let mut blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 5, "blocos: {blocos:?}");
    deteccao_pdf::herdar_fontes(&caminho, 0, &mut blocos);

    let serifada = &blocos[0].formato;
    assert_eq!(serifada.familia, Familia::ComSerifa);
    assert!((serifada.tamanho - 10.5).abs() < 0.01, "{serifada:?}");
    assert!((serifada.cor.r - 0.8).abs() < 0.01, "{serifada:?}");
    assert!((serifada.cor.g - 0.1).abs() < 0.01, "{serifada:?}");
    assert!((serifada.cor.b - 0.2).abs() < 0.01, "{serifada:?}");

    let negrito = &blocos[1].formato;
    assert_eq!(negrito.familia, Familia::SemSerifa);
    assert!(negrito.negrito);
    assert!((negrito.tamanho - 14.0).abs() < 0.01, "{negrito:?}");
    assert!((negrito.cor.b - 0.7).abs() < 0.01, "{negrito:?}");

    let mono = &blocos[2].formato;
    assert_eq!(mono.familia, Familia::Mono);
    assert!((mono.tamanho - 12.0).abs() < 0.01, "{mono:?}");
    assert!((mono.cor.g - 0.5).abs() < 0.01, "{mono:?}");

    let italica = &blocos[3].formato;
    assert_eq!(italica.familia, Familia::ComSerifa);
    assert!(italica.italico);
    assert!((italica.tamanho - 11.0).abs() < 0.01, "{italica:?}");
    // CMYK 0/0.6/0.8/0.1 -> RGB (0.9, 0.36, 0.18)
    assert!((italica.cor.r - 0.9).abs() < 0.01, "{italica:?}");
    assert!((italica.cor.g - 0.36).abs() < 0.01, "{italica:?}");
    assert!((italica.cor.b - 0.18).abs() < 0.01, "{italica:?}");

    let grande = &blocos[4].formato;
    assert!((grande.tamanho - 18.0).abs() < 0.01, "{grande:?}");
    assert!((grande.cor.r - 0.3).abs() < 0.01, "{grande:?}");

    // Formato herdado é o original: clicar sem mexer não marca
    // o bloco como editado.
    for bloco in &blocos {
        assert!(!bloco.foi_editado(), "bloco marcado sem edição: {bloco:?}");
    }
}
