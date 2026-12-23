//! Parte de `janela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::acoes::{
    abrir_configuracoes, alinhar_na_folha, apagar_imagem, apagar_pagina, escolher_imagem,
    escolher_salvar, girar_imagem, girar_pagina, inserir_assinatura, inserir_data,
    inserir_pagina_branco, tamanho_imagem_cm,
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
         text-decoration: {}; padding: 0; background-color: {}; }}",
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
            Selecao::Campo(i) => match a.estado.campos.get(i) {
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
                    let area = Retangulo::new(
                        area.x,
                        area.y + formato.tamanho * 0.05 - 1.0,
                        area.largura,
                        area.altura,
                    );
                    Foto::Campo {
                        pos: posicao_editor(a.origem_pagina(campo.pagina), (ox, oy), area, a.zoom),
                        texto: campo.texto.clone(),
                        css: css_editor(&campo.formato, a.zoom, None),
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
            Selecao::Bloco(i) => match a.estado.blocos.get(i) {
                Some(bloco) => {
                    // Clicar pra editar não aumenta o campo
                    // demarcado: abre do tamanho do bloco
                    // original; só cresce com linha nova de
                    // verdade no texto editado.
                    let altura_editor = reflow::altura_editor(
                        &bloco.texto,
                        bloco.area.largura,
                        &bloco.formato,
                        bloco.area.altura,
                        bloco.foi_editado(),
                    );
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
                        bloco.area.largura + 2.0 / a.zoom + folga,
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

pub(in super::super) fn focar_selecao(app: &Compartilhado, widgets: &Tela) {
    // Depois do clique/layout: focar na hora pode perder pro gesto
    // que ainda está terminando, e a digitação cai no vazio.
    let app = app.clone();
    let widgets = widgets.clone();
    gtk4::glib::idle_add_local_once(move || {
        // Solta o borrow antes de rolar/focar: set_value emite
        // value-changed na hora e o callback de rolagem precisa
        // do estado — segurar borrow aqui era o panic.
        let selecao = app.borrow().selecao;
        // Rola até o editor: Tab/zoom não podem deixar o foco
        // fora da vista.
        let editor = match selecao {
            Selecao::Campo(_) => Some(widgets.entrada.upcast_ref::<gtk4::Widget>()),
            Selecao::Bloco(_) => Some(widgets.texto.upcast_ref::<gtk4::Widget>()),
            _ => None,
        };
        // Editor mora na camada sobre a vista: coordenada dele
        // ali já é coordenada da vista. Medir contra o conteúdo
        // rolado (`fixo`) devolvia a posição no documento
        // inteiro, e qualquer clique abaixo da primeira tela
        // mandava a página pular pra baixo.
        if let Some(editor) = editor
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
            // Sem forçar cursor pro fim: onde clicou é onde
            // o cursor fica; clicar de novo reposiciona.
            Selecao::Campo(_) if !widgets.entrada.has_focus() => {
                widgets.entrada.grab_focus();
            }
            Selecao::Bloco(_) if !widgets.texto.has_focus() => {
                widgets.texto.grab_focus();
            }
            _ => {}
        }
    });
}

/// Menu agrupado aprovado: Arquivo | Editar | Inserir |
/// Página | Ver | Programa. Recurso num lugar principal só;
/// o menu repete da barra de cima o que tem atalho (abrir,
/// salvar, desfazer, zoom, lateral) e guarda o resto nomeado.
/// Nada que o programa não faça.
pub(in super::super) fn modelo_menu(textos: &Textos, lateral_oculta: bool) -> gtk4::gio::Menu {
    fn item(rotulo: &str, acao: &str, atalho: Option<&str>) -> gtk4::gio::MenuItem {
        let item = gtk4::gio::MenuItem::new(Some(rotulo), Some(acao));
        if let Some(atalho) = atalho {
            item.set_attribute_value("accel", Some(&atalho.to_variant()));
        }
        item
    }
    fn grupo(rotulo: &str, itens: &[gtk4::gio::MenuItem]) -> gtk4::gio::MenuItem {
        let submenu = gtk4::gio::Menu::new();
        for item in itens {
            submenu.append_item(item);
        }
        gtk4::gio::MenuItem::new_submenu(Some(rotulo), &submenu)
    }
    let menu = gtk4::gio::Menu::new();
    menu.append_item(&grupo(
        textos.menu_arquivo,
        &[
            item(textos.abrir_pdf, "win.abrir", Some("<Control>o")),
            item(textos.salvar_copia, "win.salvar", Some("<Control>s")),
            item(textos.fechar_documento, "win.fechar", None),
        ],
    ));
    menu.append_item(&grupo(
        textos.menu_editar,
        &[
            item(textos.desfazer, "win.desfazer", Some("<Control>z")),
            item(textos.refazer, "win.refazer", Some("<Control><Shift>z")),
            item(textos.copiar, "win.copiar", Some("<Control>c")),
            item(
                textos.apagar_selecionados,
                "win.apagar-selecao",
                Some("Delete"),
            ),
        ],
    ));
    menu.append_item(&grupo(
        textos.menu_inserir,
        &[
            item(textos.inserir_imagem, "win.inserir-imagem", None),
            item(textos.inserir_pagina_branco, "win.pagina-branco", None),
            item(textos.data_de_hoje, "win.data", None),
            item(textos.assinatura, "win.assinatura", None),
        ],
    ));
    menu.append_item(&grupo(
        textos.grupo_pagina,
        &[
            item(textos.girar_pagina, "win.girar-pagina", None),
            item(textos.apagar_pagina, "win.apagar-pagina", None),
            item(textos.margens, "win.margens", None),
        ],
    ));
    let zoom = grupo(
        textos.zoom,
        &[
            item(textos.aumentar_zoom, "win.zoom-mais", Some("<Control>plus")),
            item(
                textos.diminuir_zoom,
                "win.zoom-menos",
                Some("<Control>minus"),
            ),
            item("100%", "win.zoom-100", Some("<Control>0")),
        ],
    );
    let tema = grupo(
        textos.tema,
        &[
            item(textos.idioma_automatico, "win.tema::automatico", None),
            item(textos.tema_claro, "win.tema::claro", None),
            item(textos.tema_escuro, "win.tema::escuro", None),
        ],
    );
    menu.append_item(&grupo(
        textos.menu_ver,
        &[
            zoom,
            item(textos.lateral_esquerda, "win.lateral-lado::esquerda", None),
            item(textos.lateral_direita, "win.lateral-lado::direita", None),
            item(
                if lateral_oculta {
                    textos.mostrar_lateral
                } else {
                    textos.ocultar_lateral
                },
                "win.lateral",
                Some("F9"),
            ),
            tema,
        ],
    ));
    menu.append_item(&grupo(
        textos.grupo_programa,
        &[
            item(textos.configuracoes, "win.configuracoes", None),
            item(textos.sobre, "win.sobre", None),
        ],
    ));
    menu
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
