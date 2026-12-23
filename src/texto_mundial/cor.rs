//! Parte de `texto_mundial.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;
use crate::fonte::{Codificador, FontePronta};
use crate::fonte_sistema::{
    FonteSistema, embutir_glifos, estilo_fc, familia_fc, ler_fonte, localizar_formatacao,
};
use crate::modelo::Familia;
use gtk4::pango::{self, Script};
use lopdf::{Document, ObjectId};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

// ---------------------------------------------------------------------
// Emoji colorido (CBDT/CBLC) embutido como fonte Type3 com imagem
// por glifo: é o caminho quando nenhuma fonte de contorno cobre o
// emoji (sequências ZWJ, bandeira, tom de pele, keycap) ou quando
// a apresentação é emoji e há fonte colorida no sistema.

pub(super) struct ImagemGlifoCor {
    pub(super) png: Vec<u8>,
    /// Métricas já em espaço de glifo (1000 por em).
    pub(super) largura: f64,
    pub(super) altura: f64,
    pub(super) bearing_x: f64,
    pub(super) bearing_y: f64,
}

pub(super) fn u16be_local(b: &[u8], pos: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(pos)?, *b.get(pos + 1)?]))
}
pub(super) fn u32be_local(b: &[u8], pos: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *b.get(pos)?,
        *b.get(pos + 1)?,
        *b.get(pos + 2)?,
        *b.get(pos + 3)?,
    ]))
}

/// Extrai o PNG e as métricas de um glifo colorido: CBDT
/// (maior strike) ou, sem CBDT, sbix (Apple Color Emoji e afins).
pub(super) fn imagem_glifo_cor(fonte: &FonteSistema, gid: u16) -> Option<ImagemGlifoCor> {
    let sfnt = crate::subset_fonte::ler_sfnt(fonte.bytes(), fonte.indice()).ok()?;
    if sfnt.tabela(fonte.bytes(), b"CBLC").is_none() {
        return imagem_glifo_sbix(fonte, &sfnt, gid);
    }
    let cblc = sfnt.tabela(fonte.bytes(), b"CBLC")?;
    let cbdt = sfnt.tabela(fonte.bytes(), b"CBDT")?;
    let total_strikes = u32be_local(cblc, 4)? as usize;
    let mut melhor: Option<ImagemGlifoCor> = None;
    let mut melhor_ppem = 0f64;
    for strike in 0..total_strikes {
        let base = 8 + strike * 48;
        let array_offset = u32be_local(cblc, base)? as usize;
        let total_subtabelas = u32be_local(cblc, base + 8)? as usize;
        let inicio_glifo = u16be_local(cblc, base + 40)?;
        let fim_glifo = u16be_local(cblc, base + 42)?;
        let ppem_y = *cblc.get(base + 45)? as f64;
        if gid < inicio_glifo || gid > fim_glifo || ppem_y <= 0.0 || ppem_y <= melhor_ppem {
            continue;
        }
        for sub in 0..total_subtabelas {
            let entrada = array_offset + sub * 8;
            let primeiro = u16be_local(cblc, entrada)?;
            let ultimo = u16be_local(cblc, entrada + 2)?;
            if gid < primeiro || gid > ultimo {
                continue;
            }
            let adicional = u32be_local(cblc, entrada + 4)? as usize;
            let sub_base = array_offset + adicional;
            let formato_indice = u16be_local(cblc, sub_base)?;
            let formato_imagem = u16be_local(cblc, sub_base + 2)?;
            let dados_offset = u32be_local(cblc, sub_base + 4)? as usize;
            // Offset e tamanho da imagem do glifo no CBDT.
            let (img_inicio, img_fim, metricas_grandes) = match formato_indice {
                1 => {
                    let i = (gid - primeiro) as usize;
                    let a = u32be_local(cblc, sub_base + 8 + i * 4)? as usize;
                    let b = u32be_local(cblc, sub_base + 8 + (i + 1) * 4)? as usize;
                    (dados_offset + a, dados_offset + b, None)
                }
                3 => {
                    let i = (gid - primeiro) as usize;
                    let a = u16be_local(cblc, sub_base + 8 + i * 2)? as usize;
                    let b = u16be_local(cblc, sub_base + 8 + (i + 1) * 2)? as usize;
                    (dados_offset + a, dados_offset + b, None)
                }
                2 | 5 => {
                    let tamanho = u32be_local(cblc, sub_base + 8)? as usize;
                    let metricas = cblc.get(sub_base + 12..sub_base + 20)?;
                    let indice = if formato_indice == 2 {
                        (gid - primeiro) as usize
                    } else {
                        let total = u32be_local(cblc, sub_base + 20)? as usize;
                        let mut achado = None;
                        for i in 0..total {
                            if u16be_local(cblc, sub_base + 24 + i * 2)? == gid {
                                achado = Some(i);
                                break;
                            }
                        }
                        achado?
                    };
                    let a = dados_offset + indice * tamanho;
                    (a, a + tamanho, Some(metricas.to_vec()))
                }
                4 => {
                    let total = u32be_local(cblc, sub_base + 8)? as usize;
                    let mut achado = None;
                    for i in 0..total {
                        let g = u16be_local(cblc, sub_base + 12 + i * 6)?;
                        if g == gid {
                            let a = u16be_local(cblc, sub_base + 12 + i * 6 + 2)? as usize;
                            let b = if i + 1 < total {
                                u16be_local(cblc, sub_base + 12 + (i + 1) * 6 + 2)? as usize
                            } else {
                                a
                            };
                            achado = Some((dados_offset + a, dados_offset + b));
                            break;
                        }
                    }
                    let (a, b) = achado?;
                    (a, b, None)
                }
                _ => continue,
            };
            if img_fim <= img_inicio || img_fim > cbdt.len() {
                continue;
            }
            let dados = &cbdt[img_inicio..img_fim];
            // Métricas + PNG conforme o formato da imagem.
            let (altura_px, largura_px, bearing_x, bearing_y, png) = match formato_imagem {
                17 => {
                    // SmallGlyphMetrics (5 bytes) + PNG com tamanho.
                    let altura = *dados.first()? as f64;
                    let largura = *dados.get(1)? as f64;
                    let bx = *dados.get(2)? as i8 as f64;
                    let by = *dados.get(3)? as i8 as f64;
                    let tamanho_png = u32be_local(dados, 5)? as usize;
                    let png = dados.get(9..9 + tamanho_png)?.to_vec();
                    (altura, largura, bx, by, png)
                }
                18 => {
                    // BigGlyphMetrics (8 bytes) + PNG com tamanho.
                    let altura = *dados.first()? as f64;
                    let largura = *dados.get(1)? as f64;
                    let bx = *dados.get(2)? as i8 as f64;
                    let by = *dados.get(3)? as i8 as f64;
                    let tamanho_png = u32be_local(dados, 8)? as usize;
                    let png = dados.get(12..12 + tamanho_png)?.to_vec();
                    (altura, largura, bx, by, png)
                }
                19 => {
                    // Só PNG; métricas vêm do índice (formato 2/5).
                    let metricas = metricas_grandes?;
                    let altura = *metricas.first()? as f64;
                    let largura = *metricas.get(1)? as f64;
                    let bx = *metricas.get(2)? as i8 as f64;
                    let by = *metricas.get(3)? as i8 as f64;
                    let tamanho_png = u32be_local(dados, 0)? as usize;
                    let png = dados.get(4..4 + tamanho_png)?.to_vec();
                    (altura, largura, bx, by, png)
                }
                _ => continue,
            };
            let escala = 1000.0 / ppem_y;
            melhor = Some(ImagemGlifoCor {
                png,
                largura: largura_px * escala,
                altura: altura_px * escala,
                bearing_x: bearing_x * escala,
                bearing_y: bearing_y * escala,
            });
            melhor_ppem = ppem_y;
        }
    }
    melhor
}

/// Glifo `sbix`: strikes com PNG/JPEG por glifo. Métricas:
/// originOffsetX/Y em unidades da fonte; o tamanho em pixels
/// sai do próprio PNG (decodificado depois) e a escala é
/// ppem -> 1000/em, igual ao CBDT. `dupe` aponta pra outro
/// glifo (segue, com teto); `flip`/mask não entram.
pub(super) fn imagem_glifo_sbix(
    fonte: &FonteSistema,
    sfnt: &crate::subset_fonte::Sfnt,
    gid: u16,
) -> Option<ImagemGlifoCor> {
    let sbix = sfnt.tabela(fonte.bytes(), b"sbix")?;
    let total_strikes = u32be_local(sbix, 4)? as usize;
    if total_strikes == 0 || total_strikes > 64 {
        return None;
    }
    // Nº de glifos pra validar os offsets do strike.
    let maxp = sfnt.tabela(fonte.bytes(), b"maxp")?;
    let total_glifos = u16be_local(maxp, 4)? as usize;
    let mut melhor: Option<ImagemGlifoCor> = None;
    let mut melhor_ppem = 0f64;
    for strike in 0..total_strikes {
        let base_strike = u32be_local(sbix, 8 + strike * 4)? as usize;
        let ppem = u16be_local(sbix, base_strike)? as f64;
        if ppem <= 0.0 || ppem <= melhor_ppem {
            continue;
        }
        // Offsets dos dados de cada glifo, relativos ao strike.
        let offset_glifo = |g: u16| -> Option<(usize, usize)> {
            let i = g as usize;
            if i >= total_glifos {
                return None;
            }
            let a = u32be_local(sbix, base_strike + 4 + i * 4)? as usize;
            let b = u32be_local(sbix, base_strike + 4 + (i + 1) * 4)? as usize;
            Some((base_strike + a, base_strike + b))
        };
        let mut atual = gid;
        let mut dados = None;
        for _ in 0..8 {
            let (inicio, fim) = offset_glifo(atual)?;
            if fim <= inicio || fim > sbix.len() || fim - inicio < 8 {
                break;
            }
            let registro = &sbix[inicio..fim];
            let tipo = &registro[4..8];
            if tipo == b"dupe" {
                atual = u16be_local(registro, 8)?;
                continue;
            }
            if tipo == b"png " || tipo == b"jpg " {
                dados = Some(registro.to_vec());
            }
            break;
        }
        let Some(registro) = dados else { continue };
        let origem_x = i16::from_be_bytes([registro[0], registro[1]]) as f64;
        let origem_y = i16::from_be_bytes([registro[2], registro[3]]) as f64;
        let png = registro[8..].to_vec();
        // Tamanho em pixels do cabeçalho PNG (IHDR) ou JPEG (SOF):
        // sem ele não dá pra escalar; decodificar aqui custaria
        // o pixbuf duas vezes.
        let (largura_px, altura_px) = tamanho_imagem(&png)?;
        let escala = 1000.0 / ppem;
        // originOffset: deslocamento da origem do glifo até o
        // canto inferior esquerdo da imagem, em unidades da
        // fonte (upem da fonte, não 1000). Bearing no espaço
        // 1000/em: x = origem_x, y(topo) = origem_y + altura.
        let upem = fonte.unidades_em();
        melhor = Some(ImagemGlifoCor {
            png,
            largura: largura_px * escala,
            altura: altura_px * escala,
            bearing_x: origem_x * 1000.0 / upem,
            bearing_y: origem_y * 1000.0 / upem + altura_px * escala,
        });
        melhor_ppem = ppem;
    }
    melhor
}

/// (largura, altura) em pixels de PNG ou JPEG, pelo cabeçalho.
pub(super) fn tamanho_imagem(dados: &[u8]) -> Option<(f64, f64)> {
    if dados.starts_with(b"\x89PNG") && dados.len() >= 24 {
        let largura = u32be_local(dados, 16)? as f64;
        let altura = u32be_local(dados, 20)? as f64;
        return Some((largura, altura));
    }
    if dados.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2usize;
        while i + 9 < dados.len() {
            if dados[i] != 0xFF {
                return None;
            }
            let marcador = dados[i + 1];
            let tamanho = u16be_local(dados, i + 2)? as usize;
            if (0xC0..=0xCF).contains(&marcador) && marcador != 0xC4 && marcador != 0xC8 {
                let altura = u16be_local(dados, i + 5)? as f64;
                let largura = u16be_local(dados, i + 7)? as f64;
                return Some((largura, altura));
            }
            i += 2 + tamanho;
        }
    }
    None
}

/// Decodifica o PNG do glifo (gdk-pixbuf, que já vem com o GTK)
/// em planos RGB e alfa separados, prontos pro PDF.
pub(super) type PngDecodificado = (i32, i32, Vec<u8>, Option<Vec<u8>>);

pub(super) fn decodificar_png(png: &[u8]) -> Option<PngDecodificado> {
    use gtk4::gdk_pixbuf::prelude::PixbufLoaderExt;
    let loader = gtk4::gdk_pixbuf::PixbufLoader::new();
    loader.write(png).ok()?;
    loader.close().ok()?;
    let pixbuf = loader.pixbuf()?;
    // Strike de emoji vem grande (109px+): 96px basta pro
    // tamanho de campo/bloco e corta o peso da cópia.
    let pixbuf = if pixbuf.width() > 96 || pixbuf.height() > 96 {
        let escala = 96.0 / pixbuf.width().max(pixbuf.height()) as f64;
        pixbuf
            .scale_simple(
                ((pixbuf.width() as f64 * escala) as i32).max(1),
                ((pixbuf.height() as f64 * escala) as i32).max(1),
                gtk4::gdk_pixbuf::InterpType::Bilinear,
            )
            .unwrap_or(pixbuf)
    } else {
        pixbuf
    };
    let (largura, altura) = (pixbuf.width(), pixbuf.height());
    let canais = pixbuf.n_channels() as usize;
    let rowstride = pixbuf.rowstride() as usize;
    let pixels = pixbuf.read_pixel_bytes();
    let mut rgb = Vec::with_capacity((largura * altura * 3) as usize);
    let mut alfa = Vec::with_capacity((largura * altura) as usize);
    for y in 0..altura as usize {
        for x in 0..largura as usize {
            let pos = y * rowstride + x * canais;
            let px = pixels.get(pos..pos + canais)?;
            match canais {
                4 => {
                    rgb.extend_from_slice(&px[0..3]);
                    alfa.push(px[3]);
                }
                3 => {
                    rgb.extend_from_slice(px);
                    alfa.push(255);
                }
                1 => {
                    rgb.extend_from_slice(&[px[0], px[0], px[0]]);
                    alfa.push(255);
                }
                _ => return None,
            }
        }
    }
    let tem_alfa = alfa.iter().any(|a| *a != 255);
    Some((
        largura,
        altura,
        rgb,
        if tem_alfa { Some(alfa) } else { None },
    ))
}

/// Fonte colorida embutida (Type3), pronta pra referenciar.
pub struct EmbutidaCor {
    pub id: ObjectId,
    /// GID original -> código de 1 byte do Type3.
    pub mapa_glifo: HashMap<u16, u16>,
    pub descricao: String,
    pub tamanho_embutido: usize,
}

/// Embute até 200 glifos de uma fonte CBDT como Type3: cada
/// glifo é uma imagem XObject (RGB + SMask) desenhada no
/// CharProc, com Widths e ToUnicode como qualquer fonte.
pub fn embutir_fonte_cor(
    doc: &mut Document,
    fonte: &FonteSistema,
    glifos: &[u16],
    tounicode: &BTreeMap<u16, String>,
) -> Option<EmbutidaCor> {
    use lopdf::{Dictionary, Object, Stream, StringFormat};
    if glifos.is_empty() || glifos.len() > 200 {
        return None;
    }
    // Glifo sem bitmap (ZWJ/espaço de reserva, por ex.) fica fora
    // do Type3: quem desenha cai no .notdef de avanço zero dele.
    let glifos_com_imagem: Vec<(u16, ImagemGlifoCor)> = glifos
        .iter()
        .filter_map(|gid| imagem_glifo_cor(fonte, *gid).map(|img| (*gid, img)))
        .collect();
    if glifos_com_imagem.is_empty() {
        return None;
    }
    let glifos: Vec<u16> = glifos_com_imagem.iter().map(|(gid, _)| *gid).collect();
    let glifos = &glifos[..];
    let mut mapa_glifo = HashMap::new();
    let mut char_procs = Dictionary::new();
    let mut xobjects = Dictionary::new();
    let mut diferencas: Vec<Object> = vec![Object::Integer(1)];
    let mut larguras: Vec<Object> = Vec::new();
    let mut caixa = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut tamanho_embutido = 0usize;
    for (i, gid) in glifos.iter().enumerate() {
        let codigo = (i + 1) as u16;
        mapa_glifo.insert(*gid, codigo);
        let nome_glifo = format!("g{codigo}");
        diferencas.push(Object::Name(nome_glifo.as_bytes().to_vec()));
        let largura = fonte.largura_glifo(*gid) * 1000.0;
        larguras.push(Object::Real(largura));
        let imagem = &glifos_com_imagem[i].1;
        let (px_largura, px_altura, rgb, alfa) = decodificar_png(&imagem.png)?;
        // Imagem XObject (+ SMask do alfa).
        let mut dict_imagem = Dictionary::new();
        dict_imagem.set("Type", Object::Name(b"XObject".to_vec()));
        dict_imagem.set("Subtype", Object::Name(b"Image".to_vec()));
        dict_imagem.set("Width", Object::Integer(px_largura as i64));
        dict_imagem.set("Height", Object::Integer(px_altura as i64));
        dict_imagem.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
        dict_imagem.set("BitsPerComponent", Object::Integer(8));
        dict_imagem.set("Interpolate", Object::Boolean(true));
        if let Some(alfa) = alfa {
            let mut dict_smask = Dictionary::new();
            dict_smask.set("Type", Object::Name(b"XObject".to_vec()));
            dict_smask.set("Subtype", Object::Name(b"Image".to_vec()));
            dict_smask.set("Width", Object::Integer(px_largura as i64));
            dict_smask.set("Height", Object::Integer(px_altura as i64));
            dict_smask.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
            dict_smask.set("BitsPerComponent", Object::Integer(8));
            let mut smask = Stream::new(dict_smask, alfa);
            let _ = smask.compress();
            tamanho_embutido += smask.content.len();
            let smask_id = doc.add_object(Object::Stream(smask));
            dict_imagem.set("SMask", Object::Reference(smask_id));
        }
        let mut fluxo_imagem = Stream::new(dict_imagem, rgb);
        let _ = fluxo_imagem.compress();
        tamanho_embutido += fluxo_imagem.content.len();
        let imagem_id = doc.add_object(Object::Stream(fluxo_imagem));
        let nome_imagem = format!("Im{codigo}");
        xobjects.set(nome_imagem.as_bytes(), Object::Reference(imagem_id));
        // CharProc: d0 (largura + caixa) e a imagem no lugar.
        // d0, não d1: com d1 o poppler (Splash) descarta imagem
        // dentro de CharProc Type3 e o emoji some; com d0 rende
        // a imagem nas cores dela (provado em teste).
        let x = imagem.bearing_x;
        let y = imagem.bearing_y - imagem.altura;
        caixa[0] = caixa[0].min(x);
        caixa[1] = caixa[1].min(y);
        caixa[2] = caixa[2].max(x + imagem.largura);
        caixa[3] = caixa[3].max(y + imagem.altura);
        let proc_texto = format!(
            "{largura:.1} 0 {x:.1} {y:.1} {:.1} {:.1} d0\nq {:.1} 0 0 {:.1} {x:.1} {y:.1} cm /{nome_imagem} Do Q\n",
            x + imagem.largura,
            y + imagem.altura,
            imagem.largura,
            imagem.altura,
        );
        let mut fluxo_proc = Stream::new(Dictionary::new(), proc_texto.into_bytes());
        let _ = fluxo_proc.compress();
        let proc_id = doc.add_object(Object::Stream(fluxo_proc));
        char_procs.set(nome_glifo.as_bytes(), Object::Reference(proc_id));
    }
    // ToUnicode código -> cluster.
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<00> <FF>\nendcodespacerange\n",
    );
    let entradas: Vec<String> = glifos
        .iter()
        .filter_map(|gid| {
            let codigo = mapa_glifo[gid];
            tounicode.get(gid).map(|texto| {
                let destino: String = texto.encode_utf16().map(|u| format!("{u:04X}")).collect();
                format!("<{codigo:02X}> <{destino}>")
            })
        })
        .collect();
    for pedaco in entradas.chunks(100) {
        cmap.push_str(&format!("{} beginbfchar\n", pedaco.len()));
        for linha in pedaco {
            cmap.push_str(linha);
            cmap.push('\n');
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    let mut fluxo_cmap = Stream::new(Dictionary::new(), cmap.into_bytes());
    let _ = fluxo_cmap.compress();
    let cmap_id = doc.add_object(Object::Stream(fluxo_cmap));
    let _ = StringFormat::Hexadecimal;

    let mut encoding = Dictionary::new();
    encoding.set("Type", Object::Name(b"Encoding".to_vec()));
    encoding.set("Differences", Object::Array(diferencas));
    let mut recursos = Dictionary::new();
    recursos.set("XObject", Object::Dictionary(xobjects));
    recursos.set(
        "ProcSet",
        Object::Array(vec![
            Object::Name(b"PDF".to_vec()),
            Object::Name(b"ImageC".to_vec()),
        ]),
    );
    let mut tipo3 = Dictionary::new();
    tipo3.set("Type", Object::Name(b"Font".to_vec()));
    tipo3.set("Subtype", Object::Name(b"Type3".to_vec()));
    tipo3.set("Name", Object::Name(fonte.nome.as_bytes().to_vec()));
    tipo3.set(
        "FontBBox",
        Object::Array(caixa.iter().map(|v| Object::Real(*v)).collect()),
    );
    tipo3.set(
        "FontMatrix",
        Object::Array(vec![
            Object::Real(0.001),
            Object::Integer(0),
            Object::Integer(0),
            Object::Real(0.001),
            Object::Integer(0),
            Object::Integer(0),
        ]),
    );
    tipo3.set("CharProcs", Object::Dictionary(char_procs));
    tipo3.set("Encoding", Object::Dictionary(encoding));
    tipo3.set("FirstChar", Object::Integer(1));
    tipo3.set("LastChar", Object::Integer(glifos.len() as i64));
    tipo3.set("Widths", Object::Array(larguras));
    tipo3.set("Resources", Object::Dictionary(recursos));
    tipo3.set("ToUnicode", Object::Reference(cmap_id));
    let id = doc.add_object(Object::Dictionary(tipo3));
    Some(EmbutidaCor {
        id,
        mapa_glifo,
        descricao: format!(
            "sistema|{}|{}|subset",
            fonte.nome,
            (tamanho_embutido / 1024).max(1)
        ),
        tamanho_embutido,
    })
}
