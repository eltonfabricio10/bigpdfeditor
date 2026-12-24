//! Parte de `acoes.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::janela::{
    Compartilhado, Selecao, Tela, VistaDocumento, atualizar, detectar_pagina, flush_editor,
    recarregar_documento, retraduzir, status,
};
use super::*;
use bigpdfeditor::cifrado::{ErroCifrado, EscolhaProtecao, ProtecaoAplicada};
use bigpdfeditor::idioma::{TODOS, preencher};
use bigpdfeditor::modelo::{alinhar_na_folha as alinhar_na_folha_modelo, *};
use bigpdfeditor::pdf_copia::{ErroSalvar, OpcoesSalvar};
use bigpdfeditor::salvamento::{self, AvisoSalvar};
use bigpdfeditor::{assinatura, data};
use gtk4::prelude::*;
use std::path::PathBuf;

// ---------------------------------------------------------------------
// Salvar cópia (em outra thread; a tela não trava)
// ---------------------------------------------------------------------

/// (caminho, pode salvar, cifrado) pelo que o estado de fato
/// faz (bloco editado ou imagem original mexida exige
/// modificar), igual ao salvamento — modo Editar sem edição
/// não bloqueia. Vale pra cópia e pro original.
fn contexto_salvar(app: &Compartilhado) -> (Option<PathBuf>, bool, bool) {
    let a = app.borrow();
    let precisa_modificar = a.estado.blocos.iter().any(|b| b.foi_editado())
        || a.estado.imagens.iter().any(|i| i.original.is_some())
        || a.estado.paginas_alteradas(a.tamanhos_originais.len());
    let pode = match &a.documento {
        Some(doc) if precisa_modificar => doc.pode_modificar,
        Some(doc) => doc.pode_preencher,
        _ => false,
    };
    (a.caminho.clone(), pode, a.cifrado)
}

/// Modo pelo que o salvamento de fato faz.
fn modo_do_estado(estado: &Estado) -> Modo {
    if estado.blocos.iter().any(|b| b.foi_editado())
        || estado.imagens.iter().any(|i| i.original.is_some())
        || !estado.paginas.is_empty()
    {
        Modo::Editar
    } else {
        Modo::Preencher
    }
}

pub(in super::super) fn escolher_salvar(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    if app.borrow().salvando {
        return;
    }
    let (caminho_original, pode, cifrado) = contexto_salvar(app);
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
        super::super::dialogos::escolher_protecao(
            &app.clone(),
            &widgets2.clone(),
            false,
            move |escolha| {
                escolher_destino(&app, &widgets2, original.clone(), escolha);
            },
        );
        return;
    }
    escolher_destino(app, widgets, original, EscolhaProtecao::RecifrarMesmaSenha);
}

pub(in super::super) fn escolher_destino(
    app: &Compartilhado,
    widgets: &Tela,
    original: PathBuf,
    escolha: EscolhaProtecao,
) {
    let textos = app.borrow().textos();
    let nome = original
        .file_stem()
        .map(|n| format!("{}{}.pdf", n.to_string_lossy(), textos.sufixo_copia))
        .unwrap_or_else(|| format!("copia{}.pdf", textos.sufixo_copia));
    let pasta_config = app.borrow().config.pasta_copia.clone();
    let pasta = if pasta_config.is_empty() {
        original.parent().map(|p| p.to_path_buf())
    } else {
        Some(PathBuf::from(pasta_config))
    };
    let app2 = app.clone();
    let widgets2 = widgets.clone();
    let widgets3 = widgets.clone();
    super::super::dialogos::salvar_arquivo(
        &widgets.janela,
        textos.salvar_copia,
        textos.salvar_copia,
        &[(textos.documentos_pdf, &["application/pdf"])],
        pasta.as_deref(),
        &nome,
        move |destino| salvar_copia(&app2, &widgets2, original.clone(), destino, escolha),
        move |erro| status(&widgets3, &erro),
    );
}

pub(in super::super) fn salvar_copia(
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
    let (estado, idioma, mut senha, cifrado) = {
        let a = app.borrow();
        (
            a.estado.clone(),
            a.idioma,
            a.senha.as_ref().map(|s| s.copia()),
            a.cifrado,
        )
    };
    let modo = modo_do_estado(&estado);
    // Retrato do que foi pra thread: se a tela divergir dele
    // na conclusão, editou enquanto salvava e continua sujo.
    let retrato = estado.clone();
    let original_retrato = original.clone();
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
        // Um caminho por salvamento: edição simples de trecho
        // vai pelo PDFium (fonte subset preservada); preencher,
        // reflow, imagem, página e cifrado vão pelo escritor
        // atual. Ver `bigpdfeditor::salvamento`.
        let resultado = salvamento::salvar_copia(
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
            cifrado,
        )
        .map(|(relatorio, aviso, _caminho)| (destino, relatorio, aviso));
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
            Ok(Ok((destino, relatorio, aviso))) => {
                flush_editor(&app, &widgets);
                // Trocou de documento enquanto salvava: a
                // cópia saiu com o retrato, mas nada do
                // documento novo muda aqui.
                if app.borrow().caminho.as_ref() != Some(&original_retrato) {
                    app.borrow_mut().salvando = false;
                    atualizar(&app, &widgets);
                    return gtk4::glib::ControlFlow::Break;
                }
                // Editou enquanto a thread salvava: a cópia
                // saiu com o retrato, a tela continua suja —
                // nunca zerar calado.
                let mesmo = app.borrow().estado == retrato;
                {
                    let mut a = app.borrow_mut();
                    a.salvando = false;
                    if mesmo {
                        a.alterado = false;
                    } else {
                        a.alterado = true;
                        a.original_desatualizado = true;
                    }
                }
                atualizar(&app, &widgets);
                let _ = destino;
                if mesmo {
                    status(
                        &widgets,
                        &mensagem_resultado(
                            textos,
                            &relatorio.fontes,
                            relatorio.assinatura_digital,
                            relatorio.protecao_aplicada,
                            &aviso,
                            false,
                        ),
                    );
                } else {
                    status(&widgets, textos.editou_enquanto_salvava);
                }
                gtk4::glib::ControlFlow::Break
            }
            Ok(Err(erro)) => {
                if app.borrow().caminho.as_ref() == Some(&original_retrato) {
                    app.borrow_mut().salvando = false;
                    atualizar(&app, &widgets);
                    status(&widgets, &traduzir_erro_salvar(textos, &erro));
                }
                gtk4::glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => gtk4::glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                if app.borrow().caminho.as_ref() == Some(&original_retrato) {
                    app.borrow_mut().salvando = false;
                    atualizar(&app, &widgets);
                }
                gtk4::glib::ControlFlow::Break
            }
        }
    });
}

/// Confirmação curta do salvamento; só aviso que protege
/// entra junto (assinatura digital, caractere sem fonte,
/// fonte que não pôde ir, senha). `original` troca os textos
/// de cópia pelos do original.
fn mensagem_resultado(
    textos: &bigpdfeditor::idioma::Textos,
    fontes: &[String],
    assinatura_digital: bool,
    protecao: ProtecaoAplicada,
    aviso: &Option<AvisoSalvar>,
    original: bool,
) -> String {
    let mut mensagem = if original {
        textos.original_salvo
    } else {
        textos.copia_salva
    }
    .to_string();
    for codigo in fontes {
        let aviso = descrever_fonte(textos, codigo);
        if !aviso.is_empty() {
            mensagem.push(' ');
            mensagem.push_str(&aviso);
        }
    }
    if assinatura_digital {
        mensagem.push(' ');
        mensagem.push_str(textos.assinatura_digital_aviso);
    }
    // Letra fora da fonte original saiu na equivalente:
    // aviso curto, nunca silêncio.
    if let Some(AvisoSalvar::FonteEquivalente(letras)) = aviso {
        let letras: Vec<String> = letras.iter().map(|c| format!("'{c}'")).collect();
        mensagem.push(' ');
        mensagem.push_str(&preencher(
            textos.fonte_equivalente_aviso,
            &[("letras", &letras.join(", "))],
        ));
    }
    match protecao {
        ProtecaoAplicada::Recifrada => {
            mensagem = if original {
                textos.original_recifrado
            } else {
                textos.copia_recifrada
            }
            .to_string();
        }
        ProtecaoAplicada::RemovidaExplicita => {
            mensagem = if original {
                textos.original_sem_senha
            } else {
                textos.copia_sem_senha
            }
            .to_string();
        }
        ProtecaoAplicada::NaoCifrado => {}
    }
    mensagem
}

// ---------------------------------------------------------------------
// Salvar no original (confirmação → temporário → rename → recarrega)
// ---------------------------------------------------------------------

pub(in super::super) fn escolher_salvar_original(app: &Compartilhado, widgets: &Tela) {
    flush_editor(app, widgets);
    if app.borrow().salvando {
        return;
    }
    let (caminho_original, pode, cifrado) = contexto_salvar(app);
    let Some(original) = caminho_original else {
        status(widgets, app.borrow().textos().abra_pdf_primeiro);
        return;
    };
    if !pode {
        status(widgets, app.borrow().textos().pdf_nao_permite_alteracao);
        return;
    }
    let (desatualizado, impressao_esperada, textos) = {
        let a = app.borrow();
        (a.original_desatualizado, a.impressao_original, a.textos())
    };
    // Sem pendência contra o original: não reescreve à toa.
    // (Salvar cópia zera `alterado`, mas não isto.)
    if !desatualizado {
        status(widgets, textos.original_ja_salvo);
        return;
    }
    // Mudou no disco por fora desde a abertura: recusa antes
    // da confirmação, orientando cópia/reabrir.
    if let Some(esperada) = impressao_esperada
        && salvamento::impressao(&original) != Some(esperada)
    {
        status(widgets, textos.arquivo_mudou_no_disco);
        return;
    }
    let nome = original
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let app2 = app.clone();
    let widgets2 = widgets.clone();
    // Confirmação destrutiva, foco no Cancelar: sobrescrever
    // o original não tem desfazer.
    super::super::dialogos::confirmar(
        widgets,
        textos.salvar_original_titulo,
        &preencher(textos.salvar_original_texto, &[("nome", &nome)]),
        textos.salvar_original,
        textos.cancelar,
        move || {
            let app3 = app2.clone();
            let widgets3 = widgets2.clone();
            let original3 = original.clone();
            if cifrado {
                super::super::dialogos::escolher_protecao(
                    &app3.clone(),
                    &widgets3.clone(),
                    true,
                    move |escolha| {
                        executar_salvar_original(&app3, &widgets3, original3.clone(), escolha)
                    },
                );
            } else {
                executar_salvar_original(
                    &app3,
                    &widgets3,
                    original3,
                    EscolhaProtecao::RecifrarMesmaSenha,
                );
            }
        },
    );
}

fn executar_salvar_original(
    app: &Compartilhado,
    widgets: &Tela,
    original: PathBuf,
    escolha: EscolhaProtecao,
) {
    flush_editor(app, widgets);
    if app.borrow().salvando {
        return;
    }
    app.borrow_mut().salvando = true;
    atualizar(app, widgets);
    detectar_pagina(app, None, true);
    let (estado, idioma, mut senha, cifrado, impressao_esperada) = {
        let a = app.borrow();
        (
            a.estado.clone(),
            a.idioma,
            a.senha.as_ref().map(|s| s.copia()),
            a.cifrado,
            a.impressao_original,
        )
    };
    let modo = modo_do_estado(&estado);
    let retrato = estado.clone();
    let textos = idioma.textos();
    status(widgets, textos.salvando_original);
    let (envia, recebe) = std::sync::mpsc::channel();
    let (envia_progresso, recebe_progresso) = std::sync::mpsc::channel::<usize>();
    let original_thread = original.clone();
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
        // Escreve e valida no temporário; o rename só acontece
        // na conclusão, na thread da tela, depois de conferir
        // que ninguém editou enquanto salvava.
        let resultado = salvamento::preparar_salvar_original(
            &original_thread,
            &estado,
            idioma,
            OpcoesSalvar {
                senha: senha_texto.as_deref(),
                modo,
                protecao: escolha,
                progresso: Some(progresso),
            },
            cifrado,
            impressao_esperada,
        );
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
        while let Ok(percentual) = recebe_progresso.try_recv() {
            status(
                &widgets,
                &format!("{} {percentual}%", textos.salvando_original),
            );
        }
        match recebe.try_recv() {
            Ok(Ok(preparado)) => {
                flush_editor(&app, &widgets);
                // Trocou de documento enquanto salvava:
                // temporário fora, documento novo intocado.
                if app.borrow().caminho.as_ref() != Some(&original) {
                    preparado.descartar();
                    app.borrow_mut().salvando = false;
                    atualizar(&app, &widgets);
                    return gtk4::glib::ControlFlow::Break;
                }
                let mesmo = app.borrow().estado == retrato;
                if !mesmo {
                    // Editou enquanto salvava: temporário fora,
                    // original intacto, tela continua suja.
                    preparado.descartar();
                    {
                        let mut a = app.borrow_mut();
                        a.salvando = false;
                        a.alterado = true;
                        a.original_desatualizado = true;
                    }
                    atualizar(&app, &widgets);
                    status(&widgets, textos.editou_enquanto_salvava);
                    return gtk4::glib::ControlFlow::Break;
                }
                let fontes = preparado.relatorio.fontes.clone();
                let assinatura_digital = preparado.relatorio.assinatura_digital;
                let protecao = preparado.relatorio.protecao_aplicada;
                let aviso = preparado.aviso.clone();
                // Vista e senha da recarga, do momento da
                // conclusão (rolou durante o salvamento, fica
                // onde está). Sem senha escolhida limpa a
                // senha guardada; recifrado mantém a mesma.
                let vista = VistaDocumento {
                    pagina: app.borrow().pagina,
                    zoom: app.borrow().zoom,
                    rolagem: (
                        widgets.rolagem.hadjustment().value(),
                        widgets.rolagem.vadjustment().value(),
                    ),
                };
                let senha_recarregar = match escolha {
                    EscolhaProtecao::SemSenha => None,
                    EscolhaProtecao::RecifrarMesmaSenha => app
                        .borrow()
                        .senha
                        .as_ref()
                        .and_then(|s| String::from_utf8(s.copia()).ok()),
                };
                match salvamento::confirmar_salvar_original(preparado, idioma) {
                    Ok(_) => {
                        // Recarregar é obrigatório: o estado é
                        // delta contra o arquivo aberto. Só
                        // marcar limpo reaplicaria o delta.
                        if recarregar_documento(
                            &app,
                            &widgets,
                            original.clone(),
                            senha_recarregar,
                            vista,
                        ) {
                            status(
                                &widgets,
                                &mensagem_resultado(
                                    textos,
                                    &fontes,
                                    assinatura_digital,
                                    protecao,
                                    &aviso,
                                    true,
                                ),
                            );
                        } else {
                            // Salvou, mas a tela velha não pode
                            // fingir limpa: continua suja e a
                            // impressão velha faz o próximo
                            // salvar-no-original recusar até
                            // reabrir o arquivo.
                            {
                                let mut a = app.borrow_mut();
                                a.salvando = false;
                                a.alterado = true;
                                a.original_desatualizado = true;
                            }
                            atualizar(&app, &widgets);
                            let nome = original
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            status(
                                &widgets,
                                &format!(
                                    "{} {}",
                                    textos.original_salvo,
                                    preencher(
                                        textos.nao_consegui_abrir_pdf,
                                        &[("mensagem", &nome)]
                                    )
                                ),
                            );
                        }
                    }
                    Err(erro) => {
                        app.borrow_mut().salvando = false;
                        atualizar(&app, &widgets);
                        status(&widgets, &traduzir_erro_salvar(textos, &erro));
                    }
                }
                gtk4::glib::ControlFlow::Break
            }
            Ok(Err(erro)) => {
                if app.borrow().caminho.as_ref() == Some(&original) {
                    app.borrow_mut().salvando = false;
                    atualizar(&app, &widgets);
                    status(&widgets, &traduzir_erro_salvar(textos, &erro));
                }
                gtk4::glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => gtk4::glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                if app.borrow().caminho.as_ref() == Some(&original) {
                    app.borrow_mut().salvando = false;
                    atualizar(&app, &widgets);
                }
                gtk4::glib::ControlFlow::Break
            }
        }
    });
}

/// Aviso de fonte, se houver, no idioma da interface.
pub(in super::super) fn descrever_fonte(
    textos: &bigpdfeditor::idioma::Textos,
    codigo: &str,
) -> String {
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
pub(in super::super) fn traduzir_erro_salvar(
    textos: &bigpdfeditor::idioma::Textos,
    erro: &ErroSalvar,
) -> String {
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

pub(in super::super) fn abrir_configuracoes(app: &Compartilhado, widgets: &Tela) {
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
        ($titulo:expr_2021) => {{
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
            let assinatura3 = assinatura2.clone();
            super::super::dialogos::abrir_arquivo(
                &janela_ref,
                textos2.imagem_assinatura,
                textos2.abrir,
                &[(textos2.imagens, &["image/png", "image/jpeg"])],
                None,
                move |caminho| {
                    assinatura3.set_text(&caminho.display().to_string());
                },
                |_| {},
            );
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
    // Cor padrão dos campos novos (fonte/tamanho herdam do PDF).
    let etiqueta_cor = gtk4::Label::new(Some(textos.cor_padrao_rotulo));
    etiqueta_cor.set_xalign(0.0);
    grade.attach(&etiqueta_cor, 0, linha.get(), 1, 1);
    let escolha_cor = gtk4::ColorDialogButton::new(Some(gtk4::ColorDialog::new()));
    escolha_cor.set_rgba(&gtk4::gdk::RGBA::new(
        config.formato_padrao.cor.r as f32,
        config.formato_padrao.cor.g as f32,
        config.formato_padrao.cor.b as f32,
        1.0,
    ));
    escolha_cor.set_halign(gtk4::Align::Start);
    grade.attach(&escolha_cor, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);

    // Formato da data: lista pronta com exemplo de hoje.
    // Primeiro item é o padrão do idioma (salva vazio).
    // Formato guardado fora da lista entra como item, sem perder.
    const FORMATOS_DATA: [&str; 7] = [
        "dd/mm/aaaa",
        "dd/mm/aa",
        "dd-mm-aaaa",
        "dd.mm.aaaa",
        "aaaa-mm-dd",
        "mm/dd/aaaa",
        "aaaa/mm/dd",
    ];
    let mut valores_data: Vec<String> = vec![String::new()];
    valores_data.extend(FORMATOS_DATA.iter().map(|f| f.to_string()));
    let guardado = config.formato_data.trim().to_string();
    if !guardado.is_empty() && !valores_data.contains(&guardado) {
        valores_data.push(guardado.clone());
    }
    let rotulos_data: Vec<String> = valores_data
        .iter()
        .map(|f| {
            if f.is_empty() {
                format!(
                    "{} ({})",
                    textos.padrao_idioma,
                    bigpdfeditor::data::hoje(config.formato_data_em_uso())
                )
            } else {
                format!("{} ({})", f, bigpdfeditor::data::hoje(f))
            }
        })
        .collect();
    let etiqueta_data = gtk4::Label::new(Some(textos.formato_data));
    etiqueta_data.set_xalign(0.0);
    etiqueta_data.set_wrap(true);
    grade.attach(&etiqueta_data, 0, linha.get(), 1, 1);
    let escolha_data =
        gtk4::DropDown::from_strings(&rotulos_data.iter().map(|r| r.as_str()).collect::<Vec<_>>());
    escolha_data.set_selected(
        valores_data
            .iter()
            .position(|f| *f == guardado)
            .unwrap_or(0) as u32,
    );
    grade.attach(&escolha_data, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);

    // Pasta das cópias: por padrão, mesma do original (vazio).
    // Desmarcar só libera o seletor; abrir é no botão.
    let linha_pasta = linha.get();
    let pasta_copia = campo_texto(textos.pasta_copias, &config.pasta_copia);
    let mesma_pasta = gtk4::CheckButton::with_label(textos.mesma_pasta_original);
    mesma_pasta.set_active(config.pasta_copia.trim().is_empty());
    grade.attach(&mesma_pasta, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
    let escolher_pasta = gtk4::Button::with_label(textos.escolher);
    grade.attach(&escolher_pasta, 2, linha_pasta, 1, 1);
    let aplicar_mesma = std::rc::Rc::new({
        let pasta = pasta_copia.clone();
        let botao = escolher_pasta.clone();
        move |mesma: bool| {
            pasta.set_sensitive(!mesma);
            botao.set_sensitive(!mesma);
        }
    });
    aplicar_mesma(mesma_pasta.is_active());
    {
        let pasta2 = pasta_copia.clone();
        let janela_ref = janela.clone();
        let textos2 = textos;
        let mesma2 = mesma_pasta.clone();
        let aplicar2 = aplicar_mesma.clone();
        let abrir_seletor = std::rc::Rc::new(move || {
            let atual = pasta2.text().to_string();
            let inicial = {
                let caminho = std::path::PathBuf::from(atual.trim());
                if caminho.is_dir() {
                    caminho
                } else {
                    gtk4::glib::home_dir()
                }
            };
            let pasta3 = pasta2.clone();
            let pasta4 = pasta2.clone();
            let mesma3 = mesma2.clone();
            let aplicar3 = aplicar2.clone();
            super::super::dialogos::escolher_pasta(
                &janela_ref,
                textos2.pasta_copias,
                textos2.escolher,
                Some(&inicial),
                move |caminho| {
                    pasta3.set_text(&caminho.display().to_string());
                },
                move || {
                    // Cancelou sem pasta: volta pra mesma do
                    // original, sem estado quebrado.
                    if pasta4.text().trim().is_empty() {
                        mesma3.set_active(true);
                        aplicar3(true);
                    }
                },
            );
        });
        let abrir2 = abrir_seletor.clone();
        escolher_pasta.connect_clicked(move |_| abrir2());
        // Desmarcar NÃO abre diálogo (decisão do Elton):
        // primeiro desativa, depois clica no seletor quando
        // quiser. Cancelar o seletor sem pasta volta pra
        // mesma do original (callback acima).
        mesma_pasta.connect_toggled(move |caixa| {
            aplicar_mesma(caixa.is_active());
        });
    }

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
    // Posição da barra lateral: esquerda ou direita, na hora.
    let etiqueta_lateral = gtk4::Label::new(Some(textos.posicao_lateral));
    etiqueta_lateral.set_xalign(0.0);
    grade.attach(&etiqueta_lateral, 0, linha.get(), 1, 1);
    let escolha_lateral =
        gtk4::DropDown::from_strings(&[textos.lado_direito, textos.lado_esquerdo]);
    escolha_lateral.set_selected(if config.painel_esquerda { 1 } else { 0 });
    grade.attach(&escolha_lateral, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
    // Tema: automático segue o sistema; troca vale na hora.
    let etiqueta_tema = gtk4::Label::new(Some(textos.tema));
    etiqueta_tema.set_xalign(0.0);
    grade.attach(&etiqueta_tema, 0, linha.get(), 1, 1);
    let escolha_tema = gtk4::DropDown::from_strings(&[
        textos.idioma_automatico,
        textos.tema_claro,
        textos.tema_escuro,
    ]);
    escolha_tema.set_selected(match config.tema {
        bigpdfeditor::config::Tema::Automatico => 0,
        bigpdfeditor::config::Tema::Claro => 1,
        bigpdfeditor::config::Tema::Escuro => 2,
    });
    grade.attach(&escolha_tema, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
    {
        let app_tema = app.clone();
        escolha_tema.connect_selected_notify(move |escolha| {
            let tema = match escolha.selected() {
                1 => bigpdfeditor::config::Tema::Claro,
                2 => bigpdfeditor::config::Tema::Escuro,
                _ => bigpdfeditor::config::Tema::Automatico,
            };
            super::super::icones::aplicar_tema(tema);
            let mut a = app_tema.borrow_mut();
            a.config.tema = tema;
            let _ = a.config.salvar();
        });
    }

    // Barra de menu clássica no topo, no lugar do botão menu.
    let barra_classica = gtk4::CheckButton::with_label(textos.mostrar_barra_classica);
    barra_classica.set_active(config.barra_classica);
    grade.attach(&barra_classica, 0, linha.get(), 2, 1);
    linha.set(linha.get() + 1);

    // Memória de padrões: só tipos de detecção aprendidos,
    // sem conteúdo de documento; apagar é um clique.
    let etiqueta_memoria = gtk4::Label::new(Some(textos.memoria_padroes));
    etiqueta_memoria.set_xalign(0.0);
    etiqueta_memoria.set_wrap(true);
    grade.attach(&etiqueta_memoria, 0, linha.get(), 1, 1);
    let apagar_memoria = gtk4::Button::with_label(textos.apagar_memoria_padroes);
    apagar_memoria
        .set_sensitive(!bigpdfeditor::memoria_padroes::MemoriaPadroes::carregar().vazia());
    grade.attach(&apagar_memoria, 1, linha.get(), 1, 1);
    linha.set(linha.get() + 1);
    {
        let widgets_memoria = widgets.clone();
        let textos_memoria = textos;
        apagar_memoria.connect_clicked(move |botao| {
            if bigpdfeditor::memoria_padroes::MemoriaPadroes::apagar().is_ok() {
                botao.set_sensitive(false);
                status(&widgets_memoria, textos_memoria.memoria_padroes_apagada);
            }
        });
    }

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
        a.config.formato_data = valores_data
            .get(escolha_data.selected() as usize)
            .cloned()
            .unwrap_or_default();
        a.config.pasta_copia = if mesma_pasta.is_active() {
            String::new()
        } else {
            pasta_copia.text().to_string()
        };
        let rgba = escolha_cor.rgba();
        a.config.formato_padrao.cor = Cor {
            r: rgba.red() as f64,
            g: rgba.green() as f64,
            b: rgba.blue() as f64,
        };
        // Cor nova vale já nos campos ainda vazios do
        // documento aberto; campo preenchido não muda.
        let cor_nova = a.config.formato_padrao.cor;
        for campo in a.estado.campos.iter_mut() {
            if campo.texto.trim().is_empty() {
                campo.formato.cor = cor_nova;
            }
        }
        a.config.idioma = match escolha_idioma.selected() {
            0 => None,
            n => TODOS.get((n - 1) as usize).copied(),
        };
        a.config.painel_esquerda = escolha_lateral.selected() == 1;
        a.config.barra_classica = barra_classica.is_active();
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
