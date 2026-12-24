//! Configurações locais, poucas e em texto simples (chave=valor).
//! Fica em ~/.config/bigpdfeditor/config.txt — só no computador dele.

use crate::idioma::Idioma;
use crate::modelo::{Alinhamento, Cor, Formatacao};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tema {
    #[default]
    Automatico,
    Claro,
    Escuro,
}

/// Lateral é apoio: abre sempre entre 260 e 280px, mesmo
/// com config antiga envenenada larga ou janela maximizada.
/// Arrastar pode alargar só na sessão; o guardado nunca
/// passa do teto de abertura, então gigante não persiste.
pub const PAINEL_PADRAO: i32 = 260;
pub const PAINEL_MINIMO: i32 = 180;
pub const PAINEL_TETO_ABERTURA: i32 = 280;
pub const PAINEL_TETO_ARRASTO: i32 = 420;

#[derive(Clone, Debug, Default)]
pub struct Config {
    pub nome: String,
    pub endereco: String,
    pub telefone: String,
    pub cidade: String,
    pub assinatura: String, // caminho da imagem, vazio = nenhuma
    pub formato_padrao: Formatacao,
    pub formato_data: String, // ex.: dd/mm/aaaa
    pub pasta_copia: String,  // vazio = mesma pasta do original
    /// `None` = automático, pelo idioma do sistema.
    pub idioma: Option<Idioma>,
    /// Geometria da janela (propriedade do programa, não do
    /// documento): 0 = nunca guardado, usa o padrão.
    pub janela_largura: i32,
    pub janela_altura: i32,
    pub janela_maximizada: bool,
    pub painel_largura: i32,
    /// Lateral à esquerda (padrão: direita) e ocultada por ele.
    pub painel_esquerda: bool,
    pub painel_oculto: bool,
    /// Barra de menu clássica no topo em vez do botão menu.
    pub barra_classica: bool,
    pub tema: Tema,
}

/// Valor de geometria guardado só vale dentro do são: NaN,
/// negativo ou maior que qualquer tela cai no padrão (0).
pub fn geometria_saneada(valor: &str, minimo: i32, maximo: i32) -> i32 {
    match valor.trim().parse::<f64>() {
        Ok(numero) if numero.is_finite() => {
            let inteiro = numero.round() as i64;
            if inteiro >= minimo as i64 && inteiro <= maximo as i64 {
                inteiro as i32
            } else {
                0
            }
        }
        _ => 0,
    }
}

impl Config {
    pub fn caminho() -> PathBuf {
        // XDG relativo/vazio é inválido pela especificação: ignora.
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from(".config"));
        base.join("bigpdfeditor").join("config.txt")
    }

    /// Largura com que a lateral abre: padrão sensato e teto
    /// de abertura, sem depender de config velha larga.
    pub fn painel_abertura(&self) -> i32 {
        if self.painel_largura > 0 {
            self.painel_largura
                .clamp(PAINEL_PADRAO, PAINEL_TETO_ABERTURA)
        } else {
            PAINEL_PADRAO
        }
    }

    pub fn carregar() -> Config {
        // Arquivo enorme/ilegível não derruba nem é sobrescrito
        // calado na próxima gravação sem o usuário mexer: lê no
        // máximo 256 KB e tolera BOM/UTF-8 inválido.
        let bytes = std::fs::read(Self::caminho()).unwrap_or_default();
        let texto = String::from_utf8_lossy(&bytes[..bytes.len().min(256 * 1024)]);
        Self::de_texto(texto.trim_start_matches('\u{feff}'))
    }

    pub fn salvar(&self) -> std::io::Result<()> {
        let caminho = Self::caminho();
        if let Some(pasta) = caminho.parent() {
            std::fs::create_dir_all(pasta)?;
        }
        // Escrita atômica e só do dono: tem nome/endereço/telefone.
        let temporario = caminho.with_extension("tmp");
        std::fs::write(&temporario, self.para_texto())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temporario, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&temporario, &caminho)
    }

    pub fn de_texto(texto: &str) -> Config {
        let mut c = Config::default();
        for linha in texto.lines() {
            let Some((chave, valor)) = linha.split_once('=') else {
                continue;
            };
            let valor = valor
                .trim()
                .replace("\\\\", "\u{1}")
                .replace("\\n", "\n")
                .replace("\u{1}", "\\");
            match chave.trim() {
                "nome" => c.nome = valor,
                "endereco" => c.endereco = valor,
                "telefone" => c.telefone = valor,
                "cidade" => c.cidade = valor,
                "assinatura" => c.assinatura = valor,
                "formato_data" => c.formato_data = valor,
                "pasta_copia" => c.pasta_copia = valor,
                // "barra" era o jeito da barra antiga (flutuante/
                // fixa): hoje é painel lateral, chave ignorada
                // sem quebrar config antiga.
                "barra" => {}
                // Fonte/tamanho padrão saíram: preencher herda
                // do PDF. Chaves antigas ignoradas sem quebrar.
                "fonte" | "fonte_nome" | "tamanho" => {}
                "cor" => {
                    if let Some(cor) = Cor::de_hex(&valor) {
                        c.formato_padrao.cor = cor;
                    }
                }
                "negrito" => c.formato_padrao.negrito = valor == "sim",
                "italico" => c.formato_padrao.italico = valor == "sim",
                "sublinhado" => c.formato_padrao.sublinhado = valor == "sim",
                "alinhamento" => {
                    c.formato_padrao.alinhamento = match valor.as_str() {
                        "centro" => Alinhamento::Centro,
                        "direita" => Alinhamento::Direita,
                        _ => Alinhamento::Esquerda,
                    }
                }
                "janela_largura" => c.janela_largura = geometria_saneada(&valor, 640, 7680),
                "janela_altura" => c.janela_altura = geometria_saneada(&valor, 480, 4320),
                "janela_maximizada" => c.janela_maximizada = valor == "sim",
                // Config envenenada (360, 640…) não abre
                // gigante nem se regrava: cai no teto de
                // abertura já na leitura.
                "painel_largura" => {
                    c.painel_largura = match valor.trim().parse::<f64>() {
                        Ok(numero) if numero.is_finite() && numero > 0.0 => (numero.round() as i64)
                            .clamp(PAINEL_PADRAO as i64, PAINEL_TETO_ABERTURA as i64)
                            as i32,
                        _ => 0,
                    }
                }
                "painel_esquerda" => c.painel_esquerda = valor == "sim",
                "painel_oculto" => c.painel_oculto = valor == "sim",
                "barra_classica" => c.barra_classica = valor == "sim",
                "tema" => {
                    c.tema = match valor.as_str() {
                        "claro" => Tema::Claro,
                        "escuro" => Tema::Escuro,
                        _ => Tema::Automatico,
                    }
                }
                "idioma" => {
                    c.idioma = if valor == "auto" {
                        None
                    } else {
                        Idioma::de_codigo(&valor)
                    }
                }
                _ => {}
            }
        }
        c
    }

    pub fn para_texto(&self) -> String {
        fn escapar(valor: &str) -> String {
            valor.replace('\\', "\\\\").replace('\n', "\\n")
        }
        format!(
            "# BigPDFEditor — configurações locais\n\
             nome={}\nendereco={}\ntelefone={}\ncidade={}\nassinatura={}\n\
             cor={}\nnegrito={}\nitalico={}\nsublinhado={}\nalinhamento={}\n\
             formato_data={}\npasta_copia={}\nidioma={}\n\
             janela_largura={}\njanela_altura={}\njanela_maximizada={}\npainel_largura={}\npainel_esquerda={}\npainel_oculto={}\nbarra_classica={}\ntema={}\n",
            escapar(&self.nome),
            escapar(&self.endereco),
            escapar(&self.telefone),
            escapar(&self.cidade),
            escapar(&self.assinatura),
            self.formato_padrao.cor.para_hex(),
            if self.formato_padrao.negrito {
                "sim"
            } else {
                "nao"
            },
            if self.formato_padrao.italico {
                "sim"
            } else {
                "nao"
            },
            if self.formato_padrao.sublinhado {
                "sim"
            } else {
                "nao"
            },
            match self.formato_padrao.alinhamento {
                Alinhamento::Centro => "centro",
                Alinhamento::Direita => "direita",
                _ => "esquerda",
            },
            escapar(&self.formato_data),
            escapar(&self.pasta_copia),
            self.idioma.map(|i| i.codigo()).unwrap_or("auto"),
            self.janela_largura,
            self.janela_altura,
            if self.janela_maximizada { "sim" } else { "nao" },
            self.painel_largura,
            if self.painel_esquerda { "sim" } else { "nao" },
            if self.painel_oculto { "sim" } else { "nao" },
            if self.barra_classica { "sim" } else { "nao" },
            match self.tema {
                Tema::Automatico => "auto",
                Tema::Claro => "claro",
                Tema::Escuro => "escuro",
            },
        )
    }

    /// Idioma em uso: o escolhido, ou o do sistema no automático.
    pub fn idioma_em_uso(&self) -> Idioma {
        self.idioma.unwrap_or_else(Idioma::do_sistema)
    }

    /// Formato da data em uso: o definido, ou o padrão do idioma.
    pub fn formato_data_em_uso(&self) -> &str {
        if self.formato_data.trim().is_empty() {
            self.idioma_em_uso().formato_data_padrao()
        } else {
            &self.formato_data
        }
    }

    /// Sugestão pro campo, pelo rótulo. Nunca preenche sozinho:
    /// a interface só mostra e o usuário clica se quiser.
    pub fn sugestao(&self, rotulo: &str) -> Option<&str> {
        let r = rotulo.to_lowercase();
        if r.contains("e-mail") || r.contains("email") {
            return None;
        }
        // Palavra curta ("nom", "nome") só casa como palavra, pra
        // "economia"/"autônomo" não sugerirem o nome.
        let contem = |palavras: &[&str]| {
            palavras.iter().any(|p| {
                if p.chars().count() <= 4 && p.is_ascii() {
                    r.split(|c: char| !c.is_alphanumeric())
                        .any(|palavra| palavra == *p)
                } else {
                    r.contains(p)
                }
            })
        };
        let valor = if contem(&[
            "nome",
            "name",
            "nombre",
            "nom",
            "name",
            "nome",
            "naam",
            "имя",
            "姓名",
            "名前",
            "الاسم",
            "שם",
        ]) {
            &self.nome
        } else if contem(&[
            "endere",
            "rua",
            "avenida",
            "address",
            "direcci",
            "adresse",
            "anschrift",
            "indirizzo",
            "adres",
            "адрес",
            "地址",
            "住所",
            "العنوان",
            "כתובת",
        ]) {
            &self.endereco
        } else if contem(&[
            "telefone",
            "celular",
            "whats",
            "phone",
            "teléfono",
            "telefono",
            "téléphone",
            "telefon",
            "telefoon",
            "телефон",
            "电话",
            "電話",
            "الهاتف",
            "טלפון",
        ]) {
            &self.telefone
        } else if contem(&[
            "cidade",
            "city",
            "ciudad",
            "ville",
            "stadt",
            "città",
            "stad",
            "город",
            "城市",
            "市区町村",
            "المدينة",
            "עיר",
        ]) {
            &self.cidade
        } else {
            return None;
        };
        if valor.is_empty() { None } else { Some(valor) }
    }
}
