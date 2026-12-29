//! Parte de `deteccao.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

/// Campos e caixinhas de uma página, já em ordem de Tab
/// (coluna esquerda inteira, depois a direita).
pub fn campos_e_caixinhas(
    pagina: usize,
    linhas: &[LinhaTexto],
    largura_pagina: f64,
    formato_padrao: Formatacao,
) -> (Vec<Campo>, Vec<Caixinha>) {
    campos_e_caixinhas_com_padroes(
        pagina,
        linhas,
        largura_pagina,
        formato_padrao,
        &MemoriaPadroes::default(),
    )
}

/// Igual, reaproveitando padrões aprendidos de outros arquivos.
pub fn campos_e_caixinhas_com_padroes(
    pagina: usize,
    linhas: &[LinhaTexto],
    largura_pagina: f64,
    formato_padrao: Formatacao,
    padroes: &MemoriaPadroes,
) -> (Vec<Campo>, Vec<Caixinha>) {
    let colunas = detectar_colunas(linhas, largura_pagina);
    let mut campos = Vec::new();
    let mut caixinhas = Vec::new();
    let mut com_valor_direita: Vec<String> = Vec::new();
    for (indice, linha) in linhas.iter().enumerate() {
        let texto = linha.texto.trim();
        if texto.is_empty() {
            continue;
        }
        let da_linha = caixinhas_na_linha(linha, padroes.conhece(Padrao::CaixinhaApertada));
        if !da_linha.is_empty() {
            for (rotulo, marcada, area, largura_vao, texto_caixa) in da_linha {
                caixinhas.push(Caixinha {
                    pagina,
                    rotulo,
                    area,
                    marcada,
                    texto: texto_caixa.clone(),
                    largura_vao,
                    marcada_original: marcada,
                    texto_original: texto_caixa,
                });
            }
            continue;
        }
        // Questões numeradas pertencem ao texto editável. Dois-pontos
        // dentro do enunciado não criam um campo de preenchimento.
        if eh_item_numerado(texto) {
            continue;
        }
        // "Nome:" / "Endereço:" / "Telefone:" -> campo à direita do rótulo.
        // Cópia preenchida reaberta funde "Nome: Valor" numa
        // linha só: sem isto o campo sumia e o valor virava
        // texto solto (ficha: 6 preenchidos, relia 3 campos).
        let (rotulo, valor_fundido) = match rotulo_valido(texto) {
            Some((rotulo, true)) => (rotulo, None),
            _ => {
                let Some((antes, depois)) = texto.split_once(':') else {
                    continue;
                };
                let valor = depois.trim();
                // Título centrado na folha ("Exame: 13/12/2026"
                // do Gabarito) não é campo preenchido.
                let centrada = (linha.area.x + linha.area.largura / 2.0 - largura_pagina / 2.0)
                    .abs()
                    < largura_pagina * 0.04
                    && linha.area.x > largura_pagina * 0.08;
                if valor.is_empty()
                    || valor.split_whitespace().count() > 4
                    || linha.area.largura > 280.0
                    || texto.starts_with(['-', '•'])
                    || centrada
                {
                    continue;
                }
                match rotulo_valido(&format!("{}:", antes.trim())) {
                    Some((rotulo, true)) if rotulo.split_whitespace().count() <= 2 => {
                        (rotulo, Some(valor.to_string()))
                    }
                    _ => continue,
                }
            }
        };
        // Linha larga de parágrafo terminando em ":" não é rótulo;
        // rótulo curto em formulário denso (linhas coladas) é.
        if rotulo.chars().count() > 40
            || (linha.area.largura > 220.0 && parte_de_paragrafo(linhas, indice))
        {
            continue;
        }
        let minha_coluna = colunas.as_ref().and_then(|c| c.indice_coluna(&linha.area));
        // Próxima linha da mesma coluna: caixinha logo abaixo é
        // título de grupo; parágrafo logo abaixo é título de
        // seção. Nenhum dos dois é campo.
        let proxima = linhas
            .iter()
            .filter(|l| !l.texto.trim().is_empty() && l.area.y > linha.area.y + 2.0)
            .filter(|l| match (&colunas, minha_coluna) {
                (Some(c), Some(minha)) => {
                    c.indice_coluna(&l.area) == Some(minha) || c.indice_coluna(&l.area).is_none()
                }
                _ => true,
            })
            .min_by(|a, b| a.area.y.total_cmp(&b.area.y));
        if let Some(proxima) = proxima {
            let gap = proxima.area.y - linha.area.baixo();
            if gap > -linha.area.altura && gap < 30.0_f64.max(linha.tamanho * 1.5) {
                if eh_caixinha(proxima.texto.trim()).is_some() {
                    continue;
                }
                // Título de seção (currículo/poemas): logo
                // abaixo vem conteúdo — item de lista ou
                // frase — não outro rótulo. Campo de ficha
                // tem outro rótulo ou nada logo abaixo.
                if eh_item_marcador(proxima.texto.trim()) {
                    continue;
                }
                let cara_de_paragrafo = proxima.texto.split_whitespace().count() >= 6
                    && proxima.area.largura > 220.0_f64.max(linha.area.largura * 1.2)
                    && (proxima.area.x - linha.area.x).abs() < 120.0;
                if cara_de_paragrafo {
                    continue;
                }
            }
        }
        // Limite do campo: margem da página, calha (se o rótulo é
        // da esquerda) e qualquer texto na mesma altura à direita
        // (valor já preenchido, rótulo da outra coluna, caixinha
        // de opção na mesma linha).
        let x = if valor_fundido.is_some() {
            // Valor começa depois do "Rótulo: " na mesma
            // linha; estima pela proporção de caracteres.
            let total = texto.chars().count().max(1) as f64;
            let antes = rotulo.chars().count() as f64 + 2.0;
            linha.area.x + linha.area.largura * (antes / total)
        } else {
            linha.area.direita() + 6.0
        };
        let mut limite = largura_pagina - MARGEM_DIREITA;
        if let Some(c) = &colunas
            && let Some(indice) = c.indice_coluna(&linha.area)
            && let Some(limite_coluna) = c.limite_da_coluna(indice)
        {
            limite = limite.min(limite_coluna);
        }
        let mut opcao_na_linha = false;
        let mut valor_direita = false;
        for outra in linhas {
            if outra.area.x < linha.area.direita() + 4.0 {
                continue;
            }
            let centro = outra.area.y + outra.area.altura / 2.0;
            let meu_centro = linha.area.y + linha.area.altura / 2.0;
            if (centro - meu_centro).abs() < linha.area.altura.max(10.0) * 0.75 {
                if eh_caixinha(outra.texto.trim()).is_some() {
                    opcao_na_linha = true;
                    limite = limite.min(outra.area.x - 8.0);
                } else if !outra.texto.trim().ends_with(':') {
                    valor_direita = true;
                } else if outra.texto.trim().ends_with(':') {
                    // Rótulo da outra coluna limita; valor já
                    // preenchido à direita não encolhe o campo
                    // até sumir (ficha relia 3 de 6) — ele volta
                    // como valor do campo na detecção completa.
                    limite = limite.min(outra.area.x - 8.0);
                }
            }
        }
        if opcao_na_linha || limite - x < 36.0 {
            continue;
        }
        if valor_direita && valor_fundido.is_none() {
            com_valor_direita.push(rotulo.clone());
        }
        campos.push(Campo {
            pagina,
            pagina_original: pagina,
            rotulo,
            area: Retangulo::new(x, linha.area.y - 2.0, limite - x, linha.tamanho + 2.0),
            texto: valor_fundido.clone().unwrap_or_default(),
            texto_original: valor_fundido.clone().unwrap_or_default(),
            formato: Formatacao {
                tamanho: linha.tamanho.clamp(6.0, 72.0),
                ..formato_padrao.clone()
            },
            deslocamento: (0.0, 0.0),
            apagado: false,
            valor_no_fluxo: valor_fundido.is_some(),
        });
    }
    // Rótulo com valor já ao lado, sozinho na página e sem
    // outros campos, é texto ("Nome: Fulano" do desenho
    // ambíguo), não campo. Formulário tem vários rótulos.
    if campos.len() < 2 {
        campos.retain(|c| !com_valor_direita.contains(&c.rotulo));
    }
    for campo in &mut campos {
        campo.ajustar_tamanho_ao_campo();
    }
    ordenar_por_coluna(&mut campos, colunas.as_ref(), |c| c.area);
    ordenar_por_coluna(&mut caixinhas, colunas.as_ref(), |c| c.area);
    (campos, caixinhas)
}

/// Linha de item de lista com marcador ("- item", "• item"):
/// cada item é uma unidade com o recuo dele. Juntar os itens
/// num bloco só achatava o recuo pra margem do cabeçalho ao
/// clicar pra editar — e juntava ou não conforme a largura da
/// linha mais longa, então duas listas iguais na mesma página
/// eram reconhecidas de jeitos diferentes.
/// Item numerado de lista ("1. ...", "2) ..."): abre bloco
/// próprio como o marcador — tudo dividido por bloco, item
/// de lista é um bloco, não funde com o item de cima.
/// Ano/medida no começo da linha ("2026. ...", "1.5 kg")
/// não é item: número curto, ponto/parêntese e espaço.
pub(super) fn eh_item_numerado(texto: &str) -> bool {
    let t = texto.trim_start();
    let digitos = t.bytes().take_while(u8::is_ascii_digit).count();
    if digitos == 0 || digitos > 2 {
        return false;
    }
    let resto = &t[digitos..];
    let depois = resto
        .strip_prefix(['.', ')', 'º', 'ª', '°'])
        .unwrap_or(resto);
    depois.len() != resto.len() && depois.starts_with(char::is_whitespace)
}

pub(super) fn eh_item_marcador(texto: &str) -> bool {
    let t = texto.trim_start();
    let mut chars = t.chars();
    match chars.next() {
        Some('-' | '–' | '—' | '•') => {
            matches!(chars.next(), Some(' ' | '\t' | '\u{00a0}'))
        }
        _ => false,
    }
}

/// Alinhamento reconhecido pela geometria das linhas
/// (margens `(x, direita)` de cada uma), igual pra
/// parágrafos iguais em qualquer página:
///
/// - várias linhas: bordas esquerdas alinhadas e direitas
///   alinhadas (menos a última) = justificado, inclusive
///   com 2 linhas; centros alinhados com bordas soltas =
///   centro; direitas alinhadas com esquerdas soltas =
///   direita; resto = esquerda (lista numerada inclusa).
/// - linha única: centro só se o centro dela é o centro da
///   folha (ou do conteúdo, sem largura real) com folga dos
///   dois lados; direita só se encosta na margem direita do
///   conteúdo sendo larga — célula curta da coluna direita
///   de tabela não vira direita. Item de marcador é sempre
///   esquerda: o recuo dele é a posição, não alinhamento.
fn alinhamento_do_bloco(
    margens: &[(f64, f64)],
    conteudo_esq: f64,
    conteudo_dir: f64,
    largura_pagina: f64,
    item_marcador: bool,
) -> crate::modelo::Alinhamento {
    use crate::modelo::Alinhamento;
    // Item de marcador de uma linha só é esquerda (o recuo
    // dele é a posição); com várias linhas encostando nas
    // duas margens ele é justificado como qualquer
    // parágrafo — forçar esquerda fazia o item justificado
    // do currículo abrir/aplicar como esquerda.
    if margens.is_empty() || (item_marcador && margens.len() == 1) {
        return Alinhamento::Esquerda;
    }
    let largura_conteudo = (conteudo_dir - conteudo_esq).max(1.0);
    let espalha = |valores: &mut dyn Iterator<Item = f64>| {
        let (mut min, mut max) = (f64::MAX, f64::MIN);
        for v in valores {
            min = min.min(v);
            max = max.max(v);
        }
        if min == f64::MAX { 0.0 } else { max - min }
    };
    if margens.len() == 1 {
        let (x, direita) = margens[0];
        let largura = direita - x;
        let (centro_ref, largura_ref) = if largura_pagina > 0.0 {
            (largura_pagina / 2.0, largura_pagina)
        } else {
            ((conteudo_esq + conteudo_dir) / 2.0, largura_conteudo)
        };
        let centro = (x + direita) / 2.0;
        if (centro - centro_ref).abs() <= (largura_ref * 0.015).max(5.0)
            && largura < largura_conteudo * 0.92
        {
            return Alinhamento::Centro;
        }
        if conteudo_dir - direita <= 3.0
            && largura >= largura_conteudo * 0.25
            && x - conteudo_esq >= largura_conteudo * 0.25
        {
            return Alinhamento::Direita;
        }
        return Alinhamento::Esquerda;
    }
    let corpo = &margens[..margens.len() - 1];
    let largura_bloco = margens.iter().map(|l| l.1).fold(f64::MIN, f64::max)
        - margens.iter().map(|l| l.0).fold(f64::MAX, f64::min);
    // Justificado: corpo encosta nas duas margens. Com 2
    // linhas o corpo é uma só: ela tem que encostar na
    // margem direita do conteúdo e a última ser mais curta
    // começando na mesma esquerda.
    let justificado = largura_bloco >= largura_conteudo * 0.55
        && if margens.len() == 2 {
            // Primeira linha pode vir com recuo e a última
            // cheia (parágrafo continua na página seguinte):
            // as duas encostam na direita e uma encosta na
            // margem esquerda do conteúdo.
            let menor_esq = margens.iter().map(|l| l.0).fold(f64::MAX, f64::min);
            conteudo_dir - corpo[0].1 <= 3.0 && menor_esq - conteudo_esq <= 6.0
        } else {
            // Maioria encostando basta: uma linha editada
            // (cópia reaberta, X acrescentado) fica mais
            // curta que as outras e derrubava o justificado
            // do parágrafo inteiro pra esquerda. Parágrafo
            // à esquerda não tem 2/3 das linhas terminando
            // no mesmo ponto por acaso.
            let direita_moda = corpo.iter().map(|l| l.1).fold(f64::MIN, f64::max);
            let encostam_dir = corpo.iter().filter(|l| direita_moda - l.1 <= 3.0).count();
            let esquerda_moda = corpo.iter().skip(1).map(|l| l.0).fold(f64::MAX, f64::min);
            let encostam_esq = corpo
                .iter()
                .skip(1)
                .filter(|l| l.0 - esquerda_moda <= 3.0)
                .count();
            encostam_dir * 3 >= corpo.len() * 2
                && encostam_esq * 3 >= corpo.len().saturating_sub(1) * 2
        };
    if justificado {
        return Alinhamento::Justificado;
    }
    let espalha_esq = espalha(&mut margens.iter().map(|l| l.0));
    let espalha_dir = espalha(&mut margens.iter().map(|l| l.1));
    let espalha_centro = espalha(&mut margens.iter().map(|l| (l.0 + l.1) / 2.0));
    // Caligrafia: tinta irregular espalha o centro medido
    // mais que fonte comum (verso dos Poemas saía esquerda
    // num bloco e centro no gêmeo). Centro continua sendo
    // o eixo mais alinhado dos três, com folga proporcional.
    if espalha_centro <= (largura_bloco * 0.03).max(10.0)
        && espalha_esq > espalha_centro * 1.5
        && espalha_dir > espalha_centro * 1.5
    {
        return Alinhamento::Centro;
    }
    // Verso centrado na folha com tinta irregular: centro
    // do bloco perto do centro da folha, respiro dos dois
    // lados e centro mais alinhado que as bordas.
    if largura_pagina > 0.0 {
        let menor_esq = margens.iter().map(|l| l.0).fold(f64::MAX, f64::min);
        let maior_dir = margens.iter().map(|l| l.1).fold(f64::MIN, f64::max);
        let centro_bloco = (menor_esq + maior_dir) / 2.0;
        if (centro_bloco - largura_pagina / 2.0).abs() <= largura_pagina * 0.04
            && menor_esq > largura_pagina * 0.08
            && largura_pagina - maior_dir > largura_pagina * 0.08
            && espalha_centro < espalha_esq
            && espalha_centro < espalha_dir
        {
            return Alinhamento::Centro;
        }
    }
    // Direita de verdade não encosta na margem esquerda do
    // conteúdo; encostando, é justificado/esquerda.
    let menor_esq = margens.iter().map(|l| l.0).fold(f64::MAX, f64::min);
    if espalha_dir <= 3.0 && espalha_esq > 8.0 && menor_esq - conteudo_esq > 8.0 {
        return Alinhamento::Direita;
    }
    Alinhamento::Esquerda
}

/// Agrupa linhas vizinhas em blocos de parágrafo: mesma coluna,
/// espaçamento parecido, tamanho de fonte parecido. Com duas
/// colunas, cada lado agrupa sozinho e os blocos saem em ordem
/// de leitura (esquerda inteira, depois direita).
pub fn blocos(pagina: usize, linhas: &[LinhaTexto]) -> Vec<Bloco> {
    blocos_com_padroes(pagina, linhas, &MemoriaPadroes::default())
}

/// Igual, reaproveitando padrões aprendidos de outros arquivos.
pub fn blocos_com_padroes(
    pagina: usize,
    linhas: &[LinhaTexto],
    padroes: &MemoriaPadroes,
) -> Vec<Bloco> {
    blocos_com_padroes_largura(pagina, linhas, 0.0, padroes)
}

/// Igual, com a largura real da página: o alinhamento de
/// linha única (título centrado) se mede contra o centro da
/// folha, não contra o conteúdo vizinho — sem isso, títulos
/// iguais saíam um Direita e outro Esquerda conforme a
/// página (Aula 29 × Atividade 01/02/03/04).
pub fn blocos_com_padroes_largura(
    pagina: usize,
    linhas: &[LinhaTexto],
    largura_pagina: f64,
    padroes: &MemoriaPadroes,
) -> Vec<Bloco> {
    // Sem largura da página aqui: estima pela direita do conteúdo.
    let largura_estimada = if largura_pagina > 0.0 {
        largura_pagina
    } else {
        linhas
            .iter()
            .map(|l| l.area.direita())
            .fold(0.0f64, f64::max)
            + MARGEM_DIREITA
    };
    let colunas = detectar_colunas(linhas, largura_estimada);
    let uteis: Vec<&LinhaTexto> = linhas
        .iter()
        .filter(|l| !l.texto.trim().is_empty() && eh_caixinha(l.texto.trim()).is_none())
        .collect();
    // Faixas abrangentes (título/parágrafo de largura total)
    // impedem juntar parágrafo de um lado através delas.
    let abrangentes: Vec<Retangulo> = match &colunas {
        Some(c) => uteis
            .iter()
            .map(|l| l.area)
            .filter(|a| c.coluna(a) == Coluna::Abrangente)
            .collect(),
        None => Vec::new(),
    };

    let total_colunas = colunas.as_ref().map(|c| c.inicios.len()).unwrap_or(1);
    let mut resultado: Vec<Bloco> = Vec::new();
    // (x da 1ª linha, menor x, maior direita, nº linhas,
    // margens (x, direita) de cada linha pro justificado)
    // + último vão entre linhas (fronteira de parágrafo).
    type MetaBloco = (f64, f64, f64, usize, Vec<(f64, f64)>, f64);
    let mut metas: Vec<MetaBloco> = Vec::new();
    // Um lado por coluna; o último lado é o dos abrangentes.
    for indice in 0..=total_colunas {
        let mut do_lado: Vec<&LinhaTexto> = uteis
            .iter()
            .copied()
            .filter(|l| match &colunas {
                Some(c) => {
                    c.indice_coluna(&l.area) == Some(indice)
                        || (indice == total_colunas && c.indice_coluna(&l.area).is_none())
                }
                None => indice == 0,
            })
            .collect();
        do_lado.sort_by(|a, b| {
            a.area
                .y
                .total_cmp(&b.area.y)
                .then(a.area.x.total_cmp(&b.area.x))
        });
        // Último bloco aberto deste lado (não o último da lista:
        // é isso que misturava as colunas), com quantas linhas ele
        // já tem (recuo de primeira linha só vale na segunda).
        let mut aberto: Option<(usize, usize)> = None;
        let mut ultima_linha: Option<&LinhaTexto> = None;
        for linha in do_lado {
            let junta = aberto
                .and_then(|(i, n)| {
                    resultado
                        .get(i)
                        .map(|b| (b, n, metas.get(i).map(|m| m.5).unwrap_or(-1.0)))
                })
                .map(|(b, n_linhas, ultimo_gap)| {
                    let gap = linha.area.y - b.area.baixo();
                    let separador_entre = abrangentes
                        .iter()
                        .any(|a| a.y >= b.area.baixo() - 2.0 && a.baixo() <= linha.area.y + 2.0);
                    // Alinhado, ou segunda linha voltando do recuo
                    // da primeira (parágrafo recuado).
                    let alinhado = (linha.area.x - b.area.x).abs() < 24.0
                        || (n_linhas == 1
                            && linha.area.x < b.area.x
                            && b.area.x - linha.area.x <= 48.0
                            && (linha.area.direita() - b.area.direita()).abs() <= 64.0)
                        // Parágrafo centrado (caligrafia dos
                        // Poemas): cada linha nasce num x, o
                        // centro é que alinha. Só com vão de
                        // entrelinha de verdade — título
                        // centrado acima tem vão maior e não
                        // gruda no parágrafo.
                        || (gap < linha.tamanho * 0.35
                            && ((linha.area.x + linha.area.direita()) / 2.0
                                - (b.area.x + b.area.direita()) / 2.0)
                                .abs()
                                < 32.0);
                    // Célula de tabela (linha curta sobre linha
                    // curta) não junta: cada célula é unidade.
                    // Mas parágrafo em coluna estreita (três
                    // colunas) também é "curto" na página e
                    // enche a coluna dele: esse junta.
                    let enche_coluna = colunas
                        .as_ref()
                        .and_then(|c| c.indice_coluna(&linha.area).map(|i| (c, i)))
                        .map(|(c, i)| {
                            let inicio = c.inicios[i];
                            let fim = c
                                .inicios
                                .get(i + 1)
                                .copied()
                                .unwrap_or(largura_estimada - MARGEM_DIREITA);
                            linha.area.largura > (fim - inicio) * 0.6
                        })
                        .unwrap_or(false);
                    let celula = !enche_coluna
                        && linha.area.largura < largura_estimada * 0.35
                        && b.area.largura < largura_estimada * 0.35
                        && ultima_linha
                            .map(|l| l.area.largura < largura_estimada * 0.35)
                            .unwrap_or(false);
                    // Item de lista com marcador nunca gruda no
                    // bloco anterior (cabeçalho ou item de cima):
                    // abre bloco próprio, no recuo dele. A linha
                    // de continuação do item (sem marcador) é
                    // que junta nele.
                    // Tudo dividido por bloco: respiro maior
                    // que a entrelinha já estabelecida do
                    // bloco é parágrafo novo, não continuação
                    // — dois parágrafos próximos fundiam num
                    // só e clicar arrastava o vizinho junto.
                    // Título curto colado em parágrafo largo,
                    // com respiro, também é bloco próprio.
                    let respiro_paragrafo = (n_linhas >= 2
                        && ultimo_gap >= 0.0
                        && gap > ultimo_gap + linha.tamanho * 0.4)
                        || (n_linhas == 1
                            && gap > linha.tamanho * 0.65
                            && ultima_linha.is_some_and(|l| {
                                linha.area.direita() > l.area.direita() + linha.tamanho * 4.0
                            }));
                    !eh_item_marcador(&linha.texto)
                        && !eh_item_numerado(&linha.texto)
                        && !respiro_paragrafo
                        && !celula
                        // Tinta caligráfica sobrepõe a linha
                        // seguinte (ascendente/descendente):
                        // vão negativo de um fio é entrelinha,
                        // não parágrafo novo (Poemas pág. 3
                        // picava cada linha num bloco).
                        && gap >= -linha.tamanho * 0.35
                        // Caixa do trecho é só a tinta (x-height):
                        // entrelinha de 1,5 corpo vira vão de
                        // ~0,75 corpo entre caixas. Título logo
                        // acima do parágrafo tem vão maior que
                        // isso e não pode grudar no bloco.
                        && gap < linha.tamanho * 0.95
                        && alinhado
                        // 0,6 e não 1,5: título 15 + subtítulo
                        // 14 do Gabarito fundiam num bloco só;
                        // linha de parágrafo tem o mesmo corpo.
                        && (linha.tamanho - b.formato.tamanho).abs() < 0.6
                        && !separador_entre
                });
            if junta == Some(true) {
                let (indice, n_linhas) = aberto.unwrap();
                aberto = Some((indice, n_linhas + 1));
                // Quebra de verdade: linha anterior terminou
                // antes da margem (item de lista, linha curta)
                // ou a nova começa item numerado/marcador.
                // Isso é Enter, não espaço — abrir pra editar
                // mantém cada item na sua linha.
                // Curta em relação à largura do próprio bloco,
                // não à margem da página: parágrafo que não
                // enche a folha quebrava cada linha com Enter
                // e a frase vinha picada ao clicar.
                let direita_bloco = metas.get(indice).map(|m| m.2).unwrap_or(0.0);
                let anterior_curta = ultima_linha
                    .map(|l| l.area.direita() < direita_bloco - l.tamanho * 4.0)
                    .unwrap_or(false);
                let novo_item = {
                    let t = linha.texto.trim_start();
                    let numerado = eh_item_numerado(t) || {
                        let digitos = t.bytes().take_while(u8::is_ascii_digit).count();
                        digitos > 0
                            && t[digitos..].starts_with('.')
                            && padroes.conhece(Padrao::ListaNumerada)
                            && t[digitos + 1..]
                                .chars()
                                .next()
                                .is_some_and(char::is_alphabetic)
                    };
                    numerado || t.starts_with(['•', '-', '–'])
                };
                let b = &mut resultado[indice];
                if anterior_curta || novo_item {
                    if !b.texto_original.ends_with('\n') {
                        b.texto_original.push('\n');
                    }
                } else {
                    if !b.texto_original.ends_with(' ') {
                        b.texto_original.push(' ');
                    }
                    // Onde a linha original quebrava: mover/
                    // editar redesenha nas mesmas linhas.
                    let pos = b.texto_original.chars().count() - 1;
                    if !b.quebras_originais.contains(&pos) {
                        b.quebras_originais.push(pos);
                    }
                }
                b.texto_original.push_str(linha.texto.trim());
                b.texto = b.texto_original.clone();
                if linha.area.x < b.area.x {
                    b.area.largura += b.area.x - linha.area.x;
                    b.area.x = linha.area.x;
                }
                b.area.largura = b.area.largura.max(linha.area.direita() - b.area.x);
                b.area.altura = linha.area.baixo() - b.area.y;
                if let Some(meta) = metas.get_mut(indice) {
                    meta.1 = meta.1.min(linha.area.x);
                    meta.2 = meta.2.max(linha.area.direita());
                    meta.3 += 1;
                    meta.4.push((linha.area.x, linha.area.direita()));
                    meta.5 =
                        linha.area.y - ultima_linha.map(|l| l.area.baixo()).unwrap_or(linha.area.y);
                }
            } else {
                let formato = Formatacao {
                    tamanho: linha.tamanho,
                    cor: crate::modelo::Cor::PRETO,
                    ..Formatacao::default()
                };
                resultado.push(Bloco {
                    pagina,
                    pagina_original: pagina,
                    area: linha.area,
                    texto_original: linha.texto.trim().to_string(),
                    texto: linha.texto.trim().to_string(),
                    formato: formato.clone(),
                    formato_original: formato,
                    fonte_original: None,
                    fonte_recurso: None,
                    trechos: Vec::new(),
                    trechos_originais: Vec::new(),
                    deslocamento: (0.0, 0.0),
                    largura_extra: 0.0,
                    ordem_desenho: usize::MAX,
                    largura_pagina: largura_estimada,
                    quebras_originais: Vec::new(),
                    ancoras_linhas: Vec::new(),
                    marcado: false,
                });
                metas.push((
                    linha.area.x,
                    linha.area.x,
                    linha.area.direita(),
                    1,
                    vec![(linha.area.x, linha.area.direita())],
                    -1.0,
                ));
                aberto = Some((resultado.len() - 1, 1));
            }
            ultima_linha = Some(linha);
        }
    }
    // Recuo e alinhamento reais do parágrafo: abrir pra
    // editar não perde nenhum dos dois.
    for (bloco, meta) in resultado.iter_mut().zip(metas.iter()) {
        // Entrelinha real do parágrafo: sem herdar, editar
        // espremia as linhas verticalmente (declaração com
        // entrelinha larga abria apertada) e a prévia/cópia
        // desciam diferente do original. Passo entre topos
        // estimado da altura da tinta das linhas.
        if meta.3 > 1 && bloco.formato.tamanho > 0.0 {
            let passo = (bloco.area.altura - bloco.formato.tamanho * 0.9) / (meta.3 - 1) as f64;
            let espacamento = passo / (bloco.formato.tamanho * 1.25);
            // 3%: com 8% a caligrafia dos Poemas (passo real
            // 0,92) ficava com entrelinha 1 e o bloco de 2
            // linhas era tratado como linha única ao editar.
            if espacamento.is_finite() && (espacamento - 1.0).abs() > 0.03 {
                bloco.formato.espacamento_linhas = espacamento.clamp(0.35, 1.8);
            }
        }
        // Recuo só depois do alinhamento (abaixo): título
        // centrado de 2 linhas tem 1ª linha nascida à
        // direita pelo centro, não por recuo — recuo falso
        // de 65pt jogava a linha ao editar (Gabarito).
        // Alinhamento pela geometria das linhas do bloco,
        // não pela posição absoluta na página: posição
        // fazia parágrafo igual sair um Centro e outro
        // Justificado, título igual um Direita e outro
        // Esquerda, e célula da coluna direita Direita.
        let conteudo_esq = uteis.iter().map(|l| l.area.x).fold(f64::MAX, f64::min);
        let conteudo_dir = uteis
            .iter()
            .map(|l| l.area.direita())
            .fold(f64::MIN, f64::max);
        bloco.formato.alinhamento = alinhamento_do_bloco(
            &meta.4,
            conteudo_esq,
            conteudo_dir,
            largura_pagina,
            eh_item_marcador(&bloco.texto_original),
        );
        if meta.3 > 1
            && meta.0 - meta.1 > 8.0
            && matches!(
                bloco.formato.alinhamento,
                crate::modelo::Alinhamento::Esquerda | crate::modelo::Alinhamento::Justificado
            )
        {
            bloco.formato.recuo_primeira_linha = meta.0 - meta.1;
        }
        bloco.formato_original = bloco.formato.clone();
    }
    // Linha que começa com caixinha ficou fora dos blocos
    // (senão editar arrastava a caixinha junto), mas o rótulo
    // depois dela é texto editável como qualquer outro:
    // "[x] Hidráulica" — clicar em Hidráulica abre editar,
    // clicar na caixinha marca.
    for linha in linhas
        .iter()
        .filter(|l| eh_caixinha(l.texto.trim()).is_some())
    {
        for (rotulo, area) in rotulos_caixinha(linha) {
            let formato = Formatacao {
                tamanho: linha.tamanho,
                cor: crate::modelo::Cor::PRETO,
                ..Formatacao::default()
            };
            resultado.push(Bloco {
                pagina,
                pagina_original: pagina,
                area,
                texto_original: rotulo.clone(),
                texto: rotulo,
                formato: formato.clone(),
                formato_original: formato,
                fonte_original: None,
                fonte_recurso: None,
                trechos: Vec::new(),
                trechos_originais: Vec::new(),
                deslocamento: (0.0, 0.0),
                largura_extra: 0.0,
                ordem_desenho: usize::MAX,
                largura_pagina: largura_estimada,
                quebras_originais: Vec::new(),
                ancoras_linhas: Vec::new(),
                marcado: false,
            });
        }
    }
    ordenar_por_coluna(&mut resultado, colunas.as_ref(), |b| b.area);
    resultado
}

/// Padrões que esta página confirma por repetição: três ou
/// mais "()" apertados, ou três ou mais itens numerados com
/// espaço. Só o tipo do padrão sai daqui — nenhum texto.
pub fn padroes_confirmados(linhas: &[LinhaTexto]) -> Vec<Padrao> {
    let mut apertadas = 0usize;
    let mut numerados = 0usize;
    for linha in linhas {
        let texto = linha.texto.trim();
        apertadas += texto.matches("()").count() + texto.matches("[]").count();
        let digitos: String = texto.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digitos.is_empty()
            && texto[digitos.len()..].starts_with(['.', ')'])
            && texto[digitos.len() + 1..].starts_with([' ', '\t'])
        {
            numerados += 1;
        }
    }
    let mut confirmados = Vec::new();
    if apertadas >= 3 {
        confirmados.push(Padrao::CaixinhaApertada);
    }
    if numerados >= 3 {
        confirmados.push(Padrao::ListaNumerada);
    }
    confirmados
}
