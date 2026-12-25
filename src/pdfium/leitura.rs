//! Leitura de baixo nível: página aberta, áreas, texto e fonte
//! dos objetos, campos de formulário e a troca de prova.

use std::ffi::{CString, c_void};
use std::path::Path;

use crate::modelo::Retangulo;

use super::EdicaoTrecho;
use super::ffi::{Ponteiro, Simbolos};

fn erro_abertura(simbolos: &Simbolos, caminho: &Path) -> String {
    // SAFETY: chamada simples, sem ponteiros.
    let codigo = unsafe { (simbolos.FPDF_GetLastError)() };
    let motivo = match codigo {
        2 => "arquivo não encontrado ou sem permissão de leitura",
        3 => "não é um PDF válido ou está corrompido",
        4 => "senha necessária ou incorreta",
        5 => "proteção não suportada",
        _ => "erro desconhecido do PDFium",
    };
    format!("Não consegui abrir {}: {motivo}.", caminho.display())
}

pub(super) fn senha_c(senha: Option<&str>) -> Result<Option<CString>, String> {
    match senha {
        None => Ok(None),
        Some(texto) => CString::new(texto)
            .map(Some)
            .map_err(|_| "A senha tem caractere inválido.".to_string()),
    }
}

/// Abre os bytes no PDFium. Quem chama segura a trava e mantém
/// `bytes` vivo enquanto o documento existir.
pub(super) fn abrir_bytes(
    simbolos: &Simbolos,
    bytes: &[u8],
    senha: Option<&str>,
    caminho: &Path,
) -> Result<Ponteiro, String> {
    let senha = senha_c(senha)?;
    let senha_ptr = senha.as_ref().map_or(std::ptr::null(), |s| s.as_ptr());
    // SAFETY: bytes e senha vivem durante a chamada; o PDFium
    // continua lendo de `bytes` depois, e quem chama garante isso.
    let documento = unsafe {
        (simbolos.FPDF_LoadMemDocument)(
            bytes.as_ptr() as *const c_void,
            bytes.len() as i32,
            senha_ptr,
        )
    };
    if documento.is_null() {
        return Err(erro_abertura(simbolos, caminho));
    }
    Ok(documento)
}

/// Página aberta, fechada ao sair de escopo. Quem usa segura a trava.
pub(super) struct Pagina {
    pub(super) pagina: Ponteiro,
    simbolos: &'static Simbolos,
}

impl Pagina {
    pub(super) fn abrir(
        simbolos: &'static Simbolos,
        documento: Ponteiro,
        indice: usize,
    ) -> Result<Pagina, String> {
        // SAFETY: documento válido; índice conferido pelo retorno.
        let pagina = unsafe { (simbolos.FPDF_LoadPage)(documento, indice as i32) };
        if pagina.is_null() {
            return Err(format!("A página {} não abriu.", indice + 1));
        }
        Ok(Pagina { simbolos, pagina })
    }

    pub(super) fn altura(&self) -> f64 {
        // SAFETY: página válida.
        unsafe { (self.simbolos.FPDF_GetPageHeight)(self.pagina) }
    }

    /// Giro de exibição da página em graus horários (0/90/180/
    /// 270). Largura/altura do PDFium já vêm giradas, mas a
    /// área dos objetos vem sem giro: sem transformar, página
    /// girada nasce com área fora da folha (y negativo) e
    /// clicar não acerta nada — arquivo que "não funciona".
    pub(super) fn rotacao_graus(&self) -> i64 {
        // SAFETY: página válida. Retorno é 0..3 (quartos de volta).
        let quartos = unsafe { (self.simbolos.FPDFPage_GetRotation)(self.pagina) };
        i64::from(quartos.rem_euclid(4)) * 90
    }

    /// (largura, altura) sem o giro de exibição.
    pub(super) fn dimensoes_sem_giro(&self) -> (f64, f64) {
        // SAFETY: página válida.
        let largura = unsafe { (self.simbolos.FPDF_GetPageWidth)(self.pagina) };
        let altura = self.altura();
        if matches!(self.rotacao_graus(), 90 | 270) {
            (altura, largura)
        } else {
            (largura, altura)
        }
    }

    /// Canto superior esquerdo da caixa de exibição
    /// (CropBox) em coordenadas do PDF: limites de objeto vêm
    /// no espaço inteiro da página, mas a folha mostra só o
    /// recorte — sem descontar o canto, texto de página
    /// recortada nascia fora da folha (y negativo) e não
    /// pegava clique nem hover.
    pub(super) fn caixa_exibicao(&self) -> (f64, f64) {
        if let Some(ler) = self.simbolos.FPDF_GetPageBoundingBox {
            let mut caixa = super::ffi::RetanguloPdf {
                esquerda: 0.0,
                topo: 0.0,
                direita: 0.0,
                baixo: 0.0,
            };
            // SAFETY: página válida; caixa é nossa.
            if unsafe { ler(self.pagina, &mut caixa) } != 0 {
                return (caixa.esquerda as f64, caixa.topo as f64);
            }
        }
        (0.0, self.dimensoes_sem_giro().1)
    }

    /// Área de objeto (sem giro) na folha como exibida.
    pub(super) fn area_exibida(&self, area: Retangulo) -> Retangulo {
        let (largura, altura) = self.dimensoes_sem_giro();
        crate::modelo::girar_retangulo(area, largura, altura, self.rotacao_graus())
    }
}

impl Drop for Pagina {
    fn drop(&mut self) {
        // SAFETY: página aberta por nós e fechada uma vez, ainda
        // sob a trava de quem chamou.
        unsafe { (self.simbolos.FPDF_ClosePage)(self.pagina) };
    }
}

/// Converte limites do PDF (origem embaixo) pra área do modelo
/// (origem em cima), descontando o canto da caixa de exibição
/// (CropBox deslocado).
pub(super) fn area_do_pdf(
    esquerda: f32,
    baixo: f32,
    direita: f32,
    topo: f32,
    caixa: (f64, f64),
) -> Retangulo {
    let x = esquerda.min(direita) as f64 - caixa.0;
    let topo_modelo = caixa.1 - topo.max(baixo) as f64;
    Retangulo::new(
        x,
        topo_modelo,
        (direita - esquerda).abs() as f64,
        (topo - baixo).abs() as f64,
    )
}

pub(super) fn area_objeto(simbolos: &Simbolos, objeto: Ponteiro, caixa: (f64, f64)) -> Retangulo {
    let (mut esq, mut baixo, mut dir, mut topo) = (0f32, 0f32, 0f32, 0f32);
    // SAFETY: objeto válido; os quatro ponteiros são nossos.
    let ok = unsafe {
        (simbolos.FPDFPageObj_GetBounds)(objeto, &mut esq, &mut baixo, &mut dir, &mut topo)
    };
    if ok == 0 {
        return Retangulo::new(0.0, 0.0, 0.0, 0.0);
    }
    area_do_pdf(esq, baixo, dir, topo, caixa)
}

pub(super) fn texto_objeto(
    simbolos: &Simbolos,
    objeto: Ponteiro,
    pagina_texto: Ponteiro,
) -> String {
    // SAFETY: objeto e página de texto válidos. Primeira chamada
    // sem buffer devolve quantos caracteres (UTF-16) o texto tem.
    let necessario =
        unsafe { (simbolos.FPDFTextObj_GetText)(objeto, pagina_texto, std::ptr::null_mut(), 0) };
    if necessario <= 0 {
        return String::new();
    }
    let mut buffer = vec![0u16; necessario as usize + 1];
    // SAFETY: buffer do tamanho pedido.
    let lidos = unsafe {
        (simbolos.FPDFTextObj_GetText)(
            objeto,
            pagina_texto,
            buffer.as_mut_ptr(),
            buffer.len() as i32,
        )
    };
    if lidos <= 0 {
        return String::new();
    }
    buffer.truncate((lidos as usize).min(buffer.len()));
    while buffer.last() == Some(&0) {
        buffer.pop();
    }
    String::from_utf16_lossy(&buffer)
}

pub(super) fn nome_da_fonte(
    simbolos: &Simbolos,
    fonte: Ponteiro,
    ler: unsafe extern "C" fn(
        Ponteiro,
        *mut std::ffi::c_char,
        std::ffi::c_ulong,
    ) -> std::ffi::c_ulong,
) -> String {
    let _ = simbolos;
    if fonte.is_null() {
        return String::new();
    }
    // SAFETY: fonte válida; primeira chamada mede, segunda lê.
    let necessario = unsafe { ler(fonte, std::ptr::null_mut(), 0) };
    if necessario <= 1 {
        return String::new();
    }
    let mut buffer = vec![0u8; necessario as usize];
    // SAFETY: buffer do tamanho pedido.
    let lidos = unsafe {
        ler(
            fonte,
            buffer.as_mut_ptr() as *mut std::ffi::c_char,
            buffer.len() as std::ffi::c_ulong,
        )
    };
    if lidos == 0 {
        return String::new();
    }
    buffer.truncate((lidos as usize).min(buffer.len()));
    while buffer.last() == Some(&0) {
        buffer.pop();
    }
    String::from_utf8_lossy(&buffer).into_owned()
}

/// Tira a etiqueta de subset ("MPDFAA+DejaVuSans" → "DejaVuSans"):
/// seis letras maiúsculas e '+'.
pub(super) fn sem_etiqueta_subset(nome: &str) -> &str {
    let bytes = nome.as_bytes();
    if bytes.len() > 7 && bytes[6] == b'+' && bytes[..6].iter().all(|b| b.is_ascii_uppercase()) {
        &nome[7..]
    } else {
        nome
    }
}

pub(super) fn texto_campo(
    ler: unsafe extern "C" fn(Ponteiro, Ponteiro, *mut u16, std::ffi::c_ulong) -> std::ffi::c_ulong,
    formulario: Ponteiro,
    anotacao: Ponteiro,
) -> String {
    // SAFETY: formulário e anotação válidos; primeira chamada mede
    // (em bytes, com o terminador), segunda lê.
    let necessario = unsafe { ler(formulario, anotacao, std::ptr::null_mut(), 0) };
    if necessario <= 2 {
        return String::new();
    }
    let mut buffer = vec![0u16; (necessario as usize).div_ceil(2) + 1];
    // SAFETY: buffer do tamanho pedido.
    let lidos = unsafe {
        ler(
            formulario,
            anotacao,
            buffer.as_mut_ptr(),
            (buffer.len() * 2) as std::ffi::c_ulong,
        )
    };
    if lidos == 0 {
        return String::new();
    }
    buffer.truncate(((lidos as usize) / 2).min(buffer.len()));
    while buffer.last() == Some(&0) {
        buffer.pop();
    }
    String::from_utf16_lossy(&buffer)
}

/// Confere que o endereço da edição é um objeto de texto.
pub(super) fn validar_trecho(
    simbolos: &'static Simbolos,
    documento: Ponteiro,
    edicao: &EdicaoTrecho,
) -> Result<(), String> {
    let aberta = Pagina::abrir(simbolos, documento, edicao.pagina)?;
    // SAFETY: página válida; índice conferido pelo retorno/tipo.
    let objeto =
        unsafe { (simbolos.FPDFPage_GetObject)(aberta.pagina, edicao.indice_objeto as i32) };
    if objeto.is_null() {
        return Err(format!(
            "O trecho {} da página {} não existe.",
            edicao.indice_objeto,
            edicao.pagina + 1
        ));
    }
    // SAFETY: objeto válido.
    if unsafe { (simbolos.FPDFPageObj_GetType)(objeto) } != 1 {
        return Err(format!(
            "O objeto {} da página {} não é texto e não pode ser trocado.",
            edicao.indice_objeto,
            edicao.pagina + 1
        ));
    }
    Ok(())
}

/// Faz a troca num documento de prova e relê o texto do trecho.
pub(super) fn trocar_e_reler(
    simbolos: &'static Simbolos,
    documento: Ponteiro,
    edicao: &EdicaoTrecho,
) -> Result<String, String> {
    validar_trecho(simbolos, documento, edicao)?;
    let aberta = Pagina::abrir(simbolos, documento, edicao.pagina)?;
    // SAFETY: página válida; objeto conferido acima.
    unsafe {
        let objeto = (simbolos.FPDFPage_GetObject)(aberta.pagina, edicao.indice_objeto as i32);
        let texto_utf16: Vec<u16> = edicao
            .novo_texto
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        if (simbolos.FPDFText_SetText)(objeto, texto_utf16.as_ptr()) == 0 {
            return Err(format!(
                "Não consegui conferir o trecho {} da página {}.",
                edicao.indice_objeto,
                edicao.pagina + 1
            ));
        }
        if (simbolos.FPDFPage_GenerateContent)(aberta.pagina) == 0 {
            return Err(format!(
                "Não consegui conferir a página {}.",
                edicao.pagina + 1
            ));
        }
        let pagina_texto = (simbolos.FPDFText_LoadPage)(aberta.pagina);
        if pagina_texto.is_null() {
            return Err(format!(
                "Não consegui reler a página {}.",
                edicao.pagina + 1
            ));
        }
        let relido = texto_objeto(simbolos, objeto, pagina_texto);
        (simbolos.FPDFText_ClosePage)(pagina_texto);
        Ok(relido)
    }
}
