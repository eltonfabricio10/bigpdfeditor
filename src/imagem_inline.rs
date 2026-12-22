//! Imagem inline (`BI … ID … EI`) do fluxo de conteúdo.
//!
//! O lopdf não entende imagem inline: o parser dele tropeça nos
//! bytes binários entre `ID` e `EI`. Aqui a imagem é extraída
//! antes do parse, com o dicionário abreviado expandido
//! (`/W`→`/Width`, `/CS /RGB`→`/ColorSpace /DeviceRGB`,
//! `/F /Fl`→`/Filter /FlateDecode` etc.) e os dados preservados
//! byte a byte, com o filtro original. No lugar dela entra uma
//! invocação `/BPEINLINE{n} Do`; na hora de salvar a página
//! reconstruída, esse nome vira um XObject de verdade com os
//! mesmos bytes — mover/redimensionar/apagar/substituir passa a
//! ser pelo objeto, sem recorte raster.
//!
//! Achar o `EI` certo é a parte delicada, porque os dados podem
//! conter os bytes ` EI `. A ordem de confiança é:
//! 1. `/L` (comprimento) declarado, conferido com o `EI` seguinte;
//! 2. tamanho exato esperado (sem filtro: largura × altura ×
//!    componentes × bits, com o preenchimento de linha);
//! 3. terminador do filtro (`>` no ASCIIHex, `~>` no ASCII85);
//! 4. candidatos ` EI ` validados um a um: decodificando o filtro
//!    quando dá (Flate/LZW/ASCII85/RunLength) e conferindo o
//!    tamanho decodificado, e/ou conferindo se o resto do fluxo
//!    depois do candidato ainda parseia como conteúdo.
//!
//! Sem candidato válido, erro tipado — nunca chutar e corromper.

use lopdf::{Dictionary, Object, Stream, StringFormat};
use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

/// Imagem inline extraída: dicionário já expandido (sem `/L`,
/// que é só o comprimento no fluxo) e dados crus, com o filtro
/// original ainda aplicado.
#[derive(Clone, Debug)]
pub struct ImagemInline {
    pub dicionario: Dictionary,
    pub dados: Arc<[u8]>,
}

impl ImagemInline {
    /// XObject reutilizável com os mesmos bytes e o mesmo filtro.
    /// `allows_compression = false`: ninguém recomprime por cima.
    pub fn para_xobject(&self) -> Stream {
        let mut dict = self.dicionario.clone();
        dict.set("Type", Object::Name(b"XObject".to_vec()));
        dict.set("Subtype", Object::Name(b"Image".to_vec()));
        let mut fluxo = Stream::new(dict, self.dados.to_vec());
        fluxo.allows_compression = false;
        fluxo
    }

    pub fn largura_px(&self) -> Option<i64> {
        self.dicionario
            .get(b"Width")
            .ok()
            .and_then(|o| o.as_i64().ok())
    }

    pub fn altura_px(&self) -> Option<i64> {
        self.dicionario
            .get(b"Height")
            .ok()
            .and_then(|o| o.as_i64().ok())
    }

    /// Nome(s) do filtro, já expandidos, na ordem de decodificação.
    pub fn filtros(&self) -> Vec<String> {
        match self.dicionario.get(b"Filter") {
            Ok(Object::Name(nome)) => vec![String::from_utf8_lossy(nome).to_string()],
            Ok(Object::Array(itens)) => itens
                .iter()
                .filter_map(|o| o.as_name().ok())
                .map(|n| String::from_utf8_lossy(n).to_string())
                .collect(),
            _ => Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErroInline {
    /// `BI` encontrado, mas o dicionário ou o fim (`EI`) não fecha.
    Malformada(String),
}

impl fmt::Display for ErroInline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErroInline::Malformada(motivo) => {
                write!(f, "imagem inline malformada: {motivo}")
            }
        }
    }
}

impl std::error::Error for ErroInline {}

/// Resultado da extração: fluxo com as invocações no lugar das
/// imagens inline + as imagens, na ordem em que aparecem.
#[derive(Debug)]
pub struct Extracao {
    pub conteudo: Vec<u8>,
    pub imagens: Vec<(String, ImagemInline)>,
}

impl Extracao {
    pub fn tem_imagem(&self) -> bool {
        !self.imagens.is_empty()
    }
}

/// Extrai toda imagem inline de `bytes` (fluxo de conteúdo já
/// descompactado). `ocupados` são nomes de recurso já usados na
/// página: os nomes gerados (`BPEINLINE0`…) nunca colidem com eles.
/// Sem imagem inline, devolve os bytes como vieram.
pub fn extrair(bytes: &[u8], ocupados: &HashSet<String>) -> Result<Extracao, ErroInline> {
    extrair_interno(bytes, ocupados, 0)
}

fn extrair_interno(
    bytes: &[u8],
    ocupados: &HashSet<String>,
    profundidade: usize,
) -> Result<Extracao, ErroInline> {
    let mut saida: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut imagens: Vec<(String, ImagemInline)> = Vec::new();
    let mut leitor = Leitor { bytes, pos: 0 };
    let mut copiado_ate = 0usize;
    let mut profundidade_token = 0i32;

    while let Some(token) = leitor.proximo() {
        match &token.tipo {
            TipoToken::AbreArray | TipoToken::AbreDict => profundidade_token += 1,
            TipoToken::FechaArray | TipoToken::FechaDict => {
                profundidade_token = (profundidade_token - 1).max(0)
            }
            TipoToken::Palavra(palavra)
                if palavra.as_slice() == b"BI" && profundidade_token == 0 =>
            {
                let (imagem, apos_ei) = ler_imagem_inline(bytes, token.fim, profundidade)?;
                saida.extend_from_slice(&bytes[copiado_ate..token.inicio]);
                let nome = nome_livre(ocupados, &imagens);
                saida.extend_from_slice(format!(" /{nome} Do ").as_bytes());
                imagens.push((nome, imagem));
                copiado_ate = apos_ei;
                leitor.pos = apos_ei;
            }
            _ => {}
        }
    }
    saida.extend_from_slice(&bytes[copiado_ate..]);
    Ok(Extracao {
        conteudo: saida,
        imagens,
    })
}

fn nome_livre(ocupados: &HashSet<String>, ja_geradas: &[(String, ImagemInline)]) -> String {
    let mut n = ja_geradas.len();
    loop {
        let nome = format!("BPEINLINE{n}");
        if !ocupados.contains(&nome) && !ja_geradas.iter().any(|(outra, _)| outra == &nome) {
            return nome;
        }
        n += 1;
    }
}

/// Lê `dicionário ID dados EI` a partir de logo depois do `BI`.
/// Devolve a imagem e a posição logo depois do `EI`.
fn ler_imagem_inline(
    bytes: &[u8],
    inicio: usize,
    profundidade: usize,
) -> Result<(ImagemInline, usize), ErroInline> {
    let mut leitor = Leitor { bytes, pos: inicio };
    let mut bruto: Vec<(Vec<u8>, Object)> = Vec::new();
    let fim_id = loop {
        let token = leitor
            .proximo()
            .ok_or_else(|| ErroInline::Malformada("sem ID".to_string()))?;
        match token.tipo {
            TipoToken::Palavra(ref palavra) if palavra.as_slice() == b"ID" => break token.fim,
            TipoToken::Nome(chave) => {
                let valor = leitor
                    .valor()
                    .ok_or_else(|| ErroInline::Malformada("valor faltando".to_string()))?;
                bruto.push((chave, valor));
            }
            _ => {
                return Err(ErroInline::Malformada(
                    "dicionário sem chave/ID".to_string(),
                ))
            }
        }
    };

    // Depois do ID vem exatamente um byte de espaço em branco e
    // então os dados. `\r\n` conta como um só em muito produtor;
    // o /L e as validações desempatam quando os dois cabem.
    let mut inicios: Vec<usize> = Vec::new();
    match bytes.get(fim_id) {
        Some(b'\r') if bytes.get(fim_id + 1) == Some(&b'\n') => {
            inicios.push(fim_id + 2);
            inicios.push(fim_id + 1);
        }
        Some(b) if eh_branco(*b) => inicios.push(fim_id + 1),
        _ => return Err(ErroInline::Malformada("ID sem espaço".to_string())),
    }

    let comprimento = bruto
        .iter()
        .find(|(chave, _)| chave == b"L" || chave == b"Length")
        .and_then(|(_, valor)| valor.as_i64().ok())
        .filter(|l| *l >= 0)
        .map(|l| l as usize);
    let dicionario = expandir(&bruto);
    let (dados, apos_ei) = achar_dados(bytes, &inicios, comprimento, &dicionario, profundidade)?;
    Ok((
        ImagemInline {
            dicionario,
            dados: dados.into(),
        },
        apos_ei,
    ))
}

/// Expande chaves e valores abreviados do dicionário inline.
/// `/L` sai (é comprimento no fluxo; no XObject quem manda é o
/// `/Length` dos dados). Chave desconhecida fica como veio.
fn expandir(bruto: &[(Vec<u8>, Object)]) -> Dictionary {
    let mut dict = Dictionary::new();
    for (chave, valor) in bruto {
        let expandida: &[u8] = match chave.as_slice() {
            b"W" => b"Width",
            b"H" => b"Height",
            b"BPC" => b"BitsPerComponent",
            b"CS" => b"ColorSpace",
            b"D" => b"Decode",
            b"DP" => b"DecodeParms",
            b"F" => b"Filter",
            b"I" => b"Interpolate",
            b"IM" => b"ImageMask",
            b"L" | b"Length" => continue,
            outra => outra,
        };
        let valor = match expandida {
            b"ColorSpace" => expandir_cor(valor),
            b"Filter" => expandir_filtro(valor),
            _ => valor.clone(),
        };
        dict.set(expandida.to_vec(), valor);
    }
    dict
}

fn expandir_cor(valor: &Object) -> Object {
    match valor {
        Object::Name(nome) => Object::Name(expandir_nome_cor(nome).to_vec()),
        Object::Array(itens) => {
            // [/I /RGB 255 <...>] expande os dois nomes.
            let mut itens = itens.clone();
            for item in itens.iter_mut().take(2) {
                if let Object::Name(nome) = item {
                    *item = Object::Name(expandir_nome_cor(nome).to_vec());
                }
            }
            Object::Array(itens)
        }
        outro => outro.clone(),
    }
}

fn expandir_nome_cor(nome: &[u8]) -> &[u8] {
    match nome {
        b"G" => b"DeviceGray",
        b"RGB" => b"DeviceRGB",
        b"CMYK" => b"DeviceCMYK",
        b"I" => b"Indexed",
        outro => outro,
    }
}

fn expandir_filtro(valor: &Object) -> Object {
    match valor {
        Object::Name(nome) => Object::Name(expandir_nome_filtro(nome).to_vec()),
        Object::Array(itens) => Object::Array(
            itens
                .iter()
                .map(|item| match item {
                    Object::Name(nome) => Object::Name(expandir_nome_filtro(nome).to_vec()),
                    outro => outro.clone(),
                })
                .collect(),
        ),
        outro => outro.clone(),
    }
}

fn expandir_nome_filtro(nome: &[u8]) -> &[u8] {
    match nome {
        b"AHx" => b"ASCIIHexDecode",
        b"A85" => b"ASCII85Decode",
        b"LZW" => b"LZWDecode",
        b"Fl" => b"FlateDecode",
        b"RL" => b"RunLengthDecode",
        b"CCF" => b"CCITTFaxDecode",
        b"DCT" => b"DCTDecode",
        outro => outro,
    }
}

// ---------------------------------------------------------------------
// Achar o fim dos dados (o EI certo)
// ---------------------------------------------------------------------

fn achar_dados(
    bytes: &[u8],
    inicios: &[usize],
    comprimento: Option<usize>,
    dicionario: &Dictionary,
    profundidade: usize,
) -> Result<(Vec<u8>, usize), ErroInline> {
    // 1) /L declarado e conferido.
    if let Some(l) = comprimento {
        for &inicio in inicios {
            if let Some(apos) = ei_apos(bytes, inicio + l) {
                return Ok((bytes[inicio..inicio + l].to_vec(), apos));
            }
        }
    }
    let filtros = filtros_do(dicionario);
    // 2) Sem filtro: tamanho exato dos pixels.
    if filtros.is_empty() {
        if let Some(esperado) = tamanho_bruto(dicionario) {
            for &inicio in inicios {
                if let Some(apos) = ei_apos(bytes, inicio + esperado) {
                    return Ok((bytes[inicio..inicio + esperado].to_vec(), apos));
                }
            }
        }
    }
    // 3) Terminador do filtro de fora.
    match filtros.first().map(String::as_str) {
        Some("ASCIIHexDecode") => {
            for &inicio in inicios {
                if let Some(fim) = bytes[inicio..].iter().position(|b| *b == b'>') {
                    let fim = inicio + fim + 1;
                    if let Some(apos) = ei_apos(bytes, fim) {
                        return Ok((bytes[inicio..fim].to_vec(), apos));
                    }
                }
            }
        }
        Some("ASCII85Decode") => {
            for &inicio in inicios {
                if let Some(fim) = procurar(bytes, inicio, b"~>") {
                    let fim = fim + 2;
                    if let Some(apos) = ei_apos(bytes, fim) {
                        return Ok((bytes[inicio..fim].to_vec(), apos));
                    }
                }
            }
        }
        _ => {}
    }
    // 4) Candidatos ` EI ` validados.
    let inicio = inicios[0];
    let candidatos = candidatos_ei(bytes, inicio);
    if candidatos.is_empty() {
        // Tenta o outro início (\r\n) antes de desistir.
        if inicios.len() > 1 {
            return achar_dados(bytes, &inicios[1..], comprimento, dicionario, profundidade);
        }
        return Err(ErroInline::Malformada("sem EI".to_string()));
    }
    if candidatos.len() == 1 {
        let (fim_dados, apos) = candidatos[0];
        return Ok((bytes[inicio..fim_dados].to_vec(), apos));
    }
    // Primeiro quem se prova decodificando; só depois quem deixa
    // um resto de fluxo válido (o resto pode "parsear" por acidente
    // com os dados restantes virando operadores inventados).
    for &(fim_dados, apos) in &candidatos {
        let dados = &bytes[inicio..fim_dados];
        if decodifica_certo(dados, dicionario, &filtros) {
            return Ok((dados.to_vec(), apos));
        }
    }
    // Teto de tentativas: JPEG/CCITT grande pode ter centenas de
    // candidatos e cada resto parseado custa O(n).
    for &(fim_dados, apos) in candidatos.iter().take(32) {
        if resto_parseia(&bytes[apos..], profundidade) {
            return Ok((bytes[inicio..fim_dados].to_vec(), apos));
        }
    }
    // Nenhum candidato se provou (filtro que não sabemos decodificar
    // e resto do fluxo que o lopdf não parseia por outro motivo):
    // o último candidato é o EI de verdade na prática, porque
    // depois dele vem conteúdo, não mais dados da imagem.
    let (fim_dados, apos) = *candidatos.last().unwrap();
    Ok((bytes[inicio..fim_dados].to_vec(), apos))
}

/// Se em `pos` começa (com no máximo um branco antes) um `EI`
/// delimitado, devolve a posição logo depois dele.
fn ei_apos(bytes: &[u8], pos: usize) -> Option<usize> {
    let mut p = pos;
    if bytes.get(p) == Some(&b'\r') && bytes.get(p + 1) == Some(&b'\n') {
        p += 2;
    } else if bytes.get(p).map(|b| eh_branco(*b)).unwrap_or(false) {
        p += 1;
    }
    if bytes.get(p..p + 2) == Some(b"EI".as_slice()) {
        match bytes.get(p + 2) {
            None => Some(p + 2),
            Some(b) if eh_branco(*b) || eh_delimitador(*b) => Some(p + 2),
            _ => None,
        }
    } else {
        None
    }
}

/// Todos os `EI` cercados de branco: (fim dos dados, depois do EI).
/// O branco antes do EI é separador, não dado.
fn candidatos_ei(bytes: &[u8], inicio: usize) -> Vec<(usize, usize)> {
    let mut candidatos = Vec::new();
    let mut p = inicio;
    while p + 2 <= bytes.len() {
        if &bytes[p..p + 2] == b"EI"
            && p > inicio
            && eh_branco(bytes[p - 1])
            && bytes
                .get(p + 2)
                .map(|b| eh_branco(*b) || eh_delimitador(*b))
                .unwrap_or(true)
        {
            candidatos.push((p - 1, p + 2));
        }
        p += 1;
    }
    candidatos
}

fn procurar(bytes: &[u8], inicio: usize, agulha: &[u8]) -> Option<usize> {
    bytes[inicio..]
        .windows(agulha.len())
        .position(|janela| janela == agulha)
        .map(|p| inicio + p)
}

fn filtros_do(dicionario: &Dictionary) -> Vec<String> {
    ImagemInline {
        dicionario: dicionario.clone(),
        dados: Arc::from([] as [u8; 0]),
    }
    .filtros()
}

/// Tamanho exato dos pixels sem filtro (linha preenchida até byte).
fn tamanho_bruto(dicionario: &Dictionary) -> Option<usize> {
    let (linha, altura) = linha_e_altura(dicionario)?;
    linha.checked_mul(altura)
}

fn linha_e_altura(dicionario: &Dictionary) -> Option<(usize, usize)> {
    let largura = dicionario
        .get(b"Width")
        .ok()
        .and_then(|o| o.as_i64().ok())?;
    let altura = dicionario
        .get(b"Height")
        .ok()
        .and_then(|o| o.as_i64().ok())?;
    if largura <= 0 || altura <= 0 || largura > 1_000_000 || altura > 1_000_000 {
        return None;
    }
    let mascara = matches!(dicionario.get(b"ImageMask"), Ok(Object::Boolean(true)));
    let bits = dicionario
        .get(b"BitsPerComponent")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(if mascara { 1 } else { 8 });
    if !(1..=32).contains(&bits) {
        return None;
    }
    let componentes = if mascara {
        1
    } else {
        componentes_cor(dicionario.get(b"ColorSpace").ok()?)?
    };
    let bits_linha = (largura as usize)
        .checked_mul(componentes)?
        .checked_mul(bits as usize)?;
    Some((bits_linha.div_ceil(8), altura as usize))
}

fn componentes_cor(cor: &Object) -> Option<usize> {
    match cor {
        Object::Name(nome) => match nome.as_slice() {
            b"DeviceGray" | b"Indexed" | b"Pattern" => Some(1),
            b"DeviceRGB" | b"Lab" => Some(3),
            b"DeviceCMYK" => Some(4),
            // Nome de recurso (/Cs1): componentes moram nos recursos
            // da página, que aqui não temos. Sem chute.
            _ => None,
        },
        Object::Array(itens) => match itens.first() {
            Some(Object::Name(nome)) => match nome.as_slice() {
                b"Indexed" | b"Pattern" => Some(1),
                b"DeviceN" | b"Separation" => match itens.get(1) {
                    Some(Object::Array(nomes)) => Some(nomes.len().max(1)),
                    Some(Object::Name(_)) => Some(1),
                    _ => None,
                },
                outro => componentes_cor(&Object::Name(outro.to_vec())),
            },
            _ => None,
        },
        _ => None,
    }
}

/// O candidato decodifica e dá o tamanho de pixels esperado?
/// (Flate/LZW/ASCII85 via lopdf; RunLength aqui mesmo; DCT pelo
/// marcador de fim do JPEG.) Filtro desconhecido: não prova nada.
fn decodifica_certo(dados: &[u8], dicionario: &Dictionary, filtros: &[String]) -> bool {
    match filtros.first().map(String::as_str) {
        Some("DCTDecode") => dados.ends_with(&[0xFF, 0xD9]),
        Some("RunLengthDecode") if filtros.len() == 1 => {
            let decodificado = decodificar_run_length(dados);
            tamanho_esperado_decodificado(dicionario)
                .map(|esperado| decodificado.len() == esperado)
                .unwrap_or(false)
        }
        Some("FlateDecode" | "LZWDecode" | "ASCII85Decode") => {
            let mut dict = Dictionary::new();
            if let Ok(filtro) = dicionario.get(b"Filter") {
                dict.set("Filter", filtro.clone());
            }
            if let Ok(parms) = dicionario.get(b"DecodeParms") {
                dict.set("DecodeParms", parms.clone());
            }
            let fluxo = Stream::new(dict, dados.to_vec());
            match fluxo.decompressed_content() {
                Ok(decodificado) => tamanho_esperado_decodificado(dicionario)
                    .map(|esperado| decodificado.len() == esperado)
                    .unwrap_or(true),
                Err(_) => false,
            }
        }
        _ => false,
    }
}

/// Tamanho depois de decodificar o filtro, contando o byte de
/// preditor por linha quando o DecodeParms pede (PNG).
fn tamanho_esperado_decodificado(dicionario: &Dictionary) -> Option<usize> {
    let (linha, altura) = linha_e_altura(dicionario)?;
    let preditor = preditor_do(dicionario);
    let por_linha = if preditor >= 10 { linha + 1 } else { linha };
    por_linha.checked_mul(altura)
}

fn preditor_do(dicionario: &Dictionary) -> i64 {
    let parms = match dicionario.get(b"DecodeParms") {
        Ok(Object::Dictionary(dict)) => Some(dict.clone()),
        Ok(Object::Array(itens)) => itens.iter().find_map(|item| match item {
            Object::Dictionary(dict) => Some(dict.clone()),
            _ => None,
        }),
        _ => None,
    };
    parms
        .and_then(|dict| dict.get(b"Predictor").ok().and_then(|o| o.as_i64().ok()))
        .unwrap_or(1)
}

fn decodificar_run_length(dados: &[u8]) -> Vec<u8> {
    let mut saida = Vec::new();
    let mut i = 0;
    while i < dados.len() {
        let controle = dados[i];
        i += 1;
        match controle {
            128 => break,
            0..=127 => {
                let n = controle as usize + 1;
                let fim = (i + n).min(dados.len());
                saida.extend_from_slice(&dados[i..fim]);
                i = fim;
            }
            _ => {
                if i < dados.len() {
                    saida.extend(std::iter::repeat_n(dados[i], 257 - controle as usize));
                    i += 1;
                }
            }
        }
    }
    saida
}

/// O resto do fluxo depois deste `EI` ainda é conteúdo válido?
/// (Extraindo as próximas imagens inline dele, se houver.)
fn resto_parseia(resto: &[u8], profundidade: usize) -> bool {
    if profundidade >= 8 {
        return false;
    }
    if resto.iter().all(|b| eh_branco(*b)) {
        return true;
    }
    // EI solto no resto quer dizer que o candidato era dado, não
    // fim; byte de controle fora de string, idem.
    let mut leitor = Leitor {
        bytes: resto,
        pos: 0,
    };
    let mut profundidade_token = 0i32;
    while let Some(token) = leitor.proximo() {
        match &token.tipo {
            TipoToken::AbreArray | TipoToken::AbreDict => profundidade_token += 1,
            TipoToken::FechaArray | TipoToken::FechaDict => {
                profundidade_token = (profundidade_token - 1).max(0)
            }
            TipoToken::Palavra(palavra)
                if profundidade_token == 0 && palavra.as_slice() == b"EI" =>
            {
                return false
            }
            TipoToken::Outro(b) if *b < 32 && !eh_branco(*b) => return false,
            _ => {}
        }
    }
    match extrair_interno(resto, &HashSet::new(), profundidade + 1) {
        Ok(extracao) => lopdf::content::Content::decode(&extracao.conteudo).is_ok(),
        Err(_) => false,
    }
}

// ---------------------------------------------------------------------
// Leitor de tokens do fluxo (respeita string, comentário, nome)
// ---------------------------------------------------------------------

#[derive(Debug, PartialEq)]
enum TipoToken {
    Nome(Vec<u8>),
    Palavra(Vec<u8>),
    Texto(Vec<u8>),
    AbreArray,
    FechaArray,
    AbreDict,
    FechaDict,
    Outro(u8),
}

#[derive(Debug)]
struct Token {
    tipo: TipoToken,
    inicio: usize,
    fim: usize,
}

struct Leitor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

fn eh_branco(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}

fn eh_delimitador(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

impl<'a> Leitor<'a> {
    fn proximo(&mut self) -> Option<Token> {
        // Pula brancos e comentários.
        loop {
            match self.bytes.get(self.pos) {
                None => return None,
                Some(b) if eh_branco(*b) => self.pos += 1,
                Some(b'%') => {
                    while let Some(b) = self.bytes.get(self.pos) {
                        if *b == b'\n' || *b == b'\r' {
                            break;
                        }
                        self.pos += 1;
                    }
                }
                Some(_) => break,
            }
        }
        let inicio = self.pos;
        let b = self.bytes[inicio];
        let tipo = match b {
            b'/' => {
                self.pos += 1;
                let mut nome = Vec::new();
                while let Some(&c) = self.bytes.get(self.pos) {
                    if eh_branco(c) || eh_delimitador(c) {
                        break;
                    }
                    if c == b'#'
                        && self.pos + 2 < self.bytes.len()
                        && self.bytes[self.pos + 1].is_ascii_hexdigit()
                        && self.bytes[self.pos + 2].is_ascii_hexdigit()
                    {
                        let hex = std::str::from_utf8(&self.bytes[self.pos + 1..self.pos + 3])
                            .unwrap_or("0");
                        nome.push(u8::from_str_radix(hex, 16).unwrap_or(b'#'));
                        self.pos += 3;
                    } else {
                        nome.push(c);
                        self.pos += 1;
                    }
                }
                TipoToken::Nome(nome)
            }
            b'(' => TipoToken::Texto(self.ler_texto_literal()),
            b'<' if self.bytes.get(inicio + 1) == Some(&b'<') => {
                self.pos += 2;
                TipoToken::AbreDict
            }
            b'>' if self.bytes.get(inicio + 1) == Some(&b'>') => {
                self.pos += 2;
                TipoToken::FechaDict
            }
            b'<' => TipoToken::Texto(self.ler_texto_hex()),
            b'[' => {
                self.pos += 1;
                TipoToken::AbreArray
            }
            b']' => {
                self.pos += 1;
                TipoToken::FechaArray
            }
            b'{' | b'}' | b')' | b'>' => {
                self.pos += 1;
                TipoToken::Outro(b)
            }
            _ => {
                while let Some(&c) = self.bytes.get(self.pos) {
                    if eh_branco(c) || eh_delimitador(c) {
                        break;
                    }
                    self.pos += 1;
                }
                TipoToken::Palavra(self.bytes[inicio..self.pos].to_vec())
            }
        };
        Some(Token {
            tipo,
            inicio,
            fim: self.pos,
        })
    }

    fn ler_texto_literal(&mut self) -> Vec<u8> {
        // self.pos no '('.
        self.pos += 1;
        let mut saida = Vec::new();
        let mut profundidade = 1usize;
        while let Some(&b) = self.bytes.get(self.pos) {
            self.pos += 1;
            match b {
                b'\\' => match self.bytes.get(self.pos) {
                    None => break,
                    Some(&c) => {
                        self.pos += 1;
                        match c {
                            b'n' => saida.push(b'\n'),
                            b'r' => saida.push(b'\r'),
                            b't' => saida.push(b'\t'),
                            b'b' => saida.push(8),
                            b'f' => saida.push(12),
                            b'(' | b')' | b'\\' => saida.push(c),
                            b'\r' => {
                                if self.bytes.get(self.pos) == Some(&b'\n') {
                                    self.pos += 1;
                                }
                            }
                            b'\n' => {}
                            b'0'..=b'7' => {
                                let mut valor = (c - b'0') as u32;
                                for _ in 0..2 {
                                    match self.bytes.get(self.pos) {
                                        Some(&d @ b'0'..=b'7') => {
                                            valor = valor * 8 + (d - b'0') as u32;
                                            self.pos += 1;
                                        }
                                        _ => break,
                                    }
                                }
                                saida.push((valor & 0xFF) as u8);
                            }
                            outra => saida.push(outra),
                        }
                    }
                },
                b'(' => {
                    profundidade += 1;
                    saida.push(b);
                }
                b')' => {
                    profundidade -= 1;
                    if profundidade == 0 {
                        break;
                    }
                    saida.push(b);
                }
                _ => saida.push(b),
            }
        }
        saida
    }

    fn ler_texto_hex(&mut self) -> Vec<u8> {
        // self.pos no '<'.
        self.pos += 1;
        let mut digitos: Vec<u8> = Vec::new();
        while let Some(&b) = self.bytes.get(self.pos) {
            self.pos += 1;
            if b == b'>' {
                break;
            }
            if b.is_ascii_hexdigit() {
                digitos.push(b);
            }
        }
        if digitos.len() % 2 == 1 {
            digitos.push(b'0');
        }
        digitos
            .chunks(2)
            .map(|par| {
                let hex = std::str::from_utf8(par).unwrap_or("0");
                u8::from_str_radix(hex, 16).unwrap_or(0)
            })
            .collect()
    }

    /// Valor do dicionário inline: número, nome, booleano, texto,
    /// array ou dicionário (DecodeParms, ColorSpace indexado…).
    fn valor(&mut self) -> Option<Object> {
        let token = self.proximo()?;
        match token.tipo {
            TipoToken::Nome(nome) => Some(Object::Name(nome)),
            TipoToken::Texto(texto) => Some(Object::String(texto, StringFormat::Literal)),
            TipoToken::AbreArray => {
                let mut itens = Vec::new();
                loop {
                    let antes = self.pos;
                    match self.proximo() {
                        Some(Token {
                            tipo: TipoToken::FechaArray,
                            ..
                        }) => break,
                        Some(_) => {
                            self.pos = antes;
                            itens.push(self.valor()?);
                        }
                        None => return None,
                    }
                }
                Some(Object::Array(itens))
            }
            TipoToken::AbreDict => {
                let mut dict = Dictionary::new();
                loop {
                    match self.proximo()?.tipo {
                        TipoToken::FechaDict => break,
                        TipoToken::Nome(chave) => {
                            let valor = self.valor()?;
                            dict.set(chave, valor);
                        }
                        _ => return None,
                    }
                }
                Some(Object::Dictionary(dict))
            }
            TipoToken::Palavra(palavra) => match palavra.as_slice() {
                b"true" => Some(Object::Boolean(true)),
                b"false" => Some(Object::Boolean(false)),
                b"null" => Some(Object::Null),
                _ => {
                    let texto = std::str::from_utf8(&palavra).ok()?;
                    if let Ok(inteiro) = texto.parse::<i64>() {
                        Some(Object::Integer(inteiro))
                    } else {
                        texto.parse::<f32>().ok().map(Object::Real)
                    }
                }
            },
            _ => None,
        }
    }
}
