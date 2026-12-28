//! Parte de `barra.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::icones;
use super::*;
use bigpdfeditor::idioma::{Textos, preencher};
use bigpdfeditor::modelo::{Alinhamento, Cor, Familia, Formatacao, Retangulo};
use gtk4::prelude::*;
use std::rc::Rc;

impl Barra {
    pub fn retraduzir(&self, textos: &Textos) {
        self.rotulo_fonte.set_text(textos.fonte);
        self.fonte.set_tooltip_text(Some(textos.fonte));
        self.fonte
            .update_property(&[gtk4::accessible::Property::Label(textos.fonte)]);
        self.rotulo_tamanho.set_text(textos.tamanho_padrao_rotulo);
        self.tamanho
            .set_tooltip_text(Some(textos.tamanho_padrao_rotulo));
        self.rotulo_cor.set_text(textos.cor_padrao_rotulo);
        self.menor.set_tooltip_text(Some(textos.diminuir_fonte));
        self.maior.set_tooltip_text(Some(textos.aumentar_fonte));
        for (botao, nome) in self.cores.iter().zip([
            textos.preto,
            textos.azul_caneta,
            textos.vermelho,
            textos.verde,
        ]) {
            botao.set_tooltip_text(Some(nome));
            botao.update_property(&[gtk4::accessible::Property::Label(nome)]);
        }
        self.outra_cor.set_tooltip_text(Some(textos.outra_cor));
        self.outra_cor
            .update_property(&[gtk4::accessible::Property::Label(textos.outra_cor)]);
        for (botao, dica) in [
            (
                self.negrito.clone().upcast::<gtk4::Widget>(),
                textos.negrito,
            ),
            (self.italico.clone().upcast(), textos.italico),
            (self.sublinhado.clone().upcast(), textos.sublinhado),
            (self.menor.clone().upcast(), textos.diminuir_fonte),
            (self.maior.clone().upcast(), textos.aumentar_fonte),
        ] {
            botao.set_tooltip_text(Some(dica));
            botao.update_property(&[gtk4::accessible::Property::Label(dica)]);
        }
        for (botao, dica) in self.botoes_caixa.iter().zip([
            textos.caixa_maiusculas,
            textos.caixa_minusculas,
            textos.caixa_frase,
            textos.caixa_titulo,
        ]) {
            botao.set_tooltip_text(Some(dica));
            botao.update_property(&[gtk4::accessible::Property::Label(dica)]);
        }
        for (botao, dica) in self.alinhamentos.iter().zip([
            textos.alinhar_esquerda,
            textos.centralizar,
            textos.alinhar_direita,
            textos.justificar,
        ]) {
            botao.set_tooltip_text(Some(dica));
            botao.update_property(&[gtk4::accessible::Property::Label(dica)]);
        }
        // Campos numéricos e controles deslizantes nomeados
        // pelo rótulo vizinho, no idioma atual.
        for (controle, nome) in [
            (
                self.largura_cm.clone().upcast::<gtk4::Widget>(),
                textos.largura_cm,
            ),
            (self.altura_cm.clone().upcast(), textos.altura_cm),
            (self.pos_x_cm.clone().upcast(), textos.posicao_x_cm),
            (self.pos_y_cm.clone().upcast(), textos.posicao_y_cm),
            (
                self.espessura_forma.clone().upcast(),
                textos.espessura_borda,
            ),
            (
                self.cor_preenchimento.clone().upcast(),
                textos.preenchimento,
            ),
            (self.espacamento.clone().upcast(), textos.espacamento_linhas),
        ] {
            controle.update_property(&[gtk4::accessible::Property::Label(nome)]);
        }
        for (escala, nome) in self.ajustes.iter().zip([
            textos.brilho,
            textos.contraste,
            textos.saturacao,
            textos.transparencia,
            textos.sombra,
            textos.sombra_distancia,
            textos.sombra_direcao,
            textos.sombra_suavidade,
        ]) {
            escala.update_property(&[gtk4::accessible::Property::Label(nome)]);
        }
        for (spin, nome) in self.margens_cm.iter().zip([
            textos.margem_superior_cm,
            textos.margem_inferior_cm,
            textos.margem_esquerda_cm,
            textos.margem_direita_cm,
        ]) {
            spin.update_property(&[gtk4::accessible::Property::Label(nome)]);
        }
        self.aplicar_todos.set_label(textos.aplicar_todos);
        self.aplicar_todos
            .set_tooltip_text(Some(textos.aplicar_todos_dica));
        self.rotulo_dados.set_text(textos.dados_guardados);
        rotulo_botao(
            &self.botao_excluir_preenchimento,
            textos.excluir_preenchimento,
        );
        rotulo_botao(&self.botao_apagar_campo, textos.apagar_campo);
        rotulo_botao(&self.botao_marcar_caixinha, textos.marcar_caixinha);
        rotulo_botao(&self.botao_apagar_bloco, textos.apagar_bloco);
        self.rotulo_espacamento.set_text(textos.espacamento_linhas);
        self.espacamento
            .set_tooltip_text(Some(textos.espacamento_linhas));
        self.recuo.set_label(Some(textos.recuo_primeira_linha));
        rotulo_botao(&self.botao_substituir, textos.substituir_imagem);
        rotulo_botao(&self.botao_apagar, textos.apagar_imagem);
        rotulo_botao(&self.botao_girar_esq, textos.girar_esquerda);
        rotulo_botao(&self.botao_girar_dir, textos.girar_direita);
        self.rotulo_alinhar_folha.set_text(textos.alinhar_na_folha);
        for (botao, rotulo) in self.botoes_alinhar.iter().zip([
            textos.centro_horizontal,
            textos.centro_vertical,
            textos.margem_esquerda,
            textos.margem_direita,
            textos.topo_folha,
            textos.base_folha,
        ]) {
            rotulo_botao(botao, rotulo);
        }
        self.rotulo_layout.set_text(textos.layout_pagina);
        for (rotulo, texto) in self.rotulos_margens.iter().zip([
            textos.margem_superior_cm,
            textos.margem_inferior_cm,
            textos.margem_esquerda_cm,
            textos.margem_direita_cm,
        ]) {
            rotulo.set_text(texto);
        }
        self.rotulo_largura_cm.set_text(textos.largura_cm);
        self.rotulo_altura_cm.set_text(textos.altura_cm);
        self.manter_proporcao
            .set_label(Some(textos.manter_proporcao));
        rotulo_botao(&self.botao_cortar, textos.cortar_imagem);
        rotulo_botao(&self.botao_confirmar_corte, textos.confirmar_corte);
        rotulo_botao(&self.botao_cancelar_corte, textos.cancelar_corte);
        for (rotulo, texto) in self.rotulos_ajustes.iter().zip([
            textos.brilho,
            textos.contraste,
            textos.saturacao,
            textos.transparencia,
            textos.sombra,
            textos.sombra_distancia,
            textos.sombra_direcao,
            textos.sombra_suavidade,
        ]) {
            rotulo.set_text(texto);
        }
        self.preto_branco.set_label(Some(textos.preto_branco));
        rotulo_botao(&self.botao_voltar_original, textos.voltar_original);
        self.rotulo_propriedades.set_text(textos.propriedades);
        self.rotulo_pos_x.set_text(textos.posicao_x_cm);
        self.rotulo_pos_y.set_text(textos.posicao_y_cm);
        rotulo_botao(&self.botao_girar_pagina, textos.girar_pagina);
        rotulo_botao(&self.botao_apagar_pagina, textos.apagar_pagina);
        rotulo_botao(&self.botao_inserir_pagina, textos.inserir_pagina_branco);
        rotulo_botao(&self.botao_duplicar_pagina, textos.duplicar_pagina);
        self.rotulo_preenchimento.set_text(textos.preenchimento);
        self.preenchimento_ligado
            .set_label(Some(textos.preenchimento));
        self.cor_preenchimento
            .set_tooltip_text(Some(textos.preenchimento));
        self.rotulo_espessura.set_text(textos.espessura_borda);
        rotulo_botao(&self.botao_apagar_forma, textos.apagar_forma);
        for (botao, rotulo) in self.botoes_selecao.iter().zip([
            textos.copiar,
            textos.apagar_selecionados,
            textos.limpar_selecao,
        ]) {
            rotulo_botao(botao, rotulo);
        }
        if let Some(contexto) = self.contexto_atual.get() {
            self.montar_abas(textos, contexto);
        }
    }

    pub(super) fn indice_contexto(contexto: ContextoPainel) -> usize {
        match contexto {
            ContextoPainel::Campo => 0,
            ContextoPainel::Caixinha => 5,
            ContextoPainel::Paragrafo => 1,
            ContextoPainel::Imagem => 2,
            ContextoPainel::Forma => 3,
            ContextoPainel::Nada => 4,
            ContextoPainel::Preencher => 6,
        }
    }

    /// Abas de grupo do contexto: só ícone Tabler óbvio,
    /// nome traduzido no tooltip (decisão de produto).
    pub(super) fn montar_abas(&self, textos: &Textos, contexto: ContextoPainel) {
        let abas: Vec<(&str, &str, Vec<&gtk4::Box>)> = match contexto {
            ContextoPainel::Campo => vec![
                (textos.fonte, "typography", vec![&self.grupo_fonte]),
                (textos.cor_padrao_rotulo, "palette", vec![&self.grupo_cor]),
                (textos.dados_guardados, "user", vec![&self.grupo_dados]),
            ],
            ContextoPainel::Caixinha => {
                vec![(textos.dados_guardados, "user", vec![&self.grupo_dados])]
            }
            ContextoPainel::Paragrafo => vec![
                (textos.fonte, "typography", vec![&self.grupo_fonte]),
                (textos.cor_padrao_rotulo, "palette", vec![&self.grupo_cor]),
                (
                    textos.grupo_paragrafo,
                    "align-left",
                    vec![&self.grupo_paragrafo],
                ),
                (
                    textos.grupo_posicao,
                    "arrows-move",
                    vec![&self.grupo_posicao],
                ),
            ],
            ContextoPainel::Imagem => vec![
                (
                    textos.grupo_geometria,
                    "ruler",
                    vec![&self.grupo_geometria, &self.grupo_posicao],
                ),
                (
                    textos.cor_padrao_rotulo,
                    "palette",
                    vec![&self.grupo_cor_imagem],
                ),
                (textos.grupo_efeitos, "sparkles", vec![&self.grupo_efeitos]),
                (textos.grupo_corte, "crop", vec![&self.grupo_corte]),
                // Propriedades por último, depois de Recortar.
                (
                    textos.propriedades,
                    "info-circle",
                    vec![&self.grupo_propriedades],
                ),
            ],
            ContextoPainel::Forma => vec![
                (textos.forma, "square", vec![&self.grupo_forma]),
                (textos.cor_borda, "palette", vec![&self.grupo_cor]),
            ],
            ContextoPainel::Nada => vec![
                (textos.grupo_pagina, "file-text", vec![&self.grupo_pagina]),
                (textos.layout_pagina, "layout", vec![&self.grupo_layout]),
            ],
            ContextoPainel::Preencher => {
                vec![(textos.dados_guardados, "user", vec![&self.grupo_dados])]
            }
        };
        self.atualizando.set(true);
        while let Some(filho) = self.faixa_abas.first_child() {
            self.faixa_abas.remove(&filho);
        }
        while let Some(filho) = self.area_aba.first_child() {
            self.area_aba.remove(&filho);
        }
        // Limpa todos antes de remontar: grupo compartilhado
        // (Posição, em parágrafo e imagem) muda de conteúdo
        // entre contextos e não pode entrar com pai antigo.
        for conteudo in &self.conteudos_aba {
            while let Some(filho) = conteudo.first_child() {
                conteudo.remove(&filho);
            }
        }
        let total = abas.len();
        for (i, (nome, icone, grupos)) in abas.iter().enumerate() {
            let conteudo = &self.conteudos_aba[i];
            for grupo in grupos {
                conteudo.append(*grupo);
            }
            let cabecalho = &self.cabecalhos[i];
            cabecalho.set_child(Some(&icones::imagem(icone, 20)));
            cabecalho.set_tooltip_text(Some(nome));
            // Aba só com ícone: nome vai no acessível, não
            // só no tooltip (leitor de tela não vê tooltip).
            cabecalho.update_property(&[gtk4::accessible::Property::Label(nome)]);
            self.conteudos_aba[i].update_property(&[gtk4::accessible::Property::Label(nome)]);
            self.faixa_abas.append(cabecalho);
            self.area_aba.append(conteudo);
        }
        let lembrada =
            self.abas_lembradas.get()[Self::indice_contexto(contexto)].min(total.saturating_sub(1));
        self.trazer_aba(lembrada);
        self.atualizando.set(false);
    }

    /// Aba ativa destacada na faixa do topo; só o conteúdo
    /// dela aparece embaixo.
    pub(super) fn trazer_aba(&self, frente: usize) {
        self.aba_atual.set(frente);
        for (i, cabecalho) in self.cabecalhos.iter().enumerate() {
            if cabecalho.parent().is_none() {
                continue;
            }
            if i == frente {
                cabecalho.add_css_class("aba-ativa");
            } else {
                cabecalho.remove_css_class("aba-ativa");
            }
            cabecalho.update_state(&[gtk4::accessible::State::Selected(Some(i == frente))]);
            self.conteudos_aba[i].set_visible(i == frente);
        }
    }

    /// Grupo Layout aberto (Documento, segunda aba): as linhas
    /// de margem aparecem na folha só aqui.
    /// Menu Página → Margens: lateral no contexto Documento,
    /// aba Layout ativa (margens em cm moram ali).
    pub fn mostrar_layout(&self, textos: &Textos) {
        let mut lembradas = self.abas_lembradas.get();
        lembradas[Self::indice_contexto(ContextoPainel::Nada)] = 1;
        self.abas_lembradas.set(lembradas);
        self.contexto_atual.set(Some(ContextoPainel::Nada));
        self.montar_abas(textos, ContextoPainel::Nada);
        self.trazer_aba(1);
    }

    /// Clique direito → Propriedades da imagem: lateral no
    /// contexto Imagem, aba Propriedades ativa.
    pub fn mostrar_propriedades(&self, textos: &Textos) {
        let mut lembradas = self.abas_lembradas.get();
        lembradas[Self::indice_contexto(ContextoPainel::Imagem)] = 4;
        self.abas_lembradas.set(lembradas);
        self.contexto_atual.set(Some(ContextoPainel::Imagem));
        self.montar_abas(textos, ContextoPainel::Imagem);
        self.trazer_aba(4);
    }

    /// Entrou no modo corte (botão da aba ou clique
    /// direito): lateral na aba Recortar, dimensões na cara.
    pub fn mostrar_corte(&self, textos: &Textos) {
        let mut lembradas = self.abas_lembradas.get();
        lembradas[Self::indice_contexto(ContextoPainel::Imagem)] = 3;
        self.abas_lembradas.set(lembradas);
        self.contexto_atual.set(Some(ContextoPainel::Imagem));
        self.montar_abas(textos, ContextoPainel::Imagem);
        self.trazer_aba(3);
    }

    pub fn layout_ativo(&self) -> bool {
        self.contexto_atual.get() == Some(ContextoPainel::Nada) && self.aba_atual.get() == 1
    }

    /// Fontes reais do sistema via Pango (fontconfig por
    /// baixo), lidas uma vez só e guardadas: listar de novo a
    /// cada clique travaria a lateral em máquina com muita
    /// fonte. Devolve a lista e se acabou de carregar.
    fn fontes_do_sistema(&self) -> (super::FontesSistema, bool) {
        if let Some(lista) = self.fontes_sistema.borrow().as_ref() {
            return (lista.clone(), false);
        }
        let contexto = self.fonte.create_pango_context();
        let mut lista: Vec<(String, bool)> = contexto
            .list_families()
            .iter()
            .map(|familia| (familia.name().to_string(), familia.is_monospace()))
            .filter(|(nome, _)| !nome.trim().is_empty())
            .collect();
        lista.sort_by_key(|a| a.0.to_lowercase());
        lista.dedup_by(|a, b| bigpdfeditor::fonte_tela::mesma_familia(&a.0, &b.0));
        let lista = Rc::new(lista);
        *self.fontes_sistema.borrow_mut() = Some(lista.clone());
        (lista, true)
    }

    /// Modelo do seletor: detectada do PDF no topo, marcada
    /// com ★, depois as fontes reais do sistema em ordem.
    fn montar_modelo_fonte(&self, lista: &[(String, bool)]) {
        let mut nomes: Vec<String> = Vec::with_capacity(lista.len() + 1);
        if let Some(nome) = self.fonte_detectada.borrow().as_ref() {
            nomes.push(format!("★ {nome}"));
        }
        nomes.extend(lista.iter().map(|(nome, _)| nome.clone()));
        let referencias: Vec<&str> = nomes.iter().map(|n| n.as_str()).collect();
        self.atualizando.set(true);
        self.fonte
            .set_model(Some(&gtk4::StringList::new(&referencias)));
        self.atualizando.set(false);
    }

    /// Mostra a seção do que está selecionado, com a formatação
    /// real, sem disparar ações. Preencher não mostra ferramenta
    /// de parágrafo e vice-versa.
    pub fn mostrar(
        &self,
        textos: &Textos,
        formato: &Formatacao,
        contexto: ContextoPainel,
        dado_guardado: Option<&str>,
        extras: &PainelExtras,
    ) {
        self.titulo.set_text(match contexto {
            ContextoPainel::Campo | ContextoPainel::Caixinha | ContextoPainel::Preencher => {
                textos.preencher
            }
            ContextoPainel::Paragrafo => textos.editar_texto,
            ContextoPainel::Imagem => textos.imagem,
            ContextoPainel::Forma => textos.forma,
            ContextoPainel::Nada => textos.documento,
        });
        let formato_visivel = matches!(contexto, ContextoPainel::Campo | ContextoPainel::Paragrafo);
        // Contexto trocou: remonta as abas de grupo daquele
        // contexto, voltando pra aba lembrada dele. Mesmo
        // contexto: não mexe (trocar de aba não perde edição).
        if self.contexto_atual.get() != Some(contexto) {
            self.contexto_atual.set(Some(contexto));
            self.montar_abas(textos, contexto);
        }
        // Itálico/sublinhado/alinhamento valem pros dois; campo
        // não tem justificado (linha única).
        self.italico.set_visible(formato_visivel);
        self.sublinhado.set_visible(formato_visivel);
        for botao in &self.botoes_caixa {
            botao.set_visible(formato_visivel);
        }
        for (i, botao) in self.alinhamentos.iter().enumerate() {
            botao.set_visible(formato_visivel && (contexto == ContextoPainel::Paragrafo || i < 3));
        }
        self.aplicar_todos
            .set_visible(contexto == ContextoPainel::Campo);
        // Nome da fonte do documento no painel, nunca o da
        // substituta que desenha na tela (decisão de produto, 2026-12-26:
        // "isso não pode"). Parágrafo: a original do PDF.
        // Campo: a herdada do documento mora em `nome_fonte`
        // até ele escolher outra pelo painel — escolhida é
        // fonte do sistema e está na lista; herdada fora da
        // lista (Helvetica não embutida) é a do documento e
        // entra no topo do seletor. Sem isso a seleção caía
        // na primeira fonte do sistema e o painel mostrava
        // um `C059` qualquer no lugar da Helvetica.
        if let Some(familia) = extras.fonte_familia {
            self.familia_detectada.set(familia);
        }
        let lista_sistema = if formato_visivel {
            Some(self.fontes_do_sistema())
        } else {
            None
        };
        let nomes_sistema: Vec<String> = lista_sistema
            .as_ref()
            .map(|(lista, _)| lista.iter().map(|(nome, _)| nome.clone()).collect())
            .unwrap_or_default();
        let nome_documento = match contexto {
            ContextoPainel::Paragrafo => extras
                .fonte_original
                .clone()
                .filter(|nome| nome != textos.fonte_sem_nome),
            ContextoPainel::Campo => formato.nome_fonte.clone().filter(|nome| {
                !nomes_sistema
                    .iter()
                    .any(|n| bigpdfeditor::fonte_tela::mesma_familia(n, nome))
            }),
            _ => None,
        };
        // Rótulo da original: parágrafo sempre (inclusive
        // "sem nome no documento"); campo, quando a herdada
        // é a do documento fora da lista do sistema.
        let rotulo_original = match contexto {
            ContextoPainel::Paragrafo => extras.fonte_original.clone(),
            ContextoPainel::Campo => nome_documento.clone(),
            _ => None,
        };
        let documento_vale = match contexto {
            ContextoPainel::Campo => true,
            _ => formato.familia == self.familia_detectada.get(),
        };
        let selecao_fonte = bigpdfeditor::fonte_tela::selecao_fonte_painel(
            nome_documento.as_deref(),
            documento_vale,
            formato.nome_fonte.as_deref(),
            formato.familia.nome_tela(),
            &nomes_sistema,
        );
        let nome_detectada = selecao_fonte.detectada.clone();
        let indice_fonte = selecao_fonte.indice;
        let detectada_mudou = *self.fonte_detectada.borrow() != nome_detectada;
        if detectada_mudou {
            *self.fonte_detectada.borrow_mut() = nome_detectada.clone();
        }
        if let Some((lista, recem_carregada)) = &lista_sistema
            && (detectada_mudou || *recem_carregada)
        {
            self.montar_modelo_fonte(lista);
        }
        match &rotulo_original {
            Some(nome) => {
                let nome = if nome == textos.fonte_sem_nome {
                    nome.clone()
                } else {
                    bigpdfeditor::fonte_tela::nome_exibicao(nome)
                };
                let nome = if nome.is_empty() {
                    textos.fonte_sem_nome.to_string()
                } else {
                    nome
                };
                self.rotulo_fonte_original
                    .set_text(&preencher(textos.fonte_original, &[("nome", &nome)]));
                self.rotulo_fonte_original.set_tooltip_text(Some(&nome));
                self.rotulo_fonte_original.set_visible(true);
            }
            None => self.rotulo_fonte_original.set_visible(false),
        }
        // Tooltip do seletor: o nome que está valendo —
        // documento, escolhida ou genérica, nunca substituta.
        let nome_valendo = if indice_fonte == 0 {
            nome_detectada.clone()
        } else {
            nomes_sistema
                .get(indice_fonte - usize::from(nome_detectada.is_some()))
                .cloned()
        };
        self.fonte.set_tooltip_text(nome_valendo.as_deref());
        match dado_guardado {
            Some(rotulo) => {
                self.botao_dado.set_label(rotulo);
                self.botao_dado.set_visible(true);
            }
            None => self.botao_dado.set_visible(false),
        }
        // Dado guardado só age com campo aceso: sem campo,
        // botão apagado em vez de aceso morto.
        let dado_ativo = extras.eh_campo && extras.pode_preencher;
        self.botao_dado.set_sensitive(dado_ativo);
        for botao in &self.botoes_dados {
            botao.set_sensitive(dado_ativo);
        }
        self.botao_excluir_preenchimento
            .set_sensitive(extras.pode_preencher);
        // Dados guardados nomeados: só os preenchidos viram botão.
        self.rotulo_dados.set_visible(!extras.dados.is_empty());
        for (i, botao) in self.botoes_dados.iter().enumerate() {
            match extras.dados.iter().find(|(indice, _, _)| *indice == i) {
                Some((_, rotulo, valor)) => {
                    rotulo_botao(botao, &format!("{rotulo}: {valor}"));
                    botao.set_tooltip_text(Some(valor));
                    botao.set_visible(true);
                }
                None => botao.set_visible(false),
            }
        }
        self.botao_excluir_preenchimento
            .set_visible(extras.campo_tem_texto);
        self.botao_marcar_caixinha
            .set_visible(extras.caixinha_vazia);
        self.botao_marcar_caixinha
            .set_sensitive(extras.pode_preencher);
        // Caixa inserida apaga como caixa, igual ao clique
        // direito; bloco do documento, como bloco.
        rotulo_botao(
            &self.botao_apagar_bloco,
            if extras.bloco_inserido {
                textos.apagar_caixa_texto
            } else {
                textos.apagar_bloco
            },
        );
        // Excluir campo aparece com campo selecionado, mesmo
        // vazio; excluir estrutura pede pode_modificar.
        self.botao_apagar_campo.set_visible(extras.eh_campo);
        self.botao_apagar_campo.set_sensitive(extras.pode_modificar);

        self.atualizando.set(true);
        self.outra_cor.set_rgba(&gtk4::gdk::RGBA::new(
            formato.cor.r as f32,
            formato.cor.g as f32,
            formato.cor.b as f32,
            1.0,
        ));
        // Seleção já decidida acima pela regra pura
        // (`selecao_fonte_painel`): documento fora da lista
        // nasce no topo ★, escolhida nasce na lista, e
        // nenhuma substituta aparece como se fosse a fonte.
        // Só a seleção muda: `nome_fonte` continua como está
        // e a original do PDF segue mandando na tela/cópia.
        if !self.fonte.has_focus() {
            self.fonte.set_selected(indice_fonte as u32);
        }
        // Valor real do parágrafo, inclusive quebrado (10,5):
        // arredondar aqui fazia parecer que o clique mudou.
        let tamanho = formato.tamanho;
        self.tamanho.set_text(&if (tamanho.fract()).abs() < 0.01 {
            format!("{}", tamanho.round() as i64)
        } else {
            format!("{tamanho:.1}").replace('.', ",")
        });
        self.negrito.set_active(formato.negrito);
        self.italico.set_active(formato.italico);
        self.sublinhado.set_active(formato.sublinhado);
        // Opção de caixa vem selecionada conforme o bloco/
        // trecho (relato: “e a opção de caixa vir
        // selecionado”); mista sem padrão não acende nenhuma.
        for (i, botao) in self.botoes_caixa.iter().enumerate() {
            botao.set_active(extras.caixa_atual == Some(i as u8));
        }
        let ativo = match formato.alinhamento {
            Alinhamento::Esquerda => 0,
            Alinhamento::Centro => 1,
            Alinhamento::Direita => 2,
            Alinhamento::Justificado => 3,
        };
        for (i, botao) in self.alinhamentos.iter().enumerate() {
            botao.set_active(i == ativo);
        }
        let esp = ESPACAMENTOS
            .iter()
            .position(|v| (v - formato.espacamento_linhas).abs() < 0.01)
            .unwrap_or(0);
        if !self.espacamento.has_focus() {
            self.espacamento.set_selected(esp as u32);
        }
        self.recuo.set_active(formato.recuo_primeira_linha > 0.5);
        if let Some(area) = extras.imagem_area {
            // Spin focado é digitação em andamento: atualizar
            // não sobrescreve o que ainda não foi confirmado.
            for (spin, valor) in [
                (&self.largura_cm, area.largura * 2.54 / 72.0),
                (&self.altura_cm, area.altura * 2.54 / 72.0),
                (&self.pos_x_cm, area.x * 2.54 / 72.0),
                (&self.pos_y_cm, area.y * 2.54 / 72.0),
            ] {
                if !spin.has_focus() {
                    spin.set_value(valor);
                }
            }
        }
        if let Some((
            brilho,
            contraste,
            saturacao,
            pb,
            transp,
            sombra,
            s_dist,
            s_dir,
            s_suav,
            px,
            py,
            rotacao,
            cortando,
        )) = extras.imagem_ajustes
        {
            let valores = [
                brilho * 100.0,
                contraste * 100.0,
                saturacao * 100.0,
                transp * 100.0,
                sombra * 100.0,
                s_dist,
                s_dir,
                s_suav * 100.0,
            ];
            for (escala, valor) in self.ajustes.iter().zip(valores) {
                // Arrastando, quem manda é o dedo: set_value no
                // meio do arrasto brigava com o GtkScale e o
                // slider pulava de volta.
                if !escala.has_focus() {
                    escala.set_value(valor);
                }
            }
            self.preto_branco.set_active(pb);
            self.botao_cortar.set_visible(!cortando);
            self.botao_confirmar_corte.set_visible(cortando);
            self.botao_cancelar_corte.set_visible(cortando);
            // Propriedades de verdade: px (quando há pixel
            // nosso), rotação, tamanho e posição em cm — os
            // editáveis moram em Geometria/Posição, aqui é o
            // resumo que o clique abre. Imagem original sem
            // px conhecido não mostra "0 × 0".
            let cm = |pt: f64| format!("{:.1}", pt * 2.54 / 72.0).replace('.', ",");
            let mut linhas = Vec::new();
            if px > 0 && py > 0 {
                linhas.push(preencher(
                    textos.dimensoes_px,
                    &[("largura", &px.to_string()), ("altura", &py.to_string())],
                ));
            }
            linhas.push(preencher(
                textos.rotacao_graus,
                &[("graus", &rotacao.to_string())],
            ));
            if let Some(area) = extras.imagem_area {
                linhas.push(format!(
                    "{}: {} cm\n{}: {} cm\n{}: {} cm\n{}: {} cm",
                    textos.largura_cm,
                    cm(area.largura),
                    textos.altura_cm,
                    cm(area.altura),
                    textos.posicao_x_cm,
                    cm(area.x),
                    textos.posicao_y_cm,
                    cm(area.y),
                ));
            }
            self.propriedades.set_text(&linhas.join("\n"));
            // Aba Recortar: dimensões novas ao vivo enquanto
            // arrasta a borda (cm da folha + px proporcionais);
            // fora do corte, as dimensões atuais da imagem.
            let area_corte = extras.corte_area.or(extras.imagem_area);
            if let Some(area) = area_corte {
                let mut texto = format!(
                    "{}: {} cm\n{}: {} cm",
                    textos.largura_cm,
                    cm(area.largura),
                    textos.altura_cm,
                    cm(area.altura),
                );
                if px > 0
                    && py > 0
                    && let Some(img) = extras.imagem_area
                    && img.largura > 0.0
                    && img.altura > 0.0
                {
                    let novo_px = (px as f64 * area.largura / img.largura).round() as u32;
                    let novo_py = (py as f64 * area.altura / img.altura).round() as u32;
                    texto.push('\n');
                    texto.push_str(&preencher(
                        textos.dimensoes_px,
                        &[
                            ("largura", &novo_px.to_string()),
                            ("altura", &novo_py.to_string()),
                        ],
                    ));
                }
                self.dimensoes_corte.set_text(&texto);
            }
        }
        self.rotulo_cor
            .set_text(if contexto == ContextoPainel::Forma {
                textos.cor_borda
            } else {
                textos.cor_padrao_rotulo
            });
        if let Some((espessura, preenchimento)) = extras.forma {
            if !self.espessura_forma.has_focus() {
                self.espessura_forma.set_value(espessura);
            }
            self.preenchimento_ligado
                .set_active(preenchimento.is_some());
            if let Some(cor) = preenchimento {
                self.cor_preenchimento.set_rgba(&gtk4::gdk::RGBA::new(
                    cor.r as f32,
                    cor.g as f32,
                    cor.b as f32,
                    1.0,
                ));
            }
        }
        for botao in &self.botoes_selecao {
            botao.set_visible(extras.selecao_area);
        }
        for (spin, pt) in self.margens_cm.iter().zip([
            extras.margens.0,
            extras.margens.1,
            extras.margens.2,
            extras.margens.3,
        ]) {
            if !spin.has_focus() {
                spin.set_value(pt * 2.54 / 72.0);
            }
        }
        self.atualizando.set(false);
        // Permissão do PDF apaga a lateral igual ao menu:
        // campo/caixinha é preencher; parágrafo, imagem,
        // forma e página/layout é modificar. Propriedades
        // da imagem é leitura e continua acesa. Grupo
        // compartilhado (fonte/cor) segue o contexto atual.
        let formato_permitido = match contexto {
            ContextoPainel::Campo | ContextoPainel::Caixinha => extras.pode_preencher,
            _ => extras.pode_modificar,
        };
        self.grupo_fonte.set_sensitive(formato_permitido);
        self.grupo_cor.set_sensitive(formato_permitido);
        self.grupo_dados.set_sensitive(extras.pode_preencher);
        self.grupo_paragrafo.set_sensitive(extras.pode_modificar);
        // Geometria mistura permissões: girar/tamanho/posição
        // é modificar, mas substituir/apagar imagem colocada
        // é camada de preencher — apagar o grupo inteiro com
        // só-preencher travava a assinatura sem motivo.
        self.grupo_geometria
            .set_sensitive(extras.pode_modificar || extras.pode_preencher);
        for controle in [
            self.botao_girar_esq.clone().upcast::<gtk4::Widget>(),
            self.botao_girar_dir.clone().upcast(),
            self.largura_cm.clone().upcast(),
            self.altura_cm.clone().upcast(),
            self.manter_proporcao.clone().upcast(),
            self.pos_x_cm.clone().upcast(),
            self.pos_y_cm.clone().upcast(),
        ] {
            controle.set_sensitive(extras.pode_modificar);
        }
        let camada_imagem = if extras.imagem_do_documento {
            extras.pode_modificar
        } else {
            extras.pode_preencher
        };
        self.botao_substituir.set_sensitive(camada_imagem);
        self.botao_apagar.set_sensitive(camada_imagem);
        self.grupo_cor_imagem.set_sensitive(extras.pode_modificar);
        self.grupo_efeitos.set_sensitive(extras.pode_modificar);
        self.grupo_corte.set_sensitive(extras.pode_modificar);
        self.grupo_posicao.set_sensitive(extras.pode_modificar);
        self.grupo_forma.set_sensitive(extras.pode_modificar);
        self.grupo_pagina.set_sensitive(extras.pode_modificar);
        self.grupo_layout.set_sensitive(extras.pode_modificar);
        self.grupo_propriedades.set_sensitive(true);
        // Seleção de área: copiar/limpar sempre; apagar
        // segue a permissão (qualquer uma das duas).
        if extras.selecao_area && self.botoes_selecao.len() == 3 {
            self.grupo_pagina.set_sensitive(true);
            // Mesma decisão do menu de clique: copiar só
            // com texto/imagem copiável, apagar só com a
            // permissão de cada categoria presente.
            self.botoes_selecao[0].set_sensitive(extras.selecao_copiar);
            self.botoes_selecao[1].set_sensitive(extras.selecao_apagar);
            self.botoes_selecao[2].set_sensitive(true);
            // Botões de página dentro do mesmo grupo não
            // reacendem junto com a seleção.
            for botao in [
                &self.botao_girar_pagina,
                &self.botao_inserir_pagina,
                &self.botao_duplicar_pagina,
                &self.botao_apagar_pagina,
            ] {
                botao.set_sensitive(extras.pode_modificar);
            }
        } else {
            for botao in [
                &self.botao_girar_pagina,
                &self.botao_inserir_pagina,
                &self.botao_duplicar_pagina,
                &self.botao_apagar_pagina,
            ] {
                botao.set_sensitive(true);
            }
        }
    }
}
