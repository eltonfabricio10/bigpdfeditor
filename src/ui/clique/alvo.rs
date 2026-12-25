//! Parte de `clique.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

/// O que o clique acertou. Preencher e reescrever não se
/// misturam: campo abre preencher, parágrafo abre reescrever,
/// branco não abre nada.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum AlvoClique {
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
pub(super) fn alvo_clique(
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

/// Imagem original desenhada ANTES do parágrafo sob o ponto
/// (pauta, fundo): quem está por cima é o texto, ele pega o
/// clique. Foto desenhada depois do texto continua mandando
/// (decisão do Elton). Fora do texto, a imagem seleciona.
pub(super) fn imagem_sob_texto(
    a: &App,
    original: &ImagemOriginal,
    paragrafo: Option<usize>,
) -> bool {
    paragrafo
        .and_then(|i| a.estado.blocos.get(i))
        .is_some_and(|bloco| original.ordem_desenho <= bloco.ordem_desenho)
}

/// Moldura decorativa transparente (cobertura opaca baixa)
/// sobre texto/campo/caixinha não rouba o clique do que está
/// dentro dela — clicar na borda dela ainda seleciona a
/// imagem. Foto opaca sobre texto continua mandando.
pub(super) fn moldura_transparente(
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
pub(in super::super) fn selecionar_caminho(a: &mut App, indice: usize) -> Option<usize> {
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
pub(in super::super) fn original_ja_mexida(a: &App, original: &ImagemOriginal) -> bool {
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
pub(in super::super) fn campo_contem(campo: &Campo, desloc: f64, x: f64, y: f64) -> bool {
    if campo.apagado {
        return false;
    }
    let area = campo.area.deslocado(0.0, desloc);
    let folga = Retangulo::new(area.x - 48.0, area.y, area.largura + 48.0, area.altura);
    folga.contem(x, y) || campo.area_texto().deslocado(0.0, desloc).contem(x, y)
}

/// Ponto sobre uma alça da área (canto/lado), incluindo a
/// metade da alça que fica fora da imagem. Pura e testável.
pub(super) fn sobre_alca(area: Retangulo, alcance: f64, x: f64, y: f64) -> bool {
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
pub(super) fn sobre_alca_selecionada(a: &App, pagina: usize, x: f64, y: f64) -> bool {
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
pub(in super::super) fn direcao_alca(area: Retangulo, x: f64, y: f64, alcance: f64) -> (i8, i8) {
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
pub(super) fn forma_no_ponto(a: &App, pagina: usize, x: f64, y: f64) -> Option<usize> {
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
pub(super) fn bloco_no_ponto(a: &App, pagina: usize, x: f64, y: f64) -> Option<usize> {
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
pub(super) fn remover_caixa_vazia_fora(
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
pub(in super::super) fn selecionar_alvo(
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
                && !imagem_sob_texto(&a, o, paragrafo)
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
