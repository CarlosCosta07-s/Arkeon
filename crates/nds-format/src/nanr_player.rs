//! Relógio determinístico de reprodução para sequências NANR.
//!
//! O módulo converte o tempo decorrido em uma posição de frame. Ele não
//! modifica sprites nem escreve OAM; entrega a propriedade do frame atual
//! para a camada de renderização consumir.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{
    NanrCellType, NanrError, NanrFile, NanrFrame, NanrFrameProperty, NanrLoopMode, NcerCell,
    NcerError, NcerFile, NcerObjectIter, NmcrError, NmcrFile, NmcrMultiCell,
};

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
                write!(
                    formatter,
                    "sequência NANR {sequence_index} não contém frames"
                )
            }
            Self::ZeroDurationSequence { sequence_index } => write!(
                formatter,
                "sequência NANR {sequence_index} não tem duração positiva"
            ),
            Self::ElapsedTimeOverflow => formatter.write_str("contador de tempo NANR excedeu u64"),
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

/// Erros ao resolver o frame de uma animação contra um banco de células.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NanrCellResolveError {
    /// O relógio ou a propriedade NANR atual não pôde ser lida.
    Player(NanrPlayerError),
    /// O índice da célula não existe no banco NCER fornecido.
    CellBank(NcerError),
    /// O índice da multicélula não existe no banco NMCR fornecido.
    MultiCellBank(NmcrError),
    /// O tipo da sequência não corresponde ao banco de células fornecido.
    UnsupportedCellType(NanrCellType),
}

impl Display for NanrCellResolveError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Player(error) => write!(formatter, "erro no relógio NANR: {error}"),
            Self::CellBank(error) => write!(formatter, "erro no banco NCER: {error}"),
            Self::MultiCellBank(error) => write!(formatter, "erro no banco NMCR: {error}"),
            Self::UnsupportedCellType(cell_type) => write!(
                formatter,
                "tipo de célula NANR {:?} incompatível com o banco fornecido",
                cell_type
            ),
        }
    }
}

impl Error for NanrCellResolveError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Player(error) => Some(error),
            Self::CellBank(error) => Some(error),
            Self::MultiCellBank(error) => Some(error),
            Self::UnsupportedCellType(_) => None,
        }
    }
}

impl From<NanrPlayerError> for NanrCellResolveError {
    fn from(error: NanrPlayerError) -> Self {
        Self::Player(error)
    }
}

impl From<NcerError> for NanrCellResolveError {
    fn from(error: NcerError) -> Self {
        Self::CellBank(error)
    }
}

impl From<NmcrError> for NanrCellResolveError {
    fn from(error: NmcrError) -> Self {
        Self::MultiCellBank(error)
    }
}

/// Célula NCER resolvida para o frame de animação atual.
#[derive(Debug, Clone)]
pub struct NanrCellFrame<'a> {
    /// Índice de célula extraído da propriedade do frame.
    pub cell_index: u16,
    /// Registro da célula encontrado no banco NCER.
    pub cell: &'a NcerCell,
    /// Atributos OAM que compõem a célula, sem cópia do payload.
    pub objects: NcerObjectIter<'a>,
    /// Propriedade NANR que contém o índice e, se aplicável, a transformação.
    pub property: NanrFrameProperty,
}

/// Multicélula NMCR resolvida para o frame de animação atual.
#[derive(Debug, Clone)]
pub struct NanrMultiCellFrame<'a> {
    /// Índice da multicélula selecionada pela propriedade NANR.
    pub multi_cell_index: u16,
    /// Registro de multicélula do banco NMCR.
    pub multi_cell: &'a NmcrMultiCell,
    /// Propriedade NANR que contém o índice e os metadados do frame.
    pub property: NanrFrameProperty,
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
                let frame_index =
                    locate_forward(self.bank, self.sequence_index, 0, frame_count, tick)?;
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
                    let frame_index =
                        locate_forward(self.bank, self.sequence_index, 0, frame_count, tick)?;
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
        Ok(self.bank.frame(self.sequence_index, position.frame_index)?)
    }

    /// Propriedade tipada correspondente à posição atual.
    pub fn current_property(&self) -> Result<NanrFrameProperty, NanrPlayerError> {
        let position = self.position()?;
        Ok(self
            .bank
            .frame_property(self.sequence_index, position.frame_index)?)
    }

    /// Resolve o índice do frame atual contra um banco NMCR.
    ///
    /// Cada propriedade MCBK resultante contém uma sequência NANR associada
    /// e a posição local dessa animação dentro da multicélula.
    pub fn current_nmcr_multi_cell<'multi_bank, 'multi_data>(
        &self,
        multi_cell_bank: &'multi_bank NmcrFile<'multi_data>,
    ) -> Result<NanrMultiCellFrame<'multi_bank>, NanrCellResolveError> {
        let sequence = self.bank.sequences()[self.sequence_index];
        if sequence.cell_type() != NanrCellType::MultiCell {
            return Err(NanrCellResolveError::UnsupportedCellType(
                sequence.cell_type(),
            ));
        }

        let property = self.current_property()?;
        let multi_cell_index = match property {
            NanrFrameProperty::CellIndex { cell_index }
            | NanrFrameProperty::Translation { cell_index, .. }
            | NanrFrameProperty::Affine { cell_index, .. } => cell_index,
        };
        let multi_cell = multi_cell_bank.multi_cell(usize::from(multi_cell_index))?;
        Ok(NanrMultiCellFrame {
            multi_cell_index,
            multi_cell,
            property,
        })
    }

    /// Resolve o cell_index do frame atual contra um banco NCER.
    ///
    /// Sequências que usam multicélulas retornam UnsupportedCellType; use
    /// current_nmcr_multi_cell para resolvê-las contra um banco NMCR.
    pub fn current_ncer_cell<'cell_bank, 'cell_data>(
        &self,
        cell_bank: &'cell_bank NcerFile<'cell_data>,
    ) -> Result<NanrCellFrame<'cell_bank>, NanrCellResolveError> {
        let sequence = self.bank.sequences()[self.sequence_index];
        if sequence.cell_type() != NanrCellType::Cell {
            return Err(NanrCellResolveError::UnsupportedCellType(
                sequence.cell_type(),
            ));
        }

        let property = self.current_property()?;
        let cell_index = match property {
            NanrFrameProperty::CellIndex { cell_index }
            | NanrFrameProperty::Translation { cell_index, .. }
            | NanrFrameProperty::Affine { cell_index, .. } => cell_index,
        };
        let cell = cell_bank.cell(usize::from(cell_index))?;
        let objects = cell_bank.objects(usize::from(cell_index))?;

        Ok(NanrCellFrame {
            cell_index,
            cell,
            objects,
            property,
        })
    }
}

fn frame_duration(
    bank: &NanrFile<'_>,
    sequence_index: usize,
    frame_index: usize,
) -> Result<u64, NanrPlayerError> {
    Ok(u64::from(
        bank.frame(sequence_index, frame_index)?
            .duration_in_frames(),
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
    use super::{NanrPlaybackDirection, NanrPlayer, NanrPlayerError};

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
            write_u16(
                &mut bytes,
                bank + properties_offset + index * 2,
                index as u16,
            );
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
            assert_eq!(
                (position.frame_index, position.direction),
                (frame, direction)
            );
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

    fn sample_ncer_for_one_cell() -> Vec<u8> {
        let file_header_size = 0x10_usize;
        let section_header_size = 0x08_usize;
        let cell_bank_header_size = 0x18_usize;
        let cell_table_offset = cell_bank_header_size;
        let cell_table_size = 0x08_usize;
        let object_data_size = 0x06_usize;
        let bank_size = cell_table_offset + cell_table_size + object_data_size;
        let section_size = section_header_size + bank_size;
        let file_size = file_header_size + section_size;
        let mut bytes = vec![0_u8; file_size];

        bytes[0..4].copy_from_slice(b"RECN");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        write_u16(&mut bytes, 6, 0x0100);
        write_u32(&mut bytes, 8, file_size as u32);
        write_u16(&mut bytes, 0x0C, file_header_size as u16);
        write_u16(&mut bytes, 0x0E, 1);

        let section = file_header_size;
        bytes[section..section + 4].copy_from_slice(b"KBEC");
        write_u32(&mut bytes, section + 4, section_size as u32);
        let bank = section + section_header_size;
        write_u16(&mut bytes, bank, 1);
        write_u16(&mut bytes, bank + 2, 0);
        write_u32(&mut bytes, bank + 4, cell_table_offset as u32);

        let cell = bank + cell_table_offset;
        write_u16(&mut bytes, cell, 1);
        write_u32(&mut bytes, cell + 4, 0);
        let object = bank + cell_table_offset + cell_table_size;
        write_u16(&mut bytes, object, 5);
        write_u16(&mut bytes, object + 2, 9);
        write_u16(&mut bytes, object + 4, 0x2815);
        bytes
    }

    #[test]
    fn current_nanr_frame_resolves_to_ncer_cell_and_oam_objects() {
        let nanr_bytes = sample_nanr(1, [2, 1, 3]);
        let ncer_bytes = sample_ncer_for_one_cell();
        let nanr = crate::NanrFile::parse(&nanr_bytes).unwrap();
        let ncer = crate::NcerFile::parse(&ncer_bytes).unwrap();
        let player = NanrPlayer::new(&nanr, 0).unwrap();

        let mut resolved = player.current_ncer_cell(&ncer).unwrap();
        assert_eq!(resolved.cell_index, 0);
        assert_eq!(resolved.cell.number_objects(), 1);
        assert_eq!(
            resolved.property,
            crate::NanrFrameProperty::CellIndex { cell_index: 0 }
        );
        let object = resolved.objects.next().unwrap();
        assert_eq!(object.tile_index(), 0x15);
        assert_eq!(object.position_x(), 9);
        assert_eq!(object.position_y(), 5);
        assert_eq!(object.priority(), 2);
    }

    fn sample_nmcr_with_one_property() -> Vec<u8> {
        let file_header_size = 0x10_usize;
        let section_header_size = 0x08_usize;
        let bank_header_size = 0x14_usize;
        let multi_cell_table_offset = bank_header_size;
        let properties_offset = multi_cell_table_offset + 0x08;
        let bank_size = properties_offset + 0x08;
        let section_size = section_header_size + bank_size;
        let file_size = file_header_size + section_size;
        let mut bytes = vec![0_u8; file_size];

        bytes[0..4].copy_from_slice(b"RCMN");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        write_u16(&mut bytes, 6, 0x0100);
        write_u32(&mut bytes, 8, file_size as u32);
        write_u16(&mut bytes, 0x0C, file_header_size as u16);
        write_u16(&mut bytes, 0x0E, 1);

        let section = file_header_size;
        bytes[section..section + 4].copy_from_slice(b"KBCM");
        write_u32(&mut bytes, section + 4, section_size as u32);
        let bank = section + section_header_size;
        write_u16(&mut bytes, bank, 1);
        write_u16(&mut bytes, bank + 2, 0xBEEF);
        write_u32(&mut bytes, bank + 4, multi_cell_table_offset as u32);
        write_u32(&mut bytes, bank + 8, properties_offset as u32);

        let multi_cell = bank + multi_cell_table_offset;
        write_u16(&mut bytes, multi_cell, 1);
        write_u16(&mut bytes, multi_cell + 2, 1);
        write_u32(
            &mut bytes,
            multi_cell + 4,
            (properties_offset - multi_cell_table_offset) as u32,
        );

        let property = bank + properties_offset;
        write_u16(&mut bytes, property, 2);
        write_u16(&mut bytes, property + 2, (-8_i16) as u16);
        write_u16(&mut bytes, property + 4, 12);
        bytes[property + 6] = 0x20;
        bytes[property + 7] = 0;
        bytes
    }

    #[test]
    fn current_nanr_multicell_frame_resolves_to_nmcr_placements() {
        let mut nanr_bytes = sample_nanr(1, [2, 1, 3]);
        let sequence_cell_type = 0x10 + 0x08 + 0x18 + 0x06;
        write_u16(&mut nanr_bytes, sequence_cell_type, 2);
        let nanr = crate::NanrFile::parse(&nanr_bytes).unwrap();
        let nmcr_bytes = sample_nmcr_with_one_property();
        let nmcr = crate::NmcrFile::parse(&nmcr_bytes).unwrap();
        let player = NanrPlayer::new(&nanr, 0).unwrap();

        let resolved = player.current_nmcr_multi_cell(&nmcr).unwrap();
        assert_eq!(resolved.multi_cell_index, 0);
        assert_eq!(resolved.multi_cell.number_displayed_cells(), 1);
        assert_eq!(resolved.multi_cell.properties().len(), 1);
        assert_eq!(resolved.multi_cell.properties()[0].sequence_index, 2);
        assert_eq!(resolved.multi_cell.properties()[0].translate_x, -8);
        assert_eq!(resolved.multi_cell.properties()[0].translate_y, 12);
        assert_eq!(
            resolved.property,
            crate::NanrFrameProperty::CellIndex { cell_index: 0 }
        );
    }

    #[test]
    fn current_nanr_cell_sequence_is_not_mistaken_for_nmcr() {
        let nanr_bytes = sample_nanr(1, [2, 1, 3]);
        let nanr = crate::NanrFile::parse(&nanr_bytes).unwrap();
        let nmcr_bytes = sample_nmcr_with_one_property();
        let nmcr = crate::NmcrFile::parse(&nmcr_bytes).unwrap();
        let player = NanrPlayer::new(&nanr, 0).unwrap();

        assert!(matches!(
            player.current_nmcr_multi_cell(&nmcr),
            Err(super::NanrCellResolveError::UnsupportedCellType(
                crate::NanrCellType::Cell
            ))
        ));
    }

    #[test]
    fn current_nanr_multicell_sequence_is_not_mistaken_for_ncer() {
        let mut nanr_bytes = sample_nanr(1, [2, 1, 3]);
        let sequence_cell_type = 0x10 + 0x08 + 0x18 + 0x06;
        write_u16(&mut nanr_bytes, sequence_cell_type, 2);
        let nanr = crate::NanrFile::parse(&nanr_bytes).unwrap();
        let ncer_bytes = sample_ncer_for_one_cell();
        let ncer = crate::NcerFile::parse(&ncer_bytes).unwrap();
        let player = NanrPlayer::new(&nanr, 0).unwrap();

        assert!(matches!(
            player.current_ncer_cell(&ncer),
            Err(super::NanrCellResolveError::UnsupportedCellType(
                crate::NanrCellType::MultiCell
            ))
        ));
    }

    #[test]
    fn advance_rejects_elapsed_tick_overflow() {
        let bytes = sample_nanr(2, [2, 1, 3]);
        let bank = crate::NanrFile::parse(&bytes).unwrap();
        let mut player = NanrPlayer::new(&bank, 0).unwrap();
        player.seek(u64::MAX);
        assert_eq!(player.advance(1), Err(NanrPlayerError::ElapsedTimeOverflow));
    }
}
