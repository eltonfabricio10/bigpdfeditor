//! Provas de subset de fonte (TTF e CFF/OTF) e texto mundial:
//! tamanho antes/depois, extração sem "?", ordem visual e
//! renderização com poppler (pdftotext/pdftoppm) quando houver.

use bigpdfeditor::modelo::*;
use bigpdfeditor::subset_fonte::{self, ResultadoSubset, TipoFonte};
use bigpdfeditor::{fonte, pdf_copia, pdf_teste, texto_mundial};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

fn pasta(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-fonte-mundial-{nome}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

fn fc_match(padrao: &str) -> Option<(PathBuf, u32)> {
    let saida = Command::new("fc-match")
        .args(["-f", "%{file}\t%{index}", padrao])
        .output()
        .ok()?;
    let texto = String::from_utf8_lossy(&saida.stdout);
    let mut partes = texto.trim().split('\t');
    let caminho = partes.next()?.trim();
    if caminho.is_empty() {
        return None;
    }
    let indice = partes
        .next()
        .and_then(|i| i.trim().parse().ok())
        .unwrap_or(0);
    Some((PathBuf::from(caminho), indice))
}

fn pdftotext(caminho: &Path) -> Option<String> {
    let saida = Command::new("pdftotext")
        .args([caminho.as_os_str(), "-".as_ref()])
        .output()
        .ok()?;
    if !saida.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&saida.stdout).to_string())
}

/// Pixels escuros numa área da página 1 (pdftoppm em tons de cinza).
fn pixels_escuros(caminho: &Path, area: Retangulo) -> Option<usize> {
    let prefixo = caminho.with_extension("render");
    let status = Command::new("pdftoppm")
        .args([
            "-gray".as_ref(),
            "-r".as_ref(),
            "72".as_ref(),
            "-f".as_ref(),
            "1".as_ref(),
            "-l".as_ref(),
            "1".as_ref(),
            caminho.as_os_str(),
            prefixo.as_os_str(),
        ])
        .status()
        .ok()?;
    if !status.success() {
        return None;
    }
    let pgm = std::fs::read(prefixo.with_extension("pgm"))
        .or_else(|_| std::fs::read(format!("{}-1.pgm", prefixo.display())))
        .ok()?;
    // Cabeçalho P5: magic, largura, altura, maxval (com comentários).
    let mut pos = 0usize;
    let mut campos: Vec<usize> = Vec::new();
    while campos.len() < 3 {
        while pos < pgm.len() && pgm[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pgm.get(pos) == Some(&b'#') {
            while pos < pgm.len() && pgm[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }
        if campos.is_empty() && pgm.get(pos..pos + 2) == Some(b"P5".as_slice()) {
            pos += 2;
            continue;
        }
        let inicio = pos;
        while pos < pgm.len() && pgm[pos].is_ascii_digit() {
            pos += 1;
        }
        campos.push(std::str::from_utf8(&pgm[inicio..pos]).ok()?.parse().ok()?);
    }
    pos += 1; // um whitespace depois do maxval
    let (largura, altura) = (campos[0], campos[1]);
    let pixels = pgm.get(pos..pos + largura * altura)?;
    let (x0, y0) = (area.x.max(0.0) as usize, area.y.max(0.0) as usize);
    let (x1, y1) = (
        ((area.x + area.largura) as usize).min(largura),
        ((area.y + area.altura) as usize).min(altura),
    );
    let mut escuros = 0;
    for y in y0..y1.min(altura) {
        for x in x0..x1 {
            if pixels[y * largura + x] < 128 {
                escuros += 1;
            }
        }
    }
    Some(escuros)
}

/// Valida uma fonte com fontTools, se estiver instalado.
fn fonttools_confere(caminho: &Path, caracteres: &str) -> Option<bool> {
    let script = "import sys\n\
         from fontTools.ttLib import TTFont\n\
         f = TTFont(sys.argv[1])\n\
         cmap = f.getBestCmap()\n\
         texto = sys.argv[2]\n\
         faltando = [c for c in texto if ord(c) not in cmap]\n\
         print('glifos', f['maxp'].numGlyphs, 'faltando', faltando)\n\
         sys.exit(1 if faltando else 0)\n";
    let saida = Command::new("python3")
        .args(["-c", script])
        .arg(caminho)
        .arg(caracteres)
        .output()
        .ok()?;
    let texto = String::from_utf8_lossy(&saida.stdout);
    if texto.contains("glifos") {
        eprintln!("fontTools {}: {}", caminho.display(), texto.trim());
        Some(saida.status.success())
    } else {
        None // fontTools ausente: não é falha do subset
    }
}

/// PDF mínimo de uma página desenhando `texto` com a fonte dada
/// embutida em subset (código por caractere, sem moldagem).
fn pdf_com_fonte(caminho: &Path, fonte: &fonte::FonteSistema, texto: &str) {
    let (glifos, pares) = subset_fonte::pares_do_texto(texto, fonte_mapa(fonte, texto));
    let tounicode: BTreeMap<u16, String> =
        pares.iter().map(|(c, gid)| (*gid, c.to_string())).collect();
    let mut doc = lopdf::Document::with_version("1.7");
    let embutida = fonte::embutir_glifos(
        &mut doc,
        fonte,
        &glifos,
        &tounicode,
        fonte.negrito(),
        fonte.italico(),
    )
    .unwrap();
    let codigos: Vec<u8> = texto
        .chars()
        .flat_map(|c| {
            let gid = fonte.glifo(c).unwrap_or(0);
            embutida
                .mapa_glifo
                .get(&gid)
                .copied()
                .unwrap_or(0)
                .to_be_bytes()
        })
        .collect();
    let mut fontes = lopdf::Dictionary::new();
    fontes.set("F1", lopdf::Object::Reference(embutida.id));
    let mut recursos = lopdf::Dictionary::new();
    recursos.set("Font", lopdf::Object::Dictionary(fontes));
    let conteudo = lopdf::content::Content {
        operations: vec![
            lopdf::content::Operation::new("BT", vec![]),
            lopdf::content::Operation::new(
                "Tf",
                vec![
                    lopdf::Object::Name(b"F1".to_vec()),
                    lopdf::Object::Real(24.0),
                ],
            ),
            lopdf::content::Operation::new(
                "Td",
                vec![lopdf::Object::Real(56.0), lopdf::Object::Real(760.0)],
            ),
            lopdf::content::Operation::new(
                "Tj",
                vec![lopdf::Object::String(
                    codigos,
                    lopdf::StringFormat::Hexadecimal,
                )],
            ),
            lopdf::content::Operation::new("ET", vec![]),
        ],
    };
    let conteudo_id = doc.add_object(lopdf::Object::Stream(lopdf::Stream::new(
        lopdf::Dictionary::new(),
        conteudo.encode().unwrap(),
    )));
    let mut pagina = lopdf::Dictionary::new();
    pagina.set("Type", lopdf::Object::Name(b"Page".to_vec()));
    pagina.set(
        "MediaBox",
        lopdf::Object::Array(vec![
            lopdf::Object::Integer(0),
            lopdf::Object::Integer(0),
            lopdf::Object::Integer(595),
            lopdf::Object::Integer(842),
        ]),
    );
    pagina.set("Resources", lopdf::Object::Dictionary(recursos));
    pagina.set("Contents", lopdf::Object::Reference(conteudo_id));
    let pagina_id = doc.add_object(lopdf::Object::Dictionary(pagina));
    let mut paginas = lopdf::Dictionary::new();
    paginas.set("Type", lopdf::Object::Name(b"Pages".to_vec()));
    paginas.set(
        "Kids",
        lopdf::Object::Array(vec![lopdf::Object::Reference(pagina_id)]),
    );
    paginas.set("Count", lopdf::Object::Integer(1));
    let paginas_id = doc.add_object(lopdf::Object::Dictionary(paginas));
    doc.get_object_mut(pagina_id)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Parent", lopdf::Object::Reference(paginas_id));
    let mut catalogo = lopdf::Dictionary::new();
    catalogo.set("Type", lopdf::Object::Name(b"Catalog".to_vec()));
    catalogo.set("Pages", lopdf::Object::Reference(paginas_id));
    let catalogo_id = doc.add_object(lopdf::Object::Dictionary(catalogo));
    doc.trailer
        .set("Root", lopdf::Object::Reference(catalogo_id));
    doc.save(caminho).unwrap();
}

/// Mapa caractere->GID montado só do texto (a API pública da
/// fonte expõe glifo por caractere).
fn fonte_mapa(
    fonte: &fonte::FonteSistema,
    texto: &str,
) -> &'static std::collections::HashMap<char, u16> {
    // Vazamento proposital e pequeno, só no teste: pares_do_texto
    // pede o mapa inteiro da fonte, que é interno.
    let mapa: std::collections::HashMap<char, u16> = texto
        .chars()
        .filter_map(|c| fonte.glifo(c).map(|gid| (c, gid)))
        .collect();
    Box::leak(Box::new(mapa))
}

#[test]
fn subset_ttf_bem_menor_e_valido() {
    let Some((caminho, indice)) = fc_match("Liberation Sans:style=Regular") else {
        eprintln!("sem fontconfig/Liberation: pulando");
        return;
    };
    let bytes = std::fs::read(&caminho).unwrap();
    let nome = caminho.file_stem().unwrap().to_string_lossy().to_string();
    let fonte = fonte::ler_fonte(bytes.clone(), nome.clone(), indice).unwrap();
    if fonte.tipo() != TipoFonte::Glyf {
        eprintln!("Liberation não é TTF aqui ({:?}): pulando", fonte.tipo());
        return;
    }
    let texto = "Olá coração açúcar informações serviço ação 123";
    let (glifos, pares) = subset_fonte::pares_do_texto(texto, fonte_mapa(&fonte, texto));
    let subset = subset_fonte::subset_por_glifos(
        &bytes,
        indice,
        &glifos,
        &pares,
        &nome,
        fonte.negrito(),
        fonte.italico(),
    )
    .unwrap();
    eprintln!(
        "subset TTF: {} KB -> {} KB ({} glifos)",
        bytes.len() / 1024,
        subset.bytes.len() / 1024,
        subset.ordem.len()
    );
    assert!(
        subset.bytes.len() * 4 < bytes.len(),
        "subset {} bytes vs inteira {}",
        subset.bytes.len(),
        bytes.len()
    );
    assert!(subset_fonte::verificar_checksum_sfnt(&subset.bytes));
    // Reparseia: cmap do subset cobre o texto com GIDs novos.
    let reparsada = fonte::ler_fonte(subset.bytes.clone(), nome.clone(), 0).unwrap();
    for c in texto.chars().filter(|c| !c.is_whitespace()) {
        assert!(reparsada.glifo(c).is_some(), "subset sem glifo pra {c}");
    }
    let arquivo = pasta("subset-ttf").join("subset.ttf");
    std::fs::write(&arquivo, &subset.bytes).unwrap();
    if let Some(ok) = fonttools_confere(&arquivo, texto) {
        assert!(ok, "fontTools rejeitou o subset TTF");
    }
    // Embutida no documento: subset sinalizado e pequeno.
    let mut doc = lopdf::Document::with_version("1.7");
    let (_, pronta, info) =
        fonte::embutir_sistema_detalhado(&mut doc, Familia::SemSerifa, false, false, texto)
            .unwrap();
    eprintln!(
        "embutida: subset={} {} KB de {} KB ({})",
        info.subset,
        info.tamanho_embutido / 1024,
        info.tamanho_original / 1024,
        pronta.descricao
    );
    assert!(
        info.subset,
        "devia embutir subset: {:?}",
        info.motivo_fallback
    );
    assert!(info.tamanho_embutido * 4 < info.tamanho_original);
}

#[test]
fn subset_fallback_inteira_sinalizado() {
    let Some((caminho, indice)) = fc_match("Liberation Sans:style=Regular") else {
        return;
    };
    let bytes = std::fs::read(&caminho).unwrap();
    let glifos: BTreeSet<u16> = [65, 60000].into_iter().collect();
    assert!(
        subset_fonte::subset_por_glifos(&bytes, indice, &glifos, &[], "Teste", false, false)
            .is_err()
    );
    match subset_fonte::subset_ou_inteira(&bytes, indice, &glifos, &[], "Teste", false, false)
        .unwrap()
    {
        ResultadoSubset::Inteira {
            motivo,
            bytes: inteira,
            ..
        } => {
            assert!(!motivo.is_empty());
            assert!(subset_fonte::verificar_checksum_sfnt(&inteira));
            eprintln!("fallback inteira sinalizado: {motivo}");
        }
        ResultadoSubset::Subset(_) => panic!("glifo inválido não pode virar subset"),
    }
}

#[test]
fn cff_otf_subset_sem_trocar_de_fonte() {
    // Uma OTF/CFF do sistema (URW Nimbus aqui; senão, a que houver).
    let candidatos = [
        "/usr/share/fonts/opentype/urw-base35/NimbusSans-Regular.otf",
        "/usr/share/fonts/opentype/urw-base35/NimbusRoman-Regular.otf",
    ];
    let Some(caminho) = candidatos.iter().map(PathBuf::from).find(|p| p.exists()) else {
        eprintln!("sem OTF/CFF conhecido no sistema: pulando");
        return;
    };
    let bytes = std::fs::read(&caminho).unwrap();
    let nome = caminho.file_stem().unwrap().to_string_lossy().to_string();
    let fonte = fonte::ler_fonte(bytes.clone(), nome.clone(), 0).unwrap();
    assert_eq!(fonte.tipo(), TipoFonte::Cff);
    let texto = "Olá coração açúcar 123";
    let (glifos, pares) = subset_fonte::pares_do_texto(texto, fonte_mapa(&fonte, texto));
    let subset = subset_fonte::subset_por_glifos(
        &bytes,
        0,
        &glifos,
        &pares,
        &nome,
        fonte.negrito(),
        fonte.italico(),
    )
    .unwrap();
    eprintln!(
        "subset CFF: {} KB -> {} KB ({} glifos)",
        bytes.len() / 1024,
        subset.bytes.len() / 1024,
        subset.ordem.len()
    );
    assert!(subset.bytes.len() * 3 < bytes.len());
    // Regressão: hintmask depois de callsubr (¾) e hastes
    // declaradas dentro de sub-rotina global (Ñ) desalinhavam a
    // varredura e derrubavam o subset pra fonte inteira.
    let latino: String = (0x20..0x250).filter_map(char::from_u32).collect();
    let latino: String = latino
        .chars()
        .filter(|c| fonte.glifo(*c).is_some())
        .collect();
    let (glifos, pares) = subset_fonte::pares_do_texto(&latino, fonte_mapa(&fonte, &latino));
    let subset_latino = subset_fonte::subset_por_glifos(
        &bytes,
        0,
        &glifos,
        &pares,
        &nome,
        fonte.negrito(),
        fonte.italico(),
    )
    .expect("subset CFF latino estendido falhou");
    eprintln!(
        "subset CFF latino estendido: {} glifos -> {} KB",
        glifos.len(),
        subset_latino.bytes.len() / 1024
    );
    // Invólucro OTF valida em ferramenta de fonte e reparseia.
    let otf = subset_fonte::envolver_cff_otf(
        &bytes,
        0,
        &subset,
        &pares,
        &nome,
        fonte.negrito(),
        fonte.italico(),
    )
    .unwrap();
    assert!(subset_fonte::verificar_checksum_sfnt(&otf));
    let reparsada = fonte::ler_fonte(otf.clone(), nome.clone(), 0).unwrap();
    for c in texto.chars().filter(|c| !c.is_whitespace()) {
        assert!(reparsada.glifo(c).is_some(), "OTF subset sem glifo pra {c}");
    }
    let arquivo = pasta("subset-cff").join("subset.otf");
    std::fs::write(&arquivo, &otf).unwrap();
    if let Some(ok) = fonttools_confere(&arquivo, texto) {
        assert!(ok, "fontTools rejeitou o subset CFF");
    }
    // Embutida: CIDFontType0/FontFile3, mesma fonte, extrai e rende.
    let pdf = pasta("subset-cff").join("cff.pdf");
    pdf_com_fonte(&pdf, &fonte, texto);
    let doc = lopdf::Document::load(&pdf).unwrap();
    let tem_cid0 = doc.objects.values().any(|o| {
        o.as_dict()
            .map(|d| {
                d.get(b"Subtype")
                    .and_then(|s| s.as_name())
                    .map(|n| n == b"CIDFontType0")
                    .unwrap_or(false)
                    && d.get(b"BaseFont")
                        .and_then(|s| s.as_name())
                        .map(|n| String::from_utf8_lossy(n).contains("Nimbus"))
                        .unwrap_or(false)
            })
            .unwrap_or(false)
    });
    assert!(tem_cid0, "CFF não embutiu como CIDFontType0 da mesma fonte");
    if let Some(extraido) = pdftotext(&pdf) {
        assert!(extraido.contains(texto), "extração CFF: {extraido:?}");
    }
    if let Some(escuros) = pixels_escuros(&pdf, Retangulo::new(50.0, 50.0, 400.0, 60.0)) {
        assert!(escuros > 100, "CFF subset não rendeu (pixels {escuros})");
    }
}

#[test]
fn cjk_cff_de_colecao_subset_e_extrai() {
    let Some((caminho, indice)) = fc_match(":charset=4e2d") else {
        eprintln!("sem fonte CJK: pulando");
        return;
    };
    let bytes = std::fs::read(&caminho).unwrap();
    let nome = caminho.file_stem().unwrap().to_string_lossy().to_string();
    let Some(fonte) = fonte::ler_fonte(bytes.clone(), nome.clone(), indice) else {
        eprintln!("fonte CJK sem contorno embutível: pulando");
        return;
    };
    let texto = "中文日本語";
    if !texto.chars().all(|c| fonte.glifo(c).is_some()) {
        eprintln!("fonte CJK não cobre o texto de teste: pulando");
        return;
    }
    let (glifos, pares) = subset_fonte::pares_do_texto(texto, fonte_mapa(&fonte, texto));
    let subset = subset_fonte::subset_por_glifos(
        &bytes,
        indice,
        &glifos,
        &pares,
        &nome,
        fonte.negrito(),
        fonte.italico(),
    )
    .unwrap();
    eprintln!(
        "subset CJK ({:?}, arquivo {} KB): {} KB, {} glifos",
        fonte.tipo(),
        bytes.len() / 1024,
        subset.bytes.len() / 1024,
        subset.ordem.len()
    );
    assert!(
        subset.bytes.len() < 128 * 1024,
        "subset CJK grande demais: {} bytes",
        subset.bytes.len()
    );
    if subset.tipo == TipoFonte::Cff {
        let otf = subset_fonte::envolver_cff_otf(
            &bytes,
            indice,
            &subset,
            &pares,
            &nome,
            fonte.negrito(),
            fonte.italico(),
        )
        .unwrap();
        let arquivo = pasta("subset-cjk").join("subset.otf");
        std::fs::write(&arquivo, &otf).unwrap();
        if let Some(ok) = fonttools_confere(&arquivo, texto) {
            assert!(ok, "fontTools rejeitou o subset CJK");
        }
    }
    let pdf = pasta("subset-cjk").join("cjk.pdf");
    pdf_com_fonte(&pdf, &fonte, texto);
    if let Some(extraido) = pdftotext(&pdf) {
        assert!(extraido.contains(texto), "extração CJK: {extraido:?}");
    }
    if let Some(escuros) = pixels_escuros(&pdf, Retangulo::new(50.0, 50.0, 300.0, 60.0)) {
        assert!(escuros > 100, "CJK subset não rendeu (pixels {escuros})");
    }
}

#[test]
fn cjk_muitos_caracteres_subset_nao_cai_pra_inteira() {
    // Regressão: hintmask dentro de sub-rotina global depende das
    // hastes declaradas no glifo; sem contexto a varredura
    // desalinhava e o subset de 300 ideogramas caía pra face
    // inteira (15 MB). Tem que subsetar pequeno.
    let Some((caminho, indice)) = fc_match(":charset=4e2d") else {
        eprintln!("sem fonte CJK: pulando");
        return;
    };
    let bytes = std::fs::read(&caminho).unwrap();
    let nome = caminho.file_stem().unwrap().to_string_lossy().to_string();
    let Some(fonte) = fonte::ler_fonte(bytes.clone(), nome.clone(), indice) else {
        eprintln!("fonte CJK sem contorno embutível: pulando");
        return;
    };
    let mut texto: String = (0x4E00..0x4E00 + 300).filter_map(char::from_u32).collect();
    texto.push_str("あいうえおアイウエオ한글테스트");
    let texto: String = texto
        .chars()
        .filter(|c| fonte.glifo(*c).is_some())
        .collect();
    assert!(
        texto.chars().count() > 200,
        "fonte CJK cobre pouco: pulando"
    );
    let (glifos, pares) = subset_fonte::pares_do_texto(&texto, fonte_mapa(&fonte, &texto));
    let resultado = subset_fonte::subset_ou_inteira(
        &bytes,
        indice,
        &glifos,
        &pares,
        &nome,
        fonte.negrito(),
        fonte.italico(),
    )
    .unwrap();
    eprintln!(
        "subset CJK 300+: subset={} {} KB de {} KB",
        resultado.eh_subset(),
        resultado.bytes().len() / 1024,
        bytes.len() / 1024
    );
    assert!(resultado.eh_subset(), "CJK 300 caiu pra fonte inteira");
    assert!(resultado.bytes().len() < 256 * 1024);
}

#[test]
fn moldagem_arabe_hebraico_ordem_visual() {
    // Árabe moldado: formas contextuais, não glifos isolados do cmap.
    let runs =
        texto_mundial::moldar_texto("abc العربية def", Familia::SemSerifa, false, false).unwrap();
    eprintln!("runs abc+árabe+def: {runs:#?}");
    let arabe = runs.iter().find(|r| r.rtl).expect("run RTL do árabe");
    assert!(arabe.texto.contains("العربية"));
    // Clusters do run RTL saem em ordem visual (invertidos).
    let clusters: String = arabe.glifos.iter().map(|(_, c, _)| c.as_str()).collect();
    assert_ne!(clusters, "العربية", "clusters RTL deviam vir invertidos");
    assert!(arabe.glifos.iter().all(|(gid, _, _)| *gid != 0));
    // Pelo menos um glifo moldado difere do glifo isolado do cmap
    // (forma inicial/medial/final de verdade).
    let fonte_arabe = texto_mundial::fonte_para_char('ع', Familia::SemSerifa, false, false)
        .expect("fonte com árabe");
    let isolados: Vec<u16> = "العربية"
        .chars()
        .filter_map(|c| fonte_arabe.glifo(c))
        .collect();
    assert!(
        arabe
            .glifos
            .iter()
            .any(|(gid, _, _)| !isolados.contains(gid)),
        "árabe saiu com glifos isolados: {:?} vs {isolados:?}",
        arabe.glifos
    );
    // Parágrafo RTL: o latim lógico-depois aparece à esquerda.
    let runs =
        texto_mundial::moldar_texto("العربية abc", Familia::SemSerifa, false, false).unwrap();
    eprintln!("runs árabe+abc: {runs:#?}");
    let primeiro_latim = runs.iter().position(|r| r.texto.contains("abc")).unwrap();
    let primeiro_arabe = runs.iter().position(|r| r.rtl).unwrap();
    assert!(
        primeiro_latim < primeiro_arabe,
        "ordem visual RTL errada: {runs:?}"
    );
    // Hebraico idem.
    let runs =
        texto_mundial::moldar_texto("abc עברית def", Familia::SemSerifa, false, false).unwrap();
    let hebraico = runs.iter().find(|r| r.rtl).expect("run RTL do hebraico");
    assert!(hebraico.glifos.iter().all(|(gid, _, _)| *gid != 0));
    // Emoji e CJK resolvem fonte com glifo de verdade.
    for c in ['😀', '中', '文'] {
        let fonte = texto_mundial::fonte_para_char(c, Familia::SemSerifa, false, false)
            .unwrap_or_else(|| panic!("sem fonte pra {c}"));
        assert!(
            fonte.glifo(c).is_some(),
            "fonte {} sem glifo pra {c}",
            fonte.nome
        );
        eprintln!("{c} -> {} ({:?})", fonte.nome, fonte.tipo());
    }
    assert!(texto_mundial::precisa_shaping("العربية"));
    assert!(texto_mundial::precisa_shaping("e\u{301}")); // marca combinante
    assert!(!texto_mundial::precisa_shaping("Olá coração"));
}

#[test]
fn campo_texto_mundial_sem_interrogacao() {
    let pasta = pasta("campo-mundial");
    let original = pasta.join("ficha.pdf");
    let copia = pasta.join("ficha-copia.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let texto = "Olá 😀 中文 العربية עברית";
    let mut estado = Estado::default();
    estado.campos.push(Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: "Mundial".into(),
        area: Retangulo::new(56.0, 200.0, 483.0, 28.0),
        texto: texto.into(),
        texto_original: String::new(),
        formato: Formatacao {
            tamanho: 16.0,
            ..Formatacao::default()
        },
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    });
    let relatorio = pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    eprintln!("fontes do campo mundial: {:?}", relatorio.fontes);
    assert!(
        relatorio.fontes.iter().any(|f| f.starts_with("sistema|")),
        "fontes: {:?}",
        relatorio.fontes
    );
    if let Some(extraido) = pdftotext(&copia) {
        eprintln!("extraído:\n{extraido}");
        assert!(!extraido.contains('?'), "extração com '?': {extraido:?}");
        // Modo simples do poppler devolve a ordem visual (com
        // controles bidi); o ActualText guarda a ordem lógica,
        // que o modo -tsv expõe inteira.
        for pedaco in ["Olá", "😀", "中文"] {
            assert!(
                extraido.contains(pedaco),
                "extração sem {pedaco}: {extraido:?}"
            );
        }
        if let Ok(saida) = Command::new("pdftotext")
            .args(["-tsv".as_ref(), copia.as_os_str(), "-".as_ref()])
            .output()
        {
            let tsv = String::from_utf8_lossy(&saida.stdout);
            assert!(
                tsv.contains(texto),
                "ActualText sem o texto na ordem lógica: {tsv:?}"
            );
        }
    }
    if let Some(escuros) = pixels_escuros(&copia, Retangulo::new(50.0, 195.0, 490.0, 40.0)) {
        eprintln!("pixels escuros do campo mundial: {escuros}");
        assert!(escuros > 200, "campo mundial não rendeu (pixels {escuros})");
    }
    // Cópia enxuta: subsets, não fontes inteiras de MBs.
    let tamanho = std::fs::metadata(&copia).unwrap().len();
    eprintln!("cópia mundial: {} KB", tamanho / 1024);
    assert!(tamanho < 512 * 1024, "cópia inchou: {tamanho} bytes");
}

#[test]
fn bloco_acentos_subset_extraivel() {
    let pasta = pasta("bloco-acentos");
    let original = pasta.join("ficha.pdf");
    let copia = pasta.join("ficha-copia.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let mut formato = Formatacao {
        tamanho: 12.0,
        cor: Cor::PRETO,
        ..Formatacao::default()
    };
    formato.familia = Familia::ComSerifa;
    let mut estado = Estado::default();
    estado.blocos.push(Bloco {
        pagina: 0,
        pagina_original: 0,
        area: Retangulo::new(56.0, 398.0, 483.0, 48.0),
        texto_original: "Declaro que as informações prestadas nesta ficha são verdadeiras".into(),
        texto: "Declaro, com coração e açúcar, que as informações são verdadeiras.".into(),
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
    });
    let relatorio = pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    eprintln!("fontes do bloco: {:?}", relatorio.fontes);
    // Descrição sistema|nome|kb com kb de subset (não ~370 KB).
    for descricao in &relatorio.fontes {
        if let Some(kb) = descricao
            .strip_prefix("sistema|")
            .and_then(|resto| resto.rsplit('|').next())
            .and_then(|kb| kb.parse::<usize>().ok())
        {
            assert!(kb < 64, "fonte embutida grande demais: {descricao}");
        }
    }
    if let Some(extraido) = pdftotext(&copia) {
        assert!(
            extraido.contains("coração") && extraido.contains("açúcar"),
            "extração do bloco: {extraido:?}"
        );
    }
}

/// Pixels bem coloridos (saturados) numa área da página 1.
fn pixels_coloridos(caminho: &Path, area: Retangulo) -> Option<usize> {
    let prefixo = caminho.with_extension("cor");
    let status = Command::new("pdftoppm")
        .args([
            "-r".as_ref(),
            "72".as_ref(),
            "-f".as_ref(),
            "1".as_ref(),
            "-l".as_ref(),
            "1".as_ref(),
            caminho.as_os_str(),
            prefixo.as_os_str(),
        ])
        .status()
        .ok()?;
    if !status.success() {
        return None;
    }
    let ppm = std::fs::read(format!("{}-1.ppm", prefixo.display())).ok()?;
    // Cabeçalho P6: magic, largura, altura, maxval.
    let mut pos = 0usize;
    let mut campos: Vec<usize> = Vec::new();
    while campos.len() < 3 {
        while pos < ppm.len() && ppm[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if ppm.get(pos) == Some(&b'#') {
            while pos < ppm.len() && ppm[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }
        if campos.is_empty() && ppm.get(pos..pos + 2) == Some(b"P6".as_slice()) {
            pos += 2;
            continue;
        }
        let inicio = pos;
        while pos < ppm.len() && ppm[pos].is_ascii_digit() {
            pos += 1;
        }
        campos.push(std::str::from_utf8(&ppm[inicio..pos]).ok()?.parse().ok()?);
    }
    pos += 1;
    let (largura, altura) = (campos[0], campos[1]);
    let pixels = ppm.get(pos..pos + largura * altura * 3)?;
    let (x0, y0) = (area.x.max(0.0) as usize, area.y.max(0.0) as usize);
    let (x1, y1) = (
        ((area.x + area.largura) as usize).min(largura),
        ((area.y + area.altura) as usize).min(altura),
    );
    let mut coloridos = 0;
    for y in y0..y1.min(altura) {
        for x in x0..x1 {
            let i = (y * largura + x) * 3;
            let (r, g, b) = (pixels[i] as i32, pixels[i + 1] as i32, pixels[i + 2] as i32);
            if r.max(g).max(b) - r.min(g).min(b) > 60 {
                coloridos += 1;
            }
        }
    }
    Some(coloridos)
}

#[test]
fn campo_emoji_sequencias_coloridas() {
    let pasta = pasta("emoji-sequencias");
    let original = pasta.join("ficha.pdf");
    let copia = pasta.join("ficha-copia.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    // Família (ZWJ), bandeira (indicadores regionais), tom de
    // pele, keycap e coração com VS16: nenhum sai "?" nem caixa.
    let texto = "👨‍👩‍👧 🇧🇷 👍🏽 1️⃣ ❤️";
    let mut estado = Estado::default();
    estado.campos.push(Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: "Emoji".into(),
        area: Retangulo::new(56.0, 200.0, 483.0, 32.0),
        texto: texto.into(),
        texto_original: String::new(),
        formato: Formatacao {
            tamanho: 20.0,
            ..Formatacao::default()
        },
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    });
    let relatorio = pdf_copia::salvar_copia(&original, &copia, &estado).unwrap();
    eprintln!("fontes do emoji: {:?}", relatorio.fontes);
    if let Some(extraido) = pdftotext(&copia) {
        assert!(!extraido.contains('?'), "extração com '?': {extraido:?}");
    }
    if let Ok(saida) = Command::new("pdftotext")
        .args(["-tsv".as_ref(), copia.as_os_str(), "-".as_ref()])
        .output()
    {
        let tsv = String::from_utf8_lossy(&saida.stdout);
        assert!(
            tsv.contains(texto),
            "ActualText sem as sequências de emoji: {tsv:?}"
        );
    }
    if let Some(coloridos) = pixels_coloridos(&copia, Retangulo::new(50.0, 195.0, 490.0, 44.0)) {
        eprintln!("pixels coloridos do emoji: {coloridos}");
        assert!(coloridos > 100, "emoji não rendeu colorido ({coloridos})");
    }
}
