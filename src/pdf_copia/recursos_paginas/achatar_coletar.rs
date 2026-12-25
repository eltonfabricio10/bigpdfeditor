//! Parte de `recursos_paginas.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

/// Depois de tirar o widget da página, o valor não pode
/// sobrar no formulário: `/V`/`/DV` do campo terminal e dos
/// widgets irmãos saem, a aparência (`/AP`) dos irmãos sai
/// (radio/senha/oculto incluídos — nada de valor antigo
/// extraível), campo sem widget nenhum sai da árvore
/// `/Fields` e o `/XFA` (que guarda os valores) sai junto.
/// O valor achatado no desenho é o único que fica.
pub(in super::super) fn achatar_campos_removidos(doc: &mut Document, removidos: &[WidgetRemovido]) {
    if removidos.is_empty() {
        return;
    }
    let ids_removidos: std::collections::HashSet<ObjectId> =
        removidos.iter().filter_map(|r| r.id).collect();
    // Campo terminal de cada widget removido: o próprio
    // widget quando ele é o campo (tem /FT ou /T), senão o
    // pai. Widget inline (sem id): procura campo com mesmo
    // /T e /Rect na árvore.
    let mut terminais: Vec<ObjectId> = Vec::new();
    for removido in removidos {
        let terminal = match removido.id {
            Some(id) => {
                if removido.dict.get(b"FT").is_ok() || removido.dict.get(b"T").is_ok() {
                    Some(id)
                } else {
                    removido
                        .dict
                        .get(b"Parent")
                        .and_then(|p| p.as_reference())
                        .ok()
                        .or(Some(id))
                }
            }
            None => campo_inline_correspondente(doc, &removido.dict),
        };
        if let Some(id) = terminal
            && !terminais.contains(&id)
        {
            terminais.push(id);
        }
    }
    // Limpa valor/aparência do terminal e dos widgets irmãos.
    let mut campos_sem_widget: std::collections::HashSet<ObjectId> =
        std::collections::HashSet::new();
    for terminal in &terminais {
        let dict = doc
            .get_object(*terminal)
            .and_then(|o| o.as_dict().cloned())
            .unwrap_or_default();
        let filhos: Vec<ObjectId> = dict
            .get(b"Kids")
            .ok()
            .and_then(|k| conteudo::resolver(doc, k).as_array().ok().cloned())
            .map(|itens| {
                itens
                    .iter()
                    .filter_map(|item| item.as_reference().ok())
                    .collect()
            })
            .unwrap_or_default();
        let restantes: Vec<ObjectId> = filhos
            .iter()
            .copied()
            .filter(|id| !ids_removidos.contains(id))
            .collect();
        for id in std::iter::once(*terminal).chain(restantes.iter().copied()) {
            if let Ok(alvo) = doc.get_object_mut(id).and_then(|o| o.as_dict_mut()) {
                alvo.remove(b"V");
                alvo.remove(b"DV");
                alvo.remove(b"I");
                if id != *terminal {
                    alvo.remove(b"AP");
                    alvo.remove(b"AS");
                }
            }
        }
        // Atualiza /Kids do terminal sem os widgets removidos.
        if !filhos.is_empty()
            && let Ok(alvo) = doc.get_object_mut(*terminal).and_then(|o| o.as_dict_mut())
        {
            if restantes.is_empty() {
                alvo.remove(b"Kids");
            } else {
                alvo.set(
                    "Kids",
                    Object::Array(restantes.iter().map(|id| Object::Reference(*id)).collect()),
                );
            }
        }
        let eh_widget = dict
            .get(b"Subtype")
            .and_then(|o| o.as_name())
            .map(|n| n == b"Widget")
            .unwrap_or(false);
        if ids_removidos.contains(terminal) || (eh_widget && restantes.is_empty()) {
            campos_sem_widget.insert(*terminal);
        } else if !filhos.is_empty() && restantes.is_empty() {
            // Terminal só tinha os widgets removidos: sem
            // aparência nenhuma, o campo sai da árvore.
            campos_sem_widget.insert(*terminal);
        }
    }
    // Poda a árvore /Fields e tira o /XFA.
    let Some(catalogo_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()).ok() else {
        return;
    };
    let acroform_ref = doc
        .get_object(catalogo_id)
        .and_then(|o| o.as_dict())
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok().cloned());
    let Some(acroform_ref) = acroform_ref else {
        return;
    };
    let mut acroform = conteudo::dicionario(doc, &acroform_ref);
    acroform.remove(b"XFA");
    if let Ok(campos) = acroform.get(b"Fields").cloned()
        && let Ok(itens) = conteudo::resolver(doc, &campos).as_array().cloned()
    {
        let podados = podar_campos(doc, &itens, &campos_sem_widget, &ids_removidos, 0);
        if podados.is_empty() {
            acroform.remove(b"Fields");
        } else {
            acroform.set("Fields", Object::Array(podados));
        }
    }
    match acroform_ref {
        Object::Reference(id) => {
            doc.objects.insert(id, Object::Dictionary(acroform));
        }
        _ => {
            if let Ok(catalogo) = doc
                .get_object_mut(catalogo_id)
                .and_then(|o| o.as_dict_mut())
            {
                catalogo.set("AcroForm", Object::Dictionary(acroform));
            }
        }
    }
}

/// Campo da árvore com mesmo /T e /Rect de um widget inline
/// removido (o inline não tem id pra seguir).
pub(super) fn campo_inline_correspondente(doc: &Document, widget: &Dictionary) -> Option<ObjectId> {
    let nome = widget.get(b"T").ok().cloned();
    let rect = widget.get(b"Rect").ok().cloned();
    if nome.is_none() && rect.is_none() {
        return None;
    }
    fn procurar(
        doc: &Document,
        objeto: &Object,
        nome: &Option<Object>,
        rect: &Option<Object>,
        profundidade: usize,
    ) -> Option<ObjectId> {
        if profundidade > 32 {
            return None;
        }
        let dict = conteudo::dicionario(doc, objeto);
        let casa_nome = nome
            .as_ref()
            .map(|n| dict.get(b"T").ok() == Some(n))
            .unwrap_or(true);
        let casa_rect = rect
            .as_ref()
            .map(|r| dict.get(b"Rect").ok() == Some(r))
            .unwrap_or(true);
        if casa_nome
            && casa_rect
            && let Object::Reference(id) = objeto
        {
            return Some(*id);
        }
        if let Ok(filhos) = dict.get(b"Kids")
            && let Ok(itens) = conteudo::resolver(doc, filhos).as_array()
        {
            for filho in itens {
                if let Some(id) = procurar(doc, filho, nome, rect, profundidade + 1) {
                    return Some(id);
                }
            }
        }
        None
    }
    let catalogo = catalogo(doc)?;
    let acroform = conteudo::dicionario(doc, catalogo.get(b"AcroForm").ok()?);
    let campos = conteudo::resolver(doc, acroform.get(b"Fields").ok()?)
        .as_array()
        .ok()?
        .clone();
    campos
        .iter()
        .find_map(|item| procurar(doc, item, &nome, &rect, 0))
}

/// Poda recursiva da árvore de campos: campo sem widget e
/// widget removido saem; pai cujos filhos saíram todos
/// também sai (senão o `/V` dele sobrava extraível).
pub(super) fn podar_campos(
    doc: &mut Document,
    itens: &[Object],
    campos_sem_widget: &std::collections::HashSet<ObjectId>,
    ids_removidos: &std::collections::HashSet<ObjectId>,
    profundidade: usize,
) -> Vec<Object> {
    if profundidade > 32 {
        return itens.to_vec();
    }
    let mut saida = Vec::new();
    for item in itens {
        if let Object::Reference(id) = item
            && (campos_sem_widget.contains(id) || ids_removidos.contains(id))
        {
            continue;
        }
        let dict = conteudo::dicionario(doc, item);
        if let Ok(filhos) = dict.get(b"Kids").cloned()
            && let Ok(filhos_itens) = conteudo::resolver(doc, &filhos).as_array().cloned()
            && !filhos_itens.is_empty()
        {
            let podados = podar_campos(
                doc,
                &filhos_itens,
                campos_sem_widget,
                ids_removidos,
                profundidade + 1,
            );
            if podados.is_empty() {
                continue;
            }
            match item {
                Object::Reference(id) => {
                    if let Ok(alvo) = doc.get_object_mut(*id).and_then(|o| o.as_dict_mut()) {
                        alvo.set("Kids", Object::Array(podados));
                    }
                    saida.push(item.clone());
                }
                Object::Dictionary(d) => {
                    let mut d = d.clone();
                    d.set("Kids", Object::Array(podados));
                    saida.push(Object::Dictionary(d));
                }
                outro => saida.push(outro.clone()),
            }
        } else {
            saida.push(item.clone());
        }
    }
    saida
}

/// Coleta de lixo da cópia: página excluída não deixa órfão
/// recuperável. Primeiro corta as referências que segurariam
/// a página excluída viva (campo/widget com `/P` nela,
/// destino de outline/link, árvore de estrutura, nomes),
/// depois remove todo objeto inalcançável a partir do
/// trailer. Objeto compartilhado com página que fica é
/// alcançável e continua — só o órfão sai.
pub(in super::super) fn coletar_lixo(doc: &mut Document, paginas_excluidas: &[ObjectId]) {
    if !paginas_excluidas.is_empty() {
        let mut condenados: std::collections::HashSet<ObjectId> =
            paginas_excluidas.iter().copied().collect();
        // Anotação/widget cuja página é a excluída, e campo
        // cujos filhos condenaram todos (propaga até estabilizar).
        loop {
            let mut novos: Vec<ObjectId> = Vec::new();
            for (id, objeto) in &doc.objects {
                if condenados.contains(id) {
                    continue;
                }
                let Ok(dict) = objeto.as_dict() else {
                    continue;
                };
                let pagina_morta = dict
                    .get(b"P")
                    .and_then(|p| p.as_reference())
                    .map(|p| condenados.contains(&p))
                    .unwrap_or(false);
                let filhos_mortos = dict
                    .get(b"Kids")
                    .ok()
                    .and_then(|k| conteudo::resolver(doc, k).as_array().ok().cloned())
                    .map(|itens| {
                        !itens.is_empty()
                            && itens.iter().all(|item| {
                                item.as_reference()
                                    .map(|filho| condenados.contains(&filho))
                                    .unwrap_or(false)
                            })
                    })
                    .unwrap_or(false)
                    // /Kids de página (árvore de páginas) não
                    // condena o nó por esse caminho.
                    && dict
                        .get(b"Type")
                        .and_then(|t| t.as_name())
                        .map(|n| n != b"Pages")
                        .unwrap_or(true);
                if pagina_morta || filhos_mortos {
                    novos.push(*id);
                }
            }
            if novos.is_empty() {
                break;
            }
            condenados.extend(novos);
        }
        cortar_referencias_catalogo(doc, &condenados);
        // Varredura genérica: entrada de dicionário ou item de
        // array que aponta pra condenado (ou destino
        // `[página …]`) sai. Cada objeto é varrido por si;
        // referência não é seguida (sem ciclo).
        fn destino_condenado(
            objeto: &Object,
            condenados: &std::collections::HashSet<ObjectId>,
        ) -> bool {
            match objeto {
                Object::Reference(id) => condenados.contains(id),
                Object::Array(itens) => matches!(
                    itens.first(),
                    Some(Object::Reference(id)) if condenados.contains(id)
                ),
                _ => false,
            }
        }
        fn varrer(
            objeto: &mut Object,
            condenados: &std::collections::HashSet<ObjectId>,
            profundidade: usize,
        ) {
            if profundidade > 32 {
                return;
            }
            match objeto {
                Object::Dictionary(dict) => {
                    let chaves: Vec<Vec<u8>> = dict
                        .iter()
                        .filter(|(_, valor)| destino_condenado(valor, condenados))
                        .map(|(chave, _)| chave.clone())
                        .collect();
                    for chave in chaves {
                        dict.remove(&chave);
                    }
                    for (_, valor) in dict.iter_mut() {
                        varrer(valor, condenados, profundidade + 1);
                    }
                }
                Object::Array(itens) => {
                    itens.retain(|item| !destino_condenado(item, condenados));
                    for item in itens.iter_mut() {
                        varrer(item, condenados, profundidade + 1);
                    }
                }
                Object::Stream(fluxo) => {
                    let mut dict = Object::Dictionary(std::mem::take(&mut fluxo.dict));
                    varrer(&mut dict, condenados, profundidade + 1);
                    if let Object::Dictionary(dict) = dict {
                        fluxo.dict = dict;
                    }
                }
                _ => {}
            }
        }
        let ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
        for id in ids {
            if condenados.contains(&id) {
                continue;
            }
            if let Some(objeto) = doc.objects.get_mut(&id) {
                varrer(objeto, &condenados, 0);
            }
        }
        let mut trailer = Object::Dictionary(std::mem::take(&mut doc.trailer));
        varrer(&mut trailer, &condenados, 0);
        if let Object::Dictionary(dict) = trailer {
            doc.trailer = dict;
        }
    }
    doc.prune_objects();
}
