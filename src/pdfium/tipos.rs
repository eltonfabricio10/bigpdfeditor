//! Tipos públicos do motor PDFium e o mapeamento trecho → modelo
//! (LinhaTexto/Formatacao/Bloco) preservando a fonte real.

use crate::fonte::inferir_estilo;
use crate::fonte_tela::nome_exibicao;
use crate::modelo::{Bloco, Caixinha, Cor, Formatacao, LinhaTexto, Retangulo};

mod segmentacao;
pub use segmentacao::aplicar_fonte_real;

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
    /// Família que o PDFium devolve; pode vir vazia ou ser a
    /// substituta interna quando a fonte não está embutida
    /// (Helvetica vira `Chrom Sans OTF`). Nunca é nome pra
    /// mostrar nem pra guardar como fonte escolhida.
    pub familia: String,
    pub embutida: bool,
    /// Peso tipográfico (400 normal, 700 negrito); -1 se desconhecido.
    pub peso: i32,
    /// Flags declaradas da fonte (bit 1 largura fixa, 2
    /// serifada, 7 itálica, 19 negrito forçado); 0 se a
    /// biblioteca não expõe.
    pub flags: i32,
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
    /// Texto girado na folha (matriz fora da horizontal):
    /// não vira bloco editável — editar redesenharia
    /// horizontal e bagunçaria a folha. Fica como está.
    pub girado: bool,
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
    /// Formatação do modelo preservando a fonte real: peso
    /// vira negrito a partir de 600, itálico pelo nome. A classe
    /// genérica (`familia`) é só reserva pra quando o nome real
    /// não resolve na tela — não substitui a fonte de verdade.
    /// `nome_fonte` fica `None`: ele é a fonte do sistema
    /// escolhida pelo painel, e a família que o PDFium devolve
    /// pra fonte não embutida é a substituta interna dele
    /// (Helvetica vira `Chrom Sans OTF`) — guardar isso fazia
    /// o painel mostrar substituta como se fosse a do
    /// documento. Quem nomeia a do documento é
    /// `fonte_original`, no bloco.
    pub fn formato(&self) -> Formatacao {
        let (familia_nome, negrito_nome, italico_nome) = inferir_estilo(&self.fonte.nome);
        // Direto do PDF quando declarado: flag itálica é
        // itálico mesmo com nome que não diz
        // (fonte `MinhaFonte` itálica abria reta). Classe só
        // corrige o padrão sem-serifa do chute pelo nome:
        // serifada/mono declarada manda na reserva.
        let flags = self.fonte.flags;
        let italico = italico_nome || flags & (1 << 6) != 0;
        let familia = if familia_nome == crate::modelo::Familia::SemSerifa && flags & 1 != 0 {
            crate::modelo::Familia::Mono
        } else if familia_nome == crate::modelo::Familia::SemSerifa && flags & (1 << 1) != 0 {
            crate::modelo::Familia::ComSerifa
        } else {
            familia_nome
        };
        Formatacao {
            familia,
            nome_fonte: None,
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
            negrito: self.fonte.peso >= 600 || negrito_nome || flags & (1 << 18) != 0,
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
            quebras_originais: Vec::new(),
            ancoras_linhas: Vec::new(),
            marcado: false,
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
    linhas_de_trechos_marcados(trechos, &[])
}

/// Igual, sabendo os marcadores /BPE da página (texto e
/// área do bloco redesenhado na cópia atual): trecho de
/// bloco marcado por cima da vizinha não a apaga como se
/// fosse cobertura antiga — mesmo começo e largura
/// parecida (±25%) é justamente o bloco movido exatamente
/// sobre ela. Cópia antiga por cobertura não tem marcador
/// e continua escondendo o original sob o branco.
pub fn linhas_de_trechos_marcados(
    trechos: &[Trecho],
    marcados: &[(String, Option<Retangulo>)],
) -> Vec<LinhaTexto> {
    let normalizar = |texto: &str| texto.split_whitespace().collect::<Vec<_>>().join(" ");
    let marcado = |trecho: &Trecho| {
        let texto = normalizar(&trecho.texto);
        !texto.is_empty()
            && marcados.iter().any(|(texto_marcador, area)| {
                let dentro = area.is_none_or(|area| {
                    let centro_x = trecho.area.x + trecho.area.largura / 2.0;
                    let centro_y = trecho.area.y + trecho.area.altura / 2.0;
                    centro_x >= area.x - 2.0
                        && centro_x <= area.direita() + 2.0
                        && centro_y >= area.y - 2.0
                        && centro_y <= area.baixo() + 2.0
                });
                dentro
                    && texto_marcador
                        .lines()
                        .any(|linha| normalizar(linha).contains(&texto))
            })
    };
    // Cópia já salva por cobertura (versões antigas) guarda
    // texto original escondido sob branco + texto novo por
    // cima: reabrir detectava os dois sobrepostos. Trecho
    // coberto por outro posterior na mesma linha/altura sai
    // da detecção — quem está por cima é o que vale. Carimbo
    // sobre parágrafo não cai: altura/começo diferem.
    let coberto = |i: usize, t: &Trecho| {
        trechos.iter().enumerate().skip(i + 1).any(|(_, outro)| {
            if outro.invisivel
                || outro.girado
                || marcado(outro)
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
                // Número curto dentro da caixinha não cobre
                // a linha "[ ] Elétrica" inteira.
                || outro.area.largura < t.area.largura * 0.6
            {
                return false;
            }
            let sobre = t.area.sobreposicao(&outro.area);
            let menor =
                (t.area.largura * t.area.altura).min(outro.area.largura * outro.area.altura);
            // Some o mesmo texto por baixo (sombra/
            // duplicado) e o original de cópia antiga por
            // cobertura: mesmo começo, mesma altura e
            // largura quase igual, texto novo por cima.
            // Texto diferente em outro lugar/tamanho é
            // vizinha de verdade — bloco movido sobre ela
            // ("Questão" sobre "Alternativa", ", abra" sobre
            // "Aparecida" letra a letra) não apaga quem está
            // embaixo ao reabrir.
            let mesmo_texto = t.texto.trim() == outro.texto.trim();
            let cobertura = (t.area.x - outro.area.x).abs() <= 1.5
                && (t.area.largura - outro.area.largura).abs()
                    <= t.area.largura.max(outro.area.largura) * 0.25;
            (mesmo_texto || cobertura) && sobre >= menor * 0.65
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
                && !t.girado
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
    // Número/X desenhado dentro da caixinha é trecho curto
    // contido no trecho da linha ("[ ] Elétrica" + "1" no
    // vão): concatenar na ordem do x jogava o número pro
    // fim do rótulo ("Elétrica 1") e ele virava parte do
    // rótulo. Insere na posição da marca: "[1 ] Elétrica".
    let mut uteis_donos = uteis_donos;
    let mut consumidos: Vec<usize> = Vec::new();
    for i in 0..uteis_donos.len() {
        let curto = uteis_donos[i].texto.trim().to_string();
        let eh_marca = !curto.is_empty()
            && curto.chars().count() <= 2
            && curto
                .chars()
                .all(|c| c.is_ascii_digit() || c == 'x' || c == 'X');
        if !eh_marca {
            continue;
        }
        let centro = uteis_donos[i].area.x + uteis_donos[i].area.largura / 2.0;
        let centro_y = uteis_donos[i].area.y + uteis_donos[i].area.altura / 2.0;
        let dono = uteis_donos.iter().position(|o| {
            o.texto.chars().count() > 3
                && (o.texto.contains('[') || o.texto.contains('('))
                && centro >= o.area.x
                && centro <= o.area.direita()
                && centro_y >= o.area.y - 2.0
                && centro_y <= o.area.baixo() + 2.0
        });
        let Some(dono) = dono else { continue };
        if dono == i {
            continue;
        }
        let texto_dono = uteis_donos[dono].texto.clone();
        // Posição estimada do centro dentro do texto dono,
        // presa entre abre e fecha da marca mais perto.
        let fracao = ((centro - uteis_donos[dono].area.x)
            / uteis_donos[dono].area.largura.max(1.0))
        .clamp(0.0, 1.0);
        let estimado = (fracao * texto_dono.chars().count() as f64).round() as usize;
        let chars: Vec<char> = texto_dono.chars().collect();
        let abre = chars
            .iter()
            .enumerate()
            .filter(|(_, c)| **c == '[' || **c == '(')
            .min_by_key(|(pos, _)| pos.abs_diff(estimado))
            .map(|(pos, _)| pos);
        let Some(abre) = abre else { continue };
        let fecha = if chars[abre] == '[' { ']' } else { ')' };
        if !chars[abre..].contains(&fecha) {
            continue;
        }
        let insercao: usize = chars[..=abre].iter().map(|c| c.len_utf8()).sum();
        uteis_donos[dono].texto.insert_str(insercao, &curto);
        consumidos.push(i);
    }
    for i in consumidos.into_iter().rev() {
        uteis_donos.remove(i);
    }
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
            // Entrelinha apertada da caligrafia (passo = 1
            // corpo): centro da linha vizinha a 0,7 corpo
            // fundia as duas linhas numa só ao reabrir.
            (centro - centro_ref).abs() <= tamanho.max(tamanho_de(referencia)) * 0.45
                || sobreposicao > trecho.area.altura.min(referencia.area.altura) * 0.55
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
        // Camadas da faixa: trecho que nasce bem dentro do
        // anterior é outra camada sobreposta (bloco movido
        // sobre a vizinha letra a letra), não continuação —
        // ordenar só por x intercalava os dois e picava a
        // vizinha ("A" + ", abra..." + "parecida"). Cada
        // camada vira suas linhas; vizinha relê inteira.
        let mut camadas: Vec<Vec<&Trecho>> = Vec::new();
        for trecho in faixa {
            let destino = camadas.iter_mut().find(|camada| {
                let ultimo = camada.last().unwrap();
                let corpo = tamanho_de(ultimo).max(tamanho_de(trecho));
                trecho.area.x
                    >= ultimo.area.direita() - (corpo * 0.5).min(ultimo.area.largura * 0.5)
            });
            match destino {
                Some(camada) => camada.push(trecho),
                None => camadas.push(vec![trecho]),
            }
        }
        // Segmentos de cada camada separados por célula/coluna.
        let mut segmentos: Vec<Vec<&Trecho>> = Vec::new();
        for camada in &camadas {
            let mut segmentos_camada: Vec<Vec<&Trecho>> = vec![Vec::new()];
            for par in camada.windows(2) {
                segmentos_camada.last_mut().unwrap().push(par[0]);
                let vao = par[1].area.x - par[0].area.direita();
                let corpo = tamanho_de(par[0]).max(tamanho_de(par[1]));
                let rotulo = par[0].texto.trim().ends_with(':');
                if vao > corpo * 2.4
                    || (vao > corpo * 0.95
                        && (rotulo || repete(indice_faixa, par[0].area.direita())))
                {
                    segmentos_camada.push(Vec::new());
                }
            }
            if let Some(ultimo) = camada.last() {
                segmentos_camada.last_mut().unwrap().push(ultimo);
            }
            segmentos.extend(segmentos_camada);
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
                    // Mesmo run redesenhado (letra nova na
                    // equivalente com nome/peso do original):
                    // fronteira de objeto não é espaço —
                    // "CURRÍCULO a"/"Criança x" ao reabrir.
                    // Espaço de verdade tem vão de tinta.
                    let nome_run = |nome: &str| {
                        nome.chars()
                            .filter(|c| c.is_alphanumeric())
                            .flat_map(|c| c.to_lowercase())
                            .collect::<String>()
                    };
                    let mesmo_run = nome_run(&anterior.fonte.nome) == nome_run(&trecho.fonte.nome)
                        && (anterior.tamanho - trecho.tamanho).abs() < 0.5
                        && anterior.cor == trecho.cor;
                    let letra_nova = anterior.texto.trim().chars().count() <= 1
                        || trecho.texto.trim().chars().count() <= 1;
                    let separa = if mesmo_run && letra_nova && palavras && !espaco_confiavel {
                        vao > corpo * 0.05 && !gruda
                    } else if espaco_confiavel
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

pub fn ajustar_caixinhas(caixinhas: &mut [Caixinha], trechos: &[Trecho]) {
    for caixinha in caixinhas.iter_mut() {
        let centro_y = caixinha.area.y + caixinha.area.altura / 2.0;
        let abre = trechos.iter().find(|t| {
            !t.invisivel
                && !t.girado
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
                    && !t.girado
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
