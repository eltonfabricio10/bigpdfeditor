//! Identidade ao clicar: fonte, cor e formatação do original
//! intactas. Nome humano da fonte (sem subset/estilo grudado),
//! herança do grupo certo na mesma altura e cópia sem edição
//! igual ao original; corrigir uma palavra não troca a fonte
//! nem a cor do bloco. Dados fictícios.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf, fonte_tela, pdf_copia};
use lopdf::{Dictionary, Document, Object, Stream};

#[test]
fn nome_da_fonte_humano_e_candidatas() {
    // Os nomes reais do Gabarito do Elton (subset PDFium).
    assert_eq!(
        fonte_tela::nome_exibicao("MPDFAA+DejaVuSansCondensed"),
        "DejaVu Sans Condensed"
    );
    assert_eq!(
        fonte_tela::nome_exibicao("MPDFAA+DejaVuSansCondensed-Bold"),
        "DejaVu Sans Condensed"
    );
    assert_eq!(
        fonte_tela::nome_exibicao("MPDFAA+DejaVuSansCondensed-BoldOblique"),
        "DejaVu Sans Condensed"
    );
    assert_eq!(fonte_tela::nome_exibicao("Helvetica-Bold"), "Helvetica");
    assert_eq!(fonte_tela::nome_exibicao("ABCDEF+Arial-BoldMT"), "Arial");
    assert_eq!(
        fonte_tela::familia_candidata("TimesNewRomanPS-ItalicMT"),
        "Times New Roman"
    );
    assert_eq!(fonte_tela::nome_exibicao("DejaVuSans"), "DejaVu Sans");
    // Idempotente: nome já humano continua o mesmo.
    assert_eq!(
        fonte_tela::nome_exibicao("DejaVu Sans Condensed"),
        "DejaVu Sans Condensed"
    );
    // Candidatas: nome inteiro, depois família sem largura.
    assert_eq!(
        fonte_tela::candidatas_sistema("MPDFAA+DejaVuSansCondensed-Bold"),
        vec![
            ("DejaVu Sans Condensed".to_string(), None),
            ("DejaVu Sans".to_string(), Some("Condensed")),
        ]
    );
    // Da lista do fontconfig, a específica — não a primeira.
    assert_eq!(
        fonte_tela::familia_preferida(
            "DejaVu Sans,DejaVu Sans Condensed",
            "MPDFAA+DejaVuSansCondensed-Bold"
        )
        .as_deref(),
        Some("DejaVu Sans Condensed")
    );
}

#[test]
fn mesma_fonte_escrita_por_geradores_diferentes_reconhece_igual() {
    // Defeito do Elton: dois arquivos escritos com a mesma
    // fonte, o editor reconhecia duas. Cada par abaixo é a
    // mesma família com o nome escrito por outro gerador.
    let pares: &[(&[&str], &str)] = &[
        (
            &[
                "ABCDEF+Arial-BoldMT",
                "Arial Bold",
                "Arial,Bold",
                "Arial_Bold",
                "Arial#20Bold",
                "ARIAL",
                "ArialMT",
                "Arial700",
            ],
            "Arial",
        ),
        (
            &[
                "Times-Roman",
                "TimesNewRomanPSMT",
                "Times New Roman",
                "ABCDEF+TimesNewRomanPS-BoldMT",
            ],
            "Times New Roman",
        ),
        (&["Courier", "CourierNewPSMT", "Courier New"], "Courier New"),
        (
            &[
                "RobotoCondensed-Bold",
                "Roboto-BoldCondensed",
                "Roboto Condensed Bold",
                "Roboto Condensed",
            ],
            "Roboto Condensed",
        ),
        (
            &["Calibri-Light", "Calibri Light", "CalibriLight", "Calibri"],
            "Calibri",
        ),
        (
            &["SegoeUI-Semibold", "Segoe UI Semibold", "SegoeUI"],
            "Segoe UI",
        ),
        (&["Inter-700", "Inter Bold", "Inter"], "Inter"),
        (
            &["HelveticaNeueLTStd-Roman", "Helvetica Neue"],
            "Helvetica Neue",
        ),
        (&["MicrosoftYaHei", "Microsoft YaHei"], "Microsoft YaHei"),
        (
            &["OpenSans-ExtraBold", "Open Sans", "OpenSans"],
            "Open Sans",
        ),
        (&["ABCDEF+GHIJKL+Arial", "Arial"], "Arial"),
    ];
    for (variantes, esperado) in pares {
        for variante in *variantes {
            assert_eq!(fonte_tela::nome_exibicao(variante), *esperado, "{variante}");
            // Idempotente: o nome mostrado, relido, é ele mesmo
            // (cópia reaberta reconhece a mesma fonte).
            assert_eq!(fonte_tela::nome_exibicao(esperado), *esperado);
            assert!(fonte_tela::mesma_familia(variante, esperado), "{variante}");
        }
    }
    // Distinta de verdade não funde: largura, desenho novo e
    // clone métrico com nome próprio continuam separados.
    for (a, b) in [
        ("Arial", "Arial Narrow"),
        ("Roboto", "Roboto Condensed"),
        ("Helvetica", "Helvetica Neue"),
        ("Arial", "Liberation Sans"),
        ("Calibri", "Carlito"),
        ("Open Sans", "Source Sans"),
    ] {
        assert!(!fonte_tela::mesma_familia(a, b), "{a} x {b}");
    }
    // Estilo também reconhece igual nos dois jeitos de escrever.
    use bigpdfeditor::fonte::inferir_estilo;
    assert!(inferir_estilo("Arial-BoldMT").1);
    assert!(inferir_estilo("Arial Bold").1);
    assert!(inferir_estilo("Inter-700").1);
    assert!(!inferir_estilo("Inter-400").1);
    assert!(inferir_estilo("SegoeUI-Semibold").1);
    assert_eq!(
        inferir_estilo("MicrosoftSansSerif").0,
        bigpdfeditor::modelo::Familia::SemSerifa
    );
    assert_eq!(
        inferir_estilo("Times-Roman").0,
        bigpdfeditor::modelo::Familia::ComSerifa
    );
}

#[test]
fn bloco_de_dois_arquivos_mesma_fonte_mostra_o_mesmo_nome() {
    // Pelo caminho do editor (trecho do PDFium -> bloco): o
    // nome que a lateral mostra é o mesmo nos dois arquivos.
    let bloco = |nome: &str| {
        bigpdfeditor::pdfium::Trecho {
            pagina: 0,
            indice_objeto: 0,
            texto: "Experiencia profissional".into(),
            fonte: bigpdfeditor::pdfium::FonteTrecho {
                nome: nome.into(),
                nome_completo: nome.into(),
                familia: String::new(),
                embutida: true,
                peso: 700,
                flags: 0,
            },
            tamanho: 12.0,
            cor: bigpdfeditor::pdfium::CorRgba {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            area: Retangulo::new(56.0, 56.0, 300.0, 14.0),
            invisivel: false,
            girado: false,
        }
        .bloco()
    };
    let um = bloco("Arial-BoldMT");
    let outro = bloco("Arial Bold");
    assert_eq!(um.fonte_original, outro.fonte_original);
    assert_eq!(um.fonte_original.as_deref(), Some("Arial"));
    assert_eq!(um.formato.negrito, outro.formato.negrito);
}

fn pdf_variado(caminho: &std::path::Path) {
    // Número branco à esquerda e texto preto à direita na
    // MESMA altura (tabela), mais parágrafo serifado colorido.
    let conteudo = "\
BT /F2 12 Tf 1 1 1 rg 56 760 Td (001) Tj ET
BT /F1 12 Tf 0 0 0 rg 120 760 Td (Biologia questao um) Tj ET
BT /F3 10.5 Tf 0.8 0.1 0.2 rg 56 700 Td (Serifada colorida para editar uma palavra aqui.) Tj ET
";
    let mut doc = Document::with_version("1.5");
    let bases = ["Helvetica", "Helvetica-Bold", "Times-Roman"];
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

fn linha(texto: &str, x: f64, y_baseline: f64, largura: f64, tamanho: f64) -> LinhaTexto {
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(x, 842.0 - y_baseline - tamanho * 0.85, largura, tamanho),
        tamanho: tamanho * 1.15,
    }
}

fn blocos_herdados(caminho: &std::path::Path) -> Vec<Bloco> {
    let linhas = vec![
        linha("001", 56.0, 760.0, 30.0, 12.0),
        linha("Biologia questao um", 120.0, 760.0, 160.0, 12.0),
        linha(
            "Serifada colorida para editar uma palavra aqui.",
            56.0,
            700.0,
            380.0,
            10.5,
        ),
    ];
    let mut blocos = deteccao::blocos(0, &linhas);
    deteccao_pdf::herdar_fontes(caminho, 0, &mut blocos);
    blocos
}

fn conteudo_e_fontes(caminho: &std::path::Path) -> (String, Vec<String>) {
    let doc = Document::load(caminho).unwrap();
    let mut conteudo = String::new();
    let mut fontes = Vec::new();
    for objeto in doc.objects.values() {
        match objeto {
            Object::Stream(fluxo) => {
                if let Ok(bytes) = fluxo.decompressed_content() {
                    conteudo.push_str(&String::from_utf8_lossy(&bytes));
                }
            }
            Object::Dictionary(dict) => {
                if let Ok(base) = dict.get(b"BaseFont").and_then(|o| o.as_name()) {
                    fontes.push(String::from_utf8_lossy(base).to_string());
                }
            }
            _ => {}
        }
    }
    fontes.sort();
    (conteudo, fontes)
}

#[test]
fn heranca_pega_o_grupo_certo_na_mesma_altura() {
    let pasta = std::env::temp_dir().join(format!("bigpdfeditor-ident-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    let caminho = pasta.join("variado.pdf");
    pdf_variado(&caminho);
    let blocos = blocos_herdados(&caminho);
    let numero = blocos.iter().find(|b| b.texto.contains("001")).unwrap();
    // Branco e negrito são do número, não do vizinho preto.
    assert!(numero.formato.negrito, "{numero:?}");
    assert!(numero.formato.cor.r > 0.99, "{numero:?}");
    assert_eq!(numero.fonte_original.as_deref(), Some("Helvetica"));
    let texto = blocos
        .iter()
        .find(|b| b.texto.contains("Biologia"))
        .unwrap();
    assert!(!texto.formato.negrito, "{texto:?}");
    assert!(texto.formato.cor.r < 0.01, "{texto:?}");
    for bloco in &blocos {
        assert!(!bloco.foi_editado(), "clicar marcou edição: {bloco:?}");
    }
}

#[test]
fn copia_sem_edicao_e_correcao_de_uma_palavra() {
    let pasta = std::env::temp_dir().join(format!("bigpdfeditor-ident2-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    let caminho = pasta.join("variado.pdf");
    pdf_variado(&caminho);
    let blocos = blocos_herdados(&caminho);

    // Clicou, não digitou, salvou: fontes e conteúdo iguais.
    let estado = Estado {
        blocos: blocos.clone(),
        ..Estado::default()
    };
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&caminho, &copia, &estado).unwrap();
    let (conteudo_orig, fontes_orig) = conteudo_e_fontes(&caminho);
    let (conteudo_copia, fontes_copia) = conteudo_e_fontes(&copia);
    assert_eq!(fontes_copia, fontes_orig, "fonte mudou sem edição");
    for trecho in ["001", "Biologia questao um", "Serifada colorida"] {
        assert!(conteudo_copia.contains(trecho), "sumiu {trecho}");
        assert!(conteudo_orig.contains(trecho));
    }

    // Corrigiu uma palavra do serifado: resto intacto, fonte
    // do bloco continua a original e a cor vai junto.
    let mut blocos = blocos;
    let serifado = blocos
        .iter_mut()
        .find(|b| b.texto.contains("Serifada"))
        .unwrap();
    serifado.texto = serifado.texto.replace("palavra", "palavrinha");
    let estado = Estado {
        blocos,
        ..Estado::default()
    };
    let copia2 = pasta.join("copia2.pdf");
    pdf_copia::salvar_copia(&caminho, &copia2, &estado).unwrap();
    let (conteudo2, fontes2) = conteudo_e_fontes(&copia2);
    // Texto redesenhado pode ir em hex no fluxo: decodifica
    // os <...> pra conferir a palavra de verdade.
    let decodificado: String = conteudo2
        .split('<')
        .filter_map(|parte| parte.split('>').next())
        .filter(|hex| {
            hex.len() > 8
                && hex.len().is_multiple_of(2)
                && hex.bytes().all(|b| b.is_ascii_hexdigit())
        })
        .filter_map(|hex| {
            (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
                .collect::<Option<Vec<u8>>>()
        })
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .collect();
    assert!(
        conteudo2.contains("palavrinha") || decodificado.contains("palavrinha"),
        "{conteudo2}"
    );
    assert!(conteudo2.contains("001"), "número sumiu: {conteudo2}");
    assert!(
        conteudo2.contains("Biologia questao um"),
        "vizinho mudou: {conteudo2}"
    );
    assert!(
        fontes2.iter().any(|f| f == "Times-Roman"),
        "fonte original do bloco trocou: {fontes2:?}"
    );
    // Cor original do serifado redesenhada (0.8 0.1 0.2 rg).
    assert!(
        conteudo2.contains("0.8") && conteudo2.contains("0.2"),
        "cor do bloco não foi pra cópia: {conteudo2}"
    );
}

#[test]
fn fonte_e_cor_persistem_entre_bt_et_e_q_restaura() {
    // Jeito PDFium (Gabarito real): Tf num BT/ET separado,
    // sombra cinza deslocada dentro de q/Q e o texto de
    // verdade depois, sem Tf nem cor novos.
    let pasta = std::env::temp_dir().join(format!("bigpdfeditor-ident3-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    let caminho = pasta.join("pdfium.pdf");
    let conteudo = "\
BT /F2 15 Tf ET
q 0 0 0 rg q 0.8 0.8 0.8 rg 1 0 0 1 0.75 -0.75 cm BT 226 711 Td (GABARITO) Tj ET Q BT 226 711 Td (GABARITO) Tj ET Q
";
    let mut doc = Document::with_version("1.5");
    let mut fonte = Dictionary::new();
    fonte.set("Type", Object::Name(b"Font".to_vec()));
    fonte.set("Subtype", Object::Name(b"Type1".to_vec()));
    fonte.set("BaseFont", Object::Name(b"Helvetica-Bold".to_vec()));
    fonte.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
    let fonte_id = doc.add_object(Object::Dictionary(fonte));
    let mut fontes = Dictionary::new();
    fontes.set("F2", Object::Reference(fonte_id));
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
    doc.save(&caminho).unwrap();

    let linhas = vec![linha("GABARITO", 226.0, 711.0, 120.0, 15.0)];
    let mut blocos = deteccao::blocos(0, &linhas);
    deteccao_pdf::herdar_fontes(&caminho, 0, &mut blocos);
    let bloco = &blocos[0];
    assert_eq!(
        bloco.fonte_original.as_deref(),
        Some("Helvetica"),
        "{bloco:?}"
    );
    assert!(bloco.formato.negrito, "{bloco:?}");
    assert!((bloco.formato.tamanho - 15.0).abs() < 0.01, "{bloco:?}");
    // Preto do texto de verdade, não o cinza da sombra.
    assert!(bloco.formato.cor.r < 0.01, "{bloco:?}");
    assert!(!bloco.foi_editado(), "{bloco:?}");
}

#[test]
fn painel_mostra_fonte_do_documento_nunca_substituta() {
    // Defeito do Elton (2026-12-26): painel mostrava o nome
    // da fonte substituta do sistema em vez do nome do
    // documento — "isso não pode". Lista do sistema começa
    // com uma substituta qualquer; ela nunca nasce
    // selecionada no lugar da fonte do documento.
    let lista: Vec<String> = ["C059", "DejaVu Sans", "Liberation Sans"]
        .iter()
        .map(|n| n.to_string())
        .collect();
    let selecao = |documento, vale, escolhido, generica| {
        fonte_tela::selecao_fonte_painel(documento, vale, escolhido, generica, &lista)
    };
    // Campo herdando Helvetica não embutida: topo ★ Helvetica,
    // selecionada — não a primeira do sistema.
    let campo = selecao(
        Some("Helvetica"),
        true,
        Some("Helvetica"),
        "Liberation Sans",
    );
    assert_eq!(campo.detectada.as_deref(), Some("Helvetica"));
    assert_eq!(campo.indice, 0);
    // Parágrafo Helvetica sem escolha: idem.
    let paragrafo = selecao(Some("Helvetica"), true, None, "Liberation Sans");
    assert_eq!(paragrafo.detectada.as_deref(), Some("Helvetica"));
    assert_eq!(paragrafo.indice, 0);
    // Prefixo de subset nunca aparece.
    let subset = selecao(Some("ABCDEF+Helvetica-Bold"), true, None, "Liberation Sans");
    assert_eq!(subset.detectada.as_deref(), Some("Helvetica"));
    assert_eq!(subset.indice, 0);
    // Trocar pelo painel: escolhida do sistema nasce
    // selecionada na lista, original continua no topo.
    let trocada = selecao(
        Some("Helvetica"),
        true,
        Some("DejaVu Sans"),
        "Liberation Sans",
    );
    assert_eq!(trocada.detectada.as_deref(), Some("Helvetica"));
    assert_eq!(trocada.indice, 2);
    // Documento que está no sistema: seleção casa o item da
    // lista (nome do documento), sem cair na substituta.
    let no_sistema = selecao(Some("DejaVu Sans"), true, None, "Liberation Sans");
    assert_eq!(no_sistema.indice, 2);
    // Sem documento nem escolha: genérica da família.
    let generica = selecao(None, false, None, "Liberation Sans");
    assert_eq!(generica.detectada, None);
    assert_eq!(generica.indice, 2);
    // Genérica também fora da lista: topo é ela, não a
    // primeira do sistema.
    let sem_generica =
        fonte_tela::selecao_fonte_painel(None, false, None, "Liberation Serif", &lista);
    assert_eq!(sem_generica.detectada.as_deref(), Some("Liberation Serif"));
    assert_eq!(sem_generica.indice, 0);
}
