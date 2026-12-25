//! Testes de `acoes.rs` (módulo pequeno).

use super::*;

#[test]
fn data_adiciona_sem_apagar_o_texto() {
    // Campo vazio: só a data.
    assert_eq!(
        adicionar_data("", None, "25/12/2026"),
        ("25/12/2026".into(), 10)
    );
    // Texto antes: data entra depois, com um espaço.
    assert_eq!(
        adicionar_data("Elton", None, "25/12/2026"),
        ("Elton 25/12/2026".into(), 16)
    );
    // Já tem espaço no fim: não dobra.
    assert_eq!(
        adicionar_data("Cidade: ", None, "25/12/2026").0,
        "Cidade: 25/12/2026"
    );
    assert_eq!(
        adicionar_data("Cidade:", None, "25/12/2026").0,
        "Cidade: 25/12/2026"
    );
    // Cursor no meio: entra ali, resto fica.
    assert_eq!(
        adicionar_data("assinado em aqui", Some(12), "25/12/2026").0,
        "assinado em 25/12/2026 aqui"
    );
    // Seleção preservada: inserção depois do trecho
    // selecionado (posição = fim da seleção), nada some.
    assert_eq!(
        adicionar_data("Elton Ferreira", Some(5), "25/12/2026").0,
        "Elton 25/12/2026 Ferreira"
    );
    // Antes de pontuação não entra espaço depois da data.
    assert_eq!(
        adicionar_data("em, conforme", Some(2), "25/12/2026").0,
        "em 25/12/2026, conforme"
    );
    // Acento conta como um caractere na posição.
    assert_eq!(
        adicionar_data("São Paulo", Some(3), "25/12/2026"),
        ("São 25/12/2026 Paulo".into(), 14)
    );
}

#[test]
fn colar_respeita_teto_de_2000_px() {
    // PNG 4000×1000 gerado em memória, como viria do colar.
    let pixbuf =
        gtk4::gdk_pixbuf::Pixbuf::new(gtk4::gdk_pixbuf::Colorspace::Rgb, true, 8, 4000, 1000)
            .unwrap();
    pixbuf.fill(0x336699ff);
    let bytes = pixbuf.save_to_bufferv("png", &[]).unwrap();
    let (largura, altura, rgba) = pixels_de_bytes(&gtk4::glib::Bytes::from(&bytes[..])).unwrap();
    assert!(largura <= 2000 && altura <= 2000, "{largura}×{altura}");
    assert_eq!(rgba.len(), (largura * altura * 4) as usize);
    // Proporção mantida (4:1).
    assert!((largura as f64 / altura as f64 - 4.0).abs() < 0.05);
}
