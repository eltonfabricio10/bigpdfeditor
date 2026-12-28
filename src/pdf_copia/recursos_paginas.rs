//! Parte de `pdf_copia.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

use crate::cifrado::{self, AlgoritmoCifra, ErroCifrado, EscolhaProtecao, ProtecaoAplicada};

use crate::conteudo::{self, Grupo, Tipo};

use crate::copia_desenho::{Fontes, LinhaDesenho, Tela, real};

use crate::fonte::FontePronta;

use crate::idioma::{Idioma, Textos, preencher};

use crate::modelo::{Estado, Modo, PaginaDoc, Retangulo, girar_retangulo};

use crate::reflow;

use lopdf::content::{Content, Operation};

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

use std::collections::BTreeMap;

use std::path::Path;

/// Grupo de texto que pertence à área editada: centro dentro
/// ou a maior parte do grupo sobreposta. Só centro falhava
/// em linha larga editada em parte — o original ficava sob
/// a cobertura branca e, ao reabrir a cópia, a detecção via
/// original + editado sobrepostos (foto registrada).
pub(super) fn grupo_da_area(grupo: &Grupo, area: &Retangulo) -> bool {
    if dentro(grupo, area) {
        return true;
    }
    let Some(a) = grupo.area else {
        return false;
    };
    // Glifo solto (Skia): a área do grupo tem a largura do
    // corpo da fonte, não a do glifo; o último glifo da
    // linha nasce dentro do bloco mas o centro cai fora e
    // sobrava letra fantasma na margem. Origem dentro do
    // bloco, na mesma faixa vertical, também é dono.
    let centro_y = a.y + a.altura / 2.0;
    if a.x >= area.x - 4.0
        && a.x <= area.direita() + 2.0
        && centro_y >= area.y - 3.0
        && centro_y <= area.baixo() + 3.0
    {
        return true;
    }
    let area_grupo = a.largura * a.altura;
    area_grupo > 0.0 && a.sobreposicao(area) >= area_grupo * 0.6
}

pub(super) fn dentro(grupo: &Grupo, area: &Retangulo) -> bool {
    let Some(a) = grupo.area else {
        return false;
    };
    let centro_x = a.x + a.largura / 2.0;
    let centro_y = a.y + a.altura / 2.0;
    centro_x >= area.x - 4.0
        && centro_x <= area.direita() + 4.0
        && centro_y >= area.y - 3.0
        && centro_y <= area.baixo() + 3.0
}

/// Envolve ops numa transformação que leva `de` pra `para`
/// (mover/redimensionar imagem pelo objeto original).
pub(super) fn transformar_ops(
    ops: Vec<Operation>,
    de: Retangulo,
    para: Retangulo,
    altura_pagina: f64,
    rotacao: i64,
) -> Vec<Operation> {
    // Cantos em coordenadas do PDF (y pra cima). A rotação é
    // horária na folha: canto inferior-esquerdo da imagem vai
    // pro superior-esquerdo da caixa girada, e assim por diante.
    let de_bl = (de.x, altura_pagina - de.baixo());
    let de_br = (de.direita(), altura_pagina - de.baixo());
    let de_tl = (de.x, altura_pagina - de.y);
    let para_tl = (para.x, altura_pagina - para.y);
    let para_tr = (para.direita(), altura_pagina - para.y);
    let para_br = (para.direita(), altura_pagina - para.baixo());
    let para_bl = (para.x, altura_pagina - para.baixo());
    let (alvo_bl, alvo_br, alvo_tl) = match rotacao.rem_euclid(360) {
        90 => (para_tl, para_bl, para_tr),
        180 => (para_tr, para_tl, para_br),
        270 => (para_br, para_tr, para_bl),
        _ => (para_bl, para_br, para_tl),
    };
    let a = (alvo_br.0 - alvo_bl.0) / de.largura.max(0.01);
    let b = (alvo_br.1 - alvo_bl.1) / de.largura.max(0.01);
    let c = (alvo_tl.0 - alvo_bl.0) / de.altura.max(0.01);
    let d = (alvo_tl.1 - alvo_bl.1) / de.altura.max(0.01);
    let e = alvo_bl.0 - a * de_bl.0 - c * de_bl.1;
    let f = alvo_bl.1 - b * de_bl.0 - d * de_bl.1;
    let _ = de_br;
    let _ = de_tl;
    let mut novas = Vec::with_capacity(ops.len() + 3);
    novas.push(Operation::new("q", vec![]));
    novas.push(Operation::new(
        "cm",
        vec![real(a), real(b), real(c), real(d), real(e), real(f)],
    ));
    novas.extend(ops);
    novas.push(Operation::new("Q", vec![]));
    novas
}

pub(super) fn nome_livre(ocupados: &mut std::collections::HashSet<String>, base: &str) -> String {
    let mut nome = base.to_string();
    let mut n = 1;
    while ocupados.contains(&nome) {
        nome = format!("{base}_{n}");
        n += 1;
    }
    ocupados.insert(nome.clone());
    nome
}

pub(super) fn adicionar_imagem(
    doc: &mut Document,
    imagem: &crate::modelo::Imagem,
) -> Option<ObjectId> {
    // Ajustes/corte aplicados, foto a ~300 dpi do tamanho
    // posto (Flate RGB + SMask; assinatura sem reduzir).
    let (largura_px, altura_px, rgba) = imagem.pixels_copia();
    let total = (largura_px as usize).checked_mul(altura_px as usize)?;
    if total == 0 || rgba.len() < total.checked_mul(4)? {
        return None;
    }
    let mut rgb = Vec::with_capacity(total * 3);
    let mut alfa = Vec::with_capacity(total);
    let mut tem_alfa = false;
    for px in rgba.as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
        alfa.push(px[3]);
        if px[3] < 250 {
            tem_alfa = true;
        }
    }
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"XObject".to_vec()));
    dict.set("Subtype", Object::Name(b"Image".to_vec()));
    dict.set("Width", Object::Integer(largura_px as i64));
    dict.set("Height", Object::Integer(altura_px as i64));
    dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    dict.set("BitsPerComponent", Object::Integer(8));
    if tem_alfa {
        let mut mascara = Dictionary::new();
        mascara.set("Type", Object::Name(b"XObject".to_vec()));
        mascara.set("Subtype", Object::Name(b"Image".to_vec()));
        mascara.set("Width", Object::Integer(largura_px as i64));
        mascara.set("Height", Object::Integer(altura_px as i64));
        mascara.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
        mascara.set("BitsPerComponent", Object::Integer(8));
        let mut fluxo = Stream::new(mascara, alfa);
        let _ = fluxo.compress();
        let mascara_id = doc.add_object(Object::Stream(fluxo));
        dict.set("SMask", Object::Reference(mascara_id));
    }
    let mut fluxo = Stream::new(dict, rgb);
    let _ = fluxo.compress();
    Some(doc.add_object(Object::Stream(fluxo)))
}

/// Recursos da página + fontes/imagens novas registradas.
pub(super) fn recursos_com(
    doc: &Document,
    base: &Dictionary,
    fontes: &Fontes,
    imagens: &[(String, ObjectId)],
) -> Dictionary {
    let mut recursos = base.clone();
    let mut fonte_dict = recursos
        .get(b"Font")
        .map(|f| conteudo::dicionario(doc, f))
        .unwrap_or_default();
    for (apelido, id) in &fontes.registradas {
        fonte_dict.set(apelido.as_str(), Object::Reference(*id));
    }
    recursos.set("Font", Object::Dictionary(fonte_dict));
    if !imagens.is_empty() {
        let mut xobj = recursos
            .get(b"XObject")
            .map(|x| conteudo::dicionario(doc, x))
            .unwrap_or_default();
        for (nome, id) in imagens {
            xobj.set(nome.as_str(), Object::Reference(*id));
        }
        recursos.set("XObject", Object::Dictionary(xobj));
    }
    recursos
}

pub(super) fn fluxo_de(
    doc: &mut Document,
    ops: Vec<Operation>,
    textos: &Textos,
) -> Result<ObjectId, String> {
    let conteudo = Content { operations: ops };
    let bytes = conteudo
        .encode()
        .map_err(|e| preencher(textos.erro_gerar_copia, &[("erro", &e.to_string())]))?;
    let mut fluxo = Stream::new(Dictionary::new(), bytes);
    let _ = fluxo.compress();
    Ok(doc.add_object(Object::Stream(fluxo)))
}

/// Overlay em coordenadas da página, imune à CTM que o
/// conteúdo original deixou vigente (Skia abre com flip sem
/// restaurar): neutraliza com a inversa antes de desenhar.
/// Ops de estado de um grupo removido na reconstrução:
/// q/Q/cm e conteúdo marcado precisam ficar, senão o que
/// vem depois perde escala/origem e o Q final fica órfão
/// (Skia guarda o `q .75 0 0 .75 72 72 cm` no primeiro
/// glifo do parágrafo).
pub(super) fn ops_estruturais(grupo: &Grupo) -> Vec<Operation> {
    // Marcador /BPE do redesenho anterior não é estrutura
    // do documento: preservar BDC/EMC dele ao omitir o
    // grupo acumulava marcador fantasma a cada geração.
    let mut saida = Vec::new();
    let mut profundidade_bpe = 0usize;
    for op in &grupo.ops {
        let eh_bpe = op.operator == "BDC"
            && op
                .operands
                .first()
                .and_then(|o| o.as_name().ok())
                .is_some_and(|nome| nome == b"BPE");
        if eh_bpe {
            profundidade_bpe += 1;
            continue;
        }
        if profundidade_bpe > 0 && matches!(op.operator.as_str(), "BDC" | "BMC") {
            profundidade_bpe += 1;
            continue;
        }
        if profundidade_bpe > 0 && op.operator == "EMC" {
            profundidade_bpe -= 1;
            continue;
        }
        if matches!(
            op.operator.as_str(),
            "q" | "Q" | "cm" | "BDC" | "BMC" | "EMC" | "gs"
        ) {
            saida.push(op.clone());
        }
    }
    saida
}

/// Deslocamento vigente na reconstrução: em vez de embrulhar
/// cada grupo em q/cm/Q (o Q fechava o escopo que o primeiro
/// glifo do parágrafo abriu e o resto perdia escala/origem),
/// emite uma translação `cm` quando o deslocamento muda e
/// acompanha q/Q/cm do fluxo pra saber quanto já está
/// aplicado em cada escopo.
pub(super) struct Deslocador {
    ctm: conteudo::Matriz,
    pilha: Vec<(conteudo::Matriz, f64)>,
    aplicado: f64,
}

impl Deslocador {
    pub(super) fn novo() -> Self {
        Self {
            ctm: conteudo::IDENTIDADE,
            pilha: Vec::new(),
            aplicado: 0.0,
        }
    }

    /// Registra ops que vão entrar no fluxo (q/Q/cm mudam a
    /// CTM e o deslocamento aplicado do escopo).
    pub(super) fn registrar(&mut self, ops: &[Operation]) {
        for op in ops {
            match op.operator.as_str() {
                "q" => self.pilha.push((self.ctm, self.aplicado)),
                "Q" => {
                    if let Some((ctm, aplicado)) = self.pilha.pop() {
                        self.ctm = ctm;
                        self.aplicado = aplicado;
                    }
                }
                "cm" => {
                    self.ctm = conteudo::compor(&self.ctm, &conteudo::matriz_de(op));
                }
                _ => {}
            }
        }
    }

    /// Ajusta a translação vigente pra `desloc` pontos pra
    /// baixo na página, emitindo o `cm` da diferença no
    /// espaço do usuário atual (flip/escala do Skia incluídos).
    pub(super) fn ajustar(&mut self, desloc: f64, ops_base: &mut Vec<Operation>) {
        let diferenca = desloc - self.aplicado;
        if diferenca.abs() < 0.01 {
            return;
        }
        let (ux, uy) = conteudo::passo_usuario(&self.ctm);
        let translacao = [1.0, 0.0, 0.0, 1.0, ux * -diferenca, uy * -diferenca];
        ops_base.push(Operation::new(
            "cm",
            translacao.iter().map(|v| real(*v)).collect(),
        ));
        self.ctm = conteudo::compor(&self.ctm, &translacao);
        self.aplicado = desloc;
    }
}

pub(super) fn neutralizar_ctm(ops: Vec<Operation>, ctm: [f64; 6]) -> Vec<Operation> {
    if ctm == [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] {
        return ops;
    }
    let Some(inversa) = conteudo::inversa_matriz(&ctm) else {
        return ops;
    };
    let mut novas = vec![
        Operation::new("q", vec![]),
        Operation::new("cm", inversa.iter().map(|v| real(*v)).collect()),
    ];
    novas.extend(ops);
    novas.push(Operation::new("Q", vec![]));
    novas
}

pub(super) fn anexar_conteudo(
    doc: &mut Document,
    pagina_id: ObjectId,
    base: &Dictionary,
    ops: Vec<Operation>,
    fontes: &Fontes,
    imagens: &[(String, ObjectId)],
    textos: &Textos,
) -> Result<(), String> {
    // A CTM do conteúdo original continua vigente no fluxo
    // anexado (array de Contents é um fluxo só). Fluxo que
    // não descomprime/parseia é erro claro: anexar overlay
    // com CTM chutada desenhava o preenchimento no lugar
    // errado, e o original corrompido seguia calado.
    let bytes = conteudo::bytes_conteudo_pagina(doc, pagina_id)
        .map_err(|_| textos.pagina_ilegivell.to_string())?;
    // Imagem inline nos bytes quebra o decode do lopdf sem o
    // conteúdo estar corrompido: extrai antes, como na leitura.
    let recursos_pagina = conteudo::recursos_pagina(doc, pagina_id);
    let ocupados: std::collections::HashSet<String> = recursos_pagina
        .get(b"XObject")
        .map(|x| conteudo::dicionario(doc, x))
        .map(|dict| {
            dict.iter()
                .map(|(nome, _)| String::from_utf8_lossy(nome).to_string())
                .collect()
        })
        .unwrap_or_default();
    let extracao = crate::imagem_inline::extrair(&bytes, &ocupados)
        .map_err(|_| textos.pagina_ilegivell.to_string())?;
    let ctm = Content::decode(&extracao.conteudo)
        .map(|c| conteudo::ctm_final_ops(&c.operations))
        .map_err(|_| textos.pagina_ilegivell.to_string())?;
    let fluxo_id = fluxo_de(doc, neutralizar_ctm(ops, ctm), textos)?;
    let recursos = recursos_com(doc, base, fontes, imagens);
    let antigo_bruto = doc
        .get_object(pagina_id)
        .and_then(|o| o.as_dict())
        .ok()
        .and_then(|d| d.get(b"Contents").ok().cloned())
        .unwrap_or(Object::Null);
    let antigo = match antigo_bruto {
        // /Contents apontando pra um array: resolve antes de anexar,
        // senão vira array aninhado inválido.
        Object::Reference(id) => match doc.get_object(id) {
            Ok(Object::Array(itens)) => Object::Array(itens.clone()),
            _ => Object::Reference(id),
        },
        outro => outro,
    };
    let pagina = doc
        .get_object_mut(pagina_id)
        .and_then(|o| o.as_dict_mut())
        .map_err(|_| textos.pagina_ilegivell.to_string())?;
    let novo = match antigo {
        Object::Array(mut itens) => {
            itens.push(Object::Reference(fluxo_id));
            Object::Array(itens)
        }
        Object::Null => Object::Reference(fluxo_id),
        outro => Object::Array(vec![outro, Object::Reference(fluxo_id)]),
    };
    pagina.set("Contents", novo);
    pagina.set("Resources", Object::Dictionary(recursos));
    Ok(())
}

pub(super) fn substituir_conteudo(
    doc: &mut Document,
    pagina_id: ObjectId,
    base: &Dictionary,
    ops: Vec<Operation>,
    fontes: &Fontes,
    imagens: &[(String, ObjectId)],
    textos: &Textos,
) -> Result<(), String> {
    let fluxo_id = fluxo_de(doc, ops, textos)?;
    let recursos = recursos_com(doc, base, fontes, imagens);
    let pagina = doc
        .get_object_mut(pagina_id)
        .and_then(|o| o.as_dict_mut())
        .map_err(|_| textos.pagina_ilegivell.to_string())?;
    pagina.set("Contents", Object::Reference(fluxo_id));
    pagina.set("Resources", Object::Dictionary(recursos));
    Ok(())
}

/// Clona o objeto da página pra duplicada: dicionário próprio
/// (Contents/Resources compartilhados por referência servem —
/// desenhar na cópia troca o Contents dela, não o da original).
/// Anotações referenciadas são clonadas com /P apontando pra
/// cópia; StructParents sai (índice da árvore de estrutura não
/// pode repetir).
pub(super) fn clonar_pagina(doc: &mut Document, pagina_id: ObjectId) -> ObjectId {
    let objeto = doc
        .get_object(pagina_id)
        .cloned()
        .unwrap_or(Object::Dictionary(Dictionary::new()));
    let novo_id = doc.add_object(objeto);
    let anotacoes = {
        let Ok(pagina) = doc.get_object(novo_id).and_then(|o| o.as_dict()) else {
            return novo_id;
        };
        pagina
            .get(b"Annots")
            .ok()
            .map(|a| conteudo::resolver(doc, a).clone())
    };
    if let Some(Object::Array(itens)) = anotacoes {
        let mut novas: Vec<Object> = Vec::new();
        for item in itens {
            match item {
                Object::Reference(id) => {
                    let mut copia = doc.get_object(id).cloned().unwrap_or(Object::Null);
                    if let Ok(dict) = copia.as_dict_mut() {
                        dict.set("P", Object::Reference(novo_id));
                    }
                    novas.push(Object::Reference(doc.add_object(copia)));
                }
                Object::Dictionary(mut dict) => {
                    dict.set("P", Object::Reference(novo_id));
                    novas.push(Object::Dictionary(dict));
                }
                outro => novas.push(outro),
            }
        }
        if let Ok(pagina) = doc.get_object_mut(novo_id).and_then(|o| o.as_dict_mut()) {
            pagina.set("Annots", Object::Array(novas));
        }
    }
    if let Ok(pagina) = doc.get_object_mut(novo_id).and_then(|o| o.as_dict_mut()) {
        pagina.remove(b"StructParents");
    }
    novo_id
}

mod montar_anotacoes;
pub(super) use montar_anotacoes::*;
mod achatar_coletar;
pub(super) use achatar_coletar::*;
mod limpeza_catalogo;
pub(super) use limpeza_catalogo::*;

/// O grupo de texto é do estilo original do bloco?
/// Negrito/itálico da fonte do recurso, cor e tamanho
/// conferem com o formato original. Sem recurso legível,
/// vale o comportamento antigo (área manda) pra não
/// sobrar fantasma.
pub(super) fn grupo_estilo_do_bloco(
    doc: &Document,
    recursos: &Dictionary,
    grupo: &Grupo,
    bloco: &crate::modelo::Bloco,
) -> bool {
    let original = &bloco.formato_original;
    if grupo.tamanho_fonte > 0.0 && (grupo.tamanho_fonte - original.tamanho).abs() > 0.6 {
        return false;
    }
    if let Some(cor) = grupo.cor
        && cor != original.cor
    {
        // Sombra/fantasma do título (Gabarito: preto sob o
        // cinza, deslocado <1pt, mesma área/tamanho): é do
        // bloco e sai junto — mover deixava o fantasma.
        let area_grupo = grupo.area.map(|a| a.area()).unwrap_or(0.0);
        let area_bloco = bloco.area.area();
        let sombra = area_grupo > 0.0
            && area_bloco > 0.0
            && area_grupo.min(area_bloco) / area_grupo.max(area_bloco) >= 0.35
            && grupo.area.is_some_and(|a| {
                (a.x - bloco.area.x).abs() <= 3.0 && (a.y - bloco.area.y).abs() <= 3.0
            });
        if !sombra {
            return false;
        }
    }
    let Some(nome) = grupo.recurso.as_deref() else {
        return true;
    };
    // Bloco a bloco por estilo: vizinho mesmo tamanho/cor/
    // negrito mas outro tipo de fonte (Garamond-Bold ao
    // lado de Helvetica-Bold) não é do bloco — reivindicá-lo
    // apagava o vizinho na cópia. Tipo confere pelo nome de
    // exibição da fonte do grupo contra a do bloco.
    match crate::fonte::analisar_original(doc, recursos, nome) {
        Some(original_fonte) => {
            if let Some(esperada) = &bloco.fonte_original {
                let do_grupo = crate::fonte_tela::nome_exibicao(&original_fonte.base_font);
                let chave = |n: &str| {
                    n.chars()
                        .filter(|c| c.is_alphanumeric())
                        .flat_map(|c| c.to_lowercase())
                        .collect::<String>()
                };
                if chave(&do_grupo) != chave(esperada) {
                    return false;
                }
            }
            original_fonte.negrito == original.negrito && original_fonte.italico == original.italico
        }
        None => true,
    }
}

/// Recurso de fonte do grupo que de fato é do bloco:
/// maior área sobreposta, com bônus pra estilo/tamanho/cor
/// iguais aos do bloco (ou do trecho pedido). Grupo vizinho
/// só encostando na borda perde pro dono da área.
pub(super) fn melhor_recurso_grupo(
    doc: &Document,
    recursos: &Dictionary,
    grupos: &[Grupo],
    bloco: &crate::modelo::Bloco,
    estilo: Option<(bool, bool)>,
) -> Option<String> {
    let (negrito, italico) = estilo.unwrap_or((
        bloco.formato_original.negrito,
        bloco.formato_original.italico,
    ));
    let mut melhor: Option<(f64, String)> = None;
    for grupo in grupos.iter().filter(|g| g.tipo == Tipo::Texto) {
        let Some(nome) = grupo.recurso.as_deref() else {
            continue;
        };
        let Some(area) = grupo.area else { continue };
        let sobreposicao = area.sobreposicao(&bloco.area);
        if sobreposicao <= 0.0 && !grupo_da_area(grupo, &bloco.area) {
            continue;
        }
        let mut pontos = sobreposicao;
        if grupo.tamanho_fonte > 0.0
            && (grupo.tamanho_fonte - bloco.formato_original.tamanho).abs() <= 0.6
        {
            pontos += bloco.area.area() * 0.25;
        }
        if grupo
            .cor
            .is_some_and(|cor| cor == bloco.formato_original.cor)
        {
            pontos += bloco.area.area() * 0.1;
        }
        if let Some(original) = crate::fonte::analisar_original(doc, recursos, nome)
            .or_else(|| crate::fonte::analisar_original_em_qualquer_recurso(doc, nome))
        {
            if original.negrito == negrito && original.italico == italico {
                pontos += bloco.area.area() * 0.5;
            } else {
                pontos -= bloco.area.area() * 0.5;
            }
            if let Some(nome_original) = &bloco.fonte_original
                && crate::fonte_tela::nome_limpo(&original.base_font)
                    .eq_ignore_ascii_case(&crate::fonte_tela::nome_limpo(nome_original))
            {
                pontos += bloco.area.area() * 0.25;
            }
        }
        if melhor.as_ref().is_none_or(|(p, _)| pontos > *p) {
            melhor = Some((pontos, nome.to_string()));
        }
    }
    melhor.map(|(_, nome)| nome)
}
