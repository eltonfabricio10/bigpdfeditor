//! Cor de fundo das coberturas: mesma conta na tela e na cópia
//! (2026-12-30). A cópia pintava toda cobertura de branco; a
//! tela amostra a cor perto do elemento (foto sobre painel cinza,
//! parágrafo sobre pauta). Os algoritmos agora moram no núcleo e
//! os dois lados chamam os mesmos — estes testes travam a conta
//! em pixels sintéticos (BGRA).

use bigpdfeditor::cor_fundo::{cor_dominante_linha, cor_fundo_perto_em, cores_fundo_faixas_em};

const CINZA: [u8; 4] = [210, 210, 210, 255];
const BRANCO: [u8; 4] = [255, 255, 255, 255];
const VERMELHO: [u8; 4] = [0, 0, 255, 255];
const PRETO: [u8; 4] = [0, 0, 0, 255];

fn pagina_branca(largura: usize, altura: usize) -> Vec<u8> {
    vec![255; largura * 4 * altura]
}

fn pinta_linha(dados: &mut [u8], largura: usize, y: usize, cor: [u8; 4]) {
    let inicio = y * largura * 4;
    for px in dados[inicio..inicio + largura * 4].as_chunks_mut::<4>().0 {
        px.copy_from_slice(&cor);
    }
}

/// Linha sem cor dominante (um terço de cada): fuga alta.
fn linha_ruidosa(dados: &mut [u8], largura: usize, y: usize) {
    let inicio = y * largura * 4;
    for (x, px) in dados[inicio..inicio + largura * 4]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let cor = match x % 3 {
            0 => BRANCO,
            1 => VERMELHO,
            _ => PRETO,
        };
        px.copy_from_slice(&cor);
    }
}

#[test]
fn cor_dominante_de_linha_lisa_e_a_do_fundo() {
    let linha: Vec<u8> = CINZA.repeat(64);
    let (cor, fuga) = cor_dominante_linha(&linha, 1);
    assert!((cor.0 - 210.0 / 255.0).abs() < 1e-9);
    assert_eq!((cor.1, cor.2), (cor.0, cor.0));
    assert_eq!(fuga, 0.0);

    // Metade cinza, metade vermelha: a fuga é a fração que foge.
    let mut mistura = CINZA.repeat(32);
    mistura.extend(VERMELHO.repeat(32));
    let (_, fuga) = cor_dominante_linha(&mistura, 1);
    assert!((fuga - 0.5).abs() < 1e-9);

    // Linha vazia: branco, sem fuga.
    assert_eq!(cor_dominante_linha(&[], 1), ((1.0, 1.0, 1.0), 0.0));
}

#[test]
fn cor_perto_prefere_a_linha_mais_limpa() {
    let (largura, altura, passo) = (200usize, 100usize, 800usize);
    let mut dados = pagina_branca(largura, altura);
    for y in 0..altura {
        pinta_linha(&mut dados, largura, y, CINZA);
    }
    // Texto denso só na linha de cima (4 pt acima do topo 40):
    // a de baixo (4 pt abaixo do pé 60) é o fundo.
    linha_ruidosa(&mut dados, largura, 36);
    let cor = cor_fundo_perto_em(&dados, 200, 100, passo, 1.0, 1.0, 40.0, 60.0).unwrap();
    assert!(
        (cor.0 - 210.0 / 255.0).abs() < 1e-9,
        "cor de perto: {cor:?}"
    );

    // As duas linhas ruidosas: não é fundo confiável.
    linha_ruidosa(&mut dados, largura, 64);
    assert!(cor_fundo_perto_em(&dados, 200, 100, passo, 1.0, 1.0, 40.0, 60.0).is_none());

    // Sem página (stride zero) não há o que amostrar.
    assert!(cor_fundo_perto_em(&dados, 200, 100, 0, 1.0, 1.0, 40.0, 60.0).is_none());
}

#[test]
fn faixas_pegam_a_cor_de_cada_fundo() {
    let (largura, altura, passo) = (200usize, 60usize, 800usize);
    let mut dados = pagina_branca(largura, altura);
    for y in 0..altura {
        pinta_linha(&mut dados, largura, y, CINZA);
    }
    // Célula branca de 20 a 32 e barra vermelha (letra grossa)
    // de 8 a 14 sobre o papel cinza.
    for y in 20..32 {
        pinta_linha(&mut dados, largura, y, BRANCO);
    }
    for y in 8..14 {
        pinta_linha(&mut dados, largura, y, VERMELHO);
    }
    // Fundo de perto do bloco 0..40: a linha 44 é cinza.
    let fundo = cor_fundo_perto_em(&dados, 200, 60, passo, 1.0, 1.0, 0.0, 40.0).unwrap();
    let cinza = 210.0 / 255.0;
    assert!((fundo.0 - cinza).abs() < 1e-9);

    let faixas = cores_fundo_faixas_em(
        &dados, 200, 60, passo, 1.0, 0.0, 200.0, 0.0, 40.0, 1.0, fundo,
    );
    assert_eq!(faixas.len(), 7, "faixas: {faixas:?}");
    let cor_de = |i: usize| faixas[i].2;
    // Papel cinza, célula branca, barra vermelha pintada com o
    // fundo (longe do fundo é letra, não fundo).
    assert!((cor_de(0).0 - cinza).abs() < 1e-9);
    assert!(
        (cor_de(1).0 - cinza).abs() < 1e-9,
        "barra vermelha: {}",
        cor_de(1).0
    );
    assert!((cor_de(2).0 - cinza).abs() < 1e-9);
    assert!(
        (cor_de(3).0 - 1.0).abs() < 1e-9,
        "célula branca: {}",
        cor_de(3).0
    );
    assert!(
        (cor_de(4).0 - 1.0).abs() < 1e-9,
        "célula branca: {}",
        cor_de(4).0
    );
    assert!((cor_de(5).0 - cinza).abs() < 1e-9);
    // Última faixa: 36..40, altura 4.
    assert_eq!((faixas[6].0, faixas[6].1), (36.0, 4.0));

    // Área sem altura: sem faixas.
    assert!(
        cores_fundo_faixas_em(
            &dados, 200, 60, passo, 1.0, 0.0, 200.0, 10.0, 10.0, 1.0, fundo
        )
        .is_empty()
    );
}
