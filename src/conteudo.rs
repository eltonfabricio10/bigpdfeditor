//! Leitura do fluxo de conteúdo da página em grupos com posição.
//!
//! É a base pra corrigir os limites antigos: com cada pedaço do
//! desenho (texto, linha, tabela, imagem) localizado, dá pra
//! deslocar o conteúdo abaixo de um parágrafo editado — inclusive
//! o vetorial —, mover imagem pelo objeto original e detectar
//! linhas/caixinhas desenhadas.
//!
//! Coordenadas sempre com origem no canto superior esquerdo,
//! igual ao resto do app. Parse uma vez por página mexida.

use crate::imagem_inline::{self, ImagemInline};
use crate::modelo::{Cor, ImagemOriginal, Retangulo};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    Texto,
    Caminho,
    Imagem,
    Formulario,
    Recorte,
    Outro,
}

/// Segmento de caminho já em coordenadas da página (topo-esquerda).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segmento {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

/// Um pedaço do desenho: operações que pintam juntas + onde estão.
#[derive(Clone, Debug)]
pub struct Grupo {
    pub ops: Vec<Operation>,
    pub area: Option<Retangulo>,
    pub tipo: Tipo,
    /// Nome do recurso de fonte (texto) ou do XObject (imagem/form).
    pub recurso: Option<String>,
    pub tamanho_fonte: f64,
    /// Cor de preenchimento do texto (rg/g/k/sc), pra herdar
    /// fiel ao clicar pra editar. `None` = padrão do PDF (preto).
    pub cor: Option<Cor>,
    pub segmentos: Vec<Segmento>,
    /// Pra deslocar caminho/recorte reescrevendo coordenadas:
    /// quanto somar nos operandos por ponto de deslocamento na
    /// página (inversa da parte linear da CTM). (dx, dy) em
    /// coordenadas do PDF (y pra cima).
    pub passo_usuario: (f64, f64),
    pub ordem: usize,
    /// Imagem inline (`BI…ID…EI`) extraída do fluxo: o grupo invoca
    /// o nome gerado (`BPEINLINE{n}`) e quem salva materializa o
    /// XObject com os mesmos bytes/filtro. `None` no resto.
    pub inline: Option<ImagemInline>,
}

impl Grupo {
    /// Operações do grupo deslocadas `dy` pontos pra baixo
    /// (dy negativo = pra cima), sem mudar o desenho em si.
    pub fn ops_deslocadas(&self, dy: f64) -> Vec<Operation> {
        if dy.abs() < 0.01 {
            return self.ops.clone();
        }
        match self.tipo {
            // Caminho e recorte: reescreve as coordenadas. Envolver
            // recorte em q/Q apagaria o recorte; reescrever mantém.
            Tipo::Caminho | Tipo::Recorte => {
                let (ux, uy) = self.passo_usuario;
                let (tx, ty) = (ux * -dy, uy * -dy);
                self.ops.iter().map(|op| traduzir_op(op, tx, ty)).collect()
            }
            // Texto, imagem, formulário e resto: envolve em
            // q + translação + Q. O objeto original é reutilizado.
            _ => {
                let mut ops = Vec::with_capacity(self.ops.len() + 3);
                ops.push(Operation::new("q", vec![]));
                ops.push(Operation::new(
                    "cm",
                    vec![
                        real(1.0),
                        real(0.0),
                        real(0.0),
                        real(1.0),
                        real(0.0),
                        real(-dy),
                    ],
                ));
                ops.extend(self.ops.iter().cloned());
                ops.push(Operation::new("Q", vec![]));
                ops
            }
        }
    }
}

fn traduzir_op(op: &Operation, tx: f64, ty: f64) -> Operation {
    let mut operandos = op.operands.clone();
    let somar = |operandos: &mut Vec<Object>, indice: usize, delta: f64| {
        if let Some(o) = operandos.get_mut(indice) {
            *o = real(numero(o) + delta);
        }
    };
    match op.operator.as_str() {
        "m" | "l" => {
            somar(&mut operandos, 0, tx);
            somar(&mut operandos, 1, ty);
        }
        "c" => {
            for i in [0, 2, 4] {
                somar(&mut operandos, i, tx);
            }
            for i in [1, 3, 5] {
                somar(&mut operandos, i, ty);
            }
        }
        "v" | "y" => {
            for i in [0, 2] {
                somar(&mut operandos, i, tx);
            }
            for i in [1, 3] {
                somar(&mut operandos, i, ty);
            }
        }
        "re" => {
            somar(&mut operandos, 0, tx);
            somar(&mut operandos, 1, ty);
        }
        _ => {}
    }
    Operation::new(&op.operator, operandos)
}

pub fn real(v: f64) -> Object {
    Object::Real(v as f32)
}

/// Operando numérico da operação; faltando (PDF malformado), zero
/// em vez de derrubar o app.
fn operando(op: &Operation, indice: usize) -> f64 {
    op.operands.get(indice).map(numero).unwrap_or(0.0)
}

pub fn numero(o: &Object) -> f64 {
    match o {
        Object::Integer(i) => *i as f64,
        Object::Real(r) => *r as f64,
        _ => 0.0,
    }
}

pub fn resolver<'a>(doc: &'a Document, objeto: &'a Object) -> &'a Object {
    match objeto {
        Object::Reference(id) => doc.get_object(*id).unwrap_or(&Object::Null),
        outro => outro,
    }
}

pub fn dicionario(doc: &Document, objeto: &Object) -> Dictionary {
    resolver(doc, objeto).as_dict().cloned().unwrap_or_default()
}

/// Recursos da página, mesclando os herdados dos pais por
/// categoria (o da página manda; o que falta vem do pai). Sem
/// isso, gravar os recursos na página apagava fonte/XObject
/// herdado do original.
pub fn recursos_pagina(doc: &Document, pagina_id: ObjectId) -> Dictionary {
    let mut mesclado = Dictionary::new();
    let mut atual = Some(pagina_id);
    for _ in 0..16 {
        let Some(id) = atual else { break };
        let Ok(dict) = doc.get_object(id).and_then(|o| o.as_dict()) else {
            break;
        };
        if let Ok(recursos) = dict.get(b"Resources") {
            let recursos = dicionario(doc, recursos);
            for (chave, valor) in recursos.iter() {
                if mesclado.get(chave).is_err() {
                    mesclado.set(chave.clone(), valor.clone());
                } else if let (Ok(atual_cat), Ok(nova_cat)) = (
                    mesclado.get(chave).map(|v| dicionario(doc, v)),
                    Ok::<Dictionary, ()>(dicionario(doc, valor)),
                ) {
                    // Categoria (Font/XObject/...): completa com o
                    // que só o pai tem.
                    let mut categoria = atual_cat;
                    for (nome, item) in nova_cat.iter() {
                        if categoria.get(nome).is_err() {
                            categoria.set(nome.clone(), item.clone());
                        }
                    }
                    mesclado.set(chave.clone(), Object::Dictionary(categoria));
                }
            }
        }
        atual = dict.get(b"Parent").and_then(|o| o.as_reference()).ok();
    }
    mesclado
}

pub fn tamanho_pagina(doc: &Document, pagina_id: ObjectId) -> (f64, f64) {
    let padrao = (595.0, 842.0);
    let mut atual = Some(pagina_id);
    for _ in 0..8 {
        let Some(id) = atual else { break };
        let Ok(dict) = doc.get_object(id).and_then(|o| o.as_dict()) else {
            break;
        };
        if let Ok(caixa) = dict.get(b"MediaBox") {
            if let Ok(valores) = resolver(doc, caixa).as_array() {
                if valores.len() == 4 {
                    let (x1, y1, x2, y2) = (
                        numero(&valores[0]),
                        numero(&valores[1]),
                        numero(&valores[2]),
                        numero(&valores[3]),
                    );
                    return ((x2 - x1).abs(), (y2 - y1).abs());
                }
            }
        }
        atual = dict.get(b"Parent").and_then(|o| o.as_reference()).ok();
    }
    padrao
}

/// Caixas e rotação da página: o que separa as coordenadas do
/// conteúdo (MediaBox, sem rotação) das da tela (CropBox exibido,
/// com Rotate aplicado — é assim que o Poppler entrega).
#[derive(Clone, Copy, Debug)]
pub struct CaixaPagina {
    pub media: (f64, f64),
    /// CropBox em coordenadas do PDF (x0, y0, x1, y1).
    pub crop: (f64, f64, f64, f64),
    pub rotacao: i64,
}

pub fn caixa_pagina(doc: &Document, pagina_id: ObjectId) -> CaixaPagina {
    let mut media = None;
    let mut crop = None;
    let mut rotacao = 0i64;
    let mut atual = Some(pagina_id);
    for _ in 0..8 {
        let Some(id) = atual else { break };
        let Ok(dict) = doc.get_object(id).and_then(|o| o.as_dict()) else {
            break;
        };
        let ler_caixa = |nome: &[u8]| -> Option<(f64, f64, f64, f64)> {
            let valores = resolver(doc, dict.get(nome).ok()?).as_array().ok()?;
            if valores.len() != 4 {
                return None;
            }
            Some((
                numero(&valores[0]),
                numero(&valores[1]),
                numero(&valores[2]),
                numero(&valores[3]),
            ))
        };
        if media.is_none() {
            media = ler_caixa(b"MediaBox");
        }
        if crop.is_none() {
            crop = ler_caixa(b"CropBox");
        }
        if rotacao == 0 {
            if let Ok(r) = dict.get(b"Rotate") {
                rotacao = numero(resolver(doc, r)) as i64;
            }
        }
        atual = dict.get(b"Parent").and_then(|o| o.as_reference()).ok();
    }
    let media_caixa = media.unwrap_or((0.0, 0.0, 595.0, 842.0));
    CaixaPagina {
        media: (
            (media_caixa.2 - media_caixa.0).abs(),
            (media_caixa.3 - media_caixa.1).abs(),
        ),
        crop: crop.unwrap_or(media_caixa),
        rotacao: ((rotacao % 360) + 360) % 360,
    }
}

impl CaixaPagina {
    fn crop_tamanho(&self) -> (f64, f64) {
        (
            (self.crop.2 - self.crop.0).abs(),
            (self.crop.3 - self.crop.1).abs(),
        )
    }
    /// Área da tela (o que o usuário vê/clica) pras coordenadas do
    /// conteúdo, onde o desenho da cópia acontece.
    pub fn para_conteudo(&self, area: Retangulo) -> Retangulo {
        let (wc, hc) = self.crop_tamanho();
        let (x, y, w, h) = (area.x, area.y, area.largura, area.altura);
        let (xu, yu, wu, hu) = match self.rotacao {
            90 => (y, hc - x - w, h, w),
            180 => (wc - x - w, hc - y - h, w, h),
            270 => (wc - y - h, x, h, w),
            _ => (x, y, w, h),
        };
        Retangulo::new(xu + self.crop.0, yu + (self.media.1 - self.crop.3), wu, hu)
    }
    /// Área do conteúdo pras coordenadas da tela.
    pub fn para_tela(&self, area: Retangulo) -> Retangulo {
        let (wc, hc) = self.crop_tamanho();
        let xu = area.x - self.crop.0;
        let yu = area.y - (self.media.1 - self.crop.3);
        let (w, h) = (area.largura, area.altura);
        let (x, y, wt, ht) = match self.rotacao {
            90 => (hc - yu - h, xu, h, w),
            180 => (wc - xu - w, hc - yu - h, w, h),
            270 => (yu, wc - xu - w, h, w),
            _ => (xu, yu, w, h),
        };
        Retangulo::new(x, y, wt, ht)
    }
}

// Matriz [a b c d e f] do PDF: x' = a·x + c·y + e, y' = b·x + d·y + f.
type Matriz = [f64; 6];
const IDENTIDADE: Matriz = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn aplicar(m: &Matriz, x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// `externa ∘ interna`: aplica a interna primeiro, depois a externa.
fn compor(externa: &Matriz, interna: &Matriz) -> Matriz {
    [
        externa[0] * interna[0] + externa[2] * interna[1],
        externa[1] * interna[0] + externa[3] * interna[1],
        externa[0] * interna[2] + externa[2] * interna[3],
        externa[1] * interna[2] + externa[3] * interna[3],
        externa[0] * interna[4] + externa[2] * interna[5] + externa[4],
        externa[1] * interna[4] + externa[3] * interna[5] + externa[5],
    ]
}

fn matriz_de(op: &Operation) -> Matriz {
    let mut m = IDENTIDADE;
    for (i, o) in op.operands.iter().take(6).enumerate() {
        m[i] = numero(o);
    }
    m
}

/// Passo nos operandos pra deslocar 1 ponto pra cima na página
/// (y do PDF), dada a CTM vigente nos pontos do caminho.
fn passo_usuario(ctm: &Matriz) -> (f64, f64) {
    let det = ctm[0] * ctm[3] - ctm[1] * ctm[2];
    if det.abs() < 1e-9 {
        return (0.0, 1.0);
    }
    // Inversa da parte linear aplicada ao vetor (0, 1).
    (-ctm[2] / det, ctm[0] / det)
}

struct Caixa {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
    vazia: bool,
}

impl Caixa {
    fn new() -> Self {
        Self {
            min_x: f64::MAX,
            min_y: f64::MAX,
            max_x: f64::MIN,
            max_y: f64::MIN,
            vazia: true,
        }
    }
    fn ponto(&mut self, x: f64, y_topo: f64) {
        self.min_x = self.min_x.min(x);
        self.max_x = self.max_x.max(x);
        self.min_y = self.min_y.min(y_topo);
        self.max_y = self.max_y.max(y_topo);
        self.vazia = false;
    }
    fn area(&self) -> Option<Retangulo> {
        if self.vazia {
            None
        } else {
            Some(Retangulo::new(
                self.min_x,
                self.min_y,
                (self.max_x - self.min_x).max(0.0),
                (self.max_y - self.min_y).max(0.0),
            ))
        }
    }
}

const PINTURAS: [&str; 11] = ["S", "s", "f", "F", "f*", "B", "B*", "b", "b*", "n", "sh"];
const CORES: [&str; 14] = [
    "rg", "RG", "g", "G", "k", "K", "cs", "CS", "sc", "SC", "scn", "SCN", "gs", "ri",
];

/// Grupos de desenho da página, na ordem do fluxo. Vazio quando
/// não dá pra ler (detecção trata como "nada detectado").
pub fn grupos_da_pagina(doc: &Document, pagina_id: ObjectId) -> Vec<Grupo> {
    grupos_da_pagina_resultado(doc, pagina_id).unwrap_or_default()
}

/// Igual, mas com erro: quem vai RECONSTRUIR a página precisa
/// saber que o fluxo não parseou, senão apaga a página calado.
pub fn grupos_da_pagina_resultado(
    doc: &Document,
    pagina_id: ObjectId,
) -> Result<Vec<Grupo>, String> {
    let (_, altura) = tamanho_pagina(doc, pagina_id);
    let recursos = recursos_pagina(doc, pagina_id);
    let xobjects = recursos
        .get(b"XObject")
        .map(|x| dicionario(doc, x))
        .unwrap_or_default();
    // /Contents presente mas não é fluxo (nem lista de fluxos):
    // ilegível, não página em branco.
    if let Ok(pagina) = doc.get_object(pagina_id).and_then(|o| o.as_dict()) {
        if let Ok(contents) = pagina.get(b"Contents") {
            let eh_fluxo = |o: &Object| matches!(resolver(doc, o), Object::Stream(_));
            let valido = match contents {
                Object::Null => true,
                Object::Array(itens) => itens.iter().all(eh_fluxo),
                outro => eh_fluxo(outro),
            };
            if !valido {
                return Err("conteúdo da página ilegível".to_string());
            }
        }
    }
    let bytes = doc.get_page_content(pagina_id).map_err(|e| e.to_string())?;
    // Imagem inline sai do fluxo antes do parse (o lopdf tropeça
    // nos bytes dela) e vira invocação de XObject gerado.
    let ocupados: std::collections::HashSet<String> = xobjects
        .iter()
        .map(|(nome, _)| String::from_utf8_lossy(nome).to_string())
        .collect();
    let extracao = imagem_inline::extrair(&bytes, &ocupados).map_err(|e| e.to_string())?;
    let conteudo = Content::decode(&extracao.conteudo).map_err(|e| e.to_string())?;
    Ok(agrupar(
        &conteudo.operations,
        altura,
        doc,
        &xobjects,
        &extracao.imagens,
    ))
}

/// Imagens que já estão na página, pelo objeto original.
pub fn imagens_da_pagina(
    doc: &Document,
    pagina_id: ObjectId,
    pagina: usize,
) -> Vec<ImagemOriginal> {
    let caixa = caixa_pagina(doc, pagina_id);
    grupos_da_pagina(doc, pagina_id)
        .into_iter()
        .filter(|g| g.tipo == Tipo::Imagem)
        .filter_map(|g| {
            Some(ImagemOriginal {
                pagina,
                area: caixa.para_tela(g.area?),
                recurso: g.recurso?,
                ocorrencia: g.ordem,
            })
        })
        .collect()
}

fn agrupar(
    operacoes: &[Operation],
    altura: f64,
    doc: &Document,
    xobjects: &Dictionary,
    inline: &[(String, ImagemInline)],
) -> Vec<Grupo> {
    let mut grupos: Vec<Grupo> = Vec::new();
    let mut ctm = IDENTIDADE;
    let mut pilha: Vec<Matriz> = Vec::new();
    let mut cores: Vec<Operation> = Vec::new();
    // Pedaço em construção (estado + caminho até pintar).
    let mut atual: Vec<Operation> = Vec::new();
    let mut caixa = Caixa::new();
    let mut segmentos: Vec<Segmento> = Vec::new();
    let mut ultimo_ponto: Option<(f64, f64)> = None;
    let mut inicio_sub: Option<(f64, f64)> = None;
    let mut passo = (0.0, 1.0);
    let mut recorte = false;
    let mut ordem_imagem = 0usize;

    let fechar = |grupos: &mut Vec<Grupo>,
                  atual: &mut Vec<Operation>,
                  caixa: &mut Caixa,
                  segmentos: &mut Vec<Segmento>,
                  tipo: Tipo,
                  recurso: Option<String>,
                  passo: (f64, f64),
                  inline: Option<ImagemInline>| {
        if atual.is_empty() {
            return;
        }
        let ordem = grupos.len();
        grupos.push(Grupo {
            ops: std::mem::take(atual),
            area: caixa.area(),
            tipo,
            recurso,
            tamanho_fonte: 0.0,
            cor: None,
            segmentos: std::mem::take(segmentos),
            passo_usuario: passo,
            ordem,
            inline,
        });
        *caixa = Caixa::new();
    };

    let mut i = 0;
    while i < operacoes.len() {
        let op = &operacoes[i];
        let nome = op.operator.as_str();
        match nome {
            "q" => {
                pilha.push(ctm);
                atual.push(op.clone());
            }
            "Q" => {
                ctm = pilha.pop().unwrap_or(IDENTIDADE);
                if atual.iter().any(|o| o.operator == "q") {
                    atual.push(op.clone());
                } else {
                    // Q que fecha um q de antes do pedaço: grupo
                    // próprio, sem área (não se desloca sozinho).
                    fechar(
                        &mut grupos,
                        &mut atual,
                        &mut caixa,
                        &mut segmentos,
                        Tipo::Outro,
                        None,
                        passo,
                        None,
                    );
                    atual.push(op.clone());
                    fechar(
                        &mut grupos,
                        &mut atual,
                        &mut caixa,
                        &mut segmentos,
                        Tipo::Outro,
                        None,
                        passo,
                        None,
                    );
                }
            }
            "cm" => {
                ctm = compor(&ctm, &matriz_de(op));
                atual.push(op.clone());
            }
            _ if CORES.contains(&nome) => {
                cores.retain(|o| o.operator != nome);
                cores.push(op.clone());
                atual.push(op.clone());
            }
            "m" | "l" => {
                let (x, y) = aplicar(&ctm, operando(op, 0), operando(op, 1));
                let p = (x, altura - y);
                caixa.ponto(p.0, p.1);
                if nome == "m" {
                    inicio_sub = Some(p);
                } else if let Some(a) = ultimo_ponto {
                    segmentos.push(Segmento {
                        x1: a.0,
                        y1: a.1,
                        x2: p.0,
                        y2: p.1,
                    });
                }
                ultimo_ponto = Some(p);
                passo = passo_usuario(&ctm);
                atual.push(op.clone());
            }
            "c" | "v" | "y" => {
                let pares = if nome == "c" { 3 } else { 2 };
                let mut p = ultimo_ponto.unwrap_or((0.0, 0.0));
                for k in 0..pares {
                    let (x, y) = aplicar(&ctm, operando(op, k * 2), operando(op, k * 2 + 1));
                    p = (x, altura - y);
                    caixa.ponto(p.0, p.1);
                }
                if let Some(a) = ultimo_ponto {
                    segmentos.push(Segmento {
                        x1: a.0,
                        y1: a.1,
                        x2: p.0,
                        y2: p.1,
                    });
                }
                ultimo_ponto = Some(p);
                passo = passo_usuario(&ctm);
                atual.push(op.clone());
            }
            "re" => {
                let (x, y, w, h) = (
                    operando(op, 0),
                    operando(op, 1),
                    operando(op, 2),
                    operando(op, 3),
                );
                let cantos = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
                let mut pontos = [(0.0, 0.0); 4];
                for (j, (cx, cy)) in cantos.iter().enumerate() {
                    let (px, py) = aplicar(&ctm, *cx, *cy);
                    pontos[j] = (px, altura - py);
                    caixa.ponto(pontos[j].0, pontos[j].1);
                }
                for j in 0..4 {
                    let a = pontos[j];
                    let b = pontos[(j + 1) % 4];
                    segmentos.push(Segmento {
                        x1: a.0,
                        y1: a.1,
                        x2: b.0,
                        y2: b.1,
                    });
                }
                ultimo_ponto = Some(pontos[0]);
                inicio_sub = Some(pontos[0]);
                passo = passo_usuario(&ctm);
                atual.push(op.clone());
            }
            "h" => {
                if let (Some(a), Some(b)) = (ultimo_ponto, inicio_sub) {
                    segmentos.push(Segmento {
                        x1: a.0,
                        y1: a.1,
                        x2: b.0,
                        y2: b.1,
                    });
                    ultimo_ponto = Some(b);
                }
                atual.push(op.clone());
            }
            "W" | "W*" => {
                recorte = true;
                atual.push(op.clone());
            }
            "BT" => {
                // Estado acumulado antes do texto (cores etc.) vai
                // junto no primeiro grupo de texto.
                let prefixo = std::mem::take(&mut atual);
                let (novos, consumidos) =
                    grupos_de_texto(&operacoes[i..], &ctm, altura, &cores, prefixo, grupos.len());
                grupos.extend(novos);
                i += consumidos;
                caixa = Caixa::new();
                segmentos.clear();
                ultimo_ponto = None;
                continue;
            }
            "Do" => {
                let recurso = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .map(|n| String::from_utf8_lossy(n).to_string());
                let imagem_inline = recurso.as_ref().and_then(|nome_rec| {
                    inline
                        .iter()
                        .find(|(nome, _)| nome == nome_rec)
                        .map(|(_, imagem)| imagem.clone())
                });
                let (tipo, area) = match (&recurso, &imagem_inline) {
                    (Some(_), Some(_)) => {
                        // Imagem inline: ocupa o quadrado unitário
                        // sob a CTM, igual a XObject de imagem.
                        let mut caixa_img = Caixa::new();
                        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                            let (px, py) = aplicar(&ctm, x, y);
                            caixa_img.ponto(px, altura - py);
                        }
                        (Tipo::Imagem, caixa_img.area())
                    }
                    (Some(nome_rec), None) => tipo_xobject(doc, xobjects, nome_rec, &ctm, altura),
                    _ => (Tipo::Outro, None),
                };
                if let Some(a) = area {
                    caixa.ponto(a.x, a.y);
                    caixa.ponto(a.direita(), a.baixo());
                }
                atual.push(op.clone());
                // Consome Qs que fecham qs abertos neste pedaço.
                i += consumir_fechamentos(operacoes, i, &mut atual, &mut pilha, &mut ctm);
                let ordem = if tipo == Tipo::Imagem {
                    let o = ordem_imagem;
                    ordem_imagem += 1;
                    o
                } else {
                    grupos.len()
                };
                fechar(
                    &mut grupos,
                    &mut atual,
                    &mut caixa,
                    &mut segmentos,
                    tipo,
                    recurso,
                    passo,
                    imagem_inline,
                );
                if tipo == Tipo::Imagem {
                    if let Some(g) = grupos.last_mut() {
                        g.ordem = ordem;
                    }
                }
                ultimo_ponto = None;
            }
            _ if PINTURAS.contains(&nome) => {
                atual.push(op.clone());
                i += consumir_fechamentos(operacoes, i, &mut atual, &mut pilha, &mut ctm);
                let tipo = if recorte && nome == "n" {
                    Tipo::Recorte
                } else if caixa.vazia {
                    Tipo::Outro
                } else {
                    Tipo::Caminho
                };
                recorte = false;
                fechar(
                    &mut grupos,
                    &mut atual,
                    &mut caixa,
                    &mut segmentos,
                    tipo,
                    None,
                    passo,
                    None,
                );
                ultimo_ponto = None;
                inicio_sub = None;
            }
            _ => {
                atual.push(op.clone());
            }
        }
        i += 1;
    }
    fechar(
        &mut grupos,
        &mut atual,
        &mut caixa,
        &mut segmentos,
        Tipo::Outro,
        None,
        passo,
        None,
    );
    grupos
}

/// Depois de pintar, Qs seguintes que fecham q aberto no pedaço
/// fazem parte dele. Devolve quantos Q extras consumiu.
fn consumir_fechamentos(
    operacoes: &[Operation],
    i: usize,
    atual: &mut Vec<Operation>,
    pilha: &mut Vec<Matriz>,
    ctm: &mut Matriz,
) -> usize {
    let abertos = atual.iter().filter(|o| o.operator == "q").count()
        - atual.iter().filter(|o| o.operator == "Q").count();
    let mut consumidos = 0;
    while consumidos < abertos {
        match operacoes.get(i + 1 + consumidos) {
            Some(proxima) if proxima.operator == "Q" => {
                *ctm = pilha.pop().unwrap_or(IDENTIDADE);
                atual.push(proxima.clone());
                consumidos += 1;
            }
            _ => break,
        }
    }
    consumidos
}

fn tipo_xobject(
    doc: &Document,
    xobjects: &Dictionary,
    nome: &str,
    ctm: &Matriz,
    altura: f64,
) -> (Tipo, Option<Retangulo>) {
    let Ok(objeto) = xobjects.get(nome.as_bytes()) else {
        return (Tipo::Outro, None);
    };
    let resolvido = resolver(doc, objeto);
    let Ok(fluxo) = resolvido.as_stream() else {
        return (Tipo::Outro, None);
    };
    let subtipo = fluxo
        .dict
        .get(b"Subtype")
        .and_then(|o| o.as_name())
        .map(|n| String::from_utf8_lossy(n).to_string())
        .unwrap_or_default();
    match subtipo.as_str() {
        "Image" => {
            let mut caixa = Caixa::new();
            for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                let (px, py) = aplicar(ctm, x, y);
                caixa.ponto(px, altura - py);
            }
            (Tipo::Imagem, caixa.area())
        }
        "Form" => {
            let mut caixa = Caixa::new();
            // /Matrix do formulário entra antes da CTM.
            let matriz_form: Matriz = fluxo
                .dict
                .get(b"Matrix")
                .ok()
                .and_then(|m| resolver(doc, m).as_array().ok().cloned())
                .filter(|v| v.len() == 6)
                .map(|v| {
                    [
                        numero(&v[0]),
                        numero(&v[1]),
                        numero(&v[2]),
                        numero(&v[3]),
                        numero(&v[4]),
                        numero(&v[5]),
                    ]
                })
                .unwrap_or(IDENTIDADE);
            if let Ok(bbox) = fluxo.dict.get(b"BBox") {
                if let Ok(v) = resolver(doc, bbox).as_array() {
                    if v.len() == 4 {
                        let (x1, y1, x2, y2) =
                            (numero(&v[0]), numero(&v[1]), numero(&v[2]), numero(&v[3]));
                        for (x, y) in [(x1, y1), (x2, y1), (x2, y2), (x1, y2)] {
                            let (fx, fy) = aplicar(&matriz_form, x, y);
                            let (px, py) = aplicar(ctm, fx, fy);
                            caixa.ponto(px, altura - py);
                        }
                    }
                }
            }
            (Tipo::Formulario, caixa.area())
        }
        _ => (Tipo::Outro, None),
    }
}

/// Cor de preenchimento vigente no estado (última que vale):
/// rg = RGB, g = cinza, k = CMYK, sc/scn por nº de operandos.
/// Sem nenhuma, o PDF pinta de preto — devolve preto explícito
/// pra herança não cair num padrão do programa.
fn cor_do_estado(estado: &[Operation]) -> Option<Cor> {
    for op in estado.iter().rev() {
        let v: Vec<f64> = op.operands.iter().map(numero).collect();
        let cor = match (op.operator.as_str(), v.len()) {
            ("rg", 3) => Some(Cor {
                r: v[0],
                g: v[1],
                b: v[2],
            }),
            ("g", 1) => Some(Cor {
                r: v[0],
                g: v[0],
                b: v[0],
            }),
            ("k", 4) => Some(Cor {
                r: (1.0 - v[0]) * (1.0 - v[3]),
                g: (1.0 - v[1]) * (1.0 - v[3]),
                b: (1.0 - v[2]) * (1.0 - v[3]),
            }),
            ("sc" | "scn", 3) => Some(Cor {
                r: v[0],
                g: v[1],
                b: v[2],
            }),
            ("sc" | "scn", 1) => Some(Cor {
                r: v[0],
                g: v[0],
                b: v[0],
            }),
            ("sc" | "scn", 4) => Some(Cor {
                r: (1.0 - v[0]) * (1.0 - v[3]),
                g: (1.0 - v[1]) * (1.0 - v[3]),
                b: (1.0 - v[2]) * (1.0 - v[3]),
            }),
            _ => None,
        };
        if cor.is_some() {
            return cor;
        }
    }
    Some(Cor::PRETO)
}

/// BT..ET vira um grupo por trecho mostrado (Tj/TJ/'/"), cada um
/// reconstruído com o estado vigente e posição absoluta, pra poder
/// remover/deslocar linha a linha. Devolve grupos e ops consumidas.
fn grupos_de_texto(
    operacoes: &[Operation],
    ctm: &Matriz,
    altura: f64,
    cores: &[Operation],
    mut prefixo: Vec<Operation>,
    ordem_base: usize,
) -> (Vec<Grupo>, usize) {
    let mut grupos = Vec::new();
    let mut estado: Vec<Operation> = cores.to_vec();
    let mut fonte: Option<String> = None;
    let mut tamanho = 12.0f64;
    let mut matriz_texto = IDENTIDADE;
    let mut matriz_linha = IDENTIDADE;
    let mut entrelinha = 0.0f64;
    let mut escala_horizontal = 100.0f64;
    let mut espacamento_char = 0.0f64;
    let mut consumidos = 0usize;

    for op in operacoes {
        consumidos += 1;
        match op.operator.as_str() {
            "BT" => {
                matriz_texto = IDENTIDADE;
                matriz_linha = IDENTIDADE;
            }
            "ET" => break,
            "Tf" => {
                fonte = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .map(|n| String::from_utf8_lossy(n).to_string());
                tamanho = op.operands.get(1).map(numero).unwrap_or(12.0);
                estado.retain(|o| o.operator != "Tf");
                estado.push(op.clone());
            }
            "Tm" => {
                matriz_texto = matriz_de(op);
                matriz_linha = matriz_texto;
            }
            "Td" | "TD" => {
                let (tx, ty) = (operando(op, 0), operando(op, 1));
                if op.operator == "TD" {
                    entrelinha = -ty;
                }
                let translacao = [1.0, 0.0, 0.0, 1.0, tx, ty];
                matriz_linha = compor(&matriz_linha, &translacao);
                matriz_texto = matriz_linha;
            }
            "T*" => {
                let translacao = [1.0, 0.0, 0.0, 1.0, 0.0, -entrelinha];
                matriz_linha = compor(&matriz_linha, &translacao);
                matriz_texto = matriz_linha;
            }
            "TL" => entrelinha = operando(op, 0),
            "Tz" => {
                escala_horizontal = operando(op, 0);
                estado.retain(|o| o.operator != "Tz");
                estado.push(op.clone());
            }
            "Tc" => {
                espacamento_char = operando(op, 0);
                estado.retain(|o| o.operator != "Tc");
                estado.push(op.clone());
            }
            _ if CORES.contains(&op.operator.as_str())
                || ["Tw", "Tr", "Ts"].contains(&op.operator.as_str()) =>
            {
                estado.retain(|o| o.operator != op.operator);
                estado.push(op.clone());
            }
            "Tj" | "TJ" | "'" | "\"" => {
                if op.operator == "'" || op.operator == "\"" {
                    let translacao = [1.0, 0.0, 0.0, 1.0, 0.0, -entrelinha];
                    matriz_linha = compor(&matriz_linha, &translacao);
                    matriz_texto = matriz_linha;
                }
                let (largura, caracteres) = largura_mostrada(op, tamanho);
                let largura =
                    largura * escala_horizontal / 100.0 + espacamento_char * caracteres as f64;
                // Posição na página: CTM ∘ matriz de texto.
                let total = compor(ctm, &matriz_texto);
                let (x, y_pdf) = aplicar(&total, 0.0, 0.0);
                let escala_y = (total[1].powi(2) + total[3].powi(2)).sqrt().max(0.01);
                let tamanho_pagina = tamanho * escala_y;
                let y_topo = altura - y_pdf - tamanho_pagina * 0.85;
                let area = Retangulo::new(x, y_topo, largura.max(1.0), tamanho_pagina * 1.15);

                let mut ops = std::mem::take(&mut prefixo);
                ops.push(Operation::new("BT", vec![]));
                ops.extend(estado.iter().cloned());
                ops.push(Operation::new(
                    "Tm",
                    matriz_texto.iter().map(|v| real(*v)).collect(),
                ));
                // ' e " viram Tj (a quebra já está na matriz).
                let mostrar = if op.operator == "TJ" {
                    op.clone()
                } else {
                    let texto = op.operands.last().cloned().unwrap_or(Object::Null);
                    Operation::new("Tj", vec![texto])
                };
                ops.push(mostrar);
                ops.push(Operation::new("ET", vec![]));
                grupos.push(Grupo {
                    ops,
                    area: Some(area),
                    tipo: Tipo::Texto,
                    recurso: fonte.clone(),
                    tamanho_fonte: tamanho_pagina,
                    cor: cor_do_estado(&estado),
                    segmentos: Vec::new(),
                    passo_usuario: (0.0, 1.0),
                    ordem: ordem_base + grupos.len(),
                    inline: None,
                });
                // Avança a matriz de texto pela largura mostrada.
                let avanco = [1.0, 0.0, 0.0, 1.0, largura, 0.0];
                matriz_texto = compor(&matriz_texto, &avanco);
            }
            _ => {}
        }
    }
    (grupos, consumidos)
}

/// Largura aproximada do trecho mostrado (só pra bbox).
fn largura_mostrada(op: &Operation, tamanho: f64) -> (f64, usize) {
    let bytes_de = |o: &Object| -> usize {
        match o {
            Object::String(bytes, _) => bytes.len(),
            _ => 0,
        }
    };
    match op.operator.as_str() {
        "TJ" => {
            let mut largura = 0.0;
            let mut caracteres = 0;
            if let Some(Object::Array(itens)) = op.operands.first() {
                for item in itens {
                    match item {
                        Object::String(..) => {
                            let n = bytes_de(item);
                            caracteres += n;
                            largura += n as f64 * 0.5 * tamanho;
                        }
                        outro => largura -= numero(outro) / 1000.0 * tamanho,
                    }
                }
            }
            (largura, caracteres)
        }
        _ => {
            let n = op.operands.last().map(bytes_de).unwrap_or(0);
            // Fonte CID usa 2 bytes por glifo; aproximação basta.
            (n as f64 * 0.5 * tamanho, n)
        }
    }
}
