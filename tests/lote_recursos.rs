//! Lote: recursos da lateral (campo/parágrafo/imagem/página),
//! identificação (Tamanho nomeado é UI) e fonte do PDF na tela.
//! Prova na cópia salva, dados fictícios.

use bigpdfeditor::fonte_tela::{self, FonteTela};
use bigpdfeditor::modelo::*;
use bigpdfeditor::{pdf_copia, pdf_teste};
use lopdf::{Dictionary, Document, Object, Stream};
use std::path::PathBuf;

fn pasta(nome: &str) -> PathBuf {
    let pasta =
        std::env::temp_dir().join(format!("bigpdfeditor-lote-{nome}-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

fn conteudo_pagina(doc: &Document, numero: u32) -> String {
    let paginas = doc.get_pages();
    let id = paginas[&numero];
    let mut texto = String::new();
    for fluxo in doc.get_page_contents(id) {
        if let Ok(obj) = doc.get_object(fluxo)
            && let Ok(stream) = obj.as_stream()
        {
            let bytes = stream
                .decompressed_content()
                .unwrap_or_else(|_| stream.content.clone());
            texto.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
    texto
}

fn bloco(pagina: usize, y: f64, texto: &str, formato: Formatacao) -> Bloco {
    Bloco {
        pagina,
        pagina_original: pagina,
        area: Retangulo::new(56.0, y, 483.0, formato.altura_linha_simples() * 2.0),
        texto_original: texto.to_string(),
        texto: texto.to_string(),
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

#[test]
fn campo_italico_sublinhado_e_centralizado_na_copia() {
    let pasta = pasta("campo");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let formato = Formatacao {
        italico: true,
        sublinhado: true,
        alinhamento: Alinhamento::Centro,
        tamanho: 12.0,
        ..Formatacao::default()
    };
    let estado = Estado {
        campos: vec![Campo {
            pagina: 0,
            pagina_original: 0,
            rotulo: "Nome".into(),
            area: Retangulo::new(56.0, 200.0, 300.0, 18.0),
            texto: "Maria".into(),
            texto_original: String::new(),
            formato,
            deslocamento: (0.0, 0.0),
            apagado: false,
            valor_no_fluxo: false,
        }],
        ..Estado::default()
    };
    let destino = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &destino, &estado).unwrap();
    let doc = Document::load(&destino).unwrap();
    let conteudo = conteudo_pagina(&doc, 1);
    // Centralizado: Td x bem maior que a margem do campo (56).
    let td_x: f64 = conteudo
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(3)
        .filter(|w| w[2] == "Td")
        .filter_map(|w| w[0].parse::<f64>().ok())
        .fold(0.0, f64::max);
    assert!(td_x > 150.0, "campo não centralizou: Td x={td_x}");
    // Sublinhado: linha desenhada (m/l/S) junto do texto.
    assert!(conteudo.contains(" S"), "sem sublinhado: {conteudo}");
}

#[test]
fn espacamento_e_recuo_empurram_e_saem_na_copia() {
    let pasta = pasta("paragrafo");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_com_tabela(&original).unwrap();
    let formato = Formatacao {
        tamanho: 12.0,
        cor: Cor::PRETO,
        espacamento_linhas: 2.0,
        recuo_primeira_linha: 35.43,
        ..Formatacao::default()
    };
    let mut b = bloco(
        0,
        108.0,
        "Primeira linha do paragrafo com recuo e espacamento duplo para empurrar o resto da pagina para baixo.",
        formato,
    );
    b.formato_original = Formatacao {
        tamanho: 12.0,
        cor: Cor::PRETO,
        ..Formatacao::default()
    };
    let estado = Estado {
        blocos: vec![b],
        ..Estado::default()
    };
    let destino = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &destino, &estado).unwrap();
    let doc = Document::load(&destino).unwrap();
    let conteudo = conteudo_pagina(&doc, 1);
    // Primeira linha recuada: x = 56 + 35,43 ≈ 91,4.
    assert!(
        conteudo.contains("91.43") || conteudo.contains("91.4"),
        "sem recuo na cópia"
    );
    // Espaçamento duplo: linhas a 30pt (12*1,25*2) uma da outra.
    let ys: Vec<f64> = conteudo
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(3)
        .filter(|w| w[2] == "Td")
        .filter_map(|w| w[1].parse().ok())
        .collect();
    assert!(ys.len() >= 2, "linhas redesenhadas: {ys:?}");
    let passo = (ys[0] - ys[1]).abs();
    assert!((passo - 30.0).abs() < 1.0, "passo entre linhas {passo}");
}

fn pdf_com_imagem(caminho: &std::path::Path) {
    // Página com imagem XObject 100x50 em (100,100) topo.
    let mut doc = Document::with_version("1.5");
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"XObject".to_vec()));
    dict.set("Subtype", Object::Name(b"Image".to_vec()));
    dict.set("Width", Object::Integer(2));
    dict.set("Height", Object::Integer(1));
    dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    dict.set("BitsPerComponent", Object::Integer(8));
    let imagem_id = doc.add_object(Object::Stream(Stream::new(
        dict,
        vec![255, 0, 0, 0, 0, 255],
    )));
    let conteudo = "q 100 0 0 50 100 692 cm /Im1 Do Q\nBT /F1 12 Tf 56 760 Td (Texto) Tj ET\n";
    let fluxo_id = doc.add_object(Object::Stream(Stream::new(
        Dictionary::new(),
        conteudo.as_bytes().to_vec(),
    )));
    let mut fonte = Dictionary::new();
    fonte.set("Type", Object::Name(b"Font".to_vec()));
    fonte.set("Subtype", Object::Name(b"Type1".to_vec()));
    fonte.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
    let fonte_id = doc.add_object(Object::Dictionary(fonte));
    let mut fontes = Dictionary::new();
    fontes.set("F1", Object::Reference(fonte_id));
    let mut xobjects = Dictionary::new();
    xobjects.set("Im1", Object::Reference(imagem_id));
    let mut recursos = Dictionary::new();
    recursos.set("Font", Object::Dictionary(fontes));
    recursos.set("XObject", Object::Dictionary(xobjects));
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

#[test]
fn imagem_colocada_girada_e_tamanho_cm_na_copia() {
    let pasta = pasta("imagem");
    let original = pasta.join("img.pdf");
    pdf_com_imagem(&original);
    // 5 cm x 2,5 cm girada 90°: caixa envolvente 2,5 x 5 cm.
    let largura_pt = 5.0 * 72.0 / 2.54;
    let altura_pt = 2.5 * 72.0 / 2.54;
    let estado = Estado {
        imagens: vec![Imagem {
            pagina: 0,
            area: Retangulo::new(200.0, 300.0, altura_pt, largura_pt),
            largura_px: 2,
            altura_px: 1,
            rgba: vec![255, 0, 0, 255, 0, 0, 255, 255].into(),
            original: None,
            cobrir_original: None,
            cobrir_pagina: None,
            substituir: false,
            apagada: false,
            rotacao: 90,
            brilho: 0.0,
            contraste: 0.0,
            saturacao: 1.0,
            preto_branco: false,
            transparencia: 0.0,
            corte: None,
            sombra: 0.0,
            sombra_distancia: 8.0,
            sombra_direcao: 45.0,
            sombra_suavidade: 0.0,
        }],
        ..Estado::default()
    };
    let destino = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &destino, &estado).unwrap();
    let doc = Document::load(&destino).unwrap();
    let conteudo = conteudo_pagina(&doc, 1);
    // Matriz de giro 90°: [0 -h w 0 x topo_pdf].
    assert!(
        conteudo.contains(&format!("0 -{:.2}", largura_pt)) || conteudo.contains("0 -141"),
        "sem matriz de giro: {conteudo}"
    );
}

#[test]
fn imagem_original_girada_pelo_objeto_sem_raster() {
    let pasta = pasta("imagem-original");
    let original = pasta.join("img.pdf");
    pdf_com_imagem(&original);
    let estado = Estado {
        imagens: vec![Imagem {
            pagina: 0,
            // Girada: caixa 50x100 no mesmo centro.
            area: Retangulo::new(125.0, 75.0, 50.0, 100.0),
            largura_px: 0,
            altura_px: 0,
            rgba: Vec::new().into(),
            original: Some(ImagemOriginal {
                pagina: 0,
                area: Retangulo::new(100.0, 100.0, 100.0, 50.0),
                recurso: "Im1".into(),
                ocorrencia: 0,
                cobertura_opaca: 1.0,
                ordem_desenho: usize::MAX,
            }),
            cobrir_original: None,
            cobrir_pagina: None,
            substituir: false,
            apagada: false,
            rotacao: 90,
            brilho: 0.0,
            contraste: 0.0,
            saturacao: 1.0,
            preto_branco: false,
            transparencia: 0.0,
            corte: None,
            sombra: 0.0,
            sombra_distancia: 8.0,
            sombra_direcao: 45.0,
            sombra_suavidade: 0.0,
        }],
        ..Estado::default()
    };
    let destino = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &destino, &estado).unwrap();
    let doc = Document::load(&destino).unwrap();
    let conteudo = conteudo_pagina(&doc, 1);
    assert!(conteudo.contains("/Im1 Do"), "objeto original sumiu");
    // Transformação com rotação (b/c não-zero) envolvendo o Do.
    let tem_giro = conteudo
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(7)
        .any(|w| {
            w[6] == "cm"
                && w[0].parse::<f64>().map(|v| v.abs() < 0.01).unwrap_or(false)
                && w[1].parse::<f64>().map(|v| v.abs() > 0.1).unwrap_or(false)
        });
    assert!(tem_giro, "sem giro no objeto: {conteudo}");
}

#[test]
fn paginas_girar_apagar_inserir_na_copia() {
    let pasta = pasta("paginas");
    let original = pasta.join("muitas.pdf");
    pdf_teste::criar_muitas_paginas(&original, 3).unwrap();

    // Girar página 1 (com campo preenchido acompanhando).
    let mut estado = Estado {
        campos: vec![Campo {
            pagina: 0,
            pagina_original: 0,
            rotulo: "Nome".into(),
            area: Retangulo::new(150.0, 110.0, 200.0, 18.0),
            texto: "Maria".into(),
            texto_original: String::new(),
            formato: Formatacao::default(),
            deslocamento: (0.0, 0.0),
            apagado: false,
            valor_no_fluxo: false,
        }],
        paginas: vec![
            PaginaDoc {
                origem: Some(0),
                rotacao: 90,
                largura: 842.0,
                altura: 595.0,
            },
            PaginaDoc::original(1, 595.0, 842.0),
            PaginaDoc::original(2, 595.0, 842.0),
        ],
        ..Estado::default()
    };
    // Campo girado junto (como a UI faz).
    estado.campos[0].area = girar_retangulo(estado.campos[0].area, 595.0, 842.0, 90);
    let destino = pasta.join("girada.pdf");
    pdf_copia::salvar_copia(&original, &destino, &estado).unwrap();
    let doc = Document::load(&destino).unwrap();
    assert_eq!(doc.get_pages().len(), 3);
    let pagina1 = doc
        .get_object(doc.get_pages()[&1])
        .unwrap()
        .as_dict()
        .unwrap();
    assert_eq!(
        pagina1.get(b"Rotate").unwrap().as_i64().unwrap(),
        90,
        "página não girou na cópia"
    );

    // Apagar a página 2 e inserir em branco depois da 1.
    let estado = Estado {
        paginas: vec![
            PaginaDoc::original(0, 595.0, 842.0),
            PaginaDoc::em_branco(595.0, 842.0),
            PaginaDoc::original(2, 595.0, 842.0),
        ],
        imagens: vec![Imagem {
            pagina: 1,
            area: Retangulo::new(100.0, 100.0, 80.0, 40.0),
            largura_px: 1,
            altura_px: 1,
            rgba: vec![0, 128, 0, 255].into(),
            original: None,
            cobrir_original: None,
            cobrir_pagina: None,
            substituir: false,
            apagada: false,
            rotacao: 0,
            brilho: 0.0,
            contraste: 0.0,
            saturacao: 1.0,
            preto_branco: false,
            transparencia: 0.0,
            corte: None,
            sombra: 0.0,
            sombra_distancia: 8.0,
            sombra_direcao: 45.0,
            sombra_suavidade: 0.0,
        }],
        ..Estado::default()
    };
    let destino = pasta.join("editada.pdf");
    pdf_copia::salvar_copia(&original, &destino, &estado).unwrap();
    let doc = Document::load(&destino).unwrap();
    assert_eq!(doc.get_pages().len(), 3, "apagar+inserir mantém 3");
    let conteudo_branca = conteudo_pagina(&doc, 2);
    assert!(
        conteudo_branca.contains("Do"),
        "imagem na página em branco sumiu: {conteudo_branca}"
    );
    // Página 3 continua sendo a original 3 (texto dela).
    let conteudo3 = conteudo_pagina(&doc, 3);
    assert!(
        conteudo3.contains("3 de 3") || conteudo3.contains("Página") || !conteudo3.is_empty(),
        "página final vazia"
    );
}

#[test]
fn duplicar_pagina_na_copia_com_edits_proprios() {
    let pasta = pasta("duplicar");
    let original = pasta.join("muitas.pdf");
    pdf_teste::criar_muitas_paginas(&original, 3).unwrap();

    // Estado como a UI deixa: duplicou a página 1 (origem 0 de
    // novo logo depois), campo clonado e depois mudado só na
    // cópia; página 3 original deslocada.
    let campo = |pagina: usize, texto: &str| Campo {
        pagina,
        pagina_original: pagina,
        rotulo: "Nome".into(),
        area: Retangulo::new(150.0, 110.0, 200.0, 18.0),
        texto: texto.into(),
        texto_original: String::new(),
        formato: Formatacao::default(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    };
    let mut estado = Estado {
        campos: vec![campo(0, "Original"), campo(2, "Terceira")],
        paginas: vec![
            PaginaDoc::original(0, 595.0, 842.0),
            PaginaDoc::original(1, 595.0, 842.0),
            PaginaDoc::original(2, 595.0, 842.0),
        ],
        ..Estado::default()
    };
    // Desloca quem vem depois (como a UI) e duplica.
    estado.campos[1].pagina = 3;
    assert!(estado.duplicar_pagina(0));
    assert_eq!(estado.paginas.len(), 4);
    assert_eq!(estado.paginas[1].origem, Some(0));
    // Campo clonado pra duplicada; muda só ele.
    let clonado = estado
        .campos
        .iter_mut()
        .find(|c| c.pagina == 1)
        .expect("campo clonado");
    assert_eq!(clonado.texto, "Original");
    clonado.texto = "Duplicada".into();

    let destino = pasta.join("duplicada.pdf");
    pdf_copia::salvar_copia(&original, &destino, &estado).unwrap();
    let doc = Document::load(&destino).unwrap();
    let paginas = doc.get_pages();
    assert_eq!(paginas.len(), 4, "duplicar soma uma página");
    // Objetos distintos: edição de uma não vaza pra outra.
    assert_ne!(paginas[&1], paginas[&2], "duplicada reusou o objeto");
    let c1 = conteudo_pagina(&doc, 1);
    let c2 = conteudo_pagina(&doc, 2);
    let c3 = conteudo_pagina(&doc, 3);
    let c4 = conteudo_pagina(&doc, 4);
    assert!(c1.contains("Nome"), "original perdeu conteúdo: {c1}");
    assert!(c2.contains("Nome"), "duplicada sem conteúdo: {c2}");
    assert_ne!(c1, c2, "edits das duas se misturaram");
    // Página 3 da cópia é a original 2; a 4, a original 3.
    assert_ne!(c3, c1);
    assert_ne!(c4, c3);
    // Original intocado.
    let doc_original = Document::load(&original).unwrap();
    assert_eq!(doc_original.get_pages().len(), 3);
}

#[test]
fn fonte_tela_prioridade_do_pdf() {
    // Embutida vence família exata do sistema; equivalente por último.
    assert_eq!(
        fonte_tela::escolher(
            Some("Liberation Serif".into()),
            Some(("DejaVu Serif".into(), true, false))
        ),
        FonteTela::Embutida {
            nome: "DejaVu Serif".into(),
            negrito_face: true,
            italico_face: false,
        }
    );
    assert_eq!(
        fonte_tela::escolher(Some("Liberation Serif".into()), None),
        FonteTela::SistemaExata("Liberation Serif".into())
    );
    assert_eq!(fonte_tela::escolher(None, None), FonteTela::Equivalente);
    // Fallback por caractere: lista exata + equivalente.
    let css = FonteTela::Embutida {
        nome: "DejaVu Serif".into(),
        negrito_face: true,
        italico_face: false,
    }
    .familias_css(Familia::ComSerifa);
    assert!(
        css.contains("DejaVu Serif") && css.contains("Liberation Serif"),
        "{css}"
    );
    // Nome real limpo e família candidata.
    assert_eq!(
        fonte_tela::nome_limpo("ABCDEF+Arial-BoldMT"),
        "Arial-BoldMT"
    );
    assert_eq!(
        fonte_tela::familia_candidata("TimesNewRomanPS-ItalicMT"),
        "Times New Roman"
    );
    assert!(fonte_tela::familia_exata("Arial", "Arial, Liberation Sans"));
    assert!(!fonte_tela::familia_exata("Arial", "Liberation Sans"));
}

#[test]
fn fonte_embutida_extraivel_e_restrita_nao() {
    let pasta = pasta("fonte-embutida");
    let original = pasta.join("embutida.pdf");
    pdf_teste::criar_com_fonte_embutida(&original).unwrap();
    let extraida = fonte_tela::extrair_embutida(
        &original,
        None,
        0,
        "F1",
        "Declaração com fonte embutida e acentuação: coração, açúcar,",
    );
    assert!(extraida.is_some(), "fonte embutida não extraiu");
    let extraida = extraida.unwrap();
    assert!(!extraida.bytes.is_empty());
    assert!(extraida.cobertura.contains(&'ç'));
    // Face já negrito: tela não pede de novo (sintético
    // sobrepunha o I); face regular + pedido continua.
    let face_bold = FonteTela::Embutida {
        nome: "X".into(),
        negrito_face: true,
        italico_face: true,
    };
    assert!(!face_bold.negrito_tela(true));
    assert!(!face_bold.italico_tela(true));
    let face_regular = FonteTela::Embutida {
        nome: "X".into(),
        negrito_face: false,
        italico_face: false,
    };
    assert!(face_regular.negrito_tela(true));
    assert!(face_regular.italico_tela(true));
    assert!(!face_regular.negrito_tela(false));
    // Subset sem uma letra do texto (I de EXPERIENCIA):
    // recusado inteiro, senão o I vira borrão no editor e
    // □ na prévia. Ω não está no subset da declaração.
    assert!(
        fonte_tela::extrair_embutida(
            &original,
            None,
            0,
            "F1",
            "Declaração com fonte embutida e acentuação: coração, açúcar, Ω",
        )
        .is_none(),
        "subset sem cobertura inteira foi aceito"
    );
    // Família única por conteúdo: subsets da mesma família
    // não colidem no fontconfig.
    let renomeada =
        bigpdfeditor::subset_fonte::renomear_familia(&extraida.bytes, "BPE0123456789abcdef")
            .expect("renomear família do subset");
    let utf16: Vec<u8> = "BPE0123456789abcdef"
        .encode_utf16()
        .flat_map(|u| u.to_be_bytes())
        .collect();
    assert!(
        renomeada.windows(utf16.len()).any(|j| j == utf16),
        "família única não entrou na tabela name"
    );
    assert!(
        bigpdfeditor::fonte_sistema::ler_fonte(renomeada, "x".into(), 0).is_some(),
        "fonte renomeada não parseia mais"
    );
}

#[test]
fn fonte_embutida_avanco_zerado_e_quebrada() {
    // Subset com avanço apagado (W/H/J somiam editando):
    // a fonte íntegra não acusa, a zerada acusa e a
    // extração pra tela recusa esse tipo de programa.
    let pasta = pasta("fonte-avanco");
    let original = pasta.join("embutida.pdf");
    pdf_teste::criar_com_fonte_embutida(&original).unwrap();
    let extraida = fonte_tela::extrair_embutida(
        &original,
        None,
        0,
        "F1",
        "Declaração com fonte embutida e acentuação: coração, açúcar,",
    )
    .unwrap();
    let integra =
        bigpdfeditor::fonte_sistema::ler_fonte(extraida.bytes.clone(), "x".into(), 0).unwrap();
    assert!(!integra.avanco_quebrado(), "fonte íntegra acusada");
    // Zera o avanço do glifo do 'o' no hmtx dos bytes.
    let mut bytes = extraida.bytes.clone();
    let u16be = |b: &[u8], p: usize| u16::from_be_bytes([b[p], b[p + 1]]) as usize;
    let u32be =
        |b: &[u8], p: usize| u32::from_be_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]) as usize;
    let total_tabelas = u16be(&bytes, 4);
    let mut hmtx = None;
    let mut hhea = None;
    for i in 0..total_tabelas {
        let rec = 12 + i * 16;
        let tag = &bytes[rec..rec + 4];
        if tag == b"hmtx" {
            hmtx = Some(u32be(&bytes, rec + 8));
        }
        if tag == b"hhea" {
            hhea = Some(u32be(&bytes, rec + 8));
        }
    }
    let (hmtx, hhea) = (hmtx.unwrap(), hhea.unwrap());
    let metricas = u16be(&bytes, hhea + 34);
    let gid = integra.glifo('o').unwrap() as usize;
    assert!(gid < metricas, "glifo fora das métricas do teste");
    bytes[hmtx + gid * 4] = 0;
    bytes[hmtx + gid * 4 + 1] = 0;
    let quebrada = bigpdfeditor::fonte_sistema::ler_fonte(bytes, "x".into(), 0).unwrap();
    assert!(quebrada.avanco_quebrado(), "avanço zerado não acusado");
}

#[test]
fn geometria_guarda_e_saneia() {
    use bigpdfeditor::config::{Config, geometria_saneada};
    let config = Config {
        janela_largura: 1280,
        janela_altura: 900,
        janela_maximizada: true,
        painel_largura: 300,
        ..Config::default()
    };
    let lida = Config::de_texto(&config.para_texto());
    assert_eq!(lida.janela_largura, 1280);
    assert_eq!(lida.janela_altura, 900);
    assert!(lida.janela_maximizada);
    assert_eq!(lida.painel_largura, 280);
    // Absurdo/corrompido cai no padrão (0), sem crash.
    let ruim = Config::de_texto(
        "janela_largura=NaN\njanela_altura=-50\npainel_largura=99999\njanela_maximizada=talvez\n",
    );
    assert_eq!(ruim.janela_largura, 0);
    assert_eq!(ruim.janela_altura, 0);
    // Painel absurdo também cai no teto de abertura.
    assert_eq!(ruim.painel_largura, 280);
    assert!(!ruim.janela_maximizada);
    assert_eq!(geometria_saneada("inf", 640, 7680), 0);
    assert_eq!(geometria_saneada("1100", 640, 7680), 1100);
    // Config antiga envenenada larga não abre larga: teto
    // de abertura 280, padrão 260 sem config.
    assert_eq!(
        Config::de_texto("painel_largura=360\n").painel_abertura(),
        280
    );
    assert_eq!(
        Config::de_texto("painel_largura=640\n").painel_abertura(),
        280
    );
    assert_eq!(Config::default().painel_abertura(), 260);
    // Abertura sempre entre 260 e 280, nem estreita demais.
    assert_eq!(
        Config::de_texto("painel_largura=240\n").painel_abertura(),
        260
    );
    assert_eq!(
        Config::de_texto("painel_largura=270\n").painel_abertura(),
        270
    );
}

#[test]
fn editor_nao_aumenta_ao_clicar() {
    use bigpdfeditor::reflow::altura_editor;
    for tamanho in [10.5, 11.0, 14.0, 18.0] {
        let formato = Formatacao {
            tamanho,
            ..Formatacao::default()
        };
        // Bloco original de 3 linhas com entrelinha apertada.
        let altura_original = tamanho * 1.15 * 3.0;
        let texto = "Paragrafo de teste com texto suficiente para ocupar varias linhas na largura da folha inteira do documento.";
        let abre = altura_editor(texto, 483.0, &formato, altura_original, false);
        assert_eq!(
            abre, altura_original,
            "editor cresceu ao clicar ({tamanho}pt)"
        );
        // Editado com muito mais texto cresce de verdade.
        let longo = texto.repeat(6);
        let cresce = altura_editor(&longo, 483.0, &formato, altura_original, true);
        assert!(cresce > altura_original);
    }
}

#[test]
fn quebra_em_bloco_vazio_cresce_caixa_sem_empurrar() {
    use bigpdfeditor::reflow;
    let formato = Formatacao {
        tamanho: 12.0,
        ..Formatacao::default()
    };
    // Bloco de 3 linhas explícitas, área da tinta apertada
    // (36pt): estimar linhas pela área dava 2 e uma quebra
    // nova empurrava o vizinho por duas alturas de linha.
    let mut bloco = Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 100.0, 400.0, 36.0),
        texto_original: "um\ndois\ntrês".into(),
        texto: "um\ndois\ntrês\n".into(),
        formato: formato.clone(),
        formato_original: formato.clone(),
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
    // Uma quebra a mais sem vizinho abaixo: nada empurra,
    // caixa cresce.
    assert_eq!(
        reflow::delta_empurra(
            &Estado {
                blocos: vec![bloco.clone()],
                ..Estado::default()
            },
            0,
            4,
            (595.0, 842.0),
            &[]
        ),
        0.0
    );
    // Caixa do editor cresce uma altura de linha: 36 + 15.
    assert_eq!(reflow::altura_editor_bloco(&bloco), 51.0);
    // Vazio editando: quebras até as 3 linhas originais
    // não empurram; a 4ª linha empurra só o excesso.
    bloco.texto = "\n\n".into();
    assert_eq!(reflow::excesso_quebras_vazio(&bloco), 0.0);
    assert_eq!(reflow::altura_editor_bloco(&bloco), 36.0);
    bloco.texto = "\n\n\n".into();
    assert_eq!(reflow::excesso_quebras_vazio(&bloco), 0.0);
    assert_eq!(reflow::altura_editor_bloco(&bloco), 51.0);
    // Fechou vazio: vizinho continua onde estava.
    assert_eq!(
        reflow::delta_empurra(
            &Estado {
                blocos: vec![bloco.clone()],
                ..Estado::default()
            },
            0,
            4,
            (595.0, 842.0),
            &[]
        ),
        0.0
    );
}

#[test]
fn lista_numerada_mantem_linhas_e_negritos() {
    use bigpdfeditor::deteccao;
    use bigpdfeditor::deteccao_pdf;
    let pasta = pasta("lista");
    let original = pasta.join("lista.pdf");
    pdf_teste::criar_lista_negrito(&original).unwrap();
    // Linhas como o Poppler entrega (uma por item).
    let itens = [
        "1. Quando ouvir Nossa Senhora, junte as mãos.",
        "2. Quando ouvir auxílio, abra as mãos como quem pede ajuda.",
        "3. Quando ouvir Mãe, leve a mão ao peito.",
        "4. Quando ouvir proteção, abrace os ombros com suavidade.",
        "5. Quando ouvir rezar, abaixe a cabeça por um instante.",
    ];
    let linhas: Vec<LinhaTexto> = itens
        .iter()
        .enumerate()
        .map(|(i, texto)| LinhaTexto {
            texto: texto.to_string(),
            area: Retangulo::new(56.0, 120.0 + i as f64 * 18.0 - 10.0, 400.0, 14.0),
            tamanho: 12.0,
        })
        .collect();
    let mut blocos = deteccao::blocos(0, &linhas);
    let _ = deteccao_pdf::detectar_completo(
        &original,
        None,
        0,
        &linhas,
        595.0,
        Formatacao::default(),
        &mut blocos,
    );
    // Regra do bloco (2026-12-26): cada item numerado é
    // um bloco próprio, sem fundir com o vizinho.
    let itens_blocos: Vec<_> = blocos
        .iter()
        .filter(|b| {
            b.texto
                .trim_start()
                .starts_with(|c: char| c.is_ascii_digit())
        })
        .collect();
    assert_eq!(itens_blocos.len(), 5, "itens: {blocos:?}");
    assert!(
        itens_blocos
            .iter()
            .flat_map(|b| b.trechos.iter())
            .filter(|t| t.negrito)
            .count()
            >= 5,
        "negritos perdidos: {blocos:?}"
    );
    let bloco = itens_blocos[0];
    // Corrigir uma palavra mantém linhas e negritos na cópia.
    let mut estado = Estado::default();
    let mut editado = bloco.clone();
    editado.texto = editado.texto.replace("junte", "una");
    estado.blocos.push(editado);
    let destino = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &destino, &estado).unwrap();
    let doc = Document::load(&destino).unwrap();
    let conteudo = conteudo_pagina(&doc, 1);
    assert!(!conteudo.is_empty());
    // Linha redesenhada na cópia: Td presente.
    let mut ys: Vec<i64> = conteudo
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(3)
        .filter(|w| w[2] == "Td")
        .filter_map(|w| w[1].parse::<f64>().ok())
        .map(|y| y.round() as i64)
        .collect();
    ys.sort_unstable();
    ys.dedup();
    assert!(!ys.is_empty(), "linhas na cópia: {ys:?}");
}

/// Duas listas com hífen e recuo na mesma página (fotos
/// registradas): uma era reconhecida linha a linha e a outra como
/// bloco todo, achatando o recuo dos itens pra margem do
/// cabeçalho ao clicar. As duas têm que reconhecer igual:
/// cada item no bloco dele, no x dele, alinhado à esquerda.
#[test]
fn lista_hifen_recuo_reconhece_linha_a_linha() {
    use bigpdfeditor::deteccao;
    let linha = |texto: &str, x: f64, y: f64, largura: f64| LinhaTexto {
        texto: texto.to_string(),
        area: Retangulo::new(x, y, largura, 11.0),
        tamanho: 12.0,
    };
    let linhas = vec![
        // Linha larga da página: é o contexto que fazia a
        // largura do item mais longo decidir o agrupamento.
        linha(
            "Texto corrido ocupando a largura toda da folha",
            56.0,
            40.0,
            483.0,
        ),
        linha("- Manutenção de computadores em geral:", 56.0, 100.0, 212.0),
        linha("- Substituição de peça", 76.0, 118.0, 115.0),
        linha("- Formatação", 76.0, 136.0, 62.0),
        linha("- Instalação de programas", 76.0, 154.0, 135.0),
        linha("- Identificação de problemas", 76.0, 172.0, 150.0),
        linha("- Instalação de sistemas em redes:", 56.0, 220.0, 190.0),
        linha("- Crimpagem de cabo", 76.0, 238.0, 105.0),
        linha(
            "- Configurações de compartilhamento de arquivos e impressora",
            76.0,
            256.0,
            330.0,
        ),
        linha("- Configurações de roteadores", 76.0, 274.0, 165.0),
    ];
    let blocos = deteccao::blocos(0, &linhas);
    let itens: Vec<&Bloco> = blocos
        .iter()
        .filter(|b| b.texto.starts_with("- "))
        .collect();
    assert_eq!(itens.len(), 9, "blocos: {blocos:?}");
    for item in &itens {
        assert!(
            !item.texto.contains('\n'),
            "item juntou com vizinho: {:?}",
            item.texto
        );
        assert_eq!(item.formato.alinhamento, Alinhamento::Esquerda);
        assert_eq!(item.formato.recuo_primeira_linha, 0.0);
    }
    // Cabeçalhos na margem, itens no recuo — nenhum achatado.
    let xs: Vec<f64> = itens.iter().map(|b| b.area.x).collect();
    assert_eq!(
        xs,
        vec![56.0, 76.0, 76.0, 76.0, 76.0, 56.0, 76.0, 76.0, 76.0]
    );
}

#[test]
fn ajustes_corte_sombra_na_copia() {
    let pasta = pasta("ajustes");
    let original = pasta.join("img.pdf");
    pdf_com_imagem(&original);
    let mut imagem = Imagem {
        pagina: 0,
        area: Retangulo::new(200.0, 300.0, 100.0, 50.0),
        largura_px: 4,
        altura_px: 2,
        rgba: (0..8)
            .flat_map(|_| [200u8, 100, 50, 255])
            .collect::<Vec<_>>()
            .into(),
        original: None,
        cobrir_original: None,
        cobrir_pagina: None,
        substituir: false,
        apagada: false,
        rotacao: 0,
        brilho: 0.1,
        contraste: 0.2,
        saturacao: 0.5,
        preto_branco: true,
        transparencia: 0.25,
        corte: Some(Retangulo::new(0.25, 0.0, 0.5, 1.0)),
        sombra: 0.6,
        sombra_distancia: 8.0,
        sombra_direcao: 45.0,
        sombra_suavidade: 0.0,
    };
    let (w, h, pixels) = imagem.pixels_ajustados();
    assert_eq!((w, h), (2, 2), "corte metade da largura");
    assert_eq!(pixels[0], pixels[1]);
    assert_eq!(pixels[1], pixels[2], "preto e branco");
    assert!(pixels[3] < 220, "transparência no alfa: {}", pixels[3]);
    imagem.area = Retangulo::new(200.0, 300.0, 50.0, 50.0);
    let estado = Estado {
        imagens: vec![imagem],
        ..Estado::default()
    };
    let destino = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &destino, &estado).unwrap();
    let doc = Document::load(&destino).unwrap();
    let conteudo = conteudo_pagina(&doc, 1);
    assert!(conteudo.contains("Do"), "imagem ajustada sumiu");
    assert!(conteudo.contains(" re"), "sombra não desenhada: {conteudo}");
}

#[test]
fn alinhamento_na_folha_e_margens() {
    let margens = Margens::default(); // 2 cm
    let area = Retangulo::new(10.0, 10.0, 100.0, 50.0);
    let pagina = (595.0, 842.0);
    assert_eq!(alinhar_na_folha(area, pagina, margens, 0).x, 247.5);
    assert_eq!(alinhar_na_folha(area, pagina, margens, 1).y, 396.0);
    assert_eq!(
        alinhar_na_folha(area, pagina, margens, 2).x,
        margens.esquerda
    );
    assert!(
        (alinhar_na_folha(area, pagina, margens, 3).direita() - (595.0 - margens.direita)).abs()
            < 0.01
    );
    assert_eq!(alinhar_na_folha(area, pagina, margens, 4).y, margens.cima);
    assert!(
        (alinhar_na_folha(area, pagina, margens, 5).baixo() - (842.0 - margens.baixo)).abs() < 0.01
    );
}

#[test]
fn lateral_lado_e_oculto_na_config() {
    use bigpdfeditor::config::Config;
    let mut config = Config::default();
    assert!(!config.painel_esquerda && !config.painel_oculto);
    config.painel_esquerda = true;
    config.painel_oculto = true;
    config.painel_largura = 320;
    let lida = Config::de_texto(&config.para_texto());
    assert!(lida.painel_esquerda && lida.painel_oculto);
    assert_eq!(lida.painel_largura, 280);
}

#[test]
fn caixinhas_todas_na_mesma_linha() {
    use bigpdfeditor::deteccao::campos_e_caixinhas;
    // "( ) Sim ( ) Não" numa linha só: as duas marcam, não só
    // a primeira (defeito relatado em uso).
    let texto = "( ) Sim    ( ) Não";
    let linha = LinhaTexto {
        texto: texto.to_string(),
        area: Retangulo::new(56.0, 100.0, 150.0, 14.0),
        tamanho: 12.0,
    };
    let (_, caixinhas) = campos_e_caixinhas(0, &[linha], 595.0, Formatacao::default());
    assert_eq!(caixinhas.len(), 2, "{caixinhas:?}");
    assert_eq!(caixinhas[0].rotulo, "Sim");
    assert_eq!(caixinhas[1].rotulo, "Não");
    assert!(caixinhas[1].area.x > caixinhas[0].area.direita());
    // Rótulo antes da caixinha também detecta.
    let linha = LinhaTexto {
        texto: "Aceita? ( ) Sim".to_string(),
        area: Retangulo::new(56.0, 100.0, 120.0, 14.0),
        tamanho: 12.0,
    };
    let (_, caixinhas) = campos_e_caixinhas(0, &[linha], 595.0, Formatacao::default());
    assert_eq!(caixinhas.len(), 1, "{caixinhas:?}");
    assert_eq!(caixinhas[0].rotulo, "Sim");
    // Parêntese de frase não vira caixinha.
    let linha = LinhaTexto {
        texto: "Veja o anexo (pagina 2) depois".to_string(),
        area: Retangulo::new(56.0, 100.0, 200.0, 14.0),
        tamanho: 12.0,
    };
    let (_, caixinhas) = campos_e_caixinhas(0, &[linha], 595.0, Formatacao::default());
    assert!(caixinhas.is_empty(), "{caixinhas:?}");
}

#[test]
fn caixinha_parenteses_x_no_vao() {
    use bigpdfeditor::deteccao::campos_e_caixinhas;
    for texto in ["( ) Sim", "[ ] Não", "(  ) Talvez"] {
        let linha = LinhaTexto {
            texto: texto.to_string(),
            area: Retangulo::new(56.0, 100.0, texto.len() as f64 * 6.0, 14.0),
            tamanho: 12.0,
        };
        let (_, caixinhas) = campos_e_caixinhas(0, &[linha], 595.0, Formatacao::default());
        assert_eq!(caixinhas.len(), 1, "{texto}");
        let area = caixinhas[0].area;
        // Dentro do vão: depois do abre, antes do fecha
        // (fecha termina por volta de x=56+11).
        assert!(area.x > 57.0, "{texto}: x={}", area.x);
        assert!(area.direita() < 72.0, "{texto}: direita={}", area.direita());
        // X bem visível (relato: estava minúsculo) mas dentro
        // do vão (depois estourou nos colchetes): altura quase
        // a da letra (12pt), largura presa ao vão.
        assert!(
            area.largura >= 5.0 && area.altura >= 10.0,
            "{texto}: {area:?}"
        );
        // Centrado na altura da letra, não no pé da linha.
        assert!((area.y + area.altura / 2.0 - 106.0).abs() < 1.0, "{area:?}");
    }
    // Cópia: X desenhado dentro da área da caixinha.
    let pasta = pasta("caixinha");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let mut estado = Estado::default();
    estado.caixinhas.push(Caixinha {
        pagina: 0,
        rotulo: "Sim".to_string(),
        area: Retangulo::new(60.0, 100.0, 6.0, 6.0),
        marcada: true,
        texto: String::new(),
        largura_vao: 0.0,
        marcada_original: false,
        texto_original: String::new(),
    });
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let doc = Document::load(&copia).unwrap();
    let conteudo = conteudo_pagina(&doc, 1);
    // X grande e proporcional (relato: pequeno/espremido):
    // área 60..66, traço 60.5..65.5, centrado.
    assert!(conteudo.contains("60.5"), "X fora do centro: {conteudo}");
    assert!(conteudo.contains("65.49"), "X fora do centro: {conteudo}");
}

#[test]
fn rotulo_depois_da_caixinha_e_editavel() {
    // "[x] Hidráulica": clicar no rótulo abre editar; a
    // caixinha continua só marcando.
    for (texto, esperado) in [
        ("[ ] Elétrica [ ] Hidráulica [ ] Informática", 3),
        ("( ) Sim ( ) Não", 2),
        ("[x] Hidráulica", 1),
    ] {
        let linha = LinhaTexto {
            texto: texto.to_string(),
            area: Retangulo::new(56.0, 100.0, texto.len() as f64 * 6.0, 14.0),
            tamanho: 12.0,
        };
        let blocos = bigpdfeditor::deteccao::blocos(0, &[linha]);
        assert_eq!(blocos.len(), esperado, "{texto}: {blocos:?}");
        assert!(
            blocos
                .iter()
                .all(|b| !b.texto.contains(['[', ']', '(', ')'])),
            "{texto}: {blocos:?}"
        );
        // Áreas depois da caixinha, em ordem, sem sobrepor a marca.
        assert!(blocos[0].area.x > 56.0, "{texto}: {blocos:?}");
        for par in blocos.windows(2) {
            assert!(par[1].area.x > par[0].area.direita(), "{texto}: {blocos:?}");
        }
    }
    let linha = LinhaTexto {
        texto: "[x] Hidráulica".to_string(),
        area: Retangulo::new(56.0, 100.0, 90.0, 14.0),
        tamanho: 12.0,
    };
    let blocos = bigpdfeditor::deteccao::blocos(0, &[linha]);
    assert_eq!(blocos[0].texto, "Hidráulica");
}

#[test]
fn campo_apagado_sem_fantasma_e_largura_inteira() {
    // Underscore: campo cobre o vão inteiro medido.
    let pasta = pasta("apagado");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let mut estado = Estado::default();
    estado.campos.push(Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: "Nome".into(),
        area: Retangulo::new(150.0, 118.0, 389.0, 18.0),
        texto: String::new(),
        texto_original: "Valor Antigo".into(),
        formato: Formatacao::default(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    });
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let doc = Document::load(&copia).unwrap();
    let conteudo = conteudo_pagina(&doc, 1);
    // Cobertura branca sobre a área inteira do campo.
    assert!(conteudo.contains("391"), "sem cobertura: {conteudo}");
    assert!(!conteudo.contains("Valor Antigo"));
}

#[test]
fn campo_excluido_inteiro_sem_fantasma_na_copia() {
    // Excluir campo (não só o preenchimento): mesmo sem
    // valor original, a cópia cobre a área — linha/widget
    // não ressuscitam como fantasma preenchível.
    let pasta = pasta("campo-excluido");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let mut campo = Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: "Nome".into(),
        area: Retangulo::new(150.0, 118.0, 389.0, 18.0),
        texto: "Fulano".into(),
        texto_original: String::new(),
        formato: Formatacao::default(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    };
    campo.excluir_campo();
    let estado = Estado {
        campos: vec![campo],
        ..Estado::default()
    };
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let doc = Document::load(&copia).unwrap();
    let conteudo = conteudo_pagina(&doc, 1);
    assert!(conteudo.contains("391"), "sem cobertura: {conteudo}");
    assert!(!conteudo.contains("Fulano"));
}

#[test]
fn fonte_do_sistema_escolhida_pelo_nome_embute_na_copia() {
    use bigpdfeditor::fonte_sistema;
    // Nome que não existe não vira outra fonte em silêncio.
    assert!(fonte_sistema::localizar_por_nome("Fonte Que Nao Existe XYZ", false, false).is_none());
    let nome = ["DejaVu Serif", "Liberation Serif", "Nimbus Roman"]
        .into_iter()
        .find(|nome| fonte_sistema::localizar_por_nome(nome, false, false).is_some())
        .expect("alguma fonte serifada do sistema");
    let pasta = pasta("fonte-nome");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let formato = Formatacao {
        familia: Familia::ComSerifa,
        nome_fonte: Some(nome.to_string()),
        tamanho: 12.0,
        ..Formatacao::default()
    };
    let estado = Estado {
        campos: vec![Campo {
            pagina: 0,
            pagina_original: 0,
            rotulo: "Nome".into(),
            area: Retangulo::new(56.0, 200.0, 300.0, 18.0),
            texto: "Maria".into(),
            texto_original: String::new(),
            formato,
            deslocamento: (0.0, 0.0),
            apagado: false,
            valor_no_fluxo: false,
        }],
        ..Estado::default()
    };
    let destino = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &destino, &estado).unwrap();
    let doc = Document::load(&destino).unwrap();
    // A cópia embute a fonte escolhida pelo nome (subset dela),
    // não a padrão do PDF nem a genérica equivalente.
    let esperado = nome.replace(' ', "");
    let achou = doc.objects.values().any(|obj| {
        obj.as_dict()
            .ok()
            .and_then(|d| d.get(b"BaseFont").ok())
            .and_then(|o| o.as_name().ok())
            .map(|n| String::from_utf8_lossy(n).contains(&esperado))
            .unwrap_or(false)
    });
    assert!(achou, "BaseFont com {esperado} na cópia");
}

/// Roundtrip da fonte escolhida: bloco editado com fonte do
/// sistema pelo nome + negrito, cópia salva e reaberta tem que
/// reconhecer a mesma fonte, com o negrito ligado. Antes o
/// salvamento gravava `BIGPDF+DejaVuSerif` sem o estilo e a
/// reabertura mostrava ★ `DejaVuSerif` duplicando a lista,
/// com os toggles desligados.
#[test]
fn fonte_escolhida_em_negrito_reabre_reconhecida() {
    use bigpdfeditor::{fonte_sistema, pdfium};
    let nome = ["DejaVu Serif", "Liberation Serif"]
        .into_iter()
        .find(|nome| fonte_sistema::localizar_por_nome(nome, true, false).is_some())
        .expect("alguma fonte serifada do sistema com negrito");
    // Estilo que a família não tem instalado não embute a
    // regular calado: ou devolve o itálico de verdade, ou nada.
    if let Some(fonte) = fonte_sistema::localizar_por_nome(nome, false, true) {
        assert!(fonte.italico() && !fonte.negrito(), "{nome} itálico");
    }
    let pasta = pasta("fonte-negrito");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let formato = Formatacao {
        familia: Familia::ComSerifa,
        nome_fonte: Some(nome.to_string()),
        tamanho: 12.0,
        negrito: true,
        ..Formatacao::default()
    };
    let mut editado = bloco(0, 380.0, "Fonte escolhida em negrito", formato);
    editado.texto_original = "Declaração".into();
    editado.formato_original = Formatacao::default();
    let estado = Estado {
        blocos: vec![editado],
        ..Estado::default()
    };
    let destino = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &destino, &estado).unwrap();

    // O nome no PDF carrega o estilo.
    let esperado = format!("BIGPDF+{}-Bold", nome.replace(' ', ""));
    let bases = |caminho: &std::path::Path| -> Vec<String> {
        let doc = Document::load(caminho).unwrap();
        doc.objects
            .values()
            .filter_map(|obj| {
                obj.as_dict()
                    .ok()
                    .and_then(|d| d.get(b"BaseFont").ok())
                    .and_then(|o| o.as_name().ok())
                    .map(|n| String::from_utf8_lossy(n).to_string())
            })
            .collect()
    };
    assert!(
        bases(&destino).contains(&esperado),
        "BaseFont {esperado} na cópia: {:?}",
        bases(&destino)
    );
    // Itálico e negrito+itálico ganham o sufixo deles também.
    for (negrito, italico, sufixo) in [(false, true, "-Italic"), (true, true, "-BoldItalic")] {
        if fonte_sistema::localizar_por_nome("Liberation Serif", negrito, italico).is_none() {
            continue;
        }
        let estado = Estado {
            campos: vec![Campo {
                pagina: 0,
                pagina_original: 0,
                rotulo: "Nome".into(),
                area: Retangulo::new(56.0, 200.0, 300.0, 18.0),
                texto: "Maria".into(),
                texto_original: String::new(),
                formato: Formatacao {
                    familia: Familia::ComSerifa,
                    nome_fonte: Some("Liberation Serif".into()),
                    tamanho: 12.0,
                    negrito,
                    italico,
                    ..Formatacao::default()
                },
                deslocamento: (0.0, 0.0),
                apagado: false,
                valor_no_fluxo: false,
            }],
            ..Estado::default()
        };
        let copia = pasta.join(format!("copia{sufixo}.pdf"));
        pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
        let esperado = format!("BIGPDF+LiberationSerif{sufixo}");
        assert!(
            bases(&copia).contains(&esperado),
            "BaseFont {esperado} na cópia: {:?}",
            bases(&copia)
        );
    }

    if !pdfium::disponivel() {
        eprintln!("pulando reabertura: libpdfium.so não encontrada");
        return;
    }
    let documento = pdfium::Documento::abrir(&destino, None).unwrap();
    let trechos = documento.trechos(0).unwrap();
    let trecho = trechos
        .iter()
        .find(|t| t.texto.contains("Fonte escolhida"))
        .expect("bloco editado na cópia reaberta");
    assert_eq!(trecho.fonte.nome_completo, esperado);
    assert_eq!(trecho.fonte.nome, format!("{}-Bold", nome.replace(' ', "")));
    assert_eq!(trecho.fonte.familia, nome);
    assert!(trecho.fonte.peso >= 600, "peso: {}", trecho.fonte.peso);
    assert_eq!(trecho.bloco().fonte_original.as_deref(), Some(nome));

    let mut blocos = vec![bloco(
        0,
        trecho.area.y,
        &trecho.texto,
        Formatacao::default(),
    )];
    blocos[0].area = trecho.area;
    pdfium::aplicar_fonte_real(&mut blocos, &trechos);
    assert_eq!(blocos[0].fonte_original.as_deref(), Some(nome));
    assert!(blocos[0].formato.negrito, "negrito reconhecido ao reabrir");
    assert!(!blocos[0].formato.italico);
    assert_eq!(blocos[0].formato.nome_fonte, None);
}

#[test]
fn fonte_e_tamanho_padrao_nao_sobrevivem_na_configuracao() {
    use bigpdfeditor::config::Config;
    let mut config = Config::default();
    // Fonte/tamanho padrão saíram: é sempre o do PDF. Chave
    // velha na config é ignorada, sem quebrar a leitura.
    config.formato_padrao.nome_fonte = Some("DejaVu Serif".to_string());
    let relida = Config::de_texto(&format!(
        "{}fonte_nome=DejaVu Serif\ntamanho=18\n",
        config.para_texto()
    ));
    assert_eq!(relida.formato_padrao.nome_fonte, None);
}

#[test]
fn formas_na_copia_e_duplicar() {
    let pasta = pasta("formas");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let mut estado = Estado::default();
    for (tipo, y) in [
        (TipoForma::Retangulo, 100.0),
        (TipoForma::Elipse, 220.0),
        (TipoForma::Triangulo, 340.0),
        (TipoForma::Linha, 460.0),
        (TipoForma::Seta, 520.0),
    ] {
        let mut forma = Forma::nova(0, tipo, (200.0, y));
        forma.preenchimento = Some(Cor {
            r: 1.0,
            g: 0.8,
            b: 0.0,
        });
        estado.formas.push(forma);
    }
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let doc = Document::load(&copia).unwrap();
    let conteudo = conteudo_pagina(&doc, 1);
    assert!(conteudo.contains(" re"), "retângulo: {conteudo}");
    assert!(conteudo.contains(" c"), "elipse bezier");
    assert!(conteudo.contains(" B"), "preenchimento+borda");
    assert!(conteudo.contains("0.8"), "cor preenchimento");
    // Duplicar página clona as formas pra cópia.
    estado.paginas = vec![PaginaDoc::original(0, 595.0, 842.0)];
    assert!(estado.duplicar_pagina(0));
    assert_eq!(estado.formas.iter().filter(|f| f.pagina == 1).count(), 5);
    let copia2 = pasta.join("copia2.pdf");
    pdf_copia::salvar_copia(&original, &copia2, &estado).unwrap();
    let doc2 = Document::load(&copia2).unwrap();
    assert_eq!(doc2.get_pages().len(), 2);
    assert!(conteudo_pagina(&doc2, 2).contains(" re"));
}

#[test]
fn linha_do_documento_e_caixa_texto_na_copia() {
    let pasta = pasta("linha-caixa");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();

    // Linha da assinatura (y=563) detectada como caminho.
    let detectados =
        bigpdfeditor::deteccao_pdf::detectar(&original, 0, &[], 595.0, Formatacao::default());
    let caminho = detectados
        .caminhos
        .iter()
        .find(|c| (c.area.y - 563.0).abs() < 2.0)
        .expect("linha da assinatura detectada");
    let mut area = caminho.area;
    area.y -= 4.0;
    area.altura = 8.0;
    let mut forma = Forma::do_documento(
        0,
        area,
        caminho.cor_borda,
        caminho.espessura,
        OriginalForma {
            pagina: caminho.pagina,
            ocorrencia: caminho.ocorrencia,
            area,
            cor_borda: caminho.cor_borda,
            espessura: caminho.espessura,
            segmentos: caminho.segmentos.clone(),
        },
    );
    assert!(!forma.original_mexida(), "só selecionar não mexe");
    // Move 60pt pra baixo e pinta de vermelho.
    forma.area.y += 60.0;
    forma.cor_borda = Cor {
        r: 1.0,
        g: 0.0,
        b: 0.0,
    };
    assert!(forma.original_mexida());

    let mut estado = Estado::default();
    estado.formas.push(forma);
    // Caixa de texto nova por cima da declaração.
    let mut caixa = Bloco::caixa_texto(0, (300.0, 430.0), Formatacao::default());
    caixa.texto = "Caixa nova".into();
    assert!(caixa.eh_inserido());
    estado.blocos.push(caixa);

    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let doc = Document::load(&copia).unwrap();
    let conteudo = conteudo_pagina(&doc, 1);
    // Linha no lugar novo (y 623 -> 219 no PDF), sem a velha
    // (563 -> 279) duplicada, e com a cor nova.
    assert!(conteudo.contains("219"), "linha movida: {conteudo}");
    assert!(
        !conteudo.contains("279"),
        "linha original duplicada: {conteudo}"
    );
    assert!(conteudo.contains("1.0 0.0 0.0 RG"), "cor nova: {conteudo}");
    // Texto embaixo da caixa continua; caixa saiu na cópia.
    assert!(conteudo.contains("Declaro"), "texto sob a caixa sumiu");
    assert!(
        conteudo.contains("4361697861206E6F7661"),
        "caixa de texto na cópia: {conteudo}"
    );

    // Apagar a linha: some da cópia, resto fica.
    estado.formas[0].apagada = true;
    let copia2 = pasta.join("copia2.pdf");
    pdf_copia::salvar_copia(&original, &copia2, &estado).unwrap();
    let doc2 = Document::load(&copia2).unwrap();
    let conteudo2 = conteudo_pagina(&doc2, 1);
    assert!(!conteudo2.contains("219"), "linha apagada voltou");
    assert!(!conteudo2.contains("279"), "linha original voltou");
    assert!(conteudo2.contains("Assinatura"), "resto da página sumiu");
}

#[test]
fn cache_fonte_tela_e_por_subset_nao_so_pelo_nome() {
    // Dois subsets da mesma família no mesmo documento: a
    // chave pelo nome reusava o subset de outro bloco (sem
    // o I) e EXPERIENCIA virava borrão/□ mesmo com cobertura
    // inteira na extração.
    let a = fonte_tela::chave_cache("Arial-Bold", Some("F1"), 0, "CURSO EXTRACURRICULAR:");
    let b = fonte_tela::chave_cache("Arial-Bold", Some("F2"), 0, "EXPERIENCIA PROFISSIONAL:");
    let c = fonte_tela::chave_cache("Arial-Bold", Some("F1"), 0, "EXPERIENCIA PROFISSIONAL:");
    assert_ne!(a, b);
    assert_ne!(a, c);
    assert_eq!(
        a,
        fonte_tela::chave_cache("Arial-Bold", Some("F1"), 0, "CURSO EXTRACURRICULAR:")
    );
}

#[test]
fn glifo_vazio_no_cmap_nao_e_desenhavel() {
    // cmap cobre, mas o contorno do glifo está vazio (loca
    // início = fim): fora do PDF vira □. Não pode contar
    // como cobertura da fonte embutida.
    let pasta = pasta("fonte-glifo-vazio");
    let original = pasta.join("embutida.pdf");
    pdf_teste::criar_com_fonte_embutida(&original).unwrap();
    let extraida = fonte_tela::extrair_embutida(
        &original,
        None,
        0,
        "F1",
        "Declaração com fonte embutida e acentuação: coração, açúcar,",
    )
    .unwrap();
    let integra =
        bigpdfeditor::fonte_sistema::ler_fonte(extraida.bytes.clone(), "x".into(), 0).unwrap();
    assert!(integra.glifo_desenhavel('o'), "glifo íntegro recusado");
    let gid = integra.glifo('o').unwrap() as usize;
    let mut bytes = extraida.bytes.clone();
    let u16be = |b: &[u8], p: usize| u16::from_be_bytes([b[p], b[p + 1]]) as usize;
    let u32be =
        |b: &[u8], p: usize| u32::from_be_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]) as usize;
    let total_tabelas = u16be(&bytes, 4);
    let (mut loca, mut head) = (None, None);
    for i in 0..total_tabelas {
        let registro = 12 + i * 16;
        let tag = &bytes[registro..registro + 4];
        if tag == b"loca" {
            loca = Some(u32be(&bytes, registro + 8));
        }
        if tag == b"head" {
            head = Some(u32be(&bytes, registro + 8));
        }
    }
    let (loca, head) = (loca.unwrap(), head.unwrap());
    let formato_longo = i16::from_be_bytes([bytes[head + 50], bytes[head + 51]]) != 0;
    if formato_longo {
        let inicio = u32be(&bytes, loca + gid * 4);
        bytes[loca + (gid + 1) * 4..loca + (gid + 1) * 4 + 4]
            .copy_from_slice(&(inicio as u32).to_be_bytes());
    } else {
        let inicio = u16be(&bytes, loca + gid * 2);
        bytes[loca + (gid + 1) * 2..loca + (gid + 1) * 2 + 2]
            .copy_from_slice(&(inicio as u16).to_be_bytes());
    }
    let vazia = bigpdfeditor::fonte_sistema::ler_fonte(bytes, "x".into(), 0).unwrap();
    assert!(vazia.glifo('o').is_some(), "cmap devia continuar cobrindo");
    assert!(
        !vazia.glifo_desenhavel('o'),
        "glifo vazio aceito como desenhável"
    );
}
