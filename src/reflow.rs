//! Quebra de texto na margem.
//!
//! Regras de produto: Enter só quebra a linha (sem respiro extra),
//! Enter duplo deixa linha em branco, palavra gigante quebra na
//! margem sem vazar, e o bloco cresce empurrando o resto.

use crate::modelo::{Bloco, Familia, Formatacao, Retangulo};

/// Largura aproximada de um caractere, em fração do tamanho da fonte.
/// Valores médios das fontes padrão do PDF (Helvetica/Times/Courier),
/// bons o bastante pra quebrar sem vazar; a margem de segurança abaixo
/// cobre a diferença pro desenho final.
fn fracao_char(c: char, familia: Familia) -> f64 {
    if familia == Familia::Mono {
        return 0.60;
    }
    // CJK, kana, hangul e emoji ocupam largura cheia; combinantes, zero.
    let codigo = c as u32;
    if (0x1100..=0x11ff).contains(&codigo)
        || (0x2e80..=0xa4cf).contains(&codigo)
        || (0xac00..=0xd7a3).contains(&codigo)
        || (0xf900..=0xfaff).contains(&codigo)
        || (0xfe30..=0xfe6f).contains(&codigo)
        || (0xff00..=0xff60).contains(&codigo)
        || codigo >= 0x1f300
    {
        return 1.0;
    }
    if (0x300..=0x36f).contains(&codigo) {
        return 0.0;
    }
    let base = match c {
        ' ' => 0.28,
        'i' | 'l' | 'j' | '|' | '\'' | '.' | ',' | ':' | ';' | '!' => 0.28,
        'f' | 't' | 'r' | '(' | ')' | '[' | ']' | '-' => 0.36,
        'm' | 'w' => 0.86,
        'M' | 'W' => 0.94,
        '—' => 1.0,
        '–' => 0.56,
        'Ç' | 'Ã' | 'Õ' | 'Â' | 'Ê' | 'Ô' | 'À' | 'Á' | 'É' | 'Í' | 'Ó' | 'Ú' => 0.72,
        'A'..='Z' => 0.68,
        '0'..='9' => 0.56,
        _ => 0.52,
    };
    match familia {
        Familia::ComSerifa => base * 0.94,
        _ => base,
    }
}

/// Fonte do sistema do estilo, em cache: é a mesma que a cópia
/// embute e que o editor GTK mostra (Liberation). Medir com ela
/// é o que faz prévia, editor e cópia quebrarem a linha igual —
/// a fração média antiga subestimava e a tela quebrava diferente.
/// Fontes embutidas registradas pra medir (nome original e
/// família de tela): medir caligrafia na genérica quebrava a
/// prévia/editor diferente da folha e alargava a caixa.
static FONTES_MEDIDA: std::sync::Mutex<
    Option<std::collections::HashMap<String, std::sync::Arc<crate::fonte_sistema::FonteSistema>>>,
> = std::sync::Mutex::new(None);

pub fn registrar_fonte_medida(nome: &str, bytes: Vec<u8>) {
    if let Some(fonte) = crate::fonte_sistema::ler_fonte(bytes, nome.to_string(), 0)
        && let Ok(mut guardado) = FONTES_MEDIDA.lock()
    {
        guardado
            .get_or_insert_with(Default::default)
            .insert(nome.to_string(), std::sync::Arc::new(fonte));
    }
}

pub fn fonte_registrada_publica(
    nome: &str,
) -> Option<std::sync::Arc<crate::fonte_sistema::FonteSistema>> {
    fonte_registrada(nome)
}

fn fonte_registrada(nome: &str) -> Option<std::sync::Arc<crate::fonte_sistema::FonteSistema>> {
    FONTES_MEDIDA
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|m| m.get(nome).cloned()))
}

fn fonte_do_estilo(
    formato: &Formatacao,
) -> Option<std::sync::Arc<crate::fonte_sistema::FonteSistema>> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    type Cache = HashMap<
        (u8, Option<String>, bool, bool),
        Option<std::sync::Arc<crate::fonte_sistema::FonteSistema>>,
    >;
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    // Última fonte desta thread: medir palavra a palavra no
    // mesmo formato não clona o nome nem trava o cache global
    // a cada palavra (caminho quente da quebra).
    type UltimaFonte = Option<(
        u8,
        Option<String>,
        bool,
        bool,
        Option<std::sync::Arc<crate::fonte_sistema::FonteSistema>>,
    )>;
    thread_local! {
        static ULTIMA: std::cell::RefCell<UltimaFonte> = const { std::cell::RefCell::new(None) };
    }
    // Fonte embutida registrada manda sobre o cache da
    // thread: medir antes de registrar guardava a genérica
    // e a largura do bloco divergia da prévia (Aula 29
    // quebrava ao sair, com a mesma área).
    if let Some(nome) = formato.nome_fonte.as_deref()
        && let Some(fonte) = fonte_registrada(nome)
    {
        return Some(fonte);
    }
    let da_thread = ULTIMA.with(|ultima| {
        let ultima = ultima.borrow();
        match &*ultima {
            Some((familia, nome, negrito, italico, fonte))
                if *familia == formato.familia as u8
                    && nome.as_deref() == formato.nome_fonte.as_deref()
                    && *negrito == formato.negrito
                    && *italico == formato.italico =>
            {
                Some(fonte.clone())
            }
            _ => None,
        }
    });
    if let Some(fonte) = da_thread {
        return fonte;
    }
    let chave = (
        formato.familia as u8,
        formato.nome_fonte.clone(),
        formato.negrito,
        formato.italico,
    );
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let guardada = cache
        .lock()
        .ok()
        .and_then(|guardado| guardado.get(&chave).cloned());
    if let Some(fonte) = guardada {
        ULTIMA.with(|ultima| {
            *ultima.borrow_mut() =
                Some((chave.0, chave.1.clone(), chave.2, chave.3, fonte.clone()));
        });
        return fonte;
    }
    let fonte = crate::fonte_sistema::localizar_formatacao(
        formato.familia,
        formato.nome_fonte.as_deref(),
        formato.negrito,
        formato.italico,
    )
    .map(std::sync::Arc::new);
    if let Ok(mut guardado) = cache.lock() {
        if guardado.len() > 256 {
            guardado.clear();
        }
        guardado.insert(chave.clone(), fonte.clone());
    }
    ULTIMA.with(|ultima| {
        *ultima.borrow_mut() = Some((chave.0, chave.1, chave.2, chave.3, fonte.clone()));
    });
    fonte
}

/// Largura moldada (texto mundial) em cache por palavra: árabe,
/// CJK e emoji medem com a fonte de reserva real, igual à cópia.
fn largura_moldada_cache(texto: &str, formato: &Formatacao) -> Option<f64> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    type CacheMoldada = Mutex<HashMap<(u8, Option<String>, bool, bool, String), Option<f64>>>;
    static CACHE: OnceLock<CacheMoldada> = OnceLock::new();
    if texto.chars().count() > 512 {
        return None;
    }
    let chave = (
        formato.familia as u8,
        formato.nome_fonte.clone(),
        formato.negrito,
        formato.italico,
        texto.to_string(),
    );
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guardado) = cache.lock()
        && let Some(largura) = guardado.get(&chave)
    {
        return *largura;
    }
    let largura = crate::texto_mundial::largura_moldada(
        texto,
        formato.familia,
        formato.nome_fonte.as_deref(),
        formato.negrito,
        formato.italico,
    );
    if let Ok(mut guardado) = cache.lock() {
        if guardado.len() > 8192 {
            guardado.clear();
        }
        guardado.insert(chave, largura);
    }
    largura
}

/// Largura (fração do tamanho) do caractere na fonte
/// reserva genérica da família, em cache.
/// Fonte de reserva de um estilo: a família candidata do nome
/// original quando o formato a traz (`nome_fonte` do bloco
/// original), senão a genérica da classe. É a mesma família que
/// a cópia embute pra letra nova fora do subset — prévia e cópia
/// têm de medir a letra nova na MESMA fonte pra quebrar igual.
fn reserva_do_estilo(
    formato: &Formatacao,
) -> Option<std::sync::Arc<crate::fonte_sistema::FonteSistema>> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    type Cache = HashMap<
        (u8, Option<String>, bool, bool),
        Option<std::sync::Arc<crate::fonte_sistema::FonteSistema>>,
    >;
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let candidata = formato
        .nome_fonte
        .as_deref()
        .map(crate::fonte_tela::familia_candidata);
    let chave = (
        formato.familia as u8,
        candidata.clone(),
        formato.negrito,
        formato.italico,
    );
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guardado) = cache.lock()
        && let Some(fonte) = guardado.get(&chave)
    {
        return fonte.clone();
    }
    // Candidata resolvida direto, sem passar pelo registro das
    // embutidas: o nome da candidata pode coincidir com nome de
    // registro, e a reserva aqui é fonte do sistema, não a
    // extraída do PDF (que não tem o glifo — é por isso que
    // estamos na reserva).
    let fonte = candidata
        .as_deref()
        .and_then(|nome| {
            crate::fonte_sistema::localizar_formatacao(
                formato.familia,
                Some(nome),
                formato.negrito,
                formato.italico,
            )
        })
        .or_else(|| {
            crate::fonte_sistema::localizar_formatacao(
                formato.familia,
                None,
                formato.negrito,
                formato.italico,
            )
        })
        .map(std::sync::Arc::new);
    if let Ok(mut guardado) = cache.lock() {
        if guardado.len() > 256 {
            guardado.clear();
        }
        guardado.insert(chave, fonte.clone());
    }
    fonte
}

/// Largura de reserva de um caractere fora do estilo medido:
/// família candidata do original quando conhecida, senão a
/// genérica da classe — igual à que a cópia embute.
pub fn largura_reserva(c: char, formato: &Formatacao) -> f64 {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    type Cache = Mutex<HashMap<(u8, Option<String>, bool, bool, char), f64>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let candidata = formato
        .nome_fonte
        .as_deref()
        .map(crate::fonte_tela::familia_candidata);
    let chave = (
        formato.familia as u8,
        candidata,
        formato.negrito,
        formato.italico,
        c,
    );
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guardado) = cache.lock()
        && let Some(largura) = guardado.get(&chave)
    {
        return *largura;
    }
    let largura = reserva_do_estilo(formato)
        .and_then(|fonte| fonte.glifo(c).map(|gid| fonte.largura_glifo(gid)))
        .unwrap_or_else(|| fracao_char(c, formato.familia));
    if let Ok(mut guardado) = cache.lock() {
        if guardado.len() > 4096 {
            guardado.clear();
        }
        guardado.insert(chave, largura);
    }
    largura
}

pub fn largura_texto(texto: &str, formato: &Formatacao) -> f64 {
    // Espaçamento/escala herdados do PDF entram na largura:
    // sem isso a quebra de linha do título com tracking ou
    // condensado media outra largura que a da folha.
    let natural = largura_natural(texto, formato);
    let espacos = texto.matches(' ').count() as f64;
    // Kern/espaçamento de letras mora entre letras da
    // palavra, não depois do espaço nem no fim da linha:
    // contar por caractere media a linha mais estreita
    // que a tinta (caligrafia dos Poemas).
    let pares = texto
        .chars()
        .zip(texto.chars().skip(1))
        .filter(|(a, b)| *a != ' ' && *b != ' ')
        .count() as f64;
    natural * formato.escala_horizontal.clamp(0.1, 4.0)
        + formato.espacamento_letras * pares
        + formato.espacamento_palavras * espacos
}

fn largura_natural(texto: &str, formato: &Formatacao) -> f64 {
    // Caminho real: fonte do estilo cobre tudo -> larguras dela.
    if let Some(fonte) = fonte_do_estilo(formato) {
        // Por caractere: subset embutido não cobre a letra
        // nova digitada, mas cobre o resto — medir a linha
        // inteira na genérica quebrava a prévia diferente
        // do editor (caligrafia estreita medida larga).
        // Só texto majoritariamente fora da fonte (CJK,
        // árabe, emoji) vai pra moldagem mundial.
        let mut soma = 0.0;
        let (mut cobertos, mut total) = (0usize, 0usize);
        for c in texto.chars() {
            if matches!(c, '\n' | '\r' | '\t') {
                soma += fonte.largura(' ');
                continue;
            }
            total += 1;
            if let Some(gid) = fonte.glifo(c) {
                cobertos += 1;
                soma += fonte.largura_glifo(gid);
            } else {
                // Fora do subset: mede na reserva real que a
                // prévia/editor desenham, não na fração média
                // — fração larga quebrava a linha editada na
                // prévia onde o editor mostrava uma só.
                soma += largura_reserva(c, formato);
            }
        }
        // Moldagem mundial só pra texto mundial de verdade
        // (árabe, CJK, emoji): palavra latina fora do subset
        // ("editar" no título Montserrat) caía nela, media
        // mais larga que a reserva desenhada e a prévia
        // quebrava a linha que o editor mostrava inteira.
        let mundial = texto
            .chars()
            .any(|c| (0x590..=0xfff).contains(&(c as u32)) || (c as u32) >= 0x2500);
        if total == 0 || cobertos * 2 >= total || !mundial {
            return soma * formato.tamanho;
        }
        // Não cobre (CJK, árabe, emoji): moldagem mundial real.
        if let Some(fracao) = largura_moldada_cache(texto, formato) {
            return fracao * formato.tamanho;
        }
    }
    // Sem fonte do sistema (ou texto gigante): fração média.
    let peso = if formato.negrito { 1.04 } else { 1.0 };
    texto
        .chars()
        .map(|c| fracao_char(c, formato.familia))
        .sum::<f64>()
        * formato.tamanho
        * peso
}

/// Quebra `texto` em linhas que cabem em `largura` pontos.
/// Preserva as quebras de linha do usuário (Enter) exatamente:
/// uma quebra = próxima linha; duas = linha em branco no meio.
pub fn quebrar(texto: &str, largura: f64, formato: &Formatacao) -> Vec<String> {
    quebrar_medido(texto, largura, formato, &|t| largura_texto(t, formato))
}

/// Uma linha do parágrafo quebrado; `primeira` marca a primeira
/// linha de cada parágrafo (trecho entre Enters), que é onde o
/// recuo da primeira linha se aplica.
#[derive(Clone, Debug, PartialEq)]
pub struct LinhaQuebrada {
    pub texto: String,
    pub primeira: bool,
    /// Índice em caracteres do início da linha no texto todo
    /// (pra mapear trechos de estilo).
    pub inicio: usize,
}

/// Quebra respeitando o recuo da primeira linha do formato: a
/// primeira linha de cada parágrafo tem largura útil menor.
/// Largura de quebra do bloco: linha única (célula/rótulo)
/// nunca quebra nem corta — a caixa acompanha o texto
/// inteiro mesmo se a área detectada veio um fio estreita.
/// Parágrafo de verdade quebra na largura atual (alças).
pub fn largura_bloco(bloco: &Bloco) -> f64 {
    let original = bloco.fonte_original.clone();
    largura_bloco_com(bloco, &|t, f| {
        let mut f = f.clone();
        if f.nome_fonte.is_none() {
            f.nome_fonte = original.clone();
        }
        largura_texto(t, &f)
    })
}

/// Largura de quebra medindo com a fonte de quem desenha:
/// prévia mede na fonte de tela, cópia na fonte que embute.
/// Medir a folga numa e quebrar na outra fazia linha única
/// editada quebrar em 2 só na cópia e empurrar a página.
/// Largura disponível na folha pra linha única expandir,
/// ancorada pelo alinhamento (centro expande pros dois
/// lados, direita ancora à direita). Sem largura da
/// página conhecida, só a largura atual.
pub fn disponivel_linha_unica(bloco: &Bloco) -> f64 {
    let atual = bloco.largura_atual();
    if bloco.largura_pagina <= 0.0 {
        return atual;
    }
    let margem = 24.0;
    let x = bloco.area.x + bloco.deslocamento.0;
    match bloco.formato.alinhamento {
        crate::modelo::Alinhamento::Centro => {
            let centro = x + atual / 2.0;
            2.0 * (centro - margem).min(bloco.largura_pagina - margem - centro)
        }
        crate::modelo::Alinhamento::Direita => x + atual - margem,
        _ => bloco.largura_pagina - margem - x,
    }
    .max(atual)
}

/// Título de uma linha que já ocupa a largura disponível
/// e cresce digitando no fim: a primeira linha fica a
/// original e o acréscimo desce (foto registrada). Segmento
/// curto ("29", "CURRÍCULO") não ancora: expande e refluí
/// igual no editor, na prévia e na cópia — ancorar o
/// curto separava o original do digitado ao sair da
/// edição ("comparacao entre editar e sair, saiu do
/// lugar", fotos registradas). Uma fonte só da verdade:
/// editor, prévia e cópia leem esta mesma decisão.
pub fn ancora_linha_unica(bloco: &Bloco, largura_original: f64) -> bool {
    bloco.quebras_originais.is_empty()
        && bloco.largura_extra == 0.0
        && !bloco.texto_original.contains('\n')
        && linhas_originais_bloco(bloco) <= 1.0
        && bloco.texto.len() > bloco.texto_original.len()
        && bloco.texto.starts_with(&bloco.texto_original)
        && largura_original > disponivel_linha_unica(bloco) * 0.7
}

pub fn largura_bloco_com(bloco: &Bloco, medir: &dyn Fn(&str, &Formatacao) -> f64) -> f64 {
    let atual = bloco.largura_atual();
    // Quem mede recebe o formato real: injetar nome da
    // fonte aqui fazia a cópia medir a folga numa fonte
    // (Helvetica do sistema) e quebrar noutra (original),
    // linha única quebrava em 2 só na cópia.
    // A quebra usa 98% da largura (margem de segurança):
    // folga tem que vencer esses 2%, senão frase longa
    // joga a última palavra pra baixo ao clicar/mover.
    let folga = |conteudo: f64| conteudo / 0.98 + 2.0;
    // Linha única pela conta única de linhas originais
    // (passo real herdado): limiar fixo de altura contava
    // parágrafo de 2 linhas com entrelinha apertada como
    // linha única e o editor desenrolava ele numa só
    // (Montagem, currículo).
    if !bloco.texto.contains('\n')
        && linhas_originais_bloco(bloco) <= 1.0
        && bloco.largura_extra == 0.0
        && !linha_unica_inalterada(bloco)
    {
        // Linha única editada com um fio a mais (verso +
        // pontuação): folga de um tamanho antes de quebrar
        // — editor já tinha essa folga e a prévia quebrava
        // diferente dele. Cresceu além disso, quebra.
        // Small caps: medir no tamanho base superestima
        // e a folga era negada (título Aula 29 quebrava
        // na prévia). Escala dos trechos igual à quebra.
        let conteudo = folga(
            medir(&bloco.texto, &bloco.formato) * escala_trechos_com(bloco, &bloco.formato, medir),
        );
        // Folga conta do texto original medido na mesma
        // fonte da tela, não da área detectada: fonte da
        // tela mais larga que a do PDF (título da ficha:
        // área 257, texto medido 271) comia a folga inteira
        // e a prévia quebrava em 2 o que o editor mostrava
        // em 1. A seleção continua na área original —
        // largura_bloco é só a largura de quebra.
        let conteudo_original = folga(
            medir(&bloco.texto_original, &bloco.formato)
                * escala_trechos_com(bloco, &bloco.formato, medir),
        );
        if conteudo <= conteudo_original.max(atual) + bloco.formato.tamanho * 1.2 {
            return atual.max(conteudo);
        }
        // Cresceu de verdade (título curto + palavras): a
        // caixa expande até caber na folha, ancorada pelo
        // alinhamento, antes de quebrar. Quebrar na caixa
        // estreita original fazia o editor crescer vazio pra
        // baixo, o texto vazar pra direita e, ao sair, a
        // prévia quebrar palavra/letra espaçada empurrando
        // a página (vídeo registrado, Aula 29). Só quebra —
        // e aí empurra sem sobrepor — quando nem na folha
        // cabe em uma linha.
        let disponivel = disponivel_linha_unica(bloco);
        if ancora_linha_unica(bloco, conteudo_original) {
            // Título longo ancorado: largura é a de
            // abertura, o acréscimo quebra pra baixo igual
            // no editor e na prévia — expandir aqui fazia
            // o editor mostrar uma linha e a prévia duas.
            return atual.max(conteudo_original);
        }
        return atual.max(conteudo.min(disponivel.max(atual)));
    }
    if linha_unica_inalterada(bloco) {
        // Linha única inalterada acompanha o conteúdo: clicar/
        // mover não requebra nem corta. Texto editado quebra
        // na largura da área e empurra o resto (parágrafo que
        // cresce não vira linha única gigante fora da folha).
        // Small caps pelos trechos, igual à editada: medir
        // tudo no tamanho base alargava a moldura do título.
        return atual.max(folga(
            medir(&bloco.texto, &bloco.formato) * escala_trechos_com(bloco, &bloco.formato, medir),
        ));
    }
    if bloco.texto.contains('\n')
        && linhas_originais_bloco(bloco) <= 1.0
        && bloco.largura_extra == 0.0
    {
        // Linha única curta que ganhou Enter: a largura de
        // quebra acompanha a linha mais longa, senão cada
        // linha nova quebrava na largura estreita do
        // segmento e o texto virava em pé na prévia/cópia
        // (caso registrado). Teto na folha quando conhecida.
        let mais_longa = bloco
            .texto
            .lines()
            .map(|l| medir(l, &bloco.formato) * escala_trechos_com(bloco, &bloco.formato, medir))
            .fold(0.0f64, f64::max);
        let conteudo = folga(mais_longa);
        let disponivel = if bloco.largura_pagina > 0.0 {
            (bloco.largura_pagina - 24.0 - (bloco.area.x + bloco.deslocamento.0)).max(atual)
        } else {
            conteudo
        };
        return atual.max(conteudo.min(disponivel));
    }
    if bloco.largura_extra == 0.0
        && bloco.texto == bloco.texto_original
        && bloco.formato == bloco.formato_original
    {
        // Parágrafo inalterado (clicar pra editar, arrastar
        // pra mover): as linhas são as do documento, não
        // requebra na fonte da tela. Só digitar ou alça de
        // largura muda a quebra.
        // Texto sem \n: as linhas originais vêm da altura
        // da área. Alarga só o bastante pra quebra na fonte
        // da tela dar o mesmo número de linhas (nunca vira
        // linha única estourando a folha).
        // Linhas reais: Enter manda; sem Enter, estima pelo
        // passo herdado (altura da tinta ≈ (n-1)×passo +
        // 0,9×tamanho). Estimar só por altura/1,25 contava
        // 2 linhas num parágrafo de 3 com entrelinha
        // apertada e alargava a caixa pra caber em 2 —
        // 3 linhas viravam 2 largas na prévia/editor.
        let linhas_originais =
            (linhas_originais_bloco(bloco) as usize).max(bloco.texto.matches('\n').count() + 1);
        if quebrar_paragrafo_medido(&bloco.texto, atual, &bloco.formato, &|t| {
            medir(t, &bloco.formato)
        })
        .len()
            <= linhas_originais
        {
            return atual;
        }
        // Teto curto: alargar 1,6× fazia a caixa estourar a
        // folha (caligrafia medida na genérica). Mas 1,15×
        // não bastava pra caligrafia dos Poemas: bloco de
        // 2 linhas ("Esperamos que...") quebrava em 3 no
        // editor/prévia. Com a largura da folha conhecida,
        // alarga até 1,4× sem passar da folha (ancorado
        // pelo alinhamento); sem folha conhecida, 1,15×.
        let teto = if bloco.largura_pagina > 0.0 {
            let margem = 24.0;
            let x = bloco.area.x + bloco.deslocamento.0;
            let disponivel = match bloco.formato.alinhamento {
                crate::modelo::Alinhamento::Centro => {
                    let centro = x + atual / 2.0;
                    2.0 * (centro - margem).min(bloco.largura_pagina - margem - centro)
                }
                crate::modelo::Alinhamento::Direita => x + atual - margem,
                _ => bloco.largura_pagina - margem - x,
            };
            (atual * 1.4 + 6.0).min(disponivel.max(atual))
        } else {
            atual * 1.15 + 6.0
        };
        let (mut baixa, mut alta) = (atual, teto);
        for _ in 0..40 {
            let meio = (baixa + alta) / 2.0;
            if quebrar_paragrafo_medido(&bloco.texto, meio, &bloco.formato, &|t| {
                medir(t, &bloco.formato)
            })
            .len()
                <= linhas_originais
            {
                alta = meio;
            } else {
                baixa = meio;
            }
        }
        return alta + 2.0;
    }
    // Parágrafo editado quebra na largura da área de
    // verdade: a margem de 2% da quebra requebrava o
    // parágrafo centrado dos Poemas (linha original de
    // 798pt medida em 787 > 98% de 798) em 6 linhas na
    // prévia, contra 5 no editor/original.
    let base = atual / 0.98 + 2.0;
    // Centrado editado ganha o mesmo respiro do editor:
    // sem ele, digitar um X no bloco caligráfico de
    // 2 linhas jogava "casa!X" pra 3ª linha na prévia e
    // na cópia, embora o editor mostrasse 2. A geometria
    // ancora no centro, vizinho não mexe.
    if bloco.formato.alinhamento == crate::modelo::Alinhamento::Centro
        && bloco.largura_pagina > 0.0
        && linhas_originais_bloco(bloco) > 1.0
    {
        let margem = 24.0;
        let x = bloco.area.x + bloco.deslocamento.0;
        let centro = x + atual / 2.0;
        let disponivel = 2.0 * (centro - margem).min(bloco.largura_pagina - margem - centro);
        (base * 1.18).min(disponivel.max(base))
    } else {
        base
    }
}

/// Largura mínima da seleção de mover/esticar: nunca menor
/// que o conteúdo — linha única pede o texto inteiro;
/// parágrafo pede a palavra mais longa (quebrar no meio da
/// palavra espreme/corta). Recuo da primeira linha soma.
/// Linha única como veio do documento (célula/rótulo/frase):
/// sem Enter, altura de uma linha e texto/formato inalterados.
/// Editou, é parágrafo: quebra na área e empurra o resto.
fn linha_unica_inalterada(bloco: &Bloco) -> bool {
    !bloco.texto.contains('\n')
        && linhas_originais_bloco(bloco) <= 1.0
        && bloco.texto == bloco.texto_original
        && bloco.formato == bloco.formato_original
        && bloco.largura_extra == 0.0
}

pub fn largura_minima_bloco(bloco: &Bloco) -> f64 {
    // Linha única com texto/formato originais: o mínimo é o
    // conteúdo inteiro, mesmo se a alça já mexeu na largura
    // (`largura_extra != 0`). Usar `linha_unica_inalterada`
    // aqui fazia o mínimo despencar pra maior palavra no
    // meio do arrasto (a primeira mexida ligava o extra) e
    // estreitar além do texto requebrava o rótulo em duas
    // linhas — inclusive voltando a alça pra onde estava.
    if !bloco.texto.contains('\n')
        && linhas_originais_bloco(bloco) <= 1.0
        && bloco.texto == bloco.texto_original
        && bloco.formato == bloco.formato_original
    {
        return (largura_texto(&bloco.texto, &bloco.formato) + 2.0).max(20.0);
    }
    let maior_palavra = bloco
        .texto
        .split_whitespace()
        .map(|palavra| largura_texto(palavra, &bloco.formato))
        .fold(0.0_f64, f64::max);
    (maior_palavra + bloco.formato.recuo_primeira_linha.max(0.0) + 2.0).max(20.0)
}

/// Fator de largura dos trechos de estilo (small caps:
/// primeira letra 22, resto 15,4): medir o texto inteiro no
/// tamanho base superestima e a prévia/cópia quebrava a
/// linha que no editor cabia (Aula 29). 1,0 sem trechos de
/// tamanho.
pub fn escala_trechos(bloco: &Bloco, formato: &Formatacao) -> f64 {
    escala_trechos_com(bloco, formato, &|t, f| largura_texto(t, f))
}

/// Escala medindo com a fonte de quem desenha: largura de
/// quebra numa fonte e quebra noutra fazia a linha editada
/// quebrar na prévia onde o editor mostrava uma só.
pub fn escala_trechos_com(
    bloco: &Bloco,
    formato: &Formatacao,
    medir: &dyn Fn(&str, &Formatacao) -> f64,
) -> f64 {
    if !bloco.trechos.iter().any(|t| t.tamanho.is_some()) {
        return 1.0;
    }
    let segmentos = crate::modelo::segmentos_linha(&bloco.texto, 0, &bloco.trechos, formato);
    let com_trechos: f64 = segmentos
        .iter()
        .map(|(texto, formato, _, _)| medir(texto, formato))
        .sum();
    let base = medir(&bloco.texto, formato);
    if base > 0.0 {
        (com_trechos / base).clamp(0.3, 2.0)
    } else {
        1.0
    }
}

/// Linhas do bloco respeitando as quebras originais quando
/// o texto ainda é o original (mover) ou só ganhou/perdeu
/// um fio nas pontas (digitar x no fim do verso): redesenha
/// nas mesmas linhas, sem redistribuir palavras. Editou de
/// verdade no meio ou mudou a largura (alça), refluí normal.
/// Trecho que cresceu além da largura requebra dentro da
/// caixa e a caixa estica em altura acompanhando.
pub fn linhas_do_bloco(
    bloco: &Bloco,
    largura: f64,
    formato: &Formatacao,
    medir: &dyn Fn(&str) -> f64,
) -> Vec<LinhaQuebrada> {
    // Quebras originais ancoram a edição pequena: uma letra
    // corrigida no meio de parágrafo encostado na margem
    // desligava a âncora e a requebra inteira (margem de
    // 2% + fonte de tela um fio mais larga) jogava a
    // última palavra pra linha de baixo — "quando o texto
    // está no limite, ao editar bagunça paragrafo" (foto).
    // Reescrita grande requebra normal; edição pequena
    // mantém as linhas e só o trecho que crescer além da
    // caixa de verdade requebra dentro dele.
    let original: Vec<char> = bloco.texto_original.chars().collect();
    let chars: Vec<char> = bloco.texto.chars().collect();
    let mut prefixo = 0usize;
    while prefixo < original.len().min(chars.len()) && original[prefixo] == chars[prefixo] {
        prefixo += 1;
    }
    let mut sufixo = 0usize;
    while sufixo < original.len().min(chars.len()) - prefixo
        && original[original.len() - 1 - sufixo] == chars[chars.len() - 1 - sufixo]
    {
        sufixo += 1;
    }
    let alterado_original = original.len() - prefixo - sufixo;
    let alterado_novo = chars.len() - prefixo - sufixo;
    let edicao_pequena = alterado_original.max(alterado_novo) <= (original.len() / 6).max(24);
    // Só espaço/Enter acrescentado no fim mantém a âncora
    // mesmo passando do limite de edição pequena: o buffer
    // continua com as quebras duras da abertura, e refluir
    // o modelo contava menos linhas que o editor mostra —
    // a caixa não crescia e o texto subia dentro dela ao
    // ir adicionando espaço depois do parágrafo.
    let so_branco_no_fim = prefixo == original.len()
        && chars[prefixo..]
            .iter()
            .all(|c| matches!(c, ' ' | '\t' | '\u{00a0}' | '\n'));
    // Título de uma linha só que cresce digitando no fim
    // (foto registrada): a primeira linha fica exatamente a
    // original e o acréscimo desce pra linha de baixo —
    // refluir derrubava a última palavra inteira pra
    // segunda linha e a primeira mexia/cortava. Só
    // acréscimo no fim ancora; reescrita refluí normal.
    if ancora_linha_unica(bloco, medir(&bloco.texto_original))
        && medir(&bloco.texto) > largura * 0.98
    {
        let acrescimo = &bloco.texto[bloco.texto_original.len()..];
        let (acrescimo, desloc) = match acrescimo.strip_prefix(' ') {
            Some(resto) => (resto, 1),
            None => (acrescimo, 0),
        };
        let mut linhas = vec![LinhaQuebrada {
            texto: bloco.texto_original.clone(),
            primeira: true,
            inicio: 0,
        }];
        if !acrescimo.trim().is_empty() {
            for quebrada in quebrar_paragrafo_medido(acrescimo, largura, formato, medir) {
                linhas.push(LinhaQuebrada {
                    texto: quebrada.texto,
                    primeira: false,
                    inicio: original.len() + desloc + quebrada.inicio,
                });
            }
        } else {
            linhas.push(LinhaQuebrada {
                texto: String::new(),
                primeira: false,
                inicio: original.len(),
            });
        }
        return linhas;
    }
    let aplicavel = !bloco.quebras_originais.is_empty()
        && bloco.largura_extra == 0.0
        && (edicao_pequena || so_branco_no_fim);
    if !aplicavel {
        return quebrar_paragrafo_medido(&bloco.texto, largura, formato, medir);
    }
    let deslocamento = chars.len() as isize - original.len() as isize;
    let mut linhas = Vec::new();
    let mut inicio = 0usize;
    let mut cortes: Vec<usize> = bloco
        .quebras_originais
        .iter()
        .filter_map(|pos| {
            if *pos < prefixo {
                Some(*pos)
            } else if *pos >= original.len() - sufixo {
                usize::try_from(*pos as isize + deslocamento).ok()
            } else {
                // Quebra dentro da região alterada: quem
                // manda é o texto novo, sem âncora velha.
                None
            }
        })
        .filter(|pos| *pos > inicio && *pos < chars.len())
        .collect();
    cortes.sort_unstable();
    cortes.dedup();
    cortes.push(chars.len());
    for corte in cortes {
        // Enter explícito dentro do trecho também quebra.
        let trecho: String = chars[inicio..corte].iter().collect();
        let mut desloc = inicio;
        for parte in trecho.split('\n') {
            // Trecho que cresceu além da caixa de verdade
            // (acrescentar frase no fim da declaração da
            // ficha): requebra dentro da largura, senão a
            // linha vazava pra fora da moldura/alças e a
            // caixa não esticava em altura — editor quebrava
            // pra linha nova fora da borda, prévia/cópia
            // desenhavam a linha longa estourando a margem.
            // Um fio a mais (x no fim do verso) não requebra:
            // mesma folga de 1,2 tamanho do resto da conta.
            // Texto inalterado também não: verso medido na
            // fonte da tela mais largo que a área continua
            // nas linhas do documento (Poemas).
            let cresceu = bloco.texto.chars().count() > bloco.texto_original.chars().count()
                || bloco.formato != bloco.formato_original;
            // Espaço adicionado no fim encostando no limite
            // já desce o cursor no editor: sem requebrar aqui,
            // a altura não crescia e o texto subia dentro da
            // caixa fixa. Pra esse caso o limiar é a largura
            // exata, sem a folga de 1,2 tamanho da palavra.
            let espacos_no_fim = parte.ends_with([' ', '\t', '\u{00a0}'])
                && bloco.texto.chars().count() > bloco.texto_original.chars().count();
            let limiar = if espacos_no_fim {
                largura
            } else {
                largura + formato.tamanho * 1.2
            };
            if cresceu && medir(parte) > limiar && parte.contains(' ') {
                let mut formato_trecho = formato.clone();
                if !linhas.is_empty() {
                    // Recuo é só da primeira linha do bloco,
                    // não da primeira do trecho requebrado.
                    formato_trecho.recuo_primeira_linha = 0.0;
                }
                for quebrada in quebrar_paragrafo_medido(parte, largura, &formato_trecho, medir) {
                    linhas.push(LinhaQuebrada {
                        texto: quebrada.texto,
                        primeira: linhas.is_empty(),
                        inicio: desloc + quebrada.inicio,
                    });
                }
            } else {
                linhas.push(LinhaQuebrada {
                    texto: parte.to_string(),
                    primeira: linhas.is_empty(),
                    inicio: desloc,
                });
            }
            desloc += parte.chars().count() + 1;
        }
        inicio = corte + 1;
    }
    linhas
}

pub fn quebrar_paragrafo(texto: &str, largura: f64, formato: &Formatacao) -> Vec<LinhaQuebrada> {
    quebrar_paragrafo_medido(texto, largura, formato, &|t| largura_texto(t, formato))
}

pub fn quebrar_paragrafo_medido(
    texto: &str,
    largura: f64,
    formato: &Formatacao,
    medir: &dyn Fn(&str) -> f64,
) -> Vec<LinhaQuebrada> {
    quebrar_interno(texto, largura, formato, medir)
}

/// Igual a `quebrar`, mas medindo com a largura real da fonte
/// (original reutilizada ou embutida), quando ela é conhecida.
pub fn quebrar_medido(
    texto: &str,
    largura: f64,
    formato: &Formatacao,
    medir: &dyn Fn(&str) -> f64,
) -> Vec<String> {
    // Sem recuo: a quebra simples é a do parágrafo com recuo zero.
    let mut formato = formato.clone();
    formato.recuo_primeira_linha = 0.0;
    quebrar_interno(texto, largura, &formato, medir)
        .into_iter()
        .map(|l| l.texto)
        .collect()
}

mod quebra;
use quebra::quebrar_interno;

pub fn altura(texto: &str, largura: f64, formato: &Formatacao) -> f64 {
    quebrar_paragrafo(texto, largura, formato).len() as f64 * formato.altura_linha()
}

mod delta;
pub use delta::*;

mod empurra;
pub use empurra::*;
mod abertura;
pub use abertura::*;
