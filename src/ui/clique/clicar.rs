//! Parte de `clique.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

pub(in super::super) fn clicar_folha(
    app: &Compartilhado,
    widgets: &Tela,
    x_tela: f64,
    y_tela: f64,
    n_press: i32,
) {
    // Clique nunca cai no vazio por detecção pendente/falha da
    // thread: página ainda não detectada detecta agora, na
    // hora, antes de decidir o alvo.
    let pagina_clique = {
        let a = app.borrow();
        if a.documento.is_none() {
            return;
        }
        a.pagina_em_y(y_tela)
    };
    if !app.borrow().paginas_detectadas.contains(&pagina_clique) {
        super::super::janela::detectar_pagina_em(app, Some(widgets), pagina_clique, true);
    }
    // Fecha o texto no modelo antes de trocar de alvo
    // (debounce de 120 ms não pode escrever no bloco novo).
    flush_editor(app, widgets);
    // Texto ainda no editor (debounce de 120 ms): caixa
    // recém-digitada não pode parecer vazia ao clicar fora.
    let texto_editor = if app.borrow().editando_bloco {
        let buffer = widgets.texto.buffer();
        let (inicio, fim) = buffer.bounds();
        Some(buffer.text(&inicio, &fim, false).to_string())
    } else {
        None
    };
    let mut a = app.borrow_mut();
    if a.documento.is_none() {
        return;
    }
    // Cortando, clique na folha não cancela nem desseleciona:
    // sair do corte é Confirmar/Cancelar (ou Enter/Esc). Sem
    // isso, pegar a alça na borda caía fora da área e o corte
    // sumia da lateral.
    if a.cortando.is_some() {
        return;
    }
    let (pagina, x, y) = para_pdf(&a, x_tela, y_tela);
    // Modo inserir caixa armado: este clique cria a caixa
    // aqui, onde o mouse clicou — nada de centro.
    if a.inserindo_caixa_texto {
        drop(a);
        super::super::acoes::colocar_caixa_texto(app, widgets, pagina, x, y);
        return;
    }
    if a.inserindo_forma.is_some() {
        drop(a);
        super::super::acoes::colocar_forma(app, widgets, pagina, x, y);
        return;
    }
    a.pagina = pagina;
    // Alça da imagem selecionada (metade fora da área):
    // clicar nela mantém a seleção; arrastar redimensiona.
    if sobre_alca_selecionada(&a, pagina, x, y) {
        drop(a);
        atualizar(app, widgets);
        return;
    }
    // Alça de largura do bloco selecionado: clicar/arrastar
    // nela não desseleciona (metade fica fora da área).
    if let Selecao::Bloco(i) = a.selecao
        && let Some(bloco) = a.estado.blocos.get(i)
        && bloco.pagina == pagina
        && !bloco.apagado()
    {
        let deslocamentos = deslocamentos_blocos(&a);
        let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
        let altura = if bloco.foi_editado() {
            reflow::altura(&bloco.texto, reflow::largura_bloco(bloco), &bloco.formato)
        } else {
            bloco.area.altura
        };
        let alcance = 12.0 / a.zoom.max(0.1);
        let meio_y = bloco.area.y + bloco.deslocamento.1 + desloc + altura / 2.0;
        let perto = ((x - (bloco.area.x + bloco.deslocamento.0 - 2.0)).abs() < alcance
            || (x - (bloco.area.x + bloco.deslocamento.0 + reflow::largura_bloco(bloco) + 2.0))
                .abs()
                < alcance)
            && (y - meio_y).abs() < alcance + 6.0;
        if perto {
            drop(a);
            atualizar(app, widgets);
            return;
        }
    }
    remover_caixa_vazia_fora(&mut a, pagina, x, y, texto_editor.as_deref());
    a.retrato_pendente = false;
    let (pode_preencher, pode_modificar) = a
        .documento
        .as_ref()
        .map(|d| (d.pode_preencher, d.pode_modificar))
        .unwrap_or((false, false));
    // Tentou o que a permissão do PDF não deixa: aviso curto,
    // nada muda.
    macro_rules! sem_permissao {
        () => {{
            a.selecao = Selecao::Nenhuma;
            let aviso = a.textos().pdf_nao_permite_alteracao;
            drop(a);
            atualizar(app, widgets);
            status(widgets, aviso);
            return;
        }};
    }

    // Quem está embaixo do clique, por tipo. As áreas já contam
    // o deslocamento da prévia (parágrafo editado empurrando).
    let imagem_colocada = a
        .estado
        .imagens
        .iter()
        .enumerate()
        .rev()
        .find(|(_, imagem)| {
            imagem.pagina == pagina
                && !imagem.apagada
                && imagem
                    .area
                    .deslocado(0.0, deslocamento_em(&a, pagina, imagem.area.y))
                    .contem(x, y)
        })
        .map(|(i, _)| i);
    let caixinha = a
        .estado
        .caixinhas
        .iter()
        .enumerate()
        .find(|(_, caixa)| {
            let area = caixa
                .area
                .deslocado(0.0, deslocamento_em(&a, pagina, caixa.area.y));
            // Tolerância generosa: caixinha é alvo pequeno e
            // clicar no parêntese/colchete também marca.
            let expandida = Retangulo::new(
                area.x - 8.0,
                area.y - 8.0,
                area.largura + 16.0,
                area.altura + 16.0,
            );
            caixa.pagina == pagina && expandida.contem(x, y)
        })
        .map(|(i, _)| i);
    let campo = a
        .estado
        .campos
        .iter()
        .enumerate()
        .find(|(_, campo)| {
            campo.pagina == pagina
                && campo_contem(campo, deslocamento_em(&a, pagina, campo.area.y), x, y)
        })
        .map(|(i, _)| i);
    let paragrafo = bloco_no_ponto(&a, pagina, x, y);
    let imagem_original = a
        .imagens_originais
        .iter()
        .enumerate()
        .rev()
        .find(|(_, original)| {
            let area = original
                .area
                .deslocado(0.0, deslocamento_em(&a, pagina, original.area.y));
            original.pagina == pagina
                && !original_ja_mexida(&a, original)
                && area.contem(x, y)
                && !moldura_transparente(
                    original.cobertura_opaca,
                    area,
                    x,
                    y,
                    paragrafo.is_some() || campo.is_some() || caixinha.is_some(),
                )
                && !imagem_sob_texto(&a, original, paragrafo)
        })
        .map(|(i, _)| i);

    // Linha já mexida não rouba caixinha/campo/texto.
    let forma = forma_no_ponto(&a, pagina, x, y).filter(|&i| {
        a.estado
            .formas
            .get(i)
            .map(|f| f.original.is_none())
            .unwrap_or(false)
            || (caixinha.is_none() && campo.is_none() && paragrafo.is_none())
    });
    match alvo_clique(
        imagem_colocada,
        forma,
        caixinha,
        campo,
        imagem_original,
        paragrafo,
    ) {
        AlvoClique::ImagemColocada(i) => {
            a.editando_bloco = false;
            a.selecao = Selecao::Imagem(i);
            drop(a);
            atualizar(app, widgets);
        }
        AlvoClique::Forma(i) => {
            if !pode_modificar {
                sem_permissao!();
            }
            a.editando_bloco = false;
            a.selecao = Selecao::Forma(i);
            drop(a);
            atualizar(app, widgets);
        }
        AlvoClique::Caixinha(i) => {
            // Caixinha: X num clique e fica selecionada —
            // digitar número troca o X pelo número (atividade
            // de ordenar pede 1 a 6 dentro dos parênteses).
            if !pode_preencher {
                sem_permissao!();
            }
            if a.estado.caixinhas[i].texto.is_empty() {
                a.registrar();
                a.estado.caixinhas[i].marcada = !a.estado.caixinhas[i].marcada;
                // Marcar "()" apertado confirma o padrão:
                // fica aprendido pros próximos arquivos.
                if a.estado.caixinhas[i].marcada && a.estado.caixinhas[i].largura_vao > 0.0 {
                    let mut padroes = bigpdfeditor::memoria_padroes::MemoriaPadroes::carregar();
                    padroes.registrar(bigpdfeditor::memoria_padroes::Padrao::CaixinhaApertada);
                }
            }
            a.selecao = Selecao::Caixinha(i);
            drop(a);
            // Foco na folha pra digitar o número em seguida.
            widgets.area.grab_focus();
            atualizar(app, widgets);
        }
        AlvoClique::Campo(i) => {
            if !pode_preencher {
                sem_permissao!();
            }
            // 2x entra digitando; já digitando, clicar em
            // qualquer lugar do campo mantém e põe o cursor
            // onde clicou (não sai da edição).
            let ja_editando = a.selecao == Selecao::Campo(i) && a.editando_campo;
            a.editando_bloco = false;
            a.selecao = Selecao::Campo(i);
            a.editando_campo = n_press >= 2 || ja_editando;
            let editando = a.editando_campo;
            drop(a);
            atualizar(app, widgets);
            if editando {
                focar_selecao(app, widgets);
                cursor_no_clique(app, widgets, x_tela, y_tela);
            }
        }
        AlvoClique::ImagemOriginal(i) => {
            if !pode_modificar {
                sem_permissao!();
            }
            a.editando_bloco = false;
            a.selecao = Selecao::ImagemOriginal(i);
            drop(a);
            atualizar(app, widgets);
        }
        AlvoClique::Paragrafo(i) => {
            if !pode_modificar {
                sem_permissao!();
            }
            // Clicou 1 vez move/estica, clicou 2x edita
            // (definição do Elton). Preencher segue 1 clique.
            let ja_editando = a.selecao == Selecao::Bloco(i) && a.editando_bloco;
            a.selecao = Selecao::Bloco(i);
            a.editando_bloco = n_press >= 2 || ja_editando;
            a.editando_campo = false;
            let editando = a.editando_bloco;
            drop(a);
            atualizar(app, widgets);
            if editando {
                focar_selecao(app, widgets);
                cursor_no_clique(app, widgets, x_tela, y_tela);
            }
        }
        AlvoClique::Nada => {
            // Área em branco (folha, margem ou respiro entre
            // páginas): não cria campo, não abre editor nem
            // barra, não marca alterado. Só fecha a seleção,
            // como clicar fora.
            a.selecao = Selecao::Nenhuma;
            drop(a);
            atualizar(app, widgets);
        }
    }
}
