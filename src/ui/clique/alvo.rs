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

/// Decisão pura do alvo, na prioridade do clique: imagem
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
/// (decisão de produto). Fora do texto, a imagem seleciona.
pub(super) fn imagem_sob_texto(
    a: &App,
    original: &ImagemOriginal,
    paragrafo: Option<usize>,
) -> bool {
    let Some(bloco) = paragrafo.and_then(|i| a.estado.blocos.get(i)) else {
        return false;
    };
    if original.ordem_desenho <= bloco.ordem_desenho {
        return true;
    }
    // Fundo grande (pauta/folha decorada cobrindo metade da
    // página ou mais): texto manda sobre o fundo mesmo se o
    // fundo foi desenhado depois no fluxo — senão a página
    // inteira vira imagem e o texto morre (relato registrado:
    // "só imagem pega, texto morto"). Foto comum sobre texto
    // continua mandando pela ordem de desenho.
    let tamanho_pagina = a
        .tamanhos
        .get(original.pagina)
        .copied()
        .unwrap_or((0.0, 0.0));
    imagem_eh_fundo(original.area, tamanho_pagina)
}

/// Fundo da folha: cobre metade da página ou atravessa a
/// folha na largura (faixa de pauta dos Poemas: 1058pt de
/// largura, 133 de altura, desenhada depois do verso no
/// fluxo — clicar no verso pegava a pauta). Texto sobre
/// fundo manda no clique; fora do texto, o fundo continua
/// selecionável.
pub(super) fn imagem_eh_fundo(area: Retangulo, tamanho_pagina: (f64, f64)) -> bool {
    let (largura_pagina, altura_pagina) = tamanho_pagina;
    largura_pagina > 0.0
        && altura_pagina > 0.0
        && (area.area() >= 0.5 * largura_pagina * altura_pagina
            || area.largura >= 0.9 * largura_pagina)
}

/// Todos os candidatos sob o ponto, resolvidos num lugar só:
/// clique, clique direito, hover e arrasto usam a MESMA
/// geometria e os MESMOS filtros (imagem sob texto, moldura
/// transparente, linha mexida). Antes cada caminho tinha a
/// sua cópia e divergiam — hover dizia imagem onde o clique
/// pegava texto, e vice-versa.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct AlvosPonto {
    pub imagem_colocada: Option<usize>,
    pub forma: Option<usize>,
    pub caixinha: Option<usize>,
    pub campo: Option<usize>,
    pub imagem_original: Option<usize>,
    pub paragrafo: Option<usize>,
}

impl AlvosPonto {
    pub fn alvo(&self) -> AlvoClique {
        alvo_clique(
            self.imagem_colocada,
            self.forma,
            self.caixinha,
            self.campo,
            self.imagem_original,
            self.paragrafo,
        )
    }
    /// Imagem que de fato manda no ponto (já filtrada contra
    /// texto/fundo): hover e arrasto usam isto, não qualquer
    /// imagem geométrica sob o cursor.
    pub fn imagem_mandando(&self) -> bool {
        self.imagem_colocada.is_some() || self.imagem_original.is_some()
    }
}

pub(super) fn resolver_alvos(a: &App, pagina: usize, x: f64, y: f64) -> AlvosPonto {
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
                    .deslocado(0.0, deslocamento_em(a, pagina, imagem.area.y))
                    .contem(x, y)
        })
        .map(|(i, _)| i);
    let caixinha = a
        .estado
        .caixinhas
        .iter()
        .enumerate()
        .find(|(_, caixa)| {
            caixa.pagina == pagina
                && caixa
                    .area
                    .deslocado(0.0, deslocamento_em(a, pagina, caixa.area.y))
                    .expandido(8.0)
                    .contem(x, y)
        })
        .map(|(i, _)| i);
    let campo = a
        .estado
        .campos
        .iter()
        .enumerate()
        .find(|(_, campo)| {
            campo.pagina == pagina
                && campo_contem(campo, deslocamento_em(a, pagina, campo.area.y), x, y)
        })
        .map(|(i, _)| i);
    let paragrafo = bloco_no_ponto(a, pagina, x, y);
    let imagem_original = a
        .imagens_originais
        .iter()
        .enumerate()
        .rev()
        .find(|(_, original)| {
            let area = original
                .area
                .deslocado(0.0, deslocamento_em(a, pagina, original.area.y));
            original.pagina == pagina
                && !original_ja_mexida(a, original)
                && area.contem(x, y)
                && !moldura_transparente(
                    original.cobertura_opaca,
                    area,
                    x,
                    y,
                    paragrafo.is_some() || campo.is_some() || caixinha.is_some(),
                )
                && !imagem_sob_texto(a, original, paragrafo)
        })
        .map(|(i, _)| i);
    // Linha já mexida não rouba caixinha/campo/texto.
    let forma = forma_no_ponto(a, pagina, x, y).filter(|&i| {
        a.estado
            .formas
            .get(i)
            .map(|f| f.original.is_none())
            .unwrap_or(false)
            || (caixinha.is_none() && campo.is_none() && paragrafo.is_none())
    });
    // Duas mesas: cada uma só enxerga os alvos dela, no
    // clique, no hover, no arrasto e no clique direito —
    // tudo passa por este resolver. Imagem colocada
    // (assinatura/inserida) mexe nas duas.
    match a.mesa {
        Mesa::Preencher => AlvosPonto {
            imagem_colocada,
            forma: None,
            caixinha,
            campo,
            imagem_original: None,
            paragrafo: None,
        },
        Mesa::Editar => AlvosPonto {
            imagem_colocada,
            forma,
            caixinha: None,
            campo: None,
            imagem_original,
            paragrafo,
        },
    }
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

/// Alça de largura do bloco selecionado sob o ponto:
/// perto da lateral E fora do terço central. Alcance largo
/// (12px) em bloco estreito (uma letra só) comia o bloco
/// inteiro: dois cliques no centro caíam na alça e a
/// edição nunca abria. Centro é do texto (editar/mover);
/// borda é da alça. Devolve -1 esquerda, 1 direita, 0 nada.
pub(super) fn alca_largura_bloco(area: Retangulo, x: f64, y: f64, alcance: f64) -> i8 {
    let meio_y = area.y + area.altura / 2.0;
    // Tolerância vertical em px de tela (`alcance` já é
    // 12px/zoom): o `+ 6.0` em pt de antes virava 36px no
    // zoom 4 e a alça roubava o clique do vizinho de
    // cima/baixo. Teto de 18px, sem passar muito da altura
    // do bloco baixo (alça desenhada é pequena nele) e com
    // piso de 9px pra continuar pegável no zoom baixo.
    let tolerancia_y = (alcance * 1.5).min((area.altura / 2.0 + alcance / 3.0).max(alcance * 0.75));
    if (y - meio_y).abs() >= tolerancia_y {
        return 0;
    }
    let esquerda = area.x - 2.0;
    let direita = area.direita() + 2.0;
    let terco = (direita - esquerda) / 3.0;
    if (x - esquerda).abs() < alcance && x < esquerda + terco {
        -1
    } else if (x - direita).abs() < alcance && x > direita - terco {
        1
    } else {
        0
    }
}

/// Clique na alça do elemento selecionado: a alça fica
/// metade fora da área, então sem isto o clique caía no
/// branco e cancelava a seleção (e o arrasto nem
/// começava). Bloco entra pela alça de largura dele —
/// botão direito nela mantinha a seleção da imagem/forma,
/// mas no bloco caía no branco e desselecionava.
pub(super) fn sobre_alca_selecionada(a: &App, pagina: usize, x: f64, y: f64) -> bool {
    if let Selecao::Bloco(i) = a.selecao
        && !a.editando_bloco
        && let Some(bloco) = a.estado.blocos.get(i)
        && bloco.pagina == pagina
        && !bloco.apagado()
    {
        let desloc = deslocamentos_blocos(a).get(&i).copied().unwrap_or(0.0);
        let area = reflow::area_bloco(bloco).deslocado(0.0, desloc);
        return alca_largura_bloco(area, x, y, 12.0 / a.zoom.max(0.1)) != 0;
    }
    let (area, pagina_imagem) = match a.selecao {
        Selecao::Imagem(i) => match a.estado.imagens.get(i) {
            Some(img) => (a.area_corte(i).unwrap_or(img.area), img.pagina),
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

/// Direção da alça sob o ponto. A pegada de cada eixo é
/// no máximo um terço do eixo: o terço central sempre
/// move, nunca redimensiona — igual à alça de largura do
/// bloco. A guarda antiga era fixa em pt (eixo < 16pt não
/// redimensionava): no zoom 4 um elemento de 15pt (60px na
/// tela) tinha alça desenhada morta, e no zoom 0,3 um de
/// 30pt (9px na tela, alcance de 40pt) era alça inteira,
/// sem centro pra mover. Com o terço, eixo fino
/// redimensiona só na borda e o meio move, em qualquer
/// zoom. Hover, arrasto e clique usam esta mesma conta.
pub(in super::super) fn direcao_alca(area: Retangulo, x: f64, y: f64, alcance: f64) -> (i8, i8) {
    let alcance_x = alcance.min(area.largura / 3.0);
    let alcance_y = alcance.min(area.altura / 3.0);
    let dir_x = if (x - area.x).abs() < alcance_x {
        -1
    } else if (x - area.direita()).abs() < alcance_x {
        1
    } else {
        0
    };
    let dir_y = if (y - area.y).abs() < alcance_y {
        -1
    } else if (y - area.baixo()).abs() < alcance_y {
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
        // Mesma área da moldura nos três estados.
        let area = reflow::area_bloco(bloco).deslocado(0.0, desloc);
        Retangulo::new(
            area.x - 2.0,
            area.y - 2.0,
            area.largura + 4.0,
            area.altura + 4.0,
        )
        .contem(x, y)
    };
    // Reserva: tinta acima da área detectada (caligrafia com
    // ascendente alto: o topo da letra fica ~0,7 tamanho
    // acima da área) também pega o bloco — mas só se nenhum
    // bloco contém o ponto na área exata, pra vizinho não
    // roubar clique.
    let contem_expandido = |(i, bloco): &(usize, &Bloco)| {
        if bloco.pagina != pagina
            || (bloco.apagado() && !(a.selecao == Selecao::Bloco(*i) && a.editando_bloco))
        {
            return false;
        }
        let desloc = deslocamentos.get(i).copied().unwrap_or(0.0);
        let area = reflow::area_bloco(bloco).deslocado(0.0, desloc);
        let folga_topo = (bloco.formato.tamanho * 0.75).max(2.0);
        let folga_pe = (bloco.formato.tamanho * 0.35).max(2.0);
        // Folga à direita: clicar logo depois da última
        // letra pega o bloco e o cursor cai no fim.
        Retangulo::new(
            area.x - 2.0,
            area.y - folga_topo,
            area.largura + 4.0 + bloco.formato.tamanho * 0.6,
            area.altura + folga_topo + folga_pe,
        )
        .contem(x, y)
    };
    a.estado
        .blocos
        .iter()
        .enumerate()
        .rev()
        .find(|par| par.1.eh_inserido() && contem(par))
        // Entre blocos do documento sobrepostos (pedaço
        // homogêneo dentro da caixa do vizinho), a menor
        // caixa é a tinta que o clique acertou.
        .or_else(|| {
            a.estado
                .blocos
                .iter()
                .enumerate()
                .filter(|par| contem(par))
                .min_by(|x, y| {
                    reflow::area_bloco(x.1)
                        .area()
                        .total_cmp(&reflow::area_bloco(y.1).area())
                })
        })
        .or_else(|| {
            a.estado
                .blocos
                .iter()
                .enumerate()
                .rev()
                .find(|par| contem_expandido(par))
        })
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
    // Cortando, clique direito não troca a seleção: o
    // corte é da imagem guardada e sair dele é confirmar
    // ou cancelar (Enter/Esc/botões). Trocar aqui fazia o
    // confirmar cair na imagem errada.
    if a.cortando.is_some() {
        let selecao = a.selecao;
        drop(a);
        atualizar(app, widgets);
        return selecao;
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
    let alvos = resolver_alvos(&a, pagina, x, y);
    let selecao = match alvos.alvo() {
        AlvoClique::ImagemColocada(i) => Selecao::Imagem(i),
        AlvoClique::Forma(i) => Selecao::Forma(i),
        AlvoClique::Campo(i) => Selecao::Campo(i),
        AlvoClique::Caixinha(i) => Selecao::Caixinha(i),
        AlvoClique::ImagemOriginal(i) => Selecao::ImagemOriginal(i),
        AlvoClique::Paragrafo(i) => Selecao::Bloco(i),
        _ => Selecao::Nenhuma,
    };
    // Clique direito seleciona, não edita — e a seleção
    // única nova mata a seleção de área velha.
    a.selecionar_unico(selecao);
    drop(a);
    atualizar(app, widgets);
    selecao
}

#[cfg(test)]
mod tests {
    use super::{AlvosPonto, alca_largura_bloco, direcao_alca, imagem_eh_fundo};
    use bigpdfeditor::modelo::Retangulo;

    #[test]
    fn pauta_e_fundo_grande_sao_fundo() {
        // Faixa de pauta dos Poemas atravessando a folha.
        assert!(imagem_eh_fundo(
            Retangulo::new(0.0, 317.0, 1058.0, 133.0),
            (1058.0, 1687.0)
        ));
        // Fundo de página inteira.
        assert!(imagem_eh_fundo(
            Retangulo::new(0.0, 0.0, 1058.0, 1687.0),
            (1058.0, 1687.0)
        ));
        // Foto comum sobre texto não é fundo: ordem manda.
        assert!(!imagem_eh_fundo(
            Retangulo::new(100.0, 100.0, 300.0, 400.0),
            (595.0, 842.0)
        ));
    }

    #[test]
    fn centro_de_bloco_estreito_nao_e_alca() {
        // Bloco de uma letra (18px) com alcance de 12px:
        // centro é do texto (dois cliques editam), borda é
        // da alça.
        let area = Retangulo::new(100.0, 100.0, 18.0, 16.0);
        assert_eq!(alca_largura_bloco(area, 109.0, 108.0, 12.0), 0);
        assert_eq!(alca_largura_bloco(area, 99.0, 108.0, 12.0), -1);
        assert_eq!(alca_largura_bloco(area, 119.0, 108.0, 12.0), 1);
        // Longe na vertical não é alça.
        assert_eq!(alca_largura_bloco(area, 99.0, 140.0, 12.0), 0);
    }

    #[test]
    fn centro_de_elemento_pequeno_move_em_qualquer_zoom() {
        // Zoom 0,3: alcance de 40pt num elemento de 30pt
        // (9px na tela) — antes era alça inteira e o centro
        // redimensionava em vez de mover.
        let area = Retangulo::new(100.0, 100.0, 30.0, 30.0);
        assert_eq!(direcao_alca(area, 115.0, 115.0, 40.0), (0, 0));
        assert_eq!(direcao_alca(area, 102.0, 115.0, 40.0), (-1, 0));
        assert_eq!(direcao_alca(area, 128.0, 128.0, 40.0), (1, 1));
        // Zoom 4: alcance de 3pt num elemento de 15pt
        // (60px na tela) — antes a guarda fixa de 16pt
        // matava a alça desenhada.
        let area = Retangulo::new(100.0, 100.0, 15.0, 15.0);
        assert_eq!(direcao_alca(area, 101.0, 107.0, 3.0), (-1, 0));
        assert_eq!(direcao_alca(area, 107.0, 107.0, 3.0), (0, 0));
        // Eixo fino (linha deitada, 8pt de altura): meio
        // move, borda de cima/baixo redimensiona.
        let linha = Retangulo::new(100.0, 100.0, 200.0, 8.0);
        assert_eq!(direcao_alca(linha, 200.0, 104.0, 12.0), (0, 0));
        assert_eq!(direcao_alca(linha, 200.0, 101.0, 12.0), (0, -1));
        assert_eq!(direcao_alca(linha, 200.0, 107.0, 12.0), (0, 1));
    }

    #[test]
    fn alca_do_bloco_nao_rouba_vizinho_no_zoom_alto() {
        // Bloco baixo (14pt) no zoom 4: alcance 3pt. A
        // tolerância vertical antiga (alcance + 6pt) pegava
        // 36px acima/abaixo do meio; agora são 18px no
        // máximo e, em bloco baixo, pouco além da caixa.
        let area = Retangulo::new(100.0, 100.0, 210.0, 14.0);
        // Meio da lateral: alça.
        assert_eq!(alca_largura_bloco(area, 98.0, 107.0, 3.0), -1);
        // 5pt acima do meio (20px na tela), já fora da
        // caixa: não é alça, é o vizinho de cima.
        assert_eq!(alca_largura_bloco(area, 98.0, 102.0, 3.0), 0);
        // Zoom 0,3 (alcance 40pt): piso de 9px de tela
        // (30pt) mantém a alça pegável sem virar faixa
        // vertical gigante em volta do bloco baixo.
        assert_eq!(alca_largura_bloco(area, 98.0, 130.0, 40.0), -1);
        assert_eq!(alca_largura_bloco(area, 98.0, 140.0, 40.0), 0);
    }

    #[test]
    fn texto_sobre_fundo_pega_o_clique() {
        // Resolver já filtrou a pauta: só o parágrafo resta.
        let alvos = AlvosPonto {
            paragrafo: Some(3),
            ..Default::default()
        };
        assert_eq!(alvos.alvo(), super::AlvoClique::Paragrafo(3));
        assert!(!alvos.imagem_mandando());
    }
}
