//! Abertura da edição sem bagunçar (prioridade de produto,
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

/// Dois caracteres são o mesmo ponto do texto: iguais, a
/// quebra dura de exibição no lugar do espaço do modelo, ou
/// só caixa diferente (bloco em caixa alta: o modelo grava
/// maiúscula, o buffer guarda o que ele digitou).
fn mesmo_ponto(modelo: char, buffer: char) -> bool {
    modelo == buffer
        || (modelo == ' ' && buffer == '\n')
        || modelo.to_lowercase().eq(buffer.to_lowercase())
}

/// Prefixo e sufixo comuns entre modelo e buffer, contando
/// quebra de exibição e caixa como mesmo ponto.
fn prefixo_sufixo(modelo: &[char], buffer: &[char]) -> (usize, usize) {
    let mut prefixo = 0;
    while prefixo < modelo.len().min(buffer.len()) && mesmo_ponto(modelo[prefixo], buffer[prefixo])
    {
        prefixo += 1;
    }
    let mut sufixo = 0;
    while sufixo < modelo.len().min(buffer.len()) - prefixo
        && mesmo_ponto(
            modelo[modelo.len() - 1 - sufixo],
            buffer[buffer.len() - 1 - sufixo],
        )
    {
        sufixo += 1;
    }
    (prefixo, sufixo)
}

/// Texto do modelo a partir do buffer do editor: as
/// quebras duras da abertura voltam a espaço, menos onde o
/// usuário mexeu (Enter que ele digitou fica). Vale também
/// depois da primeira sincronização, com o bloco já
/// editado: o buffer continua com as quebras de exibição
/// enquanto ele digita, e cada sincronização nova tem de
/// reconhecê-las — antes, bloco editado devolvia o buffer
/// cru, a tela achava que era outro texto e resetava o
/// buffer inteiro, jogando o cursor pra última letra ao
/// apagar uma letra no meio do parágrafo.
pub fn texto_do_editor(bloco: &Bloco, buffer: &str) -> String {
    // Bloco ainda inalterado: a abertura é conhecida, então
    // o diff contra ela separa quebra de exibição de Enter
    // digitado sem ambiguidade.
    let abertura = texto_abertura_editor(bloco);
    if abertura != bloco.texto {
        if buffer == abertura {
            return bloco.texto.clone();
        }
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
        let deslocamento = b.len() as isize - a.len() as isize;
        let mut resultado: Vec<char> = b.clone();
        for pos in &bloco.quebras_originais {
            let pos_buffer = if *pos < prefixo {
                Some(*pos)
            } else if *pos >= a.len() - sufixo {
                usize::try_from(*pos as isize + deslocamento).ok()
            } else {
                None
            };
            if let Some(pos_buffer) = pos_buffer
                && resultado.get(pos_buffer) == Some(&'\n')
            {
                resultado[pos_buffer] = ' ';
            }
        }
        return resultado.into_iter().collect();
    }
    // Bloco já editado sem marcas: diff contra o modelo,
    // quebra de exibição fora da região alterada volta a
    // espaço. A tela usa a versão com marcas, exata.
    let modelo: Vec<char> = bloco.texto.chars().collect();
    let b: Vec<char> = buffer.chars().collect();
    let (prefixo, sufixo) = prefixo_sufixo(&modelo, &b);
    let mut resultado = b.clone();
    for i in 0..prefixo {
        if resultado[i] == '\n' && modelo[i] == ' ' {
            resultado[i] = ' ';
        }
    }
    for k in 0..sufixo {
        let i = b.len() - 1 - k;
        let j = modelo.len() - 1 - k;
        if resultado[i] == '\n' && modelo[j] == ' ' {
            resultado[i] = ' ';
        }
    }
    resultado.into_iter().collect()
}

/// Texto do modelo sabendo exatamente onde estão as
/// quebras de exibição no buffer (marcas do Gtk que andam
/// com a digitação): só elas voltam a espaço; Enter que
/// ele digitou, em qualquer sincronização, fica Enter.
pub fn texto_do_editor_marcas(buffer: &str, quebras_exibicao: &[usize]) -> String {
    let mut resultado: Vec<char> = buffer.chars().collect();
    for pos in quebras_exibicao {
        if resultado.get(*pos) == Some(&'\n') {
            resultado[*pos] = ' ';
        }
    }
    resultado.into_iter().collect()
}

/// O buffer já mostra este bloco (mesmo texto, só com as
/// quebras de exibição)? Então a tela não pode trocar o
/// texto do buffer: trocar reseta cursor e seleção.
pub fn buffer_mostra_bloco(bloco: &Bloco, buffer: &str) -> bool {
    texto_do_editor(bloco, buffer) == bloco.texto
        || texto_do_editor(bloco, buffer).to_lowercase() == bloco.texto.to_lowercase()
}

/// Posição do cursor depois de trocar o texto inteiro
/// (desfazer/refazer): antes do trecho alterado fica,
/// depois dele anda junto com o deslocamento, dentro dele
/// cai no fim do trecho novo — o ponto da edição, nunca o
/// fim do bloco. Posições em caracteres.
pub fn cursor_apos_troca(antes: &str, depois: &str, cursor: usize) -> usize {
    let a: Vec<char> = antes.chars().collect();
    let d: Vec<char> = depois.chars().collect();
    let (prefixo, sufixo) = prefixo_sufixo(&a, &d);
    let cursor = cursor.min(a.len());
    if cursor < prefixo || (cursor == prefixo && d.len() <= a.len()) {
        cursor
    } else if cursor > prefixo && cursor >= a.len() - sufixo {
        (cursor as isize + d.len() as isize - a.len() as isize).max(0) as usize
    } else {
        d.len() - sufixo
    }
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
    // Respiro de um fio: linha exatamente na largura, com
    // fator 1, quebra no Gtk por arredondamento/padding e
    // a última palavra cai (foto: "o e das" encostado na
    // guia da margem). Encolher 1pt não se vê; quebrar, sim.
    let alvo = (largura_editor - 1.0).max(1.0);
    if mais_larga <= alvo {
        1.0
    } else {
        (alvo / mais_larga).clamp(0.85, 1.0)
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
            // Mesmo respiro de um fio do fator: esticar até
            // encostar exato na caixa fazia o Gtk quebrar a
            // linha cheia do justificado ao abrir.
            let alvo = (largura_editor - 1.0).max(1.0);
            if !espacos.is_empty() && medida < alvo {
                let extra = ((alvo - medida) / espacos.len() as f64)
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
