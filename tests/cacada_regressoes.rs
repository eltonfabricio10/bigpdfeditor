//! Regressões sintéticas do lote caçada: case caixa alta,
//! peso inferido, título de seção sem campo falso, título
//! centrado com valor sem campo, campo fundido relido e
//! quebras originais preservadas no reflow.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, fonte, reflow};

fn linha(texto: &str, x: f64, y: f64, largura: f64) -> LinhaTexto {
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(x, y, largura, 12.0),
        tamanho: 12.0,
    }
}

#[test]
fn case_caixa_alta_sobe_e_misto_preserva() {
    assert_eq!(aplicar_case_original("ENHORA", "ENHORAx"), "ENHORAX");
    assert_eq!(
        aplicar_case_original("EXPERIENCIA PROFISSIONAL", "experiencia nova"),
        "EXPERIENCIA NOVA"
    );
    // Case misto normal: literal, sem forçar.
    assert_eq!(aplicar_case_original("Aparecida", "aparecida"), "aparecida");
    assert_eq!(aplicar_case_original("Questão", "questão x"), "questão x");
}

#[test]
fn peso_inferido_do_nome() {
    assert_eq!(fonte::inferir_peso("Montserrat-ExtraBold", true), 800);
    assert_eq!(fonte::inferir_peso("Garamond-Bold", true), 700);
    assert_eq!(fonte::inferir_peso("Fonte-Light", false), 300);
    assert_eq!(fonte::inferir_peso("Fonte", false), 400);
}

#[test]
fn titulo_secao_nao_vira_campo() {
    let linhas = vec![
        linha("ESCOLARIDADE:", 85.0, 137.0, 98.0),
        linha("- Segundo grau completo.", 85.0, 164.0, 136.0),
        linha("Nome:", 56.0, 220.0, 40.0),
        linha("Telefone:", 56.0, 256.0, 62.0),
    ];
    let (campos, _) = deteccao::campos_e_caixinhas(0, &linhas, 595.0, Formatacao::default());
    let rotulos: Vec<&str> = campos.iter().map(|c| c.rotulo.as_str()).collect();
    assert!(!rotulos.contains(&"ESCOLARIDADE"), "{rotulos:?}");
    assert!(rotulos.contains(&"Nome"), "{rotulos:?}");
}

#[test]
fn titulo_centrado_com_valor_nao_vira_campo() {
    let linhas = vec![
        linha("Exame: 13/12/2026", 240.0, 152.0, 115.0),
        linha("Questão", 81.0, 183.0, 41.0),
    ];
    let (campos, _) = deteccao::campos_e_caixinhas(0, &linhas, 595.0, Formatacao::default());
    assert!(campos.is_empty(), "{campos:?}");
}

#[test]
fn campo_fundido_rele_valor() {
    let linhas = vec![
        linha("Nome: Valor1 Silva", 56.0, 118.0, 160.0),
        linha("Cidade: Valor2 Silva", 56.0, 154.0, 160.0),
    ];
    let (campos, _) = deteccao::campos_e_caixinhas(0, &linhas, 595.0, Formatacao::default());
    assert_eq!(campos.len(), 2, "{campos:?}");
    assert_eq!(campos[0].texto, "Valor1 Silva");
    assert_eq!(campos[1].texto, "Valor2 Silva");
}

#[test]
fn quebras_originais_mantem_versos() {
    let formato = Formatacao {
        tamanho: 60.0,
        alinhamento: Alinhamento::Centro,
        ..Formatacao::default()
    };
    let texto = "Pelas flores do jardim, E pelo canto do passarinho,";
    let bloco = Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(199.0, 877.0, 625.0, 120.0),
        texto_original: texto.into(),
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
        largura_pagina: 1057.0,
        quebras_originais: vec![23],
        ancoras_linhas: Vec::new(),
        marcado: false,
    };
    let linhas = reflow::linhas_do_bloco(&bloco, 625.0, &bloco.formato, &|t| {
        t.chars().count() as f64 * 30.0
    });
    assert_eq!(linhas.len(), 2, "{linhas:?}");
    assert!(linhas[0].texto.contains("jardim,"));
    assert!(linhas[1].texto.contains("passarinho"));
}
