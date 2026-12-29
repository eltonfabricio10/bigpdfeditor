//! Parte de `editores.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

pub(in super::super::super) fn mostrar_sugestao(app: &Compartilhado, widgets: &Tela) {
    let foto = {
        let a = app.borrow();
        let mut foto = None;
        // Sugestão é preencher: sem a permissão do PDF,
        // nem mostra (antes furava a permissão).
        if a.pode_preencher()
            && let Selecao::Campo(i) = a.selecao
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
            posicionar_natural_na_camada(widgets, &widgets.sugestao, pos);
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
pub(in super::super::super) fn editar_selecao(app: &Compartilhado, widgets: &Tela) {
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
pub(in super::super::super) fn cursor_no_clique(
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
            let (_, indice, trailing) =
                layout.xy_to_index((local_x * gtk4::pango::SCALE as f64) as i32, 0);
            let posicao = posicao_do_clique(&texto, indice, trailing);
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
            // Fora da tinta também põe o cursor (clampado
            // pro início/fim da linha): clicar na parte
            // vazia do bloco abria a edição sem cursor ali.
            let posicao = super::super::super::clique::posicao_texto_clampada(
                &widgets.texto,
                local.0,
                local.1,
            );
            let buffer = widgets.texto.buffer();
            buffer.place_cursor(&buffer.iter_at_offset(posicao));
            focar_preservando_rolagem(widgets, widgets.texto.upcast_ref());
        }
        _ => {}
    }
}

/// Foco sem rolar a folha: o grab_focus do GTK pode pedir
/// rolagem até o editor e a página pula (menu direito >
/// Preencher pulava pra cima). Guarda os ajustes e devolve.
pub(super) fn focar_preservando_rolagem(widgets: &Tela, editor: &gtk4::Widget) {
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

pub(in super::super::super) fn focar_selecao(app: &Compartilhado, widgets: &Tela) {
    focar_selecao_interno(app, widgets, false);
}

/// Só o Tab (campo seguinte pode estar fora da vista) rola
/// até o editor; clique e menu direito nunca rolam.
pub(in super::super::super) fn focar_selecao_rolando(app: &Compartilhado, widgets: &Tela) {
    focar_selecao_interno(app, widgets, true);
}

pub(super) fn focar_selecao_interno(app: &Compartilhado, widgets: &Tela, rolar: bool) {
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
            // texto (relato registrado). Cursor no fim, sem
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

/// Fecha o documento e volta pra tela vazia. Com edição não
/// salva, pergunta antes — nunca perde trabalho calado.
pub(in super::super::super) fn fechar_documento(app: &Compartilhado, widgets: &Tela) {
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

pub(in super::super::super) fn limpar_documento(app: &Compartilhado, widgets: &Tela) {
    invalidar_buffer_editor(widgets);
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
        // Modo armado não vaza pro próximo documento.
        a.limpar_interacao();
        a.paginas_detectadas.clear();
        a.detectando.clear();
        a.imagens_originais.clear();
        a.cache.clear();
        a.cache_ordem.clear();
        a.superficies_imagem.clear();
        a.superficies_imagem_ordem.clear();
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

pub(in super::super::super) fn mostrar_sobre(app: &Compartilhado, widgets: &Tela) {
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

/// Ajuda → Atalhos / Como usar: janela modal limpa, sem
/// fundo de seleção nem caixa em volta do texto. Atalhos
/// em duas colunas (tecla | o que faz); Como usar com
/// título de seção em negrito e texto corrido.
pub(in super::super::super) fn mostrar_ajuda(app: &Compartilhado, widgets: &Tela, atalhos: bool) {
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
    janela.set_default_size(620, 560);
    janela.set_direction(if app.borrow().idioma.direita_para_esquerda() {
        gtk4::TextDirection::Rtl
    } else {
        gtk4::TextDirection::Ltr
    });
    let cabecalho = libadwaita::HeaderBar::new();
    let titulo_rotulo = gtk4::Label::new(Some(titulo));
    titulo_rotulo.add_css_class("title");
    cabecalho.set_title_widget(Some(&titulo_rotulo));
    janela.set_titlebar(Some(&cabecalho));

    let conteudo = if atalhos {
        grade_atalhos(texto)
    } else {
        secoes_ajuda(texto)
    };
    let rolagem = gtk4::ScrolledWindow::new();
    rolagem.set_has_frame(false);
    rolagem.set_child(Some(&conteudo));
    rolagem.set_vexpand(true);
    rolagem.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::Automatic);

    let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    caixa.set_margin_start(24);
    caixa.set_margin_end(24);
    caixa.set_margin_top(18);
    caixa.set_margin_bottom(18);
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

/// Uma linha por atalho: "Tecla — o que faz" vira tecla em
/// negrito na primeira coluna e descrição na segunda, sem
/// fundo nem chip em volta da tecla.
fn grade_atalhos(texto: &str) -> gtk4::Widget {
    let grade = gtk4::Grid::new();
    grade.set_column_spacing(28);
    grade.set_row_spacing(11);
    for (linha, entrada) in texto.lines().enumerate() {
        let (tecla, descricao) = match entrada.split_once(" — ") {
            Some((t, d)) => (t, d),
            None => (entrada, ""),
        };
        let rotulo_tecla = gtk4::Label::new(Some(tecla));
        rotulo_tecla.set_xalign(0.0);
        rotulo_tecla.set_yalign(0.0);
        rotulo_tecla.add_css_class("heading");
        let rotulo_descricao = gtk4::Label::new(Some(descricao));
        rotulo_descricao.set_xalign(0.0);
        rotulo_descricao.set_yalign(0.0);
        rotulo_descricao.set_wrap(true);
        rotulo_descricao.set_hexpand(true);
        grade.attach(&rotulo_tecla, 0, linha as i32, 1, 1);
        grade.attach(&rotulo_descricao, 1, linha as i32, 1, 1);
    }
    grade.upcast()
}

/// Parágrafos separados por linha em branco; "Título: texto"
/// ganha o título em negrito numa linha própria.
fn secoes_ajuda(texto: &str) -> gtk4::Widget {
    let caixa = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
    for paragrafo in texto.split("\n\n") {
        let paragrafo = paragrafo.trim();
        if paragrafo.is_empty() {
            continue;
        }
        let (titulo, corpo) = match paragrafo.split_once(": ") {
            Some((t, c)) if t.chars().count() <= 32 && !t.contains('.') => (Some(t), c),
            _ => (None, paragrafo),
        };
        let secao = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        if let Some(titulo) = titulo {
            let rotulo = gtk4::Label::new(Some(titulo));
            rotulo.set_xalign(0.0);
            rotulo.add_css_class("heading");
            secao.append(&rotulo);
        }
        // "Título: texto" — o corpo nasce minúsculo depois
        // dos dois-pontos; com título próprio, capitaliza.
        let corpo_capitalizado;
        let corpo = if titulo.is_some() {
            let mut letras = corpo.chars();
            corpo_capitalizado = match letras.next() {
                Some(primeira) => primeira.to_uppercase().collect::<String>() + letras.as_str(),
                None => String::new(),
            };
            &corpo_capitalizado
        } else {
            corpo
        };
        let rotulo = gtk4::Label::new(Some(corpo));
        rotulo.set_xalign(0.0);
        rotulo.set_wrap(true);
        secao.append(&rotulo);
        caixa.append(&secao);
    }
    caixa.upcast()
}

pub(in super::super::super) fn status(widgets: &Tela, mensagem: &str) {
    if widgets.status.text().as_str() == mensagem {
        return;
    }
    widgets.status.set_text(mensagem);
    // O texto completo continua disponível quando o rodapé é truncado.
    widgets
        .status
        .set_tooltip_text((!mensagem.is_empty()).then_some(mensagem));
    // Rodapé é região de status: leitor de tela anuncia a
    // mensagem nova sem precisar caçar o texto.
    widgets
        .status
        .update_property(&[gtk4::accessible::Property::Label(mensagem)]);
}

/// Rodapé com nome e total de páginas ATUAL do documento
/// editado (inserir/apagar/girar/desfazer/refazer página
/// chamam isto: antes o total ficava o do arquivo aberto).
pub(in super::super::super) fn status_documento(app: &Compartilhado, widgets: &Tela) {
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
        let total = a.total_paginas();
        let mensagem = preencher(
            a.textos().pdf_aberto,
            &[("nome", &nome), ("paginas", &total.to_string())],
        );
        // Rodapé singular: "1 página", não "1 páginas".
        if total == 1 {
            mensagem
                .replace("1 páginas", "1 página")
                .replace("1 pages", "1 page")
        } else {
            mensagem
        }
    };
    status(widgets, &mensagem);
}

/// Aviso de sobreposição no rodapé: bloco selecionado
/// cresceu, o empurrão foi recusado por segurança e o
/// texto ficou sobre o conteúdo abaixo (Gabarito
/// real). Aparece quando a situação surge — digitar,
/// desfazer, trocar de bloco e atualizar chamam isto — e
/// some, voltando o status do documento, quando encolhe,
/// desfaz ou troca de bloco. Mesma decisão da prévia e
/// da cópia salva (`tela::decisao_bloco`), sem critério
/// duplicado. Não trava a edição: é só o rodapé.
pub(in super::super::super) fn atualizar_aviso_sobreposicao(app: &Compartilhado, widgets: &Tela) {
    let (ativo, texto, tem_documento) = {
        let a = app.borrow();
        let ativo = a.documento.is_some()
            && match a.selecao {
                Selecao::Bloco(i) => {
                    super::super::super::tela::decisao_bloco(&a, i).sobrepoe_vizinho
                }
                _ => false,
            };
        (
            ativo,
            a.textos().texto_sobrepoe_aviso,
            a.documento.is_some(),
        )
    };
    let estava_ativo = {
        let mut a = app.borrow_mut();
        std::mem::replace(&mut a.aviso_sobreposicao, ativo)
    };
    if ativo {
        // Reafirma se outra mensagem tomou o rodapé ou o
        // idioma trocou: enquanto sobrepõe, o aviso fica.
        if !estava_ativo || widgets.status.text() != texto {
            status(widgets, texto);
        }
    } else if estava_ativo {
        if tem_documento {
            status_documento(app, widgets);
        } else {
            status(widgets, "");
        }
    }
}
