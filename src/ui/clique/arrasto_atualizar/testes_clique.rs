//! Testes de clique/arrasto (módulo pequeno).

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
pub(in super::super) fn alca_do_bloco_coincidindo_com_margem_continua_arrastavel() {
    let margens = bigpdfeditor::modelo::Margens::default();
    let pagina = (595.0, 842.0);
    let area = bigpdfeditor::modelo::Retangulo::new(margens.esquerda, 180.0, 160.0, 24.0);
    let x = area.x;
    let y = area.y + area.altura / 2.0;
    assert_eq!(
        super::margem_sob_cursor(margens, pagina, x, y, 5.0),
        Some(2),
        "o ponto também pertence à guia de margem"
    );
    assert_eq!(
        super::super::alca_largura_bloco(area, x, y, 12.0),
        -1,
        "a alça esquerda do bloco deve continuar detectável"
    );
    // comecar_arrasto testa esta alça antes de consultar a guia.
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
    // não rouba (regra de produto).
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
    // de produto: atrapalhava virando elemento a cada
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
    // (foto registrada): é alça, não branco.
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
    // Com proporção ligada, qualquer alça mantém a
    // proporção (vídeo registrado: lateral distorcia com a
    // caixa marcada): o outro eixo acompanha centrado,
    // lado oposto parado.
    let n = super::super::redimensionar_area(ini, (0, -1), 99.0, -20.0, true);
    assert_eq!((n.x, n.y, n.largura, n.altura), (80.0, 80.0, 240.0, 120.0));
    let n = super::super::redimensionar_area(ini, (0, 1), 99.0, 20.0, true);
    assert_eq!((n.x, n.y, n.largura, n.altura), (80.0, 100.0, 240.0, 120.0));
    let n = super::super::redimensionar_area(ini, (-1, 0), -40.0, 99.0, true);
    assert_eq!((n.x, n.y, n.largura, n.altura), (60.0, 90.0, 240.0, 120.0));
    let n = super::super::redimensionar_area(ini, (1, 0), 40.0, 99.0, true);
    assert_eq!((n.x, n.y, n.largura, n.altura), (100.0, 90.0, 240.0, 120.0));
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
    let (n, _, guia_y) = super::super::encaixar_borda_pagina(n, ini, (0, -1), (595.0, 842.0), 5.0);
    // Com proporção, a largura acompanha centrada.
    assert_eq!(
        (n.x, n.y, n.largura, n.baixo()),
        (-400.0, -400.0, 1200.0, 200.0)
    );
    assert_eq!(guia_y, None);
    let n = super::super::redimensionar_area(ini, (1, 0), 500.0, 0.0, true);
    let (n, guia_x, _) = super::super::encaixar_borda_pagina(n, ini, (1, 0), (595.0, 842.0), 5.0);
    assert_eq!(
        (n.x, n.y, n.direita(), n.altura),
        (100.0, -25.0, 800.0, 350.0)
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
    let (n, guia_x, guia_y) = super::super::encaixar_borda_pagina(n, ini, (-1, -1), pagina, 5.0);
    assert_eq!((n.x, n.y, n.direita(), n.baixo()), (0.0, 0.0, 260.0, 150.0));
    assert_eq!((guia_x, guia_y), (Some(0.0), Some(0.0)));
    let n = super::super::redimensionar_area(ini, (-1, -1), -90.0, -80.0, false);
    let (n, guia_x, guia_y) = super::super::encaixar_borda_pagina(n, ini, (-1, -1), pagina, 5.0);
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
    // Canto inferior direito arrastado pra fora, com
    // proporção: para na borda, canto oposto parado,
    // proporção mantida.
    let ini = Retangulo::new(400.0, 700.0, 100.0, 50.0);
    let n = super::super::redimensionar_area(ini, (1, 1), 500.0, 500.0, true);
    let n = super::super::prender_na_pagina(n, ini, (1, 1), pagina, true);
    assert!(n.direita() <= 595.0 && n.baixo() <= 842.0, "{n:?}");
    assert_eq!((n.x, n.y), (400.0, 700.0));
    assert!((n.largura / n.altura - 2.0).abs() < 0.01, "{n:?}");
    // Canto superior esquerdo pra fora, SEM proporção:
    // cada eixo para sozinho na borda dele e a alça segue
    // o cursor até o canto da folha. O encolhimento
    // conjunto antigo parava em x=67 com o cursor em -400,
    // inventando proporção que ninguém pediu.
    let ini = Retangulo::new(100.0, 100.0, 200.0, 100.0);
    let n = super::super::redimensionar_area(ini, (-1, -1), -500.0, -500.0, false);
    let n = super::super::prender_na_pagina(n, ini, (-1, -1), pagina, false);
    assert_eq!((n.x, n.y, n.direita(), n.baixo()), (0.0, 0.0, 300.0, 200.0));
    // Mesmo canto COM proporção: encolhe junto pra caber,
    // direita/baixo parados, proporção mantida.
    let n = super::super::redimensionar_area(ini, (-1, -1), -500.0, -500.0, true);
    let n = super::super::prender_na_pagina(n, ini, (-1, -1), pagina, true);
    assert!(n.x >= 0.0 && n.y >= 0.0, "{n:?}");
    assert_eq!((n.direita(), n.baixo()), (300.0, 200.0));
    assert!((n.largura / n.altura - 2.0).abs() < 0.01, "{n:?}");
    // Lado direito pra fora, sem proporção: só largura
    // para na borda.
    let n = super::super::redimensionar_area(ini, (1, 0), 900.0, 0.0, false);
    let n = super::super::prender_na_pagina(n, ini, (1, 0), pagina, false);
    assert_eq!((n.direita(), n.altura), (595.0, 100.0));
    // Lado direito COM proporção perto do pé da folha: a
    // altura que acompanha centrada também não sai da
    // folha, e a proporção não quebra encostando.
    let ini = Retangulo::new(100.0, 700.0, 200.0, 100.0);
    let n = super::super::redimensionar_area(ini, (1, 0), 900.0, 0.0, true);
    let n = super::super::prender_na_pagina(n, ini, (1, 0), pagina, true);
    assert!(
        n.direita() <= 595.0 && n.y >= 0.0 && n.baixo() <= 842.0,
        "{n:?}"
    );
    assert!((n.largura / n.altura - 2.0).abs() < 0.01, "{n:?}");
    assert_eq!(n.x, 100.0);
}

#[test]
fn encaixe_com_lado_oposto_perto_da_borda_nao_passa_dela() {
    use bigpdfeditor::modelo::Retangulo;
    let pagina = (595.0, 842.0);
    // Direita a 10pt da borda esquerda: encaixar a
    // esquerda no 0 dá largura 10, sem empurrar a borda
    // pra -6 com a guia acesa (piso antigo de 16pt).
    let ini = Retangulo::new(2.0, 100.0, 8.0, 50.0);
    let n = super::super::redimensionar_area(ini, (-1, 0), -3.0, 0.0, false);
    let (n, guia_x, _) = super::super::encaixar_borda_pagina(n, ini, (-1, 0), pagina, 5.0);
    assert_eq!((n.x, n.direita(), guia_x), (0.0, 10.0, Some(0.0)));
    // Elemento pequeno não pula pro mínimo de conforto ao
    // pegar a alça, e encolher para no piso sem inverter.
    let n = super::super::redimensionar_area(ini, (-1, 0), 100.0, 0.0, false);
    assert_eq!((n.largura, n.direita()), (4.0, 10.0));
    // Esquerda a 10pt da borda direita: idem, sem passar
    // de 595.
    let ini = Retangulo::new(585.0, 100.0, 8.0, 50.0);
    let n = super::super::redimensionar_area(ini, (1, 0), 3.0, 0.0, false);
    let (n, guia_x, _) = super::super::encaixar_borda_pagina(n, ini, (1, 0), pagina, 5.0);
    assert_eq!((n.x, n.direita(), guia_x), (585.0, 595.0, Some(595.0)));
}

#[test]
fn alca_de_largura_do_bloco_encaixa_e_volta_exata() {
    use bigpdfeditor::modelo::Retangulo;
    // Parágrafo em x=56, largura 400; margem direita em
    // 539 (595-56), borda da página em 595.
    let ini = Retangulo::new(56.0, 100.0, 400.0, 60.0);
    let linhas = [539.0, 595.0];
    let arrastar = |dx: f64| {
        super::super::arrastar_largura_bloco(ini, 400.0, 0.0, 0.0, 1, dx, 40.0, 539.0, &linhas, 5.0)
    };
    // Longe da margem: segue o cursor, sem guia.
    assert_eq!(arrastar(50.0), (50.0, 0.0, None));
    // Borda a 3pt da margem: encosta e guia acende.
    assert_eq!(arrastar(80.0), (83.0, 0.0, Some(539.0)));
    // Continuou: solta (teto da página segura em 539 de
    // largura, borda em 595 — guia da borda, sem ímã na
    // margem).
    assert_eq!(arrastar(200.0), (139.0, 0.0, Some(595.0)));
    // Voltou pra onde estava: extra/deslocamento exatos
    // de antes, sem marcar edição.
    assert_eq!(arrastar(0.0), (0.0, 0.0, None));
    // Mínimo não inverte nem zera: estreitar além para
    // no mínimo do conteúdo.
    assert_eq!(arrastar(-900.0).0, 40.0 - 400.0);
    // Rótulo de linha única: caixa desenhada (52) maior
    // que a área (40) e mínimo do conteúdo (57) maior que
    // a caixa — pegar a alça e voltar não pula de tamanho
    // nem liga largura_extra.
    let rotulo = Retangulo::new(56.0, 100.0, 52.0, 14.0);
    let (extra, desloc_x, _) = super::super::arrastar_largura_bloco(
        rotulo, 40.0, 0.0, 0.0, 1, 0.0, 57.0, 539.0, &linhas, 5.0,
    );
    assert_eq!((extra, desloc_x), (0.0, 0.0));
    // Estreitar o rótulo para na caixa desenhada (não
    // desce do mínimo do conteúdo requebrando em 2).
    let (extra, _, _) = super::super::arrastar_largura_bloco(
        rotulo, 40.0, 0.0, 0.0, 1, -30.0, 57.0, 539.0, &linhas, 5.0,
    );
    assert_eq!(extra, 0.0);
    // Alça esquerda: direita parada, deslocamento anda
    // junto; voltar devolve os dois exatos.
    let ini_esq = Retangulo::new(100.0, 100.0, 356.0, 60.0);
    let (extra, desloc_x, guia) = super::super::arrastar_largura_bloco(
        ini_esq,
        356.0,
        10.0,
        5.0,
        -1,
        -41.0,
        40.0,
        456.0,
        &[56.0, 0.0],
        5.0,
    );
    assert_eq!((extra, desloc_x, guia), (44.0, -39.0, Some(56.0)));
    let (extra, desloc_x, _) = super::super::arrastar_largura_bloco(
        ini,
        400.0,
        10.0,
        5.0,
        -1,
        0.0,
        40.0,
        456.0,
        &[56.0, 0.0],
        5.0,
    );
    assert_eq!((extra, desloc_x), (10.0, 5.0));
}

#[test]
pub(in super::super) fn encaixe_guia_vizinho_e_folha_sem_prender() {
    let ancoras = [0.0, 40.0, 80.0];
    // Borda esquerda perto da borda do vizinho (x=200).
    assert_eq!(
        super::encaixar_eixo(196.0, &ancoras, &[(0.0, 1), (297.5, 1), (200.0, 0)], 6.0),
        (200.0, Some(200.0))
    );
    // Centro do item no centro da folha.
    assert_eq!(
        super::encaixar_eixo(255.0, &ancoras, &[(297.5, 1)], 6.0),
        (257.5, Some(297.5))
    );
    // Borda direita na margem direita.
    assert_eq!(
        super::encaixar_eixo(456.0, &ancoras, &[(539.0, 1)], 6.0),
        (459.0, Some(539.0))
    );
    // Vizinho ganha da folha no quase-empate: esquerda do
    // vizinho a 4, centro da folha a 3,5 — fica o vizinho.
    assert_eq!(
        super::encaixar_eixo(196.0, &ancoras, &[(239.5, 1), (200.0, 0)], 6.0),
        (200.0, Some(200.0))
    );
    // Longe de tudo: não prende, sem guia.
    assert_eq!(
        super::encaixar_eixo(100.0, &ancoras, &[(200.0, 0), (297.5, 1)], 6.0),
        (100.0, None)
    );
}
