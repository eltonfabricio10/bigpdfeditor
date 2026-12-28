//! Parte de `janela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::acoes::{
    abrir_configuracoes, alinhar_na_folha, apagar_forma, apagar_imagem, apagar_pagina,
    duplicar_pagina, escolher_imagem, escolher_salvar, girar_imagem, girar_pagina,
    inserir_assinatura, inserir_data, inserir_forma, inserir_pagina_branco, tamanho_imagem_cm,
};

use super::super::barra::{AcaoBarra, Barra, ContextoPainel, PainelExtras, RECUO_PT};

use super::super::clique::{
    atualizar_arrasto, clicar_folha, comecar_arrasto, posicao_do_clique, proximo_campo,
};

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
    // Face embutida já negrito/itálico: pedir de novo é
    // sintético por cima e a letra estreita sobrepõe.
    // Fonte escolhida pelo nome é do sistema: pede normal.
    let pedir_negrito = formato.negrito
        && (formato.nome_fonte.is_some()
            || fonte_tela.is_none_or(|f| f.negrito_tela(formato.negrito)));
    let pedir_italico = formato.italico
        && (formato.nome_fonte.is_some()
            || fonte_tela.is_none_or(|f| f.italico_tela(formato.italico)));
    let reserva = match formato.familia {
        Familia::SemSerifa => "Sans",
        Familia::ComSerifa => "Serif",
        Familia::Mono => "Monospace",
    };
    // Escala herdada por palavra-chave no CSS; Tc/Tw vão
    // por Pango (tag no bloco, atributo no campo):
    // `word-spacing` não existe no CSS do GTK e gerava
    // Gtk-WARNING Theme parser a cada edição.
    let espacamento_css = if formato.tamanho > 0.0 {
        format!(
            "font-stretch: {};",
            // Palavra-chave: percentual o GTK ignora; com face
            // condensada/expandida no sistema ela entra, sem
            // ela a caixa do editor cresce (posicionar).
            match formato.escala_horizontal {
                e if e < 0.62 => "ultra-condensed",
                e if e < 0.75 => "extra-condensed",
                e if e < 0.87 => "condensed",
                e if e < 0.96 => "semi-condensed",
                e if e > 1.65 => "ultra-expanded",
                e if e > 1.4 => "extra-expanded",
                e if e > 1.22 => "expanded",
                e if e > 1.08 => "semi-expanded",
                _ => "normal",
            }
        )
    } else {
        String::new()
    };
    // Entrelinha apertada do original (caligrafia passo
    // ~1,0×tamanho): line-height proporcional, senão o
    // Pango usa a altura natural da fonte e a última
    // linha cortava na caixa. Larga vai por pixels_below.
    let altura_linha_css = if formato.espacamento_linhas < 0.95 {
        format!("{:.3}", formato.espacamento_linhas.clamp(0.35, 1.0))
    } else {
        "normal".to_string()
    };
    format!(
        // line-height normal: altura de linha fixa em px
        // espremia/cortava o topo da letra no TextView de
        // caixa exata (título editando, foto registrada); o
        // espaçamento entre linhas vai por pixels_below.
        // Sem font-size no CSS: px de CSS passa pela escala de
        // texto/DPI do sistema e o texto "aumentava" ao clicar
        // em máquina com escala != 1. O tamanho vai absoluto
        // pelo Pango (tamanho_px), igual ao pt*zoom da folha.
        ".bloco-folha, .bloco-folha text, .campo-folha, .campo-folha text {{ \
         font-family: {}, {}; line-height: {}; {} \
         color: {}; font-weight: {}; font-style: {}; \
         text-decoration: {}; padding: 0; min-height: 0; }} \
         .campo-folha, .campo-folha text {{ background-color: {}; }} \
         .bloco-folha, .bloco-folha text {{ background-color: transparent; }} \
         .campo-folha text, .bloco-folha text {{ background: transparent; }} \
         .campo-folha text selection, .bloco-folha text selection, \
         entry.campo-folha > text > selection, \
         textview.bloco-folha > text > selection {{ \
         background-color: rgba(60,110,220,0.35); color: {}; }}",
        familias,
        reserva,
        altura_linha_css,
        espacamento_css,
        formato.cor.para_hex(),
        if pedir_negrito { "bold" } else { "normal" },
        if pedir_italico { "italic" } else { "normal" },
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
        // Sem padding pra assentar a base: padding comia a
        // caixa exata do campo baixo e espremia/cortava a
        // letra (foto registrada). A base assenta pelo rise
        // do Pango em posicionar_editores, sem comer caixa.
        formato.cor.para_hex(),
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
        if a.fontes_tela
            .contains_key(&bigpdfeditor::fonte_tela::chave_cache(
                &nome,
                bloco.fonte_recurso.as_deref(),
                bloco.pagina,
                &bloco.texto_original,
            ))
        {
            return;
        }
        let origem = a
            .estado
            .paginas
            .get(bloco.pagina)
            .and_then(|p| p.origem)
            .unwrap_or(bloco.pagina);
        (
            bigpdfeditor::fonte_tela::chave_cache(
                &nome,
                bloco.fonte_recurso.as_deref(),
                bloco.pagina,
                &bloco.texto_original,
            ),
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
    let (chave, nome, recurso, origem, texto, negrito, italico, caminho, mut senha) = pedido;
    // 1) Embutida no PDF, se aproveitável e a licença permitir.
    let mut embutida_nome: Option<(String, bool, bool)> = None;
    if let Some(caminho) = &caminho {
        let senha_texto = senha
            .as_ref()
            .and_then(|b| std::str::from_utf8(b).ok().map(|s| s.to_string()));
        // Sem recurso na página (texto em Form XObject), a
        // embutida se procura pelo nome no documento.
        let extraida = recurso
            .as_ref()
            .and_then(|recurso| {
                bigpdfeditor::fonte_tela::extrair_embutida(
                    caminho,
                    senha_texto.as_deref(),
                    origem,
                    recurso,
                    &texto,
                )
            })
            .or_else(|| {
                bigpdfeditor::fonte_tela::extrair_embutida_por_nome(
                    caminho,
                    senha_texto.as_deref(),
                    &nome,
                    &texto,
                )
            });
        if let Some(embutida) = extraida {
            // Mesmo conteúdo já registrado neste processo: reusa
            // sem reescrever nem registrar de novo. Arquivo
            // registrado nunca muda nem some enquanto o Pango
            // aponta pra ele (subset sem tabela de nomes tem a
            // família = nome do arquivo; apagar/sobrescrever
            // era o `file not found` no log registrado).
            let hash = bigpdfeditor::fonte_tela::hash_fonte(&embutida.bytes);
            let registrada = app.borrow().fontes_registradas.get(&hash).cloned();
            if let Some(registrada) = registrada {
                bigpdfeditor::reflow::registrar_fonte_medida(&nome, embutida.bytes.clone());
                bigpdfeditor::reflow::registrar_fonte_medida(&registrada.0, embutida.bytes.clone());
                embutida_nome = Some(registrada);
            } else {
                // Família única por conteúdo: subsets da mesma
                // família registrados pelo mesmo nome colidem no
                // fontconfig e a letra que falta no subset
                // escolhido vira borrão/□ (EXPERIENCIA registrada).
                let familia_unica = format!("BPE{hash:016x}");
                let bytes_tela =
                    bigpdfeditor::subset_fonte::renomear_familia(&embutida.bytes, &familia_unica);
                let renomeou = bytes_tela.is_some();
                let bytes_tela = bytes_tela.unwrap_or_else(|| embutida.bytes.clone());
                // Arquivo temporário seguro, fora do projeto, só pra
                // edição; nome único por conteúdo (subsets diferentes
                // da mesma família não se sobrescrevem) e apagado só
                // ao fechar o processo.
                let temporario =
                    std::env::temp_dir().join(bigpdfeditor::fonte_tela::nome_temporario_fonte(
                        std::process::id(),
                        // "u" = família única renomeada: arquivo
                        // velho de processo anterior com o nome
                        // antigo não pode ser reusado.
                        &if renomeou {
                            format!("{nome}u")
                        } else {
                            nome.clone()
                        },
                        hash,
                        embutida.extensao,
                    ));
                // create_new: nunca truncar arquivo que o fontconfig
                // já conhece. Sobrou de processo morto com mesmo
                // nome+hash, o conteúdo é o mesmo — reusa.
                let escreveu = {
                    use std::io::Write;
                    match std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&temporario)
                    {
                        Ok(mut arquivo) => arquivo.write_all(&bytes_tela).is_ok(),
                        Err(_) => temporario.exists(),
                    }
                };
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
                    let familia = if renomeou {
                        Some(familia_unica.clone())
                    } else {
                        std::process::Command::new("fc-query")
                            .args(["-f", "%{family}", temporario.to_string_lossy().as_ref()])
                            .output()
                            .ok()
                            .and_then(|saida| {
                                bigpdfeditor::fonte_tela::familia_preferida(
                                    &String::from_utf8_lossy(&saida.stdout),
                                    &nome,
                                )
                            })
                    };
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
                        // Medir quebra com a fonte real, não a
                        // genérica (prévia/editor fiéis à folha).
                        bigpdfeditor::reflow::registrar_fonte_medida(&nome, bytes_tela.clone());
                        if let Some(familia) = &familia {
                            bigpdfeditor::reflow::registrar_fonte_medida(
                                familia,
                                bytes_tela.clone(),
                            );
                        }
                        // Estilo da face: metadado da fonte OU nome
                        // no documento (subset apaga o peso do
                        // OS/2 mas o BaseFont continua Arial-Bold;
                        // sem isso o CSS pede bold de novo e o
                        // fontconfig engrossa por cima).
                        let (_, nome_negrito, nome_italico) =
                            bigpdfeditor::fonte::inferir_estilo(&nome);
                        embutida_nome = familia.map(|familia| {
                            (
                                familia,
                                embutida.negrito_face || nome_negrito,
                                embutida.italico_face || nome_italico,
                            )
                        });
                        let mut a = app.borrow_mut();
                        a.fontes_temp.push(temporario);
                        if let Some(registrada) = &embutida_nome {
                            a.fontes_registradas.insert(hash, registrada.clone());
                        }
                    } else {
                        let _ = std::fs::remove_file(&temporario);
                    }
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
    app.borrow_mut().fontes_tela.insert(chave, escolhida);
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
    // Arredonda pelas bordas, não posição e tamanho
    // separados: somar os dois arredondamentos fazia a
    // borda de baixo passar 1px da área reconhecida.
    let esquerda = x.round() as i32;
    let topo = y.round() as i32;
    (
        esquerda,
        topo,
        ((x + largura).round() as i32 - esquerda).max(1),
        ((y + altura).round() as i32 - topo).max(1),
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

/// Põe o editor na camada absoluta com o tamanho EXATO da
/// caixa reconhecida: nem encolhe pra uma letra, nem cresce
/// pro tamanho natural do Entry/TextView (a borda passava
/// da área do campo ao editar). Posição livre, inclusive
/// negativa ao rolar.
pub(in super::super) fn posicionar_na_camada(
    widgets: &Tela,
    widget: &impl IsA<gtk4::Widget>,
    pos: (i32, i32, i32, i32),
) {
    let widget = widget.as_ref();
    widget.set_size_request(pos.2.max(1), pos.3.max(1));
    widgets.camada_layout.definir_exato(widget, pos);
}

/// Só a posição na camada; tamanho natural (sugestão, cujo
/// rótulo manda na largura).
pub(in super::super) fn posicionar_natural_na_camada(
    widgets: &Tela,
    widget: &impl IsA<gtk4::Widget>,
    pos: (i32, i32, i32, i32),
) {
    let widget = widget.as_ref();
    widget.set_size_request(-1, -1);
    widgets
        .camada_layout
        .definir_posicao(widget, (pos.0, pos.1));
}

mod posicionar;
pub(in super::super) use posicionar::*;
mod foco;
pub(in super::super) use foco::*;
