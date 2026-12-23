//! Clique e arrasto na folha: selecionar campo/bloco/imagem,
//! Tab entre campos, arrastar imagem. Área em branco não cria
//! nada: editor só abre onde já tem campo, texto ou imagem.

use super::janela::{App, Compartilhado, Selecao, Tela, atualizar, focar_selecao, status};
use super::tela::{deslocamento_em, deslocamentos_blocos};
use bigpdfeditor::modelo::*;
use bigpdfeditor::reflow;
use gtk4::prelude::*;

mod arrasto_comeco;
pub(super) use arrasto_comeco::*;
mod arrasto_atualizar;
pub(super) use arrasto_atualizar::*;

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
/// (colocada ou original, está por cima) > caixinha > campo >
/// parágrafo > nada. Mexer com imagem em cima de texto/campo
/// mexe só com a imagem — texto embaixo não rouba o clique.
/// Campo ganha do texto no clique ambíguo porque preencher é
/// o uso pesado; branco é `Nada`, nunca um campo novo.
fn alvo_clique(
    imagem_colocada: Option<usize>,
    caixinha: Option<usize>,
    campo: Option<usize>,
    imagem_original: Option<usize>,
    paragrafo: Option<usize>,
) -> AlvoClique {
    if let Some(i) = imagem_colocada {
        AlvoClique::ImagemColocada(i)
    } else if let Some(i) = imagem_original {
        AlvoClique::ImagemOriginal(i)
    } else if let Some(i) = caixinha {
        AlvoClique::Caixinha(i)
    } else if let Some(i) = campo {
        AlvoClique::Campo(i)
    } else if let Some(i) = paragrafo {
        AlvoClique::Paragrafo(i)
    } else {
        AlvoClique::Nada
    }
}

/// A imagem original já virou imagem colocada (mover, cortar,
/// ajustar)? Aí quem responde ao clique é a colocada, na área
/// atual dela: clicar onde foi cortado/movido não pode
/// reselecionar o original inteiro e desfazer o corte.
pub(super) fn original_ja_mexida(a: &App, original: &ImagemOriginal) -> bool {
    a.estado.imagens.iter().any(|imagem| {
        imagem.pagina == original.pagina
            && !imagem.apagada
            && (imagem
                .original
                .as_ref()
                .map(|o| o.ocorrencia == original.ocorrencia)
                .unwrap_or(false)
                || imagem
                    .cobrir_original
                    .map(|cobrir| {
                        (cobrir.x - original.area.x).abs() < 1.0
                            && (cobrir.y - original.area.y).abs() < 1.0
                            && (cobrir.largura - original.area.largura).abs() < 1.0
                            && (cobrir.altura - original.area.altura).abs() < 1.0
                    })
                    .unwrap_or(false))
    })
}

/// Acerto do campo com folga à esquerda: o vão entre o
/// rótulo ("Nome:") e o começo da linha também abre
/// preencher — clicar na frente dos dois-pontos é o gesto
/// natural de quem preenche.
fn campo_contem(campo: &Campo, desloc: f64, x: f64, y: f64) -> bool {
    let area = campo.area.deslocado(0.0, desloc);
    let folga = Retangulo::new(area.x - 48.0, area.y, area.largura + 48.0, area.altura);
    folga.contem(x, y) || campo.area_texto().deslocado(0.0, desloc).contem(x, y)
}

/// Ponto sobre uma alça da área (canto/lado), incluindo a
/// metade da alça que fica fora da imagem. Pura e testável.
fn sobre_alca(area: Retangulo, alcance: f64, x: f64, y: f64) -> bool {
    let dir_x = (x - area.x).abs() < alcance || (x - area.direita()).abs() < alcance;
    let dir_y = (y - area.y).abs() < alcance || (y - area.baixo()).abs() < alcance;
    let expandida = Retangulo::new(
        area.x - alcance,
        area.y - alcance,
        area.largura + alcance * 2.0,
        area.altura + alcance * 2.0,
    );
    expandida.contem(x, y) && (dir_x || dir_y)
}

/// Clique na alça da imagem selecionada: a alça fica metade
/// fora da área, então sem isto o clique caía no branco e
/// cancelava a seleção (e o arrasto nem começava).
fn sobre_alca_selecionada(a: &App, pagina: usize, x: f64, y: f64) -> bool {
    let (area, pagina_imagem) = match a.selecao {
        Selecao::Imagem(i) => match a.estado.imagens.get(i) {
            Some(img) => (a.cortando.unwrap_or(img.area), img.pagina),
            None => return false,
        },
        Selecao::ImagemOriginal(i) => match a.imagens_originais.get(i) {
            Some(o) => (o.area, o.pagina),
            None => return false,
        },
        _ => return false,
    };
    if pagina_imagem != pagina {
        return false;
    }
    let na_tela = area.deslocado(0.0, deslocamento_em(a, pagina, area.y));
    sobre_alca(na_tela, 12.0 / a.zoom.max(0.1), x, y)
}

/// Botão direito: seleciona o alvo sem abrir editor, sem
/// marcar caixinha e sem perder a edição aberta (quem chama
/// faz flush antes). Branco limpa a seleção.
pub(super) fn selecionar_alvo(
    app: &Compartilhado,
    widgets: &Tela,
    x_tela: f64,
    y_tela: f64,
) -> Selecao {
    let mut a = app.borrow_mut();
    if a.documento.is_none() {
        return Selecao::Nenhuma;
    }
    let (pagina, x, y) = para_pdf(&a, x_tela, y_tela);
    a.pagina = pagina;
    if sobre_alca_selecionada(&a, pagina, x, y) {
        let selecao = a.selecao;
        drop(a);
        atualizar(app, widgets);
        return selecao;
    }
    let imagem = a
        .estado
        .imagens
        .iter()
        .enumerate()
        .rev()
        .find(|(_, i)| {
            i.pagina == pagina
                && !i.apagada
                && i.area
                    .deslocado(0.0, deslocamento_em(&a, pagina, i.area.y))
                    .contem(x, y)
        })
        .map(|(i, _)| i);
    let campo = a
        .estado
        .campos
        .iter()
        .enumerate()
        .find(|(_, c)| {
            c.pagina == pagina && campo_contem(c, deslocamento_em(&a, pagina, c.area.y), x, y)
        })
        .map(|(i, _)| i);
    let original = a
        .imagens_originais
        .iter()
        .enumerate()
        .rev()
        .find(|(_, o)| {
            o.pagina == pagina
                && !original_ja_mexida(&a, o)
                && o.area
                    .deslocado(0.0, deslocamento_em(&a, pagina, o.area.y))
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
                reflow::altura(&bloco.texto, bloco.largura_atual(), &bloco.formato)
            } else {
                bloco.area.altura
            };
            Retangulo::new(
                bloco.area.x + bloco.deslocamento.0 - 2.0,
                bloco.area.y + bloco.deslocamento.1 + desloc - 2.0,
                bloco.largura_atual() + 4.0,
                altura + 4.0,
            )
            .contem(x, y)
        })
        .map(|(i, _)| i);
    let selecao = match alvo_clique(imagem, None, campo, original, paragrafo) {
        AlvoClique::ImagemColocada(i) => Selecao::Imagem(i),
        AlvoClique::Campo(i) => Selecao::Campo(i),
        AlvoClique::ImagemOriginal(i) => Selecao::ImagemOriginal(i),
        AlvoClique::Paragrafo(i) => Selecao::Bloco(i),
        _ => Selecao::Nenhuma,
    };
    a.selecao = selecao;
    drop(a);
    atualizar(app, widgets);
    selecao
}

pub(super) fn clicar_folha(
    app: &Compartilhado,
    widgets: &Tela,
    x_tela: f64,
    y_tela: f64,
    n_press: i32,
) {
    // Clique nunca cai no vazio por detecção pendente/falha da
    // thread: página ainda não detectada detecta agora, na
    // hora, antes de decidir o alvo.
    let pagina_clique = {
        let a = app.borrow();
        if a.documento.is_none() {
            return;
        }
        a.pagina_em_y(y_tela)
    };
    if !app.borrow().paginas_detectadas.contains(&pagina_clique) {
        super::janela::detectar_pagina_em(app, Some(widgets), pagina_clique, true);
    }
    let mut a = app.borrow_mut();
    if a.documento.is_none() {
        return;
    }
    // Cortando, clique na folha não cancela nem desseleciona:
    // sair do corte é Confirmar/Cancelar (ou Enter/Esc). Sem
    // isso, pegar a alça na borda caía fora da área e o corte
    // sumia da lateral.
    if a.cortando.is_some() {
        return;
    }
    let (pagina, x, y) = para_pdf(&a, x_tela, y_tela);
    a.pagina = pagina;
    // Alça da imagem selecionada (metade fora da área):
    // clicar nela mantém a seleção; arrastar redimensiona.
    if sobre_alca_selecionada(&a, pagina, x, y) {
        drop(a);
        atualizar(app, widgets);
        return;
    }
    // Alça de largura do bloco selecionado: clicar/arrastar
    // nela não desseleciona (metade fica fora da área).
    if let Selecao::Bloco(i) = a.selecao
        && let Some(bloco) = a.estado.blocos.get(i)
        && bloco.pagina == pagina
    {
        let deslocamentos = deslocamentos_blocos(&a);
        let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
        let altura = if bloco.foi_editado() {
            reflow::altura(&bloco.texto, bloco.largura_atual(), &bloco.formato)
        } else {
            bloco.area.altura
        };
        let alcance = 12.0 / a.zoom.max(0.1);
        let meio_y = bloco.area.y + bloco.deslocamento.1 + desloc + altura / 2.0;
        let perto = ((x - (bloco.area.x + bloco.deslocamento.0 - 2.0)).abs() < alcance
            || (x - (bloco.area.x + bloco.deslocamento.0 + bloco.largura_atual() + 2.0)).abs()
                < alcance)
            && (y - meio_y).abs() < alcance + 6.0;
        if perto {
            drop(a);
            atualizar(app, widgets);
            return;
        }
    }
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
            // Tolerância generosa: caixinha é alvo pequeno e
            // clicar no parêntese/colchete também marca.
            let expandida = Retangulo::new(
                area.x - 8.0,
                area.y - 8.0,
                area.largura + 16.0,
                area.altura + 16.0,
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
                && campo_contem(campo, deslocamento_em(&a, pagina, campo.area.y), x, y)
        })
        .map(|(i, _)| i);
    let imagem_original = a
        .imagens_originais
        .iter()
        .enumerate()
        .rev()
        .find(|(_, original)| {
            original.pagina == pagina
                && !original_ja_mexida(&a, original)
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
                reflow::altura(&bloco.texto, bloco.largura_atual(), &bloco.formato)
            } else {
                bloco.area.altura
            };
            Retangulo::new(
                bloco.area.x + bloco.deslocamento.0 - 2.0,
                bloco.area.y + bloco.deslocamento.1 + desloc - 2.0,
                bloco.largura_atual() + 4.0,
                altura + 4.0,
            )
            .contem(x, y)
        })
        .map(|(i, _)| i);

    match alvo_clique(imagem_colocada, caixinha, campo, imagem_original, paragrafo) {
        AlvoClique::ImagemColocada(i) => {
            a.editando_bloco = false;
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
            a.editando_bloco = false;
            a.selecao = Selecao::Campo(i);
            a.editando_campo = n_press >= 2;
            let editando = a.editando_campo;
            drop(a);
            atualizar(app, widgets);
            if editando {
                focar_selecao(app, widgets);
            }
        }
        AlvoClique::ImagemOriginal(i) => {
            if !pode_modificar {
                sem_permissao!();
            }
            a.editando_bloco = false;
            a.selecao = Selecao::ImagemOriginal(i);
            drop(a);
            atualizar(app, widgets);
        }
        AlvoClique::Paragrafo(i) => {
            if !pode_modificar {
                sem_permissao!();
            }
            // Clicou 1 vez move/estica, clicou 2x edita
            // (definição do Elton). Preencher segue 1 clique.
            a.selecao = Selecao::Bloco(i);
            a.editando_bloco = n_press >= 2;
            let editando = a.editando_bloco;
            drop(a);
            atualizar(app, widgets);
            if editando {
                focar_selecao(app, widgets);
            }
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

/// Nova área ao arrastar uma alça: cada alça obedece só a
/// direção dela — topo/baixo só altura, esquerda/direita só
/// largura, canto os dois eixos. "Manter proporção" vale só
/// no canto; na alça de lado ele não pode mexer no outro
/// eixo (regra do Elton: alça do topo só vai pro topo, sem
/// mexer nas laterais). Lado oposto fica parado. Pura e
/// testável.
pub(super) fn redimensionar_area(
    inicial: Retangulo,
    alca: (i8, i8),
    dx: f64,
    dy: f64,
    manter_proporcao: bool,
) -> Retangulo {
    let (dir_x, dir_y) = alca;
    let (mut x, mut y) = (inicial.x, inicial.y);
    let (mut largura, mut altura) = (inicial.largura, inicial.altura);
    if dir_x == 1 {
        largura = (inicial.largura + dx).max(16.0);
    } else if dir_x == -1 {
        largura = (inicial.largura - dx).max(16.0);
        x = inicial.direita() - largura;
    }
    if dir_y == 1 {
        altura = (inicial.altura + dy).max(8.0);
    } else if dir_y == -1 {
        altura = (inicial.altura - dy).max(8.0);
        y = inicial.baixo() - altura;
    }
    if manter_proporcao && dir_x != 0 && dir_y != 0 && inicial.altura > 0.0 {
        // Canto com proporção: os dois eixos andam juntos,
        // ancorados no canto oposto. Quem manda é o eixo que
        // mais andou em relação ao tamanho inicial — arrastar
        // o canto reto pra baixo também redimensiona.
        let proporcao = inicial.largura / inicial.altura;
        let andou_x = (largura - inicial.largura).abs() / inicial.largura.max(1.0);
        let andou_y = (altura - inicial.altura).abs() / inicial.altura;
        if andou_y > andou_x {
            largura = (altura * proporcao).max(16.0);
        } else {
            altura = (largura / proporcao).max(8.0);
        }
        x = if dir_x == -1 {
            inicial.direita() - largura
        } else {
            inicial.x
        };
        y = if dir_y == -1 {
            inicial.baixo() - altura
        } else {
            inicial.y
        };
    }
    Retangulo::new(x, y, largura, altura)
}

/// Prende a área redimensionada na página sem deslocar o
/// lado oposto à alça: quem para na borda é só a borda
/// arrastada (o clamp antigo empurrava o retângulo inteiro
/// e o lado parado andava junto). Pura e testável.
pub(super) fn prender_na_pagina(
    nova: Retangulo,
    inicial: Retangulo,
    alca: (i8, i8),
    pagina: (f64, f64),
) -> Retangulo {
    let (mut x, mut y) = (nova.x, nova.y);
    let (mut largura, mut altura) = (nova.largura, nova.altura);
    match alca.0 {
        -1 => {
            // Direita parada; esquerda para no 0.
            x = x.max(0.0);
            largura = (inicial.direita() - x).max(16.0);
            x = inicial.direita() - largura;
        }
        1 => {
            x = inicial.x;
            largura = largura.min((pagina.0 - x).max(16.0));
        }
        _ => {
            x = inicial.x;
            largura = inicial.largura;
        }
    }
    match alca.1 {
        -1 => {
            // Baixo parado; topo para no 0.
            y = y.max(0.0);
            altura = (inicial.baixo() - y).max(8.0);
            y = inicial.baixo() - altura;
        }
        1 => {
            y = inicial.y;
            altura = altura.min((pagina.1 - y).max(8.0));
        }
        _ => {
            y = inicial.y;
            altura = inicial.altura;
        }
    }
    Retangulo::new(x, y, largura, altura)
}

pub(super) fn cursor_alca(dir_x: i32, dir_y: i32) -> Option<&'static str> {
    match (dir_x, dir_y) {
        (-1, -1) | (1, 1) => Some("nwse-resize"),
        (1, -1) | (-1, 1) => Some("nesw-resize"),
        (-1, 0) | (1, 0) => Some("ew-resize"),
        (0, -1) | (0, 1) => Some("ns-resize"),
        _ => None,
    }
}

/// Hover da folha: mesmo alvo do clique, sem selecionar.
/// Só muda (e redesenha) quando o alvo troca — sem piscar.
pub(super) fn atualizar_hover(app: &Compartilhado, widgets: &Tela, x_tela: f64, y_tela: f64) {
    let mut a = app.borrow_mut();
    if a.documento.is_none() || a.arrasto.is_some() {
        return;
    }
    let (pagina, x, y) = para_pdf(&a, x_tela, y_tela);
    // Alças de redimensionar/cortar: seta dupla na direção.
    let area_alcas = match a.selecao {
        Selecao::Imagem(i) => a
            .cortando
            .or_else(|| a.estado.imagens.get(i).map(|img| img.area)),
        Selecao::ImagemOriginal(i) => a.imagens_originais.get(i).map(|o| o.area),
        _ => None,
    };
    if let Some(area) = area_alcas {
        let na_tela = area.deslocado(0.0, deslocamento_em(&a, pagina, area.y));
        let alcance = 12.0 / a.zoom.max(0.1);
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
        let dentro = x >= na_tela.x - alcance
            && x <= na_tela.direita() + alcance
            && y >= na_tela.y - alcance
            && y <= na_tela.baixo() + alcance;
        if dentro {
            let cursor = cursor_alca(dir_x, dir_y);
            drop(a);
            widgets.area.set_cursor_from_name(cursor);
            return;
        }
    }
    if a.mostrar_margens {
        let tamanho = a.tamanhos.get(pagina).copied().unwrap_or((595.0, 842.0));
        let nova = margem_sob_cursor(a.estado.margens, tamanho, x, y, 5.0 / a.zoom.max(0.1));
        if nova != a.margem_hover {
            a.margem_hover = nova;
            let cursor = match nova {
                Some(0) | Some(1) => Some("ns-resize"),
                Some(_) => Some("ew-resize"),
                None => None,
            };
            drop(a);
            widgets.area.set_cursor_from_name(cursor);
            widgets.area.queue_draw();
            return;
        }
        if nova.is_some() {
            return;
        }
    }
    let caixinha = a
        .estado
        .caixinhas
        .iter()
        .enumerate()
        .find(|(_, c)| {
            c.pagina == pagina
                && c.area
                    .deslocado(0.0, deslocamento_em(&a, pagina, c.area.y))
                    .contem(x, y)
        })
        .map(|(i, _)| (1u8, i));
    let campo = a
        .estado
        .campos
        .iter()
        .enumerate()
        .find(|(_, c)| {
            c.pagina == pagina && campo_contem(c, deslocamento_em(&a, pagina, c.area.y), x, y)
        })
        .map(|(i, _)| (0u8, i));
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
                reflow::altura(&bloco.texto, bloco.largura_atual(), &bloco.formato)
            } else {
                bloco.area.altura
            };
            Retangulo::new(
                bloco.area.x + bloco.deslocamento.0 - 2.0,
                bloco.area.y + bloco.deslocamento.1 + desloc - 2.0,
                bloco.largura_atual() + 4.0,
                altura + 4.0,
            )
            .contem(x, y)
        })
        .map(|(i, _)| (2u8, i));
    let novo = caixinha.or(campo).or(paragrafo);
    // Fora da alça/imagem (e da linha de margem): cursor normal.
    // Sem isto a seta dupla ficava grudada ao sair da imagem.
    // Durante arrasto ativo nem chega aqui (retorno no topo),
    // então redimensionar mantém a seta até soltar.
    let mudou = novo != a.hover;
    a.hover = novo;
    drop(a);
    widgets.area.set_cursor_from_name(None);
    if mudou {
        widgets.area.queue_draw();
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
    a.editando_campo = true;
    a.editando_bloco = false;
    a.pagina = a.estado.campos[indices[proximo]].pagina;
    a.retrato_pendente = false;
    drop(a);
    atualizar(app, widgets);
    focar_selecao(app, widgets);
}
