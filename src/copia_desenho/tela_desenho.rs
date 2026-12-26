//! Parte de `copia_desenho.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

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
        let (dx, espacamento) = crate::reflow::posicao_linha(
            formato.alinhamento,
            largura,
            largura_texto,
            linha.matches(' ').count(),
            ultima,
        );
        // Elevação do trecho (sobrescrito) sobe a base.
        let tamanho_base = if desenho.tamanho_base > 0.0 {
            desenho.tamanho_base
        } else {
            formato.tamanho
        };
        let base = self.y_pdf(crate::reflow::base_linha(y_topo, tamanho_base) - desenho.elevacao);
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
        // Equivalente mais leve que o peso original: contorno
        // na mesma cor (Tr 2) devolve o peso visual sem trocar
        // a largura do avanço.
        if fonte.engrossar > 0.0 {
            self.op(
                "RG",
                vec![
                    real(formato.cor.r),
                    real(formato.cor.g),
                    real(formato.cor.b),
                ],
            );
            self.op("Tr", vec![Object::Integer(2)]);
            self.op("w", vec![real(fonte.engrossar * formato.tamanho)]);
        }
        // Espaçamento/escala herdados do original voltam como
        // Tc/Tw/Tz: sem eles a cópia do título com tracking
        // ou condensado saía com outra largura que a folha.
        let escala = formato.escala_horizontal.clamp(0.1, 4.0);
        if (escala - 1.0).abs() > 0.005 {
            self.op("Tz", vec![real(escala * 100.0)]);
        }
        let tw = espacamento + formato.espacamento_palavras / escala;
        // Sem op Tw/Tc: ajuste TJ depois de cada espaço e
        // kern TJ entre letras da palavra (abaixo) entregam
        // o espaçamento em qualquer fonte. Tw somava de novo
        // no espaço ASCII de fonte simples (espaço herdado
        // dos Poemas contava duas vezes, +37pt) e Tc aperta
        // também depois do espaço e no fim da palavra, onde
        // o kern original não mora (linha relia ~7pt mais
        // estreita que a tinta).
        self.op("Td", vec![real(x + dx.max(0.0)), real(base)]);
        // Tracking grande vira ajuste TJ > 150 e a herança
        // relê como espaço entre palavras: esse vai de Tc
        // mesmo (era Tc no original).
        let kern_bruto = formato.espacamento_letras / escala;
        let ajuste_kern_bruto = -kern_bruto * 1000.0 / formato.tamanho.max(1.0);
        let kern = if ajuste_kern_bruto.abs() > 120.0 {
            self.op("Tc", vec![real(kern_bruto)]);
            0.0
        } else {
            kern_bruto
        };
        if (tw.abs() > 0.01 && linha.contains(' ')) || kern.abs() > 0.01 {
            // Tw só vale pro espaço ASCII de fonte simples;
            // em subset CID o espaço tem outro código e o
            // justificado saía sem distribuição. TJ com
            // ajuste depois de cada espaço vale pra todas.
            let ajuste = -tw * 1000.0 / formato.tamanho.max(1.0);
            let ajuste_kern = -kern * 1000.0 / formato.tamanho.max(1.0);
            let mut pedacos: Vec<Object> = Vec::new();
            for (i, parte) in linha.split_inclusive(' ').enumerate() {
                if i > 0 {
                    pedacos.push(real(ajuste));
                }
                if kern.abs() > 0.01 {
                    // Kern só entre letras da palavra: nunca
                    // encostado no espaço nem no fim da linha.
                    let mut anterior: Option<char> = None;
                    for c in parte.chars() {
                        if anterior.is_some_and(|a| a != ' ') && c != ' ' {
                            pedacos.push(real(ajuste_kern));
                        }
                        pedacos.push(Object::String(
                            fonte.codificador.codificar(&c.to_string()),
                            StringFormat::Hexadecimal,
                        ));
                        anterior = Some(c);
                    }
                } else {
                    pedacos.push(Object::String(
                        fonte.codificador.codificar(parte),
                        StringFormat::Hexadecimal,
                    ));
                }
            }
            self.op("TJ", vec![Object::Array(pedacos)]);
        } else {
            self.op(
                "Tj",
                vec![Object::String(
                    fonte.codificador.codificar(linha),
                    StringFormat::Hexadecimal,
                )],
            );
        }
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
    pub(super) fn texto_mundial(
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
        // Escala/espaçamento herdados também no caminho
        // mundial (Tw fica no ajuste TJ do justificado).
        let escala = formato.escala_horizontal.clamp(0.1, 4.0);
        if (escala - 1.0).abs() > 0.005 {
            self.op("Tz", vec![real(escala * 100.0)]);
        }
        if formato.espacamento_letras.abs() > 0.01 {
            self.op("Tc", vec![real(formato.espacamento_letras / escala)]);
        }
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
