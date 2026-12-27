//! Empurrão condicional do parágrafo reescrito.
//!
//! Decisão do Elton (2026-12-26): “Empurra só quando for
//! seguro”. Substitui o empurrão zero de 2026-12-25 de forma
//! conservadora: terreno seguro é coluna única de blocos de
//! texto empilhados, com respiro claro e nenhum obstáculo no
//! caminho; qualquer incerteza mantém o comportamento
//! anterior (edita no lugar, excesso dentro do bloco,
//! estouro pra página nova). Na dúvida, não empurra.
//!
//! É a conta única de prévia, editor e cópia salva: quem
//! chama passa o estado, o tamanho da página e as áreas de
//! obstáculo original que conhece (imagem/desenho vetorial);
//! a decisão e o delta são os mesmos nos três lugares.

use super::{largura_bloco, linhas_originais_bloco, quebrar_paragrafo};
use crate::modelo::{Bloco, Estado, Retangulo};

/// Faixa de cabeçalho/rodapé que nunca se mexe (pontos).
const FAIXA_BORDA: f64 = 36.0;
/// Respiro mínimo entre blocos empilhados pra ser “claro”.
const RESPIRO_MINIMO: f64 = 2.0;
/// Vão maior que isso entre blocos esconde seção/obstáculo
/// que a detecção não viu: não empurra por cima do vazio.
const VAO_MAXIMO: f64 = 120.0;
/// Desalinhamento horizontal tolerado na mesma coluna
/// (recuo de lista, título curto, parágrafo indentado).
const DESALINHO_MAXIMO: f64 = 96.0;

/// Resultado da classificação: delta aplicado (0 = não
/// empurrou) e, quando não empurrou havendo crescimento ou
/// encolhimento, o motivo curto em português.
/// `sobrepoe_vizinho` é o sinal pra interface avisar: o
/// bloco cresceu, o empurrão foi recusado por segurança e
/// o crescimento alcança conteúdo abaixo — sobreposição
/// silenciosa não pode (Elton, 2026-12-26, Gabarito).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecisaoEmpurra {
    pub delta: f64,
    pub seguro: bool,
    pub motivo: Option<&'static str>,
    pub sobrepoe_vizinho: bool,
}

fn nao(motivo: &'static str) -> DecisaoEmpurra {
    DecisaoEmpurra {
        delta: 0.0,
        seguro: false,
        motivo: Some(motivo),
        sobrepoe_vizinho: false,
    }
}

/// Delta bruto do bloco, sem olhar o terreno: linhas a
/// mais/menos vezes a altura da linha, mais a diferença de
/// espaçamento sobre as linhas originais. Corrigir um
/// caractere mantendo linhas e espaçamento dá zero. Bloco
/// inserido, não editado ou apagado não empurra nem puxa:
/// caixa nova e apagar o parágrafo inteiro não arrastam o
/// vizinho.
fn delta_bruto(bloco: &Bloco, linhas_novas: usize) -> f64 {
    if bloco.eh_inserido() || !bloco.foi_editado() || bloco.texto.trim().is_empty() {
        return 0.0;
    }
    let altura_linha = bloco.formato.altura_linha();
    let altura_original = bloco.formato_original.altura_linha();
    if !altura_linha.is_finite() || altura_linha <= 0.0 || !bloco.area.altura.is_finite() {
        return 0.0;
    }
    let originais = linhas_originais_bloco(bloco);
    // Texto original já quebrava em tantas linhas quanto o
    // editado (linhas fundidas na detecção subestimavam as
    // originais): sem linha a mais de verdade, sem empurrão.
    // Só sem quebra original conhecida: com quebras do
    // motor, as linhas originais são verdade, e requebrar
    // o original na fonte substituta larga (caligrafia dos
    // Poemas) inventava linhas que a folha não tem e
    // zerava o empurrão — o bloco crescia por cima do
    // vizinho mesmo com terreno seguro.
    if bloco.quebras_originais.is_empty()
        && !bloco.texto_original.contains('\n')
        && (altura_linha - altura_original).abs() < 0.01
        && linhas_novas as f64 > originais
    {
        let largura = largura_bloco(bloco);
        let originais_quebradas =
            quebrar_paragrafo(&bloco.texto_original, largura, &bloco.formato_original).len();
        if linhas_novas <= originais_quebradas && originais_quebradas as f64 >= originais + 2.0 {
            return 0.0;
        }
    }
    let delta = (linhas_novas as f64 - originais) * altura_linha
        + originais * (altura_linha - altura_original);
    if delta.is_finite() { delta } else { 0.0 }
}

fn pilha_centrada_vizinho(bloco: &Bloco, vizinho: &Bloco, largura_pagina: f64) -> bool {
    // Centro alinhado manda, mesmo se um item da pilha foi
    // classificado Esquerda pela geometria dele (Poemas:
    // itens da lista centrada saíam Esquerda e quebravam
    // a pilha).
    bloco.formato_original.alinhamento == crate::modelo::Alinhamento::Centro
        && ((vizinho.area.x + vizinho.area.direita()) / 2.0
            - (bloco.area.x + bloco.area.direita()) / 2.0)
            .abs()
            <= largura_pagina * 0.08
}

fn area_valida(area: &Retangulo) -> bool {
    area.x.is_finite()
        && area.y.is_finite()
        && area.largura.is_finite()
        && area.altura.is_finite()
        && area.largura > 0.0
        && area.altura > 0.0
}

/// Número de página sozinho perto do pé da folha.
fn parece_numero_pagina(bloco: &Bloco, altura_pagina: f64) -> bool {
    let texto = bloco.texto_original.trim();
    !texto.is_empty()
        && texto.chars().count() <= 12
        && texto
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '/' | ' '))
        && bloco.area.y > altura_pagina - 110.0
}

/// O crescimento alcança conteúdo abaixo? Pé novo do bloco
/// (pé original + crescimento bruto) entrando mais de 2pt
/// numa área vizinha da mesma página, com sobreposição
/// horizontal de verdade. Crescimento que ainda cabe no
/// respiro, bloco sem vizinho abaixo e vizinho em outra
/// coluna não sobrepõem. Fundo/moldura da folha e área que
/// contém o bloco não são vizinho (mesma regra do
/// obstáculo na decisão).
fn risco_sobreposicao(
    estado: &Estado,
    indice: usize,
    bruto: f64,
    tamanho_pagina: (f64, f64),
    obstaculos: &[Retangulo],
) -> bool {
    if bruto <= 0.5 {
        return false;
    }
    let Some(bloco) = estado.blocos.get(indice) else {
        return false;
    };
    if !area_valida(&bloco.area) {
        return false;
    }
    let (largura_pagina, altura_pagina) = tamanho_pagina;
    let pagina = bloco.pagina_original;
    let pe = bloco.area.baixo();
    let pe_novo = pe + bruto;
    let alcanca = |area: &Retangulo| {
        area.x.is_finite()
            && area.y.is_finite()
            && area.largura.is_finite()
            && area.altura.is_finite()
            && area.baixo() > pe + 2.0
            && area.y < pe_novo - 2.0
            && (bloco.area.direita().min(area.direita()) - bloco.area.x.max(area.x)).max(0.0)
                > 0.1 * bloco.area.largura.min(area.largura.max(0.0))
    };
    estado.blocos.iter().enumerate().any(|(i, outro)| {
        i != indice && outro.pagina_original == pagina && !outro.apagado() && alcanca(&outro.area)
    }) || estado
        .campos
        .iter()
        .any(|c| c.pagina_original == pagina && alcanca(&c.area))
        || estado
            .caixinhas
            .iter()
            .any(|c| c.pagina == pagina && alcanca(&c.area))
        || estado
            .imagens
            .iter()
            .any(|i| i.pagina == pagina && !i.apagada && alcanca(&i.area))
        || estado
            .formas
            .iter()
            .any(|f| f.pagina == pagina && !f.apagada && alcanca(&f.area))
        || obstaculos.iter().any(|area| {
            let fundo = largura_pagina > 0.0
                && altura_pagina > 0.0
                && area.largura >= largura_pagina * 0.9
                && area.altura >= altura_pagina * 0.9;
            let contem_bloco = area.x <= bloco.area.x + 2.0
                && area.y <= bloco.area.y + 2.0
                && area.direita() >= bloco.area.direita() - 2.0
                && area.baixo() >= pe - 2.0;
            !fundo && !contem_bloco && alcanca(area)
        })
}

/// Classifica o terreno e decide o delta. `obstaculos` são
/// áreas originais da mesma página que o estado não guarda
/// como elemento (imagem original, desenho vetorial/tabela):
/// prévia passa as detectadas, cópia passa as dos grupos do
/// fluxo. Obstáculo inteiramente acima do bloco não impede;
/// qualquer outro no caminho impede. A mesma decisão diz
/// se sobrou sobreposição pra interface avisar.
pub fn decidir_empurra(
    estado: &Estado,
    indice: usize,
    linhas_novas: usize,
    tamanho_pagina: (f64, f64),
    obstaculos: &[Retangulo],
) -> DecisaoEmpurra {
    let mut decisao =
        decidir_empurra_interno(estado, indice, linhas_novas, tamanho_pagina, obstaculos);
    if let Some(bloco) = estado.blocos.get(indice) {
        let bruto = delta_bruto(bloco, linhas_novas);
        decisao.sobrepoe_vizinho = (decisao.delta < bruto - 0.5
            && risco_sobreposicao(estado, indice, bruto, tamanho_pagina, obstaculos))
            || risco_horizontal(estado, indice);
    }
    decisao
}

/// Segmento de estilo editado mais largo que a vaga dele
/// expande pra direita (quebrar dentro da vaga jogava a
/// palavra pra linha de baixo, sobre o item seguinte):
/// se a expansão alcança o vizinho da mesma faixa, é
/// sobreposição pra avisar, igual à de baixo. Mesma
/// geometria expandida do editor/prévia/cópia.
fn risco_horizontal(estado: &Estado, indice: usize) -> bool {
    let Some(bloco) = estado.blocos.get(indice) else {
        return false;
    };
    if !bloco.foi_editado() || bloco.eh_inserido() || bloco.texto.trim().is_empty() {
        return false;
    }
    let (geo_x, geo_largura) = super::geometria_bloco(bloco);
    let geo_direita = geo_x + geo_largura;
    if geo_direita <= bloco.area.direita() + bloco.deslocamento.0 + 2.0 {
        return false;
    }
    estado.blocos.iter().enumerate().any(|(i, outro)| {
        i != indice
            && outro.pagina_original == bloco.pagina_original
            && !outro.apagado()
            && outro.area.y < bloco.area.baixo() - 2.0
            && outro.area.baixo() > bloco.area.y + 2.0
            && outro.area.x >= bloco.area.direita() - 2.0
            && outro.area.x < geo_direita - 2.0
    })
}

fn decidir_empurra_interno(
    estado: &Estado,
    indice: usize,
    linhas_novas: usize,
    tamanho_pagina: (f64, f64),
    obstaculos: &[Retangulo],
) -> DecisaoEmpurra {
    let Some(bloco) = estado.blocos.get(indice) else {
        return nao("bloco inexistente");
    };
    let bruto = delta_bruto(bloco, linhas_novas);
    if bruto.abs() <= 0.5 {
        return DecisaoEmpurra {
            delta: 0.0,
            seguro: false,
            motivo: None,
            sobrepoe_vizinho: false,
        };
    }
    let (largura_pagina, altura_pagina) = tamanho_pagina;
    if !largura_pagina.is_finite()
        || !altura_pagina.is_finite()
        || largura_pagina <= 0.0
        || altura_pagina <= 0.0
        || !area_valida(&bloco.area)
    {
        return nao("geometria desconhecida");
    }
    // Parágrafo empurra; linha única que cresceu e virou
    // multilinha também (título do Gabarito real: quebrar
    // pra cima do vizinho sem empurrar era a bagunça).
    // Linha única que continua única estica a caixa dela.
    if (linhas_novas < 2 && linhas_originais_bloco(bloco) < 2.0)
        || (linhas_originais_bloco(bloco) >= 2.0
            && !bloco.texto_original.contains('\n')
            && bloco.quebras_originais.is_empty())
    {
        return nao("não é parágrafo multilinha");
    }
    if bloco.pagina != bloco.pagina_original
        || bloco.deslocamento != (0.0, 0.0)
        || bloco.largura_extra != 0.0
    {
        return nao("bloco movido ou redimensionado");
    }
    if !estado.paginas.is_empty() {
        match estado.paginas.get(bloco.pagina_original) {
            Some(pagina) if pagina.rotacao.rem_euclid(360) == 0 => {}
            _ => return nao("página girada ou fora da ordem"),
        }
    }
    // Cabeçalho, rodapé e número de página nunca se mexem:
    // bloco editado dentro da faixa da borda não empurra.
    if bloco.area.y < FAIXA_BORDA || bloco.area.baixo() > altura_pagina - FAIXA_BORDA {
        return nao("bloco na faixa de cabeçalho/rodapé");
    }
    if bruto.abs() > altura_pagina {
        return nao("crescimento maior que a página");
    }
    if bruto < 0.0 && bruto.abs() > bloco.area.altura + bloco.formato.altura_linha() {
        return nao("encolhimento maior que o bloco");
    }
    let pagina = bloco.pagina_original;
    let topo = bloco.area.y;
    let pe = bloco.area.baixo();

    // Obstáculo original (imagem, tabela, desenho) que não
    // está inteiramente acima do bloco: no caminho.
    // Linha vetorial fina tem altura zero e continua sendo
    // obstáculo: validade aqui é só coordenada finita.
    if obstaculos.iter().any(|area| {
        if !(area.x.is_finite()
            && area.y.is_finite()
            && area.largura.is_finite()
            && area.altura.is_finite()
            && area.baixo() > topo + 2.0)
        {
            return false;
        }
        // Fundo/moldura da folha (desenho decorativo dos
        // Poemas cobre a página inteira, atrás do texto)
        // não é obstáculo: empurrar texto sobre fundo é o
        // uso normal. Obstáculo de verdade está na coluna
        // do bloco, abaixo dele, sem conter o bloco.
        let fundo = area.largura >= largura_pagina * 0.9 && area.altura >= altura_pagina * 0.9;
        let contem_bloco = area.x <= bloco.area.x + 2.0
            && area.y <= topo + 2.0
            && area.direita() >= bloco.area.direita() - 2.0
            && area.baixo() >= pe - 2.0;
        let sobreposicao_x =
            (bloco.area.direita().min(area.direita()) - bloco.area.x.max(area.x)).max(0.0);
        !fundo && !contem_bloco && sobreposicao_x > bloco.area.largura * 0.1
    }) {
        return nao("imagem ou desenho no caminho");
    }
    // Campo/caixinha de preencher que não está inteiramente
    // acima: preencher é camada, não desce com parágrafo.
    if estado
        .campos
        .iter()
        .any(|c| c.pagina_original == pagina && c.area.baixo() > topo + 2.0)
        || estado
            .caixinhas
            .iter()
            .any(|c| c.pagina == pagina && c.area.baixo() > topo + 2.0)
    {
        return nao("campo de preencher no caminho");
    }
    // Imagem/forma do estado que não está inteiramente acima.
    if estado
        .imagens
        .iter()
        .any(|i| i.pagina == pagina && !i.apagada && i.area.baixo() > topo + 2.0)
        || estado
            .formas
            .iter()
            .any(|f| f.pagina == pagina && !f.apagada && f.area.baixo() > topo + 2.0)
    {
        return nao("imagem ou forma no caminho");
    }

    // Outro bloco editado na página: empurrões acumulados
    // são terreno duvidoso nesta rodada.
    if estado.blocos.iter().enumerate().any(|(i, outro)| {
        i != indice && outro.pagina_original == pagina && outro.foi_editado() && !outro.apagado()
    }) {
        return nao("outro bloco editado na página");
    }
    // Bloco ao lado ou sobreposto na faixa do editado:
    // coluna lateral ou detecção ambígua.
    if estado.blocos.iter().enumerate().any(|(i, outro)| {
        i != indice
            && outro.pagina_original == pagina
            && !outro.apagado()
            && outro.area.baixo() > topo + 2.0
            && outro.area.y < pe - 2.0
    }) {
        return nao("bloco ao lado ou sobreposto");
    }

    // Vizinhos abaixo: têm que formar uma pilha só, na
    // mesma coluna, com respiro claro entre eles.
    let mut abaixo: Vec<&Bloco> = estado
        .blocos
        .iter()
        .enumerate()
        .filter(|(i, outro)| {
            *i != indice
                && outro.pagina_original == pagina
                && !outro.apagado()
                && outro.area.y >= pe - 2.0
                // Só considera vizinho abaixo se não for campo/caixinha
                // que o usuário marcou: o parágrafo empurra por cima
                // de campo preenchido é comportamento esperado quando
                // o campo está vazio/marcado acima e não é obstáculo
                // real para o reflow.
                && !(outro.eh_inserido()
                    && estado.campos.iter().any(|c| c.pagina_original == pagina))
        })
        .map(|(_, outro)| outro)
        .collect();
    if abaixo.is_empty() {
        return nao("sem vizinho abaixo pra empurrar");
    }
    abaixo.sort_by(|a, b| a.area.y.total_cmp(&b.area.y));
    let mut pe_anterior = pe;
    for vizinho in abaixo {
        if vizinho.eh_inserido()
            || vizinho.pagina != vizinho.pagina_original
            || vizinho.deslocamento != (0.0, 0.0)
            || vizinho.largura_extra != 0.0
            || !area_valida(&vizinho.area)
        {
            return nao("vizinho inserido, movido ou inválido");
        }
        let respiro = vizinho.area.y - pe_anterior;
        // Tinta caligráfica sobrepõe um fio a linha seguinte
        // e o vão entre seções escala com o corpo da fonte
        // (Poemas, 42pt em folha grande): limites em pt
        // fixo reprovavam pilha centrada sã.
        let respiro_minimo = if pilha_centrada_vizinho(bloco, vizinho, largura_pagina) {
            -bloco.formato_original.tamanho * 0.35
        } else {
            RESPIRO_MINIMO
        };
        let vao_maximo = VAO_MAXIMO.max(bloco.formato_original.tamanho * 2.0);
        if !(respiro_minimo..=vao_maximo).contains(&respiro) {
            return nao("sem respiro claro entre blocos");
        }
        // Mesma coluna: sobreposição horizontal de verdade
        // e sem atravessar as duas margens do bloco editado
        // (abrangente é título de seção/tabela, não pilha).
        let sobreposicao = (bloco.area.direita().min(vizinho.area.direita())
            - bloco.area.x.max(vizinho.area.x))
        .max(0.0);
        // Pilha centrada (caligrafia dos Poemas): a coluna
        // é o centro, não a borda esquerda — título curto
        // centrado nasce centenas de pontos à direita da
        // margem do parágrafo e continua na mesma pilha.
        let pilha_centrada = pilha_centrada_vizinho(bloco, vizinho, largura_pagina);
        if sobreposicao < 0.5 * bloco.area.largura.min(vizinho.area.largura)
            || (!pilha_centrada
                && ((vizinho.area.x - bloco.area.x).abs() > DESALINHO_MAXIMO
                    || (vizinho.area.x < bloco.area.x - DESALINHO_MAXIMO
                        && vizinho.area.direita() > bloco.area.direita() + DESALINHO_MAXIMO)))
        {
            return nao("vizinho fora da coluna");
        }
        // Rodapé, número de página e nota de rodapé não
        // descem junto.
        if vizinho.area.baixo() > altura_pagina - FAIXA_BORDA
            || parece_numero_pagina(vizinho, altura_pagina)
            || (vizinho.formato_original.tamanho < bloco.formato_original.tamanho * 0.82
                && vizinho.area.y > altura_pagina * 0.7)
        {
            return nao("rodapé ou nota no caminho");
        }
        pe_anterior = vizinho.area.baixo();
    }

    DecisaoEmpurra {
        delta: bruto,
        seguro: true,
        motivo: None,
        sobrepoe_vizinho: false,
    }
}

/// Atalho da conta única: só o delta aplicado.
pub fn delta_empurra(
    estado: &Estado,
    indice: usize,
    linhas_novas: usize,
    tamanho_pagina: (f64, f64),
    obstaculos: &[Retangulo],
) -> f64 {
    decidir_empurra(estado, indice, linhas_novas, tamanho_pagina, obstaculos).delta
}
