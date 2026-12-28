//! Provas da detecção em duas colunas e da confiança no desenho
//! ambíguo: ordem de Tab por coluna, blocos separados, rótulo
//! só na mesma coluna e zero campo inventado.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf, pdf_teste};
use std::path::PathBuf;

fn pasta(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-colunas-{nome}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

/// Linha como o Poppler entregaria: y é o topo do texto.
fn linha(texto: &str, x: f64, y: f64, largura: f64) -> LinhaTexto {
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(x, y, largura, 12.0),
        tamanho: 12.0,
    }
}

fn linhas_duas_colunas() -> Vec<LinhaTexto> {
    vec![
        linha("Cadastro fictício em duas colunas", 56.0, 52.0, 300.0),
        linha("Nome:", 56.0, 118.0, 40.0),
        linha("Sobrenome:", 313.0, 118.0, 70.0),
        linha("Telefone:", 56.0, 154.0, 62.0),
        linha("Bairro:", 313.0, 154.0, 48.0),
        linha("Cidade:", 56.0, 190.0, 48.0),
        linha("Estado:", 313.0, 190.0, 48.0),
        linha("Aceita contato", 76.0, 232.0, 95.0),
        linha("Recebe avisos", 333.0, 232.0, 90.0),
        linha("[ ] Por telefone", 56.0, 266.0, 105.0),
        linha("[ ] Por e-mail", 313.0, 266.0, 95.0),
        linha("Texto da coluna esquerda começa", 56.0, 318.0, 226.0),
        linha("Texto da coluna direita começa", 313.0, 318.0, 226.0),
        linha("aqui e continua sem misturar", 56.0, 334.0, 226.0),
        linha("aqui e continua sem misturar", 313.0, 334.0, 226.0),
        linha("com o outro lado da folha.", 56.0, 350.0, 226.0),
        linha("com o outro lado da folha.", 313.0, 350.0, 226.0),
        linha("Observações", 56.0, 428.0, 85.0),
    ]
}

#[test]
fn calha_detectada_e_coluna_unica_sem_calha() {
    let colunas = deteccao::detectar_colunas(&linhas_duas_colunas(), 595.0)
        .expect("calha das duas colunas não foi detectada");
    assert!(
        (colunas.inicio_direita - 313.0).abs() < 2.0,
        "início da direita: {}",
        colunas.inicio_direita
    );
    assert_eq!(
        colunas.coluna(&Retangulo::new(130.0, 115.0, 152.0, 18.0)),
        deteccao::Coluna::Esquerda
    );
    assert_eq!(
        colunas.coluna(&Retangulo::new(387.0, 115.0, 152.0, 18.0)),
        deteccao::Coluna::Direita
    );

    // Ficha de coluna única (rótulos + caixinhas espalhadas)
    // não ganha calha inventada.
    let unica = vec![
        linha("Nome:", 56.0, 118.0, 40.0),
        linha("Endereço:", 56.0, 154.0, 62.0),
        linha("Tipo de serviço:", 56.0, 304.0, 110.0),
        linha("[ ] Elétrica", 56.0, 328.0, 90.0),
        linha("[ ] Hidráulica", 180.0, 328.0, 95.0),
        linha("[ ] Informática", 320.0, 328.0, 105.0),
        linha(
            "Declaro que as informações prestadas são verdadeiras e que",
            56.0,
            398.0,
            460.0,
        ),
        linha(
            "autorizo o contato pelos meios informados.",
            56.0,
            414.0,
            330.0,
        ),
    ];
    assert!(deteccao::detectar_colunas(&unica, 595.0).is_none());
}

#[test]
fn ficha_duas_colunas_ordem_tab_posicao_e_rotulo() {
    let pasta = pasta("duas-colunas");
    let original = pasta.join("duas-colunas.pdf");
    pdf_teste::criar_ficha_duas_colunas(&original).unwrap();
    let linhas = linhas_duas_colunas();
    let detectados = deteccao_pdf::detectar(&original, 0, &linhas, 595.0, Formatacao::default());

    // Tab: esquerda inteira de cima a baixo, depois a direita,
    // e o campo abrangente por último.
    let rotulos: Vec<&str> = detectados
        .campos
        .iter()
        .map(|c| c.rotulo.as_str())
        .collect();
    assert_eq!(
        rotulos,
        [
            "Nome",
            "Telefone",
            "Cidade",
            "Sobrenome",
            "Bairro",
            "Estado",
            "Observações"
        ],
        "campos: {:?}",
        detectados.campos
    );
    // Posição: campo da esquerda não invade a direita e vice-versa.
    for campo in &detectados.campos[..3] {
        assert!(
            campo.area.x >= 120.0 && campo.area.direita() <= 313.0,
            "campo da esquerda fora do lugar: {campo:?}"
        );
    }
    for campo in &detectados.campos[3..6] {
        assert!(
            campo.area.x >= 380.0 && campo.area.direita() <= 545.0,
            "campo da direita fora do lugar: {campo:?}"
        );
    }
    // Caixinhas também em ordem de coluna.
    let caixinhas: Vec<&str> = detectados
        .caixinhas
        .iter()
        .map(|c| c.rotulo.as_str())
        .collect();
    assert_eq!(
        caixinhas,
        [
            "Aceita contato",
            "Por telefone",
            "Recebe avisos",
            "Por e-mail"
        ],
        "caixinhas: {:?}",
        detectados.caixinhas
    );
}

#[test]
fn blocos_nao_misturam_colunas() {
    let blocos = deteccao::blocos(0, &linhas_duas_colunas());
    for bloco in &blocos {
        assert!(
            !(bloco.texto_original.contains("coluna esquerda")
                && bloco.texto_original.contains("coluna direita")),
            "bloco misturou as colunas: {bloco:?}"
        );
    }
    let esquerdo = blocos
        .iter()
        .position(|b| b.texto_original.contains("coluna esquerda"))
        .expect("parágrafo esquerdo sumiu");
    let direito = blocos
        .iter()
        .position(|b| b.texto_original.contains("coluna direita"))
        .expect("parágrafo direito sumiu");
    // Cada parágrafo juntou as próprias 3 linhas…
    assert!(
        blocos[esquerdo]
            .texto_original
            .contains("com o outro lado da folha.")
    );
    assert!(
        blocos[direito]
            .texto_original
            .contains("com o outro lado da folha.")
    );
    assert!(blocos[esquerdo].area.direita() <= 313.0);
    assert!(blocos[direito].area.x >= 313.0);
    // …e a leitura é esquerda antes da direita.
    assert!(esquerdo < direito, "ordem dos blocos: {blocos:?}");
}

#[test]
fn bloco_abrangente_separa_trechos_de_colunas() {
    let linhas = vec![
        linha("Parágrafo esquerdo de cima aqui", 56.0, 100.0, 226.0),
        linha("Parágrafo direito de cima aqui", 313.0, 100.0, 226.0),
        linha("continua o esquerdo de cima", 56.0, 116.0, 226.0),
        linha("continua o direito de cima", 313.0, 116.0, 226.0),
        linha(
            "Texto abrangente que separa as colunas da folha inteira",
            56.0,
            150.0,
            460.0,
        ),
        linha("Parágrafo esquerdo de baixo aqui", 56.0, 190.0, 226.0),
        linha("Parágrafo direito de baixo aqui", 313.0, 190.0, 226.0),
        linha("continua o esquerdo de baixo", 56.0, 206.0, 226.0),
        linha("continua o direito de baixo", 313.0, 206.0, 226.0),
    ];
    let blocos = deteccao::blocos(0, &linhas);
    let ordem: Vec<&str> = blocos
        .iter()
        .map(|b| {
            if b.texto_original.contains("esquerdo de cima") {
                "esq-cima"
            } else if b.texto_original.contains("direito de cima") {
                "dir-cima"
            } else if b.texto_original.contains("abrangente") {
                "abrangente"
            } else if b.texto_original.contains("esquerdo de baixo") {
                "esq-baixo"
            } else if b.texto_original.contains("direito de baixo") {
                "dir-baixo"
            } else {
                "outro"
            }
        })
        .collect();
    assert_eq!(
        ordem,
        [
            "esq-cima",
            "dir-cima",
            "abrangente",
            "esq-baixo",
            "dir-baixo"
        ],
        "blocos: {blocos:?}"
    );
}

#[test]
fn dois_campos_por_coluna_so_com_texto() {
    // Sem desenho nenhum: só rótulos com ":". O campo da
    // esquerda para na calha e o Tab desce a esquerda primeiro.
    let linhas = vec![
        linha("Nome:", 56.0, 100.0, 40.0),
        linha("Sobrenome:", 313.0, 100.0, 70.0),
        linha("Cidade:", 56.0, 140.0, 48.0),
        linha("Bairro:", 313.0, 140.0, 48.0),
    ];
    let (campos, _) = deteccao::campos_e_caixinhas(0, &linhas, 595.0, Formatacao::default());
    let rotulos: Vec<&str> = campos.iter().map(|c| c.rotulo.as_str()).collect();
    assert_eq!(rotulos, ["Nome", "Cidade", "Sobrenome", "Bairro"]);
    assert!(campos[0].area.direita() <= 313.0, "{:?}", campos[0]);
    assert!(campos[2].area.x > 313.0, "{:?}", campos[2]);
}

#[test]
fn tabela_celulas_vazias_rotuladas_e_dados_preenchidos() {
    let pasta = pasta("tabela");
    let original = pasta.join("tabela.pdf");
    pdf_teste::criar_tabela_celulas_vazias(&original).unwrap();
    let linhas = vec![
        linha("Tabelas de teste (fictícias)", 56.0, 58.0, 190.0),
        linha("Nome", 56.0, 118.0, 40.0),
        linha("Cidade", 56.0, 158.0, 45.0),
        linha("Telefone", 56.0, 198.0, 62.0),
        linha("Produto", 56.0, 250.0, 50.0),
        linha("Quantidade", 316.0, 250.0, 72.0),
        linha("Item", 56.0, 330.0, 30.0),
        linha("Valor", 316.0, 330.0, 36.0),
        linha("Serviço fictício", 66.0, 389.0, 105.0),
        linha("R$ 100,00", 326.0, 389.0, 60.0),
        linha("Peça fictícia", 66.0, 417.0, 90.0),
        linha("R$ 200,00", 326.0, 417.0, 60.0),
    ];
    let detectados = deteccao_pdf::detectar(&original, 0, &linhas, 595.0, Formatacao::default());
    let rotulos: Vec<&str> = detectados
        .campos
        .iter()
        .map(|c| c.rotulo.as_str())
        .collect();
    assert_eq!(
        rotulos,
        ["Nome", "Cidade", "Telefone", "Produto", "Quantidade"],
        "campos: {:?}",
        detectados.campos
    );
    // Célula com rótulo à esquerda fica à direita do rótulo;
    // célula de grade fica sob o cabeçalho.
    let nome = &detectados.campos[0];
    assert!((nome.area.x - 171.0).abs() < 2.0 && (nome.area.y - 111.0).abs() < 2.0);
    let produto = &detectados.campos[3];
    assert!((produto.area.x - 57.0).abs() < 2.0 && (produto.area.y - 273.0).abs() < 2.0);
    let quantidade = &detectados.campos[4];
    assert!((quantidade.area.x - 297.0).abs() < 2.0 && (quantidade.area.y - 273.0).abs() < 2.0);
    // Nada da tabela de dados preenchida (y >= 352) virou campo.
    assert!(
        detectados.campos.iter().all(|c| c.area.y < 340.0),
        "campo inventado na tabela de dados: {:?}",
        detectados.campos
    );
}

#[test]
fn desenho_ambiguo_nao_inventa_campo_nem_caixinha() {
    let pasta = pasta("ambiguo");
    let original = pasta.join("ambiguo.pdf");
    pdf_teste::criar_desenho_ambiguo(&original).unwrap();
    let linhas = vec![
        linha("Relatório fictício", 56.0, 54.0, 150.0),
        linha(
            "Este parágrafo comum explica o documento de teste e não tem",
            56.0,
            124.0,
            460.0,
        ),
        linha(
            "campo nenhum para preencher, só texto corrido de exemplo",
            56.0,
            140.0,
            460.0,
        ),
        linha("que termina nesta linha curta.", 56.0, 156.0, 190.0),
        linha("Resumo", 56.0, 216.0, 48.0),
        linha(
            "Texto do resumo, também sem campo nenhum aqui dentro.",
            56.0,
            256.0,
            430.0,
        ),
        linha("Anexo", 56.0, 294.0, 36.0),
        linha("Item decorativo da lista", 76.0, 386.0, 140.0),
        linha(
            "________________________________________",
            56.0,
            450.0,
            300.0,
        ),
        linha("Observações gerais:", 56.0, 488.0, 130.0),
        linha(
            "Este texto vem depois do título e explica as observações",
            56.0,
            512.0,
            460.0,
        ),
        linha(
            "gerais do documento, sem campo para preencher aqui.",
            56.0,
            528.0,
            430.0,
        ),
        linha("Detalhes", 56.0, 608.0, 52.0),
        linha("Nome:", 56.0, 572.0, 40.0),
        linha("Fulano Fictício", 130.0, 572.0, 95.0),
    ];
    let detectados = deteccao_pdf::detectar(&original, 0, &linhas, 595.0, Formatacao::default());
    assert!(
        detectados.campos.is_empty(),
        "campo inventado no desenho ambíguo: {:?}",
        detectados.campos
    );
    assert!(
        detectados.caixinhas.is_empty(),
        "caixinha inventada no desenho ambíguo: {:?}",
        detectados.caixinhas
    );
    // Só texto também não inventa (título com ":" + parágrafo,
    // rótulo já preenchido).
    let (campos, caixinhas) =
        deteccao::campos_e_caixinhas(0, &linhas, 595.0, Formatacao::default());
    assert!(campos.is_empty(), "campos de texto: {campos:?}");
    assert!(caixinhas.is_empty(), "caixinhas de texto: {caixinhas:?}");
    // E o parágrafo continua um bloco só.
    let blocos = deteccao::blocos(0, &linhas);
    assert!(
        blocos
            .iter()
            .any(|b| b.texto_original.contains("Este parágrafo comum")
                && b.texto_original.contains("linha curta.")),
        "blocos: {blocos:?}"
    );
}

#[test]
fn confianca_assinatura_tracejado_caixinha_e_celulas() {
    let pasta = pasta("confianca");
    let original = pasta.join("confianca.pdf");
    pdf_teste::criar_confianca_desenho(&original).unwrap();
    let linhas = vec![
        linha("Assinatura", 235.0, 156.0, 70.0),
        linha("Código:", 56.0, 198.0, 48.0),
        linha("Sim", 56.0, 238.0, 26.0),
        linha("UF", 56.0, 294.0, 18.0),
        linha("Descrição", 56.0, 338.0, 62.0),
        linha("Referência", 56.0, 458.0, 74.0),
        linha("Data: __/__/____", 56.0, 508.0, 110.0),
    ];
    let detectados = deteccao_pdf::detectar(&original, 0, &linhas, 595.0, Formatacao::default());
    let rotulos: Vec<&str> = detectados
        .campos
        .iter()
        .map(|c| c.rotulo.as_str())
        .collect();
    // "Referência" longe da linha e sem ":" não vira campo.
    assert_eq!(
        rotulos,
        [
            "Assinatura",
            "Código",
            "UF",
            "Descrição",
            "Data",
            "Data",
            "Data"
        ],
        "campos: {:?}",
        detectados.campos
    );
    let caixinhas: Vec<&str> = detectados
        .caixinhas
        .iter()
        .map(|c| c.rotulo.as_str())
        .collect();
    assert_eq!(caixinhas, ["Sim"], "caixinhas: {:?}", detectados.caixinhas);
}

#[test]
fn paragrafo_com_recuo_na_primeira_linha_junta() {
    let linhas = vec![
        linha(
            "Primeira linha recuada do parágrafo que",
            92.0,
            100.0,
            424.0,
        ),
        linha(
            "continua alinhada na margem esquerda da folha e",
            56.0,
            116.0,
            460.0,
        ),
        linha("termina aqui sem virar bloco separado.", 56.0, 132.0, 300.0),
    ];
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 1, "blocos: {blocos:?}");
    assert!(blocos[0].texto_original.contains("termina aqui"));
    assert!((blocos[0].area.x - 56.0).abs() < 1.0);
}

#[test]
fn formulario_denso_rotulos_colados_nao_sao_paragrafo() {
    let linhas = vec![
        linha("Nome:", 56.0, 100.0, 40.0),
        linha("Cidade:", 56.0, 116.0, 48.0),
        linha("Bairro:", 56.0, 132.0, 48.0),
    ];
    let (campos, _) = deteccao::campos_e_caixinhas(0, &linhas, 595.0, Formatacao::default());
    assert_eq!(campos.len(), 3, "campos: {campos:?}");
}

#[test]
fn tres_colunas_campos_e_blocos_em_ordem() {
    let linhas = vec![
        linha("Nome:", 56.0, 100.0, 40.0),
        linha("Cidade:", 230.0, 100.0, 48.0),
        linha("UF:", 404.0, 100.0, 24.0),
        linha("Bairro:", 56.0, 140.0, 48.0),
        linha("Estado:", 230.0, 140.0, 48.0),
        linha("CEP:", 404.0, 140.0, 32.0),
    ];
    let (campos, _) = deteccao::campos_e_caixinhas(0, &linhas, 595.0, Formatacao::default());
    let rotulos: Vec<&str> = campos.iter().map(|c| c.rotulo.as_str()).collect();
    assert_eq!(
        rotulos,
        ["Nome", "Bairro", "Cidade", "Estado", "UF", "CEP"],
        "campos: {campos:?}"
    );
    assert!(campos[0].area.direita() <= 230.0, "{:?}", campos[0]);
    assert!(campos[2].area.direita() <= 404.0, "{:?}", campos[2]);

    let paragrafos = vec![
        linha("Parágrafo da primeira coluna", 56.0, 100.0, 150.0),
        linha("Parágrafo da segunda coluna", 230.0, 100.0, 150.0),
        linha("Parágrafo da terceira coluna", 404.0, 100.0, 135.0),
        linha("continua a primeira aqui", 56.0, 116.0, 150.0),
        linha("continua a segunda aqui", 230.0, 116.0, 150.0),
        linha("continua a terceira aqui", 404.0, 116.0, 135.0),
    ];
    let blocos = deteccao::blocos(0, &paragrafos);
    assert_eq!(blocos.len(), 3, "blocos: {blocos:?}");
    assert!(blocos[0].texto_original.contains("primeira"));
    assert!(blocos[1].texto_original.contains("segunda"));
    assert!(blocos[2].texto_original.contains("terceira"));
}

#[test]
fn caixinha_de_texto_ja_marcada() {
    let linhas = vec![
        linha("[X] Aceito", 56.0, 100.0, 80.0),
        linha("[ ] Recuso", 56.0, 130.0, 80.0),
        linha("☑ Confirmado", 56.0, 160.0, 110.0),
    ];
    let (_, caixinhas) = deteccao::campos_e_caixinhas(0, &linhas, 595.0, Formatacao::default());
    assert_eq!(caixinhas.len(), 3, "caixinhas: {caixinhas:?}");
    assert!(caixinhas[0].marcada && caixinhas[0].rotulo == "Aceito");
    assert!(!caixinhas[1].marcada && caixinhas[1].rotulo == "Recuso");
    assert!(caixinhas[2].marcada && caixinhas[2].rotulo == "Confirmado");
}

#[test]
fn caixinha_colchete_x_dentro_do_vao() {
    // "[ ] Hidráulica": área do X presa ao vão, sem montar
    // nos colchetes (foto registrada com X estourando).
    let linhas = vec![linha("[ ] Hidráulica", 56.0, 100.0, 85.0)];
    let (_, caixinhas) = deteccao::campos_e_caixinhas(0, &linhas, 595.0, Formatacao::default());
    assert_eq!(caixinhas.len(), 1, "{caixinhas:?}");
    let area = caixinhas[0].area;
    // Vão de um espaço em 11pt é estreito: X não passa de
    // ~0,45em de largura nem sai da faixa do colchete.
    assert!(area.largura <= 5.5, "X largo demais pro vão: {area:?}");
    assert!(area.x >= 56.0, "X montou no colchete esquerdo: {area:?}");
    assert!(
        area.direita() <= 56.0 + 14.0,
        "X montou no colchete direito: {area:?}"
    );
}
