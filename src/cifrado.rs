//! PDF cifrado (handler padrão): descriptografar em memória,
//! respeitar permissão e recifrar a cópia com a mesma senha e as
//! mesmas permissões — ou sem senha, só por escolha explícita.
//!
//! O que o lopdf 0.34 oferece: só descriptografar RC4 V1/V2
//! R2/R3 com a senha do usuário (`Document::decrypt`), sem senha
//! de dono, sem AES e sem cifrar de volta. O motor PDFium descriptografa
//! tudo pra exibir, mas não entrega os objetos pra reescrever. Então o algoritmo
//! padrão inteiro mora aqui, sem crate nova (Cargo.toml é fronteira
//! de outra frente): MD5, SHA-256/384/512, AES-128/256 e RC4
//! implementados neste módulo, com vetores de teste conhecidos.
//!
//! Suportado, provado em `tests/inline_cifrado.rs`:
//! - V1/V2, R2–R4: RC4 40–128 bits, senha de usuário e de dono;
//! - V4, R4: filtros de criptografia (`/CF`) RC4 (`/V2`) e
//!   AES-128 CBC (`/AESV2`), filtros separados pra fluxo, texto e
//!   anexos (`/StmF`, `/StrF`, `/EFF`), inclusive `/Identity`;
//! - V5, R5/R6: AES-256 CBC (`/AESV3`), `/Perms` conferido;
//! - `/EncryptMetadata false` respeitado nos dois sentidos;
//! - objetos em `/ObjStm` de documento cifrado são expandidos
//!   depois de descriptografar (o lopdf os perde na leitura).
//!
//! Recifrar reutiliza a mesma chave de arquivo e o mesmo
//! dicionário `/Encrypt`: senha de usuário, senha de dono (mesmo
//! sem conhecê-la) e permissões continuam exatamente as do
//! original. Tirar a senha é escolha explícita de quem chama
//! ([`EscolhaProtecao::SemSenha`]) e exige senha de dono ou
//! permissão de copiar — senão seria furar a proteção do dono.
//!
//! A senha nunca é guardada em configuração, log ou arquivo: vive
//! só como parâmetro e nas chaves derivadas em memória, zeradas
//! ao sair de escopo.

use crate::modelo::Modo;
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::fmt;

mod carregamento;
pub use carregamento::*;
mod autenticacao;
pub use autenticacao::*;
mod transformacao;
use transformacao::*;
mod nova_protecao;
pub use nova_protecao::*;
mod primitivas;
pub use primitivas::*;

// ---------------------------------------------------------------------
// Tipos públicos
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlgoritmoCifra {
    /// Fluxo e texto em claro; só anexo pode estar cifrado.
    Nenhum,
    Rc4,
    AesV2,
    AesV3,
}

impl AlgoritmoCifra {
    pub fn nome(&self) -> &'static str {
        match self {
            AlgoritmoCifra::Nenhum => "sem cifra",
            AlgoritmoCifra::Rc4 => "RC4",
            AlgoritmoCifra::AesV2 => "AESV2 (AES-128)",
            AlgoritmoCifra::AesV3 => "AESV3 (AES-256)",
        }
    }
}

/// Permissões do `/P`, nos bits da norma (não nos do Poppler).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permissoes {
    bruto: i32,
}

impl Permissoes {
    pub const IMPRIMIR: i32 = 0x04;
    pub const MODIFICAR: i32 = 0x08;
    pub const COPIAR: i32 = 0x10;
    pub const ANOTAR_E_PREENCHER: i32 = 0x20;
    pub const PREENCHER: i32 = 0x100;
    pub const EXTRAIR_ACESSIBILIDADE: i32 = 0x200;
    pub const MONTAR: i32 = 0x400;
    pub const IMPRIMIR_ALTA: i32 = 0x800;

    pub fn de_bruto(bruto: i32) -> Self {
        Self { bruto }
    }

    /// Só os bits dados (o resto no padrão da norma).
    pub fn somente(bits: i32) -> Self {
        Self {
            bruto: (0xFFFF_F0C0_u32 as i32) | bits,
        }
    }

    pub fn todas() -> Self {
        Self { bruto: -4 }
    }

    pub fn nenhuma() -> Self {
        Self::somente(0)
    }

    pub fn bruto(&self) -> i32 {
        self.bruto
    }

    fn tem(&self, bit: i32) -> bool {
        self.bruto & bit != 0
    }

    pub fn pode_imprimir(&self) -> bool {
        self.tem(Self::IMPRIMIR)
    }

    pub fn pode_modificar(&self) -> bool {
        self.tem(Self::MODIFICAR)
    }

    pub fn pode_copiar(&self) -> bool {
        self.tem(Self::COPIAR)
    }

    pub fn pode_anotar(&self) -> bool {
        self.tem(Self::ANOTAR_E_PREENCHER)
    }

    /// Preencher formulário: bit próprio, o de anotar (que na norma
    /// inclui preencher) ou o de modificar.
    pub fn pode_preencher(&self) -> bool {
        self.pode_modificar() || self.tem(Self::ANOTAR_E_PREENCHER) || self.tem(Self::PREENCHER)
    }
}

impl Default for Permissoes {
    fn default() -> Self {
        Self::todas()
    }
}

/// O que fazer com a proteção na cópia. O padrão é recifrar com a
/// mesma senha/permissões; sem senha, só pedindo explicitamente.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EscolhaProtecao {
    #[default]
    RecifrarMesmaSenha,
    SemSenha,
}

/// O que de fato aconteceu com a proteção da cópia salva.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProtecaoAplicada {
    #[default]
    NaoCifrado,
    Recifrada,
    RemovidaExplicita,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErroCifrado {
    /// Documento não é cifrado (nada a descriptografar).
    NaoCifrado,
    /// É cifrado e a senha dada (ou vazia) não abre: falta pedir.
    SenhaNecessaria,
    /// Senha dada não é nem a do usuário nem a do dono.
    SenhaIncorreta,
    /// A permissão do PDF proíbe a alteração pedida neste modo.
    SemPermissao { modo: Modo, precisa_modificar: bool },
    /// Cópia sem senha pedida sem senha de dono e sem permissão
    /// de copiar: removeria a proteção do dono.
    SemSenhaExigeDono,
    /// Esquema fora do handler padrão suportado (ex.: certificado).
    NaoSuportado(String),
    /// Dicionário de criptografia quebrado/incompleto.
    Malformado(String),
}

impl fmt::Display for ErroCifrado {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErroCifrado::NaoCifrado => write!(f, "este PDF não é cifrado"),
            ErroCifrado::SenhaNecessaria => {
                write!(f, "este PDF é protegido por senha; digite a senha dele")
            }
            ErroCifrado::SenhaIncorreta => write!(f, "senha incorreta pra este PDF"),
            ErroCifrado::SemPermissao { .. } => write!(
                f,
                "este PDF não permite essa alteração; respeitando a permissão dele, não vou salvar a cópia"
            ),
            ErroCifrado::SemSenhaExigeDono => write!(
                f,
                "pra salvar a cópia sem senha é preciso a senha do dono (ou permissão de copiar)"
            ),
            ErroCifrado::NaoSuportado(motivo) => {
                write!(f, "proteção deste PDF não suportada: {motivo}")
            }
            ErroCifrado::Malformado(motivo) => {
                write!(f, "proteção deste PDF ilegível: {motivo}")
            }
        }
    }
}

impl std::error::Error for ErroCifrado {}

/// O que dá pra saber da proteção sem a senha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoCifrado {
    pub algoritmo: AlgoritmoCifra,
    pub versao: i64,
    pub revisao: i64,
    pub permissoes: Permissoes,
    pub criptografa_metadados: bool,
}

/// Proteção do original depois de autenticar e descriptografar em
/// memória: guarda a chave e o dicionário `/Encrypt` pra recifrar
/// a cópia idêntica em senha/permissão. Nunca vai pra disco.
pub struct ProtecaoOriginal {
    chave: Vec<u8>,
    dicionario: Dictionary,
    objeto: Option<ObjectId>,
    info: InfoCifrado,
    eh_dono: bool,
    filtro_fluxo: Filtro,
    filtro_texto: Filtro,
    filtro_anexos: Filtro,
}

impl fmt::Debug for ProtecaoOriginal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProtecaoOriginal")
            .field("info", &self.info)
            .field("eh_dono", &self.eh_dono)
            .field("chave", &"<oculta>")
            .finish()
    }
}

impl Drop for ProtecaoOriginal {
    fn drop(&mut self) {
        zerar(&mut self.chave);
    }
}

impl ProtecaoOriginal {
    pub fn info(&self) -> InfoCifrado {
        self.info
    }

    /// A senha dada era a do dono (permissão total).
    pub fn eh_dono(&self) -> bool {
        self.eh_dono
    }

    pub fn permissoes(&self) -> Permissoes {
        self.info.permissoes
    }

    /// Pode salvar neste modo? `precisa_modificar` é o que o
    /// estado de fato faz (bloco editado, imagem original mexida),
    /// que manda mais que o modo da tela.
    pub fn conferir_permissao(
        &self,
        modo: Modo,
        precisa_modificar: bool,
    ) -> Result<(), ErroCifrado> {
        if self.eh_dono {
            return Ok(());
        }
        let permissoes = self.info.permissoes;
        let pode = if precisa_modificar || modo == Modo::Editar {
            permissoes.pode_modificar()
        } else {
            permissoes.pode_preencher()
        };
        if pode {
            Ok(())
        } else {
            Err(ErroCifrado::SemPermissao {
                modo,
                precisa_modificar: precisa_modificar || modo == Modo::Editar,
            })
        }
    }

    /// Cópia sem senha só com senha de dono ou permissão de copiar.
    pub fn conferir_remocao(&self) -> Result<(), ErroCifrado> {
        if self.eh_dono || self.info.permissoes.pode_copiar() {
            Ok(())
        } else {
            Err(ErroCifrado::SemSenhaExigeDono)
        }
    }
}

fn zerar(bytes: &mut [u8]) {
    for b in bytes.iter_mut() {
        *b = 0;
    }
    std::hint::black_box(bytes);
}

// ---------------------------------------------------------------------
// Leitura do dicionário /Encrypt
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filtro {
    Nenhum,
    Rc4,
    AesV2,
    AesV3,
}

impl Filtro {
    fn algoritmo(&self) -> Option<AlgoritmoCifra> {
        match self {
            Filtro::Nenhum => None,
            Filtro::Rc4 => Some(AlgoritmoCifra::Rc4),
            Filtro::AesV2 => Some(AlgoritmoCifra::AesV2),
            Filtro::AesV3 => Some(AlgoritmoCifra::AesV3),
        }
    }
}

struct DicionarioCifra {
    dict: Dictionary,
    objeto: Option<ObjectId>,
    versao: i64,
    revisao: i64,
    permissoes: Permissoes,
    criptografa_metadados: bool,
    filtro_fluxo: Filtro,
    filtro_texto: Filtro,
    filtro_anexos: Filtro,
    comprimento_chave: usize,
}

fn dicionario_cifra(doc: &Document) -> Result<Option<DicionarioCifra>, ErroCifrado> {
    let Ok(encrypt) = doc.trailer.get(b"Encrypt") else {
        return Ok(None);
    };
    let (dict, objeto) = match encrypt {
        Object::Reference(id) => {
            let dict = doc
                .get_object(*id)
                .and_then(|o| o.as_dict().cloned())
                .map_err(|_| ErroCifrado::Malformado("/Encrypt ilegível".to_string()))?;
            (dict, Some(*id))
        }
        Object::Dictionary(dict) => (dict.clone(), None),
        _ => return Err(ErroCifrado::Malformado("/Encrypt inválido".to_string())),
    };
    if let Ok(filtro) = dict.get(b"Filter").and_then(|o| o.as_name())
        && filtro != b"Standard"
    {
        return Err(ErroCifrado::NaoSuportado(format!(
            "handler {} (só o padrão, de senha)",
            String::from_utf8_lossy(filtro)
        )));
    }
    if dict.get(b"SubFilter").is_ok() {
        return Err(ErroCifrado::NaoSuportado(
            "proteção por certificado (SubFilter)".to_string(),
        ));
    }
    let versao = inteiro(&dict, b"V").unwrap_or(0);
    let revisao =
        inteiro(&dict, b"R").ok_or_else(|| ErroCifrado::Malformado("sem /R".to_string()))?;
    if !(1..=5).contains(&versao) || versao == 3 {
        return Err(ErroCifrado::NaoSuportado(format!("V={versao}")));
    }
    if !(2..=6).contains(&revisao) || (versao == 5 && revisao < 5) || (versao < 5 && revisao > 4) {
        return Err(ErroCifrado::NaoSuportado(format!("V={versao} R={revisao}")));
    }
    let permissoes = Permissoes::de_bruto(
        inteiro(&dict, b"P").ok_or_else(|| ErroCifrado::Malformado("sem /P".to_string()))? as i32,
    );
    let criptografa_metadados = !matches!(dict.get(b"EncryptMetadata"), Ok(Object::Boolean(false)));
    let (filtro_fluxo, filtro_texto, filtro_anexos, comprimento_chave) = filtros(&dict, versao)?;
    Ok(Some(DicionarioCifra {
        dict,
        objeto,
        versao,
        revisao,
        permissoes,
        criptografa_metadados,
        filtro_fluxo,
        filtro_texto,
        filtro_anexos,
        comprimento_chave,
    }))
}

fn inteiro(dict: &Dictionary, chave: &[u8]) -> Option<i64> {
    dict.get(chave).ok().and_then(|o| o.as_i64().ok())
}

fn texto_do_dict(dict: &Dictionary, chave: &[u8]) -> Option<Vec<u8>> {
    match dict.get(chave) {
        Ok(Object::String(bytes, _)) => Some(bytes.clone()),
        _ => None,
    }
}

/// Filtros de fluxo/texto/anexos e comprimento da chave (bytes).
fn filtros(dict: &Dictionary, versao: i64) -> Result<(Filtro, Filtro, Filtro, usize), ErroCifrado> {
    if versao <= 2 {
        let bits = inteiro(dict, b"Length").unwrap_or(40);
        if !(40..=128).contains(&bits) || bits % 8 != 0 {
            return Err(ErroCifrado::Malformado(format!("/Length {bits} bits")));
        }
        return Ok((Filtro::Rc4, Filtro::Rc4, Filtro::Rc4, (bits / 8) as usize));
    }
    // V4/V5: filtros nomeados em /CF.
    let cf = match dict.get(b"CF") {
        Ok(Object::Dictionary(cf)) => cf.clone(),
        _ => Dictionary::new(),
    };
    let resolver = |nome: &[u8]| -> Result<(Filtro, Option<usize>), ErroCifrado> {
        if nome == b"Identity" {
            return Ok((Filtro::Nenhum, None));
        }
        let entrada = match cf.get(nome) {
            Ok(Object::Dictionary(entrada)) => entrada.clone(),
            _ => {
                return Err(ErroCifrado::Malformado(format!(
                    "filtro {} sem entrada em /CF",
                    String::from_utf8_lossy(nome)
                )));
            }
        };
        if let Ok(evento) = entrada.get(b"AuthEvent").and_then(|o| o.as_name())
            && evento != b"DocOpen"
            && evento != b"EFOpen"
        {
            return Err(ErroCifrado::NaoSuportado(format!(
                "AuthEvent {}",
                String::from_utf8_lossy(evento)
            )));
        }
        let filtro = match entrada.get(b"CFM").and_then(|o| o.as_name()) {
            Ok(b"None") => Filtro::Nenhum,
            Ok(b"V2") => Filtro::Rc4,
            Ok(b"AESV2") => Filtro::AesV2,
            Ok(b"AESV3") => Filtro::AesV3,
            Ok(outro) => {
                return Err(ErroCifrado::NaoSuportado(format!(
                    "CFM {}",
                    String::from_utf8_lossy(outro)
                )));
            }
            Err(_) => Filtro::Nenhum,
        };
        // /Length do filtro é em bytes; produtor descuidado escreve
        // em bits — acima de 32 só pode ser bits.
        let comprimento = inteiro(&entrada, b"Length")
            .map(|l| if l > 32 { (l / 8) as usize } else { l as usize });
        Ok((filtro, comprimento))
    };
    let nome = |chave: &[u8]| -> Vec<u8> {
        dict.get(chave)
            .and_then(|o| o.as_name())
            .map(|n| n.to_vec())
            .unwrap_or_else(|_| b"Identity".to_vec())
    };
    let (filtro_fluxo, comp_fluxo) = resolver(&nome(b"StmF"))?;
    let (filtro_texto, comp_texto) = resolver(&nome(b"StrF"))?;
    let (filtro_anexos, _) = if dict.get(b"EFF").is_ok() {
        resolver(&nome(b"EFF"))?
    } else {
        (filtro_fluxo, comp_fluxo)
    };
    for filtro in [filtro_fluxo, filtro_texto, filtro_anexos] {
        match (versao, filtro) {
            (4, Filtro::AesV3) => {
                return Err(ErroCifrado::NaoSuportado(
                    "AESV3 em V4 (é do V5)".to_string(),
                ));
            }
            (5, Filtro::Rc4 | Filtro::AesV2) => {
                return Err(ErroCifrado::NaoSuportado("filtro antigo em V5".to_string()));
            }
            _ => {}
        }
    }
    let comprimento = if versao == 5 {
        32
    } else {
        comp_fluxo
            .or(comp_texto)
            .or_else(|| inteiro(dict, b"Length").map(|bits| (bits / 8) as usize))
            .unwrap_or(16)
    };
    if versao == 4 && !(5..=16).contains(&comprimento) {
        return Err(ErroCifrado::Malformado(format!(
            "chave de {comprimento} bytes"
        )));
    }
    if let (Some(a), Some(b)) = (comp_fluxo, comp_texto)
        && versao == 4
        && a != b
    {
        return Err(ErroCifrado::Malformado(
            "filtros com comprimentos de chave diferentes".to_string(),
        ));
    }
    Ok((filtro_fluxo, filtro_texto, filtro_anexos, comprimento))
}
