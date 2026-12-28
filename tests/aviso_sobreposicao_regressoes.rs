//! Aviso de sobreposição (decisão de produto, 2026-12-26): bloco que
//! cresceu, empurrão recusado por segurança e crescimento
//! alcançando o vizinho abaixo avisa na tela — nunca
//! silencioso, como no Gabarito real ao crescer o
//! subtítulo sobre a data. Empurrão aplicado, crescimento
//! que cabe no respiro, sem vizinho e sem crescimento não
//! avisam. Cenários sintéticos, sem dado pessoal.

use bigpdfeditor::modelo::*;
use bigpdfeditor::reflow;

const PAGINA: (f64, f64) = (595.0, 842.0);

fn bloco(
    texto_original: &str,
    texto: &str,
    x: f64,
    y: f64,
    largura: f64,
    altura: f64,
    tamanho: f64,
) -> Bloco {
    let formato = Formatacao {
        tamanho,
        cor: Cor::PRETO,
        ..Formatacao::default()
    };
    Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(x, y, largura, altura),
        texto_original: texto_original.into(),
        texto: texto.into(),
        formato: formato.clone(),
        formato_original: formato,
        fonte_original: None,
        fonte_recurso: None,
        trechos: Vec::new(),
        trechos_originais: Vec::new(),
        deslocamento: (0.0, 0.0),
        largura_extra: 0.0,
        ordem_desenho: usize::MAX,
        largura_pagina: 0.0,
        quebras_originais: Vec::new(),
        ancoras_linhas: Vec::new(),
        marcado: false,
    }
}

/// Tipo Gabarito: título, subtítulo de uma linha, data logo
/// abaixo e tabela (desenho vetorial) embaixo — terreno
/// onde empurrar não é seguro.
fn tipo_gabarito(subtitulo_editado: &str, y_data: f64) -> (Estado, Vec<Retangulo>) {
    let estado = Estado {
        blocos: vec![
            bloco(
                "Gabarito oficial",
                "Gabarito oficial",
                56.0,
                64.0,
                483.0,
                20.0,
                15.0,
            ),
            bloco(
                "Subtítulo da prova",
                subtitulo_editado,
                56.0,
                100.0,
                483.0,
                17.0,
                14.0,
            ),
            bloco(
                "Data da prova",
                "Data da prova",
                56.0,
                y_data,
                483.0,
                17.0,
                14.0,
            ),
        ],
        ..Estado::default()
    };
    // Tabela em duas colunas abaixo da data.
    let tabela = vec![Retangulo::new(56.0, 170.0, 483.0, 300.0)];
    (estado, tabela)
}

#[test]
fn gabarito_subtitulo_crescendo_sobre_data_avisa() {
    // Subtítulo de 1 pra 2 linhas: cresce 17,5pt, o pé novo
    // (134,5) entra na data (topo 125) e a tabela abaixo
    // recusa o empurrão. Tem que avisar.
    let (estado, tabela) = tipo_gabarito("Subtítulo da prova\ncom frase acrescentada", 125.0);
    let decisao = reflow::decidir_empurra(&estado, 1, 2, PAGINA, &tabela);
    assert_eq!(decisao.delta, 0.0, "{decisao:?}");
    assert!(!decisao.seguro, "{decisao:?}");
    assert!(decisao.sobrepoe_vizinho, "{decisao:?}");
}

#[test]
fn encolher_ou_desfazer_some_o_aviso() {
    // Desfazer: texto volta ao original, sem crescimento.
    let (estado, tabela) = tipo_gabarito("Subtítulo da prova", 125.0);
    let decisao = reflow::decidir_empurra(&estado, 1, 1, PAGINA, &tabela);
    assert!(!decisao.sobrepoe_vizinho, "{decisao:?}");
    assert_eq!(decisao.motivo, None, "{decisao:?}");
}

#[test]
fn crescimento_que_cabe_no_respiro_nao_avisa() {
    // Data 23pt abaixo do pé do subtítulo: crescer uma
    // linha (17,5pt) ainda cabe no respiro, mesmo com o
    // empurrão recusado pela tabela.
    let (estado, tabela) = tipo_gabarito("Subtítulo da prova\ncom frase acrescentada", 140.0);
    let decisao = reflow::decidir_empurra(&estado, 1, 2, PAGINA, &tabela);
    assert_eq!(decisao.delta, 0.0, "{decisao:?}");
    assert!(!decisao.sobrepoe_vizinho, "{decisao:?}");
}

#[test]
fn sem_vizinho_abaixo_nao_avisa() {
    // Subtítulo sozinho na página, tabela longe abaixo:
    // crescer não alcança nada.
    let mut estado = Estado {
        blocos: vec![bloco(
            "Subtítulo da prova",
            "Subtítulo da prova\ncom frase acrescentada",
            56.0,
            100.0,
            483.0,
            17.0,
            14.0,
        )],
        ..Estado::default()
    };
    let tabela = vec![Retangulo::new(56.0, 300.0, 483.0, 300.0)];
    let decisao = reflow::decidir_empurra(&estado, 0, 2, PAGINA, &tabela);
    assert!(!decisao.sobrepoe_vizinho, "{decisao:?}");
    // Vizinho só na outra coluna, sem sobreposição
    // horizontal: crescer não fica sobre ele.
    estado.blocos.push(bloco(
        "Coluna da direita",
        "Coluna da direita",
        320.0,
        125.0,
        220.0,
        17.0,
        14.0,
    ));
    estado.blocos[0].area.largura = 220.0;
    let decisao = reflow::decidir_empurra(&estado, 0, 2, PAGINA, &tabela);
    assert!(!decisao.sobrepoe_vizinho, "{decisao:?}");
}

#[test]
fn empurrao_seguro_aplicado_nao_avisa() {
    // Pilha de coluna única: crescer empurra o vizinho
    // pelo delta certo, sem sobreposição e sem aviso.
    let estado = Estado {
        blocos: vec![
            bloco(
                "Primeiro parágrafo\nsegunda linha dele",
                "Um\nDois\nTrês\nQuatro",
                56.0,
                108.0,
                483.0,
                36.0,
                12.0,
            ),
            bloco(
                "Segundo parágrafo\nsegunda linha dele",
                "Segundo parágrafo\nsegunda linha dele",
                56.0,
                156.0,
                483.0,
                36.0,
                12.0,
            ),
            bloco(
                "Terceiro parágrafo\nsegunda linha dele",
                "Terceiro parágrafo\nsegunda linha dele",
                56.0,
                204.0,
                483.0,
                36.0,
                12.0,
            ),
        ],
        ..Estado::default()
    };
    let decisao = reflow::decidir_empurra(&estado, 0, 4, PAGINA, &[]);
    assert!(decisao.seguro, "{decisao:?}");
    assert_eq!(decisao.delta, 30.0, "{decisao:?}");
    assert!(!decisao.sobrepoe_vizinho, "{decisao:?}");
}

#[test]
fn encolher_com_empurrao_recusado_nao_avisa() {
    // Parágrafo de 2 linhas encolhe pra 1 com tabela
    // abaixo recusando o puxão: nada sobrepõe, sem aviso.
    let estado = Estado {
        blocos: vec![
            bloco(
                "Parágrafo original\nsegunda linha dele",
                "Só uma linha agora",
                56.0,
                100.0,
                483.0,
                36.0,
                12.0,
            ),
            bloco(
                "Vizinho abaixo",
                "Vizinho abaixo",
                56.0,
                148.0,
                483.0,
                17.0,
                12.0,
            ),
        ],
        ..Estado::default()
    };
    let tabela = vec![Retangulo::new(56.0, 200.0, 483.0, 300.0)];
    let decisao = reflow::decidir_empurra(&estado, 0, 1, PAGINA, &tabela);
    assert_eq!(decisao.delta, 0.0, "{decisao:?}");
    assert!(!decisao.sobrepoe_vizinho, "{decisao:?}");
}
