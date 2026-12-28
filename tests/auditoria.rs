//! Auditoria: estresse e regressões (config/content lixo, PDF
//! corrompido, muitas páginas, palavra gigante, histórico longo).

use bigpdfeditor::config::Config;
use bigpdfeditor::historico::Historico;
use bigpdfeditor::modelo::*;
use bigpdfeditor::{conteudo, pdf_copia, pdf_teste, reflow};
use std::path::PathBuf;

fn pasta(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-auditoria-{nome}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

/// Gerador determinístico simples (fuzz leve sem dependência).
struct Aleatorio(u64);
impl Aleatorio {
    fn proximo(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        self.0 >> 33
    }
}

#[test]
fn config_lixo_nao_derruba() {
    let mut aleatorio = Aleatorio(42);
    for _ in 0..2000 {
        let tamanho = (aleatorio.proximo() % 400) as usize;
        let texto: String = (0..tamanho)
            .map(|_| (32 + (aleatorio.proximo() % 95)) as u8 as char)
            .collect();
        let config = Config::de_texto(&texto);
        let _ = config.para_texto();
        let _ = config.idioma_em_uso();
        let _ = config.formato_data_em_uso();
    }
    // Valores absurdos conhecidos.
    let config = Config::de_texto(
        "idioma=xx\ntamanho=-999\ncor=zzz\njeito_barra=banana\nformato_data=\n=sem chave\n",
    );
    assert!(config.idioma.is_none());
}

#[test]
fn pdf_corrompido_e_vazio_dao_erro_sem_panic() {
    let pasta = pasta("corrompido");
    for (nome, bytes) in [
        ("vazio.pdf", Vec::new()),
        ("lixo.pdf", b"isto nao e um pdf".to_vec()),
        ("cabecalho.pdf", b"%PDF-1.5\nlixo lixo lixo".to_vec()),
    ] {
        let original = pasta.join(nome);
        std::fs::write(&original, bytes).unwrap();
        let destino = pasta.join("copia.pdf");
        assert!(
            pdf_copia::salvar_copia(&original, &destino, &Estado::default()).is_err(),
            "{nome} devia dar erro"
        );
    }
}

#[test]
fn content_stream_lixo_nao_derruba() {
    let pasta = pasta("fluxo");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let mut aleatorio = Aleatorio(7);
    for rodada in 0..60 {
        let mut doc = lopdf::Document::load(&original).unwrap();
        let pagina_id = doc.get_pages()[&1];
        let conteudo_id = doc
            .get_object(pagina_id)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Contents")
            .unwrap()
            .as_reference()
            .unwrap();
        let lixo: Vec<u8> = (0..600)
            .map(|_| (aleatorio.proximo() % 256) as u8)
            .collect();
        if let Ok(objeto) = doc.get_object_mut(conteudo_id) {
            *objeto = lopdf::Object::Stream(lopdf::Stream::new(lopdf::Dictionary::new(), lixo));
        }
        // Parse dos grupos e salvar não podem panicar.
        let _ = conteudo::grupos_da_pagina(&doc, pagina_id);
        let destino = pasta.join(format!("lixo-{rodada}.pdf"));
        doc.save(&destino).unwrap();
        let copia = pasta.join(format!("lixo-{rodada}-copia.pdf"));
        let _ = pdf_copia::salvar_copia(&destino, &copia, &Estado::default());
    }
}

#[test]
fn muitas_paginas_salva_campo_na_ultima() {
    let pasta = pasta("muitas");
    let original = pasta.join("muitas.pdf");
    pdf_teste::criar_muitas_paginas(&original, 300).unwrap();
    let mut estado = Estado::default();
    estado.campos.push(Campo {
        pagina: 299,
        pagina_original: 299,
        rotulo: "Nome".into(),
        area: Retangulo::new(150.0, 112.0, 389.0, 18.0),
        texto: "Pessoa Fictícia".into(),
        texto_original: String::new(),
        formato: Formatacao::default(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    });
    let copia = pasta.join("muitas-copia.pdf");
    let relatorio = pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    assert_eq!(relatorio.campos_preenchidos, 1);
    let doc = lopdf::Document::load(&copia).unwrap();
    assert_eq!(doc.get_pages().len(), 300);
    let texto = doc.extract_text(&[300]).unwrap_or_default();
    assert!(texto.contains("Pessoa"), "texto da última página: {texto}");
}

#[test]
fn palavra_gigante_e_emoji_quebram_sem_vazar() {
    let formato = Formatacao::default();
    let gigante = "a".repeat(100_000);
    let inicio = std::time::Instant::now();
    let linhas = reflow::quebrar(&gigante, 400.0, &formato);
    assert!(inicio.elapsed().as_secs() < 5, "reflow gigante lento");
    assert!(linhas.len() > 100);
    for linha in &linhas {
        assert!(reflow::largura_texto(linha, &formato) <= 400.0 * 1.02);
    }
    // CJK/emoji ocupam largura cheia na estimativa.
    let cjk = "中文中文中文中文中文中文中文中文中文中文";
    for linha in reflow::quebrar(cjk, 200.0, &formato) {
        assert!(reflow::largura_texto(&linha, &formato) <= 200.0 * 1.02);
    }
    let emoji = "😀".repeat(60);
    for linha in reflow::quebrar(&emoji, 200.0, &formato) {
        assert!(reflow::largura_texto(&linha, &formato) <= 200.0 * 1.02);
    }
}

#[test]
fn historico_longo_desfaz_e_refaz() {
    let mut historico = Historico::new();
    let mut estado = Estado::default();
    for i in 0..500 {
        historico.registrar(&estado);
        estado.campos.push(Campo {
            pagina: 0,
            pagina_original: 0,
            rotulo: format!("Campo {i}"),
            area: Retangulo::new(0.0, 0.0, 10.0, 10.0),
            texto: String::new(),
            texto_original: String::new(),
            formato: Formatacao::default(),
            deslocamento: (0.0, 0.0),
            apagado: false,
            valor_no_fluxo: false,
        });
    }
    let mut desfazeres = 0;
    while let Some(anterior) = historico.desfazer(&estado) {
        estado = anterior;
        desfazeres += 1;
        assert!(desfazeres <= 100, "histórico sem limite");
    }
    assert!(desfazeres > 0);
    assert!(historico.refazer(&estado).is_some());
}

#[test]
fn copia_nao_sobrescreve_original_nem_por_link() {
    let pasta = pasta("link");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let antes = std::fs::read(&original).unwrap();
    assert!(pdf_copia::salvar_copia(&original, &original, &Estado::default()).is_err());
    #[cfg(unix)]
    {
        let link = pasta.join("link.pdf");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&original, &link).unwrap();
        assert!(pdf_copia::salvar_copia(&original, &link, &Estado::default()).is_err());
    }
    assert_eq!(std::fs::read(&original).unwrap(), antes);
}

#[test]
fn salvar_sem_edicao_preserva_texto() {
    let pasta = pasta("sem-edicao");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let copia = pasta.join("ficha-copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &Estado::default()).unwrap();
    let doc = lopdf::Document::load(&copia).unwrap();
    let texto = doc.extract_text(&[1]).unwrap_or_default();
    assert!(texto.contains("Ficha"), "{texto}");
}

#[test]
fn rotacao_e_recorte_convertem_ida_e_volta() {
    for rotacao in [0, 90, 180, 270] {
        let caixa = conteudo::CaixaPagina {
            media: (595.0, 842.0),
            crop: (20.0, 30.0, 575.0, 812.0),
            rotacao,
        };
        let area = Retangulo::new(100.0, 120.0, 200.0, 18.0);
        let volta = caixa.para_tela(caixa.para_conteudo(area));
        assert!(
            (volta.x - area.x).abs() < 0.01
                && (volta.y - area.y).abs() < 0.01
                && (volta.largura - area.largura).abs() < 0.01
                && (volta.altura - area.altura).abs() < 0.01,
            "rotação {rotacao}: {volta:?} != {area:?}"
        );
    }
}

#[test]
fn pagina_rotacionada_salva_campo_no_lugar() {
    let pasta = pasta("rotacionada");
    let original = pasta.join("rotacionada.pdf");
    pdf_teste::criar_rotacionada(&original).unwrap();
    // Campo nas coordenadas da tela (página deitada 842x595):
    // perto do topo da folha exibida.
    let mut estado = Estado::default();
    estado.campos.push(Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: "Nome".into(),
        area: Retangulo::new(150.0, 60.0, 300.0, 18.0),
        texto: "Pessoa Fictícia".into(),
        texto_original: String::new(),
        formato: Formatacao::default(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    });
    let copia = pasta.join("rotacionada-copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let doc = lopdf::Document::load(&copia).unwrap();
    let texto = doc.extract_text(&[1]).unwrap_or_default();
    assert!(texto.contains("Pessoa"), "{texto}");
    // O texto desenhado, convertido de volta pra tela, fica onde
    // o campo estava (não no canto oposto).
    let pagina_id = doc.get_pages()[&1];
    let caixa = conteudo::caixa_pagina(&doc, pagina_id);
    let grupos = conteudo::grupos_da_pagina(&doc, pagina_id);
    let desenhado = grupos
        .iter()
        .filter(|g| g.tipo == conteudo::Tipo::Texto)
        .filter_map(|g| g.area)
        .map(|a| caixa.para_tela(a))
        .find(|a| (a.y - 60.0).abs() < 25.0 && a.x > 100.0);
    assert!(desenhado.is_some(), "campo fora do lugar na tela");
}

#[test]
fn pdf_cifrado_recusa_salvar_sem_corromper() {
    let pasta = pasta("cifrado");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let mut doc = lopdf::Document::load(&original).unwrap();
    doc.trailer.set(
        "Encrypt",
        lopdf::Object::Dictionary(lopdf::Dictionary::new()),
    );
    doc.save(&original).unwrap();
    let copia = pasta.join("copia.pdf");
    let erro = pdf_copia::salvar_copia(&original, &copia, &Estado::default()).unwrap_err();
    // A palavra da recusa vem da tradução compilada; sem
    // msgfmt a interface cai no inglês e o teste não fica
    // vermelho por ambiente — a recusa em si é o que importa.
    if option_env!("BIGPDFEDITOR_TRADUCOES_COMPILADAS") == Some("1") {
        assert!(erro.contains("protegido"), "{erro}");
    } else {
        eprintln!("sem .mo compilado: conferindo só a recusa, não o idioma dela");
        assert!(!erro.trim().is_empty(), "recusa sem mensagem");
    }
    assert!(!copia.exists());
}

#[test]
fn fluxo_ilegivell_nao_apaga_pagina_ao_editar() {
    let pasta = pasta("fluxo-ilegivell");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let mut doc = lopdf::Document::load(&original).unwrap();
    let pagina_id = doc.get_pages()[&1];
    // Contents apontando pra algo que não é fluxo: ilegível.
    if let Ok(pagina) = doc.get_object_mut(pagina_id).and_then(|o| o.as_dict_mut()) {
        pagina.set(
            "Contents",
            lopdf::Object::Dictionary(lopdf::Dictionary::new()),
        );
    }
    doc.save(&original).unwrap();
    let mut estado = Estado::default();
    estado.blocos.push(Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 400.0, 483.0, 48.0),
        texto_original: "x".into(),
        texto: "texto editado".into(),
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
    });
    let copia = pasta.join("copia.pdf");
    assert!(pdf_copia::salvar_copia(&original, &copia, &estado).is_err());
    assert!(!copia.exists(), "não pode salvar página apagada");
}

#[test]
fn reeditar_a_propria_copia_nao_colide_recurso() {
    let pasta = pasta("reeditar");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let campo = |texto: &str, y: f64| Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: "Nome".into(),
        area: Retangulo::new(150.0, y, 389.0, 18.0),
        texto: texto.into(),
        texto_original: String::new(),
        formato: Formatacao::default(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    };
    let mut estado = Estado::default();
    estado.campos.push(campo("Primeiro Nome", 112.0));
    let copia1 = pasta.join("copia1.pdf");
    pdf_copia::salvar_copia(&original, &copia1, &estado).unwrap();
    // Reabre a cópia e preenche outro campo: o primeiro texto
    // achatado não pode mudar nem sumir.
    let mut estado2 = Estado::default();
    estado2.campos.push(campo("Segundo Nome", 148.0));
    let copia2 = pasta.join("copia2.pdf");
    pdf_copia::salvar_copia(&copia1, &copia2, &estado2).unwrap();
    let doc = lopdf::Document::load(&copia2).unwrap();
    let texto = doc.extract_text(&[1]).unwrap_or_default();
    assert!(texto.contains("Primeiro Nome"), "{texto}");
    assert!(texto.contains("Segundo Nome"), "{texto}");
}

#[test]
fn corrigir_letra_sem_mudar_linhas_nao_empurra_resto() {
    let pasta = pasta("delta");
    let original = pasta.join("tabela.pdf");
    pdf_teste::criar_com_tabela(&original).unwrap();
    let paragrafo = "Este parágrafo vai ser editado e crescer bastante, empurrando tudo que vem abaixo dele: a linha, a tabela e o texto final.";
    let mut estado = Estado::default();
    estado.blocos.push(Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 108.0, 483.0, 36.0),
        texto_original: paragrafo.into(),
        texto: paragrafo.replace("editado", "corrigido"),
        formato: Formatacao {
            tamanho: 12.0,
            ..Formatacao::default()
        },
        formato_original: Formatacao {
            tamanho: 12.0,
            ..Formatacao::default()
        },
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
    });
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let doc = lopdf::Document::load(&copia).unwrap();
    let grupos = conteudo::grupos_da_pagina(&doc, doc.get_pages()[&1]);
    let linha_y = grupos
        .iter()
        .flat_map(|g| &g.segmentos)
        .filter(|s| (s.x2 - s.x1).abs() > 400.0 && (s.y2 - s.y1).abs() < 2.0)
        .map(|s| s.y1)
        .fold(f64::MAX, f64::min);
    assert!(
        (linha_y - 170.0).abs() < 6.0,
        "linha empurrada à toa: {linha_y}"
    );
}

#[test]
fn config_escape_nan_e_sugestao() {
    let config = Config {
        nome: "Fulano\nassinatura=/tmp/x".into(),
        ..Config::default()
    };
    let volta = Config::de_texto(&config.para_texto());
    assert_eq!(volta.nome, config.nome);
    assert!(volta.assinatura.is_empty());
    let config = Config::de_texto("tamanho=NaN\n");
    assert!(config.formato_padrao.tamanho.is_finite());
    let config = Config {
        nome: "Fulano".into(),
        ..Config::default()
    };
    assert!(config.sugestao("Economia:").is_none());
    assert!(config.sugestao("Nome:").is_some());
    assert!(config.sugestao("E-mail:").is_none());
}

#[test]
fn preencher_nao_reexpande_valor_e_winansi_completo() {
    let saida = bigpdfeditor::idioma::preencher("erro: {erro}", &[("erro", "{erro} de verdade")]);
    assert_eq!(saida, "erro: {erro} de verdade");
    assert_eq!(pdf_copia::codificar("•…œŸ"), vec![0x95, 0x85, 0x9C, 0x9F]);
}

#[test]
fn fonte_ttf_lixo_nao_derruba() {
    let mut aleatorio = Aleatorio(99);
    for _ in 0..500 {
        let tamanho = (aleatorio.proximo() % 2000) as usize;
        let bytes: Vec<u8> = (0..tamanho)
            .map(|_| (aleatorio.proximo() % 256) as u8)
            .collect();
        let _ = bigpdfeditor::fonte_sistema::ler_ttf(bytes, "lixo".into());
    }
    // Cabeçalho válido com tabelas apontando pra fora.
    let mut bytes = vec![0u8; 64];
    bytes[..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    bytes[4..6].copy_from_slice(&1u16.to_be_bytes());
    bytes[12..16].copy_from_slice(b"head");
    bytes[20..24].copy_from_slice(&10_000u32.to_be_bytes());
    assert!(bigpdfeditor::fonte_sistema::ler_ttf(bytes, "lixo".into()).is_none());
}

#[test]
fn copia_da_copia_campo_alterado_nao_duplica_valor_antigo() {
    // Foto registrada: salvar cópia, reabrir, alterar e salvar
    // de novo deixava valor antigo + novo sobrepostos.
    let pasta = pasta("copia-da-copia-campo");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let campo = |texto: &str, texto_original: &str| Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: "Nome".into(),
        area: Retangulo::new(150.0, 112.0, 389.0, 18.0),
        texto: texto.into(),
        texto_original: texto_original.into(),
        formato: Formatacao::default(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    };
    let mut estado = Estado::default();
    estado.campos.push(campo("Primeiro Nome", ""));
    let copia1 = pasta.join("copia1.pdf");
    pdf_copia::salvar_copia(&original, &copia1, &estado).unwrap();
    // Reabriu a cópia: valor achatado vira texto_original.
    let mut estado2 = Estado::default();
    estado2.campos.push(campo("Segundo Nome", "Primeiro Nome"));
    let copia2 = pasta.join("copia2.pdf");
    pdf_copia::salvar_copia(&copia1, &copia2, &estado2).unwrap();
    let doc = lopdf::Document::load(&copia2).unwrap();
    let texto = doc.extract_text(&[1]).unwrap_or_default();
    assert!(texto.contains("Segundo Nome"), "{texto}");
    assert!(
        !texto.contains("Primeiro Nome"),
        "valor antigo ficou escondido sob cobertura: {texto}"
    );
    // E a terceira geração continua limpa.
    let mut estado3 = Estado::default();
    estado3.campos.push(campo("Terceiro Nome", "Segundo Nome"));
    let copia3 = pasta.join("copia3.pdf");
    pdf_copia::salvar_copia(&copia2, &copia3, &estado3).unwrap();
    let doc = lopdf::Document::load(&copia3).unwrap();
    let texto = doc.extract_text(&[1]).unwrap_or_default();
    assert!(texto.contains("Terceiro Nome"), "{texto}");
    assert!(!texto.contains("Segundo Nome"), "{texto}");
}

#[test]
fn copia_da_copia_bloco_editado_nao_duplica_original() {
    let pasta = pasta("copia-da-copia-bloco");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let bloco = |texto: &str, texto_original: &str| Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 398.0, 483.0, 48.0),
        texto_original: texto_original.into(),
        texto: texto.into(),
        formato: Formatacao {
            tamanho: 12.0,
            ..Formatacao::default()
        },
        formato_original: Formatacao {
            tamanho: 12.0,
            ..Formatacao::default()
        },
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
    };
    let mut estado = Estado::default();
    estado.blocos.push(bloco(
        "Declaracao nova da primeira copia.",
        "Declaro que as informações prestadas nesta ficha são verdadeiras e que autorizo o contato pelos meios informados acima para tratar do serviço solicitado, sem compromisso de contratação imediata.",
    ));
    let copia1 = pasta.join("copia1.pdf");
    pdf_copia::salvar_copia(&original, &copia1, &estado).unwrap();
    let mut estado2 = Estado::default();
    estado2.blocos.push(bloco(
        "Declaracao final da segunda copia.",
        "Declaracao nova da primeira copia.",
    ));
    let copia2 = pasta.join("copia2.pdf");
    pdf_copia::salvar_copia(&copia1, &copia2, &estado2).unwrap();
    let doc = lopdf::Document::load(&copia2).unwrap();
    let texto = doc.extract_text(&[1]).unwrap_or_default();
    assert!(texto.contains("Declaracao final"), "{texto}");
    assert!(!texto.contains("primeira copia"), "{texto}");
    assert!(!texto.contains("Declaro que"), "{texto}");
}

#[test]
fn bloco_excluido_some_da_copia_sem_fantasma() {
    // Relato: não tinha excluir bloco/texto, só "excluir texto
    // editado". Bloco original excluído (texto vazio, original
    // guardado) não pode sobrar escondido na cópia.
    let pasta = pasta("bloco-excluido");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let mut estado = Estado::default();
    estado.blocos.push(Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 398.0, 483.0, 48.0),
        texto_original: "Declaro que as informações prestadas nesta ficha são verdadeiras e que autorizo o contato pelos meios informados acima para tratar do serviço solicitado, sem compromisso de contratação imediata.".into(),
        texto: String::new(),
        formato: Formatacao { tamanho: 12.0, ..Formatacao::default() },
        formato_original: Formatacao { tamanho: 12.0, ..Formatacao::default() },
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
    });
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let doc = lopdf::Document::load(&copia).unwrap();
    let texto = doc.extract_text(&[1]).unwrap_or_default();
    assert!(!texto.contains("Declaro que"), "fantasma na cópia: {texto}");
    assert!(
        texto.contains("Ficha de atendimento"),
        "vizinho sumiu: {texto}"
    );
}

#[test]
fn bloco_apagado_area_some_e_editor_vazio_mantem_altura() {
    // Relato: apagar bloco some de vez, texto e área; e apagar
    // todo o texto editando não revela o vizinho subindo por
    // trás do editor (caixa mantém a altura até fechar).
    let mut bloco = Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 398.0, 483.0, 48.0),
        texto_original: "Declaro que sim.".into(),
        texto: String::new(),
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
    };
    assert!(bloco.apagado(), "lápide tem que ser apagado");
    bloco.texto = "Declaro que sim.".into();
    assert!(!bloco.apagado());
    // Caixa inserida vazia está nascendo, não apagada.
    bloco.texto_original = String::new();
    bloco.texto = String::new();
    assert!(!bloco.apagado());
    let altura = reflow::altura_editor("", 483.0, &Formatacao::default(), 48.0, true);
    assert_eq!(altura, 48.0, "editor vazio encolheu e revelou o vizinho");
}

#[test]
fn objetos_entre_paginas_sem_duplicar_na_copia() {
    // Relato: objeto vai pra outra página e arrastar de volta
    // criava cópias em vez de mover; e não subia de página.
    // Bloco e campo da página 1 na página 2: somem da 1,
    // aparecem uma vez na 2.
    let pasta = pasta("entre-paginas");
    let original = pasta.join("duas.pdf");
    pdf_teste::criar_muitas_paginas(&original, 2).unwrap();
    let mut estado = Estado::default();
    estado.blocos.push(Bloco {
        pagina: 1,
        pagina_original: 0,
        area: Retangulo::new(56.0, 66.0, 300.0, 18.0),
        texto_original: "Página fictícia 1 de 2".into(),
        texto: "Página fictícia 1 de 2".into(),
        formato: Formatacao {
            tamanho: 14.0,
            ..Formatacao::default()
        },
        formato_original: Formatacao {
            tamanho: 14.0,
            ..Formatacao::default()
        },
        fonte_original: None,
        fonte_recurso: None,
        trechos: Vec::new(),
        trechos_originais: Vec::new(),
        deslocamento: (0.0, 200.0),
        largura_extra: 0.0,
        ordem_desenho: usize::MAX,
        largura_pagina: 0.0,
        quebras_originais: Vec::new(),
        ancoras_linhas: Vec::new(),
        marcado: false,
    });
    estado.campos.push(Campo {
        pagina: 1,
        pagina_original: 0,
        rotulo: "Nome".into(),
        area: Retangulo::new(150.0, 118.0, 389.0, 18.0),
        texto: "Maria Entre Páginas".into(),
        texto_original: String::new(),
        formato: Formatacao::default(),
        deslocamento: (0.0, 300.0),
        apagado: false,
        valor_no_fluxo: false,
    });
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let doc = lopdf::Document::load(&copia).unwrap();
    let p1 = doc.extract_text(&[1]).unwrap_or_default();
    let p2 = doc.extract_text(&[2]).unwrap_or_default();
    assert!(!p1.contains("fictícia 1"), "bloco duplicou na origem: {p1}");
    assert!(p2.contains("fictícia 1"), "bloco não foi pro destino: {p2}");
    assert!(
        !p1.contains("Maria Entre"),
        "campo duplicou na origem: {p1}"
    );
    assert!(
        p2.contains("Maria Entre"),
        "campo não foi pro destino: {p2}"
    );
    assert!(p1.contains("Nome"), "linha/rótulo da origem sumiu: {p1}");
}

#[test]
fn imagem_original_entre_paginas_sem_duplicar_na_copia() {
    // Imagem original arrastada pra página nova: invocação
    // some da origem e o objeto desenha uma vez no destino,
    // mesmo sem pixels materializados.
    let pasta = pasta("imagem-entre-paginas");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let mut estado = Estado {
        paginas: vec![
            PaginaDoc::original(0, 595.0, 842.0),
            PaginaDoc::em_branco(595.0, 842.0),
        ],
        ..Estado::default()
    };
    estado.imagens.push(Imagem {
        pagina: 1,
        area: Retangulo::new(56.0, 56.0, 128.0, 96.0),
        largura_px: 0,
        altura_px: 0,
        rgba: std::sync::Arc::from([] as [u8; 0]),
        original: Some(ImagemOriginal {
            pagina: 0,
            area: Retangulo::new(411.0, 604.0, 128.0, 96.0),
            recurso: "IMG1".into(),
            ocorrencia: 0,
            cobertura_opaca: 1.0,
            ordem_desenho: usize::MAX,
        }),
        cobrir_original: None,
        cobrir_pagina: None,
        substituir: false,
        apagada: false,
        rotacao: 0,
        brilho: 0.0,
        contraste: 0.0,
        saturacao: 1.0,
        preto_branco: false,
        transparencia: 0.0,
        corte: None,
        sombra: 0.0,
        sombra_distancia: 8.0,
        sombra_direcao: 45.0,
        sombra_suavidade: 0.0,
    });
    let copia = pasta.join("copia.pdf");
    pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    let doc = lopdf::Document::load(&copia).unwrap();
    let paginas: Vec<_> = doc.get_pages().into_values().collect();
    assert_eq!(paginas.len(), 2);
    let conteudo = |id| {
        let bytes = doc.get_page_content(id);
        String::from_utf8_lossy(&bytes).to_string()
    };
    let c1 = conteudo(paginas[0]);
    let c2 = conteudo(paginas[1]);
    assert!(!c1.contains("IMG1"), "imagem duplicou na origem: {c1}");
    assert!(c2.contains("Do"), "imagem não desenhou no destino: {c2}");
}
