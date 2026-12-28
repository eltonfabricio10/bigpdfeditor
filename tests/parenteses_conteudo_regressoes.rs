//! Regressão (2026-12-26, foto registrada): "(19)" já existente
//! no documento era reconhecido como caixinha no modo
//! Preencher e o valor azul era desenhado sobre o 19 preto
//! original, deslocado. Parênteses/colchetes com conteúdo
//! colado não são vão vazio: não inventar caixinha nem valor.
//! Número com respiro ("[1 ]", cópia numerada reaberta, onde
//! o vão original tinha espaço) continua valor da caixinha.

use bigpdfeditor::deteccao;
use bigpdfeditor::memoria_padroes::MemoriaPadroes;
use bigpdfeditor::modelo::*;

fn linha(texto: &str, y: f64) -> LinhaTexto {
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(57.0, y, 220.0, 12.0),
        tamanho: 12.0,
    }
}

#[test]
fn parenteses_com_numero_colado_nao_e_caixinha() {
    let linhas = vec![
        linha("(19) Questão de matemática", 100.0),
        linha("Questão (19) do simulado", 130.0),
        linha("[19] item da lista", 160.0),
        linha("(2) Informática", 190.0),
        linha("Resposta (19)", 220.0),
    ];
    let (_, caixinhas) = deteccao::campos_e_caixinhas(0, &linhas, 595.0, Formatacao::default());
    assert!(
        caixinhas.is_empty(),
        "número existente virou caixinha: {caixinhas:?}"
    );
}

#[test]
fn padrao_aprendido_nao_inventa_caixinha_sobre_numero() {
    // Memória de padrões com caixinha apertada aprendida:
    // "()" colado marca, mas "(19)" colado continua conteúdo.
    let padroes = MemoriaPadroes::de_texto("caixinha_apertada=3\nlista_numerada=2\n");
    let linhas = vec![linha("Aceita(19)Sim", 100.0), linha("Aceita()Sim", 130.0)];
    let (_, caixinhas) = deteccao::campos_e_caixinhas_com_padroes(
        0,
        &linhas,
        595.0,
        Formatacao::default(),
        &padroes,
    );
    assert_eq!(caixinhas.len(), 1, "{caixinhas:?}");
    assert!(caixinhas[0].texto.is_empty(), "{caixinhas:?}");
}

#[test]
fn numero_com_respiro_continua_valor_da_caixinha() {
    // Cópia numerada reaberta: o vão tinha espaço e o número
    // foi desenhado dentro dele ("[1 ]", "( 3 )" da atividade
    // de ordenar). Isso é preenchimento, relê como valor.
    let linhas = vec![
        linha("[1 ] Elétrica", 100.0),
        linha("(3 ) Os pescadores encontraram a cabeça", 130.0),
        linha("( ) Sim", 160.0),
        linha("[ ] Não", 190.0),
        linha("[X] Aceito", 220.0),
    ];
    let (_, caixinhas) = deteccao::campos_e_caixinhas(0, &linhas, 595.0, Formatacao::default());
    let resumo: Vec<(&str, &str, bool)> = caixinhas
        .iter()
        .map(|c| (c.rotulo.as_str(), c.texto.as_str(), c.marcada))
        .collect();
    assert_eq!(
        resumo,
        vec![
            ("Elétrica", "1", false),
            ("Os pescadores encontraram a cabeça", "3", false),
            ("Sim", "", false),
            ("Não", "", false),
            ("Aceito", "", true),
        ]
    );
    // Valor relido já está desenhado na página: texto igual
    // ao original, pra prévia/cópia não desenharem outro.
    assert!(caixinhas.iter().all(|c| c.texto == c.texto_original));
}
