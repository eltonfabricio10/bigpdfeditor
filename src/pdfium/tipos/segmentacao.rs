//! Fonte real por bloco: o bloco é a unidade (Elton,
//! 2026-12-26, “tudo dividido por bloco”); estilo
//! diferente dentro dele mora em trechos, sem picar.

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
/// Fonte real do PDFium por cima dos blocos detectados,
/// SEM picar o bloco por estilo. A segmentação homogênea
/// de 2026-12-25 foi substituída em 2026-12-26 pela regra
/// do Elton “tudo dividido por bloco”, depois do PDF real
/// da Aula 29: parágrafo justificado com palavras em
/// negrito virava bloco-mãe mais fragmentos sobrepostos
/// na mesma área, e reescrever redesenhava por cima do
/// fragmento que ficava na folha — a bagunça ao abrir e
/// editar. Negrito/cor/tamanho/elevação diferentes vivem
/// em `Bloco::trechos`, dentro do bloco inteiro.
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
    // Cor e tamanho na chave: sombra cinza deslocada do
    // Gabarito tem mesma fonte/peso do texto preto e, sem
    // cor na chave, o primeiro trecho (a sombra) virava o
    // dominante e o redesenho saía cinza claro.
    type ChaveDominante = (bool, bool, String, crate::modelo::Cor, i64);
    let mut por_estilo: Vec<(ChaveDominante, f64)> = Vec::new();
    // Sem filtrar texto vazio: o principal preto do
    // Gabarito vem sem unicode (texto_len=0) e só a
    // sombra cinza traz texto — filtrar entregava a cor
    // da sombra pro bloco.
    for t in trechos
        .iter()
        .filter(|t| t.pagina == bloco.pagina && !t.invisivel && !t.girado)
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
            formato_t.cor,
            (formato_t.tamanho * 2.0).round() as i64,
        );
        if let Some((_, total)) = por_estilo.iter_mut().find(|(c, _)| *c == chave) {
            *total += sobreposicao;
        } else {
            por_estilo.push((chave, sobreposicao));
        }
    }
    let estilo_dominante = {
        let maior = por_estilo.iter().map(|(_, a)| *a).fold(0.0f64, f64::max);
        // Sombra: mesmo estilo, cor mais clara, área até
        // maior que a do principal (trecho único contra
        // palavras). Entre gêmeos de área comparável, o
        // principal é o mais escuro.
        let luminancia = |cor: &crate::modelo::Cor| cor.r + cor.g + cor.b;
        por_estilo
            .into_iter()
            .filter(|(_, area)| *area >= maior * 0.5)
            .max_by(|a, b| {
                let gemeos = a.0.0 == b.0.0 && a.0.1 == b.0.1 && a.0.2 == b.0.2 && a.0.4 == b.0.4;
                if gemeos {
                    luminancia(&b.0.3).total_cmp(&luminancia(&a.0.3))
                } else {
                    a.1.total_cmp(&b.1)
                }
            })
            .map(|(chave, _)| chave)
    };
    let dominante = estilo_dominante.as_ref().and_then(|chave| {
        // Maior sobreposição; empate fica com o último
        // desenhado (texto principal sobre a sombra).
        trechos
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                let formato_t = t.formato();
                t.pagina == bloco.pagina
                    && !t.invisivel
                    && !t.girado
                    && t.area.sobreposicao(&bloco.area) > 0.0
                    && (
                        formato_t.negrito,
                        formato_t.italico,
                        chave_nome_fonte(&t.fonte.nome),
                        formato_t.cor,
                        (formato_t.tamanho * 2.0).round() as i64,
                    ) == *chave
            })
            .max_by(|(ia, a), (ib, b)| {
                a.area
                    .sobreposicao(&bloco.area)
                    .total_cmp(&b.area.sobreposicao(&bloco.area))
                    .then(ia.cmp(ib))
            })
            .map(|(_, t)| t)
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
    // Trecho de estilo herdado cobrindo o bloco inteiro
    // com cor diferente da dominante é a sombra (Gabarito:
    // herança trazia cinza, dominante é o preto): cor do
    // bloco manda, trecho volta a herdar.
    let total_chars = bloco.texto.chars().count();
    for trecho in bloco
        .trechos
        .iter_mut()
        .chain(bloco.trechos_originais.iter_mut())
    {
        if trecho.cor.is_some() && trecho.inicio == 0 && trecho.fim >= total_chars.saturating_sub(1)
        {
            trecho.cor = None;
        }
    }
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
                && !t.girado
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
    // Tudo dividido por bloco (Elton, 2026-12-26): o bloco
    // é a unidade de reconhecimento, seleção e edição.
    // Negrito/cor/tamanho no meio NÃO pica o parágrafo em
    // pedaços sobrepostos — era isso que bagunçava a Aula
    // 29 real: parágrafo justificado virava bloco-mãe mais
    // fragmentos das palavras em negrito dentro da mesma
    // área, clicar acertava fragmento e reescrever o
    // bloco-mãe redesenhava por cima do fragmento que
    // continuava na folha. Estilo diferente mora em
    // `trechos` dentro do bloco inteiro, como o modelo
    // já previa; a herança (lopdf) já os preenche, e aqui
    // só completamos pelos glifos do motor quando ela não
    // achou nada.
    if bloco.formato.alinhamento == crate::modelo::Alinhamento::Centro {
        // Verso centrado: quebra original é Enter, não
        // espaço — juntar com espaço fazia o verso refluir
        // pra linhas largas ao editar.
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
    if bloco.trechos.is_empty() {
        let mut trechos: Vec<crate::modelo::TrechoEstilo> = Vec::new();
        for glifo in &glifos {
            let cor = crate::modelo::Cor {
                r: glifo.chave.cor.0 as f64 / 255.0,
                g: glifo.chave.cor.1 as f64 / 255.0,
                b: glifo.chave.cor.2 as f64 / 255.0,
            };
            let cor_trecho = (cor != bloco.formato.cor).then_some(cor);
            let tamanho_trecho = ((glifo.formato.tamanho - bloco.formato.tamanho).abs() > 0.5)
                .then_some(glifo.formato.tamanho);
            let elevacao = glifo.chave.elevacao_meio as f64 / 2.0;
            if glifo.formato.negrito == bloco.formato.negrito
                && glifo.formato.italico == bloco.formato.italico
                && cor_trecho.is_none()
                && tamanho_trecho.is_none()
                && elevacao == 0.0
            {
                continue;
            }
            if let Some(ultimo) = trechos.last_mut()
                && ultimo.fim == glifo.inicio
                && ultimo.negrito == glifo.formato.negrito
                && ultimo.italico == glifo.formato.italico
                && ultimo.cor == cor_trecho
                && ultimo.tamanho == tamanho_trecho
                && (ultimo.elevacao - elevacao).abs() < 0.5
            {
                ultimo.fim = glifo.fim;
            } else {
                trechos.push(crate::modelo::TrechoEstilo {
                    inicio: glifo.inicio,
                    fim: glifo.fim,
                    negrito: glifo.formato.negrito,
                    italico: glifo.formato.italico,
                    cor: cor_trecho,
                    tamanho: tamanho_trecho,
                    elevacao,
                });
            }
        }
        bloco.trechos = trechos.clone();
        bloco.trechos_originais = trechos;
    }
    saida.push(bloco.clone());
}
