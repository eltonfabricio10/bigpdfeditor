//! Fidelidade pós-edição (2026-12-25): reconhecer fielmente
//! a página, seja o que for, e editar/preencher sem quebrar
//! nada. Editar um caractere mantendo linhas/espaçamento
//! não empurra vizinho, justificado continua justificado,
//! título centrado não ganha recuo, campo preenchido e
//! caixinha marcada voltam ao reabrir a cópia. Dados
//! fictícios.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf, pdf_copia, pdf_teste, reflow};
use std::path::PathBuf;

fn pasta(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-fidelidade-{nome}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

fn bloco(texto: &str, formato: Formatacao, altura: f64) -> Bloco {
    Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 100.0, 400.0, altura),
        texto_original: texto.to_string(),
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
fn editar_mantendo_linhas_nao_empurra_com_qualquer_espacamento() {
    // Entrelinha apertada (verso) e larga: a conta antiga
    // comparava com entrelinha simples genérica e empurrava
    // a página inteira ao corrigir um caractere.
    for espacamento in [0.5, 0.73, 1.09, 1.5] {
        let formato = Formatacao {
            tamanho: 15.0,
            espacamento_linhas: espacamento,
            ..Formatacao::default()
        };
        let passo = formato.altura_linha();
        let mut b = bloco(
            "Primeira linha do parágrafo de teste aqui\nSegunda linha do mesmo parágrafo",
            formato,
            passo + 13.5,
        );
        b.texto.push('!');
        let estado = Estado {
            blocos: vec![b],
            ..Estado::default()
        };
        assert_eq!(
            reflow::delta_empurra(&estado, 0, 2, (595.0, 842.0), &[]),
            0.0,
            "espacamento {espacamento} empurrou sem linha nova"
        );
        // Linha a mais sem vizinho abaixo também não
        // empurra: não há pilha segura pra deslocar.
        assert_eq!(
            reflow::delta_empurra(&estado, 0, 3, (595.0, 842.0), &[]),
            0.0
        );
    }
}

#[test]
fn posicao_linha_mesma_conta_previa_e_copia() {
    assert_eq!(
        reflow::posicao_linha(Alinhamento::Esquerda, 400.0, 300.0, 5, false),
        (0.0, 0.0)
    );
    assert_eq!(
        reflow::posicao_linha(Alinhamento::Centro, 400.0, 300.0, 5, false),
        (50.0, 0.0)
    );
    assert_eq!(
        reflow::posicao_linha(Alinhamento::Direita, 400.0, 300.0, 5, false),
        (100.0, 0.0)
    );
    // Justificado distribui a folga nos espaços; última
    // linha não distribui.
    assert_eq!(
        reflow::posicao_linha(Alinhamento::Justificado, 400.0, 300.0, 5, false),
        (0.0, 20.0)
    );
    assert_eq!(
        reflow::posicao_linha(Alinhamento::Justificado, 400.0, 300.0, 5, true),
        (0.0, 0.0)
    );
    // Base única: redesenhar não nasce abaixo do original.
    assert_eq!(reflow::base_linha(100.0, 12.0), 109.0);
}

fn linha(texto: &str, x: f64, y: f64, largura: f64) -> LinhaTexto {
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(x, y, largura, 14.0),
        tamanho: 12.0,
    }
}

#[test]
fn titulo_centrado_sem_recuo_e_justificado_com_recuo() {
    // Título centrado de 2 linhas ganhava recuo de 65 pt da
    // diferença entre as linhas e pulava ao editar.
    let titulo = vec![
        linha("GABARITO OFICIAL", 220.0, 100.0, 170.0),
        linha("Processo Seletivo - Vestibular", 162.0, 118.0, 286.0),
        linha("Texto corrido da página aqui embaixo.", 72.0, 180.0, 468.0),
    ];
    let blocos = deteccao::blocos_com_padroes_largura(
        0,
        &titulo,
        612.0,
        &bigpdfeditor::memoria_padroes::MemoriaPadroes::default(),
    );
    let titulo = &blocos[0];
    assert_eq!(titulo.formato.alinhamento, Alinhamento::Centro);
    assert_eq!(titulo.formato.recuo_primeira_linha, 0.0);

    // Justificado com recuo de verdade mantém o recuo.
    let paragrafo = vec![
        linha(
            "Há muitos anos, no Brasil, quando o país",
            108.0,
            100.0,
            431.0,
        ),
        linha(
            "ainda vivia o tempo dos pescadores no rio",
            72.0,
            120.0,
            467.0,
        ),
        linha("e da pequena imagem encontrada no rio.", 72.0, 140.0, 300.0),
    ];
    let blocos = deteccao::blocos_com_padroes_largura(
        0,
        &paragrafo,
        612.0,
        &bigpdfeditor::memoria_padroes::MemoriaPadroes::default(),
    );
    assert_eq!(blocos[0].formato.alinhamento, Alinhamento::Justificado);
    assert!(blocos[0].formato.recuo_primeira_linha > 30.0);
}

fn linhas_ficha(com_valor: bool) -> Vec<LinhaTexto> {
    let mut linhas = vec![
        linha("Nome:", 56.0, 119.0, 34.0),
        linha("Endereço:", 56.0, 155.0, 62.0),
        linha("[ ] Elétrica", 56.0, 329.0, 80.0),
        linha("[ ] Hidráulica", 180.0, 329.0, 90.0),
    ];
    if com_valor {
        linhas.insert(1, linha("Maria Teste", 150.0, 119.0, 55.0));
    }
    linhas
}

#[test]
fn campo_e_caixinha_voltam_ao_reabrir_a_copia() {
    let pasta = pasta("campo");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();

    let linhas = linhas_ficha(false);
    let mut blocos = deteccao::blocos(0, &linhas);
    let detectados = deteccao_pdf::detectar_completo(
        &original,
        None,
        0,
        &linhas,
        595.0,
        Formatacao::default(),
        &mut blocos,
    );
    let mut estado = Estado {
        campos: detectados.campos,
        caixinhas: detectados.caixinhas,
        ..Estado::default()
    };
    assert!(!estado.campos.is_empty() && !estado.caixinhas.is_empty());
    estado.campos[0].texto = "Maria Teste".into();
    estado.caixinhas[0].marcada = true;
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();

    // Reabrir: valor volta no campo (não texto solto com
    // campo vazio por cima) e X volta marcado.
    let linhas = linhas_ficha(true);
    let mut blocos = deteccao::blocos(0, &linhas);
    let relido = deteccao_pdf::detectar_completo(
        &copia,
        None,
        0,
        &linhas,
        595.0,
        Formatacao::default(),
        &mut blocos,
    );
    assert_eq!(relido.campos[0].texto, "Maria Teste");
    assert!(relido.campos[0].valor_no_fluxo);
    assert!(relido.caixinhas[0].marcada);
    assert!(relido.caixinhas[0].marcada_original);

    // Salvar a cópia reaberta sem mexer não duplica valor
    // nem X: relendo de novo continua um de cada.
    let estado2 = Estado {
        campos: relido.campos,
        caixinhas: relido.caixinhas,
        ..Estado::default()
    };
    let copia2 = pasta.join("copia2.pdf");
    pdf_copia::salvar_copia(&copia, &copia2, &estado2).unwrap();
    let mut blocos = deteccao::blocos(0, &linhas);
    let relido2 = deteccao_pdf::detectar_completo(
        &copia2,
        None,
        0,
        &linhas,
        595.0,
        Formatacao::default(),
        &mut blocos,
    );
    assert_eq!(relido2.campos[0].texto, "Maria Teste");
    assert!(relido2.caixinhas[0].marcada);
}

#[test]
fn titulo_centrado_curto_que_cresce_expande_sem_quebrar() {
    // Vídeo registrado (Aula 29): digitar palavras num título
    // centrado curto quebrava na caixa estreita, vazava pra
    // direita editando e empurrava a página ao sair. A caixa
    // expande ancorada no centro até caber na folha.
    let formato = Formatacao {
        tamanho: 22.0,
        alinhamento: Alinhamento::Centro,
        ..Formatacao::default()
    };
    let mut b = bloco("AULA 29", formato, 16.2);
    b.area = Retangulo::new(263.3, 89.3, 84.4, 16.2);
    b.largura_pagina = 612.0;
    b.texto = "AULA 29 teste de editar".to_string();
    assert_eq!(reflow::linhas_bloco(&b), 1);
    assert_eq!(
        reflow::delta_empurra(
            &Estado {
                blocos: vec![b.clone()],
                ..Estado::default()
            },
            0,
            1,
            (612.0, 792.0),
            &[]
        ),
        0.0
    );
    let (x, largura) = reflow::geometria_bloco(&b);
    assert!(largura > 200.0, "largura {largura}");
    // Centro preservado: expande pros dois lados.
    assert!(((x + largura / 2.0) - (263.3 + 84.4 / 2.0)).abs() < 0.01);
    let area = reflow::area_bloco(&b);
    let tinta = reflow::largura_texto(&b.texto, &b.formato);
    assert!(area.largura >= tinta + 1.99 && area.largura <= tinta + 2.01);
    assert!((area.x + area.largura / 2.0 - (x + largura / 2.0)).abs() < 0.01);
}

#[test]
fn linha_unica_que_nao_cabe_na_folha_quebra_sem_empurrar() {
    // Título longo à esquerda + palavras: nem expandindo
    // até a margem cabe — quebra dentro da caixa, sem
    // empurrar o vizinho (Participações do vídeo).
    let formato = Formatacao {
        tamanho: 22.0,
        alinhamento: Alinhamento::Esquerda,
        ..Formatacao::default()
    };
    let mut b = bloco("PARTICIPACOES COMBINADAS ANTES DA CONTACAO", formato, 19.2);
    b.area = Retangulo::new(82.1, 403.5, 448.8, 19.2);
    b.largura_pagina = 612.0;
    b.texto.push_str(" teste de editar");
    let linhas = reflow::linhas_bloco(&b);
    assert_eq!(linhas, 2);
    assert_eq!(
        reflow::delta_empurra(
            &Estado {
                blocos: vec![b.clone()],
                ..Estado::default()
            },
            0,
            linhas,
            (612.0, 792.0),
            &[]
        ),
        0.0
    );
    // Um caractere a mais continua numa linha só.
    let mut c = b.clone();
    c.texto = format!("{}x", c.texto_original);
    assert_eq!(reflow::linhas_bloco(&c), 1);
    assert_eq!(
        reflow::delta_empurra(
            &Estado {
                blocos: vec![c],
                ..Estado::default()
            },
            0,
            1,
            (612.0, 792.0),
            &[]
        ),
        0.0
    );
}

#[test]
fn round_trip_edicao_preserva_nao_editado_e_tipografia() {
    if !bigpdfeditor::pdfium::disponivel() {
        eprintln!("sem PDFium: pulando");
        return;
    }
    let dir = pasta("round-trip-tipografia");
    let original = dir.join("original.pdf");
    let copia = dir.join("copia.pdf");
    pdf_teste::criar_ficha(&original).unwrap();

    let ler_blocos = |caminho: &std::path::Path| {
        let doc = bigpdfeditor::pdfium::Documento::abrir(caminho, None).unwrap();
        let trechos = doc.trechos(0).unwrap();
        let linhas = bigpdfeditor::pdfium::linhas_de_trechos(&trechos);
        let mut blocos = deteccao::blocos(0, &linhas);
        deteccao_pdf::herdar_fontes(caminho, 0, &mut blocos);
        blocos
    };

    let mut blocos = ler_blocos(&original);
    assert!(blocos.len() >= 2, "fixture precisa de ao menos 2 blocos");

    let intacto_idx = blocos.len() - 1;
    let intacto_antes = blocos[intacto_idx].clone();
    let formato_editado = blocos[0].formato.clone();
    let texto_novo = format!("{} OK", blocos[0].texto_original);
    blocos[0].texto = texto_novo;
    assert_eq!(blocos[0].formato, formato_editado);

    let estado = Estado {
        blocos,
        ..Estado::default()
    };
    pdf_copia::salvar_copia(&original, &copia, &estado).expect("salvar cópia falhou");

    let reaberto = ler_blocos(&copia);
    let achou_editado = reaberto
        .iter()
        .find(|b| b.texto.contains("OK"))
        .expect("bloco editado não voltou após round-trip");
    assert_eq!(achou_editado.formato.cor, formato_editado.cor);
    assert!(
        (achou_editado.formato.tamanho - formato_editado.tamanho).abs() < 0.5,
        "tamanho mudou: antes={} depois={}",
        formato_editado.tamanho,
        achou_editado.formato.tamanho
    );

    let achou_intacto = reaberto
        .iter()
        .find(|b| b.texto.trim() == intacto_antes.texto.trim())
        .expect("bloco não editado desapareceu após round-trip");
    assert_eq!(achou_intacto.formato.cor, intacto_antes.formato.cor);
    assert!(
        (achou_intacto.area.x - intacto_antes.area.x).abs() < 1.0
            && (achou_intacto.area.y - intacto_antes.area.y).abs() < 1.0,
        "posição do bloco não editado mudou: antes={:?} depois={:?}",
        intacto_antes.area,
        achou_intacto.area
    );
}
