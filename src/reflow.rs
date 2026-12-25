//! Quebra de texto na margem.
//!
//! Regras do Elton: Enter só quebra a linha (sem respiro extra),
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
fn largura_reserva(c: char, formato: &Formatacao) -> f64 {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    type Cache = Mutex<HashMap<(u8, bool, bool, char), f64>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let chave = (formato.familia as u8, formato.negrito, formato.italico, c);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guardado) = cache.lock()
        && let Some(largura) = guardado.get(&chave)
    {
        return *largura;
    }
    let mut generico = formato.clone();
    generico.nome_fonte = None;
    let largura = fonte_do_estilo(&generico)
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
    let caracteres = texto.chars().count() as f64;
    let espacos = texto.matches(' ').count() as f64;
    natural * formato.escala_horizontal.clamp(0.1, 4.0)
        + formato.espacamento_letras * caracteres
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
        // a página (vídeo do Elton, Aula 29). Só quebra —
        // e aí empurra sem sobrepor — quando nem na folha
        // cabe em uma linha.
        let _ = conteudo_original;
        let margem = 24.0;
        let x = bloco.area.x + bloco.deslocamento.0;
        let disponivel = if bloco.largura_pagina > 0.0 {
            match bloco.formato.alinhamento {
                crate::modelo::Alinhamento::Centro => {
                    let centro = x + atual / 2.0;
                    2.0 * (centro - margem).min(bloco.largura_pagina - margem - centro)
                }
                crate::modelo::Alinhamento::Direita => x + atual - margem,
                _ => bloco.largura_pagina - margem - x,
            }
        } else {
            // Sem largura da página conhecida não expande:
            // parágrafo sintético de uma linha com texto
            // longo tem que quebrar e empurrar, não virar
            // linha única gigante fora da folha.
            atual
        };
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
    if linha_unica_inalterada(bloco) {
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

fn quebrar_interno(
    texto: &str,
    largura: f64,
    formato: &Formatacao,
    medir: &dyn Fn(&str) -> f64,
) -> Vec<LinhaQuebrada> {
    // Margem de segurança pra nunca vazar da margem no PDF final.
    // A primeira linha de cada parágrafo perde o recuo da largura.
    let recuo = formato
        .recuo_primeira_linha
        .clamp(0.0, (largura * 0.8).max(0.0));
    let limite_de = |primeira: bool| {
        let util = if primeira { largura - recuo } else { largura };
        // Justificado enche a largura inteira por desenho:
        // margem de segurança aqui requebrava a linha cheia
        // original ao reabrir a cópia (Socorro - virava
        // Socorro / - SPX). Natural cabendo, o esticão só
        // distribui o resto.
        if formato.alinhamento == crate::modelo::Alinhamento::Justificado {
            util.max(formato.tamanho)
        } else {
            (util * 0.98).max(formato.tamanho)
        }
    };
    let largura_espaco = medir(" ");
    let mut linhas = Vec::new();
    // Sem \r (o comum), quebra direto no texto original.
    let normalizado: std::borrow::Cow<'_, str> = if texto.contains('\r') {
        texto.replace("\r\n", "\n").replace('\r', "\n").into()
    } else {
        texto.into()
    };
    let mut desloc_paragrafo = 0usize;
    for paragrafo in normalizado.split('\n') {
        let inicio_paragrafo = desloc_paragrafo;
        desloc_paragrafo += paragrafo.chars().count() + 1;
        if paragrafo.is_empty() {
            linhas.push(LinhaQuebrada {
                texto: String::new(),
                primeira: true,
                inicio: inicio_paragrafo,
            });
            continue;
        }
        let mut primeira = true;
        let mut atual = String::new();
        let mut atual_inicio = inicio_paragrafo;
        let mut largura_atual = 0.0;
        let mut pos_palavra = inicio_paragrafo;
        for palavra in paragrafo.split([' ', '\t', '\u{00a0}']) {
            let inicio_palavra = pos_palavra;
            pos_palavra += palavra.chars().count() + 1;
            if palavra.is_empty() {
                continue;
            }
            // Palavra gigante: corta em pedaços que cabem.
            let mut resto = palavra;
            loop {
                // Palavra gigante: medir o resto inteiro a cada
                // pedaço viraria O(n²). Corta direto.
                if resto.chars().take(4097).count() > 4096 {
                    if !atual.is_empty() {
                        linhas.push(LinhaQuebrada {
                            texto: std::mem::take(&mut atual),
                            primeira,
                            inicio: atual_inicio,
                        });
                        primeira = false;
                        largura_atual = 0.0;
                    }
                    let corte =
                        maior_pedaco_medido(resto, limite_de(primeira), formato.tamanho, medir);
                    let (pedaco, sobra) = resto.split_at(corte);
                    linhas.push(LinhaQuebrada {
                        texto: pedaco.to_string(),
                        primeira,
                        inicio: inicio_palavra,
                    });
                    primeira = false;
                    resto = sobra;
                    if resto.is_empty() {
                        break;
                    }
                    continue;
                }
                let largura_resto = medir(resto);
                let extra = if atual.is_empty() {
                    largura_resto
                } else {
                    largura_espaco + largura_resto
                };
                if largura_atual + extra <= limite_de(primeira) {
                    if atual.is_empty() {
                        atual_inicio = inicio_palavra;
                    } else {
                        atual.push(' ');
                    }
                    atual.push_str(resto);
                    largura_atual += extra;
                    break;
                }
                if !atual.is_empty() {
                    linhas.push(LinhaQuebrada {
                        texto: std::mem::take(&mut atual),
                        primeira,
                        inicio: atual_inicio,
                    });
                    primeira = false;
                    largura_atual = 0.0;
                    continue;
                }
                // Nem sozinha cabe: corta o maior pedaço possível.
                let corte = maior_pedaco_medido(resto, limite_de(primeira), formato.tamanho, medir);
                let (pedaco, sobra) = resto.split_at(corte);
                linhas.push(LinhaQuebrada {
                    texto: pedaco.to_string(),
                    primeira,
                    inicio: inicio_palavra,
                });
                primeira = false;
                resto = sobra;
                if resto.is_empty() {
                    break;
                }
            }
        }
        linhas.push(LinhaQuebrada {
            texto: atual,
            primeira,
            inicio: atual_inicio,
        });
    }
    if linhas.is_empty() {
        linhas.push(LinhaQuebrada {
            texto: String::new(),
            primeira: true,
            inicio: 0,
        });
    }
    linhas
}

fn maior_pedaco_medido(
    palavra: &str,
    limite: f64,
    tamanho: f64,
    medir: &dyn Fn(&str) -> f64,
) -> usize {
    // Busca binária só no começo da palavra: nenhum caractere é
    // mais estreito que ~0,2 do tamanho, então o pedaço que cabe
    // tem teto de caracteres conhecido. Palavra colada enorme não
    // vira O(n²).
    let teto_chars = ((limite / (tamanho.max(1.0) * 0.2)).ceil() as usize + 2).max(1);
    let limites: Vec<usize> = palavra
        .char_indices()
        .take(teto_chars)
        .map(|(i, c)| i + c.len_utf8())
        .collect();
    if limites.is_empty() {
        return 0;
    }
    if limites.len() < teto_chars && medir(palavra) <= limite {
        return palavra.len();
    }
    let (mut baixo, mut alto) = (0usize, limites.len());
    while baixo < alto {
        let meio = (baixo + alto).div_ceil(2);
        if medir(&palavra[..limites[meio - 1]]) <= limite {
            baixo = meio;
        } else {
            alto = meio - 1;
        }
    }
    if baixo == 0 {
        limites[0]
    } else {
        limites[baixo - 1]
    }
}

/// Altura que o texto ocupa quebrado nessa largura.
pub fn altura(texto: &str, largura: f64, formato: &Formatacao) -> f64 {
    quebrar_paragrafo(texto, largura, formato).len() as f64 * formato.altura_linha()
}

mod delta;
pub use delta::*;
