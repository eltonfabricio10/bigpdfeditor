//! Traduções gettext: completude dos `po/*.po` (toda msgid
//! traduzida nos 12, marcadores preservados) e escolha de idioma.

use bigpdfeditor::config::Config;
use bigpdfeditor::idioma::{Idioma, TODOS, preencher};
use std::collections::BTreeSet;

/// Sem msgfmt no build não há `.mo`: a parte que lê tradução
/// compilada pula com aviso (a completude dos `.po` continua
/// conferida). Com msgfmt, falha de tradução continua falha.
fn traducoes_compiladas() -> bool {
    let compiladas = option_env!("BIGPDFEDITOR_TRADUCOES_COMPILADAS") == Some("1");
    if !compiladas {
        eprintln!("pulando leitura de .mo: msgfmt ausente no build (instale gettext)");
    }
    compiladas
}

fn marcadores(texto: &str) -> BTreeSet<String> {
    let mut saida = BTreeSet::new();
    let mut resto = texto;
    while let Some(inicio) = resto.find('{') {
        let depois = &resto[inicio + 1..];
        let Some(fim) = depois.find('}') else { break };
        saida.insert(depois[..fim].to_string());
        resto = &depois[fim + 1..];
    }
    saida
}

/// Lê um .po simples (msgid/msgstr de uma linha, como os nossos).
fn ler_po(caminho: &std::path::Path) -> Vec<(String, String)> {
    let conteudo = std::fs::read_to_string(caminho)
        .unwrap_or_else(|e| panic!("ler {}: {e}", caminho.display()));
    let mut pares = Vec::new();
    let mut msgid: Option<String> = None;
    for linha in conteudo.lines() {
        if let Some(resto) = linha.strip_prefix("msgid \"") {
            msgid = Some(desescapar(resto.strip_suffix('\"').unwrap_or(resto)));
        } else if let Some(resto) = linha.strip_prefix("msgstr \"")
            && let Some(id) = msgid.take()
            && !id.is_empty()
        {
            pares.push((id, desescapar(resto.strip_suffix('\"').unwrap_or(resto))));
        }
    }
    pares
}

fn desescapar(texto: &str) -> String {
    texto
        .replace("\\n", "\n")
        .replace("\\\"", "\"")
        .replace("\\\\", "\\")
}

#[test]
fn pos_completos_traduzidos_e_mesmos_marcadores() {
    let raiz = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("po");
    let pot = ler_po(&raiz.join("bigpdfeditor.pot"));
    assert!(pot.len() >= 90, "pot encolheu: {}", pot.len());
    for codigo in [
        "pt_BR", "en", "es", "fr", "de", "it", "nl", "ru", "zh_CN", "ja", "ar", "he",
    ] {
        let pares = ler_po(&raiz.join(format!("{codigo}.po")));
        assert_eq!(pares.len(), pot.len(), "{codigo}: nº de entradas");
        for ((msgid, msgstr), (msgid_pot, _)) in pares.iter().zip(pot.iter()) {
            assert_eq!(msgid, msgid_pot, "{codigo}: msgid fora de ordem");
            assert!(
                !msgstr.trim().is_empty(),
                "{codigo} sem tradução pra {msgid:?}"
            );
            assert_eq!(
                marcadores(msgstr),
                marcadores(msgid),
                "{codigo} marcadores diferentes em {msgid:?}: {msgstr:?}"
            );
        }
    }
    if !traducoes_compiladas() {
        return;
    }
    // E o runtime entrega os textos de cada idioma (gettext).
    let referencia = Idioma::PtBr.textos().todos();
    for idioma in TODOS {
        let textos = idioma.textos().todos();
        assert_eq!(textos.len(), referencia.len(), "{idioma:?}");
        for (nome, valor) in &textos {
            assert!(!valor.trim().is_empty(), "{idioma:?} sem texto em {nome}");
        }
    }
    assert_ne!(
        Idioma::De.textos().configuracoes,
        Idioma::PtBr.textos().configuracoes,
        "alemão caiu no português: .mo não foi lido"
    );
}

#[test]
fn idioma_guardado_na_config_e_automatico() {
    let config = Config::de_texto("idioma=de\n");
    assert_eq!(config.idioma, Some(Idioma::De));
    assert_eq!(config.idioma_em_uso(), Idioma::De);
    assert!(config.para_texto().contains("idioma=de"));

    let config = Config::de_texto("idioma=auto\n");
    assert_eq!(config.idioma, None);
    assert!(config.para_texto().contains("idioma=auto"));

    // Código estranho não quebra: volta pro automático.
    let config = Config::de_texto("idioma=xx-YY\n");
    assert_eq!(config.idioma, None);

    assert_eq!(Idioma::de_codigo("pt_BR.UTF-8"), Some(Idioma::PtBr));
    assert_eq!(Idioma::de_codigo("zh_CN"), Some(Idioma::ZhCn));
    assert_eq!(Idioma::de_codigo("C"), None);
}

#[test]
fn formato_data_padrao_por_idioma_e_definido_manda() {
    let mut config = Config::de_texto("idioma=en\n");
    assert_eq!(config.formato_data_em_uso(), "mm/dd/yyyy");
    config.formato_data = "dd/mm/aaaa".to_string();
    assert_eq!(config.formato_data_em_uso(), "dd/mm/aaaa");

    let config = Config::de_texto("idioma=ja\n");
    assert_eq!(config.formato_data_em_uso(), "aaaa/mm/dd");
}

#[test]
fn preencher_troca_marcadores() {
    if !traducoes_compiladas() {
        return;
    }
    let saida = preencher(Idioma::De.textos().pagina_de, &[("total", "5")]);
    assert_eq!(saida, "von 5");
    assert!(!saida.contains("{total}"));

    let saida = preencher(Idioma::PtBr.textos().pagina_de, &[("total", "5")]);
    assert_eq!(saida, "de 5");
}

#[test]
fn sugestao_reconhece_rotulo_em_outro_idioma() {
    let config = Config {
        nome: "Fulano de Tal".to_string(),
        telefone: "11 99999-0000".to_string(),
        ..Config::default()
    };
    assert_eq!(config.sugestao("Name:"), Some("Fulano de Tal"));
    assert_eq!(config.sugestao("Telefon:"), Some("11 99999-0000"));
    assert_eq!(config.sugestao("名前："), Some("Fulano de Tal"));
}
