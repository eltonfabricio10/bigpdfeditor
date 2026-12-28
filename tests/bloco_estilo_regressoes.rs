//! Regressões da decisão de produto (2026-12-26, foto da
//! Aula 29 na v1.0.39): “tava melhor bloco a bloco,
//! normal, negrito, tamanho, peso, tipo”. Partição por
//! estilo sem sobreposição, sem bloco-mãe duplicando
//! fragmento, e parágrafo justificado com recuo abrindo
//! limpo. Dados fictícios, nenhum arquivo real.

use bigpdfeditor::modelo::*;
use bigpdfeditor::pdfium::{self, CorRgba, FonteTrecho, Trecho};
use bigpdfeditor::reflow;

fn palavra(texto: &str, x: f64, y: f64, largura: f64, negrito: bool) -> Trecho {
    Trecho {
        pagina: 0,
        indice_objeto: 0,
        texto: texto.into(),
        fonte: FonteTrecho {
            nome: if negrito {
                "Garamond-Bold".into()
            } else {
                "Garamond".into()
            },
            nome_completo: String::new(),
            familia: String::new(),
            embutida: true,
            peso: if negrito { 700 } else { 400 },
            flags: 0,
        },
        tamanho: 16.0,
        cor: CorRgba {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        },
        area: Retangulo::new(x, y, largura, 11.0),
        invisivel: false,
        girado: false,
    }
}

/// Linha justificada: palavras distribuídas de `x` até
/// `direita`, como a folha impressa.
fn linha_justificada(
    trechos: &mut Vec<Trecho>,
    palavras: &[(&str, bool)],
    x: f64,
    direita: f64,
    y: f64,
) {
    let natural: f64 = palavras
        .iter()
        .map(|(p, _)| p.chars().count() as f64 * 7.0)
        .sum();
    let vao = if palavras.len() > 1 {
        ((direita - x) - natural) / (palavras.len() - 1) as f64
    } else {
        0.0
    };
    let mut atual = x;
    for (texto, negrito) in palavras {
        let largura = texto.chars().count() as f64 * 7.0;
        trechos.push(palavra(texto, atual, y, largura, *negrito));
        atual += largura + vao;
    }
}

fn paragrafo_foto() -> (Vec<Bloco>, Vec<Trecho>) {
    let linhas: Vec<Vec<(&str, bool)>> = vec![
        vec![
            ("Há", false),
            ("muitos", false),
            ("anos", false),
            ("no", false),
            ("Brasil", false),
            ("quando", false),
            ("nosso", false),
            ("país", false),
            ("ainda", false),
            ("vivia", false),
        ],
        vec![
            ("período", false),
            ("colonial", false),
            ("aconteceu", false),
            ("um", false),
            ("fato", false),
            ("simples", false),
            ("e", false),
            ("admirável", false),
            ("que", false),
        ],
        vec![
            ("marcou", false),
            ("profundamente", false),
            ("a", false),
            ("fé", false),
            ("do", false),
            ("povo", false),
            ("era", false),
            ("o", false),
            ("ano", false),
            ("de", false),
            ("ontem", false),
        ],
        vec![
            ("foram", false),
            ("chamados", false),
            ("a", false),
            ("pescar", false),
            ("no", false),
            ("rio", true),
            ("Paraíba", false),
            ("do", false),
            ("Sul", false),
            ("na", false),
            ("região", false),
            ("que", false),
            ("hoje", false),
        ],
        vec![
            ("conhecemos", false),
            ("como", false),
            ("Aparecida", false),
            ("no", false),
            ("estado", false),
        ],
    ];
    let mut trechos = Vec::new();
    let mut texto = String::new();
    let mut quebras = Vec::new();
    for (i, palavras) in linhas.iter().enumerate() {
        let x = if i == 0 { 108.0 } else { 72.0 };
        let direita = if i + 1 == linhas.len() { 320.0 } else { 539.0 };
        linha_justificada(&mut trechos, palavras, x, direita, 100.0 + i as f64 * 20.0);
        if i > 0 {
            quebras.push(texto.chars().count());
            texto.push(' ');
        }
        texto.push_str(
            &palavras
                .iter()
                .map(|(p, _)| *p)
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    let formato = Formatacao {
        tamanho: 16.0,
        alinhamento: Alinhamento::Justificado,
        recuo_primeira_linha: 36.0,
        ..Formatacao::default()
    };
    let blocos = vec![Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(72.0, 100.0, 467.0, 91.0),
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
        quebras_originais: quebras,
        ancoras_linhas: Vec::new(),
        marcado: false,
    }];
    (blocos, trechos)
}

#[test]
fn paragrafo_justificado_recuo_negrito_particiona_sem_sobrepor() {
    let (mut blocos, trechos) = paragrafo_foto();
    pdfium::aplicar_fonte_real(&mut blocos, &trechos);
    let textos: Vec<&str> = blocos.iter().map(|b| b.texto.as_str()).collect();
    assert_eq!(
        textos,
        vec![
            "Há muitos anos no Brasil quando nosso país ainda vivia período colonial aconteceu um fato simples e admirável que marcou profundamente a fé do povo era o ano de ontem",
            "foram chamados a pescar no",
            "rio",
            "Paraíba do Sul na região que hoje",
            "conhecemos como Aparecida no estado",
        ],
        "partição errada: {textos:?}"
    );
    // Negrito é bloco próprio, estilo no formato.
    let rio = &blocos[2];
    assert!(rio.formato.negrito && rio.trechos.is_empty());
    // Nenhum bloco cobre o outro (o defeito antigo).
    for i in 0..blocos.len() {
        for j in i + 1..blocos.len() {
            let menor = blocos[i].area.area().min(blocos[j].area.area());
            assert!(
                blocos[i].area.sobreposicao(&blocos[j].area) / menor <= 0.05,
                "sobreposição: {:?} x {:?}",
                blocos[i].texto,
                blocos[j].texto
            );
        }
    }
    // Trecho de linhas inteiras mantém recuo e quebras:
    // abrir mostra as linhas originais, sem requebrar.
    let inicio = &blocos[0];
    assert_eq!(inicio.formato.recuo_primeira_linha, 36.0);
    assert_eq!(inicio.quebras_originais.len(), 2);
    let abertura = reflow::texto_abertura_editor(inicio);
    assert_eq!(abertura.matches('\n').count(), 2);
    assert!(abertura.starts_with("Há muitos anos"));
    // Segmento justificado que continua distribui os
    // espaços ao abrir, encostando no negrito.
    let esquerda = &blocos[1];
    assert!(reflow::justificado_continua(esquerda));
    let extras =
        reflow::distribuicao_justificada(esquerda, esquerda.area.largura, &esquerda.formato, 1.0);
    assert!(!extras.is_empty(), "justificado abriu colado à esquerda");
    // Segmento parcial editado mais largo expande pra
    // direita e o aviso de sobreposição acende (não quebra
    // dentro da vaga pra cima da linha de baixo).
    let mut estado = Estado {
        blocos: blocos.clone(),
        ..Default::default()
    };
    estado.blocos[1].texto = "foram chamados a pescar no rio grande".into();
    let decisao = reflow::decidir_empurra(&estado, 1, 1, (612.0, 792.0), &[]);
    assert!(
        decisao.sobrepoe_vizinho,
        "expandiu sobre o negrito sem aviso"
    );
}

#[test]
fn homogeneo_continua_um_bloco_e_sem_cobertura_nao_particiona() {
    // Sem negrito: parágrafo inteiro continua um bloco só.
    let (mut blocos, mut trechos) = paragrafo_foto();
    for trecho in &mut trechos {
        trecho.fonte.nome = "Garamond".into();
        trecho.fonte.peso = 400;
    }
    pdfium::aplicar_fonte_real(&mut blocos, &trechos);
    assert_eq!(blocos.len(), 1, "homogêneo picou: {blocos:?}");
    assert_eq!(blocos[0].quebras_originais.len(), 4);

    // Glifo faltando (cobertura incompleta): não
    // particiona com buraco, fica o bloco inteiro.
    let (mut blocos, trechos) = paragrafo_foto();
    let trechos: Vec<Trecho> = trechos
        .into_iter()
        .filter(|t| t.texto != "profundamente")
        .collect();
    pdfium::aplicar_fonte_real(&mut blocos, &trechos);
    assert_eq!(blocos.len(), 1, "particionou sem cobertura: {blocos:?}");
}

#[test]
fn crescer_segmento_nao_empurra_vizinho_do_mesmo_paragrafo() {
    let (mut blocos, trechos) = paragrafo_foto();
    pdfium::aplicar_fonte_real(&mut blocos, &trechos);
    // Cresce o segmento normal da linha do negrito:
    // expande pra direita sobre o vizinho com aviso de
    // sobreposição, nunca empurrando o resto do parágrafo
    // de forma errada.
    let indice = blocos
        .iter()
        .position(|b| b.texto == "foram chamados a pescar no")
        .unwrap();
    blocos[indice].texto = "foram chamados a pescar no rio grande e largo da região inteira".into();
    let estado = Estado {
        blocos,
        ..Default::default()
    };
    let linhas = reflow::linhas_bloco(&estado.blocos[indice]);
    let decisao = reflow::decidir_empurra(&estado, indice, linhas, (612.0, 792.0), &[]);
    assert_eq!(decisao.delta, 0.0, "empurrou vizinho do parágrafo");
    assert!(
        decisao.sobrepoe_vizinho,
        "cresceu sobre o vizinho sem aviso"
    );
}
