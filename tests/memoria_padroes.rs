use bigpdfeditor::deteccao;
use bigpdfeditor::memoria_padroes::{MemoriaPadroes, Padrao};
use bigpdfeditor::modelo::{Formatacao, LinhaTexto, Retangulo};

fn linha(texto: &str, y: f64) -> LinhaTexto {
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(56.0, y, 320.0, 12.0),
        tamanho: 12.0,
    }
}

#[test]
fn aprende_num_arquivo_e_reaproveita_no_novo() {
    // Arquivo 1: repetição confirma os padrões.
    let primeiro = vec![
        linha("() Sim", 100.0),
        linha("() Não", 124.0),
        linha("() Talvez", 148.0),
        linha("1. Primeiro item da lista", 200.0),
        linha("2. Segundo item da lista", 224.0),
        linha("3. Terceiro item da lista", 248.0),
    ];
    let confirmados = deteccao::padroes_confirmados(&primeiro);
    assert!(confirmados.contains(&Padrao::CaixinhaApertada));
    assert!(confirmados.contains(&Padrao::ListaNumerada));

    // Guarda só o padrão, sem conteúdo do documento.
    let pasta = std::env::temp_dir().join(format!("bigpdfeditor-padroes-{}", std::process::id()));
    let caminho = pasta.join("padroes.txt");
    let mut memoria = MemoriaPadroes::default();
    for padrao in confirmados {
        memoria.registrar(padrao);
    }
    memoria.salvar_em(&caminho).unwrap();
    let guardado = std::fs::read_to_string(&caminho).unwrap();
    assert!(guardado.contains("caixinha_apertada=1"));
    assert!(!guardado.contains("Sim"));
    assert!(!guardado.contains("Primeiro"));

    // Arquivo novo: "()" colado e item sem espaço só entram
    // com a memória aprendida.
    let novo = vec![linha("Aceita()Sim", 100.0)];
    let (_, sem_memoria) = deteccao::campos_e_caixinhas(0, &novo, 595.0, Formatacao::default());
    assert!(sem_memoria.is_empty(), "sem aprender não inventa");

    let aprendida = MemoriaPadroes::carregar_de(&caminho);
    let (_, com_memoria) = deteccao::campos_e_caixinhas_com_padroes(
        0,
        &novo,
        595.0,
        Formatacao::default(),
        &aprendida,
    );
    assert_eq!(com_memoria.len(), 1);
    assert!(com_memoria[0].largura_vao > 0.0);

    let lista = vec![
        linha("Itens da atividade de hoje", 100.0),
        linha("1.Primeiro item sem espaco aqui", 116.0),
        linha("2.Segundo item sem espaco aqui", 132.0),
    ];
    let blocos = deteccao::blocos_com_padroes(0, &lista, &aprendida);
    assert!(
        blocos
            .iter()
            .any(|b| b.texto_original.contains("1.Primeiro")
                && b.texto_original.contains("\n2.Segundo")),
        "item sem espaço não virou linha da lista: {blocos:?}"
    );

    // Apagar limpa de verdade e não é erro apagar de novo.
    MemoriaPadroes::apagar_de(&caminho).unwrap();
    assert!(MemoriaPadroes::carregar_de(&caminho).vazia());
    MemoriaPadroes::apagar_de(&caminho).unwrap();
    let _ = std::fs::remove_dir_all(&pasta);
}
