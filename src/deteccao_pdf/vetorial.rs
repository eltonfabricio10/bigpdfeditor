//! Parte de `deteccao_pdf.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::conteudo::{self, Tipo};
use crate::deteccao::{self, Colunas};
use crate::modelo::{Caixinha, Campo, Formatacao, LinhaTexto, Retangulo};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::path::Path;

pub(super) fn underscores(
    pagina: usize,
    linhas: &[LinhaTexto],
    largura_pagina: f64,
    colunas: Option<&Colunas>,
    formato_padrao: Formatacao,
    campos: &mut Vec<Campo>,
) {
    let paragrafo = deteccao::partes_de_paragrafo(linhas);
    for linha in linhas {
        let caracteres: Vec<char> = linha.texto.chars().collect();
        if caracteres.is_empty() {
            continue;
        }
        let largura_char = linha.area.largura / caracteres.len() as f64;
        // "Data: __/__/____": grupos curtos da mesma linha usam
        // o rótulo base, antes do primeiro grupo.
        let mut rotulo_base: Option<String> = None;
        let mut i = 0;
        while i < caracteres.len() {
            if caracteres[i] != '_' {
                i += 1;
                continue;
            }
            let inicio = i;
            while i < caracteres.len() && caracteres[i] == '_' {
                i += 1;
            }
            let prefixo_bruto: String = caracteres[..inicio].iter().collect();
            let minimo = if prefixo_bruto.trim_end().ends_with(':') || rotulo_base.is_some() {
                2
            } else {
                3
            };
            if i - inicio < minimo {
                continue;
            }
            // Largura medida de verdade (underscore é mais
            // largo que a média da linha): campo cobre o vão
            // inteiro, calibrado pela largura real da linha.
            let formato_medida = Formatacao {
                tamanho: linha.tamanho,
                ..Formatacao::default()
            };
            let medida_total = crate::reflow::largura_texto(linha.texto.trim(), &formato_medida);
            let escala = if medida_total > 0.0 {
                (linha.area.largura / medida_total).clamp(0.5, 2.0)
            } else {
                1.0
            };
            let antes: String = caracteres[..inicio].iter().collect();
            let ate_fim: String = caracteres[..i].iter().collect();
            let x0 = linha.area.x
                + crate::reflow::largura_texto(antes.trim_start(), &formato_medida) * escala;
            let x1 = linha.area.x
                + crate::reflow::largura_texto(ate_fim.trim_start(), &formato_medida) * escala;
            let area = Retangulo::new(
                x0,
                linha.area.y - 2.0,
                (x1 - x0).max((i - inicio) as f64 * largura_char),
                linha.tamanho + 2.0,
            );
            if area.largura < if minimo == 2 { 12.0 } else { 24.0 } {
                continue;
            }
            // Rótulo na própria linha ("Nome: ____") é o sinal
            // forte. Sem ele, só com rótulo vizinho (acima/abaixo)
            // — separador de underscores sozinho não vira campo.
            let prefixo: String = caracteres[..inicio].iter().collect();
            let prefixo = prefixo.trim();
            let rotulo_inline = deteccao::rotulo_valido(prefixo)
                .filter(|_| prefixo.chars().count() <= 48)
                .map(|(rotulo, _)| rotulo);
            let tem_sufixo = caracteres[i..].iter().any(|c| c.is_alphabetic());
            let rotulo = match rotulo_inline {
                _ if rotulo_base.is_some() => rotulo_base.clone(),
                Some(rotulo) => {
                    rotulo_base = Some(rotulo.clone());
                    Some(rotulo)
                }
                None if prefixo.chars().any(|c| c.is_alphabetic()) && area.largura >= 40.0 => {
                    // Frase com lacuna ("Declaro que ____"): o
                    // campo existe, o rótulo é que não dá pra ler.
                    Some("Campo".to_string())
                }
                None if tem_sufixo && area.largura >= 40.0 => Some("Campo".to_string()),
                None => {
                    if area.largura > largura_pagina * 0.75 {
                        None
                    } else {
                        rotulo_vizinho(linhas, &paragrafo, &area, area.y, true, colunas)
                            .map(|r| r.texto)
                    }
                }
            };
            if let Some(rotulo) = rotulo {
                campos.push(Campo {
                    pagina,
                    pagina_original: pagina,
                    rotulo,
                    area,
                    texto: String::new(),
                    texto_original: String::new(),
                    formato: formato_padrao.clone(),
                    deslocamento: (0.0, 0.0),
                    apagado: false,
                    valor_no_fluxo: false,
                });
            }
        }
    }
}

/// Traço do grupo: espessura (`w`), tracejado (`d`) e se a
/// pintura é só preenchimento (quadradinho cheio é marcador,
/// não caixinha).
pub(super) fn traco(grupo: &conteudo::Grupo) -> (f64, bool, bool) {
    let mut espessura = 1.0;
    let mut tracejado = false;
    let mut preenche = false;
    let mut contorna = false;
    for op in &grupo.ops {
        match op.operator.as_str() {
            "w" => {
                if let Some(v) = op.operands.first() {
                    espessura = conteudo::numero(v);
                }
            }
            "d" => {
                tracejado = matches!(
                    op.operands.first(),
                    Some(Object::Array(itens)) if !itens.is_empty()
                );
            }
            "f" | "F" | "f*" | "sh" => preenche = true,
            "S" | "s" => contorna = true,
            "B" | "B*" | "b" | "b*" => {
                preenche = true;
                contorna = true;
            }
            _ => {}
        }
    }
    (espessura, tracejado, preenche && !contorna)
}

pub(super) fn texto_dentro(linhas: &[LinhaTexto], area: &Retangulo) -> bool {
    linhas.iter().any(|l| {
        !l.texto.trim().is_empty()
            && area.contem(
                l.area.x + l.area.largura / 2.0,
                l.area.y + l.area.altura / 2.0,
            )
    })
}

/// Retângulos fechados candidatos a célula: os de cada grupo e
/// os da grade (tabela desenhada num caminho só, com horizontais
/// e verticais se cruzando). Retângulo que contém outro sai —
/// vale a célula de dentro, não a moldura da tabela.
pub(super) fn retangulos_fechados(grupos: &[conteudo::Grupo]) -> Vec<Retangulo> {
    let mut retangulos: Vec<Retangulo> = grupos
        .iter()
        .filter(|g| g.tipo == Tipo::Caminho && g.segmentos.len() >= 4)
        .filter_map(|g| g.area)
        .filter(|a| a.largura >= 30.0 && a.altura >= 12.0)
        .collect();

    let segmentos: Vec<conteudo::Segmento> = grupos
        .iter()
        .filter(|g| g.tipo == Tipo::Caminho)
        .flat_map(|g| g.segmentos.iter().copied())
        .collect();
    let horizontais: Vec<_> = segmentos
        .iter()
        .filter(|s| (s.y2 - s.y1).abs() <= 2.0 && (s.x2 - s.x1).abs() >= 30.0)
        .collect();
    let verticais: Vec<_> = segmentos
        .iter()
        .filter(|s| (s.x2 - s.x1).abs() <= 2.0 && (s.y2 - s.y1).abs() >= 12.0)
        .collect();
    let mut xs: Vec<f64> = verticais.iter().map(|s| s.x1).collect();
    let mut ys: Vec<f64> = horizontais.iter().map(|s| s.y1).collect();
    let dedup = |valores: &mut Vec<f64>| {
        valores.sort_by(|a, b| a.total_cmp(b));
        valores.dedup_by(|a, b| (*a - *b).abs() <= 3.0);
    };
    dedup(&mut xs);
    dedup(&mut ys);
    // Desenho denso demais não é grade de tabela; não gastar tempo.
    // Coberturas pré-agrupadas por coordenada pra não varrer
    // todos os segmentos a cada retângulo candidato.
    if xs.len() <= 40 && ys.len() <= 40 {
        let cobertura_h: Vec<Vec<(f64, f64)>> = ys
            .iter()
            .map(|y| {
                horizontais
                    .iter()
                    .filter(|s| (s.y1 - y).abs() <= 3.0)
                    .map(|s| (s.x1.min(s.x2), s.x1.max(s.x2)))
                    .collect()
            })
            .collect();
        let cobertura_v: Vec<Vec<(f64, f64)>> = xs
            .iter()
            .map(|x| {
                verticais
                    .iter()
                    .filter(|s| (s.x1 - x).abs() <= 3.0)
                    .map(|s| (s.y1.min(s.y2), s.y1.max(s.y2)))
                    .collect()
            })
            .collect();
        let cobre = |cobertura: &[(f64, f64)], inicio: f64, fim: f64| {
            cobertura
                .iter()
                .any(|(a, b)| *a <= inicio + 3.0 && *b >= fim - 3.0)
        };
        for i in 0..xs.len() {
            for i2 in i + 1..xs.len() {
                let (x1, x2) = (xs[i], xs[i2]);
                if x2 - x1 < 30.0 {
                    continue;
                }
                for j in 0..ys.len() {
                    if !cobre(&cobertura_h[j], x1, x2) {
                        continue;
                    }
                    for j2 in j + 1..ys.len() {
                        let (y1, y2) = (ys[j], ys[j2]);
                        if y2 - y1 < 12.0 {
                            continue;
                        }
                        if cobre(&cobertura_h[j2], x1, x2)
                            && cobre(&cobertura_v[i], y1, y2)
                            && cobre(&cobertura_v[i2], y1, y2)
                        {
                            retangulos.push(Retangulo::new(x1, y1, x2 - x1, y2 - y1));
                        }
                    }
                }
            }
        }
    }
    // Deduplica iguais e tira moldura que contém outra célula.
    retangulos.sort_by(|a, b| {
        (a.largura * a.altura)
            .total_cmp(&(b.largura * b.altura))
            .then(a.y.total_cmp(&b.y))
            .then(a.x.total_cmp(&b.x))
    });
    let mut resultado: Vec<Retangulo> = Vec::new();
    for retangulo in retangulos {
        let duplicado = resultado.iter().any(|r: &Retangulo| {
            (r.x - retangulo.x).abs() <= 3.0
                && (r.y - retangulo.y).abs() <= 3.0
                && (r.largura - retangulo.largura).abs() <= 3.0
                && (r.altura - retangulo.altura).abs() <= 3.0
        });
        if !duplicado {
            resultado.push(retangulo);
        }
    }
    resultado
        .iter()
        .copied()
        .filter(|a| {
            !resultado.iter().any(|b| {
                b.x >= a.x - 2.0
                    && b.y >= a.y - 2.0
                    && b.direita() <= a.direita() + 2.0
                    && b.baixo() <= a.baixo() + 2.0
                    && b.largura * b.altura < a.largura * a.altura * 0.8
            })
        })
        .collect()
}

/// Rótulo de caixinha pode ser frase curta ("Aceito os termos e
/// condições do serviço"), mais longa que rótulo de campo.
pub(super) fn rotulo_caixinha(texto: &str) -> Option<String> {
    let texto = texto.trim().trim_end_matches(':').trim();
    if texto.is_empty()
        || texto.chars().count() > 80
        || texto.split_whitespace().count() > 12
        || !texto.chars().any(|c| c.is_alphabetic())
        || texto.contains("___")
    {
        return None;
    }
    Some(texto.to_string())
}

/// Rótulo de campo de observações nos idiomas principais:
/// acima de linha de largura total, é sinal forte mesmo sem ":".
pub(super) fn rotulo_observacoes(texto: &str) -> bool {
    let t = texto.trim().to_lowercase();
    [
        "observações",
        "observacao",
        "observação",
        "observations",
        "observation",
        "notes",
        "note",
        "observaciones",
        "remarques",
        "anmerkungen",
        "bemerkungen",
        "osservazioni",
        "opmerkingen",
        "примечания",
        "备注",
        "備考",
        "ملاحظات",
        "הערות",
        "comentários",
        "comentarios",
        "comments",
        "commentaires",
        "kommentare",
        "commenti",
        "opmerkingen",
        "комментарии",
        "意见",
        "コメント",
    ]
    .contains(&t.as_str())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn vetorial(
    pagina: usize,
    grupos: &[conteudo::Grupo],
    linhas: &[LinhaTexto],
    largura_pagina: f64,
    colunas: Option<&Colunas>,
    formato_padrao: Formatacao,
    campos: &mut Vec<Campo>,
    caixinhas: &mut Vec<Caixinha>,
) {
    let paragrafo = deteccao::partes_de_paragrafo(linhas);
    let segmentos: Vec<conteudo::Segmento> = grupos
        .iter()
        .filter(|g| g.tipo == Tipo::Caminho)
        .flat_map(|g| g.segmentos.iter().copied())
        .collect();
    let verticais: Vec<_> = segmentos
        .iter()
        .filter(|s| (s.x2 - s.x1).abs() <= 2.0 && (s.y2 - s.y1).abs() >= 10.0)
        .collect();
    // Segmento que é borda de célula (vertical nas duas pontas)
    // não é linha de preenchimento — era assim que tabela
    // preenchida ganhava campo falso na borda de baixo.
    let eh_borda = |x1: f64, x2: f64, y: f64| {
        let tem_vertical = |x: f64| {
            verticais.iter().any(|s| {
                (s.x1 - x).abs() <= 3.0
                    && s.y1.min(s.y2) <= y + 3.0
                    && s.y1.max(s.y2) >= y - 3.0
                    && (s.y2 - s.y1).abs() >= 12.0
            })
        };
        tem_vertical(x1) && tem_vertical(x2)
    };

    for grupo in grupos.iter().filter(|g| g.tipo == Tipo::Caminho) {
        let Some(area_grupo) = grupo.area else {
            continue;
        };
        let (espessura, tracejado, so_preenche) = traco(grupo);

        // Linha de preenchimento: segmento horizontal longo e fino.
        for segmento in &grupo.segmentos {
            let largura = (segmento.x2 - segmento.x1).abs();
            let altura_seg = (segmento.y2 - segmento.y1).abs();
            if largura < 50.0 || altura_seg > 2.0 {
                continue;
            }
            let x = segmento.x1.min(segmento.x2);
            let y = segmento.y1;
            if eh_borda(x, x + largura, y) {
                continue;
            }
            // Retângulo fininho preenchido: a espessura é a altura.
            let espessura_efetiva = if grupo.segmentos.len() >= 4 && area_grupo.altura <= 6.0 {
                espessura.max(area_grupo.altura)
            } else {
                espessura
            };
            if espessura_efetiva > 3.5 {
                continue;
            }
            let area_campo = Retangulo::new(x, y - 18.0, largura, 18.0);
            let Some(rotulo) = rotulo_vizinho(linhas, &paragrafo, &area_campo, y, true, colunas)
            else {
                continue;
            };
            // Rótulo forte: ":" à esquerda na mesma altura, ou
            // "Observações:" (e afins) acima com espaço de
            // escrita entre rótulo e linha. É o que separa campo
            // de observações de separador de seção.
            let observacoes_acima = rotulo.acima
                && rotulo.gap >= 14.0
                && (rotulo.dois_pontos || rotulo_observacoes(&rotulo.texto));
            let rotulo_forte = rotulo.esquerda_com_dois_pontos || observacoes_acima;
            // Separador de seção / linha de largura da página:
            // só escapa com rótulo forte.
            let largura_total = largura > largura_pagina * 0.78 && x < largura_pagina * 0.18;
            if largura_total && !rotulo_forte {
                continue;
            }
            // Tracejado é separador ou linha-guia, salvo campo
            // declarado com rótulo forte. Grossa idem: traço de
            // formulário pode vir grosso, separador também — quem
            // decide é o rótulo.
            if tracejado && !rotulo_forte {
                continue;
            }
            if espessura_efetiva > 2.2 && !rotulo.esquerda_com_dois_pontos {
                continue;
            }
            // Eixo de gráfico: vertical cruzando a ponta da linha
            // pra cima E pra baixo (borda de célula só vai pra um
            // lado). Sem rótulo com ":" à esquerda, não é campo.
            let eixo = [x, x + largura].iter().any(|ponta| {
                verticais.iter().any(|v| {
                    (v.x1 - ponta).abs() <= 3.0
                        && v.y1.min(v.y2) <= y - 20.0
                        && v.y1.max(v.y2) >= y + 20.0
                })
            });
            if eixo && !rotulo.esquerda_com_dois_pontos {
                continue;
            }
            // Sublinhado de título: linha colada sob um texto,
            // do tamanho dele. Campo com rótulo acima é bem mais
            // largo que o rótulo ou fica mais longe dele.
            // Inclui a linha do próprio rótulo: título sublinhado
            // tem o título como "rótulo acima" da linha.
            let sublinhado = linhas.iter().any(|l| {
                (2.0..=10.0).contains(&(y - l.area.baixo()))
                    && (l.area.x - x).abs() <= 8.0
                    && largura <= l.area.largura + 28.0
            });
            if sublinhado && !rotulo.esquerda_com_dois_pontos {
                continue;
            }
            // Regra colada sob título sem ":" é separador de
            // seção, mesmo curta: campo com rótulo acima precisa
            // de espaço de escrita entre rótulo e linha.
            // "Observações" colado idem: sem espaço, não escreve.
            if rotulo.acima && rotulo.gap <= 14.0 && !rotulo.dois_pontos {
                continue;
            }
            // Linha dupla decorativa (outra paralela colada, mesmo
            // trecho) sem ":" não é campo.
            let dupla = segmentos.iter().any(|s| {
                (s.y2 - s.y1).abs() <= 2.0
                    && (s.y1 - y).abs() > 1.0
                    && (s.y1 - y).abs() <= 6.0
                    && s.x1.min(s.x2) <= x + largura * 0.2
                    && s.x1.max(s.x2) >= x + largura * 0.8
            });
            if dupla && !rotulo.esquerda_com_dois_pontos {
                continue;
            }
            // Já tem texto escrito sobre a linha: preenchida.
            let preenchida = linhas.iter().enumerate().any(|(i, l)| {
                i != rotulo.linha
                    && !l.texto.trim().is_empty()
                    && area_campo.contem(
                        l.area.x + l.area.largura / 2.0,
                        l.area.y + l.area.altura / 2.0,
                    )
            });
            if preenchida {
                continue;
            }
            // Pontos: rótulo + geometria típica de campo.
            let mut pontos = rotulo.pontos;
            if (80.0..=largura_pagina * 0.72).contains(&largura) {
                pontos += 10;
            }
            if rotulo_forte {
                pontos += 10;
            }
            if espessura_efetiva <= 1.2 {
                pontos += 5;
            }
            if pontos < 55 {
                continue;
            }
            campos.push(Campo {
                pagina,
                pagina_original: pagina,
                rotulo: rotulo.texto,
                area: area_campo,
                texto: String::new(),
                texto_original: String::new(),
                formato: formato_padrao.clone(),
                deslocamento: (0.0, 0.0),
                apagado: false,
                valor_no_fluxo: false,
            });
        }

        // Caixinha desenhada: quadradinho fechado, contornado,
        // com rótulo curto colado (à direita ou à esquerda).
        // Quadrado cheio é marcador; sem rótulo, não inventa.
        if (7.0..=20.0).contains(&area_grupo.largura)
            && (7.0..=20.0).contains(&area_grupo.altura)
            && (area_grupo.largura - area_grupo.altura).abs() < 5.0
            && grupo.segmentos.len() >= 4
            && !so_preenche
        {
            let rotulo = linhas
                .iter()
                .filter(|l| {
                    let centro = l.area.y + l.area.altura / 2.0;
                    let meu_centro = area_grupo.y + area_grupo.altura / 2.0;
                    (centro - meu_centro).abs() <= 10.0
                        && mesma_coluna(colunas, &l.area, &area_grupo)
                        && rotulo_caixinha(&l.texto).is_some()
                        && ((l.area.x >= area_grupo.direita() - 2.0
                            && l.area.x - area_grupo.direita() <= 28.0)
                            || (l.area.direita() <= area_grupo.x + 2.0
                                && area_grupo.x - l.area.direita() <= 28.0))
                })
                .min_by(|a, b| {
                    let dist = |l: &LinhaTexto| {
                        if l.area.x >= area_grupo.direita() - 2.0 {
                            l.area.x - area_grupo.direita()
                        } else {
                            area_grupo.x - l.area.direita() + 100.0
                        }
                    };
                    dist(a).total_cmp(&dist(b))
                })
                .and_then(|l| rotulo_caixinha(&l.texto));
            if let Some(rotulo) = rotulo {
                caixinhas.push(Caixinha {
                    pagina,
                    rotulo,
                    area: area_grupo,
                    marcada: false,
                    texto: String::new(),
                    largura_vao: 0.0,
                    marcada_original: false,
                    texto_original: String::new(),
                });
            }
        }
    }

    // Célula de tabela: retângulo fechado vazio com rótulo
    // vizinho confiante. Célula preenchida nunca é campo; célula
    // vazia só com cabeçalho acima e irmãs preenchidas na coluna
    // é tabela de dados com buraco, não formulário.
    let celulas = retangulos_fechados(grupos);
    for celula in &celulas {
        if celula.largura < 36.0
            || celula.largura > largura_pagina * 0.78
            || !(14.0..=64.0).contains(&celula.altura)
        {
            continue;
        }
        if texto_dentro(linhas, celula) {
            continue;
        }
        if campos.iter().any(|c| sobrepoe(&c.area, celula)) {
            continue;
        }
        let Some(rotulo) = rotulo_vizinho(linhas, &paragrafo, celula, celula.y, false, colunas)
        else {
            continue;
        };
        // Célula estreita ou alta pede rótulo mais forte.
        if celula.largura < 70.0 && rotulo.pontos < 60 {
            continue;
        }
        if celula.altura > 44.0 && (celula.largura < 140.0 || rotulo.pontos < 55) {
            continue;
        }
        if rotulo.acima {
            // Irmã preenchida na mesma coluna contígua (mesma
            // tabela): expande a faixa vertical pelas células
            // encostadas e procura texto dentro dela.
            let (mut topo, mut baixo) = (celula.y, celula.baixo());
            loop {
                let mut expandiu = false;
                for outra in &celulas {
                    if (outra.x - celula.x).abs() <= 6.0
                        && (outra.largura - celula.largura).abs() <= 12.0
                        && outra.y <= baixo + 4.0
                        && outra.baixo() >= topo - 4.0
                        && (outra.y < topo || outra.baixo() > baixo)
                    {
                        topo = topo.min(outra.y);
                        baixo = baixo.max(outra.baixo());
                        expandiu = true;
                    }
                }
                if !expandiu {
                    break;
                }
            }
            let irma_preenchida = celulas.iter().any(|outra| {
                (outra.x - celula.x).abs() <= 6.0
                    && (outra.largura - celula.largura).abs() <= 12.0
                    && outra.y >= topo - 2.0
                    && outra.baixo() <= baixo + 2.0
                    && (outra.y - celula.y).abs() > 4.0
                    && texto_dentro(linhas, outra)
            });
            if irma_preenchida {
                continue;
            }
        }
        campos.push(Campo {
            pagina,
            pagina_original: pagina,
            rotulo: rotulo.texto,
            area: Retangulo::new(
                celula.x + 1.0,
                celula.y + 1.0,
                celula.largura - 2.0,
                celula.altura - 2.0,
            ),
            texto: String::new(),
            texto_original: String::new(),
            formato: formato_padrao.clone(),
            deslocamento: (0.0, 0.0),
            apagado: false,
            valor_no_fluxo: false,
        });
    }
}
