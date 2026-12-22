//! PDF cifrado (handler padrão): descriptografar em memória,
//! respeitar permissão e recifrar a cópia com a mesma senha e as
//! mesmas permissões — ou sem senha, só por escolha explícita.
//!
//! O que o lopdf 0.34 oferece: só descriptografar RC4 V1/V2
//! R2/R3 com a senha do usuário (`Document::decrypt`), sem senha
//! de dono, sem AES e sem cifrar de volta. O Poppler descriptografa
//! tudo pra exibir, mas não entrega os objetos. Então o algoritmo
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
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use std::collections::HashSet;
use std::fmt;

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
    if let Ok(filtro) = dict.get(b"Filter").and_then(|o| o.as_name()) {
        if filtro != b"Standard" {
            return Err(ErroCifrado::NaoSuportado(format!(
                "handler {} (só o padrão, de senha)",
                String::from_utf8_lossy(filtro)
            )));
        }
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
    let resolver =
        |nome: &[u8]| -> Result<(Filtro, Option<usize>), ErroCifrado> {
            if nome == b"Identity" {
                return Ok((Filtro::Nenhum, None));
            }
            let entrada = match cf.get(nome) {
                Ok(Object::Dictionary(entrada)) => entrada.clone(),
                _ => {
                    return Err(ErroCifrado::Malformado(format!(
                        "filtro {} sem entrada em /CF",
                        String::from_utf8_lossy(nome)
                    )))
                }
            };
            if let Ok(evento) = entrada.get(b"AuthEvent").and_then(|o| o.as_name()) {
                if evento != b"DocOpen" && evento != b"EFOpen" {
                    return Err(ErroCifrado::NaoSuportado(format!(
                        "AuthEvent {}",
                        String::from_utf8_lossy(evento)
                    )));
                }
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
                    )))
                }
                Err(_) => Filtro::Nenhum,
            };
            // /Length do filtro é em bytes; produtor descuidado escreve
            // em bits — acima de 32 só pode ser bits.
            let comprimento = inteiro(&entrada, b"Length").map(|l| {
                if l > 32 {
                    (l / 8) as usize
                } else {
                    l as usize
                }
            });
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
                ))
            }
            (5, Filtro::Rc4 | Filtro::AesV2) => {
                return Err(ErroCifrado::NaoSuportado("filtro antigo em V5".to_string()))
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
    if let (Some(a), Some(b)) = (comp_fluxo, comp_texto) {
        if versao == 4 && a != b {
            return Err(ErroCifrado::Malformado(
                "filtros com comprimentos de chave diferentes".to_string(),
            ));
        }
    }
    Ok((filtro_fluxo, filtro_texto, filtro_anexos, comprimento))
}

/// Informação da proteção sem senha; `None` se não é cifrado.
pub fn info(doc: &Document) -> Result<Option<InfoCifrado>, ErroCifrado> {
    Ok(dicionario_cifra(doc)?.map(|d| InfoCifrado {
        algoritmo: d
            .filtro_fluxo
            .algoritmo()
            .or_else(|| d.filtro_texto.algoritmo())
            .or_else(|| d.filtro_anexos.algoritmo())
            .unwrap_or(AlgoritmoCifra::Nenhum),
        versao: d.versao,
        revisao: d.revisao,
        permissoes: d.permissoes,
        criptografa_metadados: d.criptografa_metadados,
    }))
}

pub fn eh_cifrado(doc: &Document) -> bool {
    doc.trailer.get(b"Encrypt").is_ok()
}

/// Carrega o documento preservando `/ObjStm` cifrado: o reader do
/// lopdf tenta expandir o ObjStm na leitura, falha nos bytes
/// cifrados e descarta o objeto inteiro — com ele vão catálogo,
/// páginas ou Info que moram lá dentro. O filtro renomeia o tipo
/// do ObjStm que não abre pra `BPEObjStm`, o reader o mantém como
/// fluxo comum e [`descriptografar`] expande depois de abrir.
/// ObjStm em claro continua expandindo na leitura, como sempre.
pub fn carregar_documento(caminho: &std::path::Path) -> Result<Document, String> {
    carregar_filtrado(caminho, false)
}

/// Igual, mas pra LEITURA de estrutura (detecção): descarta os
/// bytes de imagem embutida, fonte embutida, anexo e metadados —
/// a detecção só precisa dos dicionários e do fluxo de conteúdo.
/// Num PDF escaneado de 182 MB isso corta o RSS da detecção de
/// ~2x o arquivo pra perto do buffer de leitura. NUNCA usar pra
/// salvar: a cópia sairia sem as imagens.
pub fn carregar_documento_leve(caminho: &std::path::Path) -> Result<Document, String> {
    carregar_filtrado(caminho, true)
}

fn carregar_filtrado(caminho: &std::path::Path, leve: bool) -> Result<Document, String> {
    fn filtrar(id: ObjectId, objeto: &mut Object, leve: bool) -> Option<(ObjectId, Object)> {
        if let Object::Stream(fluxo) = objeto {
            let tipo = fluxo
                .dict
                .get(b"Type")
                .and_then(|o| o.as_name())
                .map(|nome| nome.to_vec())
                .unwrap_or_default();
            if tipo == b"ObjStm" {
                let mut copia = fluxo.clone();
                if lopdf::ObjectStream::new(&mut copia).is_err() {
                    fluxo.dict.set("Type", Object::Name(b"BPEObjStm".to_vec()));
                }
            } else if leve {
                let subtipo = fluxo
                    .dict
                    .get(b"Subtype")
                    .and_then(|o| o.as_name())
                    .map(|nome| nome.to_vec())
                    .unwrap_or_default();
                let descartavel = subtipo == b"Image"
                    || tipo == b"EmbeddedFile"
                    || tipo == b"Metadata"
                    || fluxo.dict.get(b"Length1").is_ok();
                if descartavel {
                    fluxo.content = Vec::new();
                    fluxo.dict.set("Length", Object::Integer(0));
                }
            }
        }
        // O lopdf ignora o retorno pros objetos normais (insere o
        // próprio objeto) e só usa pros de dentro de ObjStm, que
        // nunca são fluxos. Clonar fluxo grande aqui duplicava o
        // documento inteiro na memória (RSS 2x o arquivo).
        match objeto {
            Object::Stream(fluxo) if fluxo.content.len() > 4096 => Some((id, Object::Null)),
            _ => Some((id, objeto.clone())),
        }
    }
    fn completo(id: ObjectId, objeto: &mut Object) -> Option<(ObjectId, Object)> {
        filtrar(id, objeto, false)
    }
    fn leve_fn(id: ObjectId, objeto: &mut Object) -> Option<(ObjectId, Object)> {
        filtrar(id, objeto, true)
    }
    let filtro: fn(ObjectId, &mut Object) -> Option<(ObjectId, Object)> =
        if leve { leve_fn } else { completo };
    Document::load_filtered(caminho, filtro).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------
// Autenticação e descriptografia
// ---------------------------------------------------------------------

/// Autentica com a senha (usuário ou dono) e descriptografa o
/// documento em memória, tirando o `/Encrypt` do trailer. A
/// proteção devolvida recifra a cópia depois ([`recifrar`]).
pub fn descriptografar(doc: &mut Document, senha: &str) -> Result<ProtecaoOriginal, ErroCifrado> {
    let dados = dicionario_cifra(doc)?.ok_or(ErroCifrado::NaoCifrado)?;
    let (chave, eh_dono) = autenticar(doc, &dados, senha)?;
    transformar(
        doc,
        &chave,
        &PlanoCifra {
            filtro_fluxo: dados.filtro_fluxo,
            filtro_texto: dados.filtro_texto,
            filtro_anexos: dados.filtro_anexos,
            objeto_encrypt: dados.objeto,
            criptografa_metadados: dados.criptografa_metadados,
            cifrar: false,
        },
    )?;
    doc.trailer.remove(b"Encrypt");
    Ok(ProtecaoOriginal {
        chave,
        dicionario: dados.dict.clone(),
        objeto: dados.objeto,
        info: InfoCifrado {
            algoritmo: dados
                .filtro_fluxo
                .algoritmo()
                .or_else(|| dados.filtro_texto.algoritmo())
                .or_else(|| dados.filtro_anexos.algoritmo())
                .unwrap_or(AlgoritmoCifra::Nenhum),
            versao: dados.versao,
            revisao: dados.revisao,
            permissoes: dados.permissoes,
            criptografa_metadados: dados.criptografa_metadados,
        },
        eh_dono,
        filtro_fluxo: dados.filtro_fluxo,
        filtro_texto: dados.filtro_texto,
        filtro_anexos: dados.filtro_anexos,
    })
}

/// Recifra o documento (já editado) com a mesma chave, o mesmo
/// dicionário `/Encrypt` e as mesmas permissões do original.
/// Chamar por último, logo antes de salvar.
pub fn recifrar(doc: &mut Document, protecao: &ProtecaoOriginal) -> Result<(), ErroCifrado> {
    if eh_cifrado(doc) {
        return Err(ErroCifrado::Malformado(
            "documento já cifrado; recifrar de novo corromperia".to_string(),
        ));
    }
    transformar(
        doc,
        &protecao.chave,
        &PlanoCifra {
            filtro_fluxo: protecao.filtro_fluxo,
            filtro_texto: protecao.filtro_texto,
            filtro_anexos: protecao.filtro_anexos,
            objeto_encrypt: protecao.objeto,
            criptografa_metadados: protecao.info.criptografa_metadados,
            cifrar: true,
        },
    )?;
    // Normaliza /Length de filtro escrito em bits (produtor
    // descuidado) pra bytes, que é o que a norma manda — a
    // cópia não herda o defeito que outros leitores recusam.
    let mut dicionario = protecao.dicionario.clone();
    let cf_original = match dicionario.get(b"CF") {
        Ok(Object::Dictionary(cf)) => Some(cf.clone()),
        _ => None,
    };
    if let Some(mut cf) = cf_original {
        for (_, entrada) in cf.iter_mut() {
            if let Object::Dictionary(entrada) = entrada {
                if let Some(comprimento) = inteiro(entrada, b"Length") {
                    if comprimento > 32 {
                        entrada.set("Length", Object::Integer(comprimento / 8));
                    }
                }
            }
        }
        dicionario.set("CF", Object::Dictionary(cf));
    }
    match protecao.objeto {
        Some(id) => {
            doc.objects.insert(id, Object::Dictionary(dicionario));
            if id.0 > doc.max_id {
                doc.max_id = id.0;
            }
            doc.trailer.set("Encrypt", Object::Reference(id));
        }
        None => {
            doc.trailer.set("Encrypt", Object::Dictionary(dicionario));
        }
    }
    Ok(())
}

fn autenticar(
    doc: &Document,
    dados: &DicionarioCifra,
    senha: &str,
) -> Result<(Vec<u8>, bool), ErroCifrado> {
    if dados.revisao <= 4 {
        autenticar_antigo(doc, dados, senha)
    } else {
        autenticar_aesv3(dados, senha)
    }
}

const PREENCHIMENTO: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

/// Senha R≤4 em bytes (PDFDocEncoding/Latin-1), preenchida a 32.
fn senha_preenchida(senha: &str) -> [u8; 32] {
    let mut bytes: Vec<u8> = Vec::new();
    for c in senha.chars() {
        let n = c as u32;
        if n <= 0xFF {
            bytes.push(n as u8);
        } else {
            // Especiais do PDFDocEncoding mais comuns.
            bytes.push(match c {
                '€' => 0xA0,
                '•' => 0xA5,
                '†' => 0xA6,
                '‡' => 0xA7,
                '…' => 0xA8,
                '—' => 0xA9,
                '–' => 0xAA,
                'ƒ' => 0xAB,
                '⁄' => 0xAC,
                '‹' => 0xAD,
                '›' => 0xAE,
                '−' => 0xAF,
                '“' => 0xB0,
                '”' => 0xB1,
                '‘' => 0xB2,
                '’' => 0xB3,
                '‚' => 0xB4,
                '„' => 0xB5,
                '™' => 0xB6,
                'ﬁ' => 0xB7,
                'ﬂ' => 0xB8,
                'Ł' => 0xB9,
                'Œ' => 0xBA,
                'Š' => 0xBB,
                'Ÿ' => 0xBC,
                'Ž' => 0xBD,
                'ı' => 0xBE,
                'ł' => 0xBF,
                'œ' => 0xC0,
                'š' => 0xC1,
                'ž' => 0xC2,
                _ => b'?',
            });
        }
    }
    // Senha truncada em 32 e completada com o início do
    // preenchimento padrão (não com a cauda dele).
    let mut saida = [0u8; 32];
    let n = bytes.len().min(32);
    saida[..n].copy_from_slice(&bytes[..n]);
    saida[n..].copy_from_slice(&PREENCHIMENTO[..32 - n]);
    zerar(&mut bytes);
    saida
}

fn id_arquivo(doc: &Document) -> Result<Vec<u8>, ErroCifrado> {
    match doc.trailer.get(b"ID") {
        Ok(Object::Array(itens)) => match itens.first() {
            Some(Object::String(bytes, _)) => Ok(bytes.clone()),
            _ => Err(ErroCifrado::Malformado("/ID ilegível".to_string())),
        },
        _ => Err(ErroCifrado::Malformado("sem /ID no trailer".to_string())),
    }
}

/// Chave de arquivo a partir da senha do usuário já preenchida.
fn chave_usuario(
    preenchida: &[u8; 32],
    o: &[u8],
    permissoes: Permissoes,
    id0: &[u8],
    dados: &DicionarioCifra,
) -> Vec<u8> {
    let mut entrada = Vec::with_capacity(32 + o.len() + 4 + id0.len() + 4);
    entrada.extend_from_slice(preenchida);
    entrada.extend_from_slice(o);
    entrada.extend_from_slice(&(permissoes.bruto() as u32).to_le_bytes());
    entrada.extend_from_slice(id0);
    if dados.revisao >= 4 && !dados.criptografa_metadados {
        entrada.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
    }
    let mut digest = primitivas::md5(&entrada);
    if dados.revisao >= 3 {
        for _ in 0..50 {
            digest = primitivas::md5(&digest[..dados.comprimento_chave]);
        }
    }
    zerar(&mut entrada);
    digest[..dados.comprimento_chave].to_vec()
}

/// Valor `/U` esperado pra uma chave (conferência da senha).
fn valor_u(chave: &[u8], id0: &[u8], revisao: i64) -> Vec<u8> {
    if revisao == 2 {
        primitivas::rc4(chave, &PREENCHIMENTO)
    } else {
        let mut entrada = Vec::with_capacity(32 + id0.len());
        entrada.extend_from_slice(&PREENCHIMENTO);
        entrada.extend_from_slice(id0);
        let mut valor = primitivas::md5(&entrada).to_vec();
        for i in 0..20u8 {
            let chave_i: Vec<u8> = chave.iter().map(|b| b ^ i).collect();
            valor = primitivas::rc4(&chave_i, &valor);
        }
        valor.extend_from_slice(&PREENCHIMENTO[..16]);
        valor
    }
}

/// Chave do dono (pra abrir o `/O`).
fn chave_dono(preenchida: &[u8; 32], dados: &DicionarioCifra) -> Vec<u8> {
    let mut digest = primitivas::md5(preenchida);
    if dados.revisao >= 3 {
        for _ in 0..50 {
            digest = primitivas::md5(&digest);
        }
    }
    digest[..dados.comprimento_chave].to_vec()
}

fn autenticar_antigo(
    doc: &Document,
    dados: &DicionarioCifra,
    senha: &str,
) -> Result<(Vec<u8>, bool), ErroCifrado> {
    let o = texto_do_dict(&dados.dict, b"O")
        .filter(|v| v.len() == 32)
        .ok_or_else(|| ErroCifrado::Malformado("/O ilegível".to_string()))?;
    let u = texto_do_dict(&dados.dict, b"U")
        .filter(|v| v.len() >= 32)
        .ok_or_else(|| ErroCifrado::Malformado("/U ilegível".to_string()))?;
    let id0 = id_arquivo(doc)?;
    let confere = |chave: &[u8]| valor_u(chave, &id0, dados.revisao)[..16] == u[..16];

    let preenchida = senha_preenchida(senha);
    // Dono primeiro: se a senha é a do dono (ou igual à do
    // usuário), a permissão é total.
    let chave_do_dono = chave_dono(&preenchida, dados);
    let mut recuperada = o.clone();
    if dados.revisao == 2 {
        recuperada = primitivas::rc4(&chave_do_dono, &recuperada);
    } else {
        for i in (0..20u8).rev() {
            let chave_i: Vec<u8> = chave_do_dono.iter().map(|b| b ^ i).collect();
            recuperada = primitivas::rc4(&chave_i, &recuperada);
        }
    }
    if recuperada.len() == 32 {
        let mut preenchida_usuario = [0u8; 32];
        preenchida_usuario.copy_from_slice(&recuperada);
        let chave = chave_usuario(&preenchida_usuario, &o, dados.permissoes, &id0, dados);
        if confere(&chave) {
            return Ok((chave, true));
        }
    }
    // Usuário.
    let chave = chave_usuario(&preenchida, &o, dados.permissoes, &id0, dados);
    if confere(&chave) {
        return Ok((chave, false));
    }
    Err(if senha.is_empty() {
        ErroCifrado::SenhaNecessaria
    } else {
        ErroCifrado::SenhaIncorreta
    })
}

/// Senha R5/R6: SASLprep (RFC 4013) — NFKC de verdade via
/// glib (`g_utf8_normalize`, AllCompose = NFKC; o gtk4 já é
/// dependência), espaços exóticos viram espaço, caracteres
/// proibidos/de largura zero somem, corte em 127 bytes.
/// Senha "①②" ou "ﬁ" autentica igual ao Poppler.
fn senha_aesv3(senha: &str) -> Vec<u8> {
    let normalizada = gtk4::glib::normalize(senha, gtk4::glib::NormalizeMode::AllCompose);
    let mut limpa = String::new();
    let senha = &*normalizada;
    for c in senha.chars() {
        match c {
            // Mapeados pra nada (RFC 4013, tabela B.1) e proibidos
            // (controles, não-caracteres, surrogates já não vêm
            // em &str): somem em vez de quebrar a autenticação.
            '\u{00AD}'
            | '\u{1806}'
            | '\u{200B}'..='\u{200D}'
            | '\u{2060}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFD}' => {}
            c if (c as u32) < 0x20 || (0x7F..=0x9F).contains(&(c as u32)) => {}
            '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}' => limpa.push(' '),
            outro => limpa.push(outro),
        }
    }
    let mut bytes = limpa.into_bytes();
    bytes.truncate(127);
    bytes
}

/// Hash de senha R5 (SHA-256 direto) ou R6 (algoritmo iterativo).
fn hash_senha_aesv3(senha: &[u8], sal: &[u8], dados_usuario: &[u8], revisao: i64) -> [u8; 32] {
    if revisao == 5 {
        let mut entrada = Vec::with_capacity(senha.len() + sal.len() + dados_usuario.len());
        entrada.extend_from_slice(senha);
        entrada.extend_from_slice(sal);
        entrada.extend_from_slice(dados_usuario);
        return primitivas::sha256(&entrada);
    }
    // R6, algoritmo 2.B da ISO 32000-2.
    let mut entrada = Vec::with_capacity(senha.len() + sal.len() + dados_usuario.len());
    entrada.extend_from_slice(senha);
    entrada.extend_from_slice(sal);
    entrada.extend_from_slice(dados_usuario);
    let mut k = primitivas::sha256(&entrada).to_vec();
    let mut rodada = 0usize;
    loop {
        let mut k1 = Vec::with_capacity(64 * (senha.len() + k.len() + dados_usuario.len()));
        for _ in 0..64 {
            k1.extend_from_slice(senha);
            k1.extend_from_slice(&k);
            k1.extend_from_slice(dados_usuario);
        }
        let e = primitivas::aes_cbc_cifrar_sem_preenchimento(&k[..16], &k[16..32], &k1);
        zerar(&mut k1);
        let soma: usize = e[..16].iter().map(|b| *b as usize).sum();
        // K entra inteiro na rodada seguinte (48/64 bytes no
        // SHA-384/512); só o resultado final é cortado em 32.
        k = match soma % 3 {
            0 => primitivas::sha256(&e).to_vec(),
            1 => primitivas::sha384(&e).to_vec(),
            _ => primitivas::sha512(&e).to_vec(),
        };
        rodada += 1;
        if rodada >= 64 && (e[e.len() - 1] as usize) <= rodada - 32 {
            break;
        }
    }
    let mut saida = [0u8; 32];
    saida.copy_from_slice(&k[..32]);
    zerar(&mut k);
    saida
}

fn autenticar_aesv3(dados: &DicionarioCifra, senha: &str) -> Result<(Vec<u8>, bool), ErroCifrado> {
    let u = texto_do_dict(&dados.dict, b"U")
        .filter(|v| v.len() == 48)
        .ok_or_else(|| ErroCifrado::Malformado("/U ilegível".to_string()))?;
    let o = texto_do_dict(&dados.dict, b"O")
        .filter(|v| v.len() == 48)
        .ok_or_else(|| ErroCifrado::Malformado("/O ilegível".to_string()))?;
    let ue = texto_do_dict(&dados.dict, b"UE")
        .filter(|v| v.len() == 32)
        .ok_or_else(|| ErroCifrado::Malformado("/UE ilegível".to_string()))?;
    let oe = texto_do_dict(&dados.dict, b"OE")
        .filter(|v| v.len() == 32)
        .ok_or_else(|| ErroCifrado::Malformado("/OE ilegível".to_string()))?;
    let senha_bytes = senha_aesv3(senha);

    // Dono primeiro (hash leva o /U inteiro junto).
    let hash_dono = hash_senha_aesv3(&senha_bytes, &o[32..40], &u, dados.revisao);
    if hash_dono == o[..32] {
        let chave_hash = hash_senha_aesv3(&senha_bytes, &o[40..48], &u, dados.revisao);
        let chave = primitivas::aes_cbc_decifrar_sem_preenchimento(&chave_hash, &[0u8; 16], &oe);
        conferir_perms(dados, &chave)?;
        return Ok((chave, true));
    }
    let hash_usuario = hash_senha_aesv3(&senha_bytes, &u[32..40], &[], dados.revisao);
    if hash_usuario == u[..32] {
        let chave_hash = hash_senha_aesv3(&senha_bytes, &u[40..48], &[], dados.revisao);
        let chave = primitivas::aes_cbc_decifrar_sem_preenchimento(&chave_hash, &[0u8; 16], &ue);
        conferir_perms(dados, &chave)?;
        return Ok((chave, false));
    }
    Err(if senha.is_empty() {
        ErroCifrado::SenhaNecessaria
    } else {
        ErroCifrado::SenhaIncorreta
    })
}

/// `/Perms`: permissões cifradas com a chave de arquivo; estrutura
/// quebrada quer dizer chave errada ou documento adulterado.
fn conferir_perms(dados: &DicionarioCifra, chave: &[u8]) -> Result<(), ErroCifrado> {
    let Some(perms) = texto_do_dict(&dados.dict, b"Perms").filter(|v| v.len() == 16) else {
        // Sem /Perms não é o padrão V5, mas a chave já se provou
        // pelo /U ou /O; não inventar recusa.
        return Ok(());
    };
    let claro = primitivas::aes_ecb_decifrar(chave, &perms);
    if claro[4..8] != [0xFF, 0xFF, 0xFF, 0xFF] || &claro[9..12] != b"adb" {
        return Err(ErroCifrado::Malformado("/Perms não confere".to_string()));
    }
    Ok(())
}

// ---------------------------------------------------------------------
// Transformar strings e fluxos do documento inteiro
// ---------------------------------------------------------------------

struct PlanoCifra {
    filtro_fluxo: Filtro,
    filtro_texto: Filtro,
    filtro_anexos: Filtro,
    objeto_encrypt: Option<ObjectId>,
    criptografa_metadados: bool,
    cifrar: bool,
}

fn transformar(doc: &mut Document, chave: &[u8], plano: &PlanoCifra) -> Result<(), ErroCifrado> {
    let PlanoCifra {
        filtro_fluxo,
        filtro_texto,
        filtro_anexos,
        objeto_encrypt,
        criptografa_metadados,
        cifrar,
    } = *plano;
    let metadados_id = id_metadados(doc);
    let anexos = ids_anexos(doc);
    let mut objstms: Vec<ObjectId> = Vec::new();
    let mut xrefs: Vec<ObjectId> = Vec::new();
    let ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    for id in ids {
        if Some(id) == objeto_encrypt {
            continue;
        }
        let Some(objeto) = doc.objects.get_mut(&id) else {
            continue;
        };
        match objeto {
            Object::Stream(fluxo) => {
                let tipo = fluxo
                    .dict
                    .get(b"Type")
                    .and_then(|o| o.as_name())
                    .map(|n| n.to_vec())
                    .unwrap_or_default();
                if tipo == b"XRef" {
                    // Fluxo de xref nunca é cifrado; quem escreve
                    // gera outro. Ao descriptografar, sai do caminho.
                    if !cifrar {
                        xrefs.push(id);
                    }
                    continue;
                }
                if tipo == b"ObjStm" || tipo == b"BPEObjStm" {
                    if cifrar {
                        // Não deveria existir (foi expandido), mas
                        // se existir, cifra o conteúdo e pronto:
                        // quem escreve nem o grava.
                        let novo =
                            transformar_dados(filtro_fluxo, chave, id, &fluxo.content, true)?;
                        fluxo.set_content(novo);
                    } else {
                        objstms.push(id);
                    }
                    continue;
                }
                if Some(id) == metadados_id && !criptografa_metadados {
                    continue;
                }
                let filtro = if anexos.contains(&id) {
                    filtro_anexos
                } else {
                    filtro_fluxo
                };
                transformar_fluxo(fluxo, chave, id, filtro, filtro_texto, cifrar)?;
            }
            outro => {
                transformar_objeto(outro, chave, id, filtro_texto, cifrar)?;
            }
        }
    }
    if !cifrar {
        for id in xrefs {
            doc.objects.remove(&id);
        }
        // ObjStm: descriptografa, expande os objetos de dentro
        // (strings deles cifradas com o id de cada um) e remove.
        for id in objstms {
            let Some(Object::Stream(mut fluxo)) = doc.objects.remove(&id) else {
                continue;
            };
            let claro = transformar_dados(filtro_fluxo, chave, id, &fluxo.content, false)?;
            fluxo.set_content(claro);
            let expandido = lopdf::ObjectStream::new(&mut fluxo)
                .map_err(|e| ErroCifrado::Malformado(format!("ObjStm ilegível: {e}")))?;
            for (interno_id, interno) in expandido.objects {
                // String dentro de ObjStm não é cifrada à parte:
                // quem cifra é o fluxo do ObjStm, já aberto acima.
                doc.objects.entry(interno_id).or_insert(interno);
                if interno_id.0 > doc.max_id {
                    doc.max_id = interno_id.0;
                }
            }
        }
    }
    Ok(())
}

fn id_metadados(doc: &Document) -> Option<ObjectId> {
    let catalogo_id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .ok()?;
    let catalogo = doc.get_object(catalogo_id).and_then(|o| o.as_dict()).ok()?;
    catalogo
        .get(b"Metadata")
        .and_then(|o| o.as_reference())
        .ok()
}

/// Fluxos de arquivo embutido (valores de `/EF`), que usam o
/// filtro de anexos (`/EFF`) em vez do de fluxo.
fn ids_anexos(doc: &Document) -> HashSet<ObjectId> {
    fn coletar_dict(dict: &Dictionary, saida: &mut HashSet<ObjectId>, profundidade: usize) {
        if profundidade > 16 {
            return;
        }
        for (chave, valor) in dict.iter() {
            if chave == b"EF" {
                if let Object::Dictionary(ef) = valor {
                    for (_, alvo) in ef.iter() {
                        if let Object::Reference(id) = alvo {
                            saida.insert(*id);
                        }
                    }
                }
            }
            coletar(valor, saida, profundidade + 1);
        }
    }
    fn coletar(objeto: &Object, saida: &mut HashSet<ObjectId>, profundidade: usize) {
        if profundidade > 16 {
            return;
        }
        match objeto {
            Object::Dictionary(dict) => coletar_dict(dict, saida, profundidade),
            Object::Array(itens) => {
                for item in itens {
                    coletar(item, saida, profundidade + 1);
                }
            }
            Object::Stream(fluxo) => coletar_dict(&fluxo.dict, saida, profundidade),
            _ => {}
        }
    }
    let mut saida = HashSet::new();
    for objeto in doc.objects.values() {
        coletar(objeto, &mut saida, 0);
    }
    saida
}

fn transformar_fluxo(
    fluxo: &mut Stream,
    chave: &[u8],
    id: ObjectId,
    filtro: Filtro,
    filtro_texto: Filtro,
    cifrar: bool,
) -> Result<(), ErroCifrado> {
    // /Filter [/Crypt …] com DecodeParms /Name: este fluxo usa o
    // filtro nomeado (em geral /Identity nos metadados), não o
    // /StmF. Ao descriptografar, o Crypt sai da lista; ao recifrar
    // ele já não está lá e o /StmF assume — equivalente.
    let mut filtro_efetivo = filtro;
    if !cifrar {
        if let Some(nome) = filtro_crypt_do_fluxo(fluxo) {
            filtro_efetivo = if nome == b"Identity" {
                Filtro::Nenhum
            } else {
                // Nome de filtro do /CF: sem o dicionário aqui, o
                // único caso real além de Identity é o próprio
                // filtro de fluxo. Qualquer outro é recusado na
                // leitura do /Encrypt? Não — recusa tipada aqui.
                return Err(ErroCifrado::NaoSuportado(format!(
                    "fluxo com filtro Crypt {}",
                    String::from_utf8_lossy(&nome)
                )));
            };
            remover_filtro_crypt(fluxo);
        }
    }
    let novo = transformar_dados(filtro_efetivo, chave, id, &fluxo.content, cifrar)?;
    fluxo.set_content(novo);
    // Strings do dicionário do fluxo seguem o filtro de texto.
    let mut objeto = Object::Dictionary(std::mem::take(&mut fluxo.dict));
    let resultado = transformar_objeto(&mut objeto, chave, id, filtro_texto, cifrar);
    if let Object::Dictionary(dict) = objeto {
        fluxo.dict = dict;
    }
    resultado
}

/// Nome do filtro Crypt se o fluxo começa com `/Filter /Crypt`
/// (ou `[/Crypt …]`), com o `/Name` dos DecodeParms.
fn filtro_crypt_do_fluxo(fluxo: &Stream) -> Option<Vec<u8>> {
    let filtros: Vec<Vec<u8>> = match fluxo.dict.get(b"Filter") {
        Ok(Object::Name(nome)) => vec![nome.clone()],
        Ok(Object::Array(itens)) => itens
            .iter()
            .filter_map(|o| o.as_name().ok().map(|n| n.to_vec()))
            .collect(),
        _ => return None,
    };
    if filtros.first().map(|f| f.as_slice()) != Some(b"Crypt".as_slice()) {
        return None;
    }
    let parms: Vec<Option<Dictionary>> = match fluxo.dict.get(b"DecodeParms") {
        Ok(Object::Dictionary(dict)) => vec![Some(dict.clone())],
        Ok(Object::Array(itens)) => itens
            .iter()
            .map(|item| match item {
                Object::Dictionary(dict) => Some(dict.clone()),
                _ => None,
            })
            .collect(),
        _ => vec![None],
    };
    match parms.first().cloned().flatten() {
        Some(dict) => dict
            .get(b"Name")
            .and_then(|o| o.as_name())
            .map(|n| n.to_vec())
            .ok()
            .or_else(|| Some(b"Identity".to_vec())),
        None => Some(b"Identity".to_vec()),
    }
}

fn remover_filtro_crypt(fluxo: &mut Stream) {
    let filtros: Vec<Object> = match fluxo.dict.get(b"Filter") {
        Ok(Object::Array(itens)) => itens[1..].to_vec(),
        _ => Vec::new(),
    };
    let parms: Vec<Object> = match fluxo.dict.get(b"DecodeParms") {
        Ok(Object::Array(itens)) => itens[1..].to_vec(),
        _ => Vec::new(),
    };
    if filtros.is_empty() {
        fluxo.dict.remove(b"Filter");
        fluxo.dict.remove(b"DecodeParms");
    } else if filtros.len() == 1 {
        fluxo.dict.set("Filter", filtros[0].clone());
        match parms.first() {
            Some(Object::Dictionary(_)) => fluxo.dict.set("DecodeParms", parms[0].clone()),
            _ => {
                fluxo.dict.remove(b"DecodeParms");
            }
        }
    } else {
        fluxo.dict.set("Filter", Object::Array(filtros));
        if parms.iter().any(|p| matches!(p, Object::Dictionary(_))) {
            fluxo.dict.set("DecodeParms", Object::Array(parms));
        } else {
            fluxo.dict.remove(b"DecodeParms");
        }
    }
}

/// Strings dentro de dicionário/array (recursivo, com teto).
fn transformar_objeto(
    objeto: &mut Object,
    chave: &[u8],
    id: ObjectId,
    filtro: Filtro,
    cifrar: bool,
) -> Result<(), ErroCifrado> {
    fn interno(
        objeto: &mut Object,
        chave: &[u8],
        id: ObjectId,
        filtro: Filtro,
        cifrar: bool,
        profundidade: usize,
    ) -> Result<(), ErroCifrado> {
        if profundidade > 64 {
            return Err(ErroCifrado::Malformado(
                "objeto aninhado demais".to_string(),
            ));
        }
        match objeto {
            Object::String(bytes, formato) => {
                let novo = transformar_dados(filtro, chave, id, bytes, cifrar)?;
                *bytes = novo;
                if cifrar {
                    *formato = StringFormat::Hexadecimal;
                }
                Ok(())
            }
            Object::Dictionary(dict) => {
                for (_, valor) in dict.iter_mut() {
                    interno(valor, chave, id, filtro, cifrar, profundidade + 1)?;
                }
                Ok(())
            }
            Object::Array(itens) => {
                for item in itens.iter_mut() {
                    interno(item, chave, id, filtro, cifrar, profundidade + 1)?;
                }
                Ok(())
            }
            Object::Stream(fluxo) => {
                // Fluxo dentro de objeto (não-indireto não existe no
                // PDF, mas o lopdf permite): trata como fluxo.
                let novo = transformar_dados(filtro, chave, id, &fluxo.content, cifrar)?;
                fluxo.set_content(novo);
                let mut objeto_dict = Object::Dictionary(std::mem::take(&mut fluxo.dict));
                let resultado = interno(
                    &mut objeto_dict,
                    chave,
                    id,
                    filtro,
                    cifrar,
                    profundidade + 1,
                );
                if let Object::Dictionary(dict) = objeto_dict {
                    fluxo.dict = dict;
                }
                resultado
            }
            _ => Ok(()),
        }
    }
    interno(objeto, chave, id, filtro, cifrar, 0)
}

fn transformar_dados(
    filtro: Filtro,
    chave: &[u8],
    id: ObjectId,
    dados: &[u8],
    cifrar: bool,
) -> Result<Vec<u8>, ErroCifrado> {
    match filtro {
        Filtro::Nenhum => Ok(dados.to_vec()),
        Filtro::Rc4 => {
            let chave_objeto = chave_objeto_antiga(chave, id, false);
            Ok(primitivas::rc4(&chave_objeto, dados))
        }
        Filtro::AesV2 => {
            let chave_objeto = chave_objeto_antiga(chave, id, true);
            aes_objeto(&chave_objeto, dados, cifrar)
        }
        Filtro::AesV3 => aes_objeto(chave, dados, cifrar),
    }
}

fn chave_objeto_antiga(chave: &[u8], id: ObjectId, aes: bool) -> Vec<u8> {
    let mut entrada = Vec::with_capacity(chave.len() + 9);
    entrada.extend_from_slice(chave);
    entrada.extend_from_slice(&id.0.to_le_bytes()[..3]);
    entrada.extend_from_slice(&id.1.to_le_bytes()[..2]);
    if aes {
        entrada.extend_from_slice(b"sAlT");
    }
    let digest = primitivas::md5(&entrada);
    digest[..(chave.len() + 5).min(16)].to_vec()
}

fn aes_objeto(chave: &[u8], dados: &[u8], cifrar: bool) -> Result<Vec<u8>, ErroCifrado> {
    if cifrar {
        let iv = aleatorio(16)?;
        let mut saida = iv.clone();
        saida.extend_from_slice(&primitivas::aes_cbc_cifrar(chave, &iv, dados));
        Ok(saida)
    } else {
        if dados.is_empty() {
            // Produtor que deixa string vazia sem cifrar.
            return Ok(Vec::new());
        }
        if dados.len() < 32 || !dados.len().is_multiple_of(16) {
            return Err(ErroCifrado::Malformado(
                "dados AES com tamanho inválido".to_string(),
            ));
        }
        primitivas::aes_cbc_decifrar(chave, &dados[..16], &dados[16..])
            .ok_or_else(|| ErroCifrado::Malformado("preenchimento AES inválido".to_string()))
    }
}

fn aleatorio(n: usize) -> Result<Vec<u8>, ErroCifrado> {
    use std::io::Read;
    let mut buffer = vec![0u8; n];
    let mut arquivo = std::fs::File::open("/dev/urandom")
        .map_err(|e| ErroCifrado::Malformado(format!("sem aleatoriedade: {e}")))?;
    arquivo
        .read_exact(&mut buffer)
        .map_err(|e| ErroCifrado::Malformado(format!("sem aleatoriedade: {e}")))?;
    Ok(buffer)
}

// ---------------------------------------------------------------------
// Aplicar proteção nova (fixtures de teste e uso futuro explícito)
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NovoAlgoritmo {
    Rc4_40,
    Rc4_128,
    Rc4V4_128,
    AesV2_128,
    AesV3R5,
    AesV3R6,
}

/// Proteção nova a aplicar num documento ainda sem cifra. Senha de
/// dono vazia = igual à do usuário (regra da norma).
pub struct NovaProtecao<'a> {
    pub senha_usuario: &'a str,
    pub senha_dono: &'a str,
    pub permissoes: Permissoes,
    pub algoritmo: NovoAlgoritmo,
    pub criptografa_metadados: bool,
}

impl fmt::Debug for NovaProtecao<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NovaProtecao")
            .field("senha_usuario", &"<oculta>")
            .field("senha_dono", &"<oculta>")
            .field("permissoes", &self.permissoes)
            .field("algoritmo", &self.algoritmo)
            .field("criptografa_metadados", &self.criptografa_metadados)
            .finish()
    }
}

/// Cifra o documento inteiro com proteção nova. Não é o caminho
/// da cópia (que recifra com a do original); serve pra gerar
/// fixture fictícia e pra um futuro "proteger cópia" explícito.
pub fn aplicar_protecao(
    doc: &mut Document,
    protecao: &NovaProtecao<'_>,
) -> Result<(), ErroCifrado> {
    if eh_cifrado(doc) {
        return Err(ErroCifrado::Malformado("documento já cifrado".to_string()));
    }
    // /ID é obrigatório pra derivação antiga e boa prática sempre.
    if doc.trailer.get(b"ID").is_err() {
        let id = aleatorio(16)?;
        doc.trailer.set(
            "ID",
            Object::Array(vec![
                Object::String(id.clone(), StringFormat::Hexadecimal),
                Object::String(id, StringFormat::Hexadecimal),
            ]),
        );
    }
    let id0 = id_arquivo(doc)?;
    let dono = if protecao.senha_dono.is_empty() {
        protecao.senha_usuario
    } else {
        protecao.senha_dono
    };
    let (dict, chave, filtro) = match protecao.algoritmo {
        NovoAlgoritmo::Rc4_40 => dict_antigo(protecao, dono, &id0, 1, 2, 5)?,
        NovoAlgoritmo::Rc4_128 => dict_antigo(protecao, dono, &id0, 2, 3, 16)?,
        NovoAlgoritmo::Rc4V4_128 => dict_v4(protecao, dono, &id0, Filtro::Rc4)?,
        NovoAlgoritmo::AesV2_128 => dict_v4(protecao, dono, &id0, Filtro::AesV2)?,
        NovoAlgoritmo::AesV3R5 => dict_aesv3(protecao, dono, 5)?,
        NovoAlgoritmo::AesV3R6 => dict_aesv3(protecao, dono, 6)?,
    };
    transformar(
        doc,
        &chave,
        &PlanoCifra {
            filtro_fluxo: filtro,
            filtro_texto: filtro,
            filtro_anexos: filtro,
            objeto_encrypt: None,
            criptografa_metadados: protecao.criptografa_metadados,
            cifrar: true,
        },
    )?;
    let objeto = doc.add_object(Object::Dictionary(dict));
    doc.trailer.set("Encrypt", Object::Reference(objeto));
    // Versão mínima do formato, sem rebaixar quem já é mais novo.
    let minima = match protecao.algoritmo {
        NovoAlgoritmo::Rc4_40 => "1.3",
        NovoAlgoritmo::Rc4_128 => "1.4",
        NovoAlgoritmo::Rc4V4_128 | NovoAlgoritmo::AesV2_128 => "1.6",
        NovoAlgoritmo::AesV3R5 | NovoAlgoritmo::AesV3R6 => "1.7",
    };
    if versao_numero(&doc.version) < versao_numero(minima) {
        doc.version = minima.to_string();
    }
    Ok(())
}

fn versao_numero(versao: &str) -> f64 {
    versao.parse().unwrap_or(1.4)
}

fn dict_antigo(
    protecao: &NovaProtecao<'_>,
    dono: &str,
    id0: &[u8],
    versao: i64,
    revisao: i64,
    comprimento: usize,
) -> Result<(Dictionary, Vec<u8>, Filtro), ErroCifrado> {
    let dados = DicionarioCifra {
        dict: Dictionary::new(),
        objeto: None,
        versao,
        revisao,
        permissoes: protecao.permissoes,
        criptografa_metadados: protecao.criptografa_metadados,
        filtro_fluxo: Filtro::Rc4,
        filtro_texto: Filtro::Rc4,
        filtro_anexos: Filtro::Rc4,
        comprimento_chave: comprimento,
    };
    let o = valor_o(protecao.senha_usuario, dono, &dados);
    let chave = chave_usuario(
        &senha_preenchida(protecao.senha_usuario),
        &o,
        protecao.permissoes,
        id0,
        &dados,
    );
    let mut u = valor_u(&chave, id0, revisao);
    if revisao >= 3 {
        // Últimos 16 bytes são preenchimento arbitrário.
        let aleatorios = aleatorio(16)?;
        u[16..].copy_from_slice(&aleatorios);
    }
    let mut dict = Dictionary::new();
    dict.set("Filter", Object::Name(b"Standard".to_vec()));
    dict.set("V", Object::Integer(versao));
    dict.set("R", Object::Integer(revisao));
    if versao >= 2 {
        dict.set("Length", Object::Integer((comprimento * 8) as i64));
    }
    dict.set("P", Object::Integer(protecao.permissoes.bruto() as i64));
    dict.set("O", Object::String(o, StringFormat::Hexadecimal));
    dict.set("U", Object::String(u, StringFormat::Hexadecimal));
    if !protecao.criptografa_metadados && revisao >= 4 {
        dict.set("EncryptMetadata", Object::Boolean(false));
    }
    Ok((dict, chave, Filtro::Rc4))
}

fn valor_o(senha_usuario: &str, dono: &str, dados: &DicionarioCifra) -> Vec<u8> {
    let chave = chave_dono(&senha_preenchida(dono), dados);
    let mut valor = senha_preenchida(senha_usuario).to_vec();
    if dados.revisao == 2 {
        valor = primitivas::rc4(&chave, &valor);
    } else {
        for i in 0..20u8 {
            let chave_i: Vec<u8> = chave.iter().map(|b| b ^ i).collect();
            valor = primitivas::rc4(&chave_i, &valor);
        }
    }
    valor
}

fn dict_v4(
    protecao: &NovaProtecao<'_>,
    dono: &str,
    id0: &[u8],
    filtro: Filtro,
) -> Result<(Dictionary, Vec<u8>, Filtro), ErroCifrado> {
    let (mut dict, chave, _) = dict_antigo(protecao, dono, id0, 4, 4, 16)?;
    dict.set("Length", Object::Integer(128));
    let cfm = match filtro {
        Filtro::Rc4 => b"V2".as_slice(),
        Filtro::AesV2 => b"AESV2".as_slice(),
        _ => unreachable!(),
    };
    let mut std_cf = Dictionary::new();
    std_cf.set("AuthEvent", Object::Name(b"DocOpen".to_vec()));
    std_cf.set("CFM", Object::Name(cfm.to_vec()));
    std_cf.set("Length", Object::Integer(16));
    let mut cf = Dictionary::new();
    cf.set("StdCF", Object::Dictionary(std_cf));
    dict.set("CF", Object::Dictionary(cf));
    dict.set("StmF", Object::Name(b"StdCF".to_vec()));
    dict.set("StrF", Object::Name(b"StdCF".to_vec()));
    if !protecao.criptografa_metadados {
        dict.set("EncryptMetadata", Object::Boolean(false));
    }
    Ok((dict, chave, filtro))
}

fn dict_aesv3(
    protecao: &NovaProtecao<'_>,
    dono: &str,
    revisao: i64,
) -> Result<(Dictionary, Vec<u8>, Filtro), ErroCifrado> {
    let chave = aleatorio(32)?;
    let senha_usuario = senha_aesv3(protecao.senha_usuario);
    let senha_dono = senha_aesv3(dono);
    let sal_u_validacao = aleatorio(8)?;
    let sal_u_chave = aleatorio(8)?;
    let sal_o_validacao = aleatorio(8)?;
    let sal_o_chave = aleatorio(8)?;
    let mut u = hash_senha_aesv3(&senha_usuario, &sal_u_validacao, &[], revisao).to_vec();
    u.extend_from_slice(&sal_u_validacao);
    u.extend_from_slice(&sal_u_chave);
    let mut o = hash_senha_aesv3(&senha_dono, &sal_o_validacao, &u, revisao).to_vec();
    o.extend_from_slice(&sal_o_validacao);
    o.extend_from_slice(&sal_o_chave);
    let hash_ue = hash_senha_aesv3(&senha_usuario, &sal_u_chave, &[], revisao);
    let ue = primitivas::aes_cbc_cifrar_sem_preenchimento(&hash_ue, &[0u8; 16], &chave);
    let hash_oe = hash_senha_aesv3(&senha_dono, &sal_o_chave, &u, revisao);
    let oe = primitivas::aes_cbc_cifrar_sem_preenchimento(&hash_oe, &[0u8; 16], &chave);
    let mut perms_claro = Vec::with_capacity(16);
    perms_claro.extend_from_slice(&(protecao.permissoes.bruto() as u32).to_le_bytes());
    perms_claro.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
    perms_claro.push(if protecao.criptografa_metadados {
        b'T'
    } else {
        b'F'
    });
    perms_claro.extend_from_slice(b"adb");
    perms_claro.extend_from_slice(&aleatorio(4)?);
    let perms = primitivas::aes_ecb_cifrar(&chave, &perms_claro);

    let mut std_cf = Dictionary::new();
    std_cf.set("AuthEvent", Object::Name(b"DocOpen".to_vec()));
    std_cf.set("CFM", Object::Name(b"AESV3".to_vec()));
    std_cf.set("Length", Object::Integer(32));
    let mut cf = Dictionary::new();
    cf.set("StdCF", Object::Dictionary(std_cf));
    let mut dict = Dictionary::new();
    dict.set("Filter", Object::Name(b"Standard".to_vec()));
    dict.set("V", Object::Integer(5));
    dict.set("R", Object::Integer(revisao));
    dict.set("Length", Object::Integer(256));
    dict.set("P", Object::Integer(protecao.permissoes.bruto() as i64));
    dict.set("O", Object::String(o, StringFormat::Hexadecimal));
    dict.set("U", Object::String(u, StringFormat::Hexadecimal));
    dict.set("OE", Object::String(oe, StringFormat::Hexadecimal));
    dict.set("UE", Object::String(ue, StringFormat::Hexadecimal));
    dict.set("Perms", Object::String(perms, StringFormat::Hexadecimal));
    dict.set("CF", Object::Dictionary(cf));
    dict.set("StmF", Object::Name(b"StdCF".to_vec()));
    dict.set("StrF", Object::Name(b"StdCF".to_vec()));
    if !protecao.criptografa_metadados {
        dict.set("EncryptMetadata", Object::Boolean(false));
    }
    Ok((dict, chave, Filtro::AesV3))
}

// ---------------------------------------------------------------------
// Primitivas (sem crate nova; vetores de teste no fim do arquivo)
// ---------------------------------------------------------------------

mod primitivas {
    use std::sync::OnceLock;

    // --- RC4 ---
    pub fn rc4(chave: &[u8], dados: &[u8]) -> Vec<u8> {
        let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
        let mut j = 0usize;
        for i in 0..256 {
            j = (j + s[i] as usize + chave[i % chave.len()] as usize) % 256;
            s.swap(i, j);
        }
        let (mut i, mut j) = (0usize, 0usize);
        dados
            .iter()
            .map(|b| {
                i = (i + 1) % 256;
                j = (j + s[i] as usize) % 256;
                s.swap(i, j);
                b ^ s[(s[i] as usize + s[j] as usize) % 256]
            })
            .collect()
    }

    // --- MD5 (RFC 1321) ---
    pub fn md5(dados: &[u8]) -> [u8; 16] {
        const DESLOCAMENTOS: [u32; 64] = [
            7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20,
            5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
            6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
        ];
        // K[i] = floor(abs(sin(i+1)) * 2^32), como manda a RFC.
        let k: [u32; 64] =
            std::array::from_fn(|i| (((i + 1) as f64).sin().abs() * 4294967296.0) as u32);
        let mut mensagem = dados.to_vec();
        let bits = (dados.len() as u64).wrapping_mul(8);
        mensagem.push(0x80);
        while mensagem.len() % 64 != 56 {
            mensagem.push(0);
        }
        mensagem.extend_from_slice(&bits.to_le_bytes());
        let (mut a0, mut b0, mut c0, mut d0) =
            (0x67452301u32, 0xEFCDAB89u32, 0x98BADCFEu32, 0x10325476u32);
        for bloco in mensagem.as_chunks::<64>().0 {
            let m: [u32; 16] = std::array::from_fn(|i| {
                u32::from_le_bytes([
                    bloco[i * 4],
                    bloco[i * 4 + 1],
                    bloco[i * 4 + 2],
                    bloco[i * 4 + 3],
                ])
            });
            let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
            for i in 0..64 {
                let (f, g) = match i / 16 {
                    0 => ((b & c) | (!b & d), i),
                    1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                    2 => (b ^ c ^ d, (3 * i + 5) % 16),
                    _ => (c ^ (b | !d), (7 * i) % 16),
                };
                let soma = a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(m[g]);
                a = d;
                d = c;
                c = b;
                b = b.wrapping_add(soma.rotate_left(DESLOCAMENTOS[i]));
            }
            a0 = a0.wrapping_add(a);
            b0 = b0.wrapping_add(b);
            c0 = c0.wrapping_add(c);
            d0 = d0.wrapping_add(d);
        }
        let mut saida = [0u8; 16];
        saida[0..4].copy_from_slice(&a0.to_le_bytes());
        saida[4..8].copy_from_slice(&b0.to_le_bytes());
        saida[8..12].copy_from_slice(&c0.to_le_bytes());
        saida[12..16].copy_from_slice(&d0.to_le_bytes());
        saida
    }

    // --- SHA-2 ---
    // Constantes geradas das raízes dos primos (parte fracionária),
    // com aritmética inteira exata — nada de tabela copiada à mão.
    fn primos(n: usize) -> Vec<u64> {
        let mut primos = Vec::new();
        let mut candidato = 2u64;
        while primos.len() < n {
            if primos
                .iter()
                .take_while(|p| *p * *p <= candidato)
                .all(|p| !candidato.is_multiple_of(*p))
            {
                primos.push(candidato);
            }
            candidato += 1;
        }
        primos
    }

    /// floor(raiz_grau(primo) * 2^bits) mod 2^bits, exato.
    fn constante(primo: u64, grau: u32, bits: u32) -> u64 {
        // N = primo * 2^(bits*grau) em membros little-endian.
        let deslocamento = (bits * grau) as usize;
        let mut n = vec![0u64; deslocamento / 64 + 2];
        let membro = deslocamento / 64;
        let resto = deslocamento % 64;
        n[membro] = primo << resto;
        if resto > 0 {
            n[membro + 1] = primo >> (64 - resto);
        }
        // Busca binária da raiz inteira de N.
        let mut baixo: u128 = 0;
        let mut alto: u128 = 1;
        while menor_igual(&potencia(alto, grau), &n) {
            alto *= 2;
        }
        while baixo + 1 < alto {
            let meio = (baixo + alto) / 2;
            if menor_igual(&potencia(meio, grau), &n) {
                baixo = meio;
            } else {
                alto = meio;
            }
        }
        (baixo & ((1u128 << bits) - 1)) as u64
    }

    /// a <= b em membros little-endian (Vec compara ao contrário).
    fn menor_igual(a: &[u64], b: &[u64]) -> bool {
        let aparar = |v: &[u64]| {
            let mut fim = v.len();
            while fim > 1 && v[fim - 1] == 0 {
                fim -= 1;
            }
            fim
        };
        let (fa, fb) = (aparar(a), aparar(b));
        if fa != fb {
            return fa < fb;
        }
        for i in (0..fa).rev() {
            if a[i] != b[i] {
                return a[i] < b[i];
            }
        }
        true
    }

    fn potencia(base: u128, grau: u32) -> Vec<u64> {
        let mut resultado = vec![1u64];
        for _ in 0..grau {
            resultado = multiplicar(&resultado, base);
        }
        while resultado.len() > 1 && *resultado.last().unwrap() == 0 {
            resultado.pop();
        }
        resultado
    }

    fn multiplicar(a: &[u64], b: u128) -> Vec<u64> {
        let mut resultado = vec![0u64; a.len() + 2];
        for (i, &membro) in a.iter().enumerate() {
            let mut produto = membro as u128 * (b as u64) as u128;
            let mut pos = i;
            while produto > 0 {
                produto += resultado[pos] as u128;
                resultado[pos] = produto as u64;
                produto >>= 64;
                pos += 1;
            }
            let mut produto = membro as u128 * (b >> 64) as u64 as u128;
            let mut pos = i + 1;
            while produto > 0 {
                produto += resultado[pos] as u128;
                resultado[pos] = produto as u64;
                produto >>= 64;
                pos += 1;
            }
        }
        resultado
    }

    struct Constantes256 {
        h: [u32; 8],
        k: [u32; 64],
    }

    fn constantes256() -> &'static Constantes256 {
        static CONSTANTES: OnceLock<Constantes256> = OnceLock::new();
        CONSTANTES.get_or_init(|| {
            let primos = primos(64);
            Constantes256 {
                h: std::array::from_fn(|i| constante(primos[i], 2, 32) as u32),
                k: std::array::from_fn(|i| constante(primos[i], 3, 32) as u32),
            }
        })
    }

    pub fn sha256(dados: &[u8]) -> [u8; 32] {
        let constantes = constantes256();
        let mut h = constantes.h;
        let mut mensagem = dados.to_vec();
        let bits = (dados.len() as u64).wrapping_mul(8);
        mensagem.push(0x80);
        while mensagem.len() % 64 != 56 {
            mensagem.push(0);
        }
        mensagem.extend_from_slice(&bits.to_be_bytes());
        for bloco in mensagem.as_chunks::<64>().0 {
            let mut w = [0u32; 64];
            for i in 0..16 {
                w[i] = u32::from_be_bytes([
                    bloco[i * 4],
                    bloco[i * 4 + 1],
                    bloco[i * 4 + 2],
                    bloco[i * 4 + 3],
                ]);
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16]
                    .wrapping_add(s0)
                    .wrapping_add(w[i - 7])
                    .wrapping_add(s1);
            }
            let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
                (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
            for i in 0..64 {
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let ch = (e & f) ^ (!e & g);
                let temp1 = hh
                    .wrapping_add(s1)
                    .wrapping_add(ch)
                    .wrapping_add(constantes.k[i])
                    .wrapping_add(w[i]);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                let temp2 = s0.wrapping_add(maj);
                hh = g;
                g = f;
                f = e;
                e = d.wrapping_add(temp1);
                d = c;
                c = b;
                b = a;
                a = temp1.wrapping_add(temp2);
            }
            for (destino, valor) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
                *destino = destino.wrapping_add(valor);
            }
        }
        let mut saida = [0u8; 32];
        for (i, valor) in h.iter().enumerate() {
            saida[i * 4..i * 4 + 4].copy_from_slice(&valor.to_be_bytes());
        }
        saida
    }

    struct Constantes512 {
        h512: [u64; 8],
        h384: [u64; 8],
        k: [u64; 80],
    }

    fn constantes512() -> &'static Constantes512 {
        static CONSTANTES: OnceLock<Constantes512> = OnceLock::new();
        CONSTANTES.get_or_init(|| {
            let primos = primos(80);
            Constantes512 {
                h512: std::array::from_fn(|i| constante(primos[i], 2, 64)),
                // SHA-384: raízes do 9º ao 16º primo.
                h384: std::array::from_fn(|i| constante(primos[i + 8], 2, 64)),
                k: std::array::from_fn(|i| constante(primos[i], 3, 64)),
            }
        })
    }

    fn sha512_interno(dados: &[u8], h_inicial: [u64; 8]) -> [u8; 64] {
        let constantes = constantes512();
        let mut h = h_inicial;
        let mut mensagem = dados.to_vec();
        let bits = (dados.len() as u128).wrapping_mul(8);
        mensagem.push(0x80);
        while mensagem.len() % 128 != 112 {
            mensagem.push(0);
        }
        mensagem.extend_from_slice(&bits.to_be_bytes());
        for bloco in mensagem.as_chunks::<128>().0 {
            let mut w = [0u64; 80];
            for i in 0..16 {
                w[i] = u64::from_be_bytes(bloco[i * 8..i * 8 + 8].try_into().unwrap());
            }
            for i in 16..80 {
                let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
                let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
                w[i] = w[i - 16]
                    .wrapping_add(s0)
                    .wrapping_add(w[i - 7])
                    .wrapping_add(s1);
            }
            let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
                (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
            for i in 0..80 {
                let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
                let ch = (e & f) ^ (!e & g);
                let temp1 = hh
                    .wrapping_add(s1)
                    .wrapping_add(ch)
                    .wrapping_add(constantes.k[i])
                    .wrapping_add(w[i]);
                let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                let temp2 = s0.wrapping_add(maj);
                hh = g;
                g = f;
                f = e;
                e = d.wrapping_add(temp1);
                d = c;
                c = b;
                b = a;
                a = temp1.wrapping_add(temp2);
            }
            for (destino, valor) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
                *destino = destino.wrapping_add(valor);
            }
        }
        let mut saida = [0u8; 64];
        for (i, valor) in h.iter().enumerate() {
            saida[i * 8..i * 8 + 8].copy_from_slice(&valor.to_be_bytes());
        }
        saida
    }

    pub fn sha512(dados: &[u8]) -> [u8; 64] {
        sha512_interno(dados, constantes512().h512)
    }

    pub fn sha384(dados: &[u8]) -> [u8; 48] {
        sha512_interno(dados, constantes512().h384)[..48]
            .try_into()
            .unwrap()
    }

    // --- AES (FIPS 197), chaves de 128/192/256 ---
    fn multiplicar_gf(mut a: u8, mut b: u8) -> u8 {
        let mut resultado = 0u8;
        while b > 0 {
            if b & 1 != 0 {
                resultado ^= a;
            }
            a = if a & 0x80 != 0 {
                (a << 1) ^ 0x1B
            } else {
                a << 1
            };
            b >>= 1;
        }
        resultado
    }

    fn sbox() -> &'static ([u8; 256], [u8; 256]) {
        static SBOX: OnceLock<([u8; 256], [u8; 256])> = OnceLock::new();
        SBOX.get_or_init(|| {
            // Inverso em GF(2^8) por força bruta (uma vez só).
            let mut direta = [0u8; 256];
            let mut inversa = [0u8; 256];
            #[allow(clippy::needless_range_loop)]
            for x in 0..256usize {
                let inverso = if x == 0 {
                    0
                } else {
                    (1..256)
                        .find(|y| multiplicar_gf(x as u8, *y as u8) == 1)
                        .unwrap() as u8
                };
                let s = inverso
                    ^ inverso.rotate_left(1)
                    ^ inverso.rotate_left(2)
                    ^ inverso.rotate_left(3)
                    ^ inverso.rotate_left(4)
                    ^ 0x63;
                direta[x] = s;
                inversa[s as usize] = x as u8;
            }
            (direta, inversa)
        })
    }

    struct Aes {
        chaves_rodada: Vec<[u8; 16]>,
    }

    impl Aes {
        fn new(chave: &[u8]) -> Self {
            let (sbox, _) = sbox();
            let nk = chave.len() / 4;
            let rodadas = nk + 6;
            let mut palavras: Vec<[u8; 4]> = chave.as_chunks::<4>().0.to_vec();
            let mut rcon = 1u8;
            for i in nk..4 * (rodadas + 1) {
                let mut temp = palavras[i - 1];
                if i % nk == 0 {
                    temp = [
                        sbox[temp[1] as usize] ^ rcon,
                        sbox[temp[2] as usize],
                        sbox[temp[3] as usize],
                        sbox[temp[0] as usize],
                    ];
                    rcon = multiplicar_gf(rcon, 2);
                } else if nk > 6 && i % nk == 4 {
                    temp = [
                        sbox[temp[0] as usize],
                        sbox[temp[1] as usize],
                        sbox[temp[2] as usize],
                        sbox[temp[3] as usize],
                    ];
                }
                let anterior = palavras[i - nk];
                palavras.push([
                    anterior[0] ^ temp[0],
                    anterior[1] ^ temp[1],
                    anterior[2] ^ temp[2],
                    anterior[3] ^ temp[3],
                ]);
            }
            let chaves_rodada = palavras
                .as_chunks::<4>()
                .0
                .iter()
                .map(|grupo| {
                    let mut chave_rodada = [0u8; 16];
                    for (i, palavra) in grupo.iter().enumerate() {
                        chave_rodada[i * 4..i * 4 + 4].copy_from_slice(palavra);
                    }
                    chave_rodada
                })
                .collect();
            Self { chaves_rodada }
        }

        fn cifrar_bloco(&self, bloco: &[u8]) -> [u8; 16] {
            let (sbox, _) = sbox();
            let mut estado: [u8; 16] = bloco.try_into().unwrap();
            let rodadas = self.chaves_rodada.len() - 1;
            somar_chave(&mut estado, &self.chaves_rodada[0]);
            for chave_rodada in &self.chaves_rodada[1..rodadas] {
                for b in estado.iter_mut() {
                    *b = sbox[*b as usize];
                }
                deslocar_linhas(&mut estado);
                misturar_colunas(&mut estado);
                somar_chave(&mut estado, chave_rodada);
            }
            for b in estado.iter_mut() {
                *b = sbox[*b as usize];
            }
            deslocar_linhas(&mut estado);
            somar_chave(&mut estado, &self.chaves_rodada[rodadas]);
            estado
        }

        fn decifrar_bloco(&self, bloco: &[u8]) -> [u8; 16] {
            let (_, inversa) = sbox();
            let mut estado: [u8; 16] = bloco.try_into().unwrap();
            let rodadas = self.chaves_rodada.len() - 1;
            somar_chave(&mut estado, &self.chaves_rodada[rodadas]);
            for rodada in (1..rodadas).rev() {
                deslocar_linhas_inverso(&mut estado);
                for b in estado.iter_mut() {
                    *b = inversa[*b as usize];
                }
                somar_chave(&mut estado, &self.chaves_rodada[rodada]);
                misturar_colunas_inverso(&mut estado);
            }
            deslocar_linhas_inverso(&mut estado);
            for b in estado.iter_mut() {
                *b = inversa[*b as usize];
            }
            somar_chave(&mut estado, &self.chaves_rodada[0]);
            estado
        }
    }

    fn somar_chave(estado: &mut [u8; 16], chave: &[u8; 16]) {
        for i in 0..16 {
            estado[i] ^= chave[i];
        }
    }

    // Estado em ordem de coluna: estado[coluna*4 + linha].
    fn deslocar_linhas(estado: &mut [u8; 16]) {
        let copia = *estado;
        for linha in 0..4 {
            for coluna in 0..4 {
                estado[coluna * 4 + linha] = copia[((coluna + linha) % 4) * 4 + linha];
            }
        }
    }

    fn deslocar_linhas_inverso(estado: &mut [u8; 16]) {
        let copia = *estado;
        for linha in 0..4 {
            for coluna in 0..4 {
                estado[coluna * 4 + linha] = copia[((coluna + 4 - linha) % 4) * 4 + linha];
            }
        }
    }

    fn misturar_colunas(estado: &mut [u8; 16]) {
        for coluna in 0..4 {
            let a = [
                estado[coluna * 4],
                estado[coluna * 4 + 1],
                estado[coluna * 4 + 2],
                estado[coluna * 4 + 3],
            ];
            estado[coluna * 4] = multiplicar_gf(a[0], 2) ^ multiplicar_gf(a[1], 3) ^ a[2] ^ a[3];
            estado[coluna * 4 + 1] =
                a[0] ^ multiplicar_gf(a[1], 2) ^ multiplicar_gf(a[2], 3) ^ a[3];
            estado[coluna * 4 + 2] =
                a[0] ^ a[1] ^ multiplicar_gf(a[2], 2) ^ multiplicar_gf(a[3], 3);
            estado[coluna * 4 + 3] =
                multiplicar_gf(a[0], 3) ^ a[1] ^ a[2] ^ multiplicar_gf(a[3], 2);
        }
    }

    fn misturar_colunas_inverso(estado: &mut [u8; 16]) {
        for coluna in 0..4 {
            let a = [
                estado[coluna * 4],
                estado[coluna * 4 + 1],
                estado[coluna * 4 + 2],
                estado[coluna * 4 + 3],
            ];
            estado[coluna * 4] = multiplicar_gf(a[0], 14)
                ^ multiplicar_gf(a[1], 11)
                ^ multiplicar_gf(a[2], 13)
                ^ multiplicar_gf(a[3], 9);
            estado[coluna * 4 + 1] = multiplicar_gf(a[0], 9)
                ^ multiplicar_gf(a[1], 14)
                ^ multiplicar_gf(a[2], 11)
                ^ multiplicar_gf(a[3], 13);
            estado[coluna * 4 + 2] = multiplicar_gf(a[0], 13)
                ^ multiplicar_gf(a[1], 9)
                ^ multiplicar_gf(a[2], 14)
                ^ multiplicar_gf(a[3], 11);
            estado[coluna * 4 + 3] = multiplicar_gf(a[0], 11)
                ^ multiplicar_gf(a[1], 13)
                ^ multiplicar_gf(a[2], 9)
                ^ multiplicar_gf(a[3], 14);
        }
    }

    pub fn aes_ecb_cifrar(chave: &[u8], dados: &[u8]) -> Vec<u8> {
        let aes = Aes::new(chave);
        dados
            .as_chunks::<16>()
            .0
            .iter()
            .flat_map(|bloco| aes.cifrar_bloco(bloco))
            .collect()
    }

    pub fn aes_ecb_decifrar(chave: &[u8], dados: &[u8]) -> Vec<u8> {
        let aes = Aes::new(chave);
        dados
            .as_chunks::<16>()
            .0
            .iter()
            .flat_map(|bloco| aes.decifrar_bloco(bloco))
            .collect()
    }

    pub fn aes_cbc_cifrar_sem_preenchimento(chave: &[u8], iv: &[u8], dados: &[u8]) -> Vec<u8> {
        let aes = Aes::new(chave);
        let mut anterior: [u8; 16] = iv.try_into().unwrap();
        let mut saida = Vec::with_capacity(dados.len());
        for bloco in dados.as_chunks::<16>().0 {
            let mut entrada = [0u8; 16];
            for i in 0..16 {
                entrada[i] = bloco[i] ^ anterior[i];
            }
            anterior = aes.cifrar_bloco(&entrada);
            saida.extend_from_slice(&anterior);
        }
        saida
    }

    pub fn aes_cbc_decifrar_sem_preenchimento(chave: &[u8], iv: &[u8], dados: &[u8]) -> Vec<u8> {
        let aes = Aes::new(chave);
        let mut anterior: [u8; 16] = iv.try_into().unwrap();
        let mut saida = Vec::with_capacity(dados.len());
        for bloco in dados.as_chunks::<16>().0 {
            let decifrado = aes.decifrar_bloco(bloco);
            for i in 0..16 {
                saida.push(decifrado[i] ^ anterior[i]);
            }
            anterior = *bloco;
        }
        saida
    }

    /// CBC com preenchimento PKCS#7 (o do PDF).
    pub fn aes_cbc_cifrar(chave: &[u8], iv: &[u8], dados: &[u8]) -> Vec<u8> {
        let preenchimento = 16 - (dados.len() % 16);
        let mut entrada = dados.to_vec();
        entrada.extend(std::iter::repeat_n(preenchimento as u8, preenchimento));
        aes_cbc_cifrar_sem_preenchimento(chave, iv, &entrada)
    }

    pub fn aes_cbc_decifrar(chave: &[u8], iv: &[u8], dados: &[u8]) -> Option<Vec<u8>> {
        if dados.is_empty() || !dados.len().is_multiple_of(16) {
            return None;
        }
        let mut saida = aes_cbc_decifrar_sem_preenchimento(chave, iv, dados);
        let preenchimento = *saida.last()? as usize;
        if preenchimento == 0 || preenchimento > 16 || preenchimento > saida.len() {
            return None;
        }
        if saida[saida.len() - preenchimento..]
            .iter()
            .any(|b| *b as usize != preenchimento)
        {
            return None;
        }
        saida.truncate(saida.len() - preenchimento);
        Some(saida)
    }
}

#[cfg(test)]
mod testes_primitivas {
    use super::primitivas::*;
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn vetores_conhecidos() {
        // RFC 1321 / FIPS 180-4 / FIPS 197 / RC4 clássico.
        assert_eq!(hex(&md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(hex(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        // RFC 1321, entradas multi-bloco (a derivação de chave usa 84 bytes).
        assert_eq!(
            hex(&md5(b"abcdefghijklmnopqrstuvwxyz")),
            "c3fcd3d76192e4007dfb496cca67e13b"
        );
        assert_eq!(
            hex(&md5(
                b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
            )),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
        assert_eq!(
            hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(&sha384(b"abc")),
            "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7"
        );
        assert_eq!(
            hex(&sha512(b"abc")),
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
        // Multi-bloco (o R6 hasheia ~2,7 KB por rodada).
        assert_eq!(
            hex(&sha256(&vec![b'a'; 1000])),
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
        );
        assert_eq!(
            hex(&sha384(&vec![b'a'; 1000])),
            "f54480689c6b0b11d0303285d9a81b21a93bca6ba5a1b4472765dca4da45ee328082d469c650cd3b61b16d3266ab8ced"
        );
        assert_eq!(
            hex(&sha512(&vec![b'a'; 1000])),
            "67ba5535a46e3f86dbfbed8cbbaf0125c76ed549ff8b0b9e03e0c88cf90fa634fa7b12b47d77b694de488ace8d9a65967dc96df599727d3292a8d9d447709c97"
        );
        assert_eq!(hex(&rc4(b"Key", b"Plaintext")), "bbf316e8d940af0ad3");
        assert_eq!(hex(&rc4(b"Wiki", b"pedia")), "1021bf0420");
        let chave128: Vec<u8> = (0..16).collect();
        let claro: Vec<u8> = (0..16u8).map(|i| i * 0x11).collect();
        assert_eq!(
            hex(&aes_ecb_cifrar(&chave128, &claro)),
            "69c4e0d86a7b0430d8cdb78070b4c55a"
        );
        let chave256: Vec<u8> = (0..32).collect();
        assert_eq!(
            hex(&aes_ecb_cifrar(&chave256, &claro)),
            "8ea2b7ca516745bfeafc49904b496089"
        );
        assert_eq!(
            aes_ecb_decifrar(&chave256, &aes_ecb_cifrar(&chave256, &claro)),
            claro
        );
        assert_eq!(
            hex(&md5(&senha_preenchida("dono456"))),
            "228e215e144d58c923039dde6cb4b990"
        );
        assert_eq!(
            hex(&rc4(
                &[0x22, 0x8e, 0x21, 0x5e, 0x14],
                &senha_preenchida("usuario123")
            )),
            "920d4e92e3f9ac2ace6ad39db0ff5f40cfae4b71560a5b801f6402cb7d366078"
        );
        // /O conhecido: dono "dono456", usuário "usuario123", R2.
        let mut doc = Document::with_version("1.5");
        aplicar_protecao(
            &mut doc,
            &NovaProtecao {
                senha_usuario: "usuario123",
                senha_dono: "dono456",
                permissoes: Permissoes::todas(),
                algoritmo: NovoAlgoritmo::Rc4_40,
                criptografa_metadados: true,
            },
        )
        .unwrap();
        let encrypt_id = doc.trailer.get(b"Encrypt").unwrap().as_reference().unwrap();
        let dict = doc.get_object(encrypt_id).unwrap().as_dict().unwrap();
        match dict.get(b"O").unwrap() {
            Object::String(bytes, _) => assert_eq!(
                hex(bytes),
                "920d4e92e3f9ac2ace6ad39db0ff5f40cfae4b71560a5b801f6402cb7d366078"
            ),
            outro => panic!("{outro:?}"),
        }
        // CBC ida e volta com preenchimento, inclusive vazio.
        for dados in [&b""[..], b"a", b"0123456789abcdef", b"0123456789abcdefg"] {
            let cifrado = aes_cbc_cifrar(&chave128, &[7u8; 16], dados);
            assert_eq!(
                aes_cbc_decifrar(&chave128, &[7u8; 16], &cifrado).unwrap(),
                dados
            );
        }
    }
}
