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
//! Runtime sem crate nova: FFI pequeno pra libintl do sistema
//! (`bindtextdomain`/`gettext` da glibc) e, quando o locale do
//! idioma escolhido não está gerado na máquina (a glibc aí
//! ignora o catálogo), leitura direta do `.mo` — mesmo arquivo
//! gettext, sem depender de locale instalado. Trocar o idioma nas
//! Configurações vale na hora: os textos do idioma escolhido
//! são lidos uma vez e guardados; a janela remonta os rótulos.

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::sync::{Mutex, OnceLock};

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
        // O gettext do processo tem um idioma por vez: a leitura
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
            refazer_dica: t("Redo (Ctrl+Shift+Z)"),
            configuracoes: t("Settings"),
            pagina_anterior: t("Previous page"),
            proxima_pagina: t("Next page"),
            sem_documento: t("No document"),
            diminuir_zoom: t("Zoom out"),
            aumentar_zoom: t("Zoom in"),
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
            sobre_texto: t("Fill in forms and rewrite paragraphs in a PDF, saving a copy. The original is never overwritten."),
            tela_vazia_titulo: t("No PDF open"),
            tela_vazia_texto: t("Open a PDF to fill in or edit. You can drag the file here."),
            abrir_pdf: t("Open PDF"),
            abra_pdf_comecar: t("Open a PDF to get started."),
            abra_pdf_comecar_ctrl: t("Open a PDF to get started (Ctrl+O)."),
            ir_para_pagina: t("Go to page"),
            pagina_de: t("/ {total}"),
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
            limpar_campo: t("Clear field"),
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
            apagar_pagina_titulo: t("Delete this page?"),
            apagar_pagina_texto: t("This page has changes. Delete it anyway?"),
            ultima_pagina: t("The document needs at least one page."),
            fonte_original: t("Original font: {nome}"),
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
            mostrar_lateral: t("Show side panel"),
            ocultar_lateral: t("Hide side panel"),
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
            voltar_original: t("Back to original"),
            propriedades: t("Properties"),
            posicao_x_cm: t("Position X (cm)"),
            posicao_y_cm: t("Position Y (cm)"),
            dimensoes_px: t("{largura} × {altura} pixels"),
            rotacao_graus: t("Rotation: {graus}°"),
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

// ---------------------------------------------------------------------
// FFI libintl (glibc): bindtextdomain + gettext, sem crate nova.
// ---------------------------------------------------------------------

extern "C" {
    fn bindtextdomain(dominio: *const c_char, pasta: *const c_char) -> *mut c_char;
    fn bind_textdomain_codeset(dominio: *const c_char, codificacao: *const c_char) -> *mut c_char;
    fn textdomain(dominio: *const c_char) -> *mut c_char;
    fn gettext(msgid: *const c_char) -> *mut c_char;
    fn setlocale(categoria: c_int, locale: *const c_char) -> *mut c_char;
}

const LC_MESSAGES: c_int = 5;
const DOMINIO: &str = "bigpdfeditor";

/// Pastas de locale, na ordem: variável própria, ao lado do
/// executável instalado, `~/.local/share/locale`,
/// `/usr/share/locale` e a do projeto (rodar pelo cargo).
fn pastas_locale() -> Vec<std::path::PathBuf> {
    let mut pastas = Vec::new();
    if let Ok(pasta) = std::env::var("BIGPDFEDITOR_LOCALEDIR") {
        pastas.push(pasta.into());
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(pai) = exe.parent() {
            pastas.push(pai.join("../share/locale"));
            pastas.push(pai.join("locale"));
        }
    }
    if let Ok(casa) = std::env::var("HOME") {
        pastas.push(std::path::PathBuf::from(casa).join(".local/share/locale"));
    }
    pastas.push("/usr/share/locale".into());
    if let Some(dev) = option_env!("BIGPDFEDITOR_LOCALEDIR_DEV") {
        pastas.push(dev.into());
    }
    pastas.push("locale".into());
    pastas
}

/// Aponta o gettext pro idioma pedido. `LANGUAGE` manda na
/// escolha do catálogo mesmo sem o locale instalado no sistema;
/// `setlocale` faz o libintl reler os catálogos.
fn ativar(idioma: Idioma) {
    let dominio = CString::new(DOMINIO).unwrap();
    *catalogo_atual().lock().unwrap_or_else(|e| e.into_inner()) = std::collections::HashMap::new();
    for pasta in pastas_locale() {
        let catalogo = pasta
            .join(idioma.pasta_locale())
            .join("LC_MESSAGES")
            .join("bigpdfeditor.mo");
        if catalogo.exists() {
            if let Ok(pasta_c) = CString::new(pasta.to_string_lossy().as_bytes()) {
                unsafe { bindtextdomain(dominio.as_ptr(), pasta_c.as_ptr()) };
            }
            if let Some(mapa) = ler_mo(&catalogo) {
                *catalogo_atual().lock().unwrap_or_else(|e| e.into_inner()) = mapa;
            }
            break;
        }
    }
    let utf8 = CString::new("UTF-8").unwrap();
    std::env::set_var("LANGUAGE", idioma.pasta_locale());
    // Sem o locale do idioma instalado, setlocale("") cai em C
    // e o libintl ignora LANGUAGE. C.UTF-8 existe em todo Linux
    // atual e deixa o LANGUAGE escolher o catálogo.
    let c_utf8 = CString::new("C.UTF-8").unwrap();
    unsafe {
        if setlocale(LC_MESSAGES, c_utf8.as_ptr()).is_null() {
            let vazio = CString::new("").unwrap();
            setlocale(LC_MESSAGES, vazio.as_ptr());
        }
        bind_textdomain_codeset(dominio.as_ptr(), utf8.as_ptr());
        textdomain(dominio.as_ptr());
    }
}

fn catalogo_atual() -> &'static Mutex<std::collections::HashMap<String, String>> {
    static CATALOGO: OnceLock<Mutex<std::collections::HashMap<String, String>>> = OnceLock::new();
    CATALOGO.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// Leitura direta do `.mo` (formato gettext): cabeçalho +
/// tabelas de msgid/msgstr. Só entra quando a glibc não entrega
/// a tradução por falta do locale gerado na máquina.
fn ler_mo(caminho: &std::path::Path) -> Option<std::collections::HashMap<String, String>> {
    let dados = std::fs::read(caminho).ok()?;
    let u32_em = |pos: usize| -> Option<u32> {
        dados
            .get(pos..pos + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    // Magia do .mo (little-endian); a invertida é rara e o
    // msgfmt daqui gera esta.
    if u32_em(0)? != 0x9504_12de {
        return None;
    }
    let total = u32_em(8)? as usize;
    let tabela_id = u32_em(12)? as usize;
    let tabela_str = u32_em(16)? as usize;
    let texto_em = |tabela: usize, i: usize| -> Option<String> {
        let tamanho = u32_em(tabela + i * 8)? as usize;
        let inicio = u32_em(tabela + i * 8 + 4)? as usize;
        let fatia = dados.get(inicio..inicio + tamanho)?;
        Some(String::from_utf8_lossy(fatia).into_owned())
    };
    let mut mapa = std::collections::HashMap::new();
    for i in 0..total {
        if let (Some(id), Some(str_)) = (texto_em(tabela_id, i), texto_em(tabela_str, i)) {
            if !id.is_empty() && !str_.is_empty() {
                mapa.insert(id, str_);
            }
        }
    }
    Some(mapa)
}

fn traduzir(msgid: &str) -> &'static str {
    let Ok(c) = CString::new(msgid) else {
        return Box::leak(msgid.to_string().into_boxed_str());
    };
    let bruto = unsafe { gettext(c.as_ptr()) };
    if !bruto.is_null() {
        let texto = unsafe { CStr::from_ptr(bruto) }
            .to_string_lossy()
            .into_owned();
        if texto != msgid {
            return Box::leak(texto.into_boxed_str());
        }
    }
    // Glibc devolveu o msgid: ou não há tradução, ou o locale
    // do idioma não está gerado. O .mo lido direto decide.
    if let Some(texto) = catalogo_atual()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(msgid)
    {
        return Box::leak(texto.clone().into_boxed_str());
    }
    Box::leak(msgid.to_string().into_boxed_str())
}

fn t(msgid: &'static str) -> &'static str {
    traduzir(msgid)
}

/// Com contexto (`msgctxt`): "Font" é fonte da barra e fonte
/// padrão nas Configurações — mesma palavra, entradas separadas.
fn tc(contexto: &str, msgid: &'static str) -> &'static str {
    // Tradução encontrada vem sem o contexto; sem tradução, o
    // gettext devolve "contexto\u{4}msgid" e aí vale o msgid.
    let traduzido = traduzir(&format!("{contexto}\u{4}{msgid}"));
    match traduzido.split_once('\u{4}') {
        Some((_, resto)) => Box::leak(resto.to_string().into_boxed_str()),
        None => traduzido,
    }
}

/// Textos da interface num idioma, vindos do gettext. Campo
/// novo aqui pede msgid novo em `po/bigpdfeditor.pot` e tradução
/// nos `po/*.po` — o teste dos .po cobra.
pub struct Textos {
    pub abrir_pdf_dica: &'static str,
    pub salvar_copia_dica: &'static str,
    pub desfazer_dica: &'static str,
    pub refazer_dica: &'static str,
    pub configuracoes: &'static str,
    pub pagina_anterior: &'static str,
    pub proxima_pagina: &'static str,
    pub sem_documento: &'static str,
    pub diminuir_zoom: &'static str,
    pub aumentar_zoom: &'static str,
    pub zoom: &'static str,
    pub data_de_hoje: &'static str,
    pub assinatura: &'static str,
    pub inserir_imagem: &'static str,
    pub apagar_imagem_dica: &'static str,
    pub menu: &'static str,
    pub fechar_documento: &'static str,
    pub fechar_sem_salvar: &'static str,
    pub apagar_imagem: &'static str,
    pub sobre: &'static str,
    pub sobre_texto: &'static str,
    pub tela_vazia_titulo: &'static str,
    pub tela_vazia_texto: &'static str,
    pub abrir_pdf: &'static str,
    pub abra_pdf_comecar: &'static str,
    pub abra_pdf_comecar_ctrl: &'static str,
    pub ir_para_pagina: &'static str,
    pub pagina_de: &'static str,
    pub usar_valor: &'static str,
    pub fonte: &'static str,
    pub sem_serifa: &'static str,
    pub com_serifa: &'static str,
    pub mono: &'static str,
    pub diminuir_fonte: &'static str,
    pub aumentar_fonte: &'static str,
    pub preto: &'static str,
    pub azul_caneta: &'static str,
    pub vermelho: &'static str,
    pub verde: &'static str,
    pub outra_cor: &'static str,
    pub negrito: &'static str,
    pub italico: &'static str,
    pub sublinhado: &'static str,
    pub alinhar_esquerda: &'static str,
    pub centralizar: &'static str,
    pub alinhar_direita: &'static str,
    pub justificar: &'static str,
    pub aplicar_todos: &'static str,
    pub aplicar_todos_dica: &'static str,
    pub cancelar: &'static str,
    pub abrir: &'static str,
    pub inserir: &'static str,
    pub salvar_copia: &'static str,
    pub documentos_pdf: &'static str,
    pub imagens: &'static str,
    pub nenhuma_assinatura: &'static str,
    pub assinatura_colocada: &'static str,
    pub selecione_imagem_apagar: &'static str,
    pub abra_pdf_primeiro: &'static str,
    pub pdf_nao_permite_alteracao: &'static str,
    pub detectando_pagina: &'static str,
    pub salvando_copia: &'static str,
    pub copia_salva: &'static str,
    pub grupo_meus_dados: &'static str,
    pub grupo_padroes: &'static str,
    pub grupo_programa: &'static str,
    pub fonte_padrao_rotulo: &'static str,
    pub tamanho_padrao_rotulo: &'static str,
    pub cor_padrao_rotulo: &'static str,
    pub nome_guardado: &'static str,
    pub endereco_guardado: &'static str,
    pub telefone_guardado: &'static str,
    pub cidade_guardada: &'static str,
    pub imagem_assinatura: &'static str,
    pub formato_data: &'static str,
    pub pasta_copias: &'static str,
    pub preencher: &'static str,
    pub editar_texto: &'static str,
    pub imagem: &'static str,
    pub documento: &'static str,
    pub substituir_imagem: &'static str,
    pub nota_config: &'static str,
    pub salvar_configuracoes: &'static str,
    pub configuracoes_salvas: &'static str,
    pub erro_salvar_config: &'static str,
    pub idioma: &'static str,
    pub idioma_automatico: &'static str,
    pub nao_consegui_abrir_pdf: &'static str,
    pub nao_consegui_ler_imagem: &'static str,
    pub copia_nao_original: &'static str,
    pub nao_consegui_abrir_original: &'static str,
    pub nao_consegui_salvar_copia: &'static str,
    pub erro_gerar_copia: &'static str,
    pub pagina_ilegivell: &'static str,
    pub pdf_sem_catalogo: &'static str,
    pub pdf_sem_paginas: &'static str,
    pub lista_paginas_ilegivell: &'static str,
    pub pdf_sem_permissao: &'static str,
    pub pdf_aberto: &'static str,
    pub campo: &'static str,
    pub data_rotulo: &'static str,
    pub sufixo_copia: &'static str,
    pub formato_data_dica: &'static str,
    pub alteracoes_nao_salvas_titulo: &'static str,
    pub alteracoes_nao_salvas_texto: &'static str,
    pub sair_sem_salvar: &'static str,
    pub continuar_editando: &'static str,
    pub abrir_outro_sem_salvar: &'static str,
    pub pdf_senha_titulo: &'static str,
    pub pdf_senha_texto: &'static str,
    pub senha: &'static str,
    pub pdf_cifrado: &'static str,
    pub assinatura_digital_aviso: &'static str,
    pub estouro_grande_demais: &'static str,
    pub protecao_titulo: &'static str,
    pub protecao_texto: &'static str,
    pub protecao_recifrar: &'static str,
    pub protecao_sem_senha: &'static str,
    pub copia_recifrada: &'static str,
    pub copia_sem_senha: &'static str,
    pub sem_senha_exige_dono: &'static str,
    pub senha_incorreta: &'static str,
    pub senha_necessaria_salvar: &'static str,
    pub protecao_nao_suportada: &'static str,
    pub caractere_sem_fonte: &'static str,
    pub fonte_restrita: &'static str,
    pub limpar_campo: &'static str,
    pub dados_guardados: &'static str,
    pub espacamento_linhas: &'static str,
    pub recuo_primeira_linha: &'static str,
    pub girar_esquerda: &'static str,
    pub girar_direita: &'static str,
    pub centralizar_horizontal: &'static str,
    pub centralizar_vertical: &'static str,
    pub largura_cm: &'static str,
    pub altura_cm: &'static str,
    pub manter_proporcao: &'static str,
    pub girar_pagina: &'static str,
    pub apagar_pagina: &'static str,
    pub inserir_pagina_branco: &'static str,
    pub apagar_pagina_titulo: &'static str,
    pub apagar_pagina_texto: &'static str,
    pub ultima_pagina: &'static str,
    pub fonte_original: &'static str,
    pub alinhar_na_folha: &'static str,
    pub centro_horizontal: &'static str,
    pub centro_vertical: &'static str,
    pub margem_esquerda: &'static str,
    pub margem_direita: &'static str,
    pub topo_folha: &'static str,
    pub base_folha: &'static str,
    pub layout_pagina: &'static str,
    pub margem_superior_cm: &'static str,
    pub margem_inferior_cm: &'static str,
    pub margem_esquerda_cm: &'static str,
    pub margem_direita_cm: &'static str,
    pub mostrar_lateral: &'static str,
    pub ocultar_lateral: &'static str,
    pub posicao_lateral: &'static str,
    pub lado_esquerdo: &'static str,
    pub lado_direito: &'static str,
    pub cortar_imagem: &'static str,
    pub confirmar_corte: &'static str,
    pub cancelar_corte: &'static str,
    pub brilho: &'static str,
    pub contraste: &'static str,
    pub saturacao: &'static str,
    pub preto_branco: &'static str,
    pub transparencia: &'static str,
    pub sombra: &'static str,
    pub voltar_original: &'static str,
    pub propriedades: &'static str,
    pub posicao_x_cm: &'static str,
    pub posicao_y_cm: &'static str,
    pub dimensoes_px: &'static str,
    pub rotacao_graus: &'static str,
}

impl Textos {
    /// Nome e valor de cada texto (pro teste de completude).
    pub fn todos(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("abrir_pdf_dica", self.abrir_pdf_dica),
            ("salvar_copia_dica", self.salvar_copia_dica),
            ("desfazer_dica", self.desfazer_dica),
            ("refazer_dica", self.refazer_dica),
            ("configuracoes", self.configuracoes),
            ("pagina_anterior", self.pagina_anterior),
            ("proxima_pagina", self.proxima_pagina),
            ("sem_documento", self.sem_documento),
            ("diminuir_zoom", self.diminuir_zoom),
            ("aumentar_zoom", self.aumentar_zoom),
            ("zoom", self.zoom),
            ("data_de_hoje", self.data_de_hoje),
            ("assinatura", self.assinatura),
            ("inserir_imagem", self.inserir_imagem),
            ("apagar_imagem_dica", self.apagar_imagem_dica),
            ("menu", self.menu),
            ("fechar_documento", self.fechar_documento),
            ("fechar_sem_salvar", self.fechar_sem_salvar),
            ("apagar_imagem", self.apagar_imagem),
            ("sobre", self.sobre),
            ("sobre_texto", self.sobre_texto),
            ("tela_vazia_titulo", self.tela_vazia_titulo),
            ("tela_vazia_texto", self.tela_vazia_texto),
            ("abrir_pdf", self.abrir_pdf),
            ("abra_pdf_comecar", self.abra_pdf_comecar),
            ("abra_pdf_comecar_ctrl", self.abra_pdf_comecar_ctrl),
            ("ir_para_pagina", self.ir_para_pagina),
            ("pagina_de", self.pagina_de),
            ("usar_valor", self.usar_valor),
            ("fonte", self.fonte),
            ("sem_serifa", self.sem_serifa),
            ("com_serifa", self.com_serifa),
            ("mono", self.mono),
            ("diminuir_fonte", self.diminuir_fonte),
            ("aumentar_fonte", self.aumentar_fonte),
            ("preto", self.preto),
            ("azul_caneta", self.azul_caneta),
            ("vermelho", self.vermelho),
            ("verde", self.verde),
            ("outra_cor", self.outra_cor),
            ("negrito", self.negrito),
            ("italico", self.italico),
            ("sublinhado", self.sublinhado),
            ("alinhar_esquerda", self.alinhar_esquerda),
            ("centralizar", self.centralizar),
            ("alinhar_direita", self.alinhar_direita),
            ("justificar", self.justificar),
            ("aplicar_todos", self.aplicar_todos),
            ("aplicar_todos_dica", self.aplicar_todos_dica),
            ("cancelar", self.cancelar),
            ("abrir", self.abrir),
            ("inserir", self.inserir),
            ("salvar_copia", self.salvar_copia),
            ("documentos_pdf", self.documentos_pdf),
            ("imagens", self.imagens),
            ("nenhuma_assinatura", self.nenhuma_assinatura),
            ("assinatura_colocada", self.assinatura_colocada),
            ("selecione_imagem_apagar", self.selecione_imagem_apagar),
            ("abra_pdf_primeiro", self.abra_pdf_primeiro),
            ("pdf_nao_permite_alteracao", self.pdf_nao_permite_alteracao),
            ("detectando_pagina", self.detectando_pagina),
            ("salvando_copia", self.salvando_copia),
            ("copia_salva", self.copia_salva),
            ("grupo_meus_dados", self.grupo_meus_dados),
            ("grupo_padroes", self.grupo_padroes),
            ("grupo_programa", self.grupo_programa),
            ("fonte_padrao_rotulo", self.fonte_padrao_rotulo),
            ("tamanho_padrao_rotulo", self.tamanho_padrao_rotulo),
            ("cor_padrao_rotulo", self.cor_padrao_rotulo),
            ("nome_guardado", self.nome_guardado),
            ("endereco_guardado", self.endereco_guardado),
            ("telefone_guardado", self.telefone_guardado),
            ("cidade_guardada", self.cidade_guardada),
            ("imagem_assinatura", self.imagem_assinatura),
            ("formato_data", self.formato_data),
            ("pasta_copias", self.pasta_copias),
            ("preencher", self.preencher),
            ("editar_texto", self.editar_texto),
            ("imagem", self.imagem),
            ("documento", self.documento),
            ("substituir_imagem", self.substituir_imagem),
            ("nota_config", self.nota_config),
            ("salvar_configuracoes", self.salvar_configuracoes),
            ("configuracoes_salvas", self.configuracoes_salvas),
            ("erro_salvar_config", self.erro_salvar_config),
            ("idioma", self.idioma),
            ("idioma_automatico", self.idioma_automatico),
            ("nao_consegui_abrir_pdf", self.nao_consegui_abrir_pdf),
            ("nao_consegui_ler_imagem", self.nao_consegui_ler_imagem),
            ("copia_nao_original", self.copia_nao_original),
            (
                "nao_consegui_abrir_original",
                self.nao_consegui_abrir_original,
            ),
            ("nao_consegui_salvar_copia", self.nao_consegui_salvar_copia),
            ("erro_gerar_copia", self.erro_gerar_copia),
            ("pagina_ilegivell", self.pagina_ilegivell),
            ("pdf_sem_catalogo", self.pdf_sem_catalogo),
            ("pdf_sem_paginas", self.pdf_sem_paginas),
            ("lista_paginas_ilegivell", self.lista_paginas_ilegivell),
            ("pdf_sem_permissao", self.pdf_sem_permissao),
            ("pdf_aberto", self.pdf_aberto),
            ("campo", self.campo),
            ("data_rotulo", self.data_rotulo),
            ("sufixo_copia", self.sufixo_copia),
            ("formato_data_dica", self.formato_data_dica),
            (
                "alteracoes_nao_salvas_titulo",
                self.alteracoes_nao_salvas_titulo,
            ),
            (
                "alteracoes_nao_salvas_texto",
                self.alteracoes_nao_salvas_texto,
            ),
            ("sair_sem_salvar", self.sair_sem_salvar),
            ("continuar_editando", self.continuar_editando),
            ("abrir_outro_sem_salvar", self.abrir_outro_sem_salvar),
            ("pdf_senha_titulo", self.pdf_senha_titulo),
            ("pdf_senha_texto", self.pdf_senha_texto),
            ("senha", self.senha),
            ("pdf_cifrado", self.pdf_cifrado),
            ("assinatura_digital_aviso", self.assinatura_digital_aviso),
            ("estouro_grande_demais", self.estouro_grande_demais),
            ("protecao_titulo", self.protecao_titulo),
            ("protecao_texto", self.protecao_texto),
            ("protecao_recifrar", self.protecao_recifrar),
            ("protecao_sem_senha", self.protecao_sem_senha),
            ("copia_recifrada", self.copia_recifrada),
            ("copia_sem_senha", self.copia_sem_senha),
            ("sem_senha_exige_dono", self.sem_senha_exige_dono),
            ("senha_incorreta", self.senha_incorreta),
            ("senha_necessaria_salvar", self.senha_necessaria_salvar),
            ("protecao_nao_suportada", self.protecao_nao_suportada),
            ("caractere_sem_fonte", self.caractere_sem_fonte),
            ("fonte_restrita", self.fonte_restrita),
            ("limpar_campo", self.limpar_campo),
            ("dados_guardados", self.dados_guardados),
            ("espacamento_linhas", self.espacamento_linhas),
            ("recuo_primeira_linha", self.recuo_primeira_linha),
            ("girar_esquerda", self.girar_esquerda),
            ("girar_direita", self.girar_direita),
            ("centralizar_horizontal", self.centralizar_horizontal),
            ("centralizar_vertical", self.centralizar_vertical),
            ("largura_cm", self.largura_cm),
            ("altura_cm", self.altura_cm),
            ("manter_proporcao", self.manter_proporcao),
            ("girar_pagina", self.girar_pagina),
            ("apagar_pagina", self.apagar_pagina),
            ("inserir_pagina_branco", self.inserir_pagina_branco),
            ("apagar_pagina_titulo", self.apagar_pagina_titulo),
            ("apagar_pagina_texto", self.apagar_pagina_texto),
            ("ultima_pagina", self.ultima_pagina),
            ("fonte_original", self.fonte_original),
            ("alinhar_na_folha", self.alinhar_na_folha),
            ("centro_horizontal", self.centro_horizontal),
            ("centro_vertical", self.centro_vertical),
            ("margem_esquerda", self.margem_esquerda),
            ("margem_direita", self.margem_direita),
            ("topo_folha", self.topo_folha),
            ("base_folha", self.base_folha),
            ("layout_pagina", self.layout_pagina),
            ("margem_superior_cm", self.margem_superior_cm),
            ("margem_inferior_cm", self.margem_inferior_cm),
            ("margem_esquerda_cm", self.margem_esquerda_cm),
            ("margem_direita_cm", self.margem_direita_cm),
            ("mostrar_lateral", self.mostrar_lateral),
            ("ocultar_lateral", self.ocultar_lateral),
            ("posicao_lateral", self.posicao_lateral),
            ("lado_esquerdo", self.lado_esquerdo),
            ("lado_direito", self.lado_direito),
            ("cortar_imagem", self.cortar_imagem),
            ("confirmar_corte", self.confirmar_corte),
            ("cancelar_corte", self.cancelar_corte),
            ("brilho", self.brilho),
            ("contraste", self.contraste),
            ("saturacao", self.saturacao),
            ("preto_branco", self.preto_branco),
            ("transparencia", self.transparencia),
            ("sombra", self.sombra),
            ("voltar_original", self.voltar_original),
            ("propriedades", self.propriedades),
            ("posicao_x_cm", self.posicao_x_cm),
            ("posicao_y_cm", self.posicao_y_cm),
            ("dimensoes_px", self.dimensoes_px),
            ("rotacao_graus", self.rotacao_graus),
        ]
    }
}

/// Troca marcadores `{nome}` pelos valores numa passada só:
/// valor contendo `{erro}` não é reexpandido.
pub fn preencher(modelo: &str, valores: &[(&str, &str)]) -> String {
    let mut saida = String::with_capacity(modelo.len());
    let mut resto = modelo;
    while let Some(inicio) = resto.find('{') {
        saida.push_str(&resto[..inicio]);
        let depois = &resto[inicio + 1..];
        match depois.find('}') {
            Some(fim) => {
                let nome = &depois[..fim];
                match valores.iter().find(|(n, _)| *n == nome) {
                    Some((_, valor)) => saida.push_str(valor),
                    None => {
                        saida.push('{');
                        saida.push_str(nome);
                        saida.push('}');
                    }
                }
                resto = &depois[fim + 1..];
            }
            None => {
                saida.push_str(&resto[inicio..]);
                resto = "";
            }
        }
    }
    saida.push_str(resto);
    saida
}
