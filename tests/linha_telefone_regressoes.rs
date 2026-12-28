//! Regressão (2026-12-26, foto registrada na v1.0.40): linha
//! de formulário com vários brancos e rótulos no meio —
//! "____ ( ____ ), telefone ____." — abria como campo único
//! cobrindo a linha inteira e, ao preencher, o rótulo
//! impresso era redesenhado por cima dele mesmo ("telefone"
//! duplicado, parêntese duplicado, traço duplicado).
//! Cada branco é um campo só, sem engolir parênteses,
//! vírgula, rótulo nem ponto final; preencher não redesenha
//! nada do impresso. Dados fictícios.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf, pdf_copia, pdf_teste, pdfium};
use std::path::{Path, PathBuf};

fn pasta(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-telefone-{nome}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

fn detectar(caminho: &Path) -> (Vec<Bloco>, Vec<Campo>, Vec<Caixinha>, Vec<LinhaTexto>) {
    detectar_com_formato(caminho, Formatacao::default())
}

fn detectar_com_formato(
    caminho: &Path,
    formato_padrao: Formatacao,
) -> (Vec<Bloco>, Vec<Campo>, Vec<Caixinha>, Vec<LinhaTexto>) {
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
        formato_padrao,
        &mut blocos,
    );
    (blocos, det.campos, det.caixinhas, linhas)
}

#[test]
fn linha_com_varios_brancos_vira_campos_separados_sem_duplicar_rotulo() {
    if !pdfium::disponivel() {
        eprintln!("pulando: libpdfium.so não encontrada");
        return;
    }
    let pasta = pasta("linha");
    let original = pasta.join("contato.pdf");
    pdf_teste::criar_linha_telefone(&original).unwrap();

    let (_blocos, campos, caixinhas, linhas) = detectar(&original);
    let linha = linhas
        .iter()
        .find(|l| l.texto.contains("telefone"))
        .unwrap_or_else(|| panic!("linha da foto não relida: {linhas:?}"));
    // Campos da linha da foto: os que estão na altura dela.
    let da_linha: Vec<&Campo> = campos
        .iter()
        .filter(|c| (c.area.y - linha.area.y).abs() < 8.0)
        .collect();
    assert_eq!(
        da_linha.len(),
        3,
        "três brancos, três campos: {:?}",
        campos
            .iter()
            .map(|c| (c.rotulo.clone(), c.area, c.texto.clone()))
            .collect::<Vec<_>>()
    );
    // Ordem de leitura (Tab): x crescente, sem sobrepor.
    for par in da_linha.windows(2) {
        assert!(
            par[0].area.direita() <= par[1].area.x + 2.0,
            "campos sobrepostos/fora de ordem: {:?} {:?}",
            par[0].area,
            par[1].area
        );
    }
    // Nenhum campo engole o rótulo impresso nem nasce com a
    // linha inteira como valor.
    for campo in &da_linha {
        assert!(
            campo.texto.is_empty() && campo.texto_original.is_empty(),
            "campo nasceu com valor do impresso: {:?}",
            campo.texto
        );
        assert!(
            campo.area.largura < linha.area.largura * 0.6,
            "campo cobrindo a linha: {:?} linha {:?}",
            campo.area,
            linha.area
        );
    }
    // Campo simples e caixinha continuam existindo.
    assert!(
        campos.iter().any(|c| c.rotulo == "Nome"),
        "campo simples sumiu: {campos:?}"
    );
    assert_eq!(caixinhas.len(), 1, "caixinha sumiu: {caixinhas:?}");

    // Negrito: rótulo normal preenche normal mesmo com o
    // padrão guardado em negrito; rótulo negrito acompanha
    // o documento. Escolha manual no painel continua.
    let padrao_negrito = Formatacao {
        negrito: true,
        ..Formatacao::default()
    };
    let (_b, campos_b, _c, _l) = detectar_com_formato(&original, padrao_negrito);
    for campo in campos_b
        .iter()
        .filter(|c| (c.area.y - linha.area.y).abs() < 8.0 || c.rotulo == "Nome")
    {
        assert!(
            !campo.formato.negrito && (campo.formato.tamanho - 12.0).abs() < 0.6,
            "preencher nasceu negrito sem o documento ser: {campo:?}"
        );
    }
    let celular = campos_b
        .iter()
        .find(|c| c.rotulo == "Celular")
        .unwrap_or_else(|| panic!("campo do rótulo negrito sumiu: {campos_b:?}"));
    assert!(
        celular.formato.negrito,
        "rótulo negrito não acompanhou: {celular:?}"
    );

    // Preenche os três brancos e salva a cópia.
    let mut estado = Estado {
        campos: campos.clone(),
        caixinhas: caixinhas.clone(),
        ..Estado::default()
    };
    let valores = ["Maria Fictícia", "19", "90000-0000"];
    let mut preenchidos = 0;
    for campo in estado.campos.iter_mut() {
        if (campo.area.y - linha.area.y).abs() < 8.0 {
            campo.texto = valores[preenchidos].into();
            preenchidos += 1;
        }
    }
    assert_eq!(preenchidos, 3);
    // Escolha manual de negrito no primeiro campo: vale na
    // cópia e na releitura, sem contagiar os vizinhos.
    for campo in estado.campos.iter_mut() {
        if campo.texto == "Maria Fictícia" {
            campo.formato.negrito = true;
        }
    }
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();

    // Relê a cópia: cada valor volta no seu campo, o rótulo
    // "telefone" aparece uma vez só no texto da página e
    // nenhum campo volta com a linha inteira como valor.
    let (_b, campos2, _c, linhas2) = detectar(&copia);
    let texto_pagina: String = linhas2
        .iter()
        .map(|l| l.texto.as_str())
        .collect::<Vec<_>>()
        .join(" | ");
    assert_eq!(
        texto_pagina.matches("telefone").count(),
        1,
        "rótulo duplicado na cópia: {texto_pagina}"
    );
    let da_linha2: Vec<&Campo> = campos2
        .iter()
        .filter(|c| (c.area.y - linha.area.y).abs() < 8.0)
        .collect();
    assert_eq!(
        da_linha2.len(),
        3,
        "cópia relida sem os três campos: {:?}",
        campos2
            .iter()
            .map(|c| (c.rotulo.clone(), c.area, c.texto.clone()))
            .collect::<Vec<_>>()
    );
    for (campo, valor) in da_linha2.iter().zip(valores) {
        assert_eq!(campo.texto, valor, "valor fora do seu branco: {campo:?}");
    }
    for par in da_linha2.windows(2) {
        assert!(
            par[0].area.direita() <= par[1].area.x + 2.0,
            "campo relido invadiu o vizinho: {:?} {:?}",
            par[0].area,
            par[1].area
        );
    }
    assert!(
        da_linha2[0].formato.negrito,
        "negrito manual não voltou na releitura: {:?}",
        da_linha2[0]
    );
    assert!(
        !da_linha2[1].formato.negrito && !da_linha2[2].formato.negrito,
        "vizinho normal voltou negrito: {da_linha2:?}"
    );
}
