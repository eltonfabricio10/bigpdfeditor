//! Regressões do empurrão condicional (decisão de produto,
//! 2026-12-26: “Empurra só quando for seguro”). Pilha de
//! coluna única empurra/puxa; imagem, tabela, outra coluna,
//! campo, rodapé/nota e qualquer dúvida mantêm o vizinho
//! parado. Dados fictícios.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{pdf_copia, reflow};

const PAGINA: (f64, f64) = (595.0, 842.0);

fn bloco(texto_original: &str, texto: &str, x: f64, y: f64, largura: f64) -> Bloco {
    let formato = Formatacao {
        tamanho: 12.0,
        cor: Cor::PRETO,
        ..Formatacao::default()
    };
    Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(x, y, largura, 36.0),
        texto_original: texto_original.into(),
        texto: texto.into(),
        formato: formato.clone(),
        formato_original: formato,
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
    }
}

/// Pilha segura: cabeçalho acima, parágrafo editado e dois
/// vizinhos na mesma coluna com respiro de 12pt.
fn pilha_segura(texto_editado: &str) -> Estado {
    Estado {
        blocos: vec![
            bloco(
                "Cabeçalho do documento",
                "Cabeçalho do documento",
                56.0,
                52.0,
                483.0,
            ),
            bloco(
                "Primeiro parágrafo original\nsegunda linha dele",
                texto_editado,
                56.0,
                108.0,
                483.0,
            ),
            bloco(
                "Segundo parágrafo abaixo\nsegunda linha dele",
                "Segundo parágrafo abaixo\nsegunda linha dele",
                56.0,
                156.0,
                483.0,
            ),
            bloco(
                "Terceiro parágrafo abaixo\nsegunda linha dele",
                "Terceiro parágrafo abaixo\nsegunda linha dele",
                56.0,
                204.0,
                483.0,
            ),
        ],
        ..Estado::default()
    }
}

#[test]
fn pilha_segura_empurra_pelo_delta_certo() {
    // Cresceu de 2 pra 4 linhas: empurra 2 alturas de linha
    // (12pt × 1,25 = 15pt cada).
    let estado = pilha_segura("Um\nDois\nTrês\nQuatro");
    let decisao = reflow::decidir_empurra(&estado, 1, 4, PAGINA, &[]);
    assert!(decisao.seguro, "{decisao:?}");
    assert_eq!(decisao.delta, 30.0);
    assert_eq!(decisao.motivo, None);
}

#[test]
fn pilha_segura_encolher_puxa_pra_cima() {
    // Encolheu de 2 pra 1 linha: puxa o vizinho 15pt, sem
    // colidir — o respiro original se mantém.
    let estado = pilha_segura("Só uma linha agora");
    let decisao = reflow::decidir_empurra(&estado, 1, 1, PAGINA, &[]);
    assert!(decisao.seguro, "{decisao:?}");
    assert_eq!(decisao.delta, -15.0);
}

#[test]
fn imagem_ou_tabela_no_caminho_nao_empurra() {
    let estado = pilha_segura("Um\nDois\nTrês\nQuatro");
    // Imagem original abaixo do parágrafo.
    let imagem = [Retangulo::new(411.0, 300.0, 128.0, 96.0)];
    let decisao = reflow::decidir_empurra(&estado, 1, 4, PAGINA, &imagem);
    assert_eq!(decisao.delta, 0.0);
    assert!(!decisao.seguro);
    // Borda de tabela (desenho vetorial) abaixo.
    let tabela = [Retangulo::new(56.0, 260.0, 483.0, 80.0)];
    assert_eq!(reflow::delta_empurra(&estado, 1, 4, PAGINA, &tabela), 0.0);
    // Obstáculo inteiramente acima não impede.
    let acima = [Retangulo::new(411.0, 40.0, 128.0, 40.0)];
    assert_eq!(reflow::delta_empurra(&estado, 1, 4, PAGINA, &acima), 30.0);
}

#[test]
fn duas_colunas_nao_empurra_outra_coluna() {
    // Editado na coluna esquerda; vizinho só na direita.
    let mut estado = Estado {
        blocos: vec![
            bloco(
                "Coluna esquerda um\nlinha dois",
                "Um\nDois\nTrês",
                56.0,
                108.0,
                220.0,
            ),
            bloco(
                "Coluna direita um\nlinha dois",
                "Coluna direita um\nlinha dois",
                320.0,
                156.0,
                220.0,
            ),
        ],
        ..Estado::default()
    };
    assert_eq!(reflow::delta_empurra(&estado, 0, 3, PAGINA, &[]), 0.0);
    // Vizinho nas duas colunas lado a lado abaixo: também não.
    estado.blocos.push(bloco(
        "Esquerda abaixo\nlinha dois",
        "Esquerda abaixo\nlinha dois",
        56.0,
        156.0,
        220.0,
    ));
    assert_eq!(reflow::delta_empurra(&estado, 0, 3, PAGINA, &[]), 0.0);
}

#[test]
fn rodape_numero_e_nota_nao_se_mexem() {
    // Rodapé abaixo da pilha: não empurra nada.
    let mut estado = pilha_segura("Um\nDois\nTrês\nQuatro");
    estado.blocos.push(bloco(
        "Rodapé do documento fictício",
        "Rodapé do documento fictício",
        56.0,
        795.0,
        483.0,
    ));
    assert_eq!(reflow::delta_empurra(&estado, 1, 4, PAGINA, &[]), 0.0);
    // Número de página sozinho perto do pé.
    let mut estado = pilha_segura("Um\nDois\nTrês\nQuatro");
    let mut numero = bloco("1", "1", 290.0, 790.0, 15.0);
    numero.area.altura = 14.0;
    estado.blocos.push(numero);
    assert_eq!(reflow::delta_empurra(&estado, 1, 4, PAGINA, &[]), 0.0);
    // Nota de rodapé em fonte menor na parte de baixo.
    let mut estado = pilha_segura("Um\nDois\nTrês\nQuatro");
    let mut nota = bloco(
        "Nota pequena no fim da página\nsegunda linha da nota",
        "Nota pequena no fim da página\nsegunda linha da nota",
        56.0,
        640.0,
        483.0,
    );
    nota.formato.tamanho = 9.0;
    nota.formato_original.tamanho = 9.0;
    estado.blocos.push(nota);
    assert_eq!(reflow::delta_empurra(&estado, 1, 4, PAGINA, &[]), 0.0);
}

#[test]
fn terreno_duvidoso_mantem_vizinho_parado() {
    // Campo de preencher abaixo.
    let mut estado = pilha_segura("Um\nDois\nTrês\nQuatro");
    estado.campos.push(Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: "Nome:".into(),
        area: Retangulo::new(150.0, 300.0, 389.0, 18.0),
        texto: String::new(),
        texto_original: String::new(),
        formato: Formatacao::default(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    });
    assert_eq!(reflow::delta_empurra(&estado, 1, 4, PAGINA, &[]), 0.0);
    // Outro bloco editado na mesma página.
    let mut estado = pilha_segura("Um\nDois\nTrês\nQuatro");
    estado.blocos[2].texto = "Segundo parágrafo mexido\nsegunda linha dele".into();
    assert_eq!(reflow::delta_empurra(&estado, 1, 4, PAGINA, &[]), 0.0);
    // Respiro apertado demais entre editado e vizinho.
    let mut estado = pilha_segura("Um\nDois\nTrês\nQuatro");
    estado.blocos[2].area.y = 145.0;
    assert_eq!(reflow::delta_empurra(&estado, 1, 4, PAGINA, &[]), 0.0);
    // Vão grande demais esconde seção/obstáculo não visto.
    let mut estado = pilha_segura("Um\nDois\nTrês\nQuatro");
    estado.blocos[2].area.y = 260.0;
    estado.blocos[3].area.y = 308.0;
    assert_eq!(reflow::delta_empurra(&estado, 1, 4, PAGINA, &[]), 0.0);
    // Bloco movido não empurra.
    let mut estado = pilha_segura("Um\nDois\nTrês\nQuatro");
    estado.blocos[1].deslocamento = (10.0, 0.0);
    assert_eq!(reflow::delta_empurra(&estado, 1, 4, PAGINA, &[]), 0.0);
}

#[test]
fn desfazer_restaura_delta_zero() {
    // Delta é derivado do estado: restaurar o retrato
    // anterior (desfazer) volta o vizinho pro lugar.
    let antes = pilha_segura("Primeiro parágrafo original\nsegunda linha dele");
    assert_eq!(reflow::delta_empurra(&antes, 1, 2, PAGINA, &[]), 0.0);
    let mut depois = antes.clone();
    depois.blocos[1].texto = "Um\nDois\nTrês\nQuatro".into();
    assert_eq!(reflow::delta_empurra(&depois, 1, 4, PAGINA, &[]), 30.0);
    let restaurado = antes;
    assert_eq!(reflow::delta_empurra(&restaurado, 1, 2, PAGINA, &[]), 0.0);
}

// --- Cópia salva: posições conferidas no fluxo ---

fn gerar_pdf(caminho: &std::path::Path, extra: &str) {
    let linha = |x: f64, y_topo: f64, texto: &str| {
        format!("BT /F1 12 Tf {x} {} Td ({texto}) Tj ET ", 842.0 - y_topo)
    };
    let mut stream = String::new();
    stream.push_str(&linha(56.0, 64.0, "Cabecalho marcador"));
    stream.push_str(&linha(56.0, 120.0, "Paragrafo original um"));
    stream.push_str(&linha(56.0, 136.0, "segunda linha original"));
    stream.push_str(&linha(56.0, 172.0, "Vizinho marcador um"));
    stream.push_str(&linha(56.0, 188.0, "segunda linha vizinho"));
    stream.push_str(extra);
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
    std::fs::write(caminho, pdf).unwrap();
}

/// Y efetivo (coordenada PDF, origem embaixo) da primeira
/// linha com o marcador, somando as translações `cm`.
fn y_do_marcador(copia: &std::path::Path, marcador: &str) -> f64 {
    let doc = lopdf::Document::load(copia).unwrap();
    let id = doc.get_pages()[&1];
    let bytes = doc.get_page_content(id);
    let conteudo = lopdf::content::Content::decode(&bytes).unwrap();
    let numero = |objeto: &lopdf::Object| match objeto {
        lopdf::Object::Integer(n) => *n as f64,
        lopdf::Object::Real(n) => *n,
        _ => 0.0,
    };
    let mut cm_f = 0.0;
    let mut td_y = 0.0;
    for op in &conteudo.operations {
        match op.operator.as_str() {
            "cm" if op.operands.len() == 6 => cm_f += numero(&op.operands[5]),
            "Td" | "TD" if op.operands.len() == 2 => td_y = numero(&op.operands[1]),
            "Tm" if op.operands.len() == 6 => td_y = numero(&op.operands[5]),
            "Tj" => {
                if let Some(lopdf::Object::String(bytes, _)) = op.operands.first()
                    && String::from_utf8_lossy(bytes).contains(marcador)
                {
                    return td_y + cm_f;
                }
            }
            _ => {}
        }
    }
    panic!("marcador {marcador} não achado na cópia");
}

fn estado_copia(com_rodape: bool) -> Estado {
    let mut blocos = vec![
        bloco(
            "Cabecalho marcador",
            "Cabecalho marcador",
            56.0,
            52.0,
            483.0,
        ),
        bloco(
            "Paragrafo original um\nsegunda linha original",
            "Paragrafo reescrito um\nreescrito dois\nreescrito tres\nreescrito quatro",
            56.0,
            108.0,
            483.0,
        ),
        bloco(
            "Vizinho marcador um\nsegunda linha vizinho",
            "Vizinho marcador um\nsegunda linha vizinho",
            56.0,
            160.0,
            483.0,
        ),
    ];
    blocos[0].area.altura = 18.0;
    if com_rodape {
        let mut rodape = bloco("Rodape marcador", "Rodape marcador", 56.0, 795.0, 483.0);
        rodape.area.altura = 14.0;
        blocos.push(rodape);
    }
    Estado {
        blocos,
        ..Estado::default()
    }
}

#[test]
fn copia_segura_empurra_vizinho_e_nao_mexe_cabecalho() {
    let pasta =
        std::env::temp_dir().join(format!("bigpdfeditor-empurra-copia-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    let original = pasta.join("pilha.pdf");
    gerar_pdf(&original, "");
    let copia = pasta.join("pilha-copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado_copia(false)).unwrap();
    // Vizinho desceu 30pt: baseline 842-172=670 vira 640.
    let y_vizinho = y_do_marcador(&copia, "Vizinho marcador");
    assert!((y_vizinho - 640.0).abs() < 1.0, "vizinho em {y_vizinho}");
    // Cabeçalho acima do corte não se mexeu: 842-64=778.
    let y_cabecalho = y_do_marcador(&copia, "Cabecalho marcador");
    assert!(
        (y_cabecalho - 778.0).abs() < 1.0,
        "cabeçalho em {y_cabecalho}"
    );
}

#[test]
fn copia_com_linha_ou_rodape_nao_empurra() {
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-empurra-duvidoso-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    // Linha vetorial abaixo (tabela/assinatura): vizinho parado.
    let original = pasta.join("com-linha.pdf");
    gerar_pdf(&original, "56 542 m 539 542 l S ");
    let copia = pasta.join("com-linha-copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado_copia(false)).unwrap();
    let y_vizinho = y_do_marcador(&copia, "Vizinho marcador");
    assert!((y_vizinho - 670.0).abs() < 1.0, "vizinho em {y_vizinho}");
    // Rodapé abaixo da pilha: vizinho e rodapé parados.
    let original = pasta.join("com-rodape.pdf");
    gerar_pdf(&original, "BT /F1 12 Tf 56 35 Td (Rodape marcador) Tj ET ");
    let copia = pasta.join("com-rodape-copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado_copia(true)).unwrap();
    let y_vizinho = y_do_marcador(&copia, "Vizinho marcador");
    assert!((y_vizinho - 670.0).abs() < 1.0, "vizinho em {y_vizinho}");
    let y_rodape = y_do_marcador(&copia, "Rodape marcador");
    assert!((y_rodape - 35.0).abs() < 1.0, "rodapé em {y_rodape}");
}

#[test]
fn linha_unica_que_vira_multilinha_empurra_em_terreno_seguro() {
    // Título de uma linha que cresceu pra duas (Gabarito
    // real): quebrar pra cima do vizinho sem empurrar era
    // a bagunça. Em pilha segura, empurra uma linha.
    let mut estado = pilha_segura("Título curto");
    estado.blocos[1].texto_original = "Título curto".into();
    estado.blocos[1].texto = "Título curto que cresceu\nsegunda linha".into();
    estado.blocos[1].area.altura = 14.0;
    let decisao = reflow::decidir_empurra(&estado, 1, 2, PAGINA, &[]);
    assert!(decisao.seguro, "{decisao:?}");
    assert_eq!(decisao.delta, 15.0);
}

#[test]
fn fundo_da_folha_inteira_nao_e_obstaculo() {
    // Desenho decorativo cobrindo a página atrás do texto
    // (Poemas real) não pode travar o empurrão.
    let estado = pilha_segura("Um\nDois\nTrês\nQuatro");
    let fundo = [Retangulo::new(0.0, 0.0, 595.0, 842.0)];
    assert_eq!(reflow::delta_empurra(&estado, 1, 4, PAGINA, &fundo), 30.0);
}

#[test]
fn pilha_centrada_com_tinta_encostando_empurra() {
    // Verso centrado: vizinho curto centrado, respiro de
    // um fio negativo pela caixa de tinta caligráfica.
    let mut estado = pilha_segura("Um\nDois\nTrês\nQuatro");
    for b in estado.blocos.iter_mut() {
        b.formato.alinhamento = Alinhamento::Centro;
        b.formato_original.alinhamento = Alinhamento::Centro;
    }
    estado.blocos[2].area = Retangulo::new(197.0, 142.0, 200.0, 36.0);
    estado.blocos[3].area = Retangulo::new(197.0, 190.0, 200.0, 36.0);
    let decisao = reflow::decidir_empurra(&estado, 1, 4, PAGINA, &[]);
    assert!(decisao.seguro, "{decisao:?}");
    assert_eq!(decisao.delta, 30.0);
}
