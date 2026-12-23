//! Parte de `imagem_inline.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use lopdf::{Dictionary, Object, Stream, StringFormat};
use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

// Leitor de tokens do fluxo (respeita string, comentário, nome)
// ---------------------------------------------------------------------

#[derive(Debug, PartialEq)]
pub(super) enum TipoToken {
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
pub(super) struct Token {
    pub(super) tipo: TipoToken,
    pub(super) inicio: usize,
    pub(super) fim: usize,
}

pub(super) struct Leitor<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) pos: usize,
}

pub(super) fn eh_branco(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}

pub(super) fn eh_delimitador(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

impl<'a> Leitor<'a> {
    pub(super) fn proximo(&mut self) -> Option<Token> {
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

    pub(super) fn ler_texto_literal(&mut self) -> Vec<u8> {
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

    pub(super) fn ler_texto_hex(&mut self) -> Vec<u8> {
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
    pub(super) fn valor(&mut self) -> Option<Object> {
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
                        texto.parse::<f64>().ok().map(Object::Real)
                    }
                }
            },
            _ => None,
        }
    }
}
