//! Regressões da prioridade de produto (2026-12-26):
//! reconhecimento aguçado, tudo dividido por bloco e abrir
//! a edição sem bagunçar. Só abrir não muda linha, posição
//! nem largura; vizinho fica intocado; cópia sem alteração
//! não desloca texto. Dados fictícios.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, pdf_copia, reflow};

fn linha(texto: &str, x: f64, y: f64, largura: f64) -> LinhaTexto {
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(x, y, largura, 10.8),
        tamanho: 12.0,
    }
}

/// Parágrafo de 3 linhas cheias, entrelinha de 15pt.
fn paragrafo() -> Vec<LinhaTexto> {
    vec![
        linha(
            "Primeira linha do parágrafo fictício que enche a margem",
            56.0,
            100.0,
            483.0,
        ),
        linha(
            "segunda linha do mesmo parágrafo também cheia até o fim",
            56.0,
            115.0,
            483.0,
        ),
        linha("terceira linha curta.", 56.0, 130.0, 150.0),
    ]
}

#[test]
fn abrir_preserva_linhas_originais_e_sair_e_noop() {
    let blocos = deteccao::blocos(0, &paragrafo());
    assert_eq!(blocos.len(), 1, "{blocos:?}");
    let bloco = &blocos[0];
    // Editor abre nas linhas reconhecidas, não requebra.
    let abertura = reflow::texto_abertura_editor(bloco);
    assert_eq!(
        abertura.lines().collect::<Vec<_>>(),
        reflow::linhas_texto_original(bloco)
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
    );
    // Mesmo nº de caracteres: cursor/trechos não deslocam.
    assert_eq!(abertura.chars().count(), bloco.texto.chars().count());
    // Abrir e sair sem digitar: modelo idêntico, sem edição.
    assert_eq!(reflow::texto_do_editor(bloco, &abertura), bloco.texto);
    assert!(!bloco.foi_editado());
}

#[test]
fn primeira_tecla_nao_pica_o_paragrafo() {
    let blocos = deteccao::blocos(0, &paragrafo());
    let bloco = &blocos[0];
    let abertura = reflow::texto_abertura_editor(bloco);
    // Digitou no começo: quebras de exibição voltam a espaço.
    let editado = format!("X{abertura}");
    let modelo = reflow::texto_do_editor(bloco, &editado);
    assert_eq!(modelo, format!("X{}", bloco.texto));
    assert!(!modelo.contains('\n'));
    // Enter do usuário no meio fica Enter.
    let com_enter = abertura.replacen("segunda", "segunda\nnova", 1);
    let modelo = reflow::texto_do_editor(bloco, &com_enter);
    assert!(modelo.contains("segunda\nnova"), "{modelo:?}");
    assert_eq!(modelo.matches('\n').count(), 1);
}

#[test]
fn abrir_um_bloco_nao_altera_vizinhos() {
    let mut linhas = paragrafo();
    linhas.push(linha(
        "Vizinho abaixo do parágrafo editado aqui",
        56.0,
        160.0,
        483.0,
    ));
    linhas.push(linha(
        "segunda linha do vizinho intocado.",
        56.0,
        175.0,
        300.0,
    ));
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 2, "{blocos:?}");
    let antes = blocos.clone();
    // Abre o primeiro, digita e sincroniza: só ele muda.
    let abertura = reflow::texto_abertura_editor(&blocos[0]);
    let modelo = reflow::texto_do_editor(&blocos[0], &format!("{abertura} Mais."));
    assert_ne!(modelo, blocos[0].texto);
    assert_eq!(blocos[1], antes[1], "vizinho mexeu ao abrir o bloco");
}

#[test]
fn dois_paragrafos_proximos_nao_fundem() {
    // Respiro de parágrafo (6pt além da entrelinha) separa.
    let mut linhas = paragrafo();
    linhas.push(linha(
        "Segundo parágrafo começa depois do respiro",
        56.0,
        151.0,
        483.0,
    ));
    linhas.push(linha(
        "e continua na linha seguinte dele mesmo.",
        56.0,
        166.0,
        350.0,
    ));
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 2, "{blocos:?}");
    assert!(blocos[0].texto.contains("terceira linha curta"));
    assert!(blocos[1].texto.starts_with("Segundo parágrafo"));
}

#[test]
fn titulo_colado_em_paragrafo_nao_funde() {
    let linhas = vec![
        linha("Título da seção", 56.0, 80.0, 180.0),
        linha(
            "Parágrafo logo abaixo do título colado nele",
            56.0,
            99.8,
            483.0,
        ),
        linha("segunda linha do parágrafo da seção.", 56.0, 114.8, 380.0),
    ];
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 2, "{blocos:?}");
    assert_eq!(blocos[0].texto, "Título da seção");
    assert!(blocos[1].texto.starts_with("Parágrafo logo abaixo"));
}

#[test]
fn item_de_curriculo_em_duas_linhas_e_um_bloco_so() {
    let linhas = vec![
        linha(
            "- Montagem e manutenção de micros e redes: Dogma",
            70.0,
            100.0,
            424.0,
        ),
        linha("treinamentos. Socorro - SP", 70.0, 115.0, 220.0),
        linha("- Outro item do currículo fictício", 70.0, 136.0, 300.0),
    ];
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 2, "{blocos:?}");
    assert!(blocos[0].texto.contains("Dogma"), "{blocos:?}");
    assert!(blocos[0].texto.contains("Socorro - SP"), "{blocos:?}");
    // Abre já quebrado nas 2 linhas reconhecidas.
    let abertura = reflow::texto_abertura_editor(&blocos[0]);
    assert_eq!(abertura.lines().count(), 2, "{abertura:?}");
}

#[test]
fn fator_do_editor_e_medido_no_bloco() {
    let blocos = deteccao::blocos(0, &paragrafo());
    let mut bloco = blocos[0].clone();
    bloco.formato.alinhamento = Alinhamento::Justificado;
    // Espaçamento de letras e condensado herdados entram na
    // medida, como no editor (escala vai por CSS, Tc por tag).
    bloco.formato.espacamento_letras = 0.8;
    bloco.formato.escala_horizontal = 0.85;
    let mut formato_editor = bloco.formato.clone();
    formato_editor.escala_horizontal = 1.0;
    formato_editor.espacamento_palavras = 0.0;
    let mais_larga = reflow::linhas_texto_original(&bloco)
        .iter()
        .map(|l| reflow::largura_texto(l, &formato_editor))
        .fold(0.0f64, f64::max);
    // Cabe com folga: fator 1, abrir não encolhe a letra.
    // No limite exato, respiro de um fio (não quebra no Gtk).
    assert_eq!(
        reflow::fator_abertura_editor(&bloco, mais_larga + 10.0, &formato_editor, 1.0),
        1.0
    );
    let fator_limite = reflow::fator_abertura_editor(&bloco, mais_larga, &formato_editor, 1.0);
    assert!(fator_limite < 1.0 && fator_limite > 0.99, "{fator_limite}");
    // Não cabe por 10%: encolhe só os 10% que faltam.
    let fator = reflow::fator_abertura_editor(&bloco, mais_larga * 0.9, &formato_editor, 1.0);
    assert!((fator - 0.9).abs() < 0.01, "{fator}");
    // Piso: nunca some com a letra.
    assert_eq!(
        reflow::fator_abertura_editor(&bloco, mais_larga * 0.5, &formato_editor, 1.0),
        0.85
    );
}

#[test]
fn copia_sem_alterar_nao_desloca_texto() {
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-abertura-copia-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    let original = pasta.join("original.pdf");
    let stream = "BT /F1 12 Tf 56 778 Td (Cabecalho marcador) Tj ET \
                  BT /F1 12 Tf 56 722 Td (Paragrafo marcador um) Tj ET \
                  BT /F1 12 Tf 56 706 Td (segunda linha dele) Tj ET \
                  BT /F1 12 Tf 56 670 Td (Vizinho marcador) Tj ET";
    let objetos: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
          /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_vec(),
        format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        )
        .into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica \
          /Encoding /WinAnsiEncoding >>"
            .to_vec(),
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
    std::fs::write(&original, pdf).unwrap();

    // Estado reconhecido, nada editado (abriu e saiu).
    let linhas = vec![
        linha("Cabecalho marcador", 56.0, 52.0, 200.0),
        linha("Paragrafo marcador um", 56.0, 108.0, 483.0),
        linha("segunda linha dele", 56.0, 124.0, 483.0),
        linha("Vizinho marcador", 56.0, 160.0, 483.0),
    ];
    let blocos = deteccao::blocos(0, &linhas);
    for bloco in &blocos {
        let abertura = reflow::texto_abertura_editor(bloco);
        assert_eq!(reflow::texto_do_editor(bloco, &abertura), bloco.texto);
        assert!(!bloco.foi_editado());
    }
    let estado = Estado {
        blocos,
        ..Estado::default()
    };
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let doc = lopdf::Document::load(&copia).unwrap();
    let id = doc.get_pages()[&1];
    let conteudo = String::from_utf8_lossy(&doc.get_page_content(id)).into_owned();
    // Posições originais intactas, sem translação de empurrão.
    for marcador in [
        "56 778 Td (Cabecalho marcador)",
        "56 670 Td (Vizinho marcador)",
    ] {
        assert!(conteudo.contains(marcador), "{marcador} sumiu: {conteudo}");
    }
}

#[test]
fn reconhecimento_justificado_e_colunas_nao_fundem() {
    // Trechos como o PDFium entrega: justificado com vãos
    // largos entre palavras continua uma linha por faixa, e
    // coluna da direita não funde com a da esquerda.
    let trecho = |texto: &str, x: f64, y: f64, largura: f64| bigpdfeditor::pdfium::Trecho {
        pagina: 0,
        indice_objeto: 0,
        texto: texto.into(),
        fonte: bigpdfeditor::pdfium::FonteTrecho {
            nome: "Helvetica".into(),
            nome_completo: "Helvetica".into(),
            familia: "Helvetica".into(),
            embutida: false,
            peso: 400,
            flags: 0,
        },
        tamanho: 12.0,
        cor: bigpdfeditor::pdfium::CorRgba {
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
        trecho("Declaro0", 56.0, 100.0, 70.0),
        trecho("que0", 135.0, 100.0, 35.0),
        trecho("tudo0", 179.0, 100.0, 45.0),
        trecho("certo0", 233.0, 100.0, 49.0),
        trecho("Coluna0", 313.0, 100.0, 60.0),
        trecho("direita0", 382.0, 100.0, 70.0),
        trecho("segue0", 461.0, 100.0, 78.0),
        trecho("Declaro1", 56.0, 118.0, 70.0),
        trecho("que1", 135.0, 118.0, 35.0),
        trecho("tudo1", 179.0, 118.0, 45.0),
        trecho("certo1", 233.0, 118.0, 49.0),
        trecho("Coluna1", 313.0, 118.0, 60.0),
        trecho("direita1", 382.0, 118.0, 70.0),
        trecho("segue1", 461.0, 118.0, 78.0),
        trecho("Declaro2", 56.0, 136.0, 70.0),
        trecho("que2", 135.0, 136.0, 35.0),
        trecho("tudo2", 179.0, 136.0, 45.0),
        trecho("certo2", 233.0, 136.0, 49.0),
        trecho("Coluna2", 313.0, 136.0, 60.0),
        trecho("direita2", 382.0, 136.0, 70.0),
        trecho("segue2", 461.0, 136.0, 78.0),
    ];
    let linhas = bigpdfeditor::pdfium::linhas_de_trechos(&trechos);
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 2, "linhas {linhas:?} blocos {blocos:?}");
    assert!(blocos.iter().any(|b| b.texto.contains("Declaro")));
    assert!(blocos.iter().any(|b| b.texto.contains("Coluna")));
    for bloco in &blocos {
        assert!(
            !(bloco.texto.contains("Declaro") && bloco.texto.contains("Coluna")),
            "colunas fundiram: {bloco:?}"
        );
    }
}

#[test]
fn justificado_abre_encostado_na_margem() {
    let blocos = deteccao::blocos(0, &paragrafo());
    let mut bloco = blocos[0].clone();
    bloco.formato.alinhamento = Alinhamento::Justificado;
    let formato_editor = bloco.formato.clone();
    // Margem um fio além da linha medida, como na folha.
    let largura =
        reflow::largura_texto(&reflow::linhas_texto_original(&bloco)[0], &formato_editor) + 40.0;
    let extras = reflow::distribuicao_justificada(&bloco, largura, &formato_editor, 1.0);
    assert!(!extras.is_empty(), "justificado sem distribuição");
    // Só espaços das linhas cheias; última linha não estica.
    let abertura: Vec<char> = reflow::texto_abertura_editor(&bloco).chars().collect();
    let ultima_linha_inicio = abertura.iter().rposition(|c| *c == '\n').unwrap();
    for (pos, extra) in &extras {
        assert_eq!(abertura[*pos], ' ');
        assert!(*pos < ultima_linha_inicio, "última linha esticou");
        assert!(*extra > 0.0 && *extra <= 18.0);
    }
    // Linha cheia + extras encosta na margem (tolerância do teto).
    let linhas = reflow::linhas_texto_original(&bloco);
    let medida = reflow::largura_texto(&linhas[0], &formato_editor);
    let soma: f64 = extras
        .iter()
        .filter(|(pos, _)| *pos < linhas[0].chars().count())
        .map(|(_, e)| e)
        .sum();
    // Encosta com respiro de um fio: nunca passa da caixa.
    assert!(
        medida + soma <= largura && medida + soma > largura - 2.0,
        "medida {medida} + extras {soma} != {largura}"
    );
    // Esquerda não distribui nada.
    bloco.formato.alinhamento = Alinhamento::Esquerda;
    assert!(reflow::distribuicao_justificada(&bloco, largura, &formato_editor, 1.0).is_empty());
}

/// Foto registrada: fim de linha "o e das" encostado na guia
/// da margem. Texto no limite da largura, ao editar,
/// bagunçava o parágrafo: uma letra no meio desligava as
/// quebras originais e a requebra inteira, com margem de
/// segurança de 2% e fonte de tela um fio mais larga,
/// jogava a última palavra pra linha de baixo.
#[test]
fn texto_no_limite_nao_bagunca_ao_editar_uma_letra() {
    let blocos = deteccao::blocos(0, &paragrafo());
    let mut bloco = blocos[0].clone();
    bloco.formato.alinhamento = Alinhamento::Justificado;
    bloco.formato_original = bloco.formato.clone();
    // Largura exata da linha mais larga medida: sem folga.
    let largura = reflow::linhas_texto_original(&bloco)
        .iter()
        .map(|l| reflow::largura_texto(l, &bloco.formato))
        .fold(0.0f64, f64::max);
    bloco.area.largura = largura;
    // Abertura exata mesmo sem folga, e fator com respiro
    // de um fio pra o Gtk não quebrar no limite exato.
    assert_eq!(reflow::texto_abertura_editor(&bloco).lines().count(), 3);
    let fator = reflow::fator_abertura_editor(&bloco, largura, &bloco.formato, 1.0);
    assert!(fator < 1.0 && fator > 0.99, "fator no limite: {fator}");
    assert!(largura * fator < largura);
    // Linha um fio além da caixa: encolhe só o necessário.
    let fator = reflow::fator_abertura_editor(&bloco, largura * 0.97, &bloco.formato, 1.0);
    assert!((fator - 0.97).abs() < 0.01, "fator um fio além: {fator}");
    // Justificado encostado: distribuição não passa da caixa.
    // Linha mais larga já encostada não ganha extra nenhum:
    // esticar ela passaria da caixa e quebraria no Gtk.
    let distribuicao = reflow::distribuicao_justificada(&bloco, largura, &bloco.formato, 1.0);
    let linhas_originais = reflow::linhas_texto_original(&bloco);
    let (indice_larga, _) = linhas_originais
        .iter()
        .enumerate()
        .max_by(|a, b| {
            reflow::largura_texto(a.1, &bloco.formato)
                .total_cmp(&reflow::largura_texto(b.1, &bloco.formato))
        })
        .unwrap();
    let inicio_larga: usize = linhas_originais[..indice_larga]
        .iter()
        .map(|l| l.chars().count() + 1)
        .sum();
    let fim_larga = inicio_larga + linhas_originais[indice_larga].chars().count();
    let extra_primeira: f64 = distribuicao
        .iter()
        .filter(|(pos, _)| *pos >= inicio_larga && *pos < fim_larga)
        .map(|(_, e)| e)
        .sum();
    assert!(
        extra_primeira < 1.0,
        "linha encostada esticou: {extra_primeira}"
    );
    // Uma letra no meio, fonte de tela 3% mais larga:
    // mesmas 3 linhas, mesmas quebras, palavra do limite
    // não cai.
    bloco.texto = bloco
        .texto
        .replacen("parágrafo fictício", "parágrafo fictícioo", 1);
    let medir = |t: &str| reflow::largura_texto(t, &bloco.formato) * 1.03;
    let linhas = reflow::linhas_do_bloco(&bloco, largura, &bloco.formato, &medir);
    assert_eq!(
        linhas.iter().map(|l| l.texto.as_str()).collect::<Vec<_>>(),
        vec![
            "Primeira linha do parágrafo fictícioo que enche a margem",
            "segunda linha do mesmo parágrafo também cheia até o fim",
            "terceira linha curta.",
        ],
        "editar uma letra requebrou o parágrafo no limite"
    );
}

#[test]
fn apagar_letra_no_meio_nao_reseta_buffer_nem_cursor() {
    // Relato registrado: apagar uma letra no meio do
    // parágrafo jogava o cursor pra última letra. Causa:
    // depois da primeira sincronização o bloco vira
    // editado e o buffer com quebras de exibição deixava
    // de ser reconhecido como o mesmo texto — a tela
    // resetava o buffer inteiro.
    let blocos = deteccao::blocos(0, &paragrafo());
    let mut bloco = blocos[0].clone();
    let abertura = reflow::texto_abertura_editor(&bloco);
    assert!(abertura.contains('\n'));
    // Apaga uma letra no meio (Backspace com cursor depois
    // dela) e sincroniza: modelo perde a letra, sem \n.
    let meio = abertura.char_indices().nth(30).map(|(i, _)| i).unwrap();
    let mut buffer: Vec<char> = abertura.chars().collect();
    buffer.remove(29);
    let buffer: String = buffer.into_iter().collect();
    let _ = meio;
    bloco.texto = reflow::texto_do_editor(&bloco, &buffer);
    assert!(!bloco.texto.contains('\n'), "{:?}", bloco.texto);
    // A tela pergunta se o buffer já mostra o bloco: sim,
    // então não troca o texto e o cursor fica onde estava.
    assert!(reflow::buffer_mostra_bloco(&bloco, &buffer));
    // Segunda letra apagada, segunda sincronização: as
    // quebras de exibição continuam reconhecidas.
    let mut buffer2: Vec<char> = buffer.chars().collect();
    buffer2.remove(40);
    let buffer2: String = buffer2.into_iter().collect();
    let modelo2 = reflow::texto_do_editor(&bloco, &buffer2);
    assert!(!modelo2.contains('\n'), "{modelo2:?}");
    bloco.texto = modelo2;
    assert!(reflow::buffer_mostra_bloco(&bloco, &buffer2));
    // Digitar no meio e apagar seleção no meio, idem.
    let mut buffer3: Vec<char> = buffer2.chars().collect();
    buffer3.splice(20..25, "novo".chars());
    let buffer3: String = buffer3.into_iter().collect();
    let modelo3 = reflow::texto_do_editor(&bloco, &buffer3);
    assert!(!modelo3.contains('\n'), "{modelo3:?}");
    bloco.texto = modelo3;
    assert!(reflow::buffer_mostra_bloco(&bloco, &buffer3));
}

#[test]
fn cursor_fica_no_ponto_da_edicao_no_desfazer_refazer() {
    // Desfazer digitação no meio: cursor no ponto onde a
    // letra entrou, não no fim.
    assert_eq!(reflow::cursor_apos_troca("abcXdef", "abcdef", 4), 3);
    // Desfazer apagamento: cursor depois da letra que
    // voltou.
    assert_eq!(reflow::cursor_apos_troca("abdef", "abcdef", 2), 3);
    // Refazer digitação: cursor depois da letra.
    assert_eq!(reflow::cursor_apos_troca("abcdef", "abcXdef", 3), 4);
    // Cursor longe da edição anda junto com o texto.
    assert_eq!(reflow::cursor_apos_troca("abcdef", "abcXYZdef", 6), 9);
    assert_eq!(reflow::cursor_apos_troca("abcdef", "abcXYZdef", 1), 1);
    // Quebra de exibição não desloca o cursor.
    assert_eq!(
        reflow::cursor_apos_troca("linha um\nlinha dois", "linha um linha dois", 12),
        12
    );
}

#[test]
fn marcas_separam_quebra_de_exibicao_de_enter_digitado() {
    // Buffer com quebra de exibição na posição 5 e Enter
    // digitado na 11: só a marcada volta a espaço.
    let buffer = "linha\noutra\nnova";
    assert_eq!(
        reflow::texto_do_editor_marcas(buffer, &[5]),
        "linha outra\nnova"
    );
    // Marca fora do lugar (texto mudou) não inventa troca.
    assert_eq!(reflow::texto_do_editor_marcas(buffer, &[0, 99]), buffer);
}

#[test]
fn questoes_ordinais_sao_blocos_apesar_de_dois_pontos() {
    let linhas = [
        "2º Depois, pinte com zelo.",
        "3º Mostre no desenho: pescadores.",
        "Nome:",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, texto)| LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(56.0, 100.0 + i as f64 * 40.0, 220.0, 12.0),
        tamanho: 12.0,
    })
    .collect::<Vec<_>>();
    let (campos, _) =
        bigpdfeditor::deteccao::campos_e_caixinhas(0, &linhas, 595.0, Formatacao::default());
    assert!(campos.iter().all(|c| c.rotulo == "Nome"), "{campos:?}");
    let blocos = bigpdfeditor::deteccao::blocos(0, &linhas);
    assert!(
        blocos.iter().any(|b| b.texto.contains("3º Mostre")),
        "{blocos:?}"
    );
}
