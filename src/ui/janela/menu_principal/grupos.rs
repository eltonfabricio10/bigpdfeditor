//! Grupos e itens do menu principal (definição só;
//! quem desenha é `menu_principal.rs`).

use bigpdfeditor::idioma::Textos;

/// Exibir | Sobre (Configurações dentro de Editar). Recurso
/// num lugar principal só; o menu repete da barra de cima o
/// que tem atalho e guarda o resto nomeado. Popover próprio
/// (não o modelo Gio) porque o PopoverMenu do GTK não
/// desenha ícone — e cada item tem ícone Tabler alinhado,
/// hover visível e atalho à direita.
#[derive(Clone)]
pub(super) struct ItemMenuPrincipal {
    pub(super) rotulo: String,
    pub(super) icone: &'static str,
    pub(super) atalho: Option<&'static str>,
    pub(super) acao: &'static str,
    pub(super) subitens: Vec<ItemMenuPrincipal>,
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

pub(super) fn grupos_menu(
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
                    Some("Ctrl+Shift+Z / Ctrl+Y"),
                ),
                item_menu(textos.copiar, "copy", "copiar", Some("Ctrl+C")),
                item_menu(textos.colar, "clipboard", "colar", Some("Ctrl+V")),
                item_menu(
                    textos.apagar_selecionados,
                    "trash",
                    "apagar-selecao",
                    Some("Delete"),
                ),
                // Apagar o campo inteiro (o item acima, no
                // campo, só limpa o valor): nome próprio e
                // atalho próprio, igual ao clique direito.
                item_menu(
                    textos.apagar_campo,
                    "trash",
                    "apagar-campo",
                    Some("Shift+Delete"),
                ),
                // Configurações mora em Editar (decisão de produto).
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
            ],
        ),
        (
            textos.grupo_pagina.to_string(),
            "file-text",
            vec![
                // Página em branco é operação de página,
                // junto de girar/duplicar/apagar (antes
                // morava no Inserir, longe das irmãs).
                item_menu(textos.inserir_pagina_branco, "files", "pagina-branco", None),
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
                        item_menu(
                            textos.ajustar_largura,
                            "layout",
                            "zoom-largura",
                            Some("Ctrl+2"),
                        ),
                    ],
                },
                ItemMenuPrincipal {
                    rotulo: textos.posicao_lateral.to_string(),
                    icone: "layout-sidebar",
                    atalho: None,
                    acao: "",
                    subitens: vec![
                        item_menu(
                            textos.lado_esquerdo,
                            "layout-sidebar",
                            "lateral-lado::esquerda",
                            None,
                        ),
                        item_menu(
                            textos.lado_direito,
                            "layout-sidebar-right",
                            "lateral-lado::direita",
                            None,
                        ),
                    ],
                },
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
                item_menu(textos.como_usar, "book-2", "como-usar", Some("F1")),
                item_menu(textos.menu_sobre, "info-circle", "sobre", None),
            ],
        ),
    ]
}
