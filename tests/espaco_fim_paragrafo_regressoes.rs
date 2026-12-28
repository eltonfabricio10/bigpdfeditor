//! Regressão: ir adicionando espaço/Enter depois do
//! parágrafo não aumentava o bloco e fazia o texto subir
//! dentro da caixa fixa do editor (relato registrado,
//! 2026-12-26). O bloco tem de crescer pra baixo, topo
//! ancorado. Dados fictícios.

use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, reflow};

fn linha(texto: &str, y: f64, largura: f64) -> LinhaTexto {
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(56.0, y, largura, 10.8),
        tamanho: 12.0,
    }
}

fn paragrafo() -> Bloco {
    let linhas = vec![
        linha(
            "Primeira linha do parágrafo fictício que enche a margem",
            100.0,
            483.0,
        ),
        linha(
            "segunda linha do mesmo parágrafo também cheia até o fim",
            115.0,
            483.0,
        ),
        linha("terceira linha curta.", 130.0, 150.0),
    ];
    let blocos = deteccao::blocos(0, &linhas);
    assert_eq!(blocos.len(), 1);
    blocos.into_iter().next().unwrap()
}

#[test]
fn enter_no_fim_cresce_pra_baixo_com_topo_ancorado() {
    let base = paragrafo();
    let altura_base = reflow::altura_editor_bloco(&base);
    let area_base = reflow::area_bloco(&base);
    assert_eq!(reflow::linhas_bloco(&base), 3);

    for (enters, linhas_esperadas) in [(1usize, 4usize), (2, 5), (3, 6)] {
        let mut bloco = base.clone();
        bloco.texto = format!("{}{}", base.texto, "\n".repeat(enters));
        assert_eq!(reflow::linhas_bloco(&bloco), linhas_esperadas);
        let passo = bloco.formato.altura_linha();
        assert!(
            (reflow::altura_editor_bloco(&bloco) - (altura_base + enters as f64 * passo)).abs()
                < 0.01,
            "Enter {enters}: altura do editor não cresceu pra baixo"
        );
        let area = reflow::area_bloco(&bloco);
        assert_eq!(area.y, area_base.y, "topo mexeu ao ganhar linha no fim");
        assert!((area.altura - (area_base.altura + enters as f64 * passo)).abs() < 0.01);
    }
}

#[test]
fn espaco_no_fim_que_encha_a_linha_cresce_pra_baixo() {
    let base = paragrafo();
    let altura_base = reflow::altura_editor_bloco(&base);
    let area_base = reflow::area_bloco(&base);

    // Pouco espaço, ainda cabendo na última linha curta:
    // nada muda, abrir/editar continua no-op de altura.
    let mut bloco = base.clone();
    bloco.texto = format!("{}     ", base.texto);
    assert_eq!(reflow::linhas_bloco(&bloco), 3);
    assert_eq!(reflow::altura_editor_bloco(&bloco), altura_base);

    // Espaço até encher e passar da largura: linha nova
    // embaixo, caixa cresce, topo ancorado — em vez de o
    // texto subir dentro da caixa fixa.
    let mut bloco = base.clone();
    bloco.texto = format!("{}{}", base.texto, " ".repeat(120));
    assert_eq!(reflow::linhas_bloco(&bloco), 4);
    let passo = bloco.formato.altura_linha();
    assert!((reflow::altura_editor_bloco(&bloco) - (altura_base + passo)).abs() < 0.01);
    let area = reflow::area_bloco(&bloco);
    assert_eq!(area.y, area_base.y, "topo mexeu ao ganhar espaço no fim");
    assert!((area.altura - (area_base.altura + passo)).abs() < 0.01);
}

#[test]
fn desfazer_volta_bloco_e_texto_ao_lugar_exato() {
    let base = paragrafo();
    let mut bloco = base.clone();
    bloco.texto = format!("{}{}", base.texto, " ".repeat(120));
    assert!(reflow::altura_editor_bloco(&bloco) > reflow::altura_editor_bloco(&base));
    // Desfazer restaura o texto; altura e moldura são
    // derivadas dele, então voltam exatas.
    bloco.texto = base.texto.clone();
    assert_eq!(reflow::linhas_bloco(&bloco), reflow::linhas_bloco(&base));
    assert_eq!(
        reflow::altura_editor_bloco(&bloco),
        reflow::altura_editor_bloco(&base)
    );
    assert_eq!(reflow::area_bloco(&bloco), reflow::area_bloco(&base));
}
