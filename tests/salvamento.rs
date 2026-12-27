//! Frente C: roteamento do salvar (PDFium × escritor atual),
//! linhas/blocos nascidos dos trechos com fonte real e os
//! ajustes de imagem internos (LUT, identidade pulada, prévia
//! de tela). Gabarito só leitura local, cópias em temporário.

use std::path::PathBuf;

use bigpdfeditor::idioma::Idioma;
use bigpdfeditor::modelo::{Bloco, Campo, Estado, Formatacao, Imagem, Modo, Retangulo};
use bigpdfeditor::pdf_copia::OpcoesSalvar;
use bigpdfeditor::pdfium::{self, Documento};
use bigpdfeditor::salvamento::{self, AvisoSalvar, CaminhoSalvar};
use bigpdfeditor::{deteccao, deteccao_pdf};

fn biblioteca_ou_pula() -> bool {
    if std::env::var_os("BIGPDFEDITOR_PDFIUM").is_some() {
        assert!(pdfium::disponivel(), "biblioteca apontada não carregou");
        return true;
    }
    pdfium::disponivel()
}

fn gabarito() -> Option<PathBuf> {
    let caminho = std::env::var_os("BIGPDFEDITOR_GABARITO")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                .join("workspace/user/files/Gabarito.pdf")
        });
    caminho.exists().then_some(caminho)
}

fn ficha() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testes/ficha-ficticia.pdf")
}

fn pasta(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-frente-c-{nome}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

/// Blocos como a interface monta: trechos → linhas → blocos →
/// fonte real por cima (detecção nossa continua por cima).
fn blocos_da_pagina(caminho: &std::path::Path) -> Vec<Bloco> {
    let documento = Documento::abrir(caminho, None).unwrap();
    let trechos = documento.trechos(0).unwrap();
    let linhas = pdfium::linhas_de_trechos(&trechos);
    let mut blocos = deteccao::blocos(0, &linhas);
    pdfium::aplicar_fonte_real(&mut blocos, &trechos);
    blocos
}

fn salvar(
    original: &std::path::Path,
    destino: &std::path::Path,
    estado: &Estado,
) -> (Option<AvisoSalvar>, CaminhoSalvar) {
    let (_relatorio, aviso, caminho) = salvamento::salvar_copia(
        original,
        destino,
        estado,
        Idioma::PtBr,
        OpcoesSalvar {
            modo: Modo::Editar,
            ..OpcoesSalvar::default()
        },
        false,
    )
    .unwrap();
    (aviso, caminho)
}

#[test]
fn gabarito_tabela_celula_a_celula_e_fonte_real() {
    if !biblioteca_ou_pula() {
        return;
    }
    let Some(caminho) = gabarito() else { return };
    let documento = Documento::abrir(&caminho, None).unwrap();
    let trechos = documento.trechos(0).unwrap();
    let linhas = pdfium::linhas_de_trechos(&trechos);
    // Célula não cola na vizinha: "Biologia" é linha própria.
    assert!(
        linhas.iter().any(|l| l.texto == "Biologia"),
        "linhas: {:?}",
        linhas.iter().map(|l| &l.texto).collect::<Vec<_>>()
    );
    assert!(
        !linhas
            .iter()
            .any(|l| l.texto.contains("Biologia") && l.texto != "Biologia"),
        "célula colou na vizinha"
    );
    let blocos = blocos_da_pagina(&caminho);
    let biologia = blocos
        .iter()
        .find(|b| b.texto_original == "Biologia")
        .expect("bloco Biologia");
    assert_eq!(
        biologia.fonte_original.as_deref(),
        Some("DejaVu Sans Condensed")
    );
    assert!((biologia.formato.tamanho - 10.0).abs() < 0.1);
    assert_eq!(biologia.formato.cor, bigpdfeditor::modelo::Cor::PRETO);
    assert!(!biologia.formato.negrito);
}

#[test]
fn gabarito_corrigir_palavra_vai_pelo_pdfium() {
    if !biblioteca_ou_pula() {
        return;
    }
    let Some(caminho) = gabarito() else { return };
    let original_antes = std::fs::read(&caminho).unwrap();
    let mut blocos = blocos_da_pagina(&caminho);
    let indice = blocos
        .iter()
        .position(|b| b.texto_original == "Biologia")
        .unwrap();
    let area_antes = blocos[indice].area;
    blocos[indice].texto = "Botânica".to_string();
    let estado = Estado {
        blocos,
        ..Estado::default()
    };
    let destino = pasta("pdfium").join("copia.pdf");
    let (aviso, caminho_salvar) = salvar(&caminho, &destino, &estado);
    assert_eq!(caminho_salvar, CaminhoSalvar::Pdfium);
    assert_eq!(aviso, None);
    assert_eq!(std::fs::read(&caminho).unwrap(), original_antes);

    let relido = Documento::abrir(&destino, None).unwrap();
    let trechos = relido.trechos(0).unwrap();
    assert_eq!(trechos.len(), 192);
    let botanica = trechos.iter().find(|t| t.texto == "Botânica").unwrap();
    assert_eq!(botanica.fonte.nome, "DejaVuSansCondensed");
    assert!((botanica.tamanho - 10.0).abs() < 0.1);
    assert_eq!((botanica.cor.r, botanica.cor.g, botanica.cor.b), (0, 0, 0));
    assert!((botanica.area.x - area_antes.x).abs() < 0.5);
    assert!((botanica.area.y - area_antes.y).abs() < 0.5);
}

#[test]
fn gabarito_letra_fora_do_subset_cai_no_atual_com_aviso() {
    if !biblioteca_ou_pula() {
        return;
    }
    let Some(caminho) = gabarito() else { return };
    let mut blocos = blocos_da_pagina(&caminho);
    let indice = blocos
        .iter()
        .position(|b| b.texto_original == "Biologia")
        .unwrap();
    blocos[indice].texto = "Zoologia Ω".to_string();
    let estado = Estado {
        blocos,
        ..Estado::default()
    };
    let destino = pasta("subset").join("copia.pdf");
    let (aviso, caminho_salvar) = salvar(&caminho, &destino, &estado);
    assert_eq!(caminho_salvar, CaminhoSalvar::Atual);
    assert_eq!(aviso, Some(AvisoSalvar::FonteEquivalente { caracteres: vec!['Ω'], fonte_sugerida: "Liberation Sans".to_string() }));
    // A letra não some: a cópia relê com o texto novo.
    let relido = Documento::abrir(&destino, None).unwrap();
    let textos: Vec<String> = relido
        .trechos(0)
        .unwrap()
        .into_iter()
        .map(|t| t.texto)
        .collect();
    // O escritor atual pode quebrar em trechos ("Zoologi" +
    // "a Ω"); o que importa é a letra estar na cópia.
    let junto = textos.join("");
    assert!(
        junto.contains("Zoologi") && junto.contains('Ω'),
        "{textos:?}"
    );
}

#[test]
fn gabarito_sem_edicao_copia_igual() {
    if !biblioteca_ou_pula() {
        return;
    }
    let Some(caminho) = gabarito() else { return };
    // Clicar sem digitar: estado detectado, nada editado.
    let estado = Estado {
        blocos: blocos_da_pagina(&caminho),
        ..Estado::default()
    };
    let destino = pasta("identidade").join("copia.pdf");
    let (_aviso, caminho_salvar) = salvar(&caminho, &destino, &estado);
    assert_eq!(caminho_salvar, CaminhoSalvar::Atual);
    let antes: Vec<String> = Documento::abrir(&caminho, None)
        .unwrap()
        .trechos(0)
        .unwrap()
        .into_iter()
        .map(|t| t.texto)
        .collect();
    let depois: Vec<String> = Documento::abrir(&destino, None)
        .unwrap()
        .trechos(0)
        .unwrap()
        .into_iter()
        .map(|t| t.texto)
        .collect();
    assert_eq!(antes, depois);
}

#[test]
fn ficha_campo_preenchido_vai_pelo_atual() {
    if !biblioteca_ou_pula() {
        return;
    }
    let caminho = ficha();
    let documento = Documento::abrir(&caminho, None).unwrap();
    let trechos = documento.trechos(0).unwrap();
    let linhas = pdfium::linhas_de_trechos(&trechos);
    let (largura, _) = documento.tamanho_pagina(0).unwrap();
    let detectados = deteccao_pdf::detectar(&caminho, 0, &linhas, largura, Formatacao::default());
    assert!(
        !detectados.campos.is_empty(),
        "ficha sem campo detectado; linhas: {:?}",
        linhas.iter().map(|l| &l.texto).collect::<Vec<_>>()
    );
    let mut campos: Vec<Campo> = detectados.campos;
    campos[0].texto = "Maria Silva".to_string();
    let estado = Estado {
        campos,
        blocos: blocos_da_pagina(&caminho),
        ..Estado::default()
    };
    let destino = pasta("ficha").join("copia.pdf");
    let (_relatorio, _aviso, caminho_salvar) = salvamento::salvar_copia(
        &caminho,
        &destino,
        &estado,
        Idioma::PtBr,
        OpcoesSalvar {
            modo: Modo::Preencher,
            ..OpcoesSalvar::default()
        },
        false,
    )
    .unwrap();
    assert_eq!(caminho_salvar, CaminhoSalvar::Atual);
    let relido = Documento::abrir(&destino, None).unwrap();
    assert!(
        relido
            .trechos(0)
            .unwrap()
            .iter()
            .any(|t| t.texto.contains("Maria Silva")),
        "preenchido não saiu na cópia"
    );
}

fn imagem_teste(largura: u32, altura: u32) -> Imagem {
    let mut rgba = Vec::with_capacity((largura * altura * 4) as usize);
    for y in 0..altura {
        for x in 0..largura {
            rgba.extend_from_slice(&[
                (x * 255 / largura.max(1)) as u8,
                (y * 255 / altura.max(1)) as u8,
                ((x + y) % 256) as u8,
                255,
            ]);
        }
    }
    Imagem {
        pagina: 0,
        area: Retangulo::new(0.0, 0.0, 200.0, 100.0),
        largura_px: largura,
        altura_px: altura,
        rgba: rgba.into(),
        original: None,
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
    }
}

#[test]
fn imagem_identidade_e_corte_sem_loop_de_ajuste() {
    let imagem = imagem_teste(64, 32);
    let (w, h, rgba) = imagem.pixels_ajustados();
    assert_eq!((w, h), (64, 32));
    assert_eq!(rgba.as_slice(), &imagem.rgba[..]);

    let mut cortada = imagem_teste(64, 32);
    cortada.corte = Some(Retangulo::new(0.25, 0.25, 0.5, 0.5));
    let (w, h, rgba) = cortada.pixels_ajustados();
    assert_eq!((w, h), (32, 16));
    // Primeiro pixel do corte é o (16, 8) do original.
    let origem = ((8 * 64 + 16) * 4) as usize;
    assert_eq!(&rgba[..4], &cortada.rgba[origem..origem + 4]);
}

#[test]
fn imagem_lut_perto_da_conta_f64() {
    let mut imagem = imagem_teste(128, 64);
    imagem.brilho = 0.12;
    imagem.contraste = 0.25;
    imagem.saturacao = 1.6;
    imagem.transparencia = 0.2;
    let (_, _, saida) = imagem.pixels_ajustados();
    // Referência f64 (a conta antiga) por pixel.
    let fator = (1.0 + 0.25) / (1.0 - 0.25);
    let mut erro_max = 0i32;
    for (antes, depois) in imagem
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(saida.as_chunks::<4>().0)
    {
        let mut canais = [0f64; 3];
        for i in 0..3 {
            canais[i] = ((antes[i] as f64 / 255.0 - 0.5) * fator + 0.5 + 0.12).clamp(0.0, 1.0);
        }
        let cinza = 0.299 * canais[0] + 0.587 * canais[1] + 0.114 * canais[2];
        for i in 0..3 {
            let esperado =
                ((cinza + (canais[i] - cinza) * 1.6).clamp(0.0, 1.0) * 255.0).round() as i32;
            erro_max = erro_max.max((esperado - depois[i] as i32).abs());
        }
        assert!((depois[3] as i32 - 204).abs() <= 1);
    }
    assert!(erro_max <= 1, "erro LUT: {erro_max}/255");

    let mut pb = imagem_teste(32, 16);
    pb.preto_branco = true;
    let (_, _, saida) = pb.pixels_ajustados();
    assert!(
        saida
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[0] == p[1] && p[1] == p[2])
    );
}

#[test]
fn imagem_previa_em_resolucao_de_tela() {
    let mut imagem = imagem_teste(2000, 1000);
    imagem.brilho = 0.1;
    let (w, h, rgba) = imagem.pixels_previa(500, 500);
    assert_eq!((w, h), (500, 250));
    assert_eq!(rgba.len(), (500 * 250 * 4) as usize);
    // Alvo maior que a imagem: não inventa pixel, sai cheia.
    let (w, h, _) = imagem.pixels_previa(4000, 4000);
    assert_eq!((w, h), (2000, 1000));
    // Corte + prévia juntos.
    imagem.corte = Some(Retangulo::new(0.0, 0.0, 0.5, 1.0));
    let (w, h, _) = imagem.pixels_previa(500, 500);
    assert_eq!((w, h), (500, 500));
}

#[test]
fn foto_na_copia_reduz_pra_300dpi_do_tamanho_posto() {
    // Foto grande posta a 240×180 pt (8,5×6,4 cm): alvo
    // 300 dpi = 1000×750 px. Só reduz, nunca amplia.
    let mut foto = imagem_teste(2000, 1500);
    foto.area = Retangulo::new(40.0, 40.0, 240.0, 180.0);
    let (w, h, rgba) = foto.pixels_copia();
    assert_eq!((w, h), (1000, 750));
    assert_eq!(rgba.len(), (1000 * 750 * 4) as usize);
    // Girada 90°: área é a caixa girada, alvo troca junto.
    foto.rotacao = 90;
    foto.area = Retangulo::new(40.0, 40.0, 180.0, 240.0);
    assert_eq!(foto.pixels_copia().0, 1000);
    foto.rotacao = 0;
    foto.area = Retangulo::new(40.0, 40.0, 240.0, 180.0);
    // Já menor que o alvo: sai como está, sem ampliar.
    let mut pequena = imagem_teste(400, 300);
    pequena.area = Retangulo::new(40.0, 40.0, 240.0, 180.0);
    assert_eq!(pequena.pixels_copia().0, 400);
    // Assinatura (máscara de transparência): não reduz.
    let mut assinatura = imagem_teste(2000, 600);
    assinatura.area = Retangulo::new(40.0, 40.0, 240.0, 72.0);
    let mut rgba = assinatura.rgba.to_vec();
    for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        px[3] = if i % 3 == 0 { 0 } else { 255 };
    }
    assinatura.rgba = rgba.into();
    assert_eq!(assinatura.pixels_copia().0, 2000);
    // Transparência uniforme reduz normal (alfa constante).
    let mut uniforme = imagem_teste(2000, 1500);
    uniforme.area = Retangulo::new(40.0, 40.0, 240.0, 180.0);
    uniforme.transparencia = 0.3;
    let (w, _, rgba) = uniforme.pixels_copia();
    assert_eq!(w, 1000);
    assert!(
        rgba.as_chunks::<4>()
            .0
            .iter()
            .all(|p| (p[3] as i32 - 179).abs() <= 1)
    );
}

#[test]
fn copia_com_foto_grande_pesa_menos_e_reabre() {
    // Ruído tipo foto (Flate não comprime): sem reduzir
    // seriam 2000×1500; a ~300 dpi do posto, 1000×750.
    let (largura, altura) = (2000u32, 1500u32);
    let mut rgba = Vec::with_capacity((largura * altura * 4) as usize);
    let mut semente = 0x2545F491u32;
    for _ in 0..largura * altura {
        semente ^= semente << 13;
        semente ^= semente >> 17;
        semente ^= semente << 5;
        rgba.extend_from_slice(&[
            (semente >> 16) as u8,
            (semente >> 8) as u8,
            semente as u8,
            255,
        ]);
    }
    let mut foto = imagem_teste(2, 2);
    foto.largura_px = largura;
    foto.altura_px = altura;
    foto.rgba = rgba.into();
    foto.area = Retangulo::new(40.0, 40.0, 240.0, 180.0);
    let estado = Estado {
        imagens: vec![foto],
        ..Estado::default()
    };
    let destino = pasta("foto-300dpi").join("copia.pdf");
    salvar(&ficha(), &destino, &estado);
    let bytes = std::fs::metadata(&destino).unwrap().len();
    println!("cópia com foto 2000×1500 posta a 240×180pt: {bytes} bytes");
    assert!(bytes < 3_000_000, "cópia pesada demais: {bytes}");
    if biblioteca_ou_pula() {
        let documento = Documento::abrir(&destino, None).unwrap();
        let imagens = documento.imagens(0).unwrap();
        assert!(
            imagens.iter().any(|i| (i.area.largura - 240.0).abs() < 2.0),
            "foto não reabriu no tamanho posto: {imagens:?}"
        );
        // Renderiza sem erro (qualidade/reabertura).
        documento.renderizar(0, 1240, 1754).unwrap();
    }
}

// ---------------------------------------------------------------------
// Salvar no original: temporário + rename, original intacto na falha
// ---------------------------------------------------------------------

fn estado_preenchido(texto: &str) -> Estado {
    Estado {
        campos: vec![Campo {
            pagina: 0,
            pagina_original: 0,
            rotulo: "Nome:".to_string(),
            area: Retangulo::new(152.0, 118.0, 380.0, 14.0),
            texto: texto.to_string(),
            texto_original: String::new(),
            formato: Formatacao::default(),
            deslocamento: (0.0, 0.0),
            apagado: false,
            valor_no_fluxo: false,
        }],
        ..Estado::default()
    }
}

fn opcoes_preencher() -> OpcoesSalvar<'static> {
    OpcoesSalvar {
        modo: Modo::Preencher,
        ..OpcoesSalvar::default()
    }
}

/// Nenhum temporário do salvamento sobrando na pasta.
fn sem_temporarios(pasta: &std::path::Path) {
    for entrada in std::fs::read_dir(pasta).unwrap() {
        let nome = entrada.unwrap().file_name().to_string_lossy().to_string();
        assert!(
            !nome.contains("bigpdfeditor-original") && !nome.contains("bigpdfeditor-copia"),
            "temporário sobrando: {nome}"
        );
    }
}

fn texto_da_primeira_pagina(caminho: &std::path::Path) -> String {
    lopdf::Document::load(caminho)
        .unwrap()
        .extract_text(&[1])
        .unwrap_or_default()
}

#[test]
fn original_preencher_salva_rele_e_sem_temporario() {
    let pasta = pasta("original-preencher");
    let original = pasta.join("ficha.pdf");
    bigpdfeditor::pdf_teste::criar_ficha(&original).unwrap();
    let antes = std::fs::read(&original).unwrap();
    let impressao = salvamento::impressao(&original).unwrap();

    let preparado = salvamento::preparar_salvar_original(
        &original,
        &estado_preenchido("Maria Silva"),
        Idioma::PtBr,
        opcoes_preencher(),
        false,
        Some(impressao),
    )
    .unwrap();
    // Preparar não toca o original: rename é na confirmação.
    assert_eq!(std::fs::read(&original).unwrap(), antes);
    let nova = salvamento::confirmar_salvar_original(preparado, Idioma::PtBr).unwrap();
    assert_ne!(nova.ino, impressao.ino, "rename troca o inode");
    assert_ne!(std::fs::read(&original).unwrap(), antes);
    let texto = texto_da_primeira_pagina(&original);
    assert!(texto.contains("Maria Silva"), "relê preenchido: {texto}");
    assert!(texto.contains("Nome"), "conteúdo original fica: {texto}");
    sem_temporarios(&pasta);
}

#[test]
fn original_modo_0640_preservado() {
    use std::os::unix::fs::PermissionsExt;
    let pasta = pasta("original-modo");
    let original = pasta.join("ficha.pdf");
    bigpdfeditor::pdf_teste::criar_ficha(&original).unwrap();
    std::fs::set_permissions(&original, std::fs::Permissions::from_mode(0o640)).unwrap();
    let preparado = salvamento::preparar_salvar_original(
        &original,
        &estado_preenchido("Maria Silva"),
        Idioma::PtBr,
        opcoes_preencher(),
        false,
        salvamento::impressao(&original),
    )
    .unwrap();
    salvamento::confirmar_salvar_original(preparado, Idioma::PtBr).unwrap();
    let modo = std::fs::metadata(&original).unwrap().permissions().mode() & 0o777;
    assert_eq!(modo, 0o640);
    sem_temporarios(&pasta);
}

#[test]
fn original_symlink_preservado_alvo_atualizado() {
    let pasta = pasta("original-symlink");
    let alvo = pasta.join("real.pdf");
    bigpdfeditor::pdf_teste::criar_ficha(&alvo).unwrap();
    let link = pasta.join("link.pdf");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&alvo, &link).unwrap();

    let preparado = salvamento::preparar_salvar_original(
        &link,
        &estado_preenchido("Maria Silva"),
        Idioma::PtBr,
        opcoes_preencher(),
        false,
        salvamento::impressao(&link),
    )
    .unwrap();
    salvamento::confirmar_salvar_original(preparado, Idioma::PtBr).unwrap();
    // Link continua link pro mesmo alvo; quem mudou foi o alvo.
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(std::fs::read_link(&link).unwrap(), alvo);
    assert!(texto_da_primeira_pagina(&alvo).contains("Maria Silva"));
    sem_temporarios(&pasta);
}

#[test]
fn original_somente_leitura_recusa() {
    use std::os::unix::fs::PermissionsExt;
    let pasta = pasta("original-leitura");
    let original = pasta.join("ficha.pdf");
    bigpdfeditor::pdf_teste::criar_ficha(&original).unwrap();
    let antes = std::fs::read(&original).unwrap();
    std::fs::set_permissions(&original, std::fs::Permissions::from_mode(0o444)).unwrap();
    let erro = salvamento::preparar_salvar_original(
        &original,
        &estado_preenchido("Maria Silva"),
        Idioma::PtBr,
        opcoes_preencher(),
        false,
        salvamento::impressao(&original),
    )
    .err()
    .expect("só-leitura tinha que recusar");
    assert_eq!(
        erro.to_string(),
        Idioma::PtBr.textos().arquivo_somente_leitura
    );
    assert_eq!(std::fs::read(&original).unwrap(), antes);
    sem_temporarios(&pasta);
    std::fs::set_permissions(&original, std::fs::Permissions::from_mode(0o644)).unwrap();
}

#[test]
fn original_impressao_divergente_recusa_intacto() {
    let pasta = pasta("original-mudou");
    let original = pasta.join("ficha.pdf");
    bigpdfeditor::pdf_teste::criar_ficha(&original).unwrap();
    let impressao = salvamento::impressao(&original).unwrap();
    // Mudou por fora depois da abertura.
    let mut bytes = std::fs::read(&original).unwrap();
    bytes.push(b'\n');
    std::fs::write(&original, &bytes).unwrap();

    let erro = salvamento::preparar_salvar_original(
        &original,
        &estado_preenchido("Maria Silva"),
        Idioma::PtBr,
        opcoes_preencher(),
        false,
        Some(impressao),
    )
    .err()
    .expect("impressão divergente tinha que recusar");
    assert_eq!(
        erro.to_string(),
        Idioma::PtBr.textos().arquivo_mudou_no_disco
    );
    assert_eq!(std::fs::read(&original).unwrap(), bytes);
    sem_temporarios(&pasta);

    // E divergindo entre preparar e confirmar, idem.
    let preparado = salvamento::preparar_salvar_original(
        &original,
        &estado_preenchido("Maria Silva"),
        Idioma::PtBr,
        opcoes_preencher(),
        false,
        salvamento::impressao(&original),
    )
    .unwrap();
    let mut bytes2 = std::fs::read(&original).unwrap();
    bytes2.push(b'\n');
    std::fs::write(&original, &bytes2).unwrap();
    let erro = salvamento::confirmar_salvar_original(preparado, Idioma::PtBr)
        .expect_err("mudou durante o salvamento tinha que recusar");
    assert_eq!(
        erro.to_string(),
        Idioma::PtBr.textos().arquivo_mudou_no_disco
    );
    assert_eq!(std::fs::read(&original).unwrap(), bytes2);
    sem_temporarios(&pasta);
}

#[test]
fn original_descartar_e_falha_do_escritor_deixam_original_intacto() {
    let pasta = pasta("original-descartar");
    let original = pasta.join("ficha.pdf");
    bigpdfeditor::pdf_teste::criar_ficha(&original).unwrap();
    let antes = std::fs::read(&original).unwrap();

    // Descartar (editou enquanto salvava): byte a byte igual.
    let preparado = salvamento::preparar_salvar_original(
        &original,
        &estado_preenchido("Maria Silva"),
        Idioma::PtBr,
        opcoes_preencher(),
        false,
        salvamento::impressao(&original),
    )
    .unwrap();
    preparado.descartar();
    assert_eq!(std::fs::read(&original).unwrap(), antes);
    sem_temporarios(&pasta);

    // Falha do escritor (parágrafo que estoura sem fim):
    // erro, original byte a byte, sem temporário.
    let formato = Formatacao::default();
    let estado = Estado {
        blocos: vec![Bloco {
            pagina: 0,
            pagina_original: 0,
            area: Retangulo::new(56.0, 398.0, 483.0, 48.0),
            texto_original: "Declaro que as informações prestadas nesta ficha".into(),
            texto: "palavra\n".repeat(15_000),
            formato: formato.clone(),
            formato_original: formato,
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
        }],
        ..Estado::default()
    };
    let erro = salvamento::preparar_salvar_original(
        &original,
        &estado,
        Idioma::PtBr,
        OpcoesSalvar {
            modo: Modo::Editar,
            ..OpcoesSalvar::default()
        },
        false,
        salvamento::impressao(&original),
    )
    .err()
    .expect("estouro tinha que falhar");
    assert_eq!(
        erro.to_string(),
        Idioma::PtBr.textos().estouro_grande_demais
    );
    assert_eq!(std::fs::read(&original).unwrap(), antes);
    sem_temporarios(&pasta);
}

#[test]
fn copia_nunca_e_o_original_guardas_antigas() {
    let pasta = pasta("original-guardas");
    let original = pasta.join("ficha.pdf");
    bigpdfeditor::pdf_teste::criar_ficha(&original).unwrap();
    let antes = std::fs::read(&original).unwrap();
    // Destino é o próprio original.
    assert!(
        salvamento::salvar_copia(
            &original,
            &original,
            &estado_preenchido("Maria Silva"),
            Idioma::PtBr,
            opcoes_preencher(),
            false,
        )
        .is_err()
    );
    // Destino é hardlink do original: mesmo arquivo.
    let link = pasta.join("hardlink.pdf");
    let _ = std::fs::remove_file(&link);
    std::fs::hard_link(&original, &link).unwrap();
    assert!(
        salvamento::salvar_copia(
            &original,
            &link,
            &estado_preenchido("Maria Silva"),
            Idioma::PtBr,
            opcoes_preencher(),
            false,
        )
        .is_err()
    );
    assert_eq!(std::fs::read(&original).unwrap(), antes);
}

#[test]
fn original_cifrado_recifrado_e_sem_senha() {
    use bigpdfeditor::cifrado::{
        self, EscolhaProtecao, NovaProtecao, NovoAlgoritmo, Permissoes, ProtecaoAplicada,
    };
    let pasta = pasta("original-cifrado");
    for (nome, escolha, senha, esperado_cifrado) in [
        (
            "recifrado",
            EscolhaProtecao::RecifrarMesmaSenha,
            "usuario123",
            true,
        ),
        ("sem-senha", EscolhaProtecao::SemSenha, "dono456", false),
    ] {
        let base = pasta.join(format!("{nome}-base.pdf"));
        bigpdfeditor::pdf_teste::criar_ficha(&base).unwrap();
        let mut doc = cifrado::carregar_documento(&base).unwrap();
        cifrado::aplicar_protecao(
            &mut doc,
            &NovaProtecao {
                senha_usuario: "usuario123",
                senha_dono: "dono456",
                permissoes: Permissoes::todas(),
                algoritmo: NovoAlgoritmo::AesV2_128,
                criptografa_metadados: true,
            },
        )
        .unwrap();
        let original = pasta.join(format!("{nome}.pdf"));
        doc.save(&original).unwrap();

        let preparado = salvamento::preparar_salvar_original(
            &original,
            &estado_preenchido("Maria Silva"),
            Idioma::PtBr,
            OpcoesSalvar {
                senha: Some(senha),
                modo: Modo::Preencher,
                protecao: escolha,
                progresso: None,
            },
            true,
            salvamento::impressao(&original),
        )
        .unwrap();
        assert_eq!(
            preparado.relatorio.protecao_aplicada,
            if esperado_cifrado {
                ProtecaoAplicada::Recifrada
            } else {
                ProtecaoAplicada::RemovidaExplicita
            },
            "{nome}"
        );
        salvamento::confirmar_salvar_original(preparado, Idioma::PtBr).unwrap();
        let relido = cifrado::carregar_documento(&original).unwrap();
        assert_eq!(cifrado::eh_cifrado(&relido), esperado_cifrado, "{nome}");
        if !esperado_cifrado {
            assert!(texto_da_primeira_pagina(&original).contains("Maria Silva"));
        }
    }
    sem_temporarios(&pasta);
}
