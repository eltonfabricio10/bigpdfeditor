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

/// Bytes do conteúdo da página, com erro de verdade: cada
/// fluxo de `/Contents` precisa existir e descomprimir.
/// `get_page_content` do lopdf, num fluxo que não abre, cai
/// pros bytes crus — reconstruir a partir disso apagava o
/// pedaço ilegível da página calado (página parcial).
pub(crate) fn bytes_conteudo_pagina(
    doc: &Document,
    pagina_id: ObjectId,
) -> Result<Vec<u8>, String> {
    let pagina = doc
        .get_object(pagina_id)
        .and_then(|o| o.as_dict())
        .map_err(|_| "conteúdo da página ilegível".to_string())?;
    let Ok(contents) = pagina.get(b"Contents") else {
        return Ok(Vec::new());
    };
    let resolvido = resolver(doc, contents);
    let fluxos: Vec<&lopdf::Stream> = match resolvido {
        Object::Null => Vec::new(),
        Object::Stream(fluxo) => vec![fluxo],
        Object::Array(itens) => {
            let mut fluxos = Vec::with_capacity(itens.len());
            for item in itens {
                match resolver(doc, item) {
                    Object::Stream(fluxo) => fluxos.push(fluxo),
                    _ => return Err("conteúdo da página ilegível".to_string()),
                }
            }
            fluxos
        }
        _ => return Err("conteúdo da página ilegível".to_string()),
    };
    let mut bytes = Vec::new();
    for fluxo in fluxos {
        let aberto = descomprimir_fluxo_conteudo(fluxo)?;
        if !bytes.is_empty() {
            bytes.push(b'\n');
        }
        bytes.extend_from_slice(&aberto);
    }
    Ok(bytes)
}

/// Descomprime fluxo de conteúdo conferindo integridade.
/// O `decompressed_content` do lopdf, num FlateDecode
/// corrompido/truncado, devolve o pedaço que abriu (ou
/// vazio) SEM erro — reconstruir a partir disso era a
/// página parcial silenciosa. Aqui FlateDecode abre com
/// conferência de verdade (zlib com adler, ou deflate cru
/// completo de produtor descuidado); quebrou, é erro.
pub(crate) fn descomprimir_fluxo_conteudo(fluxo: &lopdf::Stream) -> Result<Vec<u8>, String> {
    let filtros: Vec<Vec<u8>> = match fluxo.dict.get(b"Filter") {
        Ok(Object::Name(nome)) => vec![nome.clone()],
        Ok(Object::Array(itens)) => itens
            .iter()
            .filter_map(|o| o.as_name().ok().map(|n| n.to_vec()))
            .collect(),
        _ => Vec::new(),
    };
    if filtros.len() == 1 && matches!(filtros[0].as_slice(), b"FlateDecode" | b"Fl") {
        if fluxo.content.is_empty() {
            return Ok(Vec::new());
        }
        let aberto = inflar_estrito(&fluxo.content)
            .ok_or_else(|| "conteúdo da página ilegível".to_string())?;
        // Predictor nos DecodeParms: quem aplica é o lopdf,
        // depois da integridade conferida acima.
        let tem_predictor = fluxo
            .dict
            .get(b"DecodeParms")
            .map(|parms| {
                let dict = match parms {
                    Object::Dictionary(dict) => Some(dict.clone()),
                    Object::Array(itens) => itens.first().and_then(|i| i.as_dict().ok().cloned()),
                    _ => None,
                };
                dict.and_then(|d| d.get(b"Predictor").ok().and_then(|p| p.as_i64().ok()))
                    .map(|p| p > 1)
                    .unwrap_or(false)
            })
            .unwrap_or(false);
        if tem_predictor {
            return fluxo
                .decompressed_content()
                .map_err(|_| "conteúdo da página ilegível".to_string());
        }
        return Ok(aberto);
    }
    fluxo
        .decompressed_content()
        .map_err(|_| "conteúdo da página ilegível".to_string())
}

/// Inflate com conferência: zlib completo (adler confere)
/// ou deflate cru completo. Truncado/corrompido devolve
/// `None`, nunca o pedaço que deu pra abrir.
fn inflar_estrito(dados: &[u8]) -> Option<Vec<u8>> {
    use gtk4::gio::prelude::*;
    for formato in [
        gtk4::gio::ZlibCompressorFormat::Zlib,
        gtk4::gio::ZlibCompressorFormat::Raw,
    ] {
        let conversor = gtk4::gio::ZlibDecompressor::new(formato);
        let mut saida: Vec<u8> = Vec::new();
        let mut consumido = 0usize;
        let mut buffer = vec![0u8; 65536];
        let resultado = loop {
            let flags = if consumido >= dados.len() {
                gtk4::gio::ConverterFlags::INPUT_AT_END
            } else {
                gtk4::gio::ConverterFlags::NONE
            };
            match conversor.convert(&dados[consumido..], &mut buffer[..], flags) {
                Ok((resultado, lidos, escritos)) => {
                    consumido += lidos;
                    saida.extend_from_slice(&buffer[..escritos]);
                    match resultado {
                        gtk4::gio::ConverterResult::Finished => break Some(saida),
                        gtk4::gio::ConverterResult::Converted
                        | gtk4::gio::ConverterResult::Flushed => {
                            if lidos == 0 && escritos == 0 {
                                break None;
                            }
                        }
                        _ => break None,
                    }
                }
                Err(_) => break None,
            }
        };
        if let Some(saida) = resultado {
            return Some(saida);
        }
    }
    None
}

/// Operações do fluxo conferidas antes de reconstruir:
/// operador desconhecido (fora de BX…EX), BT sem ET (fluxo
/// truncado) ou operando crítico quebrado é erro claro —
/// reconstruir só o pedaço que parseou apagava o resto da
/// página sem avisar.
pub(crate) fn validar_operacoes(operacoes: &[Operation]) -> Result<(), String> {
    const CONHECIDOS: &[&str] = &[
        "q", "Q", "cm", "w", "J", "j", "M", "d", "ri", "i", "gs", "m", "l", "c", "v", "y", "h",
        "re", "S", "s", "f", "F", "f*", "B", "B*", "b", "b*", "n", "W", "W*", "CS", "cs", "SC",
        "SCN", "sc", "scn", "G", "g", "RG", "rg", "K", "k", "BT", "ET", "Tc", "Tw", "Tz", "TL",
        "Tf", "Tr", "Ts", "Td", "TD", "Tm", "T*", "Tj", "TJ", "'", "\"", "d0", "d1", "MP", "DP",
        "BMC", "BDC", "EMC", "BX", "EX", "Do", "BI", "ID", "EI", "sh",
    ];
    let numero = |o: &Object| match o {
        Object::Integer(_) => true,
        Object::Real(v) => v.is_finite(),
        _ => false,
    };
    let numeros = |op: &Operation, esperado: usize| {
        op.operands.len() == esperado && op.operands.iter().all(&numero)
    };
    let texto = |o: Option<&Object>| matches!(o, Some(Object::String(..)));
    let mut dentro_texto = false;
    let mut compatibilidade = 0usize;
    for op in operacoes {
        let nome = op.operator.as_str();
        match nome {
            "BX" => compatibilidade += 1,
            "EX" => compatibilidade = compatibilidade.saturating_sub(1),
            "BT" => {
                if dentro_texto {
                    return Err("conteúdo da página ilegível".to_string());
                }
                dentro_texto = true;
            }
            "ET" => {
                if !dentro_texto {
                    return Err("conteúdo da página ilegível".to_string());
                }
                dentro_texto = false;
            }
            _ if !CONHECIDOS.contains(&nome) && compatibilidade == 0 => {
                return Err("conteúdo da página ilegível".to_string());
            }
            _ => {}
        }
        let valido = match nome {
            "cm" | "Tm" | "c" => numeros(op, 6),
            "re" | "v" | "y" => numeros(op, 4),
            "m" | "l" | "Td" | "TD" => numeros(op, 2),
            "Tf" => {
                op.operands.len() == 2
                    && matches!(op.operands.first(), Some(Object::Name(_)))
                    && numero(&op.operands[1])
            }
            "Tj" | "'" => op.operands.len() == 1 && texto(op.operands.first()),
            "\"" => {
                op.operands.len() == 3
                    && numero(&op.operands[0])
                    && numero(&op.operands[1])
                    && texto(op.operands.get(2))
            }
            "TJ" => matches!(op.operands.first(), Some(Object::Array(_))),
            "Do" | "gs" | "sh" => matches!(op.operands.first(), Some(Object::Name(_))),
            "Tr" => numeros(op, 1),
            _ => true,
        };
        if !valido {
            return Err("conteúdo da página ilegível".to_string());
        }
    }
    if dentro_texto {
        return Err("conteúdo da página ilegível".to_string());
    }
    Ok(())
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
    let bytes = bytes_conteudo_pagina(doc, pagina_id)?;
    // Imagem inline sai do fluxo antes do parse (o lopdf tropeça
    // nos bytes dela) e vira invocação de XObject gerado.
    let ocupados: std::collections::HashSet<String> = xobjects
        .iter()
        .map(|(nome, _)| String::from_utf8_lossy(nome).to_string())
        .collect();
    let extracao = imagem_inline::extrair(&bytes, &ocupados).map_err(|e| e.to_string())?;
    let conteudo = Content::decode(&extracao.conteudo).map_err(|e| e.to_string())?;
    validar_operacoes(&conteudo.operations)?;
    Ok(agrupar(
        &conteudo.operations,
        altura,
        doc,
        &xobjects,
        &extracao.imagens,
    ))
}

/// Grupos de texto dentro de Form XObject da página, com os
/// recursos do form (fonte mora lá). Só pra herança de
/// formato: NÃO entram nos grupos da página, senão a cópia
/// duplicaria o texto fora do form. Sem eles, parágrafo em
/// form (Poemas pág. 3) abria sem Tc/kern/cor herdados e
/// requebrava diferente do original.
pub fn grupos_texto_em_forms(doc: &Document, pagina_id: ObjectId) -> Vec<(Grupo, Dictionary)> {
    let (_, altura) = tamanho_pagina(doc, pagina_id);
    let recursos = recursos_pagina(doc, pagina_id);
    let xobjects = recursos
        .get(b"XObject")
        .map(|x| dicionario(doc, x))
        .unwrap_or_default();
    let Ok(bytes) = bytes_conteudo_pagina(doc, pagina_id) else {
        return Vec::new();
    };
    let Ok(conteudo) = Content::decode(&bytes) else {
        return Vec::new();
    };
    let mut resultado = Vec::new();
    let mut ctm = IDENTIDADE;
    let mut pilha: Vec<Matriz> = Vec::new();
    for op in &conteudo.operations {
        match op.operator.as_str() {
            "q" => pilha.push(ctm),
            "Q" => ctm = pilha.pop().unwrap_or(IDENTIDADE),
            "cm" => ctm = compor(&ctm, &matriz_de(op)),
            "Do" => {
                let Some(nome) = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .map(|n| String::from_utf8_lossy(n).to_string())
                else {
                    continue;
                };
                let Ok(objeto) = xobjects.get(nome.as_bytes()) else {
                    continue;
                };
                let resolvido = resolver(doc, objeto);
                let Ok(fluxo) = resolvido.as_stream() else {
                    continue;
                };
                if fluxo
                    .dict
                    .get(b"Subtype")
                    .ok()
                    .and_then(|o| o.as_name().ok())
                    != Some(b"Form".as_slice())
                {
                    continue;
                }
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
                let Ok(dados) = descomprimir_fluxo_conteudo(fluxo) else {
                    continue;
                };
                let Ok(interno) = Content::decode(&dados) else {
                    continue;
                };
                let recursos_form = fluxo
                    .dict
                    .get(b"Resources")
                    .map(|r| dicionario(doc, r))
                    .unwrap_or_default();
                let ctm_form = compor(&ctm, &matriz_form);
                let mut i = 0;
                while i < interno.operations.len() {
                    if interno.operations[i].operator == "BT" {
                        let (novos, consumidos, _, _) = grupos_de_texto(
                            &interno.operations[i..],
                            &ctm_form,
                            altura,
                            &[],
                            Vec::new(),
                            resultado.len(),
                            None,
                        );
                        for grupo in novos {
                            resultado.push((grupo, recursos_form.clone()));
                        }
                        i += consumidos.max(1);
                    } else {
                        i += 1;
                    }
                }
            }
            _ => {}
        }
    }
    resultado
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
            // Imagem recortada gigante (pauta dos Poemas:
            // 1869pt de largura numa folha de 1057): a área
            // clicável/selecionada é a parte visível na
            // folha — alça fora da janela e lateral dizendo
            // 65,9cm não ajuda ninguém.
            let (largura_folha, altura_folha) = caixa.tamanho_tela();
            let area = caixa
                .para_tela(g.area?)
                .intersecao(&crate::modelo::Retangulo::new(
                    0.0,
                    0.0,
                    largura_folha,
                    altura_folha,
                ))?;
            Some(ImagemOriginal {
                pagina,
                area,
                cobertura_opaca: cobertura_opaca(doc, &xobjects, &recurso),
                recurso,
                ocorrencia: g.ordem,
                ordem_desenho: g.ordem_desenho,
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

mod agrupamento;
pub use agrupamento::*;

/// Marcador de bloco redesenhado gravado na cópia
/// (`/BPE <<...>> BDC ... EMC`): texto exato com Enter,
/// âncoras, área e alinhamento. Reabrir relê o bloco
/// separado do vizinho sobreposto e com a quebra
/// preservada; pela geometria sozinha os dois fundiam.
#[derive(Clone, Debug)]
pub struct MarcadorBloco {
    pub texto: String,
    pub ancoras: Vec<(f64, f64)>,
    pub area: Option<Retangulo>,
    pub tamanho: f64,
    pub espacamento_linhas: f64,
    pub alinhamento: i64,
}

/// Marcadores da página, na ordem do fluxo. Área/âncoras
/// já em coordenadas de tela (caixa da página aplicada).
pub fn marcadores_da_pagina(doc: &Document, pagina_id: ObjectId) -> Vec<MarcadorBloco> {
    let Ok(bytes) = bytes_conteudo_pagina(doc, pagina_id) else {
        return Vec::new();
    };
    let Ok(conteudo) = Content::decode(&bytes) else {
        return Vec::new();
    };
    let caixa = caixa_pagina(doc, pagina_id);
    let numero = |o: &Object| match o {
        Object::Integer(n) => *n as f64,
        Object::Real(v) => *v,
        _ => 0.0,
    };
    let mut marcadores = Vec::new();
    for (indice, op) in conteudo.operations.iter().enumerate() {
        if op.operator != "BDC" {
            continue;
        }
        // Marcador sem texto desenhado dentro é resto de
        // redesenho anterior (grupo omitido, BDC/EMC
        // estruturais ficaram): não cria bloco fantasma
        // na posição velha a cada geração.
        let mut profundidade = 1usize;
        let mut tem_texto = false;
        for seguinte in &conteudo.operations[indice + 1..] {
            match seguinte.operator.as_str() {
                "BDC" | "BMC" => profundidade += 1,
                "EMC" => {
                    profundidade -= 1;
                    if profundidade == 0 {
                        break;
                    }
                }
                "Tj" | "TJ" | "'" | "\"" => tem_texto = true,
                _ => {}
            }
        }
        if !tem_texto {
            continue;
        }
        let Some(nome) = op.operands.first().and_then(|o| o.as_name().ok()) else {
            continue;
        };
        if nome != b"BPE" {
            continue;
        }
        let Some(propriedades) = op.operands.get(1).and_then(|o| o.as_dict().ok()) else {
            continue;
        };
        let texto = propriedades
            .get(b"BPETexto")
            .ok()
            .and_then(|o| match o {
                Object::String(bytes, _) => Some(bytes.clone()),
                _ => None,
            })
            .map(|bytes| {
                let unidades: Vec<u16> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|par| u16::from_be_bytes(*par))
                    .collect();
                let texto = String::from_utf16_lossy(&unidades);
                texto.trim_start_matches('\u{feff}').to_string()
            })
            .unwrap_or_default();
        if texto.trim().is_empty() {
            continue;
        }
        let ancoras = propriedades
            .get(b"BPEAncoras")
            .ok()
            .and_then(|o| o.as_array().ok().cloned())
            .map(|itens| {
                itens
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|par| {
                        let ponto = caixa.para_tela(Retangulo::new(
                            numero(&par[0]),
                            numero(&par[1]),
                            0.0,
                            0.0,
                        ));
                        (ponto.x, ponto.y)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let area = propriedades
            .get(b"BPEArea")
            .ok()
            .and_then(|o| o.as_array().ok().cloned())
            .filter(|itens| itens.len() == 4)
            .map(|itens| {
                caixa.para_tela(Retangulo::new(
                    numero(&itens[0]),
                    numero(&itens[1]),
                    numero(&itens[2]),
                    numero(&itens[3]),
                ))
            });
        marcadores.push(MarcadorBloco {
            texto,
            ancoras,
            area,
            tamanho: propriedades.get(b"BPETamanho").map(numero).unwrap_or(0.0),
            espacamento_linhas: propriedades
                .get(b"BPEEspacamento")
                .map(numero)
                .unwrap_or(0.0),
            alinhamento: propriedades
                .get(b"BPEAlinhamento")
                .ok()
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(0),
        });
    }
    marcadores
}
