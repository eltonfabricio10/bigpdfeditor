//! Tipos públicos do motor PDFium e o mapeamento trecho → modelo
//! (LinhaTexto/Formatacao/Bloco) preservando a fonte real.

use crate::fonte::inferir_estilo;
use crate::fonte_tela::nome_exibicao;
use crate::modelo::{Bloco, Caixinha, Cor, Formatacao, LinhaTexto, Retangulo};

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
    /// Texto invisível (Tr 3/7 ou alfa zero): camada OCR
    /// sobre a imagem escaneada. Não se oferece edição dele
    /// — editar o que não se vê quebra a busca e a folha.
    pub invisivel: bool,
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
            pagina_original: self.pagina,
            area: self.area,
            texto_original: self.texto.clone(),
            texto: self.texto.clone(),
            formato_original: formato.clone(),
            formato,
            // Nome humano (`DejaVu Serif`, sem o `-Bold`): é o
            // que a lateral mostra e o que casa com a lista do
            // sistema. O nome cru do PDFium (`DejaVuSerif`)
            // duplicava a fonte na lista e parecia não
            // reconhecida.
            fonte_original: Some(nome_exibicao(&self.fonte.nome)),
            fonte_recurso: None,
            trechos: Vec::new(),
            trechos_originais: Vec::new(),
            deslocamento: (0.0, 0.0),
            largura_extra: 0.0,
            ordem_desenho: usize::MAX,
            largura_pagina: 0.0,
        }
    }
}

/// Linhas de detecção a partir dos trechos do PDFium.
///
/// Arquivo real guarda texto de todo jeito: frase inteira,
/// palavra a palavra e até **letra por objeto**. Agrupar tem
/// que dar a mesma linha nos três casos — não pode depender
/// do arquivo. Por isso: primeiro as faixas verticais (quem
/// está na mesma altura visual é a mesma linha, sem importar
/// a caixa de tinta de cada letra — ascendente, x-height e
/// descendente têm centros diferentes e ordenar por centro
/// embaralhava a frase e picava em letra solta), depois,
/// dentro da faixa, ordem por x e corte só no vão que é
/// célula/coluna de verdade.
pub fn linhas_de_trechos(trechos: &[Trecho]) -> Vec<LinhaTexto> {
    // Cópia já salva por cobertura (versões antigas) guarda
    // texto original escondido sob branco + texto novo por
    // cima: reabrir detectava os dois sobrepostos. Trecho
    // coberto por outro posterior na mesma linha/altura sai
    // da detecção — quem está por cima é o que vale. Carimbo
    // sobre parágrafo não cai: altura/começo diferem.
    let coberto = |i: usize, t: &Trecho| {
        trechos.iter().enumerate().skip(i + 1).any(|(_, outro)| {
            if outro.invisivel
                || outro.texto.trim().is_empty()
                || outro.area.largura <= 0.0
                || outro.area.altura <= 0.0
            {
                return false;
            }
            let altura_maior = t.area.altura.max(outro.area.altura);
            let altura_menor = t.area.altura.min(outro.area.altura);
            let centro_t = t.area.y + t.area.altura / 2.0;
            let centro_o = outro.area.y + outro.area.altura / 2.0;
            if altura_menor < altura_maior * 0.6
                || (centro_t - centro_o).abs() > altura_maior * 0.35
            {
                return false;
            }
            let sobre = t.area.sobreposicao(&outro.area);
            let menor =
                (t.area.largura * t.area.altura).min(outro.area.largura * outro.area.altura);
            let maior =
                (t.area.largura * t.area.altura).max(outro.area.largura * outro.area.altura);
            sobre >= menor * 0.65
                && (sobre >= maior * 0.5 || (t.area.x - outro.area.x).abs() <= altura_maior * 0.5)
        })
    };
    // Objeto vazio logo depois de um glifo é espaço do
    // Google Docs (Skia): "(     )" são cinco objetos vazios
    // entre os parênteses. Contar e grudar no trecho guarda
    // a largura do vão — sem isso a caixinha nascia com um
    // espaço só e o X montava no parêntese.
    let uteis_donos: Vec<Trecho> = trechos
        .iter()
        .enumerate()
        .filter(|(i, t)| {
            !t.invisivel
                && !t.texto.trim().is_empty()
                && t.area.largura > 0.0
                && t.area.altura > 0.0
                && !coberto(*i, t)
        })
        .map(|(i, t)| {
            let vazios = trechos[i + 1..]
                .iter()
                .take_while(|o| o.texto.trim().is_empty())
                .count();
            let mut trecho = t.clone();
            let ja_tem = trecho
                .texto
                .chars()
                .rev()
                .take_while(|c| c.is_whitespace())
                .count();
            if vazios > ja_tem {
                trecho.texto.push_str(&" ".repeat(vazios - ja_tem));
            }
            trecho
        })
        .collect();
    let mut uteis: Vec<&Trecho> = uteis_donos.iter().collect();
    let tamanho_de = |t: &Trecho| {
        if t.tamanho > 0.0 {
            t.tamanho
        } else {
            t.area.altura
        }
    };
    // Faixas: ordena pelo centro e encaixa na faixa cuja
    // altura visual combina (centros perto ou caixas se
    // sobrepondo bem). Linha vizinha fica a ~1,3 corpo de
    // distância; letra da mesma linha, a fração disso.
    uteis.sort_by(|a, b| {
        let centro = |t: &Trecho| t.area.y + t.area.altura / 2.0;
        centro(a)
            .total_cmp(&centro(b))
            .then(a.area.x.total_cmp(&b.area.x))
    });
    let mut faixas: Vec<Vec<&Trecho>> = Vec::new();
    for trecho in uteis {
        let centro = trecho.area.y + trecho.area.altura / 2.0;
        let tamanho = tamanho_de(trecho);
        let destino = faixas.iter_mut().rev().find(|faixa| {
            // Compara com o trecho de maior tamanho da faixa
            // (a referência da linha), não com a última letra.
            let referencia = faixa
                .iter()
                .max_by(|a, b| tamanho_de(a).total_cmp(&tamanho_de(b)))
                .unwrap();
            let centro_ref = referencia.area.y + referencia.area.altura / 2.0;
            let sobreposicao = (trecho.area.baixo().min(referencia.area.baixo())
                - trecho.area.y.max(referencia.area.y))
            .max(0.0);
            (centro - centro_ref).abs() <= tamanho.max(tamanho_de(referencia)) * 0.55
                || sobreposicao > trecho.area.altura.min(referencia.area.altura) * 0.4
        });
        match destino {
            Some(faixa) => faixa.push(trecho),
            None => faixas.push(vec![trecho]),
        }
    }
    for faixa in &mut faixas {
        faixa.sort_by(|a, b| a.area.x.total_cmp(&b.area.x));
    }
    // Vão grande na mesma faixa pode ser célula de tabela ou
    // só palavra espaçada (justificado abre vão de mais de um
    // corpo). Célula se denuncia repetindo a mesma fronteira
    // nas outras linhas; vão de palavra, não. Fronteira que
    // repete em outra faixa corta; vão isolado até 2,4 corpos
    // continua a frase. Vão maior que isso é coluna/campo.
    let fronteiras: Vec<(usize, f64)> = faixas
        .iter()
        .enumerate()
        .flat_map(|(i, faixa)| {
            faixa.windows(2).filter_map(move |par| {
                let vao = par[1].area.x - par[0].area.direita();
                (vao > tamanho_de(par[0]).max(tamanho_de(par[1])) * 0.95)
                    .then_some((i, par[0].area.direita()))
            })
        })
        .collect();
    // Fronteira de célula repete perto nas outras linhas e
    // nenhum texto das outras linhas atravessa ela (título de
    // largura total, faixa de um trecho só, não conta).
    // Justificado é o contrário: palavra das outras linhas
    // atravessa qualquer fronteira inventada.
    let repete = |faixa: usize, direita: f64| {
        let perto = fronteiras
            .iter()
            .any(|(outra, x)| *outra != faixa && (x - direita).abs() <= 26.0);
        let atravessa = faixas.iter().enumerate().any(|(outra, f)| {
            outra != faixa
                && f.len() > 1
                && f.iter()
                    .any(|t| t.area.x < direita - 2.0 && t.area.direita() > direita + 2.0)
        });
        perto && !atravessa
    };

    let mut linhas: Vec<LinhaTexto> = Vec::new();
    for (indice_faixa, faixa) in faixas.iter().enumerate() {
        // Segmentos da faixa separados por célula/coluna.
        let mut segmentos: Vec<Vec<&Trecho>> = vec![Vec::new()];
        for par in faixa.windows(2) {
            segmentos.last_mut().unwrap().push(par[0]);
            let vao = par[1].area.x - par[0].area.direita();
            let corpo = tamanho_de(par[0]).max(tamanho_de(par[1]));
            let rotulo = par[0].texto.trim().ends_with(':');
            if vao > corpo * 2.4
                || (vao > corpo * 0.95 && (rotulo || repete(indice_faixa, par[0].area.direita())))
            {
                segmentos.push(Vec::new());
            }
        }
        if let Some(ultimo) = faixa.last() {
            segmentos.last_mut().unwrap().push(ultimo);
        }
        for segmento in segmentos {
            if segmento.is_empty() {
                continue;
            }
            // Espaço entre letras soltas: o vão de palavra é
            // bem maior que o vão típico entre letras daquela
            // linha (tracking largo também). Entre palavras
            // (trecho com mais de uma letra), vão de palavra
            // comum já separa.
            let vaos_letra: Vec<f64> = segmento
                .windows(2)
                .filter(|par| {
                    par[0].texto.trim().chars().count() <= 1
                        && par[1].texto.trim().chars().count() <= 1
                })
                // Vão de tinta entre letras: avanço entre
                // origens engana com letra larga ("m" de
                // "mova" virava "m ova").
                .map(|par| par[1].area.x - par[0].area.direita())
                .filter(|vao| *vao > 0.0)
                .collect();
            // Google Docs (Skia) guarda um glifo por objeto e
            // o espaço grudado no glifo final da palavra
            // ("A ", "s ", ", "), seguido de objeto vazio.
            // Quando só a minoria das letras soltas traz
            // espaço, ele é a fronteira da palavra de
            // verdade; quando quase toda letra traz, é só
            // avanço do motor e quem decide é o vão.
            let letras_soltas_total = segmento
                .iter()
                .filter(|t| t.texto.trim().chars().count() <= 1)
                .count();
            let com_espaco = segmento
                .iter()
                .filter(|t| {
                    t.texto.trim().chars().count() <= 1 && t.texto.ends_with(char::is_whitespace)
                })
                .count();
            let espaco_confiavel =
                letras_soltas_total >= 4 && com_espaco > 0 && com_espaco * 2 < letras_soltas_total;
            let vao_tipico = if vaos_letra.is_empty() {
                0.0
            } else {
                let mut ordenados = vaos_letra.clone();
                ordenados.sort_by(f64::total_cmp);
                ordenados[ordenados.len() / 2]
            };
            let palavras = segmento
                .iter()
                .filter(|t| t.texto.trim().chars().count() > 1)
                .count()
                * 2
                >= segmento.len();
            let mut texto = String::new();
            let mut area = segmento[0].area;
            let mut tamanho = tamanho_de(segmento[0]);
            for (i, trecho) in segmento.iter().enumerate() {
                if i > 0 {
                    let anterior = segmento[i - 1];
                    let vao = trecho.area.x - anterior.area.direita();
                    let corpo = tamanho_de(anterior).max(tamanho_de(trecho));
                    let letras_soltas = anterior.texto.trim().chars().count() <= 1
                        && trecho.texto.trim().chars().count() <= 1;
                    // Linha de palavras (trecho com mais de uma
                    // letra é a maioria): a fronteira entre
                    // trechos já é o espaço — o vão de tinta
                    // entre palavras pode ser menor que 0,16
                    // corpo (lista numerada com negrito colava
                    // "ouvirestrela,aponteparacima"). Pontuação
                    // grudada não ganha espaço. Caixa de avanço
                    // pode até sobrepor a palavra seguinte
                    // (inclui o espaço), por isso o vão pode
                    // ser negativo sem colar as palavras.
                    let gruda = trecho
                        .texto
                        .trim_start()
                        .starts_with([',', '.', ';', ':', '!', '?', '%', ')', ']', '}'])
                        || anterior.texto.trim_end().ends_with(['(', '[', '{']);
                    let separa = if espaco_confiavel
                        && anterior.texto.ends_with(char::is_whitespace)
                        && !gruda
                    {
                        true
                    } else if letras_soltas {
                        vao > corpo * 0.2 && vao > vao_tipico * 2.0 + 0.5
                    } else if palavras {
                        vao > -corpo * 0.5 && !gruda
                    } else {
                        vao > corpo * 0.16
                    };
                    if separa
                        && !texto.ends_with(char::is_whitespace)
                        && !trecho.texto.starts_with(char::is_whitespace)
                    {
                        // Vão largo de verdade ("(     )")
                        // guarda os espaços contados, pra
                        // caixinha medir o interior certo.
                        let espacos = if espaco_confiavel {
                            anterior
                                .texto
                                .chars()
                                .rev()
                                .take_while(|c| c.is_whitespace())
                                .count()
                                .max(1)
                        } else {
                            1
                        };
                        texto.push_str(&" ".repeat(espacos));
                    }
                }
                let pedaco = trecho.texto.replace(['\n', '\r'], " ");
                // Letra solta vem com espaço grudado do motor
                // ("l ", "r ") sem ser fim de palavra: quem
                // decide o espaço é o vão, acima.
                if trecho.texto.trim().chars().count() <= 1 {
                    texto.push_str(pedaco.trim());
                } else {
                    texto.push_str(&pedaco);
                }
                let direita = area.direita().max(trecho.area.direita());
                area.x = area.x.min(trecho.area.x);
                area.largura = direita - area.x;
                let baixo = area.baixo().max(trecho.area.baixo());
                area.y = area.y.min(trecho.area.y);
                area.altura = baixo - area.y;
                tamanho = tamanho.max(tamanho_de(trecho));
            }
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
    }
    linhas
}

/// Fonte real do PDFium por cima dos blocos detectados: nome,
/// família, peso, tamanho e cor do trecho dominante de cada
/// bloco (maior sobreposição). É isto que faz clicar pra editar
/// não mudar a letra e a lateral mostrar a fonte de verdade —
/// a classe genérica continua só como reserva de tela/cópia.
/// `nome_fonte` fica `None` de propósito: quem resolve a tela é
/// a fonte embutida/exata pelo `fonte_original` (caminho já
/// aprovado); pôr a família do PDFium aqui trocaria a embutida
/// pela do sistema sem necessidade — e ela pode ser a
/// substituta larga (Gabarito: `DejaVu Sans` pra
/// `DejaVuSansCondensed`).
pub fn aplicar_fonte_real(blocos: &mut [Bloco], trechos: &[Trecho]) {
    for bloco in blocos.iter_mut() {
        // Dominante por maioria de área do estilo, não por
        // um glifo: glifo por objeto tem área igual pra
        // regular e negrito, e o desempate pegava o negrito
        // — bloco inteiro abria em negrito.
        let mut por_estilo: Vec<((bool, bool, String), f64)> = Vec::new();
        for t in trechos
            .iter()
            .filter(|t| t.pagina == bloco.pagina && !t.invisivel && !t.texto.trim().is_empty())
        {
            let sobreposicao = t.area.sobreposicao(&bloco.area);
            if sobreposicao <= 0.0 {
                continue;
            }
            let formato_t = t.formato();
            let chave = (formato_t.negrito, formato_t.italico, t.fonte.nome.clone());
            if let Some((_, total)) = por_estilo.iter_mut().find(|(c, _)| *c == chave) {
                *total += sobreposicao;
            } else {
                por_estilo.push((chave, sobreposicao));
            }
        }
        let estilo_dominante = por_estilo
            .into_iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(chave, _)| chave);
        let dominante = estilo_dominante.as_ref().and_then(|chave| {
            trechos.iter().find(|t| {
                let formato_t = t.formato();
                t.pagina == bloco.pagina
                    && !t.invisivel
                    && !t.texto.trim().is_empty()
                    && t.area.sobreposicao(&bloco.area) > 0.0
                    && (formato_t.negrito, formato_t.italico, t.fonte.nome.clone()) == *chave
            })
        });
        let Some(trecho) = dominante else { continue };
        let formato = trecho.formato();
        // Nome humano, como a herança já punha: o cru
        // (`DejaVuSerif-Bold`) jogava fora o reconhecimento e
        // a lateral mostrava ★ duplicando a fonte do sistema.
        bloco.fonte_original = Some(nome_exibicao(&trecho.fonte.nome));
        bloco.formato.familia = formato.familia;
        bloco.formato.tamanho = formato.tamanho;
        bloco.formato.cor = formato.cor;
        bloco.formato.negrito = formato.negrito;
        bloco.formato.italico = formato.italico;
        bloco.formato.nome_fonte = None;
        bloco.formato_original = bloco.formato.clone();
        // Negrito/itálico no meio do bloco: cada glifo do
        // PDFium traz a fonte dele; percorre em ordem de
        // leitura com cursor no texto (letra solta não casa
        // com ocorrência anterior) e marca o que difere do
        // estilo base. Sem isso, editar achatava o negrito
        // inline (lista e parágrafo do Google Docs).
        let do_bloco: Vec<&Trecho> = trechos
            .iter()
            .filter(|t| {
                t.pagina == bloco.pagina
                    && !t.invisivel
                    && !t.texto.trim().is_empty()
                    && t.area.x >= bloco.area.x - 4.0
                    && t.area.x <= bloco.area.direita() + 2.0
                    && t.area.y + t.area.altura / 2.0 >= bloco.area.y - 2.0
                    && t.area.y + t.area.altura / 2.0 <= bloco.area.baixo() + 2.0
            })
            .collect();
        // Ordem do fluxo = ordem de leitura; ordenar por y
        // embaralhava glifos da mesma linha (y da tinta varia).
        let mut estilo: Vec<crate::modelo::TrechoEstilo> = Vec::new();
        let mut cursor = 0usize;
        for t in &do_bloco {
            let mostrado = t.texto.trim();
            let Some(pos) = bloco.texto[cursor..]
                .find(mostrado)
                .filter(|pos| *pos <= 60)
            else {
                continue;
            };
            let inicio_byte = cursor + pos;
            cursor = inicio_byte + mostrado.len();
            let formato_t = t.formato();
            // Cor/tamanho/elevação próprios também são trecho:
            // palavra vermelha, maior ou sobrescrita achatava
            // ao editar quando só negrito/itálico contavam.
            let cor_trecho = (formato_t.cor != bloco.formato.cor).then_some(formato_t.cor);
            let tamanho_trecho = ((formato_t.tamanho - bloco.formato.tamanho).abs() > 0.5)
                .then_some(formato_t.tamanho);
            // Elevação pela base da tinta na mesma linha, só
            // pra trecho menor (sobrescrito/subscrito): palavra
            // maior tem baixo maior sem estar rebaixada.
            let elevacao_trecho = if formato_t.tamanho < bloco.formato.tamanho - 0.5 {
                let baixo_linha = do_bloco
                    .iter()
                    .filter(|o| {
                        (o.tamanho - bloco.formato.tamanho).abs() <= 0.5
                            && o.area.y < t.area.baixo()
                            && o.area.baixo() > t.area.y
                    })
                    .map(|o| o.area.baixo())
                    .fold(f64::MIN, f64::max);
                if baixo_linha > f64::MIN {
                    let bruto =
                        (baixo_linha - t.area.baixo()).clamp(-formato_t.tamanho, formato_t.tamanho);
                    // Cedilha/til passam da base sem o trecho
                    // estar rebaixado: small caps com Ç media
                    // elevação de -3,6 e o trecho saía maior/
                    // deslocado ao editar. Só elevação de
                    // verdade (sobrescrito/subscrito) conta.
                    if bruto.abs() < formato_t.tamanho * 0.28 {
                        0.0
                    } else {
                        bruto
                    }
                } else {
                    0.0
                }
            } else {
                0.0
            };
            if formato_t.negrito == bloco.formato.negrito
                && formato_t.italico == bloco.formato.italico
                && cor_trecho.is_none()
                && tamanho_trecho.is_none()
                && elevacao_trecho.abs() <= 0.5
            {
                continue;
            }
            let inicio = bloco.texto[..inicio_byte].chars().count();
            let fim = inicio + mostrado.chars().count();
            if let Some(ultimo) = estilo.last_mut()
                && ultimo.fim == inicio
                && ultimo.negrito == formato_t.negrito
                && ultimo.italico == formato_t.italico
                && ultimo.cor == cor_trecho
                && ultimo.tamanho == tamanho_trecho
                && (ultimo.elevacao - elevacao_trecho).abs() < 0.5
            {
                ultimo.fim = fim;
            } else {
                estilo.push(crate::modelo::TrechoEstilo {
                    inicio,
                    fim,
                    negrito: formato_t.negrito,
                    italico: formato_t.italico,
                    cor: cor_trecho,
                    tamanho: tamanho_trecho,
                    elevacao: elevacao_trecho,
                });
            }
        }
        if !estilo.is_empty() {
            bloco.trechos = estilo.clone();
            bloco.trechos_originais = estilo;
        }
    }
}

/// Centra a caixinha no vão real entre parênteses/colchetes
/// quando eles são trechos próprios (Google Docs guarda um
/// glifo por objeto): estimar pela largura da linha com outra
/// fonte deslocava o X pra cima do "(" em linha curta.
pub fn ajustar_caixinhas(caixinhas: &mut [Caixinha], trechos: &[Trecho]) {
    for caixinha in caixinhas.iter_mut() {
        let centro_y = caixinha.area.y + caixinha.area.altura / 2.0;
        let abre = trechos.iter().find(|t| {
            !t.invisivel
                && t.pagina == caixinha.pagina
                && matches!(t.texto.trim(), "(" | "[")
                && (t.area.y + t.area.altura / 2.0 - centro_y).abs() <= caixinha.area.altura
                && t.area.direita() >= caixinha.area.x - 24.0
                && t.area.x <= caixinha.area.direita() + 8.0
        });
        let Some(abre) = abre else { continue };
        let fecha_texto = if abre.texto.trim() == "(" { ")" } else { "]" };
        let fecha = trechos
            .iter()
            .filter(|t| {
                !t.invisivel
                    && t.pagina == caixinha.pagina
                    && t.texto.trim() == fecha_texto
                    && (t.area.y + t.area.altura / 2.0 - centro_y).abs() <= caixinha.area.altura
                    && t.area.x > abre.area.direita()
                    && t.area.x - abre.area.direita() <= 48.0
            })
            .min_by(|a, b| a.area.x.total_cmp(&b.area.x));
        let Some(fecha) = fecha else { continue };
        let interior_x0 = abre.area.direita();
        let interior_x1 = fecha.area.x;
        if interior_x1 - interior_x0 < 2.0 {
            continue;
        }
        let centro_x = (interior_x0 + interior_x1) / 2.0;
        if abre.texto.trim() == "(" {
            // Vão livre real entre os parênteses (+ respiro
            // dos glifos): o X não encosta neles.
            caixinha.largura_vao = (interior_x1 - interior_x0) + abre.area.altura * 0.08;
        } else {
            // Colchete: interior entre as hastes, sem
            // respiro — X dentro do vão, sem encostar.
            caixinha.largura_vao = interior_x1 - interior_x0;
        }
        caixinha.area.x = centro_x - caixinha.area.largura / 2.0;
        caixinha.area.y = abre.area.y + abre.area.altura / 2.0 - caixinha.area.altura / 2.0;
    }
}
