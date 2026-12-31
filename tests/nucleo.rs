use bigpdfeditor::config::Config;
use bigpdfeditor::deteccao;
use bigpdfeditor::historico::Historico;
use bigpdfeditor::modelo::*;
use bigpdfeditor::{assinatura, data, pdf_copia, pdf_teste, reflow};

fn formato() -> Formatacao {
    Formatacao::default()
}

#[test]
fn enter_so_quebra_a_linha() {
    let linhas = reflow::quebrar("primeira\nsegunda", 400.0, &formato());
    assert_eq!(linhas, vec!["primeira", "segunda"]);
}

#[test]
fn enter_duplo_deixa_linha_em_branco() {
    let linhas = reflow::quebrar("primeira\n\nterceira", 400.0, &formato());
    assert_eq!(linhas, vec!["primeira", "", "terceira"]);
}

#[test]
fn palavra_gigante_quebra_sem_vazar() {
    let palavra = "a".repeat(300);
    let linhas = reflow::quebrar(&palavra, 200.0, &formato());
    assert!(linhas.len() > 3);
    for linha in &linhas {
        assert!(
            reflow::largura_texto(linha, &formato()) <= 200.0,
            "vazou: {linha}"
        );
    }
    assert_eq!(linhas.concat(), palavra);
}

#[test]
fn paragrafo_quebra_na_margem_e_cresce() {
    let texto = "Declaro que as informações prestadas nesta ficha são verdadeiras \
                 e que autorizo o contato pelos meios informados acima.";
    let linhas = reflow::quebrar(texto, 250.0, &formato());
    assert!(linhas.len() >= 3);
    for linha in &linhas {
        assert!(reflow::largura_texto(linha, &formato()) <= 250.0);
    }
    let maior = format!("{texto} {texto}");
    assert!(reflow::altura(&maior, 250.0, &formato()) > reflow::altura(texto, 250.0, &formato()));
}

#[test]
fn historico_desfaz_e_refaz() {
    let mut estado = Estado::default();
    let mut historico = Historico::new();
    historico.registrar(&estado);
    estado.campos.push(Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: "Nome".into(),
        area: Retangulo::new(0.0, 0.0, 100.0, 14.0),
        texto: "Fulano".into(),
        texto_original: String::new(),
        formato: formato(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    });
    let anterior = historico.desfazer(&estado).unwrap();
    assert!(anterior.campos.is_empty());
    let refeito = historico.refazer(&anterior).unwrap();
    assert_eq!(refeito.campos[0].texto, "Fulano");
}

#[test]
fn config_ida_e_volta() {
    let config = Config {
        nome: "Fulano de Tal".into(),
        telefone: "(11) 90000-0000".into(),
        ..Config::default()
    };
    let lida = Config::de_texto(&config.para_texto());
    assert_eq!(lida.nome, "Fulano de Tal");
    // Config antiga com jeito da barra não quebra: a chave é
    // ignorada e o resto continua valendo.
    let antiga = Config::de_texto("nome=Fulano\nbarra=fixa\n");
    assert_eq!(antiga.nome, "Fulano");
    assert_eq!(lida.sugestao("Nome"), Some("Fulano de Tal"));
    assert_eq!(lida.sugestao("Telefone"), Some("(11) 90000-0000"));
    assert_eq!(lida.sugestao("Observações"), None);
}

#[test]
fn cor_padrao_nova_e_preto_e_escolha_salva_fica() {
    // Instalação nova / config sem cor: preto, sem azul.
    let nova = Config::de_texto("");
    assert_eq!(nova.formato_padrao.cor, Cor::PRETO);
    assert!(nova.para_texto().contains("cor=#000000"));
    assert_eq!(Config::default().formato_padrao.cor, Cor::PRETO);
    // Escolha salva dele (inclusive azul) é preservada.
    let salva = Config::de_texto("cor=#0d26a6\n");
    assert_eq!(salva.formato_padrao.cor, Cor::de_hex("#0d26a6").unwrap());
    let volta = Config::de_texto(&salva.para_texto());
    assert_eq!(volta.formato_padrao.cor, salva.formato_padrao.cor);
}

#[test]
fn assinatura_branco_vira_transparente() {
    let mut pixels = vec![
        255, 255, 255, 255, // fundo branco
        10, 10, 120, 255, // traço azul escuro
    ];
    assinatura::branco_para_transparente(&mut pixels);
    assert_eq!(pixels[3], 0);
    assert!(pixels[7] > 200);
}

#[test]
fn data_conhecida() {
    // 2026-12-21 12:00 UTC
    let segundos = 1_797_854_400;
    assert_eq!(data::formatar(segundos, 0, "dd/mm/aaaa"), "21/12/2026");
}

#[test]
fn deteccao_de_campos_caixinhas_e_blocos() {
    let linhas = vec![
        LinhaTexto {
            texto: "Nome:".into(),
            area: Retangulo::new(56.0, 130.0, 40.0, 12.0),
            tamanho: 12.0,
        },
        LinhaTexto {
            texto: "Tipo de serviço:".into(),
            area: Retangulo::new(56.0, 316.0, 110.0, 12.0),
            tamanho: 12.0,
        },
        LinhaTexto {
            texto: "[ ] Elétrica".into(),
            area: Retangulo::new(56.0, 340.0, 90.0, 12.0),
            tamanho: 12.0,
        },
        LinhaTexto {
            texto: "Primeira linha do parágrafo".into(),
            area: Retangulo::new(56.0, 410.0, 300.0, 12.0),
            tamanho: 12.0,
        },
        LinhaTexto {
            texto: "segunda linha do parágrafo".into(),
            area: Retangulo::new(56.0, 426.0, 300.0, 12.0),
            tamanho: 12.0,
        },
    ];
    let (campos, caixinhas) = deteccao::campos_e_caixinhas(0, &linhas, 595.0, formato());
    assert_eq!(campos.len(), 1);
    assert_eq!(campos[0].rotulo, "Nome");
    assert_eq!(caixinhas.len(), 1);
    assert_eq!(caixinhas[0].rotulo, "Elétrica");
    let blocos = deteccao::blocos(0, &linhas);
    assert!(
        blocos
            .iter()
            .any(|b| b.texto_original.contains("Primeira linha")
                && b.texto_original.contains("segunda linha"))
    );
}

fn pasta_temporaria(nome: &str) -> std::path::PathBuf {
    let pasta = std::env::temp_dir().join(format!("bigpdfeditor-{nome}-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

#[test]
fn copia_preenchida_sem_tocar_original() {
    let pasta = pasta_temporaria("preencher");
    let original = pasta.join("ficha.pdf");
    let copia = pasta.join("ficha-copia.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let bytes_antes = std::fs::read(&original).unwrap();

    let mut estado = Estado::default();
    estado.campos.push(Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: "Nome".into(),
        area: Retangulo::new(150.0, 124.0, 389.0, 18.0),
        texto: "Fulano de Tal".into(),
        texto_original: String::new(),
        formato: formato(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    });
    estado.caixinhas.push(Caixinha {
        pagina: 0,
        rotulo: "Elétrica".into(),
        area: Retangulo::new(56.0, 340.0, 12.0, 12.0),
        marcada: true,
        texto: String::new(),
        largura_vao: 0.0,
        marcada_original: false,
        texto_original: String::new(),
    });

    let relatorio = pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    assert_eq!(relatorio.campos_preenchidos, 1);
    assert_eq!(
        std::fs::read(&original).unwrap(),
        bytes_antes,
        "original foi tocado!"
    );

    let doc = lopdf::Document::load(&copia).unwrap();
    let texto = doc.extract_text(&[1]).unwrap();
    assert!(texto.contains("Fulano de Tal"), "texto da cópia: {texto}");
}

#[test]
fn copia_recusa_sobrescrever_original() {
    let pasta = pasta_temporaria("recusa");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let resultado = pdf_copia::salvar_copia(&original, &original, &Estado::default());
    assert!(resultado.is_err());
}

#[test]
fn editar_empurra_e_estoura_pra_pagina_nova() {
    let pasta = pasta_temporaria("editar");
    let original = pasta.join("ficha.pdf");
    let copia = pasta.join("ficha-copia.pdf");
    pdf_teste::criar_ficha(&original).unwrap();

    let mut formato_bloco = formato();
    formato_bloco.cor = Cor::PRETO;
    formato_bloco.tamanho = 12.0;
    let declaracao = "Declaro que as informações prestadas nesta ficha são verdadeiras e que autorizo o contato.";
    let mut estado = Estado::default();
    estado.blocos.push(Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 398.0, 483.0, 48.0),
        texto_original: declaracao.into(),
        texto: format!("{} {}", declaracao.repeat(30), "palavragigante".repeat(30)),
        formato: formato_bloco.clone(),
        formato_original: formato_bloco.clone(),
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
    estado.blocos.push(Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 466.0, 483.0, 48.0),
        texto_original: "Este parágrafo vem depois e deve ser empurrado.".into(),
        texto: "Este parágrafo vem depois e deve ser empurrado.".into(),
        formato: formato_bloco.clone(),
        formato_original: formato_bloco.clone(),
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

    let relatorio = pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    assert_eq!(relatorio.blocos_editados, 1);
    assert!(
        relatorio.paginas_novas >= 1,
        "devia estourar pra página nova"
    );

    let doc = lopdf::Document::load(&copia).unwrap();
    assert!(doc.get_pages().len() >= 2);
    let tudo: String = (1..=doc.get_pages().len() as u32)
        .map(|p| doc.extract_text(&[p]).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        tudo.contains("empurrado"),
        "parágrafo seguinte sumiu: {tudo}"
    );
}

#[test]
fn largura_minima_bloco_nao_espreme_texto() {
    let formato = formato();
    let bloco = |texto: &str, altura: f64| Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 100.0, 400.0, altura),
        texto_original: texto.into(),
        texto: texto.into(),
        formato: formato.clone(),
        formato_original: formato.clone(),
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
    // Linha única: mínimo é o texto inteiro.
    let unica = bloco("Imagem de teste", formato.tamanho);
    assert!(
        reflow::largura_minima_bloco(&unica) >= reflow::largura_texto("Imagem de teste", &formato),
        "linha única espremida"
    );
    // Parágrafo: mínimo é a palavra mais longa, sem quebrar palavra.
    let paragrafo = bloco(
        "um texto com Hidráulica no meio e palavras curtas",
        formato.tamanho * 3.0,
    );
    let minimo = reflow::largura_minima_bloco(&paragrafo);
    assert!(
        minimo >= reflow::largura_texto("Hidráulica", &formato),
        "palavra mais longa espremida: {minimo}"
    );
    assert!(
        minimo < 400.0,
        "mínimo não pode travar o estreitar: {minimo}"
    );
    // Quebrando no mínimo, nenhuma palavra parte.
    for linha in reflow::quebrar(&paragrafo.texto, minimo, &formato) {
        assert!(
            reflow::largura_texto(&linha, &formato) <= minimo + 0.5,
            "linha vazou no mínimo: {linha}"
        );
    }
}

#[test]
fn clicar_mover_nao_requebra_frase_nem_paragrafo() {
    let formato = formato();
    let bloco = |texto: &str, largura: f64, altura: f64| Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 100.0, largura, altura),
        texto_original: texto.into(),
        texto: texto.into(),
        formato: formato.clone(),
        formato_original: formato.clone(),
        fonte_original: None,
        fonte_recurso: None,
        trechos: Vec::new(),
        trechos_originais: Vec::new(),
        deslocamento: (30.0, 40.0),
        largura_extra: 0.0,
        ordem_desenho: usize::MAX,
        largura_pagina: 0.0,
        quebras_originais: Vec::new(),
        ancoras_linhas: Vec::new(),
        marcado: false,
    };
    // Frase longa linha única, área exata do texto: mover
    // (deslocamento) não joga a última palavra pra baixo.
    let frase = "Declaro que as informações prestadas nesta ficha são verdadeiras";
    let largura_frase = reflow::largura_texto(frase, &formato);
    let unica = bloco(frase, largura_frase, formato.tamanho);
    assert_eq!(
        reflow::quebrar_paragrafo(&unica.texto, reflow::largura_bloco(&unica), &formato).len(),
        1,
        "frase requebrou ao mover"
    );
    // Parágrafo inalterado com linhas do documento: clicar/
    // mover mantém o número de linhas original.
    let paragrafo = bloco(
        "Declaro que as informações prestadas nesta ficha são verdadeiras e que\nautorizo o contato pelos meios informados acima para tratar do serviço",
        400.0,
        formato.tamanho * 2.5,
    );
    assert_eq!(
        reflow::quebrar_paragrafo(
            &paragrafo.texto,
            reflow::largura_bloco(&paragrafo),
            &formato
        )
        .len(),
        2,
        "parágrafo inalterado requebrou"
    );
    // Parágrafo sem \n (linhas só na altura da área):
    // mantém as 3 linhas, não vira linha única gigante.
    let sem_quebras = bloco(
        "Declaro que as informações prestadas nesta ficha são verdadeiras e que autorizo o contato pelos meios informados acima para tratar do serviço solicitado, sem compromisso de contratação imediata.",
        380.0,
        formato.altura_linha_simples() * 3.0,
    );
    assert_eq!(
        reflow::quebrar_paragrafo(
            &sem_quebras.texto,
            reflow::largura_bloco(&sem_quebras),
            &formato
        )
        .len(),
        3,
        "parágrafo sem quebras virou linha única ou requebrou"
    );
    assert!(reflow::largura_bloco(&sem_quebras) < 500.0);
    // Parágrafo editado pra crescer (área de uma linha, texto
    // novo bem mais longo): quebra na largura da área e
    // empurra o resto — não vira linha única gigante.
    let mut editado = bloco("Paragrafo curto.", 483.0, 14.0);
    editado.texto = "Paragrafo bem mais longo que o original, com texto suficiente \
                     pra quebrar em varias linhas dentro da margem da folha, \
                     empurrando o que vem abaixo dele para baixo na copia."
        .into();
    assert_eq!(reflow::largura_bloco(&editado), 483.0);
    assert!(
        reflow::quebrar_paragrafo(&editado.texto, reflow::largura_bloco(&editado), &formato).len()
            > 1,
        "parágrafo editado não quebrou"
    );
}

#[test]
fn x_caixinha_grande_e_proporcional() {
    // Vão estreito e alto ([ ] da foto registrada): X grande,
    // altura quase a do colchete, proporção de X de caneta
    // — não o borrãozinho espremido dentro do vão.
    let vao = Retangulo::new(60.0, 100.0, 7.0, 12.0);
    let (x, espessura) = area_x_caixinha(vao, 0.0);
    assert!(x.altura > vao.altura * 0.9, "X pequeno: {x:?}");
    let proporcao = x.largura / x.altura;
    assert!((0.75..=0.95).contains(&proporcao), "X espremido: {x:?}");
    assert!(x.largura > 8.0, "X borrãozinho: {x:?}");
    // Centrado no vão, sem passar da altura dele.
    assert!((x.x + x.largura / 2.0 - (vao.x + vao.largura / 2.0)).abs() < 0.01);
    assert!((x.y + x.altura / 2.0 - (vao.y + vao.altura / 2.0)).abs() < 0.01);
    assert!(x.y >= vao.y && x.baixo() <= vao.baixo());
    assert!((1.1..=2.4).contains(&espessura));
    // Vão largo (( )): mesmo X grande e proporcional.
    let vao = Retangulo::new(60.0, 100.0, 14.0, 12.0);
    let (x, _) = area_x_caixinha(vao, 0.0);
    assert!(x.altura > vao.altura * 0.9, "X pequeno: {x:?}");
    let proporcao = x.largura / x.altura;
    assert!((0.75..=0.95).contains(&proporcao), "X deitado: {x:?}");
    // "()" apertado com vão livre de 4pt (PDF real): X cabe
    // no vão sem encostar nos parênteses.
    let vao = Retangulo::new(112.0, 662.0, 5.2, 13.4);
    let (x, _) = area_x_caixinha(vao, 4.0);
    assert!(x.largura <= 4.0 * 0.78 + 0.01, "X encostou: {x:?}");
    assert!(x.altura > x.largura, "X achatado: {x:?}");
    assert!((x.x + x.largura / 2.0 - (vao.x + vao.largura / 2.0)).abs() < 0.01);
    // "[ ] Hidráulica" da ficha: interior entre as hastes
    // de 3,34pt — X dentro do vão sem encostar, contando
    // a espessura do traço (foto registrada encostando).
    let vao = Retangulo::new(182.8, 331.0, 4.4, 9.2);
    let (x, espessura) = area_x_caixinha(vao, 3.34);
    let centro = vao.x + vao.largura / 2.0;
    assert!(
        x.x - espessura / 2.0 > centro - 3.34 / 2.0,
        "X encostou no colchete esquerdo: {x:?} esp {espessura}"
    );
    assert!(
        x.direita() + espessura / 2.0 < centro + 3.34 / 2.0,
        "X encostou no colchete direito: {x:?} esp {espessura}"
    );
    assert!(x.altura > x.largura, "X achatado: {x:?}");
}
#[test]
fn base_campo_assentada_na_linha_impressa() {
    // Base sempre 2pt acima do pé do campo, independente do
    // tamanho: aumentar a letra cresce pra cima, a base não
    // sobe nem desce (foto registrada: texto subindo no campo).
    let area = Retangulo::new(100.0, 200.0, 300.0, 18.0);
    for tamanho in [9.0, 11.0, 14.0, 20.0] {
        assert_eq!(base_campo(area, tamanho), 216.0);
    }
    // Campo baixo idem: base no pé, sem deslocar pra caber.
    let baixa = Retangulo::new(100.0, 200.0, 300.0, 10.0);
    for tamanho in [9.0, 14.0] {
        assert_eq!(base_campo(baixa, tamanho), 208.0);
    }
}

#[test]
fn tamanho_automatico_cabe_no_campo_baixo() {
    // Valor no tamanho do documento: campo de linha de 14pt
    // mantém a fonte 12 do rótulo (consolidação 2026-12-26 —
    // teto antigo fazia o preenchimento nascer miúdo).
    assert_eq!(tamanho_que_cabe_campo(16.0, 14.0), 14.0);
    assert_eq!(tamanho_que_cabe_campo(14.0, 12.0), 12.0);
    assert_eq!(tamanho_que_cabe_campo(14.0, 14.0), 12.5);
    // Campo alto mantém o herdado; menor não aumenta.
    assert_eq!(tamanho_que_cabe_campo(30.0, 14.0), 14.0);
    assert_eq!(tamanho_que_cabe_campo(16.0, 9.0), 9.0);
    // Piso igual ao ajuste manual.
    assert_eq!(tamanho_que_cabe_campo(8.0, 14.0), 6.5);
}

#[test]
fn campo_herda_tamanho_do_rotulo_sem_descer_a_8_5() {
    let area = Retangulo::new(100.0, 200.0, 300.0, 10.0);
    let linha_base = base_campo(area, 10.5);
    let mut campo = Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: "Nome".into(),
        area,
        texto: String::new(),
        texto_original: String::new(),
        formato: Formatacao::default(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    };

    campo.herdar_tamanho_documento(10.5);

    assert_eq!(campo.formato.tamanho, 10.5);
    assert!(campo.area.altura >= 10.5 * 1.02 + 1.0);
    assert!((base_campo(campo.area, 10.5) - linha_base).abs() < 0.01);
}

#[test]
fn deteccao_campo_baixo_ja_entra_com_tamanho_que_cabe() {
    // Rótulo 14pt: campo detectado entra no tamanho que
    // cabe, sem encolher além do necessário.
    let linhas = vec![LinhaTexto {
        texto: "EXPERIENCIA PROFISSIONAL:".into(),
        area: Retangulo::new(56.0, 130.0, 210.0, 14.0),
        tamanho: 14.0,
    }];
    let formato = Formatacao {
        tamanho: 14.0,
        ..Formatacao::default()
    };
    let (campos, _) = deteccao::campos_e_caixinhas(0, &linhas, 595.0, formato);
    assert_eq!(campos.len(), 1);
    assert!(
        campos[0].formato.tamanho <= tamanho_que_cabe_campo(campos[0].area.altura, 14.0),
        "tamanho {} nao cabe em {}",
        campos[0].formato.tamanho,
        campos[0].area.altura
    );
    assert!(campos[0].formato.tamanho <= 14.0);
}

#[test]
fn aplicar_em_todos_nao_reseta_tamanho_escolhido() {
    // Relato registrado: subiu pra 16 e o “Aplicar em todos”
    // resetava (o teto automático da detecção reaplicado).
    // Formato escolhido vai exato, mesmo em campo baixo.
    let campo_baixo = |rotulo: &str| Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: rotulo.into(),
        area: Retangulo::new(0.0, 0.0, 200.0, 17.5),
        texto: String::new(),
        texto_original: String::new(),
        formato: formato(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    };
    let mut estado = Estado {
        campos: vec![campo_baixo("Nome"), campo_baixo("Cidade")],
        ..Estado::default()
    };
    let escolhido = Formatacao {
        tamanho: 16.0,
        negrito: true,
        ..formato()
    };
    estado.aplicar_formato_em_todos_campos(&escolhido);
    assert!(
        estado
            .campos
            .iter()
            .all(|c| c.formato.tamanho == 16.0 && c.formato.negrito),
        "tamanho resetou: {:?}",
        estado
            .campos
            .iter()
            .map(|c| c.formato.tamanho)
            .collect::<Vec<_>>()
    );
}

#[test]
fn excluir_preenchimento_mantem_campo_excluir_campo_apaga() {
    let mut campo = Campo {
        pagina: 1,
        pagina_original: 0,
        rotulo: "Nome".into(),
        area: Retangulo::new(0.0, 0.0, 100.0, 14.0),
        texto: "Fulano".into(),
        texto_original: String::new(),
        formato: formato(),
        deslocamento: (5.0, 5.0),
        apagado: false,
        valor_no_fluxo: false,
    };
    campo.excluir_preenchimento();
    assert!(campo.texto.is_empty());
    assert_eq!(campo.deslocamento, (0.0, 0.0));
    assert_eq!(campo.pagina, 0);
    assert!(!campo.apagado);
    campo.texto = "Fulano".into();
    campo.excluir_campo();
    assert!(campo.texto.is_empty());
    assert!(campo.apagado);
}
