//! Regressões do lote Poemas/Aula 29/declaração (2026-12-25):
//! parágrafo centrado caligráfico não pica, entrelinha real
//! herdada, linha única editada com folga limitada, small
//! caps medido pelos trechos e CSS do editor sem
//! `word-spacing` (propriedade inexistente no GTK).
//! Dados fictícios.

use bigpdfeditor::deteccao;
use bigpdfeditor::modelo::*;
use bigpdfeditor::reflow;

fn bloco(texto: &str, largura: f64, altura: f64, formato: Formatacao) -> Bloco {
    Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(100.0, 100.0, largura, altura),
        texto_original: texto.into(),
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

#[test]
fn paragrafo_centrado_caligrafico_nao_pica_linhas() {
    // Tinta caligráfica sobrepõe a linha seguinte (vão
    // negativo) e cada linha centrada nasce num x: o bloco
    // é um parágrafo só, com entrelinha herdada apertada.
    let linhas = vec![
        LinhaTexto {
            texto: "É com grande entusiasmo que apresentamos".into(),
            area: Retangulo::new(107.0, 191.0, 841.0, 51.0),
            tamanho: 42.1,
        },
        LinhaTexto {
            texto: "o nosso livro de poemas com caligrafia".into(),
            area: Retangulo::new(167.0, 239.0, 727.0, 45.0),
            tamanho: 42.1,
        },
        LinhaTexto {
            texto: "para as crianças lerem e decorarem".into(),
            area: Retangulo::new(197.0, 281.0, 667.0, 45.0),
            tamanho: 42.1,
        },
        LinhaTexto {
            texto: "com alegria todos os dias na escola".into(),
            area: Retangulo::new(217.0, 323.0, 627.0, 45.0),
            tamanho: 42.1,
        },
        LinhaTexto {
            texto: "e em casa com a família reunida".into(),
            area: Retangulo::new(257.0, 365.0, 547.0, 45.0),
            tamanho: 42.1,
        },
    ];
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 1, "parágrafo picou: {blocos:?}");
    assert!(blocos[0].texto.contains("entusiasmo"));
    assert!(blocos[0].texto.contains("decorarem"));
    // Passo real ~42pt pra fonte 42,1: espaçamento ~0,8,
    // não o 1,0 que abria o editor mais alto que a folha.
    assert!(
        blocos[0].formato.espacamento_linhas < 0.9,
        "entrelinha não herdada: {}",
        blocos[0].formato.espacamento_linhas
    );
    assert_eq!(blocos[0].formato.alinhamento, Alinhamento::Centro);
}

#[test]
fn declaracao_tres_linhas_entrelinha_larga_nao_espreme() {
    // Declaração com entrelinha larga: editar não pode
    // espremer as linhas verticalmente.
    let linhas = vec![
        LinhaTexto {
            texto: "Declaro que as informações prestadas nesta".into(),
            area: Retangulo::new(72.0, 100.0, 450.0, 14.0),
            tamanho: 12.0,
        },
        LinhaTexto {
            texto: "ficha são verdadeiras e que autorizo o contato".into(),
            area: Retangulo::new(72.0, 124.0, 450.0, 14.0),
            tamanho: 12.0,
        },
        LinhaTexto {
            texto: "pelos meios informados acima para o serviço.".into(),
            area: Retangulo::new(72.0, 148.0, 430.0, 14.0),
            tamanho: 12.0,
        },
    ];
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 1, "declaração picou: {blocos:?}");
    // Passo 24pt, fonte 12: espaçamento ~1,6.
    assert!(
        blocos[0].formato.espacamento_linhas > 1.4,
        "entrelinha larga espremida: {}",
        blocos[0].formato.espacamento_linhas
    );
    assert!(
        (blocos[0].formato.altura_linha() - 24.0).abs() < 2.0,
        "altura de linha longe do passo real: {}",
        blocos[0].formato.altura_linha()
    );
}

#[test]
fn linha_unica_editada_fio_a_mais_nao_quebra() {
    // Verso sobre a pauta + pontuação: folga de um tamanho
    // antes de quebrar; cresceu de verdade, quebra.
    let formato = Formatacao {
        tamanho: 50.0,
        ..Formatacao::default()
    };
    let verso = "E pela noite a descansar";
    let largura = reflow::largura_texto(verso, &formato);
    let mut editado = bloco(verso, largura, 63.0, formato.clone());
    editado.texto = format!("{verso}!");
    assert_eq!(
        reflow::quebrar_paragrafo(&editado.texto, reflow::largura_bloco(&editado), &formato).len(),
        1,
        "verso + ! quebrou na prévia"
    );
    editado.texto = format!("{verso} e sonhar com os anjos do céu inteiro");
    assert!(
        reflow::quebrar_paragrafo(&editado.texto, reflow::largura_bloco(&editado), &formato).len()
            > 1,
        "linha que cresceu de verdade não quebrou"
    );
}

#[test]
fn small_caps_medido_pelos_trechos_nao_quebra() {
    // Aula 29: primeira letra 22, resto 15,4. Medir tudo a
    // 22 superestimava e a prévia quebrava o título.
    let formato = Formatacao {
        tamanho: 22.0,
        negrito: true,
        ..Formatacao::default()
    };
    let texto = "Nossa Senhora Aparecida";
    let mut titulo = bloco(texto, 270.0, 22.0, formato.clone());
    for inicio in [1usize, 7, 14] {
        let fim = [5usize, 13, 23][[1usize, 7, 14].iter().position(|i| *i == inicio).unwrap()];
        titulo.trechos.push(TrechoEstilo {
            inicio,
            fim,
            negrito: true,
            italico: false,
            cor: None,
            tamanho: Some(15.4),
            elevacao: 0.0,
        });
    }
    let escala = reflow::escala_trechos(&titulo, &formato);
    assert!(escala < 0.85, "escala small caps: {escala}");
    let linhas = reflow::quebrar_paragrafo_medido(
        &titulo.texto,
        reflow::largura_bloco(&titulo),
        &formato,
        &|t| reflow::largura_texto(t, &formato) * escala,
    );
    assert_eq!(linhas.len(), 1, "título small caps quebrou");
}

#[test]
fn paragrafo_tres_linhas_nao_vira_duas_largas() {
    // Sem \n guardado, altura de 3 linhas com entrelinha
    // apertada: largura de quebra fica perto da original.
    let formato = Formatacao {
        tamanho: 12.0,
        espacamento_linhas: 0.8,
        ..Formatacao::default()
    };
    let texto = "Declaro que as informações prestadas nesta ficha são \
                 verdadeiras e que autorizo o contato pelos meios \
                 informados acima para tratar do serviço solicitado.";
    let paragrafo = bloco(texto, 380.0, 12.0 * 0.9 + 2.0 * 12.0, formato.clone());
    let largura = reflow::largura_bloco(&paragrafo);
    assert!(
        largura <= 380.0 * 1.15 + 8.0,
        "caixa alargou demais: {largura}"
    );
    assert_eq!(
        reflow::quebrar_paragrafo(texto, largura, &formato).len(),
        3,
        "3 linhas viraram outro número"
    );
}

#[test]
fn css_editor_sem_word_spacing() {
    // `word-spacing` não existe no CSS do GTK: gerava
    // Gtk-WARNING Theme parser a cada edição. Tw vai por
    // Pango (tags/atributos), não por CSS.
    let fonte = include_str!("../src/ui/janela/editores.rs");
    for linha in fonte.lines() {
        let codigo = linha.split("//").next().unwrap_or("");
        assert!(
            !codigo.contains("word-spacing"),
            "word-spacing voltou ao CSS: {linha}"
        );
        assert!(
            !codigo.contains("letter-spacing"),
            "letter-spacing voltou ao CSS: {linha}"
        );
    }
}

#[test]
fn cobertura_faixa_densa_nao_pinta_cor_da_letra() {
    // Título grosso (Aula 29): faixa do meio dominada pela
    // letra pintava faixa azul sobre editor/prévia.
    let fonte = std::fs::read_to_string("src/cor_fundo.rs").unwrap();
    assert!(fonte.contains("fuga > 0.3"));
    let salvamento = std::fs::read_to_string("src/salvamento.rs").unwrap();
    assert!(salvamento.contains("letras_novas"));
}

#[test]
fn editor_de_bloco_nao_sobrepoe_foco_azul_a_borda_laranja() {
    let css = std::fs::read_to_string("src/ui/janela/construcao/idioma_css.rs").unwrap();
    assert!(css.contains(".campo-folha:focus-visible"));
    assert!(!css.contains(".bloco-folha:focus-visible"));
    let selecao = std::fs::read_to_string("src/ui/tela/desenho_pagina/selecao.rs").unwrap();
    assert!(selecao.contains("a.editando_bloco && a.selecao == Selecao::Bloco(i)"));
    let moldura = std::fs::read_to_string("src/ui/tela/desenho_pagina/coberturas.rs").unwrap();
    assert!(moldura.contains("contexto.set_source_rgba(0.1, 0.45, 0.95"));
    assert!(!moldura.contains("0.85, 0.45, 0.1"));
}

#[test]
fn aula29_mesma_area_hover_edicao_selecao() {
    // Fotos registradas: hover certo, editor maior, seleção ao
    // sair diferente (caía pra baixo). A área é uma só.
    let formato = Formatacao {
        tamanho: 22.0,
        negrito: true,
        ..Formatacao::default()
    };
    let mut titulo = bloco("Aula 29", 85.0, 15.0, formato);
    titulo.trechos.push(TrechoEstilo {
        inicio: 1,
        fim: 4,
        negrito: true,
        italico: false,
        cor: None,
        tamanho: Some(15.4),
        elevacao: 0.0,
    });
    titulo.trechos_originais = titulo.trechos.clone();
    assert_eq!(
        reflow::linhas_bloco(&titulo),
        1,
        "small caps contou 2 linhas"
    );
    let area = reflow::area_bloco(&titulo);
    // A moldura abraça a linha inteira (área reconhecida de
    // 15 pra fonte 22 cortava o topo da letra, foto do
    // título maiúsculo): mesma área em hover, edição e
    // seleção, contendo a reconhecida sem deslocar x/largura.
    assert_eq!((area.x, area.largura), (titulo.area.x, titulo.area.largura));
    assert!(area.y <= titulo.area.y && area.baixo() >= titulo.area.baixo());
    assert_eq!(area.altura, titulo.formato.altura_linha());
    // Editou sem mudar o nº de linhas: mesma caixa exata —
    // a folga de quebra não alarga nem desloca a seleção
    // pós-edição (foto registrada: Aula 29 editada maior que
    // a prévia; a linha de baixo, sem editar, estava certa).
    titulo.texto = "Aula 29!".into();
    let editada = reflow::area_bloco(&titulo);
    assert_eq!(editada, area, "seleção pós-edição diferente do original");
    assert_eq!(reflow::linhas_bloco(&titulo), 1);
    // Ida e volta pelo editor arredonda em milésimos: não
    // é edição (documento não ganha ponto de alterado).
    let lidos = vec![TrechoEstilo {
        tamanho: Some(15.4004),
        ..titulo.trechos[0]
    }];
    assert!(trechos_equivalentes(&titulo.trechos, &lidos));
    let diferentes = vec![TrechoEstilo {
        tamanho: Some(16.0),
        ..titulo.trechos[0]
    }];
    assert!(!trechos_equivalentes(&titulo.trechos, &diferentes));
}

#[test]
fn caixa_inserida_editor_mesmo_tamanho_da_previa() {
    // 'opa blz' editando menor que a prévia: 0,99 é só pra
    // texto do documento na fonte equivalente.
    let formato = Formatacao::default();
    let mut caixa = bloco("opa blz", 220.0, 14.0, formato.clone());
    caixa.texto_original = String::new();
    assert_eq!(reflow::fator_tamanho_editor(&caixa, true), 1.0);
    let documento = bloco("opa blz", 220.0, 14.0, formato);
    assert_eq!(reflow::fator_tamanho_editor(&documento, true), 0.99);
    assert_eq!(reflow::fator_tamanho_editor(&documento, false), 1.0);
}

#[test]
fn titulo_ficha_editado_nao_quebra_na_previa() {
    // Título da ficha: área detectada 257, texto medido na
    // fonte da tela (negrito) mais largo que a área. Digitar
    // um fio a mais não pode quebrar em 2 na prévia o que o
    // editor mostra em 1; crescer de verdade quebra.
    let formato = Formatacao {
        tamanho: 18.0,
        negrito: true,
        nome_fonte: Some("Helvetica".into()),
        ..Formatacao::default()
    };
    let titulo = "Ficha de atendimento (fictícia)";
    let mut editado = bloco(titulo, 250.0, 18.0, formato.clone());
    editado.texto = format!("{titulo}x");
    assert_eq!(
        reflow::quebrar_paragrafo(&editado.texto, reflow::largura_bloco(&editado), &formato).len(),
        1,
        "título + x quebrou na prévia"
    );
    editado.texto = format!("{titulo} com muitas palavras a mais aqui");
    assert!(
        reflow::quebrar_paragrafo(&editado.texto, reflow::largura_bloco(&editado), &formato).len()
            > 1,
        "título que cresceu de verdade não quebrou"
    );
}

#[test]
fn rotulo_caixinha_caixa_igual_ao_texto() {
    // "Hidráulica": área detectada 52, texto medido na fonte
    // da tela mais largo — caixa acompanha o texto original
    // sem vazar, e digitar a mais não estica a caixa.
    let formato = Formatacao {
        tamanho: 12.0,
        nome_fonte: Some("Helvetica".into()),
        ..Formatacao::default()
    };
    let mut rotulo = bloco("Hidráulica", 52.0, 12.0, formato.clone());
    let medido = reflow::largura_texto("Hidráulica", &formato);
    let largura = reflow::area_bloco(&rotulo).largura;
    assert!(
        largura >= medido.min(52.0 + 12.0) - 0.01,
        "caixa {largura} menor que o texto {medido}"
    );
    rotulo.texto = "Hidráulicax".into();
    assert_eq!(reflow::area_bloco(&rotulo).largura, largura);
}

#[test]
fn subsets_mesma_familia_nao_se_sobrescrevem() {
    // Log registrado: Pango `file not found` na MamaeQueNosFaz.
    // Subset sem tabela de nomes tem família = nome do arquivo
    // temporário; subsets diferentes da mesma família precisam
    // de arquivos diferentes, e o mesmo conteúdo, do mesmo.
    use bigpdfeditor::fonte_tela::{hash_fonte, nome_temporario_fonte};
    let subset_a = b"subset-pagina-1";
    let subset_b = b"subset-pagina-3";
    let nome_a = nome_temporario_fonte(999, "MamaeQueNosFaz", hash_fonte(subset_a), "ttf");
    let nome_b = nome_temporario_fonte(999, "MamaeQueNosFaz", hash_fonte(subset_b), "ttf");
    let nome_a2 = nome_temporario_fonte(999, "MamaeQueNosFaz", hash_fonte(subset_a), "ttf");
    assert_ne!(nome_a, nome_b, "subsets diferentes, mesmo arquivo");
    assert_eq!(nome_a, nome_a2, "mesmo conteúdo, arquivo diferente");
    assert!(nome_a.starts_with("bigpdfeditor-fonte-999-MamaeQueNosFaz-"));
}

#[test]
fn caligrafia_duas_linhas_alarga_ate_caber_na_folha() {
    // "Esperamos que..." dos Poemas: 2 linhas no original,
    // fonte de tela mais larga quebrava em 3 com o teto de
    // 1,15×. Com a folha conhecida, alarga dentro dela.
    let formato = Formatacao {
        tamanho: 42.1,
        alinhamento: Alinhamento::Centro,
        ..Formatacao::default()
    };
    let texto = "Esperamos que \"Poemas com Caligrafia\" traga alegria e inspiração para sua casa!";
    let mut paragrafo = bloco(texto, 641.0, 86.0, formato.clone());
    paragrafo.area.x = 204.0;
    paragrafo.largura_pagina = 1056.0;
    // Medida falsa determinística: 18pt por caractere.
    let medir = |t: &str, _f: &Formatacao| t.chars().count() as f64 * 18.0;
    let largura = reflow::largura_bloco_com(&paragrafo, &medir);
    assert!(largura > 641.0 * 1.15, "teto antigo segurou: {largura}");
    assert!(largura <= 1056.0 - 48.0, "passou da folha: {largura}");
    let linhas =
        reflow::quebrar_paragrafo_medido(texto, largura, &formato, &|t| medir(t, &formato));
    assert_eq!(
        linhas.len(),
        2,
        "2 linhas viraram {}: {linhas:?}",
        linhas.len()
    );
    // Editado (um X no fim) continua em 2 na prévia/cópia.
    let mut editado = paragrafo.clone();
    editado.texto = format!("{texto}X");
    let largura_editado = reflow::largura_bloco_com(&editado, &medir);
    let linhas =
        reflow::quebrar_paragrafo_medido(&editado.texto, largura_editado, &formato, &|t| {
            medir(t, &formato)
        });
    assert_eq!(
        linhas.len(),
        2,
        "editado virou {}: {linhas:?}",
        linhas.len()
    );
    let (geo_x, geo_largura) = reflow::geometria_bloco_com(&editado, &medir);
    assert!((geo_x + geo_largura / 2.0 - (204.0 + 641.0 / 2.0)).abs() < 0.01);
}
