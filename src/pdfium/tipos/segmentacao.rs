//! Segmentação por estilo: normal, negrito, tamanho,
//! peso e tipo de fonte separam bloco (Elton,
//! 2026-12-26, “tava melhor bloco a bloco”), como
//! partição sem sobreposição — cada trecho pertence a
//! exatamente um bloco, sem bloco-mãe duplicando
//! fragmento.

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
/// segmentação por estilo (Elton, 2026-12-26, depois de
/// testar o bloco inteiro com trechos dentro na v1.0.39:
/// “tava melhor bloco a bloco, normal, negrito, tamanho,
/// peso, tipo”). O parágrafo justificado com recuo abria
/// quebrado no editor — palavra órfã na margem, linha
/// recuada, justificação desmanchada. Agora cada estilo é
/// um bloco, MAS como partição: segmento é (linha,
/// estilo) contíguo, linhas inteiras vizinhas do mesmo
/// estilo fundem num bloco só, e nenhum bloco contém o
/// outro — o defeito antigo (bloco-mãe mais fragmentos
/// sobrepostos, reescrever redesenhando por cima do
/// fragmento que ficava na folha) não volta. Sem
/// cobertura total dos glifos casados, não particiona:
/// bloco inteiro com trechos, como antes.
pub fn aplicar_fonte_real(blocos: &mut Vec<Bloco>, trechos: &[Trecho]) {
    let originais = fundir_small_caps(filtrar_sujeira(std::mem::take(blocos)));
    for mut bloco in originais {
        aplicar_e_segmentar(&mut bloco, trechos, blocos);
    }
}

/// Letra solta isolada, longe de qualquer bloco, é
/// sujeira do documento (foto do Elton: um "e" afastado no
/// fim das linhas) — não vira bloco editável nem polui a
/// seleção. Nada é apagado do documento: só sai da lista
/// de blocos; cópia sem edição mantém o glifo. Palavra
/// curta legítima colada na linha tem vizinho perto e
/// continua reconhecida; dígito sozinho (número de
/// página) também fica.
fn filtrar_sujeira(originais: Vec<Bloco>) -> Vec<Bloco> {
    originais
        .iter()
        .enumerate()
        .filter(|(i, bloco)| {
            let texto = bloco.texto.trim();
            let letra_solta = texto.chars().count() == 1
                && texto.chars().next().is_some_and(|c| c.is_alphabetic());
            if !letra_solta {
                return true;
            }
            let limite = (bloco.formato.tamanho * 4.0).max(48.0);
            originais.iter().enumerate().any(|(j, outro)| {
                if i == &j || outro.pagina != bloco.pagina {
                    return false;
                }
                let dx = (bloco.area.x - outro.area.direita())
                    .max(outro.area.x - bloco.area.direita())
                    .max(0.0);
                let dy = (bloco.area.y - outro.area.baixo())
                    .max(outro.area.y - bloco.area.baixo())
                    .max(0.0);
                dx.hypot(dy) <= limite
            })
        })
        .map(|(_, bloco)| bloco.clone())
        .collect()
}

/// Small caps de mentira já chega picado do agrupamento
/// inicial ("A" grande + "ULA" menor = 2 blocos, título
/// desmontando ao editar, vídeo do Elton). A fusão é só
/// dentro da mesma palavra: vizinhos colados como letra
/// (vão de letra, não de palavra), mesma linha de base,
/// mesmo tipo/cor/peso, caixa alta dos dois lados e
/// tamanhos próximos. Palavra separada, número e sigla
/// vizinha nunca são engolidos (Elton, 2026-12-27:
/// “algumas coisas perderam bloco provavelmente por
/// causa da maiuscula” — a fusão larga comia o “29” do
/// título e juntava as palavras do título num bloco só).
/// Os tamanhos reais ficam nos trechos de estilo.
fn fundir_small_caps(originais: Vec<Bloco>) -> Vec<Bloco> {
    let palavra_alta = |texto: &str| {
        let texto = texto.trim();
        !texto.is_empty()
            && !texto.contains(char::is_whitespace)
            && texto.chars().all(|c| c.is_uppercase())
    };
    let mut saida: Vec<Bloco> = Vec::new();
    for bloco in originais {
        let fundir = saida.last().is_some_and(|antes: &Bloco| {
            let (menor, maior) = (
                antes.formato.tamanho.min(bloco.formato.tamanho),
                antes.formato.tamanho.max(bloco.formato.tamanho),
            );
            let gap = bloco.area.x - antes.area.direita();
            antes.pagina == bloco.pagina
                && (antes.area.baixo() - bloco.area.baixo()).abs() <= (maior * 0.18).max(1.5)
                && gap >= -2.0
                && gap < maior * 0.14
                && antes.formato.familia == bloco.formato.familia
                && antes.formato.negrito == bloco.formato.negrito
                && antes.formato.italico == bloco.formato.italico
                && antes.formato.cor == bloco.formato.cor
                && maior > 0.0
                && menor / maior >= 0.62
                && (antes.formato.tamanho - bloco.formato.tamanho).abs() > 0.6
                && palavra_alta(&antes.texto)
                && palavra_alta(&bloco.texto)
        });
        if fundir {
            let antes = saida.last_mut().expect("vizinho existe");
            // Mesma palavra: sem separador, nunca espaço
            // inventado entre pedaços da palavra.
            antes.texto = format!("{}{}", antes.texto, bloco.texto);
            antes.texto_original = format!("{}{}", antes.texto_original, bloco.texto_original);
            let x = antes.area.x.min(bloco.area.x);
            let y = antes.area.y.min(bloco.area.y);
            antes.area = Retangulo::new(
                x,
                y,
                antes.area.direita().max(bloco.area.direita()) - x,
                antes.area.baixo().max(bloco.area.baixo()) - y,
            );
            antes.formato.tamanho = antes.formato.tamanho.max(bloco.formato.tamanho);
        } else {
            saida.push(bloco);
        }
    }
    saida
}

/// Caixa do glifo na chave de estilo (Elton, 2026-12-27:
/// “vc tem que analisar tipo, tamanho, cor, peso, case”).
/// Alta é palavra toda maiúscula (sigla, título, small
/// caps); número é corrida de dígitos, objeto próprio
/// ao lado de letra; o resto é caixa normal — palavra
/// capitalizada de frase/título (“Brasil”, “Nossa
/// Senhora”) é caixa normal e não pica a palavra.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CaixaGlifo {
    Normal,
    Alta,
    Numero,
}

/// Chave homogênea de um glifo — tipo, tamanho, cor,
/// peso e caixa analisados juntos: mudou qualquer um de
/// verdade, é outro bloco. Tamanho/elevação em
/// meios-pontos pra ruído de medição não picar; cor
/// exata; tipo pelo nome sem etiqueta de subset; peso
/// tipográfico arredondado à centena (400 normal, 500
/// médio, 700 negrito separam mesmo com o mesmo nome).
#[derive(Clone, PartialEq)]
struct ChaveEstilo {
    fonte: String,
    tamanho_meio: i64,
    cor: (u8, u8, u8),
    peso: i32,
    caixa: CaixaGlifo,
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
    /// Nome real da fonte deste glifo, pro bloco do
    /// segmento mostrar/usar a fonte dele, não a dominante.
    fonte_nome: String,
    /// Small caps da mesma palavra que o agrupamento
    /// inicial separou com espaço inventado (“A ULA”):
    /// vão de letra, não de palavra — não separa na
    /// partição e o espaço inventado sai do texto.
    mesma_palavra_anterior: bool,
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

/// Caixa de cada posição do texto do bloco, pela palavra
/// que contém a posição: palavra toda maiúscula é Alta
/// (letra única maiúscula só é Alta se a palavra vizinha
/// também for — o “A” de “PARA AJUDAR A LEMBRAR”; o “A”
/// de “A casa” é caixa normal), corrida de dígitos é
/// Numero, o resto é Normal. Pontuação herda a caixa da
/// letra anterior, pra não virar bloco sozinha.
fn caixas_do_texto(chars: &[char]) -> Vec<CaixaGlifo> {
    // Palavras: corridas alfanuméricas com (início, fim).
    let mut palavras: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_alphanumeric() {
            let inicio = i;
            while i < chars.len() && chars[i].is_alphanumeric() {
                i += 1;
            }
            palavras.push((inicio, i));
        } else {
            i += 1;
        }
    }
    let alta_bruta = |inicio: usize, fim: usize| {
        let letras: Vec<char> = chars[inicio..fim]
            .iter()
            .copied()
            .filter(|c| c.is_alphabetic())
            .collect();
        !letras.is_empty() && letras.iter().all(|c| c.is_uppercase())
    };
    let mut caixas = vec![CaixaGlifo::Normal; chars.len()];
    for (indice, &(inicio, fim)) in palavras.iter().enumerate() {
        let token = &chars[inicio..fim];
        let caixa = if token.iter().all(|c| c.is_ascii_digit()) {
            CaixaGlifo::Numero
        } else if alta_bruta(inicio, fim)
            && (fim - inicio >= 2
                || [indice.checked_sub(1), Some(indice + 1)]
                    .into_iter()
                    .flatten()
                    .filter_map(|j| palavras.get(j))
                    .any(|&(a, b)| b - a >= 2 && alta_bruta(a, b)))
        {
            CaixaGlifo::Alta
        } else {
            CaixaGlifo::Normal
        };
        for item in caixas.iter_mut().take(fim).skip(inicio) {
            *item = caixa;
        }
    }
    // Pontuação/espaço herda a anterior; no começo, a próxima.
    let mut ultima = CaixaGlifo::Normal;
    for i in 0..chars.len() {
        if chars[i].is_alphanumeric() {
            ultima = caixas[i];
        } else {
            caixas[i] = ultima;
        }
    }
    caixas
}

/// Duas chaves são o mesmo estilo? Tipo, tamanho, cor,
/// peso, negrito, itálico, elevação e espaçamento exatos;
/// caixa com equivalência: número cola em caixa normal
/// (marcador de lista “1.” e ano no parágrafo não picam
/// o bloco), mas separa de caixa alta (“AULA” x “29”).
/// Caixa só separa na mesma linha: sigla no fim do item
/// (“... Socorro -” / “SP” na linha seguinte) não parte
/// o item em dois blocos.
fn mesma_chave(a: &ChaveEstilo, b: &ChaveEstilo, mesma_linha: bool) -> bool {
    let caixa_igual = if mesma_linha {
        a.caixa == b.caixa
            || matches!(
                (a.caixa, b.caixa),
                (CaixaGlifo::Normal, CaixaGlifo::Numero) | (CaixaGlifo::Numero, CaixaGlifo::Normal)
            )
    } else {
        true
    };
    caixa_igual
        && a.fonte == b.fonte
        && a.tamanho_meio == b.tamanho_meio
        && a.cor == b.cor
        && a.peso == b.peso
        && a.negrito == b.negrito
        && a.italico == b.italico
        && a.elevacao_meio == b.elevacao_meio
        && a.espacamento == b.espacamento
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
    let caixas_bloco = caixas_do_texto(&bloco.texto.chars().collect::<Vec<char>>());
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
        let peso = if t.fonte.peso > 0 {
            ((t.fonte.peso + 50) / 100 * 100).clamp(100, 900)
        } else if formato_t.negrito {
            700
        } else {
            400
        };
        glifos.push(GlifoCasado {
            inicio,
            fim: inicio + mostrado.chars().count(),
            area: t.area,
            chave: ChaveEstilo {
                fonte: chave_nome_fonte(&t.fonte.nome),
                tamanho_meio: (formato_t.tamanho * 2.0).round() as i64,
                cor: (t.cor.r, t.cor.g, t.cor.b),
                peso,
                caixa: caixas_bloco
                    .get(inicio)
                    .copied()
                    .unwrap_or(CaixaGlifo::Normal),
                negrito: formato_t.negrito,
                italico: formato_t.italico,
                elevacao_meio: (elevacao * 2.0).round() as i64,
                espacamento: 0,
            },
            formato: formato_t,
            fonte_nome: t.fonte.nome.clone(),
            mesma_palavra_anterior: false,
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
    // Bloco a bloco por estilo (Elton, 2026-12-26): normal,
    // negrito, tamanho, peso e tipo separam bloco, como
    // partição sem sobreposição. Só particiona com
    // cobertura total: glifo que não casou (sombra sem
    // unicode do Gabarito, texto sobreposto) deixaria
    // buraco ou fragmento errado — aí fica o bloco inteiro
    // com trechos dentro, caminho já provado.
    let chars_bloco: Vec<char> = bloco.texto.chars().collect();
    // Small caps de mentira (título "AULA 29" da Aula 29):
    // primeira letra grande, resto menor, mesmo tipo/cor/
    // peso/caixa e mesma linha de base, colados como letra
    // dentro da mesma palavra. Picar por tamanho criava
    // caixinha de uma letra ("A") editável separada e o
    // título desmontava digitando; fundir além da palavra
    // engolia vizinho, número e palavra separada (Elton,
    // 2026-12-27). Só dentro da palavra: sem espaço entre
    // os glifos, vão de letra (não de palavra), caixa alta
    // dos dois lados — o tamanho real de cada trecho
    // continua nos trechos de estilo. A base tolera a
    // cedilha do Ç, que desce abaixo da linha (“PARTICI-
    // PAÇÕES” partia no Ç com tolerância fixa de 1,5pt).
    for i in 1..glifos.len() {
        let (antes, depois) = glifos.split_at_mut(i);
        let (a, b) = (&mut antes[i - 1], &mut depois[0]);
        let maior = a.formato.tamanho.max(b.formato.tamanho);
        // Espaço inventado pelo agrupamento inicial entre
        // pedaços da palavra (“A ULA”): só vale com vão de
        // letra de verdade, nunca vão de palavra.
        let espaco_inventado = a.fim + 1 == b.inicio
            && chars_bloco.get(a.fim) == Some(&' ')
            && b.area.x - a.area.direita() < maior * 0.14;
        let mesma_palavra = (a.fim == b.inicio && b.area.x - a.area.direita() < maior * 0.35
            || espaco_inventado)
            && a.chave.caixa == CaixaGlifo::Alta
            && b.chave.caixa == CaixaGlifo::Alta
            && a.chave.fonte == b.chave.fonte
            && a.chave.cor == b.chave.cor
            && a.chave.peso == b.chave.peso
            && a.chave.negrito == b.chave.negrito
            && a.chave.italico == b.chave.italico
            && (a.area.baixo() - b.area.baixo()).abs() <= (maior * 0.3).max(1.5);
        let menor = a.formato.tamanho.min(b.formato.tamanho);
        if mesma_palavra && maior > 0.0 && menor / maior >= 0.62 {
            let tamanho = a.chave.tamanho_meio.max(b.chave.tamanho_meio);
            a.chave.tamanho_meio = tamanho;
            b.chave.tamanho_meio = tamanho;
            b.chave.espacamento = a.chave.espacamento;
            if espaco_inventado {
                b.mesma_palavra_anterior = true;
            }
        }
    }
    let cobertura_total = chars_bloco
        .iter()
        .enumerate()
        .all(|(i, c)| c.is_whitespace() || glifos.iter().any(|g| g.inicio <= i && i < g.fim));
    let misturado = glifos.windows(2).any(|par| par[0].chave != par[1].chave)
        || glifos.windows(2).any(|par| {
            par[0].chave.caixa == CaixaGlifo::Alta
                && par[1].chave.caixa == CaixaGlifo::Alta
                && par[1].inicio > par[0].fim
                && !par[1].mesma_palavra_anterior
        });
    if misturado && cobertura_total && particionar_por_estilo(bloco, &glifos, saida) {
        return;
    }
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

/// Partição por estilo sem sobreposição: segmento é
/// (linha, estilo) contíguo em ordem de leitura; linhas
/// inteiras vizinhas do mesmo estilo fundem num bloco só
/// (parágrafo normal continua parágrafo), mas linha que
/// tem outro estilo no meio corta a fusão dos dois lados
/// — é isso que impede o retângulo do bloco normal de
/// cobrir o negrito da linha do meio, a sobreposição
/// antiga. Cada caractere pertence a exatamente um
/// bloco; vizinhos são vizinhos, nunca um dentro do
/// outro. Devolve `false` se não deu pra partir em mais
/// de um bloco (quem chama mantém o bloco inteiro).
fn particionar_por_estilo(bloco: &Bloco, glifos: &[GlifoCasado], saida: &mut Vec<Bloco>) -> bool {
    use crate::modelo::Alinhamento;
    if glifos.len() < 2 {
        return false;
    }
    let tamanho = bloco.formato.tamanho.max(1.0);
    // Linha de cada glifo, pela ordem de leitura já
    // agrupada: centro desceu mais de meia linha, é linha
    // nova. Small-caps da mesma linha não desce isso.
    let mut linha_de: Vec<usize> = Vec::with_capacity(glifos.len());
    let mut linha = 0usize;
    for (i, glifo) in glifos.iter().enumerate() {
        if i > 0 {
            let anterior = &glifos[i - 1];
            let dy = ((glifo.area.y + glifo.area.altura / 2.0)
                - (anterior.area.y + anterior.area.altura / 2.0))
                .abs();
            if dy > tamanho * 0.6 {
                linha += 1;
            }
        }
        linha_de.push(linha);
    }
    let total_linhas = linha + 1;
    // Segmentos (linha, estilo) contíguos.
    let mut segmentos: Vec<Vec<usize>> = Vec::new();
    for i in 0..glifos.len() {
        let continua = segmentos
            .last()
            .and_then(|s: &Vec<usize>| s.last())
            .is_some_and(|ultimo| {
                // Palavra separada em caixa alta de linha
                // única (título) é bloco próprio, mesmo com
                // a chave igual à da vizinha: “NOSSA
                // SENHORA APARECIDA” são três blocos, não um
                // engolindo os outros. Parágrafo em caixa
                // alta de várias linhas não pica por palavra.
                let palavra_alta_separada = total_linhas == 1
                    && glifos[*ultimo].chave.caixa == CaixaGlifo::Alta
                    && glifos[i].chave.caixa == CaixaGlifo::Alta
                    && glifos[i].inicio > glifos[*ultimo].fim
                    && !glifos[i].mesma_palavra_anterior;
                mesma_chave(&glifos[*ultimo].chave, &glifos[i].chave, true)
                    && linha_de[*ultimo] == linha_de[i]
                    && !palavra_alta_separada
            });
        if continua {
            segmentos.last_mut().unwrap().push(i);
        } else {
            segmentos.push(vec![i]);
        }
    }
    // Quantos segmentos cada linha tem: linha com um só é
    // linha inteira daquele estilo.
    let mut segmentos_por_linha = vec![0usize; total_linhas];
    for segmento in &segmentos {
        segmentos_por_linha[linha_de[segmento[0]]] += 1;
    }
    // Funde linhas inteiras vizinhas do mesmo estilo.
    let mut grupos: Vec<Vec<usize>> = Vec::new();
    for segmento in segmentos {
        let funde = grupos.last().is_some_and(|grupo: &Vec<usize>| {
            let ultimo = *grupo.last().unwrap();
            let primeiro = segmento[0];
            mesma_chave(&glifos[ultimo].chave, &glifos[primeiro].chave, false)
                && linha_de[primeiro] == linha_de[ultimo] + 1
                && segmentos_por_linha[linha_de[ultimo]] == 1
                && segmentos_por_linha[linha_de[primeiro]] == 1
                && glifos[primeiro].inicio <= glifos[ultimo].fim + 1
        });
        if funde {
            grupos.last_mut().unwrap().extend(segmento);
        } else {
            grupos.push(segmento);
        }
    }
    if grupos.len() < 2 {
        return false;
    }
    let chars: Vec<char> = bloco.texto.chars().collect();
    for grupo in &grupos {
        let primeiro = &glifos[grupo[0]];
        let ultimo = &glifos[*grupo.last().unwrap()];
        let inicio = primeiro.inicio;
        let fim = ultimo.fim.min(chars.len());
        if inicio >= fim {
            continue;
        }
        let mut texto_chars: Vec<char> = chars[inicio..fim].to_vec();
        let linhas_grupo: Vec<usize> = {
            let mut v: Vec<usize> = grupo.iter().map(|i| linha_de[*i]).collect();
            v.dedup();
            v
        };
        let multilinha = linhas_grupo.len() > 1;
        let mut area = primeiro.area;
        for i in &grupo[1..] {
            let g = &glifos[*i];
            let direita = area.direita().max(g.area.direita());
            area.x = area.x.min(g.area.x);
            area.largura = direita - area.x;
            let baixo = area.baixo().max(g.area.baixo());
            area.y = area.y.min(g.area.y);
            area.altura = baixo - area.y;
        }
        let mut novo = bloco.clone();
        novo.area = area;
        // Verso centrado: quebra original é Enter, não
        // espaço — juntar com espaço fazia o verso refluir
        // pra linhas largas ao editar.
        if bloco.formato.alinhamento == Alinhamento::Centro && multilinha {
            for par in grupo.windows(2) {
                if linha_de[par[0]] != linha_de[par[1]] {
                    let pos = glifos[par[0]].fim.saturating_sub(inicio);
                    if pos < texto_chars.len() && texto_chars[pos] == ' ' {
                        texto_chars[pos] = '\n';
                    }
                }
            }
        }
        // Espaço inventado dentro da palavra small caps
        // (“A ULA”) sai: o bloco é “AULA”.
        for par in grupo.windows(2) {
            if glifos[par[1]].mesma_palavra_anterior {
                let pos = glifos[par[0]].fim.saturating_sub(inicio);
                if pos < texto_chars.len() && texto_chars[pos] == ' ' {
                    texto_chars[pos] = '\0';
                }
            }
        }
        let texto: String = texto_chars.into_iter().filter(|c| *c != '\0').collect();
        let texto = texto.trim().to_string();
        if texto.is_empty() {
            continue;
        }
        novo.texto_original = texto.clone();
        novo.texto = texto;
        novo.formato.familia = primeiro.formato.familia;
        novo.formato.tamanho = primeiro.formato.tamanho;
        novo.formato.cor = primeiro.formato.cor;
        novo.formato.negrito = primeiro.formato.negrito;
        novo.formato.italico = primeiro.formato.italico;
        novo.formato.nome_fonte = None;
        // Alinhamento/recuo do segmento, não do parágrafo:
        // segmento parcial é esquerda com a posição já na
        // área (herdar recuo dobrava o recuo; herdar centro
        // deslocava pela geometria do pedaço). Linha de
        // parágrafo justificado que continua guarda
        // Justificado de uma linha só: é a codificação de
        // “linha justificada que continua” — abertura,
        // prévia e cópia distribuem os espaços internos
        // até encostar no vizinho/margem, sem esticar a
        // última linha do parágrafo.
        let linha_unica = linhas_grupo[0];
        let ultima_linha = linha_unica + 1 == total_linhas;
        if multilinha {
            novo.formato.alinhamento = bloco.formato.alinhamento;
            novo.formato.recuo_primeira_linha = if linhas_grupo[0] == 0 {
                bloco.formato.recuo_primeira_linha
            } else {
                0.0
            };
        } else if bloco.formato.alinhamento == Alinhamento::Justificado
            && !ultima_linha
            && novo.texto.contains(' ')
        {
            novo.formato.alinhamento = Alinhamento::Justificado;
            novo.formato.recuo_primeira_linha = 0.0;
        } else if bloco.formato.alinhamento == Alinhamento::Centro
            && segmentos_por_linha[linha_unica] == 1
            && area.largura >= bloco.area.largura * 0.6
        {
            novo.formato.alinhamento = Alinhamento::Centro;
            novo.formato.recuo_primeira_linha = 0.0;
        } else {
            novo.formato.alinhamento = Alinhamento::Esquerda;
            novo.formato.recuo_primeira_linha = 0.0;
        }
        novo.formato_original = novo.formato.clone();
        novo.fonte_original = Some(nome_exibicao(&primeiro.fonte_nome));
        // Recurso guardado era do estilo dominante; o do
        // segmento a cópia acha pelo grupo na área dele.
        novo.fonte_recurso = None;
        novo.quebras_originais = if bloco.formato.alinhamento == Alinhamento::Centro {
            Vec::new()
        } else {
            bloco
                .quebras_originais
                .iter()
                .filter(|pos| **pos > inicio && **pos < fim)
                .map(|pos| pos - inicio)
                .collect()
        };
        novo.trechos.clear();
        novo.trechos_originais.clear();
        // Âncora por linha do segmento: origem é a tinta do
        // primeiro glifo da linha dele; base é a da linha no
        // parágrafo. Clonar as âncoras do parágrafo inteiro
        // redesenhava o segmento na origem da lista.
        let mut ancoras: Vec<(f64, f64)> = Vec::new();
        for linha_grupo in &linhas_grupo {
            let da_linha: Vec<&GlifoCasado> = grupo
                .iter()
                .filter(|i| linha_de[**i] == *linha_grupo)
                .map(|i| &glifos[*i])
                .collect();
            let origem = da_linha.iter().map(|g| g.area.x).fold(f64::MAX, f64::min);
            let baixo = da_linha
                .iter()
                .map(|g| g.area.baixo())
                .fold(f64::MIN, f64::max);
            let base = bloco
                .ancoras_linhas
                .iter()
                .map(|(_, b)| *b)
                .min_by(|a, b| (a - baixo).abs().total_cmp(&(b - baixo).abs()))
                .filter(|b| (b - baixo).abs() <= tamanho)
                .unwrap_or(baixo);
            ancoras.push((origem, base));
        }
        novo.ancoras_linhas = ancoras;
        novo.deslocamento = (0.0, 0.0);
        novo.largura_extra = 0.0;
        saida.push(novo);
    }
    true
}
