//! Núcleo do BigPDFEditor, sem interface.
//!
//! Tudo que dá pra testar sem tela mora aqui: modelo, quebra de texto,
//! histórico, configurações, detecção de campos e a escrita da cópia.
//! A interface GTK fica no binário (`src/ui/`).

pub(crate) mod arquivo;
pub mod assinatura;
pub mod cifrado;
pub mod config;
pub mod conteudo;
pub mod copia_desenho;
pub mod cor_fundo;
pub mod data;
pub mod deteccao;
pub mod deteccao_pdf;
pub mod fonte;
pub mod fonte_sistema;
pub mod fonte_tela;
pub mod historico;
pub mod idioma;
pub mod imagem_ajustes;
pub mod imagem_inline;
pub mod memoria_padroes;
pub mod modelo;
pub mod pdf_copia;
pub mod pdf_teste;
pub mod pdfium;
pub mod reflow;
pub mod salvamento;
pub mod subset_fonte;
pub mod texto_mundial;
