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

pub(in super::super) fn velocidade_rolagem(distancia_borda: f64) -> f64 {
    pub(in super::super) const ZONA: f64 = 56.0;
    pub(in super::super) const TETO: f64 = 18.0;
    if distancia_borda >= ZONA {
        0.0
    } else {
        let fracao = ((ZONA - distancia_borda.max(0.0)) / ZONA).clamp(0.0, 1.0);
        2.0 + fracao * (TETO - 2.0)
    }
}

/// Linha de margem sob o cursor (só no traço dela, tolerância
/// de poucos px): 0 cima, 1 baixo, 2 esquerda, 3 direita.
/// Pura e testável.
pub(in super::super) fn margem_sob_cursor(
    margens: bigpdfeditor::modelo::Margens,
    pagina: (f64, f64),
    x: f64,
    y: f64,
    tolerancia: f64,
) -> Option<u8> {
    let (largura, altura) = pagina;
    let dentro_x =
        x >= margens.esquerda - tolerancia && x <= largura - margens.direita + tolerancia;
    let dentro_y = y >= margens.cima - tolerancia && y <= altura - margens.baixo + tolerancia;
    if dentro_x && (y - margens.cima).abs() <= tolerancia {
        Some(0)
    } else if dentro_x && (y - (altura - margens.baixo)).abs() <= tolerancia {
        Some(1)
    } else if dentro_y && (x - margens.esquerda).abs() <= tolerancia {
        Some(2)
    } else if dentro_y && (x - (largura - margens.direita)).abs() <= tolerancia {
        Some(3)
    } else {
        None
    }
}

/// Novo valor da margem arrastada, preso entre 0 e 10 cm e sem
/// cruzar a margem oposta. Pura e testável.
pub(in super::super) fn margem_arrastada(
    margens: bigpdfeditor::modelo::Margens,
    pagina: (f64, f64),
    qual: u8,
    inicial_pt: f64,
    delta_pt: f64,
) -> f64 {
    let teto_cm: f64 = 10.0 * 72.0 / 2.54;
    let (sinal, limite) = match qual {
        0 => (1.0, (pagina.1 - margens.baixo - 72.0).max(0.0)),
        1 => (-1.0, (pagina.1 - margens.cima - 72.0).max(0.0)),
        2 => (1.0, (pagina.0 - margens.direita - 72.0).max(0.0)),
        _ => (-1.0, (pagina.0 - margens.esquerda - 72.0).max(0.0)),
    };
    (inicial_pt + sinal * delta_pt).clamp(0.0, teto_cm.min(limite.max(0.0)))
}

/// Itens da página que o retângulo de seleção pegou.
pub(in super::super) fn itens_no_retangulo(
    a: &mut App,
    pagina: usize,
    ret: Retangulo,
) -> super::super::janela::SelecaoArea {
    let deslocamentos = deslocamentos_blocos(a);
    let blocos = a
        .estado
        .blocos
        .iter()
        .enumerate()
        .filter(|(i, bloco)| {
            // Apagado não entra nem pelo retângulo: a área
            // dele não existe mais pra selecionar/mover.
            if bloco.pagina != pagina || bloco.apagado() {
                return false;
            }
            let desloc = deslocamentos.get(i).copied().unwrap_or(0.0);
            let area = Retangulo::new(
                bloco.area.x + bloco.deslocamento.0,
                bloco.area.y + bloco.deslocamento.1 + desloc,
                bloco.largura_atual(),
                bloco.area.altura,
            );
            area.sobreposicao(&ret) > 0.0
        })
        .map(|(i, _)| i)
        .collect();
    let campos = a
        .estado
        .campos
        .iter()
        .enumerate()
        .filter(|(_, campo)| {
            campo.pagina == pagina
                && !campo.apagado
                && campo
                    .area_texto()
                    .deslocado(
                        0.0,
                        if campo.pagina == campo.pagina_original {
                            deslocamento_em(a, pagina, campo.area.y)
                        } else {
                            0.0
                        },
                    )
                    .sobreposicao(&ret)
                    > 0.0
        })
        .map(|(i, _)| i)
        .collect();
    let imagens = a
        .estado
        .imagens
        .iter()
        .enumerate()
        .filter(|(_, imagem)| {
            imagem.pagina == pagina
                && !imagem.apagada
                && imagem
                    .area
                    .deslocado(0.0, deslocamento_em(a, pagina, imagem.area.y))
                    .sobreposicao(&ret)
                    > 0.0
        })
        .map(|(i, _)| i)
        .collect();
    let originais = a
        .imagens_originais
        .iter()
        .enumerate()
        .filter(|(_, original)| {
            original.pagina == pagina
                && !super::original_ja_mexida(a, original)
                && original
                    .area
                    .deslocado(0.0, deslocamento_em(a, pagina, original.area.y))
                    .sobreposicao(&ret)
                    > 0.0
        })
        .map(|(i, _)| i)
        .collect();
    // Formas inseridas dentro do retângulo entram também.
    let mut formas: Vec<usize> = a
        .estado
        .formas
        .iter()
        .enumerate()
        .filter(|(_, forma)| {
            forma.pagina == pagina
                && !forma.apagada
                && forma
                    .area
                    .deslocado(0.0, deslocamento_em(a, pagina, forma.area.y))
                    .sobreposicao(&ret)
                    > 0.0
        })
        .map(|(i, _)| i)
        .collect();
    // Linha/desenho do documento: só vira elemento quando o
    // retângulo de seleção a pega (decisão do Elton — clique
    // simples nela atrapalhava). Converter sem mexer não
    // muda tela nem cópia; mover/apagar pela seleção é que
    // conta. Campo/caixinha/texto continuam os deles: a
    // linha entra junto, sem roubar o clique deles depois.
    let caminhos: Vec<usize> = a
        .caminhos
        .iter()
        .enumerate()
        .filter(|(_, caminho)| {
            caminho.pagina == pagina
                && caminho.faixas.iter().any(|faixa| {
                    faixa
                        .deslocado(0.0, deslocamento_em(a, pagina, faixa.y))
                        .sobreposicao(&ret)
                        > 0.0
                })
        })
        .map(|(i, _)| i)
        .collect();
    for caminho in caminhos {
        if let Some(i) = super::selecionar_caminho(a, caminho)
            && !formas.contains(&i)
            && !a.estado.formas[i].apagada
        {
            formas.push(i);
        }
    }
    super::super::janela::SelecaoArea {
        pagina,
        retangulo: ret,
        blocos,
        campos,
        imagens,
        originais,
        formas,
    }
}

pub(in super::super) fn arrasto_base(
    tipo: super::super::janela::TipoArrasto,
    area: Retangulo,
    pagina: usize,
    inicio: (f64, f64),
) -> Arrasto {
    Arrasto {
        tipo,
        area_inicial: area,
        redimensionando: false,
        alca: (0, 0),
        mexeu: false,
        pagina_inicial: pagina,
        desloc_inicial: (0.0, 0.0),
        rolagem_inicial: (0.0, 0.0),
        inicio,
        ultimo: (0.0, 0.0),
        extra_rolagem: (0.0, 0.0),
        mover_inicial: Vec::new(),
    }
}

/// Começa o arrasto: imagem sob o cursor move/redimensiona,
/// parágrafo move o bloco, campo move o texto preenchido e
/// branco rola a folha (pan). Clique sem arrastar continua
/// sendo só clique (limiar em `atualizar_arrasto`).
pub(in super::super) fn comecar_arrasto(
    app: &Compartilhado,
    widgets: &Tela,
    x_tela: f64,
    y_tela: f64,
    inicio: (f64, f64),
    forcar_folha: bool,
    estender_selecao: bool,
) -> bool {
    // Dentro da edição o arrasto seleciona texto no
    // editor; mover bloco/campo só fora da edição. A
    // camada dos editores não recebe ponteiro (cobriria
    // a folha), então a folha traduz o arrasto em
    // seleção no editor. Botão do meio (forcar_folha)
    // continua rolando a folha.
    if !forcar_folha && super::editando_no_ponto(app, widgets, inicio.0, inicio.1) {
        let Some(ancora) =
            super::ancorar_selecao_editor(app, widgets, inicio.0, inicio.1, estender_selecao)
        else {
            return false;
        };
        let mut a = app.borrow_mut();
        let pagina = a.pagina_em_y(y_tela);
        let mut arrasto = arrasto_base(
            super::super::janela::TipoArrasto::SelecionarEditor,
            Retangulo::new(0.0, 0.0, 0.0, 0.0),
            pagina,
            inicio,
        );
        arrasto.desloc_inicial = (ancora as f64, 0.0);
        a.arrasto = Some(arrasto);
        return true;
    }
    let mut a = app.borrow_mut();
    if a.documento.is_none() {
        return false;
    }
    // Armado pra inserir caixa: o clique coloca a caixa,
    // arrastar não vira seleção/pan (botão do meio ainda rola).
    if (a.inserindo_caixa_texto || a.inserindo_forma.is_some()) && !forcar_folha {
        return false;
    }
    let (pagina, x, y) = para_pdf(&a, x_tela, y_tela);
    a.pagina = pagina;
    if forcar_folha {
        let mut arrasto = arrasto_base(
            super::super::janela::TipoArrasto::Folha,
            Retangulo::new(0.0, 0.0, 0.0, 0.0),
            pagina,
            inicio,
        );
        arrasto.rolagem_inicial = (
            widgets.rolagem.hadjustment().value(),
            widgets.rolagem.vadjustment().value(),
        );
        a.arrasto = Some(arrasto);
        return true;
    }
    // Espaço segurado: arrastar rola a folha (pan).
    if a.espaco {
        let mut arrasto = arrasto_base(
            super::super::janela::TipoArrasto::Folha,
            Retangulo::new(0.0, 0.0, 0.0, 0.0),
            pagina,
            inicio,
        );
        arrasto.rolagem_inicial = (
            widgets.rolagem.hadjustment().value(),
            widgets.rolagem.vadjustment().value(),
        );
        a.arrasto = Some(arrasto);
        return true;
    }
    // Imagem tem prioridade total no arrasto: em cima de
    // texto/campo/margem/seleção, mexe só com a imagem.
    // Sob o cursor vira a seleção; já selecionada, a área
    // expandida pega as alças mesmo fora dela.
    let sob_cursor = a
        .estado
        .imagens
        .iter()
        .enumerate()
        .rev()
        .find(|(_, imagem)| {
            imagem.pagina == pagina
                && !imagem.apagada
                && imagem
                    .area
                    .deslocado(0.0, deslocamento_em(&a, pagina, imagem.area.y))
                    .contem(x, y)
        })
        .map(|(i, _)| i);
    if let Some(i) = sob_cursor {
        a.selecao = Selecao::Imagem(i);
    } else {
        // Moldura transparente sobre texto não rouba o
        // arrasto/clique do texto de dentro (borda dela sim).
        let paragrafo_embaixo = super::bloco_no_ponto(&a, pagina, x, y);
        let tem_texto_embaixo = paragrafo_embaixo.is_some()
            || a.estado.campos.iter().any(|campo| {
                campo.pagina == pagina
                    && super::campo_contem(campo, deslocamento_em(&a, pagina, campo.area.y), x, y)
            })
            || a.estado.caixinhas.iter().any(|caixa| {
                caixa.pagina == pagina
                    && caixa
                        .area
                        .deslocado(0.0, deslocamento_em(&a, pagina, caixa.area.y))
                        .expandido(8.0)
                        .contem(x, y)
            });
        let original_sob = a
            .imagens_originais
            .iter()
            .enumerate()
            .rev()
            .find(|(_, original)| {
                let area = original
                    .area
                    .deslocado(0.0, deslocamento_em(&a, pagina, original.area.y));
                original.pagina == pagina
                    && !super::original_ja_mexida(&a, original)
                    && area.contem(x, y)
                    && !super::moldura_transparente(
                        original.cobertura_opaca,
                        area,
                        x,
                        y,
                        tem_texto_embaixo,
                    )
                    && !super::imagem_sob_texto(&a, original, paragrafo_embaixo)
            })
            .map(|(i, _)| i);
        if let Some(i) = original_sob {
            a.selecao = Selecao::ImagemOriginal(i);
        }
    }
    let area_imagem = match a.selecao {
        Selecao::Imagem(i) => a
            .cortando
            .or_else(|| a.estado.imagens.get(i).map(|img| img.area)),
        Selecao::ImagemOriginal(i) => a.imagens_originais.get(i).map(|o| o.area),
        _ => None,
    };
    if let Some(area) = area_imagem {
        let na_tela = area.deslocado(0.0, deslocamento_em(&a, pagina, area.y));
        let alcance = 12.0 / a.zoom.max(0.1);
        let expandida = Retangulo::new(
            na_tela.x - alcance,
            na_tela.y - alcance,
            na_tela.largura + alcance * 2.0,
            na_tela.altura + alcance * 2.0,
        );
        if expandida.contem(x, y) {
            let dir_x = if (x - na_tela.x).abs() < alcance {
                -1
            } else if (x - na_tela.direita()).abs() < alcance {
                1
            } else {
                0
            };
            let dir_y = if (y - na_tela.y).abs() < alcance {
                -1
            } else if (y - na_tela.baixo()).abs() < alcance {
                1
            } else {
                0
            };
            let mut arrasto = arrasto_base(
                super::super::janela::TipoArrasto::Imagem,
                area,
                pagina,
                inicio,
            );
            arrasto.redimensionando = dir_x != 0 || dir_y != 0;
            arrasto.alca = (dir_x, dir_y);
            a.arrasto = Some(arrasto);
            return true;
        }
    }
    // Forma: sob o cursor ou já selecionada (alças fora da
    // área), move/redimensiona como imagem. Linha do
    // documento já convertida não rouba arrasto de campo/
    // caixinha/texto que está por cima dela (campo continua
    // campo); já selecionada, arrasta normal pelas alças.
    let mut forma_bloqueada = false;
    if let Some(i) = super::forma_no_ponto(&a, pagina, x, y) {
        let eh_original = a
            .estado
            .formas
            .get(i)
            .map(|f| f.original.is_some())
            .unwrap_or(false);
        let prioridade = eh_original
            && a.selecao != Selecao::Forma(i)
            && (a.estado.campos.iter().any(|c| {
                c.pagina == pagina
                    && super::campo_contem(c, deslocamento_em(&a, pagina, c.area.y), x, y)
            }) || a.estado.caixinhas.iter().any(|c| {
                c.pagina == pagina
                    && c.area
                        .deslocado(0.0, deslocamento_em(&a, pagina, c.area.y))
                        .expandido(8.0)
                        .contem(x, y)
            }) || a.estado.blocos.iter().any(|b| {
                b.pagina == pagina
                    && !b.apagado()
                    && Retangulo::new(
                        b.area.x + b.deslocamento.0 - 2.0,
                        b.area.y + b.deslocamento.1 - 2.0,
                        b.largura_atual() + 4.0,
                        b.area.altura + 4.0,
                    )
                    .contem(x, y)
            }));
        if !prioridade {
            a.selecao = Selecao::Forma(i);
        } else {
            forma_bloqueada = true;
        }
    }
    if !forma_bloqueada
        && let Selecao::Forma(i) = a.selecao
        && let Some(forma) = a.estado.formas.get(i)
        && forma.pagina == pagina
    {
        let area = forma.area;
        let na_tela = area.deslocado(0.0, deslocamento_em(&a, pagina, area.y));
        let alcance = 12.0 / a.zoom.max(0.1);
        let expandida = Retangulo::new(
            na_tela.x - alcance,
            na_tela.y - alcance,
            na_tela.largura + alcance * 2.0,
            na_tela.altura + alcance * 2.0,
        );
        if expandida.contem(x, y) {
            let (dir_x, dir_y) = super::direcao_alca(na_tela, x, y, alcance);
            let mut arrasto = arrasto_base(
                super::super::janela::TipoArrasto::Forma(i),
                area,
                pagina,
                inicio,
            );
            arrasto.redimensionando = dir_x != 0 || dir_y != 0;
            arrasto.alca = (dir_x, dir_y);
            a.arrasto = Some(arrasto);
            return true;
        }
    }
    // Dentro do retângulo de seleção: arrastar move os itens.
    if let Some(sel) = a.selecao_area.clone()
        && sel.pagina == pagina
        && sel.retangulo.contem(x, y)
        && !sel.vazia()
    {
        let mut arrasto = arrasto_base(
            super::super::janela::TipoArrasto::MoverSelecao,
            sel.retangulo,
            pagina,
            inicio,
        );
        for &i in &sel.blocos {
            if let Some(b) = a.estado.blocos.get(i) {
                arrasto
                    .mover_inicial
                    .push((0, i, b.deslocamento.0, b.deslocamento.1));
            }
        }
        for &i in &sel.campos {
            if let Some(c) = a.estado.campos.get(i) {
                arrasto
                    .mover_inicial
                    .push((1, i, c.deslocamento.0, c.deslocamento.1));
            }
        }
        for &i in &sel.imagens {
            if let Some(img) = a.estado.imagens.get(i) {
                arrasto.mover_inicial.push((2, i, img.area.x, img.area.y));
            }
        }
        for &i in &sel.formas {
            if let Some(forma) = a.estado.formas.get(i) {
                arrasto
                    .mover_inicial
                    .push((3, i, forma.area.x, forma.area.y));
            }
        }
        a.arrasto = Some(arrasto);
        return true;
    }
    // Linha de margem (grupo Layout): só pega no traço dela.
    if a.mostrar_margens {
        let tamanho = a.tamanhos.get(pagina).copied().unwrap_or((595.0, 842.0));
        if let Some(qual) =
            margem_sob_cursor(a.estado.margens, tamanho, x, y, 5.0 / a.zoom.max(0.1))
        {
            let inicial = match qual {
                0 => a.estado.margens.cima,
                1 => a.estado.margens.baixo,
                2 => a.estado.margens.esquerda,
                _ => a.estado.margens.direita,
            };
            let mut arrasto = arrasto_base(
                super::super::janela::TipoArrasto::Margem(qual),
                Retangulo::new(0.0, 0.0, 0.0, 0.0),
                pagina,
                inicio,
            );
            arrasto.desloc_inicial = (inicial, 0.0);
            a.margem_hover = Some(qual);
            a.arrasto = Some(arrasto);
            return true;
        }
    }
    // Alça de largura do bloco selecionado (1 clique
    // seleciona, arrastar a lateral estica/diminui).
    if let Selecao::Bloco(i) = a.selecao
        && !a.editando_bloco
        && let Some(bloco) = a.estado.blocos.get(i)
        && bloco.pagina == pagina
        && !bloco.apagado()
    {
        let deslocamentos = deslocamentos_blocos(&a);
        let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
        let altura = if bloco.foi_editado() {
            reflow::altura(&bloco.texto, reflow::largura_bloco(bloco), &bloco.formato)
        } else {
            bloco.area.altura
        };
        let area = Retangulo::new(
            bloco.area.x + bloco.deslocamento.0,
            bloco.area.y + bloco.deslocamento.1 + desloc,
            reflow::largura_bloco(bloco),
            altura,
        );
        let alcance = 12.0 / a.zoom.max(0.1);
        let dir = if (x - (area.x - 2.0)).abs() < alcance {
            -1
        } else if (x - (area.direita() + 2.0)).abs() < alcance {
            1
        } else {
            0
        };
        let meio_y = area.y + altura / 2.0;
        if dir != 0 && (y - meio_y).abs() < alcance + 6.0 {
            let mut arrasto = arrasto_base(
                super::super::janela::TipoArrasto::Bloco(i),
                area,
                pagina,
                inicio,
            );
            arrasto.redimensionando = true;
            arrasto.alca = (dir, 0);
            // (largura_extra inicial, deslocamento.x inicial)
            arrasto.desloc_inicial = (bloco.largura_extra, bloco.deslocamento.0);
            a.arrasto = Some(arrasto);
            return true;
        }
    }
    // Parágrafo sob o cursor: arrastar move o bloco inteiro.
    let deslocamentos = deslocamentos_blocos(&a);
    let bloco_sob = super::bloco_no_ponto(&a, pagina, x, y);
    // Campo ganha do parágrafo no clique ambíguo (mesa única).
    let campo_sob = a
        .estado
        .campos
        .iter()
        .enumerate()
        .find(|(_, campo)| {
            if campo.pagina != pagina {
                return false;
            }
            let desloc = deslocamento_em(&a, pagina, campo.area.y);
            campo.area.deslocado(0.0, desloc).contem(x, y)
                || campo.area_texto().deslocado(0.0, desloc).contem(x, y)
        })
        .map(|(i, _)| i);
    if let Some(i) = campo_sob {
        let campo = &a.estado.campos[i];
        let area = campo
            .area_texto()
            .deslocado(0.0, deslocamento_em(&a, pagina, campo.area.y));
        let mut arrasto = arrasto_base(
            super::super::janela::TipoArrasto::Campo(i),
            area,
            pagina,
            inicio,
        );
        arrasto.desloc_inicial = campo.deslocamento;
        a.arrasto = Some(arrasto);
        return true;
    }
    if let Some(i) = bloco_sob {
        let bloco = &a.estado.blocos[i];
        let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
        let altura = if bloco.foi_editado() {
            reflow::altura(&bloco.texto, reflow::largura_bloco(bloco), &bloco.formato)
        } else {
            bloco.area.altura
        };
        let area = Retangulo::new(
            bloco.area.x + bloco.deslocamento.0,
            bloco.area.y + bloco.deslocamento.1 + desloc,
            reflow::largura_bloco(bloco),
            altura,
        );
        let mut arrasto = arrasto_base(
            super::super::janela::TipoArrasto::Bloco(i),
            area,
            pagina,
            inicio,
        );
        arrasto.desloc_inicial = bloco.deslocamento;
        a.arrasto = Some(arrasto);
        return true;
    }
    // Linha do documento não arrasta direto: arrastar a
    // partir dela (ou do branco) desenha o retângulo de
    // seleção, e é o retângulo que a pega como elemento.
    // Branco da folha: arrastar desenha retângulo de seleção.
    // Clique sem arrastar continua não fazendo nada; rolar a
    // folha é botão do meio ou Espaço+arrastar.
    a.selecao_area = None;
    let arrasto = arrasto_base(
        super::super::janela::TipoArrasto::SelecaoArea,
        Retangulo::new(x, y, 0.0, 0.0),
        pagina,
        inicio,
    );
    a.arrasto = Some(arrasto);
    true
}

/// Encaixe suave no centro/margens com guia: devolve (x, y).
pub(in super::super) fn encaixar(a: &mut App, pagina: usize, area: Retangulo) -> (f64, f64) {
    let (largura_pag, altura_pag) = a.tamanhos.get(pagina).copied().unwrap_or((595.0, 842.0));
    let margens = a.estado.margens;
    let tolerancia = 6.0 / a.zoom.max(0.25);
    let mut x = area.x;
    let mut y = area.y;
    let mut guia_x = None;
    for alvo in [
        (largura_pag - area.largura) / 2.0,
        margens.esquerda,
        largura_pag - margens.direita - area.largura,
    ] {
        if (x - alvo).abs() <= tolerancia {
            x = alvo.max(0.0);
            guia_x = Some(x + area.largura / 2.0);
            break;
        }
    }
    let mut guia_y = None;
    for alvo in [
        (altura_pag - area.altura) / 2.0,
        margens.cima,
        altura_pag - margens.baixo - area.altura,
    ] {
        if (y - alvo).abs() <= tolerancia {
            y = alvo.max(0.0);
            guia_y = Some(y + area.altura / 2.0);
            break;
        }
    }
    a.guia = if guia_x.is_some() || guia_y.is_some() {
        Some((pagina, guia_x, guia_y))
    } else {
        None
    };
    (x, y)
}
