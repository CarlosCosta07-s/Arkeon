//! Arbitragem global e determinística dos 16 canais físicos de áudio DS.
//!
//! Este componente é independente dos players: uma instância deve ser
//! compartilhada por todos os players do runtime. A política de prioridade
//! aqui é explícita e provisória: valores maiores vencem; em empate, a voz
//! mais antiga é preservada. Essa ordenação precisa ser validada contra os
//! callsites e a semântica Nitro/NNS de Pokémon Platinum antes da integração.
//! Não há alocação dinâmica nesta estrutura.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Número de canais físicos de áudio disponíveis no Nintendo DS.
pub const DS_AUDIO_CHANNEL_COUNT: usize = 16;

/// Identidade de uma reserva de canal, protegida contra handles obsoletos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DsAudioChannelHandle {
    channel: u8,
    generation: u64,
}

impl DsAudioChannelHandle {
    /// Índice físico do canal (0..15).
    #[must_use]
    pub const fn channel(self) -> u8 {
        self.channel
    }
}

/// Pedido de reserva de um canal por um player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DsAudioChannelRequest {
    /// Identificador estável atribuído pelo runtime ao player.
    pub owner_id: u64,
    /// Prioridade declarada pela trilha SSEQ.
    pub priority: u8,
}

/// Resultado de uma tentativa de reserva.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsAudioChannelAllocation {
    /// Um canal livre foi reservado.
    Allocated(DsAudioChannelHandle),
    /// Uma voz de prioridade inferior foi substituída.
    Stolen {
        /// Reserva da nova voz.
        handle: DsAudioChannelHandle,
        /// Player que perdeu o canal.
        previous_owner_id: u64,
        /// Reserva antiga que deixou de ser válida.
        previous_handle: DsAudioChannelHandle,
    },
    /// Não havia canal livre e nenhuma voz podia ser substituída.
    Rejected,
}

/// Erros de estado do alocador global.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsAudioChannelError {
    /// O contador de gerações chegou ao limite.
    GenerationExhausted,
    /// O contador de ordem de chegada chegou ao limite.
    AgeCounterExhausted,
}

impl Display for DsAudioChannelError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::GenerationExhausted => formatter.write_str("gerações de canal esgotadas"),
            Self::AgeCounterExhausted => formatter.write_str("contador de idade de canal esgotado"),
        }
    }
}

impl Error for DsAudioChannelError {}

#[derive(Debug, Clone, Copy)]
struct ChannelReservation {
    owner_id: u64,
    priority: u8,
    generation: u64,
    age: u64,
    releasing: bool,
}

/// Alocador fixo compartilhável entre todos os players de áudio do runtime.
///
/// A estrutura não faz I/O, não aloca memória e não mistura amostras. Ela
/// apenas decide qual player possui cada canal físico e invalida handles
/// anteriores quando uma reserva é substituída.
#[derive(Debug, Clone)]
pub struct DsAudioChannelAllocator {
    channels: [Option<ChannelReservation>; DS_AUDIO_CHANNEL_COUNT],
    next_generation: u64,
    next_age: u64,
}

impl Default for DsAudioChannelAllocator {
    fn default() -> Self {
        Self {
            channels: [None; DS_AUDIO_CHANNEL_COUNT],
            next_generation: 1,
            next_age: 1,
        }
    }
}

impl DsAudioChannelAllocator {
    /// Cria um alocador vazio com exatamente 16 canais.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Quantidade de canais atualmente reservados.
    #[must_use]
    pub fn occupied_count(&self) -> usize {
        self.channels.iter().filter(|slot| slot.is_some()).count()
    }

    /// Máscara dos canais reservados.
    #[must_use]
    pub fn occupied_mask(&self) -> u16 {
        self.channels
            .iter()
            .enumerate()
            .fold(0_u16, |mask, (index, slot)| {
                if slot.is_some() {
                    mask | (1_u16 << index)
                } else {
                    mask
                }
            })
    }

    /// Consulta o player proprietário de uma reserva ainda válida.
    #[must_use]
    pub fn owner(&self, handle: DsAudioChannelHandle) -> Option<u64> {
        self.reservation(handle)
            .map(|reservation| reservation.owner_id)
    }

    /// Consulta a prioridade de uma reserva ainda válida.
    #[must_use]
    pub fn priority(&self, handle: DsAudioChannelHandle) -> Option<u8> {
        self.reservation(handle)
            .map(|reservation| reservation.priority)
    }

    /// Atualiza a prioridade de uma reserva ainda válida.
    ///
    /// Isso permite refletir alterações de prioridade emitidas durante a
    /// execução de uma trilha sem liberar e readquirir o canal. Handles
    /// obsoletos nunca alteram a prioridade de uma voz substituta.
    pub fn update_priority(&mut self, handle: DsAudioChannelHandle, priority: u8) -> bool {
        let Some(slot) = self.channels.get_mut(usize::from(handle.channel)) else {
            return false;
        };
        let Some(reservation) = slot.as_mut() else {
            return false;
        };
        if reservation.generation != handle.generation {
            return false;
        }
        reservation.priority = priority;
        true
    }

    /// Reserva um canal ou substitui uma voz de prioridade estritamente menor.
    ///
    /// A busca por canal livre é feita em ordem crescente. Quando todos estão
    /// ocupados, escolhe a menor prioridade e, em empate, a reserva mais antiga.
    /// Prioridades iguais não se substituem. A ordem numérica deve ser
    /// confirmada contra a implementação Nitro/NNS usada pelo Platinum.
    ///
    /// # Errors
    ///
    /// Retorna erro se os contadores monotônicos não puderem avançar.
    pub fn allocate(
        &mut self,
        request: DsAudioChannelRequest,
    ) -> Result<DsAudioChannelAllocation, DsAudioChannelError> {
        self.allocate_with_mask(request, u16::MAX)
    }

    /// Reserva somente canais permitidos pela máscara física.
    ///
    /// Bits zerados nunca são escolhidos nem roubados. A máscara é aplicada
    /// tanto à busca por slots livres quanto à seleção da voz substituível.
    pub fn allocate_with_mask(
        &mut self,
        request: DsAudioChannelRequest,
        allowed_channels: u16,
    ) -> Result<DsAudioChannelAllocation, DsAudioChannelError> {
        let free_channel = self.channels.iter().enumerate().find_map(|(index, slot)| {
            (allowed_channels & (1_u16 << index) != 0 && slot.is_none()).then_some(index)
        });
        let channel_index = if let Some(index) = free_channel {
            index
        } else {
            let Some((index, weakest)) = self
                .channels
                .iter()
                .enumerate()
                .filter(|(index, _)| allowed_channels & (1_u16 << index) != 0)
                .filter_map(|(index, slot)| slot.map(|reservation| (index, reservation)))
                .min_by_key(|(_, reservation)| {
                    (
                        if reservation.releasing {
                            1
                        } else {
                            reservation.priority
                        },
                        reservation.age,
                    )
                })
            else {
                return Ok(DsAudioChannelAllocation::Rejected);
            };
            let effective_priority = if weakest.releasing {
                1
            } else {
                weakest.priority
            };
            if request.priority <= effective_priority {
                return Ok(DsAudioChannelAllocation::Rejected);
            }
            index
        };

        let generation = self.next_generation;
        let next_generation = generation
            .checked_add(1)
            .ok_or(DsAudioChannelError::GenerationExhausted)?;
        let age = self.next_age;
        let next_age = age
            .checked_add(1)
            .ok_or(DsAudioChannelError::AgeCounterExhausted)?;
        let handle = DsAudioChannelHandle {
            channel: channel_index as u8,
            generation,
        };
        let previous = self.channels[channel_index];
        self.channels[channel_index] = Some(ChannelReservation {
            owner_id: request.owner_id,
            priority: request.priority,
            generation,
            age,
            releasing: false,
        });
        self.next_generation = next_generation;
        self.next_age = next_age;

        Ok(match previous {
            Some(reservation) => DsAudioChannelAllocation::Stolen {
                handle,
                previous_owner_id: reservation.owner_id,
                previous_handle: DsAudioChannelHandle {
                    channel: channel_index as u8,
                    generation: reservation.generation,
                },
            },
            None => DsAudioChannelAllocation::Allocated(handle),
        })
    }

    /// Libera uma reserva somente se o handle ainda representar sua geração.
    ///
    /// Um handle antigo nunca pode liberar o canal de uma voz que o substituiu.
    pub fn release(&mut self, handle: DsAudioChannelHandle) -> bool {
        let index = usize::from(handle.channel);
        let Some(slot) = self.channels.get_mut(index) else {
            return false;
        };
        if slot.is_some_and(|reservation| reservation.generation == handle.generation) {
            *slot = None;
            true
        } else {
            false
        }
    }

    /// Libera todos os canais pertencentes a um player.
    ///
    /// Retorna a quantidade de canais liberados.
    pub fn release_owner(&mut self, owner_id: u64) -> usize {
        let mut released = 0;
        for slot in &mut self.channels {
            if slot.is_some_and(|reservation| reservation.owner_id == owner_id) {
                *slot = None;
                released += 1;
            }
        }
        released
    }

    fn reservation(&self, handle: DsAudioChannelHandle) -> Option<ChannelReservation> {
        self.channels
            .get(usize::from(handle.channel))
            .copied()
            .flatten()
            .filter(|reservation| reservation.generation == handle.generation)
    }

    /// Marca uma reserva como nota em release para priorizá-la no próximo roubo.
    pub fn mark_releasing(&mut self, handle: DsAudioChannelHandle) -> bool {
        let Some(slot) = self.channels.get_mut(usize::from(handle.channel)) else {
            return false;
        };
        let Some(reservation) = slot.as_mut() else {
            return false;
        };
        if reservation.generation != handle.generation {
            return false;
        }
        reservation.releasing = true;
        true
    }

    /// Consulta se a reserva ainda válida está em fase de release.
    #[must_use]
    pub fn is_releasing(&self, handle: DsAudioChannelHandle) -> Option<bool> {
        self.reservation(handle)
            .map(|reservation| reservation.releasing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(owner_id: u64, priority: u8) -> DsAudioChannelRequest {
        DsAudioChannelRequest { owner_id, priority }
    }

    fn handle(result: DsAudioChannelAllocation) -> DsAudioChannelHandle {
        match result {
            DsAudioChannelAllocation::Allocated(handle)
            | DsAudioChannelAllocation::Stolen { handle, .. } => handle,
            DsAudioChannelAllocation::Rejected => panic!("reserva esperada"),
        }
    }

    #[test]
    fn allocates_channels_in_stable_order_and_tracks_owners() {
        let mut allocator = DsAudioChannelAllocator::new();
        let first = handle(allocator.allocate(request(10, 20)).unwrap());
        let second = handle(allocator.allocate(request(11, 30)).unwrap());

        assert_eq!(first.channel(), 0);
        assert_eq!(second.channel(), 1);
        assert_eq!(allocator.owner(first), Some(10));
        assert_eq!(allocator.priority(second), Some(30));
        assert_eq!(allocator.occupied_count(), 2);
        assert_eq!(allocator.occupied_mask(), 0b11);
    }

    #[test]
    fn rejects_equal_or_lower_priority_when_all_channels_are_occupied() {
        let mut allocator = DsAudioChannelAllocator::new();
        for owner in 0..DS_AUDIO_CHANNEL_COUNT as u64 {
            assert!(matches!(
                allocator.allocate(request(owner, 50)).unwrap(),
                DsAudioChannelAllocation::Allocated(_)
            ));
        }
        assert_eq!(
            allocator.allocate(request(100, 50)).unwrap(),
            DsAudioChannelAllocation::Rejected
        );
        assert_eq!(
            allocator.allocate(request(101, 49)).unwrap(),
            DsAudioChannelAllocation::Rejected
        );
        assert_eq!(allocator.occupied_count(), DS_AUDIO_CHANNEL_COUNT);
    }

    #[test]
    fn steals_the_oldest_voice_at_the_lowest_priority() {
        let mut allocator = DsAudioChannelAllocator::new();
        let mut original = Vec::new();
        for owner in 0..DS_AUDIO_CHANNEL_COUNT as u64 {
            original.push(handle(
                allocator
                    .allocate(request(owner, if owner < 2 { 10 } else { 20 }))
                    .unwrap(),
            ));
        }

        let replacement = allocator.allocate(request(99, 11)).unwrap();
        let DsAudioChannelAllocation::Stolen {
            handle: new_handle,
            previous_owner_id,
            previous_handle,
        } = replacement
        else {
            panic!("a lower-priority voice should be replaced");
        };
        assert_eq!(new_handle.channel(), 0);
        assert_eq!(previous_owner_id, 0);
        assert_eq!(previous_handle, original[0]);
        assert_eq!(allocator.owner(original[0]), None);
        assert_eq!(allocator.owner(new_handle), Some(99));
    }

    #[test]
    fn stale_handle_cannot_release_a_replacement_voice() {
        let mut allocator = DsAudioChannelAllocator::new();
        let old = handle(allocator.allocate(request(1, 1)).unwrap());
        for owner in 2..=DS_AUDIO_CHANNEL_COUNT as u64 {
            allocator.allocate(request(owner, 10)).unwrap();
        }
        let replacement = handle(allocator.allocate(request(50, 2)).unwrap());

        assert_eq!(old.channel(), replacement.channel());
        assert!(!allocator.release(old));
        assert_eq!(allocator.owner(replacement), Some(50));
        assert!(allocator.release(replacement));
        assert_eq!(allocator.owner(replacement), None);
    }

    #[test]
    fn updates_priority_without_changing_handle_or_owner() {
        let mut allocator = DsAudioChannelAllocator::new();
        let handle = handle(allocator.allocate(request(17, 5)).unwrap());

        assert!(allocator.update_priority(handle, 80));
        assert_eq!(allocator.priority(handle), Some(80));
        assert_eq!(allocator.owner(handle), Some(17));
        assert_eq!(allocator.occupied_count(), 1);
    }

    #[test]
    fn stale_handle_cannot_change_replacement_priority() {
        let mut allocator = DsAudioChannelAllocator::new();
        let old = handle(allocator.allocate(request(1, 1)).unwrap());
        for owner in 2..=DS_AUDIO_CHANNEL_COUNT as u64 {
            allocator.allocate(request(owner, 10)).unwrap();
        }
        let replacement = handle(allocator.allocate(request(50, 2)).unwrap());

        assert!(!allocator.update_priority(old, 255));
        assert_eq!(allocator.priority(replacement), Some(2));
    }

    #[test]
    fn releasing_channel_gets_effective_priority_one_for_stealing() {
        let mut allocator = DsAudioChannelAllocator::new();
        let mut handles = Vec::new();
        for owner in 0..DS_AUDIO_CHANNEL_COUNT as u64 {
            handles.push(
                handle(
                    allocator
                        .allocate(request(owner, if owner == 0 { 10 } else { 2 }))
                        .unwrap(),
                ),
            );
        }

        assert!(allocator.mark_releasing(handles[0]));
        assert_eq!(allocator.is_releasing(handles[0]), Some(true));
        let result = allocator.allocate(request(99, 3)).unwrap();
        assert!(matches!(
            result,
            DsAudioChannelAllocation::Stolen {
                previous_owner_id: 0,
                ..
            }
        ));
        assert_eq!(allocator.is_releasing(handles[0]), None);
    }

    #[test]
    fn allocation_respects_allowed_channel_mask_for_free_and_stolen_slots() {
        let mut allocator = DsAudioChannelAllocator::new();
        let first = handle(
            allocator
                .allocate_with_mask(request(1, 10), 1 << 5)
                .unwrap(),
        );
        assert_eq!(first.channel(), 5);
        assert_eq!(
            allocator.allocate_with_mask(request(2, 9), 1 << 5).unwrap(),
            DsAudioChannelAllocation::Rejected
        );
        let replacement = allocator
            .allocate_with_mask(request(3, 11), 1 << 5)
            .unwrap();
        assert!(matches!(
            replacement,
            DsAudioChannelAllocation::Stolen {
                previous_owner_id: 1,
                ..
            }
        ));
        assert_eq!(allocator.occupied_count(), 1);
        assert_eq!(allocator.occupied_mask(), 1 << 5);
    }

    #[test]
    fn releases_all_channels_owned_by_one_player_only() {
        let mut allocator = DsAudioChannelAllocator::new();
        allocator.allocate(request(7, 10)).unwrap();
        allocator.allocate(request(7, 20)).unwrap();
        allocator.allocate(request(8, 20)).unwrap();

        assert_eq!(allocator.release_owner(7), 2);
        assert_eq!(allocator.occupied_count(), 1);
        assert_eq!(allocator.release_owner(7), 0);
    }

    #[test]
    fn can_reuse_a_freed_channel_without_reviving_old_handles() {
        let mut allocator = DsAudioChannelAllocator::new();
        let old = handle(allocator.allocate(request(1, 10)).unwrap());
        assert!(allocator.release(old));
        let new = handle(allocator.allocate(request(2, 10)).unwrap());

        assert_eq!(new.channel(), old.channel());
        assert_ne!(new, old);
        assert!(!allocator.release(old));
        assert_eq!(allocator.owner(new), Some(2));
    }
}
