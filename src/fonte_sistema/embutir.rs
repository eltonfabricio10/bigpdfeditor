//! Parte de `fonte_sistema.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

/// O que aconteceu ao embutir: subset ou inteira sinalizada.
#[derive(Clone, Debug)]
pub struct InfoEmbutida {
    pub subset: bool,
    /// Motivo do fallback pra inteira, se foi o caso.
    pub motivo_fallback: Option<String>,
    /// Bytes do arquivo de fonte embutido (antes de comprimir).
    pub tamanho_embutido: usize,
    /// Bytes da face original completa.
    pub tamanho_original: usize,
}

/// Fonte embutida no documento, pronta pra referenciar.
pub struct Embutida {
    pub id: ObjectId,
    /// GID original -> código do PDF (CID).
    pub mapa_glifo: HashMap<u16, u16>,
    /// `sistema|nome|kb` (kb do que foi embutido).
    pub descricao: String,
    pub info: InfoEmbutida,
}

/// Igual, com o peso real no sufixo (`-ExtraBold`, `-Black`,
/// `-SemiBold`...): gravar só `-Bold` fazia o bloco
/// ExtraBold reabrir com peso 700 e a letra nova perder o
/// peso do resto. Nome gravado é o reconhecido ao reabrir.
pub(super) fn nome_base_pdf_peso(
    nome: &str,
    subset: bool,
    negrito: bool,
    italico: bool,
    peso: Option<u16>,
) -> String {
    let mut limpo: String = nome
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    loop {
        let mut tirou = false;
        for estilo in [
            "ExtraBoldItalic",
            "SemiBoldItalic",
            "BoldItalic",
            "BoldOblique",
            "ExtraBold",
            "SemiBold",
            "DemiBold",
            "UltraBold",
            "ExtraLight",
            "Italic",
            "Oblique",
            "Regular",
            "Medium",
            "Black",
            "Heavy",
            "Light",
            "Thin",
            "Bold",
        ] {
            let sufixo = format!("-{estilo}");
            if limpo.len() > sufixo.len() && limpo.ends_with(&sufixo) {
                limpo.truncate(limpo.len() - sufixo.len());
                tirou = true;
            }
        }
        if !tirou {
            break;
        }
    }
    let limpo = if limpo.is_empty() {
        "FonteSistema".to_string()
    } else {
        limpo
    };
    let peso_efetivo = peso.unwrap_or(if negrito { 700 } else { 400 });
    let base_sufixo = match peso_efetivo {
        850..=1000 => "Black",
        750..=849 => "ExtraBold",
        650..=749 => "Bold",
        550..=649 => "SemiBold",
        450..=549 => "Medium",
        0..=250 => "ExtraLight",
        251..=350 => "Light",
        _ => "",
    };
    let sufixo = match (base_sufixo.is_empty(), italico) {
        (true, true) => "-Italic".to_string(),
        (true, false) => String::new(),
        (false, true) => format!("-{base_sufixo}Italic"),
        (false, false) => format!("-{base_sufixo}"),
    };
    if subset {
        // Etiqueta de subset: 6 maiúsculas + '+' (spec do PDF).
        format!("BIGPDF+{limpo}{sufixo}")
    } else {
        format!("{limpo}{sufixo}")
    }
    // (sufixo já montado acima)
}

/// Embute `fonte` com só os `glifos` usados (subset; inteira
/// sinalizada se o subset falhar). `tounicode`: GID original ->
/// texto Unicode daquele glifo (cluster, no texto moldado).
/// `negrito`/`italico` são o estilo da face embutida: vão pro
/// nome no PDF e pra tabela `name` do subset, pra cópia
/// reabrir reconhecendo a fonte escolhida.
pub fn embutir_glifos(
    doc: &mut Document,
    fonte: &FonteSistema,
    glifos: &BTreeSet<u16>,
    tounicode: &BTreeMap<u16, String>,
    negrito: bool,
    italico: bool,
) -> Option<Embutida> {
    embutir_glifos_nomeada(doc, fonte, glifos, tounicode, negrito, italico, None, None)
}

/// Igual, gravando `nome_gravado`/`peso_gravado` no PDF em
/// vez do nome da equivalente: letra nova fora do subset
/// sai na equivalente mas com o nome/peso do original, e ao
/// reabrir o bloco continua um só (não pica por fonte) com
/// o peso reconhecido de antes.
#[allow(clippy::too_many_arguments)]
pub fn embutir_glifos_nomeada(
    doc: &mut Document,
    fonte: &FonteSistema,
    glifos: &BTreeSet<u16>,
    tounicode: &BTreeMap<u16, String>,
    negrito: bool,
    italico: bool,
    nome_gravado: Option<&str>,
    peso_gravado: Option<u16>,
) -> Option<Embutida> {
    let mut glifos = glifos.clone();
    glifos.insert(0);
    let pares_cmap: Vec<(char, u16)> = fonte
        .mapa()
        .iter()
        .filter(|(_, gid)| glifos.contains(gid))
        .map(|(c, gid)| (*c, *gid))
        .collect();
    // Permissão da fonte (OS/2 fsType): restrita não embute;
    // "sem subset" embute inteira, sinalizado.
    if fonte.tipo() == TipoFonte::BitmapCor {
        return None; // emoji colorido embute como Type3 (texto_mundial)
    }
    let fs_type = fonte.fs_type().unwrap_or(0);
    if fonte.restrita() {
        return None;
    }
    let resultado = if fs_type & 0x0100 != 0 {
        subset_fonte::inteira_sinalizada(
            fonte.bytes(),
            fonte.indice(),
            "fonte não permite subset (OS/2 fsType)",
        )
    } else {
        subset_fonte::subset_ou_inteira(
            fonte.bytes(),
            fonte.indice(),
            &glifos,
            &pares_cmap,
            nome_gravado.unwrap_or(&fonte.nome),
            negrito,
            italico,
        )
    }
    .ok()?;
    let (mapa_glifo, info) = match &resultado {
        ResultadoSubset::Subset(subset) => (
            subset.mapa_glifo.clone(),
            InfoEmbutida {
                subset: true,
                motivo_fallback: None,
                tamanho_embutido: subset.bytes.len(),
                tamanho_original: subset.tamanho_original,
            },
        ),
        ResultadoSubset::Inteira {
            bytes,
            motivo,
            tamanho_original,
            ..
        } => {
            // Inteira: código = GID, salvo CFF CID-keyed, onde o
            // código é o CID do charset. Sem saber o mapa, não
            // embute errado: devolve None pro chamador trocar.
            let mapa = subset_fonte::mapa_inteira(fonte.bytes(), fonte.indice())?;
            let mapa = if mapa.is_empty() {
                glifos.iter().map(|gid| (*gid, *gid)).collect()
            } else {
                mapa
            };
            (
                mapa,
                InfoEmbutida {
                    subset: false,
                    motivo_fallback: Some(motivo.clone()),
                    tamanho_embutido: bytes.len(),
                    tamanho_original: *tamanho_original,
                },
            )
        }
    };
    let tipo = resultado.tipo();
    let bytes_embutidos = resultado.bytes().to_vec();
    let nome_base = nome_base_pdf_peso(
        nome_gravado.unwrap_or(&fonte.nome),
        info.subset,
        negrito,
        italico,
        peso_gravado.or(Some(fonte.peso())),
    );
    let escala = 1000.0 / fonte.unidades_em;

    // Arquivo da fonte (subset ou inteira, comprimido).
    let mut arquivo = Stream::new(Dictionary::new(), bytes_embutidos.clone());
    match tipo {
        TipoFonte::Glyf => {
            arquivo
                .dict
                .set("Length1", Object::Integer(bytes_embutidos.len() as i64));
        }
        TipoFonte::Cff => {
            arquivo
                .dict
                .set("Subtype", Object::Name(b"CIDFontType0C".to_vec()));
        }
        TipoFonte::BitmapCor => return None,
    }
    let _ = arquivo.compress();
    let arquivo_id = doc.add_object(Object::Stream(arquivo));

    let mut descritor = Dictionary::new();
    descritor.set("Type", Object::Name(b"FontDescriptor".to_vec()));
    descritor.set("FontName", Object::Name(nome_base.as_bytes().to_vec()));
    // 4 = simbólica (CID Identity); 64 = itálica.
    descritor.set("Flags", Object::Integer(if italico { 4 | 64 } else { 4 }));
    descritor.set(
        "FontBBox",
        Object::Array(
            fonte
                .caixa
                .iter()
                .map(|v| Object::Real(*v as f64 * escala))
                .collect(),
        ),
    );
    descritor.set(
        "ItalicAngle",
        Object::Integer(if italico { -12 } else { 0 }),
    );
    descritor.set("Ascent", Object::Real(fonte.ascendente as f64 * escala));
    descritor.set("Descent", Object::Real(fonte.descendente as f64 * escala));
    descritor.set("StemV", Object::Integer(80));
    // Peso declarado: sem ele o PDFium relê a cópia como 400
    // mesmo com `-Bold` no nome e OS/2 em 700 no subset.
    descritor.set(
        "FontWeight",
        Object::Integer(i64::from(peso_gravado.unwrap_or_else(|| fonte.peso()))),
    );
    if fonte.altura_x() > 0.0 {
        descritor.set("XHeight", Object::Real(fonte.altura_x() * 1000.0));
    }
    if fonte.altura_caixa() > 0.0 {
        descritor.set("CapHeight", Object::Real(fonte.altura_caixa() * 1000.0));
    }
    descritor.set(
        match tipo {
            TipoFonte::Glyf => "FontFile2",
            TipoFonte::Cff => "FontFile3",
            TipoFonte::BitmapCor => return None,
        },
        Object::Reference(arquivo_id),
    );
    let descritor_id = doc.add_object(Object::Dictionary(descritor));

    // Larguras dos glifos usados, pelo código do PDF.
    let mut larguras_w: Vec<Object> = Vec::new();
    let mut codigos_ordenados: Vec<(u16, u16)> = glifos
        .iter()
        .filter_map(|gid| mapa_glifo.get(gid).map(|codigo| (*codigo, *gid)))
        .collect();
    codigos_ordenados.sort();
    codigos_ordenados.dedup();
    for (codigo, gid) in &codigos_ordenados {
        larguras_w.push(Object::Integer(*codigo as i64));
        larguras_w.push(Object::Array(vec![Object::Real(
            fonte.largura_glifo(*gid) * 1000.0,
        )]));
    }
    let mut cid_info = Dictionary::new();
    cid_info.set(
        "Registry",
        Object::String(b"Adobe".to_vec(), lopdf::StringFormat::Literal),
    );
    cid_info.set(
        "Ordering",
        Object::String(b"Identity".to_vec(), lopdf::StringFormat::Literal),
    );
    cid_info.set("Supplement", Object::Integer(0));

    let mut descendente = Dictionary::new();
    descendente.set("Type", Object::Name(b"Font".to_vec()));
    descendente.set(
        "Subtype",
        Object::Name(match tipo {
            TipoFonte::Glyf => b"CIDFontType2".to_vec(),
            TipoFonte::Cff => b"CIDFontType0".to_vec(),
            TipoFonte::BitmapCor => return None,
        }),
    );
    descendente.set("BaseFont", Object::Name(nome_base.as_bytes().to_vec()));
    descendente.set("CIDSystemInfo", Object::Dictionary(cid_info));
    descendente.set("FontDescriptor", Object::Reference(descritor_id));
    descendente.set("DW", Object::Integer(1000));
    descendente.set("W", Object::Array(larguras_w));
    if tipo == TipoFonte::Glyf {
        descendente.set("CIDToGIDMap", Object::Name(b"Identity".to_vec()));
    }
    let descendente_id = doc.add_object(Object::Dictionary(descendente));

    // ToUnicode: código -> texto do glifo.
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let mut entradas: Vec<String> = Vec::new();
    let mut codigos_vistos = BTreeSet::new();
    for (gid, texto) in tounicode {
        if *gid == 0 || texto.is_empty() {
            continue;
        }
        if let Some(codigo) = mapa_glifo.get(gid)
            && codigos_vistos.insert(*codigo)
        {
            let destino: String = texto.encode_utf16().map(|u| format!("{u:04X}")).collect();
            entradas.push(format!("<{codigo:04X}> <{destino}>"));
        }
    }
    entradas.sort();
    for pedaco in entradas.chunks(100) {
        cmap.push_str(&format!("{} beginbfchar\n", pedaco.len()));
        for linha in pedaco {
            cmap.push_str(linha);
            cmap.push('\n');
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    let mut fluxo_cmap = Stream::new(Dictionary::new(), cmap.into_bytes());
    let _ = fluxo_cmap.compress();
    let cmap_id = doc.add_object(Object::Stream(fluxo_cmap));

    let mut tipo0 = Dictionary::new();
    tipo0.set("Type", Object::Name(b"Font".to_vec()));
    tipo0.set("Subtype", Object::Name(b"Type0".to_vec()));
    tipo0.set("BaseFont", Object::Name(nome_base.as_bytes().to_vec()));
    tipo0.set("Encoding", Object::Name(b"Identity-H".to_vec()));
    tipo0.set(
        "DescendantFonts",
        Object::Array(vec![Object::Reference(descendente_id)]),
    );
    tipo0.set("ToUnicode", Object::Reference(cmap_id));
    let tipo0_id = doc.add_object(Object::Dictionary(tipo0));

    // O status ao salvar mostra subset x inteira: o 4º campo
    // carrega isso (antes só nome e KB — não dava pra saber).
    let descricao = format!(
        "sistema|{}|{}|{}",
        fonte.nome,
        (info.tamanho_embutido / 1024).max(1),
        if info.subset { "subset" } else { "inteira" }
    );
    Some(Embutida {
        id: tipo0_id,
        mapa_glifo,
        descricao,
        info,
    })
}

/// Embute a fonte do sistema no documento e devolve a fonte pronta.
/// `texto_usado`: caracteres que vão ser desenhados (subset,
/// ToUnicode e larguras só deles, pra cópia não inchar à toa).
pub fn embutir_sistema(
    doc: &mut Document,
    familia: Familia,
    negrito: bool,
    italico: bool,
    texto_usado: &str,
) -> Option<(ObjectId, FontePronta)> {
    embutir_sistema_detalhado(doc, familia, negrito, italico, texto_usado)
        .map(|(id, pronta, _)| (id, pronta))
}

/// Igual a `embutir_sistema`, com o detalhe subset/inteira.
pub fn embutir_sistema_detalhado(
    doc: &mut Document,
    familia: Familia,
    negrito: bool,
    italico: bool,
    texto_usado: &str,
) -> Option<(ObjectId, FontePronta, InfoEmbutida)> {
    embutir_formatacao_detalhado(doc, familia, None, negrito, italico, texto_usado)
}

/// Embute a fonte da formatação (nome escolhido ou família).
pub fn embutir_formatacao(
    doc: &mut Document,
    familia: Familia,
    nome: Option<&str>,
    negrito: bool,
    italico: bool,
    texto_usado: &str,
) -> Option<(ObjectId, FontePronta)> {
    embutir_formatacao_detalhado(doc, familia, nome, negrito, italico, texto_usado)
        .map(|(id, pronta, _)| (id, pronta))
}

/// Igual, embutindo a fonte do sistema escolhida pelo nome
/// quando há nome (seletor da lateral).
pub fn embutir_formatacao_detalhado(
    doc: &mut Document,
    familia: Familia,
    nome: Option<&str>,
    negrito: bool,
    italico: bool,
    texto_usado: &str,
) -> Option<(ObjectId, FontePronta, InfoEmbutida)> {
    let fonte = localizar_formatacao(familia, nome, negrito, italico)?;
    let (glifos, pares) = subset_fonte::pares_do_texto(texto_usado, fonte.mapa());
    // Cobre tudo que não é estrutura (quebra/tab)?
    let cobre = texto_usado
        .chars()
        .filter(|c| !matches!(c, '\n' | '\r' | '\t'))
        .all(|c| fonte.glifo(c).is_some());
    if !cobre {
        return None;
    }
    let tounicode: BTreeMap<u16, String> =
        pares.iter().map(|(c, gid)| (*gid, c.to_string())).collect();
    let embutida = embutir_glifos(doc, &fonte, &glifos, &tounicode, negrito, italico)?;
    let codigos: HashMap<char, u16> = pares
        .iter()
        .filter_map(|(c, gid)| embutida.mapa_glifo.get(gid).map(|codigo| (*c, *codigo)))
        .collect();
    let pronta = FontePronta {
        apelido: String::new(),
        codificador: Codificador::Glifos(Arc::new(fonte.com_codigos(codigos))),
        larguras: None,
        descricao: embutida.descricao.clone(),
        engrossar: 0.0,
    };
    Some((embutida.id, pronta, embutida.info))
}

/// Embute uma fonte já escolhida (semelhante/exata) só com
/// os glifos do texto, gravando nome/peso do original e
/// engrossando no desenho se ela é mais leve que o peso
/// alvo (déficit de 100+ vira contorno proporcional).
pub fn embutir_fonte_escolhida(
    doc: &mut Document,
    fonte: &FonteSistema,
    texto_usado: &str,
    nome_gravado: Option<&str>,
    peso_alvo: Option<u16>,
) -> Option<(ObjectId, FontePronta)> {
    let (glifos, pares) = subset_fonte::pares_do_texto(texto_usado, fonte.mapa());
    let cobre = texto_usado
        .chars()
        .filter(|c| !c.is_control())
        .all(|c| fonte.glifo(c).is_some());
    if !cobre {
        return None;
    }
    let tounicode: BTreeMap<u16, String> =
        pares.iter().map(|(c, gid)| (*gid, c.to_string())).collect();
    let embutida = embutir_glifos_nomeada(
        doc,
        fonte,
        &glifos,
        &tounicode,
        fonte.negrito(),
        fonte.italico(),
        nome_gravado,
        peso_alvo,
    )?;
    let codigos: HashMap<char, u16> = pares
        .iter()
        .filter_map(|(c, gid)| embutida.mapa_glifo.get(gid).map(|codigo| (*c, *codigo)))
        .collect();
    let deficit = peso_alvo
        .map(|alvo| f64::from(alvo) - f64::from(fonte.peso()))
        .unwrap_or(0.0);
    let engrossar = if deficit >= 100.0 {
        (deficit / 100.0 * 0.011).clamp(0.0, 0.035)
    } else {
        0.0
    };
    Some((
        embutida.id,
        FontePronta {
            apelido: String::new(),
            codificador: Codificador::Glifos(Arc::new(fonte.com_codigos(codigos))),
            larguras: None,
            descricao: embutida.descricao.clone(),
            engrossar,
        },
    ))
}
