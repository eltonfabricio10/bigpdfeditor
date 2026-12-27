//! Medição do reconhecimento de objetos, página a página.
//!
//! Uso: BIGPDFEDITOR_PDFIUM=pdfium/libpdfium.so \
//!   cargo run --example medir_reconhecimento -- arquivo.pdf [...]
//!
//! Reproduz o caminho síncrono da interface (trechos do PDFium ->
//! linhas -> blocos por estilo -> detecção completa) e imprime, por
//! página: trechos, linhas, blocos, campos, caixinhas, imagens,
//! caminhos vetoriais, sobreposições fortes entre blocos, blocos
//! vazios e caracteres dos trechos fora de qualquer bloco. É a
//! régua da consolidação: objeto fundido, partido, duplicado,
//! fantasma ou perdido aparece aqui em número.

use bigpdfeditor::memoria_padroes::MemoriaPadroes;
use bigpdfeditor::modelo::{Formatacao, Retangulo};
use bigpdfeditor::{deteccao, deteccao_pdf, pdfium};
use std::path::PathBuf;

fn sobreposicao(a: &Retangulo, b: &Retangulo) -> f64 {
    let x = (a.direita().min(b.direita()) - a.x.max(b.x)).max(0.0);
    let y = (a.baixo().min(b.baixo()) - a.y.max(b.y)).max(0.0);
    x * y
}

fn main() {
    let arquivos: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    assert!(
        !arquivos.is_empty(),
        "uso: medir_reconhecimento <pdf> [...]"
    );
    assert!(pdfium::disponivel(), "aponte BIGPDFEDITOR_PDFIUM");
    for caminho in &arquivos {
        let documento = pdfium::Documento::abrir(caminho, None).unwrap();
        let paginas = documento.numero_paginas();
        println!(
            "== {} ({paginas} páginas)",
            caminho.file_name().unwrap().to_string_lossy()
        );
        let (mut tb, mut tc, mut tx, mut ti, mut tv, mut ts, mut tz, mut tfora) =
            (0, 0, 0, 0, 0, 0, 0, 0);
        for pagina in 0..paginas {
            let (largura, _altura) = documento.tamanho_pagina(pagina).unwrap();
            let trechos = documento.trechos(pagina).unwrap_or_default();
            let marcadores = deteccao_pdf::marcadores_pagina(caminho, None, pagina);
            let marcados: Vec<(String, Option<Retangulo>)> = marcadores
                .iter()
                .map(|m| (m.texto.clone(), m.area))
                .collect();
            let linhas = pdfium::linhas_de_trechos_marcados(&trechos, &marcados);
            let padroes = MemoriaPadroes::default();
            let mut blocos =
                deteccao::blocos_com_padroes_largura(pagina, &linhas, largura, &padroes);
            let mut detectados = deteccao_pdf::detectar_completo_com_padroes(
                caminho,
                None,
                pagina,
                &linhas,
                largura,
                Formatacao::default(),
                &mut blocos,
                &padroes,
            );
            pdfium::aplicar_fonte_real(&mut blocos, &trechos);
            deteccao_pdf::aplicar_marcadores(&mut blocos, &marcadores, pagina);
            pdfium::ajustar_caixinhas(&mut detectados.caixinhas, &trechos);

            let mut fortes = 0;
            for i in 0..blocos.len() {
                for j in (i + 1)..blocos.len() {
                    if sobreposicao(&blocos[i].area, &blocos[j].area) > 20.0 {
                        fortes += 1;
                    }
                }
            }
            let vazios = blocos.iter().filter(|b| b.texto.trim().is_empty()).count();
            // Caracteres de trecho com texto fora de qualquer bloco:
            // objeto de texto perdido pro reconhecimento.
            let fora: usize = trechos
                .iter()
                .filter(|t| !t.texto.trim().is_empty())
                .filter(|t| {
                    let centro = Retangulo::new(
                        t.area.x + t.area.largura / 2.0,
                        t.area.y + t.area.altura / 2.0,
                        0.1,
                        0.1,
                    );
                    !blocos.iter().any(|b| sobreposicao(&b.area, &centro) > 0.0)
                })
                .map(|t| t.texto.chars().count())
                .sum();
            if std::env::var_os("MEDIR_DETALHE").is_some() {
                for t in trechos.iter().filter(|t| !t.texto.trim().is_empty()) {
                    let centro = Retangulo::new(
                        t.area.x + t.area.largura / 2.0,
                        t.area.y + t.area.altura / 2.0,
                        0.1,
                        0.1,
                    );
                    if !blocos.iter().any(|b| sobreposicao(&b.area, &centro) > 0.0) {
                        println!(
                            "    fora: {:?} area=({:.0},{:.0},{:.0}x{:.0}) fonte={}",
                            t.texto,
                            t.area.x,
                            t.area.y,
                            t.area.largura,
                            t.area.altura,
                            t.fonte.nome
                        );
                    }
                }
            }
            if std::env::var_os("MEDIR_BLOCOS").is_some() {
                for b in &blocos {
                    println!(
                        "    bloco p{} ({:.0},{:.0} {:.0}x{:.0}) tam={:.1} negrito={} fonte={:?} {:?}",
                        pagina + 1,
                        b.area.x,
                        b.area.y,
                        b.area.largura,
                        b.area.altura,
                        b.formato.tamanho,
                        b.formato.negrito,
                        b.fonte_original,
                        b.texto.chars().take(90).collect::<String>()
                    );
                }
            }
            println!(
                "  p{}: trechos={} linhas={} blocos={} campos={} caixinhas={} imagens={} caminhos={} sobrep_fortes={} blocos_vazios={} chars_fora={}",
                pagina + 1,
                trechos.len(),
                linhas.len(),
                blocos.len(),
                detectados.campos.len(),
                detectados.caixinhas.len(),
                detectados.imagens.len(),
                detectados.caminhos.len(),
                fortes,
                vazios,
                fora
            );
            tb += blocos.len();
            tc += detectados.campos.len();
            tx += detectados.caixinhas.len();
            ti += detectados.imagens.len();
            tv += detectados.caminhos.len();
            ts += fortes;
            tz += vazios;
            tfora += fora;
        }
        println!(
            "  TOTAL: blocos={tb} campos={tc} caixinhas={tx} imagens={ti} caminhos={tv} sobrep_fortes={ts} blocos_vazios={tz} chars_fora={tfora}"
        );
    }
}
