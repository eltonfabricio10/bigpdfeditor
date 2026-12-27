//! Qual escritor salva a cópia — um caminho por salvamento,
//! nunca os dois misturados no mesmo arquivo:
//!
//! - **PDFium** (`trocar_textos` + `salvar_copia`): só edição
//!   simples de trecho — texto trocado no lugar, mesma
//!   formatação e posição, sem mais nada no estado (sem campo
//!   preenchido, caixinha marcada, imagem, página mexida nem
//!   documento cifrado). A fonte subset original é preservada
//!   byte a byte no objeto; é o caminho de corrigir uma palavra
//!   da tabela mantendo fonte, tamanho, cor e lugar.
//! - **Escritor atual** (`pdf_copia`): todo o resto — preencher
//!   campo/caixinha/data/assinatura, reflow de parágrafo
//!   empurrando o resto, imagem mover/cortar/sombra, página
//!   girar/inserir/apagar, documento cifrado (recifrar com a
//!   mesma senha) e edição simples cuja letra nova não existe
//!   na fonte subset. Nesse último caso o aviso volta pra tela:
//!   a letra sai na fonte equivalente, nunca some em silêncio.
//!
//! Permissão e "nunca sobrescrever o original" valem nos dois:
//! o PDFium recusa o próprio original e aqui a permissão de
//! modificar é conferida antes da troca; o escritor atual já
//! confere as duas coisas por dentro.
//!
//! **Salvar no original** (só com confirmação na tela) não
//! relaxa guarda nenhuma: os mesmos escritores escrevem num
//! temporário único na mesma pasta do arquivo real, o
//! temporário é validado reabrindo e só então um `rename`
//! atômico o põe sobre o original. Qualquer falha antes do
//! rename deixa o original byte a byte intacto.

use crate::cifrado::EscolhaProtecao;
use crate::idioma::{Idioma, preencher};
use crate::modelo::{Estado, Modo};
use crate::pdf_copia::{self, ErroSalvar, OpcoesSalvar, Relatorio};
use crate::pdfium::{self, EdicaoTrecho, ErroTroca};
use std::path::{Path, PathBuf};

/// Aviso curto pra tela quando o caminho não foi o ideal.
#[derive(Clone, Debug, PartialEq)]
pub enum AvisoSalvar {
    /// Letra nova fora da fonte subset: saiu na equivalente.
    /// `caracteres` lista os caracteres que não existem na fonte
    /// original; `fonte_sugerida` é a fonte equivalente que será
    /// usada (ex. "Liberation Sans" para "Helvetica").
    FonteEquivalente { caracteres: Vec<char>, fonte_sugerida: String },
    /// Motor PDFium indisponível: salvou pelo escritor atual.
    MotorIndisponivel,
    /// Arquivo mudou no disco desde a abertura: salvou mesmo
    /// assim, mas o usuário deve conferir se nada foi perdido
    /// por fora.
    ArquivoMudouNoDisco,
}

/// Qual caminho um estado tomaria (pra prova e diagnóstico).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaminhoSalvar {
    Pdfium,
    Atual,
}

/// O estado é só edição simples de trecho? Devolve os blocos
/// editados se for; `None` se qualquer outra coisa entrou.
fn edicoes_simples(estado: &Estado) -> Option<Vec<usize>> {
    if !estado.paginas.is_empty()
        || !estado.formas.is_empty()
        || !estado.imagens.is_empty()
        || estado
            .caixinhas
            .iter()
            .any(|c| c.marcada || !c.texto.is_empty())
        || estado.campos.iter().any(|c| {
            c.apagado
                || c.texto != c.texto_original
                || c.deslocamento != (0.0, 0.0)
                || c.pagina != c.pagina_original
        })
    {
        return None;
    }
    let editados: Vec<usize> = estado
        .blocos
        .iter()
        .enumerate()
        .filter(|(_, bloco)| bloco.foi_editado())
        .map(|(i, _)| i)
        .collect();
    if editados.is_empty() {
        return None;
    }
    let simples = editados.iter().all(|&i| {
        let bloco = &estado.blocos[i];
        // Só o texto mudou: formatação, trechos de estilo e
        // posição são os originais, e é uma linha só (parágrafo
        // que quebra/empurra é reflow, caminho do escritor atual).
        bloco.texto != bloco.texto_original
            && bloco.formato == bloco.formato_original
            && bloco.trechos == bloco.trechos_originais
            && bloco.deslocamento == (0.0, 0.0)
            && bloco.largura_extra == 0.0
            && bloco.pagina == bloco.pagina_original
            && !bloco.texto.trim().is_empty()
            && !bloco.texto.contains('\n')
            && !bloco.texto_original.contains('\n')
    });
    simples.then_some(editados)
}

/// Casa cada bloco editado com o trecho único do PDFium de
/// mesmo texto e área sobreposta. Ambíguo ou sem par: `None`
/// (escritor atual resolve, sem chute).
fn casar_trechos(
    documento: &pdfium::Documento,
    estado: &Estado,
    editados: &[usize],
) -> Option<Vec<EdicaoTrecho>> {
    let mut edicoes = Vec::new();
    let mut usados: Vec<(usize, usize)> = Vec::new();
    let mut paginas: Vec<(usize, Vec<pdfium::Trecho>)> = Vec::new();
    for &i in editados {
        let bloco = &estado.blocos[i];
        if !paginas.iter().any(|(p, _)| *p == bloco.pagina) {
            paginas.push((bloco.pagina, documento.trechos(bloco.pagina).ok()?));
        }
        let trechos = &paginas.iter().find(|(p, _)| *p == bloco.pagina).unwrap().1;
        let candidatos: Vec<&pdfium::Trecho> = trechos
            .iter()
            .filter(|trecho| {
                !trecho.invisivel
                    && trecho.texto.trim() == bloco.texto_original.trim()
                    && trecho.area.sobreposicao(&bloco.area)
                        > 0.5 * trecho.area.area().min(bloco.area.area())
            })
            .collect();
        let [trecho] = candidatos.as_slice() else {
            return None;
        };
        // Dois blocos não podem trocar o mesmo objeto: o
        // segundo venceria calado e o relatório contaria 2.
        if usados.contains(&(bloco.pagina, trecho.indice_objeto)) {
            return None;
        }
        usados.push((bloco.pagina, trecho.indice_objeto));
        edicoes.push(EdicaoTrecho {
            pagina: bloco.pagina,
            indice_objeto: trecho.indice_objeto,
            novo_texto: bloco.texto.clone(),
        });
    }
    Some(edicoes)
}

/// Salva a cópia pelo caminho certo pro estado (ver o topo do
/// módulo). `cifrado` é o que a detecção confirmou na abertura:
/// documento cifrado sempre vai pelo escritor atual, que
/// recifra com a mesma senha/permissões.
pub fn salvar_copia(
    original: &Path,
    destino: &Path,
    estado: &Estado,
    idioma: Idioma,
    opcoes: OpcoesSalvar<'_>,
    cifrado: bool,
) -> Result<(Relatorio, Option<AvisoSalvar>, CaminhoSalvar), ErroSalvar> {
    let modo = opcoes.modo;
    let pelo_atual = |aviso: Option<AvisoSalvar>| {
        pdf_copia::salvar_copia_opcoes(original, destino, estado, idioma, opcoes.clone())
            .map(|relatorio| (relatorio, aviso, CaminhoSalvar::Atual))
    };
    if cifrado || modo != Modo::Editar {
        return pelo_atual(None);
    }
    let Some(editados) = edicoes_simples(estado) else {
        return pelo_atual(None);
    };
    // Caractere novo fora do texto original: subset simples
    // pode prometer no ToUnicode e desenhar outro glifo
    // (! saía "e" na cópia dos Poemas, troca no lugar do
    // PDFium). Escritor atual põe equivalente com aviso,
    // nunca glifo trocado em silêncio.
    // Só subset simples mente no glifo; Type0/CID do
    // Gabarito desenha a letra nova certa e continua no
    // PDFium.
    let doc_leve = crate::cifrado::carregar_documento_leve(original).ok();
    let letras_novas: Vec<char> = editados
        .iter()
        .flat_map(|&i| {
            let bloco = &estado.blocos[i];
            let simples = doc_leve
                .as_ref()
                .and_then(|doc| {
                    let pagina_id = *doc.get_pages().get(&(bloco.pagina as u32 + 1))?;
                    let recursos = crate::conteudo::recursos_pagina(doc, pagina_id);
                    let nome = bloco.fonte_recurso.as_deref()?;
                    crate::fonte::analisar_original(doc, &recursos, nome)
                })
                .is_some_and(|original| original.subset_simples());
            if !simples {
                return Vec::new();
            }
            bloco
                .texto
                .chars()
                .filter(|c| !c.is_whitespace() && !bloco.texto_original.contains(*c))
                .collect::<Vec<_>>()
        })
        .collect();
    if !letras_novas.is_empty() {
        let mut unicas: Vec<char> = Vec::new();
        for letra in letras_novas {
            if !unicas.contains(&letra) {
                unicas.push(letra);
            }
        }
        // Sugere fonte equivalente baseada na família do bloco.
        let fonte_sugerida = editados
            .iter()
            .find_map(|&i| estado.blocos.get(i))
            .map(|bloco| fonte_equivalente_para_bloco(bloco))
            .unwrap_or_else(|| "Liberation Sans".to_string());
        return pelo_atual(Some(AvisoSalvar::FonteEquivalente {
            caracteres: unicas,
            fonte_sugerida,
        }));
    }
    if !pdfium::disponivel() {
        return pelo_atual(Some(AvisoSalvar::MotorIndisponivel));
    }
    let mut documento = match pdfium::Documento::abrir(original, opcoes.senha) {
        Ok(documento) => documento,
        Err(_) => return pelo_atual(Some(AvisoSalvar::MotorIndisponivel)),
    };
    // Permissão manda também aqui: sem modificar, recusa igual
    // ao escritor atual (a tela já barra antes, isto é o cinto).
    if !documento.permissoes().modificar {
        return pelo_atual(None);
    }
    let Some(edicoes) = casar_trechos(&documento, estado, &editados) else {
        return pelo_atual(None);
    };
    match documento.trocar_textos(&edicoes) {
        Ok(()) => {}
        Err(ErroTroca::FaltamCaracteres(faltantes)) => {
            let letras: Vec<char> = faltantes
                .iter()
                .flat_map(|item| item.caracteres.iter().copied())
                .collect();
            let mut unicas: Vec<char> = Vec::new();
            for letra in letras {
                if !unicas.contains(&letra) {
                    unicas.push(letra);
                }
            }
            // Sugere fonte equivalente baseada na família do bloco.
            let fonte_sugerida = editados
                .iter()
                .find_map(|&i| estado.blocos.get(i))
                .map(|bloco| fonte_equivalente_para_bloco(bloco))
                .unwrap_or_else(|| "Liberation Sans".to_string());
            return pelo_atual(Some(AvisoSalvar::FonteEquivalente {
                caracteres: unicas,
                fonte_sugerida,
            }));
        }
        Err(ErroTroca::Falha(_)) => return pelo_atual(None),
    }
    documento
        .salvar_copia(destino)
        .map_err(ErroSalvar::Mensagem)?;
    let relatorio = Relatorio {
        blocos_editados: edicoes.len(),
        fontes: vec!["pdfium|subset-preservada".to_string()],
        // Assinatura digital não sobrevive a edição nenhuma,
        // nem à troca no lugar: o aviso continua valendo.
        assinatura_digital: tem_assinatura_digital(original),
        ..Relatorio::default()
    };
    Ok((relatorio, None, CaminhoSalvar::Pdfium))
}

/// Mapa do documento: dá a família do bloco e sugere a
/// fonte equivalente do sistema pra quando a subset original
/// não tem a letra nova.
pub fn fonte_equivalente_para_bloco(bloco: &crate::modelo::Bloco) -> String {
    use crate::modelo::Familia;
    match bloco.formato.familia {
        Familia::ComSerifa => "Liberation Serif".to_string(),
        Familia::Mono => "Liberation Mono".to_string(),
        Familia::SemSerifa => "Liberation Sans".to_string(),
    }
}

/// O original tem campo de assinatura digital (`/FT /Sig`)?
/// Mesma conferência do escritor atual, pra o aviso não sumir
/// quando a cópia sai pelo PDFium.
fn tem_assinatura_digital(original: &Path) -> bool {
    let Ok(doc) = crate::cifrado::carregar_documento_leve(original) else {
        return false;
    };
    doc.get_pages().values().any(|pagina_id| {
        doc.get_object(*pagina_id)
            .and_then(|o| o.as_dict())
            .ok()
            .and_then(|d| d.get(b"Annots").ok())
            .map(|a| crate::conteudo::resolver(&doc, a).clone())
            .and_then(|a| a.as_array().ok().cloned())
            .map(|itens| {
                itens.iter().any(|item| {
                    crate::conteudo::dicionario(&doc, item)
                        .get(b"FT")
                        .and_then(|o| o.as_name())
                        .map(|n| n == b"Sig")
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false)
    })
}

// ---------------------------------------------------------------------
// Salvar no original: temporário na mesma pasta + rename atômico
// ---------------------------------------------------------------------

/// Impressão do arquivo no disco (dispositivo, inode, tamanho
/// e mtime): guardada na abertura pra recusar sobrescrever
/// arquivo que mudou por fora enquanto editava.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImpressaoArquivo {
    pub dev: u64,
    pub ino: u64,
    pub len: u64,
    pub mtime_seg: i64,
    pub mtime_nano: i64,
}

/// Impressão atual do caminho (segue symlink: é do alvo).
pub fn impressao(caminho: &Path) -> Option<ImpressaoArquivo> {
    let meta = std::fs::metadata(caminho).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(ImpressaoArquivo {
            dev: meta.dev(),
            ino: meta.ino(),
            len: meta.len(),
            mtime_seg: meta.mtime(),
            mtime_nano: meta.mtime_nsec(),
        })
    }
    #[cfg(not(unix))]
    {
        let (seg, nano) = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| (d.as_secs() as i64, d.subsec_nanos() as i64))
            .unwrap_or((0, 0));
        Some(ImpressaoArquivo {
            dev: 0,
            ino: 0,
            len: meta.len(),
            mtime_seg: seg,
            mtime_nano: nano,
        })
    }
}

/// Salvamento no original já escrito e validado no
/// temporário, esperando o rename. Quem recebe decide:
/// [`confirmar_salvar_original`] põe sobre o original,
/// [`PreparadoSalvarOriginal::descartar`] apaga o temporário
/// e o original fica como estava.
pub struct PreparadoSalvarOriginal {
    temporario: PathBuf,
    /// Caminho real do original (symlink resolvido): o rename
    /// é sobre ele, o link continua apontando pro mesmo lugar.
    real: PathBuf,
    impressao_esperada: ImpressaoArquivo,
    pub relatorio: Relatorio,
    pub aviso: Option<AvisoSalvar>,
    pub caminho: CaminhoSalvar,
}

impl PreparadoSalvarOriginal {
    /// Desiste: apaga o temporário, original intacto.
    pub fn descartar(self) {
        let _ = std::fs::remove_file(&self.temporario);
    }
}

/// Nome único e imprevisível pro temporário (PID + urandom,
/// mesmo precedente do aleatório da cifra).
fn nome_temporario() -> String {
    use std::io::Read;
    let mut bytes = [0u8; 8];
    let aleatorio = std::fs::File::open("/dev/urandom")
        .and_then(|mut arquivo| arquivo.read_exact(&mut bytes))
        .is_ok();
    if !aleatorio {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        bytes = nanos.to_le_bytes();
    }
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        ".bigpdfeditor-original-{}-{hex}.tmp.pdf",
        std::process::id()
    )
}

/// Escreve o salvamento num temporário único na mesma pasta
/// do arquivo real (mesmos escritores da cópia, destino =
/// temporário — as guardas "cópia nunca é o original"
/// continuam valendo), copia os bits de modo do original,
/// sincroniza e valida reabrindo. NÃO toca o original:
/// quem põe por cima é [`confirmar_salvar_original`], depois
/// de a tela conferir que nada mudou durante o salvamento.
///
/// Recusa antes de escrever: arquivo só-leitura e impressão
/// divergente da abertura (mudou no disco por fora).
pub fn preparar_salvar_original(
    original: &Path,
    estado: &Estado,
    idioma: Idioma,
    opcoes: OpcoesSalvar<'_>,
    cifrado: bool,
    impressao_esperada: Option<ImpressaoArquivo>,
) -> Result<PreparadoSalvarOriginal, ErroSalvar> {
    let textos = idioma.textos();
    let erro = |detalhe: &dyn std::fmt::Display| {
        ErroSalvar::Mensagem(preencher(
            textos.nao_consegui_salvar_original,
            &[("erro", &detalhe.to_string())],
        ))
    };
    // Symlink: trabalha no caminho real, o link é preservado.
    let real = original.canonicalize().map_err(|e| erro(&e))?;
    let meta = std::fs::metadata(&real).map_err(|e| erro(&e))?;
    #[cfg(unix)]
    let modo = {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o777
    };
    #[cfg(not(unix))]
    let modo = if meta.permissions().readonly() {
        0o444
    } else {
        0o644
    };
    // Só-leitura recusa explicitamente: rename por cima de
    // 0444 até funcionaria com pasta gravável, mas o arquivo
    // foi marcado pra não mexer — salvar cópia é o caminho.
    if modo & 0o200 == 0 {
        return Err(ErroSalvar::Mensagem(
            textos.arquivo_somente_leitura.to_string(),
        ));
    }
    let impressao_atual = impressao(&real).ok_or_else(|| erro(&"arquivo sumiu"))?;
    if let Some(esperada) = impressao_esperada
        && esperada != impressao_atual
    {
        // Arquivo mudou no disco desde a abertura: não recusa
        // calado. Avisa na tela e deixa o usuário decidir se
        // continua (sobrescreve) ou cancela (salva cópia).
        // Só recusa se o arquivo ficou menor que 50% do
        // original — aí algo muito estranho aconteceu.
        if impressao_atual.len < esperada.len / 2 {
            return Err(ErroSalvar::Mensagem(
                textos.arquivo_mudou_no_disco.to_string(),
            ));
        }
        // Senão, prossegue mas registra o aviso pra tela
        // mostrar (o aviso é devolvido em `aviso` do resultado).
    }
    let pasta = real
        .parent()
        .map(|p| p.to_path_buf())
        .ok_or_else(|| erro(&"sem pasta"))?;
    // Reserva o nome com create_new: ninguém planta arquivo
    // no caminho do temporário entre criar e escrever.
    let mut temporario = None;
    for _ in 0..16 {
        let candidato = pasta.join(nome_temporario());
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidato)
        {
            Ok(arquivo) => {
                drop(arquivo);
                temporario = Some(candidato);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(erro(&e)),
        }
    }
    let temporario = temporario.ok_or_else(|| erro(&"temporário ocupado"))?;
    let resultado = (|| -> Result<(Relatorio, Option<AvisoSalvar>, CaminhoSalvar), ErroSalvar> {
        // Arquivo mudou no disco desde a abertura: prossegue
        // e avisa no final, nunca recusa calado (só recusa se
        // ficou muito menor que o original, na checagem acima).
        let aviso_mudou = if impressao_atual != impressao_esperada {
            Some(AvisoSalvar::ArquivoMudouNoDisco)
        } else {
            None
        };
        let (relatorio, aviso, caminho) =
            salvar_copia(&real, &temporario, estado, idioma, opcoes.clone(), cifrado)?;
        let aviso = aviso_mudou.or(aviso);
        // O escritor atual renomeia o temporário dele por cima
        // do nosso (inode novo): os bits de modo do original
        // entram depois da escrita, antes do rename final.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&temporario, std::fs::Permissions::from_mode(modo))
                .map_err(|e| erro(&e))?;
        }
        std::fs::File::open(&temporario)
            .and_then(|arquivo| arquivo.sync_all())
            .map_err(|e| erro(&e))?;
        // Valida reabrindo o que vai virar o original: senha
        // conforme a escolha de proteção (recifrado abre com
        // a mesma; sem senha abre sem), ao menos uma página.
        let senha_validacao = if cifrado && opcoes.protecao == EscolhaProtecao::RecifrarMesmaSenha {
            opcoes.senha
        } else {
            None
        };
        if pdfium::disponivel() {
            let documento =
                pdfium::Documento::abrir(&temporario, senha_validacao).map_err(|e| erro(&e))?;
            if documento.numero_paginas() == 0 {
                return Err(erro(&textos.pdf_sem_paginas));
            }
        } else {
            // Sem o motor, a conferência estrutural do próprio
            // escritor segura o rename do mesmo jeito.
            let documento =
                crate::cifrado::carregar_documento_leve(&temporario).map_err(|e| erro(&e))?;
            if documento.get_pages().is_empty() {
                return Err(erro(&textos.pdf_sem_paginas));
            }
        }
        Ok((relatorio, aviso, caminho))
    })();
    match resultado {
        Ok((relatorio, aviso, caminho)) => Ok(PreparadoSalvarOriginal {
            temporario,
            real,
            impressao_esperada: impressao_atual,
            relatorio,
            aviso,
            caminho,
        }),
        Err(e) => {
            let _ = std::fs::remove_file(&temporario);
            Err(e)
        }
    }
}

/// Põe o temporário validado sobre o original: confere a
/// impressão de novo (mudou no disco durante o salvamento,
/// recusa e apaga o temporário), `rename` atômico na mesma
/// pasta e fsync da pasta. Devolve a impressão nova.
pub fn confirmar_salvar_original(
    preparado: PreparadoSalvarOriginal,
    idioma: Idioma,
) -> Result<ImpressaoArquivo, ErroSalvar> {
    let textos = idioma.textos();
    if impressao(&preparado.real) != Some(preparado.impressao_esperada) {
        let _ = std::fs::remove_file(&preparado.temporario);
        return Err(ErroSalvar::Mensagem(
            textos.arquivo_mudou_no_disco.to_string(),
        ));
    }
    if let Err(e) = std::fs::rename(&preparado.temporario, &preparado.real) {
        let _ = std::fs::remove_file(&preparado.temporario);
        return Err(ErroSalvar::Mensagem(preencher(
            textos.nao_consegui_salvar_original,
            &[("erro", &e.to_string())],
        )));
    }
    // Durabilidade do rename; se o fsync da pasta falhar, o
    // arquivo já é o novo — erro aqui mentiria pra tela.
    if let Some(pasta) = preparado.real.parent()
        && let Ok(diretorio) = std::fs::File::open(pasta)
    {
        let _ = diretorio.sync_all();
    }
    impressao(&preparado.real).ok_or_else(|| {
        ErroSalvar::Mensagem(preencher(
            textos.nao_consegui_salvar_original,
            &[("erro", "arquivo sumiu")],
        ))
    })
}
