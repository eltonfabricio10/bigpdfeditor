//! Tipos públicos do motor PDFium e o mapeamento trecho → modelo
//! (LinhaTexto/Formatacao/Bloco) preservando a fonte real.

use crate::fonte::inferir_estilo;
use crate::modelo::{Bloco, Cor, Formatacao, LinhaTexto, Retangulo};

/// Permissões do documento pra quem abriu (senha de usuário).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permissoes {
    pub modificar: bool,
    pub preencher: bool,
    pub imprimir: bool,
    pub copiar: bool,
    /// Bits crus da tabela de permissões do PDF.
    pub brutas: u32,
}

/// Página renderizada, pixels BGRA (ordem de bytes B, G, R, A),
/// linha a linha de cima pra baixo, `stride` bytes por linha.
#[derive(Clone, Debug, PartialEq)]
pub struct Bitmap {
    pub largura: u32,
    pub altura: u32,
    pub stride: usize,
    pub bgra: Vec<u8>,
}

/// Cor de preenchimento do trecho, canais 0–255.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CorRgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// Fonte real do trecho, como o PDF declara.
#[derive(Clone, Debug, PartialEq)]
pub struct FonteTrecho {
    /// Nome sem a etiqueta de subset (ex. "DejaVuSansCondensed-Bold").
    pub nome: String,
    /// Nome completo, com a etiqueta quando há (ex. "MPDFAA+...").
    pub nome_completo: String,
    /// Família declarada (ex. "DejaVu Sans"); pode vir vazia ou ser
    /// a substituta interna quando a fonte não está embutida.
    pub familia: String,
    pub embutida: bool,
    /// Peso tipográfico (400 normal, 700 negrito); -1 se desconhecido.
    pub peso: i32,
}

/// Um objeto de texto da página: célula, linha ou título, do jeito
/// que o documento guarda — nada de blocão juntando a página.
#[derive(Clone, Debug, PartialEq)]
pub struct Trecho {
    pub pagina: usize,
    /// Índice do objeto na página; é o endereço pra editar no lugar.
    pub indice_objeto: usize,
    pub texto: String,
    pub fonte: FonteTrecho,
    /// Tamanho em pontos.
    pub tamanho: f64,
    pub cor: CorRgba,
    pub area: Retangulo,
}

/// Área de uma imagem que já estava na página.
#[derive(Clone, Debug, PartialEq)]
pub struct AreaImagem {
    pub pagina: usize,
    pub indice_objeto: usize,
    pub area: Retangulo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoCampo {
    Texto,
    CaixaMarcacao,
    Radio,
    Botao,
    Combo,
    Lista,
    Assinatura,
    Desconhecido(i32),
}

/// Campo AcroForm (formulário de verdade, não linha desenhada).
#[derive(Clone, Debug, PartialEq)]
pub struct CampoFormulario {
    pub pagina: usize,
    pub nome: String,
    pub tipo: TipoCampo,
    pub valor: String,
    pub area: Retangulo,
    pub somente_leitura: bool,
}

/// Troca de texto de um trecho identificado.
#[derive(Clone, Debug, PartialEq)]
pub struct EdicaoTrecho {
    pub pagina: usize,
    pub indice_objeto: usize,
    pub novo_texto: String,
}

/// Caracteres do texto novo que a fonte do trecho não tem: se
/// trocar assim, eles somem ou viram outra letra na cópia.
#[derive(Clone, Debug, PartialEq)]
pub struct Faltantes {
    pub pagina: usize,
    pub indice_objeto: usize,
    pub caracteres: Vec<char>,
}

/// Por que a troca de texto não aconteceu.
#[derive(Clone, Debug, PartialEq)]
pub enum ErroTroca {
    /// Nada foi trocado: faltam caracteres na fonte de algum trecho.
    FaltamCaracteres(Vec<Faltantes>),
    /// Outra falha (índice inválido, objeto que não é texto...).
    Falha(String),
}

impl std::fmt::Display for ErroTroca {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErroTroca::FaltamCaracteres(faltantes) => {
                let letras: Vec<String> = faltantes
                    .iter()
                    .flat_map(|item| item.caracteres.iter().map(|c| format!("'{c}'")))
                    .collect();
                write!(
                    f,
                    "A fonte original não tem {} e a troca perderia letra. \
                     Use uma fonte equivalente pra esse trecho.",
                    letras.join(", ")
                )
            }
            ErroTroca::Falha(mensagem) => write!(f, "{mensagem}"),
        }
    }
}

impl std::error::Error for ErroTroca {}

impl Trecho {
    /// Formatação do modelo preservando a fonte real: família
    /// declarada em `nome_fonte` (a tela resolve pelo nome), peso
    /// vira negrito a partir de 600, itálico pelo nome. A classe
    /// genérica (`familia`) é só reserva pra quando o nome real
    /// não resolve na tela — não substitui a fonte de verdade.
    pub fn formato(&self) -> Formatacao {
        let (familia, negrito_nome, italico) = inferir_estilo(&self.fonte.nome);
        Formatacao {
            familia,
            nome_fonte: if self.fonte.familia.is_empty() {
                Some(self.fonte.nome.clone())
            } else {
                Some(self.fonte.familia.clone())
            },
            tamanho: if self.tamanho > 0.0 {
                self.tamanho
            } else {
                11.0
            },
            cor: Cor {
                r: self.cor.r as f64 / 255.0,
                g: self.cor.g as f64 / 255.0,
                b: self.cor.b as f64 / 255.0,
            },
            negrito: self.fonte.peso >= 600 || negrito_nome,
            italico,
            ..Formatacao::default()
        }
    }

    /// Linha simples pro caminho de detecção atual. O estilo
    /// completo vai em [`Trecho::formato`] e [`Trecho::bloco`],
    /// porque `LinhaTexto` não carrega formatação.
    pub fn linha(&self) -> LinhaTexto {
        LinhaTexto {
            texto: self.texto.clone(),
            area: self.area,
            tamanho: self.tamanho,
        }
    }

    /// Bloco do modelo já com a fonte original nomeada, pra tela
    /// usar a mesma fonte quando der e a lateral mostrar o nome
    /// de verdade. Um bloco por trecho: juntar em parágrafo é
    /// trabalho da camada de cima.
    pub fn bloco(&self) -> Bloco {
        let formato = self.formato();
        Bloco {
            pagina: self.pagina,
            area: self.area,
            texto_original: self.texto.clone(),
            texto: self.texto.clone(),
            formato_original: formato.clone(),
            formato,
            fonte_original: Some(self.fonte.nome.clone()),
            fonte_recurso: None,
            trechos: Vec::new(),
            trechos_originais: Vec::new(),
            deslocamento: (0.0, 0.0),
        }
    }
}

/// Linhas de detecção a partir dos trechos do PDFium: trechos na
/// mesma altura viram uma linha (com espaço no vão de palavra);
/// vão grande na mesma altura é célula de tabela/coluna e fecha
/// a célula, igual ao agrupamento antigo — "QuestãoAlternativa"
/// colado não volta. O tamanho da linha é o tamanho real da
/// fonte do trecho dominante, não a altura da caixa.
pub fn linhas_de_trechos(trechos: &[Trecho]) -> Vec<LinhaTexto> {
    let mut uteis: Vec<&Trecho> = trechos
        .iter()
        .filter(|t| !t.texto.trim().is_empty() && t.area.largura > 0.0 && t.area.altura > 0.0)
        .collect();
    uteis.sort_by(|a, b| {
        let centro = |t: &Trecho| t.area.y + t.area.altura / 2.0;
        centro(a)
            .total_cmp(&centro(b))
            .then(a.area.x.total_cmp(&b.area.x))
    });
    let mut linhas: Vec<LinhaTexto> = Vec::new();
    // Linha aberta: (texto, área, tamanho, direita do último trecho)
    let mut aberta: Option<(String, Retangulo, f64, f64)> = None;
    let fechar = |linhas: &mut Vec<LinhaTexto>,
                  aberta: &mut Option<(String, Retangulo, f64, f64)>| {
        if let Some((texto, area, tamanho, _)) = aberta.take() {
            let texto = texto.trim().to_string();
            if !texto.is_empty() {
                linhas.push(LinhaTexto {
                    texto,
                    area,
                    tamanho: if tamanho > 0.0 {
                        tamanho
                    } else {
                        area.altura.max(8.0)
                    },
                });
            }
        }
    };
    for trecho in uteis {
        let texto = trecho.texto.replace(['\n', '\r'], " ");
        let tamanho = if trecho.tamanho > 0.0 {
            trecho.tamanho
        } else {
            trecho.area.altura
        };
        let junta = aberta.as_ref().is_some_and(|(_, area, tam, direita)| {
            let centro = trecho.area.y + trecho.area.altura / 2.0;
            let centro_aberta = area.y + area.altura / 2.0;
            (centro - centro_aberta).abs() <= tamanho.max(*tam) * 0.55
                // Arquivo real guarda palavra a palavra e texto
                // justificado abre vão de quase um corpo entre
                // palavras: vão até ~1 corpo ainda é a mesma
                // frase. Célula de tabela fica separada porque
                // o vão entre colunas passa disso (Gabarito:
                // 1,07 corpo no cabeçalho, muito mais nos dados).
                && trecho.area.x - direita <= tamanho.max(*tam) * 0.95
                && trecho.area.x >= area.x - 2.0
        });
        if junta {
            let (texto_aberto, area, tam, direita) = aberta.as_mut().unwrap();
            let vao = trecho.area.x - *direita;
            if vao > tamanho * 0.16
                && !texto_aberto.ends_with(char::is_whitespace)
                && !texto.starts_with(char::is_whitespace)
            {
                texto_aberto.push(' ');
            }
            texto_aberto.push_str(&texto);
            let nova_direita = area.direita().max(trecho.area.direita());
            area.x = area.x.min(trecho.area.x);
            area.largura = nova_direita - area.x;
            area.y = area.y.min(trecho.area.y);
            area.altura = area.baixo().max(trecho.area.baixo()) - area.y;
            if trecho.area.largura > 0.0 {
                *tam = (*tam).max(tamanho);
            }
            *direita = trecho.area.direita();
        } else {
            fechar(&mut linhas, &mut aberta);
            aberta = Some((texto, trecho.area, tamanho, trecho.area.direita()));
        }
    }
    fechar(&mut linhas, &mut aberta);
    linhas
}

/// Fonte real do PDFium por cima dos blocos detectados: nome,
/// família, peso, tamanho e cor do trecho dominante de cada
/// bloco (maior sobreposição). É isto que faz clicar pra editar
/// não mudar a letra e a lateral mostrar a fonte de verdade —
/// a classe genérica continua só como reserva de tela/cópia.
/// `nome_fonte` fica `None` de propósito: quem resolve a tela é
/// a fonte embutida/exata pelo `fonte_original` (caminho já
/// aprovado); pôr a família aqui trocaria a embutida pela do
/// sistema sem necessidade.
pub fn aplicar_fonte_real(blocos: &mut [Bloco], trechos: &[Trecho]) {
    for bloco in blocos.iter_mut() {
        let dominante = trechos
            .iter()
            .filter(|t| t.pagina == bloco.pagina && !t.texto.trim().is_empty())
            .map(|t| (t.area.sobreposicao(&bloco.area), t))
            .filter(|(sobreposicao, _)| *sobreposicao > 0.0)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, t)| t);
        let Some(trecho) = dominante else { continue };
        let formato = trecho.formato();
        bloco.fonte_original = Some(trecho.fonte.nome.clone());
        bloco.formato.familia = formato.familia;
        bloco.formato.tamanho = formato.tamanho;
        bloco.formato.cor = formato.cor;
        bloco.formato.negrito = formato.negrito;
        bloco.formato.italico = formato.italico;
        bloco.formato.nome_fonte = None;
        bloco.formato_original = bloco.formato.clone();
    }
}
