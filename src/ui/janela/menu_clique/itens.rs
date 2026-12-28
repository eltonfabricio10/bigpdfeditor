//! Decisão pura dos itens do menu de clique direito, por
//! alvo: quem desenha e liga as ações é `menu_clique.rs`.
//! Item sem conteúdo pra agir (copiar texto vazio, excluir
//! preenchimento que não existe) não entra; item que a
//! permissão do PDF barra entra apagado, visível — nada
//! some nem finge que faz.

/// Onde o clique direito acertou.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum AlvoMenu {
    SelecaoArea,
    Campo,
    Caixinha,
    Bloco,
    Imagem,
    Forma,
    Branco,
}

/// Fatos do alvo que decidem os itens (sem GTK, testável).
#[derive(Clone, Copy, Debug, Default)]
pub(in super::super) struct ContextoMenu {
    pub pode_preencher: bool,
    pub pode_modificar: bool,
    /// Texto copiável no alvo (campo/bloco) ou na seleção.
    pub tem_texto: bool,
    /// Campo/caixinha com valor pra excluir.
    pub tem_preenchimento: bool,
    pub bloco_editado: bool,
    pub bloco_inserido: bool,
    /// Imagem do documento (original ou substituta dele):
    /// substituir/apagar pede modificar; imagem colocada
    /// (assinatura/inserida) é camada de preencher.
    pub imagem_do_documento: bool,
    /// Imagem colocada com pixel nosso, copiável.
    pub imagem_copiavel: bool,
    /// Apagar a seleção de área inteiro é permitido
    /// (permissão de cada categoria presente).
    pub apagar_selecao_permitido: bool,
    /// Colar no branco cria caixa de texto (mesa Editar)
    /// ou campo de preencher (mesa Preencher).
    pub branco_eh_editar: bool,
}

/// Item decidido: rótulo/ícone/ação moram em quem desenha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum ItemDecidido {
    Copiar,
    ApagarSelecionados,
    LimparSelecao,
    Preencher,
    DataHoje,
    MarcarCaixinha,
    CopiarTexto,
    Colar,
    ExcluirPreenchimento,
    ApagarCampo,
    EditarTexto,
    RestaurarOriginal,
    ApagarBloco,
    ApagarCaixaTexto,
    CortarImagem,
    GirarDireita,
    SubstituirImagem,
    ApagarImagem,
    Propriedades,
    ApagarForma,
    InserirCaixaTexto,
    InserirImagem,
    InserirPaginaBranco,
}

/// (item, aceso?) na ordem de exibição; destrutivo por
/// último no grupo dele, Propriedades por último na imagem
/// (decisão de produto).
pub(in super::super) fn itens_do_alvo(
    alvo: AlvoMenu,
    ctx: &ContextoMenu,
) -> Vec<(ItemDecidido, bool)> {
    use ItemDecidido::*;
    let preencher = ctx.pode_preencher;
    let modificar = ctx.pode_modificar;
    match alvo {
        AlvoMenu::SelecaoArea => {
            let mut itens = Vec::new();
            if ctx.tem_texto || ctx.imagem_copiavel {
                itens.push((Copiar, true));
            }
            itens.push((ApagarSelecionados, ctx.apagar_selecao_permitido));
            itens.push((LimparSelecao, true));
            itens
        }
        AlvoMenu::Campo => {
            let mut itens = vec![(Preencher, preencher), (DataHoje, preencher)];
            if ctx.tem_texto {
                itens.push((CopiarTexto, true));
            }
            itens.push((Colar, preencher));
            if ctx.tem_preenchimento {
                itens.push((ExcluirPreenchimento, preencher));
            }
            itens.push((ApagarCampo, modificar));
            itens
        }
        AlvoMenu::Caixinha => {
            if ctx.tem_preenchimento {
                vec![(ExcluirPreenchimento, preencher)]
            } else {
                // Caixinha vazia: menu só com item apagado
                // não serve; marcar é a ação dela.
                vec![(MarcarCaixinha, preencher)]
            }
        }
        AlvoMenu::Bloco => {
            let mut itens = vec![(EditarTexto, modificar)];
            if ctx.tem_texto {
                itens.push((CopiarTexto, true));
            }
            itens.push((Colar, modificar));
            if ctx.bloco_editado && !ctx.bloco_inserido {
                itens.push((RestaurarOriginal, modificar));
            }
            itens.push((
                if ctx.bloco_inserido {
                    ApagarCaixaTexto
                } else {
                    ApagarBloco
                },
                modificar,
            ));
            itens
        }
        AlvoMenu::Imagem => {
            let camada = if ctx.imagem_do_documento {
                modificar
            } else {
                preencher
            };
            let mut itens = vec![(CortarImagem, modificar), (GirarDireita, modificar)];
            if ctx.imagem_copiavel {
                itens.push((Copiar, true));
            }
            itens.push((SubstituirImagem, camada));
            itens.push((ApagarImagem, camada));
            itens.push((Propriedades, true));
            itens
        }
        AlvoMenu::Forma => vec![(ApagarForma, modificar)],
        AlvoMenu::Branco => vec![
            (InserirCaixaTexto, modificar),
            (InserirImagem, preencher),
            (InserirPaginaBranco, modificar),
            (
                Colar,
                if ctx.branco_eh_editar {
                    modificar
                } else {
                    preencher
                },
            ),
        ],
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ctx() -> ContextoMenu {
        ContextoMenu {
            pode_preencher: true,
            pode_modificar: true,
            ..Default::default()
        }
    }

    #[test]
    fn campo_vazio_nao_mostra_copiar_nem_excluir() {
        let itens = itens_do_alvo(AlvoMenu::Campo, &ctx());
        assert!(!itens.iter().any(|(i, _)| *i == ItemDecidido::CopiarTexto));
        assert!(
            !itens
                .iter()
                .any(|(i, _)| *i == ItemDecidido::ExcluirPreenchimento)
        );
        // Apagar o campo inteiro é o último, destrutivo.
        assert_eq!(itens.last().unwrap().0, ItemDecidido::ApagarCampo);
    }

    #[test]
    fn caixinha_vazia_marca_e_marcada_exclui() {
        assert_eq!(
            itens_do_alvo(AlvoMenu::Caixinha, &ctx()),
            vec![(ItemDecidido::MarcarCaixinha, true)]
        );
        let marcada = ContextoMenu {
            tem_preenchimento: true,
            ..ctx()
        };
        assert_eq!(
            itens_do_alvo(AlvoMenu::Caixinha, &marcada),
            vec![(ItemDecidido::ExcluirPreenchimento, true)]
        );
    }

    #[test]
    fn bloco_restaurar_so_editado_do_documento_e_antes_de_apagar() {
        let editado = ContextoMenu {
            bloco_editado: true,
            tem_texto: true,
            ..ctx()
        };
        let itens = itens_do_alvo(AlvoMenu::Bloco, &editado);
        let pos = |alvo| itens.iter().position(|(i, _)| *i == alvo).unwrap();
        assert!(pos(ItemDecidido::RestaurarOriginal) < pos(ItemDecidido::ApagarBloco));
        let inserido = ContextoMenu {
            bloco_editado: true,
            bloco_inserido: true,
            ..ctx()
        };
        let itens = itens_do_alvo(AlvoMenu::Bloco, &inserido);
        assert!(
            !itens
                .iter()
                .any(|(i, _)| *i == ItemDecidido::RestaurarOriginal)
        );
        assert_eq!(itens.last().unwrap().0, ItemDecidido::ApagarCaixaTexto);
    }

    #[test]
    fn imagem_colocada_e_camada_e_original_pede_modificar() {
        // Só preencher: assinatura substitui/apaga, mas
        // cortar/girar (modificar) ficam apagados visíveis.
        let so_preencher = ContextoMenu {
            pode_modificar: false,
            imagem_copiavel: true,
            ..ctx()
        };
        let itens = itens_do_alvo(AlvoMenu::Imagem, &so_preencher);
        let aceso = |alvo| itens.iter().find(|(i, _)| *i == alvo).unwrap().1;
        assert!(aceso(ItemDecidido::SubstituirImagem));
        assert!(aceso(ItemDecidido::ApagarImagem));
        assert!(!aceso(ItemDecidido::CortarImagem));
        assert_eq!(itens.last().unwrap().0, ItemDecidido::Propriedades);
        let original = ContextoMenu {
            imagem_do_documento: true,
            ..so_preencher
        };
        let itens = itens_do_alvo(AlvoMenu::Imagem, &original);
        let aceso = |alvo| itens.iter().find(|(i, _)| *i == alvo).unwrap().1;
        assert!(!aceso(ItemDecidido::SubstituirImagem));
        assert!(!aceso(ItemDecidido::ApagarImagem));
    }

    #[test]
    fn selecao_sem_nada_copiavel_nao_mostra_copiar() {
        let itens = itens_do_alvo(AlvoMenu::SelecaoArea, &ctx());
        assert!(!itens.iter().any(|(i, _)| *i == ItemDecidido::Copiar));
        assert_eq!(itens.last().unwrap().0, ItemDecidido::LimparSelecao);
    }

    #[test]
    fn selecao_apagar_apaga_sem_permissao_da_categoria() {
        // Área de bloco com só-preencher: apagar não acende
        // (menu principal/lateral usam esta mesma decisão).
        let sem = ContextoMenu {
            apagar_selecao_permitido: false,
            tem_texto: true,
            ..ctx()
        };
        let itens = itens_do_alvo(AlvoMenu::SelecaoArea, &sem);
        assert!(
            !itens
                .iter()
                .find(|(i, _)| *i == ItemDecidido::ApagarSelecionados)
                .unwrap()
                .1
        );
        assert!(
            itens
                .iter()
                .find(|(i, _)| *i == ItemDecidido::Copiar)
                .unwrap()
                .1
        );
    }

    #[test]
    fn colar_no_branco_segue_a_permissao_do_que_cria() {
        let so_modificar = ContextoMenu {
            pode_preencher: false,
            branco_eh_editar: true,
            ..ctx()
        };
        let itens = itens_do_alvo(AlvoMenu::Branco, &so_modificar);
        assert!(
            itens
                .iter()
                .find(|(i, _)| *i == ItemDecidido::Colar)
                .unwrap()
                .1
        );
        let preencher_sem_permissao = ContextoMenu {
            pode_preencher: false,
            branco_eh_editar: false,
            ..ctx()
        };
        let itens = itens_do_alvo(AlvoMenu::Branco, &preencher_sem_permissao);
        assert!(
            !itens
                .iter()
                .find(|(i, _)| *i == ItemDecidido::Colar)
                .unwrap()
                .1
        );
    }
}
