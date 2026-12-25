//! Gravação segura de arquivo local: temporário único e
//! imprevisível na mesma pasta, criado com `create_new`
//! (symlink plantado não é seguido), modo restrito desde a
//! criação, fsync e rename atômico. Um caminho só pra cópia,
//! config e memória — ninguém reinventa temporário previsível.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

fn sufixo_aleatorio() -> String {
    let mut bytes = [0u8; 8];
    let ok = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .is_ok();
    if !ok {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        bytes = (nanos ^ (std::process::id() as u64) << 32).to_le_bytes();
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Reserva um temporário único na pasta, já aberto e com o
/// modo pedido (unix). Quem chama escreve, sincroniza e
/// renomeia — ou apaga se falhar.
pub(crate) fn temporario_unico(
    pasta: &Path,
    prefixo: &str,
    modo: u32,
) -> std::io::Result<(PathBuf, std::fs::File)> {
    for _ in 0..32 {
        let candidato = pasta.join(format!(
            ".{prefixo}-{}-{}.tmp",
            std::process::id(),
            sufixo_aleatorio()
        ));
        let mut opcoes = std::fs::OpenOptions::new();
        opcoes.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opcoes.mode(modo);
        }
        #[cfg(not(unix))]
        let _ = modo;
        match opcoes.open(&candidato) {
            Ok(arquivo) => return Ok((candidato, arquivo)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "temporário ocupado",
    ))
}

fn pasta_de(destino: &Path) -> PathBuf {
    destino
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| Path::new(".").to_path_buf())
}

/// Modo do destino se ele já existe (preserva), senão o
/// padrão pedido — cópia nova com dado pessoal não nasce
/// legível pra todo mundo só porque o umask deixou.
fn modo_destino(destino: &Path, padrao: u32) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(destino) {
            return meta.permissions().mode() & 0o777;
        }
    }
    padrao
}

/// Grava bytes no destino sem nunca deixar arquivo parcial:
/// temporário único + fsync + rename. Falha apaga o
/// temporário e o destino anterior fica intacto.
pub(crate) fn gravar_atomico(
    destino: &Path,
    dados: &[u8],
    modo_padrao: u32,
) -> std::io::Result<()> {
    let modo = modo_destino(destino, modo_padrao);
    let (temporario, mut arquivo) = temporario_unico(&pasta_de(destino), "bigpdfeditor", modo)?;
    let resultado = arquivo
        .write_all(dados)
        .and_then(|_| arquivo.sync_all())
        .and_then(|_| {
            drop(arquivo);
            std::fs::rename(&temporario, destino)
        });
    if resultado.is_err() {
        let _ = std::fs::remove_file(&temporario);
    }
    resultado
}

/// Lê no máximo `limite` bytes — arquivo gigante ou symlink
/// pra /dev/zero não estoura a memória na abertura.
pub(crate) fn ler_limitado(caminho: &Path, limite: u64) -> Vec<u8> {
    let mut dados = Vec::new();
    if let Ok(arquivo) = std::fs::File::open(caminho) {
        let _ = arquivo.take(limite).read_to_end(&mut dados);
    }
    dados
}

/// Mesmo arquivo por dev/ino (hardlink conta como mesmo).
pub(crate) fn mesmo_arquivo(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(ma), Ok(mb)) = (std::fs::metadata(a), std::fs::metadata(b)) {
            return ma.dev() == mb.dev() && ma.ino() == mb.ino();
        }
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}
