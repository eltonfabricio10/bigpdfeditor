//! Bateria de auditoria: edição nunca some calada, página em
//! branco recebe caixa de texto, cópia nova nasce só do dono
//! e temporário previsível não desvia a gravação.

use std::path::PathBuf;

use bigpdfeditor::idioma::Idioma;
use bigpdfeditor::modelo::{
    Bloco, Estado, Forma, Formatacao, Modo, PaginaDoc, Retangulo, TipoForma,
};
use bigpdfeditor::pdf_copia::{self, OpcoesSalvar};
use bigpdfeditor::salvamento::{self, CaminhoSalvar};
use bigpdfeditor::{pdf_teste, pdfium};

fn pasta(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-bateria-{nome}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

fn bloco(pagina: usize, original: &str, texto: &str) -> Bloco {
    Bloco {
        pagina,
        pagina_original: pagina,
        area: Retangulo::new(72.0, 100.0, 300.0, 20.0),
        texto_original: original.into(),
        texto: texto.into(),
        formato: Formatacao::default(),
        formato_original: Formatacao::default(),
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
fn forma_mais_correcao_nao_vai_pelo_pdfium() {
    let pasta = pasta("forma");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let mut estado = Estado {
        blocos: vec![bloco(0, "Nome", "Nome completo")],
        ..Estado::default()
    };
    estado
        .formas
        .push(Forma::nova(0, TipoForma::Retangulo, (200.0, 300.0)));
    let destino = pasta.join("copia.pdf");
    let (_rel, _aviso, caminho) = salvamento::salvar_copia(
        &original,
        &destino,
        &estado,
        Idioma::PtBr,
        OpcoesSalvar {
            modo: Modo::Editar,
            ..OpcoesSalvar::default()
        },
        false,
    )
    .unwrap();
    // Com forma no estado, o escritor atual é quem sabe
    // desenhar tudo; PDFium descartaria a forma calado.
    assert_eq!(caminho, CaminhoSalvar::Atual);
    assert!(destino.exists());
}

#[test]
fn caixa_de_texto_em_pagina_em_branco_nao_some() {
    let pasta = pasta("branco");
    let original = pasta.join("muitas.pdf");
    pdf_teste::criar_muitas_paginas(&original, 2).unwrap();
    let estado = Estado {
        blocos: vec![bloco(1, "", "Texto na página nova")],
        paginas: vec![
            PaginaDoc::original(0, 595.0, 842.0),
            PaginaDoc::em_branco(595.0, 842.0),
            PaginaDoc::original(1, 595.0, 842.0),
        ],
        ..Estado::default()
    };
    let destino = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &destino, &estado).unwrap();
    if pdfium::disponivel() {
        let documento = pdfium::Documento::abrir(&destino, None).unwrap();
        assert_eq!(documento.numero_paginas(), 3);
        let trechos = documento.trechos(1).unwrap();
        assert!(
            trechos.iter().any(|t| t.texto.contains("Texto na")),
            "caixa de texto sumiu da página em branco: {:?}",
            trechos.iter().map(|t| &t.texto).collect::<Vec<_>>()
        );
    }
}

#[cfg(unix)]
#[test]
fn copia_nova_nasce_so_do_dono_e_symlink_nao_desvia() {
    use std::os::unix::fs::PermissionsExt;
    let pasta = pasta("modo");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    // Symlink plantado com o nome previsível antigo: a cópia
    // não pode truncar o alvo dele.
    let alvo = pasta.join("alvo.txt");
    std::fs::write(&alvo, "intacto").unwrap();
    let plantado = pasta.join(format!(".bigpdfeditor-copia-{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&plantado);
    std::os::unix::fs::symlink(&alvo, &plantado).unwrap();
    let destino = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &destino, &Estado::default()).unwrap();
    assert_eq!(std::fs::read_to_string(&alvo).unwrap(), "intacto");
    let modo = std::fs::metadata(&destino).unwrap().permissions().mode() & 0o777;
    assert_eq!(modo, 0o600, "cópia nova legível pra todo mundo");
}

#[cfg(unix)]
#[test]
fn pdfium_recusa_hardlink_do_original() {
    if !pdfium::disponivel() {
        return;
    }
    let pasta = pasta("hardlink");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let link = pasta.join("outro-nome.pdf");
    let _ = std::fs::remove_file(&link);
    std::fs::hard_link(&original, &link).unwrap();
    let documento = pdfium::Documento::abrir(&original, None).unwrap();
    assert!(
        documento.salvar_copia(&link).is_err(),
        "hardlink do original foi sobrescrito"
    );
}
