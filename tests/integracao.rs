//! Integração dos 6 limites: resíduos cruzados das frentes
//! (SASLprep NFKC, detecção em cifrado, colunas/linha de
//! observações, charset pré-definido/seac/aritmética CFF,
//! sbix, quebra igual editor/prévia/cópia). Tudo fictício.

use bigpdfeditor::cifrado::{
    self, EscolhaProtecao, NovaProtecao, NovoAlgoritmo, Permissoes, ProtecaoAplicada,
};
use bigpdfeditor::idioma::Idioma;
use bigpdfeditor::modelo::*;
use bigpdfeditor::pdf_copia::{self, OpcoesSalvar};
use bigpdfeditor::subset_fonte::{self, ResultadoSubset};
use bigpdfeditor::{deteccao, deteccao_pdf, fonte_sistema, pdf_teste, reflow, texto_mundial};
use lopdf::{Dictionary, Document, Object, Stream};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn pasta(nome: &str) -> PathBuf {
    static CONTADOR: AtomicUsize = AtomicUsize::new(0);
    let pasta = std::env::temp_dir().join(format!(
        "bigpdfeditor-integracao-{}-{}-{}",
        std::process::id(),
        nome,
        CONTADOR.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

fn linha(texto: &str, x: f64, y: f64, largura: f64) -> LinhaTexto {
    LinhaTexto {
        texto: texto.into(),
        area: Retangulo::new(x, y, largura, 12.0),
        tamanho: 12.0,
    }
}

// ---------------------------------------------------------------------
// SASLprep NFKC (AESV3)
// ---------------------------------------------------------------------

#[test]
fn saslprep_nfkc_autentica_equivalente() {
    let pasta = pasta("saslprep");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    // Cifra com senha que o NFKC muda: ① -> 1, ﬁ -> fi, NBSP -> espaço.
    let mut doc = cifrado::carregar_documento(&original).unwrap();
    cifrado::aplicar_protecao(
        &mut doc,
        &NovaProtecao {
            senha_usuario: "①ﬁle\u{00A0}ok",
            senha_dono: "dono-ficticio",
            permissoes: Permissoes::todas(),
            algoritmo: NovoAlgoritmo::AesV3R6,
            criptografa_metadados: true,
        },
    )
    .unwrap();
    let cifrado_path = pasta.join("cifrado.pdf");
    doc.save(&cifrado_path).unwrap();

    // Salva a cópia digitando a forma NFKC da senha.
    let destino = pasta.join("copia.pdf");
    let mut estado = Estado::default();
    estado.campos.push(Campo {
        pagina: 0,
        pagina_original: 0,
        rotulo: "Nome".into(),
        area: Retangulo::new(130.0, 115.0, 200.0, 18.0),
        texto: "Maria Fictícia".into(),
        texto_original: String::new(),
        formato: Formatacao::default(),
        deslocamento: (0.0, 0.0),
        apagado: false,
        valor_no_fluxo: false,
    });
    let relatorio = pdf_copia::salvar_copia_opcoes(
        &cifrado_path,
        &destino,
        &estado,
        Idioma::PtBr,
        OpcoesSalvar {
            senha: Some("1file ok"),
            modo: Modo::Preencher,
            protecao: EscolhaProtecao::RecifrarMesmaSenha,
            progresso: None,
        },
    )
    .expect("senha na forma NFKC tinha que autenticar");
    assert_eq!(relatorio.protecao_aplicada, ProtecaoAplicada::Recifrada);
    // E a cópia abre com a forma original também.
    let mut copia = cifrado::carregar_documento(&destino).unwrap();
    cifrado::descriptografar(&mut copia, "①ﬁle\u{00A0}ok").unwrap();
}

// ---------------------------------------------------------------------
// Detecção em documento cifrado (com senha) + caminhos/imagens
// ---------------------------------------------------------------------

#[test]
fn deteccao_em_cifrado_com_senha() {
    let pasta = pasta("deteccao-cifrado");
    let original = pasta.join("ficha.pdf");
    pdf_teste::criar_ficha(&original).unwrap();
    let mut doc = cifrado::carregar_documento(&original).unwrap();
    cifrado::aplicar_protecao(
        &mut doc,
        &NovaProtecao {
            senha_usuario: "segredo-ficticio",
            senha_dono: "dono-ficticio",
            permissoes: Permissoes::todas(),
            algoritmo: NovoAlgoritmo::AesV2_128,
            criptografa_metadados: true,
        },
    )
    .unwrap();
    let cifrado_path = pasta.join("cifrado.pdf");
    doc.save(&cifrado_path).unwrap();

    let linhas = vec![linha("Nome:", 56.0, 118.0, 40.0)];
    let detectados = deteccao_pdf::detectar_com_senha(
        &cifrado_path,
        Some("segredo-ficticio"),
        0,
        &linhas,
        595.0,
        Formatacao::default(),
    );
    assert!(detectados.cifrado, "tinha que saber que é cifrado");
    assert!(
        detectados.campos.iter().any(|c| c.rotulo == "Nome"),
        "campos: {:?}",
        detectados.campos
    );
    assert!(
        !detectados.caminhos.is_empty(),
        "desenho vetorial tinha que vir pra prévia"
    );
    assert!(
        !detectados.imagens.is_empty(),
        "imagem original tinha que vir da mesma carga"
    );
    // Senha errada: só texto, sem inventar estrutura.
    let sem = deteccao_pdf::detectar_com_senha(
        &cifrado_path,
        Some("errada"),
        0,
        &linhas,
        595.0,
        Formatacao::default(),
    );
    assert!(sem.caminhos.is_empty() && sem.imagens.is_empty());
}

// ---------------------------------------------------------------------
// Colunas: calha estreita, coluna pequena, direita estreita
// ---------------------------------------------------------------------

#[test]
fn colunas_calha_estreita_e_pequena_e_direita_estreita() {
    // Calha de 12pt com 4 pares alinhados: duas colunas.
    let mut linhas = Vec::new();
    for i in 0..4 {
        let y = 118.0 + i as f64 * 36.0;
        linhas.push(linha("Rótulo esquerdo:", 56.0, y, 200.0));
        linhas.push(linha("Rótulo direito:", 268.0, y, 200.0));
    }
    let colunas = deteccao::detectar_colunas(&linhas, 595.0).expect("calha estreita");
    assert!((colunas.inicio_direita - 268.0).abs() < 2.0);

    // Coluna pequena: 4 à esquerda, 1 à direita na mesma altura.
    let mut linhas = Vec::new();
    for i in 0..4 {
        linhas.push(linha("Nome:", 56.0, 118.0 + i as f64 * 36.0, 120.0));
    }
    linhas.push(linha("UF:", 313.0, 118.0, 60.0));
    let colunas = deteccao::detectar_colunas(&linhas, 595.0).expect("coluna pequena");
    assert!((colunas.inicio_direita - 313.0).abs() < 2.0);

    // Direita estreita (começa em 80%): 3 começos alinhados.
    let mut linhas = Vec::new();
    for i in 0..3 {
        let y = 118.0 + i as f64 * 36.0;
        linhas.push(linha("Descrição do item:", 56.0, y, 180.0));
        linhas.push(linha("Data:", 480.0, y, 70.0));
    }
    let colunas = deteccao::detectar_colunas(&linhas, 595.0).expect("direita estreita");
    assert!((colunas.inicio_direita - 480.0).abs() < 2.0);

    // Sem evidência (1 linha solta à direita, sem par): nada.
    let linhas = vec![
        linha("Nome:", 56.0, 118.0, 40.0),
        linha("Endereço:", 56.0, 154.0, 62.0),
        linha("Cidade:", 56.0, 190.0, 48.0),
        linha("Página 1", 480.0, 800.0, 60.0),
    ];
    assert!(deteccao::detectar_colunas(&linhas, 595.0).is_none());
}

// ---------------------------------------------------------------------
// Linha de observações / grossa / tracejada / eixo de gráfico
// ---------------------------------------------------------------------

fn pdf_com_conteudo(conteudo: &str, caminho: &std::path::Path) {
    let mut doc = Document::with_version("1.5");
    let mut fonte = Dictionary::new();
    fonte.set("Type", Object::Name(b"Font".to_vec()));
    fonte.set("Subtype", Object::Name(b"Type1".to_vec()));
    fonte.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
    fonte.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
    let fonte_id = doc.add_object(Object::Dictionary(fonte));
    let fluxo_id = doc.add_object(Object::Stream(Stream::new(
        Dictionary::new(),
        conteudo.as_bytes().to_vec(),
    )));
    let mut fontes = Dictionary::new();
    fontes.set("F1", Object::Reference(fonte_id));
    let mut recursos = Dictionary::new();
    recursos.set("Font", Object::Dictionary(fontes));
    let pages_id = doc.new_object_id();
    let mut pagina = Dictionary::new();
    pagina.set("Type", Object::Name(b"Page".to_vec()));
    pagina.set("Parent", Object::Reference(pages_id));
    pagina.set(
        "MediaBox",
        Object::Array(vec![
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(595.0),
            Object::Real(842.0),
        ]),
    );
    pagina.set("Resources", Object::Dictionary(recursos));
    pagina.set("Contents", Object::Reference(fluxo_id));
    let pagina_id = doc.add_object(Object::Dictionary(pagina));
    let mut pages = Dictionary::new();
    pages.set("Type", Object::Name(b"Pages".to_vec()));
    pages.set("Kids", Object::Array(vec![Object::Reference(pagina_id)]));
    pages.set("Count", Object::Integer(1));
    doc.objects.insert(pages_id, Object::Dictionary(pages));
    let mut catalogo = Dictionary::new();
    catalogo.set("Type", Object::Name(b"Catalog".to_vec()));
    catalogo.set("Pages", Object::Reference(pages_id));
    let catalogo_id = doc.add_object(Object::Dictionary(catalogo));
    doc.trailer.set("Root", Object::Reference(catalogo_id));
    doc.save(caminho).unwrap();
}

/// Linha horizontal em coordenadas de tela (y do topo).
fn linha_desenhada(x1: f64, x2: f64, y_tela: f64, extra: &str) -> String {
    let y = 842.0 - y_tela;
    format!("{extra} {x1} {y} m {x2} {y} l S\n")
}

#[test]
fn observacoes_largura_total_e_separador() {
    let pasta = pasta("observacoes");
    // "Observações:" acima de linha de largura total, com espaço.
    let caminho = pasta.join("obs.pdf");
    pdf_com_conteudo(&linha_desenhada(56.0, 539.0, 140.0, "0.7 w"), &caminho);
    let linhas = vec![linha("Observações:", 56.0, 100.0, 85.0)];
    let detectados = deteccao_pdf::detectar(&caminho, 0, &linhas, 595.0, Formatacao::default());
    assert!(
        detectados
            .campos
            .iter()
            .any(|c| c.rotulo == "Observações" && c.area.largura > 400.0),
        "observações largura total: {:?}",
        detectados.campos
    );
    // Sem ":" também, pelo nome.
    let linhas = vec![linha("Observações", 56.0, 100.0, 85.0)];
    let detectados = deteccao_pdf::detectar(&caminho, 0, &linhas, 595.0, Formatacao::default());
    assert!(detectados.campos.iter().any(|c| c.rotulo == "Observações"));
    // Título de seção sem sinal forte: separador, não campo.
    let linhas = vec![linha("Dados pessoais", 56.0, 100.0, 90.0)];
    let detectados = deteccao_pdf::detectar(&caminho, 0, &linhas, 595.0, Formatacao::default());
    assert!(
        detectados.campos.is_empty(),
        "separador virou campo: {:?}",
        detectados.campos
    );
    // Tracejada de observações: campo.
    let caminho = pasta.join("obs-tracejada.pdf");
    pdf_com_conteudo(
        &linha_desenhada(56.0, 539.0, 140.0, "[3 3] 0 d 0.7 w"),
        &caminho,
    );
    let linhas = vec![linha("Observações:", 56.0, 100.0, 85.0)];
    let detectados = deteccao_pdf::detectar(&caminho, 0, &linhas, 595.0, Formatacao::default());
    assert!(detectados.campos.iter().any(|c| c.rotulo == "Observações"));
}

#[test]
fn linha_grossa_com_rotulo_e_eixo_de_grafico() {
    let pasta = pasta("grossa-eixo");
    // Grossa (3pt) com "Nome:" à esquerda: campo.
    let caminho = pasta.join("grossa.pdf");
    pdf_com_conteudo(&linha_desenhada(130.0, 400.0, 124.0, "3 w"), &caminho);
    let linhas = vec![linha("Nome:", 56.0, 112.0, 40.0)];
    let detectados = deteccao_pdf::detectar(&caminho, 0, &linhas, 595.0, Formatacao::default());
    assert!(
        detectados.campos.iter().any(|c| c.rotulo == "Nome"),
        "grossa com rótulo: {:?}",
        detectados.campos
    );
    // Eixo de gráfico: vertical cruzando a ponta + horizontal,
    // título acima sem ":": não é campo.
    let caminho = pasta.join("grafico.pdf");
    let conteudo = format!(
        "0.7 w 56 {} m 56 {} l S\n{}",
        842.0 - 100.0,
        842.0 - 300.0,
        linha_desenhada(56.0, 400.0, 200.0, "0.7 w")
    );
    pdf_com_conteudo(&conteudo, &caminho);
    let linhas = vec![linha("Valores", 56.0, 150.0, 50.0)];
    let detectados = deteccao_pdf::detectar(&caminho, 0, &linhas, 595.0, Formatacao::default());
    assert!(
        detectados.campos.is_empty(),
        "eixo virou campo: {:?}",
        detectados.campos
    );
}

// ---------------------------------------------------------------------
// CFF sintético: charset pré-definido, seac, aritmética de pilha
// ---------------------------------------------------------------------

fn num_cs(valor: i16) -> Vec<u8> {
    let mut saida = vec![28u8];
    saida.extend_from_slice(&valor.to_be_bytes());
    saida
}

fn index_cff(itens: &[Vec<u8>]) -> Vec<u8> {
    let mut saida = Vec::new();
    saida.extend_from_slice(&(itens.len() as u16).to_be_bytes());
    if itens.is_empty() {
        return saida;
    }
    saida.push(2); // offSize
    let mut offset = 1usize;
    saida.extend_from_slice(&(offset as u16).to_be_bytes());
    for item in itens {
        offset += item.len();
        saida.extend_from_slice(&(offset as u16).to_be_bytes());
    }
    for item in itens {
        saida.extend_from_slice(item);
    }
    saida
}

fn numero_dict(valor: i32) -> Vec<u8> {
    let mut saida = vec![29u8];
    saida.extend_from_slice(&valor.to_be_bytes());
    saida
}

/// OTF mínimo com CFF: glifos .notdef, A, acute, Á(seac),
/// aritmética, callsubr calculado, callsubr via dup.
/// `charset_offset`: 0/1/2 pré-definido ou None = charset próprio.
fn otf_sintetico(charset_offset: Option<i32>) -> Vec<u8> {
    let caminho_simples = |x: i16, y: i16| -> Vec<u8> {
        let mut cs = Vec::new();
        cs.extend(num_cs(0));
        cs.extend(num_cs(0));
        cs.push(21); // rmoveto
        cs.extend(num_cs(x));
        cs.extend(num_cs(y));
        cs.push(5); // rlineto
        cs.push(14); // endchar
        cs
    };
    // Á por seac: adx ady bchar('A'=65) achar('acute'=194) endchar
    let mut seac = Vec::new();
    for v in [200i16, 600, 65, 194] {
        seac.extend(num_cs(v));
    }
    seac.push(14);
    // Aritmética: (100+50) put/get, dup/exch/index/roll/ifelse.
    let mut aritmetica = Vec::new();
    for v in [100i16, 50] {
        aritmetica.extend(num_cs(v));
    }
    aritmetica.extend([12, 10]); // add -> 150
    aritmetica.extend(num_cs(0));
    aritmetica.extend([12, 20]); // put transiente[0]=150
    aritmetica.extend(num_cs(0));
    aritmetica.extend([12, 21]); // get -> 150
    aritmetica.extend(num_cs(0));
    aritmetica.push(21); // rmoveto 150 0
    aritmetica.extend(num_cs(10));
    aritmetica.extend([12, 27]); // dup
    aritmetica.extend([12, 28]); // exch
    aritmetica.push(5); // rlineto 10 10
    aritmetica.extend(num_cs(5));
    aritmetica.extend(num_cs(6));
    aritmetica.extend(num_cs(2));
    aritmetica.extend(num_cs(1));
    aritmetica.extend([12, 30]); // roll
    aritmetica.push(5); // rlineto
    aritmetica.extend(num_cs(7));
    aritmetica.extend(num_cs(8));
    aritmetica.extend(num_cs(1));
    aritmetica.extend(num_cs(2));
    aritmetica.extend([12, 22]); // ifelse -> 7 (1<=2)
    aritmetica.extend(num_cs(0));
    aritmetica.push(5); // rlineto 7 0
    aritmetica.push(14);
    // callsubr com índice calculado: 1 1 add callsubr
    let mut calculado = Vec::new();
    calculado.extend(num_cs(1));
    calculado.extend(num_cs(1));
    calculado.extend([12, 10, 10, 14]);
    // callsubr via dup do literal (-107 = subr 0 com bias 107)
    let mut via_dup = Vec::new();
    via_dup.extend(num_cs(-107));
    via_dup.extend([12, 27, 12, 18, 10, 14]); // dup drop callsubr endchar
    let glifos = vec![
        vec![14u8],
        caminho_simples(100, 0),
        caminho_simples(50, 100),
        seac,
        aritmetica,
        calculado,
        via_dup,
    ];
    let subr0 = {
        let mut cs = Vec::new();
        cs.extend(num_cs(10));
        cs.extend(num_cs(10));
        cs.push(21);
        cs.push(11); // return
        cs
    };
    // Private: Subrs logo depois dele.
    let privado_tamanho = 6usize; // numero_dict(6) + op 19
    let mut privado = numero_dict(privado_tamanho as i32);
    privado.push(19);
    let subrs = index_cff(&[subr0]);
    // Charset próprio formato 0: SIDs de A, acute, Á, resto.
    let charset_proprio = {
        let mut dados = vec![0u8];
        for sid in [34u16, 125, 200, 201, 202, 203] {
            dados.extend_from_slice(&sid.to_be_bytes());
        }
        dados
    };
    let charstrings = index_cff(&glifos);
    let nomes = index_cff(&[b"Teste".to_vec()]);
    let strings = index_cff(&[]);
    let globais = index_cff(&[]);
    // Top DICT com offsets de tamanho fixo (29 + i32).
    let top_tamanho = 6 + 6 + 11;
    let base = 4
        + nomes.len()
        + index_cff(&[vec![0u8; top_tamanho]]).len()
        + strings.len()
        + globais.len();
    let offset_charset = base;
    let offset_charstrings = offset_charset + charset_proprio.len();
    let offset_privado = offset_charstrings + charstrings.len();
    let mut top = Vec::new();
    top.extend(numero_dict(charset_offset.unwrap_or(offset_charset as i32)));
    top.push(15);
    top.extend(numero_dict(offset_charstrings as i32));
    top.push(17);
    top.extend(numero_dict(privado_tamanho as i32));
    top.extend(numero_dict(offset_privado as i32));
    top.push(18);
    assert_eq!(top.len(), top_tamanho);
    let mut cff = vec![1u8, 0, 4, 1];
    cff.extend(nomes);
    cff.extend(index_cff(&[top]));
    cff.extend(strings);
    cff.extend(globais);
    assert_eq!(cff.len(), base);
    cff.extend(charset_proprio);
    cff.extend(charstrings);
    cff.extend(privado);
    cff.extend(subrs);
    // Invólucro SFNT só com a tabela CFF.
    let mut otf = Vec::new();
    otf.extend_from_slice(b"OTTO");
    otf.extend_from_slice(&1u16.to_be_bytes());
    otf.extend_from_slice(&16u16.to_be_bytes());
    otf.extend_from_slice(&0u16.to_be_bytes());
    otf.extend_from_slice(&0u16.to_be_bytes());
    otf.extend_from_slice(b"CFF ");
    otf.extend_from_slice(&0u32.to_be_bytes());
    otf.extend_from_slice(&28u32.to_be_bytes());
    otf.extend_from_slice(&(cff.len() as u32).to_be_bytes());
    otf.extend(cff);
    otf
}

fn subset(otf: &[u8], glifos: &[u16]) -> ResultadoSubset {
    let conjunto: BTreeSet<u16> = glifos.iter().copied().collect();
    subset_fonte::subset_ou_inteira(otf, 0, &conjunto, &[], "Teste", false, false).unwrap()
}

#[test]
fn cff_charset_predefinido_subset() {
    for offset in [0, 1, 2] {
        let otf = otf_sintetico(Some(offset));
        match subset(&otf, &[1, 4]) {
            ResultadoSubset::Subset(s) => {
                assert!(s.mapa_glifo.contains_key(&1));
            }
            ResultadoSubset::Inteira { motivo, .. } => {
                panic!("charset pré-definido {offset} caiu pra inteira: {motivo}")
            }
        }
    }
}

#[test]
fn cff_seac_inclui_base_e_acento() {
    let otf = otf_sintetico(None);
    // Só o Á: base (1) e acento (2) entram junto.
    match subset(&otf, &[3]) {
        ResultadoSubset::Subset(s) => {
            assert!(s.ordem.contains(&1), "base fora: {:?}", s.ordem);
            assert!(s.ordem.contains(&2), "acento fora: {:?}", s.ordem);
            assert!(s.ordem.contains(&3));
        }
        ResultadoSubset::Inteira { motivo, .. } => panic!("seac caiu pra inteira: {motivo}"),
    }
}

#[test]
fn cff_aritmetica_pilha_e_callsubr() {
    let otf = otf_sintetico(None);
    // Aritmética de coordenadas + callsubr via dup: subset.
    match subset(&otf, &[4, 6]) {
        ResultadoSubset::Subset(_) => {}
        ResultadoSubset::Inteira { motivo, .. } => {
            panic!("aritmética caiu pra inteira: {motivo}")
        }
    }
    // Índice de callsubr calculado: inteira sinalizada.
    match subset(&otf, &[5]) {
        ResultadoSubset::Inteira { motivo, .. } => {
            assert!(motivo.contains("calculado"), "motivo: {motivo}");
        }
        ResultadoSubset::Subset(_) => panic!("callsubr calculado não pode subsetar"),
    }
}

// ---------------------------------------------------------------------
// sbix: fonte colorida sintética embute como Type3
// ---------------------------------------------------------------------

fn tabela_sfnt(tabelas: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let total = tabelas.len();
    let mut saida = Vec::new();
    saida.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    saida.extend_from_slice(&(total as u16).to_be_bytes());
    saida.extend_from_slice(&0u16.to_be_bytes());
    saida.extend_from_slice(&0u16.to_be_bytes());
    saida.extend_from_slice(&0u16.to_be_bytes());
    let inicio_dir = saida.len();
    saida.resize(inicio_dir + total * 16, 0);
    let mut registros = Vec::new();
    for (tag, dados) in tabelas {
        while saida.len() % 4 != 0 {
            saida.push(0);
        }
        registros.push((*tag, saida.len(), dados.len()));
        saida.extend_from_slice(dados);
    }
    for (i, (tag, offset, tamanho)) in registros.iter().enumerate() {
        let pos = inicio_dir + i * 16;
        saida[pos..pos + 4].copy_from_slice(*tag);
        saida[pos + 8..pos + 12].copy_from_slice(&(*offset as u32).to_be_bytes());
        saida[pos + 12..pos + 16].copy_from_slice(&(*tamanho as u32).to_be_bytes());
    }
    saida
}

#[test]
fn sbix_embute_como_type3() {
    // PNG 4x4 vermelho.
    let png: Vec<u8> = vec![
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 4, 8, 6,
        0, 0, 0, 169, 241, 158, 126, 0, 0, 0, 18, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240,
        31, 25, 51, 144, 46, 0, 0, 60, 64, 31, 225, 224, 129, 119, 180, 0, 0, 0, 0, 73, 69, 78, 68,
        174, 66, 96, 130,
    ];
    let mut head = vec![0u8; 54];
    head[18..20].copy_from_slice(&1000u16.to_be_bytes());
    let mut hhea = vec![0u8; 36];
    hhea[4..6].copy_from_slice(&800i16.to_be_bytes());
    hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes());
    hhea[34..36].copy_from_slice(&2u16.to_be_bytes());
    let mut maxp = vec![0u8; 6];
    maxp[4..6].copy_from_slice(&2u16.to_be_bytes());
    let mut hmtx = Vec::new();
    for largura in [1000u16, 1000] {
        hmtx.extend_from_slice(&largura.to_be_bytes());
        hmtx.extend_from_slice(&0i16.to_be_bytes());
    }
    // cmap formato 4: U+1F600 não cabe; usa U+E000 -> glifo 1.
    let cmap = {
        let mut sub = Vec::new();
        sub.extend_from_slice(&4u16.to_be_bytes());
        sub.extend_from_slice(&32u16.to_be_bytes());
        sub.extend_from_slice(&0u16.to_be_bytes());
        sub.extend_from_slice(&4u16.to_be_bytes()); // segCountX2
        sub.extend_from_slice(&4u16.to_be_bytes());
        sub.extend_from_slice(&1u16.to_be_bytes());
        sub.extend_from_slice(&0u16.to_be_bytes());
        sub.extend_from_slice(&0xE000u16.to_be_bytes());
        sub.extend_from_slice(&0xFFFFu16.to_be_bytes());
        sub.extend_from_slice(&0u16.to_be_bytes());
        sub.extend_from_slice(&0xE000u16.to_be_bytes());
        sub.extend_from_slice(&0xFFFFu16.to_be_bytes());
        // idDelta: E000 -> 1 (delta = 1-E000), FFFF -> 0
        sub.extend_from_slice(&((1i32 - 0xE000) as i16).to_be_bytes());
        sub.extend_from_slice(&1i16.to_be_bytes());
        sub.extend_from_slice(&0u16.to_be_bytes());
        sub.extend_from_slice(&0u16.to_be_bytes());
        let mut cmap = Vec::new();
        cmap.extend_from_slice(&0u16.to_be_bytes());
        cmap.extend_from_slice(&1u16.to_be_bytes());
        cmap.extend_from_slice(&3u16.to_be_bytes());
        cmap.extend_from_slice(&1u16.to_be_bytes());
        cmap.extend_from_slice(&12u32.to_be_bytes());
        cmap.extend(sub);
        cmap
    };
    // sbix: 1 strike ppem=100, glifo 1 = PNG, glifo 0 vazio.
    let sbix = {
        let registro = {
            let mut r = Vec::new();
            r.extend_from_slice(&0i16.to_be_bytes()); // originOffsetX
            r.extend_from_slice(&0i16.to_be_bytes()); // originOffsetY
            r.extend_from_slice(b"png ");
            r.extend_from_slice(&png);
            r
        };
        let mut sbix = Vec::new();
        sbix.extend_from_slice(&1u16.to_be_bytes()); // version
        sbix.extend_from_slice(&1u16.to_be_bytes()); // flags
        sbix.extend_from_slice(&1u32.to_be_bytes()); // numStrikes
        sbix.extend_from_slice(&12u32.to_be_bytes()); // strike offset
        // strike: ppem, ppi, offsets[3]
        sbix.extend_from_slice(&100u16.to_be_bytes());
        sbix.extend_from_slice(&72u16.to_be_bytes());
        let base_dados = 4 + 12; // ppem/ppi + 3 offsets
        sbix.extend_from_slice(&(base_dados as u32).to_be_bytes());
        sbix.extend_from_slice(&(base_dados as u32).to_be_bytes());
        sbix.extend_from_slice(&((base_dados + registro.len()) as u32).to_be_bytes());
        sbix.extend(registro);
        sbix
    };
    let bytes = tabela_sfnt(&[
        (b"head", head),
        (b"hhea", hhea),
        (b"maxp", maxp),
        (b"hmtx", hmtx),
        (b"cmap", cmap),
        (b"sbix", sbix),
    ]);
    let fonte = fonte_sistema::ler_fonte(bytes, "EmojiTeste".into(), 0)
        .expect("fonte sbix tinha que parsear");
    assert_eq!(fonte.tipo(), subset_fonte::TipoFonte::BitmapCor);
    assert_eq!(fonte.glifo('\u{E000}'), Some(1));
    let mut doc = Document::with_version("1.5");
    let mut tounicode = BTreeMap::new();
    tounicode.insert(1u16, "\u{E000}".to_string());
    let embutida = texto_mundial::embutir_fonte_cor(&mut doc, &fonte, &[1], &tounicode)
        .expect("sbix tinha que embutir como Type3");
    assert!(embutida.mapa_glifo.contains_key(&1));
    assert!(embutida.descricao.contains("subset"));
}

// ---------------------------------------------------------------------
// Quebra igual: reflow mede com a fonte real da cópia/editor
// ---------------------------------------------------------------------

#[test]
fn reflow_mede_com_fonte_real() {
    // Sem Liberation no sistema o teste não prova nada.
    if fonte_sistema::localizar_sistema(Familia::SemSerifa, false, false).is_none() {
        return;
    }
    let formato = Formatacao {
        tamanho: 12.0,
        ..Formatacao::default()
    };
    let fonte = fonte_sistema::localizar_sistema(Familia::SemSerifa, false, false).unwrap();
    let texto = "O preenchimento deste formulário fictício serve para conferir a quebra de linha";
    let esperado: f64 = texto.chars().map(|c| fonte.largura(c)).sum::<f64>() * 12.0;
    let medido = reflow::largura_texto(texto, &formato);
    assert!(
        (medido - esperado).abs() < 0.01,
        "reflow {medido} != fonte real {esperado}"
    );
    // E a quebra respeita o limite de 98% com a medida real.
    for largura in [200.0, 300.0, 483.0] {
        for linha in reflow::quebrar(texto, largura, &formato) {
            assert!(reflow::largura_texto(&linha, &formato) <= largura * 0.98 + 0.01);
        }
    }
}
