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
        a.registrar();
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
            if let Some(bloco) = a.estado.blocos.get_mut(i) {
                if alca.0 > 0 {
                    let teto = (largura_pag - inicial.x).max(minimo);
                    let largura = (inicial.largura + dx).clamp(minimo, teto);
                    bloco.largura_extra = largura - bloco.area.largura;
                } else {
                    // Esquerda: borda direita parada.
                    let direita = inicial.direita();
                    let novo_x = (inicial.x + dx).clamp(0.0, (direita - minimo).max(0.0));
                    let largura = direita - novo_x;
                    bloco.largura_extra = largura - bloco.area.largura;
                    bloco.deslocamento.0 = desloc_inicial.1 + (novo_x - inicial.x);
                }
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
                    super::prender_na_pagina(nova, inicial, alca, (largura_pag, altura_pag))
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
                let area_img = match a.selecao {
                    Selecao::Imagem(i) => a.estado.imagens.get(i).map(|img| img.area),
                    _ => None,
                };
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
                            nova.largura = nova.largura.min((img.direita() - nova.x).max(16.0));
                        } else if alca.0 == -1 && nova.x < img.x {
                            nova.largura = (nova.largura - (img.x - nova.x)).max(16.0);
                            nova.x = img.x;
                        }
                        if alca.1 == 1 {
                            nova.altura = nova.altura.min((img.baixo() - nova.y).max(8.0));
                        } else if alca.1 == -1 && nova.y < img.y {
                            nova.altura = (nova.altura - (img.y - nova.y)).max(8.0);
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
                a.cortando = Some(nova);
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
                        a.selecao = Selecao::Imagem(a.estado.imagens.len() - 1);
                    }
                }
                _ => {}
            }
            drop(a);
            widgets.area.queue_draw();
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
                super::prender_na_pagina(nova, inicial, alca, (largura_pag, altura_pag))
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

/// Recorta a região da imagem original da página renderizada em
/// alta resolução, pra poder mover/redimensionar/substituir.
pub(in super::super) fn recortar_imagem_original(
    a: &App,
    pagina: usize,
    area_original: Retangulo,
    nova_area: Retangulo,
) -> Option<Imagem> {
    let documento = a.documento.as_ref()?;
    // Pixels puros do objeto primeiro: recorte da página
    // renderizada assa dentro dela o que está por cima
    // (imagem da frente ia junto ao mexer na de trás).
    let (origem_pura, rotacao_pura) = match a.estado.paginas.get(pagina) {
        Some(doc) => (doc.origem, doc.rotacao),
        None => (Some(pagina), 0),
    };
    if rotacao_pura == 0
        && let Some(origem) = origem_pura
        && let Some((largura_px, altura_px, rgba)) = documento.pixels_imagem(origem, area_original)
    {
        // Nativo pequeno (logo de 10 px posto grande) borrava
        // com halo ao ampliar: sobe pro tamanho de tela pelo
        // vizinho mais próximo, borda seca igual ao original.
        let (largura_px, altura_px, rgba) = {
            let alvo_l = ((area_original.largura * 2.0) as u32).clamp(1, 3000);
            let alvo_a = ((area_original.altura * 2.0) as u32).clamp(1, 3000);
            if largura_px >= alvo_l && altura_px >= alvo_a {
                (largura_px, altura_px, rgba)
            } else {
                let mut ampliada = Vec::with_capacity((alvo_l * alvo_a * 4) as usize);
                for y in 0..alvo_a {
                    let sy = (y as u64 * altura_px as u64 / alvo_a as u64) as u32;
                    for x in 0..alvo_l {
                        let sx = (x as u64 * largura_px as u64 / alvo_l as u64) as u32;
                        let o = ((sy * largura_px + sx) * 4) as usize;
                        ampliada.extend_from_slice(&rgba[o..o + 4]);
                    }
                }
                (alvo_l, alvo_a, ampliada)
            }
        };
        return Some(Imagem {
            pagina,
            area: nova_area,
            largura_px,
            altura_px,
            rgba: rgba.into(),
            original: None,
            cobrir_original: Some(area_original),
            cobrir_pagina: Some(pagina),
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
        });
    }
    let zoom = 2.0;
    // Página final pode estar girada/inserida: renderiza a
    // original e gira igual à folha.
    let (origem, rotacao) = match a.estado.paginas.get(pagina) {
        Some(doc) => (doc.origem?, doc.rotacao),
        None => (pagina, 0),
    };
    let mut superficie = girar_superficie(renderizar_pagina(documento, origem, zoom)?, rotacao);
    let (x0, y0) = (
        (area_original.x * zoom) as i32,
        (area_original.y * zoom) as i32,
    );
    let (largura, altura) = (
        (area_original.largura * zoom) as i32,
        (area_original.altura * zoom) as i32,
    );
    if largura <= 0 || altura <= 0 {
        return None;
    }
    let passo = superficie.stride();
    let dados = superficie.data().ok()?;
    let mut rgba = Vec::with_capacity((largura * altura * 4) as usize);
    for y in 0..altura {
        for x in 0..largura {
            let origem = ((y0 + y) * passo + (x0 + x) * 4) as usize;
            if origem + 3 < dados.len() {
                // BGRA pré-multiplicado -> RGBA.
                rgba.extend_from_slice(&[dados[origem + 2], dados[origem + 1], dados[origem], 255]);
            } else {
                rgba.extend_from_slice(&[255, 255, 255, 255]);
            }
        }
    }
    Some(Imagem {
        pagina,
        area: nova_area,
        largura_px: largura as u32,
        altura_px: altura as u32,
        rgba: rgba.into(),
        original: None,
        cobrir_original: Some(area_original),
        cobrir_pagina: Some(pagina),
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
    })
}

#[cfg(test)]
mod testes_clique {
    use super::{AlvoClique, alvo_clique};

    #[test]
    pub(in super::super) fn margem_so_pega_no_traco_e_arrasta_em_cm() {
        let margens = bigpdfeditor::modelo::Margens::default();
        let pagina = (595.0, 842.0);
        assert_eq!(
            super::margem_sob_cursor(margens, pagina, margens.esquerda, 400.0, 5.0),
            Some(2)
        );
        assert_eq!(
            super::margem_sob_cursor(margens, pagina, 300.0, 400.0, 5.0),
            None
        );
        // Arrastar esquerda +28,35pt = +1cm.
        let novo = super::margem_arrastada(margens, pagina, 2, margens.esquerda, 72.0 / 2.54);
        assert!((novo * 2.54 / 72.0 - 3.0).abs() < 0.01);
        // Direita arrastando pra esquerda aumenta a margem.
        let novo = super::margem_arrastada(margens, pagina, 3, margens.direita, -72.0 / 2.54);
        assert!((novo * 2.54 / 72.0 - 3.0).abs() < 0.01);
    }

    #[test]
    pub(in super::super) fn rolagem_na_borda_acelera_e_fora_para() {
        assert_eq!(super::velocidade_rolagem(100.0), 0.0);
        assert!(super::velocidade_rolagem(50.0) > 0.0);
        assert!(super::velocidade_rolagem(0.0) > super::velocidade_rolagem(50.0));
        assert!(super::velocidade_rolagem(0.0) <= 18.0);
    }

    #[test]
    pub(in super::super) fn branco_nao_abre_nada() {
        // Clique em área em branco: nenhum alvo, nenhum editor.
        assert_eq!(
            alvo_clique(None, None, None, None, None, None),
            AlvoClique::Nada
        );
    }

    #[test]
    pub(in super::super) fn preencher_e_reescrever_nao_misturam() {
        // Só campo: preencher. Só parágrafo: reescrever.
        assert_eq!(
            alvo_clique(None, None, None, Some(2), None, None),
            AlvoClique::Campo(2)
        );
        assert_eq!(
            alvo_clique(None, None, None, None, None, Some(3)),
            AlvoClique::Paragrafo(3)
        );
        // Sobreposição de verdade no desenho: campo ganha (uso
        // pesado), e abre um só — nunca os dois.
        assert_eq!(
            alvo_clique(None, None, None, Some(2), None, Some(3)),
            AlvoClique::Campo(2)
        );
        // Caixinha ganha do campo/parágrafo embaixo dela.
        assert_eq!(
            alvo_clique(None, None, Some(1), Some(2), None, Some(3)),
            AlvoClique::Caixinha(1)
        );
        // Imagem em cima de tudo: só imagem, texto/campo embaixo
        // não rouba (regra do Elton).
        assert_eq!(
            alvo_clique(Some(0), Some(5), Some(1), Some(2), Some(4), Some(3)),
            AlvoClique::ImagemColocada(0)
        );
        assert_eq!(
            alvo_clique(None, Some(5), Some(1), Some(2), Some(4), Some(3)),
            AlvoClique::ImagemOriginal(4)
        );
        // Forma por cima do texto/campo: só a forma.
        assert_eq!(
            alvo_clique(None, Some(5), Some(1), Some(2), None, Some(3)),
            AlvoClique::Forma(5)
        );
        // Linha do documento não é alvo de clique (decisão
        // do Elton: atrapalhava virando elemento a cada
        // clique); só o retângulo de seleção a pega. Campo
        // e texto sobre ela continuam os alvos deles.
        assert_eq!(
            alvo_clique(None, None, None, Some(2), None, None),
            AlvoClique::Campo(2)
        );
        assert_eq!(
            alvo_clique(None, None, None, None, None, Some(3)),
            AlvoClique::Paragrafo(3)
        );
    }

    #[test]
    pub(in super::super) fn clique_na_alca_fora_da_imagem_mantem_selecao() {
        use bigpdfeditor::modelo::Retangulo;
        let area = Retangulo::new(100.0, 100.0, 200.0, 100.0);
        // Canto superior direito, metade da alça fora da área
        // (foto do Elton): é alça, não branco.
        assert!(super::super::sobre_alca(area, 12.0, 305.0, 95.0));
        // Lado esquerdo, fora da área.
        assert!(super::super::sobre_alca(area, 12.0, 95.0, 150.0));
        // Centro da imagem não é alça; longe também não.
        assert!(!super::super::sobre_alca(area, 12.0, 200.0, 150.0));
        assert!(!super::super::sobre_alca(area, 12.0, 320.0, 80.0));
    }

    #[test]
    pub(in super::super) fn alcas_obedecem_a_direcao() {
        use bigpdfeditor::modelo::Retangulo;
        let ini = Retangulo::new(100.0, 100.0, 200.0, 100.0);
        // Canto inferior direito: cresce pra direita/baixo,
        // canto oposto parado.
        let n = super::super::redimensionar_area(ini, (1, 1), 40.0, 20.0, false);
        assert_eq!(
            (n.x, n.y, n.largura, n.altura),
            (100.0, 100.0, 240.0, 120.0)
        );
        // Canto superior esquerdo: cresce pra esquerda/cima,
        // direita/baixo parados.
        let n = super::super::redimensionar_area(ini, (-1, -1), -40.0, -20.0, false);
        assert_eq!(
            (n.x, n.y, n.direita(), n.baixo()),
            (60.0, 80.0, 300.0, 200.0)
        );
        // Lado direito: só largura; lado de cima: só altura.
        let n = super::super::redimensionar_area(ini, (1, 0), 40.0, 99.0, false);
        assert_eq!(
            (n.x, n.y, n.largura, n.altura),
            (100.0, 100.0, 240.0, 100.0)
        );
        let n = super::super::redimensionar_area(ini, (0, -1), 99.0, -20.0, false);
        assert_eq!((n.x, n.y, n.largura, n.altura), (100.0, 80.0, 200.0, 120.0));
        // Com proporção ligada, alça de lado continua só no
        // eixo dela (regra do Elton): topo só altura sem mexer
        // nas laterais, esquerda só largura sem mexer em
        // cima/baixo — mesmo arrastando torto.
        let n = super::super::redimensionar_area(ini, (0, -1), 99.0, -20.0, true);
        assert_eq!((n.x, n.y, n.largura, n.altura), (100.0, 80.0, 200.0, 120.0));
        let n = super::super::redimensionar_area(ini, (0, 1), 99.0, 20.0, true);
        assert_eq!(
            (n.x, n.y, n.largura, n.altura),
            (100.0, 100.0, 200.0, 120.0)
        );
        let n = super::super::redimensionar_area(ini, (-1, 0), -40.0, 99.0, true);
        assert_eq!((n.x, n.y, n.largura, n.altura), (60.0, 100.0, 240.0, 100.0));
        let n = super::super::redimensionar_area(ini, (1, 0), 40.0, 99.0, true);
        assert_eq!(
            (n.x, n.y, n.largura, n.altura),
            (100.0, 100.0, 240.0, 100.0)
        );
        // Canto com proporção: dois eixos juntos, canto oposto
        // parado — inclusive arrastando reto pra baixo.
        let n = super::super::redimensionar_area(ini, (1, 1), 0.0, 20.0, true);
        assert_eq!(
            (n.x, n.y, n.largura, n.altura),
            (100.0, 100.0, 240.0, 120.0)
        );
        let n = super::super::redimensionar_area(ini, (-1, -1), -40.0, 0.0, true);
        assert_eq!(
            (n.x, n.y, n.direita(), n.baixo()),
            (60.0, 80.0, 300.0, 200.0)
        );
        // Corte usa a mesma conta sem proporção: lado só no
        // eixo dele, canto nos dois.
        let n = super::super::redimensionar_area(ini, (0, -1), 99.0, -20.0, false);
        assert_eq!((n.x, n.largura), (100.0, 200.0));
        // Borda da página é encaixe leve, não ímã: longe
        // dela a alça segue o cursor pra fora da página, o
        // lado oposto parado.
        let n = super::super::redimensionar_area(ini, (0, -1), 0.0, -500.0, true);
        let (n, _, guia_y) =
            super::super::encaixar_borda_pagina(n, ini, (0, -1), (595.0, 842.0), 5.0);
        assert_eq!(
            (n.x, n.y, n.largura, n.baixo()),
            (100.0, -400.0, 200.0, 200.0)
        );
        assert_eq!(guia_y, None);
        let n = super::super::redimensionar_area(ini, (1, 0), 500.0, 0.0, true);
        let (n, guia_x, _) =
            super::super::encaixar_borda_pagina(n, ini, (1, 0), (595.0, 842.0), 5.0);
        assert_eq!(
            (n.x, n.y, n.direita(), n.altura),
            (100.0, 100.0, 800.0, 100.0)
        );
        assert_eq!(guia_x, None);
        // Cursor de seta dupla na direção de cada alça.
        assert_eq!(super::super::cursor_alca(1, 1), Some("nwse-resize"));
        assert_eq!(super::super::cursor_alca(1, -1), Some("nesw-resize"));
        assert_eq!(super::super::cursor_alca(-1, 0), Some("ew-resize"));
        assert_eq!(super::super::cursor_alca(0, 1), Some("ns-resize"));
        // Ponteiro do hover: alça ganha de tudo; campo/texto
        // só é I-beam editando; selecionado sem editar move
        // com mão; sem selecionar fica normal. Mover é mão e
        // caixinha é pointer.
        assert_eq!(
            super::super::cursor_hover(Some("ew-resize"), true, true, true, true),
            Some("ew-resize")
        );
        assert_eq!(
            super::super::cursor_hover(None, false, false, true, false),
            Some("text")
        );
        assert_eq!(
            super::super::cursor_hover(None, false, false, false, true),
            Some("grab")
        );
        assert_eq!(
            super::super::cursor_hover(None, false, false, false, false),
            None
        );
        assert_eq!(
            super::super::cursor_hover(None, true, false, false, false),
            Some("grab")
        );
        assert_eq!(
            super::super::cursor_hover(None, false, true, false, true),
            Some("pointer")
        );
    }

    #[test]
    pub(in super::super) fn encaixe_na_borda_e_leve_e_solta() {
        use bigpdfeditor::modelo::Retangulo;
        // Imagem a 95pt da borda direita da página (595):
        // direita inicial em 500.
        let ini = Retangulo::new(300.0, 100.0, 200.0, 100.0);
        let pagina = (595.0, 842.0);
        let arrastar = |dx: f64| {
            let n = super::super::redimensionar_area(ini, (1, 0), dx, 0.0, false);
            super::super::encaixar_borda_pagina(n, ini, (1, 0), pagina, 5.0)
        };
        // Longe da borda: segue o cursor exato, sem guia.
        let (n, guia, _) = arrastar(50.0);
        assert_eq!((n.direita(), guia), (550.0, None));
        // Chegou perto (3pt): encosta na borda e guia acende.
        let (n, guia, _) = arrastar(92.0);
        assert_eq!((n.direita(), guia), (595.0, Some(595.0)));
        // Continuou arrastando: solta e acompanha o cursor
        // pra fora da página — nada de ímã prendendo.
        let (n, guia, _) = arrastar(130.0);
        assert_eq!((n.direita(), guia), (630.0, None));
        // Voltando, responde na hora (sem zona morta): cada
        // dx dá a borda exata do cursor.
        let (n, _, _) = arrastar(110.0);
        assert_eq!(n.direita(), 610.0);
        let (n, guia, _) = arrastar(95.0);
        assert_eq!((n.direita(), guia), (595.0, Some(595.0)));
        let (n, _, _) = arrastar(80.0);
        assert_eq!(n.direita(), 580.0);
        // Lado esquerdo/top: encosta no 0 perto, solta longe,
        // lado oposto parado.
        let ini = Retangulo::new(60.0, 50.0, 200.0, 100.0);
        let n = super::super::redimensionar_area(ini, (-1, -1), -57.0, -47.0, false);
        let (n, guia_x, guia_y) =
            super::super::encaixar_borda_pagina(n, ini, (-1, -1), pagina, 5.0);
        assert_eq!((n.x, n.y, n.direita(), n.baixo()), (0.0, 0.0, 260.0, 150.0));
        assert_eq!((guia_x, guia_y), (Some(0.0), Some(0.0)));
        let n = super::super::redimensionar_area(ini, (-1, -1), -90.0, -80.0, false);
        let (n, guia_x, guia_y) =
            super::super::encaixar_borda_pagina(n, ini, (-1, -1), pagina, 5.0);
        assert_eq!(
            (n.x, n.y, n.direita(), n.baixo()),
            (-30.0, -30.0, 260.0, 150.0)
        );
        assert_eq!((guia_x, guia_y), (None, None));
        // Alça de lado não encaixa no eixo que não é dela.
        let ini = Retangulo::new(300.0, 742.0, 200.0, 97.0);
        let n = super::super::redimensionar_area(ini, (1, 0), 92.0, 0.0, false);
        let (n, _, guia_y) = super::super::encaixar_borda_pagina(n, ini, (1, 0), pagina, 5.0);
        assert_eq!((n.baixo(), guia_y), (839.0, None));
    }
    #[test]
    fn redimensionar_nao_ultrapassa_a_folha() {
        use bigpdfeditor::modelo::Retangulo;
        let pagina = (595.0, 842.0);
        // Canto inferior direito arrastado pra fora: para na
        // borda, canto oposto parado, proporção mantida.
        let ini = Retangulo::new(400.0, 700.0, 100.0, 50.0);
        let n = super::super::redimensionar_area(ini, (1, 1), 500.0, 500.0, true);
        let n = super::super::prender_na_pagina(n, ini, (1, 1), pagina);
        assert!(n.direita() <= 595.0 && n.baixo() <= 842.0, "{n:?}");
        assert_eq!((n.x, n.y), (400.0, 700.0));
        assert!((n.largura / n.altura - 2.0).abs() < 0.01, "{n:?}");
        // Canto superior esquerdo pra fora: dentro da folha,
        // direita/baixo parados, proporção mantida.
        let ini = Retangulo::new(100.0, 100.0, 200.0, 100.0);
        let n = super::super::redimensionar_area(ini, (-1, -1), -500.0, -500.0, false);
        let n = super::super::prender_na_pagina(n, ini, (-1, -1), pagina);
        assert!(n.x >= 0.0 && n.y >= 0.0, "{n:?}");
        assert_eq!((n.direita(), n.baixo()), (300.0, 200.0));
        assert!((n.largura / n.altura - 7.0 / 6.0).abs() < 0.01, "{n:?}");
        // Lado direito pra fora: só largura para na borda.
        let n = super::super::redimensionar_area(ini, (1, 0), 900.0, 0.0, false);
        let n = super::super::prender_na_pagina(n, ini, (1, 0), pagina);
        assert_eq!((n.direita(), n.altura), (595.0, 100.0));
    }
}
