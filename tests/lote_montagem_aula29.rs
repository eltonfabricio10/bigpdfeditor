//! Regressões do lote Montagem/Aula 29/justificado/fonte
//! (2026-12-25): item de marcador multilinha justificado,
//! justificado com uma linha curta, bloco de 2 linhas com
//! entrelinha apertada não é linha única, quebra justificada
//! enche a largura e flags da fonte mandam no estilo.
//! Dados fictícios, nenhum arquivo real.

use bigpdfeditor::deteccao;
use bigpdfeditor::memoria_padroes::MemoriaPadroes;
use bigpdfeditor::modelo::*;
use bigpdfeditor::pdfium::{CorRgba, FonteTrecho, Trecho};
use bigpdfeditor::reflow;

fn linha(texto: &str, x: f64, y: f64, largura: f64) -> LinhaTexto {
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(x, y, largura, 11.0),
        tamanho: 12.0,
    }
}

#[test]
fn item_marcador_multilinha_justificado_e_uma_linha_esquerda() {
    let linhas = vec![
        linha(
            "- Montagem e manutenção de micros e redes: curso tal. Cidade -",
            85.0,
            100.0,
            424.0,
        ),
        linha("SP", 85.0, 114.0, 15.0),
        linha("- Curso curto de informática.", 85.0, 140.0, 180.0),
    ];
    let blocos =
        deteccao::blocos_com_padroes_largura(0, &linhas, 612.0, &MemoriaPadroes::default());
    let montagem = blocos
        .iter()
        .find(|b| b.texto.contains("Montagem"))
        .expect("bloco Montagem");
    assert_eq!(montagem.formato.alinhamento, Alinhamento::Justificado);
    let curto = blocos
        .iter()
        .find(|b| b.texto.contains("Curso curto"))
        .expect("bloco curto");
    assert_eq!(curto.formato.alinhamento, Alinhamento::Esquerda);
}

#[test]
fn justificado_com_uma_linha_curta_continua_justificado() {
    // Cópia reaberta: a linha editada ficou mais curta que
    // as outras; a maioria encostando na direita manda.
    let linhas = vec![
        linha(
            "Primeira linha do parágrafo justificado aqui.",
            108.0,
            100.0,
            431.0,
        ),
        linha("Segunda linha editada e mais curta.", 72.0, 120.0, 424.0),
        linha(
            "Terceira linha do parágrafo justificado aqui.",
            72.0,
            140.0,
            467.0,
        ),
        linha(
            "Quarta linha do parágrafo justificado aqui ok.",
            72.0,
            160.0,
            467.0,
        ),
        linha("Última linha curta.", 72.0, 180.0, 120.0),
    ];
    let blocos =
        deteccao::blocos_com_padroes_largura(0, &linhas, 612.0, &MemoriaPadroes::default());
    assert_eq!(blocos[0].formato.alinhamento, Alinhamento::Justificado);
}

#[test]
fn bloco_duas_linhas_entrelinha_apertada_nao_e_linha_unica() {
    let linhas = vec![
        linha(
            "- Montagem e manutenção de micros e redes: curso tal. Cidade -",
            85.0,
            100.0,
            424.0,
        ),
        linha("SP", 85.0, 114.0, 15.0),
    ];
    let blocos =
        deteccao::blocos_com_padroes_largura(0, &linhas, 612.0, &MemoriaPadroes::default());
    assert!(reflow::linhas_originais_bloco(&blocos[0]) > 1.0);
    // E a largura de edição é a da caixa, não a desenrolada.
    assert!(reflow::largura_bloco(&blocos[0]) <= 430.0);
}

#[test]
fn quebra_justificada_enche_a_largura() {
    let mut formato = Formatacao {
        tamanho: 12.0,
        alinhamento: Alinhamento::Justificado,
        ..Formatacao::default()
    };
    let texto = "- Montagem e manutenção de micros e redes: curso tal. Cidade - SP";
    let natural = reflow::largura_texto(
        "- Montagem e manutenção de micros e redes: curso tal. Cidade -",
        &formato,
    );
    // Largura que a linha cheia ocupa quase inteira (99%):
    // justificado mantém a quebra original.
    let linhas = reflow::quebrar_paragrafo(texto, natural / 0.99, &formato);
    assert_eq!(linhas.len(), 2);
    assert!(linhas[0].texto.ends_with("Cidade -"), "{linhas:?}");
    assert_eq!(linhas[1].texto, "SP");
    // À esquerda a margem de segurança continua valendo.
    formato.alinhamento = Alinhamento::Esquerda;
    let linhas = reflow::quebrar_paragrafo(texto, natural / 0.99, &formato);
    assert!(!linhas[0].texto.ends_with("Cidade -"), "{linhas:?}");
}

#[test]
fn flags_da_fonte_mandam_no_estilo() {
    let trecho = |flags: i32| Trecho {
        pagina: 0,
        indice_objeto: 0,
        texto: "Texto".into(),
        fonte: FonteTrecho {
            nome: "MinhaFonte".into(),
            nome_completo: "MinhaFonte".into(),
            familia: String::new(),
            embutida: true,
            peso: 400,
            flags,
        },
        tamanho: 12.0,
        cor: CorRgba {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        },
        area: Retangulo::new(0.0, 0.0, 50.0, 12.0),
        invisivel: false,
        girado: false,
    };
    // Bit 7 itálica, mesmo com nome que não diz.
    assert!(trecho(1 << 6).formato().italico);
    // Bit 19 negrito forçado.
    assert!(trecho(1 << 18).formato().negrito);
    // Bit 2 serifada corrige a reserva sem-serifa do nome.
    assert_eq!(trecho(1 << 1).formato().familia, Familia::ComSerifa);
    // Bit 1 largura fixa vira mono.
    assert_eq!(trecho(1).formato().familia, Familia::Mono);
    // Sem flags, nome manda como antes.
    let formato = trecho(0).formato();
    assert!(!formato.italico && !formato.negrito);
    assert_eq!(formato.familia, Familia::SemSerifa);
}

#[test]
fn pedaco_nao_engole_texto_sobreposto_sem_glifo() {
    // Cópia extrema da Aula 29: a linha de 9 sobreposta
    // entrou no texto do bloco entre ENHORA e APARECIDA,
    // mas os glifos dela não casam neste bloco (objetos no
    // fim do fluxo). O pedaço ENHORA não pode guardar os 9.
    let glifo = |texto: &str, x: f64, tamanho: f64| Trecho {
        pagina: 0,
        indice_objeto: 0,
        texto: texto.into(),
        fonte: FonteTrecho {
            nome: "Montserrat-ExtraBold".into(),
            nome_completo: "Montserrat-ExtraBold".into(),
            familia: String::new(),
            embutida: true,
            peso: 800,
            flags: 0,
        },
        tamanho,
        cor: CorRgba {
            r: 28,
            g: 69,
            b: 135,
            a: 255,
        },
        area: Retangulo::new(x, 100.0, tamanho * 0.6, tamanho * 0.7),
        invisivel: false,
        girado: false,
    };
    let trechos = vec![
        glifo("S", 100.0, 22.0),
        glifo("E", 115.0, 15.4),
        glifo("N", 125.0, 15.4),
        glifo("H", 135.0, 15.4),
        glifo("O", 145.0, 15.4),
        glifo("R", 155.0, 15.4),
        glifo("A", 165.0, 15.4),
        glifo("A", 300.0, 22.0),
        glifo("P", 315.0, 15.4),
        glifo("A", 325.0, 15.4),
        glifo("R", 335.0, 15.4),
        glifo("E", 345.0, 15.4),
        glifo("C", 355.0, 15.4),
        glifo("I", 365.0, 15.4),
        glifo("D", 375.0, 15.4),
        glifo("A", 385.0, 15.4),
    ];
    let formato = Formatacao {
        tamanho: 22.0,
        ..Formatacao::default()
    };
    let texto = "SENHORA 999999999999 APARECIDA";
    let mut blocos = vec![Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(100.0, 100.0, 300.0, 16.0),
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
        largura_pagina: 612.0,
        quebras_originais: Vec::new(),
        ancoras_linhas: Vec::new(),
        marcado: false,
    }];
    bigpdfeditor::pdfium::aplicar_fonte_real(&mut blocos, &trechos);
    // Regra do bloco inteiro (2026-12-26): não pica mais
    // por estilo; o bloco fica um só, texto intacto, e o
    // small-caps mora em trechos de estilo dentro dele.
    assert_eq!(blocos.len(), 1, "{blocos:?}");
    assert_eq!(blocos[0].texto, texto);
}
