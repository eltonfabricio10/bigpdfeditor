//! Parte de `recursos_paginas.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

/// Referências do catálogo que segurariam página excluída:
/// outline/estrutura/nomes que apontam pra ela saem (perder
/// o índice é melhor que vazar a página), destino inicial e
/// ações idem, `/XFA` sai se campo condenado existia.
pub(super) fn cortar_referencias_catalogo(
    doc: &mut Document,
    condenados: &std::collections::HashSet<ObjectId>,
) {
    fn referencia_condenado(
        doc: &Document,
        objeto: &Object,
        condenados: &std::collections::HashSet<ObjectId>,
        visitados: &mut std::collections::HashSet<ObjectId>,
        profundidade: usize,
    ) -> bool {
        if profundidade > 32 {
            return false;
        }
        match objeto {
            Object::Reference(id) => {
                if condenados.contains(id) {
                    return true;
                }
                if !visitados.insert(*id) {
                    return false;
                }
                match doc.get_object(*id) {
                    Ok(alvo) => {
                        referencia_condenado(doc, alvo, condenados, visitados, profundidade + 1)
                    }
                    Err(_) => false,
                }
            }
            Object::Dictionary(dict) => dict.iter().any(|(_, valor)| {
                referencia_condenado(doc, valor, condenados, visitados, profundidade + 1)
            }),
            Object::Array(itens) => itens.iter().any(|item| {
                referencia_condenado(doc, item, condenados, visitados, profundidade + 1)
            }),
            Object::Stream(fluxo) => fluxo.dict.iter().any(|(_, valor)| {
                referencia_condenado(doc, valor, condenados, visitados, profundidade + 1)
            }),
            _ => false,
        }
    }
    let Some(catalogo_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()).ok() else {
        return;
    };
    let catalogo_dict = doc
        .get_object(catalogo_id)
        .and_then(|o| o.as_dict().cloned())
        .unwrap_or_default();
    let mut remover: Vec<&[u8]> = Vec::new();
    for chave in [
        b"Outlines".as_slice(),
        b"StructTreeRoot".as_slice(),
        b"OpenAction".as_slice(),
        b"AA".as_slice(),
    ] {
        if let Ok(valor) = catalogo_dict.get(chave)
            && referencia_condenado(
                doc,
                valor,
                condenados,
                &mut std::collections::HashSet::new(),
                0,
            )
        {
            remover.push(chave);
        }
    }
    // /Names: só a subárvore /Dests que aponta pra excluída
    // sai; anexo embutido e resto ficam.
    if let Ok(nomes_ref) = catalogo_dict.get(b"Names").cloned() {
        let mut nomes = conteudo::dicionario(doc, &nomes_ref);
        if let Ok(dests) = nomes.get(b"Dests").cloned()
            && referencia_condenado(
                doc,
                &dests,
                condenados,
                &mut std::collections::HashSet::new(),
                0,
            )
        {
            nomes.remove(b"Dests");
            match nomes_ref {
                Object::Reference(id) => {
                    doc.objects.insert(id, Object::Dictionary(nomes));
                }
                _ => {
                    if let Ok(catalogo) = doc
                        .get_object_mut(catalogo_id)
                        .and_then(|o| o.as_dict_mut())
                    {
                        catalogo.set("Names", Object::Dictionary(nomes));
                    }
                }
            }
        }
    }
    // /Dests direto do catálogo: entrada por entrada.
    if let Ok(dests_ref) = catalogo_dict.get(b"Dests").cloned() {
        let mut dests = conteudo::dicionario(doc, &dests_ref);
        let chaves: Vec<Vec<u8>> = dests
            .iter()
            .filter(|(_, valor)| {
                referencia_condenado(
                    doc,
                    valor,
                    condenados,
                    &mut std::collections::HashSet::new(),
                    0,
                )
            })
            .map(|(chave, _)| chave.clone())
            .collect();
        for chave in chaves {
            dests.remove(&chave);
        }
        match dests_ref {
            Object::Reference(id) => {
                doc.objects.insert(id, Object::Dictionary(dests));
            }
            _ => {
                if let Ok(catalogo) = doc
                    .get_object_mut(catalogo_id)
                    .and_then(|o| o.as_dict_mut())
                {
                    catalogo.set("Dests", Object::Dictionary(dests));
                }
            }
        }
    }
    // Campo condenado: /XFA guarda valor de campo, sai junto.
    if let Ok(acroform_ref) = catalogo_dict.get(b"AcroForm").cloned() {
        let mut acroform = conteudo::dicionario(doc, &acroform_ref);
        if acroform.get(b"XFA").is_ok()
            && acroform
                .get(b"Fields")
                .map(|campos| {
                    referencia_condenado(
                        doc,
                        campos,
                        condenados,
                        &mut std::collections::HashSet::new(),
                        0,
                    )
                })
                .unwrap_or(false)
        {
            acroform.remove(b"XFA");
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
    }
    if !remover.is_empty()
        && let Ok(catalogo) = doc
            .get_object_mut(catalogo_id)
            .and_then(|o| o.as_dict_mut())
    {
        let tirou_outline = remover.contains(&b"Outlines".as_slice());
        let tirou_estrutura = remover.contains(&b"StructTreeRoot".as_slice());
        for chave in remover {
            catalogo.remove(chave);
        }
        if tirou_outline {
            catalogo.remove(b"PageMode");
        }
        if tirou_estrutura {
            catalogo.remove(b"MarkInfo");
        }
    }
}

/// Resultado de limpar texto de um Form XObject: recurso
/// novo (clone sem o texto) pra invocar no lugar do antigo.
pub(in super::super) struct FormLimpo {
    pub nome_novo: String,
    pub id: ObjectId,
}

/// Remove do Form XObject invocado pelo grupo o texto que
/// cai nas áreas editadas/apagadas. Sem isso, editar texto
/// que mora dentro de form só cobria de branco e redesenhava
/// por cima: o original continuava extraível sob a cobertura
/// e duplicava ao reabrir a cópia. O form original não é
/// tocado (pode ser compartilhado com outra página): entra
/// um clone sem o texto. Texto sobreposto que não dá pra
/// remover com segurança (grupo atravessando a área) é erro
/// claro, nunca cobertura silenciosa.
#[allow(clippy::too_many_arguments)]
pub(in super::super) fn limpar_texto_form(
    doc: &mut Document,
    recursos_pagina: &Dictionary,
    grupo: &Grupo,
    areas: &[Retangulo],
    empurroes: &[(Retangulo, f64)],
    altura_pagina: f64,
    nomes_ocupados: &mut std::collections::HashSet<String>,
    indice_pagina: usize,
) -> Result<Option<FormLimpo>, String> {
    let Some(recurso) = grupo.recurso.as_deref() else {
        return Ok(None);
    };
    let xobjects = recursos_pagina
        .get(b"XObject")
        .map(|x| conteudo::dicionario(doc, x))
        .unwrap_or_default();
    let Ok(objeto) = xobjects.get(recurso.as_bytes()) else {
        return Ok(None);
    };
    let Ok(fluxo) = conteudo::resolver(doc, objeto).as_stream().cloned() else {
        return Ok(None);
    };
    // CTM vigente na invocação (ops do grupo até o Do).
    let mut ctm = grupo.ctm;
    let mut pilha: Vec<conteudo::Matriz> = Vec::new();
    for op in &grupo.ops {
        match op.operator.as_str() {
            "q" => pilha.push(ctm),
            "Q" => ctm = pilha.pop().unwrap_or(ctm),
            "cm" => ctm = conteudo::compor(&ctm, &conteudo::matriz_de(op)),
            "Do" => break,
            _ => {}
        }
    }
    let total = conteudo::compor(&ctm, &matriz_form(doc, &fluxo));
    let Some(novo_fluxo) = limpar_fluxo_form(
        doc,
        fluxo,
        recursos_pagina,
        &total,
        areas,
        empurroes,
        altura_pagina,
        0,
    )?
    else {
        return Ok(None);
    };
    let nome_novo = nome_livre(
        nomes_ocupados,
        &format!("BPEFORM{indice_pagina}_{}", grupo.ordem),
    );
    let id = doc.add_object(Object::Stream(novo_fluxo));
    Ok(Some(FormLimpo { nome_novo, id }))
}

pub(super) fn matriz_form(doc: &Document, fluxo: &Stream) -> conteudo::Matriz {
    fluxo
        .dict
        .get(b"Matrix")
        .ok()
        .and_then(|m| conteudo::resolver(doc, m).as_array().ok().cloned())
        .filter(|v| v.len() == 6)
        .map(|v| {
            [
                conteudo::numero(&v[0]),
                conteudo::numero(&v[1]),
                conteudo::numero(&v[2]),
                conteudo::numero(&v[3]),
                conteudo::numero(&v[4]),
                conteudo::numero(&v[5]),
            ]
        })
        .unwrap_or(conteudo::IDENTIDADE)
}

/// Limpa um fluxo de form (recursivo nos forms aninhados).
/// `total` leva coordenadas do form pras da página (conteúdo,
/// y pra cima). Devolve o fluxo novo, ou `None` se nenhum
/// texto das áreas morava aqui.
#[allow(clippy::too_many_arguments)]
pub(super) fn limpar_fluxo_form(
    doc: &mut Document,
    fluxo: Stream,
    recursos_pai: &Dictionary,
    total: &conteudo::Matriz,
    areas: &[Retangulo],
    empurroes: &[(Retangulo, f64)],
    altura_pagina: f64,
    profundidade: usize,
) -> Result<Option<Stream>, String> {
    if profundidade > 4 {
        return Err("texto dentro de formulário aninhado demais".to_string());
    }
    let Some(inversa) = conteudo::inversa_matriz(total) else {
        return Err("formulário com matriz sem inversa".to_string());
    };
    let bytes = conteudo::descomprimir_fluxo_conteudo(&fluxo)
        .map_err(|_| "conteúdo de formulário ilegível".to_string())?;
    let recursos_form = match fluxo.dict.get(b"Resources") {
        Ok(recursos) => conteudo::dicionario(doc, recursos),
        Err(_) => recursos_pai.clone(),
    };
    let mut xobjects = recursos_form
        .get(b"XObject")
        .map(|x| conteudo::dicionario(doc, x))
        .unwrap_or_default();
    let ocupados: std::collections::HashSet<String> = xobjects
        .iter()
        .map(|(nome, _)| String::from_utf8_lossy(nome).to_string())
        .collect();
    let extracao = crate::imagem_inline::extrair(&bytes, &ocupados).map_err(|e| e.to_string())?;
    let conteudo_fluxo = Content::decode(&extracao.conteudo).map_err(|e| e.to_string())?;
    conteudo::validar_operacoes(&conteudo_fluxo.operations)?;
    // Referência de topo pras áreas dos grupos: o topo do
    // BBox (sem BBox, zero — consistente dos dois lados).
    let topo_bbox = fluxo
        .dict
        .get(b"BBox")
        .ok()
        .and_then(|b| conteudo::resolver(doc, b).as_array().ok().cloned())
        .filter(|v| v.len() == 4)
        .map(|v| conteudo::numero(&v[3]))
        .unwrap_or(0.0);
    let grupos = conteudo::agrupar(
        &conteudo_fluxo.operations,
        topo_bbox,
        doc,
        &xobjects,
        &extracao.imagens,
    );
    // Áreas editadas (página, topo-esquerda) nas coordenadas
    // do form (topo = topo do BBox).
    let areas_form: Vec<Retangulo> = areas
        .iter()
        .map(|area| {
            let cantos = [
                (area.x, altura_pagina - area.y),
                (area.direita(), altura_pagina - area.y),
                (area.x, altura_pagina - area.baixo()),
                (area.direita(), altura_pagina - area.baixo()),
            ];
            let mut min_x = f64::MAX;
            let mut max_x = f64::MIN;
            let mut min_y = f64::MAX;
            let mut max_y = f64::MIN;
            for (x, y) in cantos {
                let fx = inversa[0] * x + inversa[2] * y + inversa[4];
                let fy = inversa[1] * x + inversa[3] * y + inversa[5];
                min_x = min_x.min(fx);
                max_x = max_x.max(fx);
                min_y = min_y.min(fy);
                max_y = max_y.max(fy);
            }
            Retangulo::new(min_x, topo_bbox - max_y, max_x - min_x, max_y - min_y)
        })
        .collect();
    let sobrepoe = |area: &Retangulo| areas_form.iter().any(|alvo| area.sobreposicao(alvo) > 0.5);
    // Cortes de empurrão (pé do bloco editado, página)
    // nas coordenadas do form: grupo abaixo do corte
    // desce o delta, convertido pra unidade do form.
    let escala_y = total[3].abs().max(0.0001);
    let cortes: Vec<(f64, f64)> = empurroes
        .iter()
        .map(|(area, delta)| {
            // Mesmo caminho das áreas: cantos da página
            // pras coordenadas do form.
            let cantos = [
                (area.x, altura_pagina - area.y),
                (area.direita(), altura_pagina - area.y),
                (area.x, altura_pagina - area.baixo()),
                (area.direita(), altura_pagina - area.baixo()),
            ];
            let mut min_y = f64::MAX;
            let mut max_y = f64::MIN;
            for (x, y) in cantos {
                let fy = inversa[1] * x + inversa[3] * y + inversa[5];
                min_y = min_y.min(fy);
                max_y = max_y.max(fy);
            }
            let _ = min_y;
            // y do form cresce pra cima: corte é o topo
            // da área editada nessas coordenadas.
            (topo_bbox - max_y, delta / escala_y)
        })
        .collect();
    let deslocamento_form = |area: &Retangulo| -> f64 {
        cortes
            .iter()
            .filter(|(corte, _)| area.baixo() <= *corte + 2.0)
            .map(|(_, delta)| *delta)
            .sum()
    };
    let mut ops_finais: Vec<Operation> = Vec::new();
    let mut removeu = false;
    let mut recursos_novos = recursos_form.clone();
    for mut grupo in grupos {
        match grupo.tipo {
            Tipo::Texto => {
                if let Some(area) = grupo.area
                    && sobrepoe(&area)
                {
                    let centro = (area.x + area.largura / 2.0, area.y + area.altura / 2.0);
                    let (mut razao_grupo, mut razao_alvo) = (0.0f64, 0.0f64);
                    for alvo in &areas_form {
                        let sobre = area.sobreposicao(alvo);
                        if area.area() > 0.0 {
                            razao_grupo = razao_grupo.max(sobre / area.area());
                        }
                        if alvo.area() > 0.0 {
                            razao_alvo = razao_alvo.max(sobre / alvo.area());
                        }
                    }
                    // Dono pela BASE da linha: a caixa do
                    // grupo (base −0,85 corpo, altura 1,15)
                    // desloca da caixa da tinta, e a linha
                    // vizinha sobrepunha a área até mais que
                    // a dona (caligrafia dos Poemas). Base do
                    // dono cai do topo da tinta até 0,25 corpo
                    // abaixo do pé (caligrafia: base perto do
                    // topo medido); vizinha fica fora.
                    let base_grupo = area.y + area.altura * (0.85 / 1.15);
                    let tamanho_grupo = grupo.tamanho_fonte.max(1.0);
                    let base_dona = areas_form.iter().any(|alvo| {
                        base_grupo >= alvo.y - tamanho_grupo * 0.15
                            && base_grupo <= alvo.baixo() + tamanho_grupo * 0.25
                            && centro.0 >= alvo.x - tamanho_grupo
                            && centro.0 <= alvo.direita() + tamanho_grupo
                    });
                    let removivel = base_dona
                        || areas_form
                            .iter()
                            .any(|alvo| alvo.expandido(4.0).contem(centro.0, centro.1))
                            && razao_grupo >= 0.5;
                    if !removivel {
                        // Linha vizinha (base fora da faixa) ou
                        // tinta encostando na borda: mantém o
                        // grupo, não é atravessamento — salvar
                        // os Poemas p3 falhava inteiro por isso.
                        let base_vizinha = areas_form.iter().all(|alvo| {
                            base_grupo < alvo.y - tamanho_grupo * 0.15
                                || base_grupo > alvo.baixo() + tamanho_grupo * 0.25
                        });
                        if base_vizinha || (razao_grupo < 0.15 && razao_alvo < 0.25) {
                            ops_finais.extend(grupo.ops.iter().cloned());
                            continue;
                        }
                        return Err(
                            "texto dentro de formulário atravessa a área editada".to_string()
                        );
                    }
                    removeu = true;
                    ops_finais.extend(ops_estruturais(&grupo));
                    continue;
                }
            }
            Tipo::Formulario => {
                let sobreposto = grupo.area.map(|a| sobrepoe(&a)).unwrap_or(true);
                if sobreposto
                    && let Some(recurso) = grupo.recurso.clone()
                    && let Ok(objeto) = xobjects.get(recurso.as_bytes())
                    && let Ok(aninhado) = conteudo::resolver(doc, objeto).as_stream().cloned()
                {
                    let mut ctm = grupo.ctm;
                    let mut pilha: Vec<conteudo::Matriz> = Vec::new();
                    for op in &grupo.ops {
                        match op.operator.as_str() {
                            "q" => pilha.push(ctm),
                            "Q" => ctm = pilha.pop().unwrap_or(ctm),
                            "cm" => ctm = conteudo::compor(&ctm, &conteudo::matriz_de(op)),
                            "Do" => break,
                            _ => {}
                        }
                    }
                    let total_aninhado = conteudo::compor(
                        total,
                        &conteudo::compor(&ctm, &matriz_form(doc, &aninhado)),
                    );
                    if let Some(novo_aninhado) = limpar_fluxo_form(
                        doc,
                        aninhado,
                        &recursos_form,
                        &total_aninhado,
                        areas,
                        empurroes,
                        altura_pagina,
                        profundidade + 1,
                    )? {
                        let nome_novo = format!("BPEFORM{}", grupo.ordem);
                        let mut nome = nome_novo.clone();
                        let mut n = 1;
                        while xobjects.get(nome.as_bytes()).is_ok() {
                            nome = format!("{nome_novo}_{n}");
                            n += 1;
                        }
                        let id = doc.add_object(Object::Stream(novo_aninhado));
                        xobjects.set(nome.as_str(), Object::Reference(id));
                        recursos_novos.set("XObject", Object::Dictionary(xobjects.clone()));
                        for op in grupo.ops.iter_mut() {
                            if op.operator == "Do" {
                                op.operands = vec![Object::Name(nome.as_bytes().to_vec())];
                            }
                        }
                        removeu = true;
                    }
                }
            }
            Tipo::Imagem => {
                // Imagem inline do form vira XObject no clone,
                // com os mesmos bytes/filtro.
                if let (Some(inline), Some(recurso)) = (&grupo.inline, &grupo.recurso) {
                    let id = doc.add_object(Object::Stream(inline.para_xobject()));
                    xobjects.set(recurso.as_str(), Object::Reference(id));
                    recursos_novos.set("XObject", Object::Dictionary(xobjects.clone()));
                }
            }
            _ => {}
        }
        // Abaixo do corte do empurrão: desce junto, senão
        // o bloco redesenhado sobrepunha o vizinho dentro
        // do form (Poemas). Fundo que contém o corte não
        // desce (começa acima dele).
        // Só texto: form aninhado desce por dentro (recursão)
        // e fundo/desenho não desce.
        let desloc = if grupo.tipo == Tipo::Texto {
            grupo.area.map(|a| deslocamento_form(&a)).unwrap_or(0.0)
        } else {
            0.0
        };
        if desloc.abs() > 0.5 {
            removeu = true;
            // Dentro do form (flip do gerador), dy positivo
            // do ops_deslocadas sobe na página: nega.
            ops_finais.extend(grupo.ops_deslocadas(-desloc));
        } else {
            ops_finais.extend(grupo.ops.iter().cloned());
        }
    }
    if !removeu {
        return Ok(None);
    }
    let conteudo_novo = Content {
        operations: ops_finais,
    };
    let bytes_novos = conteudo_novo.encode().map_err(|e| e.to_string())?;
    let mut dict = fluxo.dict.clone();
    dict.remove(b"Length");
    dict.remove(b"Filter");
    dict.remove(b"DecodeParms");
    dict.set("Resources", Object::Dictionary(recursos_novos));
    let mut novo = Stream::new(dict, bytes_novos);
    let _ = novo.compress();
    Ok(Some(novo))
}
