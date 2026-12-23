//! Parte de `cifrado.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::modelo::Modo;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use std::collections::HashSet;
use std::fmt;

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

pub(super) fn versao_numero(versao: &str) -> f64 {
    versao.parse().unwrap_or(1.4)
}

pub(super) fn dict_antigo(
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

pub(super) fn valor_o(senha_usuario: &str, dono: &str, dados: &DicionarioCifra) -> Vec<u8> {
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

pub(super) fn dict_v4(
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

pub(super) fn dict_aesv3(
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
