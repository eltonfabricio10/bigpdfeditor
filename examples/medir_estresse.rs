//! Medição de PDF grande (reproduzível, dados fictícios).
//!
//! Uso: cargo run --release --example medir_estresse -- <arquivo.pdf>
//! Mede, no mesmo processo e nesta ordem: carregar (lopdf),
//! detectar a página 1 e a última (como a UI faz ao abrir/trocar),
//! herdar fontes, salvar cópia preenchendo 1 campo na página 1 e
//! 1 na última, e o RSS de pico (VmHWM) ao fim de cada etapa.
//! Render/trechos do motor PDFium entram na medição (abrir,
//! renderizar a página 1 a 100% e extrair trechos dela).

use bigpdfeditor::modelo::*;
use bigpdfeditor::{cifrado, deteccao, deteccao_pdf, pdf_copia, pdfium};
use std::time::Instant;

fn rss_mb() -> f64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for linha in status.lines() {
        if let Some(valor) = linha.strip_prefix("VmHWM:") {
            let kb: f64 = valor
                .trim()
                .trim_end_matches("kB")
                .trim()
                .parse()
                .unwrap_or(0.0);
            return kb / 1024.0;
        }
    }
    0.0
}

fn etapa<T>(nome: &str, funcao: impl FnOnce() -> T) -> T {
    let inicio = Instant::now();
    let resultado = funcao();
    println!(
        "{nome}: {:.2}s (RSS pico {:.0} MB)",
        inicio.elapsed().as_secs_f64(),
        rss_mb()
    );
    resultado
}

fn main() {
    let caminho = std::path::PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("uso: medir_estresse <arquivo.pdf>"),
    );
    let tamanho = std::fs::metadata(&caminho).unwrap().len() as f64 / 1_048_576.0;
    println!("arquivo: {} ({tamanho:.1} MB)", caminho.display());
    let paginas = etapa("carregar leve (estrutura, sem bytes de imagem)", || {
        let doc = cifrado::carregar_documento_leve(&caminho).unwrap();
        doc.get_pages().len()
    });
    println!("páginas: {paginas}");
    if pdfium::disponivel() {
        let documento = etapa("abrir no PDFium", || {
            pdfium::Documento::abrir(&caminho, None).unwrap()
        });
        etapa("renderizar página 1 a 100% (PDFium)", || {
            documento.renderizar(0, 595, 842).unwrap().bgra.len()
        });
        let trechos = etapa("trechos da página 1 (PDFium)", || {
            documento.trechos(0).unwrap().len()
        });
        println!("trechos página 1: {trechos}");
    } else {
        println!("PDFium indisponível: aponte BIGPDFEDITOR_PDFIUM");
    }
    let linhas = vec![LinhaTexto {
        texto: "Nome:".into(),
        area: Retangulo::new(56.0, 110.0, 40.0, 12.0),
        tamanho: 12.0,
    }];
    for pagina in [0, paginas - 1] {
        let detectados = etapa(
            &format!("detectar página {} (+herdar fontes)", pagina + 1),
            || {
                let mut blocos = deteccao::blocos(pagina, &linhas);
                deteccao_pdf::detectar_completo(
                    &caminho,
                    None,
                    pagina,
                    &linhas,
                    595.0,
                    Formatacao::default(),
                    &mut blocos,
                )
            },
        );
        println!(
            "  campos={} imagens={} caminhos={}",
            detectados.campos.len(),
            detectados.imagens.len(),
            detectados.caminhos.len()
        );
    }
    let mut estado = Estado::default();
    for pagina in [0, paginas - 1] {
        estado.campos.push(Campo {
            pagina,
            pagina_original: pagina,
            rotulo: "Nome".into(),
            area: Retangulo::new(130.0, 108.0, 200.0, 18.0),
            texto: "Maria Fictícia".into(),
            texto_original: String::new(),
            formato: Formatacao::default(),
            deslocamento: (0.0, 0.0),
            apagado: false,
            valor_no_fluxo: false,
        });
    }
    let destino = caminho.with_extension("copia.pdf");
    etapa("salvar cópia (2 campos)", || {
        pdf_copia::salvar_copia(&caminho, &destino, &estado).unwrap();
    });
    let copia = std::fs::metadata(&destino).unwrap().len() as f64 / 1_048_576.0;
    println!("cópia: {copia:.1} MB em {}", destino.display());
}
