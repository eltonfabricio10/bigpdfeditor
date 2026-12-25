//! Motor PDFium: reconhecer e editar o PDF no lugar, com a fonte
//! real de cada trecho (nome, família, peso, cor, tamanho), em vez
//! de reduzir a fonte a três classes genéricas.
//!
//! Biblioteca pura, sem GTK: a interface chama daqui. A libpdfium
//! é carregada em tempo de execução (ver [`ffi`]); sem ela, cada
//! operação devolve erro claro em português e o resto do programa
//! continua de pé.
//!
//! Coordenadas sempre em pontos, origem no canto superior
//! esquerdo da página, igual ao [`crate::modelo`], já com o
//! giro de exibição da página aplicado nas áreas.
//!
//! Editar é no lugar: troca o texto do objeto e regenera o
//! conteúdo da página, preservando fonte, tamanho, cor e posição.
//! Antes de trocar, confere se cada caractere novo existe na fonte
//! do trecho (fonte subset cortada não tem letra que não estava no
//! documento); se faltar alguma, a troca é recusada inteira e os
//! caracteres faltantes voltam pra camada de cima decidir o
//! equivalente e avisar — letra nunca some em silêncio.

mod ffi;
mod leitura;
mod reparo;
mod tipos;

use leitura::{
    Pagina, abrir_bytes, area_do_pdf, area_objeto, nome_da_fonte, sem_etiqueta_subset, texto_campo,
    texto_objeto, trocar_e_reler, validar_trecho,
};

pub use tipos::{
    AreaImagem, Bitmap, CampoFormulario, CorRgba, EdicaoTrecho, ErroTroca, Faltantes, FonteTrecho,
    Permissoes, TipoCampo, Trecho, ajustar_caixinhas, aplicar_fonte_real, linhas_de_trechos,
};

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use crate::modelo::Retangulo;

use ffi::{Ponteiro, Simbolos};

/// A biblioteca PDFium foi encontrada e carregou?
pub fn disponivel() -> bool {
    ffi::simbolos().is_ok()
}

/// De onde a biblioteca foi carregada (diagnóstico).
pub fn origem_biblioteca() -> Option<String> {
    ffi::origem()
}

/// Documento aberto no PDFium. Os bytes ficam guardados: o PDFium
/// lê deles enquanto o documento vive, e a conferência de
/// caracteres usa uma segunda abertura dos mesmos bytes.
pub struct Documento {
    documento: Ponteiro,
    caminho: PathBuf,
    senha: Option<String>,
    bytes: Vec<u8>,
}

// Todo acesso passa pela trava global do módulo ffi, então o
// documento pode atravessar threads e ser lido de várias.
unsafe impl Send for Documento {}
unsafe impl Sync for Documento {}

impl Drop for Documento {
    fn drop(&mut self) {
        let _trava = ffi::travar();
        if let Ok(simbolos) = ffi::simbolos() {
            // SAFETY: documento aberto por nós e fechado uma vez.
            unsafe { (simbolos.FPDF_CloseDocument)(self.documento) };
        }
    }
}

/// Área do objeto com a transformação dos forms pais aplicada
/// aos cantos dos limites (que vêm no espaço do form).
///
/// # Safety
/// Objeto válido, com a trava do PDFium segurada.
unsafe fn area_transformada(
    simbolos: &Simbolos,
    objeto: Ponteiro,
    caixa: (f64, f64),
    matriz_form: (f64, f64, f64, f64, f64, f64),
) -> Retangulo {
    if matriz_form == (1.0, 0.0, 0.0, 1.0, 0.0, 0.0) {
        // SAFETY: objeto válido (quem chama garante).
        return area_objeto(simbolos, objeto, caixa);
    }
    let (mut esq, mut baixo, mut dir, mut topo) = (0f32, 0f32, 0f32, 0f32);
    // SAFETY: objeto válido; ponteiros nossos.
    let ok = unsafe {
        (simbolos.FPDFPageObj_GetBounds)(objeto, &mut esq, &mut baixo, &mut dir, &mut topo)
    };
    if ok == 0 {
        return Retangulo::new(0.0, 0.0, 0.0, 0.0);
    }
    let (a, b, c, d, e, f) = matriz_form;
    let cantos = [(esq, baixo), (esq, topo), (dir, baixo), (dir, topo)].map(|(x, y)| {
        let (x, y) = (x as f64, y as f64);
        (a * x + c * y + e, b * x + d * y + f)
    });
    let xs = cantos.map(|p| p.0);
    let ys = cantos.map(|p| p.1);
    let min = |v: [f64; 4]| v.into_iter().fold(f64::INFINITY, f64::min) as f32;
    let max = |v: [f64; 4]| v.into_iter().fold(f64::NEG_INFINITY, f64::max) as f32;
    area_do_pdf(min(xs), min(ys), max(xs), max(ys), caixa)
}

/// Coleta trechos de um objeto, descendo em Form XObject
/// (tipo 5) com teto de profundidade — form dentro de form
/// existe, form recursivo em arquivo malformado não pode
/// travar o reconhecimento. `matriz_form` é a transformação
/// acumulada dos forms pais (a b c d e f, convenção do PDF):
/// limites do filho vêm no espaço do form — sem aplicar a
/// matriz, o texto da pág. 3 dos Poemas nascia espelhado e
/// fora do lugar — e o tamanho que se vê na folha é fonte ×
/// matriz do objeto × escala dos forms.
///
/// # Safety
/// Objeto, página e página de texto válidos, com a trava do
/// PDFium segurada por quem chama.
#[allow(clippy::too_many_arguments)]
unsafe fn coletar_trechos(
    simbolos: &'static Simbolos,
    aberta: &Pagina,
    caixa: (f64, f64),
    pagina_texto: Ponteiro,
    objeto: Ponteiro,
    pagina: usize,
    indice_topo: usize,
    matriz_form: (f64, f64, f64, f64, f64, f64),
    profundidade: usize,
    trechos: &mut Vec<Trecho>,
) {
    // SAFETY: objeto válido (quem chama garante).
    let tipo = unsafe { (simbolos.FPDFPageObj_GetType)(objeto) };
    if tipo == 5 {
        // Form: desce nos filhos com a escala da matriz dele.
        let (Some(contar), Some(pegar)) = (
            simbolos.FPDFFormObj_CountObjects,
            simbolos.FPDFFormObj_GetObject,
        ) else {
            return;
        };
        if profundidade >= 8 {
            return;
        }
        let mut matriz = ffi::MatrizPdf::default();
        // SAFETY: objeto válido.
        let propria = if unsafe { (simbolos.FPDFPageObj_GetMatrix)(objeto, &mut matriz) } != 0 {
            (
                matriz.a as f64,
                matriz.b as f64,
                matriz.c as f64,
                matriz.d as f64,
                matriz.e as f64,
                matriz.f as f64,
            )
        } else {
            (1.0, 0.0, 0.0, 1.0, 0.0, 0.0)
        };
        // Página = pai ∘ este form.
        let (pa, pb, pc, pd, pe, pf) = matriz_form;
        let (a, b, c, d, e, f) = propria;
        let acumulada = (
            pa * a + pc * b,
            pb * a + pd * b,
            pa * c + pc * d,
            pb * c + pd * d,
            pa * e + pc * f + pe,
            pb * e + pd * f + pf,
        );
        // SAFETY: form válido; filhos pertencem ao form.
        let total = unsafe { contar(objeto) }.max(0);
        for i in 0..total {
            // SAFETY: form válido, índice dentro da contagem.
            let filho = unsafe { pegar(objeto, i) };
            if filho.is_null() {
                continue;
            }
            // SAFETY: filho válido enquanto a página vive.
            unsafe {
                coletar_trechos(
                    simbolos,
                    aberta,
                    caixa,
                    pagina_texto,
                    filho,
                    pagina,
                    indice_topo,
                    acumulada,
                    profundidade + 1,
                    trechos,
                );
            }
        }
        return;
    }
    if tipo != 1 {
        return; // 1 = texto
    }
    // SAFETY: objeto de texto válido.
    unsafe {
        let fonte = (simbolos.FPDFTextObj_GetFont)(objeto);
        let nome_completo = nome_da_fonte(simbolos, fonte, simbolos.FPDFFont_GetBaseFontName);
        let familia = nome_da_fonte(simbolos, fonte, simbolos.FPDFFont_GetFamilyName);
        let (embutida, peso) = if fonte.is_null() {
            (false, -1)
        } else {
            (
                (simbolos.FPDFFont_GetIsEmbedded)(fonte) != 0,
                (simbolos.FPDFFont_GetWeight)(fonte),
            )
        };
        let mut tamanho = 0f32;
        (simbolos.FPDFTextObj_GetFontSize)(objeto, &mut tamanho);
        // Tamanho que se vê na folha: fonte nominal vezes a
        // escala vertical da matriz do objeto (e dos forms
        // pais). Arquivo real guarda fonte 24 com matriz 0,5
        // (desenha 12) e o editor abria em 24 — aumentava ao
        // clicar.
        let mut matriz = ffi::MatrizPdf::default();
        if (simbolos.FPDFPageObj_GetMatrix)(objeto, &mut matriz) != 0 {
            let escala = (matriz.c * matriz.c + matriz.d * matriz.d).sqrt();
            if escala > 0.01 && (escala - 1.0).abs() > 0.001 {
                tamanho *= escala;
            }
        }
        let escala_form =
            (matriz_form.2 * matriz_form.2 + matriz_form.3 * matriz_form.3).sqrt() as f32;
        if escala_form > 0.01 {
            tamanho *= escala_form;
        }
        let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 255u32);
        let cor =
            if (simbolos.FPDFPageObj_GetFillColor)(objeto, &mut r, &mut g, &mut b, &mut a) != 0 {
                CorRgba {
                    r: r.min(255) as u8,
                    g: g.min(255) as u8,
                    b: b.min(255) as u8,
                    a: a.min(255) as u8,
                }
            } else {
                CorRgba {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 255,
                }
            };
        // Tr 3 (invisível) e Tr 7 (só recorte) são a camada
        // OCR; alfa zero também não se vê.
        let modo = simbolos
            .FPDFTextObj_GetTextRenderMode
            .map(|ler| ler(objeto))
            .unwrap_or(-1);
        trechos.push(Trecho {
            pagina,
            indice_objeto: indice_topo,
            texto: texto_objeto(simbolos, objeto, pagina_texto),
            fonte: FonteTrecho {
                nome: sem_etiqueta_subset(&nome_completo).to_string(),
                nome_completo,
                familia,
                embutida,
                peso,
            },
            tamanho: tamanho as f64,
            cor,
            area: aberta.area_exibida(area_transformada(simbolos, objeto, caixa, matriz_form)),
            invisivel: matches!(modo, 3 | 7) || cor.a == 0,
        });
    }
}

impl Documento {
    /// Abre o PDF do caminho, com senha se tiver. Não altera o arquivo.
    pub fn abrir(caminho: &Path, senha: Option<&str>) -> Result<Documento, String> {
        let bytes = std::fs::read(caminho)
            .map_err(|erro| format!("Não consegui ler {}: {erro}.", caminho.display()))?;
        let _trava = ffi::travar();
        let simbolos = ffi::simbolos()?;
        let documento = abrir_bytes(simbolos, &bytes, senha, caminho)?;
        Ok(Documento {
            documento,
            caminho: caminho.to_path_buf(),
            senha: senha.map(str::to_string),
            bytes,
        })
    }

    pub fn caminho(&self) -> &Path {
        &self.caminho
    }

    pub fn numero_paginas(&self) -> usize {
        let _trava = ffi::travar();
        match ffi::simbolos() {
            // SAFETY: documento válido enquanto `self` vive.
            Ok(simbolos) => {
                (unsafe { (simbolos.FPDF_GetPageCount)(self.documento) }).max(0) as usize
            }
            Err(_) => 0,
        }
    }

    /// Tamanho da página em pontos (largura, altura), como exibida.
    pub fn tamanho_pagina(&self, pagina: usize) -> Result<(f64, f64), String> {
        let _trava = ffi::travar();
        let simbolos = ffi::simbolos()?;
        let aberta = Pagina::abrir(simbolos, self.documento, pagina)?;
        // SAFETY: página válida.
        let largura = unsafe { (simbolos.FPDF_GetPageWidth)(aberta.pagina) };
        Ok((largura, aberta.altura()))
    }

    pub fn permissoes(&self) -> Permissoes {
        let _trava = ffi::travar();
        let brutas = match ffi::simbolos() {
            // SAFETY: documento válido enquanto `self` vive.
            Ok(simbolos) => {
                (unsafe { (simbolos.FPDF_GetDocUserPermissions)(self.documento) }) as u32
            }
            Err(_) => 0,
        };
        // Bits da tabela de permissões do PDF (referência 1.7, 3.5.2).
        Permissoes {
            imprimir: brutas & 0x04 != 0,
            modificar: brutas & 0x08 != 0,
            copiar: brutas & 0x10 != 0,
            preencher: brutas & (0x20 | 0x100) != 0,
            brutas,
        }
    }

    /// Renderiza a página no tamanho pedido (pixels), fundo branco,
    /// com anotações/formulário desenhados.
    pub fn renderizar(&self, pagina: usize, largura: u32, altura: u32) -> Result<Bitmap, String> {
        if largura == 0 || altura == 0 || largura > 20_000 || altura > 20_000 {
            return Err("Tamanho de renderização inválido.".to_string());
        }
        let _trava = ffi::travar();
        let simbolos = ffi::simbolos()?;
        let aberta = Pagina::abrir(simbolos, self.documento, pagina)?;
        // SAFETY: dimensões conferidas; formato 4 = BGRA.
        let bitmap = unsafe {
            (simbolos.FPDFBitmap_CreateEx)(
                largura as i32,
                altura as i32,
                4,
                std::ptr::null_mut(),
                0,
            )
        };
        if bitmap.is_null() {
            return Err("Não consegui preparar a imagem da página.".to_string());
        }
        // SAFETY: bitmap válido; fundo branco opaco, depois a página.
        unsafe {
            (simbolos.FPDFBitmap_FillRect)(
                bitmap,
                0,
                0,
                largura as i32,
                altura as i32,
                0xFFFF_FFFF,
            );
            // 0x01 = desenhar anotações (valor de campo aparece).
            (simbolos.FPDF_RenderPageBitmap)(
                bitmap,
                aberta.pagina,
                0,
                0,
                largura as i32,
                altura as i32,
                0,
                0x01,
            );
        }
        // SAFETY: buffer e stride do bitmap válido; copiamos antes
        // de destruir.
        let (stride, bgra) = unsafe {
            let stride = (simbolos.FPDFBitmap_GetStride)(bitmap).max(0) as usize;
            let buffer = (simbolos.FPDFBitmap_GetBuffer)(bitmap) as *const u8;
            let bgra = if buffer.is_null() || stride == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(buffer, stride * altura as usize).to_vec()
            };
            (stride, bgra)
        };
        // SAFETY: bitmap nosso, destruído uma vez.
        unsafe { (simbolos.FPDFBitmap_Destroy)(bitmap) };
        if bgra.is_empty() {
            return Err("A renderização da página veio vazia.".to_string());
        }
        Ok(Bitmap {
            largura,
            altura,
            stride,
            bgra,
        })
    }

    /// Todos os trechos de texto da página, na ordem dos objetos.
    /// Desce em Form XObject: e-book gerado embrulha a página
    /// inteira num form e, sem descer, o texto visível não
    /// reconhecia — clique morto na folha (Poemas, pág. 3).
    /// O índice guardado é o do objeto de topo (o form): a
    /// troca simples no lugar recusa form e o salvar cai pro
    /// escritor atual, que limpa o texto do form em clone.
    pub fn trechos(&self, pagina: usize) -> Result<Vec<Trecho>, String> {
        let _trava = ffi::travar();
        let simbolos = ffi::simbolos()?;
        let aberta = Pagina::abrir(simbolos, self.documento, pagina)?;
        let caixa = aberta.caixa_exibicao();
        // SAFETY: página válida.
        let pagina_texto = unsafe { (simbolos.FPDFText_LoadPage)(aberta.pagina) };
        if pagina_texto.is_null() {
            return Err(format!("O texto da página {} não abriu.", pagina + 1));
        }
        let mut trechos = Vec::new();
        // SAFETY: página e página de texto válidas durante o laço;
        // objetos pertencem à página, não se fecham um a um.
        unsafe {
            let total = (simbolos.FPDFPage_CountObjects)(aberta.pagina).max(0);
            for indice in 0..total {
                let objeto = (simbolos.FPDFPage_GetObject)(aberta.pagina, indice);
                if objeto.is_null() {
                    continue;
                }
                coletar_trechos(
                    simbolos,
                    &aberta,
                    caixa,
                    pagina_texto,
                    objeto,
                    pagina,
                    indice as usize,
                    (1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
                    0,
                    &mut trechos,
                );
            }
            (simbolos.FPDFText_ClosePage)(pagina_texto);
        }
        // CID sem ToUnicode volta como controle (o I quadrado do
        // currículo OnlyOffice): recupera a letra do glifo.
        reparo::reparar_textos(&mut trechos, &self.caminho, self.senha.as_deref());
        Ok(trechos)
    }

    /// Áreas das imagens da página, na ordem dos objetos.
    pub fn imagens(&self, pagina: usize) -> Result<Vec<AreaImagem>, String> {
        let _trava = ffi::travar();
        let simbolos = ffi::simbolos()?;
        let aberta = Pagina::abrir(simbolos, self.documento, pagina)?;
        let caixa = aberta.caixa_exibicao();
        let mut imagens = Vec::new();
        // SAFETY: página válida durante o laço.
        unsafe {
            let total = (simbolos.FPDFPage_CountObjects)(aberta.pagina).max(0);
            for indice in 0..total {
                let objeto = (simbolos.FPDFPage_GetObject)(aberta.pagina, indice);
                if objeto.is_null() || (simbolos.FPDFPageObj_GetType)(objeto) != 3 {
                    continue; // 3 = imagem
                }
                imagens.push(AreaImagem {
                    pagina,
                    indice_objeto: indice as usize,
                    area: aberta.area_exibida(area_objeto(simbolos, objeto, caixa)),
                });
            }
        }
        Ok(imagens)
    }

    /// Pixels puros do objeto de imagem cuja área exibida casa
    /// com `area` (RGBA, linhas de cima pra baixo). É o objeto
    /// sozinho, sem o que está desenhado por cima dele na
    /// página: recortar a página renderizada assava a imagem
    /// da frente dentro da de trás, e mexer na de trás levava
    /// (ou apagava) a da frente junto.
    pub fn pixels_imagem(
        &self,
        pagina: usize,
        area: Retangulo,
    ) -> Result<Option<(u32, u32, Vec<u8>)>, String> {
        let _trava = ffi::travar();
        let simbolos = ffi::simbolos()?;
        let aberta = Pagina::abrir(simbolos, self.documento, pagina)?;
        let caixa = aberta.caixa_exibicao();
        // SAFETY: página válida durante o laço; bitmap do objeto
        // é nosso e destruído uma vez depois de copiado.
        unsafe {
            let total = (simbolos.FPDFPage_CountObjects)(aberta.pagina).max(0);
            for indice in 0..total {
                let objeto = (simbolos.FPDFPage_GetObject)(aberta.pagina, indice);
                if objeto.is_null() || (simbolos.FPDFPageObj_GetType)(objeto) != 3 {
                    continue; // 3 = imagem
                }
                let area_objeto = aberta.area_exibida(area_objeto(simbolos, objeto, caixa));
                let casa = (area_objeto.x - area.x).abs() < 2.0
                    && (area_objeto.y - area.y).abs() < 2.0
                    && (area_objeto.largura - area.largura).abs() < 2.0
                    && (area_objeto.altura - area.altura).abs() < 2.0;
                if !casa {
                    continue;
                }
                let bitmap = (simbolos.FPDFImageObj_GetBitmap)(objeto);
                if bitmap.is_null() {
                    return Ok(None);
                }
                let largura = (simbolos.FPDFBitmap_GetWidth)(bitmap).max(0) as u32;
                let altura = (simbolos.FPDFBitmap_GetHeight)(bitmap).max(0) as u32;
                let formato = (simbolos.FPDFBitmap_GetFormat)(bitmap);
                let stride = (simbolos.FPDFBitmap_GetStride)(bitmap).max(0) as usize;
                let buffer = (simbolos.FPDFBitmap_GetBuffer)(bitmap) as *const u8;
                let resultado = if largura == 0 || altura == 0 || buffer.is_null() {
                    None
                } else {
                    // Teto de 3000 px no lado maior (amostra o
                    // vizinho): foto gigante não precisa de mais
                    // pra mover/cortar, e a cópia já reduz a
                    // ~300 dpi do tamanho posto.
                    let passo = ((largura.max(altura) as f64) / 3000.0).ceil().max(1.0) as u32;
                    let (largura_saida, altura_saida) =
                        (largura.div_ceil(passo), altura.div_ceil(passo));
                    let dados = std::slice::from_raw_parts(buffer, stride * altura as usize);
                    let mut rgba = Vec::with_capacity((largura_saida * altura_saida * 4) as usize);
                    for y in (0..altura).step_by(passo as usize) {
                        for x in (0..largura).step_by(passo as usize) {
                            let pixel = match formato {
                                // 1 = cinza, 2 = BGR, 3 = BGRx, 4 = BGRA
                                1 => {
                                    let v = dados[y as usize * stride + x as usize];
                                    [v, v, v, 255]
                                }
                                2 => {
                                    let o = y as usize * stride + x as usize * 3;
                                    [dados[o + 2], dados[o + 1], dados[o], 255]
                                }
                                3 => {
                                    let o = y as usize * stride + x as usize * 4;
                                    [dados[o + 2], dados[o + 1], dados[o], 255]
                                }
                                _ => {
                                    let o = y as usize * stride + x as usize * 4;
                                    [dados[o + 2], dados[o + 1], dados[o], dados[o + 3]]
                                }
                            };
                            rgba.extend_from_slice(&pixel);
                        }
                    }
                    Some((largura_saida, altura_saida, rgba))
                };
                (simbolos.FPDFBitmap_Destroy)(bitmap);
                return Ok(resultado);
            }
        }
        Ok(None)
    }

    /// Campos AcroForm da página (vazio se o PDF não tem formulário).
    pub fn campos_formulario(&self, pagina: usize) -> Result<Vec<CampoFormulario>, String> {
        let _trava = ffi::travar();
        let simbolos = ffi::simbolos()?;
        let aberta = Pagina::abrir(simbolos, self.documento, pagina)?;
        let caixa = aberta.caixa_exibicao();

        // Ambiente de formulário com callbacks vazios: só lemos os
        // campos, não executamos ação nem JavaScript do documento.
        extern "C" fn nao_faz_nada() -> i32 {
            0
        }
        let mut info = [0usize; 64];
        info[0] = 1; // versão 1 da interface, no campo inicial
        for vaga in info.iter_mut().skip(1) {
            *vaga = nao_faz_nada as *const () as usize;
        }
        // SAFETY: documento válido; `info` vive até sair do ambiente.
        let formulario = unsafe {
            (simbolos.FPDFDOC_InitFormFillEnvironment)(
                self.documento,
                info.as_mut_ptr() as *mut c_void,
            )
        };
        if formulario.is_null() {
            return Ok(Vec::new());
        }
        let mut campos = Vec::new();
        // SAFETY: página, formulário e anotações válidos no laço;
        // cada anotação é fechada depois de lida.
        unsafe {
            (simbolos.FORM_OnAfterLoadPage)(aberta.pagina, formulario);
            let total = (simbolos.FPDFPage_GetAnnotCount)(aberta.pagina).max(0);
            for indice in 0..total {
                let anotacao = (simbolos.FPDFPage_GetAnnot)(aberta.pagina, indice);
                if anotacao.is_null() {
                    continue;
                }
                // 20 = widget, a anotação de campo de formulário.
                if (simbolos.FPDFAnnot_GetSubtype)(anotacao) == 20 {
                    let tipo = match (simbolos.FPDFAnnot_GetFormFieldType)(formulario, anotacao) {
                        1 => TipoCampo::Botao,
                        2 => TipoCampo::CaixaMarcacao,
                        3 => TipoCampo::Radio,
                        4 => TipoCampo::Combo,
                        5 => TipoCampo::Lista,
                        6 => TipoCampo::Texto,
                        7 => TipoCampo::Assinatura,
                        outro => TipoCampo::Desconhecido(outro),
                    };
                    let flags = (simbolos.FPDFAnnot_GetFormFieldFlags)(formulario, anotacao);
                    let mut retangulo = ffi::RetanguloPdf {
                        esquerda: 0.0,
                        topo: 0.0,
                        direita: 0.0,
                        baixo: 0.0,
                    };
                    let area = if (simbolos.FPDFAnnot_GetRect)(anotacao, &mut retangulo) != 0 {
                        aberta.area_exibida(area_do_pdf(
                            retangulo.esquerda,
                            retangulo.baixo,
                            retangulo.direita,
                            retangulo.topo,
                            caixa,
                        ))
                    } else {
                        Retangulo::new(0.0, 0.0, 0.0, 0.0)
                    };
                    campos.push(CampoFormulario {
                        pagina,
                        nome: texto_campo(
                            simbolos.FPDFAnnot_GetFormFieldName,
                            formulario,
                            anotacao,
                        ),
                        tipo,
                        valor: texto_campo(
                            simbolos.FPDFAnnot_GetFormFieldValue,
                            formulario,
                            anotacao,
                        ),
                        area,
                        somente_leitura: flags & 1 != 0,
                    });
                }
                (simbolos.FPDFPage_CloseAnnot)(anotacao);
            }
            (simbolos.FORM_OnBeforeClosePage)(aberta.pagina, formulario);
            (simbolos.FPDFDOC_ExitFormFillEnvironment)(formulario);
        }
        Ok(campos)
    }

    /// Confere, sem tocar neste documento, se o texto novo de cada
    /// edição cabe na fonte do trecho. Devolve só as edições com
    /// caractere faltante.
    ///
    /// A conferência é empírica de propósito: `FPDFFont_GetGlyphWidth`
    /// devolve largura de reserva pra letra que a fonte subset não
    /// tem, então não prova nada. Aqui a troca é feita numa segunda
    /// abertura dos mesmos bytes e o texto é relido: o que não
    /// volta igual é o que sumiria ou viraria outra letra na cópia.
    pub fn conferir_caracteres(&self, edicoes: &[EdicaoTrecho]) -> Result<Vec<Faltantes>, String> {
        let _trava = ffi::travar();
        let simbolos = ffi::simbolos()?;
        self.conferir_com_trava(simbolos, edicoes)
    }

    fn conferir_com_trava(
        &self,
        simbolos: &'static Simbolos,
        edicoes: &[EdicaoTrecho],
    ) -> Result<Vec<Faltantes>, String> {
        let prova = abrir_bytes(simbolos, &self.bytes, self.senha.as_deref(), &self.caminho)?;
        let resultado = (|| {
            let mut faltantes = Vec::new();
            for edicao in edicoes {
                let relido = trocar_e_reler(simbolos, prova, edicao)?;
                let mut caracteres: Vec<char> = Vec::new();
                for caractere in edicao.novo_texto.chars() {
                    if !relido.contains(caractere) && !caracteres.contains(&caractere) {
                        caracteres.push(caractere);
                    }
                }
                if !caracteres.is_empty() {
                    faltantes.push(Faltantes {
                        pagina: edicao.pagina,
                        indice_objeto: edicao.indice_objeto,
                        caracteres,
                    });
                }
            }
            Ok(faltantes)
        })();
        // SAFETY: documento de prova nosso, fechado uma vez; os
        // bytes dele são os de `self`, que vive mais que a chamada.
        unsafe { (simbolos.FPDF_CloseDocument)(prova) };
        resultado
    }

    /// Troca o texto dos trechos no lugar, preservando fonte,
    /// tamanho, cor e posição de cada um. Se algum caractere novo
    /// não existir na fonte do trecho, nada é trocado e os
    /// faltantes voltam em [`ErroTroca::FaltamCaracteres`].
    /// O arquivo original não é tocado: use [`Documento::salvar_copia`].
    pub fn trocar_textos(&mut self, edicoes: &[EdicaoTrecho]) -> Result<(), ErroTroca> {
        let _trava = ffi::travar();
        let simbolos = ffi::simbolos().map_err(ErroTroca::Falha)?;
        let faltantes = self
            .conferir_com_trava(simbolos, edicoes)
            .map_err(ErroTroca::Falha)?;
        if !faltantes.is_empty() {
            return Err(ErroTroca::FaltamCaracteres(faltantes));
        }
        // Valida todos os endereços antes de mexer em qualquer um,
        // pra troca não ficar pela metade por índice errado.
        for edicao in edicoes {
            validar_trecho(simbolos, self.documento, edicao).map_err(ErroTroca::Falha)?;
        }
        // Agrupa por página e mantém a página aberta até gerar o
        // conteúdo: fechar entre o SetText e o GenerateContent
        // perde a troca.
        let mut paginas: Vec<usize> = Vec::new();
        for edicao in edicoes {
            if !paginas.contains(&edicao.pagina) {
                paginas.push(edicao.pagina);
            }
        }
        for pagina in paginas {
            let aberta =
                Pagina::abrir(simbolos, self.documento, pagina).map_err(ErroTroca::Falha)?;
            for edicao in edicoes.iter().filter(|e| e.pagina == pagina) {
                // SAFETY: página válida; objeto conferido acima.
                unsafe {
                    let objeto =
                        (simbolos.FPDFPage_GetObject)(aberta.pagina, edicao.indice_objeto as i32);
                    let texto_utf16: Vec<u16> = edicao
                        .novo_texto
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect();
                    if (simbolos.FPDFText_SetText)(objeto, texto_utf16.as_ptr()) == 0 {
                        return Err(ErroTroca::Falha(format!(
                            "Não consegui trocar o texto do trecho {} da página {}.",
                            edicao.indice_objeto,
                            edicao.pagina + 1
                        )));
                    }
                }
            }
            // SAFETY: mesma página aberta das trocas acima.
            let ok = unsafe { (simbolos.FPDFPage_GenerateContent)(aberta.pagina) };
            if ok == 0 {
                return Err(ErroTroca::Falha(format!(
                    "Não consegui regenerar o conteúdo da página {}.",
                    pagina + 1
                )));
            }
        }
        Ok(())
    }

    /// Bytes da cópia com as trocas feitas. O original nunca é
    /// sobrescrito por aqui.
    pub fn salvar_copia_bytes(&self) -> Result<Vec<u8>, String> {
        let _trava = ffi::travar();
        let simbolos = ffi::simbolos()?;
        extern "C" fn escrever(
            escritor: *mut ffi::Escritor,
            dados: *const c_void,
            tamanho: std::ffi::c_ulong,
        ) -> ffi::Bool {
            // SAFETY: o PDFium chama com o nosso Escritor e um
            // bloco válido de `tamanho` bytes.
            unsafe {
                let destino = &mut *(*escritor).dados;
                let bloco = std::slice::from_raw_parts(dados as *const u8, tamanho as usize);
                destino.extend_from_slice(bloco);
            }
            1
        }
        let mut dados: Vec<u8> = Vec::new();
        let mut escritor = ffi::Escritor {
            versao: 1,
            escrever,
            dados: &mut dados,
        };
        // SAFETY: documento válido; escritor e dados vivem na chamada.
        let ok = unsafe { (simbolos.FPDF_SaveAsCopy)(self.documento, &mut escritor, 0) };
        if ok == 0 || dados.is_empty() {
            return Err("Não consegui gerar a cópia do PDF.".to_string());
        }
        Ok(dados)
    }

    /// Salva a cópia no caminho dado. Recusa sobrescrever o
    /// arquivo original aberto.
    pub fn salvar_copia(&self, destino: &Path) -> Result<(), String> {
        let mesmo = crate::arquivo::mesmo_arquivo(destino, &self.caminho);
        if mesmo {
            return Err(
                "A cópia não pode sobrescrever o arquivo original. Escolha outro nome.".to_string(),
            );
        }
        let dados = self.salvar_copia_bytes()?;
        crate::arquivo::gravar_atomico(destino, &dados, 0o600)
            .map_err(|erro| format!("Não consegui salvar {}: {erro}.", destino.display()))
    }
}
