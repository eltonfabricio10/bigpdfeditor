//! Regressões do ciclo 3 da caçada (2026-12-26): vizinha
//! letra a letra relendo inteira sob bloco movido, vizinha
//! de mesmo começo/largura ±25% preservada pelo marcador
//! (sem duplicar cobertura antiga), área do marcador justa
//! na tinta após Enter e centro pela tinta com caractere
//! fora do subset. Dados fictícios/sintéticos.

use bigpdfeditor::modelo::*;
use bigpdfeditor::pdfium::{CorRgba, FonteTrecho, Trecho, linhas_de_trechos_marcados};
use bigpdfeditor::{deteccao, deteccao_pdf, pdfium, reflow};

fn trecho(texto: &str, x: f64, largura: f64, indice: usize, negrito: bool) -> Trecho {
    Trecho {
        pagina: 0,
        indice_objeto: indice,
        texto: texto.into(),
        fonte: FonteTrecho {
            nome: if negrito { "Garamond-Bold" } else { "Garamond" }.into(),
            nome_completo: "Garamond".into(),
            familia: "Garamond".into(),
            embutida: true,
            peso: if negrito { 700 } else { 400 },
            flags: 0,
        },
        tamanho: 16.0,
        cor: CorRgba {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        },
        area: Retangulo::new(x, 100.0, largura, 12.0),
        invisivel: false,
        girado: false,
    }
}

#[test]
fn vizinha_letra_a_letra_rele_inteira_sob_bloco_movido() {
    // "Aparecida" negrito letra a letra + ", abra..." movido
    // exatamente sobre ela: ordenar só por x intercalava os
    // dois e relia "A" + ", abra... parecida" (30 blocos
    // contra 29). Camadas separam e a vizinha relê inteira.
    let mut trechos: Vec<Trecho> = "Aparecida"
        .chars()
        .enumerate()
        .map(|(i, c)| trecho(&c.to_string(), 200.0 + i as f64 * 8.0, 7.0, i, true))
        .collect();
    trechos.push(trecho(
        ", abra os olhos com atenção.",
        200.5,
        174.0,
        20,
        false,
    ));
    let marcados = vec![(
        ", abra os olhos com atenção.".to_string(),
        Some(Retangulo::new(200.5, 98.0, 174.0, 16.0)),
    )];
    let linhas = linhas_de_trechos_marcados(&trechos, &marcados);
    let textos: Vec<&str> = linhas.iter().map(|l| l.texto.trim()).collect();
    assert!(textos.contains(&"Aparecida"), "{textos:?}");
    assert!(
        textos.contains(&", abra os olhos com atenção."),
        "{textos:?}"
    );
    assert_eq!(textos.len(), 2, "{textos:?}");
}

#[test]
fn mesmo_comeco_largura_parecida_marcador_preserva_vizinha() {
    // Bloco movido exatamente sobre a vizinha, mesmo começo
    // e largura dentro de ±25%: com marcador (cópia atual) a
    // vizinha fica; sem marcador (cobertura antiga, original
    // sob branco) o de baixo continua saindo, sem duplicar.
    let trechos = vec![
        trecho("Informática", 333.9, 58.5, 0, false),
        trecho("Hidráulica", 333.9, 52.5, 1, false),
    ];
    let sem = linhas_de_trechos_marcados(&trechos, &[]);
    let textos: Vec<&str> = sem.iter().map(|l| l.texto.trim()).collect();
    assert_eq!(textos, vec!["Hidráulica"], "cobertura antiga: {textos:?}");

    let marcados = vec![(
        "Hidráulica".to_string(),
        Some(Retangulo::new(333.9, 98.0, 52.5, 16.0)),
    )];
    let com = linhas_de_trechos_marcados(&trechos, &marcados);
    let textos: Vec<&str> = com.iter().map(|l| l.texto.trim()).collect();
    assert!(textos.contains(&"Informática"), "{textos:?}");
    assert!(textos.contains(&"Hidráulica"), "{textos:?}");
}

#[test]
fn centro_pela_tinta_com_caractere_fora_do_subset() {
    // Título centrado, "!" novo na equivalente: avanço
    // cresce 13pt, tinta cresce 2pt. Centrar pelo avanço
    // deslocava ~5pt; pela tinta o centro é o mesmo.
    let formato = Formatacao {
        alinhamento: Alinhamento::Centro,
        tamanho: 60.0,
        ..Formatacao::default()
    };
    let bloco = Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(330.45, 457.8, 398.7, 44.2),
        texto_original: "Oração de Criança".into(),
        texto: "Oração de Criança!".into(),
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
        ancoras_linhas: vec![(330.75, 498.0)],
        marcado: false,
    };
    let (x, _) =
        reflow::ancora_linha_tinta(&bloco, 0, 402.95, 389.99, Some((398.7, -0.3, 400.73, -0.3)))
            .unwrap();
    // Tinta nova: esquerda x-0,3, largura 400,73; centro
    // igual ao original 330,45+398,7/2 = 529,8.
    let centro = x - 0.3 + 400.73 / 2.0;
    assert!((centro - 529.8).abs() < 0.01, "centro {centro}");
}

/// Ida e volta na ficha fictícia: Hidráulica exatamente
/// sobre Informática (mesmo começo, largura ±10%) por 5
/// gerações sem apagar a vizinha, e Enter com linha vazia
/// relendo com área justa na tinta. Pula sem libpdfium.
#[test]
fn geracoes_vizinha_mesmo_comeco_e_enter_area_justa() {
    use bigpdfeditor::idioma::Idioma;
    use bigpdfeditor::pdf_copia::OpcoesSalvar;
    use bigpdfeditor::salvamento;
    use std::path::{Path, PathBuf};

    if !pdfium::disponivel() {
        eprintln!("pulando: libpdfium.so não encontrada");
        return;
    }
    fn detectar(caminho: &Path) -> (Vec<Bloco>, Vec<Campo>, Vec<Caixinha>) {
        let doc = pdfium::Documento::abrir(caminho, None).unwrap();
        let tamanho = doc.tamanho_pagina(0).unwrap();
        let trechos = doc.trechos(0).unwrap();
        let marcadores = deteccao_pdf::marcadores_pagina(caminho, None, 0);
        let marcados: Vec<(String, Option<Retangulo>)> = marcadores
            .iter()
            .map(|m| (m.texto.clone(), m.area))
            .collect();
        let linhas = pdfium::linhas_de_trechos_marcados(&trechos, &marcados);
        let mut blocos =
            deteccao::blocos_com_padroes_largura(0, &linhas, tamanho.0, &Default::default());
        let det = deteccao_pdf::detectar_completo(
            caminho,
            None,
            0,
            &linhas,
            tamanho.0,
            Formatacao::default(),
            &mut blocos,
        );
        pdfium::aplicar_fonte_real(&mut blocos, &trechos);
        deteccao_pdf::aplicar_marcadores(&mut blocos, &marcadores, 0);
        let mut caixinhas = det.caixinhas;
        pdfium::ajustar_caixinhas(&mut caixinhas, &trechos);
        (blocos, det.campos, caixinhas)
    }
    fn salvar(
        origem: &Path,
        destino: &Path,
        blocos: Vec<Bloco>,
        campos: Vec<Campo>,
        caixinhas: Vec<Caixinha>,
    ) {
        let estado = Estado {
            blocos,
            campos,
            caixinhas,
            ..Default::default()
        };
        let opcoes = OpcoesSalvar {
            modo: Modo::Editar,
            ..Default::default()
        };
        salvamento::salvar_copia(origem, destino, &estado, Idioma::PtBr, opcoes, false).unwrap();
    }

    let ficha = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testes/ficha-ficticia.pdf");
    let dir = std::env::temp_dir().join(format!("bigpdfeditor-cacada3-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let mut atual = ficha.clone();
    for geracao in 1..=5 {
        let (mut blocos, campos, caixinhas) = detectar(&atual);
        if geracao == 1 {
            let alvo = blocos
                .iter()
                .find(|b| b.texto == "Informática")
                .unwrap()
                .area;
            let idx = blocos.iter().position(|b| b.texto == "Hidráulica").unwrap();
            blocos[idx].deslocamento = (alvo.x - blocos[idx].area.x, alvo.y - blocos[idx].area.y);
        }
        let destino = dir.join(format!("vizinha-{geracao}.pdf"));
        salvar(&atual, &destino, blocos, campos, caixinhas);
        atual = destino;
        let (blocos, _, _) = detectar(&atual);
        assert!(
            blocos.iter().any(|b| b.texto == "Informática"),
            "geração {geracao}: vizinha sumiu"
        );
        assert_eq!(
            blocos.iter().filter(|b| b.texto == "Hidráulica").count(),
            1,
            "geração {geracao}: duplicou"
        );
    }

    // Enter com linha vazia no parágrafo: área relida justa
    // na tinta (antes: caixa da linha, folga de ~20pt).
    let (mut blocos, campos, caixinhas) = detectar(&ficha);
    let idx = blocos
        .iter()
        .position(|b| b.texto.starts_with("Declaro que"))
        .unwrap();
    blocos[idx].texto = blocos[idx]
        .texto
        .replacen("Declaro que", "Declaro que\n\n", 1);
    let destino = dir.join("enter.pdf");
    salvar(&ficha, &destino, blocos, campos, caixinhas);
    let (blocos, _, _) = detectar(&destino);
    let bloco = blocos
        .iter()
        .find(|b| b.texto.starts_with("Declaro que"))
        .expect("parágrafo com Enter relido");
    assert!(bloco.texto.contains("\n\n"), "{:?}", bloco.texto);
    let doc = pdfium::Documento::abrir(&destino, None).unwrap();
    let trechos = doc.trechos(0).unwrap();
    let tinta: Vec<_> = trechos
        .iter()
        .filter(|t| t.area.largura > 0.0 && bloco.area.sobreposicao(&t.area) > 0.0)
        .collect();
    let tinta_y = tinta.iter().map(|t| t.area.y).fold(f64::MAX, f64::min);
    let tinta_baixo = tinta
        .iter()
        .map(|t| t.area.baixo())
        .fold(f64::MIN, f64::max);
    assert!(
        (bloco.area.y - tinta_y).abs() <= 3.0,
        "área y {:.1} tinta y {:.1}",
        bloco.area.y,
        tinta_y
    );
    assert!(
        bloco.area.altura <= (tinta_baixo - tinta_y) + 6.0,
        "área h {:.1} tinta h {:.1}",
        bloco.area.altura,
        tinta_baixo - tinta_y
    );
    let _ = std::fs::remove_dir_all(&dir);
}
