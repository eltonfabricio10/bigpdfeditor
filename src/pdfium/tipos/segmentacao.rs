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
        let chave = (formato_t.negrito, formato_t.italico, t.fonte.nome.clone());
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
                && (formato_t.negrito, formato_t.italico, t.fonte.nome.clone()) == *chave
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

    // Glifos do bloco em ordem de leitura, casados com o
    // texto por cursor (letra solta não casa com ocorrência
    // anterior igual).
    let do_bloco: Vec<&Trecho> = trechos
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
    let mut glifos: Vec<GlifoCasado> = Vec::new();
    let mut cursor = 0usize;
    for t in &do_bloco {
        let mostrado = t.texto.trim();
        let Some(pos) = bloco.texto[cursor..]
            .find(mostrado)
            .filter(|pos| *pos <= 60)
        else {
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
                fonte: t.fonte.nome.clone(),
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
            (mesma_linha && n.inicio == inicio + 1)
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
        bloco.trechos.clear();
        bloco.trechos_originais.clear();
        saida.push(bloco.clone());
        return;
    }
    // Pica: pedaço novo quando o estilo muda ou a linha
    // muda (caixa de uma linha só, tinta exata do pedaço).
    let chars: Vec<char> = bloco.texto.chars().collect();
    let mut partes: Vec<Vec<&GlifoCasado>> = Vec::new();
    for glifo in &glifos {
        let continua = partes
            .last()
            .and_then(|p: &Vec<&GlifoCasado>| p.last())
            .is_some_and(|ultimo| {
                ultimo.chave == glifo.chave
                    && ((ultimo.area.y + ultimo.area.altura / 2.0)
                        - (glifo.area.y + glifo.area.altura / 2.0))
                        .abs()
                        <= bloco.formato.tamanho * 0.6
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
        let texto: String = bloco
            .texto
            .chars()
            .skip(inicio)
            .take(fim.saturating_sub(inicio))
            .collect();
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
        novo.formato.alinhamento = if linha_cheia_justificada {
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
        novo.trechos.clear();
        novo.trechos_originais.clear();
        novo.deslocamento = (0.0, 0.0);
        novo.largura_extra = 0.0;
        saida.push(novo);
    }
    if saida.len() == antes {
        saida.push(bloco.clone());
    }
}
