//! Desenho da cópia: tela de operações e gerenciador de fontes
//! (padrão, original reutilizada ou do sistema embutida).

use crate::fonte::{self, Codificador, FontePronta};

use crate::modelo::{Estado, Forma, Formatacao, Retangulo, TipoForma};

use lopdf::content::Operation;

use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat};

use std::collections::BTreeMap;

pub(crate) fn real(v: f64) -> Object {
    Object::Real(v)
}

/// Uma linha de texto a desenhar na cópia.
pub(crate) struct LinhaDesenho<'a> {
    pub(crate) x: f64,
    pub(crate) y_topo: f64,
    pub(crate) largura: f64,
    pub(crate) linha: &'a str,
    pub(crate) formato: &'a Formatacao,
    pub(crate) fonte: &'a FontePronta,
    pub(crate) ultima: bool,
    /// Elevação da base (sobrescrito do trecho), em pontos.
    pub(crate) elevacao: f64,
    /// Tamanho que assenta a base (bloco): trecho small
    /// caps compartilha a base. 0 = tamanho do formato.
    pub(crate) tamanho_base: f64,
}

pub(crate) struct Tela {
    pub(crate) ops: Vec<Operation>,
    altura_pagina: f64,
    /// Página ORIGINAL renderizada, pra pintar as coberturas com
    /// a cor do fundo que estava ali (mesma amostragem da tela).
    /// `None` (sem motor, página extra em branco): cobertura
    /// branca, como sempre foi.
    pub(crate) fundo: Option<std::sync::Arc<crate::cor_fundo::PaginaRenderizada>>,
}

// Só impls nos submódulos: nada pra reexportar.
mod fontes;
mod tela_desenho;

/// Fontes da cópia: padrão do PDF, original reutilizada ou do
/// sistema embutida. Cada uma registrada uma vez só.
pub(crate) struct Fontes {
    /// apelido -> objeto, pra montar os recursos das páginas.
    pub(crate) registradas: BTreeMap<String, ObjectId>,
    cache: BTreeMap<String, FontePronta>,
    /// Estilos em que o conjunto mundial já falhou (não retentar
    /// fontconfig/moldagem a cada bloco/campo).
    mundial_falhou: std::collections::HashSet<String>,
    /// União dos caracteres por estilo, pra embutir uma vez só
    /// com ToUnicode cobrindo tudo que vai ser desenhado.
    textos_por_estilo: BTreeMap<String, String>,
    /// Textos individuais por estilo (a moldagem mundial precisa
    /// de cada texto inteiro, não da união concatenada).
    lista_textos_por_estilo: BTreeMap<String, Vec<String>>,
    proximo: usize,
    ocupados: std::collections::HashSet<String>,
    pub(crate) descricoes: Vec<String>,
}

fn chave_estilo(formato: &Formatacao) -> String {
    format!(
        "{:?}-{}-{}-{}",
        formato.familia,
        formato.negrito,
        formato.italico,
        formato.nome_fonte.as_deref().unwrap_or("")
    )
}
