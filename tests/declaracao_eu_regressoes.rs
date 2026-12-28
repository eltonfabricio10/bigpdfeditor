//! Regressão (2026-12-26, foto registrada): "Eu, ____,"
//! abria a edição já com "Eu," copiado dentro da caixa.
//! O rótulo impresso antes do branco, sem dois-pontos, era
//! capturado como valor já desenhado do campo. Campo vazio
//! abre vazio; preencher não duplica o rótulo na cópia.
//! Dados fictícios.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf, pdf_copia, pdf_teste, pdfium};
use std::path::{Path, PathBuf};

fn pasta(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-declaracao-{nome}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

fn detectar(caminho: &Path) -> (Vec<Bloco>, Vec<Campo>, Vec<Caixinha>, Vec<LinhaTexto>) {
    let doc = pdfium::Documento::abrir(caminho, None).unwrap();
    let tamanho = doc.tamanho_pagina(0).unwrap();
    let trechos = doc.trechos(0).unwrap();
    let marcadores = deteccao_pdf::marcadores_pagina(caminho, None, 0);
    let marcados: Vec<(String, Option<Retangulo>)> = marcadores
        .iter()
        .map(|m| (m.texto.clone(), m.area))
        .collect();
    let linhas = pdfium::linhas_de_trechos_marcados(&trechos, &marcados);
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
    (blocos, det.campos, det.caixinhas, linhas)
}

#[test]
fn rotulo_antes_do_branco_nao_vira_valor_do_campo() {
    if !pdfium::disponivel() {
        eprintln!("pulando: libpdfium.so não encontrada");
        return;
    }
    let pasta = pasta("eu");
    let original = pasta.join("declaracao.pdf");
    pdf_teste::criar_declaracao_eu(&original).unwrap();

    let (_blocos, campos, caixinhas, linhas) = detectar(&original);
    let linha = linhas
        .iter()
        .find(|l| l.texto.contains("declaro"))
        .unwrap_or_else(|| panic!("linha da foto não relida: {linhas:?}"));
    let campo = campos
        .iter()
        .find(|c| (c.area.y - linha.area.y).abs() < 8.0)
        .unwrap_or_else(|| panic!("campo do branco sumiu: {campos:?}"));
    assert!(
        campo.texto.is_empty() && campo.texto_original.is_empty(),
        "entrar na edição já copia o rótulo anterior: {campo:?}"
    );

    // Preenche só o branco e salva: a cópia relê o valor no
    // campo e "Eu" aparece uma vez só no texto da página.
    let mut estado = Estado {
        campos: campos.clone(),
        caixinhas: caixinhas.clone(),
        ..Estado::default()
    };
    for c in estado.campos.iter_mut() {
        if (c.area.y - linha.area.y).abs() < 8.0 {
            c.texto = "Maria Fictícia".into();
        }
    }
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();

    let (_b, campos2, _c, linhas2) = detectar(&copia);
    let texto_pagina: String = linhas2
        .iter()
        .map(|l| l.texto.as_str())
        .collect::<Vec<_>>()
        .join(" | ");
    assert_eq!(
        texto_pagina.matches("Eu").count(),
        1,
        "rótulo duplicado na cópia: {texto_pagina}"
    );
    let campo2 = campos2
        .iter()
        .find(|c| (c.area.y - linha.area.y).abs() < 8.0)
        .unwrap_or_else(|| panic!("campo sumiu na cópia relida: {campos2:?}"));
    assert_eq!(
        campo2.texto, "Maria Fictícia",
        "valor fora do branco na releitura: {campo2:?}"
    );
}
