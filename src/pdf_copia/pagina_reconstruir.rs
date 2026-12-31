//! Parte de `pdf_copia.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::conteudo::Grupo;
use crate::idioma::Textos;
use crate::modelo::{Campo, Imagem};
use lopdf::Document;
use std::collections::{BTreeMap, HashSet};

/// Bloco editado pronto pra redesenhar: fonte, linhas e delta.
pub(super) struct Editado {
    pub(super) indice: usize,
    pub(super) fonte: FontePronta,
    /// Fontes dos trechos com estilo próprio.
    pub(super) fontes_trechos: Vec<((bool, bool), FontePronta)>,
    /// Equivalente só pros caracteres novos fora do subset
    /// original (resto do bloco fica na fonte do PDF).
    pub(super) fonte_nova: Option<FontePronta>,
    pub(super) linhas: Vec<reflow::LinhaQuebrada>,
    pub(super) delta: f64,
}

/// Quanto um ponto desce por causa dos blocos editados acima dele.
pub(super) fn deslocamento_antes(
    estado: &Estado,
    editado_info: &[Editado],
    y: f64,
    exceto: Option<usize>,
) -> f64 {
    editado_info
        .iter()
        .filter(|e| Some(e.indice) != exceto && estado.blocos[e.indice].area.baixo() <= y + 2.0)
        .map(|e| e.delta)
        .sum()
}

/// O que a reconstrução entrega pro overlay e pra finalização.
pub(super) struct Reconstruido {
    pub(super) itens_extra: BTreeMap<usize, Vec<(f64, Vec<Operation>)>>,
    pub(super) tela: Tela,
    pub(super) ops_base: Vec<Operation>,
    pub(super) editado_info: Vec<Editado>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn reconstruir_pagina(
    doc: &mut Document,
    estado: &Estado,
    indice: usize,
    fontes: &mut Fontes,
    nomes_ocupados: &mut HashSet<String>,
    relatorio: &mut Relatorio,
    largura_pag: f64,
    altura_pag: f64,
    topo_visivel: f64,
    fundo_visivel: f64,
    recursos: &Dictionary,
    nomes_imagens: &mut Vec<(String, ObjectId)>,
    editados: &[usize],
    imagens_originais: &[&Imagem],
    formas_mexidas: &[usize],
    campos_com_valor_antigo: &[&Campo],
    reconstruir: bool,
    grupos: &[Grupo],
    areas_limpas_form: &[Retangulo],
    fundos: &crate::cor_fundo::Fundos,
) -> Reconstruido {
    let mut editado_info: Vec<Editado> = Vec::new();
    for &i in editados {
        let bloco = &estado.blocos[i];
        // Grupo do bloco = maior sobreposição com estilo
        // igual, não o primeiro tocando a área: vizinho
        // negrito encostado ("Aparecida" antes de ", abra")
        // era escolhido, o estilo não conferia e mover só a
        // posição trocava Garamond por Liberation Serif.
        let recurso_original = melhor_recurso_grupo(doc, recursos, grupos, bloco, None)
            // Texto em Form XObject: grupo não traz recurso,
            // mas a herança da detecção guardou o nome.
            // Sem ele a caligrafia virava sans inteira ao
            // digitar um caractere novo.
            .or_else(|| bloco.fonte_recurso.clone());
        let mut fonte = fontes.para_bloco(doc, recursos, recurso_original.as_deref(), bloco);
        // Subset simples sem o caractere novo: bloco inteiro
        // na equivalente trocava a caligrafia por sans e
        // quebrava o verso. Original pros caracteres que já
        // existiam, equivalente só pros novos.
        let mut fonte_nova = None;
        if !fonte.descricao.starts_with("original|")
            && bloco.formato.nome_fonte.is_none()
            && let Some(nome) = recurso_original.as_deref()
            && let Some(original) = crate::fonte::analisar_original(doc, recursos, nome)
                .or_else(|| crate::fonte::analisar_original_em_qualquer_recurso(doc, nome))
            && original.familia == bloco.formato.familia
            && original.negrito == bloco.formato.negrito
            && original.italico == bloco.formato.italico
            && bloco
                .texto
                .chars()
                .any(|c| !c.is_whitespace() && !bloco.texto_original.contains(c))
            && let Some(mut pronta) =
                original.reutilizavel_para(&bloco.texto_original, &bloco.texto_original)
        {
            // Recurso só no Form: registra na página com
            // apelido novo, senão o Tj aponta pra nada.
            let na_pagina = recursos
                .get(b"Font")
                .map(|f| crate::conteudo::dicionario(doc, f))
                .is_ok_and(|fontes| fontes.get(nome.as_bytes()).is_ok());
            fonte_nova = Some(fonte);
            fonte = if na_pagina {
                pronta.apelido = nome.to_string();
                pronta
            } else if let Some(id) = original.id {
                fontes.registrar_original(id, pronta)
            } else {
                pronta.apelido = nome.to_string();
                pronta
            };
        }
        // Quebra medida na mesma conta da prévia: letra nova fora
        // da tabela do original mede na reserva da família
        // candidata do nome original (o editor mede nela). A
        // cópia media 0,5 em fixo nesses caracteres e quebrava
        // a linha em ponto diferente do que o editor mostrava.
        let mut formato_medida = bloco.formato.clone();
        if formato_medida.nome_fonte.is_none() {
            formato_medida.nome_fonte = bloco.fonte_original.clone();
        }
        let escala = reflow::escala_trechos(bloco, &formato_medida);
        let largura_quebra = reflow::largura_bloco_com(bloco, &|t, f| {
            let mut f = f.clone();
            if f.nome_fonte.is_none() {
                f.nome_fonte = formato_medida.nome_fonte.clone();
            }
            fonte.largura(t, &f)
        });
        let largura_quebra = reflow::limitar_largura_margens(bloco, largura_quebra, estado.margens);
        let linhas = reflow::linhas_do_bloco(bloco, largura_quebra, &bloco.formato, &|t| {
            fonte.largura(t, &formato_medida) * escala
        });
        // Delta: mesma conta da prévia
        // (reflow::delta_empurra) — empurra só quando o
        // terreno é seguro; obstáculo original aqui são os
        // grupos de imagem/caminho/formulário do fluxo.
        let delta = if bloco.pagina == indice && bloco.pagina_original != indice {
            // Chegando de outra página: desenha aqui sem
            // empurrar o conteúdo desta página.
            0.0
        } else {
            let obstaculos: Vec<Retangulo> = grupos
                .iter()
                .filter(|grupo| {
                    matches!(
                        grupo.tipo,
                        Tipo::Imagem | Tipo::Caminho | Tipo::Formulario | Tipo::Outro
                    )
                })
                .filter_map(|grupo| grupo.area)
                .collect();
            reflow::delta_empurra(
                estado,
                i,
                linhas.len(),
                (largura_pag, altura_pag),
                &obstaculos,
            )
        };
        let mut fontes_trechos: Vec<((bool, bool), FontePronta)> = Vec::new();
        for trecho in &bloco.trechos {
            let chave = (trecho.negrito, trecho.italico);
            if !fontes_trechos.iter().any(|(c, _)| *c == chave) {
                let mut formato = bloco.formato.clone();
                formato.negrito = trecho.negrito;
                formato.italico = trecho.italico;
                // Recurso original com o estilo do trecho,
                // dentro da área do bloco.
                let recurso_trecho = melhor_recurso_grupo(
                    doc,
                    recursos,
                    grupos,
                    bloco,
                    Some((trecho.negrito, trecho.italico)),
                );
                let texto_trecho: String = bloco
                    .texto
                    .chars()
                    .skip(trecho.inicio)
                    .take(trecho.fim.saturating_sub(trecho.inicio))
                    .collect();
                let pronta = fontes.para_trecho(
                    doc,
                    recursos,
                    recurso_trecho.as_deref(),
                    bloco,
                    &formato,
                    &texto_trecho,
                );
                fontes_trechos.push((chave, pronta));
            }
        }
        editado_info.push(Editado {
            indice: i,
            fonte,
            fontes_trechos,
            fonte_nova,
            linhas,
            delta,
        });
    }

    // Itens de página extra: (página, y ordenação, ops)
    let mut itens_extra: BTreeMap<usize, Vec<(f64, Vec<Operation>)>> = BTreeMap::new();
    let mut tela = Tela::new(altura_pag);
    // Página original renderizada: as coberturas desta página
    // saem com a cor do fundo que estava ali, igual à tela.
    tela.fundo = fundos.da_pagina(indice);
    let mut ops_base: Vec<Operation> = Vec::new();
    let mut inseriu_redesenho: Vec<usize> = Vec::new();

    // Redesenha um bloco editado (base + estouro), devolvendo ops
    // da parte que fica na página base.
    let redesenhar = |info: &Editado,
                      fontes: &mut Fontes,
                      itens_extra: &mut BTreeMap<usize, Vec<(f64, Vec<Operation>)>>|
     -> Vec<Operation> {
        let _ = fontes;
        let bloco = &estado.blocos[info.indice];
        let desloc = deslocamento_antes(estado, &editado_info, bloco.area.y, Some(info.indice));
        let altura_linha = bloco.formato.altura_linha();
        let mut base = Tela::new(altura_pag);
        let mut area_desenho: Option<Retangulo> = None;
        let mut ancoras_desenhadas: Vec<(f64, f64)> = Vec::new();
        let linhas_originais = reflow::linhas_texto_original(bloco);
        for (n, linha) in info.linhas.iter().enumerate() {
            // Segmento justificado de uma linha que continua
            // distribui como linha cheia, não última.
            let ultima = n + 1 == info.linhas.len() && !reflow::justificado_continua(bloco);
            let recuo = if linha.primeira {
                bloco
                    .formato
                    .recuo_primeira_linha
                    .clamp(0.0, (bloco.largura_atual() * 0.8).max(0.0))
            } else {
                0.0
            };
            // Segmentos de estilo: negrito/itálico do meio
            // continua na cópia, cada um com sua fonte.
            let segmentos = crate::modelo::segmentos_linha(
                &linha.texto,
                linha.inicio,
                &bloco.trechos,
                &bloco.formato,
            );
            // Runs por cobertura do subset: caractere novo
            // sai na equivalente, resto na original.
            let segmentos: Vec<(String, crate::modelo::Formatacao, bool, f64)> =
                if info.fonte_nova.is_some() {
                    let mut runs = Vec::new();
                    for (texto, formato, _, elevacao) in &segmentos {
                        let mut atual = String::new();
                        let mut atual_novo: Option<bool> = None;
                        for c in texto.chars() {
                            let novo = !c.is_whitespace() && !bloco.texto_original.contains(c);
                            if atual_novo.is_some_and(|n| n != novo) && !atual.is_empty() {
                                runs.push((
                                    std::mem::take(&mut atual),
                                    formato.clone(),
                                    atual_novo.unwrap(),
                                    *elevacao,
                                ));
                            }
                            atual_novo = Some(novo);
                            atual.push(c);
                        }
                        if !atual.is_empty() {
                            runs.push((
                                atual,
                                formato.clone(),
                                atual_novo.unwrap_or(false),
                                *elevacao,
                            ));
                        }
                    }
                    runs
                } else {
                    segmentos
                        .iter()
                        .map(|(t, f, _, e)| (t.clone(), f.clone(), false, *e))
                        .collect()
                };
            // Largura real da linha: cada trecho na fonte
            // dele (negrito medido na regular subestimava e
            // o justificado estourava a margem direita).
            let fonte_de = |formato: &crate::modelo::Formatacao, run_novo: bool| {
                if run_novo {
                    info.fonte_nova.as_ref().unwrap_or(&info.fonte)
                } else {
                    info.fontes_trechos
                        .iter()
                        .find(|(chave, _)| *chave == (formato.negrito, formato.italico))
                        .map(|(_, f)| f)
                        .unwrap_or(&info.fonte)
                }
            };
            let largura_total: f64 = segmentos
                .iter()
                .map(|(texto, formato, run_novo, _)| {
                    fonte_de(formato, *run_novo).largura(texto, formato)
                })
                .sum();
            let (geo_x, geo_largura) =
                reflow::geometria_bloco_com(bloco, &|t, f| info.fonte.largura(t, f));
            let (dx, extra_espaco) = reflow::posicao_linha(
                bloco.formato.alinhamento,
                geo_largura - recuo,
                largura_total,
                linha.texto.matches(' ').count(),
                ultima,
            );
            // Âncora na tinta/base originais: mover/editar um
            // fio redesenha onde o original estava (+ o
            // deslocamento), não centrado pelo avanço dentro
            // da caixa — avanço caligráfico não é a tinta e
            // o título dos Poemas andava +20/+5pt por edição.
            let largura_original = linhas_originais
                .get(n)
                .map(|t| info.fonte.largura(t, &bloco.formato_original))
                .unwrap_or(largura_total);
            // Centro/direita pela tinta na linha única:
            // respiro do caractere das pontas na fonte que
            // o desenha (equivalente pro novo fora do
            // subset); ponta igual à original herda o
            // respiro medido na área reconhecida.
            let tinta = if matches!(
                bloco.formato.alinhamento,
                crate::modelo::Alinhamento::Centro | crate::modelo::Alinhamento::Direita
            ) && linhas_originais.len() == 1
                && n == 0
                && !bloco.ancoras_linhas.is_empty()
            {
                let respiro_original = bloco.area.x - bloco.ancoras_linhas[0].0;
                let direito_original =
                    bloco.ancoras_linhas[0].0 + largura_original - bloco.area.direita();
                let original = &linhas_originais[0];
                let esquerdo = segmentos.first().and_then(|(texto, formato, run_novo, _)| {
                    fonte_de(formato, *run_novo)
                        .respiros(texto, formato)
                        .map(|r| r.0)
                        .or_else(|| {
                            (texto.chars().next() == original.chars().next())
                                .then_some(respiro_original)
                        })
                });
                let direito = segmentos.last().and_then(|(texto, formato, run_novo, _)| {
                    fonte_de(formato, *run_novo)
                        .respiros(texto, formato)
                        .map(|r| r.1)
                        .or_else(|| {
                            (texto.chars().last() == original.chars().last())
                                .then_some(direito_original)
                        })
                });
                match (esquerdo, direito) {
                    (Some(esquerdo), Some(direito)) => Some((
                        bloco.area.largura,
                        respiro_original,
                        largura_total - esquerdo - direito,
                        esquerdo,
                    )),
                    _ => None,
                }
            } else {
                None
            };
            let ancora =
                reflow::ancora_linha_tinta(bloco, n, largura_total, largura_original, tinta);
            let (x_linha, y) = match ancora {
                Some((x, base_y)) => (x, base_y + desloc - bloco.formato.tamanho * 0.75),
                None => (
                    geo_x + recuo + dx,
                    bloco.area.y + bloco.deslocamento.1 + desloc + n as f64 * altura_linha,
                ),
            };
            let (pagina_extra, y_destino) =
                destino_item(y, altura_linha, topo_visivel, fundo_visivel, MARGEM_BAIXO);
            if pagina_extra == 0 && !linha.texto.trim().is_empty() {
                ancoras_desenhadas.push((x_linha, reflow::base_linha(y, bloco.formato.tamanho)));
                let caixa = caixa_tinta(bloco, x_linha, y, largura_total);
                area_desenho = Some(match area_desenho {
                    None => caixa,
                    Some(a) => {
                        let x = a.x.min(caixa.x);
                        let y = a.y.min(caixa.y);
                        Retangulo::new(
                            x,
                            y,
                            a.direita().max(caixa.direita()) - x,
                            a.baixo().max(caixa.baixo()) - y,
                        )
                    }
                });
            }
            let mut desloc_x = 0.0;
            for (texto, formato, run_novo, elevacao) in &segmentos {
                let fonte_segmento = fonte_de(formato, *run_novo);
                let mut formato_desenho = formato.clone();
                formato_desenho.alinhamento = crate::modelo::Alinhamento::Esquerda;
                formato_desenho.espacamento_palavras += extra_espaco;
                let desenho = LinhaDesenho {
                    x: x_linha + desloc_x,
                    y_topo: y_destino,
                    largura: geo_largura - recuo - dx - desloc_x,
                    linha: texto,
                    formato: &formato_desenho,
                    fonte: fonte_segmento,
                    ultima,
                    elevacao: *elevacao,
                    tamanho_base: bloco.formato.tamanho,
                };
                if pagina_extra == 0 {
                    base.texto(&desenho);
                } else {
                    let mut t = Tela::new(altura_pag);
                    t.texto(&desenho);
                    itens_extra
                        .entry(pagina_extra)
                        .or_default()
                        .push((y, t.ops));
                }
                desloc_x += fonte_segmento.largura(texto, formato)
                    + extra_espaco * texto.matches(' ').count() as f64;
            }
        }
        envolver_marcador(bloco, area_desenho, &ancoras_desenhadas, base.ops)
    };

    if reconstruir {
        // Ações sobre imagens originais, por ocorrência.
        let mut acoes_imagem: BTreeMap<usize, &crate::modelo::Imagem> = BTreeMap::new();
        for &imagem in imagens_originais {
            if let Some(orig) = &imagem.original {
                acoes_imagem.insert(orig.ocorrencia, imagem);
            }
        }
        let mut imagens_tratadas: Vec<usize> = Vec::new();
        // Imagem mexida é edição por cima da página: vai pro
        // fim, depois do conteúdo original (linha não corta).
        let mut ops_imagens_por_cima: Vec<Operation> = Vec::new();
        let mut deslocador = Deslocador::novo();
        // Marcador /BPE vigente em cada grupo: bloco
        // multilinha redesenhado tem BDC só no primeiro
        // grupo e EMC no último; os do meio são do bloco
        // marcado mesmo sem carregar o BDC.
        let mut marcador_grupo: Vec<Option<String>> = Vec::with_capacity(grupos.len());
        let mut pilha: Vec<Option<String>> = Vec::new();
        for grupo in grupos {
            let mut do_grupo = pilha.iter().rev().find_map(|m| m.clone());
            let mut viu_texto = false;
            for op in &grupo.ops {
                match op.operator.as_str() {
                    "BDC" | "BMC" => {
                        let marcador = texto_marcador_op(op);
                        if marcador.is_some() {
                            do_grupo = marcador.clone();
                        }
                        pilha.push(marcador);
                    }
                    "EMC" => {
                        pilha.pop();
                        // EMC colado no começo do grupo
                        // seguinte fecha o marcador anterior:
                        // o texto deste grupo já é de fora.
                        if !viu_texto {
                            do_grupo = pilha.iter().rev().find_map(|m| m.clone());
                        }
                    }
                    "Tj" | "TJ" | "'" | "\"" => viu_texto = true,
                    _ => {}
                }
            }
            marcador_grupo.push(do_grupo);
        }

        for (indice_grupo, grupo) in grupos.iter().enumerate() {
            // Linha do documento que virou elemento mexido/
            // apagado: o desenho original sai; a forma
            // redesenha por cima no lugar novo.
            if grupo.tipo == Tipo::Caminho && formas_mexidas.contains(&grupo.ordem) {
                let estruturais = ops_estruturais(grupo);
                deslocador.registrar(&estruturais);
                ops_base.extend(estruturais);
                continue;
            }
            // Valor antigo de campo alterado: sai do fluxo
            // (o novo entra na sobreposição), sem fantasma
            // sob cobertura pra duplicar ao reabrir.
            if grupo.tipo == Tipo::Texto
                && campos_com_valor_antigo
                    .iter()
                    .any(|campo| grupo_da_area(grupo, &campo.area))
            {
                let estruturais = ops_estruturais(grupo);
                deslocador.registrar(&estruturais);
                ops_base.extend(estruturais);
                continue;
            }
            // Grupo dentro de um bloco editado: sai (será
            // redesenhado). Só se o estilo do grupo é o do
            // bloco: bloco homogêneo editado não apaga o
            // pedaço vizinho de outro estilo que cai dentro
            // da caixa dele (negrito no meio da linha).
            let dono = editado_info.iter().find(|e| {
                let bloco = &estado.blocos[e.indice];
                // Caixa inserida não é dona de texto nenhum:
                // o que está embaixo dela continua na cópia.
                // Bloco chegando de outra página também não
                // é dono do texto daqui.
                !bloco.eh_inserido()
                    && bloco.pagina_original == indice
                    && grupo.tipo == Tipo::Texto
                    && grupo_da_area(grupo, &bloco.area)
                    && grupo_estilo_do_bloco(doc, recursos, grupo, bloco)
                    // Bloco relido do marcador só é dono do
                    // grupo do próprio marcador: vizinha de
                    // mesmo estilo dentro da caixa dele
                    // ("Alternativa" sob "Questão" movida)
                    // não some na geração seguinte.
                    && (!bloco.marcado
                        || marcador_grupo[indice_grupo].as_deref()
                            == Some(bloco.texto_original.as_str()))
            });
            if let Some(info) = dono {
                if !inseriu_redesenho.contains(&info.indice) {
                    inseriu_redesenho.push(info.indice);
                    // Arrastado pra outra página: aqui só
                    // omite; quem desenha é a página destino.
                    if estado.blocos[info.indice].pagina == indice {
                        let ops = redesenhar(info, fontes, &mut itens_extra);
                        let ctm = conteudo::ctm_final_ops(&ops_base);
                        ops_base.extend(neutralizar_ctm(ops, ctm));
                    }
                }
                let estruturais = ops_estruturais(grupo);
                deslocador.registrar(&estruturais);
                ops_base.extend(estruturais);
                continue;
            }

            // Imagem original com ação do usuário.
            if grupo.tipo == Tipo::Imagem
                && let Some(imagem) = acoes_imagem.get(&grupo.ordem)
            {
                imagens_tratadas.push(grupo.ordem);
                relatorio.imagens_originais += 1;
                if imagem.apagada || imagem.pagina != indice {
                    // Apagada ou arrastada pra outra página:
                    // some a invocação aqui; quem desenha é
                    // a página destino (sem cópia).
                    let estruturais = ops_estruturais(grupo);
                    deslocador.registrar(&estruturais);
                    ops_base.extend(estruturais);
                    continue;
                }
                // Ops do grupo vivem no espaço do usuário
                // dele (flip/escala do Skia); pra mover em
                // coordenadas da página, neutraliza a CTM
                // do grupo antes de transformar.
                let mut ops = neutralizar_ctm(grupo.ops.clone(), grupo.ctm);
                if imagem.substituir && !imagem.rgba.is_empty() {
                    // Substituir: troca o recurso, mantém o lugar.
                    let nome = nome_livre(
                        nomes_ocupados,
                        &format!("BPEIMG{indice}_sub{}", grupo.ordem),
                    );
                    let Some(id) = adicionar_imagem(doc, imagem) else {
                        continue;
                    };
                    nomes_imagens.push((nome.clone(), id));
                    for op in ops.iter_mut() {
                        if op.operator == "Do" {
                            op.operands = vec![Object::Name(nome.as_bytes().to_vec())];
                        }
                    }
                }
                // Mover/redimensionar: transforma a invocação
                // do objeto original, sem recorte raster. E
                // desce junto se um bloco acima cresceu.
                let alvo = imagem.area.deslocado(
                    0.0,
                    deslocamento_antes(estado, &editado_info, imagem.area.y, None),
                );
                if let Some(area_original) = grupo.area
                    && ((alvo.x - area_original.x).abs() > 0.5
                        || (alvo.y - area_original.y).abs() > 0.5
                        || (alvo.largura - area_original.largura).abs() > 0.5
                        || (alvo.altura - area_original.altura).abs() > 0.5
                        || ((imagem.rotacao % 360) + 360) % 360 != 0)
                {
                    ops = transformar_ops(ops, area_original, alvo, altura_pag, imagem.rotacao);
                }
                ops_imagens_por_cima.extend(ops);
                let estruturais = ops_estruturais(grupo);
                deslocador.registrar(&estruturais);
                ops_base.extend(estruturais);
                continue;
            }

            // Conteúdo abaixo de bloco editado: desloca junto,
            // seja texto, linha, tabela, desenho ou imagem.
            let desloc = grupo
                .area
                .map(|a| deslocamento_antes(estado, &editado_info, a.y, None))
                .unwrap_or(0.0);
            if grupo.area.is_none() {
                deslocador.registrar(&grupo.ops);
                ops_base.extend(grupo.ops.iter().cloned());
                continue;
            }
            let area = grupo.area.unwrap();
            // Recorte da imagem original mexida/apagada:
            // não pode continuar recortando no lugar velho.
            if grupo.tipo == Tipo::Recorte
                && acoes_imagem.values().any(|imagem| {
                    imagem.original.as_ref().is_some_and(|orig| {
                        (orig.area.x - area.x).abs() < 1.0
                            && (orig.area.y - area.y).abs() < 1.0
                            && (orig.area.largura - area.largura).abs() < 1.0
                            && (orig.area.altura - area.altura).abs() < 1.0
                    }) && (imagem.apagada
                        || imagem.pagina != indice
                        || imagem
                            .original
                            .as_ref()
                            .is_some_and(|orig| imagem.area != orig.area))
                })
            {
                let estruturais = ops_estruturais(grupo);
                deslocador.registrar(&estruturais);
                ops_base.extend(estruturais);
                continue;
            }
            // Moldura (imagem/recorte) que contém o bloco
            // editado estica junto com o crescimento dele,
            // senão o texto novo vaza pra fora da moldura.
            let delta_dentro: f64 = if matches!(grupo.tipo, Tipo::Imagem | Tipo::Recorte) {
                editado_info
                    .iter()
                    .filter(|e| {
                        let bloco = &estado.blocos[e.indice];
                        bloco.pagina_original == indice
                            && bloco.area.x >= area.x - 4.0
                            && bloco.area.direita() <= area.direita() + 4.0
                            && bloco.area.y >= area.y - 4.0
                            && bloco.area.baixo() <= area.baixo() + 4.0
                    })
                    .map(|e| e.delta)
                    .sum()
            } else {
                0.0
            };
            if delta_dentro.abs() > 0.5 && grupo.tipo == Tipo::Recorte {
                let fator = (area.altura + delta_dentro) / area.altura.max(0.01);
                let ops: Vec<Operation> = grupo
                    .ops
                    .iter()
                    .map(|op| {
                        let mut op = op.clone();
                        if op.operator == "re"
                            && let Some(h) = op.operands.get_mut(3)
                        {
                            let valor = match h {
                                Object::Integer(n) => *n as f64,
                                Object::Real(n) => *n,
                                _ => 0.0,
                            };
                            *h = Object::Real(valor * fator);
                        }
                        op
                    })
                    .collect();
                deslocador.ajustar(desloc, &mut ops_base);
                deslocador.registrar(&ops);
                ops_base.extend(ops);
                continue;
            }
            if delta_dentro.abs() > 0.5 && grupo.tipo == Tipo::Imagem {
                // Escala o cm da invocação no espaço do
                // usuário dela (flip/escala do Skia): altura
                // cresce pelo delta e a origem desce junto.
                // transformar_ops assume coordenadas da
                // página e encolhia a moldura.
                let fator = (area.altura + delta_dentro) / area.altura.max(0.01);
                let mut ops = grupo.ops.clone();
                for op in ops.iter_mut() {
                    if op.operator == "cm" && op.operands.len() == 6 {
                        let numero = |o: &Object| match o {
                            Object::Integer(n) => *n as f64,
                            Object::Real(n) => *n,
                            _ => 0.0,
                        };
                        let d = numero(&op.operands[3]);
                        let f = numero(&op.operands[5]);
                        // Passo do usuário derivado do cm
                        // da imagem (o passo do grupo já é
                        // o de depois desse cm).
                        let passo_y = d / -area.altura.max(0.01);
                        op.operands[3] = Object::Real(d * fator);
                        op.operands[5] = Object::Real(f + passo_y * delta_dentro);
                        break;
                    }
                }
                deslocador.ajustar(desloc, &mut ops_base);
                deslocador.registrar(&ops);
                ops_base.extend(ops);
                continue;
            }
            let y_deslocado = area.y + desloc;
            let (pagina_extra, y_destino) = destino_item(
                y_deslocado,
                area.altura,
                topo_visivel,
                fundo_visivel,
                MARGEM_BAIXO,
            );
            // Grupo que já nasceu passando do limite
            // (recorte da folha inteira do Skia) e não foi
            // empurrado fica onde está — mandar pra página
            // extra criava página em branco no fim.
            if pagina_extra == 0 || desloc.abs() <= 0.5 {
                deslocador.ajustar(desloc, &mut ops_base);
                deslocador.registrar(&grupo.ops);
                ops_base.extend(grupo.ops.iter().cloned());
            } else {
                let dy = y_destino - area.y;
                itens_extra
                    .entry(pagina_extra)
                    .or_default()
                    .push((y_deslocado, grupo.ops_deslocadas(dy)));
                let estruturais = ops_estruturais(grupo);
                deslocador.registrar(&estruturais);
                ops_base.extend(estruturais);
            }
        }
        deslocador.ajustar(0.0, &mut ops_base);
        let ctm = conteudo::ctm_final_ops(&ops_base);
        ops_base.extend(neutralizar_ctm(ops_imagens_por_cima, ctm));
        // Bloco editado sem grupo correspondente (ex. texto não
        // detectado no fluxo): cobre e redesenha por cima.
        for info in &editado_info {
            if !inseriu_redesenho.contains(&info.indice) {
                let bloco = &estado.blocos[info.indice];
                // Texto que morava em Form já saiu do form:
                // cobertura branca só esconderia o desenho.
                if !bloco.eh_inserido()
                    && bloco.pagina_original == indice
                    && !areas_limpas_form.contains(&bloco.area)
                {
                    let mut cobertura = Tela::new(altura_pag);
                    cobertura.fundo = fundos.da_pagina(indice);
                    // Faixa a faixa com a cor de cada fundo: a
                    // tela pinta assim (`cores_bloco`); branco
                    // aqui deixava buraco em célula colorida.
                    cobertura.cobrir_faixas(bloco.area);
                    let ctm = conteudo::ctm_final_ops(&ops_base);
                    ops_base.extend(neutralizar_ctm(cobertura.ops, ctm));
                }
                if bloco.pagina == indice {
                    let ops = redesenhar(info, fontes, &mut itens_extra);
                    let ctm = conteudo::ctm_final_ops(&ops_base);
                    ops_base.extend(neutralizar_ctm(ops, ctm));
                }
            }
        }
        // Imagem original não encontrada no fluxo: reserva antiga
        // (cobrir + raster, quando há pixels).
        for &imagem in imagens_originais {
            if imagem.pagina != indice {
                continue;
            }
            let ocorrencia = imagem.original.as_ref().map(|o| o.ocorrencia);
            if ocorrencia
                .map(|o| imagens_tratadas.contains(&o))
                .unwrap_or(false)
            {
                continue;
            }
            if let Some(orig) = &imagem.original {
                tela.cobrir_perto(orig.area);
            }
            if !imagem.apagada && !imagem.rgba.is_empty() {
                let nome = nome_livre(
                    nomes_ocupados,
                    &format!("BPEIMG{indice}_reserva{}", ocorrencia.unwrap_or(0)),
                );
                if let Some(id) = adicionar_imagem(doc, imagem) {
                    nomes_imagens.push((nome.clone(), id));
                    tela.imagem_rotacionada(
                        &nome,
                        imagem.area.deslocado(
                            0.0,
                            deslocamento_antes(estado, &editado_info, imagem.area.y, None),
                        ),
                        imagem.rotacao,
                    );
                }
            }
        }
    }

    Reconstruido {
        itens_extra,
        tela,
        ops_base,
        editado_info,
    }
}
