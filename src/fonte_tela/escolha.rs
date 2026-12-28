//! Chave de cache e escolha da fonte de tela (parte de `fonte_tela.rs`).

use super::hash_fonte;
use crate::modelo::Familia;

/// Chave do cache de fonte de tela por BLOCO, não só pelo
/// nome: o mesmo documento traz vários subsets da mesma
/// família (um por trecho), e reusar pelo nome o subset de
/// outro bloco — sem o I, por exemplo — fazia a letra virar
/// borrão/□ no editor e na prévia (EXPERIENCIA registrada,
/// mesmo depois da cobertura inteira e da família única:
/// o cache nem chegava a extrair o subset certo).
pub fn chave_cache(
    nome: &str,
    recurso: Option<&str>,
    pagina: usize,
    texto_original: &str,
) -> String {
    format!(
        "{}|{}|{}|{:016x}",
        nome,
        recurso.unwrap_or(""),
        pagina,
        hash_fonte(texto_original.as_bytes())
    )
}

/// De onde veio a fonte de tela escolhida.
#[derive(Clone, Debug, PartialEq)]
pub enum FonteTela {
    /// Família exata instalada no sistema.
    SistemaExata(String),
    /// Fonte embutida carregada temporariamente (nome da família
    /// como o Pango a conhece depois de carregar o arquivo).
    /// `negrito_face`/`italico_face`: a face já traz o estilo
    /// nos glifos — pedir de novo vira sintético por cima.
    Embutida {
        nome: String,
        negrito_face: bool,
        italico_face: bool,
    },
    /// Equivalente da classe (nome real mostrado na lateral).
    Equivalente,
}

impl FonteTela {
    /// Lista de famílias pro editor/prévia: exata primeiro,
    /// equivalente de reserva pro caractere sem glifo.
    pub fn familias_css(&self, familia: Familia) -> String {
        match self {
            FonteTela::SistemaExata(nome) | FonteTela::Embutida { nome, .. } => {
                format!("\"{}\", \"{}\"", nome.replace('"', ""), familia.nome_tela())
            }
            FonteTela::Equivalente => format!("\"{}\"", familia.nome_tela()),
        }
    }
    pub fn familia_principal(&self, familia: Familia) -> String {
        match self {
            FonteTela::SistemaExata(nome) | FonteTela::Embutida { nome, .. } => nome.clone(),
            FonteTela::Equivalente => familia.nome_tela().to_string(),
        }
    }
    /// Estilo que a face embutida já traz nos glifos.
    pub fn estilo_face(&self) -> (bool, bool) {
        match self {
            FonteTela::Embutida {
                negrito_face,
                italico_face,
                ..
            } => (*negrito_face, *italico_face),
            _ => (false, false),
        }
    }
    /// Pedir negrito na tela? Só se o formato pede e a face
    /// embutida ainda não é negrito — senão o fontconfig
    /// engrossa por cima (sintético) e a letra estreita
    /// sobrepõe a vizinha. Face regular + pedido continua
    /// pedindo: é o único jeito de negritar digitando.
    pub fn negrito_tela(&self, pedido: bool) -> bool {
        pedido && !self.estilo_face().0
    }
    /// Idem pro itálico (oblíquo sintético por cima do
    /// itálico de verdade deita a letra duas vezes).
    pub fn italico_tela(&self, pedido: bool) -> bool {
        pedido && !self.estilo_face().1
    }
}

/// Escolha pura (testável sem sistema): prioridade é do PDF —
/// embutida aproveitável vence, depois família exata do
/// sistema, senão equivalente.
pub fn escolher(sistema: Option<String>, embutida: Option<(String, bool, bool)>) -> FonteTela {
    if let Some((nome, negrito_face, italico_face)) = embutida {
        FonteTela::Embutida {
            nome,
            negrito_face,
            italico_face,
        }
    } else if let Some(nome) = sistema {
        FonteTela::SistemaExata(nome)
    } else {
        FonteTela::Equivalente
    }
}
