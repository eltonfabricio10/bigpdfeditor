//! Parte de `tela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::janela::{
    App, Compartilhado, LIMITE_CACHE_BYTES, MARGEM_FOLHA, RESPIRO_FOLHA, Selecao,
};
use super::super::motor;
use super::*;
use bigpdfeditor::modelo::*;
use bigpdfeditor::reflow;
use gtk4::cairo;
use std::collections::HashMap;

// ---------------------------------------------------------------------
// Desenho da folha
// ---------------------------------------------------------------------

/// Rolagem contínua: desenha só as páginas visíveis no recorte
/// atual (mais nada — arquivo de 1.000 páginas não renderiza o
/// documento inteiro). Fora da tela, a altura certa já está no
/// tamanho do conteúdo, então a barra não pula.
mod coberturas;
use coberturas::*;
mod campos_imagens;
use campos_imagens::*;
mod selecao;
use selecao::*;

pub(in super::super) fn desenhar(
    app: &Compartilhado,
    contexto: &cairo::Context,
    origem: (f64, f64),
) {
    // Escala do dispositivo pra folha renderizar nítida.
    {
        let escala = contexto.target().device_scale().0.clamp(1.0, 3.0);
        let mut a = app.borrow_mut();
        if (a.escala_tela - escala).abs() > 0.01 {
            a.escala_tela = escala;
        }
    }
    contexto.set_source_rgb(0.55, 0.56, 0.58);
    let _ = contexto.paint();
    contexto.translate(origem.0, origem.1);
    let paginas = {
        let a = app.borrow();
        if a.documento.is_none() {
            return;
        }
        let (_, y0, _, y1) =
            contexto
                .clip_extents()
                .unwrap_or((0.0, f64::NEG_INFINITY, 0.0, f64::INFINITY));
        paginas_visiveis(&a.tamanhos, a.zoom, y0, y1)
    };
    for (pagina, ox, oy) in paginas {
        contexto.save().ok();
        contexto.translate(ox - MARGEM_FOLHA, oy - MARGEM_FOLHA);
        desenhar_pagina(app, contexto, pagina);
        contexto.restore().ok();
    }
}

/// Percorre as origens uma única vez por quadro, mesmo em documentos longos.
fn paginas_visiveis(
    tamanhos: &[(f64, f64)],
    zoom: f64,
    y0: f64,
    y1: f64,
) -> Vec<(usize, f64, f64)> {
    let largura_maxima = tamanhos.iter().map(|t| t.0).fold(595.0, f64::max);
    let mut y = MARGEM_FOLHA;
    let mut visiveis = Vec::new();
    for (pagina, &(largura, altura)) in tamanhos.iter().enumerate() {
        if y > y1 {
            break;
        }
        let baixo = y + altura * zoom;
        if baixo >= y0 {
            let x = MARGEM_FOLHA + (largura_maxima - largura) * zoom / 2.0;
            visiveis.push((pagina, x, y));
        }
        y = baixo + RESPIRO_FOLHA;
    }
    visiveis
}

#[cfg(test)]
mod testes_visibilidade {
    use super::*;

    #[test]
    fn recorte_respeita_alturas_margens_e_larguras() {
        let tamanhos = [(600.0, 100.0), (400.0, 200.0), (500.0, 80.0)];
        let y = MARGEM_FOLHA + 200.0 + super::RESPIRO_FOLHA;
        let visiveis = paginas_visiveis(&tamanhos, 2.0, y, y + 10.0);
        assert_eq!(visiveis, vec![(1, MARGEM_FOLHA + 200.0, y)]);
        assert!(paginas_visiveis(&tamanhos, 2.0, -100.0, 0.0).is_empty());
        assert!(paginas_visiveis(&[], 1.0, 0.0, 100.0).is_empty());
    }
}

pub(in super::super) fn desenhar_pagina(
    app: &Compartilhado,
    contexto: &cairo::Context,
    pagina: usize,
) {
    let mut a = app.borrow_mut();
    let (largura, altura) = a.tamanhos.get(pagina).copied().unwrap_or((595.0, 842.0));
    let zoom = a.zoom;
    let escala = a.escala_tela;
    let chave = (pagina, (zoom * escala * 100.0) as i32);
    // Ctrl+roda: com superfície de outro zoom no cache, a
    // prévia escalada segura o quadro e o render exato só
    // entra quando a roda para (zoom_previa desliga).
    let previa_cache =
        a.zoom_previa && !a.cache.contains_key(&chave) && a.cache.keys().any(|&(p, _)| p == pagina);
    if !a.cache.contains_key(&chave) && !previa_cache {
        let superficie = {
            let pagina_doc = a.estado.paginas.get(pagina).copied();
            match pagina_doc {
                Some(doc) if doc.origem.is_none() => {
                    folha_em_branco(doc.largura, doc.altura, zoom, escala)
                }
                Some(doc) => {
                    let documento = a.documento.as_ref().unwrap();
                    renderizar_pagina(documento, doc.origem.unwrap_or(pagina), zoom, escala)
                        .map(|s| girar_superficie(s, doc.rotacao))
                }
                None => {
                    let documento = a.documento.as_ref().unwrap();
                    renderizar_pagina(documento, pagina, zoom, escala)
                }
            }
        };
        if let Some(superficie) = superficie {
            guardar_cache(&mut a, pagina, zoom * escala, superficie);
        }
    }

    // Deltas dos parágrafos editados desta página, calculados
    // uma vez por desenho e reusados no fundo e em tudo que vai
    // por cima (antes cada campo/caixinha requebrava o texto).
    let deltas = deltas_da_pagina(&a, pagina);
    let cortes = cortes_de(&deltas, altura);
    let desloc_em = |y: f64| deslocamento_deltas(&deltas, y, None, None);
    let deslocamentos: HashMap<usize, f64> = a
        .estado
        .blocos
        .iter()
        .enumerate()
        .filter(|(_, b)| b.pagina == pagina || b.pagina_original == pagina)
        .map(|(i, b)| {
            // No destino de outra página, sem refluxo da origem.
            let desloc = if b.pagina == pagina && b.pagina != b.pagina_original {
                0.0
            } else {
                deslocamento_deltas(&deltas, b.area.y, Some(i), None)
            };
            (i, desloc)
        })
        .collect();
    let delta_proprio: HashMap<usize, f64> = deltas.iter().map(|d| (d.indice, d.delta)).collect();
    let limite = (altura - MARGEM_BAIXO).max(0.0);

    // Imagens originais que atravessam um corte sem descer na
    // cópia (topo acima do pé do parágrafo editado): o fundo em
    // faixas as cortaria ao meio, então são restauradas inteiras
    // no lugar depois das faixas. Se o usuário já mexeu nelas
    // (mover/apagar/substituir), quem manda é a imagem colocada.
    let atravessa_corte = |area: &Retangulo| {
        deltas
            .iter()
            .any(|d| area.y < d.baixo - 2.0 && area.baixo() > d.baixo)
    };
    let mut restauracoes: Vec<Restauracao> = Vec::new();
    if !cortes.is_empty() {
        for original in a
            .imagens_originais
            .iter()
            .filter(|o| o.pagina == pagina && atravessa_corte(&o.area))
            .filter(|o| !imagem_original_mexida(&a, o))
        {
            restauracoes.push(Restauracao {
                faixas: vec![original.area],
                desloc_topo: desloc_em(original.area.y),
                desloc_pe: desloc_em(original.area.baixo()),
                cobrir_inteiro: false,
            });
        }
        // Vetorial que atravessa o corte (borda de tabela
        // envolvendo o parágrafo): na cópia não desce, na tela
        // as faixas esticavam a borda. Restaura os segmentos.
        for caminho in a
            .caminhos
            .iter()
            .filter(|c| c.pagina == pagina && atravessa_corte(&c.area))
        {
            restauracoes.push(Restauracao {
                faixas: caminho.faixas.clone(),
                desloc_topo: desloc_em(caminho.area.y),
                desloc_pe: desloc_em(caminho.area.baixo()),
                cobrir_inteiro: true,
            });
        }
    }
    // Itens empurrados cruzando a margem de baixo: inteiro pra
    // página nova na cópia, inteiro fora da folha na prévia.
    let mut ocultar: Vec<Retangulo> = Vec::new();
    if !cortes.is_empty() {
        let mut considerar = |area: Retangulo| {
            let desloc = desloc_em(area.y);
            let deslocada = area.deslocado(0.0, desloc);
            if desloc > 0.5 && deslocada.baixo() > limite + 0.5 && deslocada.y < limite {
                ocultar.push(deslocada);
            }
        };
        for original in a
            .imagens_originais
            .iter()
            .filter(|o| o.pagina == pagina && !imagem_original_mexida(&a, o))
        {
            considerar(original.area);
        }
        for caminho in a.caminhos.iter().filter(|c| c.pagina == pagina) {
            considerar(caminho.area);
        }
        for bloco in a
            .estado
            .blocos
            .iter()
            .filter(|b| b.pagina_original == pagina && !b.foi_editado())
        {
            considerar(bloco.area);
        }
        for campo in a
            .estado
            .campos
            .iter()
            .filter(|c| c.pagina_original == pagina)
        {
            considerar(campo.area);
        }
        for (_i, caixa) in a
            .estado
            .caixinhas
            .iter()
            .enumerate()
            .filter(|(_, c)| c.pagina == pagina)
        {
            considerar(caixa.area);
        }
    }

    // Áreas que vão precisar de cobertura com cor de fundo
    // local: bloco editado/selecionado e imagem original que
    // foi movida/apagada/substituída.
    let areas_cobertura_bloco: Vec<(usize, f64, f64, f64, f64)> = a
        .estado
        .blocos
        .iter()
        .enumerate()
        .filter(|(i, b)| {
            b.pagina_original == pagina
                && (b.foi_editado() || (a.selecao == Selecao::Bloco(*i) && a.editando_bloco))
        })
        .map(|(i, b)| (i, b.area.x, b.area.direita(), b.area.y, b.area.baixo()))
        .collect();
    let areas_cobertura_imagem: Vec<(usize, f64, f64)> = a
        .estado
        .imagens
        .iter()
        .enumerate()
        .filter(|(_, img)| {
            img.cobrir_pagina
                .map(|p| p == pagina)
                .unwrap_or(img.pagina == pagina)
        })
        .filter_map(|(i, img)| img.cobrir_original.map(|o| (i, o.y, o.baixo())))
        .collect();

    let apagadas: Vec<Retangulo> = a
        .estado
        .blocos
        .iter()
        .enumerate()
        .filter(|(i, b)| {
            b.pagina_original == pagina
                && b.apagado()
                && !(a.editando_bloco && a.selecao == Selecao::Bloco(*i))
        })
        .map(|(_, b)| b.area)
        .collect();
    // Sombra + página renderizada (em faixas deslocadas quando
    // há parágrafo editado empurrando o resto).
    let (previa, cores_bloco, cores_imagem) = match a.cache.get_mut(&chave) {
        Some(superficie) => {
            let previa = if cortes.is_empty() {
                None
            } else {
                Some(preparar_previa(superficie, &cortes, altura, zoom, apagadas))
            };
            let cores = |areas: &[(usize, f64, f64)],
                         superficie: &mut cairo::ImageSurface|
             -> HashMap<usize, (f64, f64, f64)> {
                areas
                    .iter()
                    .filter_map(|&(i, topo, pe)| {
                        cor_fundo_perto(superficie, topo, pe, zoom).map(|cor| (i, cor))
                    })
                    .collect()
            };
            let cores_bloco: HashMap<usize, FaixasCor> = areas_cobertura_bloco
                .iter()
                .map(|&(i, esquerda, direita, topo, pe)| {
                    let fundo =
                        cor_fundo_perto(superficie, topo, pe, zoom).unwrap_or((1.0, 1.0, 1.0));
                    (
                        i,
                        cores_fundo_faixas(superficie, esquerda, direita, topo, pe, zoom, fundo),
                    )
                })
                .filter(|(_, faixas)| !faixas.is_empty())
                .collect();
            let cores_imagem = cores(&areas_cobertura_imagem, superficie);
            (previa, cores_bloco, cores_imagem)
        }
        None => (None, HashMap::new(), HashMap::new()),
    };
    let fundo = previa.as_ref().map(|p| p.fundo).unwrap_or((1.0, 1.0, 1.0));
    if let Some(superficie) = a.cache.get(&chave) {
        pintar_fundo(
            contexto,
            superficie,
            previa.as_ref(),
            &restauracoes,
            &ocultar,
            largura,
            altura,
            zoom,
        );
    } else if previa_cache {
        // Superfície do zoom mais perto, escalada pro zoom
        // atual: folha inteira no lugar certo, sem quadro
        // cinza nem salto enquanto a roda gira.
        let perto = a
            .cache
            .keys()
            .filter(|&&(p, _)| p == pagina)
            .min_by_key(|&&(_, z)| (z - chave.1).abs())
            .copied();
        if let Some(chave_perto) = perto
            && let Some(superficie) = a.cache.get(&chave_perto)
        {
            let zoom_perto = chave_perto.1 as f64 / 100.0;
            contexto.save().ok();
            contexto.scale(zoom / zoom_perto, zoom / zoom_perto);
            pintar_fundo(
                contexto,
                superficie,
                None,
                &[],
                &ocultar,
                largura,
                altura,
                zoom_perto,
            );
            contexto.restore().ok();
        }
    }

    let imagens_pagina = desenhar_coberturas(
        &mut a,
        contexto,
        pagina,
        largura,
        altura,
        zoom,
        &desloc_em,
        &deslocamentos,
        &delta_proprio,
        limite,
        &cores_bloco,
        &cores_imagem,
        fundo,
    );
    desenhar_campos_imagens(
        &mut a,
        contexto,
        pagina,
        &desloc_em,
        limite,
        fundo,
        imagens_pagina,
    );
    desenhar_formas_selecao(&a, contexto, pagina, largura, altura, zoom, &desloc_em);
}

/// `base` menos `furo`: até 4 pedaços (cima, baixo, esquerda,
/// direita). Sem sobreposição, devolve a base inteira.
fn subtrair_retangulo(base: Retangulo, furo: Retangulo) -> Vec<Retangulo> {
    let x0 = base.x.max(furo.x);
    let y0 = base.y.max(furo.y);
    let x1 = base.direita().min(furo.direita());
    let y1 = base.baixo().min(furo.baixo());
    if x1 <= x0 || y1 <= y0 {
        return vec![base];
    }
    let mut pedacos = Vec::new();
    let mut empurrar = |x: f64, y: f64, largura: f64, altura: f64| {
        if largura > 0.0 && altura > 0.0 {
            pedacos.push(Retangulo::new(x, y, largura, altura));
        }
    };
    empurrar(base.x, base.y, base.largura, y0 - base.y);
    empurrar(base.x, y1, base.largura, base.baixo() - y1);
    empurrar(base.x, y0, x0 - base.x, y1 - y0);
    empurrar(x1, y0, base.direita() - x1, y1 - y0);
    pedacos
}

/// Forma na tela: mesmo desenho que sai na cópia.
pub(in super::super) fn desenhar_forma(contexto: &cairo::Context, forma: &Forma) {
    let a = forma.area;
    contexto.save().ok();
    // Linha/desenho do documento: os segmentos dele, mapeados
    // pra área atual — tabela continua tabela.
    let segmentos = forma.segmentos_atuais();
    if !segmentos.is_empty() {
        for (x1, y1, x2, y2) in segmentos {
            contexto.move_to(x1, y1);
            contexto.line_to(x2, y2);
        }
        if let Some(cor) = forma.preenchimento {
            contexto.set_source_rgb(cor.r, cor.g, cor.b);
            let _ = contexto.fill_preserve();
        }
        let borda = forma.cor_borda;
        contexto.set_source_rgb(borda.r, borda.g, borda.b);
        contexto.set_line_width(forma.espessura.max(0.1));
        contexto.set_line_join(cairo::LineJoin::Round);
        contexto.set_line_cap(cairo::LineCap::Round);
        let _ = contexto.stroke();
        contexto.restore().ok();
        return;
    }
    match forma.tipo {
        TipoForma::Retangulo => contexto.rectangle(a.x, a.y, a.largura, a.altura),
        TipoForma::Elipse => {
            contexto.translate(a.x + a.largura / 2.0, a.y + a.altura / 2.0);
            contexto.scale(a.largura / 2.0, a.altura / 2.0);
            contexto.arc(0.0, 0.0, 1.0, 0.0, std::f64::consts::TAU);
            contexto.restore().ok();
            contexto.save().ok();
        }
        TipoForma::Triangulo => {
            contexto.move_to(a.x + a.largura / 2.0, a.y);
            contexto.line_to(a.direita(), a.baixo());
            contexto.line_to(a.x, a.baixo());
            contexto.close_path();
        }
        TipoForma::Linha | TipoForma::Seta => {
            let y = a.y + a.altura / 2.0;
            contexto.move_to(a.x, y);
            contexto.line_to(a.direita(), y);
            if forma.tipo == TipoForma::Seta {
                let ponta = (a.altura * 0.45).clamp(6.0, 28.0);
                contexto.move_to(a.direita() - ponta, y - ponta * 0.55);
                contexto.line_to(a.direita(), y);
                contexto.line_to(a.direita() - ponta, y + ponta * 0.55);
            }
        }
    }
    if let Some(cor) = forma.preenchimento
        && !matches!(forma.tipo, TipoForma::Linha | TipoForma::Seta)
    {
        contexto.set_source_rgb(cor.r, cor.g, cor.b);
        let _ = contexto.fill_preserve();
    }
    let borda = forma.cor_borda;
    contexto.set_source_rgb(borda.r, borda.g, borda.b);
    contexto.set_line_width(forma.espessura.max(0.1));
    contexto.set_line_join(cairo::LineJoin::Round);
    contexto.set_line_cap(cairo::LineCap::Round);
    let _ = contexto.stroke();
    contexto.restore().ok();
}

#[cfg(test)]
mod testes_cobertura {
    use super::subtrair_retangulo;
    use bigpdfeditor::modelo::Retangulo;

    #[test]
    fn cobertura_fura_onde_esta_a_imagem_da_frente() {
        // Fundo 0..100, frente 50..100 x 25..75: sobra a
        // esquerda inteira mais cima/baixo da direita, e
        // nenhum pedaço cobre a frente.
        let pedacos = subtrair_retangulo(
            Retangulo::new(0.0, 0.0, 100.0, 100.0),
            Retangulo::new(50.0, 25.0, 50.0, 50.0),
        );
        let area: f64 = pedacos.iter().map(|p| p.area()).sum();
        assert!((area - 7500.0).abs() < 0.01);
        for pedaco in &pedacos {
            assert_eq!(
                pedaco.sobreposicao(&Retangulo::new(50.0, 25.0, 50.0, 50.0)),
                0.0
            );
        }
        // Sem sobreposição não mexe.
        let inteiro = subtrair_retangulo(
            Retangulo::new(0.0, 0.0, 10.0, 10.0),
            Retangulo::new(50.0, 50.0, 10.0, 10.0),
        );
        assert_eq!(inteiro.len(), 1);
    }
}
