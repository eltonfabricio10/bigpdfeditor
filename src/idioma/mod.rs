//! Traduções da interface via gettext, padrão Linux.
//!
//! Convenção: **msgid em inglês**, arquivos em `po/`
//! (`bigpdfeditor.pot` + um `.po` por idioma). O `build.rs`
//! compila os `.po` pra `locale/<idioma>/LC_MESSAGES/
//! bigpdfeditor.mo` com `msgfmt` quando ele existe; sem
//! `msgfmt`, o build segue e a interface cai no msgid (inglês).
//! Instalado, procura em `~/.local/share/locale` e
//! `/usr/share/locale` (ver README).
//!
//! Runtime sem crate nova: leitura direta do `.mo` (mesmo
//! arquivo gettext), sem libintl, sem depender de locale
//! instalado e sem mexer em variável de ambiente — trocar de
//! idioma com outras threads rodando fica seguro. Trocar o idioma nas
//! Configurações vale na hora: os textos do idioma escolhido
//! são lidos uma vez e guardados; a janela remonta os rótulos.

use std::sync::{Mutex, OnceLock};

mod gettext;
use gettext::*;
mod textos;
pub use textos::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Idioma {
    PtBr,
    En,
    Es,
    Fr,
    De,
    It,
    Nl,
    Ru,
    ZhCn,
    Ja,
    Ar,
    He,
}

/// Todos os idiomas, na ordem em que aparecem nas Configurações.
pub const TODOS: [Idioma; 12] = [
    Idioma::PtBr,
    Idioma::En,
    Idioma::Es,
    Idioma::Fr,
    Idioma::De,
    Idioma::It,
    Idioma::Nl,
    Idioma::Ru,
    Idioma::ZhCn,
    Idioma::Ja,
    Idioma::Ar,
    Idioma::He,
];

impl Idioma {
    /// Textos deste idioma, lidos do gettext na primeira vez.
    pub fn textos(self) -> &'static Textos {
        static CACHE: [OnceLock<Textos>; 12] = [const { OnceLock::new() }; 12];
        // O catálogo atual tem um idioma por vez: a leitura
        // de um idioma inteiro acontece com a trava na mão.
        static TRAVA: Mutex<()> = Mutex::new(());
        let indice = TODOS.iter().position(|i| *i == self).unwrap_or(0);
        CACHE[indice].get_or_init(|| {
            let _trava = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
            ativar(self);
            Textos {
            abrir_pdf_dica: t("Open PDF (Ctrl+O)"),
            salvar_copia_dica: t("Save a copy (Ctrl+S)"),
            desfazer_dica: t("Undo (Ctrl+Z)"),
            refazer_dica: t("Redo (Ctrl+Shift+Z or Ctrl+Y)"),
            configuracoes: t("Settings"),
            pagina_anterior: t("Previous page (Page Up)"),
            proxima_pagina: t("Next page (Page Down)"),
            sem_documento: t("No document"),
            diminuir_zoom: t("Zoom out (Ctrl+-)"),
            aumentar_zoom: t("Zoom in (Ctrl++)"),
            restaurar_zoom: t("Restore zoom"),
            ajustar_largura: t("Fit to width"),
            zoom: t("Zoom"),
            data_de_hoje: t("Today's date"),
            assinatura: t("Signature"),
            inserir_imagem: t("Insert image"),
            apagar_imagem_dica: t("Delete selected image"),
            menu: t("Menu"),
            fechar_documento: t("Close document"),
            fechar_sem_salvar: t("Close without saving"),
            apagar_imagem: t("Delete image"),
            sobre: t("About BigPDFEditor"),
            sobre_texto: t("Fill in forms and rewrite paragraphs in a PDF, saving a copy — or, only if you confirm, saving to the original itself."),
            tela_vazia_titulo: t("No PDF open"),
            tela_vazia_texto: t("Open a PDF to fill in or edit. You can drag the file here."),
            abrir_pdf: t("Open PDF"),
            abra_pdf_comecar: t("Open a PDF to get started."),
            abra_pdf_comecar_ctrl: t("Open a PDF to get started (Ctrl+O)."),
            ir_para_pagina: t("Go to page"),
            pagina_de: t("of {total}"),
            usar_valor: t("Use: {valor}"),
            fonte: tc("fonte", "Font"),
            sem_serifa: t("Sans-serif"),
            com_serifa: t("Serif"),
            mono: t("Mono"),
            diminuir_fonte: t("Decrease font size"),
            aumentar_fonte: t("Increase font size"),
            preto: t("Black"),
            azul_caneta: t("Pen blue"),
            vermelho: t("Red"),
            verde: t("Green"),
            outra_cor: t("Another color"),
            negrito: t("Bold"),
            italico: t("Italic"),
            sublinhado: t("Underline"),
            caixa_maiusculas: t("UPPERCASE"),
            caixa_minusculas: t("lowercase"),
            caixa_frase: t("Sentence case"),
            caixa_titulo: t("Title Case"),
            alinhar_esquerda: t("Align left"),
            centralizar: t("Center"),
            alinhar_direita: t("Align right"),
            justificar: t("Justify"),
            aplicar_todos: t("Apply to all"),
            aplicar_todos_dica: t("Use this formatting in every field"),
            cancelar: t("Cancel"),
            abrir: t("Open"),
            inserir: t("Insert"),
            salvar_copia: t("Save a copy"),
            documentos_pdf: t("PDF documents"),
            imagens: t("Images"),
            nenhuma_assinatura: t("No saved signature yet. Choose the image in Settings."),
            assinatura_colocada: t("Signature placed. Drag to adjust its position and size."),
            selecione_imagem_apagar: t("Select an image to delete."),
            abra_pdf_primeiro: t("Open a PDF first."),
            pdf_nao_permite_alteracao: t("This PDF does not allow this change."),
            detectando_pagina: t("Loading the page…"),
            salvando_copia: t("Saving the copy…"),
            copia_salva: t("Copy saved."),
            grupo_meus_dados: t("My details"),
            grupo_padroes: t("Defaults"),
            grupo_programa: t("Program"),
            memoria_padroes: t("Pattern memory"),
            apagar_memoria_padroes: t("Delete learned patterns"),
            memoria_padroes_apagada: t("Learned patterns deleted."),
            fonte_padrao_rotulo: tc("fonte_padrao_rotulo", "Font"),
            tamanho_padrao_rotulo: t("Size"),
            cor_padrao_rotulo: t("Color"),
            nome_guardado: t("Name"),
            endereco_guardado: t("Address"),
            telefone_guardado: t("Phone"),
            cidade_guardada: t("City"),
            imagem_assinatura: t("Signature image"),
            formato_data: t("Date format"),
            pasta_copias: t("Folder for copies"),
            escolher: t("Choose…"),
            mesma_pasta_original: t("Same folder as the original"),
            padrao_idioma: t("Language default"),
            tema: t("Theme"),
            tema_claro: t("Light"),
            tema_escuro: t("Dark"),
            preencher: t("Fill in"),
            editar_texto: t("Edit text"),
            imagem: t("Image"),
            documento: t("Document"),
            substituir_imagem: t("Replace image"),
            nota_config: t("The signature can be a photo on a white background."),
            salvar_configuracoes: t("Save settings"),
            configuracoes_salvas: t("Settings saved."),
            erro_salvar_config: t("Could not save the settings: {erro}"),
            idioma: t("Language"),
            idioma_automatico: t("Automatic (system)"),
            nao_consegui_abrir_pdf: t("Could not open the PDF: {mensagem}"),
            nao_consegui_ler_imagem: t("Could not read the image: {erro}"),
            copia_nao_original: t("The copy cannot be the original itself."),
            nao_consegui_abrir_original: t("Could not open the original PDF: {erro}"),
            nao_consegui_salvar_copia: t("Could not save the copy: {erro}"),
            erro_gerar_copia: t("Error generating the copy: {erro}"),
            pagina_ilegivell: t("Unreadable PDF page."),
            pdf_sem_catalogo: t("PDF has no catalog."),
            pdf_sem_paginas: t("PDF has no page list."),
            lista_paginas_ilegivell: t("Unreadable page list."),
            pdf_sem_permissao: t("{nome} — {paginas} pages. This PDF does not allow filling in or editing."),
            pdf_aberto: t("{nome} — {paginas} pages."),
            campo: t("Field"),
            data_rotulo: t("Date"),
            sufixo_copia: t("-copy"),
            formato_data_dica: t("Use dd (day), mm (month) and yyyy (year). E.g. mm/dd/yyyy"),
            alteracoes_nao_salvas_titulo: t("Unsaved changes"),
            alteracoes_nao_salvas_texto: t("Leaving now loses your changes."),
            sair_sem_salvar: t("Leave without saving"),
            continuar_editando: t("Keep editing"),
            abrir_outro_sem_salvar: t("Open another without saving"),
            pdf_senha_titulo: t("Password-protected PDF"),
            pdf_senha_texto: t("This PDF asks for a password to open. Enter its password:"),
            senha: t("Password"),
            pdf_cifrado: t("This PDF is password-protected; to save a copy, open it with its password."),
            assinatura_digital_aviso: t("Warning: the copy does not keep a valid digital signature."),
            estouro_grande_demais: t("The text grew too much and would generate endless pages; shorten it and try again."),
            protecao_titulo: t("PDF protection"),
            protecao_texto: t("This PDF is password-protected. How should the copy be saved?"),
            protecao_recifrar: t("With the same password and permissions"),
            protecao_sem_senha: t("Without a password"),
            copia_recifrada: t("Copy saved with the same password."),
            copia_sem_senha: t("Copy saved without a password."),
            sem_senha_exige_dono: t("Removing the password requires the PDF owner password."),
            senha_incorreta: t("Wrong password for this PDF. Check it and try again."),
            senha_necessaria_salvar: t("This PDF is password-protected: to save a copy, open it with its password first."),
            protecao_nao_suportada: t("I cannot save a copy of a PDF with this protection."),
            caractere_sem_fonte: t("Warning: some character came out as a missing-glyph symbol."),
            fonte_restrita: t("Warning: the font could not be used in the copy."),
            excluir_preenchimento: t("Delete filling"),
            marcar_caixinha: t("Mark checkbox"),
            apagar_campo: t("Delete field"),
            dados_guardados: t("Saved details"),
            espacamento_linhas: t("Line spacing"),
            recuo_primeira_linha: t("First line indent"),
            girar_esquerda: t("Rotate left"),
            girar_direita: t("Rotate right"),
            centralizar_horizontal: t("Center horizontally"),
            centralizar_vertical: t("Center vertically"),
            largura_cm: t("Width (cm)"),
            altura_cm: t("Height (cm)"),
            manter_proporcao: t("Keep proportions"),
            girar_pagina: t("Rotate page"),
            apagar_pagina: t("Delete page"),
            inserir_pagina_branco: t("Insert blank page"),
            duplicar_pagina: t("Duplicate page"),
            forma: t("Shape"),
            inserir_forma: t("Insert shape"),
            inserir_caixa_texto: t("Insert text box"),
            clique_folha_caixa_texto: t("Click on the page to place the text box. Esc cancels."),
            clique_folha_forma: t("Click on the page to place the shape. Esc cancels."),
            apagar_caixa_texto: t("Delete text box"),
            retangulo: t("Rectangle"),
            elipse: t("Ellipse"),
            linha_forma: t("Line"),
            seta: t("Arrow"),
            triangulo: t("Triangle"),
            cor_borda: t("Border color"),
            preenchimento: t("Fill"),
            espessura_borda: t("Border thickness"),
            apagar_forma: t("Delete shape"),
            apagar_pagina_titulo: t("Delete this page?"),
            apagar_pagina_texto: t("This page has changes. Delete it anyway?"),
            ultima_pagina: t("The document needs at least one page."),
            fonte_original: t("Original font: {nome}"),
            fonte_sem_nome: t("unnamed in the document"),
            alinhar_na_folha: t("Align on page"),
            centro_horizontal: t("Horizontal center"),
            centro_vertical: t("Vertical center"),
            margem_esquerda: t("Left margin"),
            margem_direita: t("Right margin"),
            topo_folha: t("Top of page"),
            base_folha: t("Bottom of page"),
            layout_pagina: t("Page layout"),
            margem_superior_cm: t("Top margin (cm)"),
            margem_inferior_cm: t("Bottom margin (cm)"),
            margem_esquerda_cm: t("Left margin (cm)"),
            margem_direita_cm: t("Right margin (cm)"),
            mostrar_lateral: t("Show side panel (F9)"),
            ocultar_lateral: t("Hide side panel (F9)"),
            posicao_lateral: t("Side panel position"),
            lado_esquerdo: t("Left"),
            lado_direito: t("Right"),
            cortar_imagem: t("Crop image"),
            confirmar_corte: t("Apply crop"),
            cancelar_corte: t("Cancel crop"),
            brilho: t("Brightness"),
            contraste: t("Contrast"),
            saturacao: t("Saturation"),
            preto_branco: t("Black and white"),
            transparencia: t("Transparency"),
            sombra: t("Shadow"),
            sombra_distancia: t("Distance"),
            sombra_direcao: t("Direction"),
            sombra_suavidade: t("Softness"),
            voltar_original: t("Back to original"),
            propriedades: t("Properties"),
            posicao_x_cm: t("Position X (cm)"),
            posicao_y_cm: t("Position Y (cm)"),
            dimensoes_px: t("{largura} × {altura} pixels"),
            rotacao_graus: t("Rotation: {graus}°"),
            grupo_geometria: t("Geometry"),
            grupo_efeitos: t("Effects"),
            grupo_corte: t("Crop"),
            grupo_paragrafo: t("Paragraph"),
            grupo_posicao: t("Position"),
            grupo_pagina: t("Page"),
            copiar_texto: t("Copy text"),
            colar: t("Paste"),
            mover_arrastar: t("Move (drag)"),
            apagar_bloco: t("Delete text block"),
            restaurar_texto_original: t("Restore original text"),
            copiar: t("Copy"),
            apagar_selecionados: t("Delete selected"),
            mover_selecionados: t("Move selected (drag)"),
            limpar_selecao: t("Clear selection"),
            menu_arquivo: t("File"),
            menu_editar: t("Edit"),
            menu_inserir: t("Insert"),
            menu_exibir: t("Display"),
            menu_sobre: t("About"),
            menu_ajuda: t("Help"),
            atalhos: t("Keyboard shortcuts"),
            como_usar: t("How to use"),
            fechar: t("Close"),
            ajuda_atalhos_texto: t("Ctrl+O — Open a PDF\nCtrl+S — Save a copy (the original is not touched)\nCtrl+Shift+S — Save to the original (asks for confirmation first)\nCtrl+Z — Undo (also while typing)\nCtrl+Shift+Z or Ctrl+Y — Redo (also while typing)\nCtrl+C — Copy the selected text or area (while typing, copy the typed text)\nCtrl+V — Paste text or an image (while typing, paste into the text)\nDelete — Delete the selected item; while filling in, clear the field or checkbox (while typing, delete text)\nShift+Delete — Delete the whole field\nTab / Shift+Tab — Next / previous field (typing or with a field selected)\nEnter in a field — Next field\nEnter while cropping — Confirm the crop (Esc cancels it)\nCtrl++ / Ctrl+- — Zoom in / out\nCtrl+0 — Restore zoom to 100%\nCtrl+2 — Fit to width\nCtrl+mouse wheel — Zoom at the cursor (outside typing)\nPage Up / Page Down — Previous / next page\nF9 — Show or hide the side panel\nF1 — How to use\nSpace+drag — Move the sheet\nEsc — Cancel inserting or cropping, or clear the selection\nCtrl+Q — Quit"),
            nada_para_colar: t("Nothing to paste."),
            pagina_invalida: t("That page does not exist in this PDF."),
            ajuda_como_usar_texto: t("Open a PDF with the button, Ctrl+O, or by dragging the file into the window.\n\nTwo desks: the Fill in / Edit switch at the top decides what a click can hit. In Fill in, fields and checkboxes fill in; in Edit, a text block rewrites and an image or shape moves. A placed image (signature or inserted) moves in both. Switching desks clears the selection.\n\nFilling in: click a line or box to select it, click twice to type. Filling goes on a layer over the page and never rewrites the original. Tab moves to the next field. A checkbox is marked with one click. With a field selected, Today's date fills it and Signature places your saved signature. Saved data is suggested, never filled in hidden.\n\nEditing text: the page is divided into blocks — a title is one block, a list item another — and inside a paragraph each style is its own block: normal, bold, size, weight and typeface separate blocks, side by side without covering each other. Click twice to rewrite only that block; opening it changes nothing until you type. If the text grows and there is clear room below, the blocks below move down with it; when that is not safe, nothing else moves and, if the text ends up over the content below, the block frame turns red and the status bar warns you — shorten the text or move the block. One click selects the block: drag to move it (guides help it line up), drag the handles to change its width, Delete removes it. Font, size and color are in the side panel.\n\nInserting: choose Insert text box or shape, then click where it goes. Insert image asks for a file and places it in the middle of the page, or replaces the selected image. Drag to move, drag the handles to resize. Right-click shows the actions for what is under the pointer. Dragging on a blank area selects several items at once.\n\nSide panel: it shows what belongs to the selection — field, paragraph, image or shape; with nothing selected, the saved data in Fill in, or the page and layout controls in Edit. F9 shows or hides it.\n\nPages: the Page menu inserts a blank page and rotates, duplicates and deletes pages, and sets the margins.\n\nSaving: Save a copy writes a new file and never touches the original. Save to the original only happens if you confirm. The PDF's own permissions are always respected."),
            mostrar_barra_classica: t("Show classic menu bar"),
            sair: t("Quit"),
            desfazer: t("Undo"),
            refazer: t("Redo"),
            margens: t("Margins"),
            lateral_esquerda: t("Side panel on the left"),
            lateral_direita: t("Side panel on the right"),
            fonte_equivalente_aviso: t("The original font does not have {letras}; that part came out in an equivalent font."),
            salvar_original: t("Save to the original"),
            salvar_original_titulo: t("Overwrite the original?"),
            salvar_original_texto: t("The file {nome} will be replaced by the edited version. There is no undo for this."),
            salvando_original: t("Saving to the original…"),
            original_salvo: t("Saved to the original."),
            protecao_texto_original: t("This PDF is password-protected. How should the original be saved?"),
            original_recifrado: t("Saved to the original with the same password."),
            original_sem_senha: t("Saved to the original without a password."),
            nao_consegui_salvar_original: t("Could not save to the original: {erro}"),
            arquivo_mudou_no_disco: t("The file changed on disk since it was opened. Save a copy or reopen the file."),
            original_ja_salvo: t("The original is already saved."),
            editou_enquanto_salvava: t("You edited while it was saving; save again."),
            arquivo_somente_leitura: t("This file is read-only, so the original cannot be overwritten. Save a copy instead."),
            texto_sobrepoe_aviso: t("The text grew over the content below it. Shorten the text or move the block."),
            }
        })
    }

    /// Código guardado na configuração (ex.: `pt-BR`).
    pub fn codigo(self) -> &'static str {
        match self {
            Idioma::PtBr => "pt-BR",
            Idioma::En => "en",
            Idioma::Es => "es",
            Idioma::Fr => "fr",
            Idioma::De => "de",
            Idioma::It => "it",
            Idioma::Nl => "nl",
            Idioma::Ru => "ru",
            Idioma::ZhCn => "zh-CN",
            Idioma::Ja => "ja",
            Idioma::Ar => "ar",
            Idioma::He => "he",
        }
    }

    /// Nome da pasta de locale (`pt_BR`, `zh_CN`, ...).
    fn pasta_locale(self) -> &'static str {
        match self {
            Idioma::PtBr => "pt_BR",
            Idioma::ZhCn => "zh_CN",
            outro => outro.codigo(),
        }
    }

    pub fn de_codigo(codigo: &str) -> Option<Idioma> {
        let c = codigo.trim().to_lowercase().replace('_', "-");
        let base = c.split(['-', '.', '@']).next().unwrap_or("");
        Some(match base {
            "pt" => Idioma::PtBr,
            "en" => Idioma::En,
            "es" => Idioma::Es,
            "fr" => Idioma::Fr,
            "de" => Idioma::De,
            "it" => Idioma::It,
            "nl" => Idioma::Nl,
            "ru" => Idioma::Ru,
            "zh" => Idioma::ZhCn,
            "ja" => Idioma::Ja,
            "ar" => Idioma::Ar,
            "he" | "iw" => Idioma::He,
            _ => return None,
        })
    }

    /// Nome do idioma na própria língua, pras Configurações.
    pub fn nome_nativo(self) -> &'static str {
        match self {
            Idioma::PtBr => "Português (Brasil)",
            Idioma::En => "English",
            Idioma::Es => "Español",
            Idioma::Fr => "Français",
            Idioma::De => "Deutsch",
            Idioma::It => "Italiano",
            Idioma::Nl => "Nederlands",
            Idioma::Ru => "Русский",
            Idioma::ZhCn => "简体中文",
            Idioma::Ja => "日本語",
            Idioma::Ar => "العربية",
            Idioma::He => "עברית",
        }
    }

    /// Árabe e hebraico escrevem da direita pra esquerda.
    pub fn direita_para_esquerda(self) -> bool {
        matches!(self, Idioma::Ar | Idioma::He)
    }

    /// Formato da data de hoje quando o usuário não definiu um.
    pub fn formato_data_padrao(self) -> &'static str {
        match self {
            Idioma::En => "mm/dd/yyyy",
            Idioma::ZhCn | Idioma::Ja => "aaaa/mm/dd",
            Idioma::De => "dd.mm.jjjj",
            Idioma::Nl => "dd-mm-jjjj",
            Idioma::Ru => "dd.mm.aaaa",
            _ => "dd/mm/aaaa",
        }
    }

    /// Idioma do sistema (LC_ALL, LC_MESSAGES, LANG, LANGUAGE).
    /// Sem correspondência, português do Brasil.
    pub fn do_sistema() -> Idioma {
        for variavel in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
            if let Ok(valor) = std::env::var(variavel) {
                if valor.trim().is_empty() {
                    continue;
                }
                for parte in valor.split(':') {
                    if let Some(idioma) = Self::de_codigo(parte) {
                        return idioma;
                    }
                }
                if variavel != "LANGUAGE" {
                    break;
                }
            }
        }
        Idioma::PtBr
    }
}
