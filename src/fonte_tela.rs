//! Fonte do parágrafo na tela: a mesma do documento quando der.
//!
//! Prioridade é do PDF: 1) fonte embutida no próprio PDF,
//! aproveitável (programa completo ou subset com cmap cobrindo
//! o texto) e com licença que permite, carregada
//! temporariamente só pra edição; 2) família exata instalada no
//! sistema (nome real do PDF, com peso/itálico — o banco de
//! fontes é o fontconfig do sistema, não há banco no app);
//! 3) equivalente da classe, sem fingir que é a mesma. Caractere sem glifo na
//! fonte exata/embutida cai pra equivalente só naquele
//! caractere (lista de famílias do Pango/CSS), sem trocar o
//! resto nem mudar tamanho/cor. Ao salvar, a regra da cópia não
//! muda: original quando cobre, equivalente embutida quando não.
//!
//! Licença: fonte embutida com OS/2 fsType restrito (proíbe uso
//! fora do documento) não é extraída pra tela — usa equivalente.

use crate::modelo::Familia;
use lopdf::{Document, Object};
use std::path::Path;

/// Nome real sem a etiqueta de subset (`ABCDEF+Arial` -> `Arial`).
/// Só etiqueta de verdade (6 maiúsculas + '+', repetida em cópia
/// da cópia) sai; '+' qualquer não apaga metade do nome. Escape
/// `#20` de nome PDF também decodifica: gerador que escreve
/// `Arial#20Bold` e outro que escreve `Arial-Bold` estão falando
/// da mesma fonte.
pub fn nome_limpo(base_font: &str) -> String {
    let mut nome = base_font.trim();
    loop {
        let bytes = nome.as_bytes();
        if bytes.len() > 7 && bytes[6] == b'+' && bytes[..6].iter().all(|b| b.is_ascii_uppercase())
        {
            nome = &nome[7..];
        } else {
            break;
        }
    }
    let mut saida = String::with_capacity(nome.len());
    let mut chars = nome.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '#' {
            let hex: String = chars.by_ref().take(2).collect();
            if hex.len() == 2
                && let Ok(byte) = u8::from_str_radix(&hex, 16)
                && byte.is_ascii()
            {
                saida.push(byte as char);
                continue;
            }
            saida.push('#');
            saida.push_str(&hex);
        } else {
            saida.push(c);
        }
    }
    saida.trim().to_string()
}

/// Peso/estilo: é como a fonte está, não qual ela é — quem
/// mostra negrito/itálico é a lateral. Vem grudado
/// (`ArialBold`), com hífen (`Arial-Bold`), vírgula
/// (`Arial,Bold`), espaço (`Arial Bold`), sublinhado ou número
/// (`Inter-700`), conforme o gerador do PDF; tudo isso tem que
/// reconhecer a mesma família.
const ESTILOS: &[&str] = &[
    "boldoblique",
    "bolditalic",
    "extrabold",
    "ultrabold",
    "semibold",
    "demibold",
    "extralight",
    "ultralight",
    "semilight",
    "hairline",
    "oblique",
    "italic",
    "regular",
    "medium",
    "normal",
    "roman",
    "black",
    "heavy",
    "light",
    "thin",
    "bold",
    "book",
    "demi",
];

/// Largura faz parte da família (`Roboto Condensed` não é
/// `Roboto`), mas pode vir antes ou depois do peso
/// (`RobotoCondensed-Bold`, `Roboto-BoldCondensed`,
/// `Roboto Condensed Bold`): guarda a largura, solta o peso.
const LARGURAS_NOME: &[&str] = &[
    "condensed",
    "compressed",
    "expanded",
    "extended",
    "narrow",
    "wide",
];

/// Sufixo de fundição/formato, não de família: `ArialMT`,
/// `TimesNewRomanPSMT`, `HelveticaNeueLTStd` são Arial, Times
/// New Roman e Helvetica Neue escritos por outro gerador.
const FUNDICAO: &[&str] = &["ltstd", "psmt", "std", "mt", "ps"];

fn eh_peso_numerico(token: &str) -> bool {
    token.len() == 3
        && token.bytes().all(|b| b.is_ascii_digit())
        && token
            .parse::<u32>()
            .is_ok_and(|n| (100..=900).contains(&n) && n % 100 == 0)
}

/// Tira estilo/fundição grudado no fim do token, guardando a
/// largura que aparecer no caminho. Devolve o miolo e a largura.
fn desgrudar(token: &str) -> (String, Option<String>) {
    let mut miolo = token.to_string();
    let mut largura: Option<String> = None;
    loop {
        let minusculo = miolo.to_lowercase();
        // Sobrou só estilo/largura (`BoldMT` -> `Bold`,
        // `BoldCondensed` -> `Bold` + largura): não é família.
        if ESTILOS.contains(&minusculo.as_str()) || FUNDICAO.contains(&minusculo.as_str()) {
            miolo.clear();
            break;
        }
        if let Some(nome_largura) = LARGURAS_NOME.iter().find(|l| **l == minusculo) {
            if largura.is_none() {
                let mut grafia = nome_largura.to_string();
                grafia[..1].make_ascii_uppercase();
                largura = Some(grafia);
            }
            miolo.clear();
            break;
        }
        // Peso numérico grudado (`Arial700`), sem comer número
        // que é da família (`SourceSans3`, `CMR10`).
        if miolo.len() > 3 && eh_peso_numerico(&miolo[miolo.len() - 3..]) {
            miolo.truncate(miolo.len() - 3);
            continue;
        }
        let mut tirou = false;
        for sufixo in ESTILOS.iter().chain(FUNDICAO) {
            if minusculo.len() > sufixo.len() && minusculo.ends_with(sufixo) {
                miolo.truncate(miolo.len() - sufixo.len());
                tirou = true;
                break;
            }
        }
        if tirou {
            continue;
        }
        for nome_largura in LARGURAS_NOME {
            if minusculo.len() > nome_largura.len() && minusculo.ends_with(nome_largura) {
                if largura.is_none() {
                    // Grafia canônica da largura, venha ela como vier.
                    let mut grafia = nome_largura.to_string();
                    grafia[..1].make_ascii_uppercase();
                    largura = Some(grafia);
                }
                miolo.truncate(miolo.len() - nome_largura.len());
                tirou = true;
                break;
            }
        }
        if !tirou {
            break;
        }
    }
    (miolo, largura)
}

/// Separa CamelCase (`TimesNewRoman` -> `Times New Roman`,
/// `PTSans` -> `PT Sans`, `SegoeUI` -> `Segoe UI`), sem quebrar
/// marca que é uma palavra só (`DejaVu`, `YaHei`, `SimSun`,
/// `McLaren`).
fn separar_camel(token: &str) -> Vec<String> {
    const INTEIRAS: &[&str] = &[
        "DejaVu", "YaHei", "SimSun", "SimHei", "KaiTi", "FangSong", "PingFang",
    ];
    let chars: Vec<char> = token.chars().collect();
    let mut palavras = Vec::new();
    let mut atual = String::new();
    for (i, c) in chars.iter().enumerate() {
        let quebra = i > 0
            && !atual.is_empty()
            && ((c.is_ascii_uppercase()
                && (chars[i - 1].is_ascii_lowercase()
                    || chars[i - 1].is_ascii_digit()
                    || (chars[i - 1].is_ascii_uppercase()
                        && chars.get(i + 1).is_some_and(|p| p.is_ascii_lowercase()))))
                || (c.is_ascii_digit() && chars[i - 1].is_ascii_alphabetic()));
        // Marca inteira não quebra por dentro (`DejaVu`,
        // `MicrosoftYaHei`): quebra só na fronteira dela.
        let byte_i = token.char_indices().nth(i).map(|(b, _)| b).unwrap_or(0);
        let quebra = quebra
            && !INTEIRAS.iter().any(|inteira| {
                token
                    .match_indices(inteira)
                    .any(|(inicio, _)| byte_i > inicio && byte_i < inicio + inteira.len())
            })
            && !(atual == "Mc" && c.is_ascii_uppercase());
        if quebra {
            palavras.push(std::mem::take(&mut atual));
        }
        atual.push(*c);
    }
    if !atual.is_empty() {
        palavras.push(atual);
    }
    palavras
}

/// Grafia canônica das famílias mais comuns: o mesmo nome em
/// caixa alta, grudado ou com apelido de gerador (`Times-Roman`,
/// `Courier`) reconhece igual nos dois arquivos. Clone métrico
/// com nome próprio (Arial x Liberation Sans, Calibri x Carlito)
/// continua distinto — são fontes diferentes, só medem igual.
fn canonica(nome: &str) -> Option<&'static str> {
    Some(match normalizar(nome).as_str() {
        "arial" => "Arial",
        "calibri" => "Calibri",
        "cambria" => "Cambria",
        "carlito" => "Carlito",
        "caladea" => "Caladea",
        "comicsans" | "comicsansms" => "Comic Sans MS",
        "courier" | "couriernew" => "Courier New",
        "dejavu" => "DejaVu",
        "dejavusans" => "DejaVu Sans",
        "dejavusanscondensed" => "DejaVu Sans Condensed",
        "dejavusansmono" => "DejaVu Sans Mono",
        "dejavuserif" => "DejaVu Serif",
        "dejavuserifcondensed" => "DejaVu Serif Condensed",
        "garamond" => "Garamond",
        "georgia" => "Georgia",
        "helvetica" => "Helvetica",
        "helveticaneue" => "Helvetica Neue",
        "lato" => "Lato",
        "liberationmono" => "Liberation Mono",
        "liberationsans" => "Liberation Sans",
        "liberationsansnarrow" => "Liberation Sans Narrow",
        "liberationserif" => "Liberation Serif",
        "microsoftyahei" => "Microsoft YaHei",
        "montserrat" => "Montserrat",
        "msgothic" => "MS Gothic",
        "mspgothic" => "MS PGothic",
        "notosans" => "Noto Sans",
        "notoserif" => "Noto Serif",
        "opensans" => "Open Sans",
        "roboto" => "Roboto",
        "robotocondensed" => "Roboto Condensed",
        "segoeui" => "Segoe UI",
        "simsun" => "SimSun",
        "simhei" => "SimHei",
        "tahoma" => "Tahoma",
        "times" | "timesnew" | "timesnewroman" | "timesroman" => "Times New Roman",
        "trebuchet" | "trebuchetms" => "Trebuchet MS",
        "verdana" => "Verdana",
        _ => return None,
    })
}

/// Nome humano da fonte do documento, pra lateral e seletor:
/// sem etiqueta de subset, sem peso/estilo (grudado, com hífen,
/// vírgula, espaço ou número), sem sufixo de fundição e com os
/// espaços que o nome grudado esconde. Dois arquivos escritos
/// com a mesma fonte por geradores diferentes têm que mostrar
/// o mesmo nome aqui — mostrar o nome cru fazia parecer duas
/// fontes onde só há uma.
pub fn nome_exibicao(base_font: &str) -> String {
    let nome = nome_limpo(base_font);
    let mut palavras: Vec<String> = Vec::new();
    let mut largura: Option<String> = None;
    for token in nome
        .split(|c: char| c.is_whitespace() || matches!(c, '-' | ',' | '_' | ';' | ':' | '+' | '.'))
    {
        if token.is_empty() {
            continue;
        }
        let minusculo = token.to_lowercase();
        if ESTILOS.contains(&minusculo.as_str())
            || FUNDICAO.contains(&minusculo.as_str())
            || eh_peso_numerico(token)
        {
            continue;
        }
        if let Some(nome_largura) = LARGURAS_NOME.iter().find(|l| **l == minusculo) {
            if largura.is_none() {
                let mut grafia = nome_largura.to_string();
                grafia[..1].make_ascii_uppercase();
                largura = Some(grafia);
            }
            continue;
        }
        let (miolo, largura_token) = desgrudar(token);
        if largura.is_none() {
            largura = largura_token;
        }
        if miolo.is_empty() {
            continue;
        }
        palavras.extend(separar_camel(&miolo));
    }
    if let Some(largura) = largura
        && !palavras.iter().any(|p| p.eq_ignore_ascii_case(&largura))
    {
        palavras.push(largura);
    }
    let junto = palavras.join(" ");
    if let Some(canonica) = canonica(&junto) {
        return canonica.to_string();
    }
    // Caixa toda alta ou toda baixa é grafia do gerador, não da
    // fonte (`ARIAL`, `roboto`): título, guardando sigla.
    let letras: Vec<char> = junto.chars().filter(|c| c.is_alphabetic()).collect();
    let toda_alta = !letras.is_empty() && letras.iter().all(|c| c.is_uppercase());
    let toda_baixa = !letras.is_empty() && letras.iter().all(|c| c.is_lowercase());
    if toda_alta || toda_baixa {
        const SIGLAS: &[&str] = &["MS", "UI", "PT", "EB", "IBM", "DM", "CJK", "LT"];
        return junto
            .split_whitespace()
            .map(|palavra| {
                let alta = palavra.to_uppercase();
                if SIGLAS.contains(&alta.as_str()) {
                    alta
                } else {
                    let mut chars = palavra.chars();
                    match chars.next() {
                        Some(primeira) => {
                            primeira.to_uppercase().collect::<String>()
                                + &chars.as_str().to_lowercase()
                        }
                        None => String::new(),
                    }
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
    }
    junto
}

/// É a mesma família, escritos os nomes do jeito que forem?
/// Compara pela forma canônica: `Arial-BoldMT`, `Arial Bold` e
/// `ARIAL` são a mesma; `Arial` e `Arial Narrow` não.
pub fn mesma_familia(a: &str, b: &str) -> bool {
    let (a, b) = (nome_exibicao(a), nome_exibicao(b));
    !a.is_empty() && normalizar(&a) == normalizar(&b)
}

/// Família candidata a partir do nome real: o nome humano,
/// incluindo a largura (`DejaVu Sans Condensed`), que é como
/// o fontconfig conhece a família tipográfica.
pub fn familia_candidata(base_font: &str) -> String {
    nome_exibicao(base_font)
}

/// Largura que faz parte do nome (`Condensed`, `Narrow`...):
/// no fontconfig ela às vezes é família, às vezes é estilo
/// da família sem largura (`DejaVu Sans` + estilo Condensed).
const LARGURAS: &[&str] = &[
    "Condensed",
    "Compressed",
    "Expanded",
    "Extended",
    "Narrow",
    "Wide",
];

/// Candidatas pra procurar no sistema: (família, largura).
/// Primeiro o nome inteiro; depois a família sem a largura,
/// com a largura indo pro estilo.
pub fn candidatas_sistema(base_font: &str) -> Vec<(String, Option<&'static str>)> {
    let candidata = familia_candidata(base_font);
    let mut saida = vec![(candidata.clone(), None)];
    if let Some((sem_largura, ultima)) = candidata.rsplit_once(' ')
        && let Some(&largura) = LARGURAS.iter().find(|l| **l == ultima)
        && !sem_largura.is_empty()
    {
        saida.push((sem_largura.to_string(), Some(largura)));
    }
    saida
}

/// Da lista de famílias que o fontconfig devolve pra uma
/// fonte (`DejaVu Sans,DejaVu Sans Condensed`), a que
/// corresponde ao nome do documento — a mais específica,
/// não a primeira. Pegar a primeira perdia o Condensed e o
/// editor redesenhava na largura normal: fonte "quebrada".
pub fn familia_preferida(lista: &str, base_font: &str) -> Option<String> {
    let entradas: Vec<&str> = lista
        .split(',')
        .map(|f| f.trim())
        .filter(|f| !f.is_empty())
        .collect();
    let candidata = normalizar(&familia_candidata(base_font));
    if let Some(exata) = entradas.iter().find(|f| normalizar(f) == candidata) {
        return Some(exata.to_string());
    }
    entradas
        .iter()
        .max_by_key(|f| f.chars().count())
        .map(|f| f.to_string())
}

fn normalizar(nome: &str) -> String {
    nome.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// A família que o fontconfig devolveu é a exata pedida?
/// (fc-match sempre devolve alguma; só vale se for a mesma.)
pub fn familia_exata(pedida: &str, devolvida: &str) -> bool {
    let pedida = normalizar(pedida);
    !pedida.is_empty() && devolvida.split(',').any(|f| normalizar(f.trim()) == pedida)
}

/// Família exata instalada no sistema, se houver (fontconfig).
/// Devolve o nome da família como o sistema a chama.
pub fn sistema_exata(base_font: &str, negrito: bool, italico: bool) -> Option<String> {
    // Estilo do fontconfig varia por família (Italic x
    // Oblique); tenta os dois nomes do mesmo estilo.
    let estilos: &[&str] = match (negrito, italico) {
        (true, true) => &["Bold Italic", "Bold Oblique"],
        (true, false) => &["Bold"],
        (false, true) => &["Italic", "Oblique"],
        (false, false) => &["Regular", "Book"],
    };
    for (candidata, largura) in candidatas_sistema(base_font) {
        if candidata.is_empty() {
            continue;
        }
        for estilo in estilos {
            let estilo = match largura {
                Some(largura) if *estilo == "Regular" || *estilo == "Book" => largura.to_string(),
                Some(largura) => format!("{largura} {estilo}"),
                None => estilo.to_string(),
            };
            let Ok(saida) = std::process::Command::new("fc-match")
                .args([
                    "-f",
                    "%{family}\t%{style}",
                    &format!("{candidata}:style={estilo}"),
                ])
                .output()
            else {
                continue;
            };
            let texto = String::from_utf8_lossy(&saida.stdout);
            let mut partes = texto.trim().split('\t');
            let familia = partes.next().unwrap_or("").trim().to_string();
            let estilo_devolvido = partes.next().unwrap_or("");
            // fc-match sempre devolve alguma fonte, mesmo sem
            // a largura/peso pedidos: só vale se o estilo que
            // voltou é o que foi pedido (senão a "exata" é a
            // largura normal disfarçada).
            let estilo_ok = largura.is_none_or(|l| estilo_devolvido.contains(l))
                && (!negrito || estilo_devolvido.contains("Bold"))
                && (!italico
                    || estilo_devolvido.contains("Italic")
                    || estilo_devolvido.contains("Oblique"));
            if estilo_ok && familia_exata(&candidata, &familia) {
                // Achou pela família sem largura: quem vale é o
                // nome inteiro, com a largura — é a família
                // tipográfica que o fontconfig lista pra ela.
                return Some(match largura {
                    Some(_) => familia_candidata(base_font),
                    None => {
                        familia_preferida(&familia, base_font).unwrap_or_else(|| candidata.clone())
                    }
                });
            }
        }
    }
    None
}

/// Hash do conteúdo da fonte embutida: identidade do registro
/// no fontconfig. Mesmo conteúdo reusa; subset diferente da
/// mesma família (Poemas: 4 subsets MamaeQueNosFaz) é outro
/// registro, outro arquivo — nunca sobrescreve o anterior,
/// que o Pango ainda aponta (apagar/sobrescrever gerava
/// `failed to create cairo scaled font ... file not found`).
pub fn hash_fonte(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Nome do arquivo temporário da fonte registrada: único por
/// processo e por conteúdo. Subset sem tabela de nomes tem a
/// família (no fontconfig/Pango) igual a este nome sem
/// extensão — por isso ele carrega o hash.
pub fn nome_temporario_fonte(pid: u32, nome: &str, hash: u64, extensao: &str) -> String {
    format!(
        "bigpdfeditor-fonte-{}-{}-{:016x}.{}",
        pid,
        nome.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>(),
        hash,
        extensao
    )
}

/// Fonte embutida extraível pra tela.
pub struct EmbutidaTela {
    pub bytes: Vec<u8>,
    /// "ttf" (FontFile2) ou "otf" (FontFile3/CIDFontType0C pode
    /// ser CFF puro, que o Pango não carrega sozinho).
    pub extensao: &'static str,
    /// Caracteres que o cmap da fonte cobre (subset: só os dela).
    pub cobertura: std::collections::HashSet<char>,
    /// A face já é negrito/itálico nos glifos (metadado dela).
    /// Pedir o estilo de novo por cima vira negrito sintético
    /// do fontconfig e a letra estreita (I) vira borrão
    /// sobreposto no editor (foto do Elton).
    pub negrito_face: bool,
    pub italico_face: bool,
}

/// Extrai o programa da fonte embutida do recurso `recurso` da
/// página `pagina` (índice original). `None` quando não há
/// fonte embutida, ela não parseia, o cmap não cobre o texto do
/// bloco ou a licença (fsType restrito) veda uso fora do PDF.
pub fn extrair_embutida(
    caminho: &Path,
    senha: Option<&str>,
    pagina: usize,
    recurso: &str,
    texto: &str,
) -> Option<EmbutidaTela> {
    let mut doc = crate::cifrado::carregar_documento(caminho).ok()?;
    if crate::cifrado::eh_cifrado(&doc) {
        crate::cifrado::descriptografar(&mut doc, senha.unwrap_or("")).ok()?;
    }
    extrair_embutida_doc(&doc, pagina, recurso, texto)
}

pub fn extrair_embutida_doc(
    doc: &Document,
    pagina: usize,
    recurso: &str,
    texto: &str,
) -> Option<EmbutidaTela> {
    let paginas = doc.get_pages();
    let pagina_id = *paginas.get(&((pagina + 1) as u32))?;
    let recursos = crate::conteudo::recursos_pagina(doc, pagina_id);
    let fontes = recursos
        .get(b"Font")
        .map(|f| crate::conteudo::dicionario(doc, f))
        .unwrap_or_default();
    let objeto = fontes.get(recurso.as_bytes()).ok()?;
    let dict = crate::conteudo::dicionario(doc, objeto);
    extrair_do_dict(doc, dict, texto)
}

/// Fonte embutida pelo nome, varrendo os dicionários do
/// documento: texto dentro de Form XObject não tem recurso
/// na página (a fonte mora nos recursos do form) e o editor
/// abria em fonte genérica mesmo com a caligrafia embutida
/// (Poemas pág. 3). Subsets da mesma família: vale o que
/// cobre o texto do bloco.
pub fn extrair_embutida_por_nome(
    caminho: &Path,
    senha: Option<&str>,
    nome: &str,
    texto: &str,
) -> Option<EmbutidaTela> {
    let mut doc = crate::cifrado::carregar_documento(caminho).ok()?;
    if crate::cifrado::eh_cifrado(&doc) {
        crate::cifrado::descriptografar(&mut doc, senha.unwrap_or("")).ok()?;
    }
    let alvo = nome_exibicao(nome);
    let mut candidatos: Vec<lopdf::Dictionary> = Vec::new();
    for objeto in doc.objects.values() {
        let dict = match objeto {
            lopdf::Object::Dictionary(d) => d.clone(),
            lopdf::Object::Stream(s) => s.dict.clone(),
            _ => continue,
        };
        let Some(base) = dict
            .get(b"BaseFont")
            .ok()
            .and_then(|o| o.as_name().ok())
            .map(|n| String::from_utf8_lossy(n).into_owned())
        else {
            continue;
        };
        if nome_exibicao(&base) == alvo && dict.get(b"FontDescriptor").is_ok()
            || nome_exibicao(&base) == alvo
                && dict
                    .get(b"Subtype")
                    .ok()
                    .and_then(|o| o.as_name().ok())
                    .is_some_and(|n| n == b"Type0")
        {
            candidatos.push(dict);
        }
    }
    candidatos
        .into_iter()
        .find_map(|dict| extrair_do_dict(&doc, dict, texto))
}

fn extrair_do_dict(doc: &Document, dict: lopdf::Dictionary, texto: &str) -> Option<EmbutidaTela> {
    // BaseFont cru (`ABCDEF+Arial-BoldMT`): o estilo da face
    // mora aqui mesmo quando o subset apaga o peso do OS/2
    // e o nome humanizado da lateral perde o Bold.
    let base_font = dict
        .get(b"BaseFont")
        .and_then(|o| o.as_name())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .unwrap_or_default();

    // Type0: o descritor mora no descendente CIDFont.
    let alvo = if dict
        .get(b"Subtype")
        .and_then(|o| o.as_name())
        .map(|n| n == b"Type0")
        .unwrap_or(false)
    {
        let descendentes = dict.get(b"DescendantFonts").ok()?;
        let itens = crate::conteudo::resolver(doc, descendentes)
            .as_array()
            .ok()?;
        crate::conteudo::dicionario(doc, itens.first()?)
    } else {
        dict
    };
    let base_font = format!(
        "{base_font} {}",
        alvo.get(b"BaseFont")
            .and_then(|o| o.as_name())
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .unwrap_or_default()
    );
    let descritor = alvo
        .get(b"FontDescriptor")
        .map(|d| crate::conteudo::dicionario(doc, d))
        .ok()?;
    let (bytes, extensao) = ["FontFile2", "FontFile3", "FontFile"]
        .iter()
        .find_map(|nome| {
            let objeto = descritor.get(nome.as_bytes()).ok()?;
            let fluxo = crate::conteudo::resolver(doc, objeto).as_stream().ok()?;
            let bytes = fluxo.decompressed_content().ok()?;
            let extensao = if *nome == "FontFile2" { "ttf" } else { "otf" };
            Some((bytes, extensao))
        })?;
    if bytes.is_empty() || bytes.len() > 64 * 1024 * 1024 {
        return None;
    }
    // Parseia: sem cmap aproveitável não serve pra tela (subset
    // sem cmap não mapeia caractere -> glifo fora do PDF).
    let fonte = crate::fonte_sistema::ler_fonte(bytes.clone(), "embutida".into(), 0)?;
    // Licença: fsType restrito veda uso fora do documento.
    if fonte.restrita() {
        return None;
    }
    // Avanço apagado no subset: letra sobrepõe/some no
    // editor. Não aproveita — cai pra família exata do
    // sistema ou equivalente, com espaçamento são.
    if fonte.avanco_quebrado() {
        return None;
    }
    let cobertura: std::collections::HashSet<char> = texto
        .chars()
        .filter(|c| !c.is_whitespace())
        .filter(|c| fonte.glifo_desenhavel(*c))
        .collect();
    let precisos: std::collections::HashSet<char> =
        texto.chars().filter(|c| !c.is_whitespace()).collect();
    // Aproveitável só se cobre TODO o texto sendo editado:
    // subset de outro trecho sem o I (EXPERIENCIA) era
    // aceito pela metade e o I virava borrão sobreposto no
    // editor e □ na prévia. Sem cobertura inteira, cai pra
    // família exata/equivalente, que tem a letra.
    if precisos.is_empty() || cobertura.len() < precisos.len() {
        return None;
    }
    Some(EmbutidaTela {
        bytes,
        extensao,
        cobertura,
        negrito_face: fonte.negrito() || crate::fonte::inferir_estilo(&base_font).1,
        italico_face: fonte.italico() || crate::fonte::inferir_estilo(&base_font).2,
    })
}

/// Chave do cache de fonte de tela por BLOCO, não só pelo
/// nome: o mesmo documento traz vários subsets da mesma
/// família (um por trecho), e reusar pelo nome o subset de
/// outro bloco — sem o I, por exemplo — fazia a letra virar
/// borrão/□ no editor e na prévia (EXPERIENCIA do Elton,
/// mesmo depois da cobertura inteira e da família única:
/// o cache nem chegava a extrair o subset certo).
pub fn chave_cache(
    nome: &str,
    recurso: Option<&str>,
    pagina: usize,
    texto_original: &str,
) -> String {
    format!(
        "{}|{}|{}|{:016x}",
        nome,
        recurso.unwrap_or(""),
        pagina,
        hash_fonte(texto_original.as_bytes())
    )
}

/// De onde veio a fonte de tela escolhida.
#[derive(Clone, Debug, PartialEq)]
pub enum FonteTela {
    /// Família exata instalada no sistema.
    SistemaExata(String),
    /// Fonte embutida carregada temporariamente (nome da família
    /// como o Pango a conhece depois de carregar o arquivo).
    /// `negrito_face`/`italico_face`: a face já traz o estilo
    /// nos glifos — pedir de novo vira sintético por cima.
    Embutida {
        nome: String,
        negrito_face: bool,
        italico_face: bool,
    },
    /// Equivalente da classe (nome real mostrado na lateral).
    Equivalente,
}

impl FonteTela {
    /// Lista de famílias pro editor/prévia: exata primeiro,
    /// equivalente de reserva pro caractere sem glifo.
    pub fn familias_css(&self, familia: Familia) -> String {
        match self {
            FonteTela::SistemaExata(nome) | FonteTela::Embutida { nome, .. } => {
                format!("\"{}\", \"{}\"", nome.replace('"', ""), familia.nome_tela())
            }
            FonteTela::Equivalente => format!("\"{}\"", familia.nome_tela()),
        }
    }
    pub fn familia_principal(&self, familia: Familia) -> String {
        match self {
            FonteTela::SistemaExata(nome) | FonteTela::Embutida { nome, .. } => nome.clone(),
            FonteTela::Equivalente => familia.nome_tela().to_string(),
        }
    }
    /// Estilo que a face embutida já traz nos glifos.
    pub fn estilo_face(&self) -> (bool, bool) {
        match self {
            FonteTela::Embutida {
                negrito_face,
                italico_face,
                ..
            } => (*negrito_face, *italico_face),
            _ => (false, false),
        }
    }
    /// Pedir negrito na tela? Só se o formato pede e a face
    /// embutida ainda não é negrito — senão o fontconfig
    /// engrossa por cima (sintético) e a letra estreita
    /// sobrepõe a vizinha. Face regular + pedido continua
    /// pedindo: é o único jeito de negritar digitando.
    pub fn negrito_tela(&self, pedido: bool) -> bool {
        pedido && !self.estilo_face().0
    }
    /// Idem pro itálico (oblíquo sintético por cima do
    /// itálico de verdade deita a letra duas vezes).
    pub fn italico_tela(&self, pedido: bool) -> bool {
        pedido && !self.estilo_face().1
    }
}

/// Escolha pura (testável sem sistema): prioridade é do PDF —
/// embutida aproveitável vence, depois família exata do
/// sistema, senão equivalente.
pub fn escolher(sistema: Option<String>, embutida: Option<(String, bool, bool)>) -> FonteTela {
    if let Some((nome, negrito_face, italico_face)) = embutida {
        FonteTela::Embutida {
            nome,
            negrito_face,
            italico_face,
        }
    } else if let Some(nome) = sistema {
        FonteTela::SistemaExata(nome)
    } else {
        FonteTela::Equivalente
    }
}

// Object importado só pro tipo do descritor resolvido.
#[allow(dead_code)]
fn _tipo(_: &Object) {}
