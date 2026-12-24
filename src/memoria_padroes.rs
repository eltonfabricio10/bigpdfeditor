//! Memória de padrões de detecção, só no computador do usuário.
//!
//! Guarda apenas o tipo de padrão confirmado e quantas vezes ele
//! apareceu — nunca texto, nome de arquivo nem dado do documento.
//! Fica em ~/.local/share/bigpdfeditor/padroes.txt (XDG_DATA_HOME
//! quando válido) e pode ser apagada nas Configurações.

use std::path::PathBuf;

/// Padrão de detecção que um arquivo pode ensinar pros próximos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Padrao {
    /// "()" apertado, sem espaço, é caixinha de marcar. Com o
    /// padrão aprendido, "()" colado na palavra também marca.
    CaixinhaApertada,
    /// Lista numerada "1. item" / "1) item". Com o padrão
    /// aprendido, "1.item" sem espaço também é item da lista.
    ListaNumerada,
}

impl Padrao {
    fn codigo(self) -> &'static str {
        match self {
            Padrao::CaixinhaApertada => "caixinha_apertada",
            Padrao::ListaNumerada => "lista_numerada",
        }
    }

    fn de_codigo(codigo: &str) -> Option<Padrao> {
        match codigo {
            "caixinha_apertada" => Some(Padrao::CaixinhaApertada),
            "lista_numerada" => Some(Padrao::ListaNumerada),
            _ => None,
        }
    }

    fn indice(self) -> usize {
        match self {
            Padrao::CaixinhaApertada => 0,
            Padrao::ListaNumerada => 1,
        }
    }
}

const TOTAL: usize = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoriaPadroes {
    contagens: [u32; TOTAL],
}

impl MemoriaPadroes {
    pub fn caminho() -> PathBuf {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share"))
            })
            .unwrap_or_else(|| PathBuf::from(".local").join("share"));
        base.join("bigpdfeditor").join("padroes.txt")
    }

    pub fn carregar() -> MemoriaPadroes {
        Self::carregar_de(&Self::caminho())
    }

    pub fn carregar_de(caminho: &std::path::Path) -> MemoriaPadroes {
        let bytes = std::fs::read(caminho).unwrap_or_default();
        let texto = String::from_utf8_lossy(&bytes[..bytes.len().min(16 * 1024)]);
        Self::de_texto(&texto)
    }

    /// Só linhas "padrao=contagem" conhecidas entram; qualquer
    /// outra coisa no arquivo é ignorada, nunca reaproveitada.
    pub fn de_texto(texto: &str) -> MemoriaPadroes {
        let mut memoria = MemoriaPadroes::default();
        for linha in texto.lines() {
            let Some((codigo, valor)) = linha.split_once('=') else {
                continue;
            };
            if let Some(padrao) = Padrao::de_codigo(codigo.trim())
                && let Ok(contagem) = valor.trim().parse::<u32>()
            {
                memoria.contagens[padrao.indice()] = contagem.min(999);
            }
        }
        memoria
    }

    pub fn para_texto(&self) -> String {
        let mut texto = String::from("# BigPDFEditor — padrões de detecção aprendidos\n");
        for padrao in [Padrao::CaixinhaApertada, Padrao::ListaNumerada] {
            let contagem = self.contagens[padrao.indice()];
            if contagem > 0 {
                texto.push_str(&format!("{}={contagem}\n", padrao.codigo()));
            }
        }
        texto
    }

    pub fn conhece(&self, padrao: Padrao) -> bool {
        self.contagens[padrao.indice()] > 0
    }

    pub fn vazia(&self) -> bool {
        self.contagens.iter().all(|c| *c == 0)
    }

    /// Registra o padrão confirmado e grava. Devolve se era novo.
    pub fn registrar(&mut self, padrao: Padrao) -> bool {
        let novo = !self.conhece(padrao);
        let contagem = &mut self.contagens[padrao.indice()];
        *contagem = (*contagem + 1).min(999);
        if novo {
            let _ = self.salvar();
        }
        novo
    }

    pub fn salvar(&self) -> std::io::Result<()> {
        self.salvar_em(&Self::caminho())
    }

    pub fn salvar_em(&self, caminho: &std::path::Path) -> std::io::Result<()> {
        if let Some(pasta) = caminho.parent() {
            std::fs::create_dir_all(pasta)?;
        }
        let temporario = caminho.with_extension("tmp");
        std::fs::write(&temporario, self.para_texto())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temporario, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&temporario, caminho)
    }

    /// Apaga a memória aprendida. Arquivo ausente não é erro.
    pub fn apagar() -> std::io::Result<()> {
        Self::apagar_de(&Self::caminho())
    }

    pub fn apagar_de(caminho: &std::path::Path) -> std::io::Result<()> {
        match std::fs::remove_file(caminho) {
            Ok(()) => Ok(()),
            Err(erro) if erro.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(erro) => Err(erro),
        }
    }
}
