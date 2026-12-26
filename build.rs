//! Compila as traduções `po/*.po` pra
//! `locale/<idioma>/LC_MESSAGES/bigpdfeditor.mo` com o `msgfmt`
//! do sistema, pra rodar pelo cargo sem instalar nada.
//!
//! Sem `msgfmt` na máquina, o build NÃO quebra: avisa e a
//! interface cai no msgid (inglês) até instalar os `.mo`.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let raiz = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let locale = raiz.join("locale");
    println!(
        "cargo:rustc-env=BIGPDFEDITOR_LOCALEDIR_DEV={}",
        locale.display()
    );
    println!("cargo:rerun-if-changed=po");

    let Ok(entradas) = std::fs::read_dir(raiz.join("po")) else {
        println!("cargo:rustc-env=BIGPDFEDITOR_TRADUCOES_COMPILADAS=0");
        return;
    };
    let mut pos: Vec<PathBuf> = entradas
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().map(|e| e == "po").unwrap_or(false))
        .collect();
    pos.sort();
    let mut compiladas = false;
    let mut msgfmt_falhou = false;
    for po in pos {
        let Some(idioma) = po.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
            continue;
        };
        let destino = locale
            .join(&idioma)
            .join("LC_MESSAGES")
            .join("bigpdfeditor.mo");
        if let Some(pai) = destino.parent() {
            let _ = std::fs::create_dir_all(pai);
        }
        match Command::new("msgfmt")
            .arg("--check")
            .arg("-o")
            .arg(&destino)
            .arg(&po)
            .output()
        {
            Ok(saida) if saida.status.success() => compiladas = true,
            Ok(saida) => {
                msgfmt_falhou = true;
                println!(
                    "cargo:warning=msgfmt falhou em {}: {}",
                    po.display(),
                    String::from_utf8_lossy(&saida.stderr).trim()
                );
            }
            Err(_) => {
                println!(
                    "cargo:warning=msgfmt não encontrado: traduções não compiladas \
                     (instale gettext; sem ele a interface fica em inglês e os \
                     testes de tradução compilada pulam com aviso)"
                );
                println!("cargo:rustc-env=BIGPDFEDITOR_TRADUCOES_COMPILADAS=0");
                return;
            }
        }
    }
    // A suíte usa esta marca pra pular, com aviso, só o que
    // lê `.mo` compilado quando não há msgfmt — sem esconder
    // falha real de tradução quando ele existe.
    println!(
        "cargo:rustc-env=BIGPDFEDITOR_TRADUCOES_COMPILADAS={}",
        u8::from(compiladas || msgfmt_falhou)
    );
}
