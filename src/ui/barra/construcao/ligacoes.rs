//! Parte de `construcao.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

/// Ligações dos widgets da barra (ignoram mudanças feitas por `mostrar`).
pub(super) fn ligar_sinais(barra: &Rc<Barra>, ao_agir: &Rc<dyn Fn(AcaoBarra)>) {
    // Campo em cm: digitar "5,5" ou "5.5" e Enter aplica
    // na hora (sem isso o spin descartava o texto e
    // parecia que cm não fazia nada).
    fn ligar_spin_cm<F: Fn(f64) + 'static>(spin: &gtk4::SpinButton, ao_mudar: F) {
        spin.connect_input(|spin| {
            let texto = spin.text().replace(',', ".");
            Some(texto.trim().parse::<f64>().map_err(|_| ()))
        });
        spin.connect_value_changed(move |spin| ao_mudar(spin.value()));
    }
    // Ligações (ignoram mudanças feitas por `mostrar`).
    for (i, cabecalho) in barra.cabecalhos.iter().enumerate() {
        let barra2 = barra.clone();
        let agir_aba = ao_agir.clone();
        cabecalho.connect_clicked(move |_| {
            if barra2.atualizando.get() || barra2.aba_atual.get() == i {
                return;
            }
            barra2.trazer_aba(i);
            if let Some(contexto) = barra2.contexto_atual.get() {
                let mut lembradas = barra2.abas_lembradas.get();
                lembradas[Barra::indice_contexto(contexto)] = i;
                barra2.abas_lembradas.set(lembradas);
            }
            agir_aba(AcaoBarra::AbaMudou);
        });
    }
    {
        let barra = barra.clone();
        let agir = ao_agir.clone();
        let fonte_widget = barra.fonte.clone();
        fonte_widget.connect_selected_notify(move |fonte| {
            if barra.atualizando.get() {
                return;
            }
            // 0 = fonte detectada do PDF (voltar é um
            // clique); depois as fontes reais do sistema,
            // escolhidas pelo nome.
            let indice = fonte.selected() as usize;
            let desloc = usize::from(barra.fonte_detectada.borrow().is_some());
            if desloc == 1 && indice == 0 {
                agir(AcaoBarra::Fonte(barra.familia_detectada.get(), None));
                return;
            }
            let escolhida = barra
                .fontes_sistema
                .borrow()
                .as_ref()
                .and_then(|lista| lista.get(indice - desloc).cloned());
            if let Some((nome, mono)) = escolhida {
                let familia = if mono {
                    Familia::Mono
                } else {
                    bigpdfeditor::fonte::inferir_estilo(&nome).0
                };
                agir(AcaoBarra::Fonte(familia, Some(nome)));
            }
        });
    }
    {
        let agir = ao_agir.clone();
        barra
            .menor
            .connect_clicked(move |_| agir(AcaoBarra::Tamanho(-1.0)));
        let agir = ao_agir.clone();
        barra
            .maior
            .connect_clicked(move |_| agir(AcaoBarra::Tamanho(1.0)));
    }
    {
        let agir = ao_agir.clone();
        let barra2 = barra.clone();
        barra.outra_cor.connect_rgba_notify(move |botao| {
            if barra2.atualizando.get() {
                return;
            }
            let rgba = botao.rgba();
            agir(AcaoBarra::Cor(Cor {
                r: rgba.red() as f64,
                g: rgba.green() as f64,
                b: rgba.blue() as f64,
            }));
        });
    }
    for (botao, acao) in [
        (barra.negrito.clone(), AcaoBarra::Negrito),
        (barra.italico.clone(), AcaoBarra::Italico),
        (barra.sublinhado.clone(), AcaoBarra::Sublinhado),
    ] {
        let barra = barra.clone();
        let agir = ao_agir.clone();
        botao.connect_toggled(move |_| {
            if !barra.atualizando.get() {
                agir(acao.clone());
            }
        });
    }
    for (i, botao) in barra.botoes_caixa.clone().iter().enumerate() {
        let agir = ao_agir.clone();
        botao.connect_clicked(move |_| agir(AcaoBarra::Caixa(i as u8)));
    }
    let valores = [
        Alinhamento::Esquerda,
        Alinhamento::Centro,
        Alinhamento::Direita,
        Alinhamento::Justificado,
    ];
    for (botao, valor) in barra.alinhamentos.clone().iter().zip(valores) {
        let barra = barra.clone();
        let agir = ao_agir.clone();
        botao.connect_toggled(move |botao| {
            if !barra.atualizando.get() && botao.is_active() {
                agir(AcaoBarra::Alinhamento(valor));
            }
        });
    }
    {
        let barra = barra.clone();
        let agir = ao_agir.clone();
        barra
            .espacamento
            .clone()
            .connect_selected_notify(move |drop| {
                if barra.atualizando.get() {
                    return;
                }
                let valor = ESPACAMENTOS
                    .get(drop.selected() as usize)
                    .copied()
                    .unwrap_or(1.0);
                agir(AcaoBarra::Espacamento(valor));
            });
    }
    {
        let barra = barra.clone();
        let agir = ao_agir.clone();
        barra.recuo.clone().connect_toggled(move |botao| {
            if !barra.atualizando.get() {
                agir(AcaoBarra::RecuoPrimeiraLinha(botao.is_active()));
            }
        });
    }
    {
        let barra = barra.clone();
        let agir = ao_agir.clone();
        barra
            .manter_proporcao
            .clone()
            .connect_toggled(move |botao| {
                if !barra.atualizando.get() {
                    agir(AcaoBarra::ManterProporcao(botao.is_active()));
                }
            });
    }
    for (spin, largura) in [
        (barra.largura_cm.clone(), true),
        (barra.altura_cm.clone(), false),
    ] {
        let barra = barra.clone();
        let agir = ao_agir.clone();
        ligar_spin_cm(&spin, move |valor| {
            if !barra.atualizando.get() {
                agir(AcaoBarra::TamanhoImagemCm(largura, valor));
            }
        });
    }
    for (i, escala) in barra.ajustes.iter().enumerate() {
        let barra2 = barra.clone();
        let agir = ao_agir.clone();
        escala.connect_value_changed(move |escala| {
            if !barra2.atualizando.get() {
                // Distância (pt) e direção (graus) vão
                // crus; o resto é porcentagem.
                let valor = match i {
                    5 | 6 => escala.value(),
                    _ => escala.value() / 100.0,
                };
                agir(AcaoBarra::AjusteImagem(i as u8, valor));
            }
        });
    }
    {
        let barra2 = barra.clone();
        let agir = ao_agir.clone();
        barra.preto_branco.clone().connect_toggled(move |botao| {
            if !barra2.atualizando.get() {
                agir(AcaoBarra::PretoBranco(botao.is_active()));
            }
        });
    }
    for (spin, x) in [
        (barra.pos_x_cm.clone(), true),
        (barra.pos_y_cm.clone(), false),
    ] {
        let barra2 = barra.clone();
        let agir = ao_agir.clone();
        ligar_spin_cm(&spin, move |valor| {
            if !barra2.atualizando.get() {
                agir(AcaoBarra::PosicaoImagemCm(x, valor));
            }
        });
    }
    for (botao, acao) in [
        (barra.aplicar_todos.clone(), AcaoBarra::AplicarEmTodos),
        (barra.botao_dado.clone(), AcaoBarra::DadoGuardado),
        (
            barra.botao_excluir_preenchimento.clone(),
            AcaoBarra::ExcluirPreenchimento,
        ),
        (barra.botao_apagar_campo.clone(), AcaoBarra::ApagarCampo),
        (
            barra.botao_marcar_caixinha.clone(),
            AcaoBarra::AlternarCaixinha,
        ),
        (barra.botao_apagar_bloco.clone(), AcaoBarra::ApagarBloco),
        (barra.botao_substituir.clone(), AcaoBarra::SubstituirImagem),
        (barra.botao_apagar.clone(), AcaoBarra::ApagarImagem),
        (barra.botao_girar_esq.clone(), AcaoBarra::GirarImagem(-90)),
        (barra.botao_girar_dir.clone(), AcaoBarra::GirarImagem(90)),
        (barra.botao_cortar.clone(), AcaoBarra::CortarImagem),
        (
            barra.botao_confirmar_corte.clone(),
            AcaoBarra::ConfirmarCorte,
        ),
        (barra.botao_cancelar_corte.clone(), AcaoBarra::CancelarCorte),
        (
            barra.botao_voltar_original.clone(),
            AcaoBarra::VoltarOriginal,
        ),
        (barra.botao_girar_pagina.clone(), AcaoBarra::GirarPagina),
        (barra.botao_apagar_pagina.clone(), AcaoBarra::ApagarPagina),
        (
            barra.botao_inserir_pagina.clone(),
            AcaoBarra::InserirPaginaBranco,
        ),
        (
            barra.botao_duplicar_pagina.clone(),
            AcaoBarra::DuplicarPagina,
        ),
    ] {
        let agir = ao_agir.clone();
        botao.connect_clicked(move |_| agir(acao.clone()));
    }
    for (botao, acao) in barra.botoes_selecao.iter().cloned().zip([
        AcaoBarra::CopiarSelecao,
        AcaoBarra::ApagarSelecao,
        AcaoBarra::LimparSelecao,
    ]) {
        let agir = ao_agir.clone();
        botao.connect_clicked(move |_| agir(acao.clone()));
    }
    for (i, botao) in barra.botoes_alinhar.iter().enumerate() {
        let agir = ao_agir.clone();
        botao.connect_clicked(move |_| agir(AcaoBarra::AlinharFolha(i as u8)));
    }
    for (i, spin) in barra.margens_cm.iter().enumerate() {
        let barra2 = barra.clone();
        let agir = ao_agir.clone();
        ligar_spin_cm(spin, move |valor| {
            if !barra2.atualizando.get() {
                agir(AcaoBarra::MargemCm(i as u8, valor));
            }
        });
    }
    {
        let agir = ao_agir.clone();
        barra
            .botao_apagar_forma
            .connect_clicked(move |_| agir(AcaoBarra::ApagarForma));
        let barra2 = barra.clone();
        let agir = ao_agir.clone();
        barra.espessura_forma.connect_value_changed(move |spin| {
            if !barra2.atualizando.get() {
                agir(AcaoBarra::EspessuraForma(spin.value()));
            }
        });
        let barra2 = barra.clone();
        let agir = ao_agir.clone();
        barra.preenchimento_ligado.connect_toggled(move |check| {
            if barra2.atualizando.get() {
                return;
            }
            let cor = if check.is_active() {
                let rgba = barra2.cor_preenchimento.rgba();
                Some(Cor {
                    r: rgba.red() as f64,
                    g: rgba.green() as f64,
                    b: rgba.blue() as f64,
                })
            } else {
                None
            };
            agir(AcaoBarra::PreenchimentoForma(cor));
        });
        let barra2 = barra.clone();
        let agir = ao_agir.clone();
        barra.cor_preenchimento.connect_rgba_notify(move |botao| {
            if barra2.atualizando.get() || !barra2.preenchimento_ligado.is_active() {
                return;
            }
            let rgba = botao.rgba();
            agir(AcaoBarra::PreenchimentoForma(Some(Cor {
                r: rgba.red() as f64,
                g: rgba.green() as f64,
                b: rgba.blue() as f64,
            })));
        });
    }
    for (i, botao) in barra.botoes_dados.iter().enumerate() {
        let agir = ao_agir.clone();
        botao.connect_clicked(move |_| agir(AcaoBarra::DadoNomeado(i)));
    }
}
