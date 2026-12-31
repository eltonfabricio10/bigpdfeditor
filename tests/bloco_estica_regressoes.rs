//! Regressão (2026-12-26, foto registrada): acrescentar
//! "vamos fazer dar certo até o fim" no fim da declaração
//! da ficha não esticava o bloco — a última linha vazava
//! pra fora da moldura/alças e a caixa ficava com a altura
//! das 3 linhas originais. Trecho que cresce além da
//! largura requebra dentro da caixa e a caixa estica em
//! altura; um fio a mais continua sem requebrar.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf, pdfium, reflow};

#[test]
fn fio_a_mais_nao_requebra_mas_frase_acrescentada_estica() {
    let formato = Formatacao {
        tamanho: 12.0,
        ..Formatacao::default()
    };
    let original =
        "Declaro que as informações são verdadeiras e que autorizo o contato solicitado.";
    let mut bloco = Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 400.0, 300.0, 43.0),
        texto_original: original.into(),
        texto: format!("{original}x"),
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
        quebras_originais: vec![44],
        ancoras_linhas: Vec::new(),
        marcado: false,
    };
    let medir = |t: &str| reflow::largura_texto(t, &bloco.formato);
    // Um fio a mais: mesmas 2 linhas originais.
    let linhas = reflow::linhas_do_bloco(&bloco, 300.0, &bloco.formato, &medir);
    assert_eq!(linhas.len(), 2, "{linhas:?}");

    // Frase acrescentada: requebra e ganha linha.
    bloco.texto = format!("{original} vamos fazer dar certo até o fim");
    let linhas = reflow::linhas_do_bloco(&bloco, 300.0, &bloco.formato, &medir);
    assert!(linhas.len() > 2, "{linhas:?}");
    assert!(
        linhas.iter().all(|l| medir(&l.texto) <= 300.0 + 12.0 * 1.2),
        "linha vazando da caixa: {linhas:?}"
    );
    assert_eq!(
        linhas
            .iter()
            .map(|l| l.texto.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        bloco.texto
    );
}

/// Ida e volta na ficha fictícia real: declaração de
/// 3 linhas + frase no fim estica a área do bloco
/// (moldura/alças) em uma linha, vizinho parado, e
/// salvar/reabrir relê o texto inteiro no bloco.
/// Pula sem libpdfium.
#[test]
fn declaracao_acrescentada_estica_e_rele_igual() {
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

    let ficha = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testes/ficha-ficticia.pdf");
    let (mut blocos, campos, caixinhas) = detectar(&ficha);
    let idx = blocos
        .iter()
        .position(|b| b.texto.starts_with("Declaro que"))
        .unwrap();
    let area_antes = reflow::area_bloco(&blocos[idx]);
    let vizinho_antes = blocos
        .iter()
        .find(|b| b.texto.starts_with("Este parágrafo"))
        .map(reflow::area_bloco);
    assert_eq!(reflow::linhas_bloco(&blocos[idx]), 3);

    blocos[idx]
        .texto
        .push_str(" vamos fazer dar certo até o fim");
    assert_eq!(
        reflow::linhas_bloco(&blocos[idx]),
        4,
        "acrescentar frase tinha que ganhar a 4ª linha dentro da caixa"
    );
    let area_depois = reflow::area_bloco(&blocos[idx]);
    assert!(
        area_depois.altura > area_antes.altura + 10.0,
        "caixa não esticou: {area_antes:?} -> {area_depois:?}"
    );
    assert_eq!(area_depois.x, area_antes.x);
    assert_eq!(area_depois.largura, area_antes.largura);
    assert_eq!(
        blocos
            .iter()
            .find(|b| b.texto.starts_with("Este parágrafo"))
            .map(reflow::area_bloco),
        vizinho_antes,
        "vizinho mexeu"
    );

    let dir = std::env::temp_dir().join(format!("bigpdfeditor-estica-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let destino = dir.join("declaracao-estica.pdf");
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
    salvamento::salvar_copia(&ficha, &destino, &estado, Idioma::PtBr, opcoes, false).unwrap();

    let (blocos, _, _) = detectar(&destino);
    let relido = blocos
        .iter()
        .find(|b| b.texto.starts_with("Declaro que"))
        .expect("declaração sumiu ao reabrir");
    assert!(
        relido.texto.contains("vamos fazer dar certo até o fim"),
        "texto acrescentado não relê inteiro: {:?}",
        relido.texto
    );
    assert!(
        reflow::area_bloco(relido).altura > area_antes.altura + 10.0,
        "reaberto voltou pra altura antiga: {:?}",
        reflow::area_bloco(relido)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Foto registrada: título maiúsculo de 20pt em área
/// reconhecida de 18 de altura — a moldura cortava o
/// acento/topo e, ao crescer, a caixa não abraçava a
/// primeira linha. A área do bloco abraça a altura da
/// linha centrada na tinta, editado ou não, e crescer
/// pra segunda linha desce a partir dessa base.
#[test]
fn titulo_maiusculo_moldura_abraca_a_linha_inteira() {
    let formato = Formatacao {
        tamanho: 20.0,
        negrito: true,
        alinhamento: Alinhamento::Centro,
        ..Formatacao::default()
    };
    let mut bloco = Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(238.0, 43.0, 118.0, 18.0),
        texto_original: "CURRÍCULO".into(),
        texto: "CURRÍCULO".into(),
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
    };
    // Uma área reconhecida muito estreita não pode limitar a moldura
    // a apenas um corpo além da caixa quando a linha é comprida.
    let mut linha_longa = bloco.clone();
    linha_longa.area.largura = 100.0;
    linha_longa.texto_original =
        "Construção civil: Elétrica, Hidráulica e básico em alvenaria".into();
    linha_longa.texto = linha_longa.texto_original.clone();
    let medida = reflow::largura_texto(&linha_longa.texto_original, &linha_longa.formato);
    assert!(medida > linha_longa.area.largura + linha_longa.formato.tamanho);
    assert!(reflow::area_bloco(&linha_longa).largura >= medida);
    let mut frase = bloco.clone();
    frase.formato.alinhamento = Alinhamento::Esquerda;
    frase.formato_original = frase.formato.clone();
    frase.area.x = 56.0;
    frase.texto_original = "2º Depois, pinte com zelo.".into();
    frase.texto = frase.texto_original.clone();
    frase.area.largura = reflow::largura_texto(&frase.texto, &frase.formato);
    frase.texto.push_str(" testeste");
    assert!(
        reflow::area_bloco(&frase).largura >= reflow::largura_texto(&frase.texto, &frase.formato),
        "moldura precisa acompanhar a palavra digitada"
    );
    let area = reflow::area_bloco(&bloco);
    assert_eq!(area.altura, 25.0, "moldura não abraçou a linha: {area:?}");
    assert_eq!(area.y, 39.5, "topo não subiu pra abraçar a tinta: {area:?}");
    assert!(area.baixo() >= 61.0, "pé cortou a tinta: {area:?}");

    bloco.texto = "CURRÍCULO SIM".into();
    let area = reflow::area_bloco(&bloco);
    assert_eq!(area.y, 39.5, "editado mexeu o topo: {area:?}");
    assert!(area.altura >= 25.0, "editado encolheu a caixa: {area:?}");
}

#[test]
fn moldura_cresce_pela_largura_digitada_com_tracking_sem_adiantar() {
    let formato = Formatacao {
        tamanho: 16.0,
        espacamento_letras: 1.75,
        escala_horizontal: 0.82,
        alinhamento: Alinhamento::Centro,
        ..Formatacao::default()
    };
    let largura_original = reflow::largura_texto("AB", &formato);
    let mut bloco = Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(100.0, 120.0, largura_original, 20.0),
        texto_original: "AB".into(),
        texto: "ABC".into(),
        formato: formato.clone(),
        formato_original: formato.clone(),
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
    };

    let primeira = reflow::area_bloco(&bloco);
    let centro_original = 100.0 + bloco.largura_atual() / 2.0;
    assert!((primeira.largura - (reflow::largura_texto("ABC", &formato) + 2.0)).abs() < 0.01);
    assert!(
        (primeira.x + primeira.largura / 2.0 - centro_original).abs() < 0.01,
        "o centro da moldura saiu do centro original: {primeira:?}"
    );

    bloco.texto = "ABCD".into();
    let segunda = reflow::area_bloco(&bloco);
    let incremento_tinta =
        reflow::largura_texto("ABCD", &formato) - reflow::largura_texto("ABC", &formato);
    assert!((segunda.largura - primeira.largura - incremento_tinta).abs() < 0.01);
    assert!(
        (segunda.x + segunda.largura / 2.0 - centro_original).abs() < 0.01,
        "o centro mudou ao digitar: {segunda:?}"
    );
}

#[test]
fn texto_editado_quebra_antes_da_margem_configurada() {
    let formato = Formatacao {
        tamanho: 12.0,
        ..Formatacao::default()
    };
    let mut bloco = Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(300.0, 120.0, 100.0, 16.0),
        texto_original: "W".into(),
        texto: "W".repeat(48),
        formato: formato.clone(),
        formato_original: formato,
        fonte_original: None,
        fonte_recurso: None,
        trechos: Vec::new(),
        trechos_originais: Vec::new(),
        deslocamento: (0.0, 0.0),
        largura_extra: 0.0,
        ordem_desenho: usize::MAX,
        largura_pagina: 612.0,
        quebras_originais: Vec::new(),
        ancoras_linhas: Vec::new(),
        marcado: false,
    };
    let margens = Margens {
        esquerda: 72.0,
        direita: 100.0,
        ..Margens::default()
    };
    let largura_maxima = bloco.largura_pagina - margens.direita - bloco.area.x;
    let largura_quebra =
        reflow::limitar_largura_margens(&bloco, reflow::largura_bloco(&bloco), margens);
    assert!(largura_quebra <= largura_maxima + 1e-9);
    assert!(reflow::linhas_bloco_com_margens(&bloco, margens) > 1);
    let area = reflow::area_bloco_com_margens(&bloco, margens);
    assert!(area.direita() <= bloco.largura_pagina - margens.direita + 1e-9);

    // Uma margem maior reduz a largura de linha no mesmo bloco.
    bloco.texto.push('W');
    let margens_maiores = Margens {
        direita: 150.0,
        ..margens
    };
    assert!(
        reflow::limitar_largura_margens(&bloco, reflow::largura_bloco(&bloco), margens_maiores,)
            < largura_quebra
    );
}

/// Fotos registradas (editar × sair): segmento curto "29"
/// crescendo muito separava do digitado ao sair — a
/// primeira linha ficava só o original e o resto descia.
/// Segmento curto expande e refluí junto; só título que
/// já ocupa a largura ancora a primeira linha.
#[test]
fn segmento_curto_crescendo_nao_separa_do_digitado() {
    let formato = Formatacao {
        tamanho: 20.0,
        negrito: true,
        ..Formatacao::default()
    };
    let mut bloco = Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(293.0, 106.0, 21.0, 15.0),
        texto_original: "29".into(),
        texto: format!("29{}", "9".repeat(60)),
        formato: formato.clone(),
        formato_original: formato.clone(),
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
    };
    assert!(!reflow::ancora_linha_unica(
        &bloco,
        reflow::largura_texto("29", &formato)
    ));
    let linhas = reflow::linhas_bloco(&bloco);
    assert!(linhas >= 2, "segmento crescido não quebrou: {linhas}");
    let largura = reflow::largura_bloco(&bloco);
    let medir = |t: &str| reflow::largura_texto(t, &formato);
    let quebradas = reflow::linhas_do_bloco(&bloco, largura, &formato, &medir);
    assert!(
        quebradas[0].texto.starts_with("2999"),
        "primeira linha separou o original: {quebradas:?}"
    );
    assert_eq!(
        quebradas
            .iter()
            .map(|l| l.texto.as_str())
            .collect::<Vec<_>>()
            .join(""),
        bloco.texto
    );

    // Título longo que já ocupa a largura: ancora, primeira
    // linha original imóvel e acréscimo descendo.
    bloco.area = Retangulo::new(56.0, 106.0, 483.0, 15.0);
    bloco.texto_original = "TERMO DE ADMISSAO E CONSENTIMENTO DE ACOLHIMENTO".into();
    bloco.texto = format!("{}ooooooo", bloco.texto_original);
    assert!(reflow::ancora_linha_unica(
        &bloco,
        reflow::largura_texto(&bloco.texto_original, &formato)
    ));
    let largura = reflow::largura_bloco(&bloco);
    let quebradas = reflow::linhas_do_bloco(&bloco, largura, &formato, &medir);
    assert_eq!(quebradas[0].texto, bloco.texto_original);
    assert_eq!(quebradas[1].texto, "ooooooo");
}

#[test]
fn quebra_de_linha_preserva_largura_que_cresceu_ao_digitar() {
    let formato = Formatacao {
        tamanho: 14.0,
        alinhamento: Alinhamento::Esquerda,
        ..Formatacao::default()
    };
    let original = "Frase curta";
    let primeira_linha = "Frase curta que cresceu antes do Enter";
    let mut bloco = Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(80.0, 150.0, reflow::largura_texto(original, &formato), 16.0),
        texto_original: original.into(),
        texto: format!("{primeira_linha}\nsegunda linha"),
        formato: formato.clone(),
        formato_original: formato.clone(),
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
    };

    let largura_digitada = reflow::largura_texto(primeira_linha, &formato) + 2.0;
    let area = reflow::area_bloco(&bloco);
    assert!(
        area.largura >= largura_digitada - 0.01,
        "Enter encolheu o bloco para a largura original: {area:?}"
    );
    assert!(area.altura >= formato.altura_linha() * 2.0 - 0.01);

    // Digitar mais na segunda linha mantém a largura da linha maior,
    // sem prender o bloco à largura curtinha da frase original.
    bloco.texto.push_str(" também cresceu");
    let area_depois = reflow::area_bloco(&bloco);
    assert!(area_depois.largura >= largura_digitada - 0.01);
}

#[test]
fn moldura_cresce_quando_texto_quebra_na_margem_da_folha() {
    let formato = Formatacao {
        tamanho: 14.0,
        ..Formatacao::default()
    };
    let original = "Termo";
    let mut bloco = Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(80.0, 150.0, reflow::largura_texto(original, &formato), 16.0),
        texto_original: original.into(),
        texto: "Termo de admissão e consentimento de acolhimento ".repeat(4),
        formato: formato.clone(),
        formato_original: formato,
        fonte_original: None,
        fonte_recurso: None,
        trechos: Vec::new(),
        trechos_originais: Vec::new(),
        deslocamento: (0.0, 0.0),
        largura_extra: 0.0,
        ordem_desenho: usize::MAX,
        largura_pagina: 400.0,
        quebras_originais: Vec::new(),
        ancoras_linhas: Vec::new(),
        marcado: false,
    };
    // Várias linhas refluídas sem Enter também precisam expandir a moldura.
    let margens = Margens {
        esquerda: 72.0,
        direita: 72.0,
        ..Margens::default()
    };
    let linhas = reflow::linhas_bloco_com_margens(&bloco, margens);
    assert!(linhas > 1);
    let area = reflow::area_bloco_com_margens(&bloco, margens);
    assert!(area.altura >= linhas as f64 * bloco.formato.altura_linha() - 0.01);

    bloco.texto.push_str("\nmais uma linha");
    let linhas = reflow::linhas_bloco_com_margens(&bloco, margens);
    let area = reflow::area_bloco_com_margens(&bloco, margens);
    assert!(area.altura >= linhas as f64 * bloco.formato.altura_linha() - 0.01);
}
