//! Regressões da abordagem aprovada (docs/abordagem.md):
//! texto girado não vira bloco editável, preencher é camada
//! por cima sem apagar o original e empurrão só acontece
//! em terreno seguro. Dados fictícios.

use bigpdfeditor::modelo::*;
use bigpdfeditor::pdfium::{CorRgba, FonteTrecho, Trecho, aplicar_fonte_real, linhas_de_trechos};
use bigpdfeditor::{pdf_copia, pdf_teste, reflow};

fn trecho(texto: &str, y: f64, girado: bool) -> Trecho {
    Trecho {
        pagina: 0,
        indice_objeto: 0,
        texto: texto.into(),
        fonte: FonteTrecho {
            nome: "Helvetica".into(),
            nome_completo: "Helvetica".into(),
            familia: "Helvetica".into(),
            embutida: false,
            peso: 400,
            flags: 0,
        },
        tamanho: 12.0,
        cor: CorRgba {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        },
        area: Retangulo::new(56.0, y, 220.0, 14.0),
        invisivel: false,
        girado,
    }
}

#[test]
fn texto_girado_nao_vira_linha_editavel() {
    // Carimbo lateral girado + linha normal: só a normal
    // entra na detecção; o girado fica como está na folha.
    let trechos = vec![
        trecho("CONFIDENCIAL", 100.0, true),
        trecho("Nome do cliente", 200.0, false),
    ];
    let linhas = linhas_de_trechos(&trechos);
    let textos: Vec<&str> = linhas.iter().map(|l| l.texto.trim()).collect();
    assert_eq!(textos, ["Nome do cliente"], "{textos:?}");
}

#[test]
fn preencher_e_camada_sem_apagar_original() {
    let pasta = std::env::temp_dir().join(format!("bigpdfeditor-abordagem-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let mut estado = Estado::default();
    estado.campos.push(Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: "Nome:".into(),
        area: Retangulo::new(150.0, 88.0, 389.0, 18.0),
        texto: "Pessoa Fictícia".into(),
        texto_original: String::new(),
        formato: Formatacao::default(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    });
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let doc = lopdf::Document::load(&copia).unwrap();
    let texto = doc.extract_text(&[1]).unwrap_or_default();
    // Camada por cima: o valor entra e o conteúdo original
    // (rótulos e declaração) continua inteiro na cópia.
    assert!(texto.contains("Pessoa"), "{texto}");
    assert!(texto.contains("Declaro que"), "{texto}");
    assert!(texto.contains("Assinatura"), "{texto}");
}

#[test]
fn bloco_que_cresce_nao_desloca_vizinho() {
    // Conta única do empurrão condicional: linha única que
    // cresce não desloca cabeçalho, rodapé, número de
    // página nem vizinho — só parágrafo multilinha em
    // pilha segura empurra.
    let mut bloco = trecho("Parágrafo", 100.0, false).bloco();
    bloco.texto_original = "Parágrafo curto.".into();
    bloco.texto = "Parágrafo bem mais longo, ".repeat(12);
    let estado = Estado {
        blocos: vec![bloco],
        ..Estado::default()
    };
    assert_eq!(
        reflow::delta_empurra(&estado, 0, 9, (595.0, 842.0), &[]),
        0.0
    );
}

#[test]
fn pdf_com_texto_girado_marca_trecho_e_nao_oferece_edicao() {
    use bigpdfeditor::pdfium::{self, Documento};
    if std::env::var_os("BIGPDFEDITOR_PDFIUM").is_some() {
        assert!(pdfium::disponivel(), "PDFium apontado não carregou");
    } else if !pdfium::disponivel() {
        eprintln!("pulando: libpdfium.so não encontrada");
        return;
    }
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-abordagem-girado-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    let caminho = pasta.join("girado.pdf");
    // Linha normal + carimbo girado 90° pela matriz de texto.
    let stream = "BT /F1 18 Tf 72 720 Td (Linha normal) Tj ET \
                  BT /F1 18 Tf 0 1 -1 0 100 200 Tm (Carimbo girado) Tj ET";
    let objetos: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
          /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_vec(),
        format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        )
        .into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut deslocamentos = Vec::new();
    for (i, objeto) in objetos.iter().enumerate() {
        deslocamentos.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n", i + 1).bytes());
        pdf.extend(objeto);
        pdf.extend(b"\nendobj\n");
    }
    let xref = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objetos.len() + 1).bytes());
    for d in &deslocamentos {
        pdf.extend(format!("{d:010} 00000 n \n").bytes());
    }
    pdf.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF",
            objetos.len() + 1
        )
        .bytes(),
    );
    std::fs::write(&caminho, pdf).unwrap();
    let doc = Documento::abrir(&caminho, None).unwrap();
    let trechos = doc.trechos(0).unwrap();
    let girado = trechos
        .iter()
        .find(|t| t.texto.contains("Carimbo"))
        .expect("trecho girado coletado");
    assert!(girado.girado, "carimbo girado não marcado: {girado:?}");
    let linhas = linhas_de_trechos(&trechos);
    assert!(
        linhas.iter().all(|l| !l.texto.contains("Carimbo")),
        "girado virou linha editável: {linhas:?}"
    );
    assert!(
        linhas.iter().any(|l| l.texto.contains("Linha normal")),
        "linha normal sumiu: {linhas:?}"
    );
}

#[test]
fn sombra_cinza_nao_rouba_cor_do_principal_preto() {
    // Gabarito real: sombra cinza deslocada traz o texto,
    // principal preto vem sem unicode. A cor do bloco é
    // a do principal, nunca a da sombra.
    let mut sombra = trecho("Título fictício", 100.0, false);
    sombra.cor = CorRgba {
        r: 204,
        g: 204,
        b: 204,
        a: 255,
    };
    sombra.area = Retangulo::new(56.75, 100.75, 220.0, 14.0);
    let mut principal = trecho("", 100.0, false);
    principal.cor = CorRgba {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    let formato = Formatacao {
        tamanho: 12.0,
        ..Formatacao::default()
    };
    let mut blocos = vec![Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 100.0, 220.0, 14.0),
        texto_original: "Título fictício".into(),
        texto: "Título fictício".into(),
        formato: formato.clone(),
        formato_original: formato,
        fonte_original: None,
        fonte_recurso: None,
        trechos: Vec::new(),
        trechos_originais: Vec::new(),
        deslocamento: (0.0, 0.0),
        largura_extra: 0.0,
        ordem_desenho: usize::MAX,
        largura_pagina: 595.0,
        quebras_originais: Vec::new(),
        ancoras_linhas: Vec::new(),
        marcado: false,
    }];
    aplicar_fonte_real(&mut blocos, &[sombra, principal]);
    assert_eq!(blocos.len(), 1);
    assert_eq!(
        blocos[0].formato.cor,
        Cor::PRETO,
        "{:?}",
        blocos[0].formato.cor
    );
}
