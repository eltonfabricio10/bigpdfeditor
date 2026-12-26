//! Desfazer/refazer por retratos pequenos do estado editável.
//! O estado é só campos/blocos/imagens (KBs), então copiar é barato
//! e o código fica simples e previsível. Limite de 100 passos.

use crate::modelo::Estado;
use std::collections::VecDeque;

const LIMITE: usize = 100;

#[derive(Default)]
pub struct Historico {
    passados: VecDeque<Estado>,
    futuros: VecDeque<Estado>,
}

impl Historico {
    pub fn new() -> Self {
        Self::default()
    }

    /// Guarda o estado de antes da mudança. Chamar antes de mexer.
    pub fn registrar(&mut self, antes: &Estado) {
        if self.passados.back() == Some(antes) {
            return;
        }
        self.passados.push_back(antes.clone());
        if self.passados.len() > LIMITE {
            self.passados.pop_front();
        }
        self.futuros.clear();
    }

    /// Arrasto que voltou exatamente pra onde estava (alça
    /// ida e volta, recorte ajustado e cancelado): o retrato
    /// registrado no começo do arrasto é igual ao estado
    /// final, então descarta — desfazer não pode ser um
    /// passo vazio que não muda nada na tela. Devolve se
    /// descartou.
    pub fn descartar_se_igual(&mut self, atual: &Estado) -> bool {
        if self.passados.back() == Some(atual) {
            self.passados.pop_back();
            true
        } else {
            false
        }
    }

    pub fn desfazer(&mut self, atual: &Estado) -> Option<Estado> {
        let anterior = self.passados.pop_back()?;
        self.futuros.push_back(atual.clone());
        Some(anterior)
    }

    pub fn refazer(&mut self, atual: &Estado) -> Option<Estado> {
        let proximo = self.futuros.pop_back()?;
        self.passados.push_back(atual.clone());
        Some(proximo)
    }

    pub fn pode_desfazer(&self) -> bool {
        !self.passados.is_empty()
    }
    pub fn pode_refazer(&self) -> bool {
        !self.futuros.is_empty()
    }
    pub fn limpar(&mut self) {
        self.passados.clear();
        self.futuros.clear();
    }
}
