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
// Fonte mundial pronta (embutida) e desenho.

/// Uma fonte embutida do conjunto mundial.
pub(super) struct FonteRun {
    pub(super) apelido: String,
    pub(super) chave: String,
    /// GID original -> código do PDF.
    pub(super) mapa_glifo: HashMap<u16, u16>,
    /// Bytes por código: 2 (Type0) ou 1 (Type3 colorida).
    pub(super) bytes_codigo: u8,
}

/// Conjunto de fontes embutidas + decisões de moldagem, pronto
/// pra desenhar qualquer linha dos textos que o geraram.
pub struct MundialPronto {
    pub(super) fontes: Vec<FonteRun>,
    pub(super) estilo: Estilo,
    pub(super) decisoes: Mutex<HashMap<String, String>>,
    pub(super) cache_largura: Mutex<HashMap<String, f64>>,
}

/// Glifo pronto pra desenhar na cópia.
pub(crate) struct GlifoVisual {
    pub(crate) codigo: u16,
    pub(crate) n_bytes: u8,
    /// Cluster é espaço (pra justificar distribuindo nele).
    pub(crate) espaco: bool,
    /// Avanço moldado (fração do tamanho).
    pub(crate) avanco: f64,
    /// Largura declarada no /W (fração), pra ajuste TJ.
    pub(crate) largura_w: f64,
    pub(crate) desloc_x: f64,
    pub(crate) desloc_y: f64,
}

/// Run em ordem visual, pronto pra desenhar.
pub(crate) struct RunVisual {
    pub(crate) apelido: String,
    pub(crate) glifos: Vec<GlifoVisual>,
}

impl MundialPronto {
    pub(super) fn fonte_run(&self, chave: &str) -> Option<&FonteRun> {
        self.fontes.iter().find(|f| f.chave == chave)
    }

    /// Runs visuais da linha, com códigos do PDF.
    pub(crate) fn moldar_visual(&self, linha: &str) -> Option<Vec<RunVisual>> {
        let segmentos = {
            let mut decisoes = self.decisoes.lock().ok()?;
            moldar_segmentos(linha, &self.estilo, &mut decisoes, false)?
        };
        let mut runs = Vec::new();
        for segmento in segmentos {
            let chave = chave_fonte(&segmento.fonte);
            // Fonte colorida pode vir em partes (Type3 de 1 byte):
            // escolhe a parte que tem os glifos do segmento.
            let fonte_run = self
                .fontes
                .iter()
                .filter(|f| f.chave == chave)
                .find(|f| {
                    segmento
                        .glifos
                        .iter()
                        .all(|g| g.gid == 0 || f.mapa_glifo.contains_key(&g.gid))
                })
                .or_else(|| self.fonte_run(&chave));
            let Some(fonte_run) = fonte_run else {
                continue;
            };
            let glifos = segmento
                .glifos
                .iter()
                .map(|g| {
                    // Glifo fora do subset (linha diferente da
                    // embutida): cai pro glifo do cmap do cluster,
                    // se ele entrou; senão .notdef.
                    let codigo = fonte_run
                        .mapa_glifo
                        .get(&g.gid)
                        .copied()
                        .or_else(|| {
                            g.cluster.chars().next().and_then(|c| {
                                segmento
                                    .fonte
                                    .glifo(c)
                                    .and_then(|gid| fonte_run.mapa_glifo.get(&gid).copied())
                            })
                        })
                        .unwrap_or(0);
                    GlifoVisual {
                        codigo,
                        n_bytes: fonte_run.bytes_codigo,
                        espaco: g.cluster == " ",
                        avanco: g.avanco,
                        largura_w: segmento.fonte.largura_glifo(g.gid),
                        desloc_x: g.desloc_x,
                        desloc_y: g.desloc_y,
                    }
                })
                .collect();
            runs.push(RunVisual {
                apelido: fonte_run.apelido.clone(),
                glifos,
            });
        }
        Some(runs)
    }

    /// Largura moldada em fração do tamanho (com cache: a quebra
    /// de linha mede muito).
    pub fn largura(&self, texto: &str) -> f64 {
        if let Ok(cache) = self.cache_largura.lock()
            && let Some(largura) = cache.get(texto)
        {
            return *largura;
        }
        let largura = self
            .decisoes
            .lock()
            .ok()
            .and_then(|mut decisoes| moldar_segmentos(texto, &self.estilo, &mut decisoes, false))
            .map(|segmentos| {
                segmentos
                    .iter()
                    .flat_map(|s| s.glifos.iter())
                    .map(|g| g.avanco)
                    .sum()
            })
            .unwrap_or_else(|| texto.chars().count() as f64 * 0.5);
        if let Ok(mut cache) = self.cache_largura.lock()
            && cache.len() < 4096
        {
            cache.insert(texto.to_string(), largura);
        }
        largura
    }

    /// Dá pra desenhar esse texto com as fontes embutidas?
    /// (.notdef de caractere sem fonte no sistema não derruba:
    /// o resto sai certo e o buraco é visível, não um "?".)
    pub fn cobre(&self, texto: &str) -> bool {
        let texto: String = texto
            .chars()
            .filter(|c| !matches!(c, '\n' | '\r' | '\t'))
            .collect();
        let segmentos =
            self.decisoes.lock().ok().and_then(|mut decisoes| {
                moldar_segmentos(&texto, &self.estilo, &mut decisoes, false)
            });
        let Some(segmentos) = segmentos else {
            return false;
        };
        segmentos.iter().all(|segmento| {
            let chave = chave_fonte(&segmento.fonte);
            match self.fonte_run(&chave) {
                Some(fonte_run) => segmento
                    .glifos
                    .iter()
                    .all(|g| g.gid == 0 || fonte_run.mapa_glifo.contains_key(&g.gid)),
                None => false,
            }
        })
    }

    /// Códigos concatenados (só faz sentido com uma fonte só;
    /// o desenho de verdade é run a run em `copia_desenho`).
    pub fn codificar(&self, texto: &str) -> Vec<u8> {
        self.moldar_visual(texto)
            .map(|runs| {
                runs.iter()
                    .flat_map(|run| run.glifos.iter())
                    .flat_map(|g| g.codigo.to_be_bytes())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Resultado de embutir o conjunto mundial.
pub struct MundialEmbutido {
    pub pronta: FontePronta,
    /// (apelido, objeto) de cada fonte, pra registrar nos recursos.
    pub registradas: Vec<(String, ObjectId)>,
    /// Descrições `sistema|nome|kb`, uma por fonte.
    pub descricoes: Vec<String>,
}

/// Embute as fontes necessárias pros `textos` (união do estilo),
/// cada uma em subset só com os glifos moldados usados.
/// `apelidos`: nomes de recurso disponíveis, um por fonte.
pub fn embutir_mundial(
    doc: &mut Document,
    familia: Familia,
    nome: Option<&str>,
    negrito: bool,
    italico: bool,
    textos: &[String],
    apelidos: &[String],
) -> Option<MundialEmbutido> {
    let estilo = Estilo::de(familia, nome, negrito, italico);
    let mut decisoes: HashMap<String, String> = HashMap::new();
    // Por fonte: glifos usados + ToUnicode por glifo.
    pub(super) struct Coleta {
        fonte: Arc<FonteSistema>,
        glifos: BTreeSet<u16>,
        tounicode: BTreeMap<u16, String>,
    }
    let mut coletas: BTreeMap<String, Coleta> = BTreeMap::new();
    let mut sem_fonte = false;
    for texto in textos {
        for linha in texto.split('\n') {
            let segmentos = moldar_segmentos(linha, &estilo, &mut decisoes, true)?;
            for segmento in segmentos {
                let chave = chave_fonte(&segmento.fonte);
                let coleta = coletas.entry(chave).or_insert_with(|| Coleta {
                    fonte: segmento.fonte.clone(),
                    glifos: BTreeSet::new(),
                    tounicode: BTreeMap::new(),
                });
                for glifo in &segmento.glifos {
                    if glifo.gid == 0
                        && glifo
                            .cluster
                            .chars()
                            .any(|c| !c.is_whitespace() && !c.is_control())
                    {
                        // Sem fonte no sistema: sai .notdef +
                        // ActualText, e o status avisa (descricao).
                        sem_fonte = true;
                    }
                    if glifo.gid != 0 {
                        coleta.glifos.insert(glifo.gid);
                        coleta
                            .tounicode
                            .entry(glifo.gid)
                            .or_insert_with(|| glifo.cluster.clone());
                    }
                }
                // Também o glifo sem moldagem de cada caractere:
                // reserva pro desenho de linha quebrada diferente.
                // Na fonte colorida não: imagem de reserva custa
                // KBs e sequência de emoji não quebra no meio.
                if segmento.fonte.tipo() == crate::subset_fonte::TipoFonte::BitmapCor
                    || segmento.fonte.tem_sbix()
                {
                    continue;
                }
                for c in segmento.texto.chars() {
                    if let Some(gid) = segmento.fonte.glifo(c) {
                        coleta.glifos.insert(gid);
                        coleta.tounicode.entry(gid).or_insert_with(|| c.to_string());
                    }
                }
            }
        }
    }
    if coletas.is_empty() {
        return None;
    }
    // Apelidos necessários: 1 por fonte vetorial, 1 por parte de
    // 200 glifos de fonte colorida (Type3 é código de 1 byte).
    let necessarios: usize = coletas
        .values()
        .map(|coleta| {
            if coleta.fonte.tipo() == crate::subset_fonte::TipoFonte::BitmapCor
                || coleta.fonte.tem_sbix()
            {
                coleta.glifos.len().div_ceil(200).max(1)
            } else {
                1
            }
        })
        .sum();
    if necessarios > apelidos.len() {
        return None;
    }
    let mut fontes_run = Vec::new();
    let mut registradas = Vec::new();
    let mut descricoes = Vec::new();
    let primeiro_apelido = apelidos[0].clone();
    let mut apelidos = apelidos.iter();
    for (chave, coleta) in coletas {
        if coleta.fonte.tipo() == crate::subset_fonte::TipoFonte::BitmapCor
            || coleta.fonte.tem_sbix()
        {
            let glifos: Vec<u16> = coleta.glifos.iter().copied().collect();
            for parte in glifos.chunks(200) {
                let apelido = apelidos.next()?;
                let embutida = embutir_fonte_cor(doc, &coleta.fonte, parte, &coleta.tounicode)?;
                registradas.push((apelido.clone(), embutida.id));
                if !descricoes.contains(&embutida.descricao) {
                    descricoes.push(embutida.descricao.clone());
                }
                fontes_run.push(FonteRun {
                    apelido: apelido.clone(),
                    chave: chave.clone(),
                    mapa_glifo: embutida.mapa_glifo,
                    bytes_codigo: 1,
                });
            }
        } else {
            let apelido = apelidos.next()?;
            // Estilo da face de reserva de verdade (não o
            // pedido): é ele que a cópia relê ao reabrir.
            let embutida = embutir_glifos(
                doc,
                &coleta.fonte,
                &coleta.glifos,
                &coleta.tounicode,
                coleta.fonte.negrito(),
                coleta.fonte.italico(),
            )?;
            registradas.push((apelido.clone(), embutida.id));
            if !descricoes.contains(&embutida.descricao) {
                descricoes.push(embutida.descricao.clone());
            }
            fontes_run.push(FonteRun {
                apelido: apelido.clone(),
                chave,
                mapa_glifo: embutida.mapa_glifo,
                bytes_codigo: 2,
            });
        }
    }
    if sem_fonte {
        descricoes.push("semfonte".to_string());
    }
    let pronta = FontePronta {
        apelido: primeiro_apelido,
        codificador: Codificador::Mundial(Arc::new(MundialPronto {
            fontes: fontes_run,
            estilo,
            decisoes: Mutex::new(decisoes),
            cache_largura: Mutex::new(HashMap::new()),
        })),
        larguras: None,
        descricao: descricoes.first().cloned().unwrap_or_default(),
        engrossar: 0.0,
    };
    Some(MundialEmbutido {
        pronta,
        registradas,
        descricoes,
    })
}
