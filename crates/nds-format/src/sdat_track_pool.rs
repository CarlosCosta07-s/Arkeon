//! Pool fixo de 32 trilhas SSEQ compartilhadas entre players de áudio DS.
//!
//! A identidade do owner é atribuída pelo runtime de áudio à instância de
//! sequência. O pool não executa comandos SSEQ nem escolhe prioridades: ele
//! garante propriedade exclusiva e handles geracionais para as trilhas ativas.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Quantidade de trilhas simultâneas compartilhadas pelo driver DS.
pub const SDAT_SHARED_TRACK_COUNT: usize = 32;

/// Quantidade máxima de índices de trilha dentro de uma sequência SSEQ.
pub const SDAT_SEQUENCE_TRACK_COUNT: usize = 16;

/// Handle geracional de uma trilha no pool compartilhado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SdatTrackHandle {
    slot: u8,
    generation: u64,
}

impl SdatTrackHandle {
    /// Índice do slot compartilhado (0–31).
    #[must_use]
    pub const fn slot(self) -> u8 {
        self.slot
    }
}

/// Erros ao reservar ou consultar trilhas compartilhadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdatTrackPoolError {
    /// Índice de trilha inválido para uma sequência SSEQ.
    InvalidTrackNumber(u8),
    /// As 32 trilhas compartilhadas já estão ocupadas.
    CapacityExhausted,
    /// A geração monotônica dos handles esgotou.
    GenerationExhausted,
    /// A mesma trilha já está registrada para esse owner.
    DuplicateTrack {
        /// Identificador da instância de sequência que já possui a reserva.
        owner_id: u64,
        /// Índice da trilha duplicada dentro da sequência.
        track_no: u8,
    },
}

impl Display for SdatTrackPoolError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTrackNumber(track) => {
                write!(formatter, "índice de trilha SSEQ inválido: {track}")
            }
            Self::CapacityExhausted => {
                formatter.write_str("pool compartilhado de 32 trilhas esgotado")
            }
            Self::GenerationExhausted => {
                formatter.write_str("gerações dos handles de trilha esgotadas")
            }
            Self::DuplicateTrack { owner_id, track_no } => write!(
                formatter,
                "trilha SSEQ {track_no} já reservada pelo owner {owner_id}"
            ),
        }
    }
}

impl Error for SdatTrackPoolError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TrackReservation {
    owner_id: u64,
    track_no: u8,
    generation: u64,
}

/// Pool de 32 trilhas, compartilhado por todas as sequências do runtime.
///
/// As operações usam armazenamento fixo e não fazem I/O nem alocação dinâmica.
/// O owner identifica uma instância de sequência, não apenas o número do
/// player, pois um player pode trocar de sequência ao longo de sua vida.
#[derive(Debug, Clone)]
pub struct SdatTrackPool {
    tracks: [Option<TrackReservation>; SDAT_SHARED_TRACK_COUNT],
    next_generation: u64,
}

impl Default for SdatTrackPool {
    fn default() -> Self {
        Self {
            tracks: [None; SDAT_SHARED_TRACK_COUNT],
            next_generation: 1,
        }
    }
}

impl SdatTrackPool {
    /// Cria um pool sem trilhas reservadas.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Quantidade de trilhas compartilhadas ocupadas.
    #[must_use]
    pub fn occupied_count(&self) -> usize {
        self.tracks.iter().filter(|track| track.is_some()).count()
    }

    /// Máscara dos 32 slots ocupados.
    #[must_use]
    pub fn occupied_mask(&self) -> u32 {
        self.tracks
            .iter()
            .enumerate()
            .fold(0_u32, |mask, (index, track)| {
                if track.is_some() {
                    mask | (1_u32 << index)
                } else {
                    mask
                }
            })
    }

    /// Reserva um índice de trilha para uma instância de sequência.
    ///
    /// A reserva é recusada se o índice for inválido, já estiver reservado
    /// pelo mesmo owner ou se todas as 32 posições estiverem ocupadas.
    pub fn reserve(
        &mut self,
        owner_id: u64,
        track_no: u8,
    ) -> Result<SdatTrackHandle, SdatTrackPoolError> {
        if usize::from(track_no) >= SDAT_SEQUENCE_TRACK_COUNT {
            return Err(SdatTrackPoolError::InvalidTrackNumber(track_no));
        }
        if self
            .tracks
            .iter()
            .flatten()
            .any(|track| track.owner_id == owner_id && track.track_no == track_no)
        {
            return Err(SdatTrackPoolError::DuplicateTrack { owner_id, track_no });
        }
        let slot = self
            .tracks
            .iter()
            .position(Option::is_none)
            .ok_or(SdatTrackPoolError::CapacityExhausted)?;
        let generation = self.next_generation;
        let next_generation = generation
            .checked_add(1)
            .ok_or(SdatTrackPoolError::GenerationExhausted)?;
        self.tracks[slot] = Some(TrackReservation {
            owner_id,
            track_no,
            generation,
        });
        self.next_generation = next_generation;
        Ok(SdatTrackHandle {
            slot: slot as u8,
            generation,
        })
    }

    /// Consulta o owner e o índice SSEQ de um handle ainda válido.
    #[must_use]
    pub fn track(&self, handle: SdatTrackHandle) -> Option<(u64, u8)> {
        self.tracks
            .get(usize::from(handle.slot))
            .copied()
            .flatten()
            .filter(|track| track.generation == handle.generation)
            .map(|track| (track.owner_id, track.track_no))
    }

    /// Libera uma trilha somente se o handle ainda representar sua geração.
    pub fn release(&mut self, handle: SdatTrackHandle) -> bool {
        let Some(slot) = self.tracks.get_mut(usize::from(handle.slot)) else {
            return false;
        };
        if slot.is_some_and(|track| track.generation == handle.generation) {
            *slot = None;
            true
        } else {
            false
        }
    }

    /// Libera todas as trilhas pertencentes a uma instância de sequência.
    pub fn release_owner(&mut self, owner_id: u64) -> usize {
        let mut released = 0;
        for slot in &mut self.tracks {
            if slot.is_some_and(|track| track.owner_id == owner_id) {
                *slot = None;
                released += 1;
            }
        }
        released
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserves_tracks_across_multiple_sequence_owners() {
        let mut pool = SdatTrackPool::new();
        let first = pool.reserve(10, 0).unwrap();
        let second = pool.reserve(11, 0).unwrap();
        let third = pool.reserve(10, 1).unwrap();

        assert_eq!(first.slot(), 0);
        assert_eq!(second.slot(), 1);
        assert_eq!(third.slot(), 2);
        assert_eq!(pool.track(first), Some((10, 0)));
        assert_eq!(pool.track(second), Some((11, 0)));
        assert_eq!(pool.occupied_count(), 3);
        assert_eq!(pool.occupied_mask(), 0b111);
    }

    #[test]
    fn rejects_duplicate_and_invalid_track_numbers() {
        let mut pool = SdatTrackPool::new();
        pool.reserve(7, 3).unwrap();

        assert_eq!(
            pool.reserve(7, 3),
            Err(SdatTrackPoolError::DuplicateTrack {
                owner_id: 7,
                track_no: 3
            })
        );
        assert_eq!(
            pool.reserve(7, SDAT_SEQUENCE_TRACK_COUNT as u8),
            Err(SdatTrackPoolError::InvalidTrackNumber(
                SDAT_SEQUENCE_TRACK_COUNT as u8
            ))
        );
    }

    #[test]
    fn enforces_the_shared_limit_of_32_tracks() {
        let mut pool = SdatTrackPool::new();
        for owner in 0..2_u64 {
            for track in 0..SDAT_SEQUENCE_TRACK_COUNT as u8 {
                pool.reserve(owner, track).unwrap();
            }
        }

        assert_eq!(pool.occupied_count(), SDAT_SHARED_TRACK_COUNT);
        assert_eq!(
            pool.reserve(2, 0),
            Err(SdatTrackPoolError::CapacityExhausted)
        );
    }

    #[test]
    fn stale_handle_cannot_release_a_reused_slot() {
        let mut pool = SdatTrackPool::new();
        let old = pool.reserve(1, 0).unwrap();
        assert!(pool.release(old));
        let replacement = pool.reserve(2, 0).unwrap();

        assert_eq!(old.slot(), replacement.slot());
        assert!(!pool.release(old));
        assert_eq!(pool.track(replacement), Some((2, 0)));
        assert_eq!(pool.occupied_count(), 1);
    }

    #[test]
    fn releasing_owner_only_frees_its_tracks() {
        let mut pool = SdatTrackPool::new();
        pool.reserve(1, 0).unwrap();
        pool.reserve(2, 0).unwrap();
        pool.reserve(1, 1).unwrap();

        assert_eq!(pool.release_owner(1), 2);
        assert_eq!(pool.occupied_count(), 1);
        assert_eq!(pool.occupied_mask(), 0b010);
    }
}
