//! Desenho da cópia: tela de operações e gerenciador de fontes
//! (padrão, original reutilizada ou do sistema embutida).

use crate::fonte::{self, Codificador, FontePronta};
use crate::modelo::{Alinhamento, Estado, Forma, Formatacao, Retangulo, TipoForma};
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
}

pub(crate) struct Tela {
    pub(crate) ops: Vec<Operation>,
    altura_pagina: f64,
}

impl Tela {
    pub(crate) fn new(altura_pagina: f64) -> Self {
        Self {
            ops: Vec::new(),
            altura_pagina,
        }
    }
    pub(crate) fn op(&mut self, operador: &str, operandos: Vec<Object>) {
        self.ops.push(Operation::new(operador, operandos));
    }
    pub(crate) fn y_pdf(&self, y_topo: f64) -> f64 {
        self.altura_pagina - y_topo
    }
    pub(crate) fn cobrir(&mut self, area: Retangulo) {
        self.op("q", vec![]);
        self.op("rg", vec![real(1.0), real(1.0), real(1.0)]);
        self.op(
            "re",
            vec![
                real(area.x - 1.0),
                real(self.y_pdf(area.baixo()) - 1.0),
                real(area.largura + 2.0),
                real(area.altura + 2.0),
            ],
        );
        self.op("f", vec![]);
        self.op("Q", vec![]);
    }
    /// Sombra da imagem: retângulo cinza deslocado atrás dela.
    /// Suavidade espalha em camadas cada vez mais claras.
    pub(crate) fn sombra(
        &mut self,
        area: Retangulo,
        intensidade: f64,
        dx: f64,
        dy: f64,
        suavidade: f64,
    ) {
        if intensidade <= 0.001 {
            return;
        }
        let camadas = 1 + (suavidade.clamp(0.0, 1.0) * 7.0).round() as i32;
        for camada in (0..camadas).rev() {
            let espalha = camada as f64 * suavidade.clamp(0.0, 1.0) * 3.0;
            let fracao = 1.0 - camada as f64 / camadas as f64;
            let cinza = 1.0 - intensidade.clamp(0.0, 1.0) * 0.45 * fracao;
            self.op("q", vec![]);
            self.op("rg", vec![real(cinza), real(cinza), real(cinza)]);
            self.op(
                "re",
                vec![
                    real(area.x + dx - espalha),
                    real(self.y_pdf(area.baixo() + dy + espalha)),
                    real(area.largura + espalha * 2.0),
                    real(area.altura + espalha * 2.0),
                ],
            );
            self.op("f", vec![]);
            self.op("Q", vec![]);
        }
    }
    pub(crate) fn linha(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        cor: crate::modelo::Cor,
        espessura: f64,
    ) {
        self.op("q", vec![]);
        self.op("RG", vec![real(cor.r), real(cor.g), real(cor.b)]);
        self.op("w", vec![real(espessura)]);
        self.op("m", vec![real(x1), real(self.y_pdf(y1))]);
        self.op("l", vec![real(x2), real(self.y_pdf(y2))]);
        self.op("S", vec![]);
        self.op("Q", vec![]);
    }
    /// Forma do usuário na cópia: mesmo desenho da tela.
    pub(crate) fn forma(&mut self, forma: &Forma) {
        let a = forma.area;
        let borda = forma.cor_borda;
        self.op("q", vec![]);
        self.op("RG", vec![real(borda.r), real(borda.g), real(borda.b)]);
        if let Some(cor) = forma.preenchimento {
            self.op("rg", vec![real(cor.r), real(cor.g), real(cor.b)]);
        }
        self.op("w", vec![real(forma.espessura.max(0.1))]);
        let fechar = forma.preenchimento.is_some()
            && !matches!(forma.tipo, TipoForma::Linha | TipoForma::Seta);
        // Linha/desenho do documento: segmentos dele mapeados
        // pra área atual, igual à tela.
        let segmentos = forma.segmentos_atuais();
        if !segmentos.is_empty() {
            for (x1, y1, x2, y2) in segmentos {
                self.op("m", vec![real(x1), real(self.y_pdf(y1))]);
                self.op("l", vec![real(x2), real(self.y_pdf(y2))]);
            }
            self.op(if fechar { "B" } else { "S" }, vec![]);
            self.op("Q", vec![]);
            return;
        }
        match forma.tipo {
            TipoForma::Retangulo => {
                self.op(
                    "re",
                    vec![
                        real(a.x),
                        real(self.y_pdf(a.baixo())),
                        real(a.largura),
                        real(a.altura),
                    ],
                );
            }
            TipoForma::Elipse => {
                let (cx, cy) = (a.x + a.largura / 2.0, a.y + a.altura / 2.0);
                let (rx, ry) = (a.largura / 2.0, a.altura / 2.0);
                let k = 0.552_284_8;
                let ponto = |tela: &mut Tela, op: &str, pts: &[(f64, f64)]| {
                    let mut ops = Vec::new();
                    for (x, y) in pts {
                        ops.push(real(*x));
                        ops.push(real(tela.y_pdf(*y)));
                    }
                    tela.op(op, ops);
                };
                ponto(self, "m", &[(cx + rx, cy)]);
                ponto(
                    self,
                    "c",
                    &[
                        (cx + rx, cy + ry * k),
                        (cx + rx * k, cy + ry),
                        (cx, cy + ry),
                    ],
                );
                ponto(
                    self,
                    "c",
                    &[
                        (cx - rx * k, cy + ry),
                        (cx - rx, cy + ry * k),
                        (cx - rx, cy),
                    ],
                );
                ponto(
                    self,
                    "c",
                    &[
                        (cx - rx, cy - ry * k),
                        (cx - rx * k, cy - ry),
                        (cx, cy - ry),
                    ],
                );
                ponto(
                    self,
                    "c",
                    &[
                        (cx + rx * k, cy - ry),
                        (cx + rx, cy - ry * k),
                        (cx + rx, cy),
                    ],
                );
                self.op("h", vec![]);
            }
            TipoForma::Triangulo => {
                let topo = (a.x + a.largura / 2.0, a.y);
                self.op("m", vec![real(topo.0), real(self.y_pdf(topo.1))]);
                self.op("l", vec![real(a.direita()), real(self.y_pdf(a.baixo()))]);
                self.op("l", vec![real(a.x), real(self.y_pdf(a.baixo()))]);
                self.op("h", vec![]);
            }
            TipoForma::Linha | TipoForma::Seta => {
                let y = a.y + a.altura / 2.0;
                self.op("m", vec![real(a.x), real(self.y_pdf(y))]);
                self.op("l", vec![real(a.direita()), real(self.y_pdf(y))]);
                if forma.tipo == TipoForma::Seta {
                    let ponta = (a.altura * 0.45).clamp(6.0, 28.0);
                    self.op(
                        "m",
                        vec![
                            real(a.direita() - ponta),
                            real(self.y_pdf(y - ponta * 0.55)),
                        ],
                    );
                    self.op("l", vec![real(a.direita()), real(self.y_pdf(y))]);
                    self.op(
                        "l",
                        vec![
                            real(a.direita() - ponta),
                            real(self.y_pdf(y + ponta * 0.55)),
                        ],
                    );
                }
            }
        }
        self.op(if fechar { "B" } else { "S" }, vec![]);
        self.op("Q", vec![]);
    }
    /// Uma linha de texto; `y_topo` é o topo da linha.
    pub(crate) fn texto(&mut self, desenho: &LinhaDesenho) {
        let (x, y_topo, largura, linha, formato, fonte, ultima) = (
            desenho.x,
            desenho.y_topo,
            desenho.largura,
            desenho.linha,
            desenho.formato,
            desenho.fonte,
            desenho.ultima,
        );
        if linha.is_empty() {
            return;
        }
        let largura_texto = fonte.largura(linha, formato);
        let (dx, espacamento) = match formato.alinhamento {
            Alinhamento::Esquerda => (0.0, 0.0),
            Alinhamento::Centro => ((largura - largura_texto) / 2.0, 0.0),
            Alinhamento::Direita => (largura - largura_texto, 0.0),
            Alinhamento::Justificado => {
                let espacos = linha.matches(' ').count();
                if ultima || espacos == 0 {
                    (0.0, 0.0)
                } else {
                    (0.0, ((largura - largura_texto) / espacos as f64).max(0.0))
                }
            }
        };
        let base = self.y_pdf(y_topo + formato.tamanho * 0.9);
        if let Codificador::Mundial(pronto) = &fonte.codificador {
            self.texto_mundial(pronto, linha, formato, x + dx.max(0.0), base, espacamento);
            if formato.sublinhado {
                let y = y_topo + formato.tamanho * 1.05;
                self.linha(
                    x + dx.max(0.0),
                    y,
                    x + dx.max(0.0) + largura_texto,
                    y,
                    formato.cor,
                    0.7,
                );
            }
            return;
        }
        self.op("q", vec![]);
        self.op("BT", vec![]);
        self.op(
            "Tf",
            vec![
                Object::Name(fonte.apelido.as_bytes().to_vec()),
                real(formato.tamanho),
            ],
        );
        self.op(
            "rg",
            vec![
                real(formato.cor.r),
                real(formato.cor.g),
                real(formato.cor.b),
            ],
        );
        if espacamento > 0.0 {
            self.op("Tw", vec![real(espacamento)]);
        }
        self.op("Td", vec![real(x + dx.max(0.0)), real(base)]);
        self.op(
            "Tj",
            vec![Object::String(
                fonte.codificador.codificar(linha),
                StringFormat::Hexadecimal,
            )],
        );
        self.op("ET", vec![]);
        self.op("Q", vec![]);
        if formato.sublinhado {
            let y = y_topo + formato.tamanho * 1.05;
            self.linha(
                x + dx.max(0.0),
                y,
                x + dx.max(0.0) + largura_texto,
                y,
                formato.cor,
                0.7,
            );
        }
    }
    /// Linha mundial: runs moldados em ordem visual, cada um com
    /// sua fonte; ajustes TJ pro avanço moldado exato; ActualText
    /// com o texto lógico pra extração sair na ordem de leitura.
    fn texto_mundial(
        &mut self,
        pronto: &crate::texto_mundial::MundialPronto,
        linha: &str,
        formato: &Formatacao,
        x: f64,
        base: f64,
        espacamento: f64,
    ) {
        let Some(runs) = pronto.moldar_visual(linha) else {
            return;
        };
        self.op("q", vec![]);
        // /Span << /ActualText <FEFF...> >> BDC ... EMC
        let mut atual: Vec<u8> = vec![0xFE, 0xFF];
        for unidade in linha.encode_utf16() {
            atual.extend_from_slice(&unidade.to_be_bytes());
        }
        let mut span = Dictionary::new();
        span.set(
            "ActualText",
            Object::String(atual, StringFormat::Hexadecimal),
        );
        self.op(
            "BDC",
            vec![Object::Name(b"Span".to_vec()), Object::Dictionary(span)],
        );
        self.op("BT", vec![]);
        self.op(
            "rg",
            vec![
                real(formato.cor.r),
                real(formato.cor.g),
                real(formato.cor.b),
            ],
        );
        self.op("Td", vec![real(x), real(base)]);
        let mut rise_atual = 0.0f64;
        for run in &runs {
            if run.glifos.is_empty() {
                continue;
            }
            self.op(
                "Tf",
                vec![
                    Object::Name(run.apelido.as_bytes().to_vec()),
                    real(formato.tamanho),
                ],
            );
            // TJ com ajuste entre glifos: avanço do PDF (W) menos
            // o ajuste = avanço moldado (kerning/ligatura certos).
            let mut pedacos: Vec<Object> = Vec::new();
            let mut bytes: Vec<u8> = Vec::new();
            let descarregar = |tela: &mut Tela, pedacos: &mut Vec<Object>, bytes: &mut Vec<u8>| {
                if !bytes.is_empty() {
                    pedacos.push(Object::String(
                        std::mem::take(bytes),
                        StringFormat::Hexadecimal,
                    ));
                }
                if !pedacos.is_empty() {
                    tela.op("TJ", vec![Object::Array(std::mem::take(pedacos))]);
                }
            };
            for glifo in &run.glifos {
                let rise = glifo.desloc_y * formato.tamanho;
                if (rise - rise_atual).abs() > 0.01 {
                    descarregar(self, &mut pedacos, &mut bytes);
                    self.op("Ts", vec![real(rise)]);
                    rise_atual = rise;
                }
                // Deslocamento x do glifo vira ajuste antes dele.
                let ajuste_antes = -glifo.desloc_x * 1000.0;
                if ajuste_antes.abs() > 0.5 {
                    if !bytes.is_empty() {
                        pedacos.push(Object::String(
                            std::mem::take(&mut bytes),
                            StringFormat::Hexadecimal,
                        ));
                    }
                    pedacos.push(real(ajuste_antes));
                }
                let codigo_bytes = glifo.codigo.to_be_bytes();
                bytes.extend_from_slice(&codigo_bytes[2 - glifo.n_bytes as usize..]);
                // O deslocamento x é só posição, não avanço:
                // compensa no ajuste pra não empurrar o resto.
                // Justificado: o espaço extra vai depois do espaço.
                let extra_justificado = if glifo.espaco && espacamento > 0.0 {
                    espacamento / formato.tamanho
                } else {
                    0.0
                };
                let ajuste =
                    (glifo.largura_w - glifo.avanco + glifo.desloc_x - extra_justificado) * 1000.0;
                if ajuste.abs() > 0.5 {
                    pedacos.push(Object::String(
                        std::mem::take(&mut bytes),
                        StringFormat::Hexadecimal,
                    ));
                    pedacos.push(real(ajuste));
                }
            }
            descarregar(self, &mut pedacos, &mut bytes);
            if rise_atual != 0.0 {
                self.op("Ts", vec![real(0.0)]);
                rise_atual = 0.0;
            }
        }
        self.op("ET", vec![]);
        self.op("EMC", vec![]);
        self.op("Q", vec![]);
    }
    /// Imagem colocada girada (90° por vez, sentido horário na
    /// folha): a matriz cm gira o quadrado unitário dentro da
    /// caixa envolvente `area`, sem recorte raster.
    pub(crate) fn imagem_rotacionada(&mut self, nome: &str, area: Retangulo, rotacao: i64) {
        let (w, h) = (area.largura, area.altura);
        let topo = self.y_pdf(area.y);
        let baixo = self.y_pdf(area.baixo());
        let cm = match rotacao.rem_euclid(360) {
            90 => [0.0, -h, w, 0.0, area.x, topo],
            180 => [-w, 0.0, 0.0, -h, area.direita(), topo],
            270 => [0.0, h, -w, 0.0, area.direita(), baixo],
            _ => [w, 0.0, 0.0, h, area.x, baixo],
        };
        self.op("q", vec![]);
        self.op("cm", cm.iter().map(|v| real(*v)).collect());
        self.op("Do", vec![Object::Name(nome.as_bytes().to_vec())]);
        self.op("Q", vec![]);
    }
}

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

impl Fontes {
    pub(crate) fn new(estado: &Estado, ocupados: std::collections::HashSet<String>) -> Self {
        let mut textos: BTreeMap<String, String> = BTreeMap::new();
        let mut lista: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for bloco in estado.blocos.iter().filter(|b| b.foi_editado()) {
            textos
                .entry(chave_estilo(&bloco.formato))
                .or_default()
                .push_str(&bloco.texto);
            lista
                .entry(chave_estilo(&bloco.formato))
                .or_default()
                .push(bloco.texto.clone());
        }
        for campo in estado.campos.iter().filter(|c| !c.texto.is_empty()) {
            textos
                .entry(chave_estilo(&campo.formato))
                .or_default()
                .push_str(&campo.texto);
            lista
                .entry(chave_estilo(&campo.formato))
                .or_default()
                .push(campo.texto.clone());
        }
        Self {
            registradas: BTreeMap::new(),
            cache: BTreeMap::new(),
            mundial_falhou: std::collections::HashSet::new(),
            textos_por_estilo: textos,
            lista_textos_por_estilo: lista,
            proximo: 0,
            ocupados,
            descricoes: Vec::new(),
        }
    }

    fn registrar(&mut self, apelido: String, id: ObjectId, pronta: FontePronta) -> FontePronta {
        self.registradas.insert(apelido.clone(), id);
        if !self.descricoes.contains(&pronta.descricao) {
            self.descricoes.push(pronta.descricao.clone());
        }
        let mut pronta = pronta;
        pronta.apelido = apelido;
        pronta
    }

    fn novo_apelido(&mut self) -> String {
        loop {
            let apelido = format!("BPE{}", self.proximo);
            self.proximo += 1;
            if !self.ocupados.contains(&apelido) {
                self.ocupados.insert(apelido.clone());
                return apelido;
            }
        }
    }

    /// Fonte padrão do PDF (Helvetica/Times/Courier).
    fn padrao(&mut self, doc: &mut Document, formato: &Formatacao) -> FontePronta {
        let nome_pdf = formato
            .familia
            .nome_pdf(formato.negrito, formato.italico)
            .to_string();
        let chave = format!("padrao-{nome_pdf}");
        if let Some(pronta) = self.cache.get(&chave) {
            return pronta.clone();
        }
        let mut dict = Dictionary::new();
        dict.set("Type", Object::Name(b"Font".to_vec()));
        dict.set("Subtype", Object::Name(b"Type1".to_vec()));
        dict.set("BaseFont", Object::Name(nome_pdf.as_bytes().to_vec()));
        dict.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
        let id = doc.add_object(Object::Dictionary(dict));
        let apelido = self.novo_apelido();
        let pronta = self.registrar(
            apelido,
            id,
            FontePronta {
                apelido: String::new(),
                codificador: Codificador::WinAnsi,
                larguras: None,
                descricao: format!("padrao|{nome_pdf}"),
            },
        );
        self.cache.insert(chave, pronta.clone());
        pronta
    }

    /// Fonte do sistema embutida, se houver e cobrir o texto.
    fn embutida(&mut self, doc: &mut Document, formato: &Formatacao) -> Option<FontePronta> {
        let texto = self
            .textos_por_estilo
            .get(&chave_estilo(formato))
            .cloned()
            .unwrap_or_default();
        self.embutida_texto(doc, formato, &texto)
    }

    /// Igual a `embutida`, com o texto dado (família exata do
    /// documento não está na união por estilo do bloco).
    fn embutida_texto(
        &mut self,
        doc: &mut Document,
        formato: &Formatacao,
        texto: &str,
    ) -> Option<FontePronta> {
        // Subset cobre só o texto embutido: cache por estilo +
        // texto, senão o segundo bloco da mesma família exata
        // herdava subset sem os caracteres dele.
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            texto.hash(&mut h);
            h.finish()
        };
        let chave = format!("embutida-{}-{hash:x}", chave_estilo(formato));
        if let Some(pronta) = self.cache.get(&chave) {
            return Some(pronta.clone());
        }
        let texto = texto.to_string();
        let Some((id, pronta)) = fonte::embutir_formatacao(
            doc,
            formato.familia,
            formato.nome_fonte.as_deref(),
            formato.negrito,
            formato.italico,
            &texto,
        ) else {
            // Fonte restrita (fsType): regra dela, e o status
            // explica em vez de cair pra padrão calado.
            if let Some(sistema) = crate::fonte_sistema::localizar_formatacao(
                formato.familia,
                formato.nome_fonte.as_deref(),
                formato.negrito,
                formato.italico,
            ) && sistema.restrita()
            {
                let descricao = format!("restrita|{}", sistema.nome);
                if !self.descricoes.contains(&descricao) {
                    self.descricoes.push(descricao);
                }
            }
            return None;
        };
        let apelido = self.novo_apelido();
        let pronta = self.registrar(apelido, id, pronta);
        self.cache.insert(chave, pronta.clone());
        Some(pronta)
    }

    /// Conjunto mundial embutido (runs com fonte de reserva por
    /// script, moldados), se der pra montar.
    fn mundial(&mut self, doc: &mut Document, formato: &Formatacao) -> Option<FontePronta> {
        let chave = format!("mundial-{}", chave_estilo(formato));
        if let Some(pronta) = self.cache.get(&chave) {
            return Some(pronta.clone());
        }
        if self.mundial_falhou.contains(&chave) {
            return None;
        }
        let textos = self
            .lista_textos_por_estilo
            .get(&chave_estilo(formato))
            .cloned()
            .unwrap_or_default();
        if textos.is_empty() {
            return None;
        }
        let apelidos: Vec<String> = (0..32).map(|_| self.novo_apelido()).collect();
        let Some(embutido) = crate::texto_mundial::embutir_mundial(
            doc,
            formato.familia,
            formato.nome_fonte.as_deref(),
            formato.negrito,
            formato.italico,
            &textos,
            &apelidos,
        ) else {
            self.mundial_falhou.insert(chave);
            return None;
        };
        for (apelido, id) in &embutido.registradas {
            self.registradas.insert(apelido.clone(), *id);
        }
        for descricao in &embutido.descricoes {
            if !self.descricoes.contains(descricao) {
                self.descricoes.push(descricao.clone());
            }
        }
        let pronta = embutido.pronta;
        self.cache.insert(chave, pronta.clone());
        Some(pronta)
    }

    /// Fonte pra redesenhar um bloco editado: original reutilizada
    /// quando o estilo não mudou e a codificação cobre; senão a
    /// equivalente do sistema embutida; senão a padrão.
    pub(crate) fn para_bloco(
        &mut self,
        doc: &mut Document,
        recursos: &Dictionary,
        recurso_original: Option<&str>,
        bloco: &crate::modelo::Bloco,
    ) -> FontePronta {
        // Texto que precisa de moldagem (árabe, hebraico, marcas,
        // emoji...) não sai certo nem na fonte original nem numa
        // fonte só sem moldar: vai pelo caminho mundial.
        if crate::texto_mundial::precisa_shaping(&bloco.texto)
            && let Some(pronta) = self.mundial(doc, &bloco.formato)
            && pronta.codificador.cobre(&bloco.texto)
        {
            return pronta;
        }
        // Fonte escolhida pelo nome manda: não reutiliza a
        // original por cima da escolha dele.
        if bloco.formato.nome_fonte.is_none()
            && let Some(nome) = recurso_original
            && let Some(original) = fonte::analisar_original(doc, recursos, nome)
        {
            let mesmo_estilo = original.familia == bloco.formato.familia
                && original.negrito == bloco.formato.negrito
                && original.italico == bloco.formato.italico;
            if mesmo_estilo
                && let Some(mut pronta) =
                    original.reutilizavel_para(&bloco.texto, &bloco.texto_original)
            {
                pronta.apelido = nome.to_string();
                if !self.descricoes.contains(&pronta.descricao) {
                    self.descricoes.push(pronta.descricao.clone());
                }
                return pronta;
            }
        }
        // Original não reutilizável (subset sem o caractere
        // novo da correção): família exata do documento
        // instalada no sistema, antes da genérica — corrigir
        // uma palavra não pode trocar a fonte do bloco.
        if bloco.formato.nome_fonte.is_none()
            && let Some(nome) = &bloco.fonte_original
        {
            let mut formato = bloco.formato.clone();
            formato.nome_fonte = Some(crate::fonte_tela::familia_candidata(nome));
            if let Some(pronta) = self.embutida_texto(doc, &formato, &bloco.texto)
                && pronta.codificador.cobre(&bloco.texto)
            {
                return pronta;
            }
        }
        if let Some(pronta) = self.embutida(doc, &bloco.formato)
            && pronta.codificador.cobre(&bloco.texto)
        {
            return pronta;
        }
        // Uma fonte só não cobre (CJK, emoji...): mundial.
        if let Some(pronta) = self.mundial(doc, &bloco.formato)
            && pronta.codificador.cobre(&bloco.texto)
        {
            return pronta;
        }
        self.padrao(doc, &bloco.formato)
    }

    /// Fonte pra trecho com estilo próprio: mesma família,
    /// peso/itálico do trecho (original do PDF é a base; trecho
    /// diferente usa equivalente embutida/padrão do estilo).
    pub(crate) fn para_trecho(
        &mut self,
        doc: &mut Document,
        recursos: &Dictionary,
        recurso_original: Option<&str>,
        bloco: &crate::modelo::Bloco,
        formato: &Formatacao,
        texto_trecho: &str,
    ) -> FontePronta {
        let mut copia = bloco.clone();
        copia.formato = formato.clone();
        // Fonte original do próprio trecho (ex.: Garamond-Bold
        // subset da página) reutilizada quando cobre o texto:
        // equivalente do sistema sumia com o segmento.
        if formato.nome_fonte.is_none()
            && let Some(nome) = recurso_original
            && let Some(original) = fonte::analisar_original(doc, recursos, nome)
            && original.negrito == formato.negrito
            && original.italico == formato.italico
            && let Some(mut pronta) =
                original.reutilizavel_para(texto_trecho, &bloco.texto_original)
        {
            pronta.apelido = nome.to_string();
            if !self.descricoes.contains(&pronta.descricao) {
                self.descricoes.push(pronta.descricao.clone());
            }
            return pronta;
        }
        if formato.nome_fonte.is_none()
            && let Some(nome) = &bloco.fonte_original
        {
            let mut exato = formato.clone();
            exato.nome_fonte = Some(crate::fonte_tela::familia_candidata(nome));
            if let Some(pronta) = self.embutida_texto(doc, &exato, texto_trecho)
                && pronta.codificador.cobre(texto_trecho)
            {
                return pronta;
            }
        }
        if let Some(pronta) = self.embutida(doc, formato)
            && pronta.codificador.cobre(&copia.texto)
        {
            return pronta;
        }
        if let Some(pronta) = self.mundial(doc, formato)
            && pronta.codificador.cobre(&copia.texto)
        {
            return pronta;
        }
        self.padrao(doc, formato)
    }

    /// Fonte pra campo preenchido: padrão quando cobre (leve);
    /// embutida quando o texto tem caractere fora do WinAnsi.
    pub(crate) fn para_campo(
        &mut self,
        doc: &mut Document,
        formato: &Formatacao,
        texto: &str,
    ) -> FontePronta {
        if formato.nome_fonte.is_none()
            && Codificador::WinAnsi.cobre(texto)
            && !crate::texto_mundial::precisa_shaping(texto)
        {
            return self.padrao(doc, formato);
        }
        if !crate::texto_mundial::precisa_shaping(texto)
            && let Some(pronta) = self.embutida(doc, formato)
            && pronta.codificador.cobre(texto)
        {
            return pronta;
        }
        if let Some(pronta) = self.mundial(doc, formato)
            && pronta.codificador.cobre(texto)
        {
            return pronta;
        }
        if let Some(pronta) = self.embutida(doc, formato)
            && pronta.codificador.cobre(texto)
        {
            return pronta;
        }
        self.padrao(doc, formato)
    }
}
