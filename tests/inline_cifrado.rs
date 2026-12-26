//! Itens 3 (imagem inline pelo objeto) e 5 (PDF cifrado: salvar
//! cópia recifrada/sem senha explícita) — tudo fictício, gerado
//! aqui. A conferência cruzada é o Poppler (`pdfinfo`/`pdftotext`
//! com senha), quando presente: é ele quem exibe o PDF no app.

use bigpdfeditor::cifrado::{
    self, AlgoritmoCifra, ErroCifrado, EscolhaProtecao, NovaProtecao, NovoAlgoritmo, Permissoes,
    ProtecaoAplicada,
};
use bigpdfeditor::idioma::Idioma;
use bigpdfeditor::modelo::*;
use bigpdfeditor::pdf_copia::{self, ErroSalvar, OpcoesSalvar};
use bigpdfeditor::{conteudo, imagem_inline, pdf_teste};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

fn pasta(nome: &str) -> PathBuf {
    static CONTADOR: AtomicUsize = AtomicUsize::new(0);
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-inline-cifrado-{}-{}-{}",
        std::process::id(),
        nome,
        CONTADOR.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

fn real(v: f64) -> Object {
    Object::Real(v)
}

/// Documento mínimo de uma página com o conteúdo dado.
fn documento_com_conteudo(conteudo: Vec<u8>, comprimir: bool) -> Document {
    let mut doc = Document::with_version("1.5");
    let mut fonte = Dictionary::new();
    fonte.set("Type", Object::Name(b"Font".to_vec()));
    fonte.set("Subtype", Object::Name(b"Type1".to_vec()));
    fonte.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
    fonte.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
    let fonte_id = doc.add_object(Object::Dictionary(fonte));
    let mut fluxo = Stream::new(Dictionary::new(), conteudo);
    if comprimir {
        let _ = fluxo.compress();
    }
    let fluxo_id = doc.add_object(Object::Stream(fluxo));
    let mut fontes = Dictionary::new();
    fontes.set("F1", Object::Reference(fonte_id));
    let mut recursos = Dictionary::new();
    recursos.set("Font", Object::Dictionary(fontes));
    let pages_id = doc.new_object_id();
    let mut pagina = Dictionary::new();
    pagina.set("Type", Object::Name(b"Page".to_vec()));
    pagina.set("Parent", Object::Reference(pages_id));
    pagina.set(
        "MediaBox",
        Object::Array(vec![real(0.0), real(0.0), real(595.0), real(842.0)]),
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
    doc
}

fn salvar_doc(doc: &mut Document, caminho: &Path) {
    doc.save(caminho).unwrap();
}

/// Pixels RGB 16×16 fictícios e a versão Flate deles.
fn pixels_e_flate() -> (Vec<u8>, Vec<u8>) {
    let mut pixels = Vec::new();
    for y in 0..16u8 {
        for x in 0..16u8 {
            pixels.extend_from_slice(&[x * 16, y * 16, 128]);
        }
    }
    let mut fluxo = Stream::new(Dictionary::new(), pixels.clone());
    fluxo.compress().unwrap();
    assert!(fluxo.content.len() < pixels.len());
    (pixels, fluxo.content)
}

/// Conteúdo com texto + imagem inline RGB 16×16 em (100,100,50,50).
fn conteudo_inline(dados: &[u8]) -> Vec<u8> {
    let mut conteudo = Vec::new();
    conteudo.extend_from_slice(
        b"BT /F1 12 Tf 56 760 Td (Ficha ficticia) Tj ET\nq 50 0 0 50 100 692 cm\n",
    );
    conteudo.extend_from_slice(
        format!(
            "BI /W 16 /H 16 /BPC 8 /CS /RGB /F /Fl /L {} ID ",
            dados.len()
        )
        .as_bytes(),
    );
    conteudo.extend_from_slice(dados);
    conteudo.extend_from_slice(b" EI Q\n");
    conteudo
}

fn imagens(doc: &Document) -> Vec<ImagemOriginal> {
    conteudo::imagens_da_pagina(doc, doc.get_pages()[&1], 0)
}

/// Stream do XObject de imagem da página (o primeiro recurso).
fn xobject_imagem(doc: &Document, recurso: &str) -> Stream {
    let pagina_id = doc.get_pages()[&1];
    let recursos = conteudo::recursos_pagina(doc, pagina_id);
    let xobjects = conteudo::dicionario(doc, recursos.get(b"XObject").unwrap());
    match conteudo::resolver(doc, xobjects.get(recurso.as_bytes()).unwrap()) {
        Object::Stream(fluxo) => fluxo.clone(),
        outro => panic!("recurso {recurso} não é stream: {outro:?}"),
    }
}

fn conteudo_decodificado(doc: &Document) -> Vec<u8> {
    doc.get_page_content(doc.get_pages()[&1])
}

// ---------------------------------------------------------------------
// Inline: parse
// ---------------------------------------------------------------------

#[test]
fn inline_expande_dicionario_abreviado() {
    let (_, dados) = pixels_e_flate();
    let mut fluxo = Vec::new();
    fluxo.extend_from_slice(
        format!(
            "q 50 0 0 50 100 692 cm BI /W 16 /H 16 /BPC 8 /CS /RGB /F /Fl /DP << /Predictor 1 >> /I true /L {} ID ",
            dados.len()
        )
        .as_bytes(),
    );
    fluxo.extend_from_slice(&dados);
    fluxo.extend_from_slice(b" EI Q");
    let extracao = imagem_inline::extrair(&fluxo, &HashSet::new()).unwrap();
    assert_eq!(extracao.imagens.len(), 1);
    let (nome, imagem) = &extracao.imagens[0];
    assert_eq!(nome, "BPEINLINE0");
    assert_eq!(imagem.largura_px(), Some(16));
    assert_eq!(imagem.altura_px(), Some(16));
    assert_eq!(imagem.filtros(), vec!["FlateDecode".to_string()]);
    assert_eq!(
        imagem.dicionario.get(b"ColorSpace").unwrap(),
        &Object::Name(b"DeviceRGB".to_vec())
    );
    assert_eq!(
        imagem.dicionario.get(b"BitsPerComponent").unwrap(),
        &Object::Integer(8)
    );
    assert_eq!(
        imagem.dicionario.get(b"Interpolate").unwrap(),
        &Object::Boolean(true)
    );
    // /L não vai pro XObject; dados byte a byte.
    assert!(imagem.dicionario.get(b"L").is_err());
    assert_eq!(&*imagem.dados, dados.as_slice());
    let texto = String::from_utf8_lossy(&extracao.conteudo);
    assert!(texto.contains("/BPEINLINE0 Do"), "{texto}");
    assert!(!texto.contains("BI"), "{texto}");
    // Nome ocupado não colide.
    let ocupados: HashSet<String> = ["BPEINLINE0".to_string()].into_iter().collect();
    let extracao = imagem_inline::extrair(&fluxo, &ocupados).unwrap();
    assert_eq!(extracao.imagens[0].0, "BPEINLINE1");
}

#[test]
fn inline_cores_e_filtros_abreviados() {
    // Indexed com tabela, máscara e filtros em array.
    let casos: Vec<(&[u8], &[u8], &str)> = vec![
        (
            b"BI /W 1 /H 1 /CS /G /BPC 8 ID \x7f EI",
            b"\x7f",
            "DeviceGray",
        ),
        (
            b"BI /W 1 /H 1 /CS /CMYK /BPC 8 ID \x01\x02\x03\x04 EI",
            b"\x01\x02\x03\x04",
            "DeviceCMYK",
        ),
        (
            b"BI /W 2 /H 1 /CS [/I /RGB 1 <ff000000ff00>] /BPC 8 ID \x00\x01 EI",
            b"\x00\x01",
            "Indexed",
        ),
        (b"BI /W 8 /H 1 /IM true /D [1 0] ID \xaa EI", b"\xaa", ""),
    ];
    for (fluxo, dados_esperados, cor) in casos {
        let extracao = imagem_inline::extrair(fluxo, &HashSet::new()).unwrap();
        let imagem = &extracao.imagens[0].1;
        assert_eq!(&*imagem.dados, dados_esperados, "{fluxo:?}");
        if cor == "Indexed" {
            match imagem.dicionario.get(b"ColorSpace").unwrap() {
                Object::Array(itens) => {
                    assert_eq!(itens[0], Object::Name(b"Indexed".to_vec()));
                    assert_eq!(itens[1], Object::Name(b"DeviceRGB".to_vec()));
                }
                outro => panic!("ColorSpace inesperado: {outro:?}"),
            }
        } else if !cor.is_empty() {
            assert_eq!(
                imagem.dicionario.get(b"ColorSpace").unwrap(),
                &Object::Name(cor.as_bytes().to_vec())
            );
        } else {
            assert_eq!(
                imagem.dicionario.get(b"ImageMask").unwrap(),
                &Object::Boolean(true)
            );
            assert!(imagem.dicionario.get(b"Decode").is_ok());
        }
    }
    // Filtros abreviados em array expandem um a um.
    let fluxo = b"BI /W 1 /H 1 /CS /G /F [/A85 /Fl] ID z~> EI";
    let extracao = imagem_inline::extrair(fluxo, &HashSet::new()).unwrap();
    assert_eq!(
        extracao.imagens[0].1.filtros(),
        vec!["ASCII85Decode".to_string(), "FlateDecode".to_string()]
    );
}

#[test]
fn inline_dados_com_ei_dentro_nao_quebram() {
    // Sem filtro, tamanho exato: os dados SÃO " EI ".
    let fluxo = b"q 40 0 0 10 100 700 cm BI /W 4 /H 1 /BPC 8 /CS /G ID  EI  EI Q BT /F1 12 Tf (depois) Tj ET";
    let extracao = imagem_inline::extrair(fluxo, &HashSet::new()).unwrap();
    assert_eq!(&*extracao.imagens[0].1.dados, b" EI ");
    assert!(String::from_utf8_lossy(&extracao.conteudo).contains("(depois)"));

    // Com /L, idem, mesmo com EI e binário dentro.
    let dados: &[u8] = b"\x00 EI \xff\xfe EI \x01";
    let mut fluxo = format!("BI /W 3 /H 3 /CS /RGB /BPC 8 /L {} ID ", dados.len()).into_bytes();
    fluxo.extend_from_slice(dados);
    fluxo.extend_from_slice(b" EI");
    let extracao = imagem_inline::extrair(&fluxo, &HashSet::new()).unwrap();
    assert_eq!(&*extracao.imagens[0].1.dados, dados);

    // RunLength com " EI " dentro: valida decodificando.
    // Literal de 6 bytes: " EI x" + fim (128).
    let dados_rl: &[u8] = &[5, b' ', b'E', b'I', b' ', b'x', 128];
    let mut fluxo = b"BI /W 6 /H 1 /CS /G /BPC 8 /F /RL ID ".to_vec();
    fluxo.extend_from_slice(dados_rl);
    fluxo.extend_from_slice(b" EI Q");
    let extracao = imagem_inline::extrair(&fluxo, &HashSet::new()).unwrap();
    assert_eq!(&*extracao.imagens[0].1.dados, dados_rl);
    assert_eq!(extracao.imagens[0].1.filtros(), vec!["RunLengthDecode"]);

    // DCT (JPEG fictício) com " EI " dentro: fim é o FFD9.
    let dados_jpeg: &[u8] = b"\xff\xd8\xff\xe0 EI \x10\x20 EI \xff\xd9";
    let mut fluxo = b"BI /W 8 /H 8 /CS /RGB /BPC 8 /F /DCT ID ".to_vec();
    fluxo.extend_from_slice(dados_jpeg);
    fluxo.extend_from_slice(b" EI Q");
    let extracao = imagem_inline::extrair(&fluxo, &HashSet::new()).unwrap();
    assert_eq!(&*extracao.imagens[0].1.dados, dados_jpeg);

    // ASCIIHex termina no '>', ASCII85 no '~>'.
    let extracao =
        imagem_inline::extrair(b"BI /W 2 /H 1 /CS /G /F /AHx ID 00ff> EI", &HashSet::new())
            .unwrap();
    assert_eq!(&*extracao.imagens[0].1.dados, b"00ff>");
    let extracao =
        imagem_inline::extrair(b"BI /W 4 /H 1 /CS /G /F /A85 ID z~> EI", &HashSet::new()).unwrap();
    assert_eq!(&*extracao.imagens[0].1.dados, b"z~>");
}

#[test]
fn inline_bi_dentro_de_texto_nao_confunde() {
    let fluxo = b"BT /F1 12 Tf (veja BI ID EI aqui) Tj <4249> Tj ET % BI ID EI comentario\nq 10 0 0 10 0 0 cm BI /W 1 /H 1 /CS /G ID \x2a EI Q";
    let extracao = imagem_inline::extrair(fluxo, &HashSet::new()).unwrap();
    assert_eq!(extracao.imagens.len(), 1);
    assert_eq!(&*extracao.imagens[0].1.dados, b"\x2a");
    let texto = String::from_utf8_lossy(&extracao.conteudo);
    assert!(texto.contains("(veja BI ID EI aqui)"), "{texto}");
}

#[test]
fn inline_malformada_erro_tipado() {
    assert!(imagem_inline::extrair(b"BI /W 1 /H 1 /CS /G ID \x00\x01", &HashSet::new()).is_err());
    assert!(imagem_inline::extrair(b"BI /W 1 sem-id", &HashSet::new()).is_err());
    assert!(imagem_inline::extrair(b"BI 42 ID x EI", &HashSet::new()).is_err());
}

// ---------------------------------------------------------------------
// Inline: salvar pelo objeto
// ---------------------------------------------------------------------

fn estado_imagem(original: ImagemOriginal, area: Retangulo) -> Estado {
    Estado {
        imagens: vec![Imagem {
            pagina: 0,
            area,
            largura_px: 0,
            altura_px: 0,
            rgba: std::sync::Arc::from([] as [u8; 0]),
            original: Some(original),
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
    }
}

#[test]
fn inline_mover_preserva_bytes_e_filtro() {
    let pasta = pasta("inline-mover");
    let original = pasta.join("original.pdf");
    let copia = pasta.join("copia.pdf");
    let (_, dados) = pixels_e_flate();
    let mut doc = documento_com_conteudo(conteudo_inline(&dados), true);
    salvar_doc(&mut doc, &original);

    let doc = cifrado::carregar_documento(&original).unwrap();
    let detectadas = imagens(&doc);
    assert_eq!(detectadas.len(), 1, "inline tem que ser detectada");
    let detectada = detectadas[0].clone();
    assert_eq!(detectada.recurso, "BPEINLINE0");
    assert!(
        (detectada.area.x - 100.0).abs() < 1.0,
        "{:?}",
        detectada.area
    );
    assert!(
        (detectada.area.y - 100.0).abs() < 1.0,
        "{:?}",
        detectada.area
    );
    assert!((detectada.area.largura - 50.0).abs() < 1.0);
    assert!((detectada.area.altura - 50.0).abs() < 1.0);

    let estado = estado_imagem(detectada, Retangulo::new(200.0, 200.0, 80.0, 80.0));
    let relatorio = pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    assert_eq!(relatorio.imagens_originais, 1);

    let copia_doc = cifrado::carregar_documento(&copia).unwrap();
    let movidas = imagens(&copia_doc);
    assert_eq!(movidas.len(), 1);
    assert!(
        (movidas[0].area.x - 200.0).abs() < 1.0,
        "{:?}",
        movidas[0].area
    );
    assert!(
        (movidas[0].area.y - 200.0).abs() < 1.0,
        "{:?}",
        movidas[0].area
    );
    assert!((movidas[0].area.largura - 80.0).abs() < 1.0);
    assert!((movidas[0].area.altura - 80.0).abs() < 1.0);
    let xobject = xobject_imagem(&copia_doc, &movidas[0].recurso);
    assert_eq!(xobject.content, dados, "bytes idênticos, sem raster");
    assert_eq!(
        xobject.dict.get(b"Filter").unwrap(),
        &Object::Name(b"FlateDecode".to_vec())
    );
    assert_eq!(xobject.dict.get(b"Width").unwrap(), &Object::Integer(16));
    assert_eq!(
        xobject.dict.get(b"ColorSpace").unwrap(),
        &Object::Name(b"DeviceRGB".to_vec())
    );
    assert!(
        conteudo_decodificado(&copia_doc)
            .windows(8)
            .any(|j| j == b"Ficha fi")
    );
}

#[test]
fn inline_apagar_some_e_substituir_troca() {
    let pasta = pasta("inline-apagar");
    let original = pasta.join("original.pdf");
    let (_, dados) = pixels_e_flate();
    let mut doc = documento_com_conteudo(conteudo_inline(&dados), true);
    salvar_doc(&mut doc, &original);
    let detectada = imagens(&cifrado::carregar_documento(&original).unwrap())[0].clone();

    // Apagar: some a invocação e os bytes não são materializados.
    let copia = pasta.join("apagada.pdf");
    let mut estado = estado_imagem(detectada.clone(), detectada.area);
    estado.imagens[0].apagada = true;
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let copia_doc = cifrado::carregar_documento(&copia).unwrap();
    assert!(imagens(&copia_doc).is_empty());
    let bruto = std::fs::read(&copia).unwrap();
    assert!(
        !bruto.windows(dados.len()).any(|j| j == dados.as_slice()),
        "bytes da inline apagada não podem ficar órfãos no arquivo"
    );
    assert!(
        conteudo_decodificado(&copia_doc)
            .windows(8)
            .any(|j| j == b"Ficha fi")
    );

    // Substituir pelos pixels novos, no mesmo lugar.
    let copia = pasta.join("substituida.pdf");
    let mut estado = estado_imagem(detectada.clone(), detectada.area);
    estado.imagens[0].substituir = true;
    estado.imagens[0].largura_px = 1;
    estado.imagens[0].altura_px = 1;
    estado.imagens[0].rgba = std::sync::Arc::from([255u8, 0, 0, 255]);
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let copia_doc = cifrado::carregar_documento(&copia).unwrap();
    let novas = imagens(&copia_doc);
    assert_eq!(novas.len(), 1);
    assert!((novas[0].area.x - 100.0).abs() < 1.0);
    let xobject = xobject_imagem(&copia_doc, &novas[0].recurso);
    assert_eq!(xobject.dict.get(b"Width").unwrap(), &Object::Integer(1));
    let bruto = std::fs::read(&copia).unwrap();
    assert!(!bruto.windows(dados.len()).any(|j| j == dados.as_slice()));
}

#[test]
fn inline_fica_com_bloco_editado_e_overlay_preserva() {
    let pasta = pasta("inline-desce");
    let original = pasta.join("original.pdf");
    let (_, dados) = pixels_e_flate();
    // Parágrafo em y=100 (topo) e inline em y=200.
    let mut conteudo = Vec::new();
    conteudo.extend_from_slice(
        b"BT /F1 11 Tf 56 731 Td (Paragrafo curto ficticio.) Tj ET\nq 50 0 0 50 100 592 cm\n",
    );
    conteudo.extend_from_slice(
        format!(
            "BI /W 16 /H 16 /BPC 8 /CS /RGB /F /Fl /L {} ID ",
            dados.len()
        )
        .as_bytes(),
    );
    conteudo.extend_from_slice(&dados);
    conteudo.extend_from_slice(b" EI Q\n");
    let mut doc = documento_com_conteudo(conteudo, false);
    salvar_doc(&mut doc, &original);

    // Só preencher (overlay): fluxo original intacto, BI continua lá.
    let copia = pasta.join("preenchida.pdf");
    let estado = Estado {
        campos: vec![Campo {
            pagina: 0,
            pagina_original: 0,
            rotulo: "Nome:".to_string(),
            area: Retangulo::new(150.0, 300.0, 300.0, 14.0),
            texto: "Fulano de Tal".to_string(),
            texto_original: String::new(),
            formato: Formatacao::default(),
            deslocamento: (0.0, 0.0),
            apagado: false,
            valor_no_fluxo: false,
        }],
        ..Estado::default()
    };
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let bruto = std::fs::read(&copia).unwrap();
    assert!(
        bruto.windows(2).any(|j| j == b"BI"),
        "overlay não mexe no fluxo"
    );
    assert!(bruto.windows(dados.len()).any(|j| j == dados.as_slice()));

    // Editar o parágrafo pra crescer: a inline fica onde
    // estava — imagem no caminho é terreno duvidoso e o
    // empurrão condicional não mexe nela, pelo objeto.
    let copia = pasta.join("editada.pdf");
    let formato = Formatacao {
        tamanho: 11.0,
        ..Formatacao::default()
    };
    let estado = Estado {
        blocos: vec![Bloco {
            pagina: 0,
            pagina_original: 0,
            area: Retangulo::new(56.0, 100.0, 483.0, 14.0),
            texto_original: "Paragrafo curto ficticio.".to_string(),
            texto: "Paragrafo bem mais longo que o original, com texto suficiente \
                    pra quebrar em varias linhas dentro da margem da folha ficticia, \
                    empurrando o que vem abaixo dele para baixo na copia salva."
                .to_string(),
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
        }],
        ..Estado::default()
    };
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let copia_doc = cifrado::carregar_documento(&copia).unwrap();
    let descidas = imagens(&copia_doc);
    assert_eq!(descidas.len(), 1);
    assert!(
        (descidas[0].area.y - 200.0).abs() < 3.0,
        "inline mexeu: {:?}",
        descidas[0].area
    );
    let xobject = xobject_imagem(&copia_doc, &descidas[0].recurso);
    assert_eq!(xobject.content, dados);
}

// ---------------------------------------------------------------------
// Cifrado
// ---------------------------------------------------------------------

fn ficha_cifrada(
    pasta: &Path,
    nome: &str,
    algoritmo: NovoAlgoritmo,
    permissoes: Permissoes,
    usuario: &str,
    dono: &str,
    criptografa_metadados: bool,
) -> PathBuf {
    let base = pasta.join(format!("{nome}-base.pdf"));
    pdf_teste::criar_ficha(&base).unwrap();
    let mut doc = cifrado::carregar_documento(&base).unwrap();
    // Título fictício no Info e metadados XML, pra conferir string
    // cifrada e EncryptMetadata.
    let mut info = Dictionary::new();
    info.set(
        "Title",
        Object::String(
            pdf_copia::codificar("Ficha fictícia"),
            StringFormat::Literal,
        ),
    );
    let info_id = doc.add_object(Object::Dictionary(info));
    doc.trailer.set("Info", Object::Reference(info_id));
    let mut meta_dict = Dictionary::new();
    meta_dict.set("Type", Object::Name(b"Metadata".to_vec()));
    meta_dict.set("Subtype", Object::Name(b"XML".to_vec()));
    let meta_id = doc.add_object(Object::Stream(Stream::new(
        meta_dict,
        b"<x:xmpmeta>metadado ficticio</x:xmpmeta>".to_vec(),
    )));
    let catalogo_id = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
    doc.get_object_mut(catalogo_id)
        .and_then(|o| o.as_dict_mut())
        .unwrap()
        .set("Metadata", Object::Reference(meta_id));
    cifrado::aplicar_protecao(
        &mut doc,
        &NovaProtecao {
            senha_usuario: usuario,
            senha_dono: dono,
            permissoes,
            algoritmo,
            criptografa_metadados,
        },
    )
    .unwrap();
    let caminho = pasta.join(format!("{nome}.pdf"));
    salvar_doc(&mut doc, &caminho);
    caminho
}

fn estado_preencher() -> Estado {
    Estado {
        campos: vec![Campo {
            pagina: 0,
            pagina_original: 0,
            rotulo: "Nome:".to_string(),
            area: Retangulo::new(152.0, 118.0, 380.0, 14.0),
            texto: "Fulano de Tal".to_string(),
            texto_original: String::new(),
            formato: Formatacao::default(),
            deslocamento: (0.0, 0.0),
            apagado: false,
            valor_no_fluxo: false,
        }],
        ..Estado::default()
    }
}

fn estado_editar() -> Estado {
    let formato = Formatacao {
        tamanho: 12.0,
        ..Formatacao::default()
    };
    Estado {
        blocos: vec![Bloco {
            pagina: 0,
            pagina_original: 0,
            area: Retangulo::new(56.0, 398.0, 483.0, 48.0),
            texto_original: "Declaro que as informações prestadas nesta ficha são verdadeiras e que\n\
                             autorizo o contato pelos meios informados acima para tratar do serviço\n\
                             solicitado, sem compromisso de contratação imediata."
                .to_string(),
            texto: "Texto novo fictício.".to_string(),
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
        }],
        ..Estado::default()
    }
}

fn opcoes<'a>(senha: Option<&'a str>, modo: Modo, protecao: EscolhaProtecao) -> OpcoesSalvar<'a> {
    OpcoesSalvar {
        senha,
        modo,
        protecao,
        progresso: None,
    }
}

/// Descriptografa a cópia (prova a senha) e confere o texto pelo
/// Poppler — campo preenchido usa fonte embutida, então o texto
/// não está puro no fluxo; quem lê é o ToUnicode, via pdftotext.
fn conferir_texto(caminho: &Path, senha: &str, trecho: &str) -> cifrado::ProtecaoOriginal {
    let mut doc = cifrado::carregar_documento(caminho).unwrap();
    let protecao = cifrado::descriptografar(&mut doc, senha).unwrap();
    // O texto original da ficha continua no fluxo descriptografado.
    let conteudo = conteudo_decodificado(&doc);
    assert!(
        conteudo.windows(8).any(|janela| janela == b"Ficha de"),
        "conteúdo original não descriptografou em {}",
        caminho.display()
    );
    // -upw só aceita a do usuário; a do dono vai em -opw.
    let mut resultado = None;
    for bandeira in ["-upw", "-opw"] {
        let argumentos: Vec<&str> = if senha.is_empty() {
            vec![caminho.to_str().unwrap(), "-"]
        } else {
            vec![bandeira, senha, caminho.to_str().unwrap(), "-"]
        };
        match poppler("pdftotext", &argumentos) {
            Some((true, saida)) => {
                resultado = Some((true, saida));
                break;
            }
            outro => resultado = outro,
        }
        if senha.is_empty() {
            break;
        }
    }
    if let Some((ok, saida)) = resultado {
        assert!(ok, "pdftotext falhou em {}: {saida}", caminho.display());
        assert!(
            saida.contains(trecho),
            "texto {trecho:?} não está na cópia {}: {saida}",
            caminho.display()
        );
    }
    protecao
}

fn poppler(programa: &str, argumentos: &[&str]) -> Option<(bool, String)> {
    let saida = std::process::Command::new(programa)
        .args(argumentos)
        .output()
        .ok()?;
    Some((
        saida.status.success(),
        String::from_utf8_lossy(&saida.stdout).to_string()
            + &String::from_utf8_lossy(&saida.stderr),
    ))
}

#[test]
fn cifrado_todos_algoritmos_recifram_igual() {
    let pasta = pasta("cifrado-algoritmos");
    let casos = [
        (NovoAlgoritmo::Rc4_40, AlgoritmoCifra::Rc4, 2),
        (NovoAlgoritmo::Rc4_128, AlgoritmoCifra::Rc4, 3),
        (NovoAlgoritmo::Rc4V4_128, AlgoritmoCifra::Rc4, 4),
        (NovoAlgoritmo::AesV2_128, AlgoritmoCifra::AesV2, 4),
        (NovoAlgoritmo::AesV3R5, AlgoritmoCifra::AesV3, 5),
        (NovoAlgoritmo::AesV3R6, AlgoritmoCifra::AesV3, 6),
    ];
    for (algoritmo, esperado, revisao) in casos {
        let nome = format!("alg{revisao}-{esperado:?}");
        let original = ficha_cifrada(
            &pasta,
            &nome,
            algoritmo,
            Permissoes::todas(),
            "usuario123",
            "dono456",
            true,
        );
        let doc = cifrado::carregar_documento(&original).unwrap();
        let info = cifrado::info(&doc).unwrap().unwrap();
        assert_eq!(info.algoritmo, esperado, "{nome}");
        assert_eq!(info.revisao, revisao, "{nome}");
        assert!(info.permissoes.pode_modificar());

        // Preencher com a senha do usuário: cópia recifrada.
        let copia = pasta.join(format!("{nome}-copia.pdf"));
        let relatorio = pdf_copia::salvar_copia_opcoes(
            &original,
            &copia,
            &estado_preencher(),
            Idioma::PtBr,
            opcoes(
                Some("usuario123"),
                Modo::Preencher,
                EscolhaProtecao::RecifrarMesmaSenha,
            ),
        )
        .unwrap();
        assert_eq!(relatorio.protecao_aplicada, ProtecaoAplicada::Recifrada);
        assert_eq!(relatorio.algoritmo_cifra, Some(esperado));

        // Reabre cifrada, mesma proteção; usuário e dono abrem
        // (a senha do dono, desconhecida ao recifrar, continua).
        let copia_doc = cifrado::carregar_documento(&copia).unwrap();
        assert!(cifrado::eh_cifrado(&copia_doc), "{nome}");
        let info_copia = cifrado::info(&copia_doc).unwrap().unwrap();
        assert_eq!(info_copia.algoritmo, esperado);
        assert_eq!(info_copia.permissoes, info.permissoes);
        let protecao = conferir_texto(&copia, "usuario123", "Fulano de Tal");
        assert!(!protecao.eh_dono());
        let protecao = conferir_texto(&copia, "dono456", "Fulano de Tal");
        assert!(protecao.eh_dono(), "{nome}: senha do dono preservada");

        // Senha errada e senha faltando: recusa tipada, sem arquivo.
        let destino = pasta.join(format!("{nome}-errada.pdf"));
        let erro = pdf_copia::salvar_copia_opcoes(
            &original,
            &destino,
            &estado_preencher(),
            Idioma::PtBr,
            opcoes(
                Some("errada"),
                Modo::Preencher,
                EscolhaProtecao::RecifrarMesmaSenha,
            ),
        )
        .unwrap_err();
        assert!(
            matches!(erro, ErroSalvar::Cifrado(ErroCifrado::SenhaIncorreta)),
            "{nome}: {erro:?}"
        );
        assert!(!destino.exists());
        let erro = pdf_copia::salvar_copia_opcoes(
            &original,
            &destino,
            &estado_preencher(),
            Idioma::PtBr,
            opcoes(None, Modo::Preencher, EscolhaProtecao::RecifrarMesmaSenha),
        )
        .unwrap_err();
        assert!(
            matches!(erro, ErroSalvar::Cifrado(ErroCifrado::SenhaNecessaria)),
            "{nome}: {erro:?}"
        );

        // Poppler (quem exibe no app) abre a cópia com a senha,
        // lê o preenchimento e recusa a senha errada.
        if let Some((ok, saida)) =
            poppler("pdfinfo", &["-upw", "usuario123", copia.to_str().unwrap()])
        {
            assert!(ok, "{nome}: pdfinfo falhou: {saida}");
            assert!(
                saida.contains("Encrypted:") && saida.contains("yes (print:"),
                "{nome}: {saida}"
            );
        }
        if let Some((ok, saida)) = poppler(
            "pdftotext",
            &["-upw", "usuario123", copia.to_str().unwrap(), "-"],
        ) {
            assert!(ok, "{nome}: pdftotext falhou: {saida}");
            assert!(saida.contains("Fulano de Tal"), "{nome}: {saida}");
            assert!(saida.contains("Ficha de atendimento"), "{nome}: {saida}");
        }
        if let Some((ok, _)) = poppler(
            "pdftotext",
            &["-upw", "errada", copia.to_str().unwrap(), "-"],
        ) {
            assert!(!ok, "{nome}: Poppler abriu com senha errada");
        }
    }
}

#[test]
fn cifrado_editar_e_permissoes() {
    let pasta = pasta("cifrado-permissoes");
    // Só preencher/anotar: sem modificar, sem copiar.
    let permissoes = Permissoes::somente(
        Permissoes::IMPRIMIR | Permissoes::ANOTAR_E_PREENCHER | Permissoes::PREENCHER,
    );
    let original = ficha_cifrada(
        &pasta,
        "so-preencher",
        NovoAlgoritmo::AesV3R6,
        permissoes,
        "usuario123",
        "dono456",
        true,
    );

    // Preencher pode, recifrado com as mesmas permissões.
    let copia = pasta.join("preenchida.pdf");
    pdf_copia::salvar_copia_opcoes(
        &original,
        &copia,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(
            Some("usuario123"),
            Modo::Preencher,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap();
    let info = cifrado::info(&cifrado::carregar_documento(&copia).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(info.permissoes, permissoes);
    assert!(!info.permissoes.pode_modificar());
    conferir_texto(&copia, "usuario123", "Fulano de Tal");

    // Editar não pode: recusa tipada e destino anterior intacto.
    let destino = pasta.join("editada.pdf");
    std::fs::write(&destino, b"sentinela").unwrap();
    let erro = pdf_copia::salvar_copia_opcoes(
        &original,
        &destino,
        &estado_editar(),
        Idioma::PtBr,
        opcoes(
            Some("usuario123"),
            Modo::Editar,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap_err();
    assert!(
        matches!(
            erro,
            ErroSalvar::Cifrado(ErroCifrado::SemPermissao {
                modo: Modo::Editar,
                precisa_modificar: true
            })
        ),
        "{erro:?}"
    );
    assert_eq!(std::fs::read(&destino).unwrap(), b"sentinela");

    // Bloco editado no estado manda mais que o modo da tela.
    let erro = pdf_copia::salvar_copia_opcoes(
        &original,
        &destino,
        &estado_editar(),
        Idioma::PtBr,
        opcoes(
            Some("usuario123"),
            Modo::Preencher,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap_err();
    assert!(matches!(
        erro,
        ErroSalvar::Cifrado(ErroCifrado::SemPermissao { .. })
    ));

    // Com a senha do dono, editar pode (permissão total).
    pdf_copia::salvar_copia_opcoes(
        &original,
        &destino,
        &estado_editar(),
        Idioma::PtBr,
        opcoes(
            Some("dono456"),
            Modo::Editar,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap();
    conferir_texto(&destino, "usuario123", "Texto novo");
}

#[test]
fn cifrado_sem_senha_so_explicito_e_com_direito() {
    let pasta = pasta("cifrado-sem-senha");
    let permissoes = Permissoes::somente(Permissoes::PREENCHER | Permissoes::ANOTAR_E_PREENCHER);
    let original = ficha_cifrada(
        &pasta,
        "protegida",
        NovoAlgoritmo::AesV2_128,
        permissoes,
        "usuario123",
        "dono456",
        true,
    );
    // Padrão (sem pedir): recifrada, nunca sem senha calada.
    let copia = pasta.join("padrao.pdf");
    pdf_copia::salvar_copia_opcoes(
        &original,
        &copia,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(
            Some("usuario123"),
            Modo::Preencher,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap();
    assert!(cifrado::eh_cifrado(
        &cifrado::carregar_documento(&copia).unwrap()
    ));

    // Pediu sem senha só com a do usuário e sem permissão de
    // copiar: recusa tipada (removeria a proteção do dono).
    let destino = pasta.join("sem-senha.pdf");
    let erro = pdf_copia::salvar_copia_opcoes(
        &original,
        &destino,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(
            Some("usuario123"),
            Modo::Preencher,
            EscolhaProtecao::SemSenha,
        ),
    )
    .unwrap_err();
    assert!(
        matches!(erro, ErroSalvar::Cifrado(ErroCifrado::SemSenhaExigeDono)),
        "{erro:?}"
    );
    assert!(!destino.exists());

    // Com a senha do dono e escolha explícita: sem senha de verdade.
    let relatorio = pdf_copia::salvar_copia_opcoes(
        &original,
        &destino,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(Some("dono456"), Modo::Preencher, EscolhaProtecao::SemSenha),
    )
    .unwrap();
    assert_eq!(
        relatorio.protecao_aplicada,
        ProtecaoAplicada::RemovidaExplicita
    );
    let doc = cifrado::carregar_documento(&destino).unwrap();
    assert!(!cifrado::eh_cifrado(&doc));
    assert!(
        conteudo_decodificado(&doc)
            .windows(8)
            .any(|j| j == b"Ficha de")
    );
    if let Some((ok, saida)) = poppler("pdftotext", &[destino.to_str().unwrap(), "-"]) {
        assert!(ok && saida.contains("Fulano de Tal"), "{saida}");
    }

    // Com permissão de copiar, o usuário também pode pedir sem senha.
    let original = ficha_cifrada(
        &pasta,
        "copiavel",
        NovoAlgoritmo::Rc4_128,
        Permissoes::somente(Permissoes::PREENCHER | Permissoes::COPIAR),
        "usuario123",
        "dono456",
        true,
    );
    let destino = pasta.join("copiavel-sem-senha.pdf");
    pdf_copia::salvar_copia_opcoes(
        &original,
        &destino,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(
            Some("usuario123"),
            Modo::Preencher,
            EscolhaProtecao::SemSenha,
        ),
    )
    .unwrap();
    assert!(!cifrado::eh_cifrado(
        &cifrado::carregar_documento(&destino).unwrap()
    ));
}

#[test]
fn cifrado_senha_vazia_so_permissoes() {
    let pasta = pasta("cifrado-vazia");
    // Usuário sem senha, dono com senha, nada permitido.
    let original = ficha_cifrada(
        &pasta,
        "vazia",
        NovoAlgoritmo::AesV3R5,
        Permissoes::nenhuma(),
        "",
        "dono456",
        true,
    );
    // Abre sem senha, mas salvar é recusado pela permissão.
    let destino = pasta.join("copia.pdf");
    let erro = pdf_copia::salvar_copia_opcoes(
        &original,
        &destino,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(None, Modo::Preencher, EscolhaProtecao::RecifrarMesmaSenha),
    )
    .unwrap_err();
    assert!(
        matches!(erro, ErroSalvar::Cifrado(ErroCifrado::SemPermissao { .. })),
        "{erro:?}"
    );
    assert!(!destino.exists());
    // Dono salva, e a cópia continua abrindo sem senha (recifrada).
    pdf_copia::salvar_copia_opcoes(
        &original,
        &destino,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(
            Some("dono456"),
            Modo::Preencher,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap();
    assert!(cifrado::eh_cifrado(
        &cifrado::carregar_documento(&destino).unwrap()
    ));
    conferir_texto(&destino, "", "Fulano de Tal");
    if let Some((ok, saida)) = poppler("pdftotext", &[destino.to_str().unwrap(), "-"]) {
        assert!(ok && saida.contains("Fulano de Tal"), "{saida}");
    }
}

#[test]
fn cifrado_metadados_sem_cifrar_respeitados() {
    let pasta = pasta("cifrado-metadados");
    for algoritmo in [NovoAlgoritmo::AesV2_128, NovoAlgoritmo::AesV3R6] {
        let nome = format!("meta-{algoritmo:?}");
        let original = ficha_cifrada(
            &pasta,
            &nome,
            algoritmo,
            Permissoes::todas(),
            "usuario123",
            "dono456",
            false,
        );
        // Metadado em claro no arquivo (EncryptMetadata false)...
        let bruto = std::fs::read(&original).unwrap();
        assert!(
            bruto.windows(19).any(|j| j == b"metadado ficticio</"),
            "{nome}: metadado devia estar em claro"
        );
        // ...mas o título do Info, cifrado.
        assert!(!bruto.windows(5).any(|j| j == b"Ficha fict"));
        let copia = pasta.join(format!("{nome}-copia.pdf"));
        pdf_copia::salvar_copia_opcoes(
            &original,
            &copia,
            &estado_preencher(),
            Idioma::PtBr,
            opcoes(
                Some("usuario123"),
                Modo::Preencher,
                EscolhaProtecao::RecifrarMesmaSenha,
            ),
        )
        .unwrap();
        let bruto = std::fs::read(&copia).unwrap();
        assert!(bruto.windows(19).any(|j| j == b"metadado ficticio</"));
        let mut doc = cifrado::carregar_documento(&copia).unwrap();
        cifrado::descriptografar(&mut doc, "usuario123").unwrap();
        let catalogo_id = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
        let catalogo = doc.get_object(catalogo_id).unwrap().as_dict().unwrap();
        let meta_id = catalogo.get(b"Metadata").unwrap().as_reference().unwrap();
        match doc.get_object(meta_id).unwrap() {
            Object::Stream(fluxo) => assert_eq!(
                fluxo.content,
                b"<x:xmpmeta>metadado ficticio</x:xmpmeta>".to_vec()
            ),
            outro => panic!("metadado não é stream: {outro:?}"),
        }
        // Título volta ao descriptografar.
        let info_id = doc.trailer.get(b"Info").unwrap().as_reference().unwrap();
        let info = doc.get_object(info_id).unwrap().as_dict().unwrap();
        match info.get(b"Title").unwrap() {
            Object::String(bytes, _) => {
                assert_eq!(bytes, &pdf_copia::codificar("Ficha fictícia"))
            }
            outro => panic!("Title inesperado: {outro:?}"),
        }
    }
}

#[test]
fn cifrado_senhas_com_acento_e_longa() {
    let pasta = pasta("cifrado-senhas");
    // Acento no AESV3 (UTF-8) e no RC4 antigo (Latin-1).
    for algoritmo in [NovoAlgoritmo::AesV3R6, NovoAlgoritmo::Rc4_128] {
        let nome = format!("acento-{algoritmo:?}");
        let original = ficha_cifrada(
            &pasta,
            &nome,
            algoritmo,
            Permissoes::todas(),
            "senhão123",
            "donoç456",
            true,
        );
        let copia = pasta.join(format!("{nome}-copia.pdf"));
        pdf_copia::salvar_copia_opcoes(
            &original,
            &copia,
            &estado_preencher(),
            Idioma::PtBr,
            opcoes(
                Some("senhão123"),
                Modo::Preencher,
                EscolhaProtecao::RecifrarMesmaSenha,
            ),
        )
        .unwrap();
        if algoritmo == NovoAlgoritmo::AesV3R6 {
            conferir_texto(&copia, "donoç456", "Fulano de Tal");
        } else {
            // R<=4: senha é Latin-1/PDFDoc; a CLI do Poppler manda
            // UTF-8 e não casa. Prova é a autenticação dos dois lados.
            let mut doc = cifrado::carregar_documento(&copia).unwrap();
            let protecao = cifrado::descriptografar(&mut doc, "donoç456").unwrap();
            assert!(protecao.eh_dono());
            assert!(
                conteudo_decodificado(&doc)
                    .windows(8)
                    .any(|j| j == b"Ficha de")
            );
        }
    }
    // Senha antiga maior que 32 bytes: só os 32 primeiros contam.
    let original = ficha_cifrada(
        &pasta,
        "longa",
        NovoAlgoritmo::Rc4_128,
        Permissoes::todas(),
        "01234567890123456789012345678901-resto",
        "dono456",
        true,
    );
    let copia = pasta.join("longa-copia.pdf");
    pdf_copia::salvar_copia_opcoes(
        &original,
        &copia,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(
            Some("01234567890123456789012345678901-outro"),
            Modo::Preencher,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap();
    conferir_texto(&copia, "01234567890123456789012345678901", "Fulano de Tal");
}

#[test]
fn cifrado_xref_stream_e_inline_juntos() {
    let pasta = pasta("cifrado-xref-inline");
    // Página com imagem inline, cifrada AESV3, xref em stream.
    let (_, dados) = pixels_e_flate();
    let mut doc = documento_com_conteudo(conteudo_inline(&dados), true);
    doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceStream;
    cifrado::aplicar_protecao(
        &mut doc,
        &NovaProtecao {
            senha_usuario: "usuario123",
            senha_dono: "dono456",
            permissoes: Permissoes::todas(),
            algoritmo: NovoAlgoritmo::AesV3R6,
            criptografa_metadados: true,
        },
    )
    .unwrap();
    let original = pasta.join("original.pdf");
    salvar_doc(&mut doc, &original);
    if let Some((ok, saida)) = poppler(
        "pdfinfo",
        &["-upw", "usuario123", original.to_str().unwrap()],
    ) {
        assert!(ok, "pdfinfo no original xref-stream: {saida}");
    }

    // Mover a inline dentro do PDF cifrado e recifrar.
    let mut doc = cifrado::carregar_documento(&original).unwrap();
    cifrado::descriptografar(&mut doc, "usuario123").unwrap();
    let detectada = imagens(&doc)[0].clone();
    let estado = estado_imagem(detectada, Retangulo::new(200.0, 200.0, 80.0, 80.0));
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia_opcoes(
        &original,
        &copia,
        &estado,
        Idioma::PtBr,
        opcoes(
            Some("usuario123"),
            Modo::Editar,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap();
    let mut copia_doc = cifrado::carregar_documento(&copia).unwrap();
    assert!(cifrado::eh_cifrado(&copia_doc));
    cifrado::descriptografar(&mut copia_doc, "dono456").unwrap();
    let movidas = imagens(&copia_doc);
    assert_eq!(movidas.len(), 1);
    assert!((movidas[0].area.x - 200.0).abs() < 1.0);
    assert_eq!(
        xobject_imagem(&copia_doc, &movidas[0].recurso).content,
        dados
    );
    if let Some((ok, saida)) = poppler(
        "pdftotext",
        &["-upw", "usuario123", copia.to_str().unwrap(), "-"],
    ) {
        assert!(ok && saida.contains("Ficha ficticia"), "{saida}");
    }
}

/// Serializa objetos na mão (o writer do lopdf pula ObjStm).
fn serializar_manual(doc: &Document, caminho: &Path, comprimidos: &[(ObjectId, ObjectId, usize)]) {
    fn escrever_objeto(objeto: &Object, saida: &mut Vec<u8>) {
        match objeto {
            Object::Null => saida.extend_from_slice(b"null"),
            Object::Boolean(v) => saida.extend_from_slice(if *v { b"true" } else { b"false" }),
            Object::Integer(v) => saida.extend_from_slice(v.to_string().as_bytes()),
            Object::Real(v) => saida.extend_from_slice(v.to_string().as_bytes()),
            Object::Name(nome) => {
                saida.push(b'/');
                saida.extend_from_slice(nome);
            }
            Object::String(bytes, _) => {
                saida.push(b'<');
                for b in bytes {
                    saida.extend_from_slice(format!("{b:02X}").as_bytes());
                }
                saida.push(b'>');
            }
            Object::Array(itens) => {
                saida.push(b'[');
                for item in itens {
                    escrever_objeto(item, saida);
                    saida.push(b' ');
                }
                saida.push(b']');
            }
            Object::Dictionary(dict) => {
                saida.extend_from_slice(b"<<");
                for (chave, valor) in dict.iter() {
                    saida.push(b'/');
                    saida.extend_from_slice(chave);
                    saida.push(b' ');
                    escrever_objeto(valor, saida);
                    saida.push(b' ');
                }
                saida.extend_from_slice(b">>");
            }
            Object::Stream(fluxo) => {
                let mut dict = fluxo.dict.clone();
                dict.set("Length", Object::Integer(fluxo.content.len() as i64));
                escrever_objeto(&Object::Dictionary(dict), saida);
                saida.extend_from_slice(b"\nstream\n");
                saida.extend_from_slice(&fluxo.content);
                saida.extend_from_slice(b"\nendstream");
            }
            Object::Reference((id, geracao)) => {
                saida.extend_from_slice(format!("{id} {geracao} R").as_bytes())
            }
        }
    }
    let mut saida = b"%PDF-1.5\n".to_vec();
    let maior = doc.objects.keys().map(|(id, _)| *id).max().unwrap_or(0);
    let mut deslocamentos = vec![0usize; maior as usize + 1];
    for ((id, geracao), objeto) in &doc.objects {
        deslocamentos[*id as usize] = saida.len();
        saida.extend_from_slice(format!("{id} {geracao} obj\n").as_bytes());
        escrever_objeto(objeto, &mut saida);
        saida.extend_from_slice(b"\nendobj\n");
    }
    // Xref em stream (tabela não expressa objeto comprimido):
    // W [1 4 2], tipo 1 = deslocamento, tipo 2 = ObjStm+índice.
    let xref_id = maior + 1;
    let mut entradas: Vec<u8> = Vec::new();
    for id in 0..=xref_id {
        if let Some((_, objstm, indice)) = comprimidos.iter().find(|(alvo, _, _)| alvo.0 == id) {
            entradas.push(2);
            entradas.extend_from_slice(&objstm.0.to_be_bytes());
            entradas.extend_from_slice(&(*indice as u16).to_be_bytes());
        } else if id <= maior && deslocamentos[id as usize] > 0 {
            entradas.push(1);
            entradas.extend_from_slice(&(deslocamentos[id as usize] as u32).to_be_bytes());
            entradas.extend_from_slice(&0u16.to_be_bytes());
        } else if id == xref_id {
            entradas.push(1);
            entradas.extend_from_slice(&(saida.len() as u32).to_be_bytes());
            entradas.extend_from_slice(&0u16.to_be_bytes());
        } else {
            entradas.push(0);
            entradas.extend_from_slice(&0u32.to_be_bytes());
            entradas.extend_from_slice(&0u16.to_be_bytes());
        }
    }
    let xref = saida.len();
    let mut trailer = doc.trailer.clone();
    for chave in [b"Type".as_slice(), b"W", b"Index", b"Length", b"Filter"] {
        trailer.remove(chave);
    }
    trailer.set("Type", Object::Name(b"XRef".to_vec()));
    trailer.set("Size", Object::Integer(xref_id as i64 + 1));
    trailer.set(
        "W",
        Object::Array(vec![
            Object::Integer(1),
            Object::Integer(4),
            Object::Integer(2),
        ]),
    );
    trailer.set(
        "Index",
        Object::Array(vec![
            Object::Integer(0),
            Object::Integer(xref_id as i64 + 1),
        ]),
    );
    trailer.set("Length", Object::Integer(entradas.len() as i64));
    saida.extend_from_slice(format!("{xref_id} 0 obj\n").as_bytes());
    escrever_objeto(&Object::Dictionary(trailer), &mut saida);
    saida.extend_from_slice(b"\nstream\n");
    saida.extend_from_slice(&entradas);
    saida.extend_from_slice(b"\nendstream\nendobj\n");
    saida.extend_from_slice(format!("startxref\n{xref}\n%%EOF").as_bytes());
    std::fs::write(caminho, saida).unwrap();
}

#[test]
fn cifrado_objeto_em_objstm() {
    let pasta = pasta("cifrado-objstm");
    // Ficha cifrada AESV2; o Info (com string) vai pra dentro de
    // um ObjStm, como o Acrobat faz: string cifrada com o id dela
    // e o ObjStm cifrado como fluxo.
    let original = ficha_cifrada(
        &pasta,
        "objstm",
        NovoAlgoritmo::AesV2_128,
        Permissoes::todas(),
        "usuario123",
        "dono456",
        true,
    );
    let mut doc = cifrado::carregar_documento(&original).unwrap();
    let protecao = cifrado::descriptografar(&mut doc, "usuario123").unwrap();
    let info_id = doc.trailer.get(b"Info").unwrap().as_reference().unwrap();
    let _info = doc.objects.remove(&info_id).unwrap();
    // String dentro de ObjStm vai em claro: quem cifra é o fluxo.
    let hex: String = pdf_copia::codificar("Ficha fictícia")
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();
    let cabecalho = format!("{} 0 ", info_id.0);
    let corpo = format!("<< /Title <{hex}> >>");
    let conteudo_objstm = format!("{cabecalho}{corpo}").into_bytes();
    let mut dict_objstm = Dictionary::new();
    dict_objstm.set("Type", Object::Name(b"ObjStm".to_vec()));
    dict_objstm.set("N", Object::Integer(1));
    dict_objstm.set("First", Object::Integer(cabecalho.len() as i64));
    let mut fluxo_objstm = Stream::new(dict_objstm, conteudo_objstm);
    fluxo_objstm.compress().unwrap();
    let objstm_id: ObjectId = (900, 0);
    // Cifra o ObjStm isolado e junta no documento recifrado.
    let mut doc_objstm = Document::with_version("1.5");
    doc_objstm
        .objects
        .insert(objstm_id, Object::Stream(fluxo_objstm));
    doc_objstm.trailer = doc.trailer.clone();
    cifrado::recifrar(&mut doc_objstm, &protecao).unwrap();
    let objstm_cifrado = doc_objstm.objects.remove(&objstm_id).unwrap();

    cifrado::recifrar(&mut doc, &protecao).unwrap();
    doc.objects.insert(objstm_id, objstm_cifrado);
    if doc.max_id < objstm_id.0 {
        doc.max_id = objstm_id.0;
    }
    let com_objstm = pasta.join("com-objstm.pdf");
    serializar_manual(&doc, &com_objstm, &[(info_id, objstm_id, 0)]);
    if let Some((ok, saida)) = poppler(
        "pdfinfo",
        &["-upw", "usuario123", com_objstm.to_str().unwrap()],
    ) {
        assert!(ok, "pdfinfo ObjStm: {saida}");
        assert!(saida.contains("Ficha fict"), "título do ObjStm: {saida}");
    }

    // Descriptografar expande o ObjStm (o lopdf sozinho perde).
    let mut doc_expandido = cifrado::carregar_documento(&com_objstm).unwrap();
    cifrado::descriptografar(&mut doc_expandido, "usuario123").unwrap();
    assert!(
        doc_expandido.objects.contains_key(&info_id),
        "Info não expandiu: {:?}",
        doc_expandido.objects.keys().collect::<Vec<_>>()
    );

    // Salvar cópia: o objeto do ObjStm sobrevive, recifrado.
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia_opcoes(
        &com_objstm,
        &copia,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(
            Some("usuario123"),
            Modo::Preencher,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap();
    let mut copia_doc = cifrado::carregar_documento(&copia).unwrap();
    cifrado::descriptografar(&mut copia_doc, "usuario123").unwrap();
    let info_id = copia_doc
        .trailer
        .get(b"Info")
        .unwrap()
        .as_reference()
        .unwrap();
    let info = copia_doc
        .get_object(info_id)
        .unwrap_or_else(|e| {
            panic!(
                "Info {info_id:?} sumiu: {e}; objetos: {:?}",
                copia_doc.objects.keys().collect::<Vec<_>>()
            )
        })
        .as_dict()
        .unwrap();
    match info.get(b"Title").unwrap() {
        Object::String(bytes, _) => {
            assert_eq!(bytes, &pdf_copia::codificar("Ficha fictícia"))
        }
        outro => panic!("Title inesperado: {outro:?}"),
    }
    conferir_texto(&copia, "dono456", "Fulano de Tal");
}

// ---------------------------------------------------------------------
// Passada crítica: limites que a própria correção podia criar
// ---------------------------------------------------------------------

#[test]
fn inline_duas_e_xobject_misturados() {
    let pasta = pasta("inline-misturadas");
    let original = pasta.join("original.pdf");
    let (_, dados) = pixels_e_flate();
    // XObject comum + duas inline, nessa ordem.
    let mut conteudo = Vec::new();
    conteudo.extend_from_slice(b"q 40 0 0 40 56 700 cm /IMG1 Do Q\n");
    for (x, y) in [(150, 700), (250, 600)] {
        conteudo.extend_from_slice(format!("q 50 0 0 50 {x} {y} cm\n").as_bytes());
        conteudo.extend_from_slice(
            format!(
                "BI /W 16 /H 16 /BPC 8 /CS /RGB /F /Fl /L {} ID ",
                dados.len()
            )
            .as_bytes(),
        );
        conteudo.extend_from_slice(&dados);
        conteudo.extend_from_slice(b" EI Q\n");
    }
    let mut doc = documento_com_conteudo(conteudo, true);
    // Recurso IMG1: imagem 1x1 vermelha.
    let mut img_dict = Dictionary::new();
    img_dict.set("Type", Object::Name(b"XObject".to_vec()));
    img_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    img_dict.set("Width", Object::Integer(1));
    img_dict.set("Height", Object::Integer(1));
    img_dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    img_dict.set("BitsPerComponent", Object::Integer(8));
    let img_id = doc.add_object(Object::Stream(Stream::new(img_dict, vec![255, 0, 0])));
    let pagina_id = doc.get_pages()[&1];
    let mut recursos = conteudo::recursos_pagina(&doc, pagina_id);
    let mut xobjects = Dictionary::new();
    xobjects.set("IMG1", Object::Reference(img_id));
    recursos.set("XObject", Object::Dictionary(xobjects));
    doc.get_object_mut(pagina_id)
        .and_then(|o| o.as_dict_mut())
        .unwrap()
        .set("Resources", Object::Dictionary(recursos));
    salvar_doc(&mut doc, &original);

    let detectadas = imagens(&cifrado::carregar_documento(&original).unwrap());
    assert_eq!(detectadas.len(), 3, "{detectadas:?}");
    assert_eq!(detectadas[0].recurso, "IMG1");
    assert_eq!(detectadas[1].recurso, "BPEINLINE0");
    assert_eq!(detectadas[2].recurso, "BPEINLINE1");
    assert_eq!(
        (
            detectadas[0].ocorrencia,
            detectadas[1].ocorrencia,
            detectadas[2].ocorrencia
        ),
        (0, 1, 2)
    );

    // Mover só a segunda inline; as outras ficam.
    let copia = pasta.join("copia.pdf");
    let estado = estado_imagem(
        detectadas[2].clone(),
        Retangulo::new(350.0, 300.0, 60.0, 60.0),
    );
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let copia_doc = cifrado::carregar_documento(&copia).unwrap();
    let depois = imagens(&copia_doc);
    assert_eq!(depois.len(), 3, "{depois:?}");
    assert!((depois[0].area.x - 56.0).abs() < 1.0);
    assert!((depois[1].area.x - 150.0).abs() < 1.0);
    assert!(
        (depois[2].area.x - 350.0).abs() < 1.0,
        "{:?}",
        depois[2].area
    );
    assert!((depois[2].area.y - 300.0).abs() < 1.0);
    assert_eq!(
        xobject_imagem(&copia_doc, &depois[2].recurso).content,
        dados
    );
    assert_eq!(
        xobject_imagem(&copia_doc, &depois[1].recurso).content,
        dados
    );
}

#[test]
fn inline_fica_quando_bloco_cresce() {
    let pasta = pasta("inline-estoura");
    let original = pasta.join("original.pdf");
    let (_, dados) = pixels_e_flate();
    // Parágrafo no topo, inline perto do pé (y topo = 760).
    let mut conteudo = Vec::new();
    conteudo.extend_from_slice(b"BT /F1 11 Tf 56 731 Td (Paragrafo curto.) Tj ET\n");
    conteudo.extend_from_slice(b"q 50 0 0 50 100 32 cm\n");
    conteudo.extend_from_slice(
        format!(
            "BI /W 16 /H 16 /BPC 8 /CS /RGB /F /Fl /L {} ID ",
            dados.len()
        )
        .as_bytes(),
    );
    conteudo.extend_from_slice(&dados);
    conteudo.extend_from_slice(b" EI Q\n");
    let mut doc = documento_com_conteudo(conteudo, true);
    salvar_doc(&mut doc, &original);

    let formato = Formatacao {
        tamanho: 11.0,
        ..Formatacao::default()
    };
    let texto_longo = "Texto ficticio bem longo. ".repeat(60);
    let estado = Estado {
        blocos: vec![Bloco {
            pagina: 0,
            pagina_original: 0,
            area: Retangulo::new(56.0, 100.0, 483.0, 14.0),
            texto_original: "Paragrafo curto.".to_string(),
            texto: texto_longo,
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
        }],
        ..Estado::default()
    };
    let copia = pasta.join("copia.pdf");
    let relatorio = pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    // Sem empurrão não nasce página nova por causa do vizinho.
    assert_eq!(relatorio.paginas_novas, 0, "{relatorio:?}");
    let copia_doc = cifrado::carregar_documento(&copia).unwrap();
    let total = copia_doc.get_pages().len();
    assert_eq!(total, 1);
    // A inline fica na primeira página, com os mesmos
    // bytes: só o bloco editado estoura pra extra.
    let mut achou = None;
    for pagina in 0..total {
        let pagina_id = copia_doc.get_pages()[&((pagina + 1) as u32)];
        for imagem in conteudo::imagens_da_pagina(&copia_doc, pagina_id, pagina) {
            achou = Some((pagina, imagem));
        }
    }
    let (pagina, imagem) = achou.expect("inline sumiu no estouro");
    assert_eq!(pagina, 0, "inline tinha que ficar na primeira");
    let pagina_id = copia_doc.get_pages()[&((pagina + 1) as u32)];
    let recursos = conteudo::recursos_pagina(&copia_doc, pagina_id);
    let xobjects = conteudo::dicionario(&copia_doc, recursos.get(b"XObject").unwrap());
    match conteudo::resolver(&copia_doc, xobjects.get(imagem.recurso.as_bytes()).unwrap()) {
        Object::Stream(fluxo) => assert_eq!(fluxo.content, dados),
        outro => panic!("{outro:?}"),
    }
}

#[test]
fn inline_id_crlf_cs_recurso_e_dp_array() {
    // ID seguido de \r\n, dados começando com \n, /L desempatando.
    let dados: &[u8] = b"\n\x01\x02\x03";
    let mut fluxo = format!("BI /W 2 /H 2 /CS /G /BPC 8 /L {} ID\r\n", dados.len()).into_bytes();
    fluxo.extend_from_slice(dados);
    fluxo.extend_from_slice(b" EI");
    let extracao = imagem_inline::extrair(&fluxo, &HashSet::new()).unwrap();
    assert_eq!(&*extracao.imagens[0].1.dados, dados);

    // CS como nome de recurso, sem filtro, " EI " dentro dos dados:
    // tamanho esperado desconhecido, quem prova é o resto válido.
    let fluxo = b"q 10 0 0 10 0 0 cm BI /W 4 /H 1 /CS /Cs1 /BPC 8 ID  EI  EI Q";
    let extracao = imagem_inline::extrair(fluxo, &HashSet::new()).unwrap();
    assert_eq!(&*extracao.imagens[0].1.dados, b" EI ");
    assert_eq!(
        extracao.imagens[0].1.dicionario.get(b"ColorSpace").unwrap(),
        &Object::Name(b"Cs1".to_vec())
    );

    // DP em array com null, filtro em array.
    let fluxo = b"BI /W 1 /H 1 /CS /G /F [/Fl] /DP [null] /L 1 ID \x00 EI";
    let extracao = imagem_inline::extrair(fluxo, &HashSet::new()).unwrap();
    assert_eq!(extracao.imagens[0].1.filtros(), vec!["FlateDecode"]);
}

#[test]
fn inline_pagina_rotacionada_e_fluxos_em_array() {
    let pasta = pasta("inline-rotacao");
    let (_, dados) = pixels_e_flate();

    // Rotacionada 90°: mover na tela, conferir na tela.
    let original = pasta.join("rotacionada.pdf");
    let mut doc = documento_com_conteudo(conteudo_inline(&dados), true);
    let pagina_id = doc.get_pages()[&1];
    doc.get_object_mut(pagina_id)
        .and_then(|o| o.as_dict_mut())
        .unwrap()
        .set("Rotate", Object::Integer(90));
    salvar_doc(&mut doc, &original);
    let detectada = imagens(&cifrado::carregar_documento(&original).unwrap())[0].clone();
    let destino = detectada.area.deslocado(30.0, 0.0);
    let copia = pasta.join("rotacionada-copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado_imagem(detectada, destino)).unwrap();
    let movida = imagens(&cifrado::carregar_documento(&copia).unwrap())[0].clone();
    assert!(
        (movida.area.x - destino.x).abs() < 2.0 && (movida.area.y - destino.y).abs() < 2.0,
        "esperado {destino:?}, veio {:?}",
        movida.area
    );

    // Conteúdo em array de fluxos, inline no segundo.
    let original = pasta.join("array.pdf");
    let mut doc = documento_com_conteudo(b"BT /F1 12 Tf 56 760 Td (Um) Tj ET".to_vec(), false);
    let pagina_id = doc.get_pages()[&1];
    let primeiro = doc
        .get_object(pagina_id)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Contents")
        .unwrap()
        .clone();
    let segundo_id = doc.add_object(Object::Stream(Stream::new(
        Dictionary::new(),
        conteudo_inline(&dados),
    )));
    doc.get_object_mut(pagina_id)
        .and_then(|o| o.as_dict_mut())
        .unwrap()
        .set(
            "Contents",
            Object::Array(vec![primeiro, Object::Reference(segundo_id)]),
        );
    salvar_doc(&mut doc, &original);
    let detectada = imagens(&cifrado::carregar_documento(&original).unwrap())[0].clone();
    let copia = pasta.join("array-copia.pdf");
    pdf_copia::salvar_copia(
        &original,
        &copia,
        &estado_imagem(detectada, Retangulo::new(200.0, 200.0, 80.0, 80.0)),
    )
    .unwrap();
    let copia_doc = cifrado::carregar_documento(&copia).unwrap();
    let movida = imagens(&copia_doc)[0].clone();
    assert!((movida.area.x - 200.0).abs() < 1.0);
    assert_eq!(xobject_imagem(&copia_doc, &movida.recurso).content, dados);
}

#[test]
fn xobject_apagado_some_do_arquivo() {
    let pasta = pasta("xobject-apagado");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let doc = cifrado::carregar_documento(&original).unwrap();
    let detectadas = imagens(&doc);
    assert_eq!(detectadas.len(), 1);
    let bytes_imagem = xobject_imagem(&doc, &detectadas[0].recurso).content;

    let copia = pasta.join("copia.pdf");
    let mut estado = estado_imagem(detectadas[0].clone(), detectadas[0].area);
    estado.imagens[0].apagada = true;
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let copia_doc = cifrado::carregar_documento(&copia).unwrap();
    assert!(imagens(&copia_doc).is_empty());
    let bruto = std::fs::read(&copia).unwrap();
    assert!(
        !bruto
            .windows(bytes_imagem.len())
            .any(|janela| janela == bytes_imagem.as_slice()),
        "bytes da imagem apagada ficaram órfãos na cópia"
    );
}

#[test]
fn cifrado_filtros_separados_anexo_e_crypt() {
    let pasta = pasta("cifrado-filtros");
    let original = ficha_cifrada(
        &pasta,
        "filtros",
        NovoAlgoritmo::AesV2_128,
        Permissoes::todas(),
        "usuario123",
        "dono456",
        true,
    );
    // Reescreve como produtor com StrF/EFF Identity e metadado com
    // filtro Crypt Identity: strings e anexo em claro, fluxo AESV2.
    let mut doc = cifrado::carregar_documento(&original).unwrap();
    let protecao = cifrado::descriptografar(&mut doc, "usuario123").unwrap();
    let catalogo_id = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
    let info_id = doc.trailer.get(b"Info").unwrap().as_reference().unwrap();
    let info = doc.objects.remove(&info_id).unwrap();
    let meta_id = doc
        .get_object(catalogo_id)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Metadata")
        .unwrap()
        .as_reference()
        .unwrap();
    doc.objects.remove(&meta_id);
    // Anexo embutido fictício.
    let anexo_id = doc.add_object(Object::Stream(Stream::new(
        Dictionary::new(),
        b"anexo ficticio em claro".to_vec(),
    )));
    let mut ef = Dictionary::new();
    ef.set("F", Object::Reference(anexo_id));
    let mut filespec = Dictionary::new();
    filespec.set("Type", Object::Name(b"Filespec".to_vec()));
    filespec.set(
        "F",
        Object::String(b"anexo.txt".to_vec(), StringFormat::Literal),
    );
    filespec.set("EF", Object::Dictionary(ef));
    let filespec_id = doc.add_object(Object::Dictionary(filespec));
    doc.get_object_mut(catalogo_id)
        .and_then(|o| o.as_dict_mut())
        .unwrap()
        .set("BPETesteAnexo", Object::Reference(filespec_id));
    // Metadado com Crypt Identity + Flate.
    let xml = format!("<x:xmpmeta>{}</x:xmpmeta>", "metadado ficticio ".repeat(20));
    let mut meta_fluxo = Stream::new(Dictionary::new(), xml.clone().into_bytes());
    meta_fluxo.compress().unwrap();
    let mut parms_crypt = Dictionary::new();
    parms_crypt.set("Name", Object::Name(b"Identity".to_vec()));
    meta_fluxo
        .dict
        .set("Type", Object::Name(b"Metadata".to_vec()));
    meta_fluxo
        .dict
        .set("Subtype", Object::Name(b"XML".to_vec()));
    meta_fluxo.dict.set(
        "Filter",
        Object::Array(vec![
            Object::Name(b"Crypt".to_vec()),
            Object::Name(b"FlateDecode".to_vec()),
        ]),
    );
    meta_fluxo.dict.set(
        "DecodeParms",
        Object::Array(vec![Object::Dictionary(parms_crypt), Object::Null]),
    );
    meta_fluxo
        .dict
        .set("Length", Object::Integer(meta_fluxo.content.len() as i64));

    // Recifra sem Info/anexo/metadado, depois eles voltam em claro
    // e o dicionário passa a dizer StrF/EFF Identity.
    let anexo = doc.objects.remove(&anexo_id).unwrap();
    let filespec = doc.objects.remove(&filespec_id).unwrap();
    cifrado::recifrar(&mut doc, &protecao).unwrap();
    doc.objects.insert(info_id, info);
    doc.objects.insert(anexo_id, anexo);
    doc.objects.insert(filespec_id, filespec);
    doc.objects.insert(meta_id, Object::Stream(meta_fluxo));
    let encrypt_id = doc.trailer.get(b"Encrypt").unwrap().as_reference().unwrap();
    let encrypt = doc
        .get_object_mut(encrypt_id)
        .and_then(|o| o.as_dict_mut())
        .unwrap();
    encrypt.set("StrF", Object::Name(b"Identity".to_vec()));
    encrypt.set("EFF", Object::Name(b"Identity".to_vec()));
    let com_filtros = pasta.join("com-filtros.pdf");
    salvar_doc(&mut doc, &com_filtros);
    if let Some((ok, saida)) = poppler(
        "pdfinfo",
        &["-upw", "usuario123", com_filtros.to_str().unwrap()],
    ) {
        assert!(ok, "pdfinfo filtros separados: {saida}");
        assert!(saida.contains("Ficha fict"), "{saida}");
    }

    // Salvar recifrado mantém o desenho de filtros.
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia_opcoes(
        &com_filtros,
        &copia,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(
            Some("usuario123"),
            Modo::Preencher,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap();
    // O Poppler não suporta StrF Identity (o original também falha
    // nele); quem prova aqui é a nossa descriptografia.
    let mut doc_copia = cifrado::carregar_documento(&copia).unwrap();
    let protecao = cifrado::descriptografar(&mut doc_copia, "dono456").unwrap();
    assert!(protecao.eh_dono());
    assert!(
        conteudo_decodificado(&doc_copia)
            .windows(8)
            .any(|j| j == b"Ficha de")
    );
    let bruto = std::fs::read(&copia).unwrap();
    assert!(
        bruto.windows(15).any(|j| j == b"anexo ficticio "),
        "anexo Identity tinha que continuar em claro"
    );
    let mut copia_doc = cifrado::carregar_documento(&copia).unwrap();
    cifrado::descriptografar(&mut copia_doc, "usuario123").unwrap();
    match copia_doc.get_object(anexo_id).unwrap() {
        Object::Stream(fluxo) => assert_eq!(fluxo.content, b"anexo ficticio em claro".to_vec()),
        outro => panic!("{outro:?}"),
    }
    match copia_doc.get_object(meta_id).unwrap() {
        Object::Stream(fluxo) => {
            let claro = fluxo.decompressed_content().unwrap();
            assert_eq!(claro, xml.clone().into_bytes());
        }
        outro => panic!("{outro:?}"),
    }
}

#[test]
fn cifrado_reeditar_dono_igual_direto_e_length_bits() {
    let pasta = pasta("cifrado-reeditar");
    // Reeditar a cópia recifrada.
    let original = ficha_cifrada(
        &pasta,
        "reeditar",
        NovoAlgoritmo::AesV2_128,
        Permissoes::todas(),
        "usuario123",
        "dono456",
        true,
    );
    let copia1 = pasta.join("copia1.pdf");
    pdf_copia::salvar_copia_opcoes(
        &original,
        &copia1,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(
            Some("usuario123"),
            Modo::Preencher,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap();
    let mut estado2 = estado_preencher();
    estado2.campos[0].texto = "Beltrano de Tal".to_string();
    estado2.campos[0].area = Retangulo::new(152.0, 154.0, 380.0, 14.0);
    let copia2 = pasta.join("copia2.pdf");
    pdf_copia::salvar_copia_opcoes(
        &copia1,
        &copia2,
        &estado2,
        Idioma::PtBr,
        opcoes(
            Some("dono456"),
            Modo::Preencher,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap();
    conferir_texto(&copia2, "usuario123", "Beltrano de Tal");
    conferir_texto(&copia2, "usuario123", "Fulano de Tal");

    // Dono igual ao usuário: autentica como dono, pode sem senha.
    let original = ficha_cifrada(
        &pasta,
        "igual",
        NovoAlgoritmo::AesV3R6,
        Permissoes::somente(Permissoes::PREENCHER),
        "mesma123",
        "mesma123",
        true,
    );
    let copia = pasta.join("igual-copia.pdf");
    pdf_copia::salvar_copia_opcoes(
        &original,
        &copia,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(Some("mesma123"), Modo::Preencher, EscolhaProtecao::SemSenha),
    )
    .unwrap();
    assert!(!cifrado::eh_cifrado(
        &cifrado::carregar_documento(&copia).unwrap()
    ));

    // /Encrypt direto no trailer (sem objeto indireto).
    let original = ficha_cifrada(
        &pasta,
        "direto",
        NovoAlgoritmo::Rc4_128,
        Permissoes::todas(),
        "usuario123",
        "dono456",
        true,
    );
    let mut doc = cifrado::carregar_documento(&original).unwrap();
    let encrypt_id = doc.trailer.get(b"Encrypt").unwrap().as_reference().unwrap();
    let encrypt = doc.objects.remove(&encrypt_id).unwrap();
    doc.trailer.set("Encrypt", encrypt);
    let direto = pasta.join("direto-trailer.pdf");
    salvar_doc(&mut doc, &direto);
    let copia = pasta.join("direto-copia.pdf");
    pdf_copia::salvar_copia_opcoes(
        &direto,
        &copia,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(
            Some("usuario123"),
            Modo::Preencher,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap();
    conferir_texto(&copia, "dono456", "Fulano de Tal");

    // CF com /Length em bits (produtor descuidado): abre aqui e a
    // cópia sai normalizada, que o Poppler aceita.
    let original = ficha_cifrada(
        &pasta,
        "length-bits",
        NovoAlgoritmo::AesV2_128,
        Permissoes::todas(),
        "usuario123",
        "dono456",
        true,
    );
    let mut doc = cifrado::carregar_documento(&original).unwrap();
    let encrypt_id = doc.trailer.get(b"Encrypt").unwrap().as_reference().unwrap();
    let encrypt = doc
        .get_object_mut(encrypt_id)
        .and_then(|o| o.as_dict_mut())
        .unwrap();
    let mut cf = match encrypt.get(b"CF").unwrap() {
        Object::Dictionary(cf) => cf.clone(),
        outro => panic!("{outro:?}"),
    };
    let mut std_cf = match cf.get(b"StdCF").unwrap() {
        Object::Dictionary(dict) => dict.clone(),
        outro => panic!("{outro:?}"),
    };
    std_cf.set("Length", Object::Integer(128));
    cf.set("StdCF", Object::Dictionary(std_cf));
    encrypt.set("CF", Object::Dictionary(cf));
    let com_bits = pasta.join("length-bits.pdf");
    salvar_doc(&mut doc, &com_bits);
    let copia = pasta.join("length-bits-copia.pdf");
    pdf_copia::salvar_copia_opcoes(
        &com_bits,
        &copia,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(
            Some("usuario123"),
            Modo::Preencher,
            EscolhaProtecao::RecifrarMesmaSenha,
        ),
    )
    .unwrap();
    conferir_texto(&copia, "usuario123", "Fulano de Tal");
}

#[test]
fn cifrado_permissao_montar_copiar_nao_basta() {
    let pasta = pasta("cifrado-montar");
    let original = ficha_cifrada(
        &pasta,
        "montar",
        NovoAlgoritmo::AesV2_128,
        Permissoes::somente(
            Permissoes::COPIAR | Permissoes::MONTAR | Permissoes::EXTRAIR_ACESSIBILIDADE,
        ),
        "usuario123",
        "dono456",
        true,
    );
    for (estado, modo) in [
        (estado_preencher(), Modo::Preencher),
        (estado_editar(), Modo::Editar),
    ] {
        let destino = pasta.join("copia.pdf");
        let erro = pdf_copia::salvar_copia_opcoes(
            &original,
            &destino,
            &estado,
            Idioma::PtBr,
            opcoes(
                Some("usuario123"),
                modo,
                EscolhaProtecao::RecifrarMesmaSenha,
            ),
        )
        .unwrap_err();
        assert!(
            matches!(erro, ErroSalvar::Cifrado(ErroCifrado::SemPermissao { .. })),
            "{modo:?}: {erro:?}"
        );
        assert!(!destino.exists());
    }

    // Usuário sem senha + dono com senha + preencher permitido:
    // pedir sem senha continua exigindo o dono.
    let original = ficha_cifrada(
        &pasta,
        "vazia-preenche",
        NovoAlgoritmo::AesV3R5,
        Permissoes::somente(Permissoes::PREENCHER | Permissoes::ANOTAR_E_PREENCHER),
        "",
        "dono456",
        true,
    );
    let destino = pasta.join("vazia-copia.pdf");
    let erro = pdf_copia::salvar_copia_opcoes(
        &original,
        &destino,
        &estado_preencher(),
        Idioma::PtBr,
        opcoes(None, Modo::Preencher, EscolhaProtecao::SemSenha),
    )
    .unwrap_err();
    assert!(
        matches!(erro, ErroSalvar::Cifrado(ErroCifrado::SemSenhaExigeDono)),
        "{erro:?}"
    );
}
