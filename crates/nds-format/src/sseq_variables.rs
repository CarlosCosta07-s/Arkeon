//! Variáveis do sequenciador SSEQ e sorteio usado pelos comandos aleatórios.
//!
//! Há 16 variáveis do player (índices 0 a 15) e 16 globais (16 a 31), todas
//! iniciadas em -1. O jogo pode escrever e ler esses valores para mudar o
//! caminho de uma música; por isso o estado pertence ao chamador.

use crate::{SseqComparison, SseqVariableOperation};

/// Quantidade total de variáveis endereçáveis (16 do player e 16 globais).
pub const SSEQ_VARIABLE_COUNT: usize = 32;

/// Índice da primeira variável global.
pub const SSEQ_FIRST_GLOBAL_VARIABLE: u8 = 16;

/// Semente padrão do sorteio. O gerador do hardware não é conhecido; um valor
/// fixo mantém a execução reproduzível.
const DEFAULT_SEED: u32 = 0x4152_4B4E;

/// Variáveis e estado do sorteio de uma execução SSEQ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseqVariables {
    values: [i16; SSEQ_VARIABLE_COUNT],
    random_state: u32,
}

impl Default for SseqVariables {
    fn default() -> Self {
        Self::with_seed(DEFAULT_SEED)
    }
}

impl SseqVariables {
    /// Cria o estado inicial com uma semente escolhida pelo chamador.
    #[must_use]
    pub const fn with_seed(seed: u32) -> Self {
        Self {
            values: [-1; SSEQ_VARIABLE_COUNT],
            // O xorshift não sai do zero.
            random_state: if seed == 0 { DEFAULT_SEED } else { seed },
        }
    }

    /// Valor de uma variável, ou None para um índice inexistente.
    #[must_use]
    pub fn get(&self, index: u8) -> Option<i16> {
        self.values.get(usize::from(index)).copied()
    }

    /// Escreve uma variável. Retorna false para um índice inexistente.
    pub fn set(&mut self, index: u8, value: i16) -> bool {
        match self.values.get_mut(usize::from(index)) {
            Some(slot) => {
                *slot = value;
                true
            }
            None => false,
        }
    }

    /// Reinicia as variáveis do player, preservando as globais.
    pub fn reset_player_variables(&mut self) {
        self.values[..usize::from(SSEQ_FIRST_GLOBAL_VARIABLE)].fill(-1);
    }

    /// Sorteia um inteiro no intervalo fechado entre os dois limites.
    pub(crate) fn random_between(&mut self, first: i16, second: i16) -> i16 {
        let low = i64::from(first.min(second));
        let span = i64::from(first.max(second)) - low + 1;
        let mut state = self.random_state;
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        self.random_state = state;
        // O resultado fica entre `low` e o maior limite, ambos i16.
        (low + ((i64::from(state) * span) >> 32)) as i16
    }

    /// Aplica uma operação B0–B6. Índices inexistentes não têm efeito.
    pub(crate) fn apply(&mut self, operation: SseqVariableOperation, index: u8, operand: i16) {
        let Some(current) = self.get(index) else {
            return;
        };
        let result = match operation {
            SseqVariableOperation::Set => operand,
            SseqVariableOperation::Add => current.wrapping_add(operand),
            SseqVariableOperation::Subtract => current.wrapping_sub(operand),
            SseqVariableOperation::Multiply => current.wrapping_mul(operand),
            SseqVariableOperation::Divide if operand == 0 => current,
            SseqVariableOperation::Divide => current.wrapping_div(operand),
            // Positivo desloca para a esquerda, negativo para a direita.
            SseqVariableOperation::Shift => {
                let amount = u32::from(operand.unsigned_abs() & 31);
                if operand >= 0 {
                    (i32::from(current) << amount) as i16
                } else {
                    (i32::from(current) >> amount) as i16
                }
            }
            SseqVariableOperation::Random => self.random_between(0, operand),
        };
        self.set(index, result);
    }

    /// Avalia uma comparação B8–BD; None para um índice inexistente.
    pub(crate) fn compare(
        &self,
        comparison: SseqComparison,
        index: u8,
        operand: i16,
    ) -> Option<bool> {
        let current = self.get(index)?;
        Some(match comparison {
            SseqComparison::Equal => current == operand,
            SseqComparison::GreaterOrEqual => current >= operand,
            SseqComparison::Greater => current > operand,
            SseqComparison::LessOrEqual => current <= operand,
            SseqComparison::Less => current < operand,
            SseqComparison::NotEqual => current != operand,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_at_minus_one_and_separates_global_variables() {
        let mut variables = SseqVariables::default();
        assert_eq!(variables.get(0), Some(-1));
        assert_eq!(variables.get(31), Some(-1));
        assert_eq!(variables.get(32), None);
        assert!(!variables.set(32, 1));

        variables.set(15, 7);
        variables.set(SSEQ_FIRST_GLOBAL_VARIABLE, 9);
        variables.reset_player_variables();
        assert_eq!(variables.get(15), Some(-1));
        assert_eq!(variables.get(SSEQ_FIRST_GLOBAL_VARIABLE), Some(9));
    }

    #[test]
    fn arithmetic_wraps_and_ignores_division_by_zero() {
        let mut variables = SseqVariables::default();
        variables.apply(SseqVariableOperation::Set, 0, i16::MAX);
        variables.apply(SseqVariableOperation::Add, 0, 1);
        assert_eq!(variables.get(0), Some(i16::MIN));
        variables.apply(SseqVariableOperation::Divide, 0, 0);
        assert_eq!(variables.get(0), Some(i16::MIN));
        variables.apply(SseqVariableOperation::Divide, 0, -1);
        assert_eq!(variables.get(0), Some(i16::MIN));
        variables.apply(SseqVariableOperation::Set, 0, 6);
        variables.apply(SseqVariableOperation::Multiply, 0, 7);
        variables.apply(SseqVariableOperation::Subtract, 0, 2);
        assert_eq!(variables.get(0), Some(40));
        variables.apply(SseqVariableOperation::Shift, 0, 2);
        assert_eq!(variables.get(0), Some(160));
        variables.apply(SseqVariableOperation::Shift, 0, -4);
        assert_eq!(variables.get(0), Some(10));
    }

    #[test]
    fn random_values_stay_inside_either_order_of_bounds() {
        let mut variables = SseqVariables::with_seed(0);
        let mut seen = [false; 5];
        for _ in 0..200 {
            let value = variables.random_between(9, 5);
            assert!((5..=9).contains(&value));
            seen[usize::try_from(value - 5).unwrap()] = true;
            variables.apply(SseqVariableOperation::Random, 1, -3);
            assert!((-3..=0).contains(&variables.get(1).unwrap()));
        }
        assert_eq!(seen, [true; 5]);
        let extreme = variables.random_between(i16::MIN, i16::MAX);
        assert!((i16::MIN..=i16::MAX).contains(&extreme));
    }
}
