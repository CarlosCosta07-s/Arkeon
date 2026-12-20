//! Conversão da linha do tempo SSEQ de ticks musicais para frames de saída.
//!
//! Esta camada é independente do dispositivo de áudio. Ela aplica o mapa de
//! andamento global da sequência e mantém o instante de key-off de cada nota
//! separado do fim natural da amostra SWAV.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{SseqParameter, SseqTimeline, SseqTimelineEvent};

const TICKS_PER_QUARTER_NOTE: u128 = 48;
const DEFAULT_TEMPO_BPM: u16 = 120;
const MAX_TEMPO_BPM: i16 = 240;
const FRAME_FRACTION_BITS: u32 = 32;
const FRAME_FRACTION_SCALE: u128 = 1_u128 << FRAME_FRACTION_BITS;
const FRAME_FRACTION_MASK: u128 = FRAME_FRACTION_SCALE - 1;
const FRAME_FRACTION_HALF: u128 = FRAME_FRACTION_SCALE >> 1;

/// Falha ao converter ticks de uma sequência em frames de áudio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SseqFrameError {
    /// A taxa de saída precisa ser maior que zero.
    ZeroOutputSampleRate,
    /// O andamento SSEQ está fora do intervalo documentado de 1 a 240 BPM.
    InvalidTempo {
        /// Índice do evento que definiu o andamento.
        event_index: usize,
        /// Valor bruto assinado do comando Tempo.
        value: i16,
    },
    /// Os eventos recebidos não estão em ordem temporal não decrescente.
    NonMonotonicEventTicks {
        /// Índice do evento fora de ordem.
        event_index: usize,
        /// Tick observado no evento anterior.
        previous_tick: u64,
        /// Tick observado no evento atual.
        tick: u64,
    },
    /// A soma do tick inicial e da duração da nota excedeu u64.
    NoteEndTickOverflow {
        /// Índice do evento da nota.
        event_index: usize,
    },
    /// O cálculo de frames excedeu os limites inteiros suportados.
    FrameOverflow,
}

impl Display for SseqFrameError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroOutputSampleRate => {
                formatter.write_str("a taxa de saída de áudio deve ser maior que zero")
            }
            Self::InvalidTempo { event_index, value } => write!(
                formatter,
                "andamento SSEQ inválido no evento #{event_index}: {value} BPM (esperado 1..=240)"
            ),
            Self::NonMonotonicEventTicks {
                event_index,
                previous_tick,
                tick,
            } => write!(
                formatter,
                "eventos SSEQ fora de ordem no índice #{event_index}: tick {tick} após {previous_tick}"
            ),
            Self::NoteEndTickOverflow { event_index } => write!(
                formatter,
                "tick final da nota no evento #{event_index} excedeu o limite"
            ),
            Self::FrameOverflow => {
                formatter.write_str("a conversão SSEQ excedeu o limite de frames")
            }
        }
    }
}

impl Error for SseqFrameError {}

/// Posição em frames associada a um evento da linha do tempo SSEQ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SseqFrameEvent {
    source_event_index: usize,
    frame: u64,
    note_end_frame: Option<u64>,
}

impl SseqFrameEvent {
    /// Índice do evento correspondente em SseqTimeline::events().
    #[must_use]
    pub const fn source_event_index(self) -> usize {
        self.source_event_index
    }

    /// Frame absoluto de saída no qual o evento ocorre.
    #[must_use]
    pub const fn frame(self) -> u64 {
        self.frame
    }

    /// Frame absoluto em que a duração codificada da nota termina.
    ///
    /// Esse frame representa o instante de key-off/gate. Ele não encerra por si
    /// só a leitura do sample SWAV; o envelope futuro usará o instante para
    /// iniciar a fase de release.
    #[must_use]
    pub const fn note_end_frame(self) -> Option<u64> {
        self.note_end_frame
    }

    /// Comprimento do gate da nota em frames, quando o evento é uma nota.
    #[must_use]
    pub const fn duration_frames(self) -> Option<u64> {
        match self.note_end_frame {
            Some(end_frame) => Some(end_frame - self.frame),
            None => None,
        }
    }
}

/// Conversão determinística de uma linha do tempo SSEQ para frames de saída.
///
/// A taxa de saída é explícita; 32768 Hz é a taxa nominal usada pela referência
/// funcional, mas a API aceita outras taxas. O andamento inicial é 120 BPM.
/// Cada comando Tempo altera o andamento global a partir de seu tick.
///
/// O cálculo usa um acumulador fixo Q32.32 por segmento e arredonda cada
/// instante absoluto uma única vez, com empate para o inteiro par. Assim,
/// converter o início e o fim de uma nota não acumula arredondamento por tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseqFrameTimeline {
    events: Vec<SseqFrameEvent>,
    segments: Vec<TempoSegment>,
    output_sample_rate: u32,
    duration_frames: u64,
}

impl SseqFrameTimeline {
    /// Constrói as posições dos eventos e os gates das notas em frames.
    ///
    /// O formato SSEQ define 48 ticks por semínima; a duração musical de um
    /// tick é, portanto, 60 / (BPM * 48) segundos.
    ///
    /// # Errors
    ///
    /// Retorna erro se a taxa de saída for zero, se o andamento estiver fora
    /// de 1..=240 BPM, se os eventos não estiverem ordenados ou se o cálculo
    /// exceder os limites numéricos.
    pub fn new(timeline: &SseqTimeline, output_sample_rate: u32) -> Result<Self, SseqFrameError> {
        if output_sample_rate == 0 {
            return Err(SseqFrameError::ZeroOutputSampleRate);
        }

        let mut segments = Vec::with_capacity(timeline.events().len().saturating_add(1));
        segments.push(TempoSegment {
            start_tick: 0,
            start_frame_fixed: 0,
            tempo_bpm: DEFAULT_TEMPO_BPM,
        });

        let mut previous_tick = 0_u64;
        for (event_index, event) in timeline.events().iter().enumerate() {
            let tick = event_tick(event);
            if tick < previous_tick {
                return Err(SseqFrameError::NonMonotonicEventTicks {
                    event_index,
                    previous_tick,
                    tick,
                });
            }
            previous_tick = tick;

            if let SseqTimelineEvent::Parameter {
                parameter: SseqParameter::Tempo,
                value,
                ..
            } = event
            {
                if !(1..=MAX_TEMPO_BPM).contains(value) {
                    return Err(SseqFrameError::InvalidTempo {
                        event_index,
                        value: *value,
                    });
                }

                let start_frame_fixed = frame_at_tick_fixed(&segments, tick, output_sample_rate)?;
                segments.push(TempoSegment {
                    start_tick: tick,
                    start_frame_fixed,
                    tempo_bpm: u16::try_from(*value).map_err(|_| SseqFrameError::InvalidTempo {
                        event_index,
                        value: *value,
                    })?,
                });
            }
        }

        let mut events = Vec::with_capacity(timeline.events().len());
        for (source_event_index, event) in timeline.events().iter().enumerate() {
            let tick = event_tick(event);
            let frame = frame_at_tick(&segments, tick, output_sample_rate)?;
            let note_end_frame = match event {
                SseqTimelineEvent::Note { tick, duration, .. } => {
                    let end_tick = tick.checked_add(u64::from(*duration)).ok_or(
                        SseqFrameError::NoteEndTickOverflow {
                            event_index: source_event_index,
                        },
                    )?;
                    Some(frame_at_tick(&segments, end_tick, output_sample_rate)?)
                }
                _ => None,
            };

            events.push(SseqFrameEvent {
                source_event_index,
                frame,
                note_end_frame,
            });
        }

        let duration_frames =
            frame_at_tick(&segments, timeline.duration_ticks(), output_sample_rate)?;

        Ok(Self {
            events,
            segments,
            output_sample_rate,
            duration_frames,
        })
    }

    /// Eventos na mesma ordem da linha do tempo SSEQ original.
    #[must_use]
    pub fn events(&self) -> &[SseqFrameEvent] {
        &self.events
    }

    /// Converte um tick musical absoluto para o frame de saída correspondente.
    pub fn frame_at_tick(&self, tick: u64) -> Result<u64, SseqFrameError> {
        frame_at_tick(&self.segments, tick, self.output_sample_rate)
    }

    /// Retorna o maior tick cujo frame absoluto não ultrapassa o frame informado.
    ///
    /// A busca respeita as mudanças de andamento e a mesma regra de
    /// arredondamento usada durante a preparação de eventos.
    pub fn tick_at_or_before_frame(&self, frame: u64) -> Result<u64, SseqFrameError> {
        let frame_fixed = u128::from(frame)
            .checked_mul(FRAME_FRACTION_SCALE)
            .ok_or(SseqFrameError::FrameOverflow)?;
        let segment_index = self
            .segments
            .partition_point(|segment| segment.start_frame_fixed <= frame_fixed)
            .saturating_sub(1);
        let segment = self
            .segments
            .get(segment_index)
            .ok_or(SseqFrameError::FrameOverflow)?;
        let mut low = segment.start_tick;
        let mut high = self
            .segments
            .get(segment_index + 1)
            .map_or(u64::MAX, |next| next.start_tick.saturating_sub(1));
        while low < high {
            let midpoint = low + (high - low) / 2 + 1;
            match frame_at_tick(&self.segments, midpoint, self.output_sample_rate) {
                Ok(midpoint_frame) if midpoint_frame <= frame => low = midpoint,
                Ok(_) | Err(SseqFrameError::FrameOverflow) => high = midpoint - 1,
                Err(error) => return Err(error),
            }
        }
        Ok(low)
    }

    /// Taxa de saída usada para a conversão.
    #[must_use]
    pub const fn output_sample_rate(&self) -> u32 {
        self.output_sample_rate
    }

    /// Duração total da linha do tempo em frames, incluindo o gate mais longo.
    #[must_use]
    pub const fn duration_frames(&self) -> u64 {
        self.duration_frames
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TempoSegment {
    start_tick: u64,
    start_frame_fixed: u128,
    tempo_bpm: u16,
}

fn event_tick(event: &SseqTimelineEvent) -> u64 {
    match event {
        SseqTimelineEvent::Note { tick, .. }
        | SseqTimelineEvent::Program { tick, .. }
        | SseqTimelineEvent::Parameter { tick, .. }
        | SseqTimelineEvent::TieCommand { tick, .. }
        | SseqTimelineEvent::PitchChange { tick, .. }
        | SseqTimelineEvent::TrackEnd { tick, .. } => *tick,
    }
}

fn frame_at_tick(
    segments: &[TempoSegment],
    tick: u64,
    output_sample_rate: u32,
) -> Result<u64, SseqFrameError> {
    round_fixed_frame(frame_at_tick_fixed(segments, tick, output_sample_rate)?)
}

fn frame_at_tick_fixed(
    segments: &[TempoSegment],
    tick: u64,
    output_sample_rate: u32,
) -> Result<u128, SseqFrameError> {
    let segment_index = segments
        .partition_point(|segment| segment.start_tick <= tick)
        .saturating_sub(1);
    let segment = segments
        .get(segment_index)
        .ok_or(SseqFrameError::FrameOverflow)?;
    let delta_ticks = tick
        .checked_sub(segment.start_tick)
        .ok_or(SseqFrameError::FrameOverflow)?;
    let frame_delta = fixed_frames_for_ticks(delta_ticks, output_sample_rate, segment.tempo_bpm)?;

    segment
        .start_frame_fixed
        .checked_add(frame_delta)
        .ok_or(SseqFrameError::FrameOverflow)
}

fn fixed_frames_for_ticks(
    delta_ticks: u64,
    output_sample_rate: u32,
    tempo_bpm: u16,
) -> Result<u128, SseqFrameError> {
    let numerator = u128::from(delta_ticks)
        .checked_mul(u128::from(output_sample_rate))
        .and_then(|value| value.checked_mul(60))
        .and_then(|value| value.checked_mul(FRAME_FRACTION_SCALE))
        .ok_or(SseqFrameError::FrameOverflow)?;
    let denominator = u128::from(tempo_bpm)
        .checked_mul(TICKS_PER_QUARTER_NOTE)
        .ok_or(SseqFrameError::FrameOverflow)?;

    Ok(numerator / denominator)
}

fn round_fixed_frame(frame: u128) -> Result<u64, SseqFrameError> {
    let whole_frames = frame >> FRAME_FRACTION_BITS;
    let fractional_frames = frame & FRAME_FRACTION_MASK;
    let round_up = fractional_frames > FRAME_FRACTION_HALF
        || (fractional_frames == FRAME_FRACTION_HALF && (whole_frames & 1) == 1);
    let rounded = whole_frames
        .checked_add(if round_up { 1 } else { 0 })
        .ok_or(SseqFrameError::FrameOverflow)?;

    u64::try_from(rounded).map_err(|_| SseqFrameError::FrameOverflow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SseqFile, SseqRunLimits};

    fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn make_sseq(commands: &[u8]) -> Vec<u8> {
        let file_size = 0x1C + commands.len();
        let mut bytes = vec![0; file_size];
        bytes[0..4].copy_from_slice(b"SSEQ");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        put_u16(&mut bytes, 6, 0x0100);
        put_u32(
            &mut bytes,
            8,
            u32::try_from(file_size).expect("fixture size fits u32"),
        );
        put_u16(&mut bytes, 0x0C, 0x10);
        put_u16(&mut bytes, 0x0E, 1);
        bytes[0x10..0x14].copy_from_slice(b"DATA");
        put_u32(
            &mut bytes,
            0x14,
            u32::try_from(0x0C + commands.len()).expect("section size fits u32"),
        );
        put_u32(&mut bytes, 0x18, 0x1C);
        bytes[0x1C..].copy_from_slice(commands);
        bytes
    }

    fn run(commands: &[u8]) -> SseqTimeline {
        let bytes = make_sseq(commands);
        let sequence = SseqFile::parse(&bytes).expect("SSEQ sintético válido");
        SseqTimeline::run(sequence, SseqRunLimits::default()).expect("linha do tempo válida")
    }

    #[test]
    fn default_tempo_maps_a_quarter_note_to_half_a_second() {
        let timeline = run(&[0x3C, 0x64, 0x30, 0xFF]);
        let frames = SseqFrameTimeline::new(&timeline, 32_768).expect("conversão em 32.768 Hz");

        assert_eq!(frames.output_sample_rate(), 32_768);
        assert_eq!(frames.duration_frames(), 16_384);
        assert_eq!(frames.events()[0].frame(), 0);
        assert_eq!(frames.events()[0].note_end_frame(), Some(16_384));
        assert_eq!(frames.events()[0].duration_frames(), Some(16_384));
    }

    #[test]
    fn tick_and_frame_conversion_round_trip_across_tempo_changes() {
        let timeline = run(&[0x3C, 0x64, 0x30, 0xE1, 0xF0, 0x00, 0x3E, 0x64, 0x30, 0xFF]);
        let frames = SseqFrameTimeline::new(&timeline, 32_768).expect("tempo válido");

        assert_eq!(frames.frame_at_tick(48).unwrap(), 16_384);
        assert_eq!(frames.frame_at_tick(72).unwrap(), 20_480);
        assert_eq!(frames.frame_at_tick(96).unwrap(), 24_576);
        assert_eq!(frames.tick_at_or_before_frame(16_384).unwrap(), 48);
        assert_eq!(frames.tick_at_or_before_frame(20_480).unwrap(), 72);
        assert_eq!(frames.tick_at_or_before_frame(24_575).unwrap(), 95);
    }

    #[test]
    fn tempo_command_changes_the_frame_rate_from_its_tick() {
        let timeline = run(&[
            0x3C, 0x64, 0x30, // note for 48 ticks at default 120 BPM
            0xE1, 0xF0, 0x00, // tempo 240 BPM
            0x3E, 0x64, 0x30, // note for 48 ticks at 240 BPM
            0xFF,
        ]);
        let frames = SseqFrameTimeline::new(&timeline, 32_768).expect("tempo válido");

        assert_eq!(frames.events()[0].note_end_frame(), Some(16_384));
        assert_eq!(frames.events()[1].frame(), 16_384);
        assert_eq!(frames.events()[2].frame(), 16_384);
        assert_eq!(frames.events()[2].note_end_frame(), Some(24_576));
        assert_eq!(frames.duration_frames(), 24_576);
    }

    #[test]
    fn tempo_change_on_another_track_changes_an_active_note_gate() {
        let timeline = run(&[
            0x93, 0x01, 0x09, 0x00, 0x00, // open track 1 at offset 9
            0x3C, 0x64, 0x60, // track 0 note for 96 ticks
            0xFF, // end track 0
            0x80, 0x30, // track 1 waits 48 ticks
            0xE1, 0xF0, 0x00, // tempo 240 BPM at tick 48
            0xFF,
        ]);
        let frames = SseqFrameTimeline::new(&timeline, 32_768).expect("tempo válido");

        let note = frames.events()[0];
        assert_eq!(note.frame(), 0);
        assert_eq!(note.note_end_frame(), Some(24_576));
        assert_eq!(note.duration_frames(), Some(24_576));
    }

    #[test]
    fn absolute_tick_rounding_does_not_accumulate_per_tick_drift() {
        let timeline = run(&[
            0x3C, 0x64, 0x01, // note at tick 0
            0x3D, 0x64, 0x01, // note at tick 1
            0x3E, 0x64, 0x01, // note at tick 2
            0xFF,
        ]);
        let frames = SseqFrameTimeline::new(&timeline, 32_768).expect("taxa válida");

        assert_eq!(frames.events()[0].frame(), 0);
        assert_eq!(frames.events()[0].note_end_frame(), Some(341));
        assert_eq!(frames.events()[1].frame(), 341);
        assert_eq!(frames.events()[1].note_end_frame(), Some(683));
        assert_eq!(frames.events()[2].frame(), 683);
        assert_eq!(frames.events()[2].note_end_frame(), Some(1_024));
        assert_eq!(frames.duration_frames(), 1_024);
    }

    #[test]
    fn last_tempo_change_at_the_same_tick_wins_for_following_frames() {
        let timeline = run(&[
            0xE1, 0xB4, 0x00, // 180 BPM
            0xE1, 0xF0, 0x00, // 240 BPM, same tick
            0x3C, 0x64, 0x30, // quarter note at 240 BPM
            0xFF,
        ]);
        let frames = SseqFrameTimeline::new(&timeline, 32_768).expect("tempos válidos");

        assert_eq!(frames.events()[2].frame(), 0);
        assert_eq!(frames.events()[2].note_end_frame(), Some(8_192));
    }

    #[test]
    fn rejects_invalid_tempos_and_zero_output_rate() {
        for tempo in [0_i16, -1, 241] {
            let tempo_bytes = tempo.to_le_bytes();
            let timeline = run(&[0xE1, tempo_bytes[0], tempo_bytes[1], 0xFF]);
            assert!(matches!(
                SseqFrameTimeline::new(&timeline, 32_768),
                Err(SseqFrameError::InvalidTempo { value, .. }) if value == tempo
            ));
        }

        let timeline = run(&[0x3C, 0x64, 0x01, 0xFF]);
        assert_eq!(
            SseqFrameTimeline::new(&timeline, 0),
            Err(SseqFrameError::ZeroOutputSampleRate)
        );
    }
}
