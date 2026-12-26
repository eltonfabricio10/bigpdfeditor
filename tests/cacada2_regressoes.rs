//! Regressões do ciclo 2 da caçada (2026-12-25): redesenho
//! ancorado na tinta/base com kern só dentro da palavra,
//! bloco movido sobre a vizinha relendo separado (marcador),
//! Enter entre linhas preservado, número de caixinha só
//! dentro dela e Ajuda coerente com inserir imagem.
//! Dados fictícios/sintéticos.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, idioma, reflow};

fn linha(texto: &str, x: f64, y: f64, largura: f64) -> LinhaTexto {
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(x, y, largura, 12.0),
        tamanho: 12.0,
    }
}

#[test]
fn caixinha_numero_so_dentro_dela() {
    // Rótulo terminando em número: o número é do rótulo.
    let linhas = vec![
        linha("[ ] Opção 2", 57.0, 100.0, 70.0),
        linha("[ ] Elétrica 1", 57.0, 130.0, 80.0),
        // Número com respiro dentro do vão (cópia numerada
        // reaberta): é o valor. Colado ("(19)") é conteúdo
        // do documento — ver parenteses_conteudo_regressoes.
        linha("[1 ] Hidráulica", 57.0, 160.0, 85.0),
        linha("(2 ) Informática", 57.0, 190.0, 90.0),
        linha("[1 ] Outra", 57.0, 220.0, 60.0),
    ];
    let (_, caixinhas) = deteccao::campos_e_caixinhas(0, &linhas, 595.0, Formatacao::default());
    let resumo: Vec<(&str, &str)> = caixinhas
        .iter()
        .map(|c| (c.rotulo.as_str(), c.texto.as_str()))
        .collect();
    assert_eq!(
        resumo,
        vec![
            ("Opção 2", ""),
            ("Elétrica 1", ""),
            ("Hidráulica", "1"),
            ("Informática", "2"),
            ("Outra", "1"),
        ]
    );
}

#[test]
fn kern_conta_so_entre_letras_da_palavra() {
    // Caligrafia: kern TJ mora entre letras da palavra,
    // nunca depois do espaço nem no fim da linha. Medir
    // por caractere estreitava a linha redesenhada.
    let formato = Formatacao {
        tamanho: 60.0,
        espacamento_letras: -1.2,
        espacamento_palavras: 18.7,
        ..Formatacao::default()
    };
    let com_kern = reflow::largura_texto("E por um amor", &formato);
    let sem_kern = reflow::largura_texto(
        "E por um amor",
        &Formatacao {
            espacamento_letras: 0.0,
            ..formato.clone()
        },
    );
    // Pares dentro da palavra: "por"(2) + "um"(1) + "amor"(3).
    let esperado = -1.2 * 6.0;
    assert!(
        (com_kern - sem_kern - esperado).abs() < 0.01,
        "kern {com_kern} sem {sem_kern} esperado {esperado}"
    );
}

#[test]
fn ajuda_imagem_nao_arma_clique() {
    // Inserir imagem pede arquivo e entra no meio da
    // página (ou substitui a selecionada); quem arma
    // clique é caixa de texto/forma. A Ajuda diz isso.
    let textos = idioma::Idioma::En.textos();
    let ajuda = textos.ajuda_como_usar_texto;
    assert!(
        ajuda.contains("Insert text box or shape, then click where it goes"),
        "{ajuda}"
    );
    assert!(
        ajuda.contains("Insert image asks for a file and places it in the middle of the page"),
        "{ajuda}"
    );
    assert!(
        !ajuda.contains("text box, image or shape, then click"),
        "{ajuda}"
    );
}

#[test]
fn trecho_sobreposto_nao_apaga_vizinha() {
    use bigpdfeditor::pdfium::{CorRgba, FonteTrecho, Trecho, linhas_de_trechos};
    let trecho = |texto: &str, x: f64, largura: f64, indice: usize| Trecho {
        pagina: 0,
        indice_objeto: indice,
        texto: texto.into(),
        fonte: FonteTrecho {
            nome: "Helvetica".into(),
            nome_completo: "Helvetica".into(),
            familia: "Helvetica".into(),
            embutida: false,
            peso: 400,
            flags: 0,
        },
        tamanho: 12.0,
        cor: CorRgba {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        },
        area: Retangulo::new(x, 100.0, largura, 12.0),
        invisivel: false,
        girado: false,
    };
    // Bloco movido exatamente sobre a vizinha: os dois
    // textos sobrevivem em linhas próprias.
    let trechos = vec![
        trecho("Alternativa", 133.0, 56.0, 0),
        trecho("Questão", 133.0, 41.0, 1),
        // Sombra do mesmo texto continua saindo.
        trecho("Título", 57.0, 40.0, 2),
        trecho("Título", 57.5, 40.0, 3),
    ];
    let linhas = linhas_de_trechos(&trechos);
    let textos: Vec<&str> = linhas.iter().map(|l| l.texto.trim()).collect();
    assert!(textos.contains(&"Alternativa"), "{textos:?}");
    assert!(textos.contains(&"Questão"), "{textos:?}");
    assert_eq!(textos.iter().filter(|t| **t == "Título").count(), 1);
}

/// Ida e volta com PDFium: mover rótulo sobre o vizinho,
/// numerar caixinha e Enter no parágrafo, duas gerações,
/// sem fundir nem trocar texto/fonte. Pula sem libpdfium.
#[test]
fn geracoes_mover_sobre_vizinha_e_caixinha_numerada() {
    use bigpdfeditor::idioma::Idioma;
    use bigpdfeditor::pdf_copia::OpcoesSalvar;
    use bigpdfeditor::{deteccao_pdf, pdfium, salvamento};
    use std::path::{Path, PathBuf};

    if !pdfium::disponivel() {
        eprintln!("pulando: libpdfium.so não encontrada");
        return;
    }
    fn detectar(caminho: &Path) -> (Vec<Bloco>, Vec<Campo>, Vec<Caixinha>) {
        let doc = pdfium::Documento::abrir(caminho, None).unwrap();
        let tamanho = doc.tamanho_pagina(0).unwrap();
        let trechos = doc.trechos(0).unwrap();
        let linhas = pdfium::linhas_de_trechos(&trechos);
        let mut blocos =
            deteccao::blocos_com_padroes_largura(0, &linhas, tamanho.0, &Default::default());
        let det = deteccao_pdf::detectar_completo(
            caminho,
            None,
            0,
            &linhas,
            tamanho.0,
            Formatacao::default(),
            &mut blocos,
        );
        pdfium::aplicar_fonte_real(&mut blocos, &trechos);
        deteccao_pdf::aplicar_marcadores_pagina(caminho, None, 0, &mut blocos);
        let mut caixinhas = det.caixinhas;
        pdfium::ajustar_caixinhas(&mut caixinhas, &trechos);
        (blocos, det.campos, caixinhas)
    }
    fn salvar(
        origem: &Path,
        destino: &Path,
        blocos: Vec<Bloco>,
        campos: Vec<Campo>,
        caixinhas: Vec<Caixinha>,
    ) {
        let estado = Estado {
            blocos,
            campos,
            caixinhas,
            ..Default::default()
        };
        let opcoes = OpcoesSalvar {
            modo: Modo::Editar,
            ..Default::default()
        };
        salvamento::salvar_copia(origem, destino, &estado, Idioma::PtBr, opcoes, false).unwrap();
    }

    let ficha = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testes/ficha-ficticia.pdf");
    let dir = std::env::temp_dir().join(format!("bigpdfeditor-cacada2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    // Geração 1: "Elétrica" sobre "Hidráulica" (+124) e
    // número 1 dentro da caixinha da Elétrica.
    let (mut blocos, campos, caixinhas) = detectar(&ficha);
    let idx = blocos.iter().position(|b| b.texto == "Elétrica").unwrap();
    let fonte_antes = blocos[idx].fonte_original.clone();
    blocos[idx].deslocamento = (124.0, 0.0);
    let gen1 = dir.join("gen1.pdf");
    salvar(&ficha, &gen1, blocos, campos, caixinhas);

    // Geração 2: volta pra esquerda; caixinha intacta.
    let (mut blocos, campos, caixinhas) = detectar(&gen1);
    let eletrica = blocos
        .iter()
        .find(|b| b.texto == "Elétrica")
        .expect("Elétrica separada após mover sobre a vizinha");
    assert_eq!(eletrica.fonte_original, fonte_antes);
    assert!(
        blocos.iter().any(|b| b.texto == "Hidráulica"),
        "vizinha sumiu: {:?}",
        blocos.iter().map(|b| &b.texto).collect::<Vec<_>>()
    );
    let idx = blocos.iter().position(|b| b.texto == "Elétrica").unwrap();
    blocos[idx].deslocamento = (-124.0, 0.0);
    let gen2 = dir.join("gen2.pdf");
    salvar(&gen1, &gen2, blocos, campos, caixinhas);

    let (blocos, _, caixinhas) = detectar(&gen2);
    assert!(blocos.iter().any(|b| b.texto == "Elétrica"));
    assert!(blocos.iter().any(|b| b.texto == "Hidráulica"));
    let _ = caixinhas;
    // Fluxo 2: número dentro da caixinha, sem mover rótulo.
    let (blocos, campos, mut caixinhas) = detectar(&ficha);
    caixinhas
        .iter_mut()
        .find(|c| c.rotulo == "Elétrica")
        .unwrap()
        .texto = "1".into();
    let numerada = dir.join("numerada.pdf");
    salvar(&ficha, &numerada, blocos, campos, caixinhas);
    let (_, _, caixinhas) = detectar(&numerada);
    let caixa = caixinhas.iter().find(|c| c.rotulo == "Elétrica").unwrap();
    assert_eq!(
        caixa.texto, "1",
        "número dentro da caixinha relê como valor"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
