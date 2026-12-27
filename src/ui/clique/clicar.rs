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
    // Press dentro do retângulo de seleção: o arrasto já
    // nasceu MoverSelecao (drag-begin antes do pressed) e
    // o clique apagava o retângulo da tela mas o grupo
    // continuava movendo — seleção fantasma. Dentro dele,
    // clique simples mantém área e seleção; fora, limpa
    // como sempre. Clique duplo dentro segue pro alvo.
    if n_press == 1
        && let Some(sel) = &a.selecao_area
        && sel.pagina == pagina
        && sel.retangulo.contem(x, y)
        && !sel.vazia()
    {
        drop(a);
        atualizar(app, widgets);
        return;
    }
    // Alça da imagem selecionada (metade fora da área):
    // clicar nela mantém a seleção; arrastar redimensiona.
    if sobre_alca_selecionada(&a, pagina, x, y) {
        drop(a);
        atualizar(app, widgets);
        return;
    }
    // Alça de largura do bloco selecionado: clicar/arrastar
    // nela não desseleciona (metade fica fora da área).
    // Editando não há alça (hover/arrasto já sabiam): sem
    // isto, clicar perto da lateral no meio da altura não
    // punha o cursor no texto, só mantinha a seleção.
    if let Selecao::Bloco(i) = a.selecao
        && !a.editando_bloco
        && let Some(bloco) = a.estado.blocos.get(i)
        && bloco.pagina == pagina
        && !bloco.apagado()
    {
        let deslocamentos = deslocamentos_blocos(&a);
        let desloc = deslocamentos.get(&i).copied().unwrap_or(0.0);
        // Mesma área da moldura nos três estados.
        let area_bloco = reflow::area_bloco(bloco).deslocado(0.0, desloc);
        let alcance = 12.0 / a.zoom.max(0.1);
        let perto = super::alca_largura_bloco(area_bloco, x, y, alcance) != 0;
        // Só no clique simples: clique duplo perto da
        // lateral também abre a edição (a zona morta da
        // alça não pode engolir o gesto de editar).
        if perto && n_press == 1 {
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
            a.selecionar_unico(Selecao::Nenhuma);
            let aviso = a.textos().pdf_nao_permite_alteracao;
            drop(a);
            atualizar(app, widgets);
            status(widgets, aviso);
            return;
        }};
    }

    // Quem está embaixo do clique: resolver central, o
    // mesmo do hover/clique direito/arrasto.
    let alvos = resolver_alvos(&a, pagina, x, y);
    match alvos.alvo() {
        AlvoClique::ImagemColocada(i) => {
            a.selecionar_unico(Selecao::Imagem(i));
            drop(a);
            atualizar(app, widgets);
        }
        AlvoClique::Forma(i) => {
            if !pode_modificar {
                sem_permissao!();
            }
            a.selecionar_unico(Selecao::Forma(i));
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
            // Só o primeiro clique alterna: clique duplo
            // marcava e desmarcava na mesma tacada.
            if n_press == 1 {
                a.registrar();
                if a.estado.caixinhas[i].texto.is_empty() {
                    a.estado.caixinhas[i].marcada = !a.estado.caixinhas[i].marcada;
                } else {
                    // Clicar caixinha numerada desmarca:
                    // número sai (desmarcar X não funcionava
                    // com texto dentro).
                    a.estado.caixinhas[i].texto.clear();
                    a.estado.caixinhas[i].marcada = false;
                }
                // Marcar "()" apertado confirma o padrão:
                // fica aprendido pros próximos arquivos.
                if a.estado.caixinhas[i].marcada && a.estado.caixinhas[i].largura_vao > 0.0 {
                    let mut padroes = bigpdfeditor::memoria_padroes::MemoriaPadroes::carregar();
                    padroes.registrar(bigpdfeditor::memoria_padroes::Padrao::CaixinhaApertada);
                }
            }
            a.selecionar_unico(Selecao::Caixinha(i));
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
            a.selecionar_unico(Selecao::Campo(i));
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
            a.selecionar_unico(Selecao::ImagemOriginal(i));
            drop(a);
            atualizar(app, widgets);
        }
        AlvoClique::Paragrafo(i) => {
            if !pode_modificar {
                sem_permissao!();
            }
            // Clicou 1 vez move/estica, clicou 2x edita
            // (definição do Elton). Preencher segue 1 clique.
            // Se já está editando este bloco, clicar 2x mantém
            // a edição aberta (não fecha e reabre, que perderia
            // o cursor). Se já está selecionado mas não
            // editando, 2x abre a edição.
            let ja_editando = a.selecao == Selecao::Bloco(i) && a.editando_bloco;
            let ja_selecionado = a.selecao == Selecao::Bloco(i) && !a.editando_bloco;
            a.selecionar_unico(Selecao::Bloco(i));
            a.editando_bloco = n_press >= 2 || ja_editando || ja_selecionado;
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
            a.selecionar_unico(Selecao::Nenhuma);
            drop(a);
            atualizar(app, widgets);
        }
    }
}
