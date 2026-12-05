//! Arbitragem própria dos 16 canais físicos do Nintendo DS.
//!
//! As classes seguem as capacidades observadas no driver de referência:
//! PCM pode usar todos os canais; PSG usa 8–13; noise usa 14–15.
//! A escolha de vítima considera prioridade efetiva e nível do canal.
//! Nenhum código do projeto de referência é incorporado aqui.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Número de canais físicos do Nintendo DS.
pub const DS_AUDIO_CHANNEL_COUNT: usize = 16;

/// Classe de gerador de uma voz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsAudioChannelClass {
    /// Amostra PCM.
    Pcm,
    /// Gerador PSG quadrado.
    Psg,
    /// Gerador PSG de ruído.
    Noise,
}

impl DsAudioChannelClass {
    /// Máscara física permitida para a classe.
    #[must_use]
    pub const fn physical_mask(self) -> u16 {
        match self {
            Self::Pcm => u16::MAX,
            Self::Psg => 0x3F00,
            Self::Noise => 0xC000,
        }
    }

    const fn order(self) -> &'static [u8] {
        const PCM: &[u8] = &[0, 2, 4, 5, 6, 7, 1, 3, 8, 9, 10, 11, 12, 13, 14, 15];
        const PSG: &[u8] = &[8, 9, 10, 11, 12, 13];
        const NOISE: &[u8] = &[14, 15];
        match self {
            Self::Pcm => PCM,
            Self::Psg => PSG,
            Self::Noise => NOISE,
        }
    }
}

/// Identidade geracional de uma reserva física.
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

/// Pedido de reserva de canal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DsAudioChannelRequest {
    /// Identificador exclusivo da instância proprietária.
    pub owner_id: u64,
    /// Prioridade efetiva do player + trilha.
    pub priority: u8,
}

/// Resultado da arbitragem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsAudioChannelAllocation {
    /// Canal livre reservado.
    Allocated(DsAudioChannelHandle),
    /// Canal de outra voz substituído.
    Stolen {
        /// Reserva nova.
        handle: DsAudioChannelHandle,
        /// Owner anterior.
        previous_owner_id: u64,
        /// Handle antigo invalidado.
        previous_handle: DsAudioChannelHandle,
    },
    /// Não existe candidato que possa ser reservado/roubado.
    Rejected,
}

/// Erros do alocador.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsAudioChannelError {
    /// Gerações esgotadas.
    GenerationExhausted,
}

impl Display for DsAudioChannelError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("gerações de canal esgotadas")
    }
}

impl Error for DsAudioChannelError {}

#[derive(Debug, Clone, Copy)]
struct ChannelReservation {
    owner_id: u64,
    priority: u8,
    channel_level: i32,
    generation: u64,
    releasing: bool,
}

/// Alocador de canais compartilhado entre todos os players.
#[derive(Debug, Clone)]
pub struct DsAudioChannelAllocator {
    channels: [Option<ChannelReservation>; DS_AUDIO_CHANNEL_COUNT],
    next_generation: u64,
    locked_channels: u16,
}

impl Default for DsAudioChannelAllocator {
    fn default() -> Self {
        Self::new()
    }
}

impl DsAudioChannelAllocator {
    /// Cria um alocador sem reservas ou canais bloqueados.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            channels: [None; DS_AUDIO_CHANNEL_COUNT],
            next_generation: 1,
            locked_channels: 0,
        }
    }

    /// Reserva com a ordem padrão PCM.
    pub fn allocate(
        &mut self,
        request: DsAudioChannelRequest,
    ) -> Result<DsAudioChannelAllocation, DsAudioChannelError> {
        self.allocate_for_voice(request, DsAudioChannelClass::Pcm, 0, u16::MAX)
    }

    /// Reserva PCM respeitando uma máscara personalizada.
    pub fn allocate_with_mask(
        &mut self,
        request: DsAudioChannelRequest,
        allowed_channels: u16,
    ) -> Result<DsAudioChannelAllocation, DsAudioChannelError> {
        self.allocate_for_voice(request, DsAudioChannelClass::Pcm, 0, allowed_channels)
    }

    /// Reserva uma classe de voz com nível de canal e máscara próprios.
    ///
    /// Primeiro procura um canal livre na ordem específica da classe. Só
    /// depois considera roubo: menor prioridade efetiva, depois menor nível
    /// de canal. Empates restantes preservam a primeira posição da ordem.
    /// Uma voz de prioridade igual pode ser substituída, como no driver DS.
    pub fn allocate_for_voice(
        &mut self,
        request: DsAudioChannelRequest,
        class: DsAudioChannelClass,
        channel_level: i32,
        allowed_channels: u16,
    ) -> Result<DsAudioChannelAllocation, DsAudioChannelError> {
        let mask = allowed_channels & class.physical_mask() & !self.locked_channels;
        let order = class.order();

        for channel in order.iter().copied() {
            let bit = 1_u16 << channel;
            if mask & bit != 0 && self.channels[usize::from(channel)].is_none() {
                return self.reserve(channel, request, channel_level, None);
            }
        }

        let mut victim: Option<u8> = None;
        for channel in order.iter().copied() {
            let bit = 1_u16 << channel;
            if mask & bit == 0 {
                continue;
            }
            let Some(candidate) = self.channels[usize::from(channel)] else {
                continue;
            };
            let effective_priority = if candidate.releasing {
                1
            } else {
                candidate.priority
            };
            let is_better = victim.is_none_or(|current_channel| {
                let current = self.channels[usize::from(current_channel)]
                    .expect("vítima previamente selecionada permanece ocupada");
                let current_priority = if current.releasing {
                    1
                } else {
                    current.priority
                };
                (effective_priority, candidate.channel_level)
                    < (current_priority, current.channel_level)
            });
            if is_better {
                victim = Some(channel);
            }
        }

        let Some(channel) = victim else {
            return Ok(DsAudioChannelAllocation::Rejected);
        };
        let previous = self.channels[usize::from(channel)]
            .expect("vítima previamente selecionada permanece ocupada");
        let effective_priority = if previous.releasing {
            1
        } else {
            previous.priority
        };
        if effective_priority > request.priority {
            return Ok(DsAudioChannelAllocation::Rejected);
        }
        self.reserve(channel, request, channel_level, Some(previous))
    }

    fn reserve(
        &mut self,
        channel: u8,
        request: DsAudioChannelRequest,
        channel_level: i32,
        previous: Option<ChannelReservation>,
    ) -> Result<DsAudioChannelAllocation, DsAudioChannelError> {
        let generation = self.next_generation;
        self.next_generation = generation
            .checked_add(1)
            .ok_or(DsAudioChannelError::GenerationExhausted)?;
        self.channels[usize::from(channel)] = Some(ChannelReservation {
            owner_id: request.owner_id,
            priority: request.priority,
            channel_level,
            generation,
            releasing: false,
        });
        let handle = DsAudioChannelHandle {
            channel,
            generation,
        };
        Ok(match previous {
            Some(previous) => DsAudioChannelAllocation::Stolen {
                handle,
                previous_owner_id: previous.owner_id,
                previous_handle: DsAudioChannelHandle {
                    channel,
                    generation: previous.generation,
                },
            },
            None => DsAudioChannelAllocation::Allocated(handle),
        })
    }

    /// Quantidade de canais reservados.
    #[must_use]
    pub fn occupied_count(&self) -> usize {
        self.channels.iter().filter(|slot| slot.is_some()).count()
    }

    /// Máscara dos canais atualmente ocupados.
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

    /// Owner de uma reserva ainda válida.
    #[must_use]
    pub fn owner(&self, handle: DsAudioChannelHandle) -> Option<u64> {
        self.reservation(handle)
            .map(|reservation| reservation.owner_id)
    }

    /// Prioridade efetiva atual (canais em release retornam 1).
    #[must_use]
    pub fn priority(&self, handle: DsAudioChannelHandle) -> Option<u8> {
        self.reservation(handle).map(|reservation| {
            if reservation.releasing {
                1
            } else {
                reservation.priority
            }
        })
    }

    /// Nível de canal armazenado para a reserva.
    #[must_use]
    pub fn channel_level(&self, handle: DsAudioChannelHandle) -> Option<i32> {
        self.reservation(handle)
            .map(|reservation| reservation.channel_level)
    }

    /// Atualiza a prioridade sem alterar a identidade da reserva.
    pub fn update_priority(&mut self, handle: DsAudioChannelHandle, priority: u8) -> bool {
        let Some(reservation) = self.reservation_mut(handle) else {
            return false;
        };
        reservation.priority = priority;
        true
    }

    /// Atualiza o nível de canal usado no desempate.
    pub fn update_channel_level(&mut self, handle: DsAudioChannelHandle, level: i32) -> bool {
        let Some(reservation) = self.reservation_mut(handle) else {
            return false;
        };
        reservation.channel_level = level;
        true
    }

    /// Marca a voz como em release; sua prioridade efetiva passa a 1.
    pub fn mark_releasing(&mut self, handle: DsAudioChannelHandle) -> bool {
        let Some(reservation) = self.reservation_mut(handle) else {
            return false;
        };
        reservation.releasing = true;
        true
    }

    /// Indica se a reserva está em release.
    #[must_use]
    pub fn is_releasing(&self, handle: DsAudioChannelHandle) -> Option<bool> {
        self.reservation(handle)
            .map(|reservation| reservation.releasing)
    }

    /// Bloqueia canais globalmente; canais já ocupados são liberados pelo dono
    /// do runtime antes de esta máscara ser aplicada.
    pub fn set_locked_channels(&mut self, mask: u16) {
        self.locked_channels = mask;
    }

    /// Máscara global de canais bloqueados.
    #[must_use]
    pub const fn locked_channels(&self) -> u16 {
        self.locked_channels
    }

    /// Libera uma reserva somente se ela ainda for a geração atual.
    pub fn release(&mut self, handle: DsAudioChannelHandle) -> bool {
        let Some(reservation) = self.reservation(handle) else {
            return false;
        };
        let _ = reservation;
        self.channels[usize::from(handle.channel)] = None;
        true
    }

    /// Libera todos os canais de um owner específico.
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

    fn reservation(&self, handle: DsAudioChannelHandle) -> Option<&ChannelReservation> {
        self.channels
            .get(usize::from(handle.channel))?
            .as_ref()
            .filter(|reservation| reservation.generation == handle.generation)
    }

    fn reservation_mut(&mut self, handle: DsAudioChannelHandle) -> Option<&mut ChannelReservation> {
        self.channels
            .get_mut(usize::from(handle.channel))?
            .as_mut()
            .filter(|reservation| reservation.generation == handle.generation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(owner_id: u64, priority: u8) -> DsAudioChannelRequest {
        DsAudioChannelRequest { owner_id, priority }
    }

    fn take_handle(result: DsAudioChannelAllocation) -> DsAudioChannelHandle {
        match result {
            DsAudioChannelAllocation::Allocated(handle)
            | DsAudioChannelAllocation::Stolen { handle, .. } => handle,
            DsAudioChannelAllocation::Rejected => panic!("reserva esperada"),
        }
    }

    #[test]
    fn pcm_uses_driver_channel_order_and_masks() {
        let mut allocator = DsAudioChannelAllocator::new();
        let channels: Vec<_> = (0..16)
            .map(|owner| take_handle(allocator.allocate(request(owner, 20)).unwrap()).channel())
            .collect();
        assert_eq!(
            channels,
            [0, 2, 4, 5, 6, 7, 1, 3, 8, 9, 10, 11, 12, 13, 14, 15]
        );
    }

    #[test]
    fn psg_and_noise_are_restricted_to_their_hardware_channels() {
        let mut allocator = DsAudioChannelAllocator::new();
        let psg: Vec<_> = (0..7)
            .map(|owner| {
                allocator
                    .allocate_for_voice(
                        request(owner, 80),
                        DsAudioChannelClass::Psg,
                        -100,
                        u16::MAX,
                    )
                    .unwrap()
            })
            .collect();
        assert_eq!(
            psg.iter()
                .filter(|r| matches!(r, DsAudioChannelAllocation::Allocated(_)))
                .count(),
            6
        );
        assert_eq!(allocator.occupied_mask() & !0x3F00, 0);

        allocator = DsAudioChannelAllocator::new();
        let noise: Vec<_> = (0..3)
            .map(|owner| {
                allocator
                    .allocate_for_voice(
                        request(owner, 80),
                        DsAudioChannelClass::Noise,
                        -100,
                        u16::MAX,
                    )
                    .unwrap()
            })
            .collect();
        assert_eq!(
            noise
                .iter()
                .filter(|r| matches!(r, DsAudioChannelAllocation::Allocated(_)))
                .count(),
            2
        );
        assert_eq!(allocator.occupied_mask(), 0xC000);
    }

    #[test]
    fn equal_priority_steals_channel_with_lowest_level() {
        let mut allocator = DsAudioChannelAllocator::new();
        let mut original = Vec::new();
        for owner in 0..16_u64 {
            let level = if owner == 5 { -700 } else { -100 };
            original.push(take_handle(
                allocator
                    .allocate_for_voice(
                        request(owner, 30),
                        DsAudioChannelClass::Pcm,
                        level,
                        u16::MAX,
                    )
                    .unwrap(),
            ));
        }
        let result = allocator
            .allocate_for_voice(request(100, 30), DsAudioChannelClass::Pcm, -10, u16::MAX)
            .unwrap();
        let DsAudioChannelAllocation::Stolen {
            previous_owner_id,
            previous_handle,
            ..
        } = result
        else {
            panic!("prioridade igual permite roubo");
        };
        assert_eq!(previous_owner_id, 5);
        assert_eq!(previous_handle, original[5]);
    }

    #[test]
    fn locked_channels_are_excluded_from_candidates() {
        let mut allocator = DsAudioChannelAllocator::new();
        allocator.set_locked_channels((1 << 0) | (1 << 2));
        let first = take_handle(allocator.allocate(request(1, 10)).unwrap());
        assert_eq!(first.channel(), 4);
        assert_eq!(allocator.locked_channels(), 0b101);
    }

    #[test]
    fn release_has_effective_priority_one() {
        let mut allocator = DsAudioChannelAllocator::new();
        let mut handles = Vec::new();
        for owner in 0..16_u64 {
            handles.push(take_handle(allocator.allocate(request(owner, 20)).unwrap()));
        }
        assert!(allocator.mark_releasing(handles[0]));
        assert_eq!(allocator.priority(handles[0]), Some(1));
        let result = allocator.allocate(request(99, 1)).unwrap();
        assert!(matches!(
            result,
            DsAudioChannelAllocation::Stolen {
                previous_owner_id: 0,
                ..
            }
        ));
    }

    #[test]
    fn stale_handles_cannot_release_replacements() {
        let mut allocator = DsAudioChannelAllocator::new();
        let first = take_handle(allocator.allocate(request(1, 10)).unwrap());
        assert!(allocator.release(first));
        let second = take_handle(allocator.allocate(request(2, 10)).unwrap());
        assert_ne!(first, second);
        assert!(!allocator.release(first));
        assert_eq!(allocator.owner(second), Some(2));
    }
}
