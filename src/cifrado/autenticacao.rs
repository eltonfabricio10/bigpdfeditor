//! Parte de `cifrado.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::modelo::Modo;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use std::collections::HashSet;
use std::fmt;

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
            if let Object::Dictionary(entrada) = entrada
                && let Some(comprimento) = inteiro(entrada, b"Length")
                && comprimento > 32
            {
                entrada.set("Length", Object::Integer(comprimento / 8));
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

pub(super) fn autenticar(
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

pub(super) const PREENCHIMENTO: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

/// Senha R≤4 em bytes (PDFDocEncoding/Latin-1), preenchida a 32.
pub(super) fn senha_preenchida(senha: &str) -> [u8; 32] {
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

pub(super) fn id_arquivo(doc: &Document) -> Result<Vec<u8>, ErroCifrado> {
    match doc.trailer.get(b"ID") {
        Ok(Object::Array(itens)) => match itens.first() {
            Some(Object::String(bytes, _)) => Ok(bytes.clone()),
            _ => Err(ErroCifrado::Malformado("/ID ilegível".to_string())),
        },
        _ => Err(ErroCifrado::Malformado("sem /ID no trailer".to_string())),
    }
}

/// Chave de arquivo a partir da senha do usuário já preenchida.
pub(super) fn chave_usuario(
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
pub(super) fn valor_u(chave: &[u8], id0: &[u8], revisao: i64) -> Vec<u8> {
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
pub(super) fn chave_dono(preenchida: &[u8; 32], dados: &DicionarioCifra) -> Vec<u8> {
    let mut digest = primitivas::md5(preenchida);
    if dados.revisao >= 3 {
        for _ in 0..50 {
            digest = primitivas::md5(&digest);
        }
    }
    digest[..dados.comprimento_chave].to_vec()
}

pub(super) fn autenticar_antigo(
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
pub(super) fn senha_aesv3(senha: &str) -> Vec<u8> {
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
pub(super) fn hash_senha_aesv3(
    senha: &[u8],
    sal: &[u8],
    dados_usuario: &[u8],
    revisao: i64,
) -> [u8; 32] {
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

pub(super) fn autenticar_aesv3(
    dados: &DicionarioCifra,
    senha: &str,
) -> Result<(Vec<u8>, bool), ErroCifrado> {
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
pub(super) fn conferir_perms(dados: &DicionarioCifra, chave: &[u8]) -> Result<(), ErroCifrado> {
    let Some(perms) = texto_do_dict(&dados.dict, b"Perms").filter(|v| v.len() == 16) else {
        // Sem /Perms não é o padrão V5, mas a chave já se provou
        // pelo /U ou /O; não inventar recusa.
        return Ok(());
    };
    let claro = primitivas::aes_ecb_decifrar(chave, &perms);
    // Bytes 0–3: o próprio `/P` (little-endian); 4–7: 0xFF;
    // byte 8: 'T'/'F' do EncryptMetadata; 9–11: "adb". Sem
    // conferir o `/P` daqui, adulterar o `/P` do dicionário
    // (permissão a mais) passava batido: o /Perms existe
    // justamente pra amarrar os dois.
    let p_perms = i32::from_le_bytes([claro[0], claro[1], claro[2], claro[3]]);
    let metadados = if dados.criptografa_metadados {
        b'T'
    } else {
        b'F'
    };
    if p_perms != dados.permissoes.bruto()
        || claro[4..8] != [0xFF, 0xFF, 0xFF, 0xFF]
        || claro[8] != metadados
        || &claro[9..12] != b"adb"
    {
        return Err(ErroCifrado::Malformado("/Perms não confere".to_string()));
    }
    Ok(())
}
