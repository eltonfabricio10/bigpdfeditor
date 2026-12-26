//! Parte de `copia_desenho.rs` quebrada por responsabilidade (módulo pequeno).

#![allow(unused_imports)]
use super::*;

impl Fontes {
    pub(crate) fn new(estado: &Estado, ocupados: std::collections::HashSet<String>) -> Self {
        let mut textos: BTreeMap<String, String> = BTreeMap::new();
        let mut lista: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for bloco in estado.blocos.iter().filter(|b| b.foi_editado()) {
            textos
                .entry(chave_estilo(&bloco.formato))
                .or_default()
                .push_str(&bloco.texto);
            lista
                .entry(chave_estilo(&bloco.formato))
                .or_default()
                .push(bloco.texto.clone());
        }
        for campo in estado.campos.iter().filter(|c| !c.texto.is_empty()) {
            textos
                .entry(chave_estilo(&campo.formato))
                .or_default()
                .push_str(&campo.texto);
            lista
                .entry(chave_estilo(&campo.formato))
                .or_default()
                .push(campo.texto.clone());
        }
        Self {
            registradas: BTreeMap::new(),
            cache: BTreeMap::new(),
            mundial_falhou: std::collections::HashSet::new(),
            textos_por_estilo: textos,
            lista_textos_por_estilo: lista,
            proximo: 0,
            ocupados,
            descricoes: Vec::new(),
        }
    }

    pub(super) fn registrar(
        &mut self,
        apelido: String,
        id: ObjectId,
        pronta: FontePronta,
    ) -> FontePronta {
        self.registradas.insert(apelido.clone(), id);
        if !self.descricoes.contains(&pronta.descricao) {
            self.descricoes.push(pronta.descricao.clone());
        }
        let mut pronta = pronta;
        pronta.apelido = apelido;
        pronta
    }

    pub(super) fn novo_apelido(&mut self) -> String {
        loop {
            let apelido = format!("BPE{}", self.proximo);
            self.proximo += 1;
            if !self.ocupados.contains(&apelido) {
                self.ocupados.insert(apelido.clone());
                return apelido;
            }
        }
    }

    /// Registra fonte original de outro recurso (Form) nos
    /// recursos da página com apelido novo.
    pub(crate) fn registrar_original(
        &mut self,
        id: lopdf::ObjectId,
        pronta: FontePronta,
    ) -> FontePronta {
        let apelido = self.novo_apelido();
        self.registrar(apelido, id, pronta)
    }

    /// Fonte padrão do PDF (Helvetica/Times/Courier).
    pub(super) fn padrao(&mut self, doc: &mut Document, formato: &Formatacao) -> FontePronta {
        let nome_pdf = formato
            .familia
            .nome_pdf(formato.negrito, formato.italico)
            .to_string();
        let chave = format!("padrao-{nome_pdf}");
        if let Some(pronta) = self.cache.get(&chave) {
            return pronta.clone();
        }
        let mut dict = Dictionary::new();
        dict.set("Type", Object::Name(b"Font".to_vec()));
        dict.set("Subtype", Object::Name(b"Type1".to_vec()));
        dict.set("BaseFont", Object::Name(nome_pdf.as_bytes().to_vec()));
        dict.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
        let id = doc.add_object(Object::Dictionary(dict));
        let apelido = self.novo_apelido();
        let pronta = self.registrar(
            apelido,
            id,
            FontePronta {
                apelido: String::new(),
                codificador: Codificador::WinAnsi,
                larguras: None,
                descricao: format!("padrao|{nome_pdf}"),
                engrossar: 0.0,
            },
        );
        self.cache.insert(chave, pronta.clone());
        pronta
    }

    /// Fonte do sistema embutida, se houver e cobrir o texto.
    pub(super) fn embutida(
        &mut self,
        doc: &mut Document,
        formato: &Formatacao,
    ) -> Option<FontePronta> {
        let texto = self
            .textos_por_estilo
            .get(&chave_estilo(formato))
            .cloned()
            .unwrap_or_default();
        self.embutida_texto(doc, formato, &texto)
    }

    /// Igual a `embutida`, com o texto dado (família exata do
    /// documento não está na união por estilo do bloco).
    pub(super) fn embutida_texto(
        &mut self,
        doc: &mut Document,
        formato: &Formatacao,
        texto: &str,
    ) -> Option<FontePronta> {
        // Subset cobre só o texto embutido: cache por estilo +
        // texto, senão o segundo bloco da mesma família exata
        // herdava subset sem os caracteres dele.
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            texto.hash(&mut h);
            h.finish()
        };
        let chave = format!("embutida-{}-{hash:x}", chave_estilo(formato));
        if let Some(pronta) = self.cache.get(&chave) {
            return Some(pronta.clone());
        }
        let texto = texto.to_string();
        let Some((id, pronta)) = fonte::embutir_formatacao(
            doc,
            formato.familia,
            formato.nome_fonte.as_deref(),
            formato.negrito,
            formato.italico,
            &texto,
        ) else {
            // Fonte restrita (fsType): regra dela, e o status
            // explica em vez de cair pra padrão calado.
            if let Some(sistema) = crate::fonte_sistema::localizar_formatacao(
                formato.familia,
                formato.nome_fonte.as_deref(),
                formato.negrito,
                formato.italico,
            ) && sistema.restrita()
            {
                let descricao = format!("restrita|{}", sistema.nome);
                if !self.descricoes.contains(&descricao) {
                    self.descricoes.push(descricao);
                }
            }
            return None;
        };
        let apelido = self.novo_apelido();
        let pronta = self.registrar(apelido, id, pronta);
        self.cache.insert(chave, pronta.clone());
        Some(pronta)
    }

    /// Conjunto mundial embutido (runs com fonte de reserva por
    /// script, moldados), se der pra montar.
    pub(super) fn mundial(
        &mut self,
        doc: &mut Document,
        formato: &Formatacao,
    ) -> Option<FontePronta> {
        let chave = format!("mundial-{}", chave_estilo(formato));
        if let Some(pronta) = self.cache.get(&chave) {
            return Some(pronta.clone());
        }
        if self.mundial_falhou.contains(&chave) {
            return None;
        }
        let textos = self
            .lista_textos_por_estilo
            .get(&chave_estilo(formato))
            .cloned()
            .unwrap_or_default();
        if textos.is_empty() {
            return None;
        }
        let apelidos: Vec<String> = (0..32).map(|_| self.novo_apelido()).collect();
        let Some(embutido) = crate::texto_mundial::embutir_mundial(
            doc,
            formato.familia,
            formato.nome_fonte.as_deref(),
            formato.negrito,
            formato.italico,
            &textos,
            &apelidos,
        ) else {
            self.mundial_falhou.insert(chave);
            return None;
        };
        for (apelido, id) in &embutido.registradas {
            self.registradas.insert(apelido.clone(), *id);
        }
        for descricao in &embutido.descricoes {
            if !self.descricoes.contains(descricao) {
                self.descricoes.push(descricao.clone());
            }
        }
        let pronta = embutido.pronta;
        self.cache.insert(chave, pronta.clone());
        Some(pronta)
    }

    /// Fonte pra redesenhar um bloco editado: original reutilizada
    /// quando o estilo não mudou e a codificação cobre; senão a
    /// equivalente do sistema embutida; senão a padrão.
    pub(crate) fn para_bloco(
        &mut self,
        doc: &mut Document,
        recursos: &Dictionary,
        recurso_original: Option<&str>,
        bloco: &crate::modelo::Bloco,
    ) -> FontePronta {
        // Texto que precisa de moldagem (árabe, hebraico, marcas,
        // emoji...) não sai certo nem na fonte original nem numa
        // fonte só sem moldar: vai pelo caminho mundial.
        if crate::texto_mundial::precisa_shaping(&bloco.texto)
            && let Some(pronta) = self.mundial(doc, &bloco.formato)
            && pronta.codificador.cobre(&bloco.texto)
        {
            return pronta;
        }
        // Fonte escolhida pelo nome manda: não reutiliza a
        // original por cima da escolha dele.
        let original_analisado = if bloco.formato.nome_fonte.is_none() {
            recurso_original.and_then(|nome| {
                fonte::analisar_original(doc, recursos, nome)
                    .or_else(|| fonte::analisar_original_em_qualquer_recurso(doc, nome))
            })
        } else {
            None
        };
        if bloco.formato.nome_fonte.is_none()
            && let Some(nome) = recurso_original
            && let Some(original) = &original_analisado
        {
            let mesmo_estilo = original.familia == bloco.formato.familia
                && original.negrito == bloco.formato.negrito
                && original.italico == bloco.formato.italico;
            if mesmo_estilo
                && let Some(mut pronta) =
                    original.reutilizavel_para(&bloco.texto, &bloco.texto_original)
            {
                let na_pagina = recursos
                    .get(b"Font")
                    .map(|f| crate::conteudo::dicionario(doc, f))
                    .is_ok_and(|fontes| fontes.get(nome.as_bytes()).is_ok());
                if !na_pagina && let Some(id) = original.id {
                    return self.registrar_original(id, pronta);
                }
                pronta.apelido = nome.to_string();
                if !self.descricoes.contains(&pronta.descricao) {
                    self.descricoes.push(pronta.descricao.clone());
                }
                return pronta;
            }
        }
        // Original não reutilizável (subset sem o caractere
        // novo da correção): família exata do documento
        // instalada no sistema, antes da genérica — corrigir
        // uma palavra não pode trocar a fonte do bloco.
        if bloco.formato.nome_fonte.is_none()
            && let Some(nome) = &bloco.fonte_original
        {
            let mut formato = bloco.formato.clone();
            formato.nome_fonte = Some(crate::fonte_tela::familia_candidata(nome));
            if let Some(pronta) = self.embutida_texto(doc, &formato, &bloco.texto)
                && pronta.codificador.cobre(&bloco.texto)
            {
                return pronta;
            }
        }
        // Sem família exata instalada: a semelhante pontuada
        // pelas larguras/peso do original, não a genérica da
        // classe (Garamond/caligrafia/ExtraBold caíam nela).
        if bloco.formato.nome_fonte.is_none()
            && let Some(pronta) = self.semelhante(
                doc,
                bloco,
                &bloco.formato.clone(),
                &bloco.texto.clone(),
                original_analisado.as_ref(),
            )
            && pronta.codificador.cobre(&bloco.texto)
        {
            return pronta;
        }
        if let Some(pronta) = self.embutida(doc, &bloco.formato)
            && pronta.codificador.cobre(&bloco.texto)
        {
            return pronta;
        }
        // Uma fonte só não cobre (CJK, emoji...): mundial.
        if let Some(pronta) = self.mundial(doc, &bloco.formato)
            && pronta.codificador.cobre(&bloco.texto)
        {
            return pronta;
        }
        self.padrao(doc, &bloco.formato)
    }

    /// Equivalente semelhante pontuada (larguras/peso/classe
    /// do original), gravada com nome/peso do original pra
    /// reabrir reconhecendo o mesmo bloco e peso. Sem
    /// candidata, `None` e quem chama cai na genérica.
    pub(crate) fn semelhante(
        &mut self,
        doc: &mut Document,
        bloco: &crate::modelo::Bloco,
        formato: &Formatacao,
        texto: &str,
        original: Option<&fonte::FonteOriginal>,
    ) -> Option<FontePronta> {
        let nome_original = original
            .map(|o| o.base_font.clone())
            .or_else(|| bloco.fonte_original.clone())?;
        let peso = original
            .map(|o| o.peso)
            .unwrap_or_else(|| fonte::inferir_peso(&nome_original, formato.negrito));
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            texto.hash(&mut h);
            nome_original.hash(&mut h);
            formato.negrito.hash(&mut h);
            formato.italico.hash(&mut h);
            h.finish()
        };
        let chave = format!("semelhante-{hash:x}");
        if let Some(pronta) = self.cache.get(&chave) {
            return Some(pronta.clone());
        }
        let alvo = crate::fonte_sistema::AlvoSemelhante {
            familia: formato.familia,
            negrito: formato.negrito,
            italico: formato.italico,
            peso,
            altura_x: original.and_then(|o| o.altura_x),
            larguras: original.and_then(|o| o.larguras()),
            nome_original: &nome_original,
            texto,
        };
        let (candidata, pontos) = crate::fonte_sistema::localizar_semelhante(&alvo)?;
        let nome_gravado = crate::fonte_tela::nome_limpo(&nome_original);
        let (id, mut pronta) = crate::fonte_sistema::embutir_fonte_escolhida(
            doc,
            &candidata,
            texto,
            Some(&nome_gravado),
            Some(peso),
        )?;
        pronta.descricao = format!("{}|semelhante{pontos:.2}", pronta.descricao);
        let apelido = self.novo_apelido();
        let pronta = self.registrar(apelido, id, pronta);
        self.cache.insert(chave, pronta.clone());
        Some(pronta)
    }

    /// Fonte pra trecho com estilo próprio: mesma família,
    /// peso/itálico do trecho (original do PDF é a base; trecho
    /// diferente usa equivalente embutida/padrão do estilo).
    pub(crate) fn para_trecho(
        &mut self,
        doc: &mut Document,
        recursos: &Dictionary,
        recurso_original: Option<&str>,
        bloco: &crate::modelo::Bloco,
        formato: &Formatacao,
        texto_trecho: &str,
    ) -> FontePronta {
        let mut copia = bloco.clone();
        copia.formato = formato.clone();
        // Fonte original do próprio trecho (ex.: Garamond-Bold
        // subset da página) reutilizada quando cobre o texto:
        // equivalente do sistema sumia com o segmento.
        if formato.nome_fonte.is_none()
            && let Some(nome) = recurso_original
            && let Some(original) = fonte::analisar_original(doc, recursos, nome)
            && original.negrito == formato.negrito
            && original.italico == formato.italico
            && let Some(mut pronta) =
                original.reutilizavel_para(texto_trecho, &bloco.texto_original)
        {
            pronta.apelido = nome.to_string();
            if !self.descricoes.contains(&pronta.descricao) {
                self.descricoes.push(pronta.descricao.clone());
            }
            return pronta;
        }
        if formato.nome_fonte.is_none()
            && let Some(nome) = &bloco.fonte_original
        {
            let mut exato = formato.clone();
            exato.nome_fonte = Some(crate::fonte_tela::familia_candidata(nome));
            if let Some(pronta) = self.embutida_texto(doc, &exato, texto_trecho)
                && pronta.codificador.cobre(texto_trecho)
            {
                return pronta;
            }
        }
        if formato.nome_fonte.is_none() {
            let original_trecho = recurso_original.and_then(|nome| {
                fonte::analisar_original(doc, recursos, nome)
                    .or_else(|| fonte::analisar_original_em_qualquer_recurso(doc, nome))
            });
            if let Some(pronta) =
                self.semelhante(doc, bloco, formato, texto_trecho, original_trecho.as_ref())
                && pronta.codificador.cobre(texto_trecho)
            {
                return pronta;
            }
        }
        if let Some(pronta) = self.embutida(doc, formato)
            && pronta.codificador.cobre(&copia.texto)
        {
            return pronta;
        }
        if let Some(pronta) = self.mundial(doc, formato)
            && pronta.codificador.cobre(&copia.texto)
        {
            return pronta;
        }
        self.padrao(doc, formato)
    }

    /// Fonte pra campo preenchido: padrão quando cobre (leve);
    /// embutida quando o texto tem caractere fora do WinAnsi.
    pub(crate) fn para_campo(
        &mut self,
        doc: &mut Document,
        formato: &Formatacao,
        texto: &str,
    ) -> FontePronta {
        if formato.nome_fonte.is_none()
            && Codificador::WinAnsi.cobre(texto)
            && !crate::texto_mundial::precisa_shaping(texto)
        {
            return self.padrao(doc, formato);
        }
        if !crate::texto_mundial::precisa_shaping(texto)
            && let Some(pronta) = self.embutida(doc, formato)
            && pronta.codificador.cobre(texto)
        {
            return pronta;
        }
        // Fonte do documento não instalada (Garamond do
        // formulário): semelhante pontuada pelo nome/classe,
        // não Helvetica seca.
        if !crate::texto_mundial::precisa_shaping(texto)
            && let Some(nome) = formato.nome_fonte.as_deref()
            && !matches!(
                crate::fonte_tela::nome_limpo(nome).to_lowercase().as_str(),
                "helvetica" | "times" | "timesnewroman" | "courier" | "symbol" | "zapfdingbats"
            )
        {
            let alvo = crate::fonte_sistema::AlvoSemelhante {
                familia: formato.familia,
                negrito: formato.negrito,
                italico: formato.italico,
                peso: if formato.negrito { 700 } else { 400 },
                altura_x: None,
                larguras: None,
                nome_original: nome,
                texto,
            };
            if let Some((candidata, pontos)) = crate::fonte_sistema::localizar_semelhante(&alvo)
                && let Some((id, mut pronta)) = crate::fonte_sistema::embutir_fonte_escolhida(
                    doc,
                    &candidata,
                    texto,
                    Some(&crate::fonte_tela::nome_limpo(nome)),
                    Some(alvo.peso),
                )
            {
                pronta.descricao = format!("{}|semelhante{pontos:.2}", pronta.descricao);
                let apelido = self.novo_apelido();
                return self.registrar(apelido, id, pronta);
            }
        }
        if let Some(pronta) = self.mundial(doc, formato)
            && pronta.codificador.cobre(texto)
        {
            return pronta;
        }
        if let Some(pronta) = self.embutida(doc, formato)
            && pronta.codificador.cobre(texto)
        {
            return pronta;
        }
        self.padrao(doc, formato)
    }
}
