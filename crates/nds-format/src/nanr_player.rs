//! Relógio determinístico de reprodução para sequências NANR.
//!
//! O módulo converte o tempo decorrido em uma posição de frame. Ele não
//! modifica sprites nem escreve OAM; entrega a propriedade do frame atual
//! para a camada de renderização consumir.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{NanrError, NanrFile, NanrFrame, NanrFrameProperty, NanrLoopMode};

/// Sentido de reprodução do frame retornado pelo relógio NANR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NanrPlaybackDirection {
    /// A sequência está avançando do primeiro para o último frame.
    Forward,
    /// A sequência está retornando do último para o primeiro frame.
    Reverse,
}

/// Posição atual calculada na linha temporal de uma sequência NANR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NanrPlaybackPosition {
    /// Índice local do frame dentro da sequência.
    pub frame_index: usize,
    /// Sentido usado para chegar a este frame.
    pub direction: NanrPlaybackDirection,
    /// Verdadeiro quando uma sequência não cíclica já atingiu seu término.
    pub completed: bool,
}

/// Erros ao criar ou avançar um relógio NANR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NanrPlayerError {
    /// A sequência solicitada não existe.
    InvalidSequence {
        /// Índice solicitado.
        sequence_index: usize,
        /// Quantidade disponível.
        sequence_count: usize,
    },
    /// A sequência não referencia frames.
    EmptySequence {
        /// Índice da sequência.
        sequence_index: usize,
    },
    /// Todos os frames da sequência têm duração zero.
    ZeroDurationSequence {
        /// Índice da sequência.
        sequence_index: usize,
    },
    /// O contador de tempo excedeu o limite de u64.
    ElapsedTimeOverflow,
    /// O banco recusou a leitura do frame/propriedade solicitado.
    Nanr(NanrError),
}

impl Display for NanrPlayerError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSequence {
                sequence_index,
                sequence_count,
            } => write!(
                formatter,
                "sequência NANR {sequence_index} fora do limite de {sequence_count}"
            ),
            Self::EmptySequence { sequence_index } => {
                write!(formatter, "sequência NANR {sequence_index} não contém frames")
            }
            Self::ZeroDurationSequence { sequence_index } => write!(
                formatter,
                "sequência NANR {sequence_index} não tem duração positiva"
            ),
            Self::ElapsedTimeOverflow => {
                formatter.write_str("contador de tempo NANR excedeu u64")
            }
            Self::Nanr(error) => write!(formatter, "erro no banco NANR: {error}"),
        }
    }
}

impl Error for NanrPlayerError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Nanr(error) => Some(error),
            _ => None,
        }
    }
}

impl From<NanrError> for NanrPlayerError {
    fn from(error: NanrError) -> Self {
        Self::Nanr(error)
    }
}

/// Relógio de uma sequência NANR; o banco permanece emprestado e imutável.
#[derive(Debug, Clone)]
pub struct NanrPlayer<'bank, 'data> {
    bank: &'bank NanrFile<'data>,
    sequence_index: usize,
    elapsed_ticks: u64,
    forward_duration: u64,
    cycle_duration: u64,
    once_duration: u64,
}

impl<'bank, 'data> NanrPlayer<'bank, 'data> {
    /// Cria um relógio no primeiro tick da sequência solicitada.
    ///
    /// Frames com duração zero são tratados como estados instantâneos e são
    /// ignorados pela busca temporal. Uma sequência sem tempo positivo é
    /// rejeitada para evitar um loop infinito.
    pub fn new(
        bank: &'bank NanrFile<'data>,
        sequence_index: usize,
    ) -> Result<Self, NanrPlayerError> {
        let Some(sequence) = bank.sequences().get(sequence_index) else {
            return Err(NanrPlayerError::InvalidSequence {
                sequence_index,
                sequence_count: bank.sequences().len(),
            });
        };
        if sequence.frame_count() == 0 {
            return Err(NanrPlayerError::EmptySequence { sequence_index });
        }

        let forward_duration = sum_frame_range(bank, sequence_index, 0..sequence.frame_count())?;
        if forward_duration == 0 {
            return Err(NanrPlayerError::ZeroDurationSequence { sequence_index });
        }

        let frame_count = sequence.frame_count();
        let reverse_cycle_duration = if frame_count > 2 {
            sum_frame_range(bank, sequence_index, 1..(frame_count - 1))?
        } else {
            0
        };
        let reverse_once_duration = if frame_count > 1 {
            sum_frame_range(bank, sequence_index, 0..(frame_count - 1))?
            .checked_sub(frame_duration(bank, sequence_index, 0)?)
            .ok_or(NanrPlayerError::ElapsedTimeOverflow)?
        } else {
            0
        };
        let cycle_duration = forward_duration
            .checked_add(reverse_cycle_duration)
            .ok_or(NanrPlayerError::ElapsedTimeOverflow)?;
        let once_duration = forward_duration
            .checked_add(reverse_once_duration)
            .ok_or(NanrPlayerError::ElapsedTimeOverflow)?;

        Ok(Self {
            bank,
            sequence_index,
            elapsed_ticks: 0,
            forward_duration,
            cycle_duration,
            once_duration,
        })
    }

    /// Índice da sequência controlada.
    #[must_use]
    pub const fn sequence_index(&self) -> usize {
        self.sequence_index
    }

    /// Quantidade total de ticks avançados desde a criação.
    #[must_use]
    pub const fn elapsed_ticks(&self) -> u64 {
        self.elapsed_ticks
    }

    /// Avança o relógio por uma quantidade de ticks, sem perder frações.
    pub fn advance(&mut self, ticks: u64) -> Result<(), NanrPlayerError> {
        self.elapsed_ticks = self
            .elapsed_ticks
            .checked_add(ticks)
            .ok_or(NanrPlayerError::ElapsedTimeOverflow)?;
        Ok(())
    }

    /// Define diretamente o tick absoluto da sequência.
    pub const fn seek(&mut self, elapsed_ticks: u64) {
        self.elapsed_ticks = elapsed_ticks;
    }

    /// Calcula o frame, sentido e estado de conclusão no tick atual.
    pub fn position(&self) -> Result<NanrPlaybackPosition, NanrPlayerError> {
        let sequence = self.bank.sequences()[self.sequence_index];
        let frame_count = sequence.frame_count();
        match sequence.loop_mode() {
            NanrLoopMode::ForwardLoop => {
                let tick = self.elapsed_ticks % self.forward_duration;
                let frame_index = locate_forward(
                    self.bank,
                    self.sequence_index,
                    0,
                    frame_count,
                    tick,
                )?;
                Ok(NanrPlaybackPosition {
                    frame_index,
                    direction: NanrPlaybackDirection::Forward,
                    completed: false,
                })
            }
            NanrLoopMode::PingPongLoop => {
                if frame_count == 1 {
                    return Ok(NanrPlaybackPosition {
                        frame_index: 0,
                        direction: NanrPlaybackDirection::Forward,
                        completed: false,
                    });
                }
                let tick = self.elapsed_ticks % self.cycle_duration;
                if tick < self.forward_duration {
                    let frame_index = locate_forward(
                        self.bank,
                        self.sequence_index,
                        0,
                        frame_count,
                        tick,
                    )?;
                    Ok(NanrPlaybackPosition {
                        frame_index,
                        direction: NanrPlaybackDirection::Forward,
                        completed: false,
                    })
                } else {
                    let reverse_tick = tick - self.forward_duration;
                    let frame_index = locate_reverse(
                        self.bank,
                        self.sequence_index,
                        frame_count.saturating_sub(2),
                        1,
                        reverse_tick,
                    )?;
                    Ok(NanrPlaybackPosition {
                        frame_index,
                        direction: NanrPlaybackDirection::Reverse,
                        completed: false,
                    })
                }
            }
            NanrLoopMode::PingPongOnce => {
                if self.elapsed_ticks >= self.once_duration {
                    return Ok(NanrPlaybackPosition {
                        frame_index: 0,
                        direction: NanrPlaybackDirection::Reverse,
                        completed: true,
                    });
                }
                if self.elapsed_ticks < self.forward_duration {
                    let frame_index = locate_forward(
                        self.bank,
                        self.sequence_index,
                        0,
                        frame_count,
                        self.elapsed_ticks,
                    )?;
                    Ok(NanrPlaybackPosition {
                        frame_index,
                        direction: NanrPlaybackDirection::Forward,
                        completed: false,
                    })
                } else {
                    let reverse_tick = self.elapsed_ticks - self.forward_duration;
                    let frame_index = locate_reverse(
                        self.bank,
                        self.sequence_index,
                        frame_count.saturating_sub(2),
                        0,
                        reverse_tick,
                    )?;
                    Ok(NanrPlaybackPosition {
                        frame_index,
                        direction: NanrPlaybackDirection::Reverse,
                        completed: false,
                    })
                }
            }
            NanrLoopMode::ForwardOnce | NanrLoopMode::Other(_) => {
                if self.elapsed_ticks >= self.forward_duration {
                    return Ok(NanrPlaybackPosition {
                        frame_index: frame_count - 1,
                        direction: NanrPlaybackDirection::Forward,
                        completed: true,
                    });
                }
                let frame_index = locate_forward(
                    self.bank,
                    self.sequence_index,
                    0,
                    frame_count,
                    self.elapsed_ticks,
                )?;
                Ok(NanrPlaybackPosition {
                    frame_index,
                    direction: NanrPlaybackDirection::Forward,
                    completed: false,
                })
            }
        }
    }

    /// Frame correspondente à posição atual.
    pub fn current_frame(&self) -> Result<&NanrFrame, NanrPlayerError> {
        let position = self.position()?;
        Ok(self
            .bank
            .frame(self.sequence_index, position.frame_index)?)
    }

    /// Propriedade tipada correspondente à posição atual.
    pub fn current_property(&self) -> Result<NanrFrameProperty, NanrPlayerError> {
        let position = self.position()?;
        Ok(self
            .bank
            .frame_property(self.sequence_index, position.frame_index)?)
    }
}

fn frame_duration(
    bank: &NanrFile<'_>,
    sequence_index: usize,
    frame_index: usize,
) -> Result<u64, NanrPlayerError> {
    Ok(u64::from(
        bank.frame(sequence_index, frame_index)?.duration_in_frames(),
    ))
}

fn sum_frame_range(
    bank: &NanrFile<'_>,
    sequence_index: usize,
    range: std::ops::Range<usize>,
) -> Result<u64, NanrPlayerError> {
    let mut total = 0_u64;
    for frame_index in range {
        total = total
            .checked_add(frame_duration(bank, sequence_index, frame_index)?)
            .ok_or(NanrPlayerError::ElapsedTimeOverflow)?;
    }
    Ok(total)
}

fn locate_forward(
    bank: &NanrFile<'_>,
    sequence_index: usize,
    start: usize,
    end: usize,
    mut tick: u64,
) -> Result<usize, NanrPlayerError> {
    for frame_index in start..end {
        let duration = frame_duration(bank, sequence_index, frame_index)?;
        if tick < duration {
            return Ok(frame_index);
        }
        tick -= duration;
    }
    Ok(end.saturating_sub(1))
}

fn locate_reverse(
    bank: &NanrFile<'_>,
    sequence_index: usize,
    start: usize,
    end_inclusive: usize,
    mut tick: u64,
) -> Result<usize, NanrPlayerError> {
    for frame_index in (end_inclusive..=start).rev() {
        let duration = frame_duration(bank, sequence_index, frame_index)?;
        if tick < duration {
            return Ok(frame_index);
        }
        tick -= duration;
    }
    Ok(end_inclusive)
}

#[cfg(test)]
mod tests {
    use super::{
        NanrPlaybackDirection, NanrPlayer, NanrPlayerError,
    };

    const FILE_HEADER_SIZE: usize = 0x10;
    const SECTION_HEADER_SIZE: usize = 0x08;
    const BANK_HEADER_SIZE: usize = 0x18;
    const SEQUENCE_SIZE: usize = 0x10;
    const FRAME_SIZE: usize = 0x08;

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn sample_nanr(loop_mode: u32, durations: [u16; 3]) -> Vec<u8> {
        let sequence_offset = BANK_HEADER_SIZE;
        let frame_offset = sequence_offset + SEQUENCE_SIZE;
        let properties_offset = frame_offset + 3 * FRAME_SIZE;
        let bank_size = properties_offset + 6;
        let section_size = SECTION_HEADER_SIZE + bank_size;
        let file_size = FILE_HEADER_SIZE + section_size;
        let mut bytes = vec![0_u8; file_size];

        bytes[0..4].copy_from_slice(b"RNAN");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        write_u16(&mut bytes, 6, 0x0100);
        write_u32(&mut bytes, 8, file_size as u32);
        write_u16(&mut bytes, 0x0C, FILE_HEADER_SIZE as u16);
        write_u16(&mut bytes, 0x0E, 1);

        let section = FILE_HEADER_SIZE;
        bytes[section..section + 4].copy_from_slice(b"KNBA");
        write_u32(&mut bytes, section + 4, section_size as u32);
        let bank = section + SECTION_HEADER_SIZE;
        write_u16(&mut bytes, bank, 1);
        write_u16(&mut bytes, bank + 2, 3);
        write_u32(&mut bytes, bank + 4, sequence_offset as u32);
        write_u32(&mut bytes, bank + 8, frame_offset as u32);
        write_u32(&mut bytes, bank + 12, properties_offset as u32);

        let sequence = bank + sequence_offset;
        write_u32(&mut bytes, sequence, 3);
        write_u16(&mut bytes, sequence + 4, 0);
        write_u16(&mut bytes, sequence + 6, 1);
        write_u32(&mut bytes, sequence + 8, loop_mode);
        write_u32(&mut bytes, sequence + 12, 0);

        for (index, duration) in durations.into_iter().enumerate() {
            let frame = bank + frame_offset + index * FRAME_SIZE;
            write_u32(&mut bytes, frame, (index * 2) as u32);
            write_u16(&mut bytes, frame + 4, duration);
            write_u16(&mut bytes, frame + 6, 0xBEEF);
            write_u16(&mut bytes, bank + properties_offset + index * 2, index as u16);
        }
        bytes
    }

    #[test]
    fn forward_once_holds_the_last_frame_after_completion() {
        let bytes = sample_nanr(1, [2, 1, 3]);
        let bank = crate::NanrFile::parse(&bytes).unwrap();
        let mut player = NanrPlayer::new(&bank, 0).unwrap();

        for (tick, expected) in [(0, 0), (1, 0), (2, 1), (3, 2), (5, 2), (6, 2), (60, 2)] {
            player.seek(tick);
            let position = player.position().unwrap();
            assert_eq!(position.frame_index, expected);
            assert_eq!(position.direction, NanrPlaybackDirection::Forward);
            assert_eq!(position.completed, tick >= 6);
        }
    }

    #[test]
    fn forward_loop_restarts_after_the_last_frame() {
        let bytes = sample_nanr(2, [2, 1, 3]);
        let bank = crate::NanrFile::parse(&bytes).unwrap();
        let mut player = NanrPlayer::new(&bank, 0).unwrap();

        for (tick, expected) in [(0, 0), (2, 1), (3, 2), (5, 2), (6, 0), (8, 1), (12, 0)] {
            player.seek(tick);
            let position = player.position().unwrap();
            assert_eq!(position.frame_index, expected);
            assert!(!position.completed);
        }
    }

    #[test]
    fn ping_pong_once_returns_to_first_frame_and_stops() {
        let bytes = sample_nanr(3, [2, 1, 3]);
        let bank = crate::NanrFile::parse(&bytes).unwrap();
        let mut player = NanrPlayer::new(&bank, 0).unwrap();

        for (tick, frame, direction, completed) in [
            (0, 0, NanrPlaybackDirection::Forward, false),
            (2, 1, NanrPlaybackDirection::Forward, false),
            (3, 2, NanrPlaybackDirection::Forward, false),
            (6, 1, NanrPlaybackDirection::Reverse, false),
            (7, 0, NanrPlaybackDirection::Reverse, false),
            (9, 0, NanrPlaybackDirection::Reverse, true),
            (60, 0, NanrPlaybackDirection::Reverse, true),
        ] {
            player.seek(tick);
            let position = player.position().unwrap();
            assert_eq!(
                (position.frame_index, position.direction, position.completed),
                (frame, direction, completed)
            );
        }
    }

    #[test]
    fn ping_pong_loop_does_not_duplicate_the_endpoint_frame() {
        let bytes = sample_nanr(4, [2, 1, 3]);
        let bank = crate::NanrFile::parse(&bytes).unwrap();
        let mut player = NanrPlayer::new(&bank, 0).unwrap();

        for (tick, frame, direction) in [
            (0, 0, NanrPlaybackDirection::Forward),
            (2, 1, NanrPlaybackDirection::Forward),
            (3, 2, NanrPlaybackDirection::Forward),
            (6, 1, NanrPlaybackDirection::Reverse),
            (7, 0, NanrPlaybackDirection::Forward),
            (9, 1, NanrPlaybackDirection::Forward),
        ] {
            player.seek(tick);
            let position = player.position().unwrap();
            assert_eq!((position.frame_index, position.direction), (frame, direction));
            assert!(!position.completed);
        }
    }

    #[test]
    fn unknown_loop_mode_falls_back_to_forward_once_and_zero_duration_is_rejected() {
        let bytes = sample_nanr(99, [2, 1, 3]);
        let bank = crate::NanrFile::parse(&bytes).unwrap();
        let mut player = NanrPlayer::new(&bank, 0).unwrap();
        player.seek(6);
        assert!(player.position().unwrap().completed);

        let bytes = sample_nanr(1, [0, 0, 0]);
        let bank = crate::NanrFile::parse(&bytes).unwrap();
        assert!(matches!(
            NanrPlayer::new(&bank, 0),
            Err(NanrPlayerError::ZeroDurationSequence { sequence_index: 0 })
        ));
    }

    #[test]
    fn advance_rejects_elapsed_tick_overflow() {
        let bytes = sample_nanr(2, [2, 1, 3]);
        let bank = crate::NanrFile::parse(&bytes).unwrap();
        let mut player = NanrPlayer::new(&bank, 0).unwrap();
        player.seek(u64::MAX);
        assert_eq!(
            player.advance(1),
            Err(NanrPlayerError::ElapsedTimeOverflow)
        );
    }
}
