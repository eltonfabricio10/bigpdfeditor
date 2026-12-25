//! Reestruturação (decisão do Elton, 2026-12-25): bloco
//! homogêneo por fonte/tamanho/cor/estilo/elevação/
//! espaçamento, editável/movível/deletável sozinho, sem
//! empurrar vizinho. PDF não é doc.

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
/// → detecção completa → fonte real + segmentação.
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
fn lista_mista_pica_em_homogeneos_e_editar_pedaco_nao_mexe_vizinho() {
    if !pdfium::disponivel() {
        return;
    }
    let pasta = pasta("lista");
    let original = pasta.join("lista.pdf");
    pdf_teste::criar_lista_negrito(&original).unwrap();
    let blocos = blocos_ui(&original, 0);
    // Nenhum bloco guarda trecho de estilo dentro: pica ou
    // é homogêneo inteiro.
    assert!(
        blocos.iter().all(|b| b.trechos.is_empty()),
        "sobrou bloco misto: {:?}",
        blocos
            .iter()
            .filter(|b| !b.trechos.is_empty())
            .map(|b| &b.texto)
            .collect::<Vec<_>>()
    );
    // O negrito virou bloco próprio.
    let negritos: Vec<&Bloco> = blocos.iter().filter(|b| b.formato.negrito).collect();
    assert!(!negritos.is_empty(), "negrito não virou bloco: {blocos:?}");

    // Editar um pedaço regular: vizinhos ficam, cópia relê
    // igual e o negrito continua lá uma vez só.
    let indice = blocos
        .iter()
        .position(|b| !b.formato.negrito && b.texto.chars().count() > 8)
        .expect("pedaço regular");
    let mut estado = Estado {
        blocos: blocos.clone(),
        ..Default::default()
    };
    estado.blocos[indice].texto = format!("{} editado", estado.blocos[indice].texto);
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let texto = texto_copia(&copia);
    assert!(texto.contains("editado"), "{texto}");
    for negrito in &negritos {
        assert_eq!(
            texto.matches(negrito.texto.trim()).count(),
            1,
            "negrito {:?} duplicou/sumiu: {texto}",
            negrito.texto
        );
    }
    // Reabrir a cópia: pedaço editado volta como bloco.
    let relidos = blocos_ui(&copia, 0);
    assert!(
        relidos.iter().any(|b| b.texto.contains("editado")),
        "{relidos:?}"
    );
}

#[test]
fn deletar_e_mover_pedaco_sem_fantasma() {
    if !pdfium::disponivel() {
        return;
    }
    let pasta = pasta("mover-deletar");
    let original = pasta.join("lista.pdf");
    pdf_teste::criar_lista_negrito(&original).unwrap();
    let blocos = blocos_ui(&original, 0);
    let indice = blocos
        .iter()
        .position(|b| b.formato.negrito)
        .expect("pedaço negrito");
    let alvo = blocos[indice].texto.clone();

    // Deletar (lápide vazia, como o Delete faz): some da
    // cópia, vizinho continua.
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

    // Mover (deslocamento, como o arrasto faz): sai do
    // lugar, aparece no novo, uma vez só.
    let mut estado = Estado {
        blocos,
        ..Default::default()
    };
    estado.blocos[indice].deslocamento = (0.0, 120.0);
    let copia = pasta.join("movido.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let texto = texto_copia(&copia);
    assert_eq!(texto.matches(alvo.trim()).count(), 1, "{texto}");
    let relidos = blocos_ui(&copia, 0);
    let movido = relidos
        .iter()
        .find(|b| b.texto.trim() == alvo.trim())
        .expect("pedaço movido relido");
    assert!(
        movido.area.y > estado.blocos[indice].area.y + 100.0,
        "não moveu: {:?} vs {:?}",
        movido.area,
        estado.blocos[indice].area
    );
}
