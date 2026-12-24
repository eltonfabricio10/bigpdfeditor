//! Parte de `janela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::acoes::{
    abrir_configuracoes, alinhar_na_folha, apagar_forma, apagar_imagem, apagar_pagina,
    duplicar_pagina, escolher_imagem, escolher_salvar, girar_imagem, girar_pagina,
    inserir_assinatura, inserir_data, inserir_forma, inserir_pagina_branco, tamanho_imagem_cm,
};
use super::super::barra::{AcaoBarra, Barra, ContextoPainel, PainelExtras, RECUO_PT};
use super::super::clique::{atualizar_arrasto, clicar_folha, comecar_arrasto, proximo_campo};
use super::super::dialogos::{
    abrir_com_confirmacao, confirmar_fechamento, confirmar_saida, pedir_senha,
};
use super::super::tela::{desenhar, deslocamento_em, guardar_cache, renderizar_pagina};
use super::*;
use super::{icones, motor};
use bigpdfeditor::config::Config;
use bigpdfeditor::historico::Historico;
use bigpdfeditor::idioma::{Idioma, Textos, preencher};
use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf, reflow};
use gtk4::cairo;
use gtk4::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;

pub(in super::super) fn css_editor(
    formato: &Formatacao,
    zoom: f64,
    fonte_tela: Option<&bigpdfeditor::fonte_tela::FonteTela>,
    // Campo: quanto a base assentada na linha impressa fica
    // abaixo do assentamento antigo (0 no bloco).
    base_extra: f64,
) -> String {
    // Prioridade é do PDF: fonte embutida/exata primeiro,
    // equivalente de reserva pro caractere sem glifo.
    // Fonte escolhida pelo nome manda na tela; sem escolha,
    // prioridade é a detectada do PDF.
    let familias = match (&formato.nome_fonte, fonte_tela) {
        (Some(nome), _) => format!(
            "\"{}\", \"{}\"",
            nome.replace('"', ""),
            formato.familia.nome_tela()
        ),
        (None, Some(fonte)) => fonte.familias_css(formato.familia),
        (None, None) => format!("\"{}\"", formato.familia.nome_tela()),
    };
    let reserva = match formato.familia {
        Familia::SemSerifa => "Sans",
        Familia::ComSerifa => "Serif",
        Familia::Mono => "Monospace",
    };
    format!(
        // Sem font-size no CSS: px de CSS passa pela escala de
        // texto/DPI do sistema e o texto "aumentava" ao clicar
        // em máquina com escala != 1. O tamanho vai absoluto
        // pelo Pango (tamanho_px), igual ao pt*zoom da folha.
        ".bloco-folha, .bloco-folha text, .campo-folha {{ \
         font-family: {}, {}; line-height: {}px; \
         color: {}; font-weight: {}; font-style: {}; \
         text-decoration: {}; padding: 0; min-height: 0; background-color: {}; }} \
         .campo-folha {{ padding-top: {}px; padding-bottom: {}px; }}",
        familias,
        reserva,
        (formato.altura_linha() * zoom).max(1.0),
        formato.cor.para_hex(),
        if formato.negrito { "bold" } else { "normal" },
        if formato.italico { "italic" } else { "normal" },
        if formato.sublinhado {
            "underline"
        } else {
            "none"
        },
        // Texto claro (branco sobre célula cinza) não some:
        // fundo do editor escuro só pra leitura, cor real
        // do texto não muda na cópia.
        if formato.cor.r * 0.3 + formato.cor.g * 0.59 + formato.cor.b * 0.11 > 0.7 {
            "#5a5a5a"
        } else {
            "transparent"
        },
        // Entry centra o texto na caixa; o padding desloca
        // metade do valor. Base digitando = base final
        // assentada na linha impressa, sem pulo ao sair/Tab,
        // borda no fundo reconhecido.
        (2.0 * (base_extra - (formato.tamanho * 0.29 + 1.0)) * zoom).max(0.0),
        (2.0 * ((formato.tamanho * 0.29 + 1.0) - base_extra) * zoom).max(0.0),
    )
}

/// Resolve a fonte de tela do parágrafo selecionado, uma vez
/// por fonte/documento (cache): embutida do PDF primeiro,
/// família exata do sistema depois, equivalente por último.
pub(in super::super) fn resolver_fonte_tela(app: &Compartilhado, widgets: &Tela) {
    let pedido = {
        let a = app.borrow();
        let Selecao::Bloco(i) = a.selecao else {
            return;
        };
        let Some(bloco) = a.estado.blocos.get(i) else {
            return;
        };
        let Some(nome) = bloco.fonte_original.clone() else {
            return;
        };
        if a.fontes_tela.contains_key(&nome) {
            return;
        }
        let origem = a
            .estado
            .paginas
            .get(bloco.pagina)
            .and_then(|p| p.origem)
            .unwrap_or(bloco.pagina);
        (
            nome,
            bloco.fonte_recurso.clone(),
            origem,
            bloco.texto_original.clone(),
            bloco.formato.negrito,
            bloco.formato.italico,
            a.caminho.clone(),
            a.senha.as_ref().map(|s| s.copia()),
        )
    };
    let (nome, recurso, origem, texto, negrito, italico, caminho, mut senha) = pedido;
    // 1) Embutida no PDF, se aproveitável e a licença permitir.
    let mut embutida_nome: Option<String> = None;
    if let (Some(caminho), Some(recurso)) = (&caminho, &recurso) {
        let senha_texto = senha
            .as_ref()
            .and_then(|b| std::str::from_utf8(b).ok().map(|s| s.to_string()));
        if let Some(embutida) = bigpdfeditor::fonte_tela::extrair_embutida(
            caminho,
            senha_texto.as_deref(),
            origem,
            recurso,
            &texto,
        ) {
            // Arquivo temporário seguro, fora do projeto, só pra
            // edição; apagado ao fechar/trocar de documento.
            let temporario = std::env::temp_dir().join(format!(
                "bigpdfeditor-fonte-{}-{}.{}",
                std::process::id(),
                nome.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>(),
                embutida.extensao
            ));
            let escreveu = std::fs::write(&temporario, &embutida.bytes).is_ok();
            if escreveu {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(
                        &temporario,
                        std::fs::Permissions::from_mode(0o600),
                    );
                }
                // Família como o sistema lê do arquivo, a que
                // corresponde ao nome do documento: a lista
                // vem `DejaVu Sans,DejaVu Sans Condensed` e a
                // primeira perdia a largura condensada.
                let familia = std::process::Command::new("fc-query")
                    .args(["-f", "%{family}", temporario.to_string_lossy().as_ref()])
                    .output()
                    .ok()
                    .and_then(|saida| {
                        bigpdfeditor::fonte_tela::familia_preferida(
                            &String::from_utf8_lossy(&saida.stdout),
                            &nome,
                        )
                    });
                let carregou = familia.is_some()
                    && widgets
                        .texto
                        .pango_context()
                        .font_map()
                        .map(|mapa| {
                            // FFI fontconfig+PangoFT2: registra a
                            // fonte embutida só neste processo
                            // (pango_font_map_add_font_file só
                            // existe no Pango >= 1.56).
                            use gtk4::glib::translate::ToGlibPtr;
                            let caminho =
                                std::ffi::CString::new(temporario.to_string_lossy().as_bytes());
                            match caminho {
                                Ok(caminho) => unsafe {
                                    #[link(name = "fontconfig")]
                                    unsafe extern "C" {
                                        pub(in super::super) fn FcConfigAppFontAddFile(
                                            config: *mut std::ffi::c_void,
                                            file: *const u8,
                                        ) -> i32;
                                    }
                                    #[link(name = "pangoft2-1.0")]
                                    unsafe extern "C" {
                                        pub(in super::super) fn pango_fc_font_map_config_changed(
                                            map: *mut std::ffi::c_void,
                                        );
                                    }
                                    let ok = FcConfigAppFontAddFile(
                                        std::ptr::null_mut(),
                                        caminho.as_ptr() as *const u8,
                                    ) != 0;
                                    if ok {
                                        pango_fc_font_map_config_changed(
                                            <gtk4::pango::FontMap as ToGlibPtr<
                                                *mut gtk4::pango::ffi::PangoFontMap,
                                            >>::to_glib_none(
                                                &mapa
                                            )
                                            .0
                                                as *mut std::ffi::c_void,
                                        );
                                    }
                                    ok
                                },
                                Err(_) => false,
                            }
                        })
                        .unwrap_or(false);
                if carregou {
                    embutida_nome = familia;
                    app.borrow_mut().fontes_temp.push(temporario);
                } else {
                    let _ = std::fs::remove_file(&temporario);
                }
            }
        }
    }
    if let Some(bytes) = &mut senha {
        bytes.fill(0);
    }
    // 2) Família exata do sistema (fontconfig é o banco).
    let sistema = if embutida_nome.is_none() {
        bigpdfeditor::fonte_tela::sistema_exata(&nome, negrito, italico)
    } else {
        None
    };
    let escolhida = bigpdfeditor::fonte_tela::escolher(sistema, embutida_nome);
    app.borrow_mut().fontes_tela.insert(nome, escolhida);
}

/// Alocação do editor sobre a folha: x/y podem ser negativos
/// (rolagem tirou o editor da tela), largura/altura nunca —
/// tamanho negativo era o warning do GtkEntry ao rolar.
pub(in super::super) fn alocacao_editor(
    x: f64,
    y: f64,
    largura: f64,
    altura: f64,
) -> (i32, i32, i32, i32) {
    (
        x.round() as i32,
        y.round() as i32,
        (largura.round() as i32).max(1),
        (altura.round() as i32).max(1),
    )
}

/// Posição do editor na camada, em coordenadas da janela da
/// folha: origem da página + área do campo/parágrafo vezes o
/// zoom + origem visual (folha centrada e rolagem). Rolar muda
/// só a origem visual, igual ao desenho da folha — editor e
/// texto andam juntos, sem deslocamento relativo.
pub(in super::super) fn posicao_editor(
    origem_pagina: (f64, f64),
    origem_visual: (f64, f64),
    area: Retangulo,
    zoom: f64,
) -> (i32, i32, i32, i32) {
    alocacao_editor(
        origem_pagina.0 + area.x * zoom + origem_visual.0,
        origem_pagina.1 + area.y * zoom + origem_visual.1,
        area.largura * zoom,
        area.altura * zoom,
    )
}

/// Põe o widget na camada absoluta com o tamanho da caixa:
/// tamanho pedido explícito (o natural encolhia o editor pra
/// uma letra) e posição livre, inclusive negativa.
pub(in super::super) fn posicionar_na_camada(
    widgets: &Tela,
    widget: &impl IsA<gtk4::Widget>,
    pos: (i32, i32, i32, i32),
) {
    let widget = widget.as_ref();
    widget.set_size_request(pos.2.max(1), pos.3.max(1));
    widgets.camada.move_(widget, pos.0 as f64, pos.1 as f64);
}

pub(in super::super) fn posicionar_editores(app: &Compartilhado, widgets: &Tela) {
    // Fotografia e solta o borrow antes de mexer em widget
    // (sinal reentrante com borrow segurado derrubava o app).
    // Não esconder o editor em uso: esconder derruba o foco e a
    // digitação seguinte (Enter, próxima palavra) cai no vazio.
    pub(in super::super) enum Foto {
        Campo {
            pos: (i32, i32, i32, i32),
            texto: String,
            css: String,
            tamanho_px: f64,
            alinhamento: f32,
        },
        Bloco {
            pos: (i32, i32, i32, i32),
            texto: String,
            css: String,
            tamanho_px: f64,
            recuo_px: i32,
            justificacao: gtk4::Justification,
            trechos: Vec<TrechoEstilo>,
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
                    // Linha de base igual digitando e depois de
                    // sair: o desenho final põe a base em
                    // campo.y + 0,9*tamanho; o Entry centra o
                    // texto na caixa, então a caixa do editor é
                    // a altura da linha, deslocada pra base cair
                    // no mesmo lugar (sem pulo ao sair).
                    let formato = campo.formato.clone();
                    // Altura da linha do campo, nada vazando
                    // abaixo da linha do formulário; base do
                    // texto no mesmo lugar digitando e depois.
                    // Caixa do editor EXATAMENTE na área
                    // reconhecida (borda alinhada ao fundo
                    // azul). Quem sobe é o texto dentro dela,
                    // via padding-bottom no CSS — deslocar a
                    // caixa inteira deixava a borda fora do
                    // fundo (foto do Elton).
                    let _ = &formato;
                    Foto::Campo {
                        pos: posicao_editor(a.origem_pagina(campo.pagina), (ox, oy), area, a.zoom),
                        texto: campo.texto.clone(),
                        css: css_editor(
                            &campo.formato,
                            a.zoom,
                            None,
                            // -2px: o Entry assenta o glifo 2px
                            // abaixo do desenho final (medido
                            // em screenshot, digitando x final).
                            campo.base_texto()
                                - (campo.area_texto().y + campo.formato.tamanho * 0.9)
                                - 2.0 / a.zoom,
                        ),
                        tamanho_px: (campo.formato.tamanho * a.zoom).max(1.0),
                        alinhamento: match campo.formato.alinhamento {
                            Alinhamento::Centro => 0.5,
                            Alinhamento::Direita => 1.0,
                            _ => 0.0,
                        },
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
                    let altura_editor = super::super::tela::altura_editor_bloco(&a, i, bloco);
                    // Linha única (célula de tabela): a caixa do
                    // trecho é a largura exata do texto e a fonte
                    // da tela pode ser um fio mais larga — sem
                    // folga, a última letra cortava ao clicar.
                    let folga = if !bloco.texto.contains('\n') {
                        (bloco.formato.tamanho * 0.6).max(8.0 / a.zoom)
                    } else {
                        0.0
                    };
                    let area = Retangulo::new(
                        bloco.area.x + bloco.deslocamento.0 - 1.0 / a.zoom,
                        // TextView põe a 1ª linha ~2px abaixo do
                        // topo da caixa: sobe 2px pra abrir sobre
                        // o texto original, sem deslocar pra baixo.
                        bloco.area.y - 2.0 / a.zoom
                            + bloco.deslocamento.1
                            + deslocamento_em(&a, bloco.pagina, bloco.area.y),
                        reflow::largura_bloco(bloco) + 2.0 / a.zoom + folga,
                        altura_editor,
                    );
                    Foto::Bloco {
                        pos: posicao_editor(a.origem_pagina(bloco.pagina), (ox, oy), area, a.zoom),
                        texto: bloco.texto.clone(),
                        // Trecho misto: estilo é por trecho
                        // (tags), não o do primeiro achatando tudo.
                        css: css_editor(
                            &{
                                let mut f = bloco.formato.clone();
                                if !bloco.trechos.is_empty() {
                                    f.negrito = false;
                                    f.italico = false;
                                }
                                f
                            },
                            a.zoom,
                            bloco
                                .fonte_original
                                .as_ref()
                                .and_then(|nome| a.fontes_tela.get(nome)),
                            0.0,
                        ),
                        recuo_px: (bloco.formato.recuo_primeira_linha * a.zoom).round() as i32,
                        justificacao: match bloco.formato.alinhamento {
                            Alinhamento::Centro => gtk4::Justification::Center,
                            Alinhamento::Direita => gtk4::Justification::Right,
                            Alinhamento::Justificado => gtk4::Justification::Fill,
                            Alinhamento::Esquerda => gtk4::Justification::Left,
                        },
                        // 0,965 só na equivalente (Liberation é
                        // ~3,5% mais larga que a Helvetica do PDF;
                        // sem o ajuste a linha quebra de novo).
                        // Com a fonte do próprio PDF (embutida ou
                        // família exata) ou a escolhida pelo nome,
                        // o tamanho é o real: encolher 3,5%
                        // quebrava a identidade ao clicar.
                        tamanho_px: (bloco.formato.tamanho
                            * a.zoom
                            * if bloco.formato.nome_fonte.is_some()
                                || bloco
                                    .fonte_original
                                    .as_ref()
                                    .and_then(|nome| a.fontes_tela.get(nome))
                                    .is_some_and(|f| {
                                        !matches!(
                                            f,
                                            bigpdfeditor::fonte_tela::FonteTela::Equivalente
                                        )
                                    })
                            {
                                1.0
                            } else {
                                0.965
                            })
                        .max(1.0),
                        trechos: bloco.trechos.clone(),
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
        } => {
            // Tamanho absoluto no Entry: pt*zoom em px de
            // verdade, sem escala de texto do sistema.
            let attrs = gtk4::pango::AttrList::new();
            attrs.insert(gtk4::pango::AttrSize::new_size_absolute(
                (tamanho_px * gtk4::pango::SCALE as f64) as i32,
            ));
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
            pos,
            texto,
            css,
            tamanho_px,
            recuo_px,
            justificacao,
            trechos,
        } => {
            posicionar_na_camada(widgets, &widgets.texto, pos);
            widgets.texto.set_right_margin(0);
            widgets.texto.set_indent(recuo_px);
            widgets.texto.set_justification(justificacao);
            let buffer = widgets.texto.buffer();
            let (inicio, fim) = buffer.bounds();
            if buffer.text(&inicio, &fim, false) != texto {
                widgets.sincronizando.set(true);
                buffer.set_text(&texto);
                widgets.sincronizando.set(false);
            }
            // Sempre: reabrir o mesmo texto não pode herdar
            // tags do bloco anterior nem perder os trechos.
            aplicar_trechos_editor(&buffer, &trechos);
            aplicar_tamanho_absoluto(&buffer, tamanho_px);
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

pub(in super::super) fn mostrar_sugestao(app: &Compartilhado, widgets: &Tela) {
    let foto = {
        let a = app.borrow();
        let mut foto = None;
        if let Selecao::Campo(i) = a.selecao
            && let Some(campo) = a.estado.campos.get(i)
            && campo.texto.is_empty()
            && let Some(valor) = a.config.sugestao(&campo.rotulo)
        {
            let rotulo = preencher(a.textos().usar_valor, &[("valor", valor)]);
            let area = campo
                .area
                .deslocado(0.0, deslocamento_em(&a, campo.pagina, campo.area.y));
            let (ox, oy) = origem_visual(app, widgets);
            let abaixo = Retangulo::new(
                area.x,
                area.baixo() + 4.0 / a.zoom,
                (area.largura * a.zoom).max(120.0) / a.zoom,
                32.0 / a.zoom,
            );
            foto = Some((
                rotulo,
                posicao_editor(a.origem_pagina(campo.pagina), (ox, oy), abaixo, a.zoom),
            ));
        }
        foto
    };
    match foto {
        Some((rotulo, pos)) => {
            widgets.sugestao.set_label(&rotulo);
            posicionar_na_camada(widgets, &widgets.sugestao, pos);
            widgets.sugestao.set_visible(true);
            widgets.sugestao.queue_resize();
        }
        None => widgets.sugestao.set_visible(false),
    }
}

/// Menu de clique direito → Preencher/Editar texto: abre o
/// editor digitando de verdade. focar_selecao sozinho não
/// fazia nada aqui — ele só foca quem já está editando, e o
/// clique direito seleciona sem editar (1 clique move).
pub(in super::super) fn editar_selecao(app: &Compartilhado, widgets: &Tela) {
    {
        let mut a = app.borrow_mut();
        match a.selecao {
            Selecao::Campo(_) => {
                a.editando_campo = true;
                a.editando_bloco = false;
            }
            Selecao::Bloco(_) => {
                a.editando_bloco = true;
                a.editando_campo = false;
            }
            _ => return,
        }
    }
    atualizar(app, widgets);
    focar_selecao(app, widgets);
}

/// Cursor onde clicou, em qualquer lugar do campo/bloco
/// (não só em cima do texto antigo): clicar na parte vazia
/// da área reconhecida também digita ali. Coordenadas em
/// espaço do documento (x_tela/y_tela de clicar_folha).
pub(in super::super) fn cursor_no_clique(
    app: &Compartilhado,
    widgets: &Tela,
    x_tela: f64,
    y_tela: f64,
) {
    let (ox, oy) = origem_visual(app, widgets);
    let selecao = app.borrow().selecao;
    match selecao {
        Selecao::Campo(_) => {
            let Some((ex, _)) = widgets
                .entrada
                .translate_coordinates(&widgets.camada, 0.0, 0.0)
            else {
                return;
            };
            let local_x = x_tela + ox - ex;
            let texto = widgets.entrada.text().to_string();
            let layout = widgets.entrada.create_pango_layout(Some(&texto));
            if let Some(attrs) = widgets.entrada.attributes() {
                layout.set_attributes(Some(&attrs));
            }
            let (_, indice, _) =
                layout.xy_to_index((local_x * gtk4::pango::SCALE as f64) as i32, 0);
            let posicao = texto[..(indice.max(0) as usize).min(texto.len())]
                .chars()
                .count() as i32;
            focar_preservando_rolagem(widgets, widgets.entrada.upcast_ref());
            gtk4::prelude::EditableExt::set_position(&widgets.entrada, posicao);
        }
        Selecao::Bloco(_) => {
            let Some((ex, ey)) = widgets
                .texto
                .translate_coordinates(&widgets.camada, 0.0, 0.0)
            else {
                return;
            };
            let local = (
                (x_tela + ox - ex).max(0.0) as i32,
                (y_tela + oy - ey).max(0.0) as i32,
            );
            if let Some(iter) = widgets.texto.iter_at_location(local.0, local.1) {
                let buffer = widgets.texto.buffer();
                buffer.place_cursor(&iter);
                focar_preservando_rolagem(widgets, widgets.texto.upcast_ref());
            }
        }
        _ => {}
    }
}

/// Foco sem rolar a folha: o grab_focus do GTK pode pedir
/// rolagem até o editor e a página pula (menu direito >
/// Preencher pulava pra cima). Guarda os ajustes e devolve.
fn focar_preservando_rolagem(widgets: &Tela, editor: &gtk4::Widget) {
    let (h, v) = (
        widgets.rolagem.hadjustment().value(),
        widgets.rolagem.vadjustment().value(),
    );
    editor.grab_focus();
    if (widgets.rolagem.hadjustment().value() - h).abs() > 0.5 {
        widgets.rolagem.hadjustment().set_value(h);
    }
    if (widgets.rolagem.vadjustment().value() - v).abs() > 0.5 {
        widgets.rolagem.vadjustment().set_value(v);
    }
}

pub(in super::super) fn focar_selecao(app: &Compartilhado, widgets: &Tela) {
    focar_selecao_interno(app, widgets, false);
}

/// Só o Tab (campo seguinte pode estar fora da vista) rola
/// até o editor; clique e menu direito nunca rolam.
pub(in super::super) fn focar_selecao_rolando(app: &Compartilhado, widgets: &Tela) {
    focar_selecao_interno(app, widgets, true);
}

fn focar_selecao_interno(app: &Compartilhado, widgets: &Tela, rolar: bool) {
    // Depois do clique/layout: focar na hora pode perder pro gesto
    // que ainda está terminando, e a digitação cai no vazio.
    let app = app.clone();
    let widgets = widgets.clone();
    gtk4::glib::idle_add_local_once(move || {
        // Solta o borrow antes de rolar/focar: set_value emite
        // value-changed na hora e o callback de rolagem precisa
        // do estado — segurar borrow aqui era o panic.
        let (selecao, editando_bloco, editando_campo) = {
            let a = app.borrow();
            (a.selecao, a.editando_bloco, a.editando_campo)
        };
        // Rola até o editor: Tab/zoom não podem deixar o foco
        // fora da vista.
        let editor = match selecao {
            Selecao::Campo(_) if editando_campo => {
                Some(widgets.entrada.upcast_ref::<gtk4::Widget>())
            }
            Selecao::Bloco(_) if editando_bloco => Some(widgets.texto.upcast_ref::<gtk4::Widget>()),
            _ => None,
        };
        // Editor mora na camada sobre a vista: coordenada dele
        // ali já é coordenada da vista. Medir contra o conteúdo
        // rolado (`fixo`) devolvia a posição no documento
        // inteiro, e qualquer clique abaixo da primeira tela
        // mandava a página pular pra baixo.
        if rolar
            && let Some(editor) = editor
            && let Some((x, y)) = editor.translate_coordinates(&widgets.camada, 0.0, 0.0)
        {
            let (largura, altura) = (editor.width() as f64, editor.height() as f64);
            for (ajuste, posicao, tamanho) in [
                (widgets.rolagem.hadjustment(), x, largura),
                (widgets.rolagem.vadjustment(), y, altura),
            ] {
                let pagina = ajuste.page_size();
                // Editor já visível (nem que seja um pedaço):
                // clicar nunca rola a página. Só rola quando
                // está todo fora da vista (Tab pra outro campo).
                if posicao + tamanho <= 0.0 {
                    ajuste.set_value((ajuste.value() + posicao - 40.0).max(ajuste.lower()));
                } else if posicao >= pagina {
                    ajuste.set_value(
                        (ajuste.value() + posicao + tamanho - pagina + 40.0)
                            .min((ajuste.upper() - pagina).max(ajuste.lower())),
                    );
                }
            }
        }
        match selecao {
            // Reabrir campo preenchido: grab_focus do Entry
            // seleciona tudo e a primeira tecla apagava o
            // texto (relato do Elton). Cursor no fim, sem
            // seleção, pra continuar de onde parou. Clicar
            // dentro do editor já focado reposiciona normal.
            Selecao::Campo(_) if editando_campo && !widgets.entrada.has_focus() => {
                focar_preservando_rolagem(&widgets, widgets.entrada.upcast_ref());
                gtk4::prelude::EditableExt::set_position(&widgets.entrada, -1);
            }
            Selecao::Bloco(_) if editando_bloco && !widgets.texto.has_focus() => {
                focar_preservando_rolagem(&widgets, widgets.texto.upcast_ref());
            }
            _ => {}
        }
    });
}

/// Menu agrupado: Arquivo | Editar | Inserir | Página |
/// Exibir | Sobre (Configurações dentro de Editar). Recurso
/// num lugar principal só; o menu repete da barra de cima o
/// que tem atalho e guarda o resto nomeado. Popover próprio
/// (não o modelo Gio) porque o PopoverMenu do GTK não
/// desenha ícone — e cada item tem ícone Tabler alinhado,
/// hover visível e atalho à direita.
#[derive(Clone)]
struct ItemMenuPrincipal {
    rotulo: String,
    icone: &'static str,
    atalho: Option<&'static str>,
    acao: &'static str,
    subitens: Vec<ItemMenuPrincipal>,
}

fn item_menu(
    rotulo: &str,
    icone: &'static str,
    acao: &'static str,
    atalho: Option<&'static str>,
) -> ItemMenuPrincipal {
    ItemMenuPrincipal {
        rotulo: rotulo.to_string(),
        icone,
        atalho,
        acao,
        subitens: Vec::new(),
    }
}

fn grupos_menu(
    textos: &Textos,
    lateral_oculta: bool,
) -> Vec<(String, &'static str, Vec<ItemMenuPrincipal>)> {
    vec![
        (
            textos.menu_arquivo.to_string(),
            "folder",
            vec![
                item_menu(textos.abrir_pdf, "folder-open", "abrir", Some("Ctrl+O")),
                item_menu(
                    textos.salvar_copia,
                    "device-floppy",
                    "salvar",
                    Some("Ctrl+S"),
                ),
                item_menu(
                    textos.salvar_original,
                    "file-upload",
                    "salvar-original",
                    Some("Ctrl+Shift+S"),
                ),
                item_menu(textos.fechar_documento, "file-x", "fechar", None),
                item_menu(textos.sair, "logout", "sair", Some("Ctrl+Q")),
            ],
        ),
        (
            textos.menu_editar.to_string(),
            "pencil",
            vec![
                item_menu(textos.desfazer, "arrow-back-up", "desfazer", Some("Ctrl+Z")),
                item_menu(
                    textos.refazer,
                    "arrow-forward-up",
                    "refazer",
                    Some("Ctrl+Shift+Z"),
                ),
                item_menu(textos.copiar, "copy", "copiar", Some("Ctrl+C")),
                item_menu(
                    textos.apagar_selecionados,
                    "trash",
                    "apagar-selecao",
                    Some("Delete"),
                ),
                // Configurações mora em Editar (decisão do Elton).
                item_menu(textos.configuracoes, "settings", "configuracoes", None),
            ],
        ),
        (
            textos.menu_inserir.to_string(),
            "plus",
            vec![
                item_menu(
                    textos.inserir_caixa_texto,
                    "cursor-text",
                    "inserir-caixa-texto",
                    None,
                ),
                item_menu(textos.inserir_imagem, "photo", "inserir-imagem", None),
                ItemMenuPrincipal {
                    rotulo: textos.inserir_forma.to_string(),
                    icone: "square",
                    atalho: None,
                    acao: "",
                    subitens: vec![
                        item_menu(textos.retangulo, "square", "forma-retangulo", None),
                        item_menu(textos.elipse, "circle", "forma-elipse", None),
                        item_menu(textos.linha_forma, "line", "forma-linha", None),
                        item_menu(textos.seta, "arrow-narrow-right", "forma-seta", None),
                        item_menu(textos.triangulo, "triangle", "forma-triangulo", None),
                    ],
                },
                item_menu(textos.inserir_pagina_branco, "files", "pagina-branco", None),
                item_menu(textos.data_de_hoje, "calendar", "data", None),
                item_menu(textos.assinatura, "signature", "assinatura", None),
            ],
        ),
        (
            textos.grupo_pagina.to_string(),
            "file-text",
            vec![
                item_menu(
                    textos.girar_pagina,
                    "rotate-clockwise",
                    "girar-pagina",
                    None,
                ),
                item_menu(textos.duplicar_pagina, "copy-plus", "duplicar-pagina", None),
                item_menu(textos.apagar_pagina, "file-minus", "apagar-pagina", None),
                item_menu(textos.margens, "frame", "margens", None),
            ],
        ),
        (
            textos.menu_exibir.to_string(),
            "layout",
            vec![
                ItemMenuPrincipal {
                    rotulo: textos.zoom.to_string(),
                    icone: "search",
                    atalho: None,
                    acao: "",
                    subitens: vec![
                        item_menu(textos.aumentar_zoom, "zoom-in", "zoom-mais", Some("Ctrl++")),
                        item_menu(
                            textos.diminuir_zoom,
                            "zoom-out",
                            "zoom-menos",
                            Some("Ctrl+-"),
                        ),
                        item_menu(textos.restaurar_zoom, "restore", "zoom-100", Some("Ctrl+0")),
                    ],
                },
                item_menu(
                    textos.lateral_esquerda,
                    "layout-sidebar",
                    "lateral-lado::esquerda",
                    None,
                ),
                item_menu(
                    textos.lateral_direita,
                    "layout-sidebar-right",
                    "lateral-lado::direita",
                    None,
                ),
                item_menu(
                    if lateral_oculta {
                        textos.mostrar_lateral
                    } else {
                        textos.ocultar_lateral
                    },
                    if lateral_oculta { "eye" } else { "eye-off" },
                    "lateral",
                    Some("F9"),
                ),
                ItemMenuPrincipal {
                    rotulo: textos.tema.to_string(),
                    icone: "palette",
                    atalho: None,
                    acao: "",
                    subitens: vec![
                        item_menu(
                            textos.idioma_automatico,
                            "sun-moon",
                            "tema::automatico",
                            None,
                        ),
                        item_menu(textos.tema_claro, "sun", "tema::claro", None),
                        item_menu(textos.tema_escuro, "moon", "tema::escuro", None),
                    ],
                },
            ],
        ),
        (
            textos.menu_ajuda.to_string(),
            "help-circle",
            vec![
                item_menu(textos.atalhos, "keyboard", "atalhos", None),
                item_menu(textos.como_usar, "book-2", "como-usar", None),
                item_menu(textos.menu_sobre, "info-circle", "sobre", None),
            ],
        ),
    ]
}

// Menu de verdade (decisão do Elton): hambúrguer e barra
// clássica só abrem no clique; com um menu aberto, passar
// o mouse pro vizinho troca; fecha no segundo clique, no
// Esc ou clicando fora. Hover sozinho não abre nem fecha
// nada — abrir/fechar no hover fazia o menu sumir e o
// Sobre abrir sozinho na mão dele. Submenu dentro do menu
// aberto abre no hover do item, como sempre.

/// Respiro de intenção do hover (decisão do Elton: estava
/// instantâneo demais): submenu só abre e vizinho da
/// clássica só troca depois de ~300 ms parado no item.
/// Varredura rápida por cima não pisca nada; sair do item
/// ou entrar em outro cancela o que estava agendado.
/// Clique continua imediato e cancela o pendente.
const HOVER_INTENCAO_MS: u64 = 300;

thread_local! {
    static HOVER_PENDENTE: Cell<Option<gtk4::glib::SourceId>> = const { Cell::new(None) };
    /// Quando o último popover de menu abriu e quando o
    /// ponteiro se mexeu pela última vez num item de menu:
    /// separa o `enter` sintético (popover nascendo embaixo
    /// do ponteiro parado) da entrada de verdade (ponteiro
    /// atravessando pro vizinho).
    static ULTIMO_POPUP: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    static ULTIMO_MOVIMENTO: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
}

/// Popover de menu vai abrir: marca o instante pra o
/// `enter` sintético do item que nascer embaixo do
/// ponteiro parado não agendar abertura sozinha.
fn registrar_popup_menu() {
    ULTIMO_POPUP.with(|c| c.set(Some(std::time::Instant::now())));
}

/// Entrada de verdade no item (ponteiro atravessou), e não
/// o item nascendo embaixo do ponteiro parado: sintético
/// chega colado na abertura do popover, sem movimento
/// nenhum depois dela. Atravessar pro vizinho com um
/// submenu aberto não gera `motion` no botão vizinho — o
/// popover aberto segura o ponteiro (grab) e só o `enter`
/// chega, com o botão acendendo — então quem agenda a
/// troca é o `enter`, com essa guarda.
fn entrada_real() -> bool {
    let popup = ULTIMO_POPUP.with(|c| c.get());
    match popup {
        None => true,
        Some(quando) => {
            quando.elapsed() >= std::time::Duration::from_millis(70)
                || ULTIMO_MOVIMENTO
                    .with(|c| c.get())
                    .is_some_and(|movimento| movimento > quando)
        }
    }
}

fn cancelar_hover_pendente() {
    HOVER_PENDENTE.with(|pendente| {
        if let Some(id) = pendente.take() {
            id.remove();
        }
    });
}

fn agendar_hover(acao: impl FnOnce() + 'static) {
    cancelar_hover_pendente();
    let id = gtk4::glib::timeout_add_local_once(
        std::time::Duration::from_millis(HOVER_INTENCAO_MS),
        move || {
            HOVER_PENDENTE.with(|pendente| pendente.set(None));
            acao();
        },
    );
    HOVER_PENDENTE.with(|pendente| pendente.set(Some(id)));
}

/// Hover de intenção de verdade. Popover que abre embaixo
/// do ponteiro parado dispara `enter` no item que nasceu
/// ali (era o Tema abrindo sozinho ao clicar Exibir, sem o
/// mouse ter ido até ele): esse `enter` sintético não
/// agenda nada — só movimento real dentro do item agenda
/// nesse caso. Já atravessar pro item/grupo vizinho com um
/// submenu aberto agenda no `enter` (o `motion` não chega
/// no vizinho, o popover aberto segura o ponteiro), e ao
/// vencer o respiro o ponteiro ainda tem que estar dentro.
/// Sair cancela: passar rápido e ir embora não abre
/// atrasado.
fn ligar_hover_intencao(botao: &gtk4::Button, acao: impl Fn() + 'static) {
    let movimento = gtk4::EventControllerMotion::new();
    // (entrou, já agendou nesta entrada)
    let estado = Rc::new(Cell::new((false, false)));
    let acao = Rc::new(acao);
    let agendar = {
        let estado = estado.clone();
        let acao = acao.clone();
        move || {
            let (entrou, agendou) = estado.get();
            if entrou && !agendou {
                estado.set((true, true));
                let estado2 = estado.clone();
                let acao = acao.clone();
                agendar_hover(move || {
                    if estado2.get().0 {
                        acao();
                    }
                });
            }
        }
    };
    {
        let estado = estado.clone();
        let agendar = agendar.clone();
        movimento.connect_enter(move |_, _, _| {
            estado.set((true, false));
            if entrada_real() {
                agendar();
            }
        });
    }
    movimento.connect_motion(move |_, _, _| {
        ULTIMO_MOVIMENTO.with(|c| c.set(Some(std::time::Instant::now())));
        agendar();
    });
    movimento.connect_leave(move |_| {
        estado.set((false, false));
        cancelar_hover_pendente();
    });
    botao.add_controller(movimento);
}

/// Fecha os submenus abertos, menos `exceto` e menos os
/// ancestrais de `manter`. Ancestral é o popover que contém
/// o botão do submenu/item: no hambúrguer, Exibir é submenu
/// e Zoom é submenu dentro dele — fechar Exibir ao abrir
/// Zoom soltava o botão da janela e o popup do Zoom caía
/// em segfault (realize fora de toplevel). Fecha do mais
/// fundo pro mais raso, pra nenhum pai sumir antes do filho.
fn fechar_subs(widgets: &Tela, exceto: Option<&gtk4::Popover>, manter: Option<&gtk4::Widget>) {
    // Tira da lista antes de fechar: popdown dispara callback
    // que volta aqui — segurar o borrow era panic ao clicar
    // item de submenu (forma/zoom/tema).
    let subs: Vec<gtk4::Popover> = widgets.menu_hover.subs.borrow_mut().drain(..).collect();
    let ancestral = |sub: &gtk4::Popover| {
        let mut atual = manter.and_then(|m| m.parent());
        while let Some(widget) = atual {
            if widget == *sub.upcast_ref::<gtk4::Widget>() {
                return true;
            }
            atual = widget.parent();
        }
        false
    };
    let (ficam, fecham): (Vec<_>, Vec<_>) = subs
        .into_iter()
        .partition(|sub| Some(sub) == exceto || ancestral(sub));
    widgets.menu_hover.subs.borrow_mut().extend(ficam);
    for sub in fecham.into_iter().rev() {
        if sub.is_visible() {
            sub.popdown();
        }
    }
}

/// Fecha os menus de topo da barra clássica. O hambúrguer
/// fica fora: quem fecha ele é o próprio MenuButton
/// (segundo clique, Esc, clique fora) ou ação escolhida.
fn fechar_topo(widgets: &Tela, exceto: Option<&gtk4::Popover>) {
    for popover in widgets.menu_hover.classicos.borrow().iter() {
        if Some(popover) != exceto && popover.is_visible() {
            popover.popdown();
        }
    }
}

fn fechar_hamburguer(widgets: &Tela) {
    if let Some(popover) = widgets.menu.popover()
        && popover.is_visible()
    {
        popover.popdown();
    }
}

fn abrir_topo(widgets: &Tela, popover: &gtk4::Popover) {
    fechar_subs(widgets, None, None);
    fechar_topo(widgets, Some(popover));
    // Popover sem janela por trás (menu remontado) não abre:
    // popup assim é o realize fora de toplevel do segfault.
    if !popover.is_visible() && popover.parent().is_some_and(|p| p.native().is_some()) {
        registrar_popup_menu();
        popover.popup();
    }
}

/// Barra clássica: hover só troca pro vizinho quando já tem
/// menu aberto; com tudo fechado, passar o mouse não abre.
fn ligar_hover_botao_topo(widgets: &Tela, botao: &gtk4::Button, popover: &gtk4::Popover) {
    let widgets2 = widgets.clone();
    let popover2 = popover.clone();
    ligar_hover_intencao(botao, move || {
        let algum_aberto = widgets2
            .menu_hover
            .classicos
            .borrow()
            .iter()
            .any(|p| p.is_visible());
        if algum_aberto && !popover2.is_visible() {
            abrir_topo(&widgets2, &popover2);
        }
    });
}

/// Submenu (grupo do hambúrguer, Zoom, Tema): abre no hover
/// do item, reaproveita o mesmo popover, fecha os vizinhos.
fn abrir_submenu(
    app: &Compartilhado,
    widgets: &Tela,
    botao: &gtk4::Button,
    itens: &[ItemMenuPrincipal],
    celula: &Rc<RefCell<Option<gtk4::Popover>>>,
) {
    // Botão fora da janela (menu pai já fechou/remontou):
    // abrir submenu aqui é o segfault do realize fora de
    // toplevel. Sem janela por trás, não abre nada.
    if botao.native().is_none() {
        return;
    }
    let novo = celula.borrow().is_none();
    let sub = celula
        .borrow_mut()
        .get_or_insert_with(|| popover_itens(app, widgets, itens.to_vec()))
        .clone();
    if novo {
        sub.set_position(gtk4::PositionType::Right);
        // Fechou, sai da lista e desgruda do botão: submenu
        // velho acumulado na lista era fechado de novo a cada
        // varredura, já sem pai na janela.
        let widgets2 = widgets.clone();
        sub.connect_closed(move |p| {
            if let Ok(mut subs) = widgets2.menu_hover.subs.try_borrow_mut() {
                subs.retain(|s| s != p);
            }
            p.unparent();
        });
    }
    if sub.parent().is_none() {
        sub.set_parent(botao);
    }
    if !widgets.menu_hover.subs.borrow().contains(&sub) {
        widgets.menu_hover.subs.borrow_mut().push(sub.clone());
    }
    // Fecha os vizinhos, nunca o pai: Exibir/Inserir do
    // hambúrguer são submenu e contêm Zoom/Tema/Forma.
    fechar_subs(widgets, Some(&sub), Some(sub.upcast_ref::<gtk4::Widget>()));
    if !sub.is_visible() && botao.native().is_some() {
        registrar_popup_menu();
        sub.popup();
    }
}

/// Item aceso? Item com submenu (Inserir forma, Zoom,
/// Tema) acende só se algum subitem acender — antes ele
/// nascia sempre aceso, mesmo sem documento, com os
/// vizinhos apagados (foto do Elton).
fn item_habilitado(widgets: &Tela, item: &ItemMenuPrincipal) -> bool {
    if !item.subitens.is_empty() {
        return item
            .subitens
            .iter()
            .any(|sub| item_habilitado(widgets, sub));
    }
    let nome = item
        .acao
        .split_once("::")
        .map(|(n, _)| n)
        .unwrap_or(item.acao);
    widgets
        .acoes_menu
        .borrow()
        .iter()
        .find(|(n, _)| n == nome)
        .map(|(_, acao)| acao.is_enabled())
        .unwrap_or(true)
}

/// Popover com os itens de um grupo: ícone Tabler, nome,
/// atalho à direita, marca ✓ nas escolhas (tema/lado).
fn popover_itens(
    app: &Compartilhado,
    widgets: &Tela,
    itens: Vec<ItemMenuPrincipal>,
) -> gtk4::Popover {
    let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    caixa.add_css_class("menu-itens");
    caixa.set_margin_top(6);
    caixa.set_margin_bottom(6);
    caixa.set_margin_start(6);
    caixa.set_margin_end(6);
    let popover = gtk4::Popover::new();
    popover.set_has_arrow(false);
    for item in itens {
        let linha = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        // Marca das escolhas com estado (tema, lado da lateral).
        let (nome_acao, alvo) = match item.acao.split_once("::") {
            Some((nome, alvo)) => (nome, Some(alvo)),
            None => (item.acao, None),
        };
        let marcado = widgets
            .acoes_menu
            .borrow()
            .iter()
            .find(|(nome, _)| nome == nome_acao)
            .and_then(|(_, acao)| {
                alvo.map(|alvo| {
                    acao.state()
                        .and_then(|estado| estado.get::<String>())
                        .as_deref()
                        == Some(alvo)
                })
            })
            .unwrap_or(false);
        let habilitado = item_habilitado(widgets, &item);
        let marca = gtk4::Label::new(Some(if marcado { "✓" } else { " " }));
        marca.set_width_chars(1);
        linha.append(&marca);
        linha.append(&icones::imagem(item.icone, 16));
        let nome = gtk4::Label::new(Some(&item.rotulo));
        nome.set_xalign(0.0);
        nome.set_hexpand(true);
        linha.append(&nome);
        if let Some(atalho) = item.atalho {
            let dica = gtk4::Label::new(Some(atalho));
            dica.add_css_class("dim-label");
            linha.append(&dica);
        }
        if !item.subitens.is_empty() {
            linha.append(&icones::imagem("chevron-right", 14));
        }
        let botao = gtk4::Button::new();
        botao.set_child(Some(&linha));
        botao.add_css_class("flat");
        botao.set_sensitive(habilitado);
        // Hover no item: com submenu abre o submenu, sem
        // submenu fecha o submenu vizinho que estiver aberto.
        let celula_sub: Rc<RefCell<Option<gtk4::Popover>>> = Rc::new(RefCell::new(None));
        {
            let app2 = app.clone();
            let widgets2 = widgets.clone();
            let botao2 = botao.clone();
            let subitens = item.subitens.clone();
            let celula2 = celula_sub.clone();
            ligar_hover_intencao(&botao, move || {
                if subitens.is_empty() {
                    // Fecha o submenu vizinho, nunca o menu
                    // que contém este item.
                    fechar_subs(&widgets2, None, Some(botao2.upcast_ref::<gtk4::Widget>()));
                } else {
                    abrir_submenu(&app2, &widgets2, &botao2, &subitens, &celula2);
                }
            });
        }
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        let popover2 = popover.clone();
        botao.connect_clicked(move |botao| {
            cancelar_hover_pendente();
            if !item.subitens.is_empty() {
                abrir_submenu(&app2, &widgets2, botao, &item.subitens, &celula_sub);
                return;
            }
            fechar_subs(&widgets2, None, None);
            popover2.popdown();
            // Item de submenu fecha o menu inteiro, não só
            // o submenu (senão Esc fecha o menu em vez de
            // cancelar o modo armado, ex.: forma).
            fechar_topo(&widgets2, None);
            fechar_hamburguer(&widgets2);
            let (nome, alvo) = match item.acao.split_once("::") {
                Some((nome, alvo)) => (nome, Some(alvo.to_variant())),
                None => (item.acao, None),
            };
            let _ = gtk4::prelude::WidgetExt::activate_action(
                &widgets2.janela,
                &format!("win.{nome}"),
                alvo.as_ref(),
            );
        });
        caixa.append(&botao);
    }
    popover.set_child(Some(&caixa));
    popover
}

/// Monta os dois jeitos do menu: botão hambúrguer (grupos
/// que abrem pro lado) e barra clássica (Arquivo|Editar|…
/// no topo). Qual aparece é a escolha guardada.
pub(in super::super) fn montar_menus(app: &Compartilhado, widgets: &Tela) {
    // Menu aberto não se remonta por baixo do clique.
    let aberto = widgets
        .menu
        .popover()
        .map(|p| p.is_visible())
        .unwrap_or(false)
        || widgets
            .menu_hover
            .classicos
            .borrow()
            .iter()
            .any(|popover| popover.is_visible())
        || widgets
            .menu_hover
            .subs
            .borrow()
            .iter()
            .any(|sub| sub.is_visible());
    if aberto {
        return;
    }
    cancelar_hover_pendente();
    // Nenhum menu visível: submenu que sobrou na lista é de
    // montagem velha, pendurado em botão que vai sumir na
    // remontagem. Solta todos antes de trocar os botões.
    for sub in widgets.menu_hover.subs.borrow_mut().drain(..) {
        sub.unparent();
    }
    let (textos, lateral_oculta, classica) = {
        let a = app.borrow();
        (a.textos(), a.config.painel_oculto, a.config.barra_classica)
    };
    let grupos = grupos_menu(textos, lateral_oculta);
    // Hambúrguer: lista de grupos, cada um abre pro lado.
    let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    caixa.add_css_class("menu-itens");
    caixa.set_margin_top(6);
    caixa.set_margin_bottom(6);
    caixa.set_margin_start(6);
    caixa.set_margin_end(6);
    for (rotulo, icone, itens) in &grupos {
        let linha = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        linha.append(&icones::imagem(icone, 16));
        let nome = gtk4::Label::new(Some(rotulo));
        nome.set_xalign(0.0);
        nome.set_hexpand(true);
        linha.append(&nome);
        linha.append(&icones::imagem("chevron-right", 14));
        let botao = gtk4::Button::new();
        botao.set_child(Some(&linha));
        botao.add_css_class("flat");
        // Grupo sem nenhum item aceso (Inserir/Página sem
        // documento) apaga junto, em vez de abrir submenu
        // todo apagado.
        botao.set_sensitive(itens.iter().any(|item| item_habilitado(widgets, item)));
        let itens = itens.clone();
        let celula_sub: Rc<RefCell<Option<gtk4::Popover>>> = Rc::new(RefCell::new(None));
        {
            // Grupo abre pro lado no hover, igual ao clique.
            let app2 = app.clone();
            let widgets2 = widgets.clone();
            let botao2 = botao.clone();
            let itens2 = itens.clone();
            let celula2 = celula_sub.clone();
            ligar_hover_intencao(&botao, move || {
                abrir_submenu(&app2, &widgets2, &botao2, &itens2, &celula2);
            });
        }
        let app2 = app.clone();
        let widgets2 = widgets.clone();
        botao.connect_clicked(move |botao| {
            cancelar_hover_pendente();
            abrir_submenu(&app2, &widgets2, botao, &itens, &celula_sub);
        });
        caixa.append(&botao);
    }
    let popover = gtk4::Popover::new();
    popover.set_has_arrow(false);
    popover.set_child(Some(&caixa));
    // Sem controlador de hover no hambúrguer nem no popover
    // dele: aberto no clique, fica aberto até segundo
    // clique, Esc ou clique fora. Abrir marca o instante
    // pro grupo que nascer embaixo do ponteiro parado não
    // abrir o submenu sozinho.
    popover.connect_show(|_| registrar_popup_menu());
    widgets.menu.set_popover(Some(&popover));
    // Barra clássica: um botão nomeado por grupo, botão
    // comum sem setinha (MenuButton desenha seta feia).
    // Solta os popovers antes dos botões sumirem, senão o
    // GTK reclama de botão finalizando com filho dentro.
    for popover in widgets.menu_hover.classicos.borrow_mut().drain(..) {
        popover.unparent();
    }
    while let Some(filho) = widgets.barra_classica.first_child() {
        widgets.barra_classica.remove(&filho);
    }
    for (rotulo, _icone, itens) in grupos {
        let botao = gtk4::Button::with_label(&rotulo);
        botao.add_css_class("flat");
        botao.set_sensitive(itens.iter().any(|item| item_habilitado(widgets, item)));
        let popover = popover_itens(app, widgets, itens);
        popover.set_parent(&botao);
        widgets
            .menu_hover
            .classicos
            .borrow_mut()
            .push(popover.clone());
        ligar_hover_botao_topo(widgets, &botao, &popover);
        // Clique alterna, igual ao MenuButton de antes.
        let widgets2 = widgets.clone();
        let popover2 = popover.clone();
        botao.connect_clicked(move |_| {
            cancelar_hover_pendente();
            if popover2.is_visible() {
                fechar_subs(&widgets2, None, None);
                popover2.popdown();
            } else {
                abrir_topo(&widgets2, &popover2);
            }
        });
        widgets.barra_classica.append(&botao);
    }
    widgets.barra_classica.set_visible(classica);
    widgets.menu.set_visible(!classica);
}

/// Fecha o documento e volta pra tela vazia. Com edição não
/// salva, pergunta antes — nunca perde trabalho calado.
pub(in super::super) fn fechar_documento(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    if app.borrow().documento.is_none() {
        return;
    }
    if app.borrow().alterado {
        confirmar_fechamento(app, widgets);
        return;
    }
    limpar_documento(app, widgets);
}

pub(in super::super) fn limpar_documento(app: &Compartilhado, widgets: &Tela) {
    {
        let mut a = app.borrow_mut();
        a.documento = None;
        a.caminho = None;
        a.estado = Estado::default();
        a.historico.limpar();
        a.pagina = 0;
        a.tamanhos.clear();
        a.tamanhos_originais.clear();
        a.limpar_fontes_tela();
        a.selecao = Selecao::Nenhuma;
        a.paginas_detectadas.clear();
        a.detectando.clear();
        a.imagens_originais.clear();
        a.cache.clear();
        a.cache_ordem.clear();
        a.superficies_imagem.clear();
        a.caminhos.clear();
        a.retrato_pendente = false;
        a.alterado = false;
        a.original_desatualizado = false;
        a.impressao_original = None;
        a.salvando = false;
        a.senha = None;
        a.cifrado = false;
    }
    let textos = app.borrow().textos();
    atualizar(app, widgets);
    status(widgets, textos.abra_pdf_comecar);
}

pub(in super::super) fn mostrar_sobre(app: &Compartilhado, widgets: &Tela) {
    let textos = app.borrow().textos();
    let sobre = libadwaita::AboutWindow::builder()
        .transient_for(&widgets.janela)
        .modal(true)
        .application_name("BigPDFEditor")
        .application_icon("br.bigpdfeditor.Editor")
        .version(env!("CARGO_PKG_VERSION"))
        .comments(textos.sobre_texto)
        .license_type(gtk4::License::Gpl20)
        .build();
    sobre.present();
}

/// Ajuda → Atalhos / Como usar: janela modal com o texto
/// real do programa, rolável e selecionável, no idioma.
pub(in super::super) fn mostrar_ajuda(app: &Compartilhado, widgets: &Tela, atalhos: bool) {
    let textos = app.borrow().textos();
    let (titulo, texto) = if atalhos {
        (textos.atalhos, textos.ajuda_atalhos_texto)
    } else {
        (textos.como_usar, textos.ajuda_como_usar_texto)
    };
    let janela = gtk4::Window::new();
    janela.set_title(Some(titulo));
    janela.set_transient_for(Some(&widgets.janela));
    janela.set_modal(true);
    janela.set_default_size(560, 520);
    if app.borrow().idioma.direita_para_esquerda() {
        janela.set_direction(gtk4::TextDirection::Rtl);
    }
    let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    caixa.set_margin_start(18);
    caixa.set_margin_end(18);
    caixa.set_margin_top(18);
    caixa.set_margin_bottom(18);
    let rotulo = gtk4::Label::new(Some(texto));
    rotulo.set_wrap(true);
    rotulo.set_xalign(0.0);
    rotulo.set_yalign(0.0);
    rotulo.set_selectable(true);
    let rolagem = gtk4::ScrolledWindow::new();
    rolagem.set_child(Some(&rotulo));
    rolagem.set_vexpand(true);
    rolagem.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::Automatic);
    caixa.append(&rolagem);
    let fechar = gtk4::Button::with_label(textos.fechar);
    fechar.set_halign(gtk4::Align::End);
    caixa.append(&fechar);
    janela.set_child(Some(&caixa));
    {
        let janela = janela.clone();
        fechar.connect_clicked(move |_| janela.close());
    }
    janela.present();
    fechar.grab_focus();
}

pub(in super::super) fn status(widgets: &Tela, mensagem: &str) {
    widgets.status.set_text(mensagem);
}

/// Rodapé com nome e total de páginas ATUAL do documento
/// editado (inserir/apagar/girar/desfazer/refazer página
/// chamam isto: antes o total ficava o do arquivo aberto).
pub(in super::super) fn status_documento(app: &Compartilhado, widgets: &Tela) {
    let mensagem = {
        let a = app.borrow();
        if a.documento.is_none() {
            return;
        }
        let nome = a
            .caminho
            .as_ref()
            .and_then(|c| c.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        preencher(
            a.textos().pdf_aberto,
            &[("nome", &nome), ("paginas", &a.total_paginas().to_string())],
        )
    };
    status(widgets, &mensagem);
}
