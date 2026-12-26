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
    // Nome humano, não o cru do PDFium: é o que a lateral
    // mostra e o que casa com a lista do sistema.
    assert_eq!(
        bloco.fonte_original.as_deref(),
        Some("DejaVu Sans Condensed")
    );
    // `nome_fonte` é a escolhida no painel; a família que o
    // PDFium devolve pode ser substituta interna e nunca
    // entra aí — quem nomeia a do documento é fonte_original.
    assert_eq!(bloco.formato.nome_fonte, None);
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

/// Arquivo real guarda palavra a palavra com vão de texto
/// justificado: a frase tem que voltar inteira numa linha e
/// num bloco só, sem Enter picando cada linha do parágrafo.
#[test]
fn frase_palavra_a_palavra_volta_inteira() {
    use bigpdfeditor::modelo::Retangulo;
    use bigpdfeditor::pdfium::{CorRgba, FonteTrecho, Trecho};
    let trecho = |texto: &str, x: f64, y: f64, largura: f64| Trecho {
        pagina: 0,
        indice_objeto: 0,
        texto: texto.to_string(),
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
        area: Retangulo::new(x, y, largura, 9.0),
        invisivel: false,
        girado: false,
    };
    // Vãos de 9pt (0,75 corpo) entre palavras, entrelinha 18pt.
    let trechos = vec![
        trecho("Declaro", 57.0, 100.0, 45.0),
        trecho("que", 111.0, 100.0, 22.0),
        trecho("as", 142.0, 100.0, 13.0),
        trecho("informações", 164.0, 100.0, 70.0),
        trecho("são", 243.0, 100.0, 20.0),
        trecho("verdadeiras", 272.0, 100.0, 68.0),
        trecho("e", 349.0, 100.0, 7.0),
        trecho("autorizo", 57.0, 118.0, 50.0),
        trecho("o", 116.0, 118.0, 8.0),
        trecho("contato.", 133.0, 118.0, 48.0),
    ];
    let linhas = pdfium::linhas_de_trechos(&trechos);
    assert_eq!(linhas.len(), 2, "linhas: {linhas:?}");
    assert_eq!(
        linhas[0].texto,
        "Declaro que as informações são verdadeiras e"
    );
    let blocos = bigpdfeditor::deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 1, "blocos: {blocos:?}");
    assert_eq!(
        blocos[0].texto,
        "Declaro que as informações são verdadeiras e autorizo o contato."
    );
}

/// Página girada (/Rotate 90): área do trecho tem que cair
/// dentro da folha exibida, senão clicar não acerta nada.
#[test]
fn pagina_girada_area_dentro_da_folha() {
    if !biblioteca_ou_pula() {
        return;
    }
    let pasta = pasta_temporaria("girado");
    let caminho = pasta.join("girado.pdf");
    let stream = b"BT /F1 24 Tf 72 720 Td (Frase de teste) Tj ET";
    let objetos: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Rotate 90 \
          /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_vec(),
        format!(
            "<< /Length {} >>\nstream\n{}\nendstream",
            stream.len(),
            String::from_utf8_lossy(stream)
        )
        .into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut deslocamentos = Vec::new();
    for (i, objeto) in objetos.iter().enumerate() {
        deslocamentos.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n", i + 1).bytes());
        pdf.extend(objeto);
        pdf.extend(b"\nendobj\n");
    }
    let xref = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objetos.len() + 1).bytes());
    for d in &deslocamentos {
        pdf.extend(format!("{d:010} 00000 n \n").bytes());
    }
    pdf.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF",
            objetos.len() + 1
        )
        .bytes(),
    );
    std::fs::write(&caminho, pdf).unwrap();
    let doc = Documento::abrir(&caminho, None).unwrap();
    assert_eq!(doc.tamanho_pagina(0).unwrap(), (842.0, 595.0));
    let trechos = doc.trechos(0).unwrap();
    assert_eq!(trechos.len(), 1);
    let area = trechos[0].area;
    assert!(
        area.x >= 0.0 && area.y >= 0.0 && area.direita() <= 842.0 && area.baixo() <= 595.0,
        "área fora da folha exibida: {area:?}"
    );
}

/// Arquivo que guarda **letra por objeto** (cada letra um
/// trecho, caixa de tinta com altura própria): clicar tem
/// que reconhecer a frase inteira, não uma letra por vez.
/// Não pode depender do arquivo.
#[test]
fn frase_letra_a_letra_volta_inteira() {
    use bigpdfeditor::modelo::Retangulo;
    use bigpdfeditor::pdfium::{CorRgba, FonteTrecho, Trecho};
    let frase = "Declaro que as informacoes sao verdadeiras";
    let mut trechos = Vec::new();
    let mut x = 57.0;
    for ch in frase.chars() {
        if ch == ' ' {
            x += 4.0;
            continue;
        }
        // Caixa de tinta: ascendente alta, x-height baixa,
        // descendente funda — centros todos diferentes.
        let (y, altura) = match ch {
            'D' | 'l' | 't' | 'i' | 'f' => (93.4, 8.6),
            'q' | 'p' => (95.5, 8.9),
            _ => (95.5, 6.6),
        };
        trechos.push(Trecho {
            pagina: 0,
            indice_objeto: trechos.len(),
            texto: ch.to_string(),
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
            area: Retangulo::new(x, y, 5.5, altura),
            invisivel: false,
            girado: false,
        });
        x += 6.7;
    }
    let linhas = pdfium::linhas_de_trechos(&trechos);
    assert_eq!(linhas.len(), 1, "linhas: {linhas:?}");
    assert_eq!(linhas[0].texto, frase);
    let blocos = bigpdfeditor::deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 1, "blocos: {blocos:?}");
    assert_eq!(blocos[0].texto, frase);
}

/// Fonte nominal com matriz escalada (24 com matriz 0,5
/// desenha 12): o tamanho reconhecido é o que se vê na
/// folha, senão o editor abre maior que o texto.
#[test]
fn tamanho_e_o_da_folha_nao_o_nominal() {
    if !biblioteca_ou_pula() {
        return;
    }
    let pasta = pasta_temporaria("matriz");
    let caminho = pasta.join("matriz.pdf");
    let stream = b"BT /F1 24 Tf 0.5 0 0 0.5 57 740 Tm (Frase desenhada em doze) Tj ET";
    let objetos: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
          /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_vec(),
        [
            format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes(),
            stream.to_vec(),
            b"\nendstream".to_vec(),
        ]
        .concat(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut posicoes = Vec::new();
    for (i, objeto) in objetos.iter().enumerate() {
        posicoes.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n", i + 1).bytes());
        pdf.extend(objeto);
        pdf.extend(b"\nendobj\n");
    }
    let xref = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objetos.len() + 1).bytes());
    for posicao in &posicoes {
        pdf.extend(format!("{posicao:010} 00000 n \n").bytes());
    }
    pdf.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF",
            objetos.len() + 1
        )
        .bytes(),
    );
    std::fs::write(&caminho, pdf).unwrap();
    let documento = Documento::abrir(&caminho, None).unwrap();
    let trechos = documento.trechos(0).unwrap();
    assert_eq!(trechos.len(), 1, "trechos: {trechos:?}");
    assert!(
        (trechos[0].tamanho - 12.0).abs() < 0.1,
        "tamanho na folha: {}",
        trechos[0].tamanho
    );
}

/// Lista numerada com negrito, palavra por trecho e vão de
/// tinta pequeno entre palavras: abrir pra editar preserva
/// espaços e linhas como no original (defeito do Elton:
/// "ouvirestrela,aponteparacima").
#[test]
fn lista_numerada_negrito_preserva_espacos() {
    use bigpdfeditor::modelo::Retangulo;
    use bigpdfeditor::pdfium::{CorRgba, FonteTrecho, Trecho};
    let trecho = |texto: &str, x: f64, y: f64, largura: f64| Trecho {
        pagina: 0,
        indice_objeto: 0,
        texto: texto.to_string(),
        fonte: FonteTrecho {
            nome: "Helvetica".into(),
            nome_completo: "Helvetica".into(),
            familia: "Helvetica".into(),
            embutida: false,
            peso: 400,
            flags: 0,
        },
        tamanho: 14.0,
        cor: CorRgba {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        },
        area: Retangulo::new(x, y, largura, 11.0),
        invisivel: false,
        girado: false,
    };
    // Vão de tinta de 1,2pt (0,09 corpo) entre palavras.
    let trechos = vec![
        trecho("1.", 80.0, 100.0, 14.0),
        trecho("Quando", 95.2, 100.0, 52.0),
        trecho("ouvir", 144.4, 100.0, 30.0),
        trecho("estrela", 175.6, 100.0, 42.0),
        trecho(",", 218.2, 100.0, 4.0),
        trecho("aponte", 223.4, 100.0, 40.0),
        trecho("para", 264.6, 100.0, 28.0),
        trecho("cima.", 293.8, 100.0, 36.0),
        trecho("2.", 80.0, 122.0, 14.0),
        trecho("Quando", 95.2, 122.0, 48.0),
        trecho("ouvir", 144.4, 122.0, 30.0),
        trecho("caminho", 175.6, 122.0, 55.0),
        trecho(",", 231.2, 122.0, 4.0),
        trecho("mova", 236.4, 122.0, 32.0),
        trecho("os", 269.6, 122.0, 14.0),
        trecho("dedos", 284.8, 122.0, 36.0),
    ];
    let linhas = pdfium::linhas_de_trechos(&trechos);
    assert_eq!(linhas.len(), 2, "linhas: {linhas:?}");
    assert_eq!(
        linhas[0].texto,
        "1. Quando ouvir estrela, aponte para cima."
    );
    assert_eq!(linhas[1].texto, "2. Quando ouvir caminho, mova os dedos");
}

#[test]
fn trecho_coberto_por_posterior_nao_duplica_na_deteccao() {
    use bigpdfeditor::modelo::Retangulo;
    use bigpdfeditor::pdfium::{CorRgba, FonteTrecho, Trecho};
    // Cópia antiga salva com cobertura: original escondido +
    // novo por cima, mesmo lugar. Reabrir só detecta o novo.
    let trecho = |texto: &str, x: f64, y: f64, largura: f64| Trecho {
        pagina: 0,
        indice_objeto: 0,
        texto: texto.to_string(),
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
        area: Retangulo::new(x, y, largura, 9.0),
        invisivel: false,
        girado: false,
    };
    let trechos = vec![
        trecho("Primeiro Nome", 150.0, 100.0, 80.0),
        trecho("Segundo Nome", 150.0, 100.0, 78.0),
        trecho("Rotulo:", 56.0, 100.0, 40.0),
    ];
    let linhas = pdfium::linhas_de_trechos(&trechos);
    let texto: Vec<&str> = linhas.iter().map(|l| l.texto.as_str()).collect();
    assert!(
        texto.iter().any(|t| t.contains("Segundo Nome")),
        "{texto:?}"
    );
    assert!(
        !texto.iter().any(|t| t.contains("Primeiro")),
        "original coberto duplicou: {texto:?}"
    );
}

/// Skia/Google Docs: um glifo por objeto, espaço grudado no
/// glifo final da palavra (minoria) e objetos vazios entre
/// parênteses. Editar não pode virar "AULA29" nem perder o
/// vão do "( )" (bateria do PDF real, 2026-12-24).
#[test]
fn glifo_por_objeto_espaco_grudado_e_parenteses_vazios() {
    use bigpdfeditor::modelo::Retangulo;
    use bigpdfeditor::pdfium::{CorRgba, FonteTrecho, Trecho};
    let trecho = |texto: &str, x: f64, y: f64, largura: f64| Trecho {
        pagina: 0,
        indice_objeto: 0,
        texto: texto.to_string(),
        fonte: FonteTrecho {
            nome: "Montserrat".into(),
            nome_completo: "Montserrat".into(),
            familia: "Montserrat".into(),
            embutida: true,
            peso: 800,
            flags: 0,
        },
        tamanho: 16.0,
        cor: CorRgba {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        },
        area: Retangulo::new(x, y, largura, 13.0),
        invisivel: false,
        girado: false,
    };
    let mut trechos = Vec::new();
    let mut x = 100.0;
    for letra in ["A", "U", "L", "A ", "2", "9"] {
        let largura = if letra.ends_with(' ') { 13.0 } else { 9.0 };
        trechos.push(trecho(letra, x, 80.0, largura));
        x += largura + 1.0;
    }
    // "( ) Os pescadores" com cinco objetos vazios no vão.
    trechos.push(trecho("(", 72.0, 190.0, 4.0));
    for i in 0..5 {
        trechos.push(trecho("", 78.0 + i as f64 * 3.5, 190.0, 3.0));
    }
    trechos.push(trecho(")", 96.0, 190.0, 4.0));
    trechos.push(trecho("Os", 104.0, 190.0, 14.0));
    trechos.push(trecho("pescadores", 122.0, 190.0, 70.0));
    let linhas = pdfium::linhas_de_trechos(&trechos);
    let textos: Vec<&str> = linhas.iter().map(|l| l.texto.as_str()).collect();
    assert!(textos.contains(&"AULA 29"), "{textos:?}");
    assert!(
        textos
            .iter()
            .any(|t| t.starts_with('(') && t.contains(") Os pescadores")),
        "{textos:?}"
    );
}

/// Camada OCR invisível (Tr 3) sobre a imagem escaneada não
/// vira linha/bloco editável; o texto visível continua.
#[test]
fn texto_invisivel_ocr_nao_vira_linha() {
    use bigpdfeditor::modelo::Retangulo;
    use bigpdfeditor::pdfium::{CorRgba, FonteTrecho, Trecho};
    let trecho = |texto: &str, y: f64, invisivel: bool| Trecho {
        pagina: 0,
        indice_objeto: 0,
        texto: texto.to_string(),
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
        area: Retangulo::new(72.0, y, 200.0, 11.0),
        invisivel,
        girado: false,
    };
    let linhas = pdfium::linhas_de_trechos(&[
        trecho("Texto visivel da folha", 100.0, false),
        trecho("OCR escondido sobre a imagem", 100.0, true),
        trecho("So OCR nesta pagina", 140.0, true),
    ]);
    let textos: Vec<&str> = linhas.iter().map(|l| l.texto.as_str()).collect();
    assert_eq!(textos, ["Texto visivel da folha"], "{textos:?}");
}
