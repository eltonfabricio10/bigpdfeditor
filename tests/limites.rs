//! Provas dos limites corrigidos: vetorial desce junto, fonte fiel,
//! detecção pela estrutura e imagem pelo objeto original.

use bigpdfeditor::conteudo::{self, Tipo};
use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao_pdf, fonte, pdf_copia, pdf_teste};
use std::path::PathBuf;

fn pasta(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-limites-{nome}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

fn formato_bloco() -> Formatacao {
    Formatacao {
        cor: Cor::PRETO,
        tamanho: 12.0,
        ..Formatacao::default()
    }
}

fn grupos_pagina(caminho: &PathBuf, pagina: u32) -> Vec<conteudo::Grupo> {
    let doc = lopdf::Document::load(caminho).unwrap();
    let paginas = doc.get_pages();
    conteudo::grupos_da_pagina(&doc, paginas[&pagina])
}

fn texto_todo(caminho: &PathBuf) -> String {
    let doc = lopdf::Document::load(caminho).unwrap();
    (1..=doc.get_pages().len() as u32)
        .map(|p| doc.extract_text(&[p]).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

// A) Vetorial abaixo do parágrafo desce junto.
#[test]
fn vetorial_abaixo_fica_parado() {
    let pasta = pasta("vetorial");
    let original = pasta.join("tabela.pdf");
    let copia = pasta.join("tabela-copia.pdf");
    pdf_teste::criar_com_tabela(&original).unwrap();

    let paragrafo = "Este parágrafo vai ser editado e crescer bastante, empurrando tudo que vem abaixo dele: a linha, a tabela e o texto final.";
    let mut estado = Estado::default();
    estado.blocos.push(Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 108.0, 483.0, 36.0),
        texto_original: paragrafo.into(),
        texto: format!("{} {} {}", paragrafo, paragrafo, paragrafo),
        formato: formato_bloco(),
        formato_original: formato_bloco(),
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
    });
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();

    let grupos = grupos_pagina(&copia, 1);
    // Vizinho não mexe: linha continua em y=170.
    let linha_y = grupos
        .iter()
        .flat_map(|g| &g.segmentos)
        .filter(|s| (s.x2 - s.x1).abs() > 400.0 && (s.y2 - s.y1).abs() < 2.0)
        .map(|s| s.y1)
        .fold(f64::MAX, f64::min);
    assert!((linha_y - 170.0).abs() < 3.0, "linha mexeu: y={linha_y}");
    // A tabela também fica (topo em y=190).
    let tabela_y = grupos
        .iter()
        .filter(|g| g.tipo == Tipo::Caminho)
        .filter_map(|g| g.area)
        .filter(|a| a.largura > 200.0 && a.altura > 20.0)
        .map(|a| a.y)
        .fold(f64::MAX, f64::min);
    assert!((tabela_y - 190.0).abs() < 3.0, "tabela mexeu: y={tabela_y}");
    assert!(
        (tabela_y - linha_y - 20.0).abs() < 3.0,
        "distância linha-tabela mudou: linha {linha_y}, tabela {tabela_y}"
    );
    // E o texto depois da tabela continua lá, uma vez só.
    let texto = texto_todo(&copia);
    assert_eq!(
        texto.matches("Texto depois da tabela").count(),
        1,
        "{texto}"
    );
    assert_eq!(texto.matches("Serviço fictício").count(), 1, "{texto}");
}

#[test]
fn vetorial_estoura_pra_pagina_nova_sem_duplicar() {
    let pasta = pasta("vetorial-estouro");
    let original = pasta.join("tabela.pdf");
    let copia = pasta.join("tabela-copia.pdf");
    pdf_teste::criar_com_tabela(&original).unwrap();

    let paragrafo =
        "Este parágrafo vai ser editado e crescer bastante, empurrando tudo que vem abaixo dele.";
    let mut estado = Estado::default();
    estado.blocos.push(Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 108.0, 483.0, 36.0),
        texto_original: paragrafo.into(),
        texto: paragrafo.repeat(70),
        formato: formato_bloco(),
        formato_original: formato_bloco(),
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
    });
    let relatorio = pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    assert!(relatorio.paginas_novas >= 1);

    let doc = lopdf::Document::load(&copia).unwrap();
    assert!(doc.get_pages().len() >= 2);
    // A tabela fica na primeira: só o bloco editado estoura.
    let grupos1 = grupos_pagina(&copia, 1);
    let tabela_na_1 = grupos1
        .iter()
        .filter(|g| g.tipo == Tipo::Caminho)
        .filter_map(|g| g.area)
        .any(|a| a.largura > 200.0 && a.altura > 20.0);
    assert!(tabela_na_1, "tabela tinha que ficar na primeira");
    let grupos2 = grupos_pagina(&copia, 2);
    let tabela_na_2 = grupos2
        .iter()
        .filter(|g| g.tipo == Tipo::Caminho)
        .filter_map(|g| g.area)
        .any(|a| a.largura > 200.0 && a.altura > 20.0);
    assert!(!tabela_na_2, "tabela não podia ir pra página nova");
    let texto = texto_todo(&copia);
    assert_eq!(texto.matches("Serviço fictício").count(), 1, "{texto}");
    assert_eq!(
        texto.matches("Texto depois da tabela").count(),
        1,
        "{texto}"
    );
}

// B) Fonte fiel: reutiliza a original embutida.
#[test]
fn fonte_original_embutida_e_reutilizada() {
    let pasta = pasta("fonte-original");
    let original = pasta.join("fonte.pdf");
    let copia = pasta.join("fonte-copia.pdf");
    pdf_teste::criar_com_fonte_embutida(&original).unwrap();

    let mut formato = formato_bloco();
    formato.familia = Familia::ComSerifa;
    formato.tamanho = 13.0;
    let mut estado = Estado::default();
    estado.blocos.push(Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 128.0, 483.0, 40.0),
        texto_original: "Declaração com fonte embutida e acentuação: coração, açúcar,".into(),
        texto: "Declaração refeita com coração, açúcar, informações, serviço e ação.".into(),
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
    });
    let relatorio = pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    assert!(
        relatorio.fontes.iter().any(|f| f.starts_with("original|")),
        "fontes: {:?}",
        relatorio.fontes
    );
    // O texto redesenhado decodifica de volta com os acentos certos,
    // usando o ToUnicode da própria fonte original.
    let decodificado = decodificar_texto_cid(&copia);
    assert!(
        decodificado.contains("coração") && decodificado.contains("açúcar"),
        "decodificado: {decodificado}"
    );
}

// B) Sem fonte original reaproveitável, embute a do sistema.
#[test]
fn fonte_do_sistema_e_embutida_quando_precisa() {
    let pasta = pasta("fonte-embutida");
    let original = pasta.join("ficha.pdf");
    let copia = pasta.join("ficha-copia.pdf");
    pdf_teste::criar_ficha(&original).unwrap();

    // Usuário trocou pra serifa: não é a Helvetica original,
    // então embute a Liberation Serif do sistema.
    let mut formato = formato_bloco();
    formato.familia = Familia::ComSerifa;
    let mut estado = Estado::default();
    estado.blocos.push(Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 398.0, 483.0, 48.0),
        texto_original: "Declaro que as informações prestadas nesta ficha são verdadeiras".into(),
        texto: "Declaro, com coração e açúcar, que as informações são verdadeiras.".into(),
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
    });
    let relatorio = pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    assert!(
        relatorio.fontes.iter().any(|f| f.starts_with("sistema|")),
        "fontes: {:?}",
        relatorio.fontes
    );
    // Tem arquivo de fonte embutido na cópia.
    let doc = lopdf::Document::load(&copia).unwrap();
    let tem_fontfile = doc
        .objects
        .values()
        .any(|o| o.as_dict().map(|d| d.has(b"FontFile2")).unwrap_or(false));
    assert!(tem_fontfile, "cópia sem FontFile2 embutido");
    let decodificado = decodificar_texto_cid(&copia);
    assert!(
        decodificado.contains("coração") && decodificado.contains("açúcar"),
        "decodificado: {decodificado}"
    );
}

/// Decodifica os Tj de fonte CID da primeira página usando o
/// ToUnicode de cada fonte — prova de que o texto é extraível.
fn decodificar_texto_cid(caminho: &PathBuf) -> String {
    let doc = lopdf::Document::load(caminho).unwrap();
    let paginas = doc.get_pages();
    let pagina_id = paginas[&1];
    let recursos = conteudo::recursos_pagina(&doc, pagina_id);
    let fontes = recursos
        .get(b"Font")
        .map(|f| conteudo::dicionario(&doc, f))
        .unwrap_or_default();
    let mut mapas: std::collections::HashMap<String, std::collections::HashMap<Vec<u8>, char>> =
        std::collections::HashMap::new();
    for (nome, objeto) in fontes.iter() {
        let dict = conteudo::dicionario(&doc, objeto);
        if let Ok(tounicode) = dict.get(b"ToUnicode")
            && let Ok(fluxo) = conteudo::resolver(&doc, tounicode).as_stream()
            && let Ok(bytes) = fluxo.decompressed_content()
        {
            let mapa = fonte::ler_tounicode(&String::from_utf8_lossy(&bytes));
            mapas.insert(
                String::from_utf8_lossy(nome).to_string(),
                mapa.into_iter().map(|(c, codigo)| (codigo, c)).collect(),
            );
        }
    }
    let bytes = doc.get_page_content(pagina_id);
    let conteudo = lopdf::content::Content::decode(&bytes).unwrap();
    let mut saida = String::new();
    let mut fonte_atual = String::new();
    for op in &conteudo.operations {
        match op.operator.as_str() {
            "Tf" => {
                fonte_atual = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .map(|n| String::from_utf8_lossy(n).to_string())
                    .unwrap_or_default();
            }
            "Tj" => {
                if let (Some(mapa), Some(lopdf::Object::String(bytes, _))) =
                    (mapas.get(&fonte_atual), op.operands.first())
                {
                    for par in bytes.as_chunks::<2>().0 {
                        if let Some(c) = mapa.get(&par.to_vec()) {
                            saida.push(*c);
                        }
                    }
                    saida.push(' ');
                }
            }
            _ => {}
        }
    }
    saida
}

// C) Detecção pela estrutura do PDF.
#[test]
fn deteccao_acroform_underscore_desenho_e_celula() {
    let pasta = pasta("deteccao");
    let original = pasta.join("formulario.pdf");
    pdf_teste::criar_acroform_e_desenhos(&original).unwrap();

    // Linhas como o Poppler entregaria (posição aproximada).
    let linha = |texto: &str, x: f64, y: f64, largura: f64| LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(x, y, largura, 12.0),
        tamanho: 12.0,
    };
    let linhas = vec![
        linha("Formulário misto (fictício)", 56.0, 58.0, 200.0),
        linha("Apelido: ____________________", 56.0, 110.0, 300.0),
        linha("Observações", 56.0, 160.0, 90.0),
        linha("Aceito os termos", 76.0, 232.0, 110.0),
        linha("Cidade", 56.0, 288.0, 45.0),
        linha(
            "Este é um parágrafo comum do documento, sem campo nenhum aqui.",
            56.0,
            350.0,
            460.0,
        ),
        linha(
            "Ele só existe pra conferir que a detecção não inventa campo.",
            56.0,
            368.0,
            430.0,
        ),
        linha("Nome completo", 56.0, 472.0, 90.0),
        linha("Aceite", 80.0, 522.0, 45.0),
    ];
    let detectados = deteccao_pdf::detectar(&original, 0, &linhas, 595.0, Formatacao::default());
    let rotulos: Vec<&str> = detectados
        .campos
        .iter()
        .map(|c| c.rotulo.as_str())
        .collect();
    assert!(rotulos.contains(&"Nome completo"), "campos: {rotulos:?}");
    assert!(rotulos.contains(&"Apelido"), "campos: {rotulos:?}");
    assert!(rotulos.contains(&"Observações"), "campos: {rotulos:?}");
    assert!(rotulos.contains(&"Cidade"), "campos: {rotulos:?}");
    // AcroForm na posição certa.
    let nome = detectados
        .campos
        .iter()
        .find(|c| c.rotulo == "Nome completo")
        .unwrap();
    assert!((nome.area.x - 150.0).abs() < 2.0 && (nome.area.y - 478.0).abs() < 2.0);
    // Caixinhas: a desenhada e a do AcroForm.
    let caixinhas: Vec<&str> = detectados
        .caixinhas
        .iter()
        .map(|c| c.rotulo.as_str())
        .collect();
    assert!(
        caixinhas.contains(&"Aceito os termos"),
        "caixinhas: {caixinhas:?}"
    );
    assert!(caixinhas.contains(&"Aceite"), "caixinhas: {caixinhas:?}");
    // Nada inventado no parágrafo comum.
    assert!(
        detectados
            .campos
            .iter()
            .all(|c| c.area.y < 340.0 || c.area.y > 400.0),
        "campo inventado no parágrafo: {:?}",
        detectados.campos
    );
}

// D) Imagem original pelo objeto: mover, apagar, substituir.
fn bytes_imagens(caminho: &PathBuf) -> Vec<Vec<u8>> {
    let doc = lopdf::Document::load(caminho).unwrap();
    let mut imagens: Vec<Vec<u8>> = doc
        .objects
        .values()
        .filter_map(|o| match o {
            lopdf::Object::Stream(fluxo) => Some(fluxo),
            _ => None,
        })
        .filter(|fluxo| {
            fluxo
                .dict
                .get(b"Subtype")
                .and_then(|o| o.as_name())
                .map(|n| n == b"Image")
                .unwrap_or(false)
        })
        .map(|fluxo| fluxo.content.clone())
        .collect();
    imagens.sort();
    imagens
}

#[test]
fn imagem_original_move_pelo_objeto_sem_raster() {
    let pasta = pasta("imagem-mover");
    let original = pasta.join("ficha.pdf");
    let copia = pasta.join("ficha-copia.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let bytes_antes = bytes_imagens(&original);
    assert_eq!(bytes_antes.len(), 1);

    let imagens = deteccao_pdf::imagens(&original, 0);
    assert_eq!(imagens.len(), 1);
    let orig = imagens[0].clone();
    let nova_area = Retangulo::new(orig.area.x - 200.0, orig.area.y + 40.0, 96.0, 72.0);

    let mut estado = Estado::default();
    estado.imagens.push(Imagem {
        pagina: 0,
        area: nova_area,
        largura_px: 0,
        altura_px: 0,
        rgba: std::sync::Arc::from([] as [u8; 0]),
        original: Some(orig),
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
    });
    let relatorio = pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    assert_eq!(relatorio.imagens_originais, 1);

    // Mesmo objeto/bytes, nenhum recorte novo criado.
    assert_eq!(bytes_imagens(&copia), bytes_antes);
    // Na posição/tamanho novos.
    let grupos = grupos_pagina(&copia, 1);
    let imagem = grupos
        .iter()
        .find(|g| g.tipo == Tipo::Imagem)
        .expect("imagem sumiu da cópia");
    let area = imagem.area.unwrap();
    assert!(
        (area.x - nova_area.x).abs() < 2.0
            && (area.y - nova_area.y).abs() < 2.0
            && (area.largura - nova_area.largura).abs() < 2.0
            && (area.altura - nova_area.altura).abs() < 2.0,
        "área na cópia: {area:?}, esperada: {nova_area:?}"
    );
}

#[test]
fn imagem_original_apaga_e_substitui_pelo_objeto() {
    let pasta = pasta("imagem-apagar");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let orig = deteccao_pdf::imagens(&original, 0)[0].clone();

    // Apagar: a invocação some.
    let copia = pasta.join("apagada.pdf");
    let mut estado = Estado::default();
    estado.imagens.push(Imagem {
        pagina: 0,
        area: orig.area,
        largura_px: 0,
        altura_px: 0,
        rgba: std::sync::Arc::from([] as [u8; 0]),
        original: Some(orig.clone()),
        cobrir_original: None,
        cobrir_pagina: None,
        substituir: false,
        apagada: true,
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
    });
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    assert!(
        grupos_pagina(&copia, 1)
            .iter()
            .all(|g| g.tipo != Tipo::Imagem),
        "imagem apagada continua na cópia"
    );

    // Substituir: pixels novos no mesmo lugar/tamanho.
    let copia2 = pasta.join("substituida.pdf");
    let mut estado = Estado::default();
    estado.imagens.push(Imagem {
        pagina: 0,
        area: orig.area,
        largura_px: 2,
        altura_px: 2,
        rgba: [255, 0, 0, 255].repeat(4).into(),
        original: Some(orig.clone()),
        cobrir_original: None,
        cobrir_pagina: None,
        substituir: true,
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
    });
    pdf_copia::salvar_copia(&original, &copia2, &estado).unwrap();
    let grupos = grupos_pagina(&copia2, 1);
    let imagem = grupos
        .iter()
        .find(|g| g.tipo == Tipo::Imagem)
        .expect("imagem substituída sumiu");
    let area = imagem.area.unwrap();
    assert!((area.x - orig.area.x).abs() < 2.0 && (area.y - orig.area.y).abs() < 2.0);
    assert_ne!(
        bytes_imagens(&copia2),
        bytes_imagens(&original),
        "substituição não trocou os pixels"
    );
}
