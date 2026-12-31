//! Parte de `desenho_pagina.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn desenhar_coberturas(
    a: &mut App,
    contexto: &cairo::Context,
    pagina: usize,
    largura: f64,
    altura: f64,
    zoom: f64,
    desloc_em: &dyn Fn(f64) -> f64,
    deslocamentos: &HashMap<usize, f64>,
    delta_proprio: &HashMap<usize, f64>,
    limite: f64,
    cores_bloco: &HashMap<usize, FaixasCor>,
    cores_imagem: &HashMap<usize, (f64, f64, f64)>,
    fundo: (f64, f64, f64),
) -> Vec<(usize, Imagem)> {
    // Daqui pra baixo, coordenadas em pontos do PDF, recortadas
    // na folha: edição que estourou não pinta no fundo cinza.
    contexto.save().ok();
    contexto.translate(MARGEM_FOLHA, MARGEM_FOLHA);
    contexto.scale(zoom, zoom);
    contexto.rectangle(0.0, 0.0, largura, altura);
    contexto.clip();

    // TODAS as coberturas primeiro, textos depois: cobrir e
    // desenhar na mesma passada fazia a máscara branca de um
    // bloco/campo/imagem apagar o começo das linhas do bloco
    // movido que caiu em cima dela. Bloco não editado
    // empurrado já desceu no fundo em faixas — cobrir e
    // redesenhar duplicaria o texto dele.
    {
        for (i, bloco) in a.estado.blocos.iter().enumerate() {
            // Cobertura é na página de origem, mesmo com o
            // bloco arrastado pra outra.
            if bloco.pagina_original != pagina {
                continue;
            }
            let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
            let selecionado =
                a.selecao == Selecao::Bloco(i) && a.editando_bloco && bloco.pagina == pagina;
            if bloco.eh_inserido() {
                // Caixa de texto nova: nada embaixo pra cobrir.
                continue;
            }
            if !bloco.foi_editado() && !selecionado {
                continue;
            }
            // Apagado: cobertura da área original inteira,
            // senão o texto original continua aparecendo na
            // prévia (fantasma) — sem empurrão, vizinho não
            // sobe pra tapar.
            // Cobre o texto original onde ele está no fundo: na
            // posição deslocada pelos editados acima. Ao
            // encolher, cobre só até onde o bloco novo alcança —
            // abaixo disso o conteúdo que subiu já está no fundo
            // e não pode ser apagado pela cobertura. Mas
            // enquanto ESTE bloco está em edição, a cobertura é
            // a área original inteira (união com a caixa do
            // editor): apagar tudo puxa o vizinho de baixo pra
            // dentro da caixa transparente do editor e ele
            // vazava por baixo do texto apagado (foto
            // registrada). Fechou o editor, a cobertura volta ao
            // encolhido e o vizinho aparece subido, igual à
            // cópia.
            let delta = delta_proprio.get(&i).copied().unwrap_or(0.0);
            // Tinta passa do topo da área detectada
            // (Montserrat ExtraBold da Aula 29: barra azul
            // sobrando sobre o 999). Cobertura sobe 0,35
            // corpo, sem comer a linha de cima.
            let folga_topo = {
                let gap = a
                    .estado
                    .blocos
                    .iter()
                    .enumerate()
                    .filter(|(j, outro)| {
                        *j != i
                            && outro.pagina_original == pagina
                            && outro.area.baixo() <= bloco.area.y + 1.0
                            && outro.area.x < bloco.area.direita()
                            && outro.area.direita() > bloco.area.x
                    })
                    .map(|(_, outro)| bloco.area.y - outro.area.baixo())
                    .fold(f64::MAX, f64::min);
                let teto = if gap < f64::MAX {
                    (gap * 0.6).max(2.0)
                } else {
                    bloco.formato.tamanho * 0.35
                };
                (bloco.formato.tamanho * 0.35).min(teto).max(2.0)
            };
            let (x_cobrir, largura_cobrir, altura_cobrir) = if selecionado {
                let altura_editor = altura_editor_bloco(a, i, bloco);
                let x = bloco.area.x.min(bloco.area.x + bloco.deslocamento.0);
                let direita = bloco
                    .area
                    .direita()
                    .max(bloco.area.x + bloco.deslocamento.0 + reflow::largura_bloco(bloco));
                (
                    x,
                    direita - x,
                    bloco.area.altura.max(bloco.deslocamento.1 + altura_editor),
                )
            } else {
                (
                    bloco.area.x,
                    bloco.area.largura,
                    (bloco.area.altura + delta.min(0.0)).max(0.0),
                )
            };
            // Bordas encaixadas no pixel da tela: borda
            // fracionária de máscara branca vira fio de cabelo.
            // Encaixa pelas BORDAS (esquerda/direita, topo/pé),
            // não posição+largura separados: encaixar a largura
            // sozinha encolhia a cobertura até 1px e sobravam
            // pontinhos/tirinhas do original embaixo (relato
            // registrado embaixo das caixinhas).
            let retangulo_encaixado = |x: f64, y: f64, largura: f64, altura: f64| {
                retangulo_encaixado(x, y, largura, altura, zoom)
            };
            // Fundo em faixas (pauta cinza atrás do verso):
            // cada faixa com a cor dela, sem buraco branco.
            // Sem faixas amostradas, cor única de fundo.
            match cores_bloco.get(&i) {
                Some(faixas) if !faixas.is_empty() => {
                    for (dy, altura_faixa, cor) in faixas {
                        let y0 = bloco.area.y + desloc + dy - folga_topo;
                        if y0 > bloco.area.y + desloc + altura_cobrir + 2.0 {
                            continue;
                        }
                        contexto.set_source_rgb(cor.0, cor.1, cor.2);
                        let (rx, ry, rl, ra) = retangulo_encaixado(
                            x_cobrir - 2.0,
                            y0 - 2.0,
                            largura_cobrir + 4.0,
                            altura_faixa + 4.0 + folga_topo,
                        );
                        contexto.rectangle(rx, ry, rl, ra);
                        let _ = contexto.fill();
                    }
                }
                _ => {
                    contexto.set_source_rgb(fundo.0, fundo.1, fundo.2);
                    let (rx, ry, rl, ra) = retangulo_encaixado(
                        x_cobrir - 2.0,
                        bloco.area.y + desloc - folga_topo,
                        largura_cobrir + 4.0,
                        altura_cobrir + folga_topo + 2.0,
                    );
                    contexto.rectangle(rx, ry, rl, ra);
                    let _ = contexto.fill();
                }
            }
        }
    }
    {
        // Cobertura de campo com valor mudado (original some).
        for campo in a
            .estado
            .campos
            .iter()
            .filter(|c| c.pagina_original == pagina)
        {
            // Campo excluído inteiro cobre mesmo sem valor
            // original: linha/retângulo não viram fantasma.
            if campo.texto == campo.texto_original && !campo.apagado {
                continue;
            }
            let desloc = desloc_em(campo.area.y);
            if desloc > 0.5 && campo.area.deslocado(0.0, desloc).baixo() > limite + 0.5 {
                continue;
            }
            let area = campo.area.deslocado(0.0, desloc);
            contexto.set_source_rgb(fundo.0, fundo.1, fundo.2);
            contexto.rectangle(area.x, area.y, area.largura, area.altura);
            let _ = contexto.fill();
        }
    }
    // Imagens colocadas/movidas.
    let imagens_pagina: Vec<(usize, Imagem)> = a
        .estado
        .imagens
        .iter()
        .enumerate()
        .filter(|(_, img)| img.pagina == pagina)
        .map(|(i, img)| (i, img.clone()))
        .collect();
    // Coberturas primeiro, imagens depois: cobrir na mesma
    // passada apagava a imagem da frente já desenhada (ou a
    // original intacta no fundo) ao mexer na de trás — ela
    // simplesmente sumia. A cobertura também fura onde há
    // imagem original intacta por cima: ali quem aparece é
    // ela, no fundo, sem ser apagada.
    let originais_intactas: Vec<Retangulo> = a
        .imagens_originais
        .iter()
        .filter(|o| o.pagina == pagina && !imagem_original_mexida(a, o))
        .map(|o| o.area.deslocado(0.0, desloc_em(o.area.y)))
        .collect();
    // Cobertura na página de origem, mesmo com a imagem
    // arrastada pra outra (senão o original reaparecia lá).
    let imagens_cobrir: Vec<(usize, Imagem)> = a
        .estado
        .imagens
        .iter()
        .enumerate()
        .filter(|(_, img)| {
            img.cobrir_pagina
                .map(|p| p == pagina)
                .unwrap_or(img.pagina == pagina)
        })
        .map(|(i, img)| (i, img.clone()))
        .collect();
    for (i, imagem) in &imagens_cobrir {
        // Só cobre o original se tem pixel pra desenhar por
        // cima (ou apagou): cobertura sem desenho = imagem
        // branca na tela.
        if let Some(original) = imagem.cobrir_original
            && (!imagem.rgba.is_empty() || imagem.apagada)
        {
            // Cobre onde a imagem original está no fundo: já
            // deslocada junto com o resto pela prévia. Se ela
            // atravessa um corte, o fundo mostra um pedaço no
            // lugar velho e outro no novo — cobre a união dos
            // dois, senão sobra fantasma da imagem movida.
            let desloc_topo = desloc_em(original.y);
            let desloc_pe = desloc_em(original.baixo());
            let cobertura = if (desloc_pe - desloc_topo).abs() > 0.5 {
                let topo = original.y + desloc_topo.min(desloc_pe);
                let pe = original.baixo() + desloc_topo.max(desloc_pe);
                Retangulo::new(original.x, topo, original.largura, pe - topo)
            } else {
                original.deslocado(0.0, desloc_topo)
            };
            // 1,5pt a mais de cada lado: sem isso sobrava a
            // linha suja da borda/antialias onde a imagem estava.
            let cobertura = Retangulo::new(
                cobertura.x - 1.5,
                cobertura.y - 1.5,
                cobertura.largura + 3.0,
                cobertura.altura + 3.0,
            );
            let cor_cobertura = cores_imagem.get(i).copied().unwrap_or(fundo);
            contexto.set_source_rgb(cor_cobertura.0, cor_cobertura.1, cor_cobertura.2);
            let mut pedacos = vec![cobertura];
            for intacta in &originais_intactas {
                pedacos = pedacos
                    .iter()
                    .flat_map(|pedaco| subtrair_retangulo(*pedaco, *intacta))
                    .collect();
            }
            for pedaco in pedacos {
                contexto.rectangle(pedaco.x, pedaco.y, pedaco.largura, pedaco.altura);
                let _ = contexto.fill();
            }
        }
    }
    {
        // Textos dos blocos editados, por cima de toda cobertura.
        for (i, bloco) in a.estado.blocos.iter().enumerate() {
            if bloco.pagina != pagina || !bloco.foi_editado() {
                continue;
            }
            if a.selecao == Selecao::Bloco(i) && a.editando_bloco {
                continue;
            }
            let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
            let fonte_tela = bloco.formato.nome_fonte.clone().or_else(|| {
                bloco
                    .fonte_original
                    .as_ref()
                    .and_then(|nome| {
                        a.fontes_tela.get(&bigpdfeditor::fonte_tela::chave_cache(
                            nome,
                            bloco.fonte_recurso.as_deref(),
                            bloco.pagina,
                            &bloco.texto_original,
                        ))
                    })
                    .map(|f| f.familia_principal(bloco.formato.familia))
            });
            let estilo_face = if bloco.formato.nome_fonte.is_some() {
                (false, false)
            } else {
                bloco
                    .fonte_original
                    .as_ref()
                    .and_then(|nome| {
                        a.fontes_tela.get(&bigpdfeditor::fonte_tela::chave_cache(
                            nome,
                            bloco.fonte_recurso.as_deref(),
                            bloco.pagina,
                            &bloco.texto_original,
                        ))
                    })
                    .map(|f| f.estilo_face())
                    .unwrap_or((false, false))
            };
            desenhar_texto_bloco(
                contexto,
                bloco,
                a.estado.margens,
                desloc,
                limite,
                fonte_tela.as_deref(),
                estilo_face,
            );
        }
    }
    {
        // Moldura dos blocos: contorno laranja sólido, sem
        // fundo — bem diferente do fundo azul do preencher,
        // pra olhar e saber o que é o quê.
        for (i, bloco) in a.estado.blocos.iter().enumerate() {
            // Apagado: nem moldura de hover/seleção — a área
            // sumiu junto com o texto.
            let selecionado = a.selecao == Selecao::Bloco(i);
            let editando = selecionado && a.editando_bloco;
            if bloco.pagina != pagina || (bloco.apagado() && !editando) {
                continue;
            }
            if !selecionado && a.hover != Some((2, i)) {
                // Folha limpa fora do hover.
                continue;
            }
            // Mesma caixa nos três estados (hover, edição,
            // seleção): a moldura é desenhada aqui, não é a
            // borda do widget do editor — o widget pode passar
            // da caixa por dentro (respiro pra letra não
            // cortar, título condensado) sem a área crescer.
            let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
            let area = reflow::area_bloco_com_margens(bloco, a.estado.margens);
            let mut altura_bloco = area.altura;
            // Bloco editado que estourou a margem de baixo
            // continua na página nova da cópia: a moldura para
            // na margem em vez de atravessar o rodapé.
            if bloco.foi_editado() && !editando {
                altura_bloco = altura_bloco.min((limite - (area.y + desloc)).max(0.0));
            }
            if editando {
                // Fundo da edição só dentro da caixa: texto
                // claro ganha fundo escuro pra leitura, o
                // resto o laranja translúcido de sempre.
                let cor = bloco.formato.cor;
                if cor.r * 0.3 + cor.g * 0.59 + cor.b * 0.11 > 0.7 {
                    contexto.set_source_rgb(0.35, 0.35, 0.35);
                } else {
                    contexto.set_source_rgba(1.0, 0.67, 0.31, 0.10);
                }
                retangulo_arredondado(
                    contexto,
                    area.x - 2.0,
                    area.y + desloc - 2.0,
                    area.largura + 4.0,
                    altura_bloco + 4.0,
                    zoom,
                );
                let _ = contexto.fill();
            }
            // Sobreposição sem empurrão seguro: moldura
            // vermelha sólida no lugar do laranja, junto do
            // aviso no rodapé — nunca silenciosa.
            let sobrepoe = selecionado && decisao_bloco(a, i).sobrepoe_vizinho;
            if sobrepoe {
                contexto.set_source_rgba(0.85, 0.15, 0.1, 0.95);
            } else {
                contexto.set_source_rgba(0.85, 0.45, 0.1, 0.95);
            }
            // Borda sólida sempre (pedido registrado): hover,
            // seleção, edição e sobreposição mudam a cor,
            // nunca o traço.
            contexto.set_line_width(1.4);
            // Moldura justa na área reconhecida (tinta),
            // 2pt de respiro: levantar 0,18*tamanho punha a
            // caixa do título de 60pt 11pt acima da tinta,
            // com a letra cruzando a borda de baixo.
            retangulo_arredondado(
                contexto,
                area.x - 2.0,
                area.y + desloc - 2.0,
                area.largura + 4.0,
                altura_bloco + 4.0,
                zoom,
            );
            let _ = contexto.stroke();
            if selecionado && !editando {
                // Alças de largura (esquerda/direita, no meio):
                // arrastar estica/diminui e o texto requebra.
                // Fora da moldura e proporcionais à altura:
                // centradas na borda, cobriam a primeira/última
                // letra do bloco baixo (EXPERIENCIA registrada).
                let meio_y = area.y + desloc + altura_bloco / 2.0;
                let (raio, centros) = alcas_largura_bloco(area.x, area.largura, altura_bloco, zoom);
                for cx in centros {
                    contexto.set_source_rgb(1.0, 1.0, 1.0);
                    contexto.arc(cx, meio_y, raio, 0.0, std::f64::consts::TAU);
                    let _ = contexto.fill();
                    // Sobrepondo vizinho, a alça acompanha a
                    // moldura vermelha — laranja nela passava
                    // a impressão de seleção normal.
                    if sobrepoe {
                        contexto.set_source_rgba(0.85, 0.15, 0.1, 0.95);
                    } else {
                        contexto.set_source_rgba(0.85, 0.45, 0.1, 0.95);
                    }
                    contexto.set_line_width(1.6 / zoom.max(0.1));
                    contexto.arc(cx, meio_y, raio, 0.0, std::f64::consts::TAU);
                    let _ = contexto.stroke();
                }
            }
        }
        // Imagens originais selecionáveis, onde elas estão na
        // prévia (deslocadas junto com o resto, igual à cópia).
        for (i, original) in a.imagens_originais.iter().enumerate() {
            if original.pagina != pagina || imagem_original_mexida(a, original) {
                continue;
            }
            let desloc = desloc_em(original.area.y);
            let area = original.area.deslocado(0.0, desloc);
            let selecionada = a.selecao == Selecao::ImagemOriginal(i);
            // Empurrada pra página nova na cópia: sem moldura
            // fantasma no rodapé (selecionada continua visível
            // pra não perder o objeto de vista).
            if !selecionada && desloc > 0.5 && area.baixo() > limite + 0.5 {
                continue;
            }
            // Selecionada: moldura/alças uma vez só, por cima
            // do recorte da folha no fim do desenho — aqui
            // dentro duplicava traço e alças. Aqui fica só a
            // demarcação leve de quem é selecionável.
            if !selecionada {
                contexto.set_source_rgba(0.25, 0.45, 0.9, 0.3);
                contexto.set_line_width(0.8);
                contexto.rectangle(area.x, area.y, area.largura, area.altura);
                let _ = contexto.stroke();
            }
        }
    }
    imagens_pagina
}

/// Retângulo com as bordas encaixadas no pixel da tela:
/// esquerda/topo e direita/pé arredondam cada um, a
/// largura/altura sai da diferença — nunca menor que o
/// pedido por mais de meio pixel de cada lado.
fn retangulo_encaixado(
    x: f64,
    y: f64,
    largura: f64,
    altura: f64,
    zoom: f64,
) -> (f64, f64, f64, f64) {
    let encaixe = |v: f64| (v * zoom).round() / zoom;
    let x0 = encaixe(x);
    let y0 = encaixe(y);
    (x0, y0, encaixe(x + largura) - x0, encaixe(y + altura) - y0)
}

/// Geometria das alças de largura do bloco: círculos
/// tangentes por fora da moldura (que fica 2pt além da área),
/// sem cobrir a primeira nem a última letra, e com raio
/// proporcional à altura do bloco baixo. O clique continua
/// com alcance largo em volta da borda, então mover a alça
/// pra fora não piora o arrasto.
fn alcas_largura_bloco(x: f64, largura: f64, altura: f64, zoom: f64) -> (f64, [f64; 2]) {
    // Piso de 2,5px de raio: no zoom 0,3 o teto pela
    // altura do bloco baixo deixava a alça com 1,3px de
    // raio, praticamente invisível — pegada sem desenho.
    // Tangente por fora da moldura, crescer não cobre letra.
    let raio = (4.0 / zoom.max(0.1))
        .min((altura * 0.32).max(1.5 / zoom.max(0.1)))
        .max(2.5 / zoom.max(0.1));
    (raio, [x - 2.0 - raio, x + largura + 2.0 + raio])
}

#[cfg(test)]
mod tests {
    use super::{alcas_largura_bloco, raio_canto_moldura, retangulo_encaixado};

    #[test]
    fn canto_da_moldura_e_so_um_arredondado_leve() {
        // Pedido registrado: era muito redondo, é só um pouco
        // no canto — 2px de tela em qualquer zoom, sem
        // virar pílula em bloco baixo.
        for zoom in [0.5, 1.0, 1.5, 3.0] {
            let raio = raio_canto_moldura(210.0, 14.0, zoom);
            assert!((raio * zoom - 2.0).abs() < 1e-9, "raio {raio} zoom {zoom}");
        }
        assert!(raio_canto_moldura(210.0, 3.0, 1.0) <= 1.5);
    }

    #[test]
    fn alcas_do_bloco_nao_cobrem_as_letras_das_pontas() {
        // Bloco baixo tipo EXPERIENCIA PROFISSIONAL: alça
        // centrada na borda cobria o E e os dois-pontos.
        for zoom in [0.75, 1.0, 1.5] {
            let (raio, [esquerda, direita]) = alcas_largura_bloco(56.0, 210.0, 14.0, zoom);
            assert!(esquerda + raio <= 54.0, "alça esquerda invade a área");
            assert!(direita - raio >= 268.0, "alça direita invade a área");
            assert!(raio * 2.0 <= 14.0, "alça maior que a altura do bloco");
        }
        // Zoom baixo: alça continua visível (raio de pelo
        // menos 2,5px de tela) e fora das letras.
        let (raio, [esquerda, direita]) = alcas_largura_bloco(56.0, 210.0, 14.0, 0.3);
        assert!(raio * 0.3 >= 2.5, "alça invisível no zoom baixo: {raio}");
        assert!(esquerda + raio <= 54.0);
        assert!(direita - raio >= 268.0);
    }

    #[test]
    fn cobertura_encaixada_nao_encolhe() {
        // Caso que deixava pontinhos: posição fracionária e
        // altura que, encaixada sozinha, encolhia a cobertura.
        for zoom in [0.59, 1.0, 1.1, 1.5, 2.0] {
            for y in [332.3, 332.6, 332.9] {
                let (_, ry, _, ra) = retangulo_encaixado(10.4, y, 52.3, 16.4, zoom);
                assert!(ry <= y + 0.5 / zoom, "topo {ry} abaixo de {y} zoom {zoom}");
                assert!(
                    ry + ra >= y + 16.4 - 0.5 / zoom,
                    "pé {} acima de {} zoom {zoom}",
                    ry + ra,
                    y + 16.4
                );
            }
        }
    }
}
