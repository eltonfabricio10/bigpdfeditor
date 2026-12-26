//! Parte de `clique.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::janela::{
    App, Arrasto, Compartilhado, Selecao, Tela, atualizar, focar_selecao, status,
};

use super::super::tela::{
    deslocamento_em, deslocamentos_blocos, girar_superficie, renderizar_pagina,
};

use super::*;

use bigpdfeditor::modelo::*;

use bigpdfeditor::reflow;

use gtk4::prelude::*;

/// Alvo de mover entre páginas (dois sentidos): a página
/// sob o topo visual do objeto e a área já nas coordenadas
/// dela, presa dentro da folha. Mesma conta pra imagem,
/// bloco, campo, forma e seleção — subir pra página
/// anterior vale igual a descer pra seguinte.
fn alvo_entre_paginas(
    a: &mut App,
    pagina_inicial: usize,
    inicial: Retangulo,
    dx: f64,
    dy: f64,
) -> (usize, Retangulo) {
    let y_visual = inicial.y + deslocamento_em(a, pagina_inicial, inicial.y) + dy;
    let origem = a.origem_pagina(pagina_inicial);
    let y_conteudo = origem.1 + y_visual * a.zoom;
    let pagina_alvo = a.pagina_em_y(y_conteudo);
    let origem_alvo = a.origem_pagina(pagina_alvo);
    let y_alvo = (y_conteudo - origem_alvo.1) / a.zoom;
    let (larg_alvo, alt_alvo) = a
        .tamanhos
        .get(pagina_alvo)
        .copied()
        .unwrap_or((595.0, 842.0));
    let mut nova = Retangulo::new(
        (inicial.x + dx).clamp(0.0, (larg_alvo - inicial.largura).max(0.0)),
        y_alvo.clamp(0.0, (alt_alvo - inicial.altura).max(0.0)),
        inicial.largura,
        inicial.altura,
    );
    let (x, y) = encaixar(a, pagina_alvo, nova);
    nova.x = x;
    nova.y = y;
    (pagina_alvo, nova)
}

pub(in super::super) fn atualizar_arrasto(
    app: &Compartilhado,
    widgets: &Tela,
    dx_tela: f64,
    dy_tela: f64,
) {
    let mut a = app.borrow_mut();
    let Some(arrasto) = a.arrasto.as_ref().map(|x| {
        (
            x.tipo,
            x.area_inicial,
            x.redimensionando,
            x.alca,
            x.mexeu,
            x.pagina_inicial,
            x.desloc_inicial,
            x.rolagem_inicial,
            x.extra_rolagem,
            x.mover_inicial.clone(),
            x.inicio,
        )
    }) else {
        return;
    };
    let (
        tipo,
        inicial,
        redimensionando,
        alca,
        mexeu,
        pagina_inicial,
        desloc_inicial,
        rolagem_inicial,
        extra,
        mover_inicial,
        inicio,
    ) = arrasto;
    if let Some(arr) = &mut a.arrasto {
        arr.ultimo = (dx_tela, dy_tela);
    }
    // Dentro da edição: arrastar estende a seleção de
    // texto, sem limiar, sem registrar desfazer e sem
    // marcar alterado — selecionar não é editar.
    if tipo == super::super::janela::TipoArrasto::SelecionarEditor {
        let ancora = desloc_inicial.0 as i32;
        // mexeu liga o timer de borda: selecionar até a
        // borda rola a folha como qualquer arrasto.
        if let Some(arr) = &mut a.arrasto {
            arr.mexeu = true;
        }
        drop(a);
        super::estender_selecao_editor(
            app,
            widgets,
            ancora,
            inicio.0 + dx_tela + extra.0,
            inicio.1 + dy_tela + extra.1,
        );
        widgets.area.set_cursor_from_name(Some("text"));
        return;
    }
    // Limiar pequeno: clicar abre, arrastar move/rola.
    if dx_tela.abs() < 4.0 && dy_tela.abs() < 4.0 && !mexeu {
        return;
    }
    // Clique duplo + arrastar sem soltar: o drag-begin roda
    // ANTES do pressed no GTK, então o tipo nasceu
    // Bloco/Campo (mover) e só depois o clique abriu a
    // edição. Sem converter, o gesto natural de selecionar
    // movia o bloco — "tem hora que vai e tem hora que
    // não" conforme ele soltava ou não entre o clique
    // duplo e o arrasto. Edição aberta no mesmo item:
    // o arrasto é seleção de texto.
    let editando_mesmo = !redimensionando
        && match tipo {
            super::super::janela::TipoArrasto::Bloco(i) => {
                a.editando_bloco && a.selecao == Selecao::Bloco(i)
            }
            super::super::janela::TipoArrasto::Campo(i) => {
                a.editando_campo && a.selecao == Selecao::Campo(i)
            }
            _ => false,
        };
    if editando_mesmo {
        drop(a);
        if let Some(ancora) = super::ancorar_selecao_editor(app, widgets, inicio.0, inicio.1, false)
        {
            {
                let mut a = app.borrow_mut();
                if let Some(arr) = &mut a.arrasto {
                    arr.tipo = super::super::janela::TipoArrasto::SelecionarEditor;
                    arr.desloc_inicial = (ancora as f64, 0.0);
                    arr.mexeu = true;
                }
            }
            super::estender_selecao_editor(
                app,
                widgets,
                ancora,
                inicio.0 + dx_tela + extra.0,
                inicio.1 + dy_tela + extra.1,
            );
            widgets.area.set_cursor_from_name(Some("text"));
        }
        return;
    }
    // Passou do limiar: está arrastando de verdade. Sem isto
    // o timer da borda nunca rolava (esperava mexeu) e o
    // desfazer não registrava o arrasto.
    if let Some(arr) = &mut a.arrasto {
        arr.mexeu = true;
    }
    // Deslocamento total em px, incluindo o que a rolagem
    // automática andou: o item fica grudado no cursor.
    let (dx_px, dy_px) = (dx_tela + extra.0, dy_tela + extra.1);
    if tipo == super::super::janela::TipoArrasto::Folha {
        if let Some(arr) = &mut a.arrasto {
            arr.mexeu = true;
        }
        let hadj = widgets.rolagem.hadjustment();
        let vadj = widgets.rolagem.vadjustment();
        hadj.set_value((rolagem_inicial.0 - dx_tela + extra.0).clamp(
            hadj.lower(),
            (hadj.upper() - hadj.page_size()).max(hadj.lower()),
        ));
        vadj.set_value((rolagem_inicial.1 - dy_tela + extra.1).clamp(
            vadj.lower(),
            (vadj.upper() - vadj.page_size()).max(vadj.lower()),
        ));
        drop(a);
        widgets.area.set_cursor_from_name(Some("grabbing"));
        return;
    }
    let (dx, dy) = (dx_px / a.zoom, dy_px / a.zoom);
    if tipo == super::super::janela::TipoArrasto::SelecaoArea {
        if let Some(arr) = &mut a.arrasto {
            arr.mexeu = true;
        }
        let ret = Retangulo::new(
            inicial.x.min(inicial.x + dx),
            inicial.y.min(inicial.y + dy),
            dx.abs(),
            dy.abs(),
        );
        a.selecao_area = Some(itens_no_retangulo(&mut a, pagina_inicial, ret));
        drop(a);
        widgets.area.queue_draw();
        return;
    }
    // Ponteiro do arrasto: mover é mão fechada,
    // redimensionar mantém a seta dupla da alça e margem
    // mantém a seta do eixo dela.
    let cursor_arrasto = if redimensionando {
        super::cursor_alca(alca.0 as i32, alca.1 as i32)
    } else if let super::super::janela::TipoArrasto::Margem(qual) = tipo {
        Some(if qual <= 1 { "ns-resize" } else { "ew-resize" })
    } else {
        Some("grabbing")
    };
    widgets.area.set_cursor_from_name(cursor_arrasto);
    let (largura_pag, altura_pag) = a
        .tamanhos
        .get(pagina_inicial)
        .copied()
        .unwrap_or((595.0, 842.0));
    if !mexeu {
        // Arrastar o retângulo do corte não mexe no estado:
        // registrar aqui era passo fantasma (e ponto de
        // alterado) se cancelasse o corte depois.
        if a.cortando.is_none() {
            a.registrar();
        }
        if let Some(arr) = &mut a.arrasto {
            arr.mexeu = true;
        }
    }
    match tipo {
        super::super::janela::TipoArrasto::Bloco(i) if redimensionando => {
            // Alça lateral: só a largura muda (fonte igual),
            // texto requebra e a altura acompanha pelo delta.
            // Alça para no mínimo do conteúdo: estreitar além
            // da palavra/linha mais longa espreme o texto.
            let minimo = a
                .estado
                .blocos
                .get(i)
                .map(reflow::largura_minima_bloco)
                .unwrap_or(20.0);
            // Encaixe leve igual ao da imagem/forma: margem
            // e borda da página, soltando ao continuar.
            let margens = a.estado.margens;
            let linhas: [f64; 2] = if alca.0 > 0 {
                [largura_pag - margens.direita, largura_pag]
            } else {
                [margens.esquerda, 0.0]
            };
            let teto = if alca.0 > 0 {
                largura_pag - inicial.x
            } else {
                inicial.direita()
            };
            let tolerancia = 5.0 / a.zoom.max(0.25);
            if let Some(bloco) = a.estado.blocos.get_mut(i) {
                let (extra, desloc_x, guia_x) = super::arrastar_largura_bloco(
                    inicial,
                    bloco.area.largura,
                    desloc_inicial.0,
                    desloc_inicial.1,
                    alca.0,
                    dx,
                    minimo,
                    teto,
                    &linhas,
                    tolerancia,
                );
                bloco.largura_extra = extra;
                bloco.deslocamento.0 = desloc_x;
                a.guia = guia_x.map(|x| (pagina_inicial, Some(x), None));
            }
            a.pagina = pagina_inicial;
            drop(a);
            atualizar(app, widgets);
        }
        super::super::janela::TipoArrasto::Bloco(i) => {
            // Entre páginas nos dois sentidos: a página do
            // bloco vira a do destino; a de origem fica em
            // `pagina_original` pra cópia omitir o original
            // lá (sem criar cópia) e o desfazer voltar.
            let (pagina_alvo, nova) = alvo_entre_paginas(&mut a, pagina_inicial, inicial, dx, dy);
            if let Some(bloco) = a.estado.blocos.get_mut(i) {
                bloco.pagina = pagina_alvo;
                bloco.deslocamento = (nova.x - bloco.area.x, nova.y - bloco.area.y);
            }
            a.pagina = pagina_alvo;
            drop(a);
            atualizar(app, widgets);
        }
        super::super::janela::TipoArrasto::Campo(i) => {
            // Texto preenchido entre páginas nos dois
            // sentidos; a linha impressa fica na página de
            // origem (`pagina_original`).
            let (pagina_alvo, nova) = alvo_entre_paginas(&mut a, pagina_inicial, inicial, dx, dy);
            if let Some(campo) = a.estado.campos.get_mut(i) {
                campo.pagina = pagina_alvo;
                campo.deslocamento = (nova.x - campo.area.x, nova.y - campo.area.y);
            }
            a.pagina = pagina_alvo;
            drop(a);
            atualizar(app, widgets);
        }
        super::super::janela::TipoArrasto::Imagem => {
            let nova = if redimensionando {
                let nova = super::redimensionar_area(
                    inicial,
                    alca,
                    dx,
                    dy,
                    a.manter_proporcao && a.cortando.is_none(),
                );
                // Encaixe leve na borda da página: encosta
                // perto, solta ao continuar — alça segue o
                // cursor, sem ímã. Recorte não encaixa (ele
                // vive dentro da imagem, preso logo abaixo).
                if a.cortando.is_some() {
                    a.guia = None;
                    nova
                } else {
                    let tolerancia = 5.0 / a.zoom.max(0.25);
                    let (nova, guia_x, guia_y) = super::encaixar_borda_pagina(
                        nova,
                        inicial,
                        alca,
                        (largura_pag, altura_pag),
                        tolerancia,
                    );
                    a.guia = if guia_x.is_some() || guia_y.is_some() {
                        Some((pagina_inicial, guia_x, guia_y))
                    } else {
                        None
                    };
                    super::prender_na_pagina(
                        nova,
                        inicial,
                        alca,
                        (largura_pag, altura_pag),
                        a.manter_proporcao,
                    )
                }
            } else {
                // Mover: atravessa pra página seguinte ou
                // anterior na rolagem contínua.
                let (pagina_alvo, nova) =
                    alvo_entre_paginas(&mut a, pagina_inicial, inicial, dx, dy);
                a.pagina = pagina_alvo;
                nova
            };
            if redimensionando {
                widgets
                    .area
                    .set_cursor_from_name(super::cursor_alca(alca.0 as i32, alca.1 as i32));
            }
            if a.cortando.is_some() {
                // Corte nunca sai da imagem; arrastar dentro
                // move o retângulo do corte, não a imagem.
                // A dona do corte manda, não a seleção do
                // momento.
                let area_img = a
                    .cortando
                    .and_then(|corte| a.estado.imagens.get(corte.imagem))
                    .map(|img| img.area);
                let mut nova = nova;
                if !redimensionando {
                    nova = Retangulo::new(
                        inicial.x + dx,
                        inicial.y + dy,
                        inicial.largura,
                        inicial.altura,
                    );
                }
                if let Some(img) = area_img {
                    if redimensionando {
                        // Cada borda só move ela mesma, presa
                        // dentro da imagem: arrastar a de baixo
                        // além da imagem para nela, sem puxar a
                        // de cima junto (o clamp antigo encolhia
                        // e reposicionava o retângulo inteiro).
                        if alca.0 == 1 {
                            nova.largura = nova.largura.min((img.direita() - nova.x).max(1.0));
                        } else if alca.0 == -1 && nova.x < img.x {
                            nova.largura = (nova.largura - (img.x - nova.x)).max(1.0);
                            nova.x = img.x;
                        }
                        if alca.1 == 1 {
                            nova.altura = nova.altura.min((img.baixo() - nova.y).max(1.0));
                        } else if alca.1 == -1 && nova.y < img.y {
                            nova.altura = (nova.altura - (img.y - nova.y)).max(1.0);
                            nova.y = img.y;
                        }
                    } else {
                        nova.largura = nova.largura.min(img.largura);
                        nova.altura = nova.altura.min(img.altura);
                        nova.x = nova
                            .x
                            .clamp(img.x, (img.direita() - nova.largura).max(img.x));
                        nova.y = nova.y.clamp(img.y, (img.baixo() - nova.altura).max(img.y));
                    }
                }
                if let Some(corte) = &mut a.cortando {
                    corte.area = nova;
                }
                drop(a);
                // Dimensões novas ao vivo na aba Recortar.
                atualizar(app, widgets);
                return;
            }
            let pagina_alvo = a.pagina;
            match a.selecao {
                Selecao::Imagem(i) => {
                    if let Some(imagem) = a.estado.imagens.get_mut(i) {
                        imagem.area = nova;
                        imagem.pagina = pagina_alvo;
                    }
                }
                Selecao::ImagemOriginal(i) => {
                    if let Some(original) = a.imagens_originais.get(i).cloned() {
                        let previa =
                            recortar_imagem_original(&a, pagina_inicial, original.area, nova);
                        let imagem = match previa {
                            Some(mut previa) => {
                                previa.pagina = pagina_alvo;
                                previa.original = if original.recurso.is_empty() {
                                    None
                                } else {
                                    Some(original.clone())
                                };
                                previa
                            }
                            None => Imagem {
                                pagina: pagina_alvo,
                                area: nova,
                                largura_px: 0,
                                altura_px: 0,
                                rgba: std::sync::Arc::from([] as [u8; 0]),
                                original: Some(original.clone()),
                                cobrir_original: None,
                                cobrir_pagina: None,
                                substituir: false,
                                apagada: false,
                                rotacao: 0,
                                brilho: 0.0,
                                contraste: 0.0,
                                saturacao: 1.0,
                                preto_branco: false,
                                transparencia: 0.0,
                                corte: None,
                                sombra: 0.0,
                                sombra_distancia: 8.0,
                                sombra_direcao: 45.0,
                                sombra_suavidade: 0.0,
                            },
                        };
                        a.estado.imagens.push(imagem);
                        a.selecao_area = None;
                        a.selecao = Selecao::Imagem(a.estado.imagens.len() - 1);
                    }
                }
                _ => {}
            }
            drop(a);
            // Dimensões/posição da lateral acompanham o
            // arrasto ao vivo, não só ao soltar (vídeo).
            atualizar(app, widgets);
        }
        super::super::janela::TipoArrasto::Forma(i) => {
            let nova = if redimensionando {
                let nova = super::redimensionar_area(inicial, alca, dx, dy, false);
                // Mesmo encaixe leve da imagem: encosta na
                // borda da página, solta ao continuar.
                let tolerancia = 5.0 / a.zoom.max(0.25);
                let (nova, guia_x, guia_y) = super::encaixar_borda_pagina(
                    nova,
                    inicial,
                    alca,
                    (largura_pag, altura_pag),
                    tolerancia,
                );
                a.guia = if guia_x.is_some() || guia_y.is_some() {
                    Some((pagina_inicial, guia_x, guia_y))
                } else {
                    None
                };
                super::prender_na_pagina(nova, inicial, alca, (largura_pag, altura_pag), false)
            } else {
                // Entre páginas nos dois sentidos, igual aos
                // outros objetos (antes prendia na página).
                let (pagina_alvo, nova) =
                    alvo_entre_paginas(&mut a, pagina_inicial, inicial, dx, dy);
                a.pagina = pagina_alvo;
                nova
            };
            if redimensionando {
                widgets
                    .area
                    .set_cursor_from_name(super::cursor_alca(alca.0 as i32, alca.1 as i32));
            }
            let pagina_forma = a.pagina;
            if let Some(forma) = a.estado.formas.get_mut(i) {
                forma.area = nova;
                if !redimensionando {
                    forma.pagina = pagina_forma;
                }
            }
            if redimensionando {
                a.pagina = pagina_inicial;
            }
            drop(a);
            widgets.area.queue_draw();
        }
        super::super::janela::TipoArrasto::Margem(qual) => {
            let delta = if qual <= 1 { dy } else { dx };
            let novo = margem_arrastada(
                a.estado.margens,
                (largura_pag, altura_pag),
                qual,
                desloc_inicial.0,
                delta,
            );
            match qual {
                0 => a.estado.margens.cima = novo,
                1 => a.estado.margens.baixo = novo,
                2 => a.estado.margens.esquerda = novo,
                _ => a.estado.margens.direita = novo,
            }
            // Refluxo igual ao campo em cm da lateral.
            let margens = a.estado.margens;
            let tamanhos = a.tamanhos.clone();
            for bloco in a.estado.blocos.iter_mut().filter(|b| b.foi_editado()) {
                if let Some(pag) = tamanhos.get(bloco.pagina) {
                    let util = (pag.0 - margens.esquerda - margens.direita).max(72.0);
                    if bloco.area.largura > util {
                        bloco.area.largura = util;
                    }
                }
            }
            drop(a);
            atualizar(app, widgets);
        }
        super::super::janela::TipoArrasto::MoverSelecao => {
            // Seleção inteira entre páginas nos dois
            // sentidos: cada item muda pra página do destino
            // (origem guardada no item, sem duplicar).
            let (pagina_alvo, nova) = alvo_entre_paginas(&mut a, pagina_inicial, inicial, dx, dy);
            let (ddx, ddy) = (nova.x - inicial.x, nova.y - inicial.y);
            a.pagina = pagina_alvo;
            for (tipo_item, i, ix, iy) in &mover_inicial {
                match tipo_item {
                    0 => {
                        if let Some(b) = a.estado.blocos.get_mut(*i) {
                            b.pagina = pagina_alvo;
                            b.deslocamento = (ix + ddx, iy + ddy);
                        }
                    }
                    1 => {
                        if let Some(c) = a.estado.campos.get_mut(*i) {
                            c.pagina = pagina_alvo;
                            c.deslocamento = (ix + ddx, iy + ddy);
                        }
                    }
                    2 => {
                        if let Some(img) = a.estado.imagens.get_mut(*i) {
                            img.pagina = pagina_alvo;
                            img.area.x = ix + ddx;
                            img.area.y = iy + ddy;
                        }
                    }
                    _ => {
                        if let Some(forma) = a.estado.formas.get_mut(*i) {
                            forma.pagina = pagina_alvo;
                            forma.area.x = ix + ddx;
                            forma.area.y = iy + ddy;
                        }
                    }
                }
            }
            if let Some(sel) = &mut a.selecao_area {
                sel.retangulo = nova;
                sel.pagina = pagina_alvo;
            }
            drop(a);
            atualizar(app, widgets);
        }
        super::super::janela::TipoArrasto::SelecaoArea => unreachable!(),
        super::super::janela::TipoArrasto::Folha => unreachable!(),
        super::super::janela::TipoArrasto::SelecionarEditor => unreachable!(),
    }
}

mod recorte;
pub(in super::super) use recorte::*;

#[cfg(test)]
mod testes_clique;
