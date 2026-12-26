//! Parte de `deteccao_pdf.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::conteudo::{self, Tipo};
use crate::deteccao::{self, Colunas};
use crate::modelo::{Caixinha, Campo, Formatacao, LinhaTexto, Retangulo};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::path::Path;

pub fn herdar_fontes(caminho: &Path, pagina: usize, blocos: &mut [crate::modelo::Bloco]) {
    herdar_fontes_com_senha(caminho, None, pagina, blocos)
}

/// Igual a `herdar_fontes`, com a senha do PDF cifrado.
pub fn herdar_fontes_com_senha(
    caminho: &Path,
    senha: Option<&str>,
    pagina: usize,
    blocos: &mut [crate::modelo::Bloco],
) {
    let Some((doc, _)) = carregar(caminho, senha) else {
        return;
    };
    let paginas = doc.get_pages();
    let Some(&pagina_id) = paginas.get(&(pagina as u32 + 1)) else {
        return;
    };
    herdar_no_doc(&doc, pagina_id, pagina, blocos);
}

pub(super) fn herdar_no_doc(
    doc: &Document,
    pagina_id: ObjectId,
    pagina: usize,
    blocos: &mut [crate::modelo::Bloco],
) {
    let recursos = conteudo::recursos_pagina(doc, pagina_id);
    let caixa = conteudo::caixa_pagina(doc, pagina_id);
    let mut grupos = conteudo::grupos_da_pagina(doc, pagina_id);
    for grupo in &mut grupos {
        grupo.area = grupo.area.map(|a| caixa.para_tela(a));
    }
    // Texto dentro de Form XObject: grupos só pra herança
    // (Tc/kern/cor/recurso), com os recursos do form.
    let mut grupos_form = conteudo::grupos_texto_em_forms(doc, pagina_id);
    for (grupo, _) in &mut grupos_form {
        grupo.area = grupo.area.map(|a| caixa.para_tela(a));
    }
    let todos: Vec<(&conteudo::Grupo, Option<&Dictionary>)> = grupos
        .iter()
        .map(|g| (g, None))
        .chain(grupos_form.iter().map(|(g, r)| (g, Some(r))))
        .collect();
    for bloco in blocos.iter_mut().filter(|b| b.pagina == pagina) {
        // Grupo do bloco é o de maior sobreposição com ele,
        // não o primeiro na mesma altura: em tabela, a linha
        // tem número branco, texto preto e outra coluna na
        // mesma faixa — pegar o primeiro herdava fonte/cor/
        // tamanho do vizinho e clicar quebrava a formatação.
        let grupo = todos
            .iter()
            .filter(|(g, _)| g.tipo == Tipo::Texto && !g.invisivel)
            .filter_map(|(g, recursos_grupo)| {
                let a = g.area?;
                let largura =
                    (a.direita().min(bloco.area.direita()) - a.x.max(bloco.area.x)).max(0.0);
                let altura = (a.baixo().min(bloco.area.baixo()) - a.y.max(bloco.area.y)).max(0.0);
                let sobreposicao = largura * altura;
                (sobreposicao > 0.0).then_some((sobreposicao, *g, *recursos_grupo))
            })
            .fold(
                None::<(f64, &conteudo::Grupo, Option<&Dictionary>)>,
                |melhor, atual| {
                    match melhor {
                        // Empate prático (sombra deslocada 0,75pt
                        // do título): vale o grupo desenhado por
                        // último, que é o texto de verdade — a
                        // sombra cinza vinha antes e roubava a cor.
                        Some((area, grupo, recursos_grupo))
                            if atual.0 < area * 0.98
                                || (atual.0 < area * 1.02 && atual.1.ordem < grupo.ordem) =>
                        {
                            Some((area, grupo, recursos_grupo))
                        }
                        _ => Some(atual),
                    }
                },
            )
            .map(|(_, g, r)| (g, r));
        // Herdar fiel: tamanho exato em pt e cor exata do
        // trecho (não o aproximado da caixa da linha nem preto
        // padrão) + família/peso/estilo da fonte original.
        // Clicar pra editar não muda a letra; só a barra muda.
        if let Some((grupo, recursos_grupo)) = grupo {
            bloco.ordem_desenho = grupo.ordem_desenho;
            if grupo.tamanho_fonte > 0.0 {
                bloco.formato.tamanho = grupo.tamanho_fonte;
            }
            // Espaçamento/escala do original: editar título
            // com tracking ou condensado sem saltar de largura.
            // Tw/Tc em bloco justificado são o esticão da
            // justificação (a cópia grava assim), não
            // espaçamento escolhido: herdar e ainda
            // justificar no editor contava duas vezes e a
            // linha requebrava ao reabrir a cópia (Socorro -
            // virava Socorro / - SPX). Quem distribui é a
            // justificação (posicao_linha).
            if bloco.formato.alinhamento == crate::modelo::Alinhamento::Justificado {
                bloco.formato.espacamento_letras = 0.0;
                bloco.formato.espacamento_palavras = 0.0;
            } else {
                bloco.formato.espacamento_letras = grupo.espacamento_letras;
                bloco.formato.espacamento_palavras = grupo.espacamento_palavras;
            }
            if grupo.escala_horizontal > 0.05 {
                bloco.formato.escala_horizontal = grupo.escala_horizontal;
            }
            if let Some(cor) = grupo.cor {
                bloco.formato.cor = cor;
            }
            if let Some(nome) = grupo.recurso.as_deref()
                && let Some(original) =
                    crate::fonte::analisar_original(doc, recursos_grupo.unwrap_or(&recursos), nome)
            {
                // Espaço só como ajuste TJ: o ajuste já
                // entrou no espaçamento de palavras; desconta
                // a largura do glifo de espaço da fonte, que
                // a medida/redesenho soma por cima (no subset
                // dos Poemas ela é zero; noutra fonte, contar
                // os dois alargava cada espaço).
                if grupo.espaco_sem_glifo
                    && bloco.formato.alinhamento != crate::modelo::Alinhamento::Justificado
                    && let Some(largura_espaco) =
                        original.larguras().and_then(|l| l.get(&' ').copied())
                {
                    bloco.formato.espacamento_palavras -= largura_espaco
                        * bloco.formato.tamanho
                        * bloco.formato.escala_horizontal.clamp(0.1, 4.0);
                }
                bloco.formato.familia = original.familia;
                bloco.formato.negrito = original.negrito;
                bloco.formato.italico = original.italico;
                if !original.base_font.is_empty() {
                    // Nome humano (sem subset/estilo grudado):
                    // é o que a lateral mostra e o que a busca
                    // da família exata usa.
                    bloco.fonte_original =
                        Some(crate::fonte_tela::nome_exibicao(&original.base_font));
                    bloco.fonte_recurso = Some(nome.to_string());
                }
            }
            bloco.formato.nome_fonte = None;
            bloco.formato_original = bloco.formato.clone();
        }
        // Âncora de cada linha original (origem/base dos
        // grupos de texto dentro da área): redesenhar nela
        // mantém tinta e base no lugar, sem depender de
        // avanço/tinta caligráficos. Só guarda quando o nº
        // de faixas casa com o nº de linhas reconhecidas —
        // faixa a mais/menos é vizinho ou trecho solto, e
        // âncora errada desloca mais que a conta genérica.
        {
            let linhas_originais = (bloco.texto_original.matches('\n').count() + 1)
                .max(bloco.quebras_originais.len() + 1);
            let mut faixas: Vec<(f64, f64)> = Vec::new();
            for (grupo, _) in todos
                .iter()
                .filter(|(g, _)| g.tipo == Tipo::Texto && !g.invisivel)
            {
                let Some(area) = grupo.area else { continue };
                let centro_x = area.x + area.largura / 2.0;
                let centro_y = area.y + area.altura / 2.0;
                if centro_x < bloco.area.x - 4.0
                    || centro_x > bloco.area.direita() + 4.0
                    || centro_y < bloco.area.y - 2.0
                    || centro_y > bloco.area.baixo() + 2.0
                    || grupo.tamanho_fonte <= 0.0
                {
                    continue;
                }
                // Base da linha: topo do grupo nasce 0,85 do
                // tamanho acima dela (conta do conteudo).
                let base = area.y + grupo.tamanho_fonte * 0.85;
                if let Some(faixa) = faixas
                    .iter_mut()
                    .find(|(_, b)| (base - *b).abs() < bloco.formato.tamanho.max(1.0) * 0.4)
                {
                    faixa.0 = faixa.0.min(area.x);
                } else {
                    faixas.push((area.x, base));
                }
            }
            faixas.sort_by(|a, b| a.1.total_cmp(&b.1));
            if faixas.len() == linhas_originais && !faixas.is_empty() {
                // Entrelinha pelo passo real das bases: pela
                // altura da tinta a caligrafia estimava passo
                // curto (B5 dos Poemas: 32 contra 42 reais) e
                // a segunda linha subia ao redesenhar.
                if faixas.len() > 1 && bloco.formato.tamanho > 0.0 {
                    let mut passos: Vec<f64> =
                        faixas.windows(2).map(|par| par[1].1 - par[0].1).collect();
                    passos.sort_by(f64::total_cmp);
                    let passo = passos[passos.len() / 2];
                    if passo > 0.0 {
                        let espacamento = (passo / (bloco.formato.tamanho * 1.25)).clamp(0.35, 1.8);
                        bloco.formato.espacamento_linhas = espacamento;
                        bloco.formato_original.espacamento_linhas = espacamento;
                    }
                }
                bloco.ancoras_linhas = faixas;
            }
        }
        // Trechos com estilo próprio (negrito/itálico no meio):
        // abrir pra editar não achata. Percorre os grupos do
        // bloco em ordem de leitura avançando um cursor no
        // texto — glifo por objeto (Skia) decodifica pelo
        // ToUnicode da fonte, e o cursor impede a letra
        // solta de casar com ocorrência anterior igual.
        let mut trechos: Vec<crate::modelo::TrechoEstilo> = Vec::new();
        let mut cursor = 0usize;
        for (grupo, recursos_grupo) in todos.iter().filter(|(g, _)| {
            g.tipo == Tipo::Texto
                && !g.invisivel
                && g.area
                    .map(|a| {
                        let centro_y = a.y + a.altura / 2.0;
                        centro_y >= bloco.area.y - 2.0
                            && centro_y <= bloco.area.baixo() + 2.0
                            && a.x >= bloco.area.x - 4.0
                            && a.x <= bloco.area.direita() + 2.0
                    })
                    .unwrap_or(false)
        }) {
            let Some(nome) = grupo.recurso.as_deref() else {
                continue;
            };
            let Some(original) =
                crate::fonte::analisar_original(doc, recursos_grupo.unwrap_or(&recursos), nome)
            else {
                continue;
            };
            let mostrado = texto_mostrado_fonte(grupo, &original);
            let mostrado = mostrado.trim();
            if mostrado.is_empty() {
                continue;
            }
            let Some(pos) = bloco.texto[cursor..]
                .find(mostrado)
                .filter(|pos| *pos <= 60)
            else {
                continue;
            };
            let inicio_byte = cursor + pos;
            cursor = inicio_byte + mostrado.len();
            // Trecho próprio também por cor, tamanho ou
            // elevação (palavra vermelha/maior, sobrescrito):
            // só negrito/itálico achatava o resto ao editar.
            let cor_trecho = grupo.cor.filter(|c| *c != bloco.formato.cor);
            let tamanho_trecho = (grupo.tamanho_fonte > 0.0
                && (grupo.tamanho_fonte - bloco.formato.tamanho).abs() > 0.5)
                .then_some(grupo.tamanho_fonte);
            let elevacao_trecho = if grupo.elevacao.abs() > 0.5 {
                grupo.elevacao
            } else {
                0.0
            };
            if original.negrito == bloco.formato.negrito
                && original.italico == bloco.formato.italico
                && cor_trecho.is_none()
                && tamanho_trecho.is_none()
                && elevacao_trecho == 0.0
            {
                continue;
            }
            let inicio = bloco.texto[..inicio_byte].chars().count();
            let fim = inicio + mostrado.chars().count();
            // Glifos vizinhos do mesmo estilo viram um trecho só.
            if let Some(ultimo) = trechos.last_mut()
                && ultimo.fim == inicio
                && ultimo.negrito == original.negrito
                && ultimo.italico == original.italico
                && ultimo.cor == cor_trecho
                && ultimo.tamanho == tamanho_trecho
                && (ultimo.elevacao - elevacao_trecho).abs() < 0.5
            {
                ultimo.fim = fim;
            } else {
                trechos.push(crate::modelo::TrechoEstilo {
                    inicio,
                    fim,
                    negrito: original.negrito,
                    italico: original.italico,
                    cor: cor_trecho,
                    tamanho: tamanho_trecho,
                    elevacao: elevacao_trecho,
                });
            }
        }
        bloco.trechos = trechos.clone();
        bloco.trechos_originais = trechos;
    }
}

/// Texto mostrado decodificado pela fonte do grupo
/// (ToUnicode/Differences); sem mapa, cai no WinAnsi.
pub(super) fn texto_mostrado_fonte(
    grupo: &conteudo::Grupo,
    fonte: &crate::fonte::FonteOriginal,
) -> String {
    let mut bytes = Vec::new();
    for op in &grupo.ops {
        match op.operator.as_str() {
            "Tj" | "'" | "\"" => {
                if let Some(Object::String(b, _)) = op.operands.last() {
                    bytes.extend_from_slice(b);
                }
            }
            "TJ" => {
                if let Some(Object::Array(partes)) = op.operands.first() {
                    for parte in partes {
                        if let Object::String(b, _) = parte {
                            bytes.extend_from_slice(b);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    fonte
        .decodificar(&bytes)
        .unwrap_or_else(|| decodificar_winansi(&bytes))
}

pub(super) fn decodificar_winansi(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| match b {
            0x80 => '\u{20ac}',
            0x82 => '\u{201a}',
            0x83 => '\u{0192}',
            0x84 => '\u{201e}',
            0x85 => '\u{2026}',
            0x86 => '\u{2020}',
            0x87 => '\u{2021}',
            0x88 => '\u{02c6}',
            0x89 => '\u{2030}',
            0x8a => '\u{0160}',
            0x8b => '\u{2039}',
            0x8c => '\u{0152}',
            0x8e => '\u{017d}',
            0x91 => '\u{2018}',
            0x92 => '\u{2019}',
            0x93 => '\u{201c}',
            0x94 => '\u{201d}',
            0x95 => '\u{2022}',
            0x96 => '\u{2013}',
            0x97 => '\u{2014}',
            0x98 => '\u{02dc}',
            0x99 => '\u{2122}',
            0x9a => '\u{0161}',
            0x9b => '\u{203a}',
            0x9c => '\u{0153}',
            0x9e => '\u{017e}',
            0x9f => '\u{0178}',
            outro => *outro as char,
        })
        .collect()
}

/// Imagens originais da página, pelo objeto (pra mover sem raster).
pub fn imagens(caminho: &Path, pagina: usize) -> Vec<crate::modelo::ImagemOriginal> {
    imagens_com_senha(caminho, None, pagina)
}

/// Igual a `imagens`, com a senha do PDF cifrado.
pub fn imagens_com_senha(
    caminho: &Path,
    senha: Option<&str>,
    pagina: usize,
) -> Vec<crate::modelo::ImagemOriginal> {
    let Some((doc, _)) = carregar(caminho, senha) else {
        return Vec::new();
    };
    let paginas = doc.get_pages();
    let Some(&pagina_id) = paginas.get(&(pagina as u32 + 1)) else {
        return Vec::new();
    };
    conteudo::imagens_da_pagina(&doc, pagina_id, pagina)
}
