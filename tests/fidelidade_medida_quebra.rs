//! Regressão de fidelidade da medida: a cópia tem de quebrar a
//! linha no mesmo ponto que o editor/prévia mostram (2026-12-30).
//! Três frentes da revisão:
//! 1. Letra nova fora da tabela `/Widths` do original media
//!    `0,5 em` fixo na cópia, enquanto o editor media na
//!    reserva real — CJK media metade e a linha transbordava.
//! 2. Sem `/Encoding`, a reutilização do original chutava
//!    WinAnsi em fonte embutida de codificação própria: o
//!    glifo da cópia saía trocado em silêncio.
//! 3. Palavra com hífen descia inteira na cópia enquanto o
//!    editor (Pango) quebrava no hífen que coubesse.
//!    Dados fictícios.

use bigpdfeditor::fonte::{Codificador, FontePronta};
use bigpdfeditor::modelo::{Formatacao, RESPIRO_CAMPO, tamanho_campo_cabendo};
use bigpdfeditor::reflow;
use lopdf::{Dictionary, Document, Object};
use std::collections::HashMap;
use std::sync::Arc;

#[test]
fn letra_fora_da_tabela_medida_na_reserva_da_previa() {
    // Original reutilizada com `/Widths` só de "a" e "b" etc.: a
    // letra nova tem de medir na reserva que o editor usa
    // (`reflow::largura_reserva`), nunca em 0,5 em fixo.
    let mut mapa = HashMap::new();
    mapa.insert('a', vec![b'a']);
    mapa.insert('b', vec![b'b']);
    mapa.insert('c', vec![b'c']);
    mapa.insert('d', vec![b'd']);
    mapa.insert(' ', vec![b' ']);
    let mut larguras: HashMap<char, f64> = HashMap::new();
    larguras.insert('a', 0.30);
    larguras.insert('b', 0.30);
    larguras.insert('c', 0.30);
    larguras.insert('d', 0.30);
    larguras.insert(' ', 0.25);
    let pronta = FontePronta {
        apelido: "F1".to_string(),
        codificador: Codificador::Mapa(Arc::new(mapa)),
        larguras: Some(Arc::new(larguras)),
        descricao: "original|Ficticia".to_string(),
        engrossar: 0.0,
    };
    let formato = Formatacao {
        tamanho: 10.0,
        ..Formatacao::default()
    };

    // Sem família candidata: reserva = genérica da classe.
    // "W" não está na tabela — tem de medir como a prévia mede.
    let esperado = reflow::largura_reserva('W', &formato);
    let largura = pronta.largura("aW", &formato);
    assert!(
        (largura - (0.30 + esperado) * 10.0).abs() < 1e-9,
        "letra nova mediu {largura}, esperava (0,30 + {esperado}) × 10 da reserva"
    );

    // Com candidata (nome do original do bloco): a reserva da
    // prévia e a da cópia são a mesma família — medir igual.
    let mut com_candidata = formato.clone();
    com_candidata.nome_fonte = Some("DejaVu Sans".to_string());
    let esperado_candidata = reflow::largura_reserva('W', &com_candidata);
    let largura_candidata = pronta.largura("aW", &com_candidata);
    assert!(
        (largura_candidata - (0.30 + esperado_candidata) * 10.0).abs() < 1e-9,
        "com candidata mediu {largura_candidata}, esperava (0,30 + {esperado_candidata}) × 10"
    );
}

#[test]
fn kern_da_fonte_pronta_conta_pares_como_o_desenho() {
    // Tc mora entre letras da palavra (pares sem espaço), não
    // depois do espaço nem no fim: medir por caractere contava
    // um Tc a mais por linha e a cópia alinhava deslocada.
    let mut mapa = HashMap::new();
    for (c, codigo) in [
        ('a', b'a'),
        ('b', b'b'),
        ('c', b'c'),
        ('d', b'd'),
        (' ', b' '),
    ] {
        mapa.insert(c, vec![codigo]);
    }
    let mut larguras: HashMap<char, f64> = HashMap::new();
    larguras.insert('a', 0.30);
    larguras.insert('b', 0.30);
    larguras.insert('c', 0.30);
    larguras.insert('d', 0.30);
    larguras.insert(' ', 0.25);
    let pronta = FontePronta {
        apelido: "F1".to_string(),
        codificador: Codificador::Mapa(Arc::new(mapa)),
        larguras: Some(Arc::new(larguras)),
        descricao: "original|Ficticia".to_string(),
        engrossar: 0.0,
    };
    let mut formato = Formatacao {
        tamanho: 10.0,
        ..Formatacao::default()
    };
    formato.espacamento_letras = 1.0;
    formato.espacamento_palavras = 0.5;
    // Natural (0,30+0,30+0,25+0,30+0,30)×10 = 14,5; pares "ab"
    // e "cd" = 2×1,0; espaço = 0,5 → 17,0 (por caractere eram
    // 19,5 — um Tc depois do espaço e no fim da palavra).
    let largura = pronta.largura("ab cd", &formato);
    assert!(
        (largura - 17.0).abs() < 1e-9,
        "Tc/Tw mediu {largura}, esperava 17,0 contando pares"
    );
}

#[test]
fn sem_encoding_so_base14_reutiliza_winansi() {
    let mut doc = Document::with_version("1.5");
    let mut fontes = Dictionary::new();

    // Base-14 sem /Encoding: WinAnsi na prática, reutiliza.
    let mut helvetica = Dictionary::new();
    helvetica.set("Type", Object::Name(b"Font".to_vec()));
    helvetica.set("Subtype", Object::Name(b"Type1".to_vec()));
    helvetica.set("BaseFont", Object::Name(b"Helvetica-Bold".to_vec()));
    let id_helvetica = doc.add_object(Object::Dictionary(helvetica));

    // Embutida sem /Encoding: codificação própria no cmap não
    // dá pra chutar — sem reutilizar, cai na equivalente.
    let mut propria = Dictionary::new();
    propria.set("Type", Object::Name(b"Font".to_vec()));
    propria.set("Subtype", Object::Name(b"TrueType".to_vec()));
    propria.set(
        "BaseFont",
        Object::Name(b"CodificacaoPropriaFicticia".to_vec()),
    );
    let id_propria = doc.add_object(Object::Dictionary(propria));

    fontes.set("F1", Object::Reference(id_helvetica));
    fontes.set("F2", Object::Reference(id_propria));
    let mut recursos = Dictionary::new();
    recursos.set("Font", Object::Dictionary(fontes));

    let helvetica = bigpdfeditor::fonte::analisar_original(&doc, &recursos, "F1").unwrap();
    assert!(
        helvetica
            .reutilizavel_para("Palavra nova", "Palavra")
            .is_some(),
        "base-14 sem /Encoding segue WinAnsi e reutiliza"
    );

    let propria = bigpdfeditor::fonte::analisar_original(&doc, &recursos, "F2").unwrap();
    assert!(
        propria
            .reutilizavel_para("Palavra nova", "Palavra")
            .is_none(),
        "embutida sem /Encoding não se reutiliza: chutar WinAnsi troca glifo"
    );
}

#[test]
fn texto_longo_de_campo_encolhe_igual_na_tela_e_na_copia() {
    // Antes: a cópia encolhia o texto que não cabia e a tela
    // desenhava vazando da borda — o usuário via uma coisa e
    // recebia outra. Mesma conta (`tamanho_campo_cabendo`) nos
    // dois lados, com o mesmo respiro de 2 pt.
    let formato = Formatacao {
        tamanho: 12.0,
        ..Formatacao::default()
    };
    assert_eq!(RESPIRO_CAMPO, 2.0);
    // Cabe (50 ≤ 100 − 2): tamanho igual.
    assert_eq!(tamanho_campo_cabendo(&formato, 100.0, 50.0).tamanho, 12.0);
    // Não cabe (150 > 98): 12 × 98 / 150 = 7,84.
    let encolhido = tamanho_campo_cabendo(&formato, 100.0, 150.0).tamanho;
    assert!(
        (encolhido - 12.0 * 98.0 / 150.0).abs() < 1e-9,
        "{encolhido}"
    );
    // Nunca abaixo de 6 pt.
    assert_eq!(tamanho_campo_cabendo(&formato, 100.0, 1000.0).tamanho, 6.0);
}

#[test]
fn palavra_com_hifen_quebra_no_hifen_igual_ao_editor() {
    // Medida determinística: 4 pt por caractere, espaço incluso.
    let formato = Formatacao::default();
    let medir = |t: &str| t.chars().count() as f64 * 4.0;
    // Largura útil = 55 × 0,98 = 53,9 pt: "uma composta-XX"
    // (60 pt com o espaço) não cabe inteiro, mas "uma
    // composta-" (52 pt) cabe — o Pango quebraria aí.
    let linhas = reflow::quebrar_paragrafo_medido("uma composta-XX", 55.0, &formato, &medir);
    assert_eq!(linhas.len(), 2, "linhas: {linhas:?}");
    assert_eq!(linhas[0].texto, "uma composta-");
    assert_eq!(linhas[1].texto, "XX");
    // Índice de "XX" no texto todo: "uma composta-" tem 13 chars.
    assert_eq!(linhas[1].inicio, 13);

    // Sem hífen, a palavra inteira continua descendo pro
    // comportamento de sempre.
    let linhas = reflow::quebrar_paragrafo_medido("uma compridaaqui", 55.0, &formato, &medir);
    assert_eq!(linhas.len(), 2);
    assert_eq!(linhas[0].texto, "uma");
    assert_eq!(linhas[1].texto, "compridaaqui");

    // Cabe tudo: uma linha só, hífen não é desculpa pra quebrar.
    let linhas = reflow::quebrar_paragrafo_medido("cabe curta-XX", 55.0, &formato, &medir);
    assert_eq!(linhas.len(), 1);
    assert_eq!(linhas[0].texto, "cabe curta-XX");
}
