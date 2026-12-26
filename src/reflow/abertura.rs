//! Abertura da edição sem bagunçar (prioridade do Elton,
//! 2026-12-26): só abrir, antes de digitar, não pode mudar
//! quebra, posição nem tamanho. O bloco é a unidade: o
//! editor abre com as linhas reconhecidas pelo motor como
//! verdade inicial, e reflow só depois que o usuário altera
//! o texto.
//!
//! O defeito: o parágrafo detectado guarda o texto corrido
//! (linhas juntas por espaço) e as quebras originais à
//! parte. O editor recebia o texto corrido e o GtkTextView
//! requebrava sozinho, com a métrica da fonte de tela —
//! fonte substituta um fio mais larga já jogava a última
//! palavra pra linha de baixo e o texto “se bagunçava tudo”
//! ao clicar. Aqui as quebras originais entram no buffer
//! como quebra dura (espaço vira `\n`, mesmo nº de
//! caracteres, trechos não deslocam) e voltam a espaço ao
//! sincronizar pro modelo: o parágrafo continua corrido por
//! dentro, só a exibição inicial é a folha como reconhecida.

use super::*;

/// Texto que o editor mostra ao abrir o bloco: inalterado,
/// as linhas originais separadas por quebra dura; já
/// editado, o texto como está (quem editou manda).
pub fn texto_abertura_editor(bloco: &Bloco) -> String {
    if bloco.texto != bloco.texto_original || bloco.quebras_originais.is_empty() {
        return bloco.texto.clone();
    }
    // Troca o espaço da quebra por `\n` na posição exata:
    // mesmo nº de caracteres do texto corrido, então cursor
    // e trechos de estilo não deslocam um fio.
    let mut chars: Vec<char> = bloco.texto_original.chars().collect();
    for pos in &bloco.quebras_originais {
        if let Some(c) = chars.get_mut(*pos)
            && *c == ' '
        {
            *c = '\n';
        }
    }
    chars.into_iter().collect()
}

/// Texto do modelo a partir do buffer do editor: as
/// quebras duras da abertura voltam a espaço, menos onde o
/// usuário mexeu (Enter que ele digitou fica). Sem isto, a
/// primeira tecla gravava `\n` em cada quebra original e o
/// parágrafo virava pedaços que não refluem entre si.
pub fn texto_do_editor(bloco: &Bloco, buffer: &str) -> String {
    let abertura = texto_abertura_editor(bloco);
    if abertura == bloco.texto {
        return buffer.to_string();
    }
    if buffer == abertura {
        return bloco.texto.clone();
    }
    // Região alterada entre abertura e buffer: prefixo e
    // sufixo comuns ficam; quebra da abertura fora da
    // região é exibição (volta a espaço), dentro é do
    // usuário (fica).
    let a: Vec<char> = abertura.chars().collect();
    let b: Vec<char> = buffer.chars().collect();
    let mut prefixo = 0;
    while prefixo < a.len().min(b.len()) && a[prefixo] == b[prefixo] {
        prefixo += 1;
    }
    let mut sufixo = 0;
    while sufixo < a.len().min(b.len()) - prefixo
        && a[a.len() - 1 - sufixo] == b[b.len() - 1 - sufixo]
    {
        sufixo += 1;
    }
    // Posições das quebras de exibição na abertura.
    let quebras: Vec<usize> = bloco
        .quebras_originais
        .iter()
        .copied()
        .filter(|pos| *pos < a.len() && a[*pos] == '\n')
        .collect();
    let deslocamento = b.len() as isize - a.len() as isize;
    let mut resultado: Vec<char> = b.clone();
    for pos in quebras {
        let pos_buffer = if pos < prefixo {
            Some(pos)
        } else if pos >= a.len() - sufixo {
            usize::try_from(pos as isize + deslocamento).ok()
        } else {
            None
        };
        if let Some(pos_buffer) = pos_buffer
            && resultado.get(pos_buffer) == Some(&'\n')
        {
            resultado[pos_buffer] = ' ';
        }
    }
    resultado.into_iter().collect()
}

/// Fator do tamanho do editor medido neste bloco: a linha
/// original mais larga, medida na fonte do editor, tem que
/// caber na largura do editor sem requebrar. Cabe, fator 1
/// (abrir é no-op visual, sem o encolhimento global de
/// 0,99); não cabe, encolhe só o que falta, com piso de
/// 0,85 pra letra não sumir. Inserido/fonte escolhida pelo
/// nome é fonte do programa: fator 1, como antes.
pub fn fator_abertura_editor(
    bloco: &Bloco,
    largura_editor: f64,
    formato_editor: &Formatacao,
    escala_trechos: f64,
) -> f64 {
    if bloco.eh_inserido() || bloco.formato.nome_fonte.is_some() {
        return 1.0;
    }
    if !largura_editor.is_finite() || largura_editor <= 0.0 {
        return fator_tamanho_editor(bloco, true);
    }
    // Recuo da primeira linha come largura útil dela.
    let recuo = bloco.formato.recuo_primeira_linha.max(0.0);
    let mais_larga = linhas_texto_original(bloco)
        .iter()
        .enumerate()
        .map(|(i, linha)| {
            largura_texto(linha, formato_editor) * escala_trechos + if i == 0 { recuo } else { 0.0 }
        })
        .fold(0.0f64, f64::max);
    if mais_larga <= largura_editor {
        1.0
    } else {
        (largura_editor / mais_larga).clamp(0.85, 1.0)
    }
}

/// Distribuição do justificado ao abrir: com quebra dura de
/// exibição, o Gtk não estica a linha (justifica só linha
/// quebrada por wrap, não fim de parágrafo) e a borda
/// direita do parágrafo justificado desmanchava ao clicar.
/// Aqui o respiro que falta pra linha encostar na margem
/// vira extra por espaço, medido linha a linha — mesma
/// conta da prévia/cópia (`posicao_linha`), última linha
/// não estica. Devolve (posição do espaço em caracteres,
/// extra em pt); vazio fora do justificado inalterado.
pub fn distribuicao_justificada(
    bloco: &Bloco,
    largura_editor: f64,
    formato_editor: &Formatacao,
    escala_trechos: f64,
) -> Vec<(usize, f64)> {
    if bloco.formato.alinhamento != crate::modelo::Alinhamento::Justificado
        || bloco.texto != bloco.texto_original
        || (bloco.quebras_originais.is_empty() && !justificado_continua(bloco))
        || !largura_editor.is_finite()
    {
        return Vec::new();
    }
    let abertura: Vec<char> = texto_abertura_editor(bloco).chars().collect();
    let linhas = linhas_texto_original(bloco);
    let mut resultado = Vec::new();
    let mut inicio = 0usize;
    for (indice, linha) in linhas.iter().enumerate() {
        let fim = inicio + linha.chars().count();
        // Segmento de estilo de uma linha justificada que
        // continua distribui igual linha cheia; última
        // linha de parágrafo não estica.
        if indice + 1 < linhas.len() || justificado_continua(bloco) {
            let recuo = if indice == 0 {
                bloco.formato.recuo_primeira_linha.max(0.0)
            } else {
                0.0
            };
            let medida = largura_texto(linha, formato_editor) * escala_trechos + recuo;
            let espacos: Vec<usize> = (inicio..fim.min(abertura.len()))
                .filter(|pos| abertura[*pos] == ' ')
                .collect();
            if !espacos.is_empty() && medida < largura_editor {
                let extra = ((largura_editor - medida) / espacos.len() as f64)
                    .min(bloco.formato.tamanho.max(1.0) * 1.5);
                if extra > 0.05 {
                    resultado.extend(espacos.into_iter().map(|pos| (pos, extra)));
                }
            }
        }
        inicio = fim + 1;
    }
    resultado
}
