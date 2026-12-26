//! Segmentação homogênea: texto misturado pica em blocos
//! por fonte/tamanho/cor/estilo/elevação/espaçamento.

use super::Trecho;
use crate::fonte_tela::nome_exibicao;
use crate::modelo::{Bloco, Formatacao, Retangulo};

/// Fonte real do PDFium por cima dos blocos detectados: nome,
/// família, peso, tamanho e cor do trecho dominante de cada
/// bloco (maior sobreposição). É isto que faz clicar pra editar
/// não mudar a letra e a lateral mostrar a fonte de verdade —
/// a classe genérica continua só como reserva de tela/cópia.
/// `nome_fonte` fica `None` de propósito: quem resolve a tela é
/// a fonte embutida/exata pelo `fonte_original` (caminho já
/// aprovado); pôr a família do PDFium aqui trocaria a embutida
/// pela do sistema sem necessidade — e ela pode ser a
/// substituta larga (Gabarito: `DejaVu Sans` pra
/// `DejaVuSansCondensed`).
/// Fonte real do PDFium por cima dos blocos detectados e
/// SEGMENTAÇÃO HOMOGÊNEA (decisão do Elton, 2026-12-25):
/// texto com formatação misturada pica em blocos por
/// fonte/tamanho/cor/estilo/elevação — cada pedaço editável
/// sozinho, sem fundir trechos diferentes, igual aos
/// editores maduros. Bloco homogêneo (parágrafo inteiro na
/// mesma letra) continua um bloco só, com as linhas dele.
/// Misturado, cada pedaço é de uma linha só: a caixa é a
/// tinta do pedaço, clicar acerta ele e a cobertura da
/// prévia não pinta por cima do vizinho de outro estilo.
pub fn aplicar_fonte_real(blocos: &mut Vec<Bloco>, trechos: &[Trecho]) {
    let originais = std::mem::take(blocos);
    for mut bloco in originais {
        aplicar_e_segmentar(&mut bloco, trechos, blocos);
    }
}

/// Chave homogênea de um glifo: mudou qualquer item, é
/// outro bloco. Tamanho/elevação em meios-pontos pra ruído
/// de medição não picar; cor exata; fonte pelo nome sem
/// etiqueta de subset.
#[derive(Clone, PartialEq)]
struct ChaveEstilo {
    fonte: String,
    tamanho_meio: i64,
    cor: (u8, u8, u8),
    negrito: bool,
    italico: bool,
    elevacao_meio: i64,
    /// Espaçamento entre letras estimado pela folga real
    /// entre glifos vizinhos: -1 apertado, 0 normal,
    /// 1 tracking. Tc diferente no meio da linha pica.
    espacamento: i64,
}

struct GlifoCasado {
    inicio: usize,
    /// Fim (exclusivo) do texto deste glifo no bloco.
    fim: usize,
    area: Retangulo,
    chave: ChaveEstilo,
    formato: Formatacao,
    fonte_nome: String,
}

/// Nome da fonte pra chave homogênea: só letras/números
/// minúsculos — `Liberation Sans-Bold` do original e
/// `LiberationSans-Bold` gravado na cópia são a mesma fonte
/// e não podem picar o bloco ao reabrir.
fn chave_nome_fonte(nome: &str) -> String {
    crate::fonte_tela::nome_limpo(nome)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn aplicar_e_segmentar(bloco: &mut Bloco, trechos: &[Trecho], saida: &mut Vec<Bloco>) {
    // Dominante por maioria de área do estilo, não por um
    // glifo: glifo por objeto tem área igual pra regular e
    // negrito, e o desempate pegava o negrito — bloco
    // inteiro abria em negrito.
    let mut por_estilo: Vec<((bool, bool, String), f64)> = Vec::new();
    for t in trechos
        .iter()
        .filter(|t| t.pagina == bloco.pagina && !t.invisivel && !t.texto.trim().is_empty())
    {
        let sobreposicao = t.area.sobreposicao(&bloco.area);
        if sobreposicao <= 0.0 {
            continue;
        }
        let formato_t = t.formato();
        let chave = (
            formato_t.negrito,
            formato_t.italico,
            chave_nome_fonte(&t.fonte.nome),
        );
        if let Some((_, total)) = por_estilo.iter_mut().find(|(c, _)| *c == chave) {
            *total += sobreposicao;
        } else {
            por_estilo.push((chave, sobreposicao));
        }
    }
    let estilo_dominante = por_estilo
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(chave, _)| chave);
    let dominante = estilo_dominante.as_ref().and_then(|chave| {
        trechos.iter().find(|t| {
            let formato_t = t.formato();
            t.pagina == bloco.pagina
                && !t.invisivel
                && !t.texto.trim().is_empty()
                && t.area.sobreposicao(&bloco.area) > 0.0
                && (
                    formato_t.negrito,
                    formato_t.italico,
                    chave_nome_fonte(&t.fonte.nome),
                ) == *chave
        })
    });
    let Some(trecho) = dominante else {
        saida.push(bloco.clone());
        return;
    };
    let formato = trecho.formato();
    bloco.fonte_original = Some(nome_exibicao(&trecho.fonte.nome));
    bloco.formato.familia = formato.familia;
    bloco.formato.tamanho = formato.tamanho;
    bloco.formato.cor = formato.cor;
    bloco.formato.negrito = formato.negrito;
    bloco.formato.italico = formato.italico;
    bloco.formato.nome_fonte = None;
    bloco.formato_original = bloco.formato.clone();
    if bloco.marcado {
        // Bloco relido do marcador: texto/quebra exatos e
        // separado do vizinho sobreposto. Picar por estilo
        // casaria glifos do vizinho dentro da área dele e
        // fundia tudo de novo.
        saida.push(bloco.clone());
        return;
    }

    // Glifos do bloco em ordem de leitura, casados com o
    // texto por cursor (letra solta não casa com ocorrência
    // anterior igual).
    let mut do_bloco: Vec<&Trecho> = trechos
        .iter()
        .filter(|t| {
            t.pagina == bloco.pagina
                && !t.invisivel
                && !t.texto.trim().is_empty()
                && t.area.x >= bloco.area.x - 4.0
                && t.area.x <= bloco.area.direita() + 2.0
                && t.area.y + t.area.altura / 2.0 >= bloco.area.y - 2.0
                && t.area.y + t.area.altura / 2.0 <= bloco.area.baixo() + 2.0
        })
        .collect();
    // Ordem de leitura, não a do fluxo: trecho redesenhado
    // na cópia entra onde o grupo dono estava e o cursor de
    // casamento pulava glifos fora de ordem — bloco voltava
    // fundido com o vizinho e sem a letra nova (ENHORAx).
    // Linha por agrupamento do centro (arredondar dividindo
    // cortava smallcap da mesma linha: A/29 numa faixa,
    // ULA na outra, cursor casava fora de ordem e o bloco
    // voltava inteiro homogêneo "AULA 29").
    do_bloco.sort_by(|a, b| {
        let centro = |t: &Trecho| t.area.y + t.area.altura / 2.0;
        centro(a)
            .total_cmp(&centro(b))
            .then(a.area.x.total_cmp(&b.area.x))
    });
    let mut linhas_glifos: Vec<Vec<&Trecho>> = Vec::new();
    for trecho in do_bloco {
        let centro = trecho.area.y + trecho.area.altura / 2.0;
        match linhas_glifos.last_mut() {
            Some(linha)
                if (centro - (linha[0].area.y + linha[0].area.altura / 2.0)).abs()
                    <= bloco.formato.tamanho.max(1.0) * 0.6 =>
            {
                linha.push(trecho)
            }
            _ => linhas_glifos.push(vec![trecho]),
        }
    }
    let mut do_bloco: Vec<&Trecho> = Vec::new();
    for mut linha in linhas_glifos {
        linha.sort_by(|a, b| a.area.x.total_cmp(&b.area.x));
        do_bloco.extend(linha);
    }
    let mut glifos: Vec<GlifoCasado> = Vec::new();
    let mut cursor = 0usize;
    for t in &do_bloco {
        let mostrado = t.texto.trim();
        // Casamento colado no cursor: trecho sobreposto de
        // outro bloco (", abra" movido sobre "Aparecida")
        // casava depois da palavra vizinha e a segmentação
        // picava a lista inteira errado. Entre glifos do
        // bloco só há espaço/quebra (pos <= 3).
        let Some(pos) = bloco.texto[cursor..].find(mostrado).filter(|pos| *pos <= 3) else {
            continue;
        };
        let inicio_byte = cursor + pos;
        cursor = inicio_byte + mostrado.len();
        let formato_t = t.formato();
        // Elevação pela base da tinta na mesma linha, só pra
        // trecho menor (sobrescrito/subscrito): cedilha/til
        // passam da base sem estar rebaixado — só elevação de
        // verdade (≥0,28 do tamanho) conta.
        let elevacao = if formato_t.tamanho < bloco.formato.tamanho - 0.5 {
            let baixo_linha = do_bloco
                .iter()
                .filter(|o| {
                    (o.tamanho - bloco.formato.tamanho).abs() <= 0.5
                        && o.area.y < t.area.baixo()
                        && o.area.baixo() > t.area.y
                })
                .map(|o| o.area.baixo())
                .fold(f64::MIN, f64::max);
            if baixo_linha > f64::MIN {
                let bruto =
                    (baixo_linha - t.area.baixo()).clamp(-formato_t.tamanho, formato_t.tamanho);
                if bruto.abs() < formato_t.tamanho * 0.28 {
                    0.0
                } else {
                    bruto
                }
            } else {
                0.0
            }
        } else {
            0.0
        };
        let inicio = bloco.texto[..inicio_byte].chars().count();
        glifos.push(GlifoCasado {
            inicio,
            fim: inicio + mostrado.chars().count(),
            area: t.area,
            chave: ChaveEstilo {
                fonte: chave_nome_fonte(&t.fonte.nome),
                tamanho_meio: (formato_t.tamanho * 2.0).round() as i64,
                cor: (t.cor.r, t.cor.g, t.cor.b),
                negrito: formato_t.negrito,
                italico: formato_t.italico,
                elevacao_meio: (elevacao * 2.0).round() as i64,
                espacamento: 0,
            },
            formato: formato_t,
            fonte_nome: t.fonte.nome.clone(),
        });
    }
    // Espaçamento estimado: folga entre a tinta deste glifo
    // e a do próximo colado nele (sem espaço no meio, mesma
    // linha). Tracking de título é folga grande e uniforme;
    // kerning comum fica perto de zero.
    for i in 0..glifos.len() {
        let (area, inicio, tamanho) = (glifos[i].area, glifos[i].inicio, glifos[i].formato.tamanho);
        let proximo = glifos.get(i + 1);
        let folga = proximo.and_then(|n| {
            let mesma_linha = ((n.area.y + n.area.altura / 2.0) - (area.y + area.altura / 2.0))
                .abs()
                <= tamanho * 0.6;
            // Só entre glifos do mesmo tamanho: letra nova
            // encostando no vizinho maior (x sobre o espaço
            // antes do A de APARECIDA) media folga negativa
            // e picava o bloco por espaçamento.
            (mesma_linha && n.inicio == inicio + 1 && (n.formato.tamanho - tamanho).abs() <= 0.5)
                .then_some((n.area.x - area.direita()) / tamanho.max(1.0))
        });
        glifos[i].chave.espacamento = match folga {
            Some(f) if f > 0.32 => 1,
            Some(f) if f < -0.16 => -1,
            _ => 0,
        };
    }
    // Último glifo de cada corrida herda o espaçamento do
    // anterior: sem próximo colado ele não mede nada, e
    // medir zero picaria a última letra do título tracking.
    for i in 1..glifos.len() {
        if glifos[i].chave.espacamento == 0
            && glifos[i - 1].chave.espacamento != 0
            && glifos[i].inicio == glifos[i - 1].inicio + 1
        {
            let anterior = glifos[i - 1].chave.espacamento;
            // Só herda se a folga dele não foi medida normal:
            // próximo longe/ausente é o caso do fim da corrida.
            let sem_medida = glifos
                .get(i + 1)
                .is_none_or(|n| n.inicio != glifos[i].inicio + 1);
            if sem_medida {
                glifos[i].chave.espacamento = anterior;
            }
        }
    }
    let misturado = glifos.windows(2).any(|par| par[0].chave != par[1].chave);
    if !misturado {
        // Homogêneo: um bloco só, sem trecho de estilo
        // dentro — a formatação é a do bloco inteiro.
        // Verso centrado homogêneo: quebra original é
        // Enter (ver pedaço centrado abaixo).
        if bloco.formato.alinhamento == crate::modelo::Alinhamento::Centro {
            let mut chars: Vec<char> = bloco.texto.chars().collect();
            for par in glifos.windows(2) {
                let dy = ((par[0].area.y + par[0].area.altura / 2.0)
                    - (par[1].area.y + par[1].area.altura / 2.0))
                    .abs();
                if dy > bloco.formato.tamanho * 0.6
                    && par[0].fim < chars.len()
                    && chars[par[0].fim] == ' '
                {
                    chars[par[0].fim] = '\n';
                }
            }
            bloco.texto = chars.into_iter().collect();
            bloco.texto_original = bloco.texto.clone();
        }
        bloco.trechos.clear();
        bloco.trechos_originais.clear();
        saida.push(bloco.clone());
        return;
    }
    // Pica: pedaço novo quando o estilo muda. Linha nova
    // com o mesmo estilo continua o pedaço quando o
    // parágrafo é centrado/justificado: picar cada linha
    // do justificado por causa de um negrito no meio
    // perdia a justificação e a largura da linha (E).
    // Adjacência no texto garante que nenhum pedaço de
    // outro estilo ficou entre as linhas.
    let chars: Vec<char> = bloco.texto.chars().collect();
    let mut partes: Vec<Vec<&GlifoCasado>> = Vec::new();
    for glifo in &glifos {
        let continua = partes
            .last()
            .and_then(|p: &Vec<&GlifoCasado>| p.last())
            .is_some_and(|ultimo| {
                if ultimo.chave != glifo.chave {
                    return false;
                }
                let dy = ((ultimo.area.y + ultimo.area.altura / 2.0)
                    - (glifo.area.y + glifo.area.altura / 2.0))
                    .abs();
                if dy <= bloco.formato.tamanho * 0.6 {
                    return true;
                }
                matches!(
                    bloco.formato.alinhamento,
                    crate::modelo::Alinhamento::Centro | crate::modelo::Alinhamento::Justificado
                ) && dy <= bloco.formato.tamanho * 2.4
                    && glifo.inicio <= ultimo.fim + 1
            });
        if continua {
            partes.last_mut().unwrap().push(glifo);
        } else {
            partes.push(vec![glifo]);
        }
    }
    let antes = saida.len();
    for parte in partes {
        let primeiro = parte.first().unwrap();
        let ultimo = parte.last().unwrap();
        // Texto do pedaço: só os glifos dele (mais espaços
        // colados). Ir até o próximo pedaço engolia texto
        // estranho sobreposto entre os dois — cópia extrema
        // da Aula 29: "ENHORA" virava "ENHORA 999..." porque
        // a linha de 9 sobreposta entrou no texto do bloco
        // entre ENHORA e o A de Aparecida, sem glifo casado
        // neste pedaço. Editar o pedaço reescreveria os 9.
        let inicio = primeiro.inicio;
        let mut fim = ultimo.fim;
        while fim < chars.len() && chars[fim] == ' ' {
            fim += 1;
        }
        let mut texto_chars: Vec<char> = bloco
            .texto
            .chars()
            .skip(inicio)
            .take(fim.saturating_sub(inicio))
            .collect();
        // Verso centrado: a quebra de linha original é
        // Enter, não espaço — juntar com espaço fazia o
        // verso refluir pra 3 linhas largas ao editar (D).
        if bloco.formato.alinhamento == crate::modelo::Alinhamento::Centro {
            for par in parte.windows(2) {
                let dy = ((par[0].area.y + par[0].area.altura / 2.0)
                    - (par[1].area.y + par[1].area.altura / 2.0))
                    .abs();
                if dy > bloco.formato.tamanho * 0.6 {
                    let pos = par[0].fim.saturating_sub(inicio);
                    if pos < texto_chars.len() && texto_chars[pos] == ' ' {
                        texto_chars[pos] = '\n';
                    }
                }
            }
        }
        let texto: String = texto_chars.into_iter().collect();
        let texto = texto.trim().to_string();
        if texto.is_empty() {
            continue;
        }
        let mut area = primeiro.area;
        for glifo in &parte[1..] {
            let direita = area.direita().max(glifo.area.direita());
            area.x = area.x.min(glifo.area.x);
            area.largura = direita - area.x;
            let baixo = area.baixo().max(glifo.area.baixo());
            area.y = area.y.min(glifo.area.y);
            area.altura = baixo - area.y;
        }
        let mut novo = bloco.clone();
        novo.area = area;
        novo.texto_original = texto.clone();
        novo.texto = texto;
        novo.formato.familia = primeiro.formato.familia;
        novo.formato.tamanho = primeiro.formato.tamanho;
        novo.formato.cor = primeiro.formato.cor;
        novo.formato.negrito = primeiro.formato.negrito;
        novo.formato.italico = primeiro.formato.italico;
        novo.formato.nome_fonte = None;
        // Pedaço de linha: âncora é a posição dele na folha.
        // Centro/direita do parágrafo inteiro deslocariam o
        // pedaço ao crescer. Justificado só fica no pedaço
        // que é a linha cheia do parágrafo (nasce na margem
        // esquerda/recuo e encosta na direita): ele distribui
        // os espaços na largura dele sem sair do lugar.
        // Pedaço curto (última linha, negrito no meio) é
        // esquerda, como a última linha do justificado.
        // Largura >= 85% da do parágrafo também conta:
        // linha editada na cópia (letra acrescentada em
        // fonte equivalente pica em pedaço próprio) fica
        // um pouco mais curta que a margem, mas continua
        // sendo a linha cheia justificada.
        let linha_cheia_justificada = bloco.formato.alinhamento
            == crate::modelo::Alinhamento::Justificado
            && area.x <= bloco.area.x + bloco.formato.recuo_primeira_linha.max(3.0) + 3.0
            && (area.direita() >= bloco.area.direita() - 3.0
                || area.largura >= bloco.area.largura * 0.85);
        let varias_linhas = parte.windows(2).any(|par| {
            ((par[0].area.y + par[0].area.altura / 2.0)
                - (par[1].area.y + par[1].area.altura / 2.0))
                .abs()
                > bloco.formato.tamanho * 0.6
        });
        // Centro do parágrafo só desce pro pedaço que é a
        // linha (ou várias): pedaço small-caps no meio da
        // linha centrado deslocava 4pt ao editar (ENHORA).
        novo.formato.alinhamento = if bloco.formato.alinhamento
            == crate::modelo::Alinhamento::Centro
            && (varias_linhas || area.largura >= bloco.area.largura * 0.6)
        {
            crate::modelo::Alinhamento::Centro
        } else if linha_cheia_justificada
            || (varias_linhas
                && bloco.formato.alinhamento == crate::modelo::Alinhamento::Justificado)
        {
            crate::modelo::Alinhamento::Justificado
        } else {
            crate::modelo::Alinhamento::Esquerda
        };
        novo.formato.recuo_primeira_linha = 0.0;
        novo.formato_original = novo.formato.clone();
        novo.fonte_original = Some(nome_exibicao(&primeiro.fonte_nome));
        // Recurso guardado era do estilo dominante; o do
        // pedaço a cópia acha pelo grupo na área dele.
        novo.fonte_recurso = None;
        novo.quebras_originais = bloco
            .quebras_originais
            .iter()
            .filter(|pos| **pos > inicio && **pos < fim)
            .map(|pos| pos - inicio)
            .collect();
        novo.trechos.clear();
        novo.trechos_originais.clear();
        // Âncora do pedaço, não a do bloco-mãe: clonar as
        // âncoras da lista inteira fazia mover ", abra"
        // redesenhar na origem da lista (x=90) em vez da
        // dele. Origem = tinta do primeiro glifo da linha;
        // base = âncora da linha no bloco-mãe.
        {
            let mut ancoras: Vec<(f64, f64)> = Vec::new();
            for glifo in &parte {
                let centro_y = glifo.area.y + glifo.area.altura / 2.0;
                match ancoras.last_mut() {
                    Some((origem, base))
                        if (centro_y - (*base - bloco.formato.tamanho * 0.35)).abs()
                            <= bloco.formato.tamanho.max(1.0) * 0.6 =>
                    {
                        *origem = origem.min(glifo.area.x);
                    }
                    _ => {
                        let base_mae = bloco
                            .ancoras_linhas
                            .iter()
                            .map(|(_, b)| *b)
                            .min_by(|a, b| {
                                (a - glifo.area.baixo())
                                    .abs()
                                    .total_cmp(&(b - glifo.area.baixo()).abs())
                            })
                            .filter(|b| (b - glifo.area.baixo()).abs() <= bloco.formato.tamanho)
                            .unwrap_or_else(|| glifo.area.baixo());
                        ancoras.push((glifo.area.x, base_mae));
                    }
                }
            }
            novo.ancoras_linhas = ancoras;
        }
        novo.deslocamento = (0.0, 0.0);
        novo.largura_extra = 0.0;
        saida.push(novo);
    }
    if saida.len() == antes {
        saida.push(bloco.clone());
    }
}
