//! Parte de `janela.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::super::acoes::{
    abrir_configuracoes, alinhar_na_folha, apagar_forma, apagar_imagem, apagar_pagina,
    duplicar_pagina, escolher_imagem, escolher_salvar, girar_imagem, girar_pagina,
    inserir_assinatura, inserir_data, inserir_forma, inserir_pagina_branco, tamanho_imagem_cm,
};
use super::super::barra::{AcaoBarra, Barra, ContextoPainel, PainelExtras, RECUO_PT};
use super::super::clique::{atualizar_arrasto, clicar_folha, comecar_arrasto, proximo_campo};
use super::super::dialogos::{
    abrir_com_confirmacao, confirmar_fechamento, confirmar_saida, pedir_senha,
};
use super::super::tela::{desenhar, deslocamento_em, guardar_cache, renderizar_pagina};
use super::*;
use super::{icones, motor};
use bigpdfeditor::config::Config;
use bigpdfeditor::historico::Historico;
use bigpdfeditor::idioma::{Idioma, Textos, preencher};
use bigpdfeditor::memoria_padroes::MemoriaPadroes;
use bigpdfeditor::modelo::*;
use bigpdfeditor::{deteccao, deteccao_pdf, reflow};
use gtk4::cairo;
use gtk4::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;

// ---------------------------------------------------------------------
// Abrir documento e detectar campos/blocos da página
// ---------------------------------------------------------------------

pub(in super::super) fn escolher_abrir(app: &Compartilhado, widgets: &Tela) {
    let textos = app.borrow().textos();
    let titulo = textos
        .abrir_pdf_dica
        .split(" (")
        .next()
        .unwrap_or("PDF")
        .trim()
        .to_string();
    let pasta = app
        .borrow()
        .caminho
        .as_ref()
        .and_then(|c| c.parent().map(|p| p.to_path_buf()));
    let app2 = app.clone();
    let widgets2 = widgets.clone();
    let app3 = app.clone();
    let widgets3 = widgets.clone();
    super::super::dialogos::abrir_arquivo(
        &widgets.janela,
        &titulo,
        textos.abrir,
        &[(textos.documentos_pdf, &["application/pdf"])],
        pasta.as_deref(),
        move |caminho| abrir_com_confirmacao(&app2, &widgets2, caminho),
        move |erro| {
            status(
                &widgets3,
                &preencher(
                    app3.borrow().textos().nao_consegui_abrir_pdf,
                    &[("mensagem", &erro)],
                ),
            )
        },
    );
}

pub(in super::super) fn abrir_documento(app: &Compartilhado, widgets: &Tela, caminho: PathBuf) {
    abrir_documento_senha(app, widgets, caminho, None);
}

pub(in super::super) fn abrir_documento_senha(
    app: &Compartilhado,
    widgets: &Tela,
    caminho: PathBuf,
    senha: Option<String>,
) {
    abrir_documento_vista(app, widgets, caminho, senha, None);
}

/// Vista a preservar na recarga pós-salvar-no-original:
/// página, zoom e rolagem (horizontal, vertical) em px.
pub(in super::super) struct VistaDocumento {
    pub(in super::super) pagina: usize,
    pub(in super::super) zoom: f64,
    pub(in super::super) rolagem: (f64, f64),
}

/// Recarrega o documento do disco preservando a vista. É
/// obrigatório depois de salvar no original: o estado é um
/// delta contra o arquivo aberto — manter a tela velha e só
/// marcar limpo reaplicaria o delta no próximo salvamento
/// (preenchimento duplicado etc.). Seleção e histórico
/// nascem limpos, como numa abertura. Devolve se recarregou;
/// falhando, a tela antiga fica (quem chamou avisa).
pub(in super::super) fn recarregar_documento(
    app: &Compartilhado,
    widgets: &Tela,
    caminho: PathBuf,
    senha: Option<String>,
    vista: VistaDocumento,
) -> bool {
    abrir_documento_vista(app, widgets, caminho, senha, Some(vista))
}

fn abrir_documento_vista(
    app: &Compartilhado,
    widgets: &Tela,
    caminho: PathBuf,
    senha: Option<String>,
    vista: Option<VistaDocumento>,
) -> bool {
    match motor::Documento::abrir_com_senha(&caminho, senha.as_deref()) {
        Ok(documento) => {
            let paginas = documento.paginas;
            let (pode_modificar, pode_preencher) =
                (documento.pode_modificar, documento.pode_preencher);
            let tamanhos: Vec<(f64, f64)> =
                (0..paginas).map(|i| documento.tamanho_pagina(i)).collect();
            invalidar_buffer_editor(widgets);
            let mut a = app.borrow_mut();
            a.limpar_fontes_tela();
            a.tamanhos_originais = tamanhos.clone();
            a.tamanhos = tamanhos;
            a.documento = Some(documento);
            a.caminho = Some(caminho.clone());
            a.estado = Estado::default();
            a.historico.limpar();
            a.pagina = vista
                .as_ref()
                .map(|v| v.pagina.min(paginas.saturating_sub(1)))
                .unwrap_or(0);
            // Reset único: corte/inserção/edição do
            // documento anterior não vazam pra este.
            a.limpar_interacao();
            a.paginas_detectadas.clear();
            a.detectando.clear();
            a.imagens_originais.clear();
            a.cache.clear();
            a.cache_ordem.clear();
            a.superficies_imagem.clear();
            a.superficies_imagem_ordem.clear();
            a.retrato_pendente = false;
            a.alterado = false;
            a.original_desatualizado = false;
            a.impressao_original = bigpdfeditor::salvamento::impressao(&caminho);
            a.salvando = false;
            // Senha fica só em memória (zerada ao trocar/fechar);
            // cifrado/caminhos a detecção confirma já já. Na
            // recarga sem senha, senha/cifrado nascem limpos;
            // recifrado mantém a mesma senha.
            a.senha = senha.map(SenhaGuardada::nova);
            a.cifrado = false;
            a.caminhos.clear();
            match &vista {
                // Recarga: mesmo zoom de antes (clamp de
                // segurança), rolagem restaurada abaixo.
                Some(vista) => a.zoom = vista.zoom.clamp(0.3, 4.0),
                // Abertura: zoom que cabe na janela e rolagem
                // no começo da folha.
                None => {
                    let (largura_pag, _) = a.tamanho_pagina();
                    let largura_janela = widgets.janela.width().max(700) as f64;
                    a.zoom = ((largura_janela - 80.0) / largura_pag).clamp(0.3, 1.0);
                }
            }
            drop(a);
            if vista.is_none() {
                widgets.rolagem.hadjustment().set_value(0.0);
                widgets.rolagem.vadjustment().set_value(0.0);
            }
            let detectando = detectar_pagina(app, Some(widgets), false);
            atualizar(app, widgets);
            if let Some(vista) = &vista {
                // Rolagem de volta, presa nos limites do
                // documento novo (página pode ter sumido).
                let (conteudo_x, conteudo_y) = app.borrow().tamanho_conteudo();
                let hadj = widgets.rolagem.hadjustment();
                let vadj = widgets.rolagem.vadjustment();
                hadj.set_upper(conteudo_x.max(hadj.page_size()));
                vadj.set_upper(conteudo_y.max(vadj.page_size()));
                hadj.set_value(vista.rolagem.0.clamp(
                    hadj.lower(),
                    (hadj.upper() - hadj.page_size()).max(hadj.lower()),
                ));
                vadj.set_value(vista.rolagem.1.clamp(
                    vadj.lower(),
                    (vadj.upper() - vadj.page_size()).max(vadj.lower()),
                ));
            }
            pre_renderizar_vizinhas(app, widgets);
            // Recarga: o status final é de quem salvou
            // ("salvo no original" + avisos), não o de abertura.
            if vista.is_none() {
                let nome = caminho
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let textos = app.borrow().textos();
                let modelo = if detectando {
                    textos.detectando_pagina
                } else if !pode_modificar && !pode_preencher {
                    textos.pdf_sem_permissao
                } else {
                    textos.pdf_aberto
                };
                let mensagem = preencher(
                    modelo,
                    &[("nome", &nome), ("paginas", &paginas.to_string())],
                );
                status(
                    widgets,
                    &(if paginas == 1 {
                        mensagem
                            .replace("1 páginas", "1 página")
                            .replace("1 pages", "1 page")
                    } else {
                        mensagem
                    }),
                );
            }
            true
        }
        Err(erro) => {
            if vista.is_some() {
                // Recarga falhou: não pede senha nem mexe na
                // tela velha; quem chamou avisa que salvou mas
                // precisa reabrir, sem marcar limpo.
                return false;
            }
            let protegido = {
                let e = erro.to_lowercase();
                e.contains("password") || e.contains("encrypted") || e.contains("senha")
            };
            if protegido && senha.is_none() {
                pedir_senha(app, widgets, caminho);
            } else if protegido {
                status(widgets, app.borrow().textos().senha_incorreta);
                pedir_senha(app, widgets, caminho);
            } else if erro.contains("libpdfium") {
                // Biblioteca do motor faltando: erro curto e
                // claro do próprio motor, sem crash nem jargão.
                status(widgets, &erro);
            } else {
                status(
                    widgets,
                    &preencher(
                        app.borrow().textos().nao_consegui_abrir_pdf,
                        &[("mensagem", &erro)],
                    ),
                );
            }
            false
        }
    }
}

/// Acima disto a detecção roda noutra thread: carregar a
/// estrutura de um PDF escaneado de 182 MB levava ~1 s com a
/// janela congelada; a página já aparece e os campos chegam.
pub(in super::super) const LIMITE_DETECCAO_SYNC: u64 = 16 * 1024 * 1024;

/// Detecta campos/caixinhas/blocos/imagens da página atual, uma
/// vez. Devolve `true` se foi pra outra thread (status de
/// "detectando" é de quem chamou). `forcar_sync` é pro salvar,
/// que precisa do estado completo antes de escrever a cópia.
pub(in super::super) fn detectar_pagina(
    app: &Compartilhado,
    widgets: Option<&Tela>,
    forcar_sync: bool,
) -> bool {
    let pagina = app.borrow().pagina;
    detectar_pagina_em(app, widgets, pagina, forcar_sync)
}

/// Completa a página atual e as detecções em andamento antes de
/// capturar o estado para salvar. Resultados assíncronos posteriores
/// são ignorados por aplicar_deteccao se a página já foi detectada.
pub(in super::super) fn concluir_deteccoes_para_salvar(app: &Compartilhado) {
    let paginas = {
        let a = app.borrow();
        let mut paginas: Vec<_> = a.detectando.iter().copied().collect();
        paginas.push(a.pagina);
        paginas.sort_unstable();
        paginas.dedup();
        paginas
    };
    for pagina in paginas {
        detectar_pagina_em(app, None, pagina, true);
    }
}

pub(in super::super) fn detectar_pagina_em(
    app: &Compartilhado,
    widgets: Option<&Tela>,
    pagina: usize,
    forcar_sync: bool,
) -> bool {
    let (
        pagina,
        origem,
        rotacao,
        tamanho_origem,
        trechos,
        largura,
        imagens_motor,
        formato,
        caminho,
        senha,
    ) = {
        let mut a = app.borrow_mut();
        if a.documento.is_none() || a.paginas_detectadas.contains(&pagina) {
            return false;
        }
        if a.detectando.contains(&pagina) && !forcar_sync {
            return true;
        }
        // Página final -> original; em branco não detecta nada.
        let (origem, rotacao) = match a.estado.paginas.get(pagina) {
            Some(doc) => match doc.origem {
                Some(origem) => (origem, doc.rotacao),
                None => {
                    a.paginas_detectadas.insert(pagina);
                    return false;
                }
            },
            None => (pagina, 0),
        };
        let documento = a.documento.as_ref().unwrap();
        // Linhas e blocos nascem dos trechos do PDFium, com a
        // fonte real de cada um; a detecção nossa de campo
        // desenhado/caixinha/dois-pontos roda por cima disso.
        let trechos = documento.trechos(origem);
        (
            pagina,
            origem,
            rotacao,
            documento.tamanho_pagina(origem),
            trechos,
            documento.tamanho_pagina(origem).0,
            documento.imagens(origem),
            a.config.formato_padrao.clone(),
            a.caminho.clone(),
            a.senha.as_ref().map(|s| s.copia()),
        )
    };
    // Marcadores da cópia atual antes das linhas: bloco
    // redesenhado sobre a vizinha não a apaga como cobertura
    // antiga (mesmo começo, largura ±25%). A mesma leitura
    // aplica os marcadores nos blocos depois.
    let marcadores = {
        let senha_texto = senha
            .as_ref()
            .and_then(|b| std::str::from_utf8(b).ok().map(|s| s.to_string()));
        caminho
            .as_ref()
            .map(|caminho| deteccao_pdf::marcadores_pagina(caminho, senha_texto.as_deref(), origem))
            .unwrap_or_default()
    };
    let marcados: Vec<(String, Option<Retangulo>)> = marcadores
        .iter()
        .map(|m| (m.texto.clone(), m.area))
        .collect();
    let linhas = bigpdfeditor::pdfium::linhas_de_trechos_marcados(&trechos, &marcados);
    // Memória de padrões: aprende com a repetição desta
    // página (só o tipo do padrão, sem conteúdo) e já
    // reaproveita na detecção dela e dos próximos arquivos.
    let mut padroes = MemoriaPadroes::carregar();
    for padrao in deteccao::padroes_confirmados(&linhas) {
        padroes.registrar(padrao);
    }
    let grande = caminho
        .as_ref()
        .and_then(|c| std::fs::metadata(c).ok())
        .map(|m| m.len() > LIMITE_DETECCAO_SYNC)
        .unwrap_or(false);
    if grande
        && !forcar_sync
        && let (Some(caminho), Some(widgets)) = (caminho.clone(), widgets)
    {
        app.borrow_mut().detectando.insert(pagina);
        let padroes = padroes.clone();
        let marcadores = marcadores.clone();
        let (envia, recebe) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut senha = senha;
            let senha_texto = senha
                .as_ref()
                .and_then(|b| std::str::from_utf8(b).ok().map(|s| s.to_string()));
            let mut blocos =
                deteccao::blocos_com_padroes_largura(origem, &linhas, largura, &padroes);
            let mut detectados = deteccao_pdf::detectar_completo_com_padroes(
                &caminho,
                senha_texto.as_deref(),
                origem,
                &linhas,
                largura,
                formato,
                &mut blocos,
                &padroes,
            );
            bigpdfeditor::pdfium::aplicar_fonte_real(&mut blocos, &trechos);
            deteccao_pdf::aplicar_marcadores(&mut blocos, &marcadores, origem);
            bigpdfeditor::pdfium::ajustar_caixinhas(&mut detectados.caixinhas, &trechos);
            transformar_deteccao(
                &mut detectados,
                &mut blocos,
                pagina,
                rotacao,
                tamanho_origem,
            );
            if let Some(bytes) = &mut senha {
                for byte in bytes.iter_mut() {
                    *byte = 0;
                }
            }
            let _ = envia.send((caminho, detectados, blocos));
        });
        let app = app.clone();
        let widgets = widgets.clone();
        gtk4::glib::timeout_add_local(std::time::Duration::from_millis(60), move || {
            match recebe.try_recv() {
                Ok((caminho, detectados, blocos)) => {
                    let atual = {
                        let mut a = app.borrow_mut();
                        a.detectando.remove(&pagina);
                        if a.caminho.as_ref() == Some(&caminho) {
                            let imagens_motor: Vec<Retangulo> = imagens_motor
                                .iter()
                                .map(|area| {
                                    girar_retangulo(
                                        *area,
                                        tamanho_origem.0,
                                        tamanho_origem.1,
                                        rotacao,
                                    )
                                })
                                .collect();
                            aplicar_deteccao(&mut a, pagina, detectados, blocos, &imagens_motor);
                            a.pagina == pagina
                        } else {
                            false
                        }
                    };
                    atualizar(&app, &widgets);
                    if atual {
                        status_documento(&app, &widgets);
                    }
                    gtk4::glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => gtk4::glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    app.borrow_mut().detectando.remove(&pagina);
                    gtk4::glib::ControlFlow::Break
                }
            }
        });
        return true;
    }
    // Caminho síncrono (arquivo comum, ou salvar exigindo).
    let mut senha = senha;
    let senha_texto = senha
        .as_ref()
        .and_then(|b| std::str::from_utf8(b).ok().map(|s| s.to_string()));
    let (detectados, blocos) = match &caminho {
        Some(caminho) => {
            let mut blocos =
                deteccao::blocos_com_padroes_largura(origem, &linhas, largura, &padroes);
            let mut detectados = deteccao_pdf::detectar_completo_com_padroes(
                caminho,
                senha_texto.as_deref(),
                origem,
                &linhas,
                largura,
                formato,
                &mut blocos,
                &padroes,
            );
            bigpdfeditor::pdfium::aplicar_fonte_real(&mut blocos, &trechos);
            deteccao_pdf::aplicar_marcadores(&mut blocos, &marcadores, origem);
            bigpdfeditor::pdfium::ajustar_caixinhas(&mut detectados.caixinhas, &trechos);
            transformar_deteccao(
                &mut detectados,
                &mut blocos,
                pagina,
                rotacao,
                tamanho_origem,
            );
            (detectados, blocos)
        }
        None => {
            let (campos, caixinhas) = deteccao::campos_e_caixinhas_com_padroes(
                origem, &linhas, largura, formato, &padroes,
            );
            (
                deteccao_pdf::Detectados {
                    campos,
                    caixinhas,
                    imagens: Vec::new(),
                    caminhos: Vec::new(),
                    cifrado: false,
                },
                deteccao::blocos_com_padroes_largura(origem, &linhas, largura, &padroes),
            )
        }
    };
    let (mut detectados, mut blocos) = (detectados, blocos);
    if caminho.is_none() {
        transformar_deteccao(
            &mut detectados,
            &mut blocos,
            pagina,
            rotacao,
            tamanho_origem,
        );
    }
    if let Some(bytes) = &mut senha {
        for byte in bytes.iter_mut() {
            *byte = 0;
        }
    }
    let mut a = app.borrow_mut();
    a.detectando.remove(&pagina);
    let imagens_motor: Vec<Retangulo> = imagens_motor
        .iter()
        .map(|area| girar_retangulo(*area, tamanho_origem.0, tamanho_origem.1, rotacao))
        .collect();
    aplicar_deteccao(&mut a, pagina, detectados, blocos, &imagens_motor);
    false
}

/// Detecção roda na orientação original; itens entram na
/// página final, girados junto com ela.
pub(in super::super) fn transformar_deteccao(
    detectados: &mut deteccao_pdf::Detectados,
    blocos: &mut [Bloco],
    pagina_final: usize,
    rotacao: i64,
    tamanho_origem: (f64, f64),
) {
    let girar =
        |area: Retangulo| girar_retangulo(area, tamanho_origem.0, tamanho_origem.1, rotacao);
    for campo in &mut detectados.campos {
        campo.pagina = pagina_final;
        campo.area = girar(campo.area);
    }
    for caixinha in &mut detectados.caixinhas {
        caixinha.pagina = pagina_final;
        caixinha.area = girar(caixinha.area);
    }
    for imagem in &mut detectados.imagens {
        imagem.pagina = pagina_final;
        imagem.area = girar(imagem.area);
    }
    for caminho in &mut detectados.caminhos {
        caminho.pagina = pagina_final;
        caminho.area = girar(caminho.area);
        for faixa in &mut caminho.faixas {
            *faixa = girar(*faixa);
        }
        for segmento in &mut caminho.segmentos {
            let p1 = girar(Retangulo::new(segmento.0, segmento.1, 0.0, 0.0));
            let p2 = girar(Retangulo::new(segmento.2, segmento.3, 0.0, 0.0));
            *segmento = (p1.x, p1.y, p2.x, p2.y);
        }
    }
    for bloco in blocos.iter_mut() {
        bloco.pagina = pagina_final;
        bloco.area = girar(bloco.area);
    }
}

/// Aplica o resultado da detecção sem duplicar o que o usuário
/// já criou enquanto ela rodava noutra thread.
pub(in super::super) fn aplicar_deteccao(
    a: &mut App,
    pagina: usize,
    detectados: deteccao_pdf::Detectados,
    blocos: Vec<Bloco>,
    imagens_motor: &[Retangulo],
) {
    if a.paginas_detectadas.contains(&pagina) {
        return;
    }
    a.cifrado = detectados.cifrado;
    if !a.caminhos.iter().any(|c| c.pagina == pagina) {
        a.caminhos.extend(detectados.caminhos);
    }
    for campo in detectados.campos {
        let sobrepoe = a.estado.campos.iter().any(|existente| {
            existente.pagina == pagina
                && existente.area.sobreposicao(&campo.area)
                    > 0.5 * existente.area.area().min(campo.area.area())
        });
        if !sobrepoe {
            a.estado.campos.push(campo);
        }
    }
    for caixinha in detectados.caixinhas {
        let centro = (
            caixinha.area.x + caixinha.area.largura / 2.0,
            caixinha.area.y + caixinha.area.altura / 2.0,
        );
        let existe = a.estado.caixinhas.iter().any(|existente| {
            existente.pagina == pagina
                && centro.0 >= existente.area.x
                && centro.0 <= existente.area.direita()
                && centro.1 >= existente.area.y
                && centro.1 <= existente.area.baixo()
        });
        if !existe {
            a.estado.caixinhas.push(caixinha);
        }
    }
    for bloco in blocos {
        let existe = a.estado.blocos.iter().any(|existente| {
            existente.pagina == pagina
                && existente.texto_original == bloco.texto_original
                && existente.area.sobreposicao(&bloco.area)
                    > 0.5 * existente.area.area().min(bloco.area.area())
        });
        if !existe {
            a.estado.blocos.push(bloco);
        }
    }
    if detectados.imagens.is_empty() {
        // Reserva: imagem que o fluxo não expõe (inline, por exemplo).
        for area in imagens_motor {
            a.imagens_originais.push(ImagemOriginal {
                pagina,
                area: *area,
                recurso: String::new(),
                ocorrencia: usize::MAX,
                cobertura_opaca: 1.0,
                // Reserva sem ordem conhecida: por cima,
                // comportamento de antes.
                ordem_desenho: usize::MAX,
            });
        }
    } else {
        for imagem in detectados.imagens {
            let existe = a.imagens_originais.iter().any(|existente| {
                existente.pagina == pagina && existente.ocorrencia == imagem.ocorrencia
            });
            if !existe {
                a.imagens_originais.push(imagem);
            }
        }
    }
    a.paginas_detectadas.insert(pagina);
}

/// Pré-renderiza páginas vizinhas em outra thread (cache quente).
pub(in super::super) fn pre_renderizar_vizinhas(app: &Compartilhado, widgets: &Tela) {
    if !app.borrow().estado.paginas.is_empty() {
        // Ordem final difere da original: cache é por índice
        // final e só a visível renderiza (arquivo grande leve).
        return;
    }
    let (caminho, pagina, zoom, escala, total, senha) = {
        let a = app.borrow();
        match (&a.caminho, &a.documento) {
            (Some(c), Some(d)) => (
                c.clone(),
                a.pagina,
                a.zoom,
                a.escala_tela,
                d.paginas,
                a.senha.as_ref().map(|s| s.copia()),
            ),
            _ => return,
        }
    };
    let vizinhas: Vec<usize> = [pagina.wrapping_sub(1), pagina + 1]
        .into_iter()
        .filter(|&p| p < total)
        .filter(|&p| {
            !app.borrow()
                .cache
                .contains_key(&(p, (zoom * escala * 100.0) as i32))
        })
        .collect();
    if vizinhas.is_empty() {
        return;
    }
    let caminho_carimbo = caminho.clone();
    let (envia, recebe) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut senha = senha;
        let senha_texto = senha
            .as_ref()
            .and_then(|bytes| std::str::from_utf8(bytes).ok().map(|s| s.to_string()));
        if let Ok(documento) = motor::Documento::abrir_com_senha(&caminho, senha_texto.as_deref()) {
            for p in vizinhas {
                if let Some(superficie) = renderizar_pagina(&documento, p, zoom, escala) {
                    // Superfície Cairo é segura pra transferir entre threads
                    // quando ninguém mais a usa (documentação do Cairo).
                    pub(in super::super) struct Enviavel(cairo::ImageSurface);
                    unsafe impl Send for Enviavel {}
                    let _ = envia.send((p, Enviavel(superficie)));
                }
            }
        }
        if let Some(bytes) = &mut senha {
            for byte in bytes.iter_mut() {
                *byte = 0;
            }
        }
    });
    let app = app.clone();
    let widgets = widgets.clone();
    gtk4::glib::timeout_add_local(std::time::Duration::from_millis(60), move || {
        let mut continuar = true;
        loop {
            match recebe.try_recv() {
                Ok((p, superficie)) => {
                    let mut a = app.borrow_mut();
                    // Só entra se ainda é o mesmo documento; a chave
                    // usa o zoom da renderização, não o atual.
                    if a.caminho.as_ref() == Some(&caminho_carimbo) {
                        guardar_cache(&mut a, p, zoom * escala, superficie.0);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    continuar = false;
                    break;
                }
            }
        }
        if continuar {
            gtk4::glib::ControlFlow::Continue
        } else {
            widgets.area.queue_draw();
            gtk4::glib::ControlFlow::Break
        }
    });
}

#[cfg(test)]
mod testes_navegacao_reconhecimento {
    use super::*;
    use bigpdfeditor::config::Config;

    fn resultado(pagina: usize) -> deteccao_pdf::Detectados {
        deteccao_pdf::Detectados {
            campos: vec![Campo {
                pagina,
                pagina_original: 0,
                rotulo: format!("Campo {pagina}"),
                area: Retangulo::new(56.0, 200.0, 200.0, 24.0),
                texto: String::new(),
                texto_original: String::new(),
                formato: Formatacao::default(),
                deslocamento: (0.0, 0.0),
                apagado: false,
                valor_no_fluxo: false,
            }],
            caixinhas: Vec::new(),
            imagens: Vec::new(),
            caminhos: Vec::new(),
            cifrado: false,
        }
    }

    #[test]
    fn resultados_fora_de_ordem_preservam_edicao_e_salvam() {
        let mut app = App::novo(Config::default(), Idioma::PtBr);
        // Simula navegação antes de as três detecções terminarem.
        for pagina in [0, 1, 2, 1, 2] {
            app.pagina = pagina;
            app.detectando.insert(pagina);
        }
        app.estado.paginas = (0..3)
            .map(|_| PaginaDoc::original(0, 595.0, 842.0))
            .collect();
        aplicar_deteccao(&mut app, 2, resultado(2), Vec::new(), &[]);
        app.estado.campos[0].texto = "Edicao preservada".into();
        // Uma segunda resposta da mesma página não pode apagar a edição.
        aplicar_deteccao(&mut app, 2, resultado(2), Vec::new(), &[]);
        aplicar_deteccao(&mut app, 0, resultado(0), Vec::new(), &[]);
        aplicar_deteccao(&mut app, 1, resultado(1), Vec::new(), &[]);
        assert_eq!(app.estado.campos.len(), 3);
        assert_eq!(app.estado.campos[0].texto, "Edicao preservada");
        assert_eq!(app.paginas_detectadas.len(), 3);

        let pasta = std::env::temp_dir().join(format!(
            "bigpdfeditor-navegacao-teste-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&pasta).unwrap();
        let original = pasta.join("original.pdf");
        let copia = pasta.join("copia.pdf");
        bigpdfeditor::pdf_teste::criar_ficha(&original).unwrap();
        bigpdfeditor::pdf_copia::salvar_copia(&original, &copia, &app.estado).unwrap();
        let pdf = lopdf::Document::load(&copia).unwrap();
        assert_eq!(pdf.get_pages().len(), 3);
        let texto = pdf.extract_text(&[3]).unwrap();
        assert!(texto.contains("Edicao preservada"), "{texto}");
        let _ = std::fs::remove_dir_all(pasta);
    }
}
