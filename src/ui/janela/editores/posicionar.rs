//! Parte de `editores.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

// Apenas o bloco dono do buffer pode conservar sua digitação e cursor.
// Igualdade textual entre blocos não estabelece propriedade do buffer.
fn texto_para_editor(bloco: &Bloco, atual: &str, modelo_buffer: &str, mesmo_bloco: bool) -> String {
    let buffer_sincronizado = mesmo_bloco
        && bigpdfeditor::modelo::aplicar_case_original(&bloco.texto_original, modelo_buffer)
            == bloco.texto;
    if buffer_sincronizado {
        bigpdfeditor::modelo::aplicar_case_original(&bloco.texto_original, atual)
    } else {
        reflow::texto_abertura_editor(bloco)
    }
}

fn offset_case_original(texto_original: &str, texto: &str, offset: i32) -> i32 {
    let prefixo: String = texto.chars().take(offset.max(0) as usize).collect();
    bigpdfeditor::modelo::aplicar_case_original(texto_original, &prefixo)
        .chars()
        .count() as i32
}

pub(in super::super::super) fn invalidar_buffer_editor(widgets: &Tela) {
    widgets.buffer_bloco.set(None);
    widgets.sincronizando.set(true);
    marcar_quebras_editor(widgets, &[]);
    widgets.texto.buffer().set_text("");
    widgets.entrada.set_text("");
    widgets.sincronizando.set(false);
}

pub(in super::super::super) fn posicionar_editores(app: &Compartilhado, widgets: &Tela) {
    // Fotografia e solta o borrow antes de mexer em widget
    // (sinal reentrante com borrow segurado derrubava o app).
    // Não esconder o editor em uso: esconder derruba o foco e a
    // digitação seguinte (Enter, próxima palavra) cai no vazio.
    pub(in super::super::super) enum Foto {
        Campo {
            pos: (i32, i32, i32, i32),
            texto: String,
            css: String,
            tamanho_px: f64,
            alinhamento: f32,
            zoom: f64,
            formato: Formatacao,
        },
        Bloco {
            indice: usize,
            texto_original: String,
            quebras: Vec<usize>,
            pos: (i32, i32, i32, i32),
            texto: String,
            css: String,
            tamanho_px: f64,
            recuo_px: i32,
            margem_topo_px: i32,
            abaixo_px: i32,
            justificacao: gtk4::Justification,
            quebra_caractere: bool,
            trechos: Vec<TrechoEstilo>,
            espacamento: (f64, f64),
            justificado: Vec<(usize, f64)>,
            estilo_face: (bool, bool),
            zoom: f64,
            tamanho_base: f64,
        },
        Nenhum,
    }
    let foto = {
        let a = app.borrow();
        let (ox, oy) = origem_visual(app, widgets);
        match a.selecao {
            Selecao::Campo(i) if a.editando_campo => match a.estado.campos.get(i) {
                Some(campo) => {
                    let area = campo
                        .area_texto()
                        .deslocado(0.0, deslocamento_em(&a, campo.pagina, campo.area.y));
                    // Caixa do editor EXATAMENTE na área
                    // reconhecida (borda alinhada ao fundo
                    // azul) e base assentada na linha
                    // impressa pelo rise do Pango (ver abaixo),
                    // independente do tamanho: aumentar a
                    // letra cresce pra cima, a base não sobe.
                    Foto::Campo {
                        pos: posicao_editor(a.origem_pagina(campo.pagina), (ox, oy), area, a.zoom),
                        texto: campo.texto.clone(),
                        css: css_editor(&campo.formato, None),
                        tamanho_px: (campo.formato.tamanho * a.zoom).max(1.0),
                        alinhamento: match campo.formato.alinhamento {
                            Alinhamento::Centro => 0.5,
                            Alinhamento::Direita => 1.0,
                            _ => 0.0,
                        },
                        zoom: a.zoom,
                        formato: campo.formato.clone(),
                    }
                }
                None => Foto::Nenhum,
            },
            Selecao::Bloco(i) if a.editando_bloco => match a.estado.blocos.get(i) {
                Some(bloco) => {
                    // Clicar pra editar não aumenta o campo
                    // demarcado: abre do tamanho do bloco
                    // original; só cresce com linha nova de
                    // verdade no texto editado.
                    let altura_editor =
                        super::super::super::tela::altura_editor_bloco(&a, i, bloco);
                    // Caixa exata menor que a linha (título de
                    // 14pt em área de tinta baixa) cortava o
                    // topo e espremia a letra editando (foto
                    // registrada). A caixa cresce o que falta pra
                    // linha inteira, subindo o topo e com
                    // margem interna igual: a base fica onde
                    // estava, a letra aparece inteira.
                    let linhas = bloco.texto.matches('\n').count() + 1;
                    // Editor não condensa nem espaça palavra
                    // como o PDF (Pango sem stretch sintético):
                    // caixa cresce pra largura natural do texto
                    // pra não esconder metade do título
                    // condensado atrás da quebra. Prévia e cópia
                    // continuam fiéis ao original.
                    let mut formato_editor = bloco.formato.clone();
                    if formato_editor.nome_fonte.is_none() {
                        formato_editor.nome_fonte = bloco.fonte_original.clone();
                    }
                    formato_editor.escala_horizontal = 1.0;
                    // Espaçamento de palavras NÃO zera na
                    // medida: a tag do editor aplica o Tw do
                    // PDF e a distribuição do justificado soma
                    // por cima — medir sem Tw contava o respiro
                    // duas vezes, a linha cheia estourava a
                    // margem e a última palavra caía pra linha
                    // de baixo ao abrir (bagunça na margem,
                    // foto registrada). Medir com Tw, a
                    // distribuição só completa o que falta.
                    // Small caps pelos trechos: medir tudo no
                    // tamanho base alargava o editor do título
                    // (Aula 29) muito além da área reconhecida.
                    let escala_trechos = reflow::escala_trechos(bloco, &formato_editor);
                    let largura_natural = bloco
                        .texto
                        .lines()
                        .map(|l| reflow::largura_texto(l, &formato_editor) * escala_trechos)
                        .fold(0.0f64, f64::max);
                    let largura_pagina = a.tamanhos.get(bloco.pagina).map(|t| t.0).unwrap_or(595.0);
                    // Parágrafo de várias linhas (Enter ou
                    // altura de várias linhas): largura é a
                    // original, sem alargar pra natural
                    // desenrolada — alargar fazia 3 linhas
                    // virarem 2 largas ao editar (declaração,
                    // foto registrada). Crescer pra natural só
                    // em linha única de verdade (título
                    // condensado escondia metade do texto).
                    // Multilinha pela conta única de linhas
                    // originais (passo real): limiar fixo
                    // contava 2 linhas de entrelinha apertada
                    // como linha única e o editor alargava
                    // pra natural desenrolada — 2 linhas
                    // viravam 1 ao editar (Montagem).
                    // Multilinha é o original, não o Enter
                    // digitado: linha única curta que ganha
                    // Enter ficava presa na largura estreita
                    // do segmento e o texto virava em pé
                    // (caso registrado). Com Enter novo, expande igual
                    // linha única, até a margem.
                    let multilinha = reflow::linhas_originais_bloco(bloco) > 1.0;
                    let largura_editor = if multilinha {
                        // Mesma largura de quebra da prévia:
                        // caixa só na área detectada quebrava
                        // em 3 o bloco caligráfico de 2 linhas
                        // dos Poemas (fonte de tela mais larga
                        // que a tinta), e a prévia em 2.
                        // Centrado ganha respiro extra: o Pango
                        // desenha a caligrafia mais larga que a
                        // medida do reflow e o "casa!" caía pra
                        // 3ª linha cortada. Justificado/esquerda
                        // não alarga: a largura é a margem e
                        // alargar desenrolava o parágrafo.
                        let base = reflow::largura_bloco(bloco).max(bloco.largura_atual());
                        if bloco.formato.alinhamento == Alinhamento::Centro {
                            let margem = 24.0;
                            let centro =
                                bloco.area.x + bloco.deslocamento.0 + bloco.largura_atual() / 2.0;
                            let disponivel =
                                2.0 * (centro - margem).min(largura_pagina - margem - centro);
                            (base * 1.18).min(disponivel.max(base))
                        } else {
                            // Mesma largura da prévia depois de
                            // sair da edição. Os 8pt extras
                            // deixavam mais texto caber no editor
                            // e a prévia quebrava uma linha a mais,
                            // diferença que crescia com o zoom.
                            base
                        }
                    } else {
                        // Só passa da área se o texto natural
                        // (condensado no PDF) não couber nela;
                        // a moldura continua a da área, o
                        // widget transparente é que respira.
                        // Mesmo disponível da largura_bloco
                        // (margem de 24 da folha): editor
                        // mais largo que a prévia quebrava
                        // a linha num ponto e a prévia em
                        // outro (Aula 29 + muitos 9).
                        let disponivel = {
                            let margem = 24.0;
                            let x = bloco.area.x + bloco.deslocamento.0;
                            let atual = bloco.largura_atual();
                            match bloco.formato.alinhamento {
                                Alinhamento::Centro => {
                                    let centro = x + atual / 2.0;
                                    2.0 * (centro - margem).min(largura_pagina - margem - centro)
                                }
                                Alinhamento::Direita => x + atual - margem,
                                _ => largura_pagina - margem - x,
                            }
                            .max(reflow::largura_bloco(bloco))
                        };
                        if reflow::ancora_linha_unica(bloco, bloco.largura_atual()) {
                            // Título longo ancorado: editor na
                            // largura de abertura, acréscimo
                            // desce igual à prévia/cópia.
                            reflow::largura_bloco(bloco)
                        } else {
                            reflow::largura_bloco(bloco)
                                .max((largura_natural + 2.0).min(disponivel))
                        }
                    };
                    let largura_editor =
                        reflow::limitar_largura_margens(bloco, largura_editor, a.estado.margens);
                    // Linhas do bloco original também contam:
                    // caixa cortava a última linha quando a
                    // medida estimava menos linhas que a folha.
                    let linhas_originais =
                        (reflow::linhas_originais_bloco(bloco) as usize).max(linhas);
                    // Small caps medido no tamanho base
                    // estimava 2 linhas no título de 1: caixa
                    // crescia, margem do topo empurrava o
                    // texto e cortava topo/base (Aula 29).
                    let linhas_editor = reflow::quebrar_paragrafo_medido(
                        &bloco.texto,
                        largura_editor,
                        &formato_editor,
                        &|t| reflow::largura_texto(t, &formato_editor) * escala_trechos,
                    )
                    .len()
                    .max(linhas_originais);
                    // +6px de respiro: célula pequena do
                    // Gabarito ainda cortava topo/base com a
                    // caixa só na altura da linha.
                    let altura_minima =
                        linhas_editor as f64 * bloco.formato.altura_linha() + 6.0 / a.zoom;
                    let extra_linhas = (altura_minima - altura_editor).max(0.0);
                    // Respiro pra cima só no título de 1
                    // linha: bloco que cresceu pra várias
                    // linhas digitando subia a caixa e a
                    // primeira linha cortava/espremia no
                    // topo (Aula 29 + muitos 9). Cresceu,
                    // a caixa desce a partir do topo original.
                    // Título que ganha Enter/espaço no fim
                    // mantém o respiro de quando abriu: tirar
                    // a margem ao virar 2 linhas mexia o topo
                    // e a primeira linha pulava em vez de o
                    // bloco só crescer pra baixo.
                    let margem_topo_px = if reflow::linhas_originais_bloco(bloco) <= 1.0 {
                        (extra_linhas * 0.75 * a.zoom).round() as i32
                    } else {
                        0
                    };
                    // A margem de topo fica dentro do TextView. Somá-la
                    // à altura evita que ela consuma o espaço da última
                    // linha (texto visível cortado no pé da moldura).
                    let extra = extra_linhas + margem_topo_px as f64 / a.zoom.max(0.1);
                    // Sem folga extra: largura_bloco já traz a
                    // folga do conteúdo; somar outra alargava
                    // o editor além da área do hover (Aula 29).
                    // Linha única centrada/direita que cresceu:
                    // o editor expande ancorado pelo
                    // alinhamento, igual à prévia — manter o x
                    // original fazia o texto vazar pra direita
                    // editando e pular ao sair (Aula 29).
                    // Caixa mais larga que a área ancora pelo
                    // alinhamento também no multilinha: centro
                    // expande pros dois lados, senão o texto
                    // centrado pula pra direita ao editar.
                    let x_editor = {
                        match bloco.formato.alinhamento {
                            Alinhamento::Centro => {
                                bloco.area.x + bloco.deslocamento.0 + bloco.largura_atual() / 2.0
                                    - largura_editor / 2.0
                            }
                            Alinhamento::Direita => {
                                bloco.area.x + bloco.deslocamento.0 + bloco.largura_atual()
                                    - largura_editor
                            }
                            _ => bloco.area.x + bloco.deslocamento.0,
                        }
                    };
                    // O Pango assenta a tinta abaixo do topo
                    // da linha (ascent da fonte maior que a
                    // tinta): sem compensar, o texto do editor
                    // abria ~0,15 tamanho abaixo da tinta
                    // original e cruzava a borda de baixo da
                    // moldura (título dos Poemas). Compensa
                    // proporcional ao tamanho e à entrelinha.
                    let fator_linha = if bloco.formato.espacamento_linhas < 0.95 {
                        bloco.formato.espacamento_linhas.clamp(0.35, 1.0)
                    } else {
                        1.18
                    };
                    let correcao_tinta = bloco.formato.tamanho * (0.04 + 0.09 * fator_linha);
                    let area = Retangulo::new(
                        x_editor - 1.0 / a.zoom,
                        // Sem subida extra de 2px: medido
                        // clicando nos arquivos reais (ficha,
                        // Gabarito, currículo, sintético), o
                        // editor abria 1–4px ACIMA da tinta
                        // original; a correção de tinta já
                        // compensa o ascent do Pango.
                        bloco.area.y - margem_topo_px as f64 / a.zoom - correcao_tinta
                            + bloco.deslocamento.1
                            + deslocamento_em(&a, bloco.pagina, bloco.area.y),
                        largura_editor + 2.0 / a.zoom,
                        altura_editor + extra,
                    );
                    Foto::Bloco {
                        indice: i,
                        texto_original: bloco.texto_original.clone(),
                        quebras: if bloco.texto == bloco.texto_original {
                            bloco.quebras_originais.clone()
                        } else {
                            Vec::new()
                        },
                        pos: posicao_editor(a.origem_pagina(bloco.pagina), (ox, oy), area, a.zoom),
                        // Abertura fiel: linhas originais como
                        // quebra dura, sem o Gtk requebrar com
                        // a métrica da fonte de tela. Buffer já
                        // nessa exibição (editando) fica como
                        // está: trocar o texto resetava cursor.
                        texto: {
                            let buffer = widgets.texto.buffer();
                            let (inicio, fim) = buffer.bounds();
                            let atual = buffer.text(&inicio, &fim, false).to_string();
                            let modelo_buffer = modelo_do_buffer(widgets, i, bloco, &atual);
                            texto_para_editor(
                                bloco,
                                &atual,
                                &modelo_buffer,
                                widgets.buffer_bloco.get() == Some(i),
                            )
                        },
                        // Trecho misto: estilo é por trecho
                        // (tags), não o do primeiro achatando tudo.
                        css: css_editor(
                            &{
                                let mut f = bloco.formato.clone();
                                if !multilinha {
                                    // Linha única: line-height
                                    // proporcional espremia a
                                    // letra (título Aula 29).
                                    f.espacamento_linhas = 1.0;
                                }
                                if !bloco.trechos.is_empty() {
                                    f.negrito = false;
                                    f.italico = false;
                                }
                                f
                            },
                            bloco.fonte_original.as_ref().and_then(|nome| {
                                a.fontes_tela.get(&bigpdfeditor::fonte_tela::chave_cache(
                                    nome,
                                    bloco.fonte_recurso.as_deref(),
                                    bloco.pagina,
                                    &bloco.texto_original,
                                ))
                            }),
                        ),
                        // Linha única centrada/direita em caixa
                        // mais larga que a área: justificacao é
                        // Left (ver abaixo) e a caixa ancora pelo
                        // alinhamento, então sem recuo o texto
                        // nascia deslocado pra esquerda da tinta
                        // original (currículo: -3px medidos).
                        // Recuo devolve o texto ao x original.
                        // Editado, não: a caixa já expandiu
                        // ancorada pelo alinhamento e o recuo
                        // roubava largura dela — título
                        // centrado que crescia ("CURRÍCULO
                        // SIM", foto registrada) quebrava a
                        // última letra pra linha de baixo e o
                        // editor rolava a primeira pra fora
                        // da moldura. Editado centra/ancora
                        // na caixa expandida (justificação
                        // abaixo), igual à prévia.
                        recuo_px: ((bloco.formato.recuo_primeira_linha
                            + if multilinha || bloco.foi_editado() {
                                0.0
                            } else {
                                let folga = (largura_editor - bloco.largura_atual()).max(0.0);
                                match bloco.formato.alinhamento {
                                    Alinhamento::Centro => folga / 2.0,
                                    Alinhamento::Direita => folga,
                                    _ => 0.0,
                                }
                            })
                            * a.zoom)
                            .round() as i32,
                        margem_topo_px,
                        // Espaçamento entre linhas do original
                        // (1,25*tamanho*espaçamento) sem
                        // line-height CSS espremendo a letra.
                        abaixo_px: ((bloco.formato.altura_linha() - bloco.formato.tamanho * 1.18)
                            * a.zoom)
                            .round()
                            .clamp(0.0, 200.0) as i32,
                        // Linha única: esquerda sempre no editor.
                        // Centro/direita detectado numa linha só
                        // deslocava o texto dentro da folga da
                        // caixa ao clicar (título pulando pra
                        // direita); alinhamento vale no desenho
                        // final e em parágrafo com quebra.
                        justificacao: match bloco.formato.alinhamento {
                            // Linha única de verdade: esquerda.
                            // Parágrafo sem Enter guardado mas
                            // com altura de várias linhas
                            // (centrado dos Poemas) mantém o
                            // alinhamento — sem isso abria à
                            // esquerda com o ícone no centro.
                            // Linha única editada centrada/
                            // direita: alinhamento na caixa
                            // expandida, sem recuo (acima).
                            Alinhamento::Centro if !multilinha && bloco.foi_editado() => {
                                gtk4::Justification::Center
                            }
                            Alinhamento::Direita if !multilinha && bloco.foi_editado() => {
                                gtk4::Justification::Right
                            }
                            _ if !multilinha => gtk4::Justification::Left,
                            Alinhamento::Centro => gtk4::Justification::Center,
                            Alinhamento::Direita => gtk4::Justification::Right,
                            Alinhamento::Justificado => gtk4::Justification::Fill,
                            Alinhamento::Esquerda => gtk4::Justification::Left,
                        },
                        // Fator medido por bloco (ver abaixo):
                        // equivalente mais larga que a do PDF
                        // só encolhe o que a linha mais larga
                        // passa da caixa.
                        // Kern negativo (TJ apertado) não cabe
                        // na tag: encolhe o tamanho do editor
                        // na proporção, pra linha quebrar onde
                        // quebra na folha.
                        tamanho_px: (bloco.formato.tamanho
                            * if bloco.formato.espacamento_letras < 0.0
                                && bloco.formato.tamanho > 0.0
                            {
                                (1.0 + bloco.formato.espacamento_letras / bloco.formato.tamanho)
                                    .clamp(0.85, 1.0)
                            } else {
                                1.0
                            }
                            * a.zoom
                            // Medido neste bloco: linha original
                            // mais larga cabendo na caixa, fator
                            // 1 (abrir é no-op); não cabendo,
                            // encolhe só o que falta. O 0,99
                            // global encolhia até quem cabia.
                            // Medida de verdade no Pango, com a
                            // fonte que a tela vai usar — só ela:
                            // somar o fator interno (fonte do
                            // documento) encolhia duas vezes e o
                            // texto abria visivelmente menor
                            // (caso registrado). Quem desenha é o Pango;
                            // a quebra do modelo é outra conta.
                            * fator_pango_editor(
                                widgets,
                                bloco,
                                // Título longo ancorado: fator
                                // mira a largura de abertura, pra
                                // primeira linha não crescer ao
                                // quebrar pra segunda (foto
                                // registrada). Segmento curto que
                                // expande mira a caixa expandida:
                                // mirar a largura original
                                // encolhia a fonte do editor
                                // ("29" a 80%) e a prévia, em
                                // tamanho cheio, quebrava em
                                // outro lugar ao sair — editar
                                // e sair mostravam coisas
                                // diferentes (fotos registradas).
                                if reflow::ancora_linha_unica(bloco, bloco.largura_atual()) {
                                    bloco.largura_atual()
                                } else {
                                    largura_editor
                                },
                                a.zoom,
                                &a,
                            ))
                        .max(1.0),
                        // Linha única original crescendo:
                        // quebra por caractere, o excesso
                        // desce e a primeira linha fica a
                        // original — quebra por palavra
                        // derrubava a última palavra inteira
                        // e a primeira mexia (foto registrada).
                        quebra_caractere: !multilinha,
                        trechos: bloco.trechos.clone(),
                        espacamento: (
                            bloco.formato.espacamento_letras,
                            bloco.formato.espacamento_palavras,
                        ),
                        // Justificado abre encostado na margem:
                        // extra por espaço medido por linha.
                        justificado: reflow::distribuicao_justificada(
                            bloco,
                            largura_editor,
                            &formato_editor,
                            escala_trechos,
                        ),
                        zoom: a.zoom,
                        tamanho_base: bloco.formato.tamanho,
                        estilo_face: if bloco.formato.nome_fonte.is_some() {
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
                        },
                    }
                }
                None => Foto::Nenhum,
            },
            _ => Foto::Nenhum,
        }
    };
    match foto {
        Foto::Campo {
            pos,
            texto,
            css,
            tamanho_px,
            alinhamento,
            zoom,
            formato,
        } => {
            // Tamanho absoluto no Entry: pt*zoom em px de
            // verdade, sem escala de texto do sistema.
            // Rise assenta a base na linha impressa (2pt
            // acima do pé do campo) independente do tamanho:
            // sem ele o Entry centra a letra na caixa e
            // aumentar o tamanho fazia o texto subir; com
            // padding pra compensar, campo baixo espremia e
            // cortava a letra. Rise desloca o glifo sem
            // comer a caixa exata.
            let escala = gtk4::pango::SCALE as f64;
            let mut desc = gtk4::pango::FontDescription::new();
            desc.set_family(formato.nome_tela_fonte());
            desc.set_absolute_size(tamanho_px * escala);
            if formato.negrito {
                desc.set_weight(gtk4::pango::Weight::Bold);
            }
            if formato.italico {
                desc.set_style(gtk4::pango::Style::Italic);
            }
            let layout = widgets.entrada.create_pango_layout(Some("Ag"));
            layout.set_font_description(Some(&desc));
            let altura_layout = layout.extents().1.height() as f64 / escala;
            let base_natural = 1.0
                + (pos.3 as f64 - 2.0 - altura_layout) / 2.0
                + layout.baseline() as f64 / escala;
            let base_alvo = pos.3 as f64 - 2.0 * zoom + 1.0;
            let rise = base_natural - base_alvo;
            let attrs = gtk4::pango::AttrList::new();
            attrs.insert(gtk4::pango::AttrSize::new_size_absolute(
                (tamanho_px * escala) as i32,
            ));
            attrs.insert(gtk4::pango::AttrInt::new_rise((rise * escala) as i32));
            // Tc/Tw do campo via Pango (CSS word-spacing não
            // existe no GTK): geral Tc, espaço Tc+Tw.
            if formato.espacamento_letras.abs() > 0.01 || formato.espacamento_palavras.abs() > 0.01
            {
                let mut geral = gtk4::pango::AttrInt::new_letter_spacing(
                    (formato.espacamento_letras * zoom * escala).round() as i32,
                );
                geral.set_start_index(0);
                geral.set_end_index(u32::MAX);
                attrs.insert(geral);
                if formato.espacamento_palavras.abs() > 0.01 {
                    for (byte, c) in texto.char_indices() {
                        if c == ' ' {
                            let mut espaco = gtk4::pango::AttrInt::new_letter_spacing(
                                ((formato.espacamento_letras + formato.espacamento_palavras)
                                    * zoom
                                    * escala)
                                    .round() as i32,
                            );
                            espaco.set_start_index(byte as u32);
                            espaco.set_end_index(byte as u32 + 1);
                            attrs.insert(espaco);
                        }
                    }
                }
            }
            widgets.entrada.set_attributes(&attrs);
            posicionar_na_camada(widgets, &widgets.entrada, pos);
            gtk4::prelude::EditableExt::set_alignment(&widgets.entrada, alinhamento);
            if widgets.entrada.text() != texto {
                widgets.sincronizando.set(true);
                widgets.entrada.set_text(&texto);
                widgets.sincronizando.set(false);
                // Reabrir/trocar de campo: cursor no fim, sem
                // seleção — texto existente fica pra continuar,
                // a primeira tecla não apaga tudo.
                gtk4::prelude::EditableExt::set_position(&widgets.entrada, -1);
            }
            widgets.provedor_editor.load_from_data(&css);
            widgets.texto.set_visible(false);
            widgets.entrada.set_visible(true);
            widgets.entrada.queue_resize();
        }
        Foto::Bloco {
            indice,
            texto_original,
            quebras,
            pos,
            texto,
            css,
            tamanho_px,
            recuo_px,
            margem_topo_px,
            abaixo_px,
            justificacao,
            quebra_caractere,
            trechos,
            espacamento,
            justificado,
            estilo_face,
            zoom,
            tamanho_base,
        } => {
            posicionar_na_camada(widgets, &widgets.texto, pos);
            widgets.texto.set_right_margin(0);
            widgets.texto.set_top_margin(margem_topo_px);
            widgets.texto.set_left_margin(0);
            widgets.texto.set_pixels_below_lines(abaixo_px);
            widgets.texto.set_pixels_inside_wrap(abaixo_px);
            // Recuo vai por tag só no primeiro parágrafo
            // (ver aplicar_recuo_editor): indent da vista
            // recuava toda linha da abertura com quebra dura.
            widgets.texto.set_indent(0);
            widgets.texto.set_justification(justificacao);
            widgets.texto.set_wrap_mode(if quebra_caractere {
                gtk4::WrapMode::Char
            } else {
                gtk4::WrapMode::WordChar
            });
            let buffer = widgets.texto.buffer();
            let mesmo_bloco = widgets.buffer_bloco.get() == Some(indice);
            let (inicio, fim) = buffer.bounds();
            let texto_mudou = buffer.text(&inicio, &fim, false) != texto;
            if texto_mudou {
                // Trocar o texto reseta cursor e seleção:
                // guarda os offsets e devolve clampados, pra
                // nenhum reset futuro jogar o cursor pro fim
                // nem apagar a seleção no meio do gesto.
                let (cursor, ancora) = if mesmo_bloco {
                    let (de, ate) = buffer.bounds();
                    let atual = buffer.text(&de, &ate, false);
                    (
                        offset_case_original(
                            &texto_original,
                            &atual,
                            buffer.iter_at_mark(&buffer.get_insert()).offset(),
                        ),
                        offset_case_original(
                            &texto_original,
                            &atual,
                            buffer.iter_at_mark(&buffer.selection_bound()).offset(),
                        ),
                    )
                } else {
                    (
                        buffer.iter_at_mark(&buffer.get_insert()).offset(),
                        buffer.iter_at_mark(&buffer.selection_bound()).offset(),
                    )
                };
                widgets.sincronizando.set(true);
                buffer.set_text(&texto);
                widgets.sincronizando.set(false);
                let total = buffer.char_count();
                buffer.select_range(
                    &buffer.iter_at_offset(cursor.clamp(0, total)),
                    &buffer.iter_at_offset(ancora.clamp(0, total)),
                );
            }
            if !mesmo_bloco || texto_mudou {
                marcar_quebras_editor(widgets, &quebras);
            }
            widgets.buffer_bloco.set(Some(indice));
            // Sempre: reabrir o mesmo texto não pode herdar
            // tags do bloco anterior nem perder os trechos.
            aplicar_trechos_editor(
                &buffer,
                &trechos,
                estilo_face,
                tamanho_px,
                zoom,
                tamanho_base,
            );
            aplicar_recuo_editor(&buffer, recuo_px);
            aplicar_tamanho_absoluto(&buffer, tamanho_px);
            aplicar_espacamento_editor(&buffer, espacamento.0 * zoom, espacamento.1 * zoom);
            aplicar_justificado_editor(
                &buffer,
                &justificado,
                (espacamento.0 + espacamento.1) * zoom,
                zoom,
            );
            widgets.provedor_editor.load_from_data(&css);
            widgets.entrada.set_visible(false);
            widgets.texto.set_visible(true);
            widgets.texto.queue_resize();
        }
        Foto::Nenhum => {
            widgets.entrada.set_visible(false);
            widgets.texto.set_visible(false);
        }
    }
    mostrar_sugestao(app, widgets);
}

#[cfg(test)]
mod testes_case_editor {
    use super::*;

    #[test]
    fn texto_digitado_em_bloco_caixa_alta_aparece_maiusculo() {
        let mut bloco = Bloco::caixa_texto(0, (0.0, 0.0), Formatacao::default());
        bloco.texto_original = "EXPERIENCIA PROFISSIONAL".into();
        bloco.texto = "EXPERIENCIA NOVA".into();
        assert_eq!(
            texto_para_editor(&bloco, "experiencia nova", "experiencia nova", true),
            "EXPERIENCIA NOVA"
        );
        bloco.texto_original = "Experiencia profissional".into();
        bloco.texto = "experiencia nova".into();
        assert_eq!(
            texto_para_editor(&bloco, "experiencia nova", "experiencia nova", true),
            "experiencia nova"
        );
    }

    #[test]
    fn cursor_mapeia_expansao_de_caixa_unicode() {
        assert_eq!(offset_case_original("ABC", "aß", 2), 3);
    }
}

/// Fator de abertura medido no Pango com a família que o
/// editor realmente usa (embutida/exata ou substituta do
/// sistema), trechos de estilo e Tc/Tw incluídos. A conta
/// interna mede na fonte do documento; quando a substituta
/// é mais larga, só o Pango sabe quanto encolher pra linha
/// cheia não quebrar na margem ao abrir.
fn fator_pango_editor(
    widgets: &Tela,
    bloco: &Bloco,
    largura_editor: f64,
    zoom: f64,
    a: &App,
) -> f64 {
    if bloco.eh_inserido() || bloco.formato.nome_fonte.is_some() || zoom <= 0.0 {
        return 1.0;
    }
    let familia = bloco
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
        .unwrap_or_else(|| bloco.formato.familia.nome_tela().to_string());
    let escala = gtk4::pango::SCALE as f64;
    let mut desc = gtk4::pango::FontDescription::new();
    desc.set_family(&familia);
    desc.set_absolute_size(bloco.formato.tamanho * zoom * escala);
    if bloco.formato.negrito && bloco.trechos.is_empty() {
        desc.set_weight(gtk4::pango::Weight::Bold);
    }
    if bloco.formato.italico && bloco.trechos.is_empty() {
        desc.set_style(gtk4::pango::Style::Italic);
    }
    let linhas = reflow::linhas_texto_original(bloco);
    let mut inicio_linha = 0usize;
    let mut mais_larga = 0.0f64;
    for (indice, linha) in linhas.iter().enumerate() {
        let layout = widgets.texto.create_pango_layout(Some(linha));
        layout.set_font_description(Some(&desc));
        let attrs = gtk4::pango::AttrList::new();
        // Tc em tudo, Tc+Tw nos espaços: igual às tags.
        let tc = (bloco.formato.espacamento_letras * zoom * escala).round() as i32;
        if tc > 0 {
            let mut attr = gtk4::pango::AttrInt::new_letter_spacing(tc);
            attr.set_start_index(0);
            attr.set_end_index(linha.len() as u32);
            attrs.insert(attr);
        }
        let tw = ((bloco.formato.espacamento_letras + bloco.formato.espacamento_palavras)
            * zoom
            * escala)
            .round() as i32;
        if tw > 0 {
            for (byte, c) in linha.char_indices() {
                if c == ' ' {
                    let mut attr = gtk4::pango::AttrInt::new_letter_spacing(tw);
                    attr.set_start_index(byte as u32);
                    attr.set_end_index((byte + 1) as u32);
                    attrs.insert(attr);
                }
            }
        }
        // Trechos de estilo da linha (negrito no fim conta).
        let fim_linha = inicio_linha + linha.chars().count();
        for trecho in &bloco.trechos {
            let de = trecho.inicio.max(inicio_linha);
            let ate = trecho.fim.min(fim_linha);
            if de >= ate {
                continue;
            }
            let byte_de: usize = linha
                .chars()
                .take(de - inicio_linha)
                .map(|c| c.len_utf8())
                .sum();
            let byte_ate: usize = linha
                .chars()
                .take(ate - inicio_linha)
                .map(|c| c.len_utf8())
                .sum();
            if trecho.negrito {
                let mut attr = gtk4::pango::AttrInt::new_weight(gtk4::pango::Weight::Bold);
                attr.set_start_index(byte_de as u32);
                attr.set_end_index(byte_ate as u32);
                attrs.insert(attr);
            }
            if trecho.italico {
                let mut attr = gtk4::pango::AttrInt::new_style(gtk4::pango::Style::Italic);
                attr.set_start_index(byte_de as u32);
                attr.set_end_index(byte_ate as u32);
                attrs.insert(attr);
            }
            if let Some(tamanho) = trecho.tamanho {
                let mut attr = gtk4::pango::AttrSize::new_size_absolute(
                    (tamanho * zoom * escala).round() as i32,
                );
                attr.set_start_index(byte_de as u32);
                attr.set_end_index(byte_ate as u32);
                attrs.insert(attr);
            }
        }
        layout.set_attributes(Some(&attrs));
        let recuo = if indice == 0 {
            bloco.formato.recuo_primeira_linha.max(0.0)
        } else {
            0.0
        };
        let largura = layout.pixel_size().0 as f64 / zoom + recuo;
        mais_larga = mais_larga.max(largura);
        inicio_linha = fim_linha + 1;
    }
    // Folga mínima pro cursor do GtkTextView: o editor não
    // tem margem nem borda (zeradas na construção), então
    // 5pt com a medida só do Pango; os 10pt de antes
    // encolhiam
    // visivelmente ao abrir a edição (percebido em uso);
    // medir encostado no alvo, sem folga nenhuma,
    // quebrava a linha cheia por arredondamento.
    let alvo = (largura_editor - 5.0).max(1.0);
    if mais_larga <= alvo {
        1.0
    } else {
        (alvo / mais_larga).clamp(0.80, 1.0)
    }
}

#[cfg(test)]
mod testes_dono_buffer {
    use super::*;

    #[test]
    fn outro_documento_usa_texto_do_modelo_mesmo_no_mesmo_indice() {
        let mut bloco = Bloco::caixa_texto(0, (100.0, 100.0), Formatacao::default());
        bloco.texto_original = "Texto do novo PDF".into();
        bloco.texto = bloco.texto_original.clone();
        assert_eq!(
            texto_para_editor(
                &bloco,
                "Texto do PDF anterior",
                "Texto do PDF anterior",
                false
            ),
            "Texto do novo PDF"
        );
        bloco.texto = "Digitando agora".into();
        assert_eq!(
            texto_para_editor(&bloco, "Digitando agora", "Digitando agora", true),
            "Digitando agora"
        );
    }

    #[test]
    fn buffer_antigo_nao_recoloca_texto_removido_do_bloco() {
        let mut bloco = Bloco::caixa_texto(0, (100.0, 100.0), Formatacao::default());
        bloco.texto_original = "CURRÍCULO TESTE DE EDIÇÃO".into();
        bloco.texto = "CURRÍCULO TESTE EDIÇÃO".into();

        assert_eq!(
            texto_para_editor(
                &bloco,
                "CURRÍCULO TESTE DE EDIÇÃO",
                "CURRÍCULO TESTE DE EDIÇÃO",
                true,
            ),
            "CURRÍCULO TESTE EDIÇÃO"
        );
    }
}
