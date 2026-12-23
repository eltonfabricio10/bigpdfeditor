//! Parte de `cifrado.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::modelo::Modo;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use std::collections::HashSet;
use std::fmt;

// ---------------------------------------------------------------------
// Primitivas (sem crate nova; vetores de teste no fim do arquivo)
// ---------------------------------------------------------------------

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
    pub(super) const DESLOCAMENTOS: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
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
pub(super) fn primos(n: usize) -> Vec<u64> {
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
pub(super) fn constante(primo: u64, grau: u32, bits: u32) -> u64 {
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
pub(super) fn menor_igual(a: &[u64], b: &[u64]) -> bool {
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

pub(super) fn potencia(base: u128, grau: u32) -> Vec<u64> {
    let mut resultado = vec![1u64];
    for _ in 0..grau {
        resultado = multiplicar(&resultado, base);
    }
    while resultado.len() > 1 && *resultado.last().unwrap() == 0 {
        resultado.pop();
    }
    resultado
}

pub(super) fn multiplicar(a: &[u64], b: u128) -> Vec<u64> {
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

pub(super) struct Constantes256 {
    h: [u32; 8],
    k: [u32; 64],
}

pub(super) fn constantes256() -> &'static Constantes256 {
    pub(super) static CONSTANTES: OnceLock<Constantes256> = OnceLock::new();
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

pub(super) struct Constantes512 {
    h512: [u64; 8],
    h384: [u64; 8],
    k: [u64; 80],
}

pub(super) fn constantes512() -> &'static Constantes512 {
    pub(super) static CONSTANTES: OnceLock<Constantes512> = OnceLock::new();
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

pub(super) fn sha512_interno(dados: &[u8], h_inicial: [u64; 8]) -> [u8; 64] {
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
pub(super) fn multiplicar_gf(mut a: u8, mut b: u8) -> u8 {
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

pub(super) fn sbox() -> &'static ([u8; 256], [u8; 256]) {
    pub(super) static SBOX: OnceLock<([u8; 256], [u8; 256])> = OnceLock::new();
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

pub(super) struct Aes {
    chaves_rodada: Vec<[u8; 16]>,
}

impl Aes {
    pub(super) fn new(chave: &[u8]) -> Self {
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

    pub(super) fn cifrar_bloco(&self, bloco: &[u8]) -> [u8; 16] {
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

    pub(super) fn decifrar_bloco(&self, bloco: &[u8]) -> [u8; 16] {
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

pub(super) fn somar_chave(estado: &mut [u8; 16], chave: &[u8; 16]) {
    for i in 0..16 {
        estado[i] ^= chave[i];
    }
}

// Estado em ordem de coluna: estado[coluna*4 + linha].
pub(super) fn deslocar_linhas(estado: &mut [u8; 16]) {
    let copia = *estado;
    for linha in 0..4 {
        for coluna in 0..4 {
            estado[coluna * 4 + linha] = copia[((coluna + linha) % 4) * 4 + linha];
        }
    }
}

pub(super) fn deslocar_linhas_inverso(estado: &mut [u8; 16]) {
    let copia = *estado;
    for linha in 0..4 {
        for coluna in 0..4 {
            estado[coluna * 4 + linha] = copia[((coluna + 4 - linha) % 4) * 4 + linha];
        }
    }
}

pub(super) fn misturar_colunas(estado: &mut [u8; 16]) {
    for coluna in 0..4 {
        let a = [
            estado[coluna * 4],
            estado[coluna * 4 + 1],
            estado[coluna * 4 + 2],
            estado[coluna * 4 + 3],
        ];
        estado[coluna * 4] = multiplicar_gf(a[0], 2) ^ multiplicar_gf(a[1], 3) ^ a[2] ^ a[3];
        estado[coluna * 4 + 1] = a[0] ^ multiplicar_gf(a[1], 2) ^ multiplicar_gf(a[2], 3) ^ a[3];
        estado[coluna * 4 + 2] = a[0] ^ a[1] ^ multiplicar_gf(a[2], 2) ^ multiplicar_gf(a[3], 3);
        estado[coluna * 4 + 3] = multiplicar_gf(a[0], 3) ^ a[1] ^ a[2] ^ multiplicar_gf(a[3], 2);
    }
}

pub(super) fn misturar_colunas_inverso(estado: &mut [u8; 16]) {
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

#[cfg(test)]
mod testes_primitivas {
    use super::*;
    use super::*;

    pub(super) fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    pub(super) fn vetores_conhecidos() {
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
