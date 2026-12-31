//! Testes de `texto_imagem.rs` (módulo pequeno).

#![allow(unused_imports)]
use super::*;

pub(in super::super) fn bloco(texto: &str, texto_original: &str) -> Bloco {
    let formato = Formatacao {
        tamanho: 12.0,
        cor: Cor::PRETO,
        ..Formatacao::default()
    };
    Bloco {
        pagina: 0,
        pagina_original: 0,
        // Pé em 144; altura 36 = 2 linhas de 15 na conta da cópia.
        area: Retangulo::new(56.0, 108.0, 483.0, 36.0),
        texto_original: texto_original.to_string(),
        texto: texto.to_string(),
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
pub(in super::super) fn delta_igual_conta_da_copia() {
    // Conta única com contexto: pilha segura (vizinho na
    // mesma coluna, respiro claro, sem obstáculo) empurra
    // pelo delta de linhas; sem vizinho, não empurra.
    let delta = |texto: &str, original: &str, linhas: usize, com_vizinho: bool| {
        let mut blocos = vec![bloco(texto, original)];
        if com_vizinho {
            let mut vizinho = bloco("vizinho\nabaixo", "vizinho\nabaixo");
            vizinho.area = Retangulo::new(56.0, 160.0, 483.0, 36.0);
            blocos.push(vizinho);
        }
        let estado = Estado {
            blocos,
            ..Estado::default()
        };
        reflow::delta_empurra(&estado, 0, linhas, (595.0, 842.0), &[])
    };
    // Corrigir sem mudar o nº de linhas não empurra nada.
    assert_eq!(delta("um\ndois!", "um\ndois", 2, true), 0.0);
    // Crescer 3 linhas na pilha segura empurra 3 alturas.
    assert_eq!(delta("a\nb\nc\nd\ne", "a\nb", 5, true), 45.0);
    // Encolher 1 linha puxa o vizinho pra cima.
    assert_eq!(delta("só uma", "a\nb", 1, true), -15.0);
    // Apagar o parágrafo inteiro não arrasta o vizinho.
    assert_eq!(delta("", "a\nb", 0, true), 0.0);
    assert_eq!(delta("   ", "a\nb", 0, true), 0.0);
    // Sem vizinho abaixo, nada pra empurrar.
    assert_eq!(delta("a\nb\nc\nd\ne", "a\nb", 5, false), 0.0);
    // Sem edição, sem delta.
    assert_eq!(delta("a\nb", "a\nb", 2, true), 0.0);
}

#[test]
pub(in super::super) fn deslocamento_usa_pe_do_bloco_como_copia() {
    let deltas = vec![DeltaBloco {
        indice: 0,
        pagina: 0,
        baixo: 144.0,
        delta: 45.0,
    }];
    assert_eq!(deslocamento_deltas(&deltas, 170.0, None, None), 45.0);
    assert_eq!(deslocamento_deltas(&deltas, 130.0, None, None), 0.0);
    // Folga de 2 pt igual à cópia: conteúdo logo abaixo desce.
    assert_eq!(deslocamento_deltas(&deltas, 142.0, None, None), 45.0);
    // O próprio bloco não se empurra.
    assert_eq!(deslocamento_deltas(&deltas, 170.0, Some(0), None), 0.0);
}

#[test]
pub(in super::super) fn segmentos_acumulam_cortes() {
    let cortes = vec![
        Corte {
            y: 146.0,
            delta: 45.0,
        },
        Corte {
            y: 300.0,
            delta: -15.0,
        },
    ];
    assert_eq!(
        segmentos_de(&cortes, 842.0),
        vec![
            Segmento {
                y0: 0.0,
                y1: 146.0,
                desloc: 0.0
            },
            Segmento {
                y0: 146.0,
                y1: 300.0,
                desloc: 45.0
            },
            Segmento {
                y0: 300.0,
                y1: 842.0,
                desloc: 30.0
            },
        ]
    );
    // Dois cortes no mesmo lugar somam.
    let cortes = vec![
        Corte {
            y: 146.0,
            delta: 45.0,
        },
        Corte {
            y: 146.0,
            delta: 15.0,
        },
    ];
    assert_eq!(segmentos_de(&cortes, 842.0)[1].desloc, 60.0);
    // Corte além da folha é preso na folha.
    let deltas = vec![DeltaBloco {
        indice: 0,
        pagina: 0,
        baixo: 900.0,
        delta: 45.0,
    }];
    assert_eq!(cortes_de(&deltas, 842.0)[0].y, 842.0);
    // Corte no pé do bloco: linha colada abaixo desce junto.
    let deltas = vec![DeltaBloco {
        indice: 0,
        pagina: 0,
        baixo: 144.0,
        delta: 45.0,
    }];
    assert_eq!(cortes_de(&deltas, 842.0)[0].y, 144.0);
}

/// Página sintética 200x400: fundo, linhas horizontais e
/// retângulos dados, pra conferir pixel a pixel onde cada
/// coisa foi parar na prévia.
pub(in super::super) fn pagina_sintetica(
    fundo: (f64, f64, f64),
    desenhos: &[((f64, f64, f64), Retangulo)],
) -> cairo::ImageSurface {
    let superficie = cairo::ImageSurface::create(cairo::Format::ARgb32, 200, 400).unwrap();
    let contexto = cairo::Context::new(&superficie).unwrap();
    contexto.set_source_rgb(fundo.0, fundo.1, fundo.2);
    let _ = contexto.paint();
    for (cor, area) in desenhos {
        contexto.set_source_rgb(cor.0, cor.1, cor.2);
        contexto.rectangle(area.x, area.y, area.largura, area.altura);
        let _ = contexto.fill();
    }
    superficie.flush();
    superficie
}

pub(in super::super) fn pintar_previa(
    original: &mut cairo::ImageSurface,
    cortes: &[Corte],
    restauracoes: &[Restauracao],
) -> cairo::ImageSurface {
    let previa = preparar_previa(original, cortes, 400.0, 1.0, Vec::new());
    let destino = cairo::ImageSurface::create(cairo::Format::ARgb32, 248, 448).unwrap();
    let contexto = cairo::Context::new(&destino).unwrap();
    contexto.set_source_rgb(0.55, 0.56, 0.58);
    let _ = contexto.paint();
    pintar_fundo(
        &contexto,
        original,
        Some(&previa),
        restauracoes,
        &[],
        200.0,
        400.0,
        1.0,
    );
    destino.flush();
    destino
}

/// Pixel em coordenadas da página (sem a margem da folha).
pub(in super::super) fn pixel(
    superficie: &mut cairo::ImageSurface,
    x: i32,
    y: i32,
) -> (u8, u8, u8) {
    let passo = superficie.stride();
    let dados = superficie.data().unwrap();
    let i = ((y + MARGEM_FOLHA as i32) * passo + (x + MARGEM_FOLHA as i32) * 4) as usize;
    (dados[i + 2], dados[i + 1], dados[i])
}

pub(in super::super) fn perto(cor: (u8, u8, u8), esperado: (u8, u8, u8)) -> bool {
    (cor.0 as i32 - esperado.0 as i32).abs() <= 8
        && (cor.1 as i32 - esperado.1 as i32).abs() <= 8
        && (cor.2 as i32 - esperado.2 as i32).abs() <= 8
}

pub(in super::super) const PRETO: (f64, f64, f64) = (0.0, 0.0, 0.0);
pub(in super::super) const BRANCO: (f64, f64, f64) = (1.0, 1.0, 1.0);

#[test]
pub(in super::super) fn linha_e_tabela_descem_junto_ao_crescer() {
    // Linha acima do corte (y=100), linha da "tabela" abaixo
    // (y=170) e borda vertical atravessando o corte.
    let mut original = pagina_sintetica(
        BRANCO,
        &[
            (PRETO, Retangulo::new(20.0, 99.0, 160.0, 2.0)),
            (PRETO, Retangulo::new(20.0, 169.0, 160.0, 2.0)),
            (PRETO, Retangulo::new(49.0, 100.0, 2.0, 200.0)),
        ],
    );
    let cortes = vec![Corte {
        y: 146.0,
        delta: 45.0,
    }];
    let mut tela = pintar_previa(&mut original, &cortes, &[]);
    // Acima do corte, nada se mexe.
    assert!(perto(pixel(&mut tela, 100, 100), (0, 0, 0)));
    // A linha de baixo desceu exatamente o delta.
    assert!(perto(pixel(&mut tela, 100, 215), (0, 0, 0)));
    assert!(perto(pixel(&mut tela, 100, 170), (255, 255, 255)));
    // O vão é fundo, e a borda vertical atravessa o vão.
    assert!(perto(pixel(&mut tela, 100, 180), (255, 255, 255)));
    assert!(perto(pixel(&mut tela, 50, 180), (0, 0, 0)));
}

#[test]
pub(in super::super) fn encolher_puxa_pra_cima_e_limpa_o_pe() {
    let mut original = pagina_sintetica(
        BRANCO,
        &[
            (PRETO, Retangulo::new(20.0, 99.0, 160.0, 2.0)),
            (PRETO, Retangulo::new(20.0, 169.0, 160.0, 2.0)),
            (PRETO, Retangulo::new(20.0, 379.0, 160.0, 2.0)),
        ],
    );
    let cortes = vec![Corte {
        y: 146.0,
        delta: -30.0,
    }];
    let mut tela = pintar_previa(&mut original, &cortes, &[]);
    assert!(perto(pixel(&mut tela, 100, 100), (0, 0, 0)));
    assert!(perto(pixel(&mut tela, 100, 140), (0, 0, 0)));
    assert!(perto(pixel(&mut tela, 100, 170), (255, 255, 255)));
    // Rodapé subiu junto; o pé da folha é fundo, não a
    // página velha repetida.
    assert!(perto(pixel(&mut tela, 100, 350), (0, 0, 0)));
    assert!(perto(pixel(&mut tela, 100, 390), (255, 255, 255)));
}

#[test]
pub(in super::super) fn estouro_some_na_margem_de_baixo() {
    // Altura 400, margem de baixo 36: limite em 364.
    let mut original = pagina_sintetica(
        BRANCO,
        &[
            (PRETO, Retangulo::new(20.0, 169.0, 160.0, 2.0)),
            (PRETO, Retangulo::new(20.0, 299.0, 160.0, 2.0)),
        ],
    );
    let cortes = vec![Corte {
        y: 146.0,
        delta: 150.0,
    }];
    let mut tela = pintar_previa(&mut original, &cortes, &[]);
    // Linha que ainda cabe desceu.
    assert!(perto(pixel(&mut tela, 100, 320), (0, 0, 0)));
    // Linha que estourou foi pra página nova: não aparece
    // espremida no rodapé nem atravessa a margem.
    assert!(perto(pixel(&mut tela, 100, 380), (255, 255, 255)));
    assert!(perto(pixel(&mut tela, 100, 395), (255, 255, 255)));
}

#[test]
pub(in super::super) fn fundo_colorido_preenche_o_vao() {
    let fundo = (0.9, 0.85, 0.7);
    let mut original = pagina_sintetica(fundo, &[(PRETO, Retangulo::new(20.0, 169.0, 160.0, 2.0))]);
    let cortes = vec![Corte {
        y: 146.0,
        delta: 45.0,
    }];
    let mut tela = pintar_previa(&mut original, &cortes, &[]);
    let esperado = (230, 217, 179);
    assert!(perto(pixel(&mut tela, 100, 180), esperado));
    assert!(perto(pixel(&mut tela, 100, 215), (0, 0, 0)));
}

#[test]
pub(in super::super) fn imagem_atravessando_corte_fica_inteira_no_lugar() {
    // Imagem vermelha com topo acima do pé do parágrafo:
    // na cópia ela não desce; na tela não pode partir.
    let area_imagem = Retangulo::new(140.0, 120.0, 40.0, 80.0);
    let mut original = pagina_sintetica(
        BRANCO,
        &[
            ((1.0, 0.0, 0.0), area_imagem),
            (PRETO, Retangulo::new(20.0, 169.0, 100.0, 2.0)),
        ],
    );
    let cortes = vec![Corte {
        y: 146.0,
        delta: 45.0,
    }];
    let restauracoes = vec![Restauracao {
        faixas: vec![area_imagem],
        desloc_topo: 0.0,
        desloc_pe: 45.0,
        cobrir_inteiro: false,
    }];
    let mut tela = pintar_previa(&mut original, &cortes, &restauracoes);
    // Inteira no lugar original, sem rabo deslocado embaixo.
    assert!(perto(pixel(&mut tela, 160, 130), (255, 0, 0)));
    assert!(perto(pixel(&mut tela, 160, 190), (255, 0, 0)));
    assert!(perto(pixel(&mut tela, 160, 220), (255, 255, 255)));
    // E o resto abaixo do parágrafo desceu normalmente.
    assert!(perto(pixel(&mut tela, 60, 215), (0, 0, 0)));
}

#[test]
pub(in super::super) fn cor_de_cobertura_e_a_da_celula() {
    // Célula azul no meio da página branca: a cobertura do
    // parágrafo dentro dela tem que ser azul, não branca.
    let mut original = pagina_sintetica(
        BRANCO,
        &[((0.2, 0.4, 0.9), Retangulo::new(40.0, 100.0, 120.0, 80.0))],
    );
    // Linha amostrada atravessa a célula (120 de 200 px):
    // dominante é o azul da célula.
    let cor = cor_fundo_perto(&mut original, 120.0, 150.0, 1.0).unwrap();
    assert!(perto(
        (
            (cor.0 * 255.0) as u8,
            (cor.1 * 255.0) as u8,
            (cor.2 * 255.0) as u8
        ),
        (51, 102, 230)
    ));
    // Longe da célula, fundo branco.
    let cor = cor_fundo_perto(&mut original, 250.0, 280.0, 1.0).unwrap();
    assert!(perto(
        (
            (cor.0 * 255.0) as u8,
            (cor.1 * 255.0) as u8,
            (cor.2 * 255.0) as u8
        ),
        (255, 255, 255)
    ));
}

/// Medição manual: `cargo test --release --bin bigpdfeditor
/// medir_previa -- --ignored --nocapture`. Compara pintar a
/// página original com pintar a prévia em faixas (preparar +
/// pintar), em A4 nos zooms usuais.
#[test]
#[ignore]
pub(in super::super) fn medir_previa() {
    for zoom in [1.0f64, 1.5, 2.0, 4.0] {
        let (largura, altura) = (595.0, 842.0);
        let w = (largura * zoom) as i32;
        let h = (altura * zoom) as i32;
        let mut original = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).unwrap();
        {
            let contexto = cairo::Context::new(&original).unwrap();
            contexto.set_source_rgb(1.0, 1.0, 1.0);
            let _ = contexto.paint();
            contexto.scale(zoom, zoom);
            contexto.set_source_rgb(0.0, 0.0, 0.0);
            for i in 0..40 {
                contexto.rectangle(56.0, 80.0 + i as f64 * 18.0, 483.0, 2.0);
                let _ = contexto.fill();
            }
        }
        original.flush();
        let destino = cairo::ImageSurface::create(cairo::Format::ARgb32, w + 48, h + 48).unwrap();
        let cortes = vec![Corte {
            y: 146.0,
            delta: 45.0,
        }];
        let repeticoes = 200;
        let inicio = std::time::Instant::now();
        for _ in 0..repeticoes {
            let contexto = cairo::Context::new(&destino).unwrap();
            pintar_fundo(&contexto, &original, None, &[], &[], largura, altura, zoom);
            destino.flush();
        }
        let sem_previa = inicio.elapsed().as_secs_f64() * 1000.0 / repeticoes as f64;
        let inicio = std::time::Instant::now();
        for _ in 0..repeticoes {
            let previa = preparar_previa(&mut original, &cortes, altura, zoom, Vec::new());
            let contexto = cairo::Context::new(&destino).unwrap();
            pintar_fundo(
                &contexto,
                &original,
                Some(&previa),
                &[],
                &[],
                largura,
                altura,
                zoom,
            );
            destino.flush();
        }
        let com_previa = inicio.elapsed().as_secs_f64() * 1000.0 / repeticoes as f64;
        println!("zoom {zoom}: fundo original {sem_previa:.3} ms, com previa {com_previa:.3} ms");
    }
}

#[test]
pub(in super::super) fn texto_linha_unica_editado_fica_alinhado_a_moldura() {
    assert_eq!(
        x_alinhado_na_moldura(50.0, 400.0, Alinhamento::Esquerda, 380.0),
        50.0
    );
    assert_eq!(
        x_alinhado_na_moldura(50.0, 400.0, Alinhamento::Centro, 380.0),
        60.0
    );
    assert_eq!(
        x_alinhado_na_moldura(50.0, 400.0, Alinhamento::Direita, 380.0),
        70.0
    );
    // Mesmo quando a largura real é um pouco maior que a moldura,
    // o centro permanece alinhado ao centro da moldura.
    assert_eq!(
        x_alinhado_na_moldura(50.0, 400.0, Alinhamento::Centro, 420.0),
        40.0
    );
}
