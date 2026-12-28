//! Parte de `pdf_teste.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::pdf_copia::codificar;
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, Stream, StringFormat};
use std::path::Path;

impl Desenho {
    /// Grade de tabela num caminho só (horizontais e verticais
    /// se cruzando, um único S) — como muito gerador de PDF faz.
    pub(super) fn grade(&mut self, x: f64, y: f64, larguras: &[f64], alturas: &[f64]) {
        let largura_total: f64 = larguras.iter().sum();
        let altura_total: f64 = alturas.iter().sum();
        let mut yy = y;
        for altura in std::iter::once(&0.0).chain(alturas.iter()) {
            yy += altura;
            self.op("m", vec![real(x), real(842.0 - yy)]);
            self.op("l", vec![real(x + largura_total), real(842.0 - yy)]);
        }
        let mut xx = x;
        for largura in std::iter::once(&0.0).chain(larguras.iter()) {
            xx += largura;
            self.op("m", vec![real(xx), real(842.0 - y)]);
            self.op("l", vec![real(xx), real(842.0 - (y + altura_total))]);
        }
        self.op("S", vec![]);
    }
    pub(super) fn linha_tracejada(&mut self, x1: f64, y: f64, x2: f64) {
        self.op(
            "d",
            vec![Object::Array(vec![real(3.0), real(3.0)]), real(0.0)],
        );
        self.linha(x1, y, x2);
        self.op("d", vec![Object::Array(vec![]), real(0.0)]);
    }
    pub(super) fn linha_espessa(&mut self, x1: f64, y: f64, x2: f64, espessura: f64) {
        self.op("w", vec![real(espessura)]);
        self.linha(x1, y, x2);
        self.op("w", vec![real(1.0)]);
    }
    pub(super) fn quadrado_cheio(&mut self, x: f64, y_topo: f64, lado: f64) {
        self.op(
            "re",
            vec![
                real(x),
                real(842.0 - (y_topo + lado)),
                real(lado),
                real(lado),
            ],
        );
        self.op("f", vec![]);
    }
}

/// Ficha fictícia em duas colunas: esquerda x=56..282, calha
/// 282..313, direita x=313..539. Rótulos, linhas e caixinhas
/// (vetoriais e de texto) nas duas, parágrafos por coluna e um
/// campo de largura total no fim.
pub fn criar_ficha_duas_colunas(destino: &Path) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let mut d = Desenho { ops: Vec::new() };
    d.texto(56.0, 64.0, 18.0, "F1", "Cadastro fictício em duas colunas");

    let esquerda = [("Nome:", 130.0), ("Telefone:", 166.0), ("Cidade:", 202.0)];
    for (rotulo, y) in esquerda {
        d.texto(56.0, y, 12.0, "F1", rotulo);
        d.linha(130.0, y + 3.0, 282.0);
    }
    let direita = [
        ("Sobrenome:", 130.0),
        ("Bairro:", 166.0),
        ("Estado:", 202.0),
    ];
    for (rotulo, y) in direita {
        d.texto(313.0, y, 12.0, "F1", rotulo);
        d.linha(387.0, y + 3.0, 539.0);
    }

    // Caixinhas vetoriais e de texto, nas duas colunas.
    d.retangulo(56.0, 232.0, 13.0, 13.0);
    d.texto(76.0, 244.0, 12.0, "F1", "Aceita contato");
    d.retangulo(313.0, 232.0, 13.0, 13.0);
    d.texto(333.0, 244.0, 12.0, "F1", "Recebe avisos");
    d.texto(56.0, 278.0, 12.0, "F1", "[ ] Por telefone");
    d.texto(313.0, 278.0, 12.0, "F1", "[ ] Por e-mail");

    // Parágrafos por coluna, linhas intercaladas na mesma altura.
    let paragrafo_esquerda = [
        "Texto da coluna esquerda começa",
        "aqui e continua sem misturar",
        "com o outro lado da folha.",
    ];
    let paragrafo_direita = [
        "Texto da coluna direita começa",
        "aqui e continua sem misturar",
        "com o outro lado da folha.",
    ];
    for (i, linha) in paragrafo_esquerda.iter().enumerate() {
        d.texto(56.0, 330.0 + i as f64 * 16.0, 11.0, "F1", linha);
    }
    for (i, linha) in paragrafo_direita.iter().enumerate() {
        d.texto(313.0, 330.0 + i as f64 * 16.0, 11.0, "F1", linha);
    }

    // Campo abrangente depois das colunas.
    d.texto(56.0, 440.0, 12.0, "F1", "Observações");
    d.linha(56.0, 476.0, 470.0);

    let recursos = recursos_f1(&mut doc);
    finalizar(&mut doc, d, recursos, Vec::new(), None, destino)
}

/// Tabelas fictícias: células vazias com rótulo à esquerda,
/// células vazias com cabeçalho acima (grade num caminho só) e
/// tabela de dados preenchida com uma linha vazia (não é campo).
pub fn criar_tabela_celulas_vazias(destino: &Path) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let mut d = Desenho { ops: Vec::new() };
    d.texto(56.0, 70.0, 14.0, "F1", "Tabelas de teste (fictícias)");

    // Rótulo à esquerda, célula vazia à direita.
    for (i, rotulo) in ["Nome", "Cidade", "Telefone"].iter().enumerate() {
        let y = 110.0 + i as f64 * 40.0;
        d.texto(56.0, y + 20.0, 12.0, "F1", rotulo);
        d.retangulo(170.0, y, 260.0, 28.0);
    }

    // Cabeçalho acima, grade desenhada num caminho só.
    d.texto(56.0, 262.0, 12.0, "F1", "Produto");
    d.texto(316.0, 262.0, 12.0, "F1", "Quantidade");
    d.grade(56.0, 272.0, &[240.0, 240.0], &[28.0]);

    // Tabela de dados preenchida, com a última linha vazia.
    d.texto(56.0, 342.0, 12.0, "F1", "Item");
    d.texto(316.0, 342.0, 12.0, "F1", "Valor");
    d.grade(56.0, 352.0, &[240.0, 240.0], &[28.0, 28.0, 28.0]);
    // Primeira linha vazia sob o cabeçalho, resto preenchido:
    // é tabela de dados com buraco, não formulário.
    d.texto(66.0, 400.0, 11.0, "F1", "Serviço fictício");
    d.texto(326.0, 400.0, 11.0, "F1", "R$ 100,00");
    d.texto(66.0, 428.0, 11.0, "F1", "Peça fictícia");
    d.texto(326.0, 428.0, 11.0, "F1", "R$ 200,00");

    let recursos = recursos_f1(&mut doc);
    finalizar(&mut doc, d, recursos, Vec::new(), None, destino)
}

/// Desenho ambíguo fictício: separadores decorativos, sublinhado
/// de título, parágrafo comum, marcador cheio, caixinha sem
/// rótulo, separador de underscores e linha já preenchida.
/// Nada aqui pode virar campo nem caixinha.
pub fn criar_desenho_ambiguo(destino: &Path) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let mut d = Desenho { ops: Vec::new() };

    // Título com sublinhado do tamanho dele.
    d.texto(56.0, 70.0, 16.0, "F1", "Relatório fictício");
    d.linha(56.0, 78.0, 206.0);
    // Separador de largura da página.
    d.linha(56.0, 104.0, 539.0);

    let paragrafo = [
        "Este parágrafo comum explica o documento de teste e não tem",
        "campo nenhum para preencher, só texto corrido de exemplo",
        "que termina nesta linha curta.",
    ];
    for (i, linha) in paragrafo.iter().enumerate() {
        d.texto(56.0, 136.0 + i as f64 * 16.0, 12.0, "F1", linha);
    }
    // Separador curto colado sob o parágrafo.
    d.linha(56.0, 190.0, 300.0);

    // Título de seção com separador de largura total.
    d.texto(56.0, 228.0, 13.0, "F1", "Resumo");
    d.linha(56.0, 240.0, 539.0);
    d.texto(
        56.0,
        268.0,
        12.0,
        "F1",
        "Texto do resumo, também sem campo nenhum aqui dentro.",
    );
    // Linha grossa sob um título curto.
    d.texto(56.0, 306.0, 12.0, "F1", "Anexo");
    d.linha_espessa(56.0, 330.0, 300.0, 4.0);
    // Separador tracejado sem rótulo.
    d.linha_tracejada(56.0, 362.0, 539.0);

    // Marcador cheio com texto ao lado e caixinha sem rótulo.
    d.quadrado_cheio(56.0, 388.0, 10.0);
    d.texto(76.0, 398.0, 12.0, "F1", "Item decorativo da lista");
    d.retangulo(56.0, 420.0, 13.0, 13.0);

    // Separador de underscores sozinho.
    d.texto(
        56.0,
        462.0,
        12.0,
        "F1",
        "________________________________________",
    );

    // Título com ":" seguido de parágrafo.
    d.texto(56.0, 500.0, 12.0, "F1", "Observações gerais:");
    d.texto(
        56.0,
        524.0,
        12.0,
        "F1",
        "Este texto vem depois do título e explica as observações",
    );
    d.texto(
        56.0,
        540.0,
        12.0,
        "F1",
        "gerais do documento, sem campo para preencher aqui.",
    );

    // Título de seção com regra curta colada embaixo.
    d.texto(56.0, 620.0, 12.0, "F1", "Detalhes");
    d.linha(56.0, 632.0, 300.0);

    // Linha já preenchida com valor escrito sobre ela.
    d.texto(56.0, 584.0, 12.0, "F1", "Nome:");
    d.texto(130.0, 584.0, 12.0, "F1", "Fulano Fictício");
    d.linha(130.0, 587.0, 400.0);

    let recursos = recursos_f1(&mut doc);
    finalizar(&mut doc, d, recursos, Vec::new(), None, destino)
}

/// Casos de confiança fictícios: assinatura com rótulo sob a
/// linha, tracejado declarado com ":", caixinha com rótulo à
/// esquerda, célula estreita, célula alta e linha longe do
/// rótulo sem ":" (essa última não é campo).
pub fn criar_confianca_desenho(destino: &Path) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let mut d = Desenho { ops: Vec::new() };
    d.linha(150.0, 150.0, 400.0);
    d.texto(235.0, 168.0, 12.0, "F1", "Assinatura");
    d.texto(56.0, 210.0, 12.0, "F1", "Código:");
    d.linha_tracejada(130.0, 213.0, 330.0);
    d.texto(56.0, 250.0, 12.0, "F1", "Sim");
    d.retangulo(92.0, 238.0, 13.0, 13.0);
    d.texto(56.0, 306.0, 12.0, "F1", "UF");
    d.retangulo(110.0, 288.0, 44.0, 28.0);
    d.texto(56.0, 350.0, 12.0, "F1", "Descrição");
    d.retangulo(56.0, 362.0, 360.0, 56.0);
    d.texto(56.0, 470.0, 12.0, "F1", "Referência");
    d.linha(300.0, 473.0, 500.0);
    d.texto(56.0, 520.0, 12.0, "F1", "Data: __/__/____");
    let recursos = recursos_f1(&mut doc);
    finalizar(&mut doc, d, recursos, Vec::new(), None, destino)
}

/// Lista numerada com palavra em negrito por item (caso real
/// registrado, dados fictícios): cada item na sua linha.
pub fn criar_lista_negrito(destino: &Path) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let itens: [(&str, &str, &str); 5] = [
        ("1. Quando ouvir ", "Nossa Senhora", ", junte as mãos."),
        (
            "2. Quando ouvir ",
            "auxílio",
            ", abra as mãos como quem pede ajuda.",
        ),
        ("3. Quando ouvir ", "Mãe", ", leve a mão ao peito."),
        (
            "4. Quando ouvir ",
            "proteção",
            ", abrace os ombros com suavidade.",
        ),
        (
            "5. Quando ouvir ",
            "rezar",
            ", abaixe a cabeça por um instante.",
        ),
    ];
    let mut d = Desenho { ops: Vec::new() };
    for (i, (antes, negrito, depois)) in itens.iter().enumerate() {
        let y = 120.0 + i as f64 * 18.0;
        let formato = crate::modelo::Formatacao {
            tamanho: 12.0,
            ..crate::modelo::Formatacao::default()
        };
        let x_negrito = 56.0 + crate::reflow::largura_texto(antes, &formato);
        let mut formato_negrito = formato;
        formato_negrito.negrito = true;
        let x_depois = x_negrito + crate::reflow::largura_texto(negrito, &formato_negrito);
        d.texto(56.0, y, 12.0, "F1", antes);
        d.texto(x_negrito, y, 12.0, "F2", negrito);
        d.texto(x_depois, y, 12.0, "F1", depois);
    }
    let f1 = fonte_padrao(&mut doc, "Helvetica");
    let f2 = fonte_padrao(&mut doc, "Helvetica-Bold");
    let mut fontes = Dictionary::new();
    fontes.set("F1", Object::Reference(f1));
    fontes.set("F2", Object::Reference(f2));
    let mut recursos = Dictionary::new();
    recursos.set("Font", Object::Dictionary(fontes));
    finalizar(&mut doc, d, recursos, Vec::new(), None, destino)
}

/// Linha de formulário com vários brancos e rótulos no meio
/// (foto registrada, dados fictícios): traço longo, parêntese
/// com traço dentro, rótulo "telefone" e traço final. Cada
/// branco é um campo; rótulo impresso não é valor de campo.
pub fn criar_linha_telefone(destino: &Path) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let mut d = Desenho { ops: Vec::new() };
    d.texto(56.0, 90.0, 14.0, "F1", "Contato fictício");
    d.texto(
        56.0,
        140.0,
        12.0,
        "F1",
        "____________________ ( __________ ), telefone ________________.",
    );
    d.texto(56.0, 190.0, 12.0, "F1", "Nome: ____________________");
    // Rótulo negrito: o preenchimento acompanha o documento.
    d.texto(56.0, 230.0, 12.0, "F2", "Celular: ____________________");
    d.texto(56.0, 270.0, 12.0, "F1", "[ ] Aceito contato");
    let f1 = fonte_padrao(&mut doc, "Helvetica");
    let f2 = fonte_padrao(&mut doc, "Helvetica-Bold");
    let mut fontes = Dictionary::new();
    fontes.set("F1", Object::Reference(f1));
    fontes.set("F2", Object::Reference(f2));
    let mut recursos = Dictionary::new();
    recursos.set("Font", Object::Dictionary(fontes));
    finalizar(&mut doc, d, recursos, Vec::new(), None, destino)
}

/// Declaração com rótulo curto antes do branco, sem
/// dois-pontos (foto registrada, dados fictícios):
/// "Eu, ____________________, declaro..." — o "Eu,"
/// impresso é rótulo, não valor do campo; entrar na
/// edição abre vazio.
pub fn criar_declaracao_eu(destino: &Path) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let mut d = Desenho { ops: Vec::new() };
    d.texto(56.0, 90.0, 14.0, "F1", "Declaração fictícia");
    d.texto(
        56.0,
        140.0,
        12.0,
        "F1",
        "Eu, ____________________________, declaro que li o documento.",
    );
    d.texto(56.0, 190.0, 12.0, "F1", "Assinatura: ____________________");
    let f1 = fonte_padrao(&mut doc, "Helvetica");
    let mut fontes = Dictionary::new();
    fontes.set("F1", Object::Reference(f1));
    let mut recursos = Dictionary::new();
    recursos.set("Font", Object::Dictionary(fontes));
    finalizar(&mut doc, d, recursos, Vec::new(), None, destino)
}
