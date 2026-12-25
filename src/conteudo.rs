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

use crate::imagem_inline::ImagemInline;
use crate::modelo::{Cor, Retangulo};
use lopdf::content::Operation;
use lopdf::{Dictionary, Document, Object, ObjectId};

mod grupos;
pub use grupos::*;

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
    /// `Tc`/`Tw`/`Tz`/`Ts` do trecho, já em pontos na página
    /// (escala da matriz aplicada): herdar pro editor/cópia
    /// sem achatar espaçamento, condensação e sobrescrito.
    pub espacamento_letras: f64,
    pub espacamento_palavras: f64,
    pub escala_horizontal: f64,
    pub elevacao: f64,
    /// Cor de preenchimento do texto (rg/g/k/sc), pra herdar
    /// fiel ao clicar pra editar. `None` = padrão do PDF (preto).
    pub cor: Option<Cor>,
    pub segmentos: Vec<Segmento>,
    /// Pra deslocar caminho/recorte reescrevendo coordenadas:
    /// quanto somar nos operandos por ponto de deslocamento na
    /// página (inversa da parte linear da CTM). (dx, dy) em
    /// coordenadas do PDF (y pra cima).
    pub passo_usuario: (f64, f64),
    /// CTM vigente antes das ops do grupo: pra transformar o
    /// grupo em coordenadas da página (mover imagem original
    /// sob flip/escala do Skia saía de cabeça pra baixo).
    pub ctm: Matriz,
    pub ordem: usize,
    /// Ordem de desenho na página (maior = pintado depois,
    /// por cima): pauta/fundo desenhado antes do texto não
    /// rouba o clique do texto; foto depois do texto manda.
    /// `ordem` de imagem é contador só de imagens, não serve.
    pub ordem_desenho: usize,
    /// Imagem inline (`BI…ID…EI`) extraída do fluxo: o grupo invoca
    /// o nome gerado (`BPEINLINE{n}`) e quem salva materializa o
    /// XObject com os mesmos bytes/filtro. `None` no resto.
    pub inline: Option<ImagemInline>,
    /// Texto invisível (`Tr 3`, ou `Tr 7` só recorte): camada
    /// OCR/oculta. Não é texto editável da folha e, ao editar
    /// por cima, não pode sobrar extraível sob a cobertura.
    pub invisivel: bool,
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
                // Translação no espaço do grupo: sob CTM com
                // flip/escala (Skia), `0 -dy` deslocava pra
                // cima e na escala errada. O passo é a inversa
                // da CTM vigente no grupo.
                let (ux, uy) = self.passo_usuario;
                let mut ops = Vec::with_capacity(self.ops.len() + 3);
                ops.push(Operation::new("q", vec![]));
                ops.push(Operation::new(
                    "cm",
                    vec![
                        real(1.0),
                        real(0.0),
                        real(0.0),
                        real(1.0),
                        real(ux * -dy),
                        real(uy * -dy),
                    ],
                ));
                ops.extend(self.ops.iter().cloned());
                ops.push(Operation::new("Q", vec![]));
                // Grupo que abre escopo (primeiro glifo do
                // parágrafo: `q cm ...` sem Q, o Q vem num
                // grupo depois): o Q do embrulho fecharia o
                // escopo dele e o resto do parágrafo perderia
                // escala/origem. Reemite q/cm pra reabrir.
                let abertos = self.ops.iter().filter(|o| o.operator == "q").count() as i64
                    - self.ops.iter().filter(|o| o.operator == "Q").count() as i64;
                if abertos > 0 {
                    let mut reabrir = abertos;
                    for op in &self.ops {
                        if reabrir == 0 {
                            break;
                        }
                        if op.operator == "q" {
                            reabrir -= 1;
                            ops.push(op.clone());
                        } else if op.operator == "cm" {
                            ops.push(op.clone());
                        }
                    }
                }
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
    Object::Real(v)
}

/// Operando numérico da operação; faltando (PDF malformado), zero
/// em vez de derrubar o app.
fn operando(op: &Operation, indice: usize) -> f64 {
    op.operands.get(indice).map(numero).unwrap_or(0.0)
}

pub fn numero(o: &Object) -> f64 {
    match o {
        Object::Integer(i) => *i as f64,
        Object::Real(r) => *r,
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
        if let Ok(caixa) = dict.get(b"MediaBox")
            && let Ok(valores) = resolver(doc, caixa).as_array()
            && valores.len() == 4
        {
            let (x1, y1, x2, y2) = (
                numero(&valores[0]),
                numero(&valores[1]),
                numero(&valores[2]),
                numero(&valores[3]),
            );
            return ((x2 - x1).abs(), (y2 - y1).abs());
        }
        atual = dict.get(b"Parent").and_then(|o| o.as_reference()).ok();
    }
    padrao
}

/// Caixas e rotação da página: o que separa as coordenadas do
/// conteúdo (MediaBox, sem rotação) das da tela (CropBox exibido,
/// com Rotate aplicado — é assim que o motor PDFium entrega).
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
        if rotacao == 0
            && let Ok(r) = dict.get(b"Rotate")
        {
            rotacao = numero(resolver(doc, r)) as i64;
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
    /// Tamanho da folha como exibida (com giro).
    pub fn tamanho_tela(&self) -> (f64, f64) {
        let (wc, hc) = self.crop_tamanho();
        if matches!(self.rotacao, 90 | 270) {
            (hc, wc)
        } else {
            (wc, hc)
        }
    }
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
pub(crate) type Matriz = [f64; 6];
pub(crate) const IDENTIDADE: Matriz = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn aplicar(m: &Matriz, x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// `externa ∘ interna`: aplica a interna primeiro, depois a externa.
pub(crate) fn compor(externa: &Matriz, interna: &Matriz) -> Matriz {
    [
        externa[0] * interna[0] + externa[2] * interna[1],
        externa[1] * interna[0] + externa[3] * interna[1],
        externa[0] * interna[2] + externa[2] * interna[3],
        externa[1] * interna[2] + externa[3] * interna[3],
        externa[0] * interna[4] + externa[2] * interna[5] + externa[4],
        externa[1] * interna[4] + externa[3] * interna[5] + externa[5],
    ]
}

/// CTM vigente ao fim de uma lista de operações (q/Q/cm).
/// Google Docs (Skia) abre o fluxo com `1 0 0 -1 0 792 cm`
/// sem restaurar: overlay anexado depois herdava o flip e
/// o X salvo caía espelhado na página.
pub(crate) fn ctm_final_ops(operacoes: &[Operation]) -> [f64; 6] {
    let mut ctm = IDENTIDADE;
    let mut pilha: Vec<Matriz> = Vec::new();
    for op in operacoes {
        match op.operator.as_str() {
            "q" => pilha.push(ctm),
            "Q" => {
                if let Some(anterior) = pilha.pop() {
                    ctm = anterior;
                }
            }
            "cm" => ctm = compor(&ctm, &matriz_de(op)),
            _ => {}
        }
    }
    ctm
}

/// Inversa de uma matriz do PDF, pra neutralizar a CTM
/// herdada antes de desenhar o overlay em coordenadas da
/// página. `None` se a matriz não tem inversa.
pub(crate) fn inversa_matriz(m: &[f64; 6]) -> Option<[f64; 6]> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-12 {
        return None;
    }
    Some([
        m[3] / det,
        -m[1] / det,
        -m[2] / det,
        m[0] / det,
        (m[2] * m[5] - m[3] * m[4]) / det,
        (m[1] * m[4] - m[0] * m[5]) / det,
    ])
}

pub(crate) fn matriz_de(op: &Operation) -> Matriz {
    let mut m = IDENTIDADE;
    for (i, o) in op.operands.iter().take(6).enumerate() {
        m[i] = numero(o);
    }
    m
}

/// Passo nos operandos pra deslocar 1 ponto pra cima na página
/// (y do PDF), dada a CTM vigente nos pontos do caminho.
pub(crate) fn passo_usuario(ctm: &Matriz) -> (f64, f64) {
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

/// Estado gráfico guardado no q/Q: cores vigentes + fonte.
pub(crate) type EstadoGrafico = (Vec<Operation>, Option<(String, f64)>);
/// Saída de `grupos_de_texto`: grupos, ops consumidas, fonte
/// vigente ao sair e prefixo de estado.
type GruposTexto = (Vec<Grupo>, usize, Option<(String, f64)>, Vec<Operation>);

/// Grupos de texto do fluxo, pra remover/deslocar linha a
/// linha. Devolve grupos e ops consumidas.
fn grupos_de_texto(
    operacoes: &[Operation],
    ctm: &Matriz,
    altura: f64,
    cores: &[Operation],
    mut prefixo: Vec<Operation>,
    ordem_base: usize,
    fonte_inicial: Option<(String, f64)>,
) -> GruposTexto {
    let mut grupos = Vec::new();
    let mut estado: Vec<Operation> = cores.to_vec();
    // Fonte/tamanho são estado de texto: persistem entre
    // BT/ET (PDFium põe `BT /F2 15 Tf ET` separado do texto;
    // esquecer aqui fazia o editor não reconhecer a fonte).
    let (mut fonte, mut tamanho) = match fonte_inicial {
        Some((nome, tamanho)) => (Some(nome), tamanho),
        None => (None, 12.0),
    };
    if let Some(nome) = &fonte
        && !estado.iter().any(|o| o.operator == "Tf")
    {
        estado.push(Operation::new(
            "Tf",
            vec![Object::Name(nome.as_bytes().to_vec()), real(tamanho)],
        ));
    }
    // Passo de deslocamento: o primeiro grupo carrega o
    // prefixo (q/cm) nas próprias ops, então o embrulho de
    // deslocamento entra antes dele, sob a CTM de fora; os
    // seguintes já estão sob a CTM do prefixo. Passo fixo
    // (0,1) deslocava pra cima sob o flip do Skia.
    let mut ctm_prefixo = *ctm;
    let mut pilha_prefixo: Vec<Matriz> = Vec::new();
    for op in &prefixo {
        match op.operator.as_str() {
            "q" => pilha_prefixo.push(ctm_prefixo),
            "Q" => ctm_prefixo = pilha_prefixo.pop().unwrap_or(*ctm),
            "cm" => ctm_prefixo = compor(&ctm_prefixo, &matriz_de(op)),
            _ => {}
        }
    }
    // Estado de texto posto ANTES do BT (ex.: `3 Tr` da camada
    // OCR fora do objeto de texto) vale pra todos os grupos:
    // ele mora no prefixo do primeiro grupo, e sem copiar pro
    // estado, omitir o primeiro grupo na reconstrução fazia
    // o resto do texto invisível aparecer na cópia.
    let mut modo_renderizacao = 0i64;
    for op in &prefixo {
        if ["Tr", "Tz", "Tc", "Tw", "Ts"].contains(&op.operator.as_str()) {
            estado.retain(|o| o.operator != op.operator);
            estado.push(op.clone());
            if op.operator == "Tr" {
                modo_renderizacao = operando(op, 0) as i64;
            }
        }
    }
    let passo_fora = passo_usuario(ctm);
    let passo_dentro = passo_usuario(&ctm_prefixo);
    let mut matriz_texto = IDENTIDADE;
    let mut matriz_linha = IDENTIDADE;
    let mut entrelinha = 0.0f64;
    let mut escala_horizontal = 100.0f64;
    let mut espacamento_char = 0.0f64;
    let mut espacamento_palavra = 0.0f64;
    let mut elevacao = 0.0f64;
    // Estado posto antes do BT também vale nos valores, não
    // só nas ops guardadas.
    for op in estado.iter() {
        match op.operator.as_str() {
            "Tz" => escala_horizontal = operando(op, 0),
            "Tc" => espacamento_char = operando(op, 0),
            "Tw" => espacamento_palavra = operando(op, 0),
            "Ts" => elevacao = operando(op, 0),
            _ => {}
        }
    }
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
            "Tr" => {
                modo_renderizacao = operando(op, 0) as i64;
                estado.retain(|o| o.operator != "Tr");
                estado.push(op.clone());
            }
            "Tw" => {
                espacamento_palavra = operando(op, 0);
                estado.retain(|o| o.operator != "Tw");
                estado.push(op.clone());
            }
            "Ts" => {
                elevacao = operando(op, 0);
                estado.retain(|o| o.operator != "Ts");
                estado.push(op.clone());
            }
            _ if CORES.contains(&op.operator.as_str()) => {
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
                // Deslocamento horizontal do PDF: (glifos + Tc
                // por caractere + Tw por espaço) × Tz/100, em
                // espaço de texto; a matriz (Tm/CTM) escala
                // pra página. Sem Tw/Tm na conta, a caixa do
                // grupo nascia curta e herança/clique erravam.
                let espacos = espacos_mostrados(op);
                let largura_texto = (largura
                    + espacamento_char * caracteres as f64
                    + espacamento_palavra * espacos as f64)
                    * escala_horizontal
                    / 100.0;
                // Posição na página: CTM ∘ matriz de texto.
                let total = compor(ctm, &matriz_texto);
                let (x, y_pdf) = aplicar(&total, 0.0, 0.0);
                let escala_x = (total[0].powi(2) + total[1].powi(2)).sqrt().max(0.01);
                let escala_y = (total[2].powi(2) + total[3].powi(2)).sqrt().max(0.01);
                let largura = largura_texto * escala_x;
                let tamanho_pagina = tamanho * escala_y;
                // Sobrescrito (Ts) sobe a base: topo acompanha.
                let y_topo = altura - y_pdf - elevacao * escala_y - tamanho_pagina * 0.85;
                let area = Retangulo::new(x, y_topo, largura.max(1.0), tamanho_pagina * 1.15);

                let passo_grupo = if prefixo.is_empty() {
                    passo_dentro
                } else {
                    passo_fora
                };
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
                    // Efetivo na página: Tc/Tw também passam
                    // pelo Tz no deslocamento do PDF. Kern
                    // do TJ (letra a letra, caligrafia dos
                    // Poemas) entra como Tc equivalente:
                    // sem ele o editor abria mais largo e
                    // requebrava o parágrafo em menos linhas.
                    espacamento_letras: (espacamento_char - ajuste_tj_medio(op) * tamanho / 1000.0)
                        * escala_x
                        * escala_horizontal
                        / 100.0,
                    espacamento_palavras: espacamento_palavra * escala_x * escala_horizontal
                        / 100.0,
                    escala_horizontal: (escala_horizontal / 100.0) * (escala_x / escala_y),
                    elevacao: elevacao * escala_y,
                    cor: cor_do_estado(&estado),
                    segmentos: Vec::new(),
                    passo_usuario: passo_grupo,
                    ctm: *ctm,
                    ordem: ordem_base + grupos.len(),
                    ordem_desenho: ordem_base + grupos.len(),
                    inline: None,
                    invisivel: matches!(modo_renderizacao, 3 | 7),
                });
                // Avança a matriz de texto pela largura em
                // espaço de texto (a da página já tem a escala
                // da matriz; somar ela aqui deslocava o trecho
                // seguinte sob Tm/CTM escalado).
                let avanco = [1.0, 0.0, 0.0, 1.0, largura_texto, 0.0];
                matriz_texto = compor(&matriz_texto, &avanco);
            }
            _ => {}
        }
    }
    (
        grupos,
        consumidos,
        fonte.map(|nome| (nome, tamanho)),
        estado,
    )
}

/// Ajuste médio do TJ por caractere (milésimos de em):
/// positivo aperta, negativo espaça.
fn ajuste_tj_medio(op: &Operation) -> f64 {
    if op.operator != "TJ" {
        return 0.0;
    }
    let Some(Object::Array(itens)) = op.operands.first() else {
        return 0.0;
    };
    let (mut soma, mut caracteres) = (0.0, 0usize);
    for item in itens {
        match item {
            Object::String(bytes, _) => caracteres += bytes.len(),
            outro => soma += numero(outro),
        }
    }
    if caracteres == 0 {
        0.0
    } else {
        soma / caracteres as f64
    }
}

/// Espaços (byte 32) do trecho mostrado, pro `Tw`.
fn espacos_mostrados(op: &Operation) -> usize {
    let contar = |o: &Object| match o {
        Object::String(bytes, _) => bytes.iter().filter(|b| **b == b' ').count(),
        _ => 0,
    };
    match op.operator.as_str() {
        "TJ" => match op.operands.first() {
            Some(Object::Array(itens)) => itens.iter().map(contar).sum(),
            _ => 0,
        },
        _ => op.operands.last().map(contar).unwrap_or(0),
    }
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
