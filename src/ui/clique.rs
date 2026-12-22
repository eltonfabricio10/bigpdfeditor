//! Clique e arrasto na folha: selecionar campo/bloco/imagem,
//! criar campo onde não detectou, Tab entre campos, arrastar imagem.

use super::janela::{atualizar, focar_selecao, status, App, Arrasto, Compartilhado, Selecao, Tela};
use super::tela::{deslocamento_em, deslocamentos_blocos, renderizar_pagina, y_original};
use bigpdfeditor::modelo::*;
use bigpdfeditor::reflow;
use gtk4::prelude::*;

// ---------------------------------------------------------------------
// Clique e arrasto na folha
// ---------------------------------------------------------------------

/// Clique na folha contínua -> (página, x pt, y pt).
fn para_pdf(a: &App, x_tela: f64, y_tela: f64) -> (usize, f64, f64) {
    let pagina = a.pagina_em_y(y_tela);
    let (ox, oy) = a.origem_pagina(pagina);
    (pagina, (x_tela - ox) / a.zoom, (y_tela - oy) / a.zoom)
}

/// Mesa única: o clique decide pelo que está embaixo.
/// Prioridade no clique ambíguo: imagem colocada (está por
/// cima) > caixinha > campo > imagem original > parágrafo >
/// área vazia (cria campo provisório). Campo ganha do texto
/// porque preencher é o uso pesado.
pub(super) fn clicar_folha(app: &Compartilhado, widgets: &Tela, x_tela: f64, y_tela: f64) {
    let mut a = app.borrow_mut();
    if a.documento.is_none() {
        return;
    }
    let (pagina, x, y) = para_pdf(&a, x_tela, y_tela);
    a.pagina = pagina;
    a.retrato_pendente = false;
    let (pode_preencher, pode_modificar) = a
        .documento
        .as_ref()
        .map(|d| (d.pode_preencher, d.pode_modificar))
        .unwrap_or((false, false));
    // Tentou o que a permissão do PDF não deixa: aviso curto,
    // nada muda.
    macro_rules! sem_permissao {
        () => {{
            a.selecao = Selecao::Nenhuma;
            let aviso = a.textos().pdf_nao_permite_alteracao;
            drop(a);
            atualizar(app, widgets);
            status(widgets, aviso);
            return;
        }};
    }

    // Imagem colocada tem prioridade (está por cima).
    for (i, imagem) in a.estado.imagens.iter().enumerate().rev() {
        let area = imagem
            .area
            .deslocado(0.0, deslocamento_em(&a, pagina, imagem.area.y));
        if imagem.pagina == pagina && !imagem.apagada && area.contem(x, y) {
            a.selecao = Selecao::Imagem(i);
            drop(a);
            atualizar(app, widgets);
            return;
        }
    }
    // Caixinha: X num clique.
    for (i, caixa) in a.estado.caixinhas.iter().enumerate() {
        let area = caixa
            .area
            .deslocado(0.0, deslocamento_em(&a, pagina, caixa.area.y));
        let expandida = Retangulo::new(
            area.x - 4.0,
            area.y - 4.0,
            area.largura + 8.0,
            area.altura + 8.0,
        );
        if caixa.pagina == pagina && expandida.contem(x, y) {
            if !pode_preencher {
                sem_permissao!();
            }
            a.registrar();
            a.estado.caixinhas[i].marcada = !a.estado.caixinhas[i].marcada;
            a.selecao = Selecao::Nenhuma;
            drop(a);
            atualizar(app, widgets);
            return;
        }
    }
    // Campo detectado: preencher.
    for (i, campo) in a.estado.campos.iter().enumerate() {
        let area = campo
            .area
            .deslocado(0.0, deslocamento_em(&a, pagina, campo.area.y));
        if campo.pagina == pagina && area.contem(x, y) {
            if !pode_preencher {
                sem_permissao!();
            }
            a.selecao = Selecao::Campo(i);
            drop(a);
            atualizar(app, widgets);
            focar_selecao(app, widgets);
            return;
        }
    }
    // Imagem original: selecionar pra mover/apagar/substituir.
    for (i, original) in a.imagens_originais.iter().enumerate() {
        let area = original
            .area
            .deslocado(0.0, deslocamento_em(&a, pagina, original.area.y));
        if original.pagina == pagina && area.contem(x, y) {
            if !pode_modificar {
                sem_permissao!();
            }
            a.selecao = Selecao::ImagemOriginal(i);
            drop(a);
            atualizar(app, widgets);
            return;
        }
    }
    // Parágrafo: reescrever como bloco.
    let deslocamentos = deslocamentos_blocos(&a);
    for (i, bloco) in a.estado.blocos.iter().enumerate() {
        if bloco.pagina != pagina {
            continue;
        }
        let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
        let altura = if bloco.foi_editado() {
            reflow::altura(&bloco.texto, bloco.area.largura, &bloco.formato)
        } else {
            bloco.area.altura
        };
        let area = Retangulo::new(
            bloco.area.x - 2.0,
            bloco.area.y + desloc - 2.0,
            bloco.area.largura + 4.0,
            altura + 4.0,
        );
        if area.contem(x, y) {
            if !pode_modificar {
                sem_permissao!();
            }
            a.selecao = Selecao::Bloco(i);
            drop(a);
            atualizar(app, widgets);
            focar_selecao(app, widgets);
            return;
        }
    }
    // Área vazia: cria campo provisório ali. Clicar sem
    // escrever não cria edição nem deixa mancha — sair vazio
    // apaga. O clique é na folha deslocada pela prévia; o
    // campo nasce nas coordenadas originais que, com o
    // deslocamento, caem exatamente onde clicou.
    let (largura_pag, altura_pag) = a.tamanho_pagina();
    if x > 20.0 && x < largura_pag - 20.0 && y > 20.0 && y < altura_pag - 10.0 {
        if !pode_preencher {
            sem_permissao!();
        }
        a.selecao = Selecao::Nenhuma;
        a.descartar_provisorio_vazio();
        let formato = a.config.formato_padrao;
        let rotulo = a.textos().campo.to_string();
        let y_campo = y_original(&a, pagina, y - 7.0);
        a.estado.campos.push(Campo {
            pagina,
            rotulo,
            area: Retangulo::new(
                x,
                y_campo.min(altura_pag - 20.0),
                (largura_pag - 36.0 - x).clamp(30.0, largura_pag),
                18.0,
            ),
            texto: String::new(),
            formato,
        });
        a.campo_provisorio = Some(a.estado.campos.len() - 1);
        a.selecao = Selecao::Campo(a.estado.campos.len() - 1);
        drop(a);
        atualizar(app, widgets);
        focar_selecao(app, widgets);
        return;
    }
    a.selecao = Selecao::Nenhuma;
    drop(a);
    atualizar(app, widgets);
}

pub(super) fn proximo_campo(app: &Compartilhado, widgets: &Tela, voltar: bool) {
    // Tab atravessa páginas: se a próxima ainda não foi
    // detectada, detecta agora pra os campos dela entrarem.
    {
        let (pagina_atual, total) = {
            let a = app.borrow();
            (a.pagina, a.tamanhos.len())
        };
        let vizinha = if voltar {
            pagina_atual.checked_sub(1)
        } else if pagina_atual + 1 < total {
            Some(pagina_atual + 1)
        } else {
            None
        };
        if let Some(vizinha) = vizinha {
            super::janela::detectar_pagina_em(app, Some(widgets), vizinha, false);
        }
    }
    let mut a = app.borrow_mut();
    // Ordem: página, depois a ordem de Tab da detecção dentro
    // dela (coluna esquerda inteira, depois a direita).
    let mut indices: Vec<usize> = (0..a.estado.campos.len()).collect();
    indices.sort_by_key(|&i| a.estado.campos[i].pagina);
    if indices.is_empty() {
        return;
    }
    let atual = match a.selecao {
        Selecao::Campo(i) => indices.iter().position(|&x| x == i).unwrap_or(0),
        _ => 0,
    };
    let proximo = if voltar {
        (atual + indices.len() - 1) % indices.len()
    } else {
        (atual + 1) % indices.len()
    };
    a.selecao = Selecao::Campo(indices[proximo]);
    a.pagina = a.estado.campos[indices[proximo]].pagina;
    a.retrato_pendente = false;
    drop(a);
    atualizar(app, widgets);
    focar_selecao(app, widgets);
}

pub(super) fn comecar_arrasto(app: &Compartilhado, x_tela: f64, y_tela: f64) {
    let mut a = app.borrow_mut();
    let (pagina, x, y) = para_pdf(&a, x_tela, y_tela);
    a.pagina = pagina;
    // Clicar-e-arrastar num gesto só: se a imagem sob o cursor não
    // é a selecionada, ela vira a seleção agora.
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
        if a.selecao != Selecao::Imagem(i) {
            a.selecao = Selecao::Imagem(i);
        }
    } else {
        // Arrastar imagem original num gesto só, onde ela está
        // na prévia deslocada.
        let original_sob = a
            .imagens_originais
            .iter()
            .enumerate()
            .rev()
            .find(|(_, original)| {
                original.pagina == pagina
                    && original
                        .area
                        .deslocado(0.0, deslocamento_em(&a, pagina, original.area.y))
                        .contem(x, y)
            })
            .map(|(i, _)| i);
        if let Some(i) = original_sob {
            if a.selecao != Selecao::ImagemOriginal(i) {
                a.selecao = Selecao::ImagemOriginal(i);
            }
        }
    }
    let area = match a.selecao {
        Selecao::Imagem(i) => a.estado.imagens.get(i).map(|img| img.area),
        Selecao::ImagemOriginal(i) => a.imagens_originais.get(i).map(|o| o.area),
        _ => None,
    };
    if let Some(area) = area {
        // Colocada e original: as duas estão deslocadas na prévia.
        let na_tela = area.deslocado(0.0, deslocamento_em(&a, pagina, area.y));
        if na_tela.contem(x, y) {
            // Alça em pixels de tela, não em pontos: em zoom pequeno
            // ela continua pegável.
            let alcance = 14.0 / a.zoom.max(0.1);
            let redimensionando =
                (x - na_tela.direita()).abs() < alcance && (y - na_tela.baixo()).abs() < alcance;
            a.arrasto = Some(Arrasto {
                area_inicial: area,
                redimensionando,
                mexeu: false,
            });
        }
    }
}

pub(super) fn atualizar_arrasto(app: &Compartilhado, widgets: &Tela, dx_tela: f64, dy_tela: f64) {
    let mut a = app.borrow_mut();
    let Some(arrasto) = &a.arrasto else { return };
    let (dx, dy) = (dx_tela / a.zoom, dy_tela / a.zoom);
    if dx.abs() < 0.5 && dy.abs() < 0.5 && !arrasto.mexeu {
        return;
    }
    let inicial = arrasto.area_inicial;
    let (largura_pag, altura_pag) = a.tamanho_pagina();
    // O arrasto é na folha deslocada; a área guardada é a
    // original que, deslocada, cai onde o mouse soltou.
    let pagina_arrasto = a.pagina;
    let nova = if arrasto.redimensionando {
        // Mantém a proporção (assinatura não pode esticar torta).
        let proporcao = if inicial.altura > 0.0 {
            inicial.largura / inicial.altura
        } else {
            1.0
        };
        let largura = (inicial.largura + dx)
            .max(16.0)
            .min((largura_pag - inicial.x).max(16.0));
        let altura = (largura / proporcao)
            .max(8.0)
            .min((altura_pag - inicial.y).max(8.0));
        Retangulo::new(inicial.x, inicial.y, altura * proporcao, altura)
    } else {
        // Nunca some pra fora da página.
        let y_visual = inicial.y + deslocamento_em(&a, pagina_arrasto, inicial.y) + dy;
        Retangulo::new(
            (inicial.x + dx).clamp(0.0, (largura_pag - inicial.largura).max(0.0)),
            y_original(&a, pagina_arrasto, y_visual)
                .clamp(0.0, (altura_pag - inicial.altura).max(0.0)),
            inicial.largura,
            inicial.altura,
        )
    };
    if !a.arrasto.as_ref().map(|x| x.mexeu).unwrap_or(false) {
        // Só registra no histórico quando mexeu de verdade.
        a.registrar();
        if let Some(arrasto) = &mut a.arrasto {
            arrasto.mexeu = true;
        }
    }
    match a.selecao {
        Selecao::Imagem(i) => {
            if let Some(imagem) = a.estado.imagens.get_mut(i) {
                imagem.area = nova;
            }
        }
        Selecao::ImagemOriginal(i) => {
            let pagina = a.pagina;
            if let Some(original) = a.imagens_originais.get(i).cloned() {
                let previa = recortar_imagem_original(&a, pagina, original.area, nova);
                let imagem = match previa {
                    Some(mut previa) => {
                        previa.original = if original.recurso.is_empty() {
                            None
                        } else {
                            Some(original.clone())
                        };
                        previa
                    }
                    None => Imagem {
                        pagina,
                        area: nova,
                        largura_px: 0,
                        altura_px: 0,
                        rgba: std::sync::Arc::from([] as [u8; 0]),
                        original: Some(original.clone()),
                        cobrir_original: Some(original.area),
                        substituir: false,
                        apagada: false,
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

/// Recorta a região da imagem original da página renderizada em
/// alta resolução, pra poder mover/redimensionar/substituir.
fn recortar_imagem_original(
    a: &App,
    pagina: usize,
    area_original: Retangulo,
    nova_area: Retangulo,
) -> Option<Imagem> {
    let documento = a.documento.as_ref()?;
    let zoom = 2.0;
    let mut superficie = renderizar_pagina(documento, pagina, zoom)?;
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
        substituir: false,
        apagada: false,
    })
}
