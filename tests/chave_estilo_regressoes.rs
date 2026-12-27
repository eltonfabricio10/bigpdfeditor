//! Regressões do critério do Elton (2026-12-27):
//! “vc tem que analisar tipo, tamanho, cor, peso, case”
//! e “algumas coisas perderam bloco provavelmente por
//! causa da maiuscula”. Chave completa de estilo na
//! segmentação, fusão de small caps só dentro da mesma
//! palavra, número/sigla/palavra separada com bloco
//! próprio. Dados fictícios.

use bigpdfeditor::modelo::*;
use bigpdfeditor::pdfium::{self, CorRgba, FonteTrecho, Trecho};

struct Seg {
    texto: &'static str,
    fonte: &'static str,
    peso: i32,
    tamanho: f64,
    cor: (u8, u8, u8),
    gap_antes: f64,
}

fn seg(texto: &'static str) -> Seg {
    Seg {
        texto,
        fonte: "Garamond",
        peso: 400,
        tamanho: 16.0,
        cor: (0, 0, 0),
        gap_antes: 8.0,
    }
}

/// Linha única com segmentos lado a lado; o texto do
/// bloco junta com espaço onde há vão de palavra e sem
/// espaço onde o vão é de letra (small caps picado).
fn linha(segmentos: Vec<Seg>) -> Vec<String> {
    let mut trechos = Vec::new();
    let mut texto = String::new();
    let mut x = 72.0;
    for (i, s) in segmentos.iter().enumerate() {
        if i > 0 {
            x += s.gap_antes;
            if s.gap_antes >= 6.0 {
                texto.push(' ');
            }
        }
        let largura = s.texto.chars().count() as f64 * 7.0 * s.tamanho / 16.0;
        let altura = s.tamanho * 0.7;
        trechos.push(Trecho {
            pagina: 0,
            indice_objeto: 0,
            texto: s.texto.into(),
            fonte: FonteTrecho {
                nome: s.fonte.into(),
                nome_completo: String::new(),
                familia: String::new(),
                embutida: true,
                peso: s.peso,
                flags: 0,
            },
            tamanho: s.tamanho,
            cor: CorRgba {
                r: s.cor.0,
                g: s.cor.1,
                b: s.cor.2,
                a: 255,
            },
            area: Retangulo::new(x, 114.0 - altura, largura, altura),
            invisivel: false,
            girado: false,
        });
        texto.push_str(s.texto);
        x += largura;
    }
    let formato = Formatacao {
        tamanho: 16.0,
        ..Formatacao::default()
    };
    let mut blocos = vec![Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(72.0, 100.0, x - 72.0, 16.0),
        texto_original: texto.clone(),
        texto,
        formato: formato.clone(),
        formato_original: formato,
        fonte_original: None,
        fonte_recurso: None,
        trechos: Vec::new(),
        trechos_originais: Vec::new(),
        deslocamento: (0.0, 0.0),
        largura_extra: 0.0,
        ordem_desenho: usize::MAX,
        largura_pagina: 612.0,
        quebras_originais: Vec::new(),
        ancoras_linhas: Vec::new(),
        marcado: false,
    }];
    pdfium::aplicar_fonte_real(&mut blocos, &trechos);
    blocos.iter().map(|b| b.texto.clone()).collect()
}

#[test]
fn chave_completa_separa_um_atributo_por_vez() {
    // Só tipo muda.
    assert_eq!(
        linha(vec![
            seg("casa"),
            Seg {
                fonte: "TimesNewRoman",
                ..seg("casa")
            }
        ]),
        vec!["casa", "casa"],
        "tipo diferente fundiu"
    );
    // Só tamanho muda.
    assert_eq!(
        linha(vec![
            seg("casa"),
            Seg {
                tamanho: 20.0,
                ..seg("casa")
            }
        ]),
        vec!["casa", "casa"],
        "tamanho diferente fundiu"
    );
    // Só cor muda.
    assert_eq!(
        linha(vec![
            seg("casa"),
            Seg {
                cor: (200, 0, 0),
                ..seg("casa")
            }
        ]),
        vec!["casa", "casa"],
        "cor diferente fundiu"
    );
    // Só peso muda (mesmo nome, 400 x 500).
    assert_eq!(
        linha(vec![
            seg("casa"),
            Seg {
                peso: 500,
                ..seg("casa")
            }
        ]),
        vec!["casa", "casa"],
        "peso diferente fundiu"
    );
    // Só caixa muda: palavra alta no meio é bloco próprio.
    assert_eq!(
        linha(vec![seg("casa"), seg("GRANDE"), seg("casa")]),
        vec!["casa", "GRANDE", "casa"],
        "caixa alta foi engolida"
    );
    // Sigla no meio da frase também.
    assert_eq!(
        linha(vec![seg("a"), seg("ONU"), seg("anunciou")]),
        vec!["a", "ONU", "anunciou"],
        "sigla foi engolida"
    );
    // Capitalizada de título/frase é caixa normal: não pica.
    assert_eq!(
        linha(vec![seg("Nossa"), seg("Senhora")]),
        vec!["Nossa Senhora"],
        "capitalizada picou"
    );
    // Número de lista cola na caixa normal.
    assert_eq!(
        linha(vec![seg("1."), seg("Quando"), seg("ouvir")]),
        vec!["1. Quando ouvir"],
        "marcador de lista picou"
    );
}

#[test]
fn small_caps_funde_so_dentro_da_palavra() {
    // Título do vídeo: A grande + ULA menor = AULA, e o
    // número vizinho volta a ter bloco próprio.
    assert_eq!(
        linha(vec![
            Seg {
                tamanho: 22.0,
                fonte: "Montserrat",
                peso: 700,
                ..seg("A")
            },
            Seg {
                tamanho: 15.4,
                fonte: "Montserrat",
                peso: 700,
                gap_antes: 1.0,
                ..seg("ULA")
            },
            Seg {
                tamanho: 22.0,
                fonte: "Montserrat",
                peso: 700,
                ..seg("29")
            },
        ]),
        vec!["AULA", "29"],
        "número engolido ou palavra picada"
    );
    // Palavras separadas em small caps: cada uma é bloco.
    assert_eq!(
        linha(vec![
            Seg {
                tamanho: 22.0,
                fonte: "Montserrat",
                peso: 700,
                ..seg("N")
            },
            Seg {
                tamanho: 15.4,
                fonte: "Montserrat",
                peso: 700,
                gap_antes: 1.0,
                ..seg("OSSA")
            },
            Seg {
                tamanho: 22.0,
                fonte: "Montserrat",
                peso: 700,
                ..seg("S")
            },
            Seg {
                tamanho: 15.4,
                fonte: "Montserrat",
                peso: 700,
                gap_antes: 1.0,
                ..seg("ENHORA")
            },
        ]),
        vec!["NOSSA", "SENHORA"],
        "palavra separada engolida"
    );
}

#[test]
fn opcao_de_caixa_vem_selecionada() {
    assert_eq!(caixa_do_texto("NOSSA SENHORA"), Some(0));
    assert_eq!(caixa_do_texto("nossa senhora"), Some(1));
    assert_eq!(caixa_do_texto("Há muitos anos. Era o ano."), Some(2));
    assert_eq!(caixa_do_texto("Nossa Senhora Aparecida"), Some(3));
    assert_eq!(caixa_do_texto("Primeiro"), Some(3));
    // Mista sem padrão: nenhuma acende, sem mentir.
    assert_eq!(caixa_do_texto("Maria APARECIDA Silva"), None);
    assert_eq!(caixa_do_texto("29"), None);
    assert_eq!(caixa_do_texto(""), None);
}

/// Foto do Elton (2026-12-27): título era uma linha só;
/// digitando até quebrar, a primeira linha fica a
/// original e o acréscimo desce — nada de derrubar a
/// última palavra nem cortar a primeira linha.
#[test]
fn titulo_uma_linha_cresce_pra_baixo_sem_mexer_na_primeira() {
    let original = "Termo de Admissao e Consentimento de Acolhimento";
    let formato = Formatacao {
        tamanho: 16.0,
        negrito: true,
        ..Formatacao::default()
    };
    let bloco = Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(82.0, 104.0, 430.0, 16.0),
        texto_original: original.into(),
        texto: format!("{original}oooooooooooo"),
        formato: formato.clone(),
        formato_original: formato.clone(),
        fonte_original: None,
        fonte_recurso: None,
        trechos: Vec::new(),
        trechos_originais: Vec::new(),
        deslocamento: (0.0, 0.0),
        largura_extra: 0.0,
        ordem_desenho: usize::MAX,
        largura_pagina: 595.0,
        quebras_originais: Vec::new(),
        ancoras_linhas: Vec::new(),
        marcado: false,
    };
    let linhas = bigpdfeditor::reflow::linhas_do_bloco(&bloco, 495.0, &formato, &|t| {
        bigpdfeditor::reflow::largura_texto(t, &formato)
    });
    assert_eq!(linhas.len(), 2, "{linhas:?}");
    assert_eq!(linhas[0].texto, original);
    assert_eq!(linhas[1].texto, "oooooooooooo");
}
