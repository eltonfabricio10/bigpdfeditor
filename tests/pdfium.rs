//! Testes do motor PDFium. Rodam com a biblioteca apontada em
//! BIGPDFEDITOR_PDFIUM (ex. a da prova em ~/workspace/pdfium-teste).
//! Sem biblioteca, pulam limpo — exceto quando a variável foi
//! apontada, aí biblioteca quebrada é falha, não pulo.
//!
//! O Gabarito é arquivo pessoal de teste: lido do lugar dele
//! (BIGPDFEDITOR_GABARITO ou ~/workspace/user/files/Gabarito.pdf),
//! nunca copiado pro repositório; cópias editadas vão pra pasta
//! temporária.

use std::path::PathBuf;

use bigpdfeditor::pdf_teste;
use bigpdfeditor::pdfium::{self, Documento, EdicaoTrecho, ErroTroca, TipoCampo};

fn biblioteca_ou_pula() -> bool {
    if std::env::var_os("BIGPDFEDITOR_PDFIUM").is_some() {
        assert!(
            pdfium::disponivel(),
            "BIGPDFEDITOR_PDFIUM apontada mas a biblioteca não carregou"
        );
        return true;
    }
    if pdfium::disponivel() {
        return true;
    }
    eprintln!("pulando: libpdfium.so não encontrada");
    false
}

fn gabarito() -> Option<PathBuf> {
    let caminho = std::env::var_os("BIGPDFEDITOR_GABARITO")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let casa = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default();
            casa.join("workspace/user/files/Gabarito.pdf")
        });
    if caminho.exists() {
        Some(caminho)
    } else {
        eprintln!("pulando: Gabarito não encontrado em {}", caminho.display());
        None
    }
}

fn ficha() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testes/ficha-ficticia.pdf")
}

fn pasta_temporaria(nome: &str) -> PathBuf {
    let pasta =
        std::env::temp_dir().join(format!("bigpdfeditor-pdfium-{nome}-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

#[test]
fn gabarito_trechos_com_fonte_real() {
    if !biblioteca_ou_pula() {
        return;
    }
    let Some(caminho) = gabarito() else { return };
    let documento = Documento::abrir(&caminho, None).unwrap();
    assert_eq!(documento.numero_paginas(), 1);
    let (largura, altura) = documento.tamanho_pagina(0).unwrap();
    assert!((largura - 595.0).abs() < 2.0, "largura A4: {largura}");
    assert!((altura - 842.0).abs() < 2.0, "altura A4: {altura}");

    let trechos = documento.trechos(0).unwrap();
    assert_eq!(trechos.len(), 192, "trechos do Gabarito");

    // Cada célula é um trecho separado, com a fonte real nomeada.
    let biologia = trechos
        .iter()
        .find(|trecho| trecho.texto == "Biologia")
        .expect("célula Biologia como trecho próprio");
    assert_eq!(biologia.fonte.nome, "DejaVuSansCondensed");
    assert!(
        biologia
            .fonte
            .nome_completo
            .ends_with("+DejaVuSansCondensed")
    );
    assert_eq!(biologia.fonte.familia, "DejaVu Sans");
    assert!(biologia.fonte.embutida);
    assert!((biologia.tamanho - 10.0).abs() < 0.1);
    assert_eq!((biologia.cor.r, biologia.cor.g, biologia.cor.b), (0, 0, 0));
    assert!(biologia.area.x > 0.0 && biologia.area.y > 0.0);
    assert!(biologia.area.baixo() < altura);

    // Negrito vem do peso real, não de chute pelo nome.
    let negritos: Vec<_> = trechos.iter().filter(|t| t.fonte.peso >= 600).collect();
    assert!(
        negritos.len() > 50,
        "trechos em negrito: {}",
        negritos.len()
    );
    assert!(negritos.iter().all(|t| t.formato().negrito));

    // Mapeamento pro modelo preserva a fonte de verdade.
    let bloco = biologia.bloco();
    assert_eq!(bloco.fonte_original.as_deref(), Some("DejaVuSansCondensed"));
    assert_eq!(bloco.formato.nome_fonte.as_deref(), Some("DejaVu Sans"));
    assert!(!bloco.formato.negrito);
    assert_eq!(biologia.linha().texto, "Biologia");

    // Imagens da página reconhecidas.
    assert_eq!(documento.imagens(0).unwrap().len(), 2);
}

#[test]
fn ficha_fonte_nao_embutida() {
    if !biblioteca_ou_pula() {
        return;
    }
    let documento = Documento::abrir(&ficha(), None).unwrap();
    let trechos = documento.trechos(0).unwrap();
    assert!(!trechos.is_empty());
    let nome = trechos
        .iter()
        .find(|trecho| trecho.texto.contains("Nome"))
        .expect("rótulo Nome na ficha");
    assert!(
        nome.fonte.nome.contains("Helvetica"),
        "fonte: {}",
        nome.fonte.nome
    );
    assert!(!nome.fonte.embutida);
}

#[test]
fn permissoes_sem_protecao_liberam_tudo() {
    if !biblioteca_ou_pula() {
        return;
    }
    let documento = Documento::abrir(&ficha(), None).unwrap();
    let permissoes = documento.permissoes();
    assert!(permissoes.modificar);
    assert!(permissoes.preencher);
    assert!(permissoes.imprimir);
}

#[test]
fn renderizar_pagina_nao_vazia() {
    if !biblioteca_ou_pula() {
        return;
    }
    let documento = Documento::abrir(&ficha(), None).unwrap();
    let bitmap = documento.renderizar(0, 595, 842).unwrap();
    assert_eq!(bitmap.largura, 595);
    assert_eq!(bitmap.altura, 842);
    assert_eq!(bitmap.bgra.len(), bitmap.stride * 842);
    let escuros = bitmap
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0] < 128 && pixel[1] < 128 && pixel[2] < 128)
        .count();
    assert!(escuros > 100, "pixels de texto desenhados: {escuros}");
}

#[test]
fn editar_biologia_para_botanica_na_copia() {
    if !biblioteca_ou_pula() {
        return;
    }
    let Some(caminho) = gabarito() else { return };
    let original_antes = std::fs::read(&caminho).unwrap();

    let mut documento = Documento::abrir(&caminho, None).unwrap();
    let trechos_antes = documento.trechos(0).unwrap();
    let biologia = trechos_antes
        .iter()
        .find(|trecho| trecho.texto == "Biologia")
        .unwrap()
        .clone();
    let biologias_antes = trechos_antes
        .iter()
        .filter(|trecho| trecho.texto == "Biologia")
        .count();
    let edicao = EdicaoTrecho {
        pagina: 0,
        indice_objeto: biologia.indice_objeto,
        novo_texto: "Botânica".to_string(),
    };
    // â existe no subset: nada faltando.
    assert!(
        documento
            .conferir_caracteres(std::slice::from_ref(&edicao))
            .unwrap()
            .is_empty()
    );
    documento.trocar_textos(&[edicao]).unwrap();

    let pasta = pasta_temporaria("editar");
    let copia = pasta.join("gabarito-editado.pdf");
    documento.salvar_copia(&copia).unwrap();

    // Original intocado, byte a byte; e salvar por cima dele é recusado.
    assert_eq!(std::fs::read(&caminho).unwrap(), original_antes);
    assert!(documento.salvar_copia(&caminho).is_err());

    // A cópia relê com o texto novo, mesma fonte e mesmo lugar.
    let relido = Documento::abrir(&copia, None).unwrap();
    let trechos = relido.trechos(0).unwrap();
    assert_eq!(trechos.len(), 192);
    let botanica = trechos
        .iter()
        .find(|trecho| trecho.texto == "Botânica")
        .unwrap_or_else(|| {
            panic!(
                "Botânica na cópia; parecidos: {:?}",
                trechos
                    .iter()
                    .filter(|t| t.indice_objeto.abs_diff(biologia.indice_objeto) <= 2)
                    .map(|t| (t.indice_objeto, &t.texto))
                    .collect::<Vec<_>>()
            )
        });
    assert_eq!(botanica.fonte.nome, "DejaVuSansCondensed");
    assert!((botanica.tamanho - biologia.tamanho).abs() < 0.1);
    assert!((botanica.area.x - biologia.area.x).abs() < 0.5);
    assert!((botanica.area.y - biologia.area.y).abs() < 0.5);
    // Há outras células "Biologia" na tabela; só a editada some.
    let depois = trechos
        .iter()
        .filter(|trecho| trecho.texto == "Biologia")
        .count();
    assert_eq!(depois + 1, biologias_antes);
}

#[test]
fn letra_fora_do_subset_e_detectada_antes() {
    if !biblioteca_ou_pula() {
        return;
    }
    let Some(caminho) = gabarito() else { return };
    let mut documento = Documento::abrir(&caminho, None).unwrap();
    let biologia = documento
        .trechos(0)
        .unwrap()
        .into_iter()
        .find(|trecho| trecho.texto == "Biologia")
        .unwrap();
    // Ω não está no subset; ç está. Só o Ω pode ser acusado.
    let edicao = EdicaoTrecho {
        pagina: 0,
        indice_objeto: biologia.indice_objeto,
        novo_texto: "Zoologia Ωç".to_string(),
    };
    let faltantes = documento
        .conferir_caracteres(std::slice::from_ref(&edicao))
        .unwrap();
    assert_eq!(faltantes.len(), 1);
    assert_eq!(faltantes[0].caracteres, vec!['Ω']);

    // A troca é recusada inteira: nada some em silêncio.
    match documento.trocar_textos(&[edicao]) {
        Err(ErroTroca::FaltamCaracteres(itens)) => {
            assert_eq!(itens[0].caracteres, vec!['Ω']);
        }
        outro => panic!("esperava recusa por caractere faltante, veio {outro:?}"),
    }
    let depois = documento.trechos(0).unwrap();
    assert!(depois.iter().any(|trecho| trecho.texto == "Biologia"));
}

#[test]
fn campos_acroform_lidos() {
    if !biblioteca_ou_pula() {
        return;
    }
    let pasta = pasta_temporaria("acroform");
    let caminho = pasta.join("formulario.pdf");
    pdf_teste::criar_acroform_e_desenhos(&caminho).unwrap();

    let documento = Documento::abrir(&caminho, None).unwrap();
    let campos = documento.campos_formulario(0).unwrap();
    let nome = campos
        .iter()
        .find(|campo| campo.nome == "nome_completo")
        .expect("campo nome_completo");
    assert_eq!(nome.tipo, TipoCampo::Texto);
    assert!(!nome.somente_leitura);
    assert!(nome.area.largura > 100.0 && nome.area.altura > 10.0);
    assert!(nome.area.y > 0.0 && nome.area.baixo() < 842.0);
    let aceite = campos
        .iter()
        .find(|campo| campo.nome == "aceite")
        .expect("campo aceite");
    assert_eq!(aceite.tipo, TipoCampo::CaixaMarcacao);

    // PDF sem formulário devolve lista vazia, sem erro.
    let ficha = Documento::abrir(&ficha(), None).unwrap();
    assert!(ficha.campos_formulario(0).unwrap().is_empty());
}

#[test]
fn arquivo_inexistente_erro_claro() {
    if !biblioteca_ou_pula() {
        return;
    }
    let erro = Documento::abrir(&PathBuf::from("/nao/existe.pdf"), None)
        .err()
        .expect("abrir inexistente tem que falhar");
    assert!(erro.contains("Não consegui"), "erro: {erro}");
}
