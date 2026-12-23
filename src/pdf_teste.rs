//! PDF fictício de teste: ficha com linhas, caixinhas, parágrafos
//! e uma imagem. Nenhum dado real.

use crate::pdf_copia::codificar;
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, Stream, StringFormat};
use std::path::Path;

mod fixtures;
pub use fixtures::*;

fn real(v: f64) -> Object {
    Object::Real(v)
}

struct Desenho {
    ops: Vec<Operation>,
}
impl Desenho {
    fn op(&mut self, operador: &str, operandos: Vec<Object>) {
        self.ops.push(Operation::new(operador, operandos));
    }
    fn texto(&mut self, x: f64, y_topo: f64, tamanho: f64, fonte: &str, texto: &str) {
        self.op("BT", vec![]);
        self.op(
            "Tf",
            vec![Object::Name(fonte.as_bytes().to_vec()), real(tamanho)],
        );
        self.op("Td", vec![real(x), real(842.0 - y_topo)]);
        self.op(
            "Tj",
            vec![Object::String(codificar(texto), StringFormat::Literal)],
        );
        self.op("ET", vec![]);
    }
    fn linha(&mut self, x1: f64, y: f64, x2: f64) {
        self.op("m", vec![real(x1), real(842.0 - y)]);
        self.op("l", vec![real(x2), real(842.0 - y)]);
        self.op("S", vec![]);
    }
}

pub fn criar_ficha(destino: &Path) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let mut d = Desenho { ops: Vec::new() };

    d.texto(56.0, 64.0, 18.0, "F2", "Ficha de atendimento (fictícia)");
    d.texto(
        56.0,
        88.0,
        11.0,
        "F1",
        "Documento de teste do BigPDFEditor. Nenhum dado real aqui.",
    );

    let campos = [
        ("Nome:", 130.0),
        ("Endereço:", 166.0),
        ("Telefone:", 202.0),
        ("Cidade:", 238.0),
        ("Data:", 274.0),
    ];
    for (rotulo, y) in campos {
        d.texto(56.0, y, 12.0, "F1", rotulo);
        d.linha(150.0, y + 3.0, 539.0);
    }

    d.texto(56.0, 316.0, 12.0, "F1", "Tipo de serviço:");
    d.texto(56.0, 340.0, 12.0, "F1", "[ ] Elétrica");
    d.texto(180.0, 340.0, 12.0, "F1", "[ ] Hidráulica");
    d.texto(320.0, 340.0, 12.0, "F1", "[ ] Informática");

    d.texto(56.0, 386.0, 12.0, "F2", "Declaração");
    let paragrafo = [
        "Declaro que as informações prestadas nesta ficha são verdadeiras e que",
        "autorizo o contato pelos meios informados acima para tratar do serviço",
        "solicitado, sem compromisso de contratação imediata.",
    ];
    for (i, linha) in paragrafo.iter().enumerate() {
        d.texto(56.0, 410.0 + i as f64 * 16.0, 12.0, "F1", linha);
    }
    let seguinte = [
        "Este parágrafo vem depois da declaração e deve ser empurrado para",
        "baixo quando a declaração crescer, ou puxado para cima quando ela",
        "encolher. Se estourar a folha, continua em página nova.",
    ];
    for (i, linha) in seguinte.iter().enumerate() {
        d.texto(56.0, 478.0 + i as f64 * 16.0, 12.0, "F1", linha);
    }

    d.texto(56.0, 560.0, 12.0, "F1", "Assinatura:");
    d.linha(150.0, 563.0, 400.0);

    // Imagem fictícia: quadrado com degradê azul.
    let (larg, alt) = (64u32, 48u32);
    let mut pixels = Vec::new();
    for y in 0..alt {
        for x in 0..larg {
            pixels.extend_from_slice(&[(x * 4) as u8, 80, (255 - y * 4) as u8]);
        }
    }
    let mut img_dict = Dictionary::new();
    img_dict.set("Type", Object::Name(b"XObject".to_vec()));
    img_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    img_dict.set("Width", Object::Integer(larg as i64));
    img_dict.set("Height", Object::Integer(alt as i64));
    img_dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    img_dict.set("BitsPerComponent", Object::Integer(8));
    let mut img_fluxo = Stream::new(img_dict, pixels);
    let _ = img_fluxo.compress();
    let img_id = doc.add_object(Object::Stream(img_fluxo));

    d.op("q", vec![]);
    d.op(
        "cm",
        vec![
            real(128.0),
            real(0.0),
            real(0.0),
            real(96.0),
            real(411.0),
            real(842.0 - 700.0),
        ],
    );
    d.op("Do", vec![Object::Name(b"IMG1".to_vec())]);
    d.op("Q", vec![]);
    d.texto(411.0, 716.0, 10.0, "F1", "Imagem de teste");

    let conteudo = Content { operations: d.ops };
    let bytes = conteudo.encode().map_err(|e| e.to_string())?;
    let mut fluxo = Stream::new(Dictionary::new(), bytes);
    let _ = fluxo.compress();
    let fluxo_id = doc.add_object(Object::Stream(fluxo));

    let fonte = |doc: &mut Document, nome: &str| {
        let mut dict = Dictionary::new();
        dict.set("Type", Object::Name(b"Font".to_vec()));
        dict.set("Subtype", Object::Name(b"Type1".to_vec()));
        dict.set("BaseFont", Object::Name(nome.as_bytes().to_vec()));
        dict.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
        doc.add_object(Object::Dictionary(dict))
    };
    let f1 = fonte(&mut doc, "Helvetica");
    let f2 = fonte(&mut doc, "Helvetica-Bold");

    let mut fontes = Dictionary::new();
    fontes.set("F1", Object::Reference(f1));
    fontes.set("F2", Object::Reference(f2));
    let mut xobj = Dictionary::new();
    xobj.set("IMG1", Object::Reference(img_id));
    let mut recursos = Dictionary::new();
    recursos.set("Font", Object::Dictionary(fontes));
    recursos.set("XObject", Object::Dictionary(xobj));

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

    doc.save(destino)
        .map_err(|e| format!("Não consegui criar o PDF de teste: {e}"))?;
    Ok(())
}

fn fonte_padrao(doc: &mut Document, nome: &str) -> lopdf::ObjectId {
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"Font".to_vec()));
    dict.set("Subtype", Object::Name(b"Type1".to_vec()));
    dict.set("BaseFont", Object::Name(nome.as_bytes().to_vec()));
    dict.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
    doc.add_object(Object::Dictionary(dict))
}

fn finalizar(
    doc: &mut Document,
    d: Desenho,
    recursos: Dictionary,
    anotacoes: Vec<Object>,
    acroform: Option<Dictionary>,
    destino: &Path,
) -> Result<(), String> {
    let conteudo = Content { operations: d.ops };
    let bytes = conteudo.encode().map_err(|e| e.to_string())?;
    let mut fluxo = Stream::new(Dictionary::new(), bytes);
    let _ = fluxo.compress();
    let fluxo_id = doc.add_object(Object::Stream(fluxo));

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
    if !anotacoes.is_empty() {
        pagina.set("Annots", Object::Array(anotacoes));
    }
    let pagina_id = doc.add_object(Object::Dictionary(pagina));

    let mut pages = Dictionary::new();
    pages.set("Type", Object::Name(b"Pages".to_vec()));
    pages.set("Kids", Object::Array(vec![Object::Reference(pagina_id)]));
    pages.set("Count", Object::Integer(1));
    doc.objects.insert(pages_id, Object::Dictionary(pages));

    let mut catalogo = Dictionary::new();
    catalogo.set("Type", Object::Name(b"Catalog".to_vec()));
    catalogo.set("Pages", Object::Reference(pages_id));
    if let Some(formulario) = acroform {
        catalogo.set("AcroForm", Object::Dictionary(formulario));
    }
    let catalogo_id = doc.add_object(Object::Dictionary(catalogo));
    doc.trailer.set("Root", Object::Reference(catalogo_id));
    doc.save(destino)
        .map_err(|e| format!("Não consegui criar o PDF de teste: {e}"))?;
    Ok(())
}

fn recursos_f1(doc: &mut Document) -> Dictionary {
    let f1 = fonte_padrao(doc, "Helvetica");
    let mut fontes = Dictionary::new();
    fontes.set("F1", Object::Reference(f1));
    let mut recursos = Dictionary::new();
    recursos.set("Font", Object::Dictionary(fontes));
    recursos
}

impl Desenho {
    fn retangulo(&mut self, x: f64, y_topo: f64, largura: f64, altura: f64) {
        self.op(
            "re",
            vec![
                real(x),
                real(842.0 - (y_topo + altura)),
                real(largura),
                real(altura),
            ],
        );
        self.op("S", vec![]);
    }
}

/// Parágrafo com linha, tabela e texto abaixo — pra provar que o
/// vetorial desce junto quando o parágrafo cresce (e estoura).
pub fn criar_com_tabela(destino: &Path) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let mut d = Desenho { ops: Vec::new() };
    d.texto(56.0, 80.0, 14.0, "F1", "Documento com tabela (fictício)");
    let paragrafo = [
        "Este parágrafo vai ser editado e crescer bastante, empurrando",
        "tudo que vem abaixo dele: a linha, a tabela e o texto final.",
    ];
    for (i, linha) in paragrafo.iter().enumerate() {
        d.texto(56.0, 120.0 + i as f64 * 16.0, 12.0, "F1", linha);
    }
    // Linha horizontal abaixo do parágrafo (y=170).
    d.linha(56.0, 170.0, 539.0);
    // Tabela simples: 2 linhas x 2 colunas, a partir de y=190.
    for linha_i in 0..2 {
        for coluna in 0..2 {
            d.retangulo(
                56.0 + coluna as f64 * 240.0,
                190.0 + linha_i as f64 * 30.0,
                240.0,
                30.0,
            );
        }
    }
    d.texto(66.0, 202.0, 11.0, "F1", "Item");
    d.texto(306.0, 202.0, 11.0, "F1", "Valor");
    d.texto(66.0, 232.0, 11.0, "F1", "Serviço fictício");
    d.texto(306.0, 232.0, 11.0, "F1", "R$ 100,00");
    d.texto(
        56.0,
        290.0,
        12.0,
        "F1",
        "Texto depois da tabela, também desce.",
    );
    let recursos = recursos_f1(&mut doc);
    finalizar(&mut doc, d, recursos, Vec::new(), None, destino)
}

/// AcroForm real + underscore + caixinha desenhada + célula vazia
/// + linha desenhada com rótulo acima.
pub fn criar_acroform_e_desenhos(destino: &Path) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let mut d = Desenho { ops: Vec::new() };
    d.texto(56.0, 70.0, 14.0, "F1", "Formulário misto (fictício)");
    // Underscore.
    d.texto(56.0, 120.0, 12.0, "F1", "Apelido: ____________________");
    // Linha desenhada com rótulo acima.
    d.texto(56.0, 170.0, 12.0, "F1", "Observações");
    d.linha(56.0, 206.0, 400.0);
    // Caixinha vetorial + rótulo à direita.
    d.retangulo(56.0, 240.0, 13.0, 13.0);
    d.texto(76.0, 242.0, 12.0, "F1", "Aceito os termos");
    // Célula de tabela vazia com rótulo à esquerda.
    d.texto(56.0, 296.0, 12.0, "F1", "Cidade");
    d.retangulo(150.0, 288.0, 220.0, 28.0);
    // Parágrafo comum (não pode virar campo).
    d.texto(
        56.0,
        360.0,
        12.0,
        "F1",
        "Este é um parágrafo comum do documento, sem campo nenhum aqui.",
    );
    d.texto(
        56.0,
        378.0,
        12.0,
        "F1",
        "Ele só existe pra conferir que a detecção não inventa campo.",
    );

    // Widgets AcroForm: texto e caixinha.
    let widget = |doc: &mut Document, nome: &str, tipo: &str, rect: [f64; 4]| {
        let mut dict = Dictionary::new();
        dict.set("Type", Object::Name(b"Annot".to_vec()));
        dict.set("Subtype", Object::Name(b"Widget".to_vec()));
        dict.set("FT", Object::Name(tipo.as_bytes().to_vec()));
        dict.set(
            "T",
            Object::String(nome.as_bytes().to_vec(), lopdf::StringFormat::Literal),
        );
        dict.set(
            "Rect",
            Object::Array(rect.iter().map(|v| real(*v)).collect()),
        );
        doc.add_object(Object::Dictionary(dict))
    };
    // Rect em coordenadas do PDF (y de baixo pra cima).
    let campo_nome = widget(
        &mut doc,
        "nome_completo",
        "Tx",
        [150.0, 842.0 - 500.0, 450.0, 842.0 - 478.0],
    );
    let caixa_aceite = widget(
        &mut doc,
        "aceite",
        "Btn",
        [56.0, 842.0 - 545.0, 71.0, 842.0 - 530.0],
    );
    d.texto(56.0, 482.0, 12.0, "F1", "Nome completo");
    d.texto(80.0, 532.0, 12.0, "F1", "Aceite");

    let mut formulario = Dictionary::new();
    formulario.set(
        "Fields",
        Object::Array(vec![
            Object::Reference(campo_nome),
            Object::Reference(caixa_aceite),
        ]),
    );
    let recursos = recursos_f1(&mut doc);
    finalizar(
        &mut doc,
        d,
        recursos,
        vec![
            Object::Reference(campo_nome),
            Object::Reference(caixa_aceite),
        ],
        Some(formulario),
        destino,
    )
}

/// Parágrafo com fonte do sistema embutida (não-padrão), pra provar
/// a reutilização da fonte original ao editar.
pub fn criar_com_fonte_embutida(destino: &Path) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let paragrafo = [
        "Declaração com fonte embutida e acentuação: coração, açúcar,",
        "informações e serviço. Editar mantendo a mesma fonte é o teste.",
    ];
    let texto_todo = paragrafo.join(" ");
    let (fonte_id, pronta) = crate::fonte::embutir_sistema(
        &mut doc,
        crate::modelo::Familia::ComSerifa,
        false,
        false,
        &format!("{texto_todo} çãõéíúàâêôü ÇÃÕÉÍÚÀÂÊÔÜ 0123456789.,:;!?()R$"),
    )
    .ok_or("Nenhuma fonte do sistema encontrada pra embutir.")?;

    let mut d = Desenho { ops: Vec::new() };
    for (i, linha) in paragrafo.iter().enumerate() {
        d.op("BT", vec![]);
        d.op("Tf", vec![Object::Name(b"F1".to_vec()), real(13.0)]);
        d.op(
            "Td",
            vec![real(56.0), real(842.0 - (140.0 + i as f64 * 18.0))],
        );
        d.op(
            "Tj",
            vec![Object::String(
                pronta.codificador.codificar(linha),
                lopdf::StringFormat::Hexadecimal,
            )],
        );
        d.op("ET", vec![]);
    }
    // Texto seguinte, na mesma fonte embutida (recurso único F1).
    d.op("BT", vec![]);
    d.op("Tf", vec![Object::Name(b"F1".to_vec()), real(12.0)]);
    d.op("Td", vec![real(56.0), real(842.0 - 220.0)]);
    d.op(
        "Tj",
        vec![Object::String(
            pronta
                .codificador
                .codificar("Texto seguinte, também desce."),
            lopdf::StringFormat::Hexadecimal,
        )],
    );
    d.op("ET", vec![]);
    let mut fontes = Dictionary::new();
    fontes.set("F1", Object::Reference(fonte_id));
    let mut recursos = Dictionary::new();
    recursos.set("Font", Object::Dictionary(fontes));
    finalizar(&mut doc, d, recursos, Vec::new(), None, destino)
}

/// PDF fictício com muitas páginas (estresse de abertura/cache).
pub fn criar_muitas_paginas(destino: &Path, total: usize) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let recursos = recursos_f1(&mut doc);
    let pages_id = doc.new_object_id();
    let mut filhos = Vec::new();
    for numero in 1..=total {
        let mut d = Desenho { ops: Vec::new() };
        d.texto(
            56.0,
            80.0,
            14.0,
            "F1",
            &format!("Página fictícia {numero} de {total}"),
        );
        d.texto(56.0, 130.0, 12.0, "F1", "Nome:");
        d.linha(150.0, 133.0, 539.0);
        let conteudo = Content { operations: d.ops };
        let bytes = conteudo.encode().map_err(|e| e.to_string())?;
        let mut fluxo = Stream::new(Dictionary::new(), bytes);
        let _ = fluxo.compress();
        let fluxo_id = doc.add_object(Object::Stream(fluxo));
        let mut pagina = Dictionary::new();
        pagina.set("Type", Object::Name(b"Page".to_vec()));
        pagina.set("Parent", Object::Reference(pages_id));
        pagina.set(
            "MediaBox",
            Object::Array(vec![real(0.0), real(0.0), real(595.0), real(842.0)]),
        );
        pagina.set("Resources", Object::Dictionary(recursos.clone()));
        pagina.set("Contents", Object::Reference(fluxo_id));
        filhos.push(Object::Reference(
            doc.add_object(Object::Dictionary(pagina)),
        ));
    }
    let mut pages = Dictionary::new();
    pages.set("Type", Object::Name(b"Pages".to_vec()));
    pages.set("Kids", Object::Array(filhos));
    pages.set("Count", Object::Integer(total as i64));
    doc.objects.insert(pages_id, Object::Dictionary(pages));
    let mut catalogo = Dictionary::new();
    catalogo.set("Type", Object::Name(b"Catalog".to_vec()));
    catalogo.set("Pages", Object::Reference(pages_id));
    let catalogo_id = doc.add_object(Object::Dictionary(catalogo));
    doc.trailer.set("Root", Object::Reference(catalogo_id));
    doc.save(destino).map_err(|e| e.to_string())?;
    Ok(())
}

/// Ficha fictícia com a página rotacionada (Rotate 90).
pub fn criar_rotacionada(destino: &Path) -> Result<(), String> {
    criar_ficha(destino)?;
    let mut doc = crate::cifrado::carregar_documento(destino)?;
    let pagina_id = *doc
        .get_pages()
        .get(&1)
        .ok_or_else(|| "sem página".to_string())?;
    if let Ok(pagina) = doc.get_object_mut(pagina_id).and_then(|o| o.as_dict_mut()) {
        pagina.set("Rotate", Object::Integer(90));
    }
    doc.save(destino).map_err(|e| e.to_string())?;
    Ok(())
}
