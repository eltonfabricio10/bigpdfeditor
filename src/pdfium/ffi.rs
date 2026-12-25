//! FFI próprio com a libpdfium, carregada em tempo de execução
//! (dlopen/dlsym), sem crate nova e sem ligar na compilação: o
//! programa abre mesmo sem a biblioteca, e quem chama recebe erro
//! claro em português quando ela falta.
//!
//! Onde procura, nesta ordem:
//! 1. `$BIGPDFEDITOR_PDFIUM` (caminho do arquivo `.so`);
//! 2. ao lado do executável (`libpdfium.so`);
//! 3. `../lib/bigpdfeditor/libpdfium.so` a partir do executável;
//! 4. `/usr/lib/bigpdfeditor/libpdfium.so`;
//! 5. `libpdfium.so` do sistema (busca do carregador dinâmico).
//!
//! A biblioteca é carregada uma vez e nunca descarregada. O PDFium
//! não é thread-safe: toda chamada passa pela trava global daqui,
//! então a camada de cima pode chamar de qualquer thread.

use std::ffi::{CString, c_char, c_int, c_ulong, c_void};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

pub type Ponteiro = *mut c_void;
pub type Bool = c_int;

/// FS_MATRIX do PDFium (a b c d e f).
#[repr(C)]
#[derive(Default)]
pub struct MatrizPdf {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

#[repr(C)]
pub struct RetanguloPdf {
    pub esquerda: f32,
    pub topo: f32,
    pub direita: f32,
    pub baixo: f32,
}

/// Estrutura de escrita do `FPDF_SaveAsCopy`. O PDFium só conhece
/// os dois primeiros campos; o terceiro é nosso, alcançado pelo
/// ponteiro que ele devolve ao callback.
#[repr(C)]
pub struct Escritor {
    pub versao: c_int,
    pub escrever: unsafe extern "C" fn(*mut Escritor, *const c_void, c_ulong) -> Bool,
    pub dados: *mut Vec<u8>,
}

macro_rules! simbolos {
    ($($nome:ident: $tipo:ty),* $(,)?) => {
        #[allow(non_snake_case, clippy::type_complexity)]
        pub struct Simbolos {
            $(pub $nome: $tipo,)*
            /// Opcional: modo de renderização do texto (Tr 3/7 =
            /// invisível, camada OCR). Biblioteca antiga sem o
            /// símbolo não derruba o resto; sem ele, invisível
            /// só se detecta pelo alfa zero da cor.
            pub FPDFTextObj_GetTextRenderMode:
                Option<unsafe extern "C" fn(Ponteiro) -> c_int>,
            /// Opcional: caixa de exibição da página
            /// (interseção MediaBox∩CropBox). Sem ela, página
            /// com CropBox deslocado nasce com área fora da
            /// folha e clicar não acerta o texto visível.
            pub FPDF_GetPageBoundingBox:
                Option<unsafe extern "C" fn(Ponteiro, *mut RetanguloPdf) -> Bool>,
            /// Opcionais: filhos de Form XObject. Sem eles, texto
            /// dentro de form (página inteira embrulhada, comum
            /// em e-book gerado por Cairo) não reconhece e o
            /// clique morre na folha.
            pub FPDFFormObj_CountObjects:
                Option<unsafe extern "C" fn(Ponteiro) -> c_int>,
            pub FPDFFormObj_GetObject:
                Option<unsafe extern "C" fn(Ponteiro, c_int) -> Ponteiro>,
            /// Opcional: flags declaradas da fonte
            /// (FPDFFont_GetFlags). Sem ela, itálico e classe
            /// serif/mono caem no chute pelo nome; com ela,
            /// vem do próprio PDF. (GetItalicAngle desta lib
            /// derruba o processo — provado 2026-12-25, fora.)
            pub FPDFFont_GetFlags: Option<unsafe extern "C" fn(Ponteiro) -> c_int>,
            /// Opcional: modo de desenho do caminho (preenche?
            /// traça?). Sem ela, caminho só-traço contaria como
            /// cobertura opaca e apagaria texto visível.
            pub FPDFPath_GetDrawMode:
                Option<unsafe extern "C" fn(Ponteiro, *mut c_int, *mut Bool) -> Bool>,
        }

        impl Simbolos {
            fn carregar(biblioteca: Ponteiro) -> Result<Simbolos, String> {
                // SAFETY: cada símbolo é resolvido pelo nome exato da
                // API pública do PDFium e transmutado pro tipo que os
                // cabeçalhos oficiais declaram.
                unsafe {
                    Ok(Simbolos {
                        $($nome: {
                            let nome_c = CString::new(stringify!($nome)).unwrap();
                            let endereco = dlsym(biblioteca, nome_c.as_ptr());
                            if endereco.is_null() {
                                return Err(format!(
                                    "A biblioteca PDFium encontrada não tem a função {}. \
                                     Ela pode ser de uma versão antiga demais.",
                                    stringify!($nome)
                                ));
                            }
                            std::mem::transmute_copy(&endereco)
                        },)*
                        FPDFTextObj_GetTextRenderMode: {
                            let nome_c =
                                CString::new("FPDFTextObj_GetTextRenderMode").unwrap();
                            let endereco = dlsym(biblioteca, nome_c.as_ptr());
                            if endereco.is_null() {
                                None
                            } else {
                                Some(std::mem::transmute_copy(&endereco))
                            }
                        },
                        FPDF_GetPageBoundingBox: {
                            let nome_c =
                                CString::new("FPDF_GetPageBoundingBox").unwrap();
                            let endereco = dlsym(biblioteca, nome_c.as_ptr());
                            if endereco.is_null() {
                                None
                            } else {
                                Some(std::mem::transmute_copy(&endereco))
                            }
                        },
                        FPDFFormObj_CountObjects: {
                            let nome_c =
                                CString::new("FPDFFormObj_CountObjects").unwrap();
                            let endereco = dlsym(biblioteca, nome_c.as_ptr());
                            if endereco.is_null() {
                                None
                            } else {
                                Some(std::mem::transmute_copy(&endereco))
                            }
                        },
                        FPDFFormObj_GetObject: {
                            let nome_c =
                                CString::new("FPDFFormObj_GetObject").unwrap();
                            let endereco = dlsym(biblioteca, nome_c.as_ptr());
                            if endereco.is_null() {
                                None
                            } else {
                                Some(std::mem::transmute_copy(&endereco))
                            }
                        },
                        FPDFFont_GetFlags: {
                            let nome_c =
                                CString::new("FPDFFont_GetFlags").unwrap();
                            let endereco = dlsym(biblioteca, nome_c.as_ptr());
                            if endereco.is_null() {
                                None
                            } else {
                                Some(std::mem::transmute_copy(&endereco))
                            }
                        },
                        FPDFPath_GetDrawMode: {
                            let nome_c =
                                CString::new("FPDFPath_GetDrawMode").unwrap();
                            let endereco = dlsym(biblioteca, nome_c.as_ptr());
                            if endereco.is_null() {
                                None
                            } else {
                                Some(std::mem::transmute_copy(&endereco))
                            }
                        },
                    })
                }
            }
        }
    };
}

simbolos! {
    FPDF_InitLibrary: unsafe extern "C" fn(),
    FPDF_LoadMemDocument: unsafe extern "C" fn(*const c_void, c_int, *const c_char) -> Ponteiro,
    FPDF_CloseDocument: unsafe extern "C" fn(Ponteiro),
    FPDF_GetLastError: unsafe extern "C" fn() -> c_ulong,
    FPDF_GetPageCount: unsafe extern "C" fn(Ponteiro) -> c_int,
    FPDF_GetDocUserPermissions: unsafe extern "C" fn(Ponteiro) -> c_ulong,
    FPDF_LoadPage: unsafe extern "C" fn(Ponteiro, c_int) -> Ponteiro,
    FPDF_ClosePage: unsafe extern "C" fn(Ponteiro),
    FPDF_GetPageWidth: unsafe extern "C" fn(Ponteiro) -> f64,
    FPDF_GetPageHeight: unsafe extern "C" fn(Ponteiro) -> f64,
    FPDFPage_GetRotation: unsafe extern "C" fn(Ponteiro) -> c_int,
    FPDFText_LoadPage: unsafe extern "C" fn(Ponteiro) -> Ponteiro,
    FPDFText_ClosePage: unsafe extern "C" fn(Ponteiro),
    FPDFPage_CountObjects: unsafe extern "C" fn(Ponteiro) -> c_int,
    FPDFPage_GetObject: unsafe extern "C" fn(Ponteiro, c_int) -> Ponteiro,
    FPDFPageObj_GetType: unsafe extern "C" fn(Ponteiro) -> c_int,
    FPDFPageObj_GetBounds: unsafe extern "C" fn(Ponteiro, *mut f32, *mut f32, *mut f32, *mut f32) -> Bool,
    FPDFPageObj_GetFillColor: unsafe extern "C" fn(Ponteiro, *mut u32, *mut u32, *mut u32, *mut u32) -> Bool,
    FPDFTextObj_GetText: unsafe extern "C" fn(Ponteiro, Ponteiro, *mut u16, c_int) -> c_int,
    FPDFTextObj_GetFont: unsafe extern "C" fn(Ponteiro) -> Ponteiro,
    FPDFTextObj_GetFontSize: unsafe extern "C" fn(Ponteiro, *mut f32) -> Bool,
    FPDFPageObj_GetMatrix: unsafe extern "C" fn(Ponteiro, *mut MatrizPdf) -> Bool,
    FPDFFont_GetBaseFontName: unsafe extern "C" fn(Ponteiro, *mut c_char, c_ulong) -> c_ulong,
    FPDFFont_GetFamilyName: unsafe extern "C" fn(Ponteiro, *mut c_char, c_ulong) -> c_ulong,
    FPDFFont_GetIsEmbedded: unsafe extern "C" fn(Ponteiro) -> c_int,
    FPDFFont_GetWeight: unsafe extern "C" fn(Ponteiro) -> c_int,
    FPDFText_SetText: unsafe extern "C" fn(Ponteiro, *const u16) -> Bool,
    FPDFPage_GenerateContent: unsafe extern "C" fn(Ponteiro) -> Bool,
    FPDF_SaveAsCopy: unsafe extern "C" fn(Ponteiro, *mut Escritor, u32) -> Bool,
    FPDFBitmap_CreateEx: unsafe extern "C" fn(c_int, c_int, c_int, *mut c_void, c_int) -> Ponteiro,
    FPDFBitmap_FillRect: unsafe extern "C" fn(Ponteiro, c_int, c_int, c_int, c_int, u32) -> Bool,
    FPDF_RenderPageBitmap: unsafe extern "C" fn(Ponteiro, Ponteiro, c_int, c_int, c_int, c_int, c_int, c_int),
    FPDFBitmap_GetBuffer: unsafe extern "C" fn(Ponteiro) -> *mut c_void,
    FPDFBitmap_GetStride: unsafe extern "C" fn(Ponteiro) -> c_int,
    FPDFBitmap_Destroy: unsafe extern "C" fn(Ponteiro),
    FPDFBitmap_GetWidth: unsafe extern "C" fn(Ponteiro) -> c_int,
    FPDFBitmap_GetHeight: unsafe extern "C" fn(Ponteiro) -> c_int,
    FPDFBitmap_GetFormat: unsafe extern "C" fn(Ponteiro) -> c_int,
    FPDFImageObj_GetBitmap: unsafe extern "C" fn(Ponteiro) -> Ponteiro,
    FPDFDOC_InitFormFillEnvironment: unsafe extern "C" fn(Ponteiro, *mut c_void) -> Ponteiro,
    FPDFDOC_ExitFormFillEnvironment: unsafe extern "C" fn(Ponteiro),
    FORM_OnAfterLoadPage: unsafe extern "C" fn(Ponteiro, Ponteiro),
    FORM_OnBeforeClosePage: unsafe extern "C" fn(Ponteiro, Ponteiro),
    FPDFPage_GetAnnotCount: unsafe extern "C" fn(Ponteiro) -> c_int,
    FPDFPage_GetAnnot: unsafe extern "C" fn(Ponteiro, c_int) -> Ponteiro,
    FPDFPage_CloseAnnot: unsafe extern "C" fn(Ponteiro),
    FPDFAnnot_GetSubtype: unsafe extern "C" fn(Ponteiro) -> c_int,
    FPDFAnnot_GetRect: unsafe extern "C" fn(Ponteiro, *mut RetanguloPdf) -> Bool,
    FPDFAnnot_GetFormFieldType: unsafe extern "C" fn(Ponteiro, Ponteiro) -> c_int,
    FPDFAnnot_GetFormFieldFlags: unsafe extern "C" fn(Ponteiro, Ponteiro) -> c_int,
    FPDFAnnot_GetFormFieldName: unsafe extern "C" fn(Ponteiro, Ponteiro, *mut u16, c_ulong) -> c_ulong,
    FPDFAnnot_GetFormFieldValue: unsafe extern "C" fn(Ponteiro, Ponteiro, *mut u16, c_ulong) -> c_ulong,
}

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(caminho: *const c_char, modo: c_int) -> Ponteiro;
    fn dlsym(biblioteca: Ponteiro, nome: *const c_char) -> Ponteiro;
    fn dlerror() -> *mut c_char;
}

const RTLD_NOW: c_int = 2;
const RTLD_LOCAL: c_int = 0;

/// Trava global: o PDFium não aceita chamadas simultâneas de
/// threads diferentes, nem em documentos diferentes.
static TRAVA: Mutex<()> = Mutex::new(());

pub fn travar() -> MutexGuard<'static, ()> {
    // Se outra thread entrou em pânico segurando a trava, o PDFium
    // continua utilizável; não vale travar o programa inteiro.
    TRAVA
        .lock()
        .unwrap_or_else(|envenenada| envenenada.into_inner())
}

struct Carregada {
    simbolos: Simbolos,
    origem: String,
}

// Os ponteiros de função são estáveis (a biblioteca nunca é
// descarregada) e todo uso passa pela trava global.
unsafe impl Send for Carregada {}
unsafe impl Sync for Carregada {}

static BIBLIOTECA: OnceLock<Carregada> = OnceLock::new();
static TENTATIVA: Mutex<()> = Mutex::new(());

fn candidatos() -> Vec<PathBuf> {
    let mut lista = Vec::new();
    if let Ok(executavel) = std::env::current_exe()
        && let Some(pasta) = executavel.parent()
    {
        lista.push(pasta.join("libpdfium.so"));
        lista.push(pasta.join("../lib/bigpdfeditor/libpdfium.so"));
    }
    lista.push(PathBuf::from("/usr/lib/bigpdfeditor/libpdfium.so"));
    lista
}

fn tentar_abrir(caminho: &std::ffi::OsStr) -> Result<Ponteiro, String> {
    use std::os::unix::ffi::OsStrExt;
    let caminho_c = CString::new(caminho.as_bytes())
        .map_err(|_| "Caminho da biblioteca PDFium inválido.".to_string())?;
    // SAFETY: caminho_c vive durante a chamada; modo padrão.
    let biblioteca = unsafe { dlopen(caminho_c.as_ptr(), RTLD_NOW | RTLD_LOCAL) };
    if biblioteca.is_null() {
        // SAFETY: dlerror devolve texto ou nulo; copiamos na hora.
        let detalhe = unsafe {
            let erro = dlerror();
            if erro.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr(erro)
                    .to_string_lossy()
                    .into_owned()
            }
        };
        return Err(detalhe);
    }
    Ok(biblioteca)
}

fn carregar() -> Result<Carregada, String> {
    // Variável de ambiente manda: se foi apontada e não abre, o
    // erro diz isso em vez de cair pra outra biblioteca escondido.
    if let Some(apontada) = std::env::var_os("BIGPDFEDITOR_PDFIUM")
        && !apontada.is_empty()
    {
        let biblioteca = tentar_abrir(&apontada).map_err(|detalhe| {
            format!(
                "Não consegui abrir a biblioteca PDFium apontada em \
                     BIGPDFEDITOR_PDFIUM ({}): {detalhe}",
                PathBuf::from(&apontada).display()
            )
        })?;
        let simbolos = Simbolos::carregar(biblioteca)?;
        unsafe { (simbolos.FPDF_InitLibrary)() };
        return Ok(Carregada {
            simbolos,
            origem: PathBuf::from(apontada).display().to_string(),
        });
    }
    for candidato in candidatos() {
        if !candidato.exists() {
            continue;
        }
        if let Ok(biblioteca) = tentar_abrir(candidato.as_os_str()) {
            let simbolos = Simbolos::carregar(biblioteca)?;
            unsafe { (simbolos.FPDF_InitLibrary)() };
            return Ok(Carregada {
                simbolos,
                origem: candidato.display().to_string(),
            });
        }
    }
    // Última tentativa: a do sistema, pelo nome.
    if let Ok(biblioteca) = tentar_abrir(std::ffi::OsStr::new("libpdfium.so")) {
        let simbolos = Simbolos::carregar(biblioteca)?;
        unsafe { (simbolos.FPDF_InitLibrary)() };
        return Ok(Carregada {
            simbolos,
            origem: "libpdfium.so (sistema)".to_string(),
        });
    }
    Err("A biblioteca PDFium (libpdfium.so) não foi encontrada. \
         Ela costuma vir junto do programa; confira a instalação \
         ou aponte BIGPDFEDITOR_PDFIUM pro arquivo."
        .to_string())
}

/// Símbolos prontos pra uso. Carrega na primeira chamada; se a
/// biblioteca faltar, tenta de novo na próxima (instalar sem
/// reiniciar o programa funciona).
pub fn simbolos() -> Result<&'static Simbolos, String> {
    if let Some(carregada) = BIBLIOTECA.get() {
        return Ok(&carregada.simbolos);
    }
    let _guarda = TENTATIVA
        .lock()
        .unwrap_or_else(|envenenada| envenenada.into_inner());
    if let Some(carregada) = BIBLIOTECA.get() {
        return Ok(&carregada.simbolos);
    }
    let carregada = carregar()?;
    let _ = BIBLIOTECA.set(carregada);
    Ok(&BIBLIOTECA.get().unwrap().simbolos)
}

/// De onde a biblioteca foi carregada, pra mostrar em diagnóstico.
/// `None` se ainda não carregou ou não foi encontrada.
pub fn origem() -> Option<String> {
    simbolos().ok()?;
    BIBLIOTECA.get().map(|carregada| carregada.origem.clone())
}
