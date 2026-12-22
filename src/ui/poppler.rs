//! Ligação mínima com o Poppler-GLib (renderizar e extrair texto).
//! FFI próprio, só as funções usadas — sem crate extra pra manter.
//! No Arch: pacote `poppler-glib`.

use bigpdfeditor::modelo::{LinhaTexto, Retangulo};
use std::ffi::{c_char, c_int, c_uint, c_void, CString};
use std::path::Path;

#[repr(C)]
#[derive(Clone, Copy)]
struct PopplerRectangle {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *mut c_char,
}

#[repr(C)]
struct GList {
    data: *mut c_void,
    next: *mut GList,
    prev: *mut GList,
}

#[repr(C)]
struct PopplerImageMapping {
    area: PopplerRectangle,
    image_id: c_int,
}

#[link(name = "poppler-glib")]
extern "C" {
    fn poppler_document_new_from_file(
        uri: *const c_char,
        password: *const c_char,
        error: *mut *mut GError,
    ) -> *mut c_void;
    fn poppler_document_get_n_pages(doc: *mut c_void) -> c_int;
    fn poppler_document_get_page(doc: *mut c_void, index: c_int) -> *mut c_void;
    fn poppler_document_get_permissions(doc: *mut c_void) -> c_uint;
    fn poppler_page_get_size(page: *mut c_void, width: *mut f64, height: *mut f64);
    fn poppler_page_render(page: *mut c_void, cairo: *mut c_void);
    fn poppler_page_get_text(page: *mut c_void) -> *mut c_char;
    fn poppler_page_get_text_layout(
        page: *mut c_void,
        rectangles: *mut *mut PopplerRectangle,
        n_rectangles: *mut c_uint,
    ) -> c_int;
    fn poppler_page_get_image_mapping(page: *mut c_void) -> *mut GList;
    fn poppler_page_free_image_mapping(list: *mut GList);
    fn g_object_unref(object: *mut c_void);
    fn g_free(mem: *mut c_void);
    fn g_error_free(error: *mut GError);
}

pub struct Documento {
    ptr: *mut c_void,
    pub paginas: usize,
    pub pode_modificar: bool,
    pub pode_preencher: bool,
}

// O documento só é usado na thread da interface.
unsafe impl Send for Documento {}

impl Drop for Documento {
    fn drop(&mut self) {
        unsafe { g_object_unref(self.ptr) }
    }
}

fn uri_do_caminho(caminho: &Path) -> String {
    let texto = caminho.to_string_lossy();
    let mut uri = String::from("file://");
    for byte in texto.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                uri.push(byte as char)
            }
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

impl Documento {
    pub fn abrir_com_senha(caminho: &Path, senha: Option<&str>) -> Result<Documento, String> {
        let absoluto = caminho
            .canonicalize()
            .unwrap_or_else(|_| caminho.to_path_buf());
        let Ok(uri) = CString::new(uri_do_caminho(&absoluto)) else {
            return Err(String::new());
        };
        let senha_c = senha.and_then(|s| CString::new(s).ok());
        let senha_ptr = senha_c
            .as_ref()
            .map(|s| s.as_ptr())
            .unwrap_or(std::ptr::null());
        let mut erro: *mut GError = std::ptr::null_mut();
        let ptr = unsafe { poppler_document_new_from_file(uri.as_ptr(), senha_ptr, &mut erro) };
        if ptr.is_null() {
            let mensagem = if erro.is_null() {
                String::new()
            } else {
                let msg = unsafe {
                    let texto = std::ffi::CStr::from_ptr((*erro).message)
                        .to_string_lossy()
                        .to_string();
                    g_error_free(erro);
                    texto
                };
                msg
            };
            return Err(mensagem);
        }
        let paginas = unsafe { poppler_document_get_n_pages(ptr) }.max(0) as usize;
        let permissoes = unsafe { poppler_document_get_permissions(ptr) };
        Ok(Documento {
            ptr,
            paginas,
            // POPPLER_PERMISSIONS_OK_TO_MODIFY = 1<<1, FILL_FORM = 1<<4
            pode_modificar: permissoes & (1 << 1) != 0,
            pode_preencher: permissoes & ((1 << 1) | (1 << 4)) != 0,
        })
    }

    fn pagina(&self, indice: usize) -> *mut c_void {
        unsafe { poppler_document_get_page(self.ptr, indice as c_int) }
    }

    pub fn tamanho_pagina(&self, indice: usize) -> (f64, f64) {
        let pagina = self.pagina(indice);
        if pagina.is_null() {
            return (595.0, 842.0);
        }
        let (mut largura, mut altura) = (595.0, 842.0);
        unsafe {
            poppler_page_get_size(pagina, &mut largura, &mut altura);
            g_object_unref(pagina);
        }
        (largura, altura)
    }

    /// Desenha a página no contexto Cairo já escalado pelo zoom.
    pub fn renderizar(&self, indice: usize, contexto: &gtk4::cairo::Context) {
        let pagina = self.pagina(indice);
        if pagina.is_null() {
            return;
        }
        unsafe {
            use gtk4::glib::translate::ToGlibPtr;
            poppler_page_render(pagina, contexto.to_glib_none().0 as *mut c_void);
            g_object_unref(pagina);
        }
    }

    /// Linhas de texto com posição, agrupando os caracteres do Poppler.
    pub fn linhas(&self, indice: usize) -> Vec<LinhaTexto> {
        let pagina = self.pagina(indice);
        if pagina.is_null() {
            return Vec::new();
        }
        let (texto, retangulos) = unsafe {
            let bruto = poppler_page_get_text(pagina);
            let texto = if bruto.is_null() {
                String::new()
            } else {
                let t = std::ffi::CStr::from_ptr(bruto)
                    .to_string_lossy()
                    .to_string();
                g_free(bruto as *mut c_void);
                t
            };
            let mut rects: *mut PopplerRectangle = std::ptr::null_mut();
            let mut n: c_uint = 0;
            let ok = poppler_page_get_text_layout(pagina, &mut rects, &mut n);
            let retangulos = if ok != 0 && !rects.is_null() {
                let fatia = std::slice::from_raw_parts(rects, n as usize).to_vec();
                g_free(rects as *mut c_void);
                fatia
            } else {
                Vec::new()
            };
            g_object_unref(pagina);
            (texto, retangulos)
        };
        agrupar_linhas(&texto, &retangulos)
    }

    /// Áreas das imagens que já estão na página.
    pub fn imagens(&self, indice: usize) -> Vec<Retangulo> {
        let pagina = self.pagina(indice);
        if pagina.is_null() {
            return Vec::new();
        }
        let mut areas = Vec::new();
        unsafe {
            let lista = poppler_page_get_image_mapping(pagina);
            let mut atual = lista;
            while !atual.is_null() {
                let mapa = (*atual).data as *const PopplerImageMapping;
                if !mapa.is_null() {
                    let a = (*mapa).area;
                    areas.push(Retangulo::new(a.x1, a.y1, a.x2 - a.x1, a.y2 - a.y1));
                }
                atual = (*atual).next;
            }
            if !lista.is_null() {
                poppler_page_free_image_mapping(lista);
            }
            g_object_unref(pagina);
        }
        areas
    }
}

/// Junta caracteres em linhas pela posição vertical.
/// O Poppler devolve um retângulo por caractere (quebras incluídas).
fn agrupar_linhas(texto: &str, retangulos: &[PopplerRectangle]) -> Vec<LinhaTexto> {
    let caracteres: Vec<char> = texto.chars().collect();
    let mut linhas: Vec<LinhaTexto> = Vec::new();
    let mut atual = String::new();
    let mut caixa: Option<Retangulo> = None;

    let fechar =
        |linhas: &mut Vec<LinhaTexto>, atual: &mut String, caixa: &mut Option<Retangulo>| {
            if let Some(area) = caixa.take() {
                let texto = atual.trim().to_string();
                if !texto.is_empty() {
                    linhas.push(LinhaTexto {
                        texto,
                        area,
                        tamanho: area.altura.max(8.0),
                    });
                }
            }
            atual.clear();
        };

    for (i, c) in caracteres.iter().enumerate() {
        let rect = retangulos.get(i).copied();
        if *c == '\n' {
            fechar(&mut linhas, &mut atual, &mut caixa);
            continue;
        }
        if let Some(r) = rect {
            let altura = (r.y2 - r.y1).abs();
            if altura < 0.5 {
                atual.push(*c);
                continue;
            }
            let nova_caixa = Retangulo::new(r.x1, r.y1, r.x2 - r.x1, altura);
            match &mut caixa {
                None => caixa = Some(nova_caixa),
                Some(c) => {
                    // Mudou de linha sem quebra no texto? Fecha e abre outra.
                    if (nova_caixa.y - c.y).abs() > altura * 0.7 {
                        fechar(&mut linhas, &mut atual, &mut caixa);
                        caixa = Some(nova_caixa);
                    } else {
                        let direita = c.direita().max(nova_caixa.direita());
                        c.x = c.x.min(nova_caixa.x);
                        c.largura = direita - c.x;
                        c.altura = c.altura.max(nova_caixa.altura);
                        c.y = c.y.min(nova_caixa.y);
                    }
                }
            }
        }
        atual.push(*c);
    }
    fechar(&mut linhas, &mut atual, &mut caixa);
    linhas
}
