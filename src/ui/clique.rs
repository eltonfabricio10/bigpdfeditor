//! Clique e arrasto na folha: selecionar campo/bloco/imagem,
//! Tab entre campos, arrastar imagem. Área em branco não cria
//! nada: editor só abre onde já tem campo, texto ou imagem.

use super::janela::{
    App, Compartilhado, Selecao, Tela, atualizar, cursor_no_clique, flush_editor, focar_selecao,
    focar_selecao_rolando, status,
};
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

/// Ponto (coordenadas da área) dentro do editor aberto:
/// dentro da edição, clique e arrasto são do texto —
/// selecionar, cursor, palavra no clique duplo. Mover o
/// bloco/campo só fora da edição (1 clique seleciona).
pub(super) fn editando_no_ponto(app: &Compartilhado, widgets: &Tela, x: f64, y: f64) -> bool {
    let editor: &gtk4::Widget = {
        let a = app.borrow();
        if a.editando_bloco && matches!(a.selecao, Selecao::Bloco(_)) {
            widgets.texto.upcast_ref()
        } else if a.editando_campo && matches!(a.selecao, Selecao::Campo(_)) {
            widgets.entrada.upcast_ref()
        } else {
            return false;
        }
    };
    if !editor.is_visible() {
        return false;
    }
    let Some((ex, ey)) = editor.translate_coordinates(&widgets.area, 0.0, 0.0) else {
        return false;
    };
    let alocacao = editor.allocation();
    x >= ex && x < ex + alocacao.width() as f64 && y >= ey && y < ey + alocacao.height() as f64
}

/// Posição de caractere sob o ponto (coordenadas da área)
/// no editor aberto. A camada dos editores não recebe
/// ponteiro (senão cobre a folha), então quem traduz
/// clique/arrasto em cursor/seleção é a folha.
fn posicao_no_editor(app: &Compartilhado, widgets: &Tela, x: f64, y: f64) -> Option<i32> {
    let a = app.borrow();
    if a.editando_bloco && matches!(a.selecao, Selecao::Bloco(_)) {
        drop(a);
        let (ex, ey) = widgets
            .texto
            .translate_coordinates(&widgets.area, 0.0, 0.0)?;
        let iter = widgets
            .texto
            .iter_at_location((x - ex).max(0.0) as i32, (y - ey).max(0.0) as i32)?;
        Some(iter.offset())
    } else if a.editando_campo && matches!(a.selecao, Selecao::Campo(_)) {
        drop(a);
        let (ex, _) = widgets
            .entrada
            .translate_coordinates(&widgets.area, 0.0, 0.0)?;
        let texto = widgets.entrada.text().to_string();
        let layout = widgets.entrada.create_pango_layout(Some(&texto));
        if let Some(attrs) = widgets.entrada.attributes() {
            layout.set_attributes(Some(&attrs));
        }
        let (_, indice, _) = layout.xy_to_index(((x - ex) * gtk4::pango::SCALE as f64) as i32, 0);
        Some(
            texto[..(indice.max(0) as usize).min(texto.len())]
                .chars()
                .count() as i32,
        )
    } else {
        None
    }
}

/// Âncora oposta da seleção atual (pro Shift+clique
/// estender a partir dela, como num editor comum).
fn ancora_selecao_atual(app: &Compartilhado, widgets: &Tela) -> Option<i32> {
    let a = app.borrow();
    if a.editando_bloco && matches!(a.selecao, Selecao::Bloco(_)) {
        drop(a);
        let buffer = widgets.texto.buffer();
        let (inicio, fim) = buffer.selection_bounds()?;
        let cursor = buffer.iter_at_mark(&buffer.get_insert()).offset();
        Some(if cursor == fim.offset() {
            inicio.offset()
        } else {
            fim.offset()
        })
    } else if a.editando_campo && matches!(a.selecao, Selecao::Campo(_)) {
        drop(a);
        let (inicio, fim) = gtk4::prelude::EditableExt::selection_bounds(&widgets.entrada)?;
        let cursor = gtk4::prelude::EditableExt::position(&widgets.entrada);
        Some(if cursor == fim { inicio } else { fim })
    } else {
        None
    }
}

/// Põe o cursor no ponto e devolve a âncora da seleção
/// que o arrasto vai estender.
pub(super) fn ancorar_selecao_editor(
    app: &Compartilhado,
    widgets: &Tela,
    x: f64,
    y: f64,
    estender: bool,
) -> Option<i32> {
    if estender && let Some(ancora) = ancora_selecao_atual(app, widgets) {
        estender_selecao_editor(app, widgets, ancora, x, y);
        return Some(ancora);
    }
    let posicao = posicao_no_editor(app, widgets, x, y)?;
    // Clicar dentro da edição também foca o editor (sem
    // rolar a folha): sem foco, Delete/Ctrl+C caíam nos
    // atalhos da janela e apagavam o bloco inteiro.
    {
        let a = app.borrow();
        let editor: Option<&gtk4::Widget> = if a.editando_bloco {
            Some(widgets.texto.upcast_ref())
        } else if a.editando_campo {
            Some(widgets.entrada.upcast_ref())
        } else {
            None
        };
        if let Some(editor) = editor
            && !editor.has_focus()
        {
            let (h, v) = (
                widgets.rolagem.hadjustment().value(),
                widgets.rolagem.vadjustment().value(),
            );
            editor.grab_focus();
            widgets.rolagem.hadjustment().set_value(h);
            widgets.rolagem.vadjustment().set_value(v);
        }
    }
    let a = app.borrow();
    if a.editando_bloco {
        let buffer = widgets.texto.buffer();
        buffer.place_cursor(&buffer.iter_at_offset(posicao));
    } else if a.editando_campo {
        gtk4::prelude::EditableExt::set_position(&widgets.entrada, posicao);
        gtk4::prelude::EditableExt::select_region(&widgets.entrada, posicao, posicao);
    }
    Some(posicao)
}

/// Estende a seleção da âncora até o ponto do arrasto.
pub(super) fn estender_selecao_editor(
    app: &Compartilhado,
    widgets: &Tela,
    ancora: i32,
    x: f64,
    y: f64,
) {
    let Some(posicao) = posicao_no_editor(app, widgets, x, y) else {
        return;
    };
    let a = app.borrow();
    if a.editando_bloco {
        let buffer = widgets.texto.buffer();
        // insert = ponta do cursor (onde o arrasto está),
        // bound = âncora onde começou.
        buffer.select_range(
            &buffer.iter_at_offset(posicao),
            &buffer.iter_at_offset(ancora),
        );
    } else if a.editando_campo {
        gtk4::prelude::EditableExt::select_region(&widgets.entrada, ancora, posicao);
    }
}

/// Clique duplo dentro da edição seleciona a palavra;
/// triplo, o parágrafo (bloco) ou tudo (campo).
pub(super) fn selecionar_palavra_editor(
    app: &Compartilhado,
    widgets: &Tela,
    x: f64,
    y: f64,
    n_press: i32,
) {
    let Some(posicao) = posicao_no_editor(app, widgets, x, y) else {
        return;
    };
    let a = app.borrow();
    if a.editando_bloco {
        let buffer = widgets.texto.buffer();
        if n_press >= 3 {
            let mut inicio = buffer.iter_at_offset(posicao);
            inicio.set_line_offset(0);
            let mut fim = inicio;
            fim.forward_to_line_end();
            buffer.select_range(&fim, &inicio);
            return;
        }
        let mut inicio = buffer.iter_at_offset(posicao);
        if !inicio.starts_word() {
            inicio.backward_word_start();
        }
        let mut fim = buffer.iter_at_offset(posicao);
        if !fim.ends_word() {
            fim.forward_word_end();
        }
        if inicio.offset() < fim.offset() {
            buffer.select_range(&fim, &inicio);
        }
    } else if a.editando_campo {
        let texto = widgets.entrada.text().to_string();
        if n_press >= 3 {
            gtk4::prelude::EditableExt::select_region(
                &widgets.entrada,
                0,
                texto.chars().count() as i32,
            );
            return;
        }
        let chars: Vec<char> = texto.chars().collect();
        let mut inicio = (posicao.max(0) as usize).min(chars.len());
        while inicio > 0 && (chars[inicio - 1].is_alphanumeric() || chars[inicio - 1] == '_') {
            inicio -= 1;
        }
        let mut fim = (posicao.max(0) as usize).min(chars.len());
        while fim < chars.len() && (chars[fim].is_alphanumeric() || chars[fim] == '_') {
            fim += 1;
        }
        if inicio < fim {
            gtk4::prelude::EditableExt::select_region(&widgets.entrada, inicio as i32, fim as i32);
        }
    }
}

/// O que o clique acertou. Preencher e reescrever não se
/// misturam: campo abre preencher, parágrafo abre reescrever,
/// branco não abre nada.
#[derive(Clone, Copy, Debug, PartialEq)]
enum AlvoClique {
    ImagemColocada(usize),
    Forma(usize),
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
    forma: Option<usize>,
    caixinha: Option<usize>,
    campo: Option<usize>,
    imagem_original: Option<usize>,
    paragrafo: Option<usize>,
) -> AlvoClique {
    // Linha/desenho do documento não é alvo de clique: ela
    // atrapalhava o uso virando elemento a cada clique.
    // Só vira elemento quando o retângulo de seleção a pega
    // (ver `itens_no_retangulo`).
    if let Some(i) = imagem_colocada {
        AlvoClique::ImagemColocada(i)
    } else if let Some(i) = imagem_original {
        AlvoClique::ImagemOriginal(i)
    } else if let Some(i) = forma {
        AlvoClique::Forma(i)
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

/// Moldura decorativa transparente (cobertura opaca baixa)
/// sobre texto/campo/caixinha não rouba o clique do que está
/// dentro dela — clicar na borda dela ainda seleciona a
/// imagem. Foto opaca sobre texto continua mandando.
fn moldura_transparente(
    cobertura_opaca: f64,
    area: Retangulo,
    x: f64,
    y: f64,
    tem_alvo_embaixo: bool,
) -> bool {
    if cobertura_opaca >= 0.35 || !tem_alvo_embaixo {
        return false;
    }
    let borda = 8.0;
    x > area.x + borda
        && x < area.direita() - borda
        && y > area.y + borda
        && y < area.baixo() - borda
}

/// Converte a linha pega pelo retângulo de seleção em
/// forma-elemento (ou devolve a já convertida). Só selecionar não registra
/// nem marca alterado: mexer/apagar/cor é que conta.
pub(super) fn selecionar_caminho(a: &mut App, indice: usize) -> Option<usize> {
    let caminho = a.caminhos.get(indice)?.clone();
    if let Some(i) = a.estado.formas.iter().position(|f| {
        f.pagina == caminho.pagina
            && f.original
                .as_ref()
                .map(|o| o.ocorrencia == caminho.ocorrencia)
                .unwrap_or(false)
    }) {
        return Some(i);
    }
    // Área com respiro mínimo pra alça pegar mesmo em linha
    // fina (altura/largura zero): o segmento mapeia pro
    // centro do eixo fino, o traço fica onde estava.
    let mut area = caminho.area;
    if area.altura < 8.0 {
        area.y -= (8.0 - area.altura) / 2.0;
        area.altura = 8.0;
    }
    if area.largura < 8.0 {
        area.x -= (8.0 - area.largura) / 2.0;
        area.largura = 8.0;
    }
    a.estado.formas.push(Forma::do_documento(
        caminho.pagina,
        area,
        caminho.cor_borda,
        caminho.espessura,
        OriginalForma {
            pagina: caminho.pagina,
            ocorrencia: caminho.ocorrencia,
            area,
            cor_borda: caminho.cor_borda,
            espessura: caminho.espessura,
            segmentos: caminho.segmentos.clone(),
        },
    ));
    Some(a.estado.formas.len() - 1)
}

/// A imagem original já virou imagem colocada (mover, cortar,
/// ajustar)? Aí quem responde ao clique é a colocada, na área
/// atual dela: clicar onde foi cortado/movido não pode
/// reselecionar o original inteiro e desfazer o corte.
pub(super) fn original_ja_mexida(a: &App, original: &ImagemOriginal) -> bool {
    // Identidade é a página de ORIGEM do original: imagem
    // arrastada pra outra página (ou apagada) continua
    // mexida aqui — senão o original voltava a ser clicável
    // e cada arrasto criava outra cópia em vez de mover.
    a.estado.imagens.iter().any(|imagem| {
        imagem
            .original
            .as_ref()
            .map(|o| o.pagina == original.pagina && o.ocorrencia == original.ocorrencia)
            .unwrap_or(false)
            || (imagem
                .cobrir_original
                .map(|cobrir| {
                    (cobrir.x - original.area.x).abs() < 1.0
                        && (cobrir.y - original.area.y).abs() < 1.0
                        && (cobrir.largura - original.area.largura).abs() < 1.0
                        && (cobrir.altura - original.area.altura).abs() < 1.0
                })
                .unwrap_or(false)
                && imagem
                    .cobrir_pagina
                    .map(|p| p == original.pagina)
                    .unwrap_or(imagem.pagina == original.pagina))
    })
}

/// Acerto do campo com folga à esquerda: o vão entre o
/// rótulo ("Nome:") e o começo da linha também abre
/// preencher — clicar na frente dos dois-pontos é o gesto
/// natural de quem preenche.
pub(super) fn campo_contem(campo: &Campo, desloc: f64, x: f64, y: f64) -> bool {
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
        Selecao::Forma(i) => match a.estado.formas.get(i) {
            Some(f) => (f.area, f.pagina),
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

/// Direção da alça sob o ponto. Eixo fino (linha deitada/
/// em pé) não redimensiona: a área tem poucos pt e o meio
/// dela fica perto das duas bordas — arrastar o meio tem
/// que mover, não esticar.
pub(super) fn direcao_alca(area: Retangulo, x: f64, y: f64, alcance: f64) -> (i8, i8) {
    let dir_x = if area.largura < 16.0 {
        0
    } else if (x - area.x).abs() < alcance {
        -1
    } else if (x - area.direita()).abs() < alcance {
        1
    } else {
        0
    };
    let dir_y = if area.altura < 16.0 {
        0
    } else if (y - area.y).abs() < alcance {
        -1
    } else if (y - area.baixo()).abs() < alcance {
        1
    } else {
        0
    };
    (dir_x, dir_y)
}

/// Forma que o clique pode pegar: inserida, ou linha do
/// documento já mexida (virou elemento pela seleção de área
/// e foi movida/alterada). Linha intacta — mesmo já
/// convertida por um retângulo que não mexeu nela — não é
/// alvo de clique simples.
fn forma_no_ponto(a: &App, pagina: usize, x: f64, y: f64) -> Option<usize> {
    a.estado
        .formas
        .iter()
        .enumerate()
        .rev()
        .find(|(_, f)| {
            if f.pagina != pagina || f.apagada {
                return false;
            }
            if f.original.is_some() && !f.original_mexida() {
                return false;
            }
            let area = f.area.deslocado(0.0, deslocamento_em(a, pagina, f.area.y));
            let folga = if matches!(f.tipo, TipoForma::Linha | TipoForma::Seta) {
                8.0
            } else {
                2.0
            };
            Retangulo::new(
                area.x - folga,
                area.y - folga,
                area.largura + folga * 2.0,
                area.altura + folga * 2.0,
            )
            .contem(x, y)
        })
        .map(|(i, _)| i)
}

/// Bloco sob o ponto: caixa de texto inserida está por cima
/// do texto do documento, então ganha dele no clique e no
/// arrasto; entre blocos do documento vale a ordem deles.
fn bloco_no_ponto(a: &App, pagina: usize, x: f64, y: f64) -> Option<usize> {
    let deslocamentos = deslocamentos_blocos(a);
    let contem = |(i, bloco): &(usize, &Bloco)| {
        if bloco.pagina != pagina {
            return false;
        }
        // Bloco apagado some de vez, área junto: não rouba
        // clique/hover do vizinho que subiu pro lugar dele.
        // Só continua alvo enquanto o próprio editor dele
        // está aberto (apagou o texto digitando, ainda pode
        // digitar de volta sem sair).
        if bloco.apagado() && !(a.selecao == Selecao::Bloco(*i) && a.editando_bloco) {
            return false;
        }
        let desloc = deslocamentos.get(i).copied().unwrap_or(0.0);
        let altura = if bloco.foi_editado() {
            reflow::altura(&bloco.texto, reflow::largura_bloco(bloco), &bloco.formato)
        } else {
            bloco.area.altura
        };
        Retangulo::new(
            bloco.area.x + bloco.deslocamento.0 - 2.0,
            bloco.area.y + bloco.deslocamento.1 + desloc - 2.0,
            reflow::largura_bloco(bloco) + 4.0,
            altura + 4.0,
        )
        .contem(x, y)
    };
    a.estado
        .blocos
        .iter()
        .enumerate()
        .rev()
        .find(|par| par.1.eh_inserido() && contem(par))
        .or_else(|| a.estado.blocos.iter().enumerate().find(|par| contem(par)))
        .map(|(i, _)| i)
}

/// Caixa de texto inserida e vazia não vira fantasma: ao
/// clicar fora dela, ela sai (o desfazer volta pro antes de
/// inserir). Clicar dentro ou na alça mantém, pra digitar ou
/// posicionar antes de digitar. `texto_editor` é o texto
/// ainda no editor (debounce), quando editando.
fn remover_caixa_vazia_fora(
    a: &mut App,
    pagina: usize,
    x: f64,
    y: f64,
    texto_editor: Option<&str>,
) {
    let Selecao::Bloco(i) = a.selecao else { return };
    let Some(bloco) = a.estado.blocos.get(i) else {
        return;
    };
    if !bloco.eh_inserido() {
        return;
    }
    let texto = texto_editor.unwrap_or(&bloco.texto);
    if !texto.trim().is_empty() {
        return;
    }
    let dentro = bloco.pagina == pagina
        && Retangulo::new(
            bloco.area.x + bloco.deslocamento.0 - 2.0,
            bloco.area.y + bloco.deslocamento.1 - 2.0,
            bloco.largura_atual() + 4.0,
            bloco.area.altura + 4.0,
        )
        .contem(x, y);
    if dentro {
        return;
    }
    a.estado.blocos.remove(i);
    a.selecao = Selecao::Nenhuma;
    a.editando_bloco = false;
}

/// Botão direito: seleciona o alvo sem abrir editor e sem
/// marcar/desmarcar caixinha (só seleciona, pro menu e pra
/// lateral), sem perder a edição aberta (quem chama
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
    // Quem chama fez flush: texto da caixa está no modelo.
    remover_caixa_vazia_fora(&mut a, pagina, x, y, None);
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
        .find(|(_, c)| {
            c.pagina == pagina && campo_contem(c, deslocamento_em(&a, pagina, c.area.y), x, y)
        })
        .map(|(i, _)| i);
    let paragrafo = bloco_no_ponto(&a, pagina, x, y);
    let original = a
        .imagens_originais
        .iter()
        .enumerate()
        .rev()
        .find(|(_, o)| {
            let area = o.area.deslocado(0.0, deslocamento_em(&a, pagina, o.area.y));
            o.pagina == pagina
                && !original_ja_mexida(&a, o)
                && area.contem(x, y)
                && !moldura_transparente(
                    o.cobertura_opaca,
                    area,
                    x,
                    y,
                    paragrafo.is_some() || campo.is_some() || caixinha.is_some(),
                )
        })
        .map(|(i, _)| i);
    // Linha já mexida não rouba campo/texto por cima dela.
    let forma = forma_no_ponto(&a, pagina, x, y).filter(|&i| {
        a.estado
            .formas
            .get(i)
            .map(|f| f.original.is_none())
            .unwrap_or(false)
            || (campo.is_none() && paragrafo.is_none())
    });
    let selecao = match alvo_clique(imagem, forma, caixinha, campo, original, paragrafo) {
        AlvoClique::ImagemColocada(i) => Selecao::Imagem(i),
        AlvoClique::Forma(i) => Selecao::Forma(i),
        AlvoClique::Campo(i) => Selecao::Campo(i),
        AlvoClique::Caixinha(i) => Selecao::Caixinha(i),
        AlvoClique::ImagemOriginal(i) => Selecao::ImagemOriginal(i),
        AlvoClique::Paragrafo(i) => Selecao::Bloco(i),
        _ => Selecao::Nenhuma,
    };
    a.selecao = selecao;
    // Clique direito seleciona, não edita: flag de edição
    // velha não pode focar editor de outro alvo.
    a.editando_campo = false;
    a.editando_bloco = false;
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
    // Fecha o texto no modelo antes de trocar de alvo
    // (debounce de 120 ms não pode escrever no bloco novo).
    flush_editor(app, widgets);
    // Texto ainda no editor (debounce de 120 ms): caixa
    // recém-digitada não pode parecer vazia ao clicar fora.
    let texto_editor = if app.borrow().editando_bloco {
        let buffer = widgets.texto.buffer();
        let (inicio, fim) = buffer.bounds();
        Some(buffer.text(&inicio, &fim, false).to_string())
    } else {
        None
    };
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
    // Modo inserir caixa armado: este clique cria a caixa
    // aqui, onde o mouse clicou — nada de centro.
    if a.inserindo_caixa_texto {
        drop(a);
        super::acoes::colocar_caixa_texto(app, widgets, pagina, x, y);
        return;
    }
    if a.inserindo_forma.is_some() {
        drop(a);
        super::acoes::colocar_forma(app, widgets, pagina, x, y);
        return;
    }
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
        && !bloco.apagado()
    {
        let deslocamentos = deslocamentos_blocos(&a);
        let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
        let altura = if bloco.foi_editado() {
            reflow::altura(&bloco.texto, reflow::largura_bloco(bloco), &bloco.formato)
        } else {
            bloco.area.altura
        };
        let alcance = 12.0 / a.zoom.max(0.1);
        let meio_y = bloco.area.y + bloco.deslocamento.1 + desloc + altura / 2.0;
        let perto = ((x - (bloco.area.x + bloco.deslocamento.0 - 2.0)).abs() < alcance
            || (x - (bloco.area.x + bloco.deslocamento.0 + reflow::largura_bloco(bloco) + 2.0))
                .abs()
                < alcance)
            && (y - meio_y).abs() < alcance + 6.0;
        if perto {
            drop(a);
            atualizar(app, widgets);
            return;
        }
    }
    remover_caixa_vazia_fora(&mut a, pagina, x, y, texto_editor.as_deref());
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
    let paragrafo = bloco_no_ponto(&a, pagina, x, y);
    let imagem_original = a
        .imagens_originais
        .iter()
        .enumerate()
        .rev()
        .find(|(_, original)| {
            let area = original
                .area
                .deslocado(0.0, deslocamento_em(&a, pagina, original.area.y));
            original.pagina == pagina
                && !original_ja_mexida(&a, original)
                && area.contem(x, y)
                && !moldura_transparente(
                    original.cobertura_opaca,
                    area,
                    x,
                    y,
                    paragrafo.is_some() || campo.is_some() || caixinha.is_some(),
                )
        })
        .map(|(i, _)| i);

    // Linha já mexida não rouba caixinha/campo/texto.
    let forma = forma_no_ponto(&a, pagina, x, y).filter(|&i| {
        a.estado
            .formas
            .get(i)
            .map(|f| f.original.is_none())
            .unwrap_or(false)
            || (caixinha.is_none() && campo.is_none() && paragrafo.is_none())
    });
    match alvo_clique(
        imagem_colocada,
        forma,
        caixinha,
        campo,
        imagem_original,
        paragrafo,
    ) {
        AlvoClique::ImagemColocada(i) => {
            a.editando_bloco = false;
            a.selecao = Selecao::Imagem(i);
            drop(a);
            atualizar(app, widgets);
        }
        AlvoClique::Forma(i) => {
            if !pode_modificar {
                sem_permissao!();
            }
            a.editando_bloco = false;
            a.selecao = Selecao::Forma(i);
            drop(a);
            atualizar(app, widgets);
        }
        AlvoClique::Caixinha(i) => {
            // Caixinha: X num clique e fica selecionada —
            // digitar número troca o X pelo número (atividade
            // de ordenar pede 1 a 6 dentro dos parênteses).
            if !pode_preencher {
                sem_permissao!();
            }
            if a.estado.caixinhas[i].texto.is_empty() {
                a.registrar();
                a.estado.caixinhas[i].marcada = !a.estado.caixinhas[i].marcada;
                // Marcar "()" apertado confirma o padrão:
                // fica aprendido pros próximos arquivos.
                if a.estado.caixinhas[i].marcada && a.estado.caixinhas[i].largura_vao > 0.0 {
                    let mut padroes = bigpdfeditor::memoria_padroes::MemoriaPadroes::carregar();
                    padroes.registrar(bigpdfeditor::memoria_padroes::Padrao::CaixinhaApertada);
                }
            }
            a.selecao = Selecao::Caixinha(i);
            drop(a);
            // Foco na folha pra digitar o número em seguida.
            widgets.area.grab_focus();
            atualizar(app, widgets);
        }
        AlvoClique::Campo(i) => {
            if !pode_preencher {
                sem_permissao!();
            }
            // 2x entra digitando; já digitando, clicar em
            // qualquer lugar do campo mantém e põe o cursor
            // onde clicou (não sai da edição).
            let ja_editando = a.selecao == Selecao::Campo(i) && a.editando_campo;
            a.editando_bloco = false;
            a.selecao = Selecao::Campo(i);
            a.editando_campo = n_press >= 2 || ja_editando;
            let editando = a.editando_campo;
            drop(a);
            atualizar(app, widgets);
            if editando {
                focar_selecao(app, widgets);
                cursor_no_clique(app, widgets, x_tela, y_tela);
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
            let ja_editando = a.selecao == Selecao::Bloco(i) && a.editando_bloco;
            a.selecao = Selecao::Bloco(i);
            a.editando_bloco = n_press >= 2 || ja_editando;
            a.editando_campo = false;
            let editando = a.editando_bloco;
            drop(a);
            atualizar(app, widgets);
            if editando {
                focar_selecao(app, widgets);
                cursor_no_clique(app, widgets, x_tela, y_tela);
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

/// Encaixe leve da borda arrastada na borda da página, sem
/// ímã: perto da borda (dentro da tolerância, poucos px de
/// tela) a borda encosta nela e a guia acende; passou da
/// tolerância, solta e a alça volta a seguir o cursor —
/// inclusive pra fora da página, sem zona morta ao voltar
/// (o clamp antigo prendia a borda na página enquanto o
/// cursor andava sozinho, e desfazer o caminho não mexia
/// nada até o cursor reentrar: "parece um ímã, o cursor
/// não respeita", Elton). Lado oposto nunca anda. Devolve
/// a área e as guias (x, y) do encaixe. Pura e testável.
pub(super) fn encaixar_borda_pagina(
    nova: Retangulo,
    inicial: Retangulo,
    alca: (i8, i8),
    pagina: (f64, f64),
    tolerancia: f64,
) -> (Retangulo, Option<f64>, Option<f64>) {
    let (mut x, mut y) = (nova.x, nova.y);
    let (mut largura, mut altura) = (nova.largura, nova.altura);
    let mut guia_x = None;
    match alca.0 {
        -1 if x.abs() <= tolerancia => {
            // Direita parada; esquerda encosta no 0.
            largura = (inicial.direita()).max(16.0);
            x = inicial.direita() - largura;
            guia_x = Some(0.0);
        }
        1 if (nova.direita() - pagina.0).abs() <= tolerancia => {
            largura = (pagina.0 - x).max(16.0);
            guia_x = Some(pagina.0);
        }
        _ => {}
    }
    let mut guia_y = None;
    match alca.1 {
        -1 if y.abs() <= tolerancia => {
            // Baixo parado; topo encosta no 0.
            altura = (inicial.baixo()).max(8.0);
            y = inicial.baixo() - altura;
            guia_y = Some(0.0);
        }
        1 if (nova.baixo() - pagina.1).abs() <= tolerancia => {
            altura = (pagina.1 - y).max(8.0);
            guia_y = Some(pagina.1);
        }
        _ => {}
    }
    (Retangulo::new(x, y, largura, altura), guia_x, guia_y)
}

/// Redimensionar nunca ultrapassa a folha: a borda que anda
/// para na borda da página, a oposta fica onde estava.
/// Canto encolhe os dois eixos juntos (proporção não quebra
/// encostando num lado só).
pub(super) fn prender_na_pagina(
    nova: Retangulo,
    inicial: Retangulo,
    alca: (i8, i8),
    pagina: (f64, f64),
) -> Retangulo {
    let (mut x, mut y) = (nova.x, nova.y);
    let (mut largura, mut altura) = (nova.largura, nova.altura);
    let disp_largura = if alca.0 == -1 {
        inicial.direita()
    } else {
        pagina.0 - inicial.x
    }
    .max(16.0);
    let disp_altura = if alca.1 == -1 {
        inicial.baixo()
    } else {
        pagina.1 - inicial.y
    }
    .max(8.0);
    if alca.0 != 0 && alca.1 != 0 && (largura > disp_largura || altura > disp_altura) {
        let escala = (disp_largura / largura).min(disp_altura / altura).min(1.0);
        largura = (largura * escala).max(16.0).min(disp_largura);
        altura = (altura * escala).max(8.0).min(disp_altura);
    } else {
        if alca.0 != 0 {
            largura = largura.min(disp_largura);
        }
        if alca.1 != 0 {
            altura = altura.min(disp_altura);
        }
    }
    if alca.0 == -1 {
        x = inicial.direita() - largura;
    }
    if alca.1 == -1 {
        y = inicial.baixo() - altura;
    }
    Retangulo::new(x.max(0.0), y.max(0.0), largura, altura)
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

/// Ponteiro do hover, na prioridade do que o clique faz:
/// alça redimensiona (seta dupla), campo/texto só vira
/// I-beam enquanto está editando, imagem/forma/linha move
/// (mão), caixinha marca (pointer), campo/texto apenas
/// selecionado move (mão) e o resto volta ao normal.
/// Pura e testável.
fn cursor_hover(
    alca: Option<&'static str>,
    movel: bool,
    caixinha: bool,
    editando: bool,
    selecionado_movel: bool,
) -> Option<&'static str> {
    if alca.is_some() {
        alca
    } else if editando {
        Some("text")
    } else if movel {
        Some("grab")
    } else if caixinha {
        Some("pointer")
    } else if selecionado_movel {
        Some("grab")
    } else {
        None
    }
}

/// Hover da folha: mesmo alvo do clique, sem selecionar.
/// Só muda (e redesenha) quando o alvo troca — sem piscar.
/// O ponteiro acompanha o estado: texto/campo só vira
/// I-beam editando; selecionado sem editar vira mão de
/// mover; sem selecionar fica normal. Alça vira seta
/// dupla e branco volta à seta normal.
pub(super) fn atualizar_hover(app: &Compartilhado, widgets: &Tela, x_tela: f64, y_tela: f64) {
    let mut a = app.borrow_mut();
    if a.documento.is_none() || a.arrasto.is_some() {
        return;
    }
    // Armado pra inserir caixa: seta vira cursor de texto e
    // fica, sem demarcação de hover por baixo.
    if a.inserindo_caixa_texto || a.inserindo_forma.is_some() {
        let cursor = if a.inserindo_caixa_texto {
            "text"
        } else {
            "crosshair"
        };
        a.hover = None;
        drop(a);
        widgets.area.set_cursor_from_name(Some(cursor));
        return;
    }
    // Espaço segurado: arrastar rola a folha, mãozinha.
    if a.espaco {
        drop(a);
        widgets.area.set_cursor_from_name(Some("grab"));
        return;
    }
    let (pagina, x, y) = para_pdf(&a, x_tela, y_tela);
    let alcance = 12.0 / a.zoom.max(0.1);
    // Alças de redimensionar/cortar do elemento selecionado
    // (imagem, forma/linha convertida): seta dupla na
    // direção; dentro dele, mão de mover.
    let area_selecionada = match a.selecao {
        Selecao::Imagem(i) => a
            .estado
            .imagens
            .get(i)
            .and_then(|img| (img.pagina == pagina).then(|| a.cortando.unwrap_or(img.area))),
        Selecao::ImagemOriginal(i) => a
            .imagens_originais
            .get(i)
            .and_then(|o| (o.pagina == pagina).then_some(o.area)),
        Selecao::Forma(i) => a
            .estado
            .formas
            .get(i)
            .and_then(|f| (f.pagina == pagina && !f.apagada).then_some(f.area)),
        _ => None,
    };
    if let Some(area) = area_selecionada {
        let na_tela = area.deslocado(0.0, deslocamento_em(&a, pagina, area.y));
        if na_tela.expandido(alcance).contem(x, y) {
            let (dir_x, dir_y) = direcao_alca(na_tela, x, y, alcance);
            let cursor = cursor_hover(
                cursor_alca(dir_x as i32, dir_y as i32),
                true,
                false,
                false,
                false,
            );
            drop(a);
            widgets.area.set_cursor_from_name(cursor);
            return;
        }
    }
    // Alças de largura do bloco selecionado: seta dupla
    // horizontal no meio das laterais (mesmo alvo do arrasto).
    if let Selecao::Bloco(i) = a.selecao
        && !a.editando_bloco
        && let Some(bloco) = a.estado.blocos.get(i)
        && bloco.pagina == pagina
        && !bloco.apagado()
    {
        let desloc = deslocamentos_blocos(&a).get(&i).copied().unwrap_or(0.0);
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
        let na_lateral =
            (x - (area.x - 2.0)).abs() < alcance || (x - (area.direita() + 2.0)).abs() < alcance;
        if na_lateral && (y - (area.y + altura / 2.0)).abs() < alcance + 6.0 {
            drop(a);
            widgets.area.set_cursor_from_name(Some("ew-resize"));
            return;
        }
    }
    if a.mostrar_margens {
        let tamanho = a.tamanhos.get(pagina).copied().unwrap_or((595.0, 842.0));
        let nova = margem_sob_cursor(a.estado.margens, tamanho, x, y, 5.0 / a.zoom.max(0.1));
        let mudou_margem = nova != a.margem_hover;
        a.margem_hover = nova;
        if let Some(qual) = nova {
            let cursor = if qual <= 1 { "ns-resize" } else { "ew-resize" };
            drop(a);
            widgets.area.set_cursor_from_name(Some(cursor));
            if mudou_margem {
                widgets.area.queue_draw();
            }
            return;
        }
        if mudou_margem {
            widgets.area.queue_draw();
        }
    }
    // Alvos na prioridade do clique: imagem por cima de
    // texto/campo move (mão), forma inserida também;
    // linha do documento só depois de campo/caixinha/texto.
    let imagem_sob = a.estado.imagens.iter().any(|imagem| {
        imagem.pagina == pagina
            && !imagem.apagada
            && imagem
                .area
                .deslocado(0.0, deslocamento_em(&a, pagina, imagem.area.y))
                .contem(x, y)
    }) || a.imagens_originais.iter().any(|original| {
        original.pagina == pagina
            && !original_ja_mexida(&a, original)
            && original
                .area
                .deslocado(0.0, deslocamento_em(&a, pagina, original.area.y))
                .contem(x, y)
    });
    // Só forma inserida ou linha já mexida; linha intacta
    // do documento não muda o ponteiro nem demarca.
    let forma_sob = forma_no_ponto(&a, pagina, x, y);
    let forma_inserida_sob = forma_sob
        .and_then(|i| a.estado.formas.get(i))
        .map(|f| f.original.is_none())
        .unwrap_or(false);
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
    let paragrafo = bloco_no_ponto(&a, pagina, x, y).map(|i| (2u8, i));
    let alvo_texto = campo.is_some() || paragrafo.is_some();
    // I-beam só no alvo que já está editando. O mesmo alvo
    // apenas selecionado (1 clique) move: mão. Campo/texto
    // sem selecionar mantém o ponteiro normal.
    let editando_sob = !imagem_sob
        && !forma_inserida_sob
        && caixinha.is_none()
        && (campo
            .map(|(_, i)| a.selecao == Selecao::Campo(i) && a.editando_campo)
            .unwrap_or(false)
            || paragrafo
                .map(|(_, i)| a.selecao == Selecao::Bloco(i) && a.editando_bloco)
                .unwrap_or(false));
    let selecionado_movel_sob = !editando_sob
        && (campo
            .map(|(_, i)| a.selecao == Selecao::Campo(i))
            .unwrap_or(false)
            || paragrafo
                .map(|(_, i)| a.selecao == Selecao::Bloco(i))
                .unwrap_or(false));
    // Linha já mexida e retângulo de seleção movem: mão,
    // sem roubar campo/texto por cima. Linha intacta não.
    let linha_sob = forma_sob.is_some();
    let selecao_sob = a
        .selecao_area
        .as_ref()
        .map(|sel| sel.pagina == pagina && sel.retangulo.contem(x, y) && !sel.vazia())
        .unwrap_or(false);
    let cursor = cursor_hover(
        None,
        imagem_sob
            || forma_inserida_sob
            || (!alvo_texto && caixinha.is_none() && (linha_sob || selecao_sob)),
        caixinha.is_some(),
        editando_sob,
        selecionado_movel_sob,
    );
    // Demarcação de hover só onde o clique edita/marca:
    // imagem/forma por cima não demarca o texto de baixo.
    let novo = if imagem_sob || forma_inserida_sob {
        None
    } else {
        caixinha.or(campo).or(paragrafo)
    };
    let mudou = novo != a.hover;
    a.hover = novo;
    drop(a);
    widgets.area.set_cursor_from_name(cursor);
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
    focar_selecao_rolando(app, widgets);
}
