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
    // Piso pela altura da tinta: linha única não passa de
    // ~1,3× o tamanho; 1,55× ou mais é multilinha mesmo se
    // a entrelinha herdada veio larga demais pra conta.
    let piso = if bloco.area.altura >= bloco.formato_original.tamanho * 1.55 {
        2.0
    } else {
        1.0
    };
    estimadas.max(piso)
}

// Quanto o bloco editado empurra o conteúdo abaixo dele
// mora em `empurra.rs`: decisão de produto (2026-12-26) de
// empurrar só quando for seguro — coluna única empilhada,
// sem obstáculo; na dúvida, zero e o vizinho não mexe.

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

/// Linha justificada que continua (segmento de estilo de
/// uma linha só, no meio do parágrafo justificado): a
/// codificação é Justificado sem quebra original e sem
/// Enter — detecção nunca classifica linha única comum
/// como Justificado. Ela distribui os espaços internos
/// até encostar no vizinho/margem, como linha cheia do
/// parágrafo, e não como última linha. Editor, prévia e
/// cópia usam esta mesma leitura.
pub fn justificado_continua(bloco: &Bloco) -> bool {
    bloco.formato.alinhamento == Alinhamento::Justificado
        && bloco.quebras_originais.is_empty()
        && !bloco.texto_original.contains('\n')
        && linhas_originais_bloco(bloco) <= 1.0
}

/// Quebras em bloco vazio não empurram: apagar o parágrafo
/// inteiro não arrasta o vizinho (empurrão condicional é
/// só pra parágrafo reescrito com texto).
pub fn excesso_quebras_vazio(_bloco: &Bloco) -> f64 {
    0.0
}

/// Altura do editor do bloco: área original mais o excesso
/// de linhas novas — a caixa cresce pra baixo por cima do
/// espaço dela; quem desloca o vizinho é a conta de
/// empurrão condicional, quando o terreno é seguro.
pub fn altura_editor_bloco(bloco: &Bloco) -> f64 {
    let altura_linha = bloco.formato.altura_linha();
    if bloco.eh_inserido() {
        return (linhas_bloco(bloco) as f64 * altura_linha).max(altura_linha);
    }
    if !bloco.foi_editado() {
        // Linha única com área reconhecida alta demais
        // (foto "Cana"): caixa abraça a linha, sem cobrir
        // a de cima nem a de baixo.
        if linhas_originais_bloco(bloco) <= 1.0 {
            return bloco.area.altura.min(altura_linha * 1.15);
        }
        return bloco.area.altura.max(altura_linha * 0.8);
    }
    if bloco.texto.trim().is_empty() {
        let quebras = bloco.texto.matches('\n').count() as f64;
        let excesso = (quebras - (linhas_originais_bloco(bloco) - 1.0)).max(0.0);
        return (bloco.area.altura + excesso * altura_linha).max(altura_linha);
    }
    let excesso = (linhas_bloco(bloco) as f64 - linhas_originais_bloco(bloco)).max(0.0);
    (bloco.area.altura + excesso * altura_linha).max(altura_linha)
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
    linhas_do_bloco(bloco, largura_bloco(bloco), &formato, &|t| {
        largura_texto(t, &formato) * escala
    })
    .len()
}

/// Área única do bloco nos três estados — hover, edição e
/// seleção fora dela mostram a MESMA caixa (foto registrada:
/// hover certo, editor maior, seleção diferente). Sem o
/// deslocamento de reflow da página, que quem desenha soma.
/// Inalterado é a área reconhecida; editado mantém x e
/// largura originais (só alça muda largura_extra) e cresce
/// em altura só pelo delta que empurra o resto. A folga
/// de largura_bloco é só pra quebra não jogar a última
/// palavra pra baixo: usá-la na moldura fazia a seleção
/// pós-edição maior e deslocada da prévia (Aula 29, foto
/// registrada; a linha de baixo, sem editar, estava certa).
/// Geometria para quebra/desenho (x, largura) da linha única
/// que cresceu editando. Inclui a folga mínima de quebra;
/// `area_bloco` mede a moldura pela tinta com 2 pt de respiro,
/// para ela não avançar além do texto digitado.
pub fn geometria_bloco_com(bloco: &Bloco, medir: &dyn Fn(&str, &Formatacao) -> f64) -> (f64, f64) {
    let x = bloco.area.x + bloco.deslocamento.0;
    let atual = bloco.largura_atual();
    let linha_unica = !bloco.texto.contains('\n')
        && linhas_originais_bloco(bloco) <= 1.0
        && bloco.largura_extra == 0.0
        && !bloco.eh_inserido();
    if !linha_unica {
        // Parágrafo centrado com largura de quebra maior
        // que a área (caligrafia dos Poemas): ancora no
        // centro, igual ao editor — manter o x deslocava
        // o texto pra direita na prévia/cópia.
        if bloco.formato.alinhamento == Alinhamento::Centro {
            let largura = largura_bloco_com(bloco, medir).max(atual);
            return (x + atual / 2.0 - largura / 2.0, largura);
        }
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
    // Linha única: a caixa abraça a altura da linha mesmo
    // quando a área reconhecida é só a tinta baixa (título
    // de 20pt em área de 18: a moldura cortava o acento e
    // o topo das maiúsculas, foto registrada) e mesmo quando
    // é alta demais (foto "Cana": teto de 1,15 linha).
    let altura_base = if linhas_originais_bloco(bloco) <= 1.0 && !bloco.eh_inserido() {
        bloco.area.altura.clamp(
            bloco.formato.altura_linha(),
            bloco.formato.altura_linha() * 1.15,
        )
    } else {
        bloco.area.altura
    };
    let altura = if bloco.eh_inserido() {
        (linhas_bloco(bloco) as f64 * bloco.formato.altura_linha())
            .max(bloco.formato.altura_linha())
    } else if !bloco.foi_editado() {
        altura_base
    } else if bloco.texto.trim().is_empty() {
        let quebras = bloco.texto.matches('\n').count() as f64;
        let excesso = (quebras - (linhas_originais_bloco(bloco) - 1.0)).max(0.0);
        altura_base + excesso * bloco.formato.altura_linha()
    } else {
        // Linha a mais cresce a caixa pra baixo a partir da
        // base que abraça a primeira linha; vizinho só
        // desce se o empurrão condicional aprovar o terreno.
        let excesso = (linhas_bloco(bloco) as f64 - linhas_originais_bloco(bloco)).max(0.0);
        (altura_base + excesso * bloco.formato.altura_linha()).max(1.0)
    };
    // Linha única com a fonte da tela mais larga que a área
    // detectada (rótulo de caixinha "Hidráulica": área 52,
    // texto medido 55): a caixa acompanha o texto original
    // medido, senão a letra vaza pra fora da moldura
    // laranja. Teto de um tamanho pra não alargar seleção
    // indevido, e conta do texto original — digitar a mais
    // não estica a caixa (Aula 29: o x encosta na borda).
    let largura = if !bloco.texto_original.contains('\n')
        && !bloco.texto.contains('\n')
        && linhas_originais_bloco(bloco) <= 1.0
        && bloco.largura_extra == 0.0
        && !bloco.eh_inserido()
    {
        let mut formato = bloco.formato.clone();
        if formato.nome_fonte.is_none() {
            formato.nome_fonte = bloco.fonte_original.clone();
        }
        let medido =
            largura_texto(&bloco.texto_original, &formato) * escala_trechos(bloco, &formato);
        bloco.largura_atual().max(medido)
    } else if bloco.foi_editado()
        && bloco.texto.contains('\n')
        && linhas_originais_bloco(bloco) <= 1.0
        && bloco.largura_extra == 0.0
        && !bloco.eh_inserido()
    {
        // A primeira linha pode ter crescido horizontalmente
        // antes de o usuário inserir Enter. Preservar sua largura
        // medida; voltar à área original fazia o texto novo virar
        // uma coluna estreita no meio do bloco.
        let mut formato = bloco.formato.clone();
        if formato.nome_fonte.is_none() {
            formato.nome_fonte = bloco.fonte_original.clone();
        }
        let escala = escala_trechos(bloco, &formato);
        bloco
            .texto
            .lines()
            .map(|linha| largura_texto(linha, &formato) * escala + 2.0)
            .fold(bloco.largura_atual(), f64::max)
    } else {
        bloco.largura_atual()
    };
    // A moldura acompanha a tinta medida do texto editado, com
    // apenas 2 pt de respiro. `largura_bloco_com` inclui a folga
    // de quebra de 2% + 2 pt; usá-la aqui fazia a borda laranja
    // avançar demais à frente do texto. Tc/Tz e trechos de tamanho
    // entram na medição da mesma forma que no desenho.
    if bloco.foi_editado()
        && !bloco.texto.contains('\n')
        && linhas_originais_bloco(bloco) <= 1.0
        && bloco.largura_extra == 0.0
        && !bloco.eh_inserido()
    {
        let mut formato = bloco.formato.clone();
        if formato.nome_fonte.is_none() {
            formato.nome_fonte = bloco.fonte_original.clone();
        }
        let original =
            largura_texto(&bloco.texto_original, &formato) * escala_trechos(bloco, &formato);
        if !ancora_linha_unica(bloco, original / 0.98 + 2.0) {
            let digitado = largura_texto(&bloco.texto, &formato) * escala_trechos(bloco, &formato);
            let ampliada = (digitado + 2.0)
                .min(disponivel_linha_unica(bloco))
                .max(largura);
            if ampliada > largura {
                let origem = bloco.area.x + bloco.deslocamento.0;
                let x = match bloco.formato.alinhamento {
                    crate::modelo::Alinhamento::Centro => {
                        origem + (bloco.largura_atual() - ampliada) / 2.0
                    }
                    crate::modelo::Alinhamento::Direita => {
                        origem + bloco.largura_atual() - ampliada
                    }
                    _ => origem,
                };
                return Retangulo::new(x, y_area_bloco(bloco, altura_base), ampliada, altura);
            }
        }
    }
    // Caixa de uma linha centrada na tinta reconhecida:
    // área alta demais não pendura pra baixo cobrindo a
    // vizinha (foto "Cana") e área baixa demais sobe o
    // topo pra abraçar acento e maiúscula (título
    // registrado). Crescer pra baixo parte dessa base.
    let origem_x = bloco.area.x + bloco.deslocamento.0;
    let x = if bloco.foi_editado()
        && bloco.texto.contains('\n')
        && linhas_originais_bloco(bloco) <= 1.0
        && largura > bloco.largura_atual()
    {
        match bloco.formato.alinhamento {
            Alinhamento::Centro => origem_x + (bloco.largura_atual() - largura) / 2.0,
            Alinhamento::Direita => origem_x + bloco.largura_atual() - largura,
            _ => origem_x,
        }
    } else {
        origem_x
    };
    Retangulo::new(x, y_area_bloco(bloco, altura_base), largura, altura)
}

fn y_area_bloco(bloco: &Bloco, altura_base: f64) -> f64 {
    bloco.area.y
        + bloco.deslocamento.1
        + if linhas_originais_bloco(bloco) <= 1.0 && !bloco.eh_inserido() {
            (bloco.area.altura - altura_base) / 2.0
        } else {
            0.0
        }
}

/// Largura que pode receber texto sem passar pelas margens de
/// layout da página. O limite só se aplica a texto editado ou
/// inserido; conteúdo original permanece nas coordenadas do PDF.
pub fn limitar_largura_margens(
    bloco: &Bloco,
    largura: f64,
    margens: crate::modelo::Margens,
) -> f64 {
    if !bloco.foi_editado() || bloco.largura_pagina <= 0.0 || !largura.is_finite() {
        return largura;
    }
    let x = bloco.area.x + bloco.deslocamento.0;
    let direita = bloco.largura_pagina - margens.direita;
    let disponivel = match bloco.formato.alinhamento {
        Alinhamento::Centro => {
            let centro = x + bloco.largura_atual() / 2.0;
            2.0 * (centro - margens.esquerda).min(direita - centro)
        }
        Alinhamento::Direita => x + bloco.largura_atual() - margens.esquerda,
        _ => direita - x,
    };
    largura.min(disponivel.max(1.0))
}

/// Linhas finais respeitando as margens configuradas. Usado
/// pela tela e pelo salvamento para quebrar no mesmo limite.
pub fn linhas_bloco_com_margens(bloco: &Bloco, margens: crate::modelo::Margens) -> usize {
    let mut formato = bloco.formato.clone();
    if formato.nome_fonte.is_none() {
        formato.nome_fonte = bloco.fonte_original.clone();
    }
    let escala = escala_trechos(bloco, &formato);
    let largura = limitar_largura_margens(bloco, largura_bloco(bloco), margens);
    linhas_do_bloco(bloco, largura, &formato, &|t| {
        largura_texto(t, &formato) * escala
    })
    .len()
}

/// Área de moldura limitada à margem, mantendo a âncora do
/// texto à esquerda, no centro ou à direita.
pub fn area_bloco_com_margens(bloco: &Bloco, margens: crate::modelo::Margens) -> Retangulo {
    let mut area = area_bloco(bloco);
    if bloco.foi_editado() {
        // A área base pode medir as linhas sem o limite de margem,
        // enquanto o desenho e o editor já quebram nesse limite.
        // A moldura acompanha a mesma contagem para não cortar a
        // segunda/terceira linha após editar texto longo.
        let originais = linhas_originais_bloco(bloco);
        let linha = bloco.formato.altura_linha();
        let linhas = linhas_bloco_com_margens(bloco, margens) as f64;
        let base = if originais <= 1.0 && !bloco.eh_inserido() {
            bloco.area.altura.clamp(linha, linha * 1.15)
        } else {
            bloco.area.altura
        };
        let altura = if bloco.eh_inserido() {
            (linhas * linha).max(linha)
        } else if bloco.texto.trim().is_empty() {
            let quebras = bloco.texto.matches('\n').count() as f64;
            let excesso = (quebras - (originais - 1.0)).max(0.0);
            base + excesso * linha
        } else {
            base + (linhas - originais).max(0.0) * linha
        };
        area.altura = area.altura.max(altura);
    }
    let largura = limitar_largura_margens(bloco, area.largura, margens);
    let diferenca = area.largura - largura;
    if diferenca > 0.0 {
        match bloco.formato.alinhamento {
            Alinhamento::Centro => area.x += diferenca / 2.0,
            Alinhamento::Direita => area.x += diferenca,
            _ => {}
        }
        area.largura = largura;
    }
    area
}

/// Altura do editor do parágrafo: clicar pra editar NÃO
/// aumenta o campo demarcado — abre do tamanho do bloco
/// original; só cresce se o texto editado quebrar mais linhas
/// de verdade (aí o empurrão condicional decide se o
/// resto desce, como desenhado).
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

/// Fator do tamanho no editor: 0,99 só pra texto do
/// documento desenhado na equivalente (Liberation um fio
/// mais larga que a Helvetica do PDF; 0,965 encolhia a
/// tinta visivelmente ao abrir a edição — abrir tem que
/// ser no-op visual, medido clicando nos arquivos reais).
/// Caixa inserida é fonte
/// do programa: encolher fazia 'opa blz' editando menor
/// que a prévia ao sair, espaçamento mudando.
pub fn fator_tamanho_editor(bloco: &Bloco, equivalente: bool) -> f64 {
    if bloco.eh_inserido() || bloco.formato.nome_fonte.is_some() || !equivalente {
        1.0
    } else {
        0.99
    }
}

/// Linhas do texto original como reconhecidas: Enter
/// explícito manda; sem ele, as quebras originais cortam.
pub fn linhas_texto_original(bloco: &Bloco) -> Vec<String> {
    if bloco.texto_original.contains('\n') {
        return bloco
            .texto_original
            .split('\n')
            .map(str::to_string)
            .collect();
    }
    if bloco.quebras_originais.is_empty() {
        return vec![bloco.texto_original.clone()];
    }
    let chars: Vec<char> = bloco.texto_original.chars().collect();
    let mut linhas = Vec::new();
    let mut inicio = 0usize;
    let cortes: Vec<usize> = bloco
        .quebras_originais
        .iter()
        .copied()
        .filter(|pos| *pos > 0 && *pos < chars.len())
        .chain([chars.len()])
        .collect();
    for corte in cortes {
        if corte <= inicio {
            continue;
        }
        linhas.push(
            chars[inicio..corte]
                .iter()
                .collect::<String>()
                .trim_end()
                .to_string(),
        );
        inicio = corte + 1;
    }
    linhas
}

/// Posição ancorada da linha redesenhada: (origem x, base
/// y) na tinta/base originais, deslocamento do bloco
/// somado. Centro/direita ajustam pela diferença entre a
/// largura original da linha e a nova (medidas por quem
/// desenha, na fonte dele) — centrar pelo avanço dentro
/// da caixa da tinta deslocava a caligrafia, cujo avanço
/// não é a tinta (espaço sem glifo, floreio fora do
/// avanço). Linha além das âncoras (Enter novo, quebra
/// nova) desce pelo passo real das bases. `None` sem
/// âncora ou com largura esticada pela alça (aí a caixa
/// nova manda, conta genérica).
pub fn ancora_linha(
    bloco: &Bloco,
    indice: usize,
    largura_nova: f64,
    largura_original: f64,
) -> Option<(f64, f64)> {
    ancora_linha_tinta(bloco, indice, largura_nova, largura_original, None)
}

/// Igual, centrando/alinhando pela **tinta** quando quem
/// desenha mede os respiros: `tinta` é (largura da tinta
/// original, respiro esquerdo original, largura da tinta
/// nova, respiro esquerdo novo), linha única. Caractere
/// novo fora do subset sai na equivalente, cujo avanço não
/// é a tinta ("!" avanço ~14pt, tinta ~2pt a 60pt):
/// centrar pelo avanço deslocava o título dos Poemas
/// ~5pt; pela tinta, o centro fica exato.
pub fn ancora_linha_tinta(
    bloco: &Bloco,
    indice: usize,
    largura_nova: f64,
    largura_original: f64,
    tinta: Option<(f64, f64, f64, f64)>,
) -> Option<(f64, f64)> {
    if bloco.ancoras_linhas.is_empty() || bloco.largura_extra != 0.0 || bloco.eh_inserido() {
        return None;
    }
    let ancoras = &bloco.ancoras_linhas;
    let passo = if ancoras.len() > 1 {
        let mut passos: Vec<f64> = ancoras.windows(2).map(|par| par[1].1 - par[0].1).collect();
        passos.sort_by(f64::total_cmp);
        passos[passos.len() / 2]
    } else {
        bloco.formato.altura_linha()
    };
    let (origem, base) = if indice < ancoras.len() {
        ancoras[indice]
    } else {
        let ultima = *ancoras.last().unwrap();
        (
            ancoras[0].0,
            ultima.1 + (indice - ancoras.len() + 1) as f64 * passo,
        )
    };
    let x = if indice < ancoras.len() {
        match (bloco.formato.alinhamento, tinta) {
            (
                Alinhamento::Centro,
                Some((tinta_original, respiro_original, tinta_nova, respiro_novo)),
            ) => origem + respiro_original - respiro_novo + (tinta_original - tinta_nova) / 2.0,
            (
                Alinhamento::Direita,
                Some((tinta_original, respiro_original, tinta_nova, respiro_novo)),
            ) => origem + respiro_original - respiro_novo + (tinta_original - tinta_nova),
            (Alinhamento::Centro, None) => origem + (largura_original - largura_nova) / 2.0,
            (Alinhamento::Direita, None) => origem + (largura_original - largura_nova),
            _ => origem,
        }
    } else {
        match bloco.formato.alinhamento {
            Alinhamento::Centro => bloco.area.x + bloco.area.largura / 2.0 - largura_nova / 2.0,
            Alinhamento::Direita => bloco.area.direita() - largura_nova,
            _ => origem + bloco.formato.recuo_primeira_linha.max(0.0) * 0.0,
        }
    };
    Some((x + bloco.deslocamento.0, base + bloco.deslocamento.1))
}
