//! Parte de `clique.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

/// Nova área ao arrastar uma alça: cada alça obedece só a
/// direção dela — topo/baixo só altura, esquerda/direita só
/// largura, canto os dois eixos. "Manter proporção" vale só
/// no canto; na alça de lado ele não pode mexer no outro
/// eixo (regra do Elton: alça do topo só vai pro topo, sem
/// mexer nas laterais). Lado oposto fica parado. Pura e
/// testável.
pub(in super::super) fn redimensionar_area(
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
pub(in super::super) fn encaixar_borda_pagina(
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
pub(in super::super) fn prender_na_pagina(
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

pub(in super::super) fn cursor_alca(dir_x: i32, dir_y: i32) -> Option<&'static str> {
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
pub(super) fn cursor_hover(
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
pub(in super::super) fn atualizar_hover(
    app: &Compartilhado,
    widgets: &Tela,
    x_tela: f64,
    y_tela: f64,
) {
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

pub(in super::super) fn proximo_campo(app: &Compartilhado, widgets: &Tela, voltar: bool) {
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
            super::super::janela::detectar_pagina_em(app, Some(widgets), vizinha, false);
        }
    }
    let mut a = app.borrow_mut();
    // Ordem: página, depois a ordem de Tab da detecção dentro
    // dela (coluna esquerda inteira, depois a direita).
    let mut indices: Vec<usize> = (0..a.estado.campos.len())
        .filter(|&i| !a.estado.campos[i].apagado)
        .collect();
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
