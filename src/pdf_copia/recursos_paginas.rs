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
/// original + editado sobrepostos (foto do Elton).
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
    grupo
        .ops
        .iter()
        .filter(|op| {
            matches!(
                op.operator.as_str(),
                "q" | "Q" | "cm" | "BDC" | "BMC" | "EMC" | "gs"
            )
        })
        .cloned()
        .collect()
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
    // anexado (array de Contents é um fluxo só).
    let ctm = Content::decode(&doc.get_page_content(pagina_id))
        .map(|c| conteudo::ctm_final_ops(&c.operations))
        .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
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

/// Monta a lista final de páginas: ordem do estado (girar =
/// /Rotate somado, apagar = fora da lista, em branco = página
/// nova do mesmo tamanho), com as páginas de estouro logo depois
/// da página que estourou. Árvore achatada consistente.
#[allow(clippy::too_many_arguments)]
pub(super) fn montar_paginas(
    doc: &mut Document,
    paginas: &BTreeMap<u32, ObjectId>,
    finais: &[PaginaDoc],
    ids_finais: &[Option<ObjectId>],
    extras: Vec<PaginaExtra>,
    brancas: Vec<PaginaBranca>,
    fontes: &Fontes,
    textos: &Textos,
) -> Result<(), String> {
    let catalogo_id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .map_err(|_| textos.pdf_sem_catalogo.to_string())?;
    let catalogo = doc
        .get_object(catalogo_id)
        .and_then(|o| o.as_dict().cloned())
        .map_err(|_| textos.pdf_sem_catalogo.to_string())?;
    let pages_id = catalogo
        .get(b"Pages")
        .and_then(|o| o.as_reference())
        .map_err(|_| textos.pdf_sem_paginas.to_string())?;

    let mut extras_por_indice: BTreeMap<usize, Vec<ObjectId>> = BTreeMap::new();
    for extra in extras {
        let fluxo_id = fluxo_de(doc, extra.ops, textos)?;
        let recursos = recursos_com(doc, &extra.recursos_base, fontes, &extra.nomes_imagens);
        let mut pagina = Dictionary::new();
        pagina.set("Type", Object::Name(b"Page".to_vec()));
        pagina.set("Parent", Object::Reference(pages_id));
        pagina.set(
            "MediaBox",
            Object::Array(vec![
                real(0.0),
                real(0.0),
                real(extra.largura),
                real(extra.altura),
            ]),
        );
        if extra.caixa.rotacao != 0 {
            pagina.set("Rotate", Object::Integer(extra.caixa.rotacao));
        }
        pagina.set(
            "CropBox",
            Object::Array(vec![
                real(extra.caixa.crop.0),
                real(extra.caixa.crop.1),
                real(extra.caixa.crop.2),
                real(extra.caixa.crop.3),
            ]),
        );
        pagina.set("Resources", Object::Dictionary(recursos));
        pagina.set("Contents", Object::Reference(fluxo_id));
        let pagina_id = doc.add_object(Object::Dictionary(pagina));
        extras_por_indice
            .entry(extra.apos_indice)
            .or_default()
            .push(pagina_id);
    }

    let mut brancas_por_indice: BTreeMap<usize, ConteudoBranca> = BTreeMap::new();
    for (indice, (ops, imagens)) in brancas {
        brancas_por_indice.insert(indice, (ops, imagens));
    }

    let mut kids: Vec<Object> = Vec::new();
    for (indice, pagina_doc) in finais.iter().enumerate() {
        match pagina_doc.origem {
            Some(origem) => {
                // Duplicada tem objeto clonado próprio (ids_finais);
                // sem ele, cai no objeto da origem.
                let pagina_id = ids_finais
                    .get(indice)
                    .copied()
                    .flatten()
                    .unwrap_or_else(|| paginas[&((origem + 1) as u32)]);
                // Giro extra soma no /Rotate que a página já tinha.
                if pagina_doc.rotacao != 0 {
                    let caixa = conteudo::caixa_pagina(doc, pagina_id);
                    let giro = ((caixa.rotacao + pagina_doc.rotacao) % 360 + 360) % 360;
                    if let Ok(pagina) = doc.get_object_mut(pagina_id).and_then(|o| o.as_dict_mut())
                    {
                        pagina.set("Rotate", Object::Integer(giro));
                    }
                }
                kids.push(Object::Reference(pagina_id));
            }
            None => {
                let mut pagina = Dictionary::new();
                pagina.set("Type", Object::Name(b"Page".to_vec()));
                pagina.set("Parent", Object::Reference(pages_id));
                pagina.set(
                    "MediaBox",
                    Object::Array(vec![
                        real(0.0),
                        real(0.0),
                        real(pagina_doc.largura),
                        real(pagina_doc.altura),
                    ]),
                );
                pagina.set(
                    "CropBox",
                    Object::Array(vec![
                        real(0.0),
                        real(0.0),
                        real(pagina_doc.largura),
                        real(pagina_doc.altura),
                    ]),
                );
                if pagina_doc.rotacao != 0 {
                    pagina.set("Rotate", Object::Integer(pagina_doc.rotacao));
                }
                if let Some((ops, imagens)) = brancas_por_indice.remove(&indice) {
                    let fluxo_id = fluxo_de(doc, ops, textos)?;
                    let recursos = recursos_com(doc, &Dictionary::new(), fontes, &imagens);
                    pagina.set("Resources", Object::Dictionary(recursos));
                    pagina.set("Contents", Object::Reference(fluxo_id));
                }
                let pagina_id = doc.add_object(Object::Dictionary(pagina));
                kids.push(Object::Reference(pagina_id));
            }
        }
        if let Some(novas) = extras_por_indice.get(&indice) {
            for nova in novas {
                kids.push(Object::Reference(*nova));
            }
        }
    }
    let total = kids.len() as i64;
    for kid in &kids {
        if let Object::Reference(id) = kid
            && let Ok(pagina) = doc.get_object_mut(*id).and_then(|o| o.as_dict_mut())
        {
            pagina.set("Parent", Object::Reference(pages_id));
        }
    }
    let pages = doc
        .get_object_mut(pages_id)
        .and_then(|o| o.as_dict_mut())
        .map_err(|_| textos.lista_paginas_ilegivell.to_string())?;
    pages.set("Kids", Object::Array(kids));
    pages.set("Count", Object::Integer(total));
    Ok(())
}

/// Anotações da página reconstruída: as que estão abaixo de um
/// bloco editado descem junto; widget de campo que foi preenchido
/// (ou caixinha marcada) sai, porque o valor já está achatado no
/// desenho e o widget antigo duplicaria/apontaria errado.
pub(super) fn ajustar_anotacoes(
    doc: &mut Document,
    pagina_id: ObjectId,
    altura_pagina: f64,
    deslocamento: &dyn Fn(f64) -> f64,
    estado: &Estado,
    indice: usize,
) {
    let anotacoes = {
        let Ok(pagina) = doc.get_object(pagina_id).and_then(|o| o.as_dict()) else {
            return;
        };
        let Ok(bruto) = pagina.get(b"Annots") else {
            return;
        };
        match conteudo::resolver(doc, bruto).as_array() {
            Ok(itens) => itens.clone(),
            Err(_) => return,
        }
    };
    let preenchidos: Vec<Retangulo> = estado
        .campos
        .iter()
        .filter(|c| c.pagina == indice && !c.texto.is_empty())
        .map(|c| c.area)
        .chain(
            estado
                .caixinhas
                .iter()
                .filter(|c| c.pagina == indice && c.marcada)
                .map(|c| c.area),
        )
        .collect();
    let mut novas: Vec<Object> = Vec::new();
    for item in anotacoes {
        let dict = conteudo::dicionario(doc, &item);
        let rect = dict
            .get(b"Rect")
            .ok()
            .and_then(|r| conteudo::resolver(doc, r).as_array().ok().cloned())
            .filter(|v| v.len() == 4)
            .map(|v| {
                (
                    conteudo::numero(&v[0]),
                    conteudo::numero(&v[1]),
                    conteudo::numero(&v[2]),
                    conteudo::numero(&v[3]),
                )
            });
        let Some((x1, y1, x2, y2)) = rect else {
            novas.push(item);
            continue;
        };
        // Área na tela (topo-esquerda, coordenadas do conteúdo).
        let area = Retangulo::new(
            x1.min(x2),
            altura_pagina - y1.max(y2),
            (x2 - x1).abs(),
            (y2 - y1).abs(),
        );
        let eh_widget = dict
            .get(b"Subtype")
            .and_then(|o| o.as_name())
            .map(|n| n == b"Widget")
            .unwrap_or(false);
        if eh_widget
            && preenchidos.iter().any(|p| {
                (p.x - area.x).abs() < 6.0
                    && (p.y - area.y).abs() < 6.0
                    && (p.largura - area.largura).abs() < 12.0
            })
        {
            continue;
        }
        let delta = deslocamento(area.y);
        if delta.abs() < 0.5 {
            novas.push(item);
            continue;
        }
        // Desce delta: no PDF (y pra cima), subtrai.
        let novo_rect = Object::Array(vec![real(x1), real(y1 - delta), real(x2), real(y2 - delta)]);
        match &item {
            Object::Reference(id) => {
                if let Ok(alvo) = doc.get_object_mut(*id).and_then(|o| o.as_dict_mut()) {
                    alvo.set("Rect", novo_rect);
                }
                novas.push(item);
            }
            Object::Dictionary(d) => {
                let mut d = d.clone();
                d.set("Rect", novo_rect);
                novas.push(Object::Dictionary(d));
            }
            _ => novas.push(item),
        }
    }
    if let Ok(pagina) = doc.get_object_mut(pagina_id).and_then(|o| o.as_dict_mut()) {
        if novas.is_empty() {
            pagina.remove(b"Annots");
        } else {
            pagina.set("Annots", Object::Array(novas));
        }
    }
}

/// Remove objetos da lista que ninguém mais referencia (nem o
/// trailer, nem outro objeto). Referência em qualquer lugar
/// segura o objeto: na dúvida, fica.
pub(super) fn remover_orfaos(doc: &mut Document, candidatos: &[ObjectId]) {
    pub(super) fn referencia(objeto: &Object, alvo: ObjectId, profundidade: usize) -> bool {
        if profundidade > 32 {
            return true;
        }
        match objeto {
            Object::Reference(id) => *id == alvo,
            Object::Array(itens) => itens
                .iter()
                .any(|item| referencia(item, alvo, profundidade + 1)),
            Object::Dictionary(dict) => dict
                .iter()
                .any(|(_, valor)| referencia(valor, alvo, profundidade + 1)),
            Object::Stream(fluxo) => fluxo
                .dict
                .iter()
                .any(|(_, valor)| referencia(valor, alvo, profundidade + 1)),
            _ => false,
        }
    }
    for &candidato in candidatos {
        if doc
            .trailer
            .iter()
            .any(|(_, valor)| referencia(valor, candidato, 0))
        {
            continue;
        }
        let referenciado = doc
            .objects
            .iter()
            .any(|(id, objeto)| *id != candidato && referencia(objeto, candidato, 0));
        if !referenciado {
            doc.objects.remove(&candidato);
        }
    }
}
