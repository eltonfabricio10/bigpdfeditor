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
    // Forma só selecionada (linha convertida sem mexer) e
    // imagem colocada nova são preenchimento; forma
    // inserida/mexida/apagada e imagem original mexida
    // exigem modificar. Campo excluído/margem não contam.
    let precisa_modificar = a.estado.blocos.iter().any(|b| b.foi_editado())
        || a.estado
            .formas
            .iter()
            .any(|f| f.original.is_none() || f.original_mexida() || f.apagada)
        || a.estado
            .imagens
            .iter()
            .any(|i| i.original.is_some() || i.substituir)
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
        || estado
            .formas
            .iter()
            .any(|f| f.original.is_none() || f.original_mexida() || f.apagada)
        || estado
            .imagens
            .iter()
            .any(|i| i.original.is_some() || i.substituir)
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

fn percentual_salvamento(pagina: usize, total: usize) -> usize {
    if total == 0 {
        100
    } else {
        ((pagina as u128 * 100 / total as u128).min(100)) as usize
    }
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
    super::super::janela::concluir_deteccoes_para_salvar(app);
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
            let percentual = percentual_salvamento(pagina, total);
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
        // Mostra apenas a atualização mais recente deste turno.
        if let Some(percentual) = recebe_progresso.try_iter().last() {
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
    super::super::janela::concluir_deteccoes_para_salvar(app);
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
            let percentual = percentual_salvamento(pagina, total);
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
        // Mostra apenas a atualização mais recente deste turno.
        if let Some(percentual) = recebe_progresso.try_iter().last() {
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

#[cfg(test)]
mod testes_percentual {
    use super::percentual_salvamento;

    #[test]
    fn progresso_limitado_sem_overflow() {
        assert_eq!(percentual_salvamento(0, 0), 100);
        assert_eq!(percentual_salvamento(1, 4), 25);
        assert_eq!(percentual_salvamento(usize::MAX, usize::MAX), 100);
        assert_eq!(percentual_salvamento(10, 2), 100);
    }
}
