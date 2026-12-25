//! Parte de `modelo.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

/// Imagem que já estava no PDF, identificada pelo objeto original:
/// nome do recurso XObject + ocorrência na página. Mover, apagar ou
/// substituir mexe na invocação desse objeto, sem recorte raster.
#[derive(Clone, Debug, PartialEq)]
pub struct ImagemOriginal {
    pub pagina: usize,
    pub area: Retangulo,
    pub recurso: String,
    pub ocorrencia: usize,
    /// Fração opaca da imagem (SMask): moldura tracejada
    /// transparente sobre texto tem cobertura baixa e não
    /// rouba o clique do texto de dentro.
    pub cobertura_opaca: f64,
    /// Ordem de desenho na página (maior = por cima):
    /// pauta/fundo antes do texto não rouba o clique dele.
    pub ordem_desenho: usize,
}

/// Imagem colocada/movida pelo usuário (pixels RGBA, já com
/// transparência). `Arc` porque o histórico copia o estado e
/// pixel de imagem grande não pode ser copiado a cada retrato.
#[derive(Clone, Debug, PartialEq)]
pub struct Imagem {
    pub pagina: usize,
    pub area: Retangulo,
    pub largura_px: u32,
    pub altura_px: u32,
    pub rgba: std::sync::Arc<[u8]>,
    /// Objeto original a mover/apagar/substituir, quando a imagem
    /// já estava no PDF. `None` = imagem nova.
    pub original: Option<ImagemOriginal>,
    /// Reserva: área original a cobrir de branco, só quando o objeto
    /// original não é alcançável (imagem inline, por exemplo).
    pub cobrir_original: Option<Retangulo>,
    /// Página do original a cobrir (a imagem pode estar em
    /// outra página; a cobertura é na de origem).
    pub cobrir_pagina: Option<usize>,
    /// Trocar o objeto original pelos pixels novos (substituir).
    /// Sem isso, pixels presentes são só prévia do arrasto.
    pub substituir: bool,
    pub apagada: bool,
    /// Giro horário em graus: 0, 90, 180 ou 270. A `area` já é a
    /// caixa envolvente girada; o desenho gira dentro dela.
    pub rotacao: i64,
    /// Ajustes de cor: brilho/contraste -1..1, saturação
    /// 0..2 (1 = original), preto e branco, transparência
    /// 0..1 (0 = opaca). Prévia e cópia aplicam igual.
    pub brilho: f64,
    pub contraste: f64,
    pub saturacao: f64,
    pub preto_branco: bool,
    pub transparencia: f64,
    /// Corte relativo (0..1) dentro da imagem; `None` = inteira.
    pub corte: Option<Retangulo>,
    /// Sombra: intensidade 0..1 (0 = sem sombra, padrão),
    /// distância em pt, direção em graus (0 = direita,
    /// 90 = baixo) e suavidade 0..1 (desfoque da borda).
    pub sombra: f64,
    pub sombra_distancia: f64,
    pub sombra_direcao: f64,
    pub sombra_suavidade: f64,
}

impl Imagem {
    pub fn tem_ajustes(&self) -> bool {
        self.brilho.abs() > 0.001
            || self.contraste.abs() > 0.001
            || (self.saturacao - 1.0).abs() > 0.001
            || self.preto_branco
            || self.transparencia > 0.001
            || self.corte.is_some()
            || self.sombra > 0.001
    }
    /// Deslocamento da sombra (dx, dy) em pt.
    pub fn sombra_deslocamento(&self) -> (f64, f64) {
        let rad = self.sombra_direcao.to_radians();
        (
            self.sombra_distancia * rad.cos(),
            self.sombra_distancia * rad.sin(),
        )
    }
    /// Pixels com ajustes e corte aplicados (RGBA), resolução
    /// cheia.
    pub fn pixels_ajustados(&self) -> (u32, u32, Vec<u8>) {
        crate::imagem_ajustes::aplicar(self)
    }
    /// Pixels da cópia salva: foto reduzida pra ~300 dpi do
    /// tamanho posto (só reduz; assinatura não degrada).
    pub fn pixels_copia(&self) -> (u32, u32, Vec<u8>) {
        crate::imagem_ajustes::aplicar_copia(self)
    }
    /// Prévia de tela com ajustes e corte, reduzida pro alvo
    /// em pixels da folha: tick de slider não paga a cheia.
    pub fn pixels_previa(&self, max_largura: u32, max_altura: u32) -> (u32, u32, Vec<u8>) {
        crate::imagem_ajustes::aplicar_previa(self, max_largura, max_altura)
    }
}

/// Forma desenhada pelo usuário: elemento do documento como
/// imagem/texto — move, redimensiona pelas alças, apaga,
/// desfaz e sai na cópia. Conjunto enxuto, sem virar suíte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoForma {
    Retangulo,
    Elipse,
    Linha,
    Seta,
    Triangulo,
}

/// Linha/desenho vetorial que já estava no PDF e virou
/// elemento: guarda de onde veio (ocorrência do grupo no
/// fluxo, pra cópia omitir o original sem duplicar) e os
/// segmentos como estavam, pra redesenhar igual ao mover/
/// redimensionar (tabela continua tabela, não vira linha só).
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalForma {
    /// Página do desenho original (a forma pode ser
    /// arrastada pra outra; a omissão é nesta).
    pub pagina: usize,
    pub ocorrencia: usize,
    pub area: Retangulo,
    pub cor_borda: Cor,
    pub espessura: f64,
    /// Segmentos (x1, y1, x2, y2) em coordenadas da página
    /// como vieram do documento.
    pub segmentos: Vec<(f64, f64, f64, f64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Forma {
    pub pagina: usize,
    pub tipo: TipoForma,
    pub area: Retangulo,
    pub cor_borda: Cor,
    pub espessura: f64,
    /// `None` = sem preenchimento (só borda).
    pub preenchimento: Option<Cor>,
    /// Veio do documento (linha vetorial clicada): a cópia
    /// omite o desenho original e desenha esta no lugar.
    pub original: Option<OriginalForma>,
    /// Forma do documento apagada: fica como lápide pra
    /// cópia saber que o original sai (desfazer ressuscita).
    pub apagada: bool,
}

impl Forma {
    pub fn nova(pagina: usize, tipo: TipoForma, centro: (f64, f64)) -> Self {
        let (largura, altura) = match tipo {
            TipoForma::Linha | TipoForma::Seta => (140.0, 40.0),
            TipoForma::Elipse => (120.0, 90.0),
            _ => (120.0, 90.0),
        };
        Self {
            pagina,
            tipo,
            area: Retangulo::new(
                (centro.0 - largura / 2.0).max(0.0),
                (centro.1 - altura / 2.0).max(0.0),
                largura,
                altura,
            ),
            cor_borda: Cor::AZUL_CANETA,
            espessura: 2.0,
            preenchimento: None,
            original: None,
            apagada: false,
        }
    }

    /// Forma nascida de linha/desenho do documento, já com
    /// cor e espessura do original.
    pub fn do_documento(
        pagina: usize,
        area: Retangulo,
        cor_borda: Cor,
        espessura: f64,
        original: OriginalForma,
    ) -> Self {
        Self {
            pagina,
            tipo: TipoForma::Linha,
            area,
            cor_borda,
            espessura: espessura.max(0.1),
            preenchimento: None,
            original: Some(original),
            apagada: false,
        }
    }

    /// Mexeu de verdade no desenho do documento? Só clicar
    /// pra selecionar não conta: sem mexer, tela e cópia
    /// deixam o original quieto (nada de reconstruir à toa).
    pub fn original_mexida(&self) -> bool {
        let Some(original) = &self.original else {
            return false;
        };
        if self.apagada {
            return true;
        }
        (self.area.x - original.area.x).abs() > 0.5
            || (self.area.y - original.area.y).abs() > 0.5
            || (self.area.largura - original.area.largura).abs() > 0.5
            || (self.area.altura - original.area.altura).abs() > 0.5
            || self.cor_borda != original.cor_borda
            || (self.espessura - original.espessura).abs() > 0.01
            || self.preenchimento.is_some()
    }

    /// Segmentos do original mapeados pra área atual (mover
    /// translada, redimensionar escala; eixo fino de linha
    /// reta acompanha o centro da área).
    pub fn segmentos_atuais(&self) -> Vec<(f64, f64, f64, f64)> {
        let Some(original) = &self.original else {
            return Vec::new();
        };
        let mapear = |v: f64, origem: f64, tamanho_origem: f64, destino: f64, tamanho: f64| {
            if tamanho_origem.abs() < 0.01 {
                destino + tamanho / 2.0
            } else {
                destino + (v - origem) * tamanho / tamanho_origem
            }
        };
        original
            .segmentos
            .iter()
            .map(|&(x1, y1, x2, y2)| {
                (
                    mapear(
                        x1,
                        original.area.x,
                        original.area.largura,
                        self.area.x,
                        self.area.largura,
                    ),
                    mapear(
                        y1,
                        original.area.y,
                        original.area.altura,
                        self.area.y,
                        self.area.altura,
                    ),
                    mapear(
                        x2,
                        original.area.x,
                        original.area.largura,
                        self.area.x,
                        self.area.largura,
                    ),
                    mapear(
                        y2,
                        original.area.y,
                        original.area.altura,
                        self.area.y,
                        self.area.altura,
                    ),
                )
            })
            .collect()
    }
}

/// Margens da folha em pontos (layout): valem pros
/// alinhamentos e pro refluxo do parágrafo editado. Padrão
/// enxuto de 2 cm quando o conteúdo não diz outra coisa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Margens {
    pub cima: f64,
    pub baixo: f64,
    pub esquerda: f64,
    pub direita: f64,
}

impl Default for Margens {
    fn default() -> Self {
        Self {
            cima: 56.69,
            baixo: 56.69,
            esquerda: 56.69,
            direita: 56.69,
        }
    }
}

/// Posição alinhada na folha: 0 centro horizontal, 1 centro
/// vertical, 2 margem esquerda, 3 margem direita, 4 topo,
/// 5 base. Conta pura, testável.
pub fn alinhar_na_folha(
    area: Retangulo,
    pagina: (f64, f64),
    margens: Margens,
    tipo: u8,
) -> Retangulo {
    let mut nova = area;
    match tipo {
        0 => nova.x = ((pagina.0 - area.largura) / 2.0).max(0.0),
        1 => nova.y = ((pagina.1 - area.altura) / 2.0).max(0.0),
        2 => nova.x = margens.esquerda,
        3 => nova.x = (pagina.0 - margens.direita - area.largura).max(0.0),
        4 => nova.y = margens.cima,
        _ => nova.y = (pagina.1 - margens.baixo - area.altura).max(0.0),
    }
    nova
}

/// Tudo que o usuário alterou. Pequeno de propósito: é isso que o
/// histórico copia pra desfazer, nunca o documento inteiro.
/// Uma página na ordem final do documento editado. `origem` é o
/// índice no PDF original (`None` = página em branco inserida);
/// `rotacao` é o giro extra horário (0/90/180/270) além do que o
/// PDF já tinha. Largura/altura são as da página como exibida,
/// já com o giro extra aplicado.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaginaDoc {
    pub origem: Option<usize>,
    pub rotacao: i64,
    pub largura: f64,
    pub altura: f64,
}

impl PaginaDoc {
    pub fn original(indice: usize, largura: f64, altura: f64) -> Self {
        Self {
            origem: Some(indice),
            rotacao: 0,
            largura,
            altura,
        }
    }
    pub fn em_branco(largura: f64, altura: f64) -> Self {
        Self {
            origem: None,
            rotacao: 0,
            largura,
            altura,
        }
    }
}

/// Gira um retângulo `graus` no sentido horário dentro da página
/// de `largura` × `altura` (origem no canto superior esquerdo).
pub fn girar_retangulo(area: Retangulo, largura: f64, altura: f64, graus: i64) -> Retangulo {
    match graus.rem_euclid(360) {
        90 => Retangulo::new(altura - area.baixo(), area.x, area.altura, area.largura),
        180 => Retangulo::new(
            largura - area.direita(),
            altura - area.baixo(),
            area.largura,
            area.altura,
        ),
        270 => Retangulo::new(area.y, largura - area.direita(), area.altura, area.largura),
        _ => area,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Estado {
    pub campos: Vec<Campo>,
    pub caixinhas: Vec<Caixinha>,
    pub blocos: Vec<Bloco>,
    pub imagens: Vec<Imagem>,
    pub formas: Vec<Forma>,
    /// Páginas na ordem final. Vazio = ordem original, sem giro,
    /// sem inserção nem remoção (o caso comum, sem custo).
    pub paginas: Vec<PaginaDoc>,
    pub margens: Margens,
}

impl Estado {
    /// “Aplicar em todos”: o formato escolhido vai exato pra
    /// cada campo, inclusive o tamanho. O teto automático
    /// (`ajustar_tamanho_ao_campo`) é só pro tamanho herdado
    /// na detecção; reaplicá-lo aqui resetava o tamanho que
    /// o usuário acabou de escolher (16 virava 13,5).
    pub fn aplicar_formato_em_todos_campos(&mut self, formato: &Formatacao) {
        for campo in &mut self.campos {
            campo.formato = formato.clone();
        }
    }

    /// A ordem final difere da original? (página girada, inserida
    /// ou apagada — conta como modificação do documento).
    /// Duplica a página `pagina` logo depois dela: mesma origem
    /// (ou em branco), mesmo giro, e as edições/preenchimentos
    /// dela copiados pra cópia. Quem chama já deslocou os
    /// índices das páginas seguintes (UI) — aqui só entra a
    /// página nova e os itens clonados. `paginas` precisa estar
    /// garantida (não vazia).
    pub fn duplicar_pagina(&mut self, pagina: usize) -> bool {
        let Some(doc) = self.paginas.get(pagina).copied() else {
            return false;
        };
        self.paginas.insert(pagina + 1, doc);
        let mut campos: Vec<Campo> = self
            .campos
            .iter()
            .filter(|c| c.pagina == pagina)
            .cloned()
            .collect();
        for campo in &mut campos {
            campo.pagina = pagina + 1;
            campo.pagina_original = pagina + 1;
        }
        self.campos.extend(campos);
        let mut caixinhas: Vec<Caixinha> = self
            .caixinhas
            .iter()
            .filter(|c| c.pagina == pagina)
            .cloned()
            .collect();
        for caixinha in &mut caixinhas {
            caixinha.pagina = pagina + 1;
        }
        self.caixinhas.extend(caixinhas);
        let mut blocos: Vec<Bloco> = self
            .blocos
            .iter()
            .filter(|b| b.pagina == pagina)
            .cloned()
            .collect();
        for bloco in &mut blocos {
            bloco.pagina = pagina + 1;
            bloco.pagina_original = pagina + 1;
        }
        self.blocos.extend(blocos);
        let mut imagens: Vec<Imagem> = self
            .imagens
            .iter()
            .filter(|i| i.pagina == pagina)
            .cloned()
            .collect();
        for imagem in &mut imagens {
            imagem.pagina = pagina + 1;
            if imagem.cobrir_pagina.is_some() {
                imagem.cobrir_pagina = Some(pagina + 1);
            }
            if let Some(original) = &mut imagem.original {
                original.pagina = pagina + 1;
            }
        }
        self.imagens.extend(imagens);
        let mut formas: Vec<Forma> = self
            .formas
            .iter()
            .filter(|f| f.pagina == pagina)
            .cloned()
            .collect();
        for forma in &mut formas {
            forma.pagina = pagina + 1;
            if let Some(original) = &mut forma.original {
                original.pagina = pagina + 1;
            }
        }
        self.formas.extend(formas);
        true
    }

    pub fn paginas_alteradas(&self, total_original: usize) -> bool {
        if self.paginas.is_empty() {
            return false;
        }
        if self.paginas.len() != total_original {
            return true;
        }
        self.paginas
            .iter()
            .enumerate()
            .any(|(i, p)| p.origem != Some(i) || ((p.rotacao % 360) + 360) % 360 != 0)
    }
}

/// Tipo de ação pra permissão do PDF (mesa única: preencher é
/// função do editar; o clique decide, não há modos na tela).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modo {
    Preencher,
    Editar,
}

/// Uma linha de texto extraída do PDF, com posição.
#[derive(Clone, Debug, PartialEq)]
pub struct LinhaTexto {
    pub texto: String,
    pub area: Retangulo,
    pub tamanho: f64,
}

/// Parte uma linha quebrada em segmentos de estilo, a partir
/// do índice em caracteres do início da linha no texto todo.
/// Devolve (texto, formato do segmento, deslocamento em
/// caracteres dentro da linha, elevação da base em pontos).
pub fn segmentos_linha(
    linha: &str,
    inicio_linha: usize,
    trechos: &[TrechoEstilo],
    formato: &Formatacao,
) -> Vec<(String, Formatacao, usize, f64)> {
    let total = linha.chars().count();
    let mut cortes: Vec<usize> = vec![0, total];
    for trecho in trechos {
        for limite in [trecho.inicio, trecho.fim] {
            if limite > inicio_linha && limite < inicio_linha + total {
                cortes.push(limite - inicio_linha);
            }
        }
    }
    cortes.sort_unstable();
    cortes.dedup();
    let chars: Vec<char> = linha.chars().collect();
    let mut segmentos = Vec::new();
    for janela in cortes.windows(2) {
        let (de, ate) = (janela[0], janela[1]);
        if de >= ate {
            continue;
        }
        let meio = inicio_linha + de;
        let mut formato_segmento = formato.clone();
        let mut elevacao = 0.0;
        if let Some(trecho) = trechos.iter().find(|t| meio >= t.inicio && meio < t.fim) {
            formato_segmento.negrito = trecho.negrito;
            formato_segmento.italico = trecho.italico;
            if let Some(cor) = trecho.cor {
                formato_segmento.cor = cor;
            }
            if let Some(tamanho) = trecho.tamanho {
                formato_segmento.tamanho = tamanho;
            }
            elevacao = trecho.elevacao;
        }
        segmentos.push((
            chars[de..ate].iter().collect::<String>(),
            formato_segmento,
            de,
            elevacao,
        ));
    }
    if segmentos.is_empty() {
        segmentos.push((linha.to_string(), formato.clone(), 0, 0.0));
    }
    segmentos
}
