//! Alças de seleção/redimensionamento (decisão de produto, 2026-12-26:
//! "melhora o menu com as alças e reveja se tem bug"):
//! mínimo da alça de largura não despenca no meio do
//! arrasto e arrasto que volta pra origem não deixa passo
//! vazio no desfazer. Cenários sintéticos, sem dado
//! pessoal. A geometria pura das alças (pegada, cursor,
//! encaixe, prender na folha) é testada nos módulos da
//! interface.

use bigpdfeditor::historico::Historico;
use bigpdfeditor::modelo::*;
use bigpdfeditor::reflow;

fn rotulo() -> Bloco {
    let formato = Formatacao {
        tamanho: 12.0,
        cor: Cor::PRETO,
        ..Formatacao::default()
    };
    Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 100.0, 52.0, 14.0),
        texto_original: "Hidráulica".into(),
        texto: "Hidráulica".into(),
        formato: formato.clone(),
        formato_original: formato,
        fonte_original: None,
        fonte_recurso: None,
        trechos: Vec::new(),
        trechos_originais: Vec::new(),
        deslocamento: (0.0, 0.0),
        largura_extra: 0.0,
        ordem_desenho: usize::MAX,
        largura_pagina: 595.0,
        quebras_originais: Vec::new(),
        ancoras_linhas: Vec::new(),
        marcado: false,
    }
}

#[test]
fn minimo_do_rotulo_nao_despenca_quando_a_alca_mexe() {
    // Rótulo de linha única inalterado: mínimo é o conteúdo
    // inteiro. A primeira mexida da alça liga
    // `largura_extra`; o mínimo tem que continuar o mesmo,
    // senão estreitar além do texto requebra o rótulo em
    // duas linhas no meio do arrasto.
    let mut bloco = rotulo();
    let minimo_antes = reflow::largura_minima_bloco(&bloco);
    bloco.largura_extra = 30.0;
    assert_eq!(reflow::largura_minima_bloco(&bloco), minimo_antes);
    bloco.largura_extra = -10.0;
    assert_eq!(reflow::largura_minima_bloco(&bloco), minimo_antes);
    // Texto editado de verdade: mínimo volta a ser a maior
    // palavra (parágrafo pode estreitar e requebrar).
    bloco.texto = "rede de agua fria".into();
    bloco.largura_extra = 0.0;
    assert!(reflow::largura_minima_bloco(&bloco) < minimo_antes);
}

#[test]
fn arrasto_que_volta_pra_origem_nao_deixa_passo_vazio() {
    // Registrar no começo do arrasto, voltar exatamente pra
    // origem e soltar: o retrato igual ao estado final sai
    // do histórico — desfazer não é passo que não muda nada.
    let mut historico = Historico::new();
    let estado = Estado::default();
    historico.registrar(&estado);
    assert!(historico.pode_desfazer());
    assert!(historico.descartar_se_igual(&estado));
    assert!(!historico.pode_desfazer());
    // Estado diferente do retrato: não descarta, desfazer
    // restaura a largura/tamanho exatos de antes.
    let mut mudado = Estado::default();
    let mut bloco = rotulo();
    bloco.largura_extra = 83.0;
    mudado.blocos.push(bloco);
    historico.registrar(&estado);
    assert!(!historico.descartar_se_igual(&mudado));
    let anterior = historico.desfazer(&mudado).expect("tem o que desfazer");
    assert_eq!(anterior, estado);
    let refeito = historico.refazer(&anterior).expect("tem o que refazer");
    assert_eq!(refeito.blocos[0].largura_extra, 83.0);
}
