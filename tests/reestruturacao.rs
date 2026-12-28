//! Bloco a bloco por estilo (decisão de produto,
//! 2026-12-26, depois da v1.0.39): normal, negrito,
//! tamanho, peso e tipo separam bloco, como partição sem
//! sobreposição — sem bloco-mãe duplicando fragmento, a
//! bagunça antiga da Aula 29.

use bigpdfeditor::modelo::*;
use bigpdfeditor::pdfium::{self, Documento};
use bigpdfeditor::{deteccao, deteccao_pdf, pdf_copia, pdf_teste};
use std::path::PathBuf;

fn pasta(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-reestruturacao-{nome}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

/// Blocos como a interface monta: trechos → linhas → blocos
/// → detecção completa → fonte real (partição por estilo).
fn blocos_ui(caminho: &std::path::Path, pagina: usize) -> Vec<Bloco> {
    let documento = Documento::abrir(caminho, None).unwrap();
    let trechos = documento.trechos(pagina).unwrap();
    let linhas = pdfium::linhas_de_trechos(&trechos);
    let largura = documento.tamanho_pagina(pagina).unwrap().0;
    let mut blocos = deteccao::blocos_com_padroes_largura(
        pagina,
        &linhas,
        largura,
        &bigpdfeditor::memoria_padroes::MemoriaPadroes::default(),
    );
    let _ = deteccao_pdf::detectar_completo(
        caminho,
        None,
        pagina,
        &linhas,
        largura,
        Formatacao::default(),
        &mut blocos,
    );
    pdfium::aplicar_fonte_real(&mut blocos, &trechos);
    blocos
}

fn texto_copia(caminho: &std::path::Path) -> String {
    lopdf::Document::load(caminho)
        .unwrap()
        .extract_text(&[1])
        .unwrap_or_default()
}

#[test]
fn lista_mista_bloco_a_bloco_por_estilo() {
    if !pdfium::disponivel() {
        return;
    }
    let pasta = pasta("lista");
    let original = pasta.join("lista.pdf");
    pdf_teste::criar_lista_negrito(&original).unwrap();
    let blocos = blocos_ui(&original, 0);
    // Bloco a bloco por estilo (decisão de produto, 2026-12-26): item
    // numerado começa em bloco próprio, negrito é bloco
    // próprio e nenhum bloco funde dois itens.
    let itens: Vec<&Bloco> = blocos
        .iter()
        .filter(|b| {
            let t = b.texto.trim_start();
            t.chars().next().is_some_and(|c| c.is_ascii_digit()) && t[1..].starts_with('.')
        })
        .collect();
    assert_eq!(itens.len(), 5, "itens fundiram/picaram: {blocos:?}");
    for item in &itens {
        assert!(
            !item.texto.contains('\n'),
            "item fundiu com vizinho: {:?}",
            item.texto
        );
    }
    // Negrito é bloco próprio, com o estilo no formato —
    // não trecho dentro de bloco-mãe.
    assert!(
        blocos
            .iter()
            .any(|b| b.formato.negrito && b.trechos.is_empty()),
        "negrito não virou bloco próprio: {blocos:?}"
    );
    // Nenhum bloco sobreposto forte (fragmento dentro de
    // bloco-mãe era a bagunça da Aula 29).
    for i in 0..blocos.len() {
        for j in i + 1..blocos.len() {
            let (a, b) = (&blocos[i], &blocos[j]);
            let menor = a.area.area().min(b.area.area());
            assert!(
                menor <= 0.0 || a.area.sobreposicao(&b.area) / menor <= 0.5,
                "blocos sobrepostos: {:?} x {:?}",
                a.texto,
                b.texto
            );
        }
    }

    // Editar um item inteiro: vizinhos ficam, cópia relê
    // igual e o texto dos outros itens continua uma vez.
    let indice = blocos
        .iter()
        .position(|b| b.texto.trim_start().starts_with("2."))
        .expect("item 2");
    let mut estado = Estado {
        blocos: blocos.clone(),
        ..Default::default()
    };
    estado.blocos[indice].texto = format!("{} editado", estado.blocos[indice].texto);
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let texto = texto_copia(&copia);
    assert!(texto.contains("editado"), "{texto}");
    let relidos = blocos_ui(&copia, 0);
    assert!(
        relidos.iter().any(|b| b.texto.contains("editado")),
        "{relidos:?}"
    );
}

#[test]
fn deletar_e_mover_bloco_sem_fantasma() {
    if !pdfium::disponivel() {
        return;
    }
    let pasta = pasta("mover-deletar");
    let original = pasta.join("lista.pdf");
    pdf_teste::criar_lista_negrito(&original).unwrap();
    let blocos = blocos_ui(&original, 0);
    let indice = blocos
        .iter()
        .position(|b| b.texto.trim_start().starts_with("3."))
        .expect("item 3");
    let alvo = blocos[indice].texto.clone();

    // Deletar o bloco (lápide vazia, como o Delete faz):
    // some da cópia, vizinho continua.
    let mut estado = Estado {
        blocos: blocos.clone(),
        ..Default::default()
    };
    estado.blocos[indice].texto = String::new();
    let copia = pasta.join("deletado.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let texto = texto_copia(&copia);
    assert!(
        !texto.contains(alvo.trim()),
        "fantasma do deletado: {texto}"
    );

    // Mover o bloco (deslocamento, como o arrasto faz):
    // sai do lugar, aparece no novo, uma vez só.
    let mut estado = Estado {
        blocos,
        ..Default::default()
    };
    estado.blocos[indice].deslocamento = (0.0, 120.0);
    let copia = pasta.join("movido.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let relidos = blocos_ui(&copia, 0);
    assert_eq!(
        relidos
            .iter()
            .filter(|b| b.texto.trim() == alvo.trim())
            .count(),
        1,
        "{relidos:?}"
    );
    let movido = relidos
        .iter()
        .find(|b| b.texto.trim() == alvo.trim())
        .expect("bloco movido relido");
    assert!(
        movido.area.y > estado.blocos[indice].area.y + 100.0,
        "não moveu: {:?} vs {:?}",
        movido.area,
        estado.blocos[indice].area
    );
}
