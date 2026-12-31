//! Parte de `desenho_pagina.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

pub(super) fn desenhar_formas_selecao(
    a: &App,
    contexto: &cairo::Context,
    pagina: usize,
    largura: f64,
    altura: f64,
    zoom: f64,
    desloc_em: &dyn Fn(f64) -> f64,
) {
    // Formas do usuário, por cima do conteúdo.
    let formas_pagina: Vec<(usize, Forma)> = a
        .estado
        .formas
        .iter()
        .enumerate()
        .filter(|(_, f)| f.pagina == pagina && !f.apagada)
        .map(|(i, f)| {
            let mut forma = f.clone();
            forma.area = forma.area.deslocado(0.0, desloc_em(forma.area.y));
            (i, forma)
        })
        .collect();
    for (_, forma) in &formas_pagina {
        // Linha do documento ainda no lugar: o fundo já a
        // mostra; desenhar por cima duplicaria o traço.
        if forma.original.is_none() || forma.original_mexida() {
            desenhar_forma(contexto, forma);
        }
        // Moldura/alças da forma selecionada são desenhadas
        // uma vez só, no fim, por cima do recorte da folha
        // (igual imagem) — aqui dentro duplicava o traço e
        // as alças, com a moldura mais escura que a da imagem.
    }

    // Guias de encaixe do arrasto: o encaixe continua em
    // todos os pontos (vizinhos, bordas, margens, centro),
    // mas só as linhas das margens e as centrais aparecem —
    // as intermediárias ficam transparentes (pedido
    // registrado). Linha sólida, cor e espessura de sempre.
    if let Some((pagina_guia, guia_x, guia_y)) = a.guia
        && pagina_guia == pagina
    {
        let margens = a.estado.margens;
        contexto.set_source_rgba(0.85, 0.2, 0.55, 0.75);
        contexto.set_line_width(1.0 / zoom.max(0.1));
        if let Some(x) = guia_x
            && guia_visivel(x, largura, margens.esquerda, margens.direita)
        {
            contexto.move_to(x, 0.0);
            contexto.line_to(x, altura);
            let _ = contexto.stroke();
        }
        if let Some(y) = guia_y
            && guia_visivel(y, altura, margens.cima, margens.baixo)
        {
            contexto.move_to(0.0, y);
            contexto.line_to(largura, y);
            let _ = contexto.stroke();
        }
    }

    // Itens da seleção destacados e o retângulo visível
    // também depois de soltar: sumir ao soltar deixava a
    // seleção invisível (só os itens demarcados, sem a
    // área que foi escolhida). Fundo translúcido só
    // desenhando o retângulo; soltou, fica só o contorno
    // sólido e o contorno dos itens, sem fundo por cima
    // do conteúdo (jeito dos outros programas).
    if let Some(sel) = &a.selecao_area
        && sel.pagina == pagina
    {
        {
            let desenhando = matches!(
                a.arrasto.as_ref().map(|x| x.tipo),
                Some(super::super::super::janela::TipoArrasto::SelecaoArea)
            );
            if let Some(alfa) = fundo_selecao_area(desenhando) {
                contexto.set_source_rgba(0.1, 0.45, 0.95, alfa);
                contexto.rectangle(
                    sel.retangulo.x,
                    sel.retangulo.y,
                    sel.retangulo.largura,
                    sel.retangulo.altura,
                );
                let _ = contexto.fill();
            }
            contexto.set_source_rgba(0.1, 0.45, 0.95, 0.9);
            contexto.set_line_width(1.4 / zoom.max(0.1));
            contexto.rectangle(
                sel.retangulo.x,
                sel.retangulo.y,
                sel.retangulo.largura,
                sel.retangulo.altura,
            );
            let _ = contexto.stroke();
        }
        contexto.set_source_rgba(0.95, 0.55, 0.1, 0.85);
        contexto.set_line_width(1.2 / zoom.max(0.1));
        // Destaque onde o item está na prévia (com refluxo),
        // não na área original: senão restava contorno laranja
        // fantasma abaixo do vizinho que subiu.
        for &i in &sel.blocos {
            // O editor já desenha a moldura azul com a caixa
            // atualizada. Não repetir aqui a moldura antiga da
            // seleção de área quando o texto cresce.
            if a.editando_bloco && a.selecao == Selecao::Bloco(i) {
                continue;
            }
            if let Some(b) = a.estado.blocos.get(i)
                && !b.apagado()
                && b.pagina == pagina
            {
                let refluxo = if b.pagina == b.pagina_original {
                    desloc_em(b.area.y)
                } else {
                    0.0
                };
                let area =
                    reflow::area_bloco_com_margens(b, a.estado.margens).deslocado(0.0, refluxo);
                contexto.rectangle(area.x, area.y, area.largura, area.altura);
                let _ = contexto.stroke();
            }
        }
        for &i in &sel.campos {
            if let Some(c) = a.estado.campos.get(i)
                && c.pagina == pagina
            {
                let refluxo = if c.pagina == c.pagina_original {
                    desloc_em(c.area.y)
                } else {
                    0.0
                };
                let area = c.area_texto().deslocado(0.0, refluxo);
                contexto.rectangle(area.x, area.y, area.largura, area.altura);
                let _ = contexto.stroke();
            }
        }
        for &i in &sel.imagens {
            if let Some(img) = a.estado.imagens.get(i)
                && img.pagina == pagina
            {
                let area = img.area.deslocado(0.0, desloc_em(img.area.y));
                contexto.rectangle(area.x, area.y, area.largura, area.altura);
                let _ = contexto.stroke();
            }
        }
        for &i in &sel.originais {
            if let Some(o) = a.imagens_originais.get(i)
                && o.pagina == pagina
            {
                let area = o.area.deslocado(0.0, desloc_em(o.area.y));
                contexto.rectangle(area.x, area.y, area.largura, area.altura);
                let _ = contexto.stroke();
            }
        }
        for &i in &sel.formas {
            if let Some(forma) = a.estado.formas.get(i)
                && !forma.apagada
                && forma.pagina == pagina
            {
                let area = forma.area.deslocado(0.0, desloc_em(forma.area.y));
                contexto.rectangle(area.x, area.y, area.largura, area.altura);
                let _ = contexto.stroke();
            }
        }
    }

    // Linhas de margem editáveis (só no grupo Layout): quatro
    // linhas discretas; a sob o mouse/arrasto ganha nome e
    // medida em cm ao vivo. Fora do Layout, folha limpa.
    if a.mostrar_margens {
        let m = a.estado.margens;
        let linhas: [(u8, f64, f64, f64, f64, f64); 4] = [
            (0, m.esquerda, m.cima, largura - m.direita, m.cima, m.cima),
            (
                1,
                m.esquerda,
                altura - m.baixo,
                largura - m.direita,
                altura - m.baixo,
                m.baixo,
            ),
            (
                2,
                m.esquerda,
                m.cima,
                m.esquerda,
                altura - m.baixo,
                m.esquerda,
            ),
            (
                3,
                largura - m.direita,
                m.cima,
                largura - m.direita,
                altura - m.baixo,
                m.direita,
            ),
        ];
        let arrastando = match a.arrasto.as_ref().map(|x| x.tipo) {
            Some(super::super::super::janela::TipoArrasto::Margem(q)) => Some(q),
            _ => None,
        };
        for (qual, x1, y1, x2, y2, valor_pt) in linhas {
            let ativa = a.margem_hover == Some(qual) || arrastando == Some(qual);
            if ativa {
                contexto.set_source_rgba(0.1, 0.45, 0.95, 0.95);
                contexto.set_line_width(2.2 / zoom.max(0.1));
            } else {
                contexto.set_source_rgba(0.1, 0.45, 0.95, 0.45);
                contexto.set_line_width(1.2 / zoom.max(0.1));
            }
            contexto.move_to(x1, y1);
            contexto.line_to(x2, y2);
            let _ = contexto.stroke();
            if ativa {
                let textos = a.textos();
                let nome = match qual {
                    0 => textos.margem_superior_cm,
                    1 => textos.margem_inferior_cm,
                    2 => textos.margem_esquerda_cm,
                    _ => textos.margem_direita_cm,
                };
                let cm = valor_pt * 2.54 / 72.0;
                let rotulo = format!("{nome}: {}", format!("{cm:.1}").replace('.', ","));
                contexto.select_font_face(
                    "Sans",
                    cairo::FontSlant::Normal,
                    cairo::FontWeight::Bold,
                );
                contexto.set_font_size(11.0 / zoom.max(0.1));
                let largura_rotulo = contexto
                    .text_extents(&rotulo)
                    .map(|ext| ext.width())
                    .unwrap_or(0.0);
                let (lx, ly) = match qual {
                    0 => (x1 + 4.0 / zoom, y1 - 5.0 / zoom),
                    1 => (x1 + 4.0 / zoom, y1 + 14.0 / zoom),
                    2 => (x1 + 5.0 / zoom, y1 + 14.0 / zoom),
                    _ => (x1 - largura_rotulo - 5.0 / zoom, y1 + 14.0 / zoom),
                };
                contexto.set_source_rgba(0.1, 0.45, 0.95, 0.92);
                contexto.rectangle(
                    lx - 4.0 / zoom,
                    ly - 12.0 / zoom,
                    largura_rotulo + 8.0 / zoom,
                    16.0 / zoom,
                );
                let _ = contexto.fill();
                contexto.set_source_rgb(1.0, 1.0, 1.0);
                contexto.move_to(lx, ly);
                let _ = contexto.show_text(&rotulo);
            }
        }
    }
    contexto.restore().ok();

    // Moldura e alças da seleção por cima do recorte da
    // folha: dimensionar até/passar da borda, a alça segue o
    // cursor no fundo cinza — recortada, ela sumia na borda e
    // parecia ímã prendendo o cursor.
    let area_selecao = match a.selecao {
        Selecao::Imagem(i) if a.cortando.is_none() => a
            .estado
            .imagens
            .get(i)
            .filter(|img| img.pagina == pagina && !img.apagada)
            .map(|img| img.area.deslocado(0.0, desloc_em(img.area.y))),
        Selecao::ImagemOriginal(i) => a
            .imagens_originais
            .get(i)
            .filter(|o| o.pagina == pagina && !imagem_original_mexida(a, o))
            .map(|o| o.area.deslocado(0.0, desloc_em(o.area.y))),
        Selecao::Forma(i) => a
            .estado
            .formas
            .get(i)
            .filter(|f| f.pagina == pagina && !f.apagada)
            .map(|f| f.area.deslocado(0.0, desloc_em(f.area.y))),
        _ => None,
    };
    if let Some(area) = area_selecao {
        contexto.save().ok();
        contexto.translate(MARGEM_FOLHA, MARGEM_FOLHA);
        contexto.scale(zoom, zoom);
        contexto.set_source_rgba(0.25, 0.45, 0.9, 0.95);
        contexto.set_line_width(1.6 / zoom.max(0.1));
        contexto.rectangle(area.x, area.y, area.largura, area.altura);
        let _ = contexto.stroke();
        desenhar_alcas(contexto, area, zoom);
        contexto.restore().ok();
    }
}

/// A guia aparece na tela? Só margem (início/fim) e linha
/// central do eixo; guia de vizinho, de borda da página e
/// qualquer intermediária fica transparente, com o encaixe
/// valendo igual. Pura e testável.
fn guia_visivel(coordenada: f64, tamanho: f64, margem_inicio: f64, margem_fim: f64) -> bool {
    let perto = |linha: f64| (coordenada - linha).abs() < 0.01;
    perto(margem_inicio) || perto(tamanho / 2.0) || perto(tamanho - margem_fim)
}

/// Alfa do fundo do retângulo de seleção: translúcido leve
/// só enquanto arrasta desenhando; depois de soltar, sem
/// fundo — só contorno sólido e contorno dos itens.
fn fundo_selecao_area(desenhando: bool) -> Option<f64> {
    desenhando.then_some(0.10)
}

#[cfg(test)]
mod tests {
    use super::{fundo_selecao_area, guia_visivel};

    #[test]
    fn guia_so_margem_e_centro_aparecem() {
        // Eixo X de A4 com margem padrão de 2 cm.
        assert!(guia_visivel(56.69, 595.0, 56.69, 56.69));
        assert!(guia_visivel(297.5, 595.0, 56.69, 56.69));
        assert!(guia_visivel(595.0 - 56.69, 595.0, 56.69, 56.69));
        // Borda da página e vizinho intermediário: encaixa,
        // mas não desenha.
        assert!(!guia_visivel(0.0, 595.0, 56.69, 56.69));
        assert!(!guia_visivel(595.0, 595.0, 56.69, 56.69));
        assert!(!guia_visivel(200.0, 595.0, 56.69, 56.69));
        // Eixo Y, idem.
        assert!(guia_visivel(421.0, 842.0, 56.69, 56.69));
        assert!(!guia_visivel(300.0, 842.0, 56.69, 56.69));
    }

    #[test]
    fn selecao_area_sem_fundo_depois_de_soltar() {
        assert_eq!(fundo_selecao_area(true), Some(0.10));
        assert_eq!(fundo_selecao_area(false), None);
    }
}
