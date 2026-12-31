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

mod tounicode;
use std::sync::Arc;
pub use tounicode::{caractere_do_glifo, ler_tounicode};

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
        let texto: String = texto.chars().filter(|c| !c.is_control()).collect();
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
    /// Engrossar sintético (fração do tamanho): equivalente
    /// mais leve que o peso original desenha com contorno
    /// (Tr 2) pra não perder o peso ao digitar letra nova
    /// (Montserrat ExtraBold 800 caía pra Liberation 700).
    pub engrossar: f64,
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
            // Largura zero de fonte original sem tabela de
            // larguras (Helvetica padrão do PDF): medir zero
            // fazia a quebra da cópia achar que tudo cabia
            // numa linha e o segmento crescido vazava da
            // folha na cópia, embora editor e prévia
            // quebrassem em três linhas (fotos registradas).
            // Sem largura real, mede na genérica igual à
            // prévia.
            if natural <= 0.0 && texto.chars().any(|c| !c.is_whitespace()) {
                return crate::reflow::largura_texto(texto, formato);
            }
            // Mesma conta do reflow::largura_texto: o Tc mora
            // entre letras da palavra (pares sem espaço), não
            // depois do espaço nem no fim — o desenho aplica o
            // kern TJ por par. Medir por caractere contava um
            // Tc a mais por linha e a cópia alinhava deslocada
            // da prévia.
            let pares = texto
                .chars()
                .zip(texto.chars().skip(1))
                .filter(|(a, b)| *a != ' ' && *b != ' ')
                .count() as f64;
            return natural * formato.escala_horizontal.clamp(0.1, 4.0)
                + formato.espacamento_letras * pares
                + formato.espacamento_palavras * texto.matches(' ').count() as f64;
        }
        crate::reflow::largura_texto(texto, formato)
    }

    /// Respiros laterais da tinta (esquerdo, direito) em pt
    /// pro primeiro/último caractere visível, quando a fonte
    /// expõe a caixa do glifo (equivalente do sistema).
    /// Direito já desconta o espaçamento de letras que a
    /// largura soma depois do último caractere e o desenho
    /// não aplica no fim da linha.
    pub fn respiros(&self, texto: &str, formato: &Formatacao) -> Option<(f64, f64)> {
        let Codificador::Glifos(fonte) = &self.codificador else {
            return None;
        };
        let primeiro = texto.chars().find(|c| !c.is_whitespace())?;
        let ultimo = texto.chars().rev().find(|c| !c.is_whitespace())?;
        let escala = formato.tamanho * formato.escala_horizontal.clamp(0.1, 4.0);
        let (x_min, _) = fonte.caixa_glifo(primeiro)?;
        let (_, x_max) = fonte.caixa_glifo(ultimo)?;
        let esquerdo = x_min * escala;
        let direito = (fonte.largura(ultimo) - x_max) * escala + formato.espacamento_letras;
        Some((esquerdo, direito))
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
                    .map(|c| {
                        larguras
                            .get(&c)
                            .copied()
                            .filter(|l| *l > 0.0)
                            // Letra fora da tabela do original mede
                            // na reserva real da prévia (a mesma que
                            // a cópia embute pra ela): 0,5 em fixo
                            // deslocava a quebra da cópia do ponto
                            // que o editor mostrava — CJK media
                            // metade e a linha transbordava a caixa.
                            .unwrap_or_else(|| crate::reflow::largura_reserva(c, formato))
                    })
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

/// Peso pelo nome da fonte: palavra de peso ou número
/// (`Inter-800`). Sem pista, negrito=700, regular=400.
pub fn inferir_peso(base_font: &str, negrito: bool) -> u16 {
    let grudado: String = crate::fonte_tela::nome_limpo(base_font)
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    for (palavra, peso) in [
        ("thin", 100),
        ("extralight", 200),
        ("ultralight", 200),
        ("light", 300),
        ("medium", 500),
        ("semibold", 600),
        ("demibold", 600),
        ("extrabold", 800),
        ("ultrabold", 800),
        ("black", 900),
        ("heavy", 900),
        ("bold", 700),
    ] {
        if grudado.contains(palavra) {
            return peso;
        }
    }
    let numerico = base_font
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|p| p.parse::<u16>().ok())
        .find(|n| (100..=1000).contains(n) && n % 100 == 0);
    numerico.unwrap_or(if negrito { 700 } else { 400 })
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
    /// Peso real (FontWeight do descritor ou nome:
    /// ExtraBold 800, Black 900...). Equivalente escolhida
    /// e gravada preserva esse peso, não só o booleano.
    pub peso: u16,
    /// Altura-x em fração do em (XHeight do descritor),
    /// quando declarada: entra na conta da semelhante.
    pub altura_x: Option<f64>,
    codificador: Option<Codificador>,
    larguras: Option<Arc<HashMap<char, f64>>>,
    subset: bool,
    /// Caracteres com glifo desenhável de verdade no
    /// arquivo embutido (cmap + contorno), quando deu pra
    /// ler o FontFile. Subset CID promete pelo ToUnicode
    /// caractere sem glifo (ã do Gabarito); aqui a prova.
    glifos_desenhaveis: Option<std::collections::HashSet<char>>,
    /// Objeto da fonte no documento (pra registrar nos
    /// recursos da página quando ela vive num Form).
    pub id: Option<ObjectId>,
}

impl FonteOriginal {
    /// Larguras declaradas por caractere (fração do em):
    /// a régua da fonte semelhante.
    pub fn larguras(&self) -> Option<&HashMap<char, f64>> {
        self.larguras.as_deref()
    }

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
            // CID/Type0 igual: ToUnicode mapeia o ã mas o
            // glifo do subset está vazio (Gabarito real:
            // "página" saía com caixa). Mapa promete,
            // subset não entrega: caractere fora do texto
            // original nunca reutiliza a original inteira. Espaço
            // também precisa de prova: alguns ToUnicode incluem
            // U+0020 embora CIDToGIDMap aponte para GID 0, e o
            // PDFium desenha um quadrado no lugar do espaço.
            if !texto_novo.chars().all(|c| {
                texto_original.contains(c)
                    || self
                        .glifos_desenhaveis
                        .as_ref()
                        .is_some_and(|glifos| glifos.contains(&c))
            }) {
                return None;
            }
        }
        Some(FontePronta {
            apelido: String::new(), // quem chama põe o nome do recurso
            codificador: codificador.clone(),
            larguras: self.larguras.clone(),
            descricao: format!("original|{}", self.base_font),
            engrossar: 0.0,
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
    // Descritor (na descendente, se Type0): FontWeight e
    // XHeight declarados mandam sobre o chute pelo nome.
    let descritor = {
        let direto = dict
            .get(b"FontDescriptor")
            .map(|o| dicionario(doc, o))
            .unwrap_or_default();
        if direto.get(b"FontFile2").is_ok()
            || direto.get(b"FontFile3").is_ok()
            || direto.get(b"FontWeight").is_ok()
            || direto.get(b"XHeight").is_ok()
        {
            direto
        } else if let Ok(descendentes) = dict
            .get(b"DescendantFonts")
            .map(|o| resolver(doc, o))
            .and_then(|o| o.as_array().cloned())
            && let Some(primeira) = descendentes.first()
        {
            dicionario(doc, primeira)
                .get(b"FontDescriptor")
                .map(|o| dicionario(doc, o))
                .unwrap_or_default()
        } else {
            direto
        }
    };
    let peso_descritor = descritor
        .get(b"FontWeight")
        .map(|o| numero(o) as i64)
        .ok()
        .filter(|p| (100..=1000).contains(p))
        .map(|p| p as u16);
    let altura_x = descritor
        .get(b"XHeight")
        .map(numero)
        .ok()
        .filter(|v| *v > 100.0 && *v < 1000.0)
        .map(|v| v / 1000.0);
    let peso = peso_descritor.unwrap_or_else(|| inferir_peso(&base_font, negrito));
    let glifos_desenhaveis = glifos_desenhaveis(doc, &dict, &descritor, &codificador);
    Some(FonteOriginal {
        base_font,
        familia,
        negrito,
        italico,
        peso,
        altura_x,
        codificador,
        larguras,
        subset,
        glifos_desenhaveis,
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

/// Base-14 de texto (Courier/Helvetica/Times)? Só nelas o chute
/// de WinAnsi sem `/Encoding` é seguro: embutida pode ter
/// codificação própria no cmap, e Symbol/ZapfDingbats têm a
/// codificação delas — nessas, sem `/Encoding` não se reutiliza.
fn eh_base14_texto(base_font: &[u8]) -> bool {
    // Pelo primeiro membro do nome ("Times-Roman" → "Times"):
    // pesos e estilos da base-14 vêm depois do hífen.
    let nome = base_font
        .split(|&b| b == b'-' || b == b',' || b == b'+')
        .next()
        .unwrap_or_default();
    nome == b"Courier" || nome == b"Helvetica" || nome == b"Times"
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
            // Sem /Encoding só assume WinAnsi na base-14 de
            // texto (é o que a prática delas é). Embutida sem
            // dicionário de codificação pode ter codificação
            // própria no cmap: chutar WinAnsi re-codificava pra
            // código errado e o glifo da cópia saía trocado em
            // silêncio — sem reutilizar, a letra nova cai na
            // equivalente (fonte trocada é visível, glifo
            // trocado é mentira).
            let base = dict
                .get(b"BaseFont")
                .and_then(|o| o.as_name())
                .unwrap_or_default();
            if eh_base14_texto(base) {
                (Some(Codificador::WinAnsi), None)
            } else {
                (None, None)
            }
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

pub use crate::fonte_sistema::{
    Embutida, FonteSistema, InfoEmbutida, embutir_formatacao, embutir_glifos, embutir_sistema,
    embutir_sistema_detalhado, ler_fonte, localizar_formatacao, localizar_sistema,
};

/// Caracteres do mapa com glifo desenhável no FontFile
/// embutido. Sem arquivo legível, `None` (quem chama cai
/// na guarda conservadora do texto original).
fn glifos_desenhaveis(
    doc: &Document,
    fonte_dict: &Dictionary,
    descritor: &Dictionary,
    codificador: &Option<Codificador>,
) -> Option<std::collections::HashSet<char>> {
    let Some(Codificador::Mapa(mapa)) = codificador else {
        return None;
    };
    let bytes = ["FontFile2", "FontFile3", "FontFile"]
        .iter()
        .find_map(|nome| {
            let objeto = descritor.get(nome.as_bytes()).ok()?;
            let fluxo = resolver(doc, objeto).as_stream().ok()?;
            fluxo.decompressed_content().ok()
        })?;
    if bytes.is_empty() || bytes.len() > 64 * 1024 * 1024 {
        return None;
    }
    let fonte = crate::fonte_sistema::ler_fonte(bytes, "original".into(), 0)?;
    let cid_to_gid = fonte_dict
        .get(b"DescendantFonts")
        .ok()
        .and_then(|o| resolver(doc, o).as_array().ok().cloned())
        .and_then(|desc| desc.first().cloned())
        .map(|desc| dicionario(doc, &desc));
    let cmap_cid_para_gid = cid_to_gid
        .as_ref()
        .and_then(|desc| desc.get(b"CIDToGIDMap").ok())
        .and_then(|o| resolver(doc, o).as_stream().ok())
        .and_then(|stream| stream.decompressed_content().ok());
    let identidade = cid_to_gid
        .as_ref()
        .and_then(|desc| desc.get(b"CIDToGIDMap").ok())
        .is_none_or(|o| o.as_name().is_ok_and(|nome| nome == b"Identity"));
    Some(
        mapa.iter()
            .filter_map(|(c, codigo)| {
                if !fonte.glifo_desenhavel(*c) {
                    return None;
                }
                let cid = codigo
                    .iter()
                    .fold(0usize, |acc, byte| (acc << 8) | *byte as usize);
                let gid = if identidade {
                    u16::try_from(cid).ok()
                } else {
                    cid.checked_mul(2)
                        .and_then(|indice| {
                            cmap_cid_para_gid
                                .as_ref()?
                                .get(indice..indice + 2)?
                                .try_into()
                                .ok()
                        })
                        .map(u16::from_be_bytes)
                };
                let cmap_gid = fonte.glifo(*c);
                (gid.is_some_and(|gid| gid != 0 && Some(gid) == cmap_gid)).then_some(*c)
            })
            .collect(),
    )
}

#[cfg(test)]
mod testes_fonte_subset_espaco {
    use super::*;

    #[test]
    fn nao_reutiliza_subset_que_nao_prova_glifo_de_espaco() {
        let fonte = FonteOriginal {
            base_font: "ABCDEF+FonteTeste".into(),
            familia: Familia::SemSerifa,
            negrito: false,
            italico: false,
            peso: 400,
            altura_x: None,
            codificador: Some(Codificador::Mapa(Arc::new(HashMap::from([
                ('C', vec![0, 1]),
                ('U', vec![0, 2]),
                ('R', vec![0, 3]),
                ('Í', vec![0, 4]),
                (' ', vec![0, 0]),
            ])))),
            larguras: None,
            subset: true,
            glifos_desenhaveis: Some(['C', 'U', 'R', 'Í'].into_iter().collect()),
            id: None,
        };

        assert!(
            fonte
                .reutilizavel_para("CURRÍCULO TESTE", "CURRÍCULO")
                .is_none()
        );
    }
}
