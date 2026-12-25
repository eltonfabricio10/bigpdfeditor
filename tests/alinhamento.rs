//! Alinhamento reconhecido pela geometria das linhas,
//! igual pra parágrafos iguais (2026-12-25): título centrado
//! não vira Direita numa página e Esquerda noutra, parágrafo
//! justificado de 2 linhas não vira Centro, lista numerada
//! não vira Centro e célula da coluna direita não vira
//! Direita. Dados fictícios.

use bigpdfeditor::deteccao;
use bigpdfeditor::memoria_padroes::MemoriaPadroes;
use bigpdfeditor::modelo::*;

fn linha(texto: &str, x: f64, y: f64, largura: f64) -> LinhaTexto {
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(x, y, largura, 14.0),
        tamanho: 12.0,
    }
}

fn alinhamentos(linhas: &[LinhaTexto], largura_pagina: f64) -> Vec<Alinhamento> {
    deteccao::blocos_com_padroes_largura(0, linhas, largura_pagina, &MemoriaPadroes::default())
        .iter()
        .map(|b| b.formato.alinhamento)
        .collect()
}

#[test]
fn titulos_centrados_iguais_em_paginas_diferentes() {
    // Página cheia (conteúdo até 540) e página vazia
    // (conteúdo até 371): o mesmo título centrado em 612
    // de largura é Centro nas duas.
    let cheia = vec![
        linha("AULA 29", 263.0, 60.0, 85.0),
        linha("Texto corrido da página cheia aqui.", 72.0, 120.0, 468.0),
    ];
    let vazia = vec![
        linha("ATIVIDADE 02", 240.0, 60.0, 131.0),
        linha("Texto curto.", 72.0, 120.0, 185.0),
    ];
    assert_eq!(alinhamentos(&cheia, 612.0)[0], Alinhamento::Centro);
    assert_eq!(alinhamentos(&vazia, 612.0)[0], Alinhamento::Centro);
}

#[test]
fn justificado_duas_linhas_igual_ao_de_tres() {
    let duas = vec![
        linha(
            "Essa história nos ensina uma verdade bonita:",
            108.0,
            100.0,
            431.0,
        ),
        linha(
            "agir também por meio das coisas simples.",
            72.0,
            120.0,
            467.0,
        ),
        linha(
            "Outro parágrafo qualquer da página aqui.",
            72.0,
            180.0,
            300.0,
        ),
    ];
    let tres = vec![
        linha(
            "Há muitos anos, no Brasil, quando o país",
            72.0,
            100.0,
            467.0,
        ),
        linha(
            "ainda vivia o tempo dos pescadores no rio",
            72.0,
            120.0,
            468.0,
        ),
        linha("e da pequena imagem encontrada.", 72.0, 140.0, 300.0),
    ];
    assert_eq!(alinhamentos(&duas, 612.0)[0], Alinhamento::Justificado);
    assert_eq!(alinhamentos(&tres, 612.0)[0], Alinhamento::Justificado);
}

#[test]
fn lista_numerada_e_celula_direita_sao_esquerda() {
    let lista = vec![
        linha("1. Quando ouvir o nome, abra os olhos.", 90.0, 100.0, 399.0),
        linha(
            "2. Quando ouvir de novo, feche os olhos.",
            90.0,
            120.0,
            380.0,
        ),
        linha("Texto de apoio qualquer na página.", 72.0, 180.0, 468.0),
    ];
    assert_eq!(alinhamentos(&lista, 612.0)[0], Alinhamento::Esquerda);
    // Tabela: célula curta da coluna direita não é Direita.
    let tabela = vec![
        linha("Questão", 82.0, 100.0, 41.0),
        linha("Questão", 321.0, 100.0, 41.0),
        linha("Multidisciplinar", 440.0, 120.0, 67.0),
        linha("Biologia", 215.0, 120.0, 34.0),
    ];
    assert!(
        alinhamentos(&tabela, 595.0)
            .iter()
            .all(|a| *a == Alinhamento::Esquerda)
    );
}

#[test]
fn paragrafo_centrado_e_direita_de_verdade() {
    let centrado = vec![
        linha("Esperamos que o livro traga alegria", 208.0, 100.0, 628.0),
        linha("e inspiração para sua casa!", 204.0, 124.0, 641.0),
    ];
    assert_eq!(alinhamentos(&centrado, 1058.0)[0], Alinhamento::Centro);
    let direita = vec![
        linha("Assinado por quem escreveu esta carta", 300.0, 100.0, 240.0),
        linha("e conferiu tudo antes de enviar.", 340.0, 120.0, 200.0),
        linha("Texto da margem esquerda da página.", 72.0, 180.0, 300.0),
    ];
    assert_eq!(alinhamentos(&direita, 612.0)[0], Alinhamento::Direita);
}
