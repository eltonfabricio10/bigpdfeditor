//! Modelo de dados: o que o usuário mexe, em pontos do PDF (1/72").
//! Coordenadas com origem no canto superior esquerdo da página,
//! igual à tela; a conversão pro PDF acontece só na hora de salvar.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Retangulo {
    pub x: f64,
    pub y: f64,
    pub largura: f64,
    pub altura: f64,
}

impl Retangulo {
    pub fn new(x: f64, y: f64, largura: f64, altura: f64) -> Self {
        Self {
            x,
            y,
            largura,
            altura,
        }
    }
    pub fn direita(&self) -> f64 {
        self.x + self.largura
    }
    pub fn baixo(&self) -> f64 {
        self.y + self.altura
    }
    pub fn contem(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.direita() && y >= self.y && y <= self.baixo()
    }
    pub fn area(&self) -> f64 {
        self.largura.max(0.0) * self.altura.max(0.0)
    }
    /// Área da interseção com outro retângulo.
    pub fn sobreposicao(&self, outro: &Retangulo) -> f64 {
        let largura = (self.direita().min(outro.direita()) - self.x.max(outro.x)).max(0.0);
        let altura = (self.baixo().min(outro.baixo()) - self.y.max(outro.y)).max(0.0);
        largura * altura
    }
    /// Interseção com outro retângulo (`None` se não encostam).
    pub fn intersecao(&self, outro: &Retangulo) -> Option<Retangulo> {
        let x = self.x.max(outro.x);
        let y = self.y.max(outro.y);
        let largura = self.direita().min(outro.direita()) - x;
        let altura = self.baixo().min(outro.baixo()) - y;
        (largura > 0.0 && altura > 0.0).then(|| Retangulo::new(x, y, largura, altura))
    }
    pub fn deslocado(&self, dx: f64, dy: f64) -> Self {
        Self::new(self.x + dx, self.y + dy, self.largura, self.altura)
    }
    pub fn expandido(&self, folga: f64) -> Self {
        Self::new(
            self.x - folga,
            self.y - folga,
            self.largura + folga * 2.0,
            self.altura + folga * 2.0,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cor {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

impl Cor {
    pub const PRETO: Cor = Cor {
        r: 0.0,
        g: 0.0,
        b: 0.0,
    };
    pub const AZUL_CANETA: Cor = Cor {
        r: 0.05,
        g: 0.15,
        b: 0.65,
    };

    pub fn para_hex(&self) -> String {
        format!(
            "#{:02x}{:02x}{:02x}",
            (self.r.clamp(0.0, 1.0) * 255.0).round() as u8,
            (self.g.clamp(0.0, 1.0) * 255.0).round() as u8,
            (self.b.clamp(0.0, 1.0) * 255.0).round() as u8
        )
    }

    pub fn de_hex(s: &str) -> Option<Cor> {
        let s = s.trim().trim_start_matches('#');
        if s.len() != 6 {
            return None;
        }
        let v = u32::from_str_radix(s, 16).ok()?;
        Some(Cor {
            r: ((v >> 16) & 0xff) as f64 / 255.0,
            g: ((v >> 8) & 0xff) as f64 / 255.0,
            b: (v & 0xff) as f64 / 255.0,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Familia {
    SemSerifa,
    ComSerifa,
    Mono,
}

impl Familia {
    pub fn nome_pdf(&self, negrito: bool, italico: bool) -> &'static str {
        match (self, negrito, italico) {
            (Familia::SemSerifa, false, false) => "Helvetica",
            (Familia::SemSerifa, true, false) => "Helvetica-Bold",
            (Familia::SemSerifa, false, true) => "Helvetica-Oblique",
            (Familia::SemSerifa, true, true) => "Helvetica-BoldOblique",
            (Familia::ComSerifa, false, false) => "Times-Roman",
            (Familia::ComSerifa, true, false) => "Times-Bold",
            (Familia::ComSerifa, false, true) => "Times-Italic",
            (Familia::ComSerifa, true, true) => "Times-BoldItalic",
            (Familia::Mono, false, false) => "Courier",
            (Familia::Mono, true, false) => "Courier-Bold",
            (Familia::Mono, false, true) => "Courier-Oblique",
            (Familia::Mono, true, true) => "Courier-BoldOblique",
        }
    }
    /// Fonte da tela/editor: a mesma família que a cópia embute
    /// (Liberation, métrica compatível com Helvetica/Times/
    /// Courier). "Sans" genérico resolvia pra outra fonte
    /// (Noto/DejaVu, mais larga) e o editor quebrava a linha
    /// diferente da cópia — 7 linhas na tela, 6 no PDF.
    pub fn nome_tela(&self) -> &'static str {
        match self {
            Familia::SemSerifa => "Liberation Sans",
            Familia::ComSerifa => "Liberation Serif",
            Familia::Mono => "Liberation Mono",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alinhamento {
    Esquerda,
    Centro,
    Direita,
    Justificado,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Formatacao {
    pub familia: Familia,
    /// Fonte do sistema escolhida pelo nome (seletor da
    /// lateral). `None` = família genérica / fonte detectada
    /// do PDF, que tem prioridade. Escolher de verdade muda
    /// tela, quebra de linha e cópia — não é só rótulo.
    pub nome_fonte: Option<String>,
    pub tamanho: f64,
    pub cor: Cor,
    pub negrito: bool,
    pub italico: bool,
    pub sublinhado: bool,
    pub alinhamento: Alinhamento,
    /// Multiplicador do espaçamento entre linhas (1,0 = simples).
    pub espacamento_linhas: f64,
    /// Recuo da primeira linha do parágrafo, em pontos.
    pub recuo_primeira_linha: f64,
    /// Espaçamento entre letras herdado do PDF (`Tc`), em
    /// pontos na página. Título com tracking abria espremido
    /// ao editar e a cópia perdia o espaçamento.
    pub espacamento_letras: f64,
    /// Espaçamento entre palavras herdado do PDF (`Tw`), em
    /// pontos na página.
    pub espacamento_palavras: f64,
    /// Escala horizontal herdada (`Tz`/matriz): 1,0 normal,
    /// 0,65 condensado, 1,4 esticado. Sem ela, editar título
    /// condensado/esticado saltava de largura.
    pub escala_horizontal: f64,
}

impl Default for Formatacao {
    fn default() -> Self {
        Self {
            familia: Familia::SemSerifa,
            nome_fonte: None,
            tamanho: 11.0,
            // Recém-instalado, cor padrão é preto (decisão
            // de produto); azul só se ele escolher e salvar.
            cor: Cor::PRETO,
            negrito: false,
            italico: false,
            sublinhado: false,
            alinhamento: Alinhamento::Esquerda,
            espacamento_linhas: 1.0,
            recuo_primeira_linha: 0.0,
            espacamento_letras: 0.0,
            espacamento_palavras: 0.0,
            escala_horizontal: 1.0,
        }
    }
}

impl Formatacao {
    /// Nome da fonte pra tela: a escolhida, senão a
    /// equivalente da família genérica.
    pub fn nome_tela_fonte(&self) -> &str {
        self.nome_fonte
            .as_deref()
            .unwrap_or_else(|| self.familia.nome_tela())
    }
    pub fn altura_linha(&self) -> f64 {
        self.tamanho * 1.25 * self.espacamento_linhas.clamp(0.3, 3.0)
    }
    /// Altura de linha sem o espaçamento escolhido (a do original).
    pub fn altura_linha_simples(&self) -> f64 {
        self.tamanho * 1.25
    }
}

/// Campo de preencher: uma linha do documento onde se digita.
#[derive(Clone, Debug, PartialEq)]
pub struct Campo {
    /// Página onde o texto preenchido está (arrastar pode
    /// levar pra outra página, nos dois sentidos).
    pub pagina: usize,
    /// Página da linha impressa/original: é nela que a
    /// cópia omite o valor antigo e a tela mantém a linha.
    pub pagina_original: usize,
    pub rotulo: String,
    pub area: Retangulo,
    pub texto: String,
    /// Valor como veio no documento (AcroForm preenchido):
    /// apagar cobre o original na tela e na cópia.
    pub texto_original: String,
    pub formato: Formatacao,
    /// Deslocamento do texto preenchido ao arrastar: a área
    /// original (linha impressa) fica onde estava; só o texto
    /// dele se move.
    pub deslocamento: (f64, f64),
    /// Campo excluído inteiro (não só o preenchimento):
    /// lápide pra tela não mostrar nem pegar clique e a
    /// cópia cobrir o valor/linha original e tirar o widget
    /// AcroForm — sem fantasma. Desfazer traz de volta.
    pub apagado: bool,
    /// Valor já desenhado no fluxo da página (cópia reaberta):
    /// mostrar de novo duplicava; editar cobre o original.
    pub valor_no_fluxo: bool,
}

/// Padrão caixa alta/smallcaps do bloco original: só
/// letras maiúsculas (ENHORA, EXPERIENCIA). Digitar
/// minúscula vira maiúscula do mesmo tamanho/peso/fonte;
/// case misto normal (lista) não força nada.
pub fn padrao_caixa_alta(texto_original: &str) -> bool {
    let letras: Vec<char> = texto_original
        .chars()
        .filter(|c| c.is_alphabetic())
        .collect();
    letras.len() >= 3 && letras.iter().all(|c| c.is_uppercase())
}

/// Aplica o padrão caixa alta ao texto digitado, se o
/// original era caixa alta/smallcaps.
pub fn aplicar_case_original(texto_original: &str, texto: &str) -> String {
    if padrao_caixa_alta(texto_original) {
        texto.chars().flat_map(|c| c.to_uppercase()).collect()
    } else {
        texto.to_string()
    }
}

/// Caixa do texto: 0 maiúsculas, 1 minúsculas, 2 primeira
/// letra de cada frase maiúscula, 3 título (cada palavra).
/// Pura e testável; acento acompanha a letra. É a mesma
/// conta que o painel usa pra aplicar e pra mostrar a
/// opção atual selecionada (relato: “a opção de caixa vir
/// selecionado”) — uma fonte só da verdade.
pub fn transformar_caixa_texto(texto: &str, tipo: u8) -> String {
    match tipo {
        0 => texto.to_uppercase(),
        1 => texto.to_lowercase(),
        2 => {
            let mut saida = String::with_capacity(texto.len());
            let mut inicio_frase = true;
            for c in texto.chars() {
                if c.is_alphabetic() {
                    if inicio_frase {
                        saida.extend(c.to_uppercase());
                        inicio_frase = false;
                    } else {
                        saida.extend(c.to_lowercase());
                    }
                } else {
                    saida.push(c);
                    if matches!(c, '.' | '!' | '?' | '\n') {
                        inicio_frase = true;
                    }
                }
            }
            saida
        }
        _ => {
            let mut saida = String::with_capacity(texto.len());
            let mut inicio_palavra = true;
            for c in texto.chars() {
                if c.is_alphabetic() {
                    if inicio_palavra {
                        saida.extend(c.to_uppercase());
                        inicio_palavra = false;
                    } else {
                        saida.extend(c.to_lowercase());
                    }
                } else {
                    saida.push(c);
                    inicio_palavra = true;
                }
            }
            saida
        }
    }
}

/// Caixa atual do texto, pro painel vir com a opção
/// selecionada: todo maiúsculo acende AA, todo minúsculo
/// aa, frase a de primeira maiúscula, título a de título.
/// Caixa mista sem padrão não acende nenhuma — mostrar a
/// mais próxima seria mentir sobre o texto. Palavra única
/// capitalizada (“Primeiro”) é título e frase ao mesmo
/// tempo; acende título, que é como bloco de uma palavra
/// se lê no painel.
pub fn caixa_do_texto(texto: &str) -> Option<u8> {
    let letras: Vec<char> = texto.chars().filter(|c| c.is_alphabetic()).collect();
    if letras.is_empty() {
        return None;
    }
    if letras.iter().all(|c| c.is_uppercase()) {
        return Some(0);
    }
    if letras.iter().all(|c| c.is_lowercase()) {
        return Some(1);
    }
    if transformar_caixa_texto(texto, 3) == texto {
        return Some(3);
    }
    if transformar_caixa_texto(texto, 2) == texto {
        return Some(2);
    }
    None
}

impl Campo {
    /// Área onde o texto preenchido aparece (original +
    /// deslocamento do arrasto).
    pub fn area_texto(&self) -> Retangulo {
        self.area
            .deslocado(self.deslocamento.0, self.deslocamento.1)
    }

    /// Linha de base do texto preenchido: assentada na linha
    /// impressa (o pé da área reconhecida), não flutuando
    /// acima dela. Mesma conta digitando, na tela depois de
    /// sair e na cópia — sem pulo no Tab nem ao clicar fora.
    pub fn base_texto(&self) -> f64 {
        base_campo(self.area_texto(), self.formato.tamanho)
    }

    /// Tamanho herdado grande demais pra altura do campo
    /// corta a letra ao digitar (rótulo 14 num campo de
    /// 16pt: só o pé da letra aparecia e ele tinha que
    /// baixar pra 9 na mão). Baixa sozinho até caber na
    /// altura reconhecida; nunca aumenta o herdado.
    pub fn ajustar_tamanho_ao_campo(&mut self) {
        self.formato.tamanho = tamanho_que_cabe_campo(self.area.altura, self.formato.tamanho);
    }

    /// Herda o tamanho tipográfico do rótulo sem reduzir o valor
    /// abaixo do texto vizinho. Se a caixa reconhecida for baixa,
    /// cresce pra cima mantendo a borda inferior e a linha de base.
    pub fn herdar_tamanho_documento(&mut self, tamanho: f64) {
        if !tamanho.is_finite() || tamanho <= 0.0 {
            return;
        }
        let altura_minima = tamanho * 1.02 + 1.01;
        if self.area.altura < altura_minima {
            let acrescimo = altura_minima - self.area.altura;
            self.area.y -= acrescimo;
            self.area.altura = altura_minima;
        }
        self.formato.tamanho = tamanho;
    }

    /// Excluir preenchimento: apaga só o valor/X e devolve
    /// o campo à linha original; campo e formato ficam.
    pub fn excluir_preenchimento(&mut self) {
        self.texto.clear();
        self.deslocamento = (0.0, 0.0);
        self.pagina = self.pagina_original;
    }

    /// Excluir o campo inteiro: valor some e o campo vira
    /// lápide (ver `apagado`), sem faixa fantasma na tela
    /// nem valor/widget ressuscitando na cópia.
    pub fn excluir_campo(&mut self) {
        self.excluir_preenchimento();
        self.apagado = true;
    }
}

/// Maior tamanho que cabe na altura do campo sem cortar a
/// letra (base assentada 2pt acima do pé). Campo de linha
/// de 14pt mantém a fonte 12 do documento; só campo baixo
/// de verdade encolhe. Piso de 6, igual ao ajuste manual.
pub fn tamanho_que_cabe_campo(altura: f64, desejado: f64) -> f64 {
    if !altura.is_finite() || !desejado.is_finite() {
        return desejado;
    }
    // Campo de linha: a altura da área já é a altura do
    // texto do rótulo, então o valor no tamanho do
    // documento cabe — teto apertado demais fazia o
    // preenchimento nascer miúdo (12 virava 10).
    let teto = (((altura - 1.0) / 1.02) * 2.0).floor() / 2.0;
    desejado.min(teto.max(6.0))
}

/// Base do campo a partir da área: 2pt acima do pé da área
/// (a linha impressa), independente do tamanho da fonte —
/// aumentar a letra faz ela crescer pra cima a partir da
/// linha, sem a base subir nem descer junto (relato
/// registrado: aumentando o tamanho, o texto subia no campo).
pub fn base_campo(area: Retangulo, _tamanho: f64) -> f64 {
    area.baixo() - 2.0
}

/// Respiro lateral do texto preenchido: a tinta começa 2 pt
/// depois da borda esquerda reconhecida do campo, e o texto
/// longo encolhe até caber na largura menos ele. Tela e cópia
/// usam o mesmo valor — a cópia desenhava colada na borda, 2 pt
/// à esquerda do que a tela mostrava, e encolhia para uma
/// largura que a tela não encolhia.
pub const RESPIRO_CAMPO: f64 = 2.0;

/// Tamanho do texto de campo depois de encolher pra caber na
/// largura (o formato original se já cabe). Mesma conta na
/// tela e na cópia: texto longo encolhe nos dois lados — nunca
/// maior na tela e menor no arquivo.
pub fn tamanho_campo_cabendo(
    formato: &Formatacao,
    largura_campo: f64,
    largura_texto: f64,
) -> Formatacao {
    let mut formato = formato.clone();
    let largura_util = (largura_campo - RESPIRO_CAMPO).max(1.0);
    if largura_texto > largura_util && largura_texto > 0.0 {
        formato.tamanho = (formato.tamanho * largura_util / largura_texto).max(6.0);
    }
    formato
}

/// Caixinha de marcar X.
#[derive(Clone, Debug, PartialEq)]
pub struct Caixinha {
    pub pagina: usize,
    pub rotulo: String,
    pub area: Retangulo,
    pub marcada: bool,
    /// Número/texto digitado dentro dos parênteses (atividade
    /// de ordenar: "( )" pede 1 a 6, não X). Vazio = só X.
    pub texto: String,
    /// Largura livre entre parênteses/colchetes, quando
    /// conhecida: o X não pode encostar neles. 0 = sem
    /// limite (marcador, caixinha desenhada ou formulário).
    pub largura_vao: f64,
    /// X já desenhado no documento (cópia reaberta): não
    /// desenhar outro por cima; desmarcar cobre só o X.
    pub marcada_original: bool,
    /// Número já desenhado no documento (cópia numerada
    /// reaberta): não desenhar outro por cima; trocar/
    /// apagar cobre o antigo.
    pub texto_original: String,
}

/// Caixa do X da caixinha: grande e proporcional, como
/// X de caneta — altura quase a do colchete/parêntese e
/// largura ~0,85 da altura, mas dentro do vão livre sem
/// encostar nos colchetes/parênteses (foto registrada:
/// "[X] Hidráulica" encostando de novo). Mesma conta na
/// tela e na cópia.
/// Devolve (área, espessura).
pub fn area_x_caixinha(area: Retangulo, largura_vao: f64) -> (Retangulo, f64) {
    let mut altura = (area.altura * 0.98).max(1.0);
    let mut largura = (altura * 0.85).min(area.largura * 1.6).max(1.0);
    // Vão livre manda: X a 78% dele deixa margem dos dois
    // lados já contando a espessura do traço — a 92% o
    // traço encostava no colchete/parêntese. Estreitando,
    // a altura acompanha (proporção 0,5) pra não virar
    // risco espremido nem X fininho demais.
    let mut espessura = (altura * 0.15).clamp(0.9, 2.4);
    if largura_vao > 0.0 && largura > largura_vao * 0.78 {
        largura = (largura_vao * 0.78).max(1.0);
        altura = (largura / 0.5).min(altura).max(1.0);
        espessura = espessura.min((largura * 0.22).max(0.7));
    }
    let x = area.x + (area.largura - largura) / 2.0;
    let y = area.y + (area.altura - altura) / 2.0;
    (Retangulo::new(x, y, largura, altura), espessura)
}

/// Trecho com estilo próprio dentro do parágrafo (negrito/
/// itálico no meio da frase). Índices em caracteres sobre
/// `Bloco::texto`; abrir pra editar não achata o estilo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrechoEstilo {
    pub inicio: usize,
    pub fim: usize,
    pub negrito: bool,
    pub italico: bool,
    /// Cor própria do trecho (palavra vermelha no meio da
    /// frase); `None` = cor do bloco.
    pub cor: Option<Cor>,
    /// Tamanho próprio em pontos (palavra maior, sobrescrito
    /// menor); `None` = tamanho do bloco.
    pub tamanho: Option<f64>,
    /// Elevação da base em pontos (`Ts`, sobrescrito);
    /// positivo sobe. Zero = base da linha.
    pub elevacao: f64,
}

impl TrechoEstilo {
    /// Igual a menos do arredondamento de ida e volta pelo
    /// editor (valores em milésimos no nome da tag): abrir
    /// pra editar e sair sem digitar não é edição.
    pub fn equivalente(&self, outro: &TrechoEstilo) -> bool {
        let perto = |a: f64, b: f64| (a - b).abs() < 0.002;
        self.inicio == outro.inicio
            && self.fim == outro.fim
            && self.negrito == outro.negrito
            && self.italico == outro.italico
            && match (self.cor, outro.cor) {
                (None, None) => true,
                (Some(a), Some(b)) => perto(a.r, b.r) && perto(a.g, b.g) && perto(a.b, b.b),
                _ => false,
            }
            && match (self.tamanho, outro.tamanho) {
                (None, None) => true,
                (Some(a), Some(b)) => perto(a, b),
                _ => false,
            }
            && perto(self.elevacao, outro.elevacao)
    }
}

/// Listas de trechos equivalentes, trecho a trecho.
pub fn trechos_equivalentes(a: &[TrechoEstilo], b: &[TrechoEstilo]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.equivalente(y))
}

/// Bloco de texto do documento (parágrafo) no modo Editar.
#[derive(Clone, Debug, PartialEq)]
pub struct Bloco {
    /// Página onde o bloco está (arrastar pode levar pra
    /// outra página, nos dois sentidos).
    pub pagina: usize,
    /// Página de onde o bloco veio: é nela que a cópia
    /// omite o texto original e o refluxo empurra o resto.
    pub pagina_original: usize,
    pub area: Retangulo,
    pub texto_original: String,
    pub texto: String,
    pub formato: Formatacao,
    /// Formato como veio do documento: mudar só a formatação
    /// também é edição e tem que redesenhar na cópia.
    pub formato_original: Formatacao,
    /// Nome real da fonte original no PDF (sem etiqueta de
    /// subset), pra tela usar a mesma fonte quando der e pra
    /// lateral mostrar o nome de verdade.
    pub fonte_original: Option<String>,
    /// Nome do recurso da fonte na página (ex. "F1").
    pub fonte_recurso: Option<String>,
    /// Trechos com negrito/itálico próprio, como vieram.
    pub trechos: Vec<TrechoEstilo>,
    pub trechos_originais: Vec<TrechoEstilo>,
    /// Deslocamento do alinhamento na folha (dx, dy): a área
    /// original fica pra remover o texto de onde ele estava.
    pub deslocamento: (f64, f64),
    /// Esticar/diminuir a largura pelas alças laterais:
    /// positivo alarga, negativo estreita; o texto requebra
    /// dentro e a altura acompanha. A área original fica
    /// pra cobertura/remoção do texto de onde ele estava.
    pub largura_extra: f64,
    /// Ordem de desenho do texto na página (maior = por
    /// cima), herdada do grupo: imagem desenhada antes
    /// (pauta, fundo) não rouba o clique; foto depois
    /// manda. Sem herança fica `usize::MAX` (texto manda,
    /// que é o uso pesado).
    pub ordem_desenho: usize,
    /// Largura da página do bloco (0 = desconhecida):
    /// linha única editada que cresce expande a caixa até
    /// caber na folha antes de quebrar (título centrado
    /// curto digitado quebrava na caixa estreita).
    pub largura_pagina: f64,
    /// Índices (em caracteres) dos espaços onde a linha
    /// original quebrava. Mover/editar um fio redesenha nas
    /// mesmas linhas — refluir redistribuía as palavras do
    /// verso/parágrafo e mudava largura/centro (D/E/M).
    pub quebras_originais: Vec<usize>,
    /// Âncora de cada linha original: (origem x, base y)
    /// como desenhada no documento, herdada dos grupos de
    /// texto. Redesenhar ancorado nela mantém tinta/base
    /// no lugar — centrar pelo avanço caligráfico (espaço
    /// sem glifo, tinta fora do avanço) deslocava o título
    /// dos Poemas +20pt e descia a base +5pt a cada edição.
    /// Vazio = sem âncora conhecida (conta genérica).
    pub ancoras_linhas: Vec<(f64, f64)>,
    /// Bloco relido do marcador gravado na cópia (texto e
    /// quebra exatos): segmentação por estilo não pica ele
    /// de novo com o vizinho sobreposto dentro da área.
    pub marcado: bool,
}

impl Bloco {
    pub fn largura_atual(&self) -> f64 {
        (self.area.largura + self.largura_extra).max(20.0)
    }

    /// Caixa de texto inserida pelo usuário: não havia texto
    /// original, então não cobre fundo nem empurra o resto
    /// da página — é elemento por cima, como forma/imagem.
    pub fn eh_inserido(&self) -> bool {
        self.texto_original.is_empty()
    }

    /// Bloco do documento apagado pelo usuário: texto vazio
    /// com original guardado. A lápide fica só pra cópia
    /// omitir o original e o desfazer trazer de volta — na
    /// tela a área some de vez (sem clique, hover, moldura
    /// nem retângulo de seleção), como se nunca tivesse
    /// estado ali. Caixa inserida vazia não é apagada: ela
    /// está nascendo e ainda pode receber texto.
    pub fn apagado(&self) -> bool {
        !self.eh_inserido() && self.texto.trim().is_empty()
    }

    /// Caixa de texto nova no centro indicado, pronta pra
    /// digitar (fonte do programa, cor padrão das configs).
    pub fn caixa_texto(pagina: usize, centro: (f64, f64), formato: Formatacao) -> Self {
        let largura = 220.0;
        let altura = formato.altura_linha();
        Self {
            pagina,
            pagina_original: pagina,
            area: Retangulo::new(
                (centro.0 - largura / 2.0).max(0.0),
                (centro.1 - altura / 2.0).max(0.0),
                largura,
                altura,
            ),
            texto_original: String::new(),
            texto: String::new(),
            formato_original: formato.clone(),
            formato,
            fonte_original: None,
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

    /// Caixa de texto nova no ponto clicado: o clique é o
    /// começo do texto (canto superior esquerdo), presa
    /// dentro da página pra não nascer cortada na borda.
    pub fn caixa_texto_no_ponto(
        pagina: usize,
        ponto: (f64, f64),
        tamanho_pagina: (f64, f64),
        formato: Formatacao,
    ) -> Self {
        let largura = 220.0_f64.min(tamanho_pagina.0.max(20.0));
        let altura = formato.altura_linha();
        Self {
            pagina,
            pagina_original: pagina,
            area: Retangulo::new(
                ponto.0.clamp(0.0, (tamanho_pagina.0 - largura).max(0.0)),
                ponto.1.clamp(0.0, (tamanho_pagina.1 - altura).max(0.0)),
                largura,
                altura,
            ),
            texto_original: String::new(),
            texto: String::new(),
            formato_original: formato.clone(),
            formato,
            fonte_original: None,
            fonte_recurso: None,
            trechos: Vec::new(),
            trechos_originais: Vec::new(),
            deslocamento: (0.0, 0.0),
            largura_extra: 0.0,
            ordem_desenho: usize::MAX,
            largura_pagina: tamanho_pagina.0,
            quebras_originais: Vec::new(),
            ancoras_linhas: Vec::new(),
            marcado: false,
        }
    }

    pub fn foi_editado(&self) -> bool {
        self.texto != self.texto_original
            || self.formato != self.formato_original
            || self.trechos != self.trechos_originais
            || self.deslocamento != (0.0, 0.0)
            || self.largura_extra != 0.0
    }
}

mod elementos;
pub use elementos::*;
