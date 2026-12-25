//! Parte de `recursos_paginas.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

/// Monta a lista final de páginas: ordem do estado (girar =
/// /Rotate somado, apagar = fora da lista, em branco = página
/// nova do mesmo tamanho), com as páginas de estouro logo depois
/// da página que estourou. Árvore achatada consistente.
#[allow(clippy::too_many_arguments)]
pub(in super::super) fn montar_paginas(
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

/// `/FT` do campo, herdado da cadeia de `/Parent` (widget de
/// assinatura costuma não ter `/FT` próprio: ele mora no
/// campo pai, e olhar só o widget não via a assinatura).
pub(in super::super) fn tipo_campo(doc: &Document, dict: &Dictionary) -> Option<Vec<u8>> {
    let mut atual = dict.clone();
    for _ in 0..16 {
        if let Ok(nome) = atual.get(b"FT").and_then(|o| o.as_name()) {
            return Some(nome.to_vec());
        }
        match atual.get(b"Parent") {
            Ok(pai) => atual = conteudo::dicionario(doc, pai),
            Err(_) => return None,
        }
    }
    None
}

/// Dicionário do catálogo, se der pra ler.
pub(in super::super) fn catalogo(doc: &Document) -> Option<Dictionary> {
    let id = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .ok()?;
    doc.get_object(id).and_then(|o| o.as_dict().cloned()).ok()
}

/// Original tem assinatura digital? Widget nas páginas
/// (com `/FT` herdado) ou campo `/Sig` na árvore do
/// AcroForm, mesmo sem widget visível.
pub(in super::super) fn tem_assinatura_digital(
    doc: &Document,
    paginas: &BTreeMap<u32, ObjectId>,
) -> bool {
    let nas_paginas = paginas.values().any(|pagina_id| {
        let Ok(pagina) = doc.get_object(*pagina_id).and_then(|o| o.as_dict()) else {
            return false;
        };
        let Ok(anotacoes) = pagina.get(b"Annots") else {
            return false;
        };
        let Ok(itens) = conteudo::resolver(doc, anotacoes).as_array() else {
            return false;
        };
        itens.iter().any(|item| {
            tipo_campo(doc, &conteudo::dicionario(doc, item)).as_deref() == Some(b"Sig")
        })
    });
    if nas_paginas {
        return true;
    }
    fn campo_assinatura(
        doc: &Document,
        objeto: &Object,
        herdado: Option<&[u8]>,
        profundidade: usize,
        visitados: &mut std::collections::HashSet<ObjectId>,
    ) -> bool {
        if profundidade > 32 {
            return false;
        }
        if let Object::Reference(id) = objeto
            && !visitados.insert(*id)
        {
            return false;
        }
        let dict = conteudo::dicionario(doc, objeto);
        let tipo = dict
            .get(b"FT")
            .and_then(|o| o.as_name())
            .map(|n| n.to_vec())
            .ok()
            .or_else(|| herdado.map(|n| n.to_vec()));
        if tipo.as_deref() == Some(b"Sig") {
            return true;
        }
        if let Ok(filhos) = dict.get(b"Kids")
            && let Ok(itens) = conteudo::resolver(doc, filhos).as_array()
        {
            return itens.iter().any(|filho| {
                campo_assinatura(doc, filho, tipo.as_deref(), profundidade + 1, visitados)
            });
        }
        false
    }
    let Some(catalogo) = catalogo(doc) else {
        return false;
    };
    let Ok(acroform) = catalogo.get(b"AcroForm") else {
        return false;
    };
    let acroform = conteudo::dicionario(doc, acroform);
    let Ok(campos) = acroform.get(b"Fields") else {
        return false;
    };
    let Ok(itens) = conteudo::resolver(doc, campos).as_array() else {
        return false;
    };
    let mut visitados = std::collections::HashSet::new();
    itens
        .iter()
        .any(|item| campo_assinatura(doc, item, None, 0, &mut visitados))
}

/// Widget removido ao achatar um campo preenchido: id (se
/// indireto) e o dicionário como estava, pra limpar o campo
/// no AcroForm depois.
pub(in super::super) struct WidgetRemovido {
    pub id: Option<ObjectId>,
    pub dict: Dictionary,
}

/// Anotações da página: as que estão abaixo de um bloco
/// editado descem junto; widget de campo preenchido (ou
/// caixinha marcada/digitada, ou campo apagado/movido) sai,
/// porque o valor já está achatado no desenho e o widget
/// antigo duplicava o valor (aparência + `/V` extraível).
/// Vale em qualquer salvamento — antes só na página
/// reconstruída, e preencher simples deixava o widget.
/// Widget de assinatura nunca sai por aqui.
pub(in super::super) fn ajustar_anotacoes(
    doc: &mut Document,
    pagina_id: ObjectId,
    altura_pagina: f64,
    deslocamento: &dyn Fn(f64) -> f64,
    estado: &Estado,
    indice: usize,
) -> Vec<WidgetRemovido> {
    let mut removidos = Vec::new();
    let anotacoes = {
        let Ok(pagina) = doc.get_object(pagina_id).and_then(|o| o.as_dict()) else {
            return removidos;
        };
        let Ok(bruto) = pagina.get(b"Annots") else {
            return removidos;
        };
        match conteudo::resolver(doc, bruto).as_array() {
            Ok(itens) => itens.clone(),
            Err(_) => return removidos,
        }
    };
    // Áreas achatadas nesta página: campo cuja linha original
    // é daqui e que foi desenhado (texto não vazio, mesmo sem
    // mudar — o overlay desenha) ou apagado/mudado; caixinha
    // marcada ou com texto digitado.
    let preenchidos: Vec<Retangulo> = estado
        .campos
        .iter()
        .filter(|c| {
            c.pagina_original == indice
                && (c.apagado || !c.texto.is_empty() || c.texto != c.texto_original)
        })
        .map(|c| c.area)
        .chain(
            estado
                .caixinhas
                .iter()
                .filter(|c| c.pagina == indice && (c.marcada || !c.texto.is_empty()))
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
        // Área em coordenadas do conteúdo (topo-esquerda).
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
        let eh_assinatura = tipo_campo(doc, &dict).as_deref() == Some(b"Sig");
        // Casa pela sobreposição/centro, não por x/y/largura
        // exatos: página rotacionada/recortada troca largura
        // e altura da área do campo em relação ao /Rect.
        let casa = preenchidos.iter().any(|p| {
            let menor = p.area().min(area.area()).max(1.0);
            p.sobreposicao(&area) > menor * 0.35
                || ((p.x + p.largura / 2.0) - (area.x + area.largura / 2.0)).abs() < 6.0
                    && ((p.y + p.altura / 2.0) - (area.y + area.altura / 2.0)).abs() < 6.0
        });
        if eh_widget && !eh_assinatura && casa {
            removidos.push(WidgetRemovido {
                id: match &item {
                    Object::Reference(id) => Some(*id),
                    _ => None,
                },
                dict: dict.clone(),
            });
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
    removidos
}
