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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Formatacao {
    pub familia: Familia,
    pub tamanho: f64,
    pub cor: Cor,
    pub negrito: bool,
    pub italico: bool,
    pub sublinhado: bool,
    pub alinhamento: Alinhamento,
}

impl Default for Formatacao {
    fn default() -> Self {
        Self {
            familia: Familia::SemSerifa,
            tamanho: 11.0,
            cor: Cor::AZUL_CANETA,
            negrito: false,
            italico: false,
            sublinhado: false,
            alinhamento: Alinhamento::Esquerda,
        }
    }
}

impl Formatacao {
    pub fn altura_linha(&self) -> f64 {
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
    pub formato: Formatacao,
}

/// Caixinha de marcar X.
#[derive(Clone, Debug, PartialEq)]
pub struct Caixinha {
    pub pagina: usize,
    pub rotulo: String,
    pub area: Retangulo,
    pub marcada: bool,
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
}

impl Bloco {
    pub fn foi_editado(&self) -> bool {
        self.texto != self.texto_original || self.formato != self.formato_original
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
}

/// Tudo que o usuário alterou. Pequeno de propósito: é isso que o
/// histórico copia pra desfazer, nunca o documento inteiro.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Estado {
    pub campos: Vec<Campo>,
    pub caixinhas: Vec<Caixinha>,
    pub blocos: Vec<Bloco>,
    pub imagens: Vec<Imagem>,
}

impl Estado {}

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
