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

/// Recoloca a divisória na largura de abertura (260–280),
/// salvo se ele arrastou a divisória nesta abertura — aí a
/// largura da sessão manda. É o conserto da lateral
/// gigante: painel escondido fazia a divisória ir pro fim
/// e, ao mostrar (documento aberto depois do arranque,
/// lateral reaberta, janela maximizada), o painel pegava a
/// largura natural do conteúdo, sem teto nenhum.
pub(in super::super) fn recolocar_lateral_abertura(app: &Compartilhado, widgets: &Tela) {
    if widgets.painel_arrastado.get() || !widgets.painel.is_visible() {
        return;
    }
    let total = widgets.divisoria.width();
    if total < 640 {
        return;
    }
    let abertura = app
        .borrow()
        .config
        .painel_abertura()
        .clamp(260, 280.min((total - 320).max(260)));
    let painel_inicio = widgets
        .divisoria
        .start_child()
        .map(|f| f == widgets.painel.clone().upcast::<gtk4::Widget>())
        .unwrap_or(false);
    let posicao = if painel_inicio {
        abertura
    } else {
        (total - abertura).max(320)
    };
    if widgets.divisoria.position() != posicao {
        widgets.divisoria.set_position(posicao);
    }
}

/// Agenda a recolocação depois da alocação real (idle e
/// respiros curtos pro configure tardio do compositor ao
/// maximizar). Arrasto dele no meio cancela pelo flag.
fn agendar_recolocar_lateral(app: &Compartilhado, widgets: &Tela) {
    for atraso in [0u64, 150, 500] {
        let app = app.clone();
        let widgets = widgets.clone();
        gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(atraso), move || {
            recolocar_lateral_abertura(&app, &widgets);
        });
    }
}

pub(in super::super) fn aplicar_lateral(app: &Compartilhado, widgets: &Tela, tem_doc: bool) {
    let (esquerda, oculto, largura_painel) = {
        let a = app.borrow();
        (
            a.config.painel_esquerda,
            a.config.painel_oculto,
            a.config.painel_abertura(),
        )
    };
    let painel_eh_inicio = widgets
        .divisoria
        .start_child()
        .map(|f| f == widgets.painel.clone().upcast::<gtk4::Widget>())
        .unwrap_or(false);
    if esquerda != painel_eh_inicio {
        // Troca de lado sem perder documento nem edição: só
        // reparenta os dois filhos do divisor.
        let largura = if widgets.painel.width() > 0 {
            widgets.painel.width()
        } else {
            largura_painel
        }
        .clamp(180, 420.min((widgets.divisoria.width() - 320).max(180)));
        widgets.divisoria.set_start_child(None::<&gtk4::Widget>);
        widgets.divisoria.set_end_child(None::<&gtk4::Widget>);
        if esquerda {
            widgets.divisoria.set_start_child(Some(&widgets.painel));
            widgets.divisoria.set_end_child(Some(&widgets.sobreposicao));
            widgets.divisoria.set_resize_start_child(false);
            widgets.divisoria.set_resize_end_child(true);
            widgets.divisoria.set_position(largura);
        } else {
            widgets
                .divisoria
                .set_start_child(Some(&widgets.sobreposicao));
            widgets.divisoria.set_end_child(Some(&widgets.painel));
            widgets.divisoria.set_resize_start_child(true);
            widgets.divisoria.set_resize_end_child(false);
            let total = widgets.divisoria.width().max(640);
            widgets.divisoria.set_position((total - largura).max(320));
        }
    }
    let vai_mostrar = tem_doc && !oculto;
    let estava_visivel = widgets.painel.is_visible();
    if vai_mostrar && !estava_visivel {
        // Abertura nova: largura volta pro sensato, arrasto
        // da abertura anterior não vaza pra esta.
        widgets.painel_arrastado.set(false);
    }
    widgets.painel.set_visible(vai_mostrar);
    if vai_mostrar && !widgets.painel_arrastado.get() {
        // Agora (posição antes da alocação) e depois dela:
        // zoom, dropdown, maximizar ou abrir documento não
        // podem deixar a lateral fora de 260–280.
        recolocar_lateral_abertura(app, widgets);
        if !estava_visivel {
            agendar_recolocar_lateral(app, widgets);
        }
    }
    // Mostrar/ocultar é preferência: vale sem documento
    // (o painel só aparece com documento, aplicar acima).
    widgets.botao_lateral.set_sensitive(true);
    let textos = app.borrow().textos();
    widgets.botao_lateral.set_tooltip_text(Some(if oculto {
        textos.mostrar_lateral
    } else {
        textos.ocultar_lateral
    }));
    if widgets.botao_lateral.is_active() == oculto {
        widgets.botao_lateral.set_active(!oculto);
    }
}

/// Barra horizontal só quando a folha passa da largura
/// vista: a margem de baixo da folha/camada (que impede a
/// folha desenhada de cobrir a barra) só existe nesse
/// caso — sem folha larga, sem faixa morta no rodapé.
/// Vertical continua sempre, margem direita fixa.
pub(in super::super) fn ajustar_margem_horizontal(widgets: &Tela) {
    let hadj = widgets.rolagem.hadjustment();
    let precisa = hadj.page_size() > 0.0 && hadj.upper() > hadj.page_size() + 1.0;
    let margem = if precisa { LARGURA_BARRA_ROLAGEM } else { 0 };
    if widgets.area.margin_bottom() != margem {
        widgets.area.set_margin_bottom(margem);
        widgets.camada.set_margin_bottom(margem);
    }
}

pub(in super::super) fn alternar_lateral(app: &Compartilhado, widgets: &Tela) {
    // Grava primeiro, aplica só no sucesso (igual às
    // Configurações): erro não deixa preferência fantasma.
    let mut nova = app.borrow().config.clone();
    nova.painel_oculto = !nova.painel_oculto;
    match nova.salvar() {
        Ok(()) => app.borrow_mut().config = nova,
        Err(erro) => {
            let textos = app.borrow().textos();
            status(
                widgets,
                &preencher(textos.erro_salvar_config, &[("erro", &erro.to_string())]),
            );
            return;
        }
    }
    atualizar(app, widgets);
}

/// Guarda tamanho/maximizada/largura do painel nas
/// configurações do programa. Escrita pequena e rara.
pub(in super::super) fn guardar_geometria(app: &Compartilhado, widgets: &Tela) {
    if let Some(fonte) = widgets.geometria_agendada.replace(None) {
        fonte.remove();
    }
    let (largura, altura) = widgets.janela.default_size();
    let maximizada = widgets.janela.is_maximized();
    let painel = if widgets.painel.is_visible() && widgets.painel.width() > 0 {
        widgets.painel.width()
    } else {
        0
    };
    // Grava primeiro, aplica só no sucesso: geometria que
    // não gravou não vira verdade em memória.
    let mut nova = app.borrow().config.clone();
    if (640..=7680).contains(&largura) {
        nova.janela_largura = largura;
    }
    if (480..=4320).contains(&altura) {
        nova.janela_altura = altura;
    }
    nova.janela_maximizada = maximizada;
    // Nunca guarda lateral exagerada: arrastar alarga na
    // sessão, mas o guardado fica no teto de abertura —
    // config antiga larga não se perpetua regravando.
    nova.painel_largura = if painel >= 180 {
        painel.clamp(260, 280)
    } else {
        nova.painel_abertura()
    };
    if nova.salvar().is_ok() {
        app.borrow_mut().config = nova;
    }
}

pub(in super::super) fn agendar_geometria(app: &Compartilhado, widgets: &Tela) {
    if let Some(fonte) = widgets.geometria_agendada.replace(None) {
        fonte.remove();
    }
    let app = app.clone();
    let widgets2 = widgets.clone();
    let fonte =
        gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
            widgets2.geometria_agendada.set(None);
            guardar_geometria(&app, &widgets2);
        });
    widgets.geometria_agendada.set(Some(fonte));
}

/// Edição em curso antes do desfazer/refazer: bloco,
/// texto do buffer e cursor/seleção, pra voltar ao ponto
/// da edição em vez de sair da edição e perder o cursor.
struct EdicaoEmCurso {
    indice: usize,
    texto_buffer: String,
    cursor: usize,
    ancora: usize,
}

fn capturar_edicao(app: &Compartilhado, widgets: &Tela) -> Option<EdicaoEmCurso> {
    let indice = {
        let a = app.borrow();
        match a.selecao {
            Selecao::Bloco(i) if a.editando_bloco => i,
            _ => return None,
        }
    };
    let buffer = widgets.texto.buffer();
    let (inicio, fim) = buffer.bounds();
    Some(EdicaoEmCurso {
        indice,
        texto_buffer: buffer.text(&inicio, &fim, false).to_string(),
        cursor: buffer.iter_at_mark(&buffer.get_insert()).offset().max(0) as usize,
        ancora: buffer
            .iter_at_mark(&buffer.selection_bound())
            .offset()
            .max(0) as usize,
    })
}

/// Depois do desfazer/refazer e da atualização da tela:
/// se o bloco continua existindo, volta a editar ele com
/// cursor e seleção mapeados pelo diff — ponto da edição,
/// nunca fim do bloco.
fn restaurar_edicao(app: &Compartilhado, widgets: &Tela, edicao: Option<EdicaoEmCurso>) {
    let Some(edicao) = edicao else { return };
    let existe = app.borrow().estado.blocos.get(edicao.indice).is_some();
    if !existe {
        return;
    }
    {
        let mut a = app.borrow_mut();
        a.selecao = Selecao::Bloco(edicao.indice);
        a.editando_bloco = true;
    }
    // Buffer velho não manda: força recarregar do modelo
    // (com as marcas de quebra de exibição de novo).
    widgets.buffer_bloco.set(None);
    atualizar(app, widgets);
    let buffer = widgets.texto.buffer();
    let (inicio, fim) = buffer.bounds();
    let depois = buffer.text(&inicio, &fim, false).to_string();
    let cursor =
        bigpdfeditor::reflow::cursor_apos_troca(&edicao.texto_buffer, &depois, edicao.cursor);
    let ancora =
        bigpdfeditor::reflow::cursor_apos_troca(&edicao.texto_buffer, &depois, edicao.ancora);
    buffer.select_range(
        &buffer.iter_at_offset(cursor as i32),
        &buffer.iter_at_offset(ancora as i32),
    );
    focar_selecao(app, widgets);
}

pub(in super::super) fn desfazer(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let edicao = capturar_edicao(app, widgets);
    let mut paginas_mudaram = false;
    let mut a = app.borrow_mut();
    // Fecha o retrato pendente da digitação antes de desfazer.
    a.retrato_pendente = false;
    if let Some(anterior) = {
        let atual = a.estado.clone();
        a.historico.desfazer(&atual)
    } {
        let paginas_antes = a.estado.paginas.clone();
        a.estado = anterior;
        // Desfazer depois de salvar volta a diferir do
        // salvo: fechar tem que perguntar. (Desfazer até o
        // começo também pergunta — seguro, nunca perde.)
        a.alterado = true;
        a.original_desatualizado = true;
        a.limpar_interacao();
        a.superficies_imagem.clear();
        a.superficies_imagem_ordem.clear();
        if a.estado.paginas != paginas_antes {
            paginas_mudaram = true;
            // Página voltou/saiu: detecção e cache por índice
            // final não valem mais; redetecta a atual sem duplicar.
            a.sincronizar_paginas();
            a.cache.clear();
            a.cache_ordem.clear();
            a.paginas_detectadas.clear();
            a.imagens_originais.clear();
            a.caminhos.clear();
        }
    }
    drop(a);
    detectar_pagina(app, Some(widgets), false);
    atualizar(app, widgets);
    if paginas_mudaram {
        status_documento(app, widgets);
    }
    restaurar_edicao(app, widgets, edicao);
}

pub(in super::super) fn refazer(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let edicao = capturar_edicao(app, widgets);
    let mut paginas_mudaram = false;
    let mut a = app.borrow_mut();
    a.retrato_pendente = false;
    if let Some(proximo) = {
        let atual = a.estado.clone();
        a.historico.refazer(&atual)
    } {
        let paginas_antes = a.estado.paginas.clone();
        a.estado = proximo;
        a.alterado = true;
        a.original_desatualizado = true;
        a.limpar_interacao();
        a.superficies_imagem.clear();
        a.superficies_imagem_ordem.clear();
        if a.estado.paginas != paginas_antes {
            paginas_mudaram = true;
            a.sincronizar_paginas();
            a.cache.clear();
            a.cache_ordem.clear();
            a.paginas_detectadas.clear();
            a.imagens_originais.clear();
            a.caminhos.clear();
        }
    }
    drop(a);
    detectar_pagina(app, Some(widgets), false);
    atualizar(app, widgets);
    if paginas_mudaram {
        status_documento(app, widgets);
    }
    restaurar_edicao(app, widgets, edicao);
}

/// Destino de PageUp/PageDown: fora das pontas é `None`
/// (não rola a página à toa). Pura e testável.
pub(in super::super) fn pagina_destino(atual: usize, delta: i64, total: usize) -> Option<usize> {
    let destino = atual as i64 + delta;
    (total > 0 && destino >= 0 && destino < total as i64).then_some(destino as usize)
}

pub(in super::super) fn mudar_pagina(app: &Compartilhado, widgets: &Tela, delta: i64) {
    let (atual, total) = {
        let a = app.borrow();
        (a.pagina, a.total_paginas())
    };
    // Na ponta, PageUp/PageDown não faz nada — nem rolar
    // pro começo da mesma página.
    if let Some(destino) = pagina_destino(atual, delta, total) {
        ir_para_pagina(app, widgets, destino as i64);
    }
}

/// Rola até a página (contínuo: não troca de tela, só rola).
pub(in super::super) fn ir_para_pagina(app: &Compartilhado, widgets: &Tela, destino: i64) {
    flush_editor(app, widgets);
    let (nova, origem_y) = {
        let mut a = app.borrow_mut();
        let total = a.total_paginas();
        if total == 0 {
            return;
        }
        let nova = destino.clamp(0, total as i64 - 1) as usize;
        if nova != a.pagina {
            // Seleção de área/corte/inserção armada não
            // atravessa página (apagava/inseria no lugar
            // errado).
            a.selecao_area = None;
            a.cortando = None;
            a.inserindo_caixa_texto = false;
            a.inserindo_forma = None;
        }
        a.pagina = nova;
        a.retrato_pendente = false;
        (nova, a.origem_pagina(nova).1)
    };
    if detectar_pagina_em(app, Some(widgets), nova, false) {
        status(widgets, app.borrow().textos().detectando_pagina);
    }
    atualizar(app, widgets);
    let vadj = widgets.rolagem.vadjustment();
    vadj.set_value((origem_y - MARGEM_FOLHA / 2.0).clamp(
        vadj.lower(),
        (vadj.upper() - vadj.page_size()).max(vadj.lower()),
    ));
    pre_renderizar_vizinhas(app, widgets);
    // A altura total pode ainda não incluir página recém-inserida
    // neste instante; reaplica no idle pra rolar até ela de fato.
    let widgets2 = widgets.clone();
    gtk4::glib::idle_add_local_once(move || {
        let vadj = widgets2.rolagem.vadjustment();
        vadj.set_value((origem_y - MARGEM_FOLHA / 2.0).clamp(
            vadj.lower(),
            (vadj.upper() - vadj.page_size()).max(vadj.lower()),
        ));
    });
}

/// Rolagem contínua: indicador acompanha e a página que entra
/// na tela é detectada/pré-renderizada (só visíveis/vizinhas).
pub(in super::super) fn acompanhar_rolagem(app: &Compartilhado, widgets: &Tela) {
    // Reentrância: mexer em widget (set_value da rolagem,
    // set_size_request do fluxo, grab_focus) emite
    // value-changed na hora, às vezes com outro caminho
    // segurando borrow do estado — era o panic
    // "RefCell already borrowed" rolando com editor aberto.
    // Se o estado está emprestado, reagenda uma vez no idle
    // em vez de emprestar de novo.
    let vadj = widgets.rolagem.vadjustment();
    let y = vadj.value() + vadj.page_size() / 3.0;
    let (nova, total) = match app.try_borrow() {
        Ok(a) => {
            if a.documento.is_none() {
                return;
            }
            (a.pagina_em_y(y), a.tamanhos.len())
        }
        Err(_) => {
            reagendar_rolagem(app, widgets);
            return;
        }
    };
    let mudou = match app.try_borrow_mut() {
        Ok(mut a) => {
            if a.pagina == nova {
                false
            } else {
                a.pagina = nova;
                true
            }
        }
        Err(_) => {
            reagendar_rolagem(app, widgets);
            return;
        }
    };
    if mudou {
        atualizar(app, widgets);
        detectar_pagina_em(app, Some(widgets), nova, false);
        if nova + 1 < total {
            detectar_pagina_em(app, Some(widgets), nova + 1, false);
        }
        pre_renderizar_vizinhas(app, widgets);
    }
}

/// Agrupa sinais de rolagem no idle. O posicionamento e o indicador
/// usam a última posição dos ajustes, mesmo com vários sinais no turno.
pub(in super::super) fn reagendar_rolagem(app: &Compartilhado, widgets: &Tela) {
    if widgets.rolagem_agendada.replace(true) {
        return;
    }
    let app = app.clone();
    let widgets = widgets.clone();
    gtk4::glib::idle_add_local_once(move || {
        widgets.rolagem_agendada.set(false);
        if app.try_borrow_mut().is_err() {
            reagendar_rolagem(&app, &widgets);
            return;
        }
        acompanhar_rolagem(&app, &widgets);
        posicionar_editores(&app, &widgets);
    });
}

/// Zoom anda de 5 em 5 pontos percentuais (100, 105, 110…)
/// nos botões, atalhos e Ctrl+roda — sem pulo estranho.
pub(in super::super) fn mudar_zoom(app: &Compartilhado, widgets: &Tela, passo: f64) {
    let atual = app.borrow().zoom;
    definir_zoom(app, widgets, atual + passo);
}

/// Ajustar à largura: a página atual cabe inteira na
/// largura vista (sem rolagem horizontal), na grade de 5%
/// pra baixo pra não estourar por arredondamento.
pub(in super::super) fn ajustar_zoom_largura(app: &Compartilhado, widgets: &Tela) {
    let vista = widgets.rolagem.hadjustment().page_size();
    let largura_pagina = app.borrow().tamanho_pagina().0;
    if vista <= 0.0 || largura_pagina <= 0.0 || app.borrow().documento.is_none() {
        return;
    }
    let bruto = (vista - MARGEM_FOLHA * 2.0) / largura_pagina;
    let na_grade = (bruto * 20.0).floor() / 20.0;
    definir_zoom(app, widgets, na_grade.max(0.3));
    // Folha centrada e sem sobra horizontal: volta pro início.
    let hadj = widgets.rolagem.hadjustment();
    hadj.set_value(hadj.lower());
}

/// Zoom pelos botões/lupas/atalhos: ancora no centro da
/// vista — o ponto no meio da tela continua no meio, a
/// página não sai do lugar.
pub(in super::super) fn definir_zoom(app: &Compartilhado, widgets: &Tela, zoom: f64) -> f64 {
    let centro = (
        widgets.rolagem.hadjustment().page_size() / 2.0,
        widgets.rolagem.vadjustment().page_size() / 2.0,
    );
    definir_zoom_no_ponto(app, widgets, zoom, centro)
}

/// Limite lógico do zoom para a página atual.
pub(in super::super) fn limite_zoom((largura, altura): (f64, f64)) -> f64 {
    (6000.0 / largura.max(altura).max(1.0)).min(4.0).max(0.3)
}

/// Zoom ancorado num ponto da tela (centro nos botões,
/// cursor no Ctrl+roda): o ponto do documento sob a âncora
/// volta pra debaixo dela depois da alocação nova.
pub(in super::super) fn definir_zoom_no_ponto(
    app: &Compartilhado,
    widgets: &Tela,
    zoom: f64,
    ancora: (f64, f64),
) -> f64 {
    // Sem documento, atalho de zoom não age — igual aos
    // botões, que apagam na tela vazia.
    if app.borrow().documento.is_none() {
        return app.borrow().zoom;
    }
    // Ponto (página + pt) sob a âncora, no zoom antigo.
    let ancora_doc = {
        let a = app.borrow();
        if a.documento.is_none() {
            None
        } else {
            let (ox, oy) = origem_visual(app, widgets);
            let pagina = a.pagina_em_y(ancora.1 - oy);
            let (px, py) = a.origem_pagina(pagina);
            Some((
                pagina,
                (ancora.0 - ox - px) / a.zoom,
                (ancora.1 - oy - py) / a.zoom,
                a.largura_maxima(),
            ))
        }
    };
    let mut a = app.borrow_mut();
    let teto = limite_zoom(a.tamanho_pagina());
    // Grade de 5%: qualquer caminho cai em múltiplo de 5.
    let zoom = (zoom * 20.0).round() / 20.0;
    a.zoom = zoom.clamp(0.3, teto);
    let aplicado = a.zoom;
    drop(a);
    atualizar(app, widgets);
    if let Some((pagina, ponto_x, ponto_y, largura_max)) = ancora_doc {
        let (origem_x, origem_y) = app.borrow().origem_pagina(pagina);
        // Reancora JÁ, no mesmo turno: antes era no idle e o
        // quadro intermediário saía com a rolagem velha — a
        // folha pulava e voltava a cada clique da roda
        // (pisca-pisca). Upper novo é o tamanho do conteúdo
        // no zoom aplicado; a alocação confirma depois.
        let (conteudo_x, conteudo_y) = app.borrow().tamanho_conteudo();
        let hadj = widgets.rolagem.hadjustment();
        let vadj = widgets.rolagem.vadjustment();
        hadj.set_upper(conteudo_x.max(hadj.page_size()));
        vadj.set_upper(conteudo_y.max(vadj.page_size()));
        let centro_x = ((hadj.page_size() - conteudo_x) / 2.0).max(0.0);
        let _ = largura_max;
        hadj.set_value((centro_x + origem_x + ponto_x * aplicado - ancora.0).clamp(
            hadj.lower(),
            (hadj.upper() - hadj.page_size()).max(hadj.lower()),
        ));
        vadj.set_value((origem_y + ponto_y * aplicado - ancora.1).clamp(
            vadj.lower(),
            (vadj.upper() - vadj.page_size()).max(vadj.lower()),
        ));
    }
    // Na roda, pré-renderizar vizinhas a cada clique só
    // queimava CPU em zooms intermediários; quem chama no
    // fim do gesto é o debounce da roda.
    if !app.borrow().zoom_previa {
        pre_renderizar_vizinhas(app, widgets);
    }
    aplicado
}

#[cfg(test)]
pub(in super::super) fn rolagem_ancorada(
    cursor: f64,
    ponto_pt: f64,
    zoom: f64,
    centro: f64,
) -> f64 {
    centro + MARGEM_FOLHA + ponto_pt * zoom - cursor
}

mod editor_texto;
pub(in super::super) use editor_texto::{
    aplicar_espacamento_editor, aplicar_justificado_editor, aplicar_recuo_editor,
    aplicar_tamanho_absoluto, aplicar_trechos_editor, flush_editor, ler_trechos_editor,
    marcar_quebras_editor, modelo_do_buffer, tag_editor,
};

// ---------------------------------------------------------------------
// Atualização da tela
// ---------------------------------------------------------------------

/// Menu Página → Margens: mostra a lateral no cartão Layout
/// do Documento, sem seleção no caminho.
pub(in super::super) fn mostrar_margens(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    {
        // Mostrar a lateral grava primeiro; se não gravar,
        // mostra mesmo assim nesta sessão sem fingir que
        // a preferência ficou guardada.
        let mut nova = app.borrow().config.clone();
        nova.painel_oculto = false;
        if nova.salvar().is_ok() {
            app.borrow_mut().config = nova;
        } else {
            app.borrow_mut().config.painel_oculto = false;
        }
    }
    let textos = {
        let mut a = app.borrow_mut();
        if a.documento.is_none() {
            return;
        }
        a.selecionar_unico(Selecao::Nenhuma);
        a.textos()
    };
    widgets.barra.mostrar_layout(textos);
    atualizar(app, widgets);
}

/// Menu Ver → lateral esquerda/direita (mesma escolha das
/// Configurações, valendo na hora).
pub(in super::super) fn definir_lado_lateral(app: &Compartilhado, widgets: &Tela, esquerda: bool) {
    let mut nova = app.borrow().config.clone();
    nova.painel_esquerda = esquerda;
    match nova.salvar() {
        Ok(()) => app.borrow_mut().config = nova,
        Err(erro) => {
            let textos = app.borrow().textos();
            status(
                widgets,
                &preencher(textos.erro_salvar_config, &[("erro", &erro.to_string())]),
            );
            return;
        }
    }
    atualizar(app, widgets);
}

/// Menu Ver → Tema (mesma escolha das Configurações).
pub(in super::super) fn definir_tema(
    app: &Compartilhado,
    widgets: &Tela,
    tema: bigpdfeditor::config::Tema,
) {
    let mut nova = app.borrow().config.clone();
    nova.tema = tema;
    match nova.salvar() {
        Ok(()) => {
            app.borrow_mut().config = nova;
            icones::aplicar_tema(tema);
        }
        Err(erro) => {
            let textos = app.borrow().textos();
            status(
                widgets,
                &preencher(textos.erro_salvar_config, &[("erro", &erro.to_string())]),
            );
            return;
        }
    }
    atualizar(app, widgets);
}

#[cfg(test)]
mod testes_pagina_destino {
    use super::pagina_destino;

    #[test]
    fn pontas_nao_rolam() {
        assert_eq!(pagina_destino(0, -1, 5), None);
        assert_eq!(pagina_destino(4, 1, 5), None);
        assert_eq!(pagina_destino(0, 1, 5), Some(1));
        assert_eq!(pagina_destino(4, -1, 5), Some(3));
        assert_eq!(pagina_destino(0, 1, 0), None);
        assert_eq!(pagina_destino(0, 1, 1), None);
    }
}

#[cfg(test)]
mod testes_limite_zoom {
    use super::limite_zoom;

    #[test]
    fn limite_considera_maior_dimensao_e_piso() {
        assert_eq!(limite_zoom((600.0, 800.0)), 4.0);
        assert_eq!(limite_zoom((3000.0, 1000.0)), 2.0);
        assert_eq!(limite_zoom((1000.0, 3000.0)), 2.0);
        assert_eq!(limite_zoom((50000.0, 1000.0)), 0.3);
    }
}
