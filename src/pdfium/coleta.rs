//! Coleta dos trechos de texto da página: desce nos objetos
//! (inclusive Form XObject), aplica a transformação dos forms
//! pais e marca as coberturas opacas que escondem texto velho.

use crate::modelo::Retangulo;

use super::ffi::{self, Ponteiro, Simbolos};
use super::leitura::{
    Pagina, area_do_pdf, area_objeto, nome_da_fonte, sem_etiqueta_subset, texto_objeto,
};
use super::tipos::{CorRgba, FonteTrecho, Trecho};

/// Área do objeto com a transformação dos forms pais aplicada
/// aos cantos dos limites (que vêm no espaço do form).
///
/// # Safety
/// Objeto válido, com a trava do PDFium segurada.
pub(super) unsafe fn area_transformada(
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
pub(super) unsafe fn coletar_trechos(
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
    ordens: &mut Vec<usize>,
    mascaras: &mut Vec<(usize, crate::modelo::Retangulo)>,
    ordem: &mut usize,
) {
    *ordem += 1;
    let minha_ordem = *ordem;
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
                    ordens,
                    mascaras,
                    ordem,
                );
            }
        }
        return;
    }
    if tipo == 2 {
        // Caminho preenchido opaco: cobertura. Texto sob ela
        // desenhado antes não se vê na folha (máscara de
        // edição, tarja) — reconhecer casava o texto velho
        // sob a máscara e a caixa nascia do tamanho dele.
        // SAFETY: objeto válido.
        unsafe {
            let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
            let tem_cor =
                (simbolos.FPDFPageObj_GetFillColor)(objeto, &mut r, &mut g, &mut b, &mut a) != 0;
            let preenche = simbolos.FPDFPath_GetDrawMode.is_none_or(|ler| {
                let (mut modo, mut traco) = (0i32, 0i32);
                ler(objeto, &mut modo, &mut traco) == 0 || modo != 0
            });
            if tem_cor && a >= 250 && preenche {
                mascaras.push((
                    minha_ordem,
                    aberta.area_exibida(area_transformada(simbolos, objeto, caixa, matriz_form)),
                ));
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
        let (embutida, peso, flags) = if fonte.is_null() {
            (false, -1, 0)
        } else {
            (
                (simbolos.FPDFFont_GetIsEmbedded)(fonte) != 0,
                (simbolos.FPDFFont_GetWeight)(fonte),
                simbolos
                    .FPDFFont_GetFlags
                    .map(|ler| ler(fonte))
                    .unwrap_or(0),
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
        let tem_matriz = (simbolos.FPDFPageObj_GetMatrix)(objeto, &mut matriz) != 0;
        if tem_matriz {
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
                flags,
            },
            tamanho: tamanho as f64,
            cor,
            area: aberta.area_exibida(area_transformada(simbolos, objeto, caixa, matriz_form)),
            invisivel: matches!(modo, 3 | 7) || cor.a == 0,
            girado: texto_girado(tem_matriz.then_some(&matriz), matriz_form),
        });
        ordens.push(minha_ordem);
    }
}

/// Texto fora da horizontal na folha: direção da base
/// (matriz do objeto composta com a dos forms pais) longe
/// do eixo x, de cabeça pra baixo ou cisalhada. Editar
/// redesenharia horizontal — caso difícil para em vez de
/// bagunçar (docs/abordagem.md). Inclinação de poucos
/// graus (scan torto) continua editável.
fn texto_girado(
    matriz: Option<&ffi::MatrizPdf>,
    matriz_form: (f64, f64, f64, f64, f64, f64),
) -> bool {
    let (a, b, c, d) = match matriz {
        Some(m) => (m.a as f64, m.b as f64, m.c as f64, m.d as f64),
        None => (1.0, 0.0, 0.0, 1.0),
    };
    let (pa, pb, pc, pd, _, _) = matriz_form;
    // Total = form ∘ objeto, só a parte linear.
    let (ta, tb, tc, td) = (
        pa * a + pc * b,
        pb * a + pd * b,
        pa * c + pc * d,
        pb * c + pd * d,
    );
    let base = (ta * ta + tb * tb).sqrt();
    let vertical = (tc * tc + td * td).sqrt();
    if base <= 0.01 || vertical <= 0.01 {
        return false;
    }
    // Base apontando pra esquerda é texto de cabeça pra
    // baixo; |seno| acima de ~3° é girado de verdade.
    ta <= 0.0 || (tb / base).abs() > 0.05 || (tc / vertical).abs() > 0.05
}
