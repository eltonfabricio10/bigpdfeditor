//! Auditoria intensa de reconhecimento (2026-12-25): espaçamento
//! de letras/palavras, escala horizontal, matriz de texto,
//! sobrescrito e trecho com cor/tamanho próprios não podem
//! achatar ao editar nem na cópia. Dados fictícios.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{conteudo, deteccao_pdf, reflow};
use lopdf::{Dictionary, Document, Object, Stream};

fn pdf_conteudo(caminho: &std::path::Path, conteudo: &str) {
    let mut doc = Document::with_version("1.5");
    let mut fonte = Dictionary::new();
    fonte.set("Type", Object::Name(b"Font".to_vec()));
    fonte.set("Subtype", Object::Name(b"Type1".to_vec()));
    fonte.set("BaseFont", Object::Name(b"Helvetica-Bold".to_vec()));
    fonte.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
    let fonte_id = doc.add_object(Object::Dictionary(fonte));
    let mut fontes = Dictionary::new();
    fontes.set("F1", Object::Reference(fonte_id));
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

fn grupos(caminho: &std::path::Path) -> Vec<conteudo::Grupo> {
    let doc = Document::load(caminho).unwrap();
    conteudo::grupos_da_pagina(&doc, doc.get_pages()[&1])
        .into_iter()
        .filter(|g| g.tipo == conteudo::Tipo::Texto)
        .collect()
}

#[test]
fn grupo_guarda_tc_tw_tz_ts_e_largura() {
    let pasta = std::env::temp_dir().join(format!("bpe-auditoria-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    let caminho = pasta.join("espacamento.pdf");
    pdf_conteudo(
        &caminho,
        "BT /F1 14 Tf 3 Tc 14 Tw 65 Tz 60 760 Td (CURSO DE WEB) Tj ET\n\
         BT /F1 9 Tf 0 Tc 0 Tw 100 Tz 6 Ts 60 720 Td (super) Tj ET",
    );
    let grupos = grupos(&caminho);
    assert_eq!(grupos.len(), 2);
    // Tc/Tw efetivos já com o Tz; escala 0,65.
    assert!((grupos[0].espacamento_letras - 3.0 * 0.65).abs() < 0.01);
    assert!((grupos[0].espacamento_palavras - 14.0 * 0.65).abs() < 0.01);
    assert!((grupos[0].escala_horizontal - 0.65).abs() < 0.01);
    // Largura da caixa inclui Tc por caractere e Tw por espaço.
    let area = grupos[0].area.unwrap();
    assert!(area.largura > 90.0, "largura curta: {}", area.largura);
    // Sobrescrito: elevação guardada e topo sobe.
    assert!((grupos[1].elevacao - 6.0).abs() < 0.01);
    let area_super = grupos[1].area.unwrap();
    assert!(area_super.y < 842.0 - 720.0 - 6.0);
}

#[test]
fn matriz_texto_escala_x_e_y() {
    let pasta = std::env::temp_dir().join(format!("bpe-auditoria-tm-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    let caminho = pasta.join("matriz.pdf");
    pdf_conteudo(
        &caminho,
        "BT /F1 7 Tf 1 0 0 2 60 760 Tm (EXPERIENCIA) Tj ET\n\
         BT /F1 14 Tf 2 0 0 1 60 720 Tm (CURSO) Tj ET",
    );
    let grupos = grupos(&caminho);
    // Fonte 7 com matriz Y 2× desenha 14: tamanho reconhecido 14.
    assert!((grupos[0].tamanho_fonte - 14.0).abs() < 0.01);
    assert!((grupos[0].escala_horizontal - 0.5).abs() < 0.01);
    // Matriz X 2×: escala horizontal 2, tamanho continua 14.
    assert!((grupos[1].tamanho_fonte - 14.0).abs() < 0.01);
    assert!((grupos[1].escala_horizontal - 2.0).abs() < 0.01);
}

#[test]
fn heranca_formato_e_trecho_cor_tamanho() {
    let pasta = std::env::temp_dir().join(format!("bpe-auditoria-heranca-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    let caminho = pasta.join("trechos.pdf");
    pdf_conteudo(
        &caminho,
        "BT /F1 14 Tf 3 Tc 65 Tz 60 760 Td (Titulo espacado) Tj ET\n\
         BT /F1 14 Tf 0 Tc 100 Tz 0 0 0 rg 60 720 Td (normal normal normal ) Tj ET\n\
         BT /F1 18 Tf 1 0 0 rg 230 720 Td (vermelho) Tj ET",
    );
    let mut bloco = Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(58.0, 68.0, 220.0, 20.0),
        texto_original: "Titulo espacado".into(),
        texto: "Titulo espacado".into(),
        formato: Formatacao::default(),
        formato_original: Formatacao::default(),
        fonte_original: None,
        fonte_recurso: None,
        trechos: Vec::new(),
        trechos_originais: Vec::new(),
        deslocamento: (0.0, 0.0),
        largura_extra: 0.0,
        ordem_desenho: usize::MAX,
        largura_pagina: 0.0,
        quebras_originais: Vec::new(),
        ancoras_linhas: Vec::new(),
        marcado: false,
    };
    deteccao_pdf::herdar_fontes(&caminho, 0, std::slice::from_mut(&mut bloco));
    assert!((bloco.formato.espacamento_letras - 3.0 * 0.65).abs() < 0.01);
    assert!((bloco.formato.escala_horizontal - 0.65).abs() < 0.01);

    let mut bloco2 = Bloco {
        area: Retangulo::new(58.0, 108.0, 320.0, 20.0),
        texto_original: "normal normal normal vermelho".into(),
        texto: "normal normal normal vermelho".into(),
        ..bloco.clone()
    };
    bloco2.formato = Formatacao {
        tamanho: 14.0,
        ..Formatacao::default()
    };
    deteccao_pdf::herdar_fontes(&caminho, 0, std::slice::from_mut(&mut bloco2));
    let trecho = bloco2
        .trechos
        .iter()
        .find(|t| t.cor.is_some() || t.tamanho.is_some())
        .expect("trecho vermelho/maior reconhecido");
    assert_eq!(trecho.cor.map(|c| (c.r, c.g, c.b)), Some((1.0, 0.0, 0.0)));
    assert_eq!(trecho.tamanho, Some(18.0));
}

#[test]
fn segmentos_e_largura_com_estilo_proprio() {
    let formato = Formatacao {
        tamanho: 14.0,
        espacamento_letras: 3.0,
        escala_horizontal: 0.65,
        ..Formatacao::default()
    };
    let trechos = [TrechoEstilo {
        inicio: 7,
        fim: 12,
        negrito: false,
        italico: false,
        cor: Some(Cor {
            r: 1.0,
            g: 0.0,
            b: 0.0,
        }),
        tamanho: Some(9.0),
        elevacao: 6.0,
    }];
    let segmentos = segmentos_linha("normal super fim", 0, &trechos, &formato);
    let super_seg = segmentos
        .iter()
        .find(|(texto, _, _, _)| texto == "super")
        .expect("segmento super");
    assert_eq!(super_seg.1.cor.r, 1.0);
    assert_eq!(super_seg.1.tamanho, 9.0);
    assert_eq!(super_seg.3, 6.0);
    // Largura com tracking e condensação difere da natural.
    let natural = reflow::largura_texto(
        "EXPERIENCIA",
        &Formatacao {
            tamanho: 14.0,
            ..Formatacao::default()
        },
    );
    let com_estilo = reflow::largura_texto("EXPERIENCIA", &formato);
    // Kern/tracking conta entre letras da palavra: 10 pares.
    assert!((com_estilo - (natural * 0.65 + 3.0 * 10.0)).abs() < 0.01);
}

#[test]
fn copia_mantem_tc_tz_do_titulo() {
    let pasta = std::env::temp_dir().join(format!("bpe-auditoria-copia-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    let original = pasta.join("titulo.pdf");
    let copia = pasta.join("titulo-copia.pdf");
    pdf_conteudo(
        &original,
        "BT /F1 14 Tf 3 Tc 65 Tz 60 760 Td (Titulo espacado) Tj ET",
    );
    let formato = Formatacao {
        tamanho: 14.0,
        negrito: true,
        espacamento_letras: 3.0 * 0.65,
        escala_horizontal: 0.65,
        ..Formatacao::default()
    };
    let mut estado = Estado::default();
    estado.blocos.push(Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(58.0, 68.0, 220.0, 20.0),
        texto_original: "Titulo espacado".into(),
        texto: "Titulo editado".into(),
        formato: formato.clone(),
        formato_original: formato,
        fonte_original: Some("Helvetica".into()),
        fonte_recurso: Some("F1".into()),
        trechos: Vec::new(),
        trechos_originais: Vec::new(),
        deslocamento: (0.0, 0.0),
        largura_extra: 0.0,
        ordem_desenho: usize::MAX,
        largura_pagina: 0.0,
        quebras_originais: Vec::new(),
        ancoras_linhas: Vec::new(),
        marcado: false,
    });
    bigpdfeditor::pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let grupos = grupos(&copia);
    let editado = grupos
        .iter()
        .find(|g| (g.escala_horizontal - 0.65).abs() < 0.02)
        .expect("cópia com Tz 65 do título editado");
    assert!((editado.espacamento_letras - 3.0 * 0.65).abs() < 0.05);
}
