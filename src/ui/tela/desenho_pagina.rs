//! Parte de `tela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::janela::{App, Compartilhado, LIMITE_CACHE_BYTES, MARGEM_FOLHA, Selecao};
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
pub(in super::super) fn desenhar(
    app: &Compartilhado,
    contexto: &cairo::Context,
    origem: (f64, f64),
) {
    contexto.set_source_rgb(0.55, 0.56, 0.58);
    let _ = contexto.paint();
    contexto.translate(origem.0, origem.1);
    let paginas: Vec<usize> = {
        let a = app.borrow();
        if a.documento.is_none() {
            return;
        }
        let (_, y0, _, y1) = contexto.clip_extents().unwrap_or((0.0, 0.0, 0.0, 0.0));
        (0..a.tamanhos.len())
            .filter(|&p| {
                let (_, oy) = a.origem_pagina(p);
                let baixo = oy + a.tamanhos[p].1 * a.zoom;
                baixo >= y0 && oy <= y1
            })
            .collect()
    };
    for pagina in paginas {
        let (ox, oy) = app.borrow().origem_pagina(pagina);
        contexto.save().ok();
        contexto.translate(ox - MARGEM_FOLHA, oy - MARGEM_FOLHA);
        desenhar_pagina(app, contexto, pagina);
        contexto.restore().ok();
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
    let chave = (pagina, (zoom * 100.0) as i32);
    // Ctrl+roda: com superfície de outro zoom no cache, a
    // prévia escalada segura o quadro e o render exato só
    // entra quando a roda para (zoom_previa desliga).
    let previa_cache =
        a.zoom_previa && !a.cache.contains_key(&chave) && a.cache.keys().any(|&(p, _)| p == pagina);
    if !a.cache.contains_key(&chave) && !previa_cache {
        let superficie = {
            let pagina_doc = a.estado.paginas.get(pagina).copied();
            match pagina_doc {
                Some(doc) if doc.origem.is_none() => folha_em_branco(doc.largura, doc.altura, zoom),
                Some(doc) => {
                    let documento = a.documento.as_ref().unwrap();
                    renderizar_pagina(documento, doc.origem.unwrap_or(pagina), zoom)
                        .map(|s| girar_superficie(s, doc.rotacao))
                }
                None => {
                    let documento = a.documento.as_ref().unwrap();
                    renderizar_pagina(documento, pagina, zoom)
                }
            }
        };
        if let Some(superficie) = superficie {
            guardar_cache(&mut a, pagina, zoom, superficie);
        }
    }

    // Deltas dos parágrafos editados desta página, calculados
    // uma vez por desenho e reusados no fundo e em tudo que vai
    // por cima (antes cada campo/caixinha requebrava o texto).
    let deltas = deltas_da_pagina(&a, pagina);
    let cortes = cortes_de(&deltas, altura);
    let desloc_em = |y: f64| deslocamento_deltas(&deltas, y, None);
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
                deslocamento_deltas(&deltas, b.area.y, Some(i))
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
    let areas_cobertura_bloco: Vec<(usize, f64, f64)> = a
        .estado
        .blocos
        .iter()
        .enumerate()
        .filter(|(i, b)| {
            b.pagina_original == pagina
                && (b.foi_editado() || (a.selecao == Selecao::Bloco(*i) && a.editando_bloco))
        })
        .map(|(i, b)| (i, b.area.y, b.area.baixo()))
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
            let cores_bloco = cores(&areas_cobertura_bloco, superficie);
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

    // Daqui pra baixo, coordenadas em pontos do PDF, recortadas
    // na folha: edição que estourou não pinta no fundo cinza.
    contexto.save().ok();
    contexto.translate(MARGEM_FOLHA, MARGEM_FOLHA);
    contexto.scale(zoom, zoom);
    contexto.rectangle(0.0, 0.0, largura, altura);
    contexto.clip();

    // TODAS as coberturas primeiro, textos depois: cobrir e
    // desenhar na mesma passada fazia a máscara branca de um
    // bloco/campo/imagem apagar o começo das linhas do bloco
    // movido que caiu em cima dela. Bloco não editado
    // empurrado já desceu no fundo em faixas — cobrir e
    // redesenhar duplicaria o texto dele.
    {
        for (i, bloco) in a.estado.blocos.iter().enumerate() {
            // Cobertura é na página de origem, mesmo com o
            // bloco arrastado pra outra.
            if bloco.pagina_original != pagina {
                continue;
            }
            let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
            let selecionado =
                a.selecao == Selecao::Bloco(i) && a.editando_bloco && bloco.pagina == pagina;
            if bloco.eh_inserido() {
                // Caixa de texto nova: nada embaixo pra cobrir.
                continue;
            }
            if !bloco.foi_editado() && !selecionado {
                continue;
            }
            // Apagado e fora de edição: cobertura zero de
            // verdade. Sem isto sobrava a faixinha do respiro
            // (+4) pintada onde a área era, por cima do
            // vizinho que subiu pro lugar. Editando ele, a
            // cobertura inteira continua (vizinho não vaza
            // pra dentro do editor).
            if bloco.apagado() && !selecionado {
                continue;
            }
            // Cobre o texto original onde ele está no fundo: na
            // posição deslocada pelos editados acima. Ao
            // encolher, cobre só até onde o bloco novo alcança —
            // abaixo disso o conteúdo que subiu já está no fundo
            // e não pode ser apagado pela cobertura. Mas
            // enquanto ESTE bloco está em edição, a cobertura é
            // a área original inteira (união com a caixa do
            // editor): apagar tudo puxa o vizinho de baixo pra
            // dentro da caixa transparente do editor e ele
            // vazava por baixo do texto apagado (foto do
            // Elton). Fechou o editor, a cobertura volta ao
            // encolhido e o vizinho aparece subido, igual à
            // cópia.
            let delta = delta_proprio.get(&i).copied().unwrap_or(0.0);
            let (x_cobrir, largura_cobrir, altura_cobrir) = if selecionado {
                let altura_editor = altura_editor_bloco(&a, i, bloco);
                let x = bloco.area.x.min(bloco.area.x + bloco.deslocamento.0);
                let direita = bloco
                    .area
                    .direita()
                    .max(bloco.area.x + bloco.deslocamento.0 + reflow::largura_bloco(bloco));
                (
                    x,
                    direita - x,
                    bloco.area.altura.max(bloco.deslocamento.1 + altura_editor),
                )
            } else {
                (
                    bloco.area.x,
                    bloco.area.largura,
                    (bloco.area.altura + delta.min(0.0)).max(0.0),
                )
            };
            let cor_cobertura = cores_bloco.get(&i).copied().unwrap_or(fundo);
            contexto.set_source_rgb(cor_cobertura.0, cor_cobertura.1, cor_cobertura.2);
            // Bordas encaixadas no pixel da tela: borda
            // fracionária de máscara branca vira fio de cabelo.
            let encaixe = |v: f64| (v * zoom).round() / zoom;
            contexto.rectangle(
                encaixe(x_cobrir - 2.0),
                encaixe(bloco.area.y + desloc - 2.0),
                encaixe(largura_cobrir + 4.0),
                encaixe(altura_cobrir + 4.0),
            );
            let _ = contexto.fill();
        }
    }
    {
        // Cobertura de campo com valor mudado (original some).
        for campo in a
            .estado
            .campos
            .iter()
            .filter(|c| c.pagina_original == pagina)
        {
            if campo.texto == campo.texto_original {
                continue;
            }
            let desloc = desloc_em(campo.area.y);
            if desloc > 0.5 && campo.area.deslocado(0.0, desloc).baixo() > limite + 0.5 {
                continue;
            }
            let area = campo.area.deslocado(0.0, desloc);
            contexto.set_source_rgb(fundo.0, fundo.1, fundo.2);
            contexto.rectangle(area.x, area.y, area.largura, area.altura);
            let _ = contexto.fill();
        }
    }
    // Imagens colocadas/movidas.
    let imagens_pagina: Vec<(usize, Imagem)> = a
        .estado
        .imagens
        .iter()
        .enumerate()
        .filter(|(_, img)| img.pagina == pagina)
        .map(|(i, img)| (i, img.clone()))
        .collect();
    // Coberturas primeiro, imagens depois: cobrir na mesma
    // passada apagava a imagem da frente já desenhada (ou a
    // original intacta no fundo) ao mexer na de trás — ela
    // simplesmente sumia. A cobertura também fura onde há
    // imagem original intacta por cima: ali quem aparece é
    // ela, no fundo, sem ser apagada.
    let originais_intactas: Vec<Retangulo> = a
        .imagens_originais
        .iter()
        .filter(|o| o.pagina == pagina && !imagem_original_mexida(&a, o))
        .map(|o| o.area.deslocado(0.0, desloc_em(o.area.y)))
        .collect();
    // Cobertura na página de origem, mesmo com a imagem
    // arrastada pra outra (senão o original reaparecia lá).
    let imagens_cobrir: Vec<(usize, Imagem)> = a
        .estado
        .imagens
        .iter()
        .enumerate()
        .filter(|(_, img)| {
            img.cobrir_pagina
                .map(|p| p == pagina)
                .unwrap_or(img.pagina == pagina)
        })
        .map(|(i, img)| (i, img.clone()))
        .collect();
    for (i, imagem) in &imagens_cobrir {
        // Só cobre o original se tem pixel pra desenhar por
        // cima (ou apagou): cobertura sem desenho = imagem
        // branca na tela.
        if let Some(original) = imagem.cobrir_original
            && (!imagem.rgba.is_empty() || imagem.apagada)
        {
            // Cobre onde a imagem original está no fundo: já
            // deslocada junto com o resto pela prévia. Se ela
            // atravessa um corte, o fundo mostra um pedaço no
            // lugar velho e outro no novo — cobre a união dos
            // dois, senão sobra fantasma da imagem movida.
            let desloc_topo = desloc_em(original.y);
            let desloc_pe = desloc_em(original.baixo());
            let cobertura = if (desloc_pe - desloc_topo).abs() > 0.5 {
                let topo = original.y + desloc_topo.min(desloc_pe);
                let pe = original.baixo() + desloc_topo.max(desloc_pe);
                Retangulo::new(original.x, topo, original.largura, pe - topo)
            } else {
                original.deslocado(0.0, desloc_topo)
            };
            // 1,5pt a mais de cada lado: sem isso sobrava a
            // linha suja da borda/antialias onde a imagem estava.
            let cobertura = Retangulo::new(
                cobertura.x - 1.5,
                cobertura.y - 1.5,
                cobertura.largura + 3.0,
                cobertura.altura + 3.0,
            );
            let cor_cobertura = cores_imagem.get(i).copied().unwrap_or(fundo);
            contexto.set_source_rgb(cor_cobertura.0, cor_cobertura.1, cor_cobertura.2);
            let mut pedacos = vec![cobertura];
            for intacta in &originais_intactas {
                pedacos = pedacos
                    .iter()
                    .flat_map(|pedaco| subtrair_retangulo(*pedaco, *intacta))
                    .collect();
            }
            for pedaco in pedacos {
                contexto.rectangle(pedaco.x, pedaco.y, pedaco.largura, pedaco.altura);
                let _ = contexto.fill();
            }
        }
    }
    {
        // Textos dos blocos editados, por cima de toda cobertura.
        for (i, bloco) in a.estado.blocos.iter().enumerate() {
            if bloco.pagina != pagina || !bloco.foi_editado() {
                continue;
            }
            if a.selecao == Selecao::Bloco(i) && a.editando_bloco {
                continue;
            }
            let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
            let fonte_tela = bloco.formato.nome_fonte.clone().or_else(|| {
                bloco
                    .fonte_original
                    .as_ref()
                    .and_then(|nome| a.fontes_tela.get(nome))
                    .map(|f| f.familia_principal(bloco.formato.familia))
            });
            desenhar_texto_bloco(contexto, bloco, desloc, limite, fonte_tela.as_deref());
        }
    }
    {
        // Moldura dos blocos: contorno laranja tracejado, sem
        // fundo — bem diferente do fundo azul do preencher,
        // pra olhar e saber o que é o quê.
        for (i, bloco) in a.estado.blocos.iter().enumerate() {
            // Apagado: nem moldura de hover/seleção — a área
            // sumiu junto com o texto.
            if bloco.pagina != pagina || bloco.apagado() {
                continue;
            }
            let selecionado = a.selecao == Selecao::Bloco(i);
            if selecionado && a.editando_bloco {
                // Uma caixa só: a borda do editor GTK já marca o
                // bloco; desenhar outra moldura aqui duplicava.
                continue;
            }
            if !selecionado && a.hover != Some((2, i)) {
                // Folha limpa fora do hover.
                continue;
            }
            contexto.set_source_rgba(0.85, 0.45, 0.1, 0.95);
            contexto.set_line_width(1.4);
            contexto.set_dash(&[4.0, 3.0], 0.0);
            let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
            let mut altura_bloco = if bloco.foi_editado() {
                reflow::altura(&bloco.texto, reflow::largura_bloco(bloco), &bloco.formato)
            } else {
                bloco.area.altura
            };
            // Bloco editado que estourou a margem de baixo
            // continua na página nova da cópia: a moldura para
            // na margem em vez de atravessar o rodapé.
            if bloco.foi_editado() {
                altura_bloco = altura_bloco.min((limite - (bloco.area.y + desloc)).max(0.0));
            }
            contexto.rectangle(
                bloco.area.x + bloco.deslocamento.0 - 2.0,
                bloco.area.y + bloco.deslocamento.1 + desloc - 2.0,
                reflow::largura_bloco(bloco) + 4.0,
                altura_bloco + 4.0,
            );
            let _ = contexto.stroke();
            contexto.set_dash(&[], 0.0);
            if selecionado {
                // Alças de largura (esquerda/direita, no meio):
                // arrastar estica/diminui e o texto requebra.
                let meio_y = bloco.area.y + bloco.deslocamento.1 + desloc + altura_bloco / 2.0;
                let raio = 5.0 / zoom.max(0.1);
                for cx in [
                    bloco.area.x + bloco.deslocamento.0 - 2.0,
                    bloco.area.x + bloco.deslocamento.0 + reflow::largura_bloco(bloco) + 2.0,
                ] {
                    contexto.set_source_rgb(1.0, 1.0, 1.0);
                    contexto.arc(cx, meio_y, raio, 0.0, std::f64::consts::TAU);
                    let _ = contexto.fill();
                    contexto.set_source_rgba(0.85, 0.45, 0.1, 0.95);
                    contexto.set_line_width(1.6 / zoom.max(0.1));
                    contexto.arc(cx, meio_y, raio, 0.0, std::f64::consts::TAU);
                    let _ = contexto.stroke();
                }
            }
        }
        // Imagens originais selecionáveis, onde elas estão na
        // prévia (deslocadas junto com o resto, igual à cópia).
        for (i, original) in a.imagens_originais.iter().enumerate() {
            if original.pagina != pagina || imagem_original_mexida(&a, original) {
                continue;
            }
            let desloc = desloc_em(original.area.y);
            let area = original.area.deslocado(0.0, desloc);
            let selecionada = a.selecao == Selecao::ImagemOriginal(i);
            // Empurrada pra página nova na cópia: sem moldura
            // fantasma no rodapé (selecionada continua visível
            // pra não perder o objeto de vista).
            if !selecionada && desloc > 0.5 && area.baixo() > limite + 0.5 {
                continue;
            }
            contexto.set_source_rgba(0.25, 0.45, 0.9, if selecionada { 0.95 } else { 0.3 });
            contexto.set_line_width(if selecionada { 1.6 } else { 0.8 });
            contexto.rectangle(area.x, area.y, area.largura, area.altura);
            let _ = contexto.stroke();
            if selecionada {
                desenhar_alcas(contexto, area, a.zoom);
            }
        }
    }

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
            if campo.pagina != pagina {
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
            if !campo.texto.is_empty() && !(selecionado && a.editando_campo) {
                desenhar_linha_texto(
                    contexto,
                    texto_area.x + 2.0,
                    // Base assentada na linha impressa (pé da
                    // área), igual digitando e na cópia.
                    campo.base_texto() + desloc - campo.formato.tamanho * 0.9,
                    texto_area.largura,
                    &campo.texto,
                    &campo.formato,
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
            if !caixa.marcada && caixa.texto.is_empty() {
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
                let ext = contexto.text_extents(&caixa.texto).unwrap();
                contexto.move_to(
                    ar.x + (ar.largura - ext.width()) / 2.0 - ext.x_bearing(),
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
            // Imagem original movida sem prévia: só a moldura.
            if a.selecao == Selecao::Imagem(*i) {
                contexto.set_source_rgba(0.25, 0.45, 0.9, 0.95);
                contexto.set_line_width(1.6);
                contexto.rectangle(
                    imagem.area.x,
                    imagem.area.y,
                    imagem.area.largura,
                    imagem.area.altura,
                );
                let _ = contexto.stroke();
                desenhar_alcas(contexto, imagem.area, a.zoom);
            }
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
            a.superficies_imagem.insert(
                *i,
                (
                    superficie_de_imagem(imagem, alvo_largura, alvo_altura),
                    alvo_largura,
                ),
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
            // A seleção com 8 alças volta ao confirmar/cancelar.
            if a.cortando.is_none() {
                contexto.set_source_rgba(0.25, 0.45, 0.9, 0.95);
                contexto.set_line_width(1.6);
                contexto.rectangle(
                    imagem.area.x,
                    imagem.area.y,
                    imagem.area.largura,
                    imagem.area.altura,
                );
                let _ = contexto.stroke();
                desenhar_alcas(contexto, imagem.area, a.zoom);
            }
            if let Some(corte) = a.cortando {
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
    for (i, forma) in &formas_pagina {
        // Linha do documento ainda no lugar: o fundo já a
        // mostra; desenhar por cima duplicaria o traço.
        if forma.original.is_none() || forma.original_mexida() {
            desenhar_forma(contexto, forma);
        }
        if a.selecao == Selecao::Forma(*i) {
            contexto.set_source_rgba(0.25, 0.45, 0.9, 0.95);
            contexto.set_line_width(1.6 / zoom.max(0.1));
            contexto.set_dash(&[5.0 / zoom.max(0.1), 4.0 / zoom.max(0.1)], 0.0);
            contexto.rectangle(
                forma.area.x,
                forma.area.y,
                forma.area.largura,
                forma.area.altura,
            );
            let _ = contexto.stroke();
            contexto.set_dash(&[], 0.0);
            desenhar_alcas(contexto, forma.area, zoom);
        }
    }

    // Guias de encaixe do arrasto (centro/margens), discretas.
    if let Some((pagina_guia, guia_x, guia_y)) = a.guia
        && pagina_guia == pagina
    {
        contexto.set_source_rgba(0.85, 0.2, 0.55, 0.75);
        contexto.set_line_width(1.0 / zoom.max(0.1));
        contexto.set_dash(&[5.0 / zoom.max(0.1), 4.0 / zoom.max(0.1)], 0.0);
        if let Some(x) = guia_x {
            contexto.move_to(x, 0.0);
            contexto.line_to(x, altura);
            let _ = contexto.stroke();
        }
        if let Some(y) = guia_y {
            contexto.move_to(0.0, y);
            contexto.line_to(largura, y);
            let _ = contexto.stroke();
        }
        contexto.set_dash(&[], 0.0);
    }

    // Itens da seleção destacados e o retângulo visível
    // também depois de soltar: sumir ao soltar deixava a
    // seleção invisível (só os itens demarcados, sem a
    // área que foi escolhida).
    if let Some(sel) = &a.selecao_area
        && sel.pagina == pagina
    {
        {
            contexto.set_source_rgba(0.1, 0.45, 0.95, 0.10);
            contexto.rectangle(
                sel.retangulo.x,
                sel.retangulo.y,
                sel.retangulo.largura,
                sel.retangulo.altura,
            );
            let _ = contexto.fill();
            contexto.set_source_rgba(0.1, 0.45, 0.95, 0.9);
            contexto.set_line_width(1.4 / zoom.max(0.1));
            contexto.set_dash(&[6.0 / zoom.max(0.1), 4.0 / zoom.max(0.1)], 0.0);
            contexto.rectangle(
                sel.retangulo.x,
                sel.retangulo.y,
                sel.retangulo.largura,
                sel.retangulo.altura,
            );
            let _ = contexto.stroke();
            contexto.set_dash(&[], 0.0);
        }
        contexto.set_source_rgba(0.95, 0.55, 0.1, 0.85);
        contexto.set_line_width(1.2 / zoom.max(0.1));
        // Destaque onde o item está na prévia (com refluxo),
        // não na área original: senão restava contorno laranja
        // fantasma abaixo do vizinho que subiu.
        for &i in &sel.blocos {
            if let Some(b) = a.estado.blocos.get(i)
                && !b.apagado()
                && b.pagina == pagina
            {
                let refluxo = if b.pagina == b.pagina_original {
                    desloc_em(b.area.y)
                } else {
                    0.0
                };
                contexto.rectangle(
                    b.area.x + b.deslocamento.0,
                    b.area.y + b.deslocamento.1 + refluxo,
                    b.largura_atual(),
                    b.area.altura,
                );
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
            Some(super::super::janela::TipoArrasto::Margem(q)) => Some(q),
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
            contexto.set_dash(&[6.0 / zoom.max(0.1), 4.0 / zoom.max(0.1)], 0.0);
            contexto.move_to(x1, y1);
            contexto.line_to(x2, y2);
            let _ = contexto.stroke();
            contexto.set_dash(&[], 0.0);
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
                let ext = contexto.text_extents(&rotulo).unwrap();
                let (lx, ly) = match qual {
                    0 => (x1 + 4.0 / zoom, y1 - 5.0 / zoom),
                    1 => (x1 + 4.0 / zoom, y1 + 14.0 / zoom),
                    2 => (x1 + 5.0 / zoom, y1 + 14.0 / zoom),
                    _ => (x1 - ext.width() - 5.0 / zoom, y1 + 14.0 / zoom),
                };
                contexto.set_source_rgba(0.1, 0.45, 0.95, 0.92);
                contexto.rectangle(
                    lx - 4.0 / zoom,
                    ly - 12.0 / zoom,
                    ext.width() + 8.0 / zoom,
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
            .filter(|o| o.pagina == pagina)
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
        if matches!(a.selecao, Selecao::Forma(_)) {
            contexto.set_dash(&[5.0 / zoom.max(0.1), 4.0 / zoom.max(0.1)], 0.0);
        }
        contexto.rectangle(area.x, area.y, area.largura, area.altura);
        let _ = contexto.stroke();
        contexto.set_dash(&[], 0.0);
        desenhar_alcas(contexto, area, zoom);
        contexto.restore().ok();
    }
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
