//! Ações: data, assinatura, imagem, salvar cópia e configurações.

use super::janela::{
    atualizar, detectar_pagina, flush_editor, retraduzir, status, Compartilhado, Selecao, Tela,
};
use bigpdfeditor::cifrado::{ErroCifrado, EscolhaProtecao, ProtecaoAplicada};
use bigpdfeditor::config::JeitoBarra;
use bigpdfeditor::idioma::{preencher, TODOS};
use bigpdfeditor::modelo::*;
use bigpdfeditor::pdf_copia::{ErroSalvar, OpcoesSalvar};
use bigpdfeditor::{assinatura, data, pdf_copia};
use gtk4::prelude::*;
use std::path::PathBuf;

// ---------------------------------------------------------------------
// Data, assinatura e imagem
// ---------------------------------------------------------------------

pub(super) fn inserir_data(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    let mut a = app.borrow_mut();
    if a.documento.is_none() {
        status(widgets, a.textos().abra_pdf_primeiro);
        return;
    }
    if !a
        .documento
        .as_ref()
        .map(|d| d.pode_preencher)
        .unwrap_or(false)
    {
        status(widgets, a.textos().pdf_nao_permite_alteracao);
        return;
    }
    let hoje = data::hoje(a.config.formato_data_em_uso());
    // Campo selecionado, senão o campo com rótulo de data, senão cria.
    let indice = match a.selecao {
        Selecao::Campo(i) => Some(i),
        _ => a
            .estado
            .campos
            .iter()
            .position(|c| c.pagina == a.pagina && rotulo_data(&c.rotulo)),
    };
    let provisorio = indice.is_some() && a.campo_provisorio == indice;
    if !provisorio {
        a.registrar();
    }
    match indice {
        Some(i) => {
            a.estado.campos[i].texto = hoje;
            a.selecao = Selecao::Campo(i);
        }
        None => {
            let formato = a.config.formato_padrao;
            let rotulo = a.textos().data_rotulo.to_string();
            let pagina = a.pagina;
            a.estado.campos.push(Campo {
                pagina,
                rotulo,
                area: Retangulo::new(56.0, 760.0, 160.0, 18.0),
                texto: hoje,
                formato,
            });
            a.selecao = Selecao::Campo(a.estado.campos.len() - 1);
        }
    }
    a.confirmar_provisorio();
    drop(a);
    atualizar(app, widgets);
    super::janela::focar_selecao(app, widgets);
}

/// Rótulo de data/assinatura nos idiomas principais (documento
/// pode estar em outra língua que a da interface).
fn rotulo_data(rotulo: &str) -> bool {
    let r = rotulo.to_lowercase();
    [
        "data",
        "date",
        "fecha",
        "datum",
        "дата",
        "日期",
        "日付",
        "التاريخ",
        "תאריך",
    ]
    .iter()
    .any(|p| r.contains(p))
}

fn rotulo_assinatura(rotulo: &str) -> bool {
    let r = rotulo.to_lowercase();
    [
        "assinatura",
        "signature",
        "firma",
        "unterschrift",
        "handtekening",
        "подпись",
        "签名",
        "署名",
        "التوقيع",
        "חתימה",
    ]
    .iter()
    .any(|p| r.contains(p))
}

fn ler_pixels(caminho: &PathBuf) -> Result<(u32, u32, Vec<u8>), String> {
    // Teto de 2000 px por lado: foto de celular como assinatura
    // não pode estourar a memória; na folha ela tem ~180 pt.
    let pixbuf = gtk4::gdk_pixbuf::Pixbuf::from_file_at_scale(caminho, 2000, 2000, true)
        .map_err(|e| e.to_string())?;
    let (largura, altura) = (pixbuf.width().max(0) as u32, pixbuf.height().max(0) as u32);
    let canais = pixbuf.n_channels() as usize;
    let passo = pixbuf.rowstride() as usize;
    let pixels = unsafe { pixbuf.pixels() };
    let capacidade = (largura as usize)
        .checked_mul(altura as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "imagem grande demais".to_string())?;
    let mut rgba = Vec::with_capacity(capacidade);
    for y in 0..altura as usize {
        for x in 0..largura as usize {
            let origem = y * passo + x * canais;
            let (r, g, b) = (pixels[origem], pixels[origem + 1], pixels[origem + 2]);
            let alfa = if canais >= 4 { pixels[origem + 3] } else { 255 };
            rgba.extend_from_slice(&[r, g, b, alfa]);
        }
    }
    Ok((largura, altura, rgba))
}

pub(super) fn inserir_assinatura(app: &Compartilhado, widgets: &Tela) {
    if app.borrow().documento.is_none() {
        status(widgets, app.borrow().textos().abra_pdf_primeiro);
        return;
    }
    if !app
        .borrow()
        .documento
        .as_ref()
        .map(|d| d.pode_preencher)
        .unwrap_or(false)
    {
        status(widgets, app.borrow().textos().pdf_nao_permite_alteracao);
        return;
    }
    let caminho = app.borrow().config.assinatura.clone();
    if caminho.is_empty() {
        status(widgets, app.borrow().textos().nenhuma_assinatura);
        abrir_configuracoes(app, widgets);
        return;
    }
    match ler_pixels(&PathBuf::from(&caminho)) {
        Ok((largura_px, altura_px, mut rgba)) => {
            assinatura::branco_para_transparente(&mut rgba);
            let mut a = app.borrow_mut();
            a.registrar();
            // Perto do campo Assinatura, se houver; senão no pé da página.
            let pagina = a.pagina;
            let base = a
                .estado
                .campos
                .iter()
                .find(|c| c.pagina == pagina && rotulo_assinatura(&c.rotulo))
                .map(|c| (c.area.x, c.area.y - 46.0))
                .unwrap_or((150.0, 700.0));
            let (largura_pag, altura_pag) = a.tamanho_pagina();
            let mut largura = 180.0_f64.min(largura_pag - 40.0);
            let mut altura = largura * altura_px as f64 / largura_px.max(1) as f64;
            if altura > altura_pag - 80.0 {
                altura = altura_pag - 80.0;
                largura = altura * largura_px as f64 / altura_px.max(1) as f64;
            }
            let base = (
                base.0.clamp(0.0, (largura_pag - largura).max(0.0)),
                base.1.clamp(0.0, (altura_pag - altura).max(0.0)),
            );
            a.estado.imagens.push(Imagem {
                pagina,
                area: Retangulo::new(base.0, base.1, largura, altura),
                largura_px,
                altura_px,
                rgba: rgba.into(),
                original: None,
                cobrir_original: None,
                substituir: false,
                apagada: false,
            });
            a.selecao = Selecao::Imagem(a.estado.imagens.len() - 1);
            drop(a);
            atualizar(app, widgets);
            status(widgets, app.borrow().textos().assinatura_colocada);
        }
        Err(erro) => status(
            widgets,
            &preencher(
                app.borrow().textos().nao_consegui_ler_imagem,
                &[("erro", &erro)],
            ),
        ),
    }
}

pub(super) fn escolher_imagem(app: &Compartilhado, widgets: &Tela) {
    if app.borrow().documento.is_none() {
        status(widgets, app.borrow().textos().abra_pdf_primeiro);
        return;
    }
    if !app
        .borrow()
        .documento
        .as_ref()
        .map(|d| d.pode_preencher)
        .unwrap_or(false)
    {
        status(widgets, app.borrow().textos().pdf_nao_permite_alteracao);
        return;
    }
    let dialogo = gtk4::FileChooserDialog::new(
        Some(app.borrow().textos().inserir_imagem),
        Some(&widgets.janela),
        gtk4::FileChooserAction::Open,
        &[
            (app.borrow().textos().cancelar, gtk4::ResponseType::Cancel),
            (app.borrow().textos().inserir, gtk4::ResponseType::Accept),
        ],
    );
    let filtro = gtk4::FileFilter::new();
    filtro.set_name(Some(app.borrow().textos().imagens));
    filtro.add_mime_type("image/png");
    filtro.add_mime_type("image/jpeg");
    dialogo.add_filter(&filtro);
    let app = app.clone();
    let widgets2 = widgets.clone();
    dialogo.connect_response(move |dialogo, resposta| {
        if resposta == gtk4::ResponseType::Accept {
            if let Some(caminho) = dialogo.file().and_then(|f| f.path()) {
                inserir_imagem(&app, &widgets2, caminho);
            }
        }
        dialogo.close();
    });
    dialogo.set_modal(true);
    dialogo.present();
}

fn inserir_imagem(app: &Compartilhado, widgets: &Tela, caminho: PathBuf) {
    match ler_pixels(&caminho) {
        Ok((largura_px, altura_px, rgba)) => {
            let mut a = app.borrow_mut();
            a.registrar();
            // Se uma imagem estava selecionada, esta substitui ela.
            let (area, cobrir, original, substituir) = match a.selecao {
                Selecao::Imagem(i) => {
                    let antiga = a.estado.imagens[i].clone();
                    a.estado.imagens[i].apagada = true;
                    let substituir = antiga.original.is_some();
                    (
                        antiga.area,
                        antiga.cobrir_original,
                        antiga.original,
                        substituir,
                    )
                }
                Selecao::ImagemOriginal(i) => {
                    let original = a.imagens_originais[i].clone();
                    let area = original.area;
                    let original = if original.recurso.is_empty() {
                        None
                    } else {
                        Some(original)
                    };
                    (area, Some(area), original, true)
                }
                _ => (
                    {
                        let (largura_pag, altura_pag) = a.tamanho_pagina();
                        let mut largura = 220.0_f64.min(largura_pag - 60.0);
                        let mut altura = largura * altura_px as f64 / largura_px.max(1) as f64;
                        if altura > altura_pag - 120.0 {
                            altura = altura_pag - 120.0;
                            largura = altura * largura_px as f64 / altura_px.max(1) as f64;
                        }
                        Retangulo::new(
                            ((largura_pag - largura) / 2.0).max(0.0),
                            ((altura_pag - altura) / 2.0).max(0.0),
                            largura,
                            altura,
                        )
                    },
                    None,
                    None,
                    false,
                ),
            };
            let pagina = a.pagina;
            a.estado.imagens.push(Imagem {
                pagina,
                area,
                largura_px,
                altura_px,
                rgba: rgba.into(),
                original,
                cobrir_original: cobrir,
                substituir,
                apagada: false,
            });
            a.selecao = Selecao::Imagem(a.estado.imagens.len() - 1);
            a.superficies_imagem.clear();
            drop(a);
            atualizar(app, widgets);
        }
        Err(erro) => status(
            widgets,
            &preencher(
                app.borrow().textos().nao_consegui_ler_imagem,
                &[("erro", &erro)],
            ),
        ),
    }
}

pub(super) fn apagar_imagem(app: &Compartilhado, widgets: &Tela) {
    let mut a = app.borrow_mut();
    match a.selecao {
        Selecao::Imagem(_) | Selecao::ImagemOriginal(_) => a.registrar(),
        _ => {
            status(widgets, a.textos().selecione_imagem_apagar);
            return;
        }
    }
    match a.selecao {
        Selecao::Imagem(i) => {
            if let Some(imagem) = a.estado.imagens.get_mut(i) {
                imagem.apagada = true;
            }
        }
        Selecao::ImagemOriginal(i) => {
            if let Some(original) = a.imagens_originais.get(i).cloned() {
                let area = original.area;
                a.estado.imagens.push(Imagem {
                    pagina: original.pagina,
                    area,
                    largura_px: 0,
                    altura_px: 0,
                    rgba: std::sync::Arc::from([] as [u8; 0]),
                    original: if original.recurso.is_empty() {
                        None
                    } else {
                        Some(original)
                    },
                    cobrir_original: Some(area),
                    substituir: false,
                    apagada: true,
                });
            }
        }
        _ => unreachable!(),
    }
    a.selecao = Selecao::Nenhuma;
    drop(a);
    atualizar(app, widgets);
}

// ---------------------------------------------------------------------
// Salvar cópia (em outra thread; a tela não trava)
// ---------------------------------------------------------------------

pub(super) fn escolher_salvar(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    if app.borrow().salvando {
        return;
    }
    let (caminho_original, pode, cifrado) = {
        let a = app.borrow();
        // Permissão pelo que o estado de fato faz (bloco editado
        // ou imagem original mexida exige modificar), igual ao
        // salvamento — modo Editar sem edição não bloqueia.
        let precisa_modificar = a.estado.blocos.iter().any(|b| b.foi_editado())
            || a.estado.imagens.iter().any(|i| i.original.is_some());
        let pode = match &a.documento {
            Some(doc) if precisa_modificar => doc.pode_modificar,
            Some(doc) => doc.pode_preencher,
            _ => false,
        };
        (a.caminho.clone(), pode, a.cifrado)
    };
    let Some(original) = caminho_original else {
        status(widgets, app.borrow().textos().abra_pdf_primeiro);
        return;
    };
    if !pode {
        status(widgets, app.borrow().textos().pdf_nao_permite_alteracao);
        return;
    }
    if cifrado {
        // Escolha clara antes de salvar: mesma senha ou sem senha.
        let app = app.clone();
        let widgets2 = widgets.clone();
        super::dialogos::escolher_protecao(&app.clone(), &widgets2.clone(), move |escolha| {
            escolher_destino(&app, &widgets2, original.clone(), escolha);
        });
        return;
    }
    escolher_destino(app, widgets, original, EscolhaProtecao::RecifrarMesmaSenha);
}

fn escolher_destino(
    app: &Compartilhado,
    widgets: &Tela,
    original: PathBuf,
    escolha: EscolhaProtecao,
) {
    let dialogo = gtk4::FileChooserDialog::new(
        Some(app.borrow().textos().salvar_copia),
        Some(&widgets.janela),
        gtk4::FileChooserAction::Save,
        &[
            (app.borrow().textos().cancelar, gtk4::ResponseType::Cancel),
            (
                app.borrow().textos().salvar_copia,
                gtk4::ResponseType::Accept,
            ),
        ],
    );
    let nome = original
        .file_stem()
        .map(|n| {
            format!(
                "{}{}.pdf",
                n.to_string_lossy(),
                app.borrow().textos().sufixo_copia
            )
        })
        .unwrap_or_else(|| format!("copia{}.pdf", app.borrow().textos().sufixo_copia));
    dialogo.set_current_name(&nome);
    let pasta_config = app.borrow().config.pasta_copia.clone();
    let pasta = if pasta_config.is_empty() {
        original.parent().map(|p| p.to_path_buf())
    } else {
        Some(PathBuf::from(pasta_config))
    };
    if let Some(pasta) = pasta {
        // Caminho relativo (abriu pelo terminal) vira absoluto,
        // senão a caixa abre sem pasta e mostra erro.
        let pasta = if pasta.is_absolute() {
            pasta
        } else {
            std::env::current_dir()
                .map(|atual| atual.join(&pasta))
                .unwrap_or(pasta)
        };
        let _ = dialogo.set_current_folder(Some(&gtk4::gio::File::for_path(pasta)));
    }
    let app = app.clone();
    let widgets2 = widgets.clone();
    dialogo.connect_response(move |dialogo, resposta| {
        if resposta == gtk4::ResponseType::Accept {
            if let Some(destino) = dialogo.file().and_then(|f| f.path()) {
                salvar_copia(&app, &widgets2, original.clone(), destino, escolha);
            }
        }
        dialogo.close();
    });
    dialogo.set_modal(true);
    dialogo.present();
}

fn salvar_copia(
    app: &Compartilhado,
    widgets: &Tela,
    original: PathBuf,
    destino: PathBuf,
    escolha: EscolhaProtecao,
) {
    flush_editor(app, widgets);
    app.borrow_mut().salvando = true;
    atualizar(app, widgets);
    // Garante que todas as páginas visitadas entraram no estado.
    detectar_pagina(app, None, true);
    let (estado, idioma, mut senha) = {
        let a = app.borrow();
        (
            a.estado.clone(),
            a.idioma,
            a.senha.as_ref().map(|s| s.copia()),
        )
    };
    // Permissão pelo que a cópia de fato faz.
    let modo = if estado.blocos.iter().any(|b| b.foi_editado())
        || estado.imagens.iter().any(|i| i.original.is_some())
    {
        Modo::Editar
    } else {
        Modo::Preencher
    };
    let textos = idioma.textos();
    status(widgets, textos.salvando_copia);
    let (envia, recebe) = std::sync::mpsc::channel();
    let (envia_progresso, recebe_progresso) = std::sync::mpsc::channel::<usize>();
    std::thread::spawn(move || {
        let ultimo = std::sync::atomic::AtomicUsize::new(usize::MAX);
        let progresso = std::sync::Arc::new(move |pagina: usize, total: usize| {
            let percentual = (pagina * 100).checked_div(total).unwrap_or(100);
            if ultimo.swap(percentual, std::sync::atomic::Ordering::Relaxed) != percentual {
                let _ = envia_progresso.send(percentual);
            }
        });
        let senha_texto = senha
            .as_ref()
            .and_then(|bytes| std::str::from_utf8(bytes).ok().map(|s| s.to_string()));
        let resultado = pdf_copia::salvar_copia_opcoes(
            &original,
            &destino,
            &estado,
            idioma,
            OpcoesSalvar {
                senha: senha_texto.as_deref(),
                modo,
                protecao: escolha,
                progresso: Some(progresso),
            },
        )
        .map(|relatorio| (destino, relatorio));
        // Senha zerada assim que o salvamento termina.
        if let Some(bytes) = &mut senha {
            for byte in bytes.iter_mut() {
                *byte = 0;
            }
        }
        let _ = envia.send(resultado);
    });
    let widgets = widgets.clone();
    let app = app.clone();
    gtk4::glib::timeout_add_local(std::time::Duration::from_millis(60), move || {
        // Andamento em arquivo grande: percentual no status.
        while let Ok(percentual) = recebe_progresso.try_recv() {
            status(
                &widgets,
                &format!("{} {percentual}%", textos.salvando_copia),
            );
        }
        match recebe.try_recv() {
            Ok(Ok((destino, relatorio))) => {
                {
                    let mut a = app.borrow_mut();
                    a.salvando = false;
                    a.alterado = false;
                }
                atualizar(&app, &widgets);
                // Confirmação curta; só aviso que protege entra
                // junto (assinatura digital, caractere sem fonte,
                // fonte que não pôde ir na cópia, senha da cópia).
                let mut mensagem = textos.copia_salva.to_string();
                for codigo in &relatorio.fontes {
                    let aviso = descrever_fonte(textos, codigo);
                    if !aviso.is_empty() {
                        mensagem.push(' ');
                        mensagem.push_str(&aviso);
                    }
                }
                if relatorio.assinatura_digital {
                    mensagem.push(' ');
                    mensagem.push_str(textos.assinatura_digital_aviso);
                }
                match relatorio.protecao_aplicada {
                    ProtecaoAplicada::Recifrada => {
                        mensagem = textos.copia_recifrada.to_string();
                    }
                    ProtecaoAplicada::RemovidaExplicita => {
                        mensagem = textos.copia_sem_senha.to_string();
                    }
                    ProtecaoAplicada::NaoCifrado => {}
                }
                let _ = destino;
                status(&widgets, &mensagem);
                gtk4::glib::ControlFlow::Break
            }
            Ok(Err(erro)) => {
                app.borrow_mut().salvando = false;
                atualizar(&app, &widgets);
                status(&widgets, &traduzir_erro_salvar(textos, &erro));
                gtk4::glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => gtk4::glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                app.borrow_mut().salvando = false;
                atualizar(&app, &widgets);
                gtk4::glib::ControlFlow::Break
            }
        }
    });
}

/// Aviso de fonte, se houver, no idioma da interface.
fn descrever_fonte(textos: &bigpdfeditor::idioma::Textos, codigo: &str) -> String {
    // Rotina de fonte não interessa a quem usa; só o aviso de
    // que algo não saiu como devia.
    match codigo.split('|').collect::<Vec<_>>().as_slice() {
        ["restrita", ..] => textos.fonte_restrita.to_string(),
        ["semfonte"] => textos.caractere_sem_fonte.to_string(),
        _ => String::new(),
    }
}

/// Erro de salvamento em linguagem clara, no idioma da tela:
/// permissão, senha e esquema não suportado são regra do
/// documento, e o texto diz isso sem jargão.
fn traduzir_erro_salvar(textos: &bigpdfeditor::idioma::Textos, erro: &ErroSalvar) -> String {
    match erro {
        ErroSalvar::Mensagem(mensagem) => mensagem.clone(),
        ErroSalvar::Cifrado(ErroCifrado::SemPermissao { .. }) => {
            textos.pdf_nao_permite_alteracao.to_string()
        }
        ErroSalvar::Cifrado(ErroCifrado::SemSenhaExigeDono) => {
            textos.sem_senha_exige_dono.to_string()
        }
        ErroSalvar::Cifrado(ErroCifrado::SenhaIncorreta) => textos.senha_incorreta.to_string(),
        ErroSalvar::Cifrado(ErroCifrado::SenhaNecessaria) => {
            textos.senha_necessaria_salvar.to_string()
        }
        ErroSalvar::Cifrado(ErroCifrado::NaoSuportado(motivo)) => {
            preencher(textos.protecao_nao_suportada, &[("motivo", motivo)])
        }
        ErroSalvar::Cifrado(ErroCifrado::Malformado(motivo)) => {
            preencher(textos.protecao_nao_suportada, &[("motivo", motivo)])
        }
        ErroSalvar::Cifrado(ErroCifrado::NaoCifrado) => textos.pdf_cifrado.to_string(),
    }
}

// ---------------------------------------------------------------------
// Configurações do programa (não do documento): Meus dados,
// Padrões e Programa. Acessível com ou sem PDF aberto.
// ---------------------------------------------------------------------

pub(super) fn abrir_configuracoes(app: &Compartilhado, widgets: &Tela) {
    let (config, textos) = {
        let a = app.borrow();
        (a.config.clone(), a.textos())
    };
    let janela = gtk4::Window::new();
    janela.set_title(Some(textos.configuracoes));
    janela.set_transient_for(Some(&widgets.janela));
    janela.set_modal(true);
    janela.set_default_size(520, 560);
    if app.borrow().idioma.direita_para_esquerda() {
        janela.set_direction(gtk4::TextDirection::Rtl);
    }

    let grade = gtk4::Grid::new();
    grade.set_row_spacing(8);
    grade.set_column_spacing(10);
    grade.set_margin_top(16);
    grade.set_margin_bottom(16);
    grade.set_margin_start(16);
    grade.set_margin_end(16);

    let linha = std::cell::Cell::new(0i32);
    macro_rules! grupo {
        ($titulo:expr) => {{
            let rotulo = gtk4::Label::new(Some($titulo));
            rotulo.set_xalign(0.0);
            rotulo.add_css_class("title-4");
            rotulo.set_margin_top(if linha.get() == 0 { 0 } else { 12 });
            grade.attach(&rotulo, 0, linha.get(), 2, 1);
            linha.set(linha.get() + 1);
        }};
    }
    grupo!(textos.grupo_meus_dados);
    let campo_texto = |rotulo: &str, valor: &str| -> gtk4::Entry {
        let entrada = gtk4::Entry::new();
        entrada.set_text(valor);
        entrada.set_hexpand(true);
        let etiqueta = gtk4::Label::new(Some(rotulo));
        etiqueta.set_xalign(0.0);
        etiqueta.set_wrap(true);
        grade.attach(&etiqueta, 0, linha.get(), 1, 1);
        grade.attach(&entrada, 1, linha.get(), 1, 1);
        linha.set(linha.get() + 1);
        entrada
    };
    let nome = campo_texto(textos.nome_guardado, &config.nome);
    let endereco = campo_texto(textos.endereco_guardado, &config.endereco);
    let telefone = campo_texto(textos.telefone_guardado, &config.telefone);
    let cidade = campo_texto(textos.cidade_guardada, &config.cidade);
    let assinatura = campo_texto(textos.imagem_assinatura, &config.assinatura);
    {
        // Seletor de arquivo ao lado do caminho (digitar caminho
        // na mão é difícil pra leigo).
        let escolher = gtk4::Button::with_label("…");
        escolher.set_tooltip_text(Some(textos.imagem_assinatura));
        grade.attach(&escolher, 2, 5, 1, 1);
        let assinatura2 = assinatura.clone();
        let janela_ref = janela.clone();
        let textos2 = textos;
        escolher.connect_clicked(move |_| {
            let dialogo = gtk4::FileChooserDialog::new(
                Some(textos2.imagem_assinatura),
                Some(&janela_ref),
                gtk4::FileChooserAction::Open,
                &[
                    (textos2.cancelar, gtk4::ResponseType::Cancel),
                    (textos2.abrir, gtk4::ResponseType::Accept),
                ],
            );
            let filtro = gtk4::FileFilter::new();
            filtro.set_name(Some(textos2.imagens));
            filtro.add_mime_type("image/png");
            filtro.add_mime_type("image/jpeg");
            dialogo.add_filter(&filtro);
            let assinatura3 = assinatura2.clone();
            dialogo.connect_response(move |dialogo, resposta| {
                if resposta == gtk4::ResponseType::Accept {
                    if let Some(caminho) = dialogo.file().and_then(|f| f.path()) {
                        assinatura3.set_text(&caminho.display().to_string());
                    }
                }
                dialogo.close();
            });
            dialogo.set_modal(true);
            dialogo.present();
        });
    }
    // Mostra o formato em uso; se era o padrão do idioma e não
    // mexer, continua padrão (acompanha troca de idioma).
    let nota = gtk4::Label::new(Some(textos.nota_config));
    nota.set_wrap(true);
    nota.set_xalign(0.0);
    grade.attach(&nota, 0, linha.get(), 2, 1);
    linha.set(linha.get() + 1);

    grupo!(textos.grupo_padroes);
    // Fonte/tamanho/cor padrão dos campos novos.
    let etiqueta_fonte = gtk4::Label::new(Some(textos.fonte_padrao_rotulo));
    etiqueta_fonte.set_xalign(0.0);
    grade.attach(&etiqueta_fonte, 0, linha.get(), 1, 1);
    let escolha_fonte =
        gtk4::DropDown::from_strings(&[textos.sem_serifa, textos.com_serifa, textos.mono]);
    escolha_fonte.set_selected(match config.formato_padrao.familia {
        Familia::SemSerifa => 0,
        Familia::ComSerifa => 1,
        Familia::Mono => 2,
    });
    grade.attach(&escolha_fonte, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
    let etiqueta_tamanho = gtk4::Label::new(Some(textos.tamanho_padrao_rotulo));
    etiqueta_tamanho.set_xalign(0.0);
    grade.attach(&etiqueta_tamanho, 0, linha.get(), 1, 1);
    let escolha_tamanho = gtk4::SpinButton::with_range(6.0, 72.0, 0.5);
    escolha_tamanho.set_value(config.formato_padrao.tamanho);
    grade.attach(&escolha_tamanho, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
    let etiqueta_cor = gtk4::Label::new(Some(textos.cor_padrao_rotulo));
    etiqueta_cor.set_xalign(0.0);
    grade.attach(&etiqueta_cor, 0, linha.get(), 1, 1);
    let escolha_cor = gtk4::ColorButton::new();
    escolha_cor.set_rgba(&gtk4::gdk::RGBA::new(
        config.formato_padrao.cor.r as f32,
        config.formato_padrao.cor.g as f32,
        config.formato_padrao.cor.b as f32,
        1.0,
    ));
    escolha_cor.set_halign(gtk4::Align::Start);
    grade.attach(&escolha_cor, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);

    let formato_mostrado = config.formato_data_em_uso().to_string();
    let formato_era_padrao = config.formato_data.trim().is_empty();
    let formato_data = campo_texto(textos.formato_data, &formato_mostrado);
    formato_data.set_tooltip_text(Some(textos.formato_data_dica));
    let pasta_copia = campo_texto(textos.pasta_copias, &config.pasta_copia);

    grupo!(textos.grupo_programa);
    // Idioma: automático ou um dos principais, nome na própria língua.
    let etiqueta_idioma = gtk4::Label::new(Some(textos.idioma));
    etiqueta_idioma.set_xalign(0.0);
    grade.attach(&etiqueta_idioma, 0, linha.get(), 1, 1);
    let mut opcoes: Vec<&str> = vec![textos.idioma_automatico];
    opcoes.extend(TODOS.iter().map(|i| i.nome_nativo()));
    let escolha_idioma = gtk4::DropDown::from_strings(&opcoes);
    escolha_idioma.set_selected(match config.idioma {
        None => 0,
        Some(idioma) => TODOS.iter().position(|i| *i == idioma).unwrap_or(0) as u32 + 1,
    });
    grade.attach(&escolha_idioma, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);

    let etiqueta_barra = gtk4::Label::new(Some(textos.barra_formatacao));
    etiqueta_barra.set_xalign(0.0);
    etiqueta_barra.set_wrap(true);
    grade.attach(&etiqueta_barra, 0, linha.get(), 1, 1);
    let barra_texto = gtk4::CheckButton::with_label(textos.barra_so_texto);
    let barra_fixa = gtk4::CheckButton::with_label(textos.barra_fixa);
    barra_fixa.set_group(Some(&barra_texto));
    match config.jeito_barra {
        JeitoBarra::SoNoTexto => barra_texto.set_active(true),
        JeitoBarra::FixaNoTopo => barra_fixa.set_active(true),
    }
    let caixa_barra = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    caixa_barra.append(&barra_texto);
    caixa_barra.append(&barra_fixa);
    grade.attach(&caixa_barra, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);

    let salvar = gtk4::Button::with_label(textos.salvar_configuracoes);
    salvar.add_css_class("suggested-action");
    grade.attach(&salvar, 0, linha.get(), 2, 1);

    // Rolagem se a janela ficar pequena ou o idioma for comprido.
    let rolagem = gtk4::ScrolledWindow::new();
    rolagem.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Automatic);
    rolagem.set_child(Some(&grade));

    let app2 = app.clone();
    let widgets2 = widgets.clone();
    let janela2 = janela.clone();
    salvar.connect_clicked(move |_| {
        let mut a = app2.borrow_mut();
        a.config.nome = nome.text().to_string();
        a.config.endereco = endereco.text().to_string();
        a.config.telefone = telefone.text().to_string();
        a.config.cidade = cidade.text().to_string();
        a.config.assinatura = assinatura.text().to_string();
        let formato_digitado = formato_data.text().to_string();
        a.config.formato_data = if formato_era_padrao && formato_digitado == formato_mostrado {
            String::new()
        } else {
            formato_digitado
        };
        a.config.pasta_copia = pasta_copia.text().to_string();
        a.config.formato_padrao.familia = match escolha_fonte.selected() {
            1 => Familia::ComSerifa,
            2 => Familia::Mono,
            _ => Familia::SemSerifa,
        };
        a.config.formato_padrao.tamanho = escolha_tamanho.value();
        let rgba = escolha_cor.rgba();
        a.config.formato_padrao.cor = Cor {
            r: rgba.red() as f64,
            g: rgba.green() as f64,
            b: rgba.blue() as f64,
        };
        a.config.jeito_barra = if barra_fixa.is_active() {
            JeitoBarra::FixaNoTopo
        } else {
            JeitoBarra::SoNoTexto
        };
        a.config.idioma = match escolha_idioma.selected() {
            0 => None,
            n => TODOS.get((n - 1) as usize).copied(),
        };
        a.idioma = a.config.idioma_em_uso();
        let resultado = a.config.salvar();
        let textos = a.textos();
        drop(a);
        // Aplica o idioma na hora, sem reabrir nem redesenhar a folha.
        retraduzir(&app2, &widgets2);
        atualizar(&app2, &widgets2);
        match resultado {
            Ok(()) => {
                status(&widgets2, textos.configuracoes_salvas);
                janela2.close();
            }
            // Não salvou: a janela fica aberta com o digitado,
            // em vez de fechar e perder tudo calado.
            Err(erro) => status(
                &widgets2,
                &preencher(textos.erro_salvar_config, &[("erro", &erro.to_string())]),
            ),
        }
    });

    janela.set_child(Some(&rolagem));
    janela.present();
}
