use super::{alocacao_editor, posicao_editor, rolagem_ancorada};
use bigpdfeditor::modelo::Retangulo;

#[test]
fn editor_fora_da_tela_sem_tamanho_negativo() {
    // Rolando com editor aberto, y fica muito negativo
    // (editor acima da tela): posição pode, tamanho nunca.
    // Era o GtkEntry com tamanho mínimo -1090 no log real.
    let (x, y, largura, altura) = alocacao_editor(120.0, -1090.0, 300.0, 22.0);
    assert_eq!((x, y), (120, -1090));
    assert_eq!((largura, altura), (300, 22));
    // Conta degenerada também não gera tamanho negativo.
    let (_, _, largura, altura) = alocacao_editor(0.0, 0.0, -5.0, 0.0);
    assert!(largura >= 1 && altura >= 1);
    // Bordas fracionárias: arredonda esquerda/topo e
    // direita/baixo, sem a soma passar da área (campo
    // EXPERIENCIA: borda crescia ao editar).
    assert_eq!(alocacao_editor(10.6, 20.6, 100.4, 16.4), (11, 21, 100, 16));
}

#[test]
fn editor_abranga_o_paragrafo_inteiro() {
    // Parágrafo de 370x45pt em zoom 1: a caixa do editor é
    // a do bloco inteiro, nunca a de uma letra.
    let area = Retangulo::new(56.0, 445.0, 370.0, 45.0);
    let (_, _, largura, altura) = posicao_editor((24.0, 24.0), (223.0, 0.0), area, 1.0);
    assert_eq!((largura, altura), (370, 45));
    // Zoom 2 dobra a caixa junto com a folha.
    let (_, _, largura, altura) = posicao_editor((24.0, 24.0), (100.0, 0.0), area, 2.0);
    assert_eq!((largura, altura), (740, 90));
    // Campo curto legítimo continua curto: sem largura
    // mínima arbitrária deformando data/caixinha.
    let curto = Retangulo::new(56.0, 100.0, 80.0, 18.0);
    let (_, _, largura, _) = posicao_editor((24.0, 24.0), (0.0, 0.0), curto, 1.0);
    assert_eq!(largura, 80);
}

#[test]
fn editor_grudado_ao_rolar() {
    // Rolar muda só a origem visual: editor e texto descem
    // o mesmo tanto, sem deslocamento relativo.
    let area = Retangulo::new(56.0, 445.0, 370.0, 45.0);
    let antes = posicao_editor((24.0, 24.0), (223.0, 0.0), area, 1.0);
    let rolou = posicao_editor((24.0, 24.0), (223.0, -213.0), area, 1.0);
    assert_eq!(antes.0, rolou.0);
    assert_eq!(antes.1 - rolou.1, 213);
    assert_eq!((antes.2, antes.3), (rolou.2, rolou.3));
    // Parcialmente fora da tela: posição negativa de
    // verdade (corta na borda), tamanho intacto — não pula
    // pra dentro nem encolhe.
    let fora = posicao_editor((24.0, 24.0), (223.0, -500.0), area, 1.0);
    assert!(fora.1 < 0);
    assert_eq!((fora.2, fora.3), (370, 45));
}

#[test]
fn ponto_sob_cursor_fica_sob_cursor() {
    // Cursor em 400, ponto 200pt, zoom 1 -> 2, sem centro:
    // rolagem nova põe o ponto de volta em 400.
    let rolagem = rolagem_ancorada(400.0, 200.0, 2.0, 0.0);
    let visual = super::MARGEM_FOLHA + 200.0 * 2.0 - rolagem;
    assert!((visual - 400.0).abs() < 0.001);
    // Com folha centrada (centro 100), idem.
    let rolagem = rolagem_ancorada(400.0, 200.0, 2.0, 100.0);
    let visual = 100.0 + super::MARGEM_FOLHA + 200.0 * 2.0 - rolagem;
    assert!((visual - 400.0).abs() < 0.001);
}
