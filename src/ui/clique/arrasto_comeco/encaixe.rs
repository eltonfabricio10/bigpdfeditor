#![allow(unused_imports)]
use super::super::super::janela::{
    App, Compartilhado, Selecao, Tela, atualizar, focar_selecao, status,
};
use super::super::*;
use bigpdfeditor::modelo::*;
use gtk4::prelude::*;

/// Encaixe tipo Canva ao mover (pedido registrado): guias e
/// snapping leve no centro e bordas da folha, nas margens
/// e nas bordas/centros dos vizinhos (blocos, campos,
/// imagens, formas). Encaixa a borda ou o centro do item
/// arrastado na linha mais perto dentro da tolerância;
/// passou dela, solta — sem prender. Devolve (x, y) e
/// acende a guia na linha encaixada.
pub(in super::super::super) fn encaixar(a: &mut App, pagina: usize, area: Retangulo) -> (f64, f64) {
    let (largura_pag, altura_pag) = a.tamanhos.get(pagina).copied().unwrap_or((595.0, 842.0));
    let margens = a.estado.margens;
    let tolerancia = 6.0 / a.zoom.max(0.25);
    // Vizinhos da página, menos o próprio item arrastado e
    // os da seleção por área (andam junto).
    let na_selecao = |tipo: u8, i: usize| {
        a.selecao_area.as_ref().is_some_and(|sel| match tipo {
            0 => sel.blocos.contains(&i),
            1 => sel.campos.contains(&i),
            2 => sel.imagens.contains(&i),
            _ => sel.formas.contains(&i),
        })
    };
    let mut vizinhos: Vec<Retangulo> = Vec::new();
    for (i, bloco) in a.estado.blocos.iter().enumerate() {
        if bloco.pagina == pagina
            && !bloco.apagado()
            && a.selecao != Selecao::Bloco(i)
            && !na_selecao(0, i)
        {
            vizinhos.push(reflow::area_bloco(bloco));
        }
    }
    for (i, campo) in a.estado.campos.iter().enumerate() {
        if campo.pagina == pagina
            && !campo.apagado
            && a.selecao != Selecao::Campo(i)
            && !na_selecao(1, i)
        {
            vizinhos.push(campo.area_texto());
        }
    }
    for (i, imagem) in a.estado.imagens.iter().enumerate() {
        if imagem.pagina == pagina
            && !imagem.apagada
            && a.selecao != Selecao::Imagem(i)
            && !na_selecao(2, i)
        {
            vizinhos.push(imagem.area);
        }
    }
    for (i, forma) in a.estado.formas.iter().enumerate() {
        if forma.pagina == pagina
            && !forma.apagada
            && a.selecao != Selecao::Forma(i)
            && !na_selecao(3, i)
        {
            vizinhos.push(forma.area);
        }
    }
    // Prioridade 0 = vizinho (realocar mantendo o
    // alinhamento do bloco anterior/parágrafo é o uso
    // real), 1 = folha/margem. No eixo X ancora borda
    // esquerda, centro e direita; no Y topo, centro, base
    // da última linha e pé — linha de base do vizinho
    // ≈ pé da tinta menos a descida (~20% da altura da
    // linha única; em bloco de várias linhas a última
    // linha manda).
    let mut linhas_x: Vec<(f64, u8)> = vec![
        (0.0, 1),
        (largura_pag / 2.0, 1),
        (largura_pag, 1),
        (margens.esquerda, 1),
        (largura_pag - margens.direita, 1),
    ];
    let mut linhas_y: Vec<(f64, u8)> = vec![
        (0.0, 1),
        (altura_pag / 2.0, 1),
        (altura_pag, 1),
        (margens.cima, 1),
        (altura_pag - margens.baixo, 1),
    ];
    for vizinho in &vizinhos {
        linhas_x.extend([
            (vizinho.x, 0),
            (vizinho.x + vizinho.largura / 2.0, 0),
            (vizinho.direita(), 0),
        ]);
        linhas_y.extend([
            (vizinho.y, 0),
            (vizinho.y + vizinho.altura / 2.0, 0),
            (vizinho.baixo() - vizinho.altura.min(24.0) * 0.2, 0),
            (vizinho.baixo(), 0),
        ]);
    }
    let (x, guia_x) = encaixar_eixo(
        area.x,
        &[0.0, area.largura / 2.0, area.largura],
        &linhas_x,
        tolerancia,
    );
    let (y, guia_y) = encaixar_eixo(
        area.y,
        &[
            0.0,
            area.altura / 2.0,
            area.altura - area.altura.min(24.0) * 0.2,
            area.altura,
        ],
        &linhas_y,
        tolerancia,
    );
    a.guia = if guia_x.is_some() || guia_y.is_some() {
        Some((pagina, guia_x, guia_y))
    } else {
        None
    };
    (x.max(0.0), y.max(0.0))
}

/// Um eixo do encaixe: âncoras do item (na ordem de
/// prioridade — esquerda/topo, centro, direita/base) na
/// linha mais perto; vizinho (prioridade 0) ganha da folha
/// no empate. Pura e testável.
pub(in super::super::super) fn encaixar_eixo(
    pos: f64,
    ancoras: &[f64],
    linhas: &[(f64, u8)],
    tolerancia: f64,
) -> (f64, Option<f64>) {
    let mut melhor: Option<(f64, f64, f64)> = None; // (pontuação, nova pos, linha)
    for (linha, prioridade) in linhas {
        for (indice, ancora) in ancoras.iter().enumerate() {
            let nova = linha - ancora;
            let diferenca = (nova - pos).abs();
            if diferenca > tolerancia {
                continue;
            }
            // Perto manda; no quase-empate, vizinho e âncora
            // prioritária (esquerda) vencem.
            let pontuacao = diferenca + f64::from(*prioridade) * 0.75 + indice as f64 * 0.5;
            if melhor.is_none_or(|(p, _, _)| pontuacao < p) {
                melhor = Some((pontuacao, nova, *linha));
            }
        }
    }
    match melhor {
        Some((_, nova, linha)) => (nova, Some(linha)),
        None => (pos, None),
    }
}
