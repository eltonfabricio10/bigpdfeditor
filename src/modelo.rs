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
}

impl Default for Formatacao {
    fn default() -> Self {
        Self {
            familia: Familia::SemSerifa,
            nome_fonte: None,
            tamanho: 11.0,
            // Recém-instalado, cor padrão é preto (decisão
            // do Elton); azul só se ele escolher e salvar.
            cor: Cor::PRETO,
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
}

/// Base do campo a partir da área: 2pt acima do pé da área
/// (a linha impressa), nunca acima do assentamento natural
/// da fonte em área baixa demais pra ela.
pub fn base_campo(area: Retangulo, tamanho: f64) -> f64 {
    (area.baixo() - 2.0).max(area.y + tamanho * 0.9)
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
    /// Largura livre entre os parênteses, quando conhecida:
    /// o X não pode encostar neles. 0 = sem limite (colchete,
    /// marcador, caixinha desenhada ou de formulário).
    pub largura_vao: f64,
}

/// Caixa do X da caixinha: grande e proporcional, como
/// X de caneta — altura quase a do colchete/parêntese e
/// largura ~0,85 da altura. Preso dentro do vão estreito
/// de [ ] ele ficava pequeno e espremido (foto do Elton);
/// centrado, pode passar um fio sobre o colchete, igual
/// à mão. Mesma conta na tela e na cópia.
/// Devolve (área, espessura).
pub fn area_x_caixinha(area: Retangulo, largura_vao: f64) -> (Retangulo, f64) {
    let mut altura = (area.altura * 0.98).max(1.0);
    let mut largura = (altura * 0.85).min(area.largura * 1.6).max(1.0);
    // "()" apertado: o vão livre manda. X mais largo que ele
    // encosta nos parênteses (foto do Elton); estreitando,
    // a altura acompanha pra não virar risco espremido.
    if largura_vao > 0.0 && largura > largura_vao * 0.92 {
        largura = (largura_vao * 0.92).max(1.0);
        altura = (largura / 0.6).min(altura).max(1.0);
    }
    let espessura = (altura * 0.15).clamp(0.9, 2.4);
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

/// Imagem que já estava no PDF, identificada pelo objeto original:
/// nome do recurso XObject + ocorrência na página. Mover, apagar ou
/// substituir mexe na invocação desse objeto, sem recorte raster.
#[derive(Clone, Debug, PartialEq)]
pub struct ImagemOriginal {
    pub pagina: usize,
    pub area: Retangulo,
    pub recurso: String,
    pub ocorrencia: usize,
    /// Fração opaca da imagem (SMask): moldura tracejada
    /// transparente sobre texto tem cobertura baixa e não
    /// rouba o clique do texto de dentro.
    pub cobertura_opaca: f64,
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
    /// Página do original a cobrir (a imagem pode estar em
    /// outra página; a cobertura é na de origem).
    pub cobrir_pagina: Option<usize>,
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

/// Forma desenhada pelo usuário: elemento do documento como
/// imagem/texto — move, redimensiona pelas alças, apaga,
/// desfaz e sai na cópia. Conjunto enxuto, sem virar suíte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoForma {
    Retangulo,
    Elipse,
    Linha,
    Seta,
    Triangulo,
}

/// Linha/desenho vetorial que já estava no PDF e virou
/// elemento: guarda de onde veio (ocorrência do grupo no
/// fluxo, pra cópia omitir o original sem duplicar) e os
/// segmentos como estavam, pra redesenhar igual ao mover/
/// redimensionar (tabela continua tabela, não vira linha só).
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalForma {
    /// Página do desenho original (a forma pode ser
    /// arrastada pra outra; a omissão é nesta).
    pub pagina: usize,
    pub ocorrencia: usize,
    pub area: Retangulo,
    pub cor_borda: Cor,
    pub espessura: f64,
    /// Segmentos (x1, y1, x2, y2) em coordenadas da página
    /// como vieram do documento.
    pub segmentos: Vec<(f64, f64, f64, f64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Forma {
    pub pagina: usize,
    pub tipo: TipoForma,
    pub area: Retangulo,
    pub cor_borda: Cor,
    pub espessura: f64,
    /// `None` = sem preenchimento (só borda).
    pub preenchimento: Option<Cor>,
    /// Veio do documento (linha vetorial clicada): a cópia
    /// omite o desenho original e desenha esta no lugar.
    pub original: Option<OriginalForma>,
    /// Forma do documento apagada: fica como lápide pra
    /// cópia saber que o original sai (desfazer ressuscita).
    pub apagada: bool,
}

impl Forma {
    pub fn nova(pagina: usize, tipo: TipoForma, centro: (f64, f64)) -> Self {
        let (largura, altura) = match tipo {
            TipoForma::Linha | TipoForma::Seta => (140.0, 40.0),
            TipoForma::Elipse => (120.0, 90.0),
            _ => (120.0, 90.0),
        };
        Self {
            pagina,
            tipo,
            area: Retangulo::new(
                (centro.0 - largura / 2.0).max(0.0),
                (centro.1 - altura / 2.0).max(0.0),
                largura,
                altura,
            ),
            cor_borda: Cor::AZUL_CANETA,
            espessura: 2.0,
            preenchimento: None,
            original: None,
            apagada: false,
        }
    }

    /// Forma nascida de linha/desenho do documento, já com
    /// cor e espessura do original.
    pub fn do_documento(
        pagina: usize,
        area: Retangulo,
        cor_borda: Cor,
        espessura: f64,
        original: OriginalForma,
    ) -> Self {
        Self {
            pagina,
            tipo: TipoForma::Linha,
            area,
            cor_borda,
            espessura: espessura.max(0.1),
            preenchimento: None,
            original: Some(original),
            apagada: false,
        }
    }

    /// Mexeu de verdade no desenho do documento? Só clicar
    /// pra selecionar não conta: sem mexer, tela e cópia
    /// deixam o original quieto (nada de reconstruir à toa).
    pub fn original_mexida(&self) -> bool {
        let Some(original) = &self.original else {
            return false;
        };
        if self.apagada {
            return true;
        }
        (self.area.x - original.area.x).abs() > 0.5
            || (self.area.y - original.area.y).abs() > 0.5
            || (self.area.largura - original.area.largura).abs() > 0.5
            || (self.area.altura - original.area.altura).abs() > 0.5
            || self.cor_borda != original.cor_borda
            || (self.espessura - original.espessura).abs() > 0.01
            || self.preenchimento.is_some()
    }

    /// Segmentos do original mapeados pra área atual (mover
    /// translada, redimensionar escala; eixo fino de linha
    /// reta acompanha o centro da área).
    pub fn segmentos_atuais(&self) -> Vec<(f64, f64, f64, f64)> {
        let Some(original) = &self.original else {
            return Vec::new();
        };
        let mapear = |v: f64, origem: f64, tamanho_origem: f64, destino: f64, tamanho: f64| {
            if tamanho_origem.abs() < 0.01 {
                destino + tamanho / 2.0
            } else {
                destino + (v - origem) * tamanho / tamanho_origem
            }
        };
        original
            .segmentos
            .iter()
            .map(|&(x1, y1, x2, y2)| {
                (
                    mapear(
                        x1,
                        original.area.x,
                        original.area.largura,
                        self.area.x,
                        self.area.largura,
                    ),
                    mapear(
                        y1,
                        original.area.y,
                        original.area.altura,
                        self.area.y,
                        self.area.altura,
                    ),
                    mapear(
                        x2,
                        original.area.x,
                        original.area.largura,
                        self.area.x,
                        self.area.largura,
                    ),
                    mapear(
                        y2,
                        original.area.y,
                        original.area.altura,
                        self.area.y,
                        self.area.altura,
                    ),
                )
            })
            .collect()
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
    pub formas: Vec<Forma>,
    /// Páginas na ordem final. Vazio = ordem original, sem giro,
    /// sem inserção nem remoção (o caso comum, sem custo).
    pub paginas: Vec<PaginaDoc>,
    pub margens: Margens,
}

impl Estado {
    /// A ordem final difere da original? (página girada, inserida
    /// ou apagada — conta como modificação do documento).
    /// Duplica a página `pagina` logo depois dela: mesma origem
    /// (ou em branco), mesmo giro, e as edições/preenchimentos
    /// dela copiados pra cópia. Quem chama já deslocou os
    /// índices das páginas seguintes (UI) — aqui só entra a
    /// página nova e os itens clonados. `paginas` precisa estar
    /// garantida (não vazia).
    pub fn duplicar_pagina(&mut self, pagina: usize) -> bool {
        let Some(doc) = self.paginas.get(pagina).copied() else {
            return false;
        };
        self.paginas.insert(pagina + 1, doc);
        let mut campos: Vec<Campo> = self
            .campos
            .iter()
            .filter(|c| c.pagina == pagina)
            .cloned()
            .collect();
        for campo in &mut campos {
            campo.pagina = pagina + 1;
            campo.pagina_original = pagina + 1;
        }
        self.campos.extend(campos);
        let mut caixinhas: Vec<Caixinha> = self
            .caixinhas
            .iter()
            .filter(|c| c.pagina == pagina)
            .cloned()
            .collect();
        for caixinha in &mut caixinhas {
            caixinha.pagina = pagina + 1;
        }
        self.caixinhas.extend(caixinhas);
        let mut blocos: Vec<Bloco> = self
            .blocos
            .iter()
            .filter(|b| b.pagina == pagina)
            .cloned()
            .collect();
        for bloco in &mut blocos {
            bloco.pagina = pagina + 1;
            bloco.pagina_original = pagina + 1;
        }
        self.blocos.extend(blocos);
        let mut imagens: Vec<Imagem> = self
            .imagens
            .iter()
            .filter(|i| i.pagina == pagina)
            .cloned()
            .collect();
        for imagem in &mut imagens {
            imagem.pagina = pagina + 1;
            if imagem.cobrir_pagina.is_some() {
                imagem.cobrir_pagina = Some(pagina + 1);
            }
            if let Some(original) = &mut imagem.original {
                original.pagina = pagina + 1;
            }
        }
        self.imagens.extend(imagens);
        let mut formas: Vec<Forma> = self
            .formas
            .iter()
            .filter(|f| f.pagina == pagina)
            .cloned()
            .collect();
        for forma in &mut formas {
            forma.pagina = pagina + 1;
            if let Some(original) = &mut forma.original {
                original.pagina = pagina + 1;
            }
        }
        self.formas.extend(formas);
        true
    }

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
