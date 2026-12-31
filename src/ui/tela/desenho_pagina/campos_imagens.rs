//! Parte de `desenho_pagina.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

pub(super) fn desenhar_campos_imagens(
    a: &mut App,
    contexto: &cairo::Context,
    pagina: usize,
    desloc_em: &dyn Fn(f64) -> f64,
    limite: f64,
    fundo: (f64, f64, f64),
    imagens_pagina: Vec<(usize, Imagem)>,
) {
    // Linha do documento mexida/apagada: cobre só as faixas
    // dos segmentos originais no fundo (cobrir a caixa
    // inteira apagaria o texto dentro de uma moldura).
    for forma in a.estado.formas.iter().filter(|f| {
        f.original
            .as_ref()
            .map(|o| o.pagina == pagina)
            .unwrap_or(false)
            && f.original_mexida()
    }) {
        if let Some(original) = &forma.original {
            contexto.set_source_rgb(fundo.0, fundo.1, fundo.2);
            for &(x1, y1, x2, y2) in &original.segmentos {
                let faixa = Retangulo::new(
                    x1.min(x2) - 2.0,
                    y1.min(y2) - 2.0,
                    (x2 - x1).abs() + 4.0,
                    (y2 - y1).abs() + 4.0,
                )
                .deslocado(0.0, desloc_em(y1.min(y2)));
                contexto.rectangle(faixa.x, faixa.y, faixa.largura, faixa.altura);
                let _ = contexto.fill();
            }
        }
    }

    // Campos e caixinhas: fundo azul marca onde dá pra
    // preencher (parágrafo é contorno laranja, sem fundo);
    // texto/X preenchido sempre aparece.
    {
        for (i, campo) in a.estado.campos.iter().enumerate() {
            if campo.pagina != pagina || campo.apagado {
                continue;
            }
            let selecionado = a.selecao == Selecao::Campo(i);
            let desloc = if campo.pagina == campo.pagina_original {
                desloc_em(campo.area.y)
            } else {
                0.0
            };
            let campo_area = campo.area.deslocado(0.0, desloc);
            // Texto arrastado: demarcação e texto acompanham a
            // nova posição; a linha impressa fica onde estava.
            let texto_area = campo.area_texto().deslocado(0.0, desloc);
            // Empurrado pra além da margem de baixo, o campo foi
            // pra página nova na cópia: não fica no rodapé aqui.
            if desloc > 0.5 && campo_area.baixo() > limite + 0.5 {
                continue;
            }
            if selecionado || a.hover == Some((0, i)) {
                contexto.set_source_rgba(0.35, 0.55, 1.0, if selecionado { 0.22 } else { 0.14 });
                contexto.rectangle(
                    texto_area.x,
                    texto_area.y,
                    texto_area.largura,
                    texto_area.altura,
                );
                let _ = contexto.fill();
                contexto.set_source_rgba(0.25, 0.45, 0.9, 0.45);
                contexto.set_line_width(0.7);
                contexto.rectangle(
                    texto_area.x,
                    texto_area.y,
                    texto_area.largura,
                    texto_area.altura,
                );
                let _ = contexto.stroke();
            }
            if !campo.texto.is_empty()
                && !(selecionado && a.editando_campo)
                && !(campo.valor_no_fluxo
                    && campo.texto == campo.texto_original
                    && campo.deslocamento == (0.0, 0.0))
            {
                // Mesma conta da cópia: quebras de linha viram
                // espaço e texto longo encolhe até caber na
                // largura do campo (menos o respiro) — na tela
                // ele vazava da borda e no arquivo saía menor
                // do que o usuário tinha visto.
                let texto_limpo = campo.texto.replace(['\n', '\r', '\t'], " ");
                let formato = bigpdfeditor::modelo::tamanho_campo_cabendo(
                    &campo.formato,
                    texto_area.largura,
                    bigpdfeditor::reflow::largura_texto(&texto_limpo, &campo.formato),
                );
                desenhar_linha_texto(
                    contexto,
                    texto_area.x + bigpdfeditor::modelo::RESPIRO_CAMPO,
                    // Base assentada na linha impressa (pé da
                    // área), igual digitando e na cópia — no
                    // tamanho final, inclusive encolhido.
                    campo.base_texto() + desloc - formato.tamanho * 0.75,
                    texto_area.largura,
                    &texto_limpo,
                    &formato,
                    true,
                );
            }
        }
        for (i, caixa) in a
            .estado
            .caixinhas
            .iter()
            .enumerate()
            .filter(|(_, c)| c.pagina == pagina)
        {
            let desloc = desloc_em(caixa.area.y);
            let ar = caixa.area.deslocado(0.0, desloc);
            if desloc > 0.5 && ar.baixo() > limite + 0.5 {
                continue;
            }
            // Caixinha é preenchimento: fundo azul só no hover.
            if a.hover == Some((1, i)) {
                contexto.set_source_rgba(0.35, 0.55, 1.0, 0.18);
                contexto.rectangle(ar.x, ar.y, ar.largura, ar.altura);
                let _ = contexto.fill();
            }
            if caixa.marcada_original && !caixa.marcada && caixa.texto.is_empty() {
                // Desmarcou: cobre só o X desenhado.
                let (x_area, _) = bigpdfeditor::modelo::area_x_caixinha(ar, caixa.largura_vao);
                contexto.set_source_rgb(fundo.0, fundo.1, fundo.2);
                let cobrir = x_area.expandido(1.0);
                contexto.rectangle(cobrir.x, cobrir.y, cobrir.largura, cobrir.altura);
                let _ = contexto.fill();
                continue;
            }
            // Número já desenhado na página e intacto: desenhar
            // o valor azul por cima duplicava deslocado sobre
            // o original (foto registrada, "(19)"). Igual à
            // trava do X original e à da cópia.
            if !caixa.texto.is_empty() && caixa.texto == caixa.texto_original {
                continue;
            }
            if !caixa.texto_original.is_empty() && caixa.texto != caixa.texto_original {
                // Trocou/apagou o número que já estava na
                // página: cobre o antigo dentro do vão antes
                // de desenhar o novo (ou nada, se apagou).
                let largura = ar.largura.max(caixa.largura_vao);
                let centro = ar.x + ar.largura / 2.0;
                contexto.set_source_rgb(fundo.0, fundo.1, fundo.2);
                contexto.rectangle(centro - largura / 2.0, ar.y, largura, ar.altura);
                let _ = contexto.fill();
                if caixa.texto.is_empty() {
                    continue;
                }
            }
            if !caixa.marcada && caixa.texto.is_empty() {
                continue;
            }
            if caixa.marcada && caixa.marcada_original {
                continue;
            }
            contexto.set_source_rgb(Cor::AZUL_CANETA.r, Cor::AZUL_CANETA.g, Cor::AZUL_CANETA.b);
            if !caixa.texto.is_empty() {
                // Número digitado dentro dos parênteses,
                // centrado no vão.
                contexto.select_font_face(
                    "Sans",
                    cairo::FontSlant::Normal,
                    cairo::FontWeight::Bold,
                );
                contexto.set_font_size(ar.altura * 1.1);
                let (largura_texto, x_bearing) = contexto
                    .text_extents(&caixa.texto)
                    .map(|ext| (ext.width(), ext.x_bearing()))
                    .unwrap_or((0.0, 0.0));
                contexto.move_to(
                    ar.x + (ar.largura - largura_texto) / 2.0 - x_bearing,
                    ar.y + ar.altura * 0.88,
                );
                let _ = contexto.show_text(&caixa.texto);
                continue;
            }
            // X quadrado e centrado no vão: nem tocando no
            // colchete, nem espremido na vertical.
            let (x_area, espessura) = bigpdfeditor::modelo::area_x_caixinha(ar, caixa.largura_vao);
            contexto.set_line_width(espessura);
            contexto.move_to(x_area.x, x_area.y);
            contexto.line_to(x_area.direita(), x_area.baixo());
            contexto.move_to(x_area.x, x_area.baixo());
            contexto.line_to(x_area.direita(), x_area.y);
            let _ = contexto.stroke();
        }
    }

    for (i, imagem) in &imagens_pagina {
        let desloc_area = desloc_em(imagem.area.y);
        let imagem = &Imagem {
            area: imagem.area.deslocado(0.0, desloc_area),
            ..imagem.clone()
        };
        if imagem.apagada {
            continue;
        }
        // Empurrada pra além da margem de baixo, foi pra página
        // nova na cópia (a cobertura acima já apagou o original).
        if desloc_area > 0.5 && imagem.area.baixo() > limite + 0.5 {
            continue;
        }
        if imagem.rgba.is_empty() {
            // Imagem original movida sem prévia: a moldura
            // da seleção é desenhada no fim, por cima do
            // recorte da folha (uma vez só, igual às outras).
            continue;
        }
        if imagem.sombra > 0.001 {
            let (dx, dy) = imagem.sombra_deslocamento();
            let suavidade = imagem.sombra_suavidade.clamp(0.0, 1.0);
            let camadas = 1 + (suavidade * 7.0).round() as i32;
            for camada in (0..camadas).rev() {
                let espalha = camada as f64 * suavidade * 3.0;
                let fracao = 1.0 - camada as f64 / camadas as f64;
                let cinza = 1.0 - imagem.sombra.clamp(0.0, 1.0) * 0.45 * fracao;
                contexto.set_source_rgb(cinza, cinza, cinza);
                contexto.rectangle(
                    imagem.area.x + dx - espalha,
                    imagem.area.y + dy - espalha,
                    imagem.area.largura + espalha * 2.0,
                    imagem.area.altura + espalha * 2.0,
                );
                let _ = contexto.fill();
            }
        }
        // Prévia em resolução de tela: alvo é o tamanho da
        // imagem na folha em pixels; cache só refaz quando o
        // zoom passa do alvo (ou encolhe muito).
        let alvo_largura = (imagem.area.largura * a.zoom).ceil().max(1.0) as u32;
        let alvo_altura = (imagem.area.altura * a.zoom).ceil().max(1.0) as u32;
        let precisa_refazer = a
            .superficies_imagem
            .get(i)
            .map(|(_, alvo)| *alvo < alvo_largura || *alvo > alvo_largura * 2)
            .unwrap_or(true);
        if precisa_refazer {
            guardar_superficie_imagem(
                a,
                *i,
                superficie_de_imagem(imagem, alvo_largura, alvo_altura),
                alvo_largura,
            );
        }
        let superficie = &a.superficies_imagem[i].0;
        contexto.save().ok();
        let rotacao = ((imagem.rotacao % 360) + 360) % 360;
        if rotacao == 0 {
            contexto.translate(imagem.area.x, imagem.area.y);
            contexto.scale(
                imagem.area.largura / superficie.width().max(1) as f64,
                imagem.area.altura / superficie.height().max(1) as f64,
            );
        } else {
            // Gira em torno do centro da caixa envolvente; a
            // imagem sem giro tem largura/altura trocadas em 90/270.
            let (w, h) = if rotacao == 180 {
                (imagem.area.largura, imagem.area.altura)
            } else {
                (imagem.area.altura, imagem.area.largura)
            };
            contexto.translate(
                imagem.area.x + imagem.area.largura / 2.0,
                imagem.area.y + imagem.area.altura / 2.0,
            );
            contexto.rotate((rotacao as f64).to_radians());
            contexto.translate(-w / 2.0, -h / 2.0);
            contexto.scale(
                w / superficie.width().max(1) as f64,
                h / superficie.height().max(1) as f64,
            );
        }
        let _ = contexto.set_source_surface(superficie, 0.0, 0.0);
        let _ = contexto.paint();
        contexto.restore().ok();
        if a.selecao == Selecao::Imagem(*i) {
            // Cortando: UMA demarcação só, a moldura do corte.
            // Sem cortar, moldura/alças da seleção vão no fim,
            // por cima do recorte da folha — aqui dentro
            // duplicava o traço (e com largura em pt: 6,4px
            // de moldura no zoom 4, fio no zoom baixo).
            if let Some(corte) = a.area_corte(*i) {
                // Escurece o que sai, mostra o que fica.
                contexto.set_source_rgba(0.0, 0.0, 0.0, 0.45);
                contexto.rectangle(
                    imagem.area.x,
                    imagem.area.y,
                    imagem.area.largura,
                    corte.y - imagem.area.y,
                );
                let _ = contexto.fill();
                contexto.rectangle(
                    imagem.area.x,
                    corte.baixo(),
                    imagem.area.largura,
                    imagem.area.baixo() - corte.baixo(),
                );
                let _ = contexto.fill();
                contexto.rectangle(
                    imagem.area.x,
                    corte.y,
                    corte.x - imagem.area.x,
                    corte.altura,
                );
                let _ = contexto.fill();
                contexto.rectangle(
                    corte.direita(),
                    corte.y,
                    imagem.area.direita() - corte.direita(),
                    corte.altura,
                );
                let _ = contexto.fill();
                contexto.set_source_rgba(1.0, 1.0, 1.0, 0.95);
                contexto.set_line_width(1.6 / a.zoom.max(0.1));
                contexto.rectangle(corte.x, corte.y, corte.largura, corte.altura);
                let _ = contexto.stroke();
                desenhar_alcas(contexto, corte, a.zoom);
            }
        }
    }
}
