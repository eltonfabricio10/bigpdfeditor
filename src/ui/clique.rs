//! Clique e arrasto na folha: selecionar campo/bloco/imagem,
//! Tab entre campos, arrastar imagem. Área em branco não cria
//! nada: editor só abre onde já tem campo, texto ou imagem.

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

/// O que o clique acertou. Preencher e reescrever não se
/// misturam: campo abre preencher, parágrafo abre reescrever,
/// branco não abre nada.
#[derive(Clone, Copy, Debug, PartialEq)]
enum AlvoClique {
    ImagemColocada(usize),
    Caixinha(usize),
    Campo(usize),
    ImagemOriginal(usize),
    Paragrafo(usize),
    Nada,
}

/// Decisão pura do alvo, na prioridade da mesa única: imagem
/// colocada (está por cima) > caixinha > campo > imagem
/// original > parágrafo > nada. Campo ganha do texto no clique
/// ambíguo porque preencher é o uso pesado; branco é `Nada`,
/// nunca um campo novo.
fn alvo_clique(
    imagem_colocada: Option<usize>,
    caixinha: Option<usize>,
    campo: Option<usize>,
    imagem_original: Option<usize>,
    paragrafo: Option<usize>,
) -> AlvoClique {
    if let Some(i) = imagem_colocada {
        AlvoClique::ImagemColocada(i)
    } else if let Some(i) = caixinha {
        AlvoClique::Caixinha(i)
    } else if let Some(i) = campo {
        AlvoClique::Campo(i)
    } else if let Some(i) = imagem_original {
        AlvoClique::ImagemOriginal(i)
    } else if let Some(i) = paragrafo {
        AlvoClique::Paragrafo(i)
    } else {
        AlvoClique::Nada
    }
}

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

    // Quem está embaixo do clique, por tipo. As áreas já contam
    // o deslocamento da prévia (parágrafo editado empurrando).
    let imagem_colocada = a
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
    let caixinha = a
        .estado
        .caixinhas
        .iter()
        .enumerate()
        .find(|(_, caixa)| {
            let area = caixa
                .area
                .deslocado(0.0, deslocamento_em(&a, pagina, caixa.area.y));
            let expandida = Retangulo::new(
                area.x - 4.0,
                area.y - 4.0,
                area.largura + 8.0,
                area.altura + 8.0,
            );
            caixa.pagina == pagina && expandida.contem(x, y)
        })
        .map(|(i, _)| i);
    let campo = a
        .estado
        .campos
        .iter()
        .enumerate()
        .find(|(_, campo)| {
            campo.pagina == pagina
                && campo
                    .area
                    .deslocado(0.0, deslocamento_em(&a, pagina, campo.area.y))
                    .contem(x, y)
        })
        .map(|(i, _)| i);
    let imagem_original = a
        .imagens_originais
        .iter()
        .enumerate()
        .find(|(_, original)| {
            original.pagina == pagina
                && original
                    .area
                    .deslocado(0.0, deslocamento_em(&a, pagina, original.area.y))
                    .contem(x, y)
        })
        .map(|(i, _)| i);
    let deslocamentos = deslocamentos_blocos(&a);
    let paragrafo = a
        .estado
        .blocos
        .iter()
        .enumerate()
        .find(|(i, bloco)| {
            if bloco.pagina != pagina {
                return false;
            }
            let desloc = deslocamentos.get(i).copied().unwrap_or(0.0);
            let altura = if bloco.foi_editado() {
                reflow::altura(&bloco.texto, bloco.area.largura, &bloco.formato)
            } else {
                bloco.area.altura
            };
            Retangulo::new(
                bloco.area.x - 2.0,
                bloco.area.y + desloc - 2.0,
                bloco.area.largura + 4.0,
                altura + 4.0,
            )
            .contem(x, y)
        })
        .map(|(i, _)| i);

    match alvo_clique(imagem_colocada, caixinha, campo, imagem_original, paragrafo) {
        AlvoClique::ImagemColocada(i) => {
            a.selecao = Selecao::Imagem(i);
            drop(a);
            atualizar(app, widgets);
        }
        AlvoClique::Caixinha(i) => {
            // Caixinha: X num clique.
            if !pode_preencher {
                sem_permissao!();
            }
            a.registrar();
            a.estado.caixinhas[i].marcada = !a.estado.caixinhas[i].marcada;
            a.selecao = Selecao::Nenhuma;
            drop(a);
            atualizar(app, widgets);
        }
        AlvoClique::Campo(i) => {
            if !pode_preencher {
                sem_permissao!();
            }
            a.selecao = Selecao::Campo(i);
            drop(a);
            atualizar(app, widgets);
            focar_selecao(app, widgets);
        }
        AlvoClique::ImagemOriginal(i) => {
            if !pode_modificar {
                sem_permissao!();
            }
            a.selecao = Selecao::ImagemOriginal(i);
            drop(a);
            atualizar(app, widgets);
        }
        AlvoClique::Paragrafo(i) => {
            if !pode_modificar {
                sem_permissao!();
            }
            a.selecao = Selecao::Bloco(i);
            drop(a);
            atualizar(app, widgets);
            focar_selecao(app, widgets);
        }
        AlvoClique::Nada => {
            // Área em branco (folha, margem ou respiro entre
            // páginas): não cria campo, não abre editor nem
            // barra, não marca alterado. Só fecha a seleção,
            // como clicar fora.
            a.selecao = Selecao::Nenhuma;
            drop(a);
            atualizar(app, widgets);
        }
    }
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

#[cfg(test)]
mod testes_clique {
    use super::{alvo_clique, AlvoClique};

    #[test]
    fn branco_nao_abre_nada() {
        // Clique em área em branco: nenhum alvo, nenhum editor.
        assert_eq!(alvo_clique(None, None, None, None, None), AlvoClique::Nada);
    }

    #[test]
    fn preencher_e_reescrever_nao_misturam() {
        // Só campo: preencher. Só parágrafo: reescrever.
        assert_eq!(
            alvo_clique(None, None, Some(2), None, None),
            AlvoClique::Campo(2)
        );
        assert_eq!(
            alvo_clique(None, None, None, None, Some(3)),
            AlvoClique::Paragrafo(3)
        );
        // Sobreposição de verdade no desenho: campo ganha (uso
        // pesado), e abre um só — nunca os dois.
        assert_eq!(
            alvo_clique(None, None, Some(2), None, Some(3)),
            AlvoClique::Campo(2)
        );
        // Caixinha ganha do campo/parágrafo embaixo dela.
        assert_eq!(
            alvo_clique(None, Some(1), Some(2), None, Some(3)),
            AlvoClique::Caixinha(1)
        );
    }
}
