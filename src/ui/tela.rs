//! Desenho da folha e cache de páginas renderizadas.
//!
//! Prévia fiel no Editar: quando um parágrafo editado cresce ou
//! encolhe, o fundo da folha não é mais a página original parada.
//! A página renderizada é pintada em faixas horizontais cortadas
//! logo abaixo de cada parágrafo editado; cada faixa desce (ou
//! sobe) o mesmo delta que a cópia salva aplica ao conteúdo
//! abaixo dele — linha, tabela, desenho vetorial e imagem
//! original descem junto na tela, igual à cópia. O vão que abre
//! é preenchido com o fundo amostrado da própria página (faixa
//! esticada da linha mais limpa perto do corte, pra cor de fundo
//! e borda vertical continuarem; senão a cor dominante).
//!
//! Por que não gerar a página modificada pelo caminho da cópia?
//! A API pública de `pdf_copia` só salva o documento inteiro num
//! arquivo (`salvar_copia(original, destino, estado)`): não há
//! gerar uma página só em memória. Usá-la a cada digitação
//! custaria carregar e regravar o PDF inteiro (e deixar cópia do
//! documento em arquivo temporário) pra mostrar uma página. A
//! faixa deslocada é instantânea, não aloca superfície nova nem
//! espera thread: digitar continua só com o debounce de 120 ms.
//! Se um dia `pdf_copia` expuser "página modificada em memória",
//! a prévia pode trocar a faixa por essa renderização exata.

use super::janela::{App, LIMITE_CACHE_BYTES, LIMITE_SUPERFICIES_IMAGEM_BYTES, MARGEM_FOLHA};

use super::motor;

use bigpdfeditor::modelo::*;

use bigpdfeditor::reflow;

use gtk4::cairo;

mod desenho_pagina;

pub(super) use desenho_pagina::*;

mod texto_imagem;

pub(super) use texto_imagem::*;

/// Margem de baixo onde a cópia manda o conteúdo que estourou
/// pra página nova (mesmo valor de `pdf_copia`). Na prévia, o
/// conteúdo deslocado que cruza essa linha some da folha, igual
/// à primeira página da cópia.
const MARGEM_BAIXO: f64 = 36.0;

/// Quanto um bloco editado empurra o conteúdo abaixo dele.
/// Mesma conta da cópia salva: diferença de linhas vezes a
/// altura da linha (corrigir uma letra sem mudar o nº de linhas
/// não empurra nada); apagar o texto inteiro puxa tudo pela
/// altura original do bloco.
pub(super) fn delta_bloco(bloco: &Bloco) -> f64 {
    // Caminho quente (cada clique/desenho pergunta o
    // deslocamento de cada campo): bloco inserido, não
    // editado ou apagado tem delta que não depende do nº de
    // linhas — `delta_empurra` decide sem requebrar o texto
    // nem medir fonte. Só bloco editado com texto requebra.
    if bloco.eh_inserido() || !bloco.foi_editado() || bloco.texto.trim().is_empty() {
        return reflow::delta_empurra(bloco, 0);
    }
    let linhas =
        reflow::quebrar_paragrafo(&bloco.texto, reflow::largura_bloco(bloco), &bloco.formato).len();
    reflow::delta_empurra(bloco, linhas)
}

/// Um bloco editado que empurra o resto da página.
#[derive(Clone, Copy, Debug, PartialEq)]
struct DeltaBloco {
    indice: usize,
    pagina: usize,
    /// Pé do bloco na página original.
    baixo: f64,
    delta: f64,
}

pub(super) fn delta_bruto_bloco(bloco: &Bloco) -> f64 {
    delta_bloco(bloco)
}

/// Altura do editor preservando a quebra de quando abriu:
/// apagar a última letra não encolhe a caixa editando.
pub(super) fn altura_editor_bloco(a: &App, indice: usize, bloco: &Bloco) -> f64 {
    let altura = reflow::altura_editor_bloco(bloco);
    if a.editando_bloco
        && a.selecao == super::janela::Selecao::Bloco(indice)
        && let Some((i, _, congelada)) = a.edicao_congelada
        && i == indice
    {
        altura.max(congelada)
    } else {
        altura
    }
}

fn deltas_editados(a: &App) -> Vec<DeltaBloco> {
    deltas_editados_em(a, None)
}

/// Só os deltas de uma página: desenhar a folha não pode
/// requebrar o texto de parágrafo editado de outra página.
fn deltas_da_pagina(a: &App, pagina: usize) -> Vec<DeltaBloco> {
    deltas_editados_em(a, Some(pagina))
}

fn deltas_editados_em(a: &App, pagina: Option<usize>) -> Vec<DeltaBloco> {
    a.estado
        .blocos
        .iter()
        .enumerate()
        .filter(|(_, bloco)| pagina.map(|p| bloco.pagina_original == p).unwrap_or(true))
        .filter_map(|(indice, bloco)| {
            let mut delta = delta_bloco(bloco);
            // Editando e encolheu (apagar a última letra
            // apaga a quebra de linha): o vizinho não sobe
            // por trás do editor. Delta congela no valor de
            // quando abriu e só vale ao fechar; crescer
            // continua empurrando ao vivo.
            if a.editando_bloco && a.selecao == super::janela::Selecao::Bloco(indice) {
                let piso = match a.edicao_congelada {
                    Some((j, congelado, _)) if j == indice => congelado,
                    _ => 0.0,
                };
                // Bloco vazio editando: quebra até as linhas
                // originais não empurra; além, só o excesso.
                delta = delta.max(piso).max(reflow::excesso_quebras_vazio(bloco));
            }
            // Abaixo de meio ponto a cópia também não desloca o
            // desenho; a tela fica consistente com o fundo.
            (delta.abs() > 0.5).then_some(DeltaBloco {
                indice,
                // Refluxo é na página de origem, mesmo se o
                // bloco foi arrastado pra outra.
                pagina: bloco.pagina_original,
                baixo: bloco.area.baixo(),
                delta,
            })
        })
        .collect()
}

/// Quanto um ponto da página se desloca por causa dos blocos
/// editados acima dele — o mesmo critério da cópia: bloco cujo
/// pé está acima do ponto (com 2 pt de folga) empurra o ponto.
fn deslocamento_deltas(
    deltas: &[DeltaBloco],
    y: f64,
    exceto: Option<usize>,
    pagina: Option<usize>,
) -> f64 {
    deltas
        .iter()
        .filter(|d| {
            Some(d.indice) != exceto
                && pagina.map(|p| d.pagina == p).unwrap_or(true)
                && d.baixo <= y + 2.0
        })
        .map(|d| d.delta)
        .sum()
}

/// Corte horizontal na página renderizada: abaixo dele, tudo
/// desce `delta` (acumulado com os cortes acima).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Corte {
    y: f64,
    delta: f64,
}

fn cortes_de(deltas: &[DeltaBloco], altura_pagina: f64) -> Vec<Corte> {
    let mut cortes: Vec<Corte> = deltas
        .iter()
        .map(|d| Corte {
            // Corta no pé do parágrafo: o pé já é a caixa do
            // texto (descida de letra dentro), e linha colada
            // logo abaixo dele desce junto, como na cópia
            // (que desloca conteúdo a partir de `baixo - 2`).
            y: d.baixo.clamp(0.0, altura_pagina.max(0.0)),
            delta: d.delta,
        })
        .collect();
    cortes.sort_by(|a, b| a.y.total_cmp(&b.y));
    cortes
}

/// Faixa horizontal da página original e quanto ela desce.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Segmento {
    y0: f64,
    y1: f64,
    desloc: f64,
}

fn segmentos_de(cortes: &[Corte], altura_pagina: f64) -> Vec<Segmento> {
    let mut segmentos = Vec::with_capacity(cortes.len() + 1);
    let mut inicio = 0.0;
    let mut acumulado = 0.0;
    for corte in cortes {
        if corte.y > inicio {
            segmentos.push(Segmento {
                y0: inicio,
                y1: corte.y,
                desloc: acumulado,
            });
            inicio = corte.y;
        }
        acumulado += corte.delta;
    }
    if altura_pagina > inicio {
        segmentos.push(Segmento {
            y0: inicio,
            y1: altura_pagina,
            desloc: acumulado,
        });
    }
    segmentos
}

/// Faixa de fundo esticada pra preencher o vão de um corte que
/// cresceu: uma linha de pixels da própria página perto do
/// corte, esticada na vertical. Mantém cor de fundo que muda
/// na horizontal (célula colorida, margem branca) e faz borda
/// vertical atravessar o vão em vez de quebrar.
struct FaixaFundo {
    /// Destino em pontos da página (topo e pé do vão).
    y0: f64,
    y1: f64,
    linha: cairo::ImageSurface,
}

/// Item original que atravessa um corte sem descer na cópia
/// (imagem, borda de tabela, moldura): restaurado no lugar a
/// partir da página original, e o fantasma que as faixas
/// deslocaram pra baixo dele é coberto com fundo. Imagem
/// restaura a área inteira; desenho vetorial restaura só as
/// faixas dos segmentos (o interior da moldura continua
/// deslocando, como na cópia).
struct Restauracao {
    faixas: Vec<Retangulo>,
    desloc_topo: f64,
    desloc_pe: f64,
    /// Cobrir a faixa fantasma inteira (vetorial) ou só o rabo
    /// abaixo dela (imagem, pra não apagar o que desceu certo).
    cobrir_inteiro: bool,
}

/// Tudo que a pintura do fundo precisa quando há prévia ativa.
struct Previa {
    segmentos: Vec<Segmento>,
    /// Áreas de bloco apagado na página original: a faixa não
    /// pinta essa fonte (senão dois apagados seguidos deixavam
    /// pontinhos do texto do vizinho apagado na tela).
    apagadas: Vec<Retangulo>,
    /// Cor de fundo dominante perto dos cortes (pro vão sem
    /// faixa limpa, pro pé da folha ao encolher e pras coberturas
    /// por cima do fundo deslocado).
    fundo: (f64, f64, f64),
    faixas: Vec<FaixaFundo>,
}

mod previa_cache;
pub(super) use previa_cache::*;
