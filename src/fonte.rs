//! Fonte fiel ao redesenhar texto.
//!
//! Ordem de preferência:
//! 1. Reutilizar o recurso de fonte original da página, quando a
//!    codificação dela cobre todos os caracteres do texto novo
//!    (WinAnsi, Differences ou ToUnicode de fonte CID). Fonte
//!    subset sem cobertura não é reutilizada: geraria glifo quebrado.
//! 2. Embutir a fonte do sistema equivalente (Liberation/DejaVu,
//!    localizada via fontconfig) como Type0 com ToUnicode e
//!    larguras reais, em subset próprio só com os glifos usados
//!    (TTF `CIDFontType2`, OTF/CFF `CIDFontType0`; ver
//!    `subset_fonte`). Texto que uma fonte só não cobre, ou que
//!    precisa de moldagem (árabe, hebraico, emoji, CJK...), vai
//!    pelo caminho mundial (`texto_mundial`): runs com fonte de
//!    reserva por script, moldados e em ordem visual.
//! 3. Fonte padrão do PDF (Helvetica/Times/Courier), último recurso.

use crate::conteudo::{dicionario, numero, resolver};
use crate::modelo::{Familia, Formatacao};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::HashMap;
use std::sync::Arc;

/// Como transformar texto em bytes pra essa fonte, e medir largura.
#[derive(Clone)]
pub enum Codificador {
    WinAnsi,
    /// Caractere -> código (1 ou 2 bytes), vindo de Differences
    /// ou do ToUnicode da fonte original.
    Mapa(Arc<HashMap<char, Vec<u8>>>),
    /// Fonte do sistema embutida: código de 2 bytes por caractere
    /// (GID remapeado do subset, ou GID/CID da fonte inteira).
    Glifos(Arc<FonteSistema>),
    /// Texto mundial: vários runs moldados, cada um com sua fonte
    /// embutida em subset. Quem desenha é `copia_desenho`, run a
    /// run em ordem visual; `codificar` aqui só concatena códigos
    /// (não serve pra desenhar com uma fonte só).
    Mundial(Arc<crate::texto_mundial::MundialPronto>),
}

impl Codificador {
    pub fn codificar(&self, texto: &str) -> Vec<u8> {
        match self {
            Codificador::WinAnsi => crate::pdf_copia::codificar(texto),
            Codificador::Mapa(mapa) => texto
                .chars()
                .flat_map(|c| mapa.get(&c).cloned().unwrap_or_else(|| vec![b'?']))
                .collect(),
            Codificador::Glifos(fonte) => texto
                .chars()
                .flat_map(|c| fonte.codigo(c).unwrap_or(0).to_be_bytes())
                .collect(),
            Codificador::Mundial(pronto) => pronto.codificar(texto),
        }
    }

    pub fn cobre(&self, texto: &str) -> bool {
        // Quebra de linha/tab são estrutura, não glifo: não podem
        // derrubar a fonte fiel por não estarem no mapa.
        let texto: String = texto
            .chars()
            .filter(|c| !matches!(c, '\n' | '\r' | '\t'))
            .collect();
        match self {
            Codificador::WinAnsi => texto
                .chars()
                .all(|c| crate::pdf_copia::winansi_codigo(c).is_some()),
            Codificador::Mapa(mapa) => texto.chars().all(|c| mapa.contains_key(&c)),
            Codificador::Glifos(fonte) => texto.chars().all(|c| fonte.glifo(c).is_some()),
            Codificador::Mundial(pronto) => pronto.cobre(&texto),
        }
    }
}

/// Fonte pronta pra usar na cópia: apelido no recurso da página,
/// codificador e larguras por caractere (fração do tamanho).
#[derive(Clone)]
pub struct FontePronta {
    pub apelido: String,
    pub codificador: Codificador,
    pub larguras: Option<Arc<HashMap<char, f64>>>,
    pub descricao: String,
}

impl FontePronta {
    pub fn largura(&self, texto: &str, formato: &Formatacao) -> f64 {
        // Escala/espaçamento herdados entram igual ao reflow;
        // o caminho de reserva já os inclui e não dobra.
        if matches!(
            self.codificador,
            Codificador::Glifos(_) | Codificador::Mundial(_)
        ) || self.larguras.is_some()
        {
            let natural = self.largura_natural(texto, formato);
            return natural * formato.escala_horizontal.clamp(0.1, 4.0)
                + formato.espacamento_letras * texto.chars().count() as f64
                + formato.espacamento_palavras * texto.matches(' ').count() as f64;
        }
        crate::reflow::largura_texto(texto, formato)
    }

    fn largura_natural(&self, texto: &str, formato: &Formatacao) -> f64 {
        match (&self.codificador, &self.larguras) {
            (Codificador::Glifos(fonte), _) => {
                texto.chars().map(|c| fonte.largura(c)).sum::<f64>() * formato.tamanho
            }
            (Codificador::Mundial(pronto), _) => pronto.largura(texto) * formato.tamanho,
            (_, Some(larguras)) => {
                texto
                    .chars()
                    .map(|c| larguras.get(&c).copied().unwrap_or(0.5))
                    .sum::<f64>()
                    * formato.tamanho
            }
            _ => crate::reflow::largura_texto(texto, formato),
        }
    }
}

/// Estilo inferido do nome da fonte original. O nome vem de
/// gerador diferente em cada arquivo (`Arial-BoldMT`,
/// `Arial Bold`, `Inter-700`): normaliza antes de julgar, senão
/// o mesmo negrito reconhece num arquivo e não no outro.
/// `SansSerif` não é serifada e `Monotype` não é mono — são
/// armadilhas de substring.
pub fn inferir_estilo(base_font: &str) -> (Familia, bool, bool) {
    let nome = crate::fonte_tela::nome_limpo(base_font).to_lowercase();
    let grudado: String = nome.chars().filter(|c| c.is_alphanumeric()).collect();
    let sem_armadilha = grudado
        .replace("sansserif", "sans")
        .replace("monotype", "type");
    let familia = if sem_armadilha.contains("courier") || sem_armadilha.contains("mono") {
        Familia::Mono
    } else if sem_armadilha.contains("times")
        || sem_armadilha.contains("serif")
        || sem_armadilha.contains("georgia")
        || sem_armadilha.contains("garamond")
        || sem_armadilha.contains("cambria")
        || sem_armadilha.contains("palatino")
        || sem_armadilha.contains("bookantiqua")
        || sem_armadilha.contains("bookman")
    {
        Familia::ComSerifa
    } else {
        Familia::SemSerifa
    };
    // Peso numérico de gerador variável (`Inter-700`): 600+
    // é negrito, mesmo sem a palavra Bold no nome.
    let peso_numerico = nome
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|parte| parte.parse::<u32>().ok())
        .any(|n| (600..=900).contains(&n) && n % 100 == 0);
    let negrito = grudado.contains("bold")
        || grudado.contains("black")
        || grudado.contains("heavy")
        || peso_numerico;
    let italico = grudado.contains("italic") || grudado.contains("oblique");
    (familia, negrito, italico)
}

fn eh_subset(base_font: &str) -> bool {
    // Etiqueta de subset: 6 letras maiúsculas + '+' (ex. ABCDEF+Arial).
    let mut partes = base_font.splitn(2, '+');
    match (partes.next(), partes.next()) {
        (Some(etiqueta), Some(_)) => {
            etiqueta.len() == 6 && etiqueta.chars().all(|c| c.is_ascii_uppercase())
        }
        _ => false,
    }
}

/// O que se sabe da fonte original de um bloco.
pub struct FonteOriginal {
    pub base_font: String,
    pub familia: Familia,
    pub negrito: bool,
    pub italico: bool,
    codificador: Option<Codificador>,
    larguras: Option<Arc<HashMap<char, f64>>>,
    subset: bool,
    /// Objeto da fonte no documento (pra registrar nos
    /// recursos da página quando ela vive num Form).
    pub id: Option<ObjectId>,
}

impl FonteOriginal {
    /// Decodifica bytes mostrados (Tj/TJ) de volta pra texto,
    /// pelo mapa inverso do codificador (ToUnicode/Differences).
    /// Glifo por objeto (Skia) só localiza o trecho no bloco
    /// assim; WinAnsi em bytes CID é lixo.
    pub fn decodificar(&self, bytes: &[u8]) -> Option<String> {
        match &self.codificador {
            Some(Codificador::Mapa(mapa)) => {
                let inverso: HashMap<&[u8], char> = mapa
                    .iter()
                    .map(|(c, codigo)| (codigo.as_slice(), *c))
                    .collect();
                let mut texto = String::new();
                let mut i = 0;
                while i < bytes.len() {
                    if i + 2 <= bytes.len()
                        && let Some(c) = inverso.get(&bytes[i..i + 2])
                    {
                        texto.push(*c);
                        i += 2;
                    } else {
                        let c = inverso.get(&bytes[i..i + 1])?;
                        texto.push(*c);
                        i += 1;
                    }
                }
                Some(texto)
            }
            _ => None,
        }
    }
}

impl FonteOriginal {
    /// Subset simples (WinAnsi/Differences 1 byte): mapa
    /// promete caractere novo, glifo pode ser outro.
    pub fn subset_simples(&self) -> bool {
        self.subset
            && (matches!(&self.codificador, Some(Codificador::WinAnsi))
                || matches!(
                    &self.codificador,
                    Some(Codificador::Mapa(m)) if m.values().all(|v| v.len() == 1)
                ))
    }

    /// Dá pra redesenhar `texto_novo` com essa fonte sem quebrar?
    /// `texto_original` é o que já estava no bloco: numa fonte
    /// subset, só os caracteres que já existiam têm glifo garantido.
    pub fn reutilizavel_para(&self, texto_novo: &str, texto_original: &str) -> Option<FontePronta> {
        let codificador = self.codificador.as_ref()?;
        if !codificador.cobre(texto_novo) {
            return None;
        }
        if self.subset {
            // Subset simples com WinAnsi/Differences: o mapa
            // promete o caractere, mas o glifo naquele código
            // é outro do subset (! digitado saía "e" na cópia
            // dos Poemas). Só reutiliza com caracteres que já
            // estavam no texto original; caractere novo cai
            // pra fonte do sistema/equivalente, nunca glifo
            // trocado em silêncio.
            let mapa_simples = matches!(codificador, Codificador::WinAnsi)
                || matches!(codificador, Codificador::Mapa(m) if m.values().all(|v| v.len() == 1));
            if mapa_simples
                && !texto_novo
                    .chars()
                    .all(|c| c.is_whitespace() || texto_original.contains(c))
            {
                return None;
            }
        }
        Some(FontePronta {
            apelido: String::new(), // quem chama põe o nome do recurso
            codificador: codificador.clone(),
            larguras: self.larguras.clone(),
            descricao: format!("original|{}", self.base_font),
        })
    }
}

/// Analisa o recurso de fonte `nome` da página.
pub fn analisar_original(
    doc: &Document,
    recursos: &Dictionary,
    nome: &str,
) -> Option<FonteOriginal> {
    let fontes = recursos
        .get(b"Font")
        .map(|f| dicionario(doc, f))
        .unwrap_or_default();
    let objeto = fontes.get(nome.as_bytes()).ok()?;
    let dict = dicionario(doc, objeto);
    let base_font = dict
        .get(b"BaseFont")
        .and_then(|o| o.as_name())
        .map(|n| String::from_utf8_lossy(n).to_string())
        .unwrap_or_default();
    let subtipo = dict
        .get(b"Subtype")
        .and_then(|o| o.as_name())
        .map(|n| String::from_utf8_lossy(n).to_string())
        .unwrap_or_default();
    let (familia, negrito, italico) = inferir_estilo(&base_font);
    let subset = eh_subset(&base_font);

    let (codificador, larguras) = if subtipo == "Type0" {
        analisar_cid(doc, &dict)
    } else {
        analisar_simples(doc, &dict)
    };
    Some(FonteOriginal {
        base_font,
        familia,
        negrito,
        italico,
        codificador,
        larguras,
        subset,
        id: match objeto {
            Object::Reference(id) => Some(*id),
            _ => None,
        },
    })
}

/// Fonte pelo nome do recurso em qualquer Resources do
/// documento (texto em Form XObject: recurso não está na
/// página, e analisar só nela trocava a caligrafia inteira
/// por equivalente ao digitar um caractere novo).
pub fn analisar_original_em_qualquer_recurso(doc: &Document, nome: &str) -> Option<FonteOriginal> {
    for objeto in doc.objects.values() {
        let dict = dicionario(doc, objeto);
        let Some(fontes) = dict.get(b"Font").ok().map(|f| dicionario(doc, f)) else {
            continue;
        };
        if fontes.get(nome.as_bytes()).is_ok() {
            let mut recursos = Dictionary::new();
            recursos.set("Font", Object::Dictionary(fontes));
            if let Some(original) = analisar_original(doc, &recursos, nome) {
                return Some(original);
            }
        }
        // Resources dentro do dict (Form/página).
        if let Some(recursos) = dict.get(b"Resources").ok().map(|r| dicionario(doc, r))
            && let Some(original) = analisar_original(doc, &recursos, nome)
        {
            return Some(original);
        }
    }
    None
}

fn analisar_simples(
    doc: &Document,
    dict: &Dictionary,
) -> (Option<Codificador>, Option<Arc<HashMap<char, f64>>>) {
    // Larguras declaradas (Widths a partir de FirstChar).
    let mut larguras_codigo: HashMap<u8, f64> = HashMap::new();
    if let (Ok(primeiro), Ok(larguras)) = (dict.get(b"FirstChar"), dict.get(b"Widths")) {
        let primeiro = numero(primeiro) as i64;
        if let Ok(itens) = resolver(doc, larguras).as_array() {
            for (i, item) in itens.iter().enumerate() {
                if let Ok(codigo) = u8::try_from(primeiro + i as i64) {
                    larguras_codigo.insert(codigo, numero(item) / 1000.0);
                }
            }
        }
    }
    let larguras_de = |mapa: &HashMap<char, Vec<u8>>| -> Option<Arc<HashMap<char, f64>>> {
        if larguras_codigo.is_empty() {
            return None;
        }
        Some(Arc::new(
            mapa.iter()
                .filter_map(|(c, codigo)| {
                    codigo
                        .first()
                        .and_then(|b| larguras_codigo.get(b))
                        .map(|w| (*c, *w))
                })
                .collect(),
        ))
    };

    match dict.get(b"Encoding") {
        Ok(Object::Name(nome)) => {
            let nome = String::from_utf8_lossy(nome).to_string();
            if nome.contains("WinAnsi") {
                let mapa: HashMap<char, Vec<u8>> = (0u32..256)
                    .filter_map(char::from_u32)
                    .map(|c| (c, crate::pdf_copia::codificar(&c.to_string())))
                    .collect();
                let larguras = larguras_de(&mapa);
                (Some(Codificador::WinAnsi), larguras)
            } else {
                (None, None)
            }
        }
        Ok(encoding) => {
            // Dicionário com Differences: código -> nome do glifo.
            let enc = dicionario(doc, encoding);
            let base_winansi = enc
                .get(b"BaseEncoding")
                .and_then(|o| o.as_name())
                .map(|n| String::from_utf8_lossy(n).contains("WinAnsi"))
                .unwrap_or(false);
            let mut mapa: HashMap<char, Vec<u8>> = HashMap::new();
            if base_winansi {
                for n in 0u32..256 {
                    if let Some(c) = char::from_u32(n) {
                        mapa.insert(c, crate::pdf_copia::codificar(&c.to_string()));
                    }
                }
            }
            if let Ok(diferencas) = enc.get(b"Differences")
                && let Ok(itens) = resolver(doc, diferencas).as_array()
            {
                let mut codigo: i64 = 0;
                for item in itens {
                    match item {
                        Object::Integer(n) => codigo = *n,
                        Object::Name(nome) => {
                            if let (Some(c), Ok(codigo_u8)) = (
                                caractere_do_glifo(&String::from_utf8_lossy(nome)),
                                u8::try_from(codigo),
                            ) {
                                mapa.insert(c, vec![codigo_u8]);
                            }
                            codigo += 1;
                        }
                        _ => {}
                    }
                }
            }
            if mapa.is_empty() {
                (None, None)
            } else {
                let larguras = larguras_de(&mapa);
                (Some(Codificador::Mapa(Arc::new(mapa))), larguras)
            }
        }
        Err(_) => {
            // Sem Encoding: fonte padrão do PDF usa WinAnsi na prática.
            (Some(Codificador::WinAnsi), None)
        }
    }
}

fn analisar_cid(
    doc: &Document,
    dict: &Dictionary,
) -> (Option<Codificador>, Option<Arc<HashMap<char, f64>>>) {
    // Só reutiliza com Identity-H: código = CID, e o ToUnicode
    // diz exatamente quais caracteres têm glifo.
    let identity = dict
        .get(b"Encoding")
        .and_then(|o| o.as_name())
        .map(|n| n == b"Identity-H")
        .unwrap_or(false);
    if !identity {
        return (None, None);
    }
    let Ok(tounicode) = dict.get(b"ToUnicode") else {
        return (None, None);
    };
    let Ok(fluxo) = resolver(doc, tounicode).as_stream() else {
        return (None, None);
    };
    let Ok(bytes) = fluxo.decompressed_content() else {
        return (None, None);
    };
    let mapa = ler_tounicode(&String::from_utf8_lossy(&bytes));
    if mapa.is_empty() {
        return (None, None);
    }
    // Larguras do descendente (W / DW).
    let mut larguras = None;
    if let Ok(descendentes) = dict.get(b"DescendantFonts")
        && let Ok(itens) = resolver(doc, descendentes).as_array()
        && let Some(primeiro) = itens.first()
    {
        let descendente = dicionario(doc, primeiro);
        let padrao = descendente.get(b"DW").map(numero).unwrap_or(1000.0) / 1000.0;
        let mut por_cid: HashMap<u32, f64> = HashMap::new();
        if let Ok(w) = descendente.get(b"W")
            && let Ok(itens_w) = resolver(doc, w).as_array()
        {
            let mut i = 0;
            while i < itens_w.len() {
                let inicio = numero(&itens_w[i]) as u32;
                match itens_w.get(i + 1) {
                    Some(Object::Array(lista)) => {
                        for (j, largura) in lista.iter().enumerate() {
                            por_cid.insert(inicio + j as u32, numero(largura) / 1000.0);
                        }
                        i += 2;
                    }
                    Some(_) => {
                        // inicio fim largura
                        let fim = numero(&itens_w[i + 1]) as u32;
                        let largura = itens_w.get(i + 2).map(numero).unwrap_or(1000.0) / 1000.0;
                        // Faixa absurda do PDF não vira
                        // bilhões de inserções.
                        if fim >= inicio && fim - inicio <= 65536 {
                            for cid in inicio..=fim {
                                por_cid.insert(cid, largura);
                            }
                        }
                        i += 3;
                    }
                    None => break,
                }
            }
        }
        larguras = Some(Arc::new(
            mapa.iter()
                .map(|(c, codigo)| {
                    let cid = codigo.iter().fold(0u32, |acc, b| (acc << 8) | *b as u32);
                    (*c, por_cid.get(&cid).copied().unwrap_or(padrao))
                })
                .collect(),
        ));
    }
    (Some(Codificador::Mapa(Arc::new(mapa))), larguras)
}

/// Lê um CMap ToUnicode (bfchar/bfrange) e devolve caractere->código.
pub fn ler_tounicode(texto: &str) -> HashMap<char, Vec<u8>> {
    let mut mapa = HashMap::new();
    let hex = |s: &str| -> Option<Vec<u8>> {
        let s = s.trim().trim_matches(|c| c == '<' || c == '>');
        if s.is_empty() || !s.len().is_multiple_of(2) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
            .collect()
    };
    let unicode_de = |bytes: &[u8]| -> Option<char> {
        // UTF-16BE
        if !bytes.len().is_multiple_of(2) {
            return None;
        }
        let unidades: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_be_bytes([p[0], p[1]]))
            .collect();
        String::from_utf16(&unidades).ok()?.chars().next()
    };
    for linha in texto.lines() {
        let partes: Vec<&str> = linha.split_whitespace().collect();
        // <XXXX> <YYYY>  (bfchar)
        if partes.len() == 2
            && partes[0].starts_with('<')
            && let (Some(codigo), Some(destino)) = (hex(partes[0]), hex(partes[1]))
            && let Some(c) = unicode_de(&destino)
        {
            mapa.insert(c, codigo);
        }
        // <XXXX> <YYYY> <ZZZZ>  (bfrange sequencial)
        if partes.len() == 3
            && partes[0].starts_with('<')
            && partes[2].starts_with('<')
            && let (Some(inicio), Some(fim), Some(destino)) =
                (hex(partes[0]), hex(partes[1]), hex(partes[2]))
        {
            let valor = |b: &[u8]| b.iter().fold(0u32, |a, x| (a << 8) | *x as u32);
            let (a, b) = (valor(&inicio), valor(&fim));
            if let Some(primeiro) = unicode_de(&destino) {
                for desloc in 0..=(b.saturating_sub(a)).min(4096) {
                    if let Some(c) = char::from_u32(primeiro as u32 + desloc) {
                        let codigo = a + desloc;
                        let bytes: Vec<u8> = (0..inicio.len())
                            .rev()
                            .map(|i| (codigo >> (i * 8)) as u8)
                            .collect();
                        mapa.insert(c, bytes);
                    }
                }
            }
        }
    }
    mapa
}

/// Nome de glifo comum -> caractere (latim básico e acentos pt-BR).
pub(crate) fn caractere_do_glifo(nome: &str) -> Option<char> {
    let nome = nome.split('.').next().unwrap_or(nome);
    if nome.chars().count() == 1 {
        return nome.chars().next();
    }
    if let Some(hex) = nome.strip_prefix("uni")
        && hex.len() == 4
    {
        return u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
    }
    let tabela: &[(&str, char)] = &[
        ("space", ' '),
        ("exclam", '!'),
        ("quotedbl", '"'),
        ("numbersign", '#'),
        ("dollar", '$'),
        ("percent", '%'),
        ("ampersand", '&'),
        ("quotesingle", '\''),
        ("parenleft", '('),
        ("parenright", ')'),
        ("asterisk", '*'),
        ("plus", '+'),
        ("comma", ','),
        ("hyphen", '-'),
        ("period", '.'),
        ("slash", '/'),
        ("colon", ':'),
        ("semicolon", ';'),
        ("less", '<'),
        ("equal", '='),
        ("greater", '>'),
        ("question", '?'),
        ("at", '@'),
        ("bracketleft", '['),
        ("backslash", '\\'),
        ("bracketright", ']'),
        ("underscore", '_'),
        ("braceleft", '{'),
        ("bar", '|'),
        ("braceright", '}'),
        ("Euro", '€'),
        ("bullet", '•'),
        ("endash", '–'),
        ("emdash", '—'),
        ("zero", '0'),
        ("one", '1'),
        ("two", '2'),
        ("three", '3'),
        ("four", '4'),
        ("five", '5'),
        ("six", '6'),
        ("seven", '7'),
        ("eight", '8'),
        ("nine", '9'),
        ("asciicircum", '^'),
        ("grave", '`'),
        ("asciitilde", '~'),
        ("quoteleft", '‘'),
        ("quoteright", '’'),
        ("quotedblleft", '“'),
        ("quotedblright", '”'),
    ];
    if let Some((_, c)) = tabela.iter().find(|(n, _)| *n == nome) {
        return Some(*c);
    }
    // Acentos: aacute, ccedilla, atilde, ecircumflex, odieresis...
    let acentos: &[(&str, u32)] = &[
        ("grave", 0x0300),
        ("acute", 0x0301),
        ("circumflex", 0x0302),
        ("tilde", 0x0303),
        ("dieresis", 0x0308),
        ("cedilla", 0x0327),
        ("ring", 0x030A),
    ];
    for (sufixo, combinante) in acentos {
        if let Some(base) = nome.strip_suffix(sufixo)
            && base.chars().count() == 1
        {
            let letra = base.chars().next()?;
            // Compõe via tabela direta dos casos latinos comuns.
            return compor(letra, *combinante);
        }
    }
    None
}

fn compor(letra: char, combinante: u32) -> Option<char> {
    // Latin-1: vogais acentuadas e cedilha têm código próprio.
    let base = match (letra, combinante) {
        ('A', 0x0300) => 0xC0,
        ('A', 0x0301) => 0xC1,
        ('A', 0x0302) => 0xC2,
        ('A', 0x0303) => 0xC3,
        ('A', 0x0308) => 0xC4,
        ('A', 0x030A) => 0xC5,
        ('C', 0x0327) => 0xC7,
        ('E', 0x0300) => 0xC8,
        ('E', 0x0301) => 0xC9,
        ('E', 0x0302) => 0xCA,
        ('E', 0x0308) => 0xCB,
        ('I', 0x0300) => 0xCC,
        ('I', 0x0301) => 0xCD,
        ('I', 0x0302) => 0xCE,
        ('I', 0x0308) => 0xCF,
        ('N', 0x0303) => 0xD1,
        ('O', 0x0300) => 0xD2,
        ('O', 0x0301) => 0xD3,
        ('O', 0x0302) => 0xD4,
        ('O', 0x0303) => 0xD5,
        ('O', 0x0308) => 0xD6,
        ('U', 0x0300) => 0xD9,
        ('U', 0x0301) => 0xDA,
        ('U', 0x0302) => 0xDB,
        ('U', 0x0308) => 0xDC,
        ('a', 0x0300) => 0xE0,
        ('a', 0x0301) => 0xE1,
        ('a', 0x0302) => 0xE2,
        ('a', 0x0303) => 0xE3,
        ('a', 0x0308) => 0xE4,
        ('a', 0x030A) => 0xE5,
        ('c', 0x0327) => 0xE7,
        ('e', 0x0300) => 0xE8,
        ('e', 0x0301) => 0xE9,
        ('e', 0x0302) => 0xEA,
        ('e', 0x0308) => 0xEB,
        ('i', 0x0300) => 0xEC,
        ('i', 0x0301) => 0xED,
        ('i', 0x0302) => 0xEE,
        ('i', 0x0308) => 0xEF,
        ('n', 0x0303) => 0xF1,
        ('o', 0x0300) => 0xF2,
        ('o', 0x0301) => 0xF3,
        ('o', 0x0302) => 0xF4,
        ('o', 0x0303) => 0xF5,
        ('o', 0x0308) => 0xF6,
        ('u', 0x0300) => 0xF9,
        ('u', 0x0301) => 0xFA,
        ('u', 0x0302) => 0xFB,
        ('u', 0x0308) => 0xFC,
        _ => return None,
    };
    char::from_u32(base)
}

pub use crate::fonte_sistema::{
    Embutida, FonteSistema, InfoEmbutida, embutir_formatacao, embutir_glifos, embutir_sistema,
    embutir_sistema_detalhado, ler_fonte, localizar_formatacao, localizar_sistema,
};
