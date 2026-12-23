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
    pub fn deslocado(&self, dx: f64, dy: f64) -> Self {
        Self::new(self.x + dx, self.y + dy, self.largura, self.altura)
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
}

impl Default for Formatacao {
    fn default() -> Self {
        Self {
            familia: Familia::SemSerifa,
            nome_fonte: None,
            tamanho: 11.0,
            cor: Cor::AZUL_CANETA,
            negrito: false,
            italico: false,
            sublinhado: false,
            alinhamento: Alinhamento::Esquerda,
            espacamento_linhas: 1.0,
            recuo_primeira_linha: 0.0,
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
        self.tamanho * 1.25 * self.espacamento_linhas.clamp(0.5, 3.0)
    }
    /// Altura de linha sem o espaçamento escolhido (a do original).
    pub fn altura_linha_simples(&self) -> f64 {
        self.tamanho * 1.25
    }
}

/// Campo de preencher: uma linha do documento onde se digita.
#[derive(Clone, Debug, PartialEq)]
pub struct Campo {
    pub pagina: usize,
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
}

impl Campo {
    /// Área onde o texto preenchido aparece (original +
    /// deslocamento do arrasto).
    pub fn area_texto(&self) -> Retangulo {
        self.area
            .deslocado(self.deslocamento.0, self.deslocamento.1)
    }
}

/// Caixinha de marcar X.
#[derive(Clone, Debug, PartialEq)]
pub struct Caixinha {
    pub pagina: usize,
    pub rotulo: String,
    pub area: Retangulo,
    pub marcada: bool,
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
}

/// Bloco de texto do documento (parágrafo) no modo Editar.
#[derive(Clone, Debug, PartialEq)]
pub struct Bloco {
    pub pagina: usize,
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
}

impl Bloco {
    pub fn largura_atual(&self) -> f64 {
        (self.area.largura + self.largura_extra).max(20.0)
    }

    pub fn foi_editado(&self) -> bool {
        self.texto != self.texto_original
            || self.formato != self.formato_original
            || self.trechos != self.trechos_originais
            || self.deslocamento != (0.0, 0.0)
            || self.largura_extra != 0.0
    }
}

/// Imagem que já estava no PDF, identificada pelo objeto original:
/// nome do recurso XObject + ocorrência na página. Mover, apagar ou
/// substituir mexe na invocação desse objeto, sem recorte raster.
#[derive(Clone, Debug, PartialEq)]
pub struct ImagemOriginal {
    pub pagina: usize,
    pub area: Retangulo,
    pub recurso: String,
    pub ocorrencia: usize,
}

/// Imagem colocada/movida pelo usuário (pixels RGBA, já com
/// transparência). `Arc` porque o histórico copia o estado e
/// pixel de imagem grande não pode ser copiado a cada retrato.
#[derive(Clone, Debug, PartialEq)]
pub struct Imagem {
    pub pagina: usize,
    pub area: Retangulo,
    pub largura_px: u32,
    pub altura_px: u32,
    pub rgba: std::sync::Arc<[u8]>,
    /// Objeto original a mover/apagar/substituir, quando a imagem
    /// já estava no PDF. `None` = imagem nova.
    pub original: Option<ImagemOriginal>,
    /// Reserva: área original a cobrir de branco, só quando o objeto
    /// original não é alcançável (imagem inline, por exemplo).
    pub cobrir_original: Option<Retangulo>,
    /// Trocar o objeto original pelos pixels novos (substituir).
    /// Sem isso, pixels presentes são só prévia do arrasto.
    pub substituir: bool,
    pub apagada: bool,
    /// Giro horário em graus: 0, 90, 180 ou 270. A `area` já é a
    /// caixa envolvente girada; o desenho gira dentro dela.
    pub rotacao: i64,
    /// Ajustes de cor: brilho/contraste -1..1, saturação
    /// 0..2 (1 = original), preto e branco, transparência
    /// 0..1 (0 = opaca). Prévia e cópia aplicam igual.
    pub brilho: f64,
    pub contraste: f64,
    pub saturacao: f64,
    pub preto_branco: bool,
    pub transparencia: f64,
    /// Corte relativo (0..1) dentro da imagem; `None` = inteira.
    pub corte: Option<Retangulo>,
    /// Sombra: intensidade 0..1 (0 = sem sombra, padrão),
    /// distância em pt, direção em graus (0 = direita,
    /// 90 = baixo) e suavidade 0..1 (desfoque da borda).
    pub sombra: f64,
    pub sombra_distancia: f64,
    pub sombra_direcao: f64,
    pub sombra_suavidade: f64,
}

impl Imagem {
    pub fn tem_ajustes(&self) -> bool {
        self.brilho.abs() > 0.001
            || self.contraste.abs() > 0.001
            || (self.saturacao - 1.0).abs() > 0.001
            || self.preto_branco
            || self.transparencia > 0.001
            || self.corte.is_some()
            || self.sombra > 0.001
    }
    /// Deslocamento da sombra (dx, dy) em pt.
    pub fn sombra_deslocamento(&self) -> (f64, f64) {
        let rad = self.sombra_direcao.to_radians();
        (
            self.sombra_distancia * rad.cos(),
            self.sombra_distancia * rad.sin(),
        )
    }
    /// Pixels com ajustes e corte aplicados (RGBA), resolução
    /// cheia.
    pub fn pixels_ajustados(&self) -> (u32, u32, Vec<u8>) {
        crate::imagem_ajustes::aplicar(self)
    }
    /// Pixels da cópia salva: foto reduzida pra ~300 dpi do
    /// tamanho posto (só reduz; assinatura não degrada).
    pub fn pixels_copia(&self) -> (u32, u32, Vec<u8>) {
        crate::imagem_ajustes::aplicar_copia(self)
    }
    /// Prévia de tela com ajustes e corte, reduzida pro alvo
    /// em pixels da folha: tick de slider não paga a cheia.
    pub fn pixels_previa(&self, max_largura: u32, max_altura: u32) -> (u32, u32, Vec<u8>) {
        crate::imagem_ajustes::aplicar_previa(self, max_largura, max_altura)
    }
}

/// Margens da folha em pontos (layout): valem pros
/// alinhamentos e pro refluxo do parágrafo editado. Padrão
/// enxuto de 2 cm quando o conteúdo não diz outra coisa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Margens {
    pub cima: f64,
    pub baixo: f64,
    pub esquerda: f64,
    pub direita: f64,
}
impl Default for Margens {
    fn default() -> Self {
        Self {
            cima: 56.69,
            baixo: 56.69,
            esquerda: 56.69,
            direita: 56.69,
        }
    }
}

/// Posição alinhada na folha: 0 centro horizontal, 1 centro
/// vertical, 2 margem esquerda, 3 margem direita, 4 topo,
/// 5 base. Conta pura, testável.
pub fn alinhar_na_folha(
    area: Retangulo,
    pagina: (f64, f64),
    margens: Margens,
    tipo: u8,
) -> Retangulo {
    let mut nova = area;
    match tipo {
        0 => nova.x = ((pagina.0 - area.largura) / 2.0).max(0.0),
        1 => nova.y = ((pagina.1 - area.altura) / 2.0).max(0.0),
        2 => nova.x = margens.esquerda,
        3 => nova.x = (pagina.0 - margens.direita - area.largura).max(0.0),
        4 => nova.y = margens.cima,
        _ => nova.y = (pagina.1 - margens.baixo - area.altura).max(0.0),
    }
    nova
}

/// Tudo que o usuário alterou. Pequeno de propósito: é isso que o
/// histórico copia pra desfazer, nunca o documento inteiro.
/// Uma página na ordem final do documento editado. `origem` é o
/// índice no PDF original (`None` = página em branco inserida);
/// `rotacao` é o giro extra horário (0/90/180/270) além do que o
/// PDF já tinha. Largura/altura são as da página como exibida,
/// já com o giro extra aplicado.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaginaDoc {
    pub origem: Option<usize>,
    pub rotacao: i64,
    pub largura: f64,
    pub altura: f64,
}

impl PaginaDoc {
    pub fn original(indice: usize, largura: f64, altura: f64) -> Self {
        Self {
            origem: Some(indice),
            rotacao: 0,
            largura,
            altura,
        }
    }
    pub fn em_branco(largura: f64, altura: f64) -> Self {
        Self {
            origem: None,
            rotacao: 0,
            largura,
            altura,
        }
    }
}

/// Gira um retângulo `graus` no sentido horário dentro da página
/// de `largura` × `altura` (origem no canto superior esquerdo).
pub fn girar_retangulo(area: Retangulo, largura: f64, altura: f64, graus: i64) -> Retangulo {
    match graus.rem_euclid(360) {
        90 => Retangulo::new(altura - area.baixo(), area.x, area.altura, area.largura),
        180 => Retangulo::new(
            largura - area.direita(),
            altura - area.baixo(),
            area.largura,
            area.altura,
        ),
        270 => Retangulo::new(area.y, largura - area.direita(), area.altura, area.largura),
        _ => area,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Estado {
    pub campos: Vec<Campo>,
    pub caixinhas: Vec<Caixinha>,
    pub blocos: Vec<Bloco>,
    pub imagens: Vec<Imagem>,
    /// Páginas na ordem final. Vazio = ordem original, sem giro,
    /// sem inserção nem remoção (o caso comum, sem custo).
    pub paginas: Vec<PaginaDoc>,
    pub margens: Margens,
}

impl Estado {
    /// A ordem final difere da original? (página girada, inserida
    /// ou apagada — conta como modificação do documento).
    pub fn paginas_alteradas(&self, total_original: usize) -> bool {
        if self.paginas.is_empty() {
            return false;
        }
        if self.paginas.len() != total_original {
            return true;
        }
        self.paginas
            .iter()
            .enumerate()
            .any(|(i, p)| p.origem != Some(i) || ((p.rotacao % 360) + 360) % 360 != 0)
    }
}

/// Tipo de ação pra permissão do PDF (mesa única: preencher é
/// função do editar; o clique decide, não há modos na tela).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modo {
    Preencher,
    Editar,
}

/// Uma linha de texto extraída do PDF, com posição.
#[derive(Clone, Debug, PartialEq)]
pub struct LinhaTexto {
    pub texto: String,
    pub area: Retangulo,
    pub tamanho: f64,
}

/// Parte uma linha quebrada em segmentos de estilo, a partir
/// do índice em caracteres do início da linha no texto todo.
/// Devolve (texto, formato do segmento, deslocamento em
/// caracteres dentro da linha).
pub fn segmentos_linha(
    linha: &str,
    inicio_linha: usize,
    trechos: &[TrechoEstilo],
    formato: &Formatacao,
) -> Vec<(String, Formatacao, usize)> {
    let total = linha.chars().count();
    let mut cortes: Vec<usize> = vec![0, total];
    for trecho in trechos {
        for limite in [trecho.inicio, trecho.fim] {
            if limite > inicio_linha && limite < inicio_linha + total {
                cortes.push(limite - inicio_linha);
            }
        }
    }
    cortes.sort_unstable();
    cortes.dedup();
    let chars: Vec<char> = linha.chars().collect();
    let mut segmentos = Vec::new();
    for janela in cortes.windows(2) {
        let (de, ate) = (janela[0], janela[1]);
        if de >= ate {
            continue;
        }
        let meio = inicio_linha + de;
        let mut formato_segmento = formato.clone();
        if let Some(trecho) = trechos.iter().find(|t| meio >= t.inicio && meio < t.fim) {
            formato_segmento.negrito = trecho.negrito;
            formato_segmento.italico = trecho.italico;
        }
        segmentos.push((
            chars[de..ate].iter().collect::<String>(),
            formato_segmento,
            de,
        ));
    }
    if segmentos.is_empty() {
        segmentos.push((linha.to_string(), formato.clone(), 0));
    }
    segmentos
}
