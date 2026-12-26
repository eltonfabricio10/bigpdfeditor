//! Fonte semelhante do sistema pra letra fora do subset /
//! bloco cuja fonte original não é reutilizável.
//!
//! Conta (menor = mais próxima), explicada no relatório do
//! lote: cobertura do texto é requisito (sem glifo, fora);
//! larguras dos glifos originais (/Widths do PDF) contra as
//! da candidata pesam mais (6× o erro médio em em, mais
//! 2× o desvio da largura total do texto); peso real
//! (OS/2 usWeightClass contra FontWeight/nome do original)
//! 0,35 por 100 de diferença; altura-x 2× a diferença em
//! em; classe errada (serifa/sem serifa/mono) +2,5;
//! itálico trocado +5; nome com palavra em comum −0,5.
//! Antes era sempre Liberation da classe: Garamond, caligrafia
//! e Montserrat ExtraBold caíam na mesma equivalente fraca.

#![allow(unused_imports)]
use super::*;
use std::collections::HashMap;

/// O que se sabe da fonte original pra procurar a parecida.
pub struct AlvoSemelhante<'a> {
    pub familia: Familia,
    pub negrito: bool,
    pub italico: bool,
    /// Peso real do original (100..1000).
    pub peso: u16,
    /// Altura-x do original em em, se declarada.
    pub altura_x: Option<f64>,
    /// Larguras originais por caractere (fração do em).
    pub larguras: Option<&'a HashMap<char, f64>>,
    /// Nome original (pra palavra em comum).
    pub nome_original: &'a str,
    /// Texto que a candidata precisa cobrir inteiro.
    pub texto: &'a str,
}

fn palavras(nome: &str) -> Vec<String> {
    nome.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| p.len() >= 4)
        .map(|p| p.to_string())
        .collect()
}

/// Pontuação da candidata contra o alvo; `None` = não cobre
/// o texto ou é restrita pra embutir. Pura e testável.
pub fn pontuar_semelhante(candidata: &FonteSistema, alvo: &AlvoSemelhante) -> Option<f64> {
    if candidata.restrita() {
        return None;
    }
    let cobre = alvo
        .texto
        .chars()
        .filter(|c| !c.is_control())
        .all(|c| candidata.glifo(c).is_some());
    if !cobre {
        return None;
    }
    let (familia_c, _, _) = crate::fonte::inferir_estilo(&candidata.nome);
    let mut pontos = 0.0;
    if familia_c != alvo.familia {
        pontos += 2.5;
    }
    if candidata.italico() != alvo.italico {
        pontos += 5.0;
    }
    pontos += (f64::from(candidata.peso()) - f64::from(alvo.peso)).abs() / 100.0 * 0.35;
    // Empate sem larguras/nome: família comum e bem
    // desenhada ganha de fonte obscura (cmr10 vencendo
    // Helvetica no preenchimento).
    let nome_c = candidata.nome.to_lowercase();
    if [
        "liberation",
        "dejavu",
        "noto sans",
        "noto serif",
        "nimbus",
        "carlito",
        "caladea",
    ]
    .iter()
    .any(|f| nome_c.contains(f))
    {
        pontos -= 0.3;
    }
    if let Some(altura_x) = alvo.altura_x
        && candidata.altura_x() > 0.0
    {
        pontos += (candidata.altura_x() - altura_x).abs() * 2.0;
    }
    if let Some(larguras) = alvo.larguras {
        let (mut soma, mut n) = (0.0, 0usize);
        let (mut total_orig, mut total_cand) = (0.0, 0.0);
        for c in alvo.texto.chars().filter(|c| !c.is_whitespace()) {
            if let Some(original) = larguras.get(&c).copied().filter(|w| *w > 0.01) {
                let cand = candidata.largura(c);
                soma += (cand - original).abs();
                total_orig += original;
                total_cand += cand;
                n += 1;
            }
        }
        if n >= 3 {
            pontos += soma / n as f64 * 6.0;
            if total_orig > 0.0 {
                pontos += (total_cand / total_orig - 1.0).abs() * 2.0;
            }
        }
    }
    let do_original = palavras(alvo.nome_original);
    if palavras(&candidata.nome)
        .iter()
        .any(|p| do_original.contains(p))
    {
        pontos -= 0.5;
    }
    Some(pontos)
}

/// Candidatas do sistema parseadas uma vez por processo:
/// fc-list inteiro, sem emoji/símbolo/script decorativo que
/// nunca é a equivalente de texto comum. Parsear a cada
/// bloco custava segundos; a lista é do sistema, não muda
/// durante a sessão.
fn candidatas() -> Vec<FonteSistema> {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<Vec<FonteSistema>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    let mut guardado = cache.lock().unwrap_or_else(|e| e.into_inner());
    if !guardado.is_empty() {
        return guardado.clone();
    }
    let mut lista: Vec<FonteSistema> = Vec::new();
    if let Ok(saida) = std::process::Command::new("fc-list")
        .args(["-f", "%{family}\t%{style}\t%{file}\t%{index}\n"])
        .output()
    {
        let texto = String::from_utf8_lossy(&saida.stdout);
        let mut vistos = std::collections::HashSet::new();
        for linha in texto.lines() {
            let mut partes = linha.split('\t');
            let (Some(familia), Some(estilo), Some(caminho)) =
                (partes.next(), partes.next(), partes.next())
            else {
                continue;
            };
            let familia = familia.split(',').next().unwrap_or(familia).trim();
            let minuscula = familia.to_lowercase();
            if [
                "emoji",
                "symbol",
                "math",
                "music",
                "braille",
                "signwriting",
                "hieroglyph",
                "cuneiform",
                "dingbat",
                "ornament",
                "color",
            ]
            .iter()
            .any(|ruim| minuscula.contains(ruim))
            {
                continue;
            }
            let indice: u32 = partes
                .next()
                .and_then(|i| i.trim().parse().ok())
                .unwrap_or(0);
            if !vistos.insert((caminho.to_string(), indice)) {
                continue;
            }
            if lista.len() >= 600 {
                break;
            }
            if let Ok(bytes) = std::fs::read(caminho) {
                // Nome = família + estilo: é dele que a classe
                // e o peso pelo nome saem na pontuação.
                let nome = format!("{familia} {estilo}");
                if let Some(fonte) = ler_fonte(bytes, nome, indice) {
                    lista.push(fonte);
                }
            }
        }
    }
    *guardado = lista.clone();
    lista
}

/// A fonte do sistema mais parecida com o alvo, com a
/// pontuação dela. Sem fc-list/candidata, `None` (quem
/// chama cai na equivalente da classe de sempre).
pub fn localizar_semelhante(alvo: &AlvoSemelhante) -> Option<(FonteSistema, f64)> {
    candidatas()
        .into_iter()
        .filter_map(|candidata| {
            pontuar_semelhante(&candidata, alvo).map(|pontos| (candidata, pontos))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}
