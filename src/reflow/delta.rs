//! Conta única de empurrão/posição: prévia, editor e cópia
//! usam as mesmas funções — duplicar a conta fazia cada um
//! divergir (empurrão fantasma, justificado perdido, base
//! abaixo do original).

#![allow(unused_imports)]
use super::*;
use crate::modelo::Alinhamento;

/// Altura com medição real da fonte.
pub fn altura_medido(
    texto: &str,
    largura: f64,
    formato: &Formatacao,
    medir: &dyn Fn(&str) -> f64,
) -> f64 {
    quebrar_paragrafo_medido(texto, largura, formato, medir).len() as f64 * formato.altura_linha()
}

/// Linhas que o bloco ocupava no documento: o maior entre
/// as quebras explícitas e a estimativa pela altura da
/// tinta com o passo real herdado (entrelinha do original,
/// não 1,25 genérico). Estimar pelo passo genérico contava
/// 1 linha no título de 2 do Gabarito e 3 no verso de 6
/// dos Poemas: editar um caractere empurrava a página.
pub fn linhas_originais_bloco(bloco: &Bloco) -> f64 {
    let explicitas = bloco.texto_original.matches('\n').count() as f64 + 1.0;
    let passo = bloco.formato_original.altura_linha();
    if !passo.is_finite() || passo <= 0.0 || bloco.formato_original.tamanho <= 0.0 {
        return explicitas.max(1.0);
    }
    // Quebra explícita manda: área com respiro estimava
    // linha a mais e corrigir puxava o vizinho pra cima.
    if explicitas > 1.0 {
        return explicitas;
    }
    let estimadas = ((bloco.area.altura - bloco.formato_original.tamanho * 0.9) / passo + 0.05)
        .floor()
        .max(0.0)
        + 1.0;
    estimadas.max(1.0)
}

/// Quanto o bloco editado empurra o conteúdo abaixo dele:
/// só linha a mais/menos ou espaçamento/tamanho mudado
/// empurra. Editar um caractere mantendo linhas e
/// espaçamento empurra zero — a conta antiga comparava
/// com entrelinha simples genérica e vizinho descia
/// mesmo sem nada crescer (ficha, Gabarito, Poemas).
/// Mesma conta na prévia e na cópia salva.
pub fn delta_empurra(bloco: &Bloco, linhas_novas: usize) -> f64 {
    if bloco.eh_inserido() || !bloco.foi_editado() {
        return 0.0;
    }
    if bloco.texto.trim().is_empty() {
        return -bloco.area.altura;
    }
    let altura_linha = bloco.formato.altura_linha();
    let altura_original = bloco.formato_original.altura_linha();
    if !altura_linha.is_finite() || altura_linha <= 0.0 || !bloco.area.altura.is_finite() {
        return 0.0;
    }
    let originais = linhas_originais_bloco(bloco);
    // Texto original já quebrava em tantas linhas quanto o
    // editado (verso caligráfico: linhas fundidas na
    // detecção subestimavam as originais e editar um
    // caractere empurrava 126 pt): sem linha a mais, sem
    // empurrão.
    if (altura_linha - altura_original).abs() < 0.01 && linhas_novas as f64 > originais {
        let largura = largura_bloco(bloco);
        let originais_quebradas =
            quebrar_paragrafo(&bloco.texto_original, largura, &bloco.formato_original).len();
        // Só confia na quebra do original quando a estimativa
        // errou feio (linhas fundidas: diferença de 2+). Com
        // diferença de 1 é a fonte da tela um fio mais larga:
        // a prévia desenha a linha a mais de verdade e o
        // vizinho tem que descer, senão sobrepõe a lista
        // (título Participações do vídeo).
        if linhas_novas <= originais_quebradas && originais_quebradas as f64 >= originais + 2.0 {
            return 0.0;
        }
    }
    let delta = (linhas_novas as f64 - originais) * altura_linha
        + originais * (altura_linha - altura_original);
    if delta.is_finite() { delta } else { 0.0 }
}

/// Base da linha redesenhada a partir do topo da área
/// reconhecida (caixa da tinta): 0,75 do tamanho. Com
/// 0,9 o texto editado nascia 2–4pt abaixo do original
/// em todo arquivo. Uma conta só: prévia e cópia.
pub fn base_linha(y_topo: f64, tamanho_base: f64) -> f64 {
    y_topo + tamanho_base * 0.75
}

/// Posição horizontal da linha dentro da largura útil:
/// (deslocamento inicial, espaço extra por espaço no
/// justificado). Uma conta só pra prévia e cópia —
/// forçar Esquerda por segmento perdia a justificação
/// ao sair da edição.
pub fn posicao_linha(
    alinhamento: Alinhamento,
    largura_util: f64,
    largura_texto: f64,
    espacos: usize,
    ultima: bool,
) -> (f64, f64) {
    match alinhamento {
        Alinhamento::Esquerda => (0.0, 0.0),
        Alinhamento::Centro => (((largura_util - largura_texto) / 2.0).max(0.0), 0.0),
        Alinhamento::Direita => ((largura_util - largura_texto).max(0.0), 0.0),
        Alinhamento::Justificado => {
            if ultima || espacos == 0 {
                (0.0, 0.0)
            } else {
                (
                    0.0,
                    ((largura_util - largura_texto) / espacos as f64).max(0.0),
                )
            }
        }
    }
}

/// Editando bloco vazio (apagou tudo e deu Enter): as
/// quebras até o nº de linhas original não empurram nada
/// — o vizinho fica onde estava, sem subir por trás do
/// editor. Quebra além disso empurra só o excesso, uma
/// altura de linha por Enter, sem a caixa passar por
/// cima do vizinho nem empurrar demais.
pub fn excesso_quebras_vazio(bloco: &Bloco) -> f64 {
    if bloco.eh_inserido() || !bloco.texto.trim().is_empty() {
        return 0.0;
    }
    let linhas = bloco.texto.matches('\n').count() as f64 + 1.0;
    ((linhas - linhas_originais_bloco(bloco)) * bloco.formato.altura_linha()).max(0.0)
}

/// Altura do editor do bloco: área original + o delta que
/// ele empurra. Trocar a base pra linhas × altura de
/// linha fazia a caixa crescer mais que o empurrão a cada
/// quebra (a área é a caixa da tinta, menor que linhas ×
/// entrelinha). Vazio editando mantém a área e só cresce
/// pelo excesso de quebras.
pub fn altura_editor_bloco(bloco: &Bloco) -> f64 {
    let altura_linha = bloco.formato.altura_linha();
    if bloco.eh_inserido() {
        return (linhas_bloco(bloco) as f64 * altura_linha).max(altura_linha);
    }
    if !bloco.foi_editado() {
        return bloco.area.altura.max(altura_linha * 0.8);
    }
    if bloco.texto.trim().is_empty() {
        return (bloco.area.altura + excesso_quebras_vazio(bloco)).max(altura_linha);
    }
    (bloco.area.altura + delta_empurra(bloco, linhas_bloco(bloco))).max(altura_linha)
}

/// Linhas do bloco medindo pelos trechos de estilo (small
/// caps: resto menor que o tamanho base). Medir tudo no
/// base contava 2 linhas no título de 1 (Aula 29) e a
/// moldura ao sair da edição caía pra baixo.
pub fn linhas_bloco(bloco: &Bloco) -> usize {
    let mut formato = bloco.formato.clone();
    if formato.nome_fonte.is_none() {
        formato.nome_fonte = bloco.fonte_original.clone();
    }
    let escala = escala_trechos(bloco, &formato);
    quebrar_paragrafo_medido(&bloco.texto, largura_bloco(bloco), &formato, &|t| {
        largura_texto(t, &formato) * escala
    })
    .len()
}

/// Área única do bloco nos três estados — hover, edição e
/// seleção fora dela mostram a MESMA caixa (foto do Elton:
/// hover certo, editor maior, seleção diferente). Sem o
/// deslocamento de reflow da página, que quem desenha soma.
/// Inalterado é a área reconhecida; editado mantém x e
/// largura originais (só alça muda largura_extra) e cresce
/// em altura só pelo delta que empurra o resto. A folga
/// de largura_bloco é só pra quebra não jogar a última
/// palavra pra baixo: usá-la na moldura fazia a seleção
/// pós-edição maior e deslocada da prévia (Aula 29, foto
/// do Elton; a linha de baixo, sem editar, estava certa).
/// Geometria efetiva (x, largura) da linha única que
/// cresceu editando: a caixa expandida ancorada pelo
/// alinhamento (centro expande pros dois lados, direita
/// ancora à direita). Editor, prévia, cópia e seleção usam
/// a mesma — expandir só a largura de quebra mantendo o x
/// fazia o título centrado vazar pra direita editando e
/// quebrar ao sair. Parágrafo e linha sem crescimento
/// ficam na área atual.
pub fn geometria_bloco_com(bloco: &Bloco, medir: &dyn Fn(&str, &Formatacao) -> f64) -> (f64, f64) {
    let x = bloco.area.x + bloco.deslocamento.0;
    let atual = bloco.largura_atual();
    let linha_unica = !bloco.texto.contains('\n')
        && bloco.area.altura <= bloco.formato.tamanho * 1.8
        && bloco.largura_extra == 0.0
        && !bloco.eh_inserido();
    if !linha_unica {
        return (x, atual);
    }
    let largura = largura_bloco_com(bloco, medir).max(atual);
    let x = match bloco.formato.alinhamento {
        Alinhamento::Centro => x + atual / 2.0 - largura / 2.0,
        Alinhamento::Direita => x + atual - largura,
        _ => x,
    };
    (x, largura)
}

pub fn geometria_bloco(bloco: &Bloco) -> (f64, f64) {
    let original = bloco.fonte_original.clone();
    geometria_bloco_com(bloco, &|t, f| {
        let mut f = f.clone();
        if f.nome_fonte.is_none() {
            f.nome_fonte = original.clone();
        }
        largura_texto(t, &f)
    })
}

pub fn area_bloco(bloco: &Bloco) -> Retangulo {
    let altura = if bloco.eh_inserido() {
        (linhas_bloco(bloco) as f64 * bloco.formato.altura_linha())
            .max(bloco.formato.altura_linha())
    } else if !bloco.foi_editado() {
        bloco.area.altura
    } else if bloco.texto.trim().is_empty() {
        bloco.area.altura + excesso_quebras_vazio(bloco)
    } else {
        // Sem piso de altura de linha: editou sem mudar o
        // nº de linhas, a caixa é a mesma do hover.
        (bloco.area.altura + delta_empurra(bloco, linhas_bloco(bloco))).max(1.0)
    };
    // Linha única com a fonte da tela mais larga que a área
    // detectada (rótulo de caixinha "Hidráulica": área 52,
    // texto medido 55): a caixa acompanha o texto original
    // medido, senão a letra vaza pra fora da moldura
    // laranja. Teto de um tamanho pra não alargar seleção
    // indevido, e conta do texto original — digitar a mais
    // não estica a caixa (Aula 29: o x encosta na borda).
    let largura = if !bloco.texto_original.contains('\n')
        && bloco.area.altura <= bloco.formato.tamanho * 1.8
        && bloco.largura_extra == 0.0
        && !bloco.eh_inserido()
    {
        let mut formato = bloco.formato.clone();
        if formato.nome_fonte.is_none() {
            formato.nome_fonte = bloco.fonte_original.clone();
        }
        let medido =
            largura_texto(&bloco.texto_original, &formato) * escala_trechos(bloco, &formato);
        bloco
            .largura_atual()
            .max(medido.min(bloco.largura_atual() + bloco.formato.tamanho))
    } else {
        bloco.largura_atual()
    };
    // Linha única editada que expandiu pra caber: a caixa
    // é a geometria efetiva (mesma da prévia/editor), não a
    // área estreita original com o texto vazando dela.
    let (geo_x, geo_largura) = geometria_bloco(bloco);
    // Só quando cresceu de verdade: um fio a mais (x no
    // rótulo) não estica a caixa, como antes.
    let (x, largura) = if bloco.foi_editado() && geo_largura > largura + bloco.formato.tamanho * 1.2
    {
        (geo_x, geo_largura)
    } else {
        (bloco.area.x + bloco.deslocamento.0, largura)
    };
    Retangulo::new(x, bloco.area.y + bloco.deslocamento.1, largura, altura)
}

/// Altura do editor do parágrafo: clicar pra editar NÃO
/// aumenta o campo demarcado — abre do tamanho do bloco
/// original; só cresce se o texto editado quebrar mais linhas
/// de verdade (aí empurra o resto, como desenhado).
pub fn altura_editor(
    texto: &str,
    largura: f64,
    formato: &Formatacao,
    altura_original: f64,
    editado: bool,
) -> f64 {
    if editado && texto.trim().is_empty() {
        // Apagou todo o texto editando: a caixa mantém a
        // altura original até fechar — encolher pra uma
        // linha revelava o vizinho subindo por trás do
        // editor. Fechou, a área some de vez. Quebras além
        // das linhas originais crescem só pelo excesso.
        let linhas = texto.matches('\n').count() as f64 + 1.0;
        let linhas_originais = (altura_original / formato.altura_linha_simples())
            .round()
            .max(1.0);
        let excesso = ((linhas - linhas_originais) * formato.altura_linha()).max(0.0);
        (altura_original + excesso).max(formato.altura_linha())
    } else if editado {
        altura(texto, largura, formato).max(formato.altura_linha())
    } else {
        altura_original.max(formato.altura_linha() * 0.8)
    }
}

/// Fator do tamanho no editor: 0,965 só pra texto do
/// documento desenhado na equivalente (Liberation mais
/// larga que a Helvetica do PDF). Caixa inserida é fonte
/// do programa: encolher fazia 'opa blz' editando menor
/// que a prévia ao sair, espaçamento mudando.
pub fn fator_tamanho_editor(bloco: &Bloco, equivalente: bool) -> f64 {
    if bloco.eh_inserido() || bloco.formato.nome_fonte.is_some() || !equivalente {
        1.0
    } else {
        0.965
    }
}
