//! Lote do núcleo PDF: página excluída sem órfão, `/Encrypt`
//! só no trailer, AcroForm achatado sem duplicar (radio/
//! senha/oculto/assinatura/Perms), texto em Form XObject e
//! invisível Tr3, CropBox deslocado+rotação no reflow e
//! fluxo corrompido sem reconstrução parcial. Tudo fictício,
//! gerado aqui — nenhum PDF real.

use bigpdfeditor::cifrado::{self, NovaProtecao, NovoAlgoritmo, Permissoes};
use bigpdfeditor::modelo::*;
use bigpdfeditor::{conteudo, deteccao_pdf, pdf_copia};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn pasta(nome: &str) -> PathBuf {
    static CONTADOR: AtomicUsize = AtomicUsize::new(0);
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-nucleo-pdf-{}-{}-{}",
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

fn texto_op(x: f64, y_topo: f64, tamanho: f64, texto: &str) -> String {
    format!(
        "BT /F1 {tamanho} Tf {x} {} Td ({texto}) Tj ET\n",
        842.0 - y_topo
    )
}

struct PaginaTeste {
    conteudo: Vec<u8>,
    media: [f64; 4],
    crop: Option<[f64; 4]>,
    rotacao: i64,
    anotacoes: Vec<Object>,
    /// Entradas extras de recursos (ex.: XObject).
    recursos_extra: Dictionary,
}

impl PaginaTeste {
    fn nova(conteudo: &str) -> Self {
        Self {
            conteudo: conteudo.as_bytes().to_vec(),
            media: [0.0, 0.0, 595.0, 842.0],
            crop: None,
            rotacao: 0,
            anotacoes: Vec::new(),
            recursos_extra: Dictionary::new(),
        }
    }
}

/// Monta documento com fonte F1 compartilhada; devolve o
/// documento (ainda não salvo) e os ids das páginas, pra o
/// teste pendurar AcroForm/outline antes de salvar.
fn montar(paginas: Vec<PaginaTeste>) -> (Document, Vec<ObjectId>) {
    let mut doc = Document::with_version("1.5");
    let mut fonte = Dictionary::new();
    fonte.set("Type", Object::Name(b"Font".to_vec()));
    fonte.set("Subtype", Object::Name(b"Type1".to_vec()));
    fonte.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
    fonte.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
    let fonte_id = doc.add_object(Object::Dictionary(fonte));

    let pages_id = doc.new_object_id();
    let mut filhos = Vec::new();
    let mut pagina_ids = Vec::new();
    for pagina_teste in paginas {
        let mut fluxo = Stream::new(Dictionary::new(), pagina_teste.conteudo);
        let _ = fluxo.compress();
        let fluxo_id = doc.add_object(Object::Stream(fluxo));
        let mut fontes = Dictionary::new();
        fontes.set("F1", Object::Reference(fonte_id));
        let mut recursos = Dictionary::new();
        recursos.set("Font", Object::Dictionary(fontes));
        for (chave, valor) in pagina_teste.recursos_extra.iter() {
            recursos.set(chave.clone(), valor.clone());
        }
        let mut pagina = Dictionary::new();
        pagina.set("Type", Object::Name(b"Page".to_vec()));
        pagina.set("Parent", Object::Reference(pages_id));
        pagina.set(
            "MediaBox",
            Object::Array(pagina_teste.media.iter().map(|v| real(*v)).collect()),
        );
        if let Some(crop) = pagina_teste.crop {
            pagina.set(
                "CropBox",
                Object::Array(crop.iter().map(|v| real(*v)).collect()),
            );
        }
        if pagina_teste.rotacao != 0 {
            pagina.set("Rotate", Object::Integer(pagina_teste.rotacao));
        }
        pagina.set("Resources", Object::Dictionary(recursos));
        pagina.set("Contents", Object::Reference(fluxo_id));
        if !pagina_teste.anotacoes.is_empty() {
            pagina.set("Annots", Object::Array(pagina_teste.anotacoes));
        }
        let pagina_id = doc.add_object(Object::Dictionary(pagina));
        filhos.push(Object::Reference(pagina_id));
        pagina_ids.push(pagina_id);
    }
    let mut pages = Dictionary::new();
    pages.set("Type", Object::Name(b"Pages".to_vec()));
    pages.set("Kids", Object::Array(filhos));
    pages.set("Count", Object::Integer(pagina_ids.len() as i64));
    doc.objects.insert(pages_id, Object::Dictionary(pages));
    let mut catalogo = Dictionary::new();
    catalogo.set("Type", Object::Name(b"Catalog".to_vec()));
    catalogo.set("Pages", Object::Reference(pages_id));
    let catalogo_id = doc.add_object(Object::Dictionary(catalogo));
    doc.trailer.set("Root", Object::Reference(catalogo_id));
    (doc, pagina_ids)
}

fn catalogo_mut(doc: &mut Document) -> &mut Dictionary {
    let id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .unwrap();
    doc.get_object_mut(id)
        .and_then(|o| o.as_dict_mut())
        .unwrap()
}

fn acroform(doc: &mut Document, campos: Vec<Object>, xfa: Option<ObjectId>) {
    let mut formulario = Dictionary::new();
    formulario.set("Fields", Object::Array(campos));
    if let Some(xfa) = xfa {
        formulario.set("XFA", Object::Reference(xfa));
    }
    catalogo_mut(doc).set("AcroForm", Object::Dictionary(formulario));
}

/// Texto de todos os objetos (strings e fluxos abertos):
/// é onde órfão recuperável apareceria.
fn texto_todos_objetos(doc: &Document) -> String {
    fn coletar(objeto: &Object, saida: &mut String) {
        match objeto {
            Object::String(bytes, _) => {
                saida.push_str(&String::from_utf8_lossy(bytes));
                saida.push('\n');
            }
            Object::Array(itens) => itens.iter().for_each(|i| coletar(i, saida)),
            Object::Dictionary(dict) => dict.iter().for_each(|(_, v)| coletar(v, saida)),
            Object::Stream(fluxo) => {
                let bytes = fluxo
                    .decompressed_content()
                    .unwrap_or_else(|_| fluxo.content.clone());
                saida.push_str(&String::from_utf8_lossy(&bytes));
                saida.push('\n');
                fluxo.dict.iter().for_each(|(_, v)| coletar(v, saida));
            }
            _ => {}
        }
    }
    let mut saida = String::new();
    for objeto in doc.objects.values() {
        coletar(objeto, &mut saida);
    }
    saida
}

fn bloco(pagina: usize, area: Retangulo, original: &str, texto: &str) -> Bloco {
    Bloco {
        pagina,
        pagina_original: pagina,
        area,
        texto_original: original.into(),
        texto: texto.into(),
        formato: Formatacao {
            tamanho: 12.0,
            ..Formatacao::default()
        },
        formato_original: Formatacao {
            tamanho: 12.0,
            ..Formatacao::default()
        },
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

fn campo(pagina: usize, area: Retangulo, original: &str, texto: &str) -> Campo {
    Campo {
        pagina,
        pagina_original: pagina,
        rotulo: "Campo".into(),
        area,
        texto: texto.into(),
        texto_original: original.into(),
        formato: Formatacao::default(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    }
}

// ---------------------------------------------------------------------
// (1) Página excluída sem órfãos; compartilhado fica
// ---------------------------------------------------------------------

#[test]
fn pagina_excluida_nao_deixa_orfao_e_compartilhado_fica() {
    let pasta = pasta("excluida");
    let desenho_img = "q 50 0 0 50 56 600 cm /IMG1 Do Q\n";
    let (mut doc, pagina_ids) = montar(vec![
        PaginaTeste::nova(&texto_op(56.0, 100.0, 12.0, "Fica um")),
        PaginaTeste::nova(&format!(
            "{}{desenho_img}",
            texto_op(56.0, 100.0, 12.0, "SEGREDO-PAGINA-EXCLUIDA")
        )),
        PaginaTeste::nova(&format!(
            "{}{desenho_img}",
            texto_op(56.0, 100.0, 12.0, "Fica tres")
        )),
    ]);
    // Imagem compartilhada entre a página excluída e uma que fica.
    let mut img_dict = Dictionary::new();
    img_dict.set("Type", Object::Name(b"XObject".to_vec()));
    img_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    img_dict.set("Width", Object::Integer(2));
    img_dict.set("Height", Object::Integer(2));
    img_dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    img_dict.set("BitsPerComponent", Object::Integer(8));
    let img_id = doc.add_object(Object::Stream(Stream::new(img_dict, vec![255u8; 12])));
    for pagina_id in [pagina_ids[1], pagina_ids[2]] {
        let mut xobj = Dictionary::new();
        xobj.set("IMG1", Object::Reference(img_id));
        if let Ok(pagina) = doc.get_object_mut(pagina_id).and_then(|o| o.as_dict_mut()) {
            let mut recursos = match pagina.get(b"Resources") {
                Ok(Object::Dictionary(d)) => d.clone(),
                _ => Dictionary::new(),
            };
            recursos.set("XObject", Object::Dictionary(xobj));
            pagina.set("Resources", Object::Dictionary(recursos));
        }
    }
    // Widget com valor na página excluída.
    let mut widget = Dictionary::new();
    widget.set("Type", Object::Name(b"Annot".to_vec()));
    widget.set("Subtype", Object::Name(b"Widget".to_vec()));
    widget.set("FT", Object::Name(b"Tx".to_vec()));
    widget.set(
        "T",
        Object::String(b"segredo".to_vec(), StringFormat::Literal),
    );
    widget.set(
        "V",
        Object::String(b"VALOR-SECRETO".to_vec(), StringFormat::Literal),
    );
    widget.set("P", Object::Reference(pagina_ids[1]));
    widget.set(
        "Rect",
        Object::Array(vec![real(150.0), real(600.0), real(450.0), real(622.0)]),
    );
    let widget_id = doc.add_object(Object::Dictionary(widget));
    if let Ok(pagina) = doc
        .get_object_mut(pagina_ids[1])
        .and_then(|o| o.as_dict_mut())
    {
        pagina.set("Annots", Object::Array(vec![Object::Reference(widget_id)]));
    }
    acroform(&mut doc, vec![Object::Reference(widget_id)], None);
    // Outline apontando pra página excluída seguraria ela viva.
    let outlines_id = doc.new_object_id();
    let item_id = doc.new_object_id();
    let mut item = Dictionary::new();
    item.set(
        "Title",
        Object::String(b"Capitulo excluido".to_vec(), StringFormat::Literal),
    );
    item.set("Parent", Object::Reference(outlines_id));
    item.set(
        "Dest",
        Object::Array(vec![
            Object::Reference(pagina_ids[1]),
            Object::Name(b"XYZ".to_vec()),
            Object::Null,
            Object::Null,
            Object::Null,
        ]),
    );
    doc.objects.insert(item_id, Object::Dictionary(item));
    let mut outlines = Dictionary::new();
    outlines.set("Type", Object::Name(b"Outlines".to_vec()));
    outlines.set("First", Object::Reference(item_id));
    outlines.set("Last", Object::Reference(item_id));
    outlines.set("Count", Object::Integer(1));
    doc.objects
        .insert(outlines_id, Object::Dictionary(outlines));
    catalogo_mut(&mut doc).set("Outlines", Object::Reference(outlines_id));

    let original = pasta.join("original.pdf");
    doc.save(&original).unwrap();

    let estado = Estado {
        paginas: vec![
            PaginaDoc::original(0, 595.0, 842.0),
            PaginaDoc::original(2, 595.0, 842.0),
        ],
        ..Estado::default()
    };
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();

    let copia_doc = Document::load(&copia).unwrap();
    assert_eq!(copia_doc.get_pages().len(), 2);
    let texto = copia_doc.extract_text(&[1, 2]).unwrap_or_default();
    assert!(texto.contains("Fica um"), "{texto}");
    assert!(texto.contains("Fica tres"), "{texto}");
    let tudo = texto_todos_objetos(&copia_doc);
    assert!(
        !tudo.contains("SEGREDO-PAGINA-EXCLUIDA"),
        "conteúdo da página excluída sobrou recuperável"
    );
    assert!(
        !tudo.contains("VALOR-SECRETO"),
        "valor do campo da página excluída sobrou"
    );
    assert!(
        !tudo.contains("Capitulo excluido"),
        "outline da página excluída sobrou"
    );
    // Imagem compartilhada com a página que fica continua.
    let imagens = copia_doc
        .objects
        .values()
        .filter(|o| {
            o.as_stream()
                .map(|f| {
                    f.dict
                        .get(b"Subtype")
                        .and_then(|s| s.as_name())
                        .map(|n| n == b"Image")
                        .unwrap_or(false)
                })
                .unwrap_or(false)
        })
        .count();
    assert_eq!(imagens, 1, "imagem compartilhada sumiu ou duplicou");
}

// ---------------------------------------------------------------------
// (2) neutralizar_encrypt só na chave real do trailer
// ---------------------------------------------------------------------

#[test]
fn encrypt_no_texto_sem_cifra_nao_e_renomeado() {
    let pasta = pasta("encrypt-texto");
    let conteudo = texto_op(56.0, 100.0, 12.0, "Veja /Encrypt 12 0 R aqui");
    let (mut doc, _) = montar(vec![PaginaTeste::nova(&conteudo)]);
    let original = pasta.join("original.pdf");
    doc.save(&original).unwrap();

    let carregado = cifrado::carregar_documento(&original).unwrap();
    assert!(!cifrado::eh_cifrado(&carregado));
    let texto = carregado.extract_text(&[1]).unwrap_or_default();
    assert!(texto.contains("/Encrypt 12 0 R"), "{texto}");
}

#[test]
fn encrypt_no_texto_e_anexo_de_pdf_cifrado_fica_intacto() {
    let pasta = pasta("encrypt-anexo");
    let conteudo = texto_op(56.0, 100.0, 12.0, "Veja /Encrypt 12 0 R aqui");
    let (mut doc, _) = montar(vec![PaginaTeste::nova(&conteudo)]);
    // Anexo embutido com o mesmo trecho.
    let mut anexo_dict = Dictionary::new();
    anexo_dict.set("Type", Object::Name(b"EmbeddedFile".to_vec()));
    let anexo_id = doc.add_object(Object::Stream(Stream::new(
        anexo_dict,
        b"anexo /Encrypt 12 0 R fim".to_vec(),
    )));
    let mut ef = Dictionary::new();
    ef.set("F", Object::Reference(anexo_id));
    let mut filespec = Dictionary::new();
    filespec.set("Type", Object::Name(b"Filespec".to_vec()));
    filespec.set(
        "F",
        Object::String(b"nota.txt".to_vec(), StringFormat::Literal),
    );
    filespec.set("EF", Object::Dictionary(ef));
    let filespec_id = doc.add_object(Object::Dictionary(filespec));
    let mut embutidos = Dictionary::new();
    embutidos.set(
        "Names",
        Object::Array(vec![
            Object::String(b"nota.txt".to_vec(), StringFormat::Literal),
            Object::Reference(filespec_id),
        ]),
    );
    let mut nomes = Dictionary::new();
    nomes.set("EmbeddedFiles", Object::Dictionary(embutidos));
    catalogo_mut(&mut doc).set("Names", Object::Dictionary(nomes));

    cifrado::aplicar_protecao(
        &mut doc,
        &NovaProtecao {
            senha_usuario: "senha",
            senha_dono: "dono",
            permissoes: Permissoes::todas(),
            algoritmo: NovoAlgoritmo::AesV3R5,
            criptografa_metadados: true,
        },
    )
    .unwrap();
    let original = pasta.join("cifrado.pdf");
    doc.save(&original).unwrap();

    let mut carregado = cifrado::carregar_documento(&original).unwrap();
    assert!(cifrado::eh_cifrado(&carregado));
    cifrado::descriptografar(&mut carregado, "senha").unwrap();
    let texto = carregado.extract_text(&[1]).unwrap_or_default();
    assert!(texto.contains("/Encrypt 12 0 R"), "{texto}");
    let anexo = carregado
        .get_object(anexo_id)
        .and_then(|o| o.as_stream())
        .unwrap()
        .decompressed_content()
        .unwrap();
    assert_eq!(anexo, b"anexo /Encrypt 12 0 R fim");
}

#[test]
fn encrypt_com_escape_hex_no_trailer_abre() {
    let pasta = pasta("encrypt-escape");
    let (mut doc, _) = montar(vec![PaginaTeste::nova(&texto_op(
        56.0,
        100.0,
        12.0,
        "Documento ficticio",
    ))]);
    cifrado::aplicar_protecao(
        &mut doc,
        &NovaProtecao {
            senha_usuario: "senha",
            senha_dono: "dono",
            permissoes: Permissoes::todas(),
            algoritmo: NovoAlgoritmo::Rc4_128,
            criptografa_metadados: true,
        },
    )
    .unwrap();
    let original = pasta.join("cifrado.pdf");
    doc.save(&original).unwrap();
    // Chave do trailer escrita com escape: /Enc#72ypt.
    let bytes = std::fs::read(&original).unwrap();
    let posicao = bytes
        .windows(8)
        .rposition(|j| j == b"/Encrypt")
        .expect("trailer com /Encrypt");
    let mut bytes = bytes;
    bytes.splice(posicao..posicao + 8, b"/Enc#72ypt".iter().copied());
    std::fs::write(&original, &bytes).unwrap();

    let mut carregado = cifrado::carregar_documento(&original).unwrap();
    assert!(cifrado::eh_cifrado(&carregado));
    cifrado::descriptografar(&mut carregado, "senha").unwrap();
    let texto = carregado.extract_text(&[1]).unwrap_or_default();
    assert!(texto.contains("Documento ficticio"), "{texto}");
}

#[test]
fn encrypt_no_fluxo_xref_e_so_ele_e_renomeado() {
    let pasta = pasta("encrypt-xref");
    // PDF manual com fluxo xref: /Encrypt mora no dicionário
    // do fluxo xref; o texto da página tem o mesmo trecho.
    let conteudo = "BT /F1 12 Tf 56 700 Td (Veja /Encrypt 9 0 R aqui) Tj ET";
    let objetos: Vec<(u32, Vec<u8>)> = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
        (
            3,
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
              /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>"
                .to_vec(),
        ),
        (
            4,
            format!(
                "<< /Length {} >>\nstream\n{conteudo}\nendstream",
                conteudo.len()
            )
            .into_bytes(),
        ),
        (
            5,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica \
              /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        ),
        (
            9,
            b"<< /Filter /Standard /V 1 /R 2 /P -4 \
              /O <28bf4e5e4e758a4164004e56fffa01082e2e00b6d0683e802f0ca9fe6453697a> \
              /U <28bf4e5e4e758a4164004e56fffa01082e2e00b6d0683e802f0ca9fe6453697a> >>"
                .to_vec(),
        ),
    ];
    let mut bytes = b"%PDF-1.5\n".to_vec();
    let mut offsets = std::collections::HashMap::new();
    for (numero, corpo) in &objetos {
        offsets.insert(*numero, bytes.len());
        bytes.extend_from_slice(format!("{numero} 0 obj\n").as_bytes());
        bytes.extend_from_slice(corpo);
        bytes.extend_from_slice(b"\nendobj\n");
    }
    let xref_offset = bytes.len();
    // Entradas W [1 4 1] pros objetos 0..=9 (6 é o próprio xref).
    let mut entradas = Vec::new();
    for numero in 0..=9u32 {
        if numero == 0 {
            entradas.extend_from_slice(&[0, 0, 0, 0, 0, 255]);
        } else if numero == 6 {
            entradas.push(1);
            entradas.extend_from_slice(&(xref_offset as u32).to_be_bytes());
            entradas.push(0);
        } else if let Some(offset) = offsets.get(&numero) {
            entradas.push(1);
            entradas.extend_from_slice(&(*offset as u32).to_be_bytes());
            entradas.push(0);
        } else {
            entradas.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        }
    }
    bytes.extend_from_slice(b"6 0 obj\n");
    bytes.extend_from_slice(
        format!(
            "<< /Type /XRef /Size 10 /Root 1 0 R /Encrypt 9 0 R \
             /W [1 4 1] /Length {} >>\nstream\n",
            entradas.len()
        )
        .as_bytes(),
    );
    bytes.extend_from_slice(&entradas);
    bytes.extend_from_slice(
        format!("\nendstream\nendobj\nstartxref\n{xref_offset}\n%%EOF\n").as_bytes(),
    );
    let original = pasta.join("xref.pdf");
    std::fs::write(&original, &bytes).unwrap();

    let carregado = cifrado::carregar_documento(&original).unwrap();
    // A chave real foi neutralizada e restaurada no trailer…
    assert!(carregado.trailer.get(b"Encrypt").is_ok());
    // …e o texto da página ficou intacto.
    let pagina_id = carregado.get_pages()[&1];
    let conteudo_bytes = conteudo::grupos_da_pagina(&carregado, pagina_id);
    assert!(!conteudo_bytes.is_empty());
    let texto = carregado.extract_text(&[1]).unwrap_or_default();
    assert!(texto.contains("/Encrypt 9 0 R"), "{texto}");
}

// ---------------------------------------------------------------------
// (3) AcroForm: achatar sem duplicar; radio/senha/oculto;
//     assinatura herdada, /Contents cifrado, /Perms x /P
// ---------------------------------------------------------------------

fn widget_texto(
    doc: &mut Document,
    nome: &str,
    valor: Option<&str>,
    rect: [f64; 4],
    flags: Option<i64>,
    flags_anotacao: Option<i64>,
) -> ObjectId {
    let mut widget = Dictionary::new();
    widget.set("Type", Object::Name(b"Annot".to_vec()));
    widget.set("Subtype", Object::Name(b"Widget".to_vec()));
    widget.set("FT", Object::Name(b"Tx".to_vec()));
    widget.set(
        "T",
        Object::String(nome.as_bytes().to_vec(), StringFormat::Literal),
    );
    if let Some(valor) = valor {
        widget.set(
            "V",
            Object::String(valor.as_bytes().to_vec(), StringFormat::Literal),
        );
    }
    if let Some(flags) = flags {
        widget.set("Ff", Object::Integer(flags));
    }
    if let Some(flags) = flags_anotacao {
        widget.set("F", Object::Integer(flags));
    }
    widget.set(
        "Rect",
        Object::Array(rect.iter().map(|v| real(*v)).collect()),
    );
    doc.add_object(Object::Dictionary(widget))
}

#[test]
fn preencher_overlay_remove_widget_e_valor_nao_duplica() {
    let pasta = pasta("acroform-achatar");
    let (mut doc, _) = montar(vec![PaginaTeste::nova(&texto_op(
        56.0, 490.0, 12.0, "Nome",
    ))]);
    // Aparência antiga do widget com o valor velho.
    let ap_id = doc.add_object(Object::Stream(Stream::new(
        Dictionary::new(),
        b"BT /F1 12 Tf 2 6 Td (Valor Antigo) Tj ET".to_vec(),
    )));
    let mut ap = Dictionary::new();
    ap.set("N", Object::Reference(ap_id));
    let widget_id = widget_texto(
        &mut doc,
        "nome",
        Some("Valor Antigo"),
        [150.0, 842.0 - 500.0, 450.0, 842.0 - 478.0],
        None,
        None,
    );
    if let Ok(widget) = doc.get_object_mut(widget_id).and_then(|o| o.as_dict_mut()) {
        widget.set("AP", Object::Dictionary(ap));
    }
    let xfa_id = doc.add_object(Object::Stream(Stream::new(
        Dictionary::new(),
        b"<xfa>Valor Antigo</xfa>".to_vec(),
    )));
    // Anotações da página + árvore de campos + XFA.
    let pagina_id = doc.get_pages()[&1];
    if let Ok(pagina) = doc.get_object_mut(pagina_id).and_then(|o| o.as_dict_mut()) {
        pagina.set("Annots", Object::Array(vec![Object::Reference(widget_id)]));
    }
    acroform(&mut doc, vec![Object::Reference(widget_id)], Some(xfa_id));
    let original = pasta.join("original.pdf");
    doc.save(&original).unwrap();

    // Preencher simples (sem reconstruir a página).
    let mut estado = Estado::default();
    estado.campos.push(campo(
        0,
        Retangulo::new(150.0, 478.0, 300.0, 22.0),
        "Valor Antigo",
        "Valor Novo",
    ));
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();

    let copia_doc = Document::load(&copia).unwrap();
    let texto = copia_doc.extract_text(&[1]).unwrap_or_default();
    assert_eq!(texto.matches("Valor Novo").count(), 1, "{texto}");
    assert!(!texto.contains("Valor Antigo"), "{texto}");
    let tudo = texto_todos_objetos(&copia_doc);
    assert!(
        !tudo.contains("Valor Antigo"),
        "valor antigo sobrou em widget/AP/XFA/Fields"
    );
    let pagina_id = copia_doc.get_pages()[&1];
    let pagina = copia_doc
        .get_object(pagina_id)
        .and_then(|o| o.as_dict())
        .unwrap();
    assert!(pagina.get(b"Annots").is_err(), "widget antigo ficou");
}

#[test]
fn deteccao_ignora_senha_radio_e_oculto() {
    let pasta = pasta("acroform-deteccao");
    let (mut doc, _) = montar(vec![PaginaTeste::nova(&texto_op(
        56.0,
        70.0,
        14.0,
        "Formulario ficticio",
    ))]);
    let senha = widget_texto(
        &mut doc,
        "senha",
        Some("segredo123"),
        [150.0, 700.0, 450.0, 722.0],
        Some(1 << 13),
        None,
    );
    let oculto = widget_texto(
        &mut doc,
        "oculto",
        Some("escondido"),
        [150.0, 660.0, 450.0, 682.0],
        None,
        Some(2),
    );
    let normal = widget_texto(
        &mut doc,
        "nome",
        None,
        [150.0, 620.0, 450.0, 642.0],
        None,
        None,
    );
    // Radio: campo pai Btn com dois widgets filhos.
    let radio_id = doc.new_object_id();
    let mut widgets_radio = Vec::new();
    for (i, y) in [580.0, 550.0].iter().enumerate() {
        let mut widget = Dictionary::new();
        widget.set("Type", Object::Name(b"Annot".to_vec()));
        widget.set("Subtype", Object::Name(b"Widget".to_vec()));
        widget.set("Parent", Object::Reference(radio_id));
        widget.set(
            "Rect",
            Object::Array(vec![real(56.0), real(*y), real(71.0), real(y + 15.0)]),
        );
        let _ = i;
        widgets_radio.push(doc.add_object(Object::Dictionary(widget)));
    }
    let mut radio = Dictionary::new();
    radio.set("FT", Object::Name(b"Btn".to_vec()));
    radio.set(
        "T",
        Object::String(b"opcao".to_vec(), StringFormat::Literal),
    );
    radio.set("Ff", Object::Integer(1 << 15));
    radio.set(
        "Kids",
        Object::Array(
            widgets_radio
                .iter()
                .map(|id| Object::Reference(*id))
                .collect(),
        ),
    );
    doc.objects.insert(radio_id, Object::Dictionary(radio));

    let pagina_id = doc.get_pages()[&1];
    let anotacoes: Vec<Object> = [senha, oculto, normal]
        .iter()
        .chain(widgets_radio.iter())
        .map(|id| Object::Reference(*id))
        .collect();
    if let Ok(pagina) = doc.get_object_mut(pagina_id).and_then(|o| o.as_dict_mut()) {
        pagina.set("Annots", Object::Array(anotacoes));
    }
    acroform(
        &mut doc,
        vec![
            Object::Reference(senha),
            Object::Reference(oculto),
            Object::Reference(normal),
            Object::Reference(radio_id),
        ],
        None,
    );
    let original = pasta.join("original.pdf");
    doc.save(&original).unwrap();

    let detectados = deteccao_pdf::detectar(&original, 0, &[], 595.0, Formatacao::default());
    let rotulos: Vec<&str> = detectados
        .campos
        .iter()
        .map(|c| c.rotulo.as_str())
        .collect();
    assert_eq!(rotulos, vec!["Nome"], "campos: {rotulos:?}");
    assert!(
        detectados
            .campos
            .iter()
            .all(|c| !c.texto.contains("segredo") && !c.texto_original.contains("segredo")),
        "senha vazou pro estado"
    );
    assert!(
        detectados.caixinhas.is_empty(),
        "radio virou caixinha: {:?}",
        detectados.caixinhas.len()
    );
}

#[test]
fn radio_achatado_nao_deixa_valor_nem_aparencia() {
    let pasta = pasta("radio-achatar");
    let (mut doc, _) = montar(vec![PaginaTeste::nova(&texto_op(
        56.0, 100.0, 12.0, "Opcoes",
    ))]);
    let radio_id = doc.new_object_id();
    let ap_id = doc.add_object(Object::Stream(Stream::new(
        Dictionary::new(),
        b"0 0 15 15 re f".to_vec(),
    )));
    let mut widgets = Vec::new();
    for (nome, y) in [("Opcao1", 700.0), ("Opcao2", 660.0)] {
        let mut widget = Dictionary::new();
        widget.set("Type", Object::Name(b"Annot".to_vec()));
        widget.set("Subtype", Object::Name(b"Widget".to_vec()));
        widget.set("Parent", Object::Reference(radio_id));
        widget.set("AS", Object::Name(nome.as_bytes().to_vec()));
        let mut ap = Dictionary::new();
        ap.set("N", Object::Reference(ap_id));
        widget.set("AP", Object::Dictionary(ap));
        widget.set(
            "Rect",
            Object::Array(vec![real(56.0), real(y), real(71.0), real(y + 15.0)]),
        );
        widgets.push(doc.add_object(Object::Dictionary(widget)));
    }
    let mut radio = Dictionary::new();
    radio.set("FT", Object::Name(b"Btn".to_vec()));
    radio.set(
        "T",
        Object::String(b"opcao".to_vec(), StringFormat::Literal),
    );
    radio.set("Ff", Object::Integer(1 << 15));
    radio.set("V", Object::Name(b"Opcao1".to_vec()));
    radio.set(
        "Kids",
        Object::Array(widgets.iter().map(|id| Object::Reference(*id)).collect()),
    );
    doc.objects.insert(radio_id, Object::Dictionary(radio));
    let pagina_id = doc.get_pages()[&1];
    if let Ok(pagina) = doc.get_object_mut(pagina_id).and_then(|o| o.as_dict_mut()) {
        pagina.set(
            "Annots",
            Object::Array(widgets.iter().map(|id| Object::Reference(*id)).collect()),
        );
    }
    acroform(&mut doc, vec![Object::Reference(radio_id)], None);
    let original = pasta.join("original.pdf");
    doc.save(&original).unwrap();

    // Caixinha manual sobre o segundo widget (y_topo = 842-675).
    let mut estado = Estado::default();
    estado.caixinhas.push(Caixinha {
        pagina: 0,
        rotulo: "Opcao2".into(),
        area: Retangulo::new(56.0, 842.0 - 675.0, 15.0, 15.0),
        marcada: true,
        texto: String::new(),
        largura_vao: 0.0,
        marcada_original: false,
        texto_original: String::new(),
    });
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();

    let copia_doc = Document::load(&copia).unwrap();
    let tudo = texto_todos_objetos(&copia_doc);
    assert!(!tudo.contains("Opcao1"), "valor do radio sobrou");
    // Widget irmão continua, mas sem valor/aparência/estado.
    let irmao = copia_doc
        .get_object(widgets[0])
        .and_then(|o| o.as_dict())
        .expect("widget irmão sumiu");
    assert!(irmao.get(b"AP").is_err());
    assert!(irmao.get(b"AS").is_err());
    let campo_radio = copia_doc
        .get_object(radio_id)
        .and_then(|o| o.as_dict())
        .expect("campo radio sumiu");
    assert!(campo_radio.get(b"V").is_err());
}

#[test]
fn assinatura_ft_herdado_e_contents_fora_da_cifra_e_perms_confere_p() {
    let pasta = pasta("assinatura");
    let (mut doc, _) = montar(vec![PaginaTeste::nova(&texto_op(
        56.0,
        100.0,
        12.0,
        "Documento assinado ficticio",
    ))]);
    // Dicionário de assinatura com /Contents conhecido.
    let conteudo_assinatura = vec![0xAB_u8; 64];
    let mut sig = Dictionary::new();
    sig.set("Type", Object::Name(b"Sig".to_vec()));
    sig.set("Filter", Object::Name(b"Adobe.PPKLite".to_vec()));
    sig.set(
        "ByteRange",
        Object::Array(vec![
            Object::Integer(0),
            Object::Integer(100),
            Object::Integer(200),
            Object::Integer(100),
        ]),
    );
    sig.set(
        "Contents",
        Object::String(conteudo_assinatura.clone(), StringFormat::Hexadecimal),
    );
    let sig_id = doc.add_object(Object::Dictionary(sig));
    // Campo pai com /FT /Sig; widget filho sem /FT.
    let campo_id = doc.new_object_id();
    let mut widget = Dictionary::new();
    widget.set("Type", Object::Name(b"Annot".to_vec()));
    widget.set("Subtype", Object::Name(b"Widget".to_vec()));
    widget.set("Parent", Object::Reference(campo_id));
    widget.set(
        "Rect",
        Object::Array(vec![real(56.0), real(600.0), real(256.0), real(650.0)]),
    );
    let widget_id = doc.add_object(Object::Dictionary(widget));
    let mut campo_sig = Dictionary::new();
    campo_sig.set("FT", Object::Name(b"Sig".to_vec()));
    campo_sig.set(
        "T",
        Object::String(b"assinatura".to_vec(), StringFormat::Literal),
    );
    campo_sig.set("V", Object::Reference(sig_id));
    campo_sig.set("Kids", Object::Array(vec![Object::Reference(widget_id)]));
    doc.objects.insert(campo_id, Object::Dictionary(campo_sig));
    let pagina_id = doc.get_pages()[&1];
    if let Ok(pagina) = doc.get_object_mut(pagina_id).and_then(|o| o.as_dict_mut()) {
        pagina.set("Annots", Object::Array(vec![Object::Reference(widget_id)]));
    }
    acroform(&mut doc, vec![Object::Reference(campo_id)], None);
    let original = pasta.join("original.pdf");
    doc.save(&original).unwrap();

    // Relatório enxerga a assinatura pelo /FT herdado.
    let copia = pasta.join("copia.pdf");
    let relatorio = pdf_copia::salvar_copia(&original, &copia, &Estado::default()).unwrap();
    assert!(relatorio.assinatura_digital);

    // /Contents da assinatura não é cifrado nem descriptografado.
    let (mut doc2, _) = montar(vec![PaginaTeste::nova(&texto_op(
        56.0,
        100.0,
        12.0,
        "Documento ficticio",
    ))]);
    let sig_id2 = doc2.add_object(Object::Dictionary(
        doc.get_object(sig_id).unwrap().as_dict().unwrap().clone(),
    ));
    catalogo_mut(&mut doc2).set("SigTeste", Object::Reference(sig_id2));
    cifrado::aplicar_protecao(
        &mut doc2,
        &NovaProtecao {
            senha_usuario: "senha",
            senha_dono: "dono",
            permissoes: Permissoes::nenhuma(),
            algoritmo: NovoAlgoritmo::AesV3R5,
            criptografa_metadados: true,
        },
    )
    .unwrap();
    let cifrado_path = pasta.join("cifrado.pdf");
    doc2.save(&cifrado_path).unwrap();
    let mut carregado = cifrado::carregar_documento(&cifrado_path).unwrap();
    let contents = |doc: &Document| match doc
        .get_object(sig_id2)
        .and_then(|o| o.as_dict())
        .unwrap()
        .get(b"Contents")
        .unwrap()
    {
        Object::String(bytes, _) => bytes.clone(),
        _ => panic!("Contents não é string"),
    };
    assert_eq!(contents(&carregado), conteudo_assinatura);
    let protecao = cifrado::descriptografar(&mut carregado, "senha").unwrap();
    assert_eq!(contents(&carregado), conteudo_assinatura);
    cifrado::recifrar(&mut carregado, &protecao).unwrap();
    assert_eq!(contents(&carregado), conteudo_assinatura);

    // /P adulterado (permissão a mais) não confere com /Perms.
    let mut adulterado = cifrado::carregar_documento(&cifrado_path).unwrap();
    let encrypt_id = adulterado
        .trailer
        .get(b"Encrypt")
        .and_then(|o| o.as_reference())
        .unwrap();
    if let Ok(dict) = adulterado
        .get_object_mut(encrypt_id)
        .and_then(|o| o.as_dict_mut())
    {
        dict.set("P", Object::Integer(-4));
    }
    let erro = cifrado::descriptografar(&mut adulterado, "senha").unwrap_err();
    assert!(
        matches!(erro, cifrado::ErroCifrado::Malformado(_)),
        "{erro:?}"
    );
}

// ---------------------------------------------------------------------
// (4) Form XObject e texto invisível Tr3
// ---------------------------------------------------------------------

fn documento_com_form(paginas: usize) -> (Document, ObjectId) {
    // Form com texto + linha; página(s) invocando em (56, 600).
    let mut lista = Vec::new();
    for _ in 0..paginas {
        let mut pagina = PaginaTeste::nova("q 1 0 0 1 56 600 cm /FM1 Do Q\n");
        pagina
            .conteudo
            .extend_from_slice(texto_op(56.0, 300.0, 12.0, "Texto da pagina").as_bytes());
        lista.push(pagina);
    }
    let (mut doc, pagina_ids) = montar(lista);
    let mut form_dict = Dictionary::new();
    form_dict.set("Type", Object::Name(b"XObject".to_vec()));
    form_dict.set("Subtype", Object::Name(b"Form".to_vec()));
    form_dict.set(
        "BBox",
        Object::Array(vec![real(0.0), real(0.0), real(400.0), real(100.0)]),
    );
    let mut fontes = Dictionary::new();
    fontes.set("F1", Object::Reference((1, 0)));
    let mut recursos_form = Dictionary::new();
    recursos_form.set("Font", Object::Dictionary(fontes));
    form_dict.set("Resources", Object::Dictionary(recursos_form));
    let conteudo_form = "BT /F1 12 Tf 10 70 Td (Texto do formulario) Tj ET\n\
                         10 60 m 390 60 l S\n\
                         BT /F1 12 Tf 10 30 Td (Rodape do formulario) Tj ET\n";
    let mut form = Stream::new(form_dict, conteudo_form.as_bytes().to_vec());
    let _ = form.compress();
    let form_id = doc.add_object(Object::Stream(form));
    for pagina_id in pagina_ids {
        let mut xobj = Dictionary::new();
        xobj.set("FM1", Object::Reference(form_id));
        if let Ok(pagina) = doc.get_object_mut(pagina_id).and_then(|o| o.as_dict_mut()) {
            let mut recursos = match pagina.get(b"Resources") {
                Ok(Object::Dictionary(d)) => d.clone(),
                _ => Dictionary::new(),
            };
            recursos.set("XObject", Object::Dictionary(xobj));
            pagina.set("Resources", Object::Dictionary(recursos));
        }
    }
    (doc, form_id)
}

#[test]
fn texto_em_form_editado_sai_do_form_sem_cobertura() {
    let pasta = pasta("form-editar");
    let (mut doc, _) = documento_com_form(1);
    let original = pasta.join("original.pdf");
    doc.save(&original).unwrap();

    // Texto do form: baseline y_pdf=670, topo ≈162.
    let mut estado = Estado::default();
    estado.blocos.push(bloco(
        0,
        Retangulo::new(56.0, 155.0, 320.0, 30.0),
        "Texto do formulario",
        "Texto editado novo",
    ));
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();

    let copia_doc = Document::load(&copia).unwrap();
    let texto = copia_doc.extract_text(&[1]).unwrap_or_default();
    assert!(texto.contains("Texto editado novo"), "{texto}");
    assert!(texto.contains("Texto da pagina"), "{texto}");
    let tudo = texto_todos_objetos(&copia_doc);
    // O resto do form (rodapé) continua no clone.
    assert!(tudo.contains("Rodape do formulario"), "{tudo}");
    assert!(
        !tudo.contains("Texto do formulario"),
        "texto antigo do form sobrou extraível"
    );
}

#[test]
fn form_compartilhado_outra_pagina_fica_intacto() {
    let pasta = pasta("form-compartilhado");
    let (mut doc, form_id) = documento_com_form(2);
    let original = pasta.join("original.pdf");
    doc.save(&original).unwrap();

    let mut estado = Estado::default();
    estado.blocos.push(bloco(
        0,
        Retangulo::new(56.0, 155.0, 320.0, 30.0),
        "Texto do formulario",
        "Texto editado novo",
    ));
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();

    let copia_doc = Document::load(&copia).unwrap();
    let pagina1 = copia_doc.extract_text(&[1]).unwrap_or_default();
    let pagina2 = copia_doc.extract_text(&[2]).unwrap_or_default();
    assert!(pagina1.contains("Texto editado novo"), "{pagina1}");
    let _ = pagina2;
    // Página 2 continua invocando o form original intacto;
    // página 1 invoca o clone sem o texto editado.
    let recurso_form = |doc: &Document, pagina: u32| {
        let pagina_id = doc.get_pages()[&pagina];
        let recursos = conteudo::recursos_pagina(doc, pagina_id);
        let xobjects = conteudo::dicionario(doc, recursos.get(b"XObject").unwrap());
        xobjects.get(b"FM1").and_then(|o| o.as_reference()).ok()
    };
    assert_eq!(recurso_form(&copia_doc, 2), Some(form_id));
    assert_ne!(recurso_form(&copia_doc, 1), Some(form_id));
    let tudo = texto_todos_objetos(&copia_doc);
    assert!(tudo.contains("Texto do formulario"), "{tudo}");
}

#[test]
fn texto_em_form_atravessando_area_e_erro_claro() {
    let pasta = pasta("form-atravessa");
    let (mut doc, _) = documento_com_form(1);
    let original = pasta.join("original.pdf");
    doc.save(&original).unwrap();

    // Área estreita no começo da linha longa do form: remover
    // o grupo inteiro apagaria texto fora da área; cobrir
    // deixaria extraível. Erro claro, sem cópia parcial.
    let mut estado = Estado::default();
    estado.blocos.push(bloco(
        0,
        Retangulo::new(56.0, 155.0, 50.0, 30.0),
        "Texto",
        "Novo",
    ));
    let copia = pasta.join("copia.pdf");
    assert!(pdf_copia::salvar_copia(&original, &copia, &estado).is_err());
    assert!(!copia.exists());
}

#[test]
fn texto_invisivel_tr3_nao_aparece_nem_sobra_sob_edicao() {
    let pasta = pasta("tr3");
    let conteudo = format!(
        "3 Tr BT /F1 12 Tf 56 700 Td (Oculto um) Tj 0 -16 Td (Oculto dois) Tj ET\n{}",
        texto_op(56.0, 300.0, 12.0, "Texto visivel")
    );
    let (mut doc, _) = montar(vec![PaginaTeste::nova(&conteudo)]);
    let original = pasta.join("original.pdf");
    doc.save(&original).unwrap();

    // Edita só a primeira linha oculta: a segunda continua
    // invisível (o Tr do prefixo não se perde na reconstrução).
    let mut estado = Estado::default();
    estado.blocos.push(bloco(
        0,
        Retangulo::new(56.0, 125.0, 300.0, 20.0),
        "Oculto um",
        "Editado um",
    ));
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let copia_doc = Document::load(&copia).unwrap();
    let pagina_id = copia_doc.get_pages()[&1];
    let grupos = conteudo::grupos_da_pagina(&copia_doc, pagina_id);
    let oculto_dois = grupos
        .iter()
        .filter(|g| g.tipo == conteudo::Tipo::Texto)
        .find(|g| {
            g.ops.iter().any(|op| {
                op.operands.iter().any(|o| {
                    matches!(o, Object::String(bytes, _) if String::from_utf8_lossy(bytes).contains("Oculto dois"))
                })
            })
        })
        .expect("grupo Oculto dois sumiu");
    assert!(oculto_dois.invisivel, "texto Tr3 virou visível na cópia");
    let tudo = texto_todos_objetos(&copia_doc);
    assert!(!tudo.contains("Oculto um"), "oculto editado sobrou");

    // Apagar o bloco oculto inteiro: nada sobra extraível.
    let mut estado2 = Estado::default();
    estado2.blocos.push(bloco(
        0,
        Retangulo::new(56.0, 125.0, 300.0, 40.0),
        "Oculto um\nOculto dois",
        "",
    ));
    let copia2 = pasta.join("copia2.pdf");
    pdf_copia::salvar_copia(&original, &copia2, &estado2).unwrap();
    let copia2_doc = Document::load(&copia2).unwrap();
    let tudo2 = texto_todos_objetos(&copia2_doc);
    assert!(!tudo2.contains("Oculto"), "texto oculto apagado sobrou");
    assert!(tudo2.contains("Texto visivel"));
}

// ---------------------------------------------------------------------
// (5) CropBox deslocado + rotação no reflow
// ---------------------------------------------------------------------

#[test]
fn cropbox_deslocado_e_rotacao_estoura_pra_pagina_extra() {
    let pasta = pasta("crop-rotate");
    // MediaBox 612x792, CropBox deslocado [72 72 540 720],
    // Rotate 90. Em coordenadas do conteúdo: topo visível
    // y=72, fundo visível y=720 (não 792).
    let mut pagina = PaginaTeste::nova(
        "BT /F1 12 Tf 100 140 Td (Paragrafo perto do fundo) Tj ET\n\
         BT /F1 12 Tf 100 92 Td (Texto abaixo do paragrafo) Tj ET\n",
    );
    pagina.media = [0.0, 0.0, 612.0, 792.0];
    pagina.crop = Some([72.0, 72.0, 540.0, 720.0]);
    pagina.rotacao = 90;
    let (mut doc, _) = montar(vec![pagina]);
    let original = pasta.join("original.pdf");
    doc.save(&original).unwrap();

    // Bloco nas coordenadas da tela (exibida, rotacionada):
    // conteúdo (100, 645, 300, 36) convertido pra tela.
    let caixa = conteudo::CaixaPagina {
        media: (612.0, 792.0),
        crop: (72.0, 72.0, 540.0, 720.0),
        rotacao: 90,
    };
    let area_tela = caixa.para_tela(Retangulo::new(100.0, 645.0, 300.0, 36.0));
    let mut estado = Estado::default();
    estado.blocos.push(bloco(
        0,
        area_tela,
        "Paragrafo perto do fundo",
        "Linha nova um\nLinha nova dois\nLinha nova tres\nLinha nova quatro\nLinha nova cinco\nLinha nova seis",
    ));
    let copia = pasta.join("copia.pdf");
    let relatorio = pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    assert!(relatorio.paginas_novas >= 1, "não estourou pra extra");

    let copia_doc = Document::load(&copia).unwrap();
    assert_eq!(copia_doc.get_pages().len(), 2);
    let pagina1 = copia_doc.extract_text(&[1]).unwrap_or_default();
    let pagina2 = copia_doc.extract_text(&[2]).unwrap_or_default();
    // Vizinho fica na página 1; só as linhas do bloco
    // editado que estouram vão pra extra.
    assert!(
        pagina1.contains("Texto abaixo do paragrafo"),
        "vizinho sumiu da página 1: {pagina1}"
    );
    assert!(
        pagina2.contains("Linha nova"),
        "estouro do editado não foi pra extra: p1={pagina1:?} p2={pagina2:?}"
    );
    // Página extra herda CropBox e Rotate.
    let extra_id = copia_doc.get_pages()[&2];
    let caixa_extra = conteudo::caixa_pagina(&copia_doc, extra_id);
    assert_eq!(caixa_extra.crop, (72.0, 72.0, 540.0, 720.0));
    assert_eq!(caixa_extra.rotacao, 90);
    // Nenhum grupo de texto da página 1 nasce abaixo do fundo
    // visível (720 em coordenadas do conteúdo).
    let pagina1_id = copia_doc.get_pages()[&1];
    for grupo in conteudo::grupos_da_pagina(&copia_doc, pagina1_id) {
        if grupo.tipo == conteudo::Tipo::Texto
            && let Some(area) = grupo.area
        {
            assert!(
                area.baixo() <= 721.0,
                "texto abaixo do fundo visível: {area:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------
// (6) Fluxo corrompido: erro claro ou preservar, nunca parcial
// ---------------------------------------------------------------------

#[test]
fn fluxo_corrompido_nao_reconstroi_parcial() {
    let pasta = pasta("fluxo-corrompido");

    // a) Flate que não abre + bloco editado: erro, sem cópia.
    let (mut doc, _) = montar(vec![PaginaTeste::nova(&texto_op(
        56.0,
        100.0,
        12.0,
        "Texto ficticio",
    ))]);
    let pagina_id = doc.get_pages()[&1];
    let conteudo_id = doc
        .get_object(pagina_id)
        .and_then(|o| o.as_dict())
        .unwrap()
        .get(b"Contents")
        .and_then(|o| o.as_reference())
        .unwrap();
    if let Ok(fluxo) = doc
        .get_object_mut(conteudo_id)
        .and_then(|o| o.as_stream_mut())
    {
        fluxo.set_content(b"isto nao e flate de verdade".to_vec());
        fluxo
            .dict
            .set("Filter", Object::Name(b"FlateDecode".to_vec()));
    }
    let original = pasta.join("flate.pdf");
    doc.save(&original).unwrap();

    let mut estado = Estado::default();
    estado.blocos.push(bloco(
        0,
        Retangulo::new(56.0, 90.0, 300.0, 20.0),
        "Texto ficticio",
        "Texto editado",
    ));
    let copia = pasta.join("copia.pdf");
    assert!(pdf_copia::salvar_copia(&original, &copia, &estado).is_err());
    assert!(!copia.exists(), "salvou página parcial calado");

    // Preencher (overlay) também não chuta CTM de fluxo quebrado.
    let mut estado_campo = Estado::default();
    estado_campo.campos.push(campo(
        0,
        Retangulo::new(150.0, 200.0, 300.0, 18.0),
        "",
        "Preenchido",
    ));
    assert!(pdf_copia::salvar_copia(&original, &copia, &estado_campo).is_err());
    assert!(!copia.exists());

    // Sem edição nenhuma: preserva como está.
    let copia_preservada = pasta.join("preservada.pdf");
    pdf_copia::salvar_copia(&original, &copia_preservada, &Estado::default()).unwrap();
    assert!(copia_preservada.exists());

    // b) Fluxo truncado (BT sem ET) + edição: erro claro.
    let (mut doc2, _) = montar(vec![PaginaTeste::nova(
        "BT /F1 12 Tf 56 700 Td (Texto truncado) Tj\n",
    )]);
    let truncado = pasta.join("truncado.pdf");
    doc2.save(&truncado).unwrap();
    assert!(pdf_copia::salvar_copia(&truncado, &copia, &estado).is_err());
    assert!(!copia.exists());

    // c) Operador desconhecido no meio do fluxo + edição: erro.
    let conteudo = format!(
        "{}1 2 OPERADORINVENTADO\n{}",
        texto_op(56.0, 100.0, 12.0, "Texto ficticio"),
        texto_op(56.0, 140.0, 12.0, "Outro texto")
    );
    let (mut doc3, _) = montar(vec![PaginaTeste::nova(&conteudo)]);
    let inventado = pasta.join("inventado.pdf");
    doc3.save(&inventado).unwrap();
    assert!(pdf_copia::salvar_copia(&inventado, &copia, &estado).is_err());
    assert!(!copia.exists());
}
