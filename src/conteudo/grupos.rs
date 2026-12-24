//! Parte de `conteudo.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::imagem_inline::{self, ImagemInline};
use crate::modelo::{Cor, ImagemOriginal, Retangulo};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId};

pub fn grupos_da_pagina(doc: &Document, pagina_id: ObjectId) -> Vec<Grupo> {
    grupos_da_pagina_resultado(doc, pagina_id).unwrap_or_default()
}

/// Igual, mas com erro: quem vai RECONSTRUIR a página precisa
/// saber que o fluxo não parseou, senão apaga a página calado.
pub fn grupos_da_pagina_resultado(
    doc: &Document,
    pagina_id: ObjectId,
) -> Result<Vec<Grupo>, String> {
    let (_, altura) = tamanho_pagina(doc, pagina_id);
    let recursos = recursos_pagina(doc, pagina_id);
    let xobjects = recursos
        .get(b"XObject")
        .map(|x| dicionario(doc, x))
        .unwrap_or_default();
    // /Contents presente mas não é fluxo (nem lista de fluxos):
    // ilegível, não página em branco.
    if let Ok(pagina) = doc.get_object(pagina_id).and_then(|o| o.as_dict())
        && let Ok(contents) = pagina.get(b"Contents")
    {
        let eh_fluxo = |o: &Object| matches!(resolver(doc, o), Object::Stream(_));
        let valido = match contents {
            Object::Null => true,
            Object::Array(itens) => itens.iter().all(eh_fluxo),
            outro => eh_fluxo(outro),
        };
        if !valido {
            return Err("conteúdo da página ilegível".to_string());
        }
    }
    let bytes = doc.get_page_content(pagina_id);
    // Imagem inline sai do fluxo antes do parse (o lopdf tropeça
    // nos bytes dela) e vira invocação de XObject gerado.
    let ocupados: std::collections::HashSet<String> = xobjects
        .iter()
        .map(|(nome, _)| String::from_utf8_lossy(nome).to_string())
        .collect();
    let extracao = imagem_inline::extrair(&bytes, &ocupados).map_err(|e| e.to_string())?;
    let conteudo = Content::decode(&extracao.conteudo).map_err(|e| e.to_string())?;
    Ok(agrupar(
        &conteudo.operations,
        altura,
        doc,
        &xobjects,
        &extracao.imagens,
    ))
}

/// Imagens que já estão na página, pelo objeto original.
pub fn imagens_da_pagina(
    doc: &Document,
    pagina_id: ObjectId,
    pagina: usize,
) -> Vec<ImagemOriginal> {
    let caixa = caixa_pagina(doc, pagina_id);
    let recursos = recursos_pagina(doc, pagina_id);
    let xobjects = recursos
        .get(b"XObject")
        .map(|x| dicionario(doc, x))
        .unwrap_or_default();
    grupos_da_pagina(doc, pagina_id)
        .into_iter()
        .filter(|g| g.tipo == Tipo::Imagem)
        .filter_map(|g| {
            let recurso = g.recurso?;
            Some(ImagemOriginal {
                pagina,
                area: caixa.para_tela(g.area?),
                cobertura_opaca: cobertura_opaca(doc, &xobjects, &recurso),
                recurso,
                ocorrencia: g.ordem,
            })
        })
        .collect()
}

/// Fração opaca do SMask da imagem (amostragem): moldura
/// decorativa transparente fica perto de zero; foto sem
/// máscara é 1.
fn cobertura_opaca(doc: &Document, xobjects: &Dictionary, recurso: &str) -> f64 {
    let Ok(objeto) = xobjects.get(recurso.as_bytes()) else {
        return 1.0;
    };
    // O dicionário da imagem mora no stream, não num Dict.
    let dict = match resolver(doc, objeto) {
        Object::Stream(fluxo) => fluxo.dict.clone(),
        outro => dicionario(doc, outro),
    };
    let Ok(smask) = dict.get(b"SMask") else {
        return 1.0;
    };
    let Ok(fluxo) = resolver(doc, smask).as_stream() else {
        return 1.0;
    };
    // Carga leve descarta o conteúdo da imagem e deixa a
    // cobertura medida no dicionário.
    if let Ok(Object::Real(cobertura)) = fluxo.dict.get(b"BPECobertura") {
        return *cobertura;
    }
    let Ok(bytes) = fluxo.decompressed_content() else {
        return 1.0;
    };
    if bytes.is_empty() {
        return 1.0;
    }
    let passo = (bytes.len() / 4096).max(1);
    let mut total = 0usize;
    let mut opacos = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        total += 1;
        if bytes[i] > 32 {
            opacos += 1;
        }
        i += passo;
    }
    opacos as f64 / total.max(1) as f64
}

pub(super) fn agrupar(
    operacoes: &[Operation],
    altura: f64,
    doc: &Document,
    xobjects: &Dictionary,
    inline: &[(String, ImagemInline)],
) -> Vec<Grupo> {
    let mut grupos: Vec<Grupo> = Vec::new();
    let mut ctm = IDENTIDADE;
    let mut pilha: Vec<Matriz> = Vec::new();
    let mut cores: Vec<Operation> = Vec::new();
    // Fonte de texto vigente e pilha do estado gráfico
    // (cores + fonte) pro q/Q: sem restaurar no Q, a sombra
    // cinza do título vazava como cor do texto de verdade.
    let mut fonte_texto: Option<(String, f64)> = None;
    let mut pilha_estado: Vec<EstadoGrafico> = Vec::new();
    // Pedaço em construção (estado + caminho até pintar).
    let mut atual: Vec<Operation> = Vec::new();
    let mut caixa = Caixa::new();
    let mut segmentos: Vec<Segmento> = Vec::new();
    let mut ultimo_ponto: Option<(f64, f64)> = None;
    let mut inicio_sub: Option<(f64, f64)> = None;
    let mut passo = (0.0, 1.0);
    let mut recorte = false;
    let mut ordem_imagem = 0usize;

    let fechar = |grupos: &mut Vec<Grupo>,
                  atual: &mut Vec<Operation>,
                  caixa: &mut Caixa,
                  segmentos: &mut Vec<Segmento>,
                  tipo: Tipo,
                  recurso: Option<String>,
                  passo: (f64, f64),
                  inline: Option<ImagemInline>| {
        if atual.is_empty() {
            return;
        }
        let ordem = grupos.len();
        grupos.push(Grupo {
            ops: std::mem::take(atual),
            area: caixa.area(),
            tipo,
            recurso,
            tamanho_fonte: 0.0,
            cor: None,
            segmentos: std::mem::take(segmentos),
            passo_usuario: passo,
            ctm: IDENTIDADE,
            ordem,
            inline,
        });
        *caixa = Caixa::new();
    };

    let mut i = 0;
    while i < operacoes.len() {
        let op = &operacoes[i];
        let nome = op.operator.as_str();
        match nome {
            "q" => {
                pilha.push(ctm);
                pilha_estado.push((cores.clone(), fonte_texto.clone()));
                atual.push(op.clone());
            }
            "Q" => {
                ctm = pilha.pop().unwrap_or(IDENTIDADE);
                passo = passo_usuario(&ctm);
                if let Some((cores_salvas, fonte_salva)) = pilha_estado.pop() {
                    cores = cores_salvas;
                    fonte_texto = fonte_salva;
                }
                if atual.iter().any(|o| o.operator == "q") {
                    atual.push(op.clone());
                } else {
                    // Q que fecha um q de antes do pedaço: grupo
                    // próprio, sem área (não se desloca sozinho).
                    fechar(
                        &mut grupos,
                        &mut atual,
                        &mut caixa,
                        &mut segmentos,
                        Tipo::Outro,
                        None,
                        passo,
                        None,
                    );
                    atual.push(op.clone());
                    fechar(
                        &mut grupos,
                        &mut atual,
                        &mut caixa,
                        &mut segmentos,
                        Tipo::Outro,
                        None,
                        passo,
                        None,
                    );
                }
            }
            "cm" => {
                ctm = compor(&ctm, &matriz_de(op));
                passo = passo_usuario(&ctm);
                atual.push(op.clone());
            }
            _ if CORES.contains(&nome) => {
                cores.retain(|o| o.operator != nome);
                cores.push(op.clone());
                atual.push(op.clone());
            }
            "m" | "l" => {
                let (x, y) = aplicar(&ctm, operando(op, 0), operando(op, 1));
                let p = (x, altura - y);
                caixa.ponto(p.0, p.1);
                if nome == "m" {
                    inicio_sub = Some(p);
                } else if let Some(a) = ultimo_ponto {
                    segmentos.push(Segmento {
                        x1: a.0,
                        y1: a.1,
                        x2: p.0,
                        y2: p.1,
                    });
                }
                ultimo_ponto = Some(p);
                passo = passo_usuario(&ctm);
                atual.push(op.clone());
            }
            "c" | "v" | "y" => {
                let pares = if nome == "c" { 3 } else { 2 };
                let mut p = ultimo_ponto.unwrap_or((0.0, 0.0));
                for k in 0..pares {
                    let (x, y) = aplicar(&ctm, operando(op, k * 2), operando(op, k * 2 + 1));
                    p = (x, altura - y);
                    caixa.ponto(p.0, p.1);
                }
                if let Some(a) = ultimo_ponto {
                    segmentos.push(Segmento {
                        x1: a.0,
                        y1: a.1,
                        x2: p.0,
                        y2: p.1,
                    });
                }
                ultimo_ponto = Some(p);
                passo = passo_usuario(&ctm);
                atual.push(op.clone());
            }
            "re" => {
                let (x, y, w, h) = (
                    operando(op, 0),
                    operando(op, 1),
                    operando(op, 2),
                    operando(op, 3),
                );
                let cantos = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
                let mut pontos = [(0.0, 0.0); 4];
                for (j, (cx, cy)) in cantos.iter().enumerate() {
                    let (px, py) = aplicar(&ctm, *cx, *cy);
                    pontos[j] = (px, altura - py);
                    caixa.ponto(pontos[j].0, pontos[j].1);
                }
                for j in 0..4 {
                    let a = pontos[j];
                    let b = pontos[(j + 1) % 4];
                    segmentos.push(Segmento {
                        x1: a.0,
                        y1: a.1,
                        x2: b.0,
                        y2: b.1,
                    });
                }
                ultimo_ponto = Some(pontos[0]);
                inicio_sub = Some(pontos[0]);
                passo = passo_usuario(&ctm);
                atual.push(op.clone());
            }
            "h" => {
                if let (Some(a), Some(b)) = (ultimo_ponto, inicio_sub) {
                    segmentos.push(Segmento {
                        x1: a.0,
                        y1: a.1,
                        x2: b.0,
                        y2: b.1,
                    });
                    ultimo_ponto = Some(b);
                }
                atual.push(op.clone());
            }
            "W" | "W*" => {
                recorte = true;
                atual.push(op.clone());
            }
            "BT" => {
                // Estado acumulado antes do texto (cores etc.) vai
                // junto no primeiro grupo de texto.
                let prefixo = std::mem::take(&mut atual);
                let (novos, consumidos, fonte_final, estado_final) = grupos_de_texto(
                    &operacoes[i..],
                    &ctm,
                    altura,
                    &cores,
                    prefixo,
                    grupos.len(),
                    fonte_texto.clone(),
                );
                fonte_texto = fonte_final;
                cores = estado_final;
                grupos.extend(novos);
                i += consumidos;
                caixa = Caixa::new();
                segmentos.clear();
                ultimo_ponto = None;
                continue;
            }
            "Do" => {
                let recurso = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .map(|n| String::from_utf8_lossy(n).to_string());
                let imagem_inline = recurso.as_ref().and_then(|nome_rec| {
                    inline
                        .iter()
                        .find(|(nome, _)| nome == nome_rec)
                        .map(|(_, imagem)| imagem.clone())
                });
                let (tipo, area) = match (&recurso, &imagem_inline) {
                    (Some(_), Some(_)) => {
                        // Imagem inline: ocupa o quadrado unitário
                        // sob a CTM, igual a XObject de imagem.
                        let mut caixa_img = Caixa::new();
                        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                            let (px, py) = aplicar(&ctm, x, y);
                            caixa_img.ponto(px, altura - py);
                        }
                        (Tipo::Imagem, caixa_img.area())
                    }
                    (Some(nome_rec), None) => tipo_xobject(doc, xobjects, nome_rec, &ctm, altura),
                    _ => (Tipo::Outro, None),
                };
                if let Some(a) = area {
                    caixa.ponto(a.x, a.y);
                    caixa.ponto(a.direita(), a.baixo());
                }
                atual.push(op.clone());
                // Consome Qs que fecham qs abertos neste pedaço.
                i += consumir_fechamentos(
                    operacoes,
                    i,
                    &mut atual,
                    &mut pilha,
                    &mut ctm,
                    &mut pilha_estado,
                    &mut cores,
                    &mut fonte_texto,
                );
                let ordem = if tipo == Tipo::Imagem {
                    let o = ordem_imagem;
                    ordem_imagem += 1;
                    o
                } else {
                    grupos.len()
                };
                fechar(
                    &mut grupos,
                    &mut atual,
                    &mut caixa,
                    &mut segmentos,
                    tipo,
                    recurso,
                    passo,
                    imagem_inline,
                );
                if tipo == Tipo::Imagem
                    && let Some(g) = grupos.last_mut()
                {
                    g.ordem = ordem;
                }
                ultimo_ponto = None;
            }
            _ if PINTURAS.contains(&nome) => {
                atual.push(op.clone());
                i += consumir_fechamentos(
                    operacoes,
                    i,
                    &mut atual,
                    &mut pilha,
                    &mut ctm,
                    &mut pilha_estado,
                    &mut cores,
                    &mut fonte_texto,
                );
                let tipo = if recorte && nome == "n" {
                    Tipo::Recorte
                } else if caixa.vazia {
                    Tipo::Outro
                } else {
                    Tipo::Caminho
                };
                recorte = false;
                fechar(
                    &mut grupos,
                    &mut atual,
                    &mut caixa,
                    &mut segmentos,
                    tipo,
                    None,
                    passo,
                    None,
                );
                ultimo_ponto = None;
                inicio_sub = None;
            }
            _ => {
                atual.push(op.clone());
            }
        }
        i += 1;
    }
    fechar(
        &mut grupos,
        &mut atual,
        &mut caixa,
        &mut segmentos,
        Tipo::Outro,
        None,
        passo,
        None,
    );
    // CTM antes de cada grupo, replayando q/Q/cm em ordem.
    let mut ctm_corrente = IDENTIDADE;
    let mut pilha_replay: Vec<Matriz> = Vec::new();
    for grupo in &mut grupos {
        grupo.ctm = ctm_corrente;
        for op in &grupo.ops {
            match op.operator.as_str() {
                "q" => pilha_replay.push(ctm_corrente),
                "Q" => {
                    if let Some(anterior) = pilha_replay.pop() {
                        ctm_corrente = anterior;
                    }
                }
                "cm" => {
                    ctm_corrente = compor(&ctm_corrente, &matriz_de(op));
                }
                _ => {}
            }
        }
    }
    grupos
}

/// Depois de pintar, Qs seguintes que fecham q aberto no pedaço
/// fazem parte dele. Devolve quantos Q extras consumiu.
#[allow(clippy::too_many_arguments)]
pub(super) fn consumir_fechamentos(
    operacoes: &[Operation],
    i: usize,
    atual: &mut Vec<Operation>,
    pilha: &mut Vec<Matriz>,
    ctm: &mut Matriz,
    pilha_estado: &mut Vec<EstadoGrafico>,
    cores: &mut Vec<Operation>,
    fonte_texto: &mut Option<(String, f64)>,
) -> usize {
    let abertos = atual.iter().filter(|o| o.operator == "q").count()
        - atual.iter().filter(|o| o.operator == "Q").count();
    let mut consumidos = 0;
    while consumidos < abertos {
        match operacoes.get(i + 1 + consumidos) {
            Some(proxima) if proxima.operator == "Q" => {
                *ctm = pilha.pop().unwrap_or(IDENTIDADE);
                if let Some((cores_salvas, fonte_salva)) = pilha_estado.pop() {
                    *cores = cores_salvas;
                    *fonte_texto = fonte_salva;
                }
                atual.push(proxima.clone());
                consumidos += 1;
            }
            _ => break,
        }
    }
    consumidos
}

pub(super) fn tipo_xobject(
    doc: &Document,
    xobjects: &Dictionary,
    nome: &str,
    ctm: &Matriz,
    altura: f64,
) -> (Tipo, Option<Retangulo>) {
    let Ok(objeto) = xobjects.get(nome.as_bytes()) else {
        return (Tipo::Outro, None);
    };
    let resolvido = resolver(doc, objeto);
    let Ok(fluxo) = resolvido.as_stream() else {
        return (Tipo::Outro, None);
    };
    let subtipo = fluxo
        .dict
        .get(b"Subtype")
        .and_then(|o| o.as_name())
        .map(|n| String::from_utf8_lossy(n).to_string())
        .unwrap_or_default();
    match subtipo.as_str() {
        "Image" => {
            let mut caixa = Caixa::new();
            for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                let (px, py) = aplicar(ctm, x, y);
                caixa.ponto(px, altura - py);
            }
            (Tipo::Imagem, caixa.area())
        }
        "Form" => {
            let mut caixa = Caixa::new();
            // /Matrix do formulário entra antes da CTM.
            let matriz_form: Matriz = fluxo
                .dict
                .get(b"Matrix")
                .ok()
                .and_then(|m| resolver(doc, m).as_array().ok().cloned())
                .filter(|v| v.len() == 6)
                .map(|v| {
                    [
                        numero(&v[0]),
                        numero(&v[1]),
                        numero(&v[2]),
                        numero(&v[3]),
                        numero(&v[4]),
                        numero(&v[5]),
                    ]
                })
                .unwrap_or(IDENTIDADE);
            if let Ok(bbox) = fluxo.dict.get(b"BBox")
                && let Ok(v) = resolver(doc, bbox).as_array()
                && v.len() == 4
            {
                let (x1, y1, x2, y2) = (numero(&v[0]), numero(&v[1]), numero(&v[2]), numero(&v[3]));
                for (x, y) in [(x1, y1), (x2, y1), (x2, y2), (x1, y2)] {
                    let (fx, fy) = aplicar(&matriz_form, x, y);
                    let (px, py) = aplicar(ctm, fx, fy);
                    caixa.ponto(px, altura - py);
                }
            }
            (Tipo::Formulario, caixa.area())
        }
        _ => (Tipo::Outro, None),
    }
}

/// Cor de preenchimento vigente no estado (última que vale):
/// rg = RGB, g = cinza, k = CMYK, sc/scn por nº de operandos.
/// Sem nenhuma, o PDF pinta de preto — devolve preto explícito
/// pra herança não cair num padrão do programa.
pub(super) fn cor_do_estado(estado: &[Operation]) -> Option<Cor> {
    for op in estado.iter().rev() {
        let v: Vec<f64> = op.operands.iter().map(numero).collect();
        let cor = match (op.operator.as_str(), v.len()) {
            ("rg", 3) => Some(Cor {
                r: v[0],
                g: v[1],
                b: v[2],
            }),
            ("g", 1) => Some(Cor {
                r: v[0],
                g: v[0],
                b: v[0],
            }),
            ("k", 4) => Some(Cor {
                r: (1.0 - v[0]) * (1.0 - v[3]),
                g: (1.0 - v[1]) * (1.0 - v[3]),
                b: (1.0 - v[2]) * (1.0 - v[3]),
            }),
            ("sc" | "scn", 3) => Some(Cor {
                r: v[0],
                g: v[1],
                b: v[2],
            }),
            ("sc" | "scn", 1) => Some(Cor {
                r: v[0],
                g: v[0],
                b: v[0],
            }),
            ("sc" | "scn", 4) => Some(Cor {
                r: (1.0 - v[0]) * (1.0 - v[3]),
                g: (1.0 - v[1]) * (1.0 - v[3]),
                b: (1.0 - v[2]) * (1.0 - v[3]),
            }),
            _ => None,
        };
        if cor.is_some() {
            return cor;
        }
    }
    Some(Cor::PRETO)
}
