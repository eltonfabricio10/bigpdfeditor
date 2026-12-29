//! Parte de `clique.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

/// Nova área ao arrastar uma alça: cada alça obedece só a
/// direção dela — topo/baixo só altura, esquerda/direita só
/// largura, canto os dois eixos. Com "Manter proporção"
/// marcado, qualquer alça mantém a proporção (o outro eixo
/// acompanha, centrado): marcado e distorcendo na alça de
/// lado foi o defeito do vídeo registrado. Desmarcado, vale
/// só o eixo da alça. Lado oposto fica parado. Pura e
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
    // Mínimo sem pulo: elemento já menor que o mínimo de
    // conforto (16x8) não cresce sozinho ao pegar a alça —
    // o piso acompanha o tamanho inicial (metade dele, com
    // chão absoluto pra nunca inverter/zerar). O piso fixo
    // empurrava a borda pra fora da página e o encaixe
    // leve nem acendia a guia.
    let piso_largura = (inicial.largura / 2.0).clamp(4.0, 16.0);
    let piso_altura = (inicial.altura / 2.0).clamp(2.0, 8.0);
    if dir_x == 1 {
        largura = (inicial.largura + dx).max(piso_largura);
    } else if dir_x == -1 {
        largura = (inicial.largura - dx).max(piso_largura);
        x = inicial.direita() - largura;
    }
    if dir_y == 1 {
        altura = (inicial.altura + dy).max(piso_altura);
    } else if dir_y == -1 {
        altura = (inicial.altura - dy).max(piso_altura);
        y = inicial.baixo() - altura;
    }
    if manter_proporcao && dir_x != 0 && dir_y == 0 && inicial.altura > 0.0 {
        // Alça de lado com proporção: altura acompanha a
        // largura, centrada na vertical, lado oposto parado.
        let proporcao = inicial.largura / inicial.altura;
        altura = (largura / proporcao).max(piso_altura);
        y = inicial.y + (inicial.altura - altura) / 2.0;
    }
    if manter_proporcao && dir_y != 0 && dir_x == 0 && inicial.altura > 0.0 {
        // Alça de topo/baixo com proporção: largura
        // acompanha a altura, centrada na horizontal.
        let proporcao = inicial.largura / inicial.altura;
        largura = (altura * proporcao).max(piso_largura);
        x = inicial.x + (inicial.largura - largura) / 2.0;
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
            largura = (altura * proporcao).max(piso_largura);
        } else {
            altura = (largura / proporcao).max(piso_altura);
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
/// não respeita", relato registrado). Lado oposto nunca anda. Devolve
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
    // Sem piso de tamanho aqui: o `.max(16.0)` antigo, com
    // o lado oposto a menos de 16pt da borda, empurrava a
    // borda encaixada pra fora da página (guia acesa no 0
    // com a borda em -6) ou passava da borda direita.
    // Encostou na borda, a borda manda; o mínimo do
    // redimensionar vale longe dela.
    match alca.0 {
        -1 if x.abs() <= tolerancia && inicial.direita() > 0.0 => {
            // Direita parada; esquerda encosta no 0.
            largura = inicial.direita();
            x = 0.0;
            guia_x = Some(0.0);
        }
        1 if (nova.direita() - pagina.0).abs() <= tolerancia && pagina.0 > x => {
            largura = pagina.0 - x;
            guia_x = Some(pagina.0);
        }
        _ => {}
    }
    let mut guia_y = None;
    match alca.1 {
        -1 if y.abs() <= tolerancia && inicial.baixo() > 0.0 => {
            // Baixo parado; topo encosta no 0.
            altura = inicial.baixo();
            y = 0.0;
            guia_y = Some(0.0);
        }
        1 if (nova.baixo() - pagina.1).abs() <= tolerancia && pagina.1 > y => {
            altura = pagina.1 - y;
            guia_y = Some(pagina.1);
        }
        _ => {}
    }
    (Retangulo::new(x, y, largura, altura), guia_x, guia_y)
}

/// Redimensionar nunca ultrapassa a folha: a borda que anda
/// para na borda da página, a oposta fica onde estava.
/// Com proporção ligada, os dois eixos encolhem juntos pra
/// caber (inclusive alça de lado, cujo outro eixo acompanha
/// centrado e também não pode sair da folha). Sem
/// proporção, cada eixo para sozinho na borda dele — o
/// encolhimento conjunto antigo inventava proporção no
/// canto e a alça parava longe do cursor (canto superior
/// esquerdo arrastado pra fora parava em x=67 com o cursor
/// em -400). Pura e testável.
pub(in super::super) fn prender_na_pagina(
    nova: Retangulo,
    inicial: Retangulo,
    alca: (i8, i8),
    pagina: (f64, f64),
    manter_proporcao: bool,
) -> Retangulo {
    let (mut largura, mut altura) = (nova.largura, nova.altura);
    // Quanto cabe em cada eixo sem sair da folha, pela
    // âncora da alça: lado oposto parado, ou centro parado
    // quando o eixo só acompanha pela proporção.
    let disp_largura = match alca.0 {
        -1 => inicial.direita(),
        1 => pagina.0 - inicial.x,
        _ => {
            let centro = inicial.x + inicial.largura / 2.0;
            2.0 * centro.min(pagina.0 - centro)
        }
    }
    .max(1.0);
    let disp_altura = match alca.1 {
        -1 => inicial.baixo(),
        1 => pagina.1 - inicial.y,
        _ => {
            let centro = inicial.y + inicial.altura / 2.0;
            2.0 * centro.min(pagina.1 - centro)
        }
    }
    .max(1.0);
    if manter_proporcao {
        let escala = (disp_largura / largura.max(1.0))
            .min(disp_altura / altura.max(1.0))
            .min(1.0);
        largura *= escala;
        altura *= escala;
    } else {
        if alca.0 != 0 {
            largura = largura.min(disp_largura);
        }
        if alca.1 != 0 {
            altura = altura.min(disp_altura);
        }
    }
    // Reposiciona pela âncora, sem empurrar o lado oposto:
    // o `x.max(0.0)` antigo deslocava a caixa inteira
    // quando a largura não cabia a partir do 0.
    let x = match alca.0 {
        -1 => inicial.direita() - largura,
        1 => inicial.x,
        _ if manter_proporcao => inicial.x + (inicial.largura - largura) / 2.0,
        _ => nova.x,
    };
    let y = match alca.1 {
        -1 => inicial.baixo() - altura,
        1 => inicial.y,
        _ if manter_proporcao => inicial.y + (inicial.altura - altura) / 2.0,
        _ => nova.y,
    };
    Retangulo::new(x, y, largura, altura)
}

/// Arrastar a alça de largura do bloco: nova
/// `largura_extra`, novo `deslocamento.x` e a guia do
/// encaixe leve, se houver. A borda arrastada encosta na
/// margem/borda da página dentro da tolerância (poucos px
/// de tela) e solta ao continuar — igual à imagem/forma,
/// que já encaixavam e o bloco não. Mínimo e teto incluem
/// a largura inicial: bloco já abaixo do mínimo (rótulo de
/// linha única com a caixa medida maior que a área) não
/// pula de tamanho ao pegar a alça, e voltar a alça pra
/// onde estava devolve `largura_extra`/`deslocamento`
/// exatos de antes — sem marcar edição nem requebrar o
/// texto só por ter encostado na alça. Pura e testável.
#[allow(clippy::too_many_arguments)]
pub(in super::super) fn arrastar_largura_bloco(
    inicial: Retangulo,
    area_largura: f64,
    extra_inicial: f64,
    desloc_x_inicial: f64,
    dir: i8,
    dx: f64,
    minimo: f64,
    teto: f64,
    linhas_encaixe: &[f64],
    tolerancia: f64,
) -> (f64, f64, Option<f64>) {
    let piso = minimo.min(inicial.largura);
    let teto = teto.max(inicial.largura);
    let mut largura = if dir > 0 {
        inicial.largura + dx
    } else {
        inicial.largura - dx
    }
    .clamp(piso, teto);
    // Encaixe leve da borda que anda; se o mínimo/teto
    // impedir de encostar, não acende guia mentindo.
    let borda = if dir > 0 {
        inicial.x + largura
    } else {
        inicial.direita() - largura
    };
    let mut guia = None;
    for &linha in linhas_encaixe {
        if (borda - linha).abs() <= tolerancia {
            let encaixada = if dir > 0 {
                linha - inicial.x
            } else {
                inicial.direita() - linha
            };
            if (piso..=teto).contains(&encaixada) {
                largura = encaixada;
                guia = Some(linha);
                break;
            }
        }
    }
    if (largura - inicial.largura).abs() < 1e-9 {
        // Voltou pra onde estava: estado exato de antes.
        return (extra_inicial, desloc_x_inicial, guia);
    }
    let extra = largura - area_largura;
    let desloc_x = if dir < 0 {
        desloc_x_inicial + (inicial.largura - largura)
    } else {
        desloc_x_inicial
    };
    (extra, desloc_x, guia)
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
    let area_selecionada =
        match a.selecao {
            Selecao::Imagem(i) => a.estado.imagens.get(i).and_then(|img| {
                (img.pagina == pagina).then(|| a.area_corte(i).unwrap_or(img.area))
            }),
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
        // Mesma área da moldura nos três estados.
        let area = reflow::area_bloco(bloco).deslocado(0.0, desloc);
        if super::alca_largura_bloco(area, x, y, alcance) != 0 {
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
    // Alvos na prioridade do clique, pelo resolver central:
    // imagem de fundo sob texto não apaga a demarcação do
    // texto (antes o hover tinha filtro próprio e divergia
    // do clique).
    let alvos = resolver_alvos(&a, pagina, x, y);
    let imagem_sob = alvos.imagem_mandando();
    let forma_sob = alvos.forma;
    let forma_inserida_sob = forma_sob
        .and_then(|i| a.estado.formas.get(i))
        .map(|f| f.original.is_none())
        .unwrap_or(false);
    let caixinha = alvos.caixinha.map(|i| (1u8, i));
    let campo = alvos.campo.map(|i| (0u8, i));
    let paragrafo = alvos.paragrafo.map(|i| (2u8, i));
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

/// Escolhe na ordem já ordenada por página. Sem campo selecionado,
/// começa pela página atual e faz a volta apenas se necessário.
fn indice_campo_seguinte(
    paginas: &[usize],
    atual: Option<usize>,
    pagina: usize,
    voltar: bool,
) -> Option<usize> {
    if paginas.is_empty() {
        return None;
    }
    if let Some(atual) = atual.filter(|&i| i < paginas.len()) {
        return Some(if voltar {
            atual.checked_sub(1).unwrap_or(paginas.len() - 1)
        } else {
            (atual + 1) % paginas.len()
        });
    }
    if voltar {
        paginas
            .iter()
            .rposition(|&p| p <= pagina)
            .or(Some(paginas.len() - 1))
    } else {
        paginas.iter().position(|&p| p >= pagina).or(Some(0))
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
        Selecao::Campo(i) => indices.iter().position(|&x| x == i),
        _ => None,
    };
    let paginas: Vec<_> = indices.iter().map(|&i| a.estado.campos[i].pagina).collect();
    let Some(proximo) = indice_campo_seguinte(&paginas, atual, a.pagina, voltar) else {
        return;
    };
    let destino = indices[proximo];
    a.cortando = None;
    a.selecionar_unico(Selecao::Campo(destino));
    a.editando_campo = true;
    a.pagina = a.estado.campos[destino].pagina;
    a.retrato_pendente = false;
    drop(a);
    atualizar(app, widgets);
    focar_selecao_rolando(app, widgets);
}

#[cfg(test)]
mod testes_navegacao_campos {
    use super::indice_campo_seguinte;

    #[test]
    fn entrada_sem_selecao_e_volta_respeitam_pagina() {
        let paginas = [0, 0, 2, 2, 4];
        assert_eq!(indice_campo_seguinte(&paginas, None, 1, false), Some(2));
        assert_eq!(indice_campo_seguinte(&paginas, None, 2, true), Some(3));
        assert_eq!(indice_campo_seguinte(&paginas, Some(4), 4, false), Some(0));
        assert_eq!(indice_campo_seguinte(&paginas, Some(0), 0, true), Some(4));
        assert_eq!(indice_campo_seguinte(&[], None, 0, false), None);
    }
}
