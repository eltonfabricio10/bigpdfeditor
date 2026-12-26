//! Regressões da prioridade do Elton (2026-12-26):
//! reconhecimento aguçado, tudo dividido por bloco e abrir
//! a edição sem bagunçar. Só abrir não muda linha, posição
//! nem largura; vizinho fica intocado; cópia sem alteração
//! não desloca texto. Dados fictícios.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, pdf_copia, reflow};

fn linha(texto: &str, x: f64, y: f64, largura: f64) -> LinhaTexto {
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(x, y, largura, 10.8),
        tamanho: 12.0,
    }
}

/// Parágrafo de 3 linhas cheias, entrelinha de 15pt.
fn paragrafo() -> Vec<LinhaTexto> {
    vec![
        linha(
            "Primeira linha do parágrafo fictício que enche a margem",
            56.0,
            100.0,
            483.0,
        ),
        linha(
            "segunda linha do mesmo parágrafo também cheia até o fim",
            56.0,
            115.0,
            483.0,
        ),
        linha("terceira linha curta.", 56.0, 130.0, 150.0),
    ]
}

#[test]
fn abrir_preserva_linhas_originais_e_sair_e_noop() {
    let blocos = deteccao::blocos(0, &paragrafo());
    assert_eq!(blocos.len(), 1, "{blocos:?}");
    let bloco = &blocos[0];
    // Editor abre nas linhas reconhecidas, não requebra.
    let abertura = reflow::texto_abertura_editor(bloco);
    assert_eq!(
        abertura.lines().collect::<Vec<_>>(),
        reflow::linhas_texto_original(bloco)
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
    );
    // Mesmo nº de caracteres: cursor/trechos não deslocam.
    assert_eq!(abertura.chars().count(), bloco.texto.chars().count());
    // Abrir e sair sem digitar: modelo idêntico, sem edição.
    assert_eq!(reflow::texto_do_editor(bloco, &abertura), bloco.texto);
    assert!(!bloco.foi_editado());
}

#[test]
fn primeira_tecla_nao_pica_o_paragrafo() {
    let blocos = deteccao::blocos(0, &paragrafo());
    let bloco = &blocos[0];
    let abertura = reflow::texto_abertura_editor(bloco);
    // Digitou no começo: quebras de exibição voltam a espaço.
    let editado = format!("X{abertura}");
    let modelo = reflow::texto_do_editor(bloco, &editado);
    assert_eq!(modelo, format!("X{}", bloco.texto));
    assert!(!modelo.contains('\n'));
    // Enter do usuário no meio fica Enter.
    let com_enter = abertura.replacen("segunda", "segunda\nnova", 1);
    let modelo = reflow::texto_do_editor(bloco, &com_enter);
    assert!(modelo.contains("segunda\nnova"), "{modelo:?}");
    assert_eq!(modelo.matches('\n').count(), 1);
}

#[test]
fn abrir_um_bloco_nao_altera_vizinhos() {
    let mut linhas = paragrafo();
    linhas.push(linha(
        "Vizinho abaixo do parágrafo editado aqui",
        56.0,
        160.0,
        483.0,
    ));
    linhas.push(linha(
        "segunda linha do vizinho intocado.",
        56.0,
        175.0,
        300.0,
    ));
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 2, "{blocos:?}");
    let antes = blocos.clone();
    // Abre o primeiro, digita e sincroniza: só ele muda.
    let abertura = reflow::texto_abertura_editor(&blocos[0]);
    let modelo = reflow::texto_do_editor(&blocos[0], &format!("{abertura} Mais."));
    assert_ne!(modelo, blocos[0].texto);
    assert_eq!(blocos[1], antes[1], "vizinho mexeu ao abrir o bloco");
}

#[test]
fn dois_paragrafos_proximos_nao_fundem() {
    // Respiro de parágrafo (6pt além da entrelinha) separa.
    let mut linhas = paragrafo();
    linhas.push(linha(
        "Segundo parágrafo começa depois do respiro",
        56.0,
        151.0,
        483.0,
    ));
    linhas.push(linha(
        "e continua na linha seguinte dele mesmo.",
        56.0,
        166.0,
        350.0,
    ));
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 2, "{blocos:?}");
    assert!(blocos[0].texto.contains("terceira linha curta"));
    assert!(blocos[1].texto.starts_with("Segundo parágrafo"));
}

#[test]
fn titulo_colado_em_paragrafo_nao_funde() {
    let linhas = vec![
        linha("Título da seção", 56.0, 80.0, 180.0),
        linha(
            "Parágrafo logo abaixo do título colado nele",
            56.0,
            99.8,
            483.0,
        ),
        linha("segunda linha do parágrafo da seção.", 56.0, 114.8, 380.0),
    ];
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 2, "{blocos:?}");
    assert_eq!(blocos[0].texto, "Título da seção");
    assert!(blocos[1].texto.starts_with("Parágrafo logo abaixo"));
}

#[test]
fn item_de_curriculo_em_duas_linhas_e_um_bloco_so() {
    let linhas = vec![
        linha(
            "- Montagem e manutenção de micros e redes: Dogma",
            70.0,
            100.0,
            424.0,
        ),
        linha("treinamentos. Socorro - SP", 70.0, 115.0, 220.0),
        linha("- Outro item do currículo fictício", 70.0, 136.0, 300.0),
    ];
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 2, "{blocos:?}");
    assert!(blocos[0].texto.contains("Dogma"), "{blocos:?}");
    assert!(blocos[0].texto.contains("Socorro - SP"), "{blocos:?}");
    // Abre já quebrado nas 2 linhas reconhecidas.
    let abertura = reflow::texto_abertura_editor(&blocos[0]);
    assert_eq!(abertura.lines().count(), 2, "{abertura:?}");
}

#[test]
fn fator_do_editor_e_medido_no_bloco() {
    let blocos = deteccao::blocos(0, &paragrafo());
    let mut bloco = blocos[0].clone();
    bloco.formato.alinhamento = Alinhamento::Justificado;
    // Espaçamento de letras e condensado herdados entram na
    // medida, como no editor (escala vai por CSS, Tc por tag).
    bloco.formato.espacamento_letras = 0.8;
    bloco.formato.escala_horizontal = 0.85;
    let mut formato_editor = bloco.formato.clone();
    formato_editor.escala_horizontal = 1.0;
    formato_editor.espacamento_palavras = 0.0;
    let mais_larga = reflow::linhas_texto_original(&bloco)
        .iter()
        .map(|l| reflow::largura_texto(l, &formato_editor))
        .fold(0.0f64, f64::max);
    // Cabe: fator 1, abrir não encolhe a letra.
    assert_eq!(
        reflow::fator_abertura_editor(&bloco, mais_larga, &formato_editor, 1.0),
        1.0
    );
    // Não cabe por 10%: encolhe só os 10% que faltam.
    let fator = reflow::fator_abertura_editor(&bloco, mais_larga * 0.9, &formato_editor, 1.0);
    assert!((fator - 0.9).abs() < 0.001, "{fator}");
    // Piso: nunca some com a letra.
    assert_eq!(
        reflow::fator_abertura_editor(&bloco, mais_larga * 0.5, &formato_editor, 1.0),
        0.85
    );
}

#[test]
fn copia_sem_alterar_nao_desloca_texto() {
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-abertura-copia-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    let original = pasta.join("original.pdf");
    let stream = "BT /F1 12 Tf 56 778 Td (Cabecalho marcador) Tj ET \
                  BT /F1 12 Tf 56 722 Td (Paragrafo marcador um) Tj ET \
                  BT /F1 12 Tf 56 706 Td (segunda linha dele) Tj ET \
                  BT /F1 12 Tf 56 670 Td (Vizinho marcador) Tj ET";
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
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica \
          /Encoding /WinAnsiEncoding >>"
            .to_vec(),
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
    std::fs::write(&original, pdf).unwrap();

    // Estado reconhecido, nada editado (abriu e saiu).
    let linhas = vec![
        linha("Cabecalho marcador", 56.0, 52.0, 200.0),
        linha("Paragrafo marcador um", 56.0, 108.0, 483.0),
        linha("segunda linha dele", 56.0, 124.0, 483.0),
        linha("Vizinho marcador", 56.0, 160.0, 483.0),
    ];
    let blocos = deteccao::blocos(0, &linhas);
    for bloco in &blocos {
        let abertura = reflow::texto_abertura_editor(bloco);
        assert_eq!(reflow::texto_do_editor(bloco, &abertura), bloco.texto);
        assert!(!bloco.foi_editado());
    }
    let estado = Estado {
        blocos,
        ..Estado::default()
    };
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let doc = lopdf::Document::load(&copia).unwrap();
    let id = doc.get_pages()[&1];
    let conteudo = String::from_utf8_lossy(&doc.get_page_content(id)).into_owned();
    // Posições originais intactas, sem translação de empurrão.
    for marcador in [
        "56 778 Td (Cabecalho marcador)",
        "56 670 Td (Vizinho marcador)",
    ] {
        assert!(conteudo.contains(marcador), "{marcador} sumiu: {conteudo}");
    }
}

#[test]
fn reconhecimento_justificado_e_colunas_nao_fundem() {
    // Trechos como o PDFium entrega: justificado com vãos
    // largos entre palavras continua uma linha por faixa, e
    // coluna da direita não funde com a da esquerda.
    let trecho = |texto: &str, x: f64, y: f64, largura: f64| bigpdfeditor::pdfium::Trecho {
        pagina: 0,
        indice_objeto: 0,
        texto: texto.into(),
        fonte: bigpdfeditor::pdfium::FonteTrecho {
            nome: "Helvetica".into(),
            nome_completo: "Helvetica".into(),
            familia: "Helvetica".into(),
            embutida: false,
            peso: 400,
            flags: 0,
        },
        tamanho: 12.0,
        cor: bigpdfeditor::pdfium::CorRgba {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        },
        area: Retangulo::new(x, y, largura, 9.0),
        invisivel: false,
        girado: false,
    };
    let trechos = vec![
        trecho("Declaro0", 56.0, 100.0, 70.0),
        trecho("que0", 135.0, 100.0, 35.0),
        trecho("tudo0", 179.0, 100.0, 45.0),
        trecho("certo0", 233.0, 100.0, 49.0),
        trecho("Coluna0", 313.0, 100.0, 60.0),
        trecho("direita0", 382.0, 100.0, 70.0),
        trecho("segue0", 461.0, 100.0, 78.0),
        trecho("Declaro1", 56.0, 118.0, 70.0),
        trecho("que1", 135.0, 118.0, 35.0),
        trecho("tudo1", 179.0, 118.0, 45.0),
        trecho("certo1", 233.0, 118.0, 49.0),
        trecho("Coluna1", 313.0, 118.0, 60.0),
        trecho("direita1", 382.0, 118.0, 70.0),
        trecho("segue1", 461.0, 118.0, 78.0),
        trecho("Declaro2", 56.0, 136.0, 70.0),
        trecho("que2", 135.0, 136.0, 35.0),
        trecho("tudo2", 179.0, 136.0, 45.0),
        trecho("certo2", 233.0, 136.0, 49.0),
        trecho("Coluna2", 313.0, 136.0, 60.0),
        trecho("direita2", 382.0, 136.0, 70.0),
        trecho("segue2", 461.0, 136.0, 78.0),
    ];
    let linhas = bigpdfeditor::pdfium::linhas_de_trechos(&trechos);
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 2, "linhas {linhas:?} blocos {blocos:?}");
    assert!(blocos.iter().any(|b| b.texto.contains("Declaro")));
    assert!(blocos.iter().any(|b| b.texto.contains("Coluna")));
    for bloco in &blocos {
        assert!(
            !(bloco.texto.contains("Declaro") && bloco.texto.contains("Coluna")),
            "colunas fundiram: {bloco:?}"
        );
    }
}

#[test]
fn justificado_abre_encostado_na_margem() {
    let blocos = deteccao::blocos(0, &paragrafo());
    let mut bloco = blocos[0].clone();
    bloco.formato.alinhamento = Alinhamento::Justificado;
    let formato_editor = bloco.formato.clone();
    // Margem um fio além da linha medida, como na folha.
    let largura =
        reflow::largura_texto(&reflow::linhas_texto_original(&bloco)[0], &formato_editor) + 40.0;
    let extras = reflow::distribuicao_justificada(&bloco, largura, &formato_editor, 1.0);
    assert!(!extras.is_empty(), "justificado sem distribuição");
    // Só espaços das linhas cheias; última linha não estica.
    let abertura: Vec<char> = reflow::texto_abertura_editor(&bloco).chars().collect();
    let ultima_linha_inicio = abertura.iter().rposition(|c| *c == '\n').unwrap();
    for (pos, extra) in &extras {
        assert_eq!(abertura[*pos], ' ');
        assert!(*pos < ultima_linha_inicio, "última linha esticou");
        assert!(*extra > 0.0 && *extra <= 18.0);
    }
    // Linha cheia + extras encosta na margem (tolerância do teto).
    let linhas = reflow::linhas_texto_original(&bloco);
    let medida = reflow::largura_texto(&linhas[0], &formato_editor);
    let soma: f64 = extras
        .iter()
        .filter(|(pos, _)| *pos < linhas[0].chars().count())
        .map(|(_, e)| e)
        .sum();
    assert!(
        (medida + soma - largura).abs() < 1.0,
        "medida {medida} + extras {soma} != {largura}"
    );
    // Esquerda não distribui nada.
    bloco.formato.alinhamento = Alinhamento::Esquerda;
    assert!(reflow::distribuicao_justificada(&bloco, largura, &formato_editor, 1.0).is_empty());
}
