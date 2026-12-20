//! Player incremental de uma sequência SDAT/SSEQ em frames de áudio.
//!
//! A preparação resolve todas as notas e reserva os buffers antes do callback.
//! Durante a reprodução, os eventos são ativados no frame inicial, recebem
//! key-off no frame final calculado pelo mapa de tempo e são somados pelo mixer.
//! Cada instância mantém um limite local de 16 slots para reprodução isolada.
//! A arbitragem global entre vários players pertence a `SdatAudioRuntime` e
//! ainda não está conectada ao ciclo de notas deste player. O dispositivo de
//! áudio continua sendo um serviço separado desta camada host.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::sseq_timeline::pitch_bend_offset_64;
use crate::{
    DsAudioChannelClass, DsAudioChannelHandle, PcmAdsrEnvelope, SdatAdsrError, SdatAudioRuntime,
    SdatAudioRuntimeAllocation, SdatAudioRuntimeError, SdatAudioVoice, SdatAudioVoiceKind,
    SdatMixParameters, SdatMixerError, SdatStereoMixer, SdatTimelineNote, SdatVoiceError,
    SdatVoiceHandle, SseqFrameError, SseqFrameTimeline, SseqParameter, SseqTimeline,
    SseqTimelineEvent,
};

/// Quantidade de canais de voz físicos do Nintendo DS.
pub const SDAT_HARDWARE_CHANNEL_COUNT: usize = 16;

/// Erros de preparação, agendamento ou renderização de uma sequência.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdatPlayerError {
    /// A taxa de saída precisa ser maior que zero.
    ZeroOutputSampleRate,
    /// A linha do tempo de frames foi criada para outra taxa de amostragem.
    FrameRateMismatch {
        /// Taxa usada para preparar os frames.
        frame_rate: u32,
        /// Taxa solicitada pelo player.
        output_sample_rate: u32,
    },
    /// A linha do tempo de frames não possui um evento para cada evento SSEQ.
    FrameTimelineLengthMismatch {
        /// Quantidade de eventos SSEQ.
        timeline_events: usize,
        /// Quantidade de eventos com frame.
        frame_events: usize,
    },
    /// A conversão de ticks usada pelo skip excedeu o domínio numérico.
    FrameTimeline(SseqFrameError),
    /// A quantidade de notas resolvidas difere da quantidade de notas SSEQ.
    ResolvedNoteCountMismatch {
        /// Quantidade de notas SSEQ.
        timeline_notes: usize,
        /// Quantidade de notas resolvidas pelo SDAT.
        resolved_notes: usize,
    },
    /// O índice de origem de um evento de frame não corresponde à posição SSEQ.
    FrameEventIndexMismatch {
        /// Índice esperado na linha do tempo.
        expected: usize,
        /// Índice armazenado no evento de frame.
        actual: usize,
    },
    /// Uma nota resolvida não corresponde ao evento SSEQ que deveria representar.
    ResolvedNoteMismatch {
        /// Índice da nota na ordem de eventos SSEQ.
        note_index: usize,
    },
    /// Um parâmetro bruto necessário para a voz está fora do domínio do player.
    InvalidNoteParameter {
        /// Índice da nota na ordem de eventos SSEQ.
        note_index: usize,
        /// Nome do parâmetro inválido.
        parameter: &'static str,
        /// Valor recebido.
        value: i16,
    },
    /// O volume da sequência excedeu o domínio de 7 bits.
    InvalidSequenceVolume {
        /// Índice da nota na ordem de eventos SSEQ.
        note_index: usize,
        /// Volume bruto do registro INFO SEQ.
        value: u8,
    },
    /// Falha ao criar uma fonte PCM/PSG.
    Voice(SdatVoiceError),
    /// Falha ao converter ADSR Nitro para a envelope host.
    Envelope(SdatAdsrError),
    /// Falha ao reservar ou inserir vozes no mixer.
    Mixer(SdatMixerError),
    /// Não foi possível reservar a agenda/coleção de vozes.
    AllocationFailed,
    /// O contador absoluto de frames excedeu u64.
    FrameCounterOverflow,
    /// Estado interno de uma voz agendada inconsistente.
    InvalidScheduledVoiceState,
    /// O runtime compartilhado de canais/trilhas rejeitou uma operação.
    Runtime(SdatAudioRuntimeError),
}

impl Display for SdatPlayerError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroOutputSampleRate => {
                formatter.write_str("a taxa de saída do player deve ser maior que zero")
            }
            Self::FrameRateMismatch {
                frame_rate,
                output_sample_rate,
            } => write!(
                formatter,
                "mapa de frames usa {frame_rate} Hz, mas o player recebeu {output_sample_rate} Hz"
            ),
            Self::FrameTimelineLengthMismatch {
                timeline_events,
                frame_events,
            } => write!(
                formatter,
                "linha do tempo SSEQ tem {timeline_events} eventos, mapa de frames tem {frame_events}"
            ),
            Self::FrameTimeline(error) => write!(formatter, "mapa temporal SSEQ: {error}"),
            Self::ResolvedNoteCountMismatch {
                timeline_notes,
                resolved_notes,
            } => write!(
                formatter,
                "sequência possui {timeline_notes} notas, mas o SDAT resolveu {resolved_notes}"
            ),
            Self::FrameEventIndexMismatch { expected, actual } => write!(
                formatter,
                "evento de frame aponta para o índice {actual}, esperado {expected}"
            ),
            Self::ResolvedNoteMismatch { note_index } => write!(
                formatter,
                "nota resolvida #{note_index} não corresponde ao evento SSEQ"
            ),
            Self::InvalidNoteParameter {
                note_index,
                parameter,
                value,
            } => write!(
                formatter,
                "parâmetro {parameter}={value} inválido na nota #{note_index}"
            ),
            Self::InvalidSequenceVolume { note_index, value } => write!(
                formatter,
                "volume INFO SEQ {value} fora de 0..=127 na nota #{note_index}"
            ),
            Self::Voice(error) => write!(formatter, "falha ao criar voz SDAT: {error}"),
            Self::Envelope(error) => write!(formatter, "falha ao criar envelope ADSR: {error}"),
            Self::Mixer(error) => write!(formatter, "falha no mixer SDAT: {error}"),
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar a memória do player SDAT")
            }
            Self::FrameCounterOverflow => {
                formatter.write_str("o contador absoluto de frames do player excedeu u64")
            }
            Self::InvalidScheduledVoiceState => {
                formatter.write_str("a voz agendada já havia sido consumida")
            }
            Self::Runtime(error) => write!(formatter, "runtime global de áudio: {error}"),
        }
    }
}

impl Error for SdatPlayerError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Voice(error) => Some(error),
            Self::Envelope(error) => Some(error),
            Self::Mixer(error) => Some(error),
            Self::Runtime(error) => Some(error),
            Self::FrameTimeline(error) => Some(error),
            _ => None,
        }
    }
}

impl From<SdatVoiceError> for SdatPlayerError {
    fn from(error: SdatVoiceError) -> Self {
        Self::Voice(error)
    }
}

impl From<SdatAdsrError> for SdatPlayerError {
    fn from(error: SdatAdsrError) -> Self {
        Self::Envelope(error)
    }
}

impl From<SdatMixerError> for SdatPlayerError {
    fn from(error: SdatMixerError) -> Self {
        Self::Mixer(error)
    }
}

impl From<SdatAudioRuntimeError> for SdatPlayerError {
    fn from(error: SdatAudioRuntimeError) -> Self {
        Self::Runtime(error)
    }
}

impl From<SseqFrameError> for SdatPlayerError {
    fn from(error: SseqFrameError) -> Self {
        Self::FrameTimeline(error)
    }
}

#[derive(Debug)]
struct ScheduledVoice<'a> {
    track: u8,
    source_event_index: usize,
    player_priority: u8,
    track_priority: u8,
    velocity: u8,
    tie: bool,
    effective_key: u8,
    /// Deslocamento de pitch bend da nota em 1/64 de semitom.
    bend_offset_64: i32,
    start_frame: u64,
    off_frame: u64,
    source: Option<SdatAudioVoice<'a>>,
    parameters: SdatMixParameters,
    envelope: Option<PcmAdsrEnvelope>,
    stop_on_off: bool,
}

/// Modo de mute aplicado às trilhas selecionadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SdatPlayerMuteMode {
    /// Reprodução normal.
    #[default]
    Off,
    /// Mantém o sequenciamento e silencia as vozes selecionadas.
    NoStop,
    /// Envia key-off às vozes e suprime novos note-ons selecionados.
    Release,
    /// Interrompe imediatamente as vozes e suprime novos note-ons selecionados.
    Stop,
}

/// Estado efetivo de controles de um player SDAT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SdatPlayerControlState {
    /// Congela o clock e a renderização do player.
    pub paused: bool,
    /// Prioridade usada pelo alocador global.
    pub priority: u8,
    /// Volume geral no intervalo 0–127.
    pub volume: u8,
    /// Canais físicos que o player pode alocar.
    pub allocatable_channels: u16,
    /// Máscara das trilhas afetadas pelo modo de mute.
    pub muted_tracks: u32,
    /// Ação aplicada às trilhas selecionadas.
    pub mute_mode: SdatPlayerMuteMode,
}

impl Default for SdatPlayerControlState {
    fn default() -> Self {
        Self {
            paused: false,
            priority: 64,
            volume: 127,
            allocatable_channels: u16::MAX,
            muted_tracks: 0,
            mute_mode: SdatPlayerMuteMode::Off,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ScheduledTrackPriorityChange {
    frame: u64,
    source_event_index: usize,
    track: u8,
    priority: u8,
}

#[derive(Debug, Clone, Copy)]
struct ScheduledTrackPitchChange {
    frame: u64,
    source_event_index: usize,
    track: u8,
    bend_offset_64: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrackReleaseKind {
    /// SSEQ 0xC8 chama track_release_all em toda mudança do estado Tie.
    AllVoices,
    /// Fim da trilha libera Tie e fontes contínuas/loopadas sem duração automática.
    TiedVoices,
}

#[derive(Debug, Clone, Copy)]
struct ScheduledTrackRelease {
    frame: u64,
    source_event_index: usize,
    track: u8,
    kind: TrackReleaseKind,
}

#[derive(Debug, Clone, Copy)]
struct ActiveVoice {
    handle: SdatVoiceHandle,
    channel_index: u8,
    global_channel: Option<DsAudioChannelHandle>,
    track: u8,
    player_priority: u8,
    track_priority: u8,
    velocity: u8,
    /// Tecla efetiva (nota + transposição) usada para recalcular o pitch.
    effective_key: u8,
    /// Pitch bend vigente da voz em 1/64 de semitom.
    bend_offset_64: i32,
    base_parameters: SdatMixParameters,
    off_frame: u64,
    stop_on_off: bool,
    key_off_sent: bool,
}

/// Player host de uma sequência resolvida do SDAT, com clock absoluto em frames.
///
/// As notas são preparadas na mesma ordem da linha do tempo SSEQ. O player
/// mantém exatamente 16 slots físicos, usa o primeiro slot livre e descarta
/// o note-on quando todos estão ocupados. Os slots permanecem reservados
/// durante a cauda ADSR e são liberados quando o mixer encerra a voz.
///
/// O ganho de nota acompanha o perfil observado no Eidos:
/// sequência × volume da trilha × expression × velocity, cada fator dividido
/// por 127. O pan vem do estado da trilha. main_volume, prioridades e os
/// demais controladores permanecem preservados na nota resolvida, mas ainda
/// não alteram vozes já iniciadas nesta primeira etapa de agendamento.
#[derive(Debug)]
pub struct SdatSequencePlayer<'a> {
    scheduled: Vec<ScheduledVoice<'a>>,
    next_note: usize,
    priority_changes: Vec<ScheduledTrackPriorityChange>,
    next_priority_change: usize,
    pitch_changes: Vec<ScheduledTrackPitchChange>,
    next_pitch_change: usize,
    track_releases: Vec<ScheduledTrackRelease>,
    next_track_release: usize,
    active: Vec<ActiveVoice>,
    channels: [Option<SdatVoiceHandle>; SDAT_HARDWARE_CHANNEL_COUNT],
    voice_overflows: u32,
    mixer: SdatStereoMixer<'a>,
    output_sample_rate: u32,
    current_frame: u64,
    duration_frames: u64,
    track_mask: u16,
    controls: SdatPlayerControlState,
    priority_override: Option<u8>,
    frame_timeline: SseqFrameTimeline,
}

impl<'a> SdatSequencePlayer<'a> {
    /// Prepara um player a partir da linha do tempo, dos frames e das notas SDAT.
    ///
    /// resolved_notes deve ser o resultado de
    /// SdatArchive::resolve_timeline_notes para o mesmo timeline.
    ///
    /// # Errors
    ///
    /// Retorna erro quando as linhas do tempo não correspondem, quando um
    /// parâmetro da nota é inválido, quando a resolução da voz falha ou quando
    /// não é possível reservar previamente a memória necessária.
    pub fn new(
        timeline: &SseqTimeline,
        frame_timeline: &SseqFrameTimeline,
        resolved_notes: Vec<SdatTimelineNote<'a>>,
        output_sample_rate: u32,
    ) -> Result<Self, SdatPlayerError> {
        if output_sample_rate == 0 {
            return Err(SdatPlayerError::ZeroOutputSampleRate);
        }
        if frame_timeline.output_sample_rate() != output_sample_rate {
            return Err(SdatPlayerError::FrameRateMismatch {
                frame_rate: frame_timeline.output_sample_rate(),
                output_sample_rate,
            });
        }
        if timeline.events().len() != frame_timeline.events().len() {
            return Err(SdatPlayerError::FrameTimelineLengthMismatch {
                timeline_events: timeline.events().len(),
                frame_events: frame_timeline.events().len(),
            });
        }

        let expected_notes = timeline
            .events()
            .iter()
            .filter(|event| matches!(event, SseqTimelineEvent::Note { .. }))
            .count();
        if expected_notes != resolved_notes.len() {
            return Err(SdatPlayerError::ResolvedNoteCountMismatch {
                timeline_notes: expected_notes,
                resolved_notes: resolved_notes.len(),
            });
        }

        let priority_change_count = timeline
            .events()
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    SseqTimelineEvent::Parameter {
                        parameter: SseqParameter::Priority,
                        ..
                    }
                )
            })
            .count();
        let mut priority_changes = Vec::new();
        priority_changes
            .try_reserve_exact(priority_change_count)
            .map_err(|_| SdatPlayerError::AllocationFailed)?;

        let pitch_change_count = timeline
            .events()
            .iter()
            .filter(|event| matches!(event, SseqTimelineEvent::PitchChange { .. }))
            .count();
        let mut pitch_changes = Vec::new();
        pitch_changes
            .try_reserve_exact(pitch_change_count)
            .map_err(|_| SdatPlayerError::AllocationFailed)?;

        let track_release_count = timeline
            .events()
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    SseqTimelineEvent::TieCommand { .. } | SseqTimelineEvent::TrackEnd { .. }
                )
            })
            .count();
        let mut track_releases = Vec::new();
        track_releases
            .try_reserve_exact(track_release_count)
            .map_err(|_| SdatPlayerError::AllocationFailed)?;

        let mut scheduled = Vec::new();
        scheduled
            .try_reserve_exact(expected_notes)
            .map_err(|_| SdatPlayerError::AllocationFailed)?;
        let mut note_iter = resolved_notes.into_iter();
        let mut previous_start_frame = 0_u64;

        for (source_event_index, event) in timeline.events().iter().enumerate() {
            let frame_event = frame_timeline.events()[source_event_index];
            if frame_event.source_event_index() != source_event_index {
                return Err(SdatPlayerError::FrameEventIndexMismatch {
                    expected: source_event_index,
                    actual: frame_event.source_event_index(),
                });
            }

            match event {
                SseqTimelineEvent::TieCommand { track, .. } => {
                    track_releases.push(ScheduledTrackRelease {
                        frame: frame_event.frame(),
                        source_event_index,
                        track: *track,
                        kind: TrackReleaseKind::AllVoices,
                    });
                }
                SseqTimelineEvent::TrackEnd { track, .. } => {
                    track_releases.push(ScheduledTrackRelease {
                        frame: frame_event.frame(),
                        source_event_index,
                        track: *track,
                        kind: TrackReleaseKind::TiedVoices,
                    });
                }
                _ => {}
            }

            if let SseqTimelineEvent::PitchChange {
                track,
                bend_offset_64,
                ..
            } = event
            {
                pitch_changes.push(ScheduledTrackPitchChange {
                    frame: frame_event.frame(),
                    source_event_index,
                    track: *track,
                    bend_offset_64: *bend_offset_64,
                });
            }

            if let SseqTimelineEvent::Parameter {
                track,
                parameter: SseqParameter::Priority,
                value,
                ..
            } = event
                && let Ok(priority) = u8::try_from(*value)
            {
                priority_changes.push(ScheduledTrackPriorityChange {
                    frame: frame_event.frame(),
                    source_event_index,
                    track: *track,
                    priority,
                });
            }

            let SseqTimelineEvent::Note {
                tick,
                track,
                key,
                velocity,
                duration,
                tie,
                ..
            } = event
            else {
                continue;
            };

            let note_index = scheduled.len();
            let note = note_iter
                .next()
                .ok_or(SdatPlayerError::ResolvedNoteCountMismatch {
                    timeline_notes: expected_notes,
                    resolved_notes: note_index,
                })?;
            if note.tick != *tick
                || note.track != *track
                || note.key != *key
                || note.velocity != *velocity
                || note.duration != *duration
                || note.tie != *tie
            {
                return Err(SdatPlayerError::ResolvedNoteMismatch { note_index });
            }

            let start_frame = frame_event.frame();
            let gate_off_frame = frame_event
                .note_end_frame()
                .ok_or(SdatPlayerError::ResolvedNoteMismatch { note_index })?;
            if start_frame < previous_start_frame || gate_off_frame < start_frame {
                return Err(SdatPlayerError::ResolvedNoteMismatch { note_index });
            }
            previous_start_frame = start_frame;

            if note.sequence_volume > 127 {
                return Err(SdatPlayerError::InvalidSequenceVolume {
                    note_index,
                    value: note.sequence_volume,
                });
            }
            let volume = validate_7_bit("volume", note.volume, note_index)?;
            let expression = validate_7_bit("expression", note.expression, note_index)?;
            let pan = validate_7_bit("pan", note.pan, note_index)?;
            if note.velocity > 127 {
                return Err(SdatPlayerError::InvalidNoteParameter {
                    note_index,
                    parameter: "velocity",
                    value: i16::from(note.velocity),
                });
            }

            let denominator = 127.0_f64.powi(4);
            let gain = (f64::from(note.sequence_volume)
                * f64::from(volume)
                * f64::from(expression)
                * f64::from(note.velocity))
                / denominator;
            let parameters = SdatMixParameters::new(gain, pan)?;
            let envelope_config = note
                .resolved
                .adsr_parameters()
                .to_envelope_config(output_sample_rate)?;
            let stop_on_off = envelope_config.release_frames().is_none();
            let envelope = PcmAdsrEnvelope::new(envelope_config);
            let effective_key = u8::try_from(i16::from(note.key) + note.transpose)
                .map_err(|_| SdatPlayerError::InvalidScheduledVoiceState)?;
            let bend_offset_64 = pitch_bend_offset_64(note.pitch_bend, note.bend_range);
            let mut source = note.create_voice(output_sample_rate)?;
            if bend_offset_64 != 0 {
                source.set_pitch_64(i32::from(effective_key) * 64 + bend_offset_64)?;
            }
            let requested_gate_frames = gate_off_frame - start_frame;
            let minimum_gate_frames = if source.is_psg() {
                minimum_psg_gate_frames(output_sample_rate)
            } else {
                0
            };
            let natural_frames = source.natural_duration_frames().unwrap_or(0);
            let effective_gate_frames = requested_gate_frames
                .max(minimum_gate_frames)
                .max(natural_frames);
            let off_frame = if *tie || (*duration == 0 && source.is_looping_source()) {
                u64::MAX
            } else {
                start_frame
                    .checked_add(effective_gate_frames)
                    .ok_or(SdatPlayerError::FrameCounterOverflow)?
            };

            scheduled.push(ScheduledVoice {
                track: *track,
                source_event_index,
                player_priority: note.sequence_player_priority,
                track_priority: note
                    .track_priority
                    .unwrap_or(note.sequence_channel_priority),
                velocity: note.velocity,
                tie: *tie,
                effective_key,
                bend_offset_64,
                start_frame,
                off_frame,
                source: Some(source),
                parameters,
                envelope: Some(envelope),
                stop_on_off,
            });
        }

        if note_iter.next().is_some() {
            return Err(SdatPlayerError::ResolvedNoteCountMismatch {
                timeline_notes: expected_notes,
                resolved_notes: expected_notes.saturating_add(1),
            });
        }

        let mut mixer = SdatStereoMixer::new();
        mixer.reserve_additional_voices(SDAT_HARDWARE_CHANNEL_COUNT)?;
        let mut active = Vec::new();
        active
            .try_reserve_exact(SDAT_HARDWARE_CHANNEL_COUNT)
            .map_err(|_| SdatPlayerError::AllocationFailed)?;

        Ok(Self {
            scheduled,
            next_note: 0,
            priority_changes,
            next_priority_change: 0,
            pitch_changes,
            next_pitch_change: 0,
            track_releases,
            next_track_release: 0,
            active,
            channels: [None; SDAT_HARDWARE_CHANNEL_COUNT],
            voice_overflows: 0,
            mixer,
            output_sample_rate,
            current_frame: 0,
            duration_frames: frame_timeline.duration_frames(),
            track_mask: timeline.track_mask(),
            controls: SdatPlayerControlState::default(),
            priority_override: None,
            frame_timeline: frame_timeline.clone(),
        })
    }

    /// Máscara das trilhas SSEQ iniciadas pela sequência, mesmo sem notas.
    ///
    /// Cada bit representa o identificador original da trilha (0–15), não um
    /// canal físico do mixer. O resultado é usado para reservar o pool
    /// compartilhado antes de iniciar a reprodução.
    #[must_use]
    pub const fn sseq_track_mask(&self) -> u16 {
        self.track_mask
    }

    /// Taxa de saída usada para criar as fontes e envelopes.
    #[must_use]
    pub const fn output_sample_rate(&self) -> u32 {
        self.output_sample_rate
    }

    /// Posição absoluta atual do player em frames.
    #[must_use]
    pub const fn current_frame(&self) -> u64 {
        self.current_frame
    }

    /// Quantidade de vozes atualmente inseridas no mixer, incluindo releases.
    #[must_use]
    pub fn active_voice_count(&self) -> usize {
        self.mixer.voice_count()
    }

    /// Quantidade de slots físicos ocupados, incluindo vozes em release.
    #[must_use]
    pub fn occupied_channel_count(&self) -> usize {
        self.channels
            .iter()
            .filter(|handle| handle.is_some())
            .count()
    }

    /// Máscara de 16 bits dos canais físicos ocupados.
    #[must_use]
    pub fn active_channel_mask(&self) -> u16 {
        self.channels
            .iter()
            .enumerate()
            .fold(0_u16, |mask, (index, handle)| {
                if handle.is_some() {
                    mask | (1_u16 << index)
                } else {
                    mask
                }
            })
    }

    /// Consulta o handle da voz que ocupa um slot local.
    ///
    /// O handle identifica a voz, não apenas a posição reutilizável do slot.
    #[must_use]
    pub fn channel_voice_handle(&self, channel_index: usize) -> Option<SdatVoiceHandle> {
        self.channels.get(channel_index).copied().flatten()
    }

    /// Interrompe imediatamente uma voz identificada pelo handle do mixer.
    ///
    /// A identidade por handle impede que uma notificação atrasada de roubo
    /// encerre uma voz substituta que reutilizou o mesmo slot local.
    /// Retorna false se a voz já não pertencer a este player.
    pub fn evict_voice_immediately(&mut self, handle: SdatVoiceHandle) -> bool {
        let Some(channel_index) = self
            .channels
            .iter()
            .position(|candidate| *candidate == Some(handle))
        else {
            return false;
        };

        if !self.mixer.stop_voice(handle) {
            return false;
        }
        self.channels[channel_index] = None;

        if let Some(active_index) = self
            .active
            .iter()
            .position(|active| active.handle == handle)
        {
            self.active.swap_remove(active_index);
        }

        true
    }

    /// Interrompe imediatamente a voz que ocupa um canal local específico.
    ///
    /// Retorna false quando o canal está livre ou o índice não existe.
    pub fn evict_channel_immediately(&mut self, channel_index: usize) -> bool {
        let Some(handle) = self.channel_voice_handle(channel_index) else {
            return false;
        };
        self.evict_voice_immediately(handle)
    }

    /// Quantidade acumulada de notas descartadas por falta de canal físico.
    #[must_use]
    pub const fn voice_overflows(&self) -> u32 {
        self.voice_overflows
    }

    /// Indica que a sequência terminou e todas as vozes/release tails foram encerradas.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.current_frame >= self.duration_frames
            && self.next_note == self.scheduled.len()
            && self.next_track_release == self.track_releases.len()
            && self.active.is_empty()
            && self.mixer.voice_count() == 0
    }

    /// Renderiza e substitui frames estéreo na escala PCM16 representada por f64.
    ///
    /// Este modo limpa cada segmento antes de renderizar, preservando o
    /// comportamento standalone histórico do player.
    ///
    /// Os eventos de início e key-off dentro do bloco dividem a renderização em
    /// trechos, preservando o frame exato. A função não aloca memória.
    ///
    /// # Errors
    ///
    /// Retorna erro se o buffer estéreo tiver comprimento ímpar ou se ocorrer
    /// uma falha interna do mixer/contador.
    pub fn render(&mut self, output_stereo: &mut [f64]) -> Result<usize, SdatPlayerError> {
        self.render_internal(output_stereo, false)
    }

    /// Soma este player ao buffer estéreo existente, sem limpar nem saturar.
    ///
    /// Use esta função para agregar vários players no mesmo buffer. O
    /// agregador deve limpar o buffer uma única vez antes do primeiro player
    /// e saturar PCM16 somente depois de todos terem renderizado.
    ///
    /// A função mantém a mesma divisão por eventos e não aloca memória.
    ///
    /// # Errors
    ///
    /// Retorna erro se o buffer estéreo tiver comprimento ímpar ou se ocorrer
    /// uma falha interna do mixer/contador.
    pub fn render_accumulate(
        &mut self,
        output_stereo: &mut [f64],
    ) -> Result<usize, SdatPlayerError> {
        self.render_internal(output_stereo, true)
    }

    fn render_internal(
        &mut self,
        output_stereo: &mut [f64],
        accumulate: bool,
    ) -> Result<usize, SdatPlayerError> {
        if !output_stereo.len().is_multiple_of(2) {
            return Err(SdatMixerError::OddStereoBufferLength.into());
        }
        let requested_frames = output_stereo.len() / 2;
        if requested_frames == 0 {
            return Ok(0);
        }
        let requested_u64 =
            u64::try_from(requested_frames).map_err(|_| SdatPlayerError::FrameCounterOverflow)?;
        self.current_frame
            .checked_add(requested_u64)
            .ok_or(SdatPlayerError::FrameCounterOverflow)?;

        let mut rendered_frames = 0_usize;
        while rendered_frames < requested_frames {
            self.process_due_events()?;

            let remaining = requested_frames - rendered_frames;
            let remaining_u64 =
                u64::try_from(remaining).map_err(|_| SdatPlayerError::FrameCounterOverflow)?;
            let block_end = self
                .current_frame
                .checked_add(remaining_u64)
                .ok_or(SdatPlayerError::FrameCounterOverflow)?;
            let mut next_boundary = block_end;

            if let Some(next) = self.scheduled.get(self.next_note) {
                next_boundary = next_boundary.min(next.start_frame);
            }
            if let Some(next) = self.track_releases.get(self.next_track_release) {
                next_boundary = next_boundary.min(next.frame);
            }
            for active in &self.active {
                if !active.key_off_sent {
                    next_boundary = next_boundary.min(active.off_frame);
                }
            }

            if next_boundary <= self.current_frame {
                return Err(SdatPlayerError::InvalidScheduledVoiceState);
            }

            let segment_frames = usize::try_from(next_boundary - self.current_frame)
                .map_err(|_| SdatPlayerError::FrameCounterOverflow)?;
            let start_sample = rendered_frames * 2;
            let end_sample = start_sample + segment_frames * 2;
            let segment = &mut output_stereo[start_sample..end_sample];
            if accumulate {
                self.mixer.render_accumulate(segment)?;
            } else {
                self.mixer.render(segment)?;
            }
            self.current_frame = next_boundary;
            self.cleanup_finished_channels();
            rendered_frames += segment_frames;
        }

        Ok(requested_frames)
    }

    /// Estado efetivo dos controles atualmente aplicados ao player.
    #[must_use]
    pub const fn control_state(&self) -> SdatPlayerControlState {
        self.controls
    }

    /// Aplica controles ao sequenciador, mixer e reservas globais existentes.
    ///
    /// Pausa congela o relógio; volume atualiza vozes já ativas; prioridade
    /// atualiza as reservas globais; mute Release/Stop atua imediatamente.
    pub fn apply_control_state(
        &mut self,
        runtime: &mut SdatAudioRuntime,
        controls: SdatPlayerControlState,
    ) {
        self.apply_control_state_with_priority(runtime, controls, Some(controls.priority));
    }

    fn apply_control_state_with_priority(
        &mut self,
        runtime: &mut SdatAudioRuntime,
        controls: SdatPlayerControlState,
        priority_override: Option<u8>,
    ) {
        let controls = SdatPlayerControlState {
            volume: controls.volume.min(127),
            ..controls
        };
        self.priority_override = priority_override;

        for active in &self.active {
            if let Some(channel) = active.global_channel {
                let player_priority = priority_override.unwrap_or(active.player_priority);
                let combined = player_priority.saturating_add(active.track_priority);
                runtime.update_priority(channel, combined);
            }
        }

        let mut index = 0;
        while index < self.active.len() {
            let active = self.active[index];
            let muted = controls.muted_tracks & (1_u32 << active.track) != 0;
            let stop_now = muted && controls.mute_mode == SdatPlayerMuteMode::Stop;
            let release_now =
                muted && controls.mute_mode == SdatPlayerMuteMode::Release && !active.key_off_sent;

            if stop_now {
                self.mixer.stop_voice(active.handle);
                if let Some(channel) = active.global_channel {
                    runtime.release_voice(channel);
                }
                self.release_channel(active);
                self.active.swap_remove(index);
                continue;
            }

            if release_now {
                if active.stop_on_off {
                    self.mixer.stop_voice(active.handle);
                    if let Some(channel) = active.global_channel {
                        runtime.release_voice(channel);
                    }
                    self.release_channel(active);
                    self.active.swap_remove(index);
                    continue;
                }
                self.mixer.note_off(active.handle);
                if let Some(channel) = active.global_channel {
                    runtime.mark_voice_releasing(channel);
                }
                self.active[index].key_off_sent = true;
            } else {
                let mute_gain = if muted && controls.mute_mode == SdatPlayerMuteMode::NoStop {
                    0.0
                } else {
                    f64::from(controls.volume) / 127.0
                };
                let parameters = active.base_parameters.scaled_gain(mute_gain);
                self.mixer.set_voice_parameters(active.handle, parameters);
            }

            index += 1;
        }

        self.controls = controls;
    }

    /// Processa eventos SSEQ usando o alocador global compartilhado.
    ///
    /// A callback recebe o owner e o handle da voz roubada; o coordenador deve
    /// interrompê-la no mixer do player anterior antes de renderizar o bloco.
    /// Processa key-offs e liberações globais antes dos note-ons do mesmo frame.
    pub fn process_due_keyoffs_managed(&mut self, runtime: &mut SdatAudioRuntime) {
        let mut active_index = 0;
        while active_index < self.active.len() {
            if !self.active[active_index].key_off_sent
                && self.active[active_index].off_frame <= self.current_frame
            {
                let active = self.active[active_index];
                if active.stop_on_off {
                    self.mixer.stop_voice(active.handle);
                } else {
                    self.mixer.note_off(active.handle);
                    if let Some(channel) = active.global_channel {
                        runtime.mark_voice_releasing(channel);
                    }
                }
                self.active[active_index].key_off_sent = true;
            }

            let active = self.active[active_index];
            if active.key_off_sent && !self.mixer.contains_voice(active.handle) {
                if let Some(channel) = active.global_channel {
                    runtime.release_voice(channel);
                }
                self.release_channel(active);
                self.active.swap_remove(active_index);
            } else {
                active_index += 1;
            }
        }
    }

    /// Processa note-ons devidos usando a arbitragem compartilhada.
    pub fn process_due_noteons_managed(
        &mut self,
        runtime: &mut SdatAudioRuntime,
        owner_id: u64,
        mut on_stolen: impl FnMut(u64, SdatVoiceHandle),
    ) -> Result<(), SdatPlayerError> {
        while self.next_note < self.scheduled.len() {
            let next = &self.scheduled[self.next_note];
            if next.start_frame > self.current_frame {
                break;
            }
            self.process_due_priority_changes_managed(
                runtime,
                Some((next.start_frame, next.source_event_index)),
            )?;
            let scheduled = &mut self.scheduled[self.next_note];

            let muted = self.controls.muted_tracks & (1_u32 << scheduled.track) != 0;
            if muted
                && matches!(
                    self.controls.mute_mode,
                    SdatPlayerMuteMode::Release | SdatPlayerMuteMode::Stop
                )
            {
                scheduled.source = None;
                scheduled.envelope = None;
                self.next_note += 1;
                continue;
            }

            if scheduled.tie
                && let Some(active_index) = self.active.iter().position(|active| {
                    active.track == scheduled.track
                        && active.off_frame == u64::MAX
                        && !active.key_off_sent
                })
            {
                let active = self.active[active_index];
                if !self.mixer.retune_pitch_64(
                    active.handle,
                    i32::from(scheduled.effective_key) * 64 + scheduled.bend_offset_64,
                )? {
                    return Err(SdatPlayerError::InvalidScheduledVoiceState);
                }
                self.active[active_index].effective_key = scheduled.effective_key;
                self.active[active_index].bend_offset_64 = scheduled.bend_offset_64;
                let gain_scale = if muted && self.controls.mute_mode == SdatPlayerMuteMode::NoStop {
                    0.0
                } else {
                    f64::from(self.controls.volume) / 127.0
                };
                self.mixer.set_voice_parameters(
                    active.handle,
                    scheduled.parameters.scaled_gain(gain_scale),
                );
                self.active[active_index].velocity = scheduled.velocity;
                self.active[active_index].base_parameters = scheduled.parameters;
                self.active[active_index].track_priority = scheduled.track_priority;
                if let Some(channel) = active.global_channel {
                    let player_priority = self.priority_override.unwrap_or(active.player_priority);
                    runtime.update_priority(
                        channel,
                        player_priority.saturating_add(scheduled.track_priority),
                    );
                    let envelope = self.mixer.voice_envelope_gain(active.handle).unwrap_or(1.0);
                    runtime.update_voice_channel_level(
                        channel,
                        channel_level_for_velocity(scheduled.velocity, envelope),
                    );
                }
                scheduled.source = None;
                scheduled.envelope = None;
                self.next_note += 1;
                continue;
            }

            let class = match scheduled
                .source
                .as_ref()
                .ok_or(SdatPlayerError::InvalidScheduledVoiceState)?
                .kind()
            {
                SdatAudioVoiceKind::Pcm => DsAudioChannelClass::Pcm,
                SdatAudioVoiceKind::PsgSquare => DsAudioChannelClass::Psg,
                SdatAudioVoiceKind::PsgNoise => DsAudioChannelClass::Noise,
            };
            let channel_level = channel_level_for_velocity(
                scheduled.velocity,
                scheduled
                    .envelope
                    .as_ref()
                    .map_or(1.0, PcmAdsrEnvelope::current_level),
            );
            let player_priority = self.priority_override.unwrap_or(scheduled.player_priority);
            let effective_priority = player_priority.saturating_add(scheduled.track_priority);
            let track = scheduled.track;
            let track_priority = scheduled.track_priority;
            let sequence_priority = scheduled.player_priority;
            let velocity = scheduled.velocity;
            let source = scheduled
                .source
                .take()
                .ok_or(SdatPlayerError::InvalidScheduledVoiceState)?;
            let gain_scale = if muted && self.controls.mute_mode == SdatPlayerMuteMode::NoStop {
                0.0
            } else {
                f64::from(self.controls.volume) / 127.0
            };
            let parameters = scheduled.parameters.scaled_gain(gain_scale);
            let handle = self.mixer.push_voice_with_envelope_and_handle(
                source,
                parameters,
                scheduled.envelope.take(),
            )?;
            let allocation = match runtime.reserve_voice_for_class(
                owner_id,
                effective_priority,
                class,
                channel_level,
                self.controls.allocatable_channels,
                handle,
            ) {
                Ok(allocation) => allocation,
                Err(error) => {
                    self.mixer.stop_voice(handle);
                    return Err(SdatPlayerError::Runtime(error));
                }
            };

            let channel = match allocation {
                SdatAudioRuntimeAllocation::Rejected => {
                    self.mixer.stop_voice(handle);
                    self.voice_overflows = self.voice_overflows.saturating_add(1);
                    self.next_note += 1;
                    continue;
                }
                SdatAudioRuntimeAllocation::Allocated { channel_handle } => channel_handle,
                SdatAudioRuntimeAllocation::Stolen {
                    channel_handle,
                    previous_owner_id,
                    previous_voice_handle,
                    ..
                } => {
                    if previous_owner_id == owner_id {
                        self.mixer.stop_voice(previous_voice_handle);
                        if let Some(previous_channel) = self
                            .channels
                            .iter()
                            .position(|candidate| *candidate == Some(previous_voice_handle))
                        {
                            self.channels[previous_channel] = None;
                        }
                        if let Some(previous_active) = self
                            .active
                            .iter()
                            .position(|active| active.handle == previous_voice_handle)
                        {
                            self.active.swap_remove(previous_active);
                        }
                    } else {
                        on_stolen(previous_owner_id, previous_voice_handle);
                    }
                    channel_handle
                }
            };

            let channel_index = usize::from(channel.channel());
            if let Some(previous) = self.channels[channel_index] {
                self.mixer.stop_voice(previous);
                self.channels[channel_index] = None;
                if let Some(previous_active) = self
                    .active
                    .iter()
                    .position(|active| active.handle == previous)
                {
                    self.active.swap_remove(previous_active);
                }
            }
            self.channels[channel_index] = Some(handle);
            self.active.push(ActiveVoice {
                handle,
                channel_index: channel.channel(),
                global_channel: Some(channel),
                track,
                player_priority: sequence_priority,
                track_priority,
                velocity,
                effective_key: scheduled.effective_key,
                bend_offset_64: scheduled.bend_offset_64,
                base_parameters: scheduled.parameters,
                off_frame: scheduled.off_frame,
                stop_on_off: scheduled.stop_on_off,
                key_off_sent: false,
            });
            self.next_note += 1;
        }
        self.process_due_priority_changes_managed(runtime, None)?;
        Ok(())
    }

    fn process_due_priority_changes_managed(
        &mut self,
        runtime: &mut SdatAudioRuntime,
        before_event: Option<(u64, usize)>,
    ) -> Result<(), SdatPlayerError> {
        while let Some(release) = self.track_releases.get(self.next_track_release).copied() {
            if release.frame > self.current_frame {
                break;
            }
            if let Some((event_frame, event_index)) = before_event
                && release.frame == event_frame
                && release.source_event_index >= event_index
            {
                break;
            }
            self.release_track_voices_managed(runtime, release.track, release.kind);
            self.next_track_release += 1;
        }

        while let Some(change) = self
            .priority_changes
            .get(self.next_priority_change)
            .copied()
        {
            if change.frame > self.current_frame {
                break;
            }
            if let Some((note_frame, note_event_index)) = before_event
                && change.frame == note_frame
                && change.source_event_index >= note_event_index
            {
                break;
            }

            for active in &mut self.active {
                if active.track == change.track {
                    active.track_priority = change.priority;
                    if let Some(channel) = active.global_channel {
                        let player_priority =
                            self.priority_override.unwrap_or(active.player_priority);
                        runtime.update_priority(
                            channel,
                            player_priority.saturating_add(change.priority),
                        );
                    }
                }
            }
            self.next_priority_change += 1;
        }

        while let Some(change) = self.pitch_changes.get(self.next_pitch_change).copied() {
            if change.frame > self.current_frame {
                break;
            }
            if let Some((note_frame, note_event_index)) = before_event
                && change.frame == note_frame
                && change.source_event_index >= note_event_index
            {
                break;
            }
            self.apply_track_pitch_change(change)?;
            self.next_pitch_change += 1;
        }
        Ok(())
    }

    /// Aplica o pitch bend vigente da trilha às vozes ainda presentes no mixer.
    ///
    /// O deslocamento é somado à tecla efetiva de cada voz; cursor, fase e
    /// envelope permanecem intactos. Vozes que já saíram do mixer são ignoradas.
    fn apply_track_pitch_change(
        &mut self,
        change: ScheduledTrackPitchChange,
    ) -> Result<(), SdatPlayerError> {
        for active in &mut self.active {
            if active.track != change.track {
                continue;
            }
            active.bend_offset_64 = change.bend_offset_64;
            let pitch_64 = i32::from(active.effective_key) * 64 + change.bend_offset_64;
            self.mixer.retune_pitch_64(active.handle, pitch_64)?;
        }
        Ok(())
    }

    fn release_track_voices_managed(
        &mut self,
        runtime: &mut SdatAudioRuntime,
        track: u8,
        kind: TrackReleaseKind,
    ) {
        let mut index = 0;
        while index < self.active.len() {
            let active = self.active[index];
            let selected = active.track == track
                && !active.key_off_sent
                && (kind == TrackReleaseKind::AllVoices || active.off_frame == u64::MAX);
            if !selected {
                index += 1;
                continue;
            }

            if active.stop_on_off {
                self.mixer.stop_voice(active.handle);
                if let Some(channel) = active.global_channel {
                    runtime.release_voice(channel);
                }
                self.release_channel(active);
                self.active.swap_remove(index);
            } else {
                self.mixer.note_off(active.handle);
                if let Some(channel) = active.global_channel {
                    runtime.mark_voice_releasing(channel);
                }
                self.active[index].key_off_sent = true;
                index += 1;
            }
        }
    }

    /// Processa todos os eventos de um player isolado do coordenador.
    pub fn process_due_events_managed(
        &mut self,
        runtime: &mut SdatAudioRuntime,
        owner_id: u64,
        on_stolen: impl FnMut(u64, SdatVoiceHandle),
    ) -> Result<(), SdatPlayerError> {
        self.process_due_keyoffs_managed(runtime);
        self.process_due_noteons_managed(runtime, owner_id, on_stolen)
    }

    /// Distância em frames até o próximo note-on ou key-off agendado.
    #[must_use]
    pub fn frames_until_next_event(&self) -> Option<u64> {
        let next_note = self
            .scheduled
            .get(self.next_note)
            .map(|voice| voice.start_frame);
        let next_off = self
            .active
            .iter()
            .filter(|voice| !voice.key_off_sent)
            .map(|voice| voice.off_frame)
            .min();
        let next_priority = self
            .priority_changes
            .get(self.next_priority_change)
            .map(|change| change.frame);
        let next_pitch = self
            .pitch_changes
            .get(self.next_pitch_change)
            .map(|change| change.frame);
        let next_track_release = self
            .track_releases
            .get(self.next_track_release)
            .map(|release| release.frame);
        [
            next_note,
            next_off,
            next_priority,
            next_pitch,
            next_track_release,
        ]
        .into_iter()
        .flatten()
        .min()
        .map(|frame| frame.saturating_sub(self.current_frame))
    }

    /// Renderiza um segmento já arbitrado pelo coordenador global.
    pub fn render_managed_segment(
        &mut self,
        output_stereo: &mut [f64],
        runtime: &mut SdatAudioRuntime,
    ) -> Result<usize, SdatPlayerError> {
        if !output_stereo.len().is_multiple_of(2) {
            return Err(SdatMixerError::OddStereoBufferLength.into());
        }
        let frames = output_stereo.len() / 2;
        let frame_count =
            u64::try_from(frames).map_err(|_| SdatPlayerError::FrameCounterOverflow)?;
        let next_frame = self
            .current_frame
            .checked_add(frame_count)
            .ok_or(SdatPlayerError::FrameCounterOverflow)?;
        self.mixer.render_accumulate(output_stereo)?;
        self.current_frame = next_frame;
        for active in &self.active {
            if let Some(channel) = active.global_channel {
                let envelope = self.mixer.voice_envelope_gain(active.handle).unwrap_or(1.0);
                runtime.update_voice_channel_level(
                    channel,
                    channel_level_for_velocity(active.velocity, envelope),
                );
            }
        }
        self.cleanup_finished_channels_managed(runtime);
        Ok(frames)
    }

    fn cleanup_finished_channels_managed(&mut self, runtime: &mut SdatAudioRuntime) {
        let mut active_index = 0;
        while active_index < self.active.len() {
            let active = self.active[active_index];
            if active.key_off_sent && !self.mixer.contains_voice(active.handle) {
                if let Some(channel) = active.global_channel {
                    runtime.release_voice(channel);
                }
                self.release_channel(active);
                self.active.swap_remove(active_index);
            } else {
                active_index += 1;
            }
        }
    }

    fn process_due_events(&mut self) -> Result<(), SdatPlayerError> {
        loop {
            let mut progressed = false;
            let mut active_index = 0;
            while active_index < self.active.len() {
                if !self.active[active_index].key_off_sent
                    && self.active[active_index].off_frame <= self.current_frame
                {
                    let active = &mut self.active[active_index];
                    if active.stop_on_off {
                        self.mixer.stop_voice(active.handle);
                    } else {
                        self.mixer.note_off(active.handle);
                    }
                    active.key_off_sent = true;
                    progressed = true;
                }

                let active = self.active[active_index];
                if active.key_off_sent && !self.mixer.contains_voice(active.handle) {
                    self.release_channel(active);
                    self.active.swap_remove(active_index);
                    progressed = true;
                } else {
                    active_index += 1;
                }
            }

            loop {
                let next_note = self
                    .scheduled
                    .get(self.next_note)
                    .filter(|scheduled| scheduled.start_frame <= self.current_frame)
                    .map(|scheduled| (scheduled.start_frame, scheduled.source_event_index));
                let next_release = self
                    .track_releases
                    .get(self.next_track_release)
                    .copied()
                    .filter(|release| release.frame <= self.current_frame);

                let release_is_next = match (next_release, next_note) {
                    (Some(release), Some(note)) => {
                        (release.frame, release.source_event_index) <= note
                    }
                    (Some(_), None) => true,
                    _ => false,
                };

                if release_is_next {
                    let release = next_release.expect("release candidate selected");
                    self.release_track_voices(release.track, release.kind);
                    self.next_track_release += 1;
                    progressed = true;
                    continue;
                }

                let next_pitch = self
                    .pitch_changes
                    .get(self.next_pitch_change)
                    .copied()
                    .filter(|change| change.frame <= self.current_frame);
                let pitch_is_next = match (next_pitch, next_note) {
                    (Some(change), Some(note)) => (change.frame, change.source_event_index) <= note,
                    (Some(_), None) => true,
                    _ => false,
                };
                if pitch_is_next {
                    let change = next_pitch.expect("pitch change candidate selected");
                    self.apply_track_pitch_change(change)?;
                    self.next_pitch_change += 1;
                    progressed = true;
                    continue;
                }

                let Some(scheduled) = self.scheduled.get_mut(self.next_note) else {
                    break;
                };
                if scheduled.start_frame > self.current_frame {
                    break;
                }

                if scheduled.tie
                    && let Some(active_index) = self.active.iter().position(|active| {
                        active.track == scheduled.track
                            && active.off_frame == u64::MAX
                            && !active.key_off_sent
                    })
                {
                    let active = self.active[active_index];
                    if !self.mixer.retune_pitch_64(
                        active.handle,
                        i32::from(scheduled.effective_key) * 64 + scheduled.bend_offset_64,
                    )? {
                        return Err(SdatPlayerError::InvalidScheduledVoiceState);
                    }
                    self.active[active_index].effective_key = scheduled.effective_key;
                    self.active[active_index].bend_offset_64 = scheduled.bend_offset_64;
                    let muted = self.controls.muted_tracks & (1_u32 << scheduled.track) != 0;
                    let gain_scale =
                        if muted && self.controls.mute_mode == SdatPlayerMuteMode::NoStop {
                            0.0
                        } else {
                            f64::from(self.controls.volume) / 127.0
                        };
                    self.mixer.set_voice_parameters(
                        active.handle,
                        scheduled.parameters.scaled_gain(gain_scale),
                    );
                    self.active[active_index].velocity = scheduled.velocity;
                    self.active[active_index].base_parameters = scheduled.parameters;
                    self.active[active_index].track_priority = scheduled.track_priority;
                    scheduled.source = None;
                    scheduled.envelope = None;
                    self.next_note += 1;
                    progressed = true;
                    continue;
                }

                let Some(channel_index) = self.channels.iter().position(Option::is_none) else {
                    scheduled.source = None;
                    scheduled.envelope = None;
                    self.voice_overflows = self.voice_overflows.saturating_add(1);
                    self.next_note += 1;
                    progressed = true;
                    continue;
                };

                let source = scheduled
                    .source
                    .take()
                    .ok_or(SdatPlayerError::InvalidScheduledVoiceState)?;
                let muted = self.controls.muted_tracks & (1_u32 << scheduled.track) != 0;
                let gain_scale = if muted && self.controls.mute_mode == SdatPlayerMuteMode::NoStop {
                    0.0
                } else {
                    f64::from(self.controls.volume) / 127.0
                };
                let parameters = scheduled.parameters.scaled_gain(gain_scale);
                let handle = self.mixer.push_voice_with_envelope_and_handle(
                    source,
                    parameters,
                    scheduled.envelope.take(),
                )?;
                self.channels[channel_index] = Some(handle);
                self.active.push(ActiveVoice {
                    handle,
                    channel_index: channel_index as u8,
                    global_channel: None,
                    track: scheduled.track,
                    player_priority: scheduled.player_priority,
                    track_priority: scheduled.track_priority,
                    velocity: scheduled.velocity,
                    effective_key: scheduled.effective_key,
                    bend_offset_64: scheduled.bend_offset_64,
                    base_parameters: scheduled.parameters,
                    off_frame: scheduled.off_frame,
                    stop_on_off: scheduled.stop_on_off,
                    key_off_sent: false,
                });
                self.next_note += 1;
                progressed = true;
            }
            if !progressed {
                break;
            }
        }
        Ok(())
    }

    fn release_track_voices(&mut self, track: u8, kind: TrackReleaseKind) {
        let mut index = 0;
        while index < self.active.len() {
            let active = self.active[index];
            let selected = active.track == track
                && !active.key_off_sent
                && (kind == TrackReleaseKind::AllVoices || active.off_frame == u64::MAX);
            if !selected {
                index += 1;
                continue;
            }

            if active.stop_on_off {
                self.mixer.stop_voice(active.handle);
                self.release_channel(active);
                self.active.swap_remove(index);
            } else {
                self.mixer.note_off(active.handle);
                self.active[index].key_off_sent = true;
                index += 1;
            }
        }
    }

    fn release_channel(&mut self, active: ActiveVoice) {
        let index = usize::from(active.channel_index);
        if self.channels.get(index).copied().flatten() == Some(active.handle) {
            self.channels[index] = None;
        }
    }

    fn cleanup_finished_channels(&mut self) {
        let mut active_index = 0;
        while active_index < self.active.len() {
            let active = self.active[active_index];
            if active.key_off_sent && !self.mixer.contains_voice(active.handle) {
                self.release_channel(active);
                self.active.swap_remove(active_index);
            } else {
                active_index += 1;
            }
        }
    }
}

/// Máximo de frames descartados por iteração da operação skip.
const AUDIO_SKIP_CHUNK_FRAMES: usize = 256;

/// Capacidade fixa de instâncias de sequência gerenciadas pelo runtime.
pub const SDAT_ENGINE_SEQUENCE_CAPACITY: usize = 32;

#[derive(Debug)]
struct ManagedSdatSequence<'a> {
    owner_id: u64,
    sequence_id: u16,
    player_no: u8,
    player: SdatSequencePlayer<'a>,
    _track_handles: [Option<crate::SdatTrackHandle>; 16],
}

/// Erros do coordenador compartilhado de áudio SDAT.
#[derive(Debug)]
pub enum SdatAudioEngineError {
    /// Número de player fora do intervalo 0–15.
    InvalidPlayerNumber(u8),
    /// Capacidade fixa de sequências esgotada.
    SequenceCapacityExhausted,
    /// Identificadores monotônicos de sequência esgotados.
    OwnerIdExhausted,
    /// Sequências do mesmo engine precisam compartilhar a taxa de saída.
    SampleRateMismatch {
        /// Taxa esperada pelo engine.
        expected: u32,
        /// Taxa informada pelo player.
        actual: u32,
    },
    /// Falha ao reservar trilhas SSEQ compartilhadas.
    Runtime(SdatAudioRuntimeError),
    /// Falha ao processar uma sequência.
    Player(SdatPlayerError),
}

impl Display for SdatAudioEngineError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPlayerNumber(player) => {
                write!(formatter, "número de player SDAT inválido: {player}")
            }
            Self::SequenceCapacityExhausted => {
                formatter.write_str("capacidade de sequências SDAT esgotada")
            }
            Self::OwnerIdExhausted => {
                formatter.write_str("identificadores de instância SDAT esgotados")
            }
            Self::SampleRateMismatch { expected, actual } => write!(
                formatter,
                "engine SDAT usa {expected} Hz, mas a sequência usa {actual} Hz"
            ),
            Self::Runtime(error) => write!(formatter, "runtime SDAT: {error}"),
            Self::Player(error) => write!(formatter, "player SDAT: {error}"),
        }
    }
}

impl Error for SdatAudioEngineError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Runtime(error) => Some(error),
            Self::Player(error) => Some(error),
            _ => None,
        }
    }
}

impl From<SdatAudioRuntimeError> for SdatAudioEngineError {
    fn from(error: SdatAudioRuntimeError) -> Self {
        Self::Runtime(error)
    }
}

impl From<SdatPlayerError> for SdatAudioEngineError {
    fn from(error: SdatPlayerError) -> Self {
        Self::Player(error)
    }
}

/// Engine de áudio que coordena sequências sobre os mesmos 16 canais físicos.
///
/// Cada sequência recebe um owner monotônico exclusivo. O engine reserva as
/// trilhas SSEQ no momento do registro, arbitra note-ons antes da renderização
/// de cada segmento temporal e interrompe a voz anterior no mixer proprietário
/// quando um canal é roubado. Toda a capacidade de sequências é reservada na
/// construção; o ciclo de render não cria nem remove alocações dinâmicas.
#[derive(Debug)]
pub struct SdatAudioEngine<'a> {
    runtime: SdatAudioRuntime,
    sequences: Vec<Option<ManagedSdatSequence<'a>>>,
    controls: [SdatPlayerControlState; 16],
    priority_overrides: [Option<u8>; 16],
    next_owner_id: u64,
    output_sample_rate: Option<u32>,
}

impl Default for SdatAudioEngine<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> SdatAudioEngine<'a> {
    /// Cria um engine com 32 slots de sequência e um único alocador de 16 canais.
    #[must_use]
    pub fn new() -> Self {
        let mut sequences = Vec::with_capacity(SDAT_ENGINE_SEQUENCE_CAPACITY);
        sequences.resize_with(SDAT_ENGINE_SEQUENCE_CAPACITY, || None);
        Self {
            runtime: SdatAudioRuntime::new(),
            sequences,
            controls: [SdatPlayerControlState::default(); 16],
            priority_overrides: [None; 16],
            next_owner_id: 1,
            output_sample_rate: None,
        }
    }

    /// Registra uma sequência preparada e reserva automaticamente suas trilhas.
    ///
    /// O identificador retornado é exclusivo desta instância, mesmo quando
    /// sequence_id e player_no forem reutilizados por outra sequência.
    pub fn add_sequence(
        &mut self,
        sequence_id: u16,
        player_no: u8,
        mut player: SdatSequencePlayer<'a>,
    ) -> Result<u64, SdatAudioEngineError> {
        if player_no >= 16 {
            return Err(SdatAudioEngineError::InvalidPlayerNumber(player_no));
        }
        if let Some(expected) = self.output_sample_rate
            && expected != player.output_sample_rate()
        {
            return Err(SdatAudioEngineError::SampleRateMismatch {
                expected,
                actual: player.output_sample_rate(),
            });
        }
        let slot = self
            .sequences
            .iter()
            .position(Option::is_none)
            .ok_or(SdatAudioEngineError::SequenceCapacityExhausted)?;
        let owner_id = self.next_owner_id;
        let next_owner_id = owner_id
            .checked_add(1)
            .ok_or(SdatAudioEngineError::OwnerIdExhausted)?;
        let track_handles = self
            .runtime
            .reserve_track_mask(owner_id, player.sseq_track_mask())?;
        player.apply_control_state_with_priority(
            &mut self.runtime,
            self.controls[usize::from(player_no)],
            self.priority_overrides[usize::from(player_no)],
        );
        self.sequences[slot] = Some(ManagedSdatSequence {
            owner_id,
            sequence_id,
            player_no,
            player,
            _track_handles: track_handles,
        });
        self.next_owner_id = next_owner_id;
        self.output_sample_rate = self.output_sample_rate.or_else(|| {
            self.sequences[slot]
                .as_ref()
                .map(|entry| entry.player.output_sample_rate())
        });
        Ok(owner_id)
    }

    /// Atualiza controles e aplica imediatamente seus efeitos às vozes ativas.
    pub fn set_player_controls(
        &mut self,
        player_no: u8,
        controls: SdatPlayerControlState,
    ) -> Result<(), SdatAudioEngineError> {
        if player_no >= 16 {
            return Err(SdatAudioEngineError::InvalidPlayerNumber(player_no));
        }
        let controls = SdatPlayerControlState {
            volume: controls.volume.min(127),
            ..controls
        };
        self.controls[usize::from(player_no)] = controls;
        self.priority_overrides[usize::from(player_no)] = Some(controls.priority);
        let runtime = &mut self.runtime;
        for sequence in self.sequences.iter_mut().flatten() {
            if sequence.player_no == player_no {
                sequence.player.apply_control_state_with_priority(
                    runtime,
                    controls,
                    Some(controls.priority),
                );
            }
        }
        Ok(())
    }

    /// Consulta controles atuais do player.
    #[must_use]
    pub fn player_controls(&self, player_no: u8) -> Option<SdatPlayerControlState> {
        self.controls.get(usize::from(player_no)).copied()
    }

    /// Bloqueia canais globalmente e interrompe as vozes que os ocupavam.
    /// Retorna quantas vozes foram removidas dos mixers.
    pub fn lock_channels(&mut self, channels: u16) -> usize {
        let (removed, count) = self.runtime.lock_channels(channels);
        self.evict_runtime_voices(&removed);
        count
    }

    /// Remove o bloqueio global dos canais selecionados.
    pub fn unlock_channels(&mut self, channels: u16) {
        self.runtime.unlock_channels(channels);
    }

    /// Interrompe somente os canais selecionados que não estejam bloqueados.
    pub fn stop_unlocked_channels(&mut self, channels: u16) -> usize {
        let (removed, count) = self.runtime.stop_unlocked_channels(channels);
        self.evict_runtime_voices(&removed);
        count
    }

    /// Máscara global de canais bloqueados.
    #[must_use]
    pub fn locked_channels(&self) -> u16 {
        self.runtime.locked_channels()
    }

    fn evict_runtime_voices(
        &mut self,
        removed: &[Option<crate::SdatRuntimeVoiceReference>; crate::DS_AUDIO_CHANNEL_COUNT],
    ) {
        for reference in removed.iter().flatten() {
            if let Some(sequence) = self
                .sequences
                .iter_mut()
                .flatten()
                .find(|sequence| sequence.owner_id == reference.owner_id)
            {
                sequence
                    .player
                    .evict_voice_immediately(reference.voice_handle);
            }
        }
    }

    /// Avança uma sequência por ticks musicais sem enviar seu áudio à saída.
    ///
    /// O clock respeita todos os comandos de tempo SSEQ e continua processando
    /// key-offs, note-ons, envelopes e arbitragem global. Outros players não
    /// avançam durante esta operação.
    pub fn skip_sequence_ticks(
        &mut self,
        owner_id: u64,
        ticks: u64,
    ) -> Result<u64, SdatAudioEngineError> {
        let Some(index) = self.sequences.iter().position(|entry| {
            entry
                .as_ref()
                .is_some_and(|sequence| sequence.owner_id == owner_id)
        }) else {
            return Ok(0);
        };
        let Some(mut current) = self.sequences[index].take() else {
            return Ok(0);
        };
        if current.player.controls.paused || ticks == 0 {
            self.sequences[index] = Some(current);
            return Ok(0);
        }

        let result = (|| {
            let start_tick = current
                .player
                .frame_timeline
                .tick_at_or_before_frame(current.player.current_frame)?;
            let target_tick = start_tick
                .checked_add(ticks)
                .ok_or(SdatPlayerError::FrameCounterOverflow)?;
            let target_frame = current.player.frame_timeline.frame_at_tick(target_tick)?;
            let owner = current.owner_id;
            let mut scratch = [0.0_f64; AUDIO_SKIP_CHUNK_FRAMES * 2];

            while current.player.current_frame < target_frame {
                current
                    .player
                    .process_due_keyoffs_managed(&mut self.runtime);
                let runtime = &mut self.runtime;
                let sequences = &mut self.sequences;
                current.player.process_due_noteons_managed(
                    runtime,
                    owner,
                    |stolen_owner, voice| {
                        if let Some(previous) = sequences
                            .iter_mut()
                            .flatten()
                            .find(|sequence| sequence.owner_id == stolen_owner)
                        {
                            previous.player.evict_voice_immediately(voice);
                        }
                    },
                )?;

                let remaining = target_frame - current.player.current_frame;
                let next_event = current.player.frames_until_next_event();
                let step = next_event
                    .map(|delta| usize::try_from(delta).unwrap_or(usize::MAX))
                    .unwrap_or(usize::MAX)
                    .min(usize::try_from(remaining).unwrap_or(usize::MAX))
                    .min(AUDIO_SKIP_CHUNK_FRAMES);
                if step == 0 {
                    return Err(SdatPlayerError::InvalidScheduledVoiceState);
                }
                let samples = step * 2;
                scratch[..samples].fill(0.0);
                current
                    .player
                    .render_managed_segment(&mut scratch[..samples], &mut self.runtime)?;
            }

            current
                .player
                .process_due_keyoffs_managed(&mut self.runtime);
            let runtime = &mut self.runtime;
            let sequences = &mut self.sequences;
            current
                .player
                .process_due_noteons_managed(runtime, owner, |stolen_owner, voice| {
                    if let Some(previous) = sequences
                        .iter_mut()
                        .flatten()
                        .find(|sequence| sequence.owner_id == stolen_owner)
                    {
                        previous.player.evict_voice_immediately(voice);
                    }
                })?;
            Ok(target_tick.saturating_sub(start_tick))
        })();

        self.sequences[index] = Some(current);
        match result {
            Ok(skipped) => {
                if self.sequences[index]
                    .as_ref()
                    .is_some_and(|sequence| sequence.player.is_finished())
                {
                    self.stop_slot(index);
                }
                Ok(skipped)
            }
            Err(error) => Err(SdatAudioEngineError::Player(error)),
        }
    }

    /// Avança todas as sequências registradas em um player Nitro/NNS.
    pub fn skip_player_ticks(
        &mut self,
        player_no: u8,
        ticks: u64,
    ) -> Result<usize, SdatAudioEngineError> {
        if player_no >= 16 {
            return Err(SdatAudioEngineError::InvalidPlayerNumber(player_no));
        }
        let owners: Vec<u64> = self
            .sequences
            .iter()
            .flatten()
            .filter(|sequence| sequence.player_no == player_no)
            .map(|sequence| sequence.owner_id)
            .collect();
        let mut skipped = 0;
        for owner in owners {
            if self.skip_sequence_ticks(owner, ticks)? > 0 {
                skipped += 1;
            }
        }
        Ok(skipped)
    }

    /// Quantidade de sequências atualmente registradas.
    #[must_use]
    pub fn active_sequence_count(&self) -> usize {
        self.sequences
            .iter()
            .filter(|entry| entry.is_some())
            .count()
    }

    /// Máscara das trilhas SSEQ iniciadas por uma instância ainda ativa.
    ///
    /// Cada bit representa o índice de trilha original (0–15), conforme a
    /// linha do tempo registrada no mixer. Owners encerrados ou desconhecidos
    /// não expõem uma máscara residual.
    #[must_use]
    pub fn sequence_track_mask(&self, owner_id: u64) -> Option<u16> {
        self.sequences
            .iter()
            .flatten()
            .find(|sequence| sequence.owner_id == owner_id)
            .map(|sequence| sequence.player.sseq_track_mask())
    }

    /// Quantidade de canais físicos atualmente ocupados.
    #[must_use]
    pub fn occupied_channel_count(&self) -> usize {
        self.runtime.occupied_count()
    }

    /// Quantidade de trilhas SSEQ atualmente reservadas.
    #[must_use]
    pub fn occupied_track_count(&self) -> usize {
        self.runtime.occupied_track_count()
    }

    /// Máscara das trilhas SSEQ atualmente reservadas.
    #[must_use]
    pub fn occupied_track_mask(&self) -> u32 {
        self.runtime.occupied_track_mask()
    }

    /// Encerra uma instância, interrompe suas vozes e libera suas trilhas.
    pub fn stop_sequence(&mut self, owner_id: u64) -> bool {
        let Some(index) = self.sequences.iter().position(|entry| {
            entry
                .as_ref()
                .is_some_and(|sequence| sequence.owner_id == owner_id)
        }) else {
            return false;
        };
        self.stop_slot(index);
        true
    }

    /// Encerra todas as instâncias com o mesmo índice INFO SEQ.
    pub fn stop_sequence_by_id(&mut self, sequence_id: u16) -> usize {
        let mut stopped = 0;
        for index in (0..self.sequences.len()).rev() {
            if self.sequences[index]
                .as_ref()
                .is_some_and(|sequence| sequence.sequence_id == sequence_id)
            {
                self.stop_slot(index);
                stopped += 1;
            }
        }
        stopped
    }

    /// Encerra todas as instâncias associadas ao player indicado.
    pub fn stop_sequences_by_player(&mut self, player_no: u8) -> usize {
        if player_no >= 16 {
            return 0;
        }
        let mut stopped = 0;
        for index in (0..self.sequences.len()).rev() {
            if self.sequences[index]
                .as_ref()
                .is_some_and(|sequence| sequence.player_no == player_no)
            {
                self.stop_slot(index);
                stopped += 1;
            }
        }
        stopped
    }

    /// Renderiza todas as sequências no mesmo buffer estéreo.
    ///
    /// O coordenador divide o bloco nos próximos eventos de qualquer sequência.
    /// Assim, o roubo de canal acontece no frame correto e a voz anterior é
    /// removida antes que o segmento seguinte seja mixado.
    pub fn render(&mut self, output_stereo: &mut [f64]) -> Result<usize, SdatAudioEngineError> {
        if !output_stereo.len().is_multiple_of(2) {
            return Err(SdatAudioEngineError::Player(
                SdatMixerError::OddStereoBufferLength.into(),
            ));
        }
        output_stereo.fill(0.0);
        let total_frames = output_stereo.len() / 2;
        let mut rendered = 0_usize;

        while rendered < total_frames {
            // Libera todas as notas vencidas antes de arbitrar qualquer note-on
            // no mesmo frame, para que canais em release sejam candidatos primeiro.
            for index in 0..self.sequences.len() {
                let should_process = self.sequences[index]
                    .as_ref()
                    .is_some_and(|sequence| !sequence.player.controls.paused);
                if should_process {
                    self.process_slot_keyoffs(index);
                }
            }
            for index in 0..self.sequences.len() {
                let should_process = self.sequences[index]
                    .as_ref()
                    .is_some_and(|sequence| !sequence.player.controls.paused);
                if should_process {
                    self.process_slot_noteons(index)?;
                }
            }

            for index in (0..self.sequences.len()).rev() {
                if self.sequences[index]
                    .as_ref()
                    .is_some_and(|sequence| sequence.player.is_finished())
                {
                    self.stop_slot(index);
                }
            }

            let remaining = total_frames - rendered;
            let mut segment_frames = remaining;
            for sequence in self.sequences.iter().flatten() {
                if !sequence.player.controls.paused
                    && let Some(delta) = sequence.player.frames_until_next_event()
                {
                    if delta == 0 {
                        return Err(SdatAudioEngineError::Player(
                            SdatPlayerError::InvalidScheduledVoiceState,
                        ));
                    }
                    segment_frames =
                        segment_frames.min(usize::try_from(delta).unwrap_or(usize::MAX));
                }
            }
            if segment_frames == 0 {
                return Err(SdatAudioEngineError::Player(
                    SdatPlayerError::InvalidScheduledVoiceState,
                ));
            }

            let start = rendered * 2;
            let end = start + segment_frames * 2;
            let runtime = &mut self.runtime;
            for sequence in self.sequences.iter_mut().flatten() {
                if !sequence.player.controls.paused {
                    sequence
                        .player
                        .render_managed_segment(&mut output_stereo[start..end], runtime)?;
                }
            }
            rendered += segment_frames;

            for index in (0..self.sequences.len()).rev() {
                if self.sequences[index]
                    .as_ref()
                    .is_some_and(|sequence| sequence.player.is_finished())
                {
                    self.stop_slot(index);
                }
            }
        }

        for sample in output_stereo {
            *sample = sample.clamp(-32_768.0, 32_767.0);
        }
        Ok(total_frames)
    }

    fn process_slot_keyoffs(&mut self, index: usize) {
        let Some(mut current) = self.sequences[index].take() else {
            return;
        };
        current
            .player
            .process_due_keyoffs_managed(&mut self.runtime);
        self.sequences[index] = Some(current);
    }

    fn process_slot_noteons(&mut self, index: usize) -> Result<(), SdatAudioEngineError> {
        let Some(mut current) = self.sequences[index].take() else {
            return Ok(());
        };
        let owner_id = current.owner_id;
        let runtime = &mut self.runtime;
        let sequences = &mut self.sequences;
        let result =
            current
                .player
                .process_due_noteons_managed(runtime, owner_id, |stolen_owner, voice| {
                    if let Some(previous) = sequences
                        .iter_mut()
                        .flatten()
                        .find(|sequence| sequence.owner_id == stolen_owner)
                    {
                        previous.player.evict_voice_immediately(voice);
                    }
                });
        self.sequences[index] = Some(current);
        result.map_err(SdatAudioEngineError::Player)
    }

    fn stop_slot(&mut self, index: usize) {
        let Some(mut sequence) = self.sequences[index].take() else {
            return;
        };
        let (voices, count, _) = self.runtime.release_sequence_owner(sequence.owner_id);
        for handle in voices.iter().take(count).flatten().copied() {
            sequence.player.evict_voice_immediately(handle);
        }
    }
}

/// Erros ao renderizar vários players SDAT em um único buffer estéreo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdatPlayerGroupError {
    /// O buffer de saída precisa conter pares de amostras estéreo.
    OddStereoBufferLength,
    /// Os players precisam usar a mesma taxa de amostragem.
    SampleRateMismatch {
        /// Taxa de amostragem esperada pelo primeiro player.
        expected: u32,
        /// Taxa encontrada em outro player.
        actual: u32,
    },
    /// Um player falhou ao renderizar seu segmento.
    Player {
        /// Índice do player no slice recebido.
        player_index: usize,
        /// Erro original do player.
        source: SdatPlayerError,
    },
}

impl Display for SdatPlayerGroupError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::OddStereoBufferLength => {
                formatter.write_str("buffer do grupo de players possui comprimento estéreo ímpar")
            }
            Self::SampleRateMismatch { expected, actual } => write!(
                formatter,
                "players do grupo usam taxas incompatíveis: esperado {expected} Hz, recebido {actual} Hz"
            ),
            Self::Player {
                player_index,
                source,
            } => {
                write!(
                    formatter,
                    "player #{player_index} falhou ao renderizar: {source}"
                )
            }
        }
    }
}

impl Error for SdatPlayerGroupError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Player { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Renderiza vários players em um buffer estéreo compartilhado.
///
/// Todos os players precisam usar a mesma taxa de amostragem. O buffer é
/// limpo uma única vez, cada player soma suas vozes sem clipping intermediário
/// e a saturação PCM16 acontece somente depois da soma de todos os players.
/// Não aloca memória nesta função.
///
/// Esta função agrega mixers, mas ainda não arbitra os canais físicos globais:
/// cada player continua mantendo seus próprios slots locais. O alocador global
/// deve ser integrado separadamente antes de tratar o grupo como driver DS.
///
/// # Errors
///
/// Retorna erro para buffers ímpares, taxas incompatíveis ou falhas de player.
pub fn render_sdat_players(
    players: &mut [&mut SdatSequencePlayer<'_>],
    output_stereo: &mut [f64],
) -> Result<usize, SdatPlayerGroupError> {
    if !output_stereo.len().is_multiple_of(2) {
        return Err(SdatPlayerGroupError::OddStereoBufferLength);
    }

    if let Some(first) = players.first() {
        let expected = first.output_sample_rate();
        for player in players.iter().skip(1) {
            let actual = player.output_sample_rate();
            if actual != expected {
                return Err(SdatPlayerGroupError::SampleRateMismatch { expected, actual });
            }
        }
    }

    output_stereo.fill(0.0);
    let frames = output_stereo.len() / 2;
    for (player_index, player) in players.iter_mut().enumerate() {
        player
            .render_accumulate(output_stereo)
            .map_err(|source| SdatPlayerGroupError::Player {
                player_index,
                source,
            })?;
    }

    for sample in output_stereo {
        *sample = sample.clamp(-32_768.0, 32_767.0);
    }
    Ok(frames)
}

fn channel_level_for_velocity(velocity: u8, envelope_gain: f64) -> i32 {
    fn decibel_square(value: f64) -> i32 {
        if value <= 0.0 || !value.is_finite() {
            -722
        } else {
            (400.0 * value.log10()).round().clamp(-722.0, 0.0) as i32
        }
    }
    let velocity_level = decibel_square(f64::from(velocity) / 127.0);
    let envelope_level = decibel_square(envelope_gain);
    velocity_level.saturating_add(envelope_level)
}

fn minimum_psg_gate_frames(output_sample_rate: u32) -> u64 {
    let sample_rate = u64::from(output_sample_rate);
    let whole = sample_rate / 20;
    let remainder = sample_rate % 20;
    if remainder < 10 {
        whole
    } else if remainder > 10 || !whole.is_multiple_of(2) {
        whole.saturating_add(1)
    } else {
        whole
    }
}

fn validate_7_bit(
    parameter: &'static str,
    value: i16,
    note_index: usize,
) -> Result<u8, SdatPlayerError> {
    u8::try_from(value)
        .ok()
        .filter(|value| *value <= 127)
        .ok_or(SdatPlayerError::InvalidNoteParameter {
            note_index,
            parameter,
            value,
        })
}

#[cfg(test)]
mod shared_engine_tests {
    use super::*;

    fn empty_player() -> SdatSequencePlayer<'static> {
        let bytes = make_empty_sseq();
        let sequence = crate::SseqFile::parse(&bytes).expect("SSEQ sintético");
        let timeline =
            crate::SseqTimeline::run(sequence, crate::SseqRunLimits::default()).expect("timeline");
        let frames = crate::SseqFrameTimeline::new(&timeline, 32_768).expect("frames");
        SdatSequencePlayer::new(&timeline, &frames, Vec::new(), 32_768).expect("player vazio")
    }

    fn make_empty_sseq() -> Vec<u8> {
        let mut bytes = vec![0_u8; 0x1D];
        bytes[0..4].copy_from_slice(b"SSEQ");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        bytes[6..8].copy_from_slice(&0x0100_u16.to_le_bytes());
        bytes[8..12].copy_from_slice(&29_u32.to_le_bytes());
        bytes[0x0C..0x0E].copy_from_slice(&0x10_u16.to_le_bytes());
        bytes[0x0E..0x10].copy_from_slice(&1_u16.to_le_bytes());
        bytes[0x10..0x14].copy_from_slice(b"DATA");
        bytes[0x14..0x18].copy_from_slice(&13_u32.to_le_bytes());
        bytes[0x18..0x1C].copy_from_slice(&0x1C_u32.to_le_bytes());
        bytes[0x1C] = 0xFF;
        bytes
    }

    #[test]
    fn engine_assigns_unique_owner_ids_and_stops_only_the_requested_instance() {
        let mut engine = SdatAudioEngine::new();
        let first = engine.add_sequence(12, 3, empty_player()).unwrap();
        let second = engine.add_sequence(12, 3, empty_player()).unwrap();

        assert_ne!(first, second);
        assert_eq!(engine.active_sequence_count(), 2);
        assert!(engine.stop_sequence(first));
        assert!(!engine.stop_sequence(first));
        assert_eq!(engine.active_sequence_count(), 1);
        assert_eq!(engine.stop_sequence_by_id(12), 1);
        assert_eq!(engine.active_sequence_count(), 0);
    }

    #[test]
    fn engine_reports_track_mask_for_each_active_sequence_owner() {
        let mut engine = SdatAudioEngine::new();
        let first = engine
            .add_sequence(21, 0, player_with_scheduled_psg_notes(3))
            .unwrap();
        let second = engine
            .add_sequence(22, 1, player_with_scheduled_psg_notes(5))
            .unwrap();

        assert_eq!(
            engine.sequence_track_mask(first),
            Some(0b0000_0000_0000_0111)
        );
        assert_eq!(
            engine.sequence_track_mask(second),
            Some(0b0000_0000_0001_1111)
        );

        assert!(engine.stop_sequence(first));
        assert_eq!(engine.sequence_track_mask(first), None);
        assert_eq!(
            engine.sequence_track_mask(second),
            Some(0b0000_0000_0001_1111)
        );
    }

    fn player_with_scheduled_psg_notes(track_count: u8) -> SdatSequencePlayer<'static> {
        let mut player = empty_player();
        player.duration_frames = 101;
        let parameters = SdatMixParameters::new(1.0, 64).unwrap();
        for track in 0..track_count {
            let source = SdatAudioVoice::Square(
                crate::PsgSquareVoice::for_midi_note(32_768, 60 + i16::from(track), 0).unwrap(),
            );
            player.scheduled.push(ScheduledVoice {
                track,
                source_event_index: usize::from(track),
                player_priority: 64,
                track_priority: 64,
                velocity: 127,
                tie: false,
                effective_key: 60 + track,
                bend_offset_64: 0,
                start_frame: 0,
                off_frame: 100,
                source: Some(source),
                parameters,
                envelope: None,
                stop_on_off: true,
            });
        }
        player.track_mask = if track_count == 16 {
            u16::MAX
        } else {
            (1_u16 << track_count) - 1
        };
        player
    }

    #[test]
    fn tie_note_reuses_the_active_voice_and_tie_change_releases_it() {
        let mut player = empty_player();
        let initial = SdatMixParameters::new(1.0, 64).unwrap();
        let retuned = SdatMixParameters::new(0.5, 64).unwrap();
        player.scheduled = vec![
            ScheduledVoice {
                track: 0,
                source_event_index: 0,
                player_priority: 64,
                track_priority: 64,
                velocity: 100,
                tie: true,
                effective_key: 60,
                bend_offset_64: 0,
                start_frame: 0,
                off_frame: u64::MAX,
                source: Some(SdatAudioVoice::Square(
                    crate::PsgSquareVoice::for_midi_note(32_768, 60, 3).unwrap(),
                )),
                parameters: initial,
                envelope: None,
                stop_on_off: true,
            },
            ScheduledVoice {
                track: 0,
                source_event_index: 1,
                player_priority: 64,
                track_priority: 64,
                velocity: 80,
                tie: true,
                effective_key: 72,
                bend_offset_64: 0,
                start_frame: 0,
                off_frame: u64::MAX,
                source: Some(SdatAudioVoice::Square(
                    crate::PsgSquareVoice::for_midi_note(32_768, 72, 3).unwrap(),
                )),
                parameters: retuned,
                envelope: None,
                stop_on_off: true,
            },
        ];

        player
            .process_due_events()
            .expect("iniciar primeira nota Tie");
        let handle = player.channels[0].expect("primeira voz alocada");
        assert_eq!(player.active.len(), 1);
        assert_eq!(player.mixer.voice_count(), 1);
        assert_eq!(player.active[0].off_frame, u64::MAX);

        player
            .process_due_events()
            .expect("retunar voz pela segunda nota Tie");
        assert_eq!(player.channels[0], Some(handle));
        assert_eq!(player.active.len(), 1);
        assert_eq!(player.mixer.voice_count(), 1);
        assert_eq!(player.active[0].handle, handle);
        assert_eq!(player.active[0].velocity, 80);
        assert_eq!(player.mixer.voice_parameters(handle).unwrap().gain(), 0.5);

        player.track_releases.push(ScheduledTrackRelease {
            frame: 0,
            source_event_index: 2,
            track: 0,
            kind: TrackReleaseKind::AllVoices,
        });
        player
            .process_due_events()
            .expect("Tie off libera a voz da trilha");
        assert_eq!(player.channels[0], None);
        assert!(player.active.is_empty());
        assert_eq!(player.mixer.voice_count(), 0);
    }

    #[test]
    fn zero_duration_continuous_voice_is_held_until_track_end() {
        let mut player = empty_player();
        let parameters = SdatMixParameters::new(1.0, 64).unwrap();
        player.scheduled.push(ScheduledVoice {
            track: 3,
            source_event_index: 0,
            player_priority: 64,
            track_priority: 64,
            velocity: 127,
            tie: false,
            effective_key: 69,
            bend_offset_64: 0,
            start_frame: 0,
            off_frame: u64::MAX,
            source: Some(SdatAudioVoice::Square(
                crate::PsgSquareVoice::for_midi_note(32_768, 69, 3).unwrap(),
            )),
            parameters,
            envelope: None,
            stop_on_off: true,
        });

        player
            .process_due_events()
            .expect("iniciar nota contínua de duração zero");
        let handle = player.channels[0].expect("canal reservado");
        assert_eq!(player.active.len(), 1);
        assert_eq!(player.active[0].off_frame, u64::MAX);
        assert!(player.mixer.contains_voice(handle));

        player.track_releases.push(ScheduledTrackRelease {
            frame: 0,
            source_event_index: 1,
            track: 3,
            kind: TrackReleaseKind::TiedVoices,
        });
        player
            .process_due_events()
            .expect("fim de trilha encerra a fonte contínua");
        assert_eq!(player.channels[0], None);
        assert!(player.active.is_empty());
        assert!(!player.mixer.contains_voice(handle));
    }

    #[test]
    fn engine_reserves_tracks_arbitrates_global_channels_and_evicts_previous_mixer() {
        let mut engine = SdatAudioEngine::new();
        engine
            .set_player_controls(
                0,
                SdatPlayerControlState {
                    priority: 1,
                    ..SdatPlayerControlState::default()
                },
            )
            .unwrap();
        engine
            .set_player_controls(
                1,
                SdatPlayerControlState {
                    priority: 2,
                    ..SdatPlayerControlState::default()
                },
            )
            .unwrap();

        let first_owner = engine
            .add_sequence(4, 0, player_with_scheduled_psg_notes(10))
            .unwrap();
        let second_owner = engine
            .add_sequence(4, 1, player_with_scheduled_psg_notes(10))
            .unwrap();
        assert_eq!(engine.occupied_track_count(), 20);
        assert_eq!(engine.occupied_track_mask(), 0x000F_FFFF);

        let mut output = [0.0_f64; 2];
        assert_eq!(engine.render(&mut output).unwrap(), 1);
        let first = engine
            .sequences
            .iter()
            .flatten()
            .find(|sequence| sequence.owner_id == first_owner)
            .unwrap();
        let second = engine
            .sequences
            .iter()
            .flatten()
            .find(|sequence| sequence.owner_id == second_owner)
            .unwrap();

        assert_eq!(first.player.active_voice_count(), 0);
        assert_eq!(second.player.active_voice_count(), 6);
        assert_eq!(engine.occupied_channel_count(), 6);

        let mut advance = [0.0_f64; 198];
        assert_eq!(engine.render(&mut advance).unwrap(), 99);
        assert_eq!(engine.active_sequence_count(), 2);
        assert_eq!(engine.occupied_channel_count(), 6);

        let mut finish = [0.0_f64; 2];
        assert_eq!(engine.render(&mut finish).unwrap(), 1);
        assert_eq!(engine.active_sequence_count(), 0);
        assert_eq!(engine.occupied_channel_count(), 0);
        assert_eq!(engine.occupied_track_count(), 0);
    }

    #[test]
    fn engine_skip_advances_ticks_processes_notes_and_releases_resources() {
        let mut engine = SdatAudioEngine::new();
        let owner = engine
            .add_sequence(3, 2, player_with_scheduled_psg_notes(2))
            .unwrap();

        assert_eq!(engine.skip_sequence_ticks(owner, 48).unwrap(), 48);
        assert_eq!(engine.active_sequence_count(), 0);
        assert_eq!(engine.occupied_channel_count(), 0);
        assert_eq!(engine.occupied_track_count(), 0);
    }

    #[test]
    fn sseq_track_priority_changes_update_already_active_global_voices() {
        let mut engine = SdatAudioEngine::new();
        let mut player = player_with_scheduled_psg_notes(1);
        player.priority_changes.push(ScheduledTrackPriorityChange {
            frame: 1,
            source_event_index: 100,
            track: 0,
            priority: 90,
        });
        let owner = engine.add_sequence(21, 4, player).unwrap();

        let mut first_frame = [0.0_f64; 2];
        engine.render(&mut first_frame).unwrap();
        let channel = engine
            .sequences
            .iter()
            .flatten()
            .find(|sequence| sequence.owner_id == owner)
            .unwrap()
            .player
            .active[0]
            .global_channel
            .unwrap();
        assert_eq!(engine.runtime.voice_priority(channel), Some(128));

        let mut second_frame = [0.0_f64; 2];
        engine.render(&mut second_frame).unwrap();
        assert_eq!(engine.runtime.voice_priority(channel), Some(154));
    }

    #[test]
    fn engine_lock_unlock_and_stop_unlocked_update_the_real_mixers() {
        let mut engine = SdatAudioEngine::new();
        let owner = engine
            .add_sequence(3, 2, player_with_scheduled_psg_notes(2))
            .unwrap();
        let mut output = [0.0_f64; 2];
        engine.render(&mut output).unwrap();
        assert_eq!(engine.occupied_channel_count(), 2);

        assert_eq!(engine.lock_channels(1 << 8), 1);
        assert_eq!(engine.locked_channels(), 1 << 8);
        assert_eq!(engine.occupied_channel_count(), 1);
        let sequence = engine
            .sequences
            .iter()
            .flatten()
            .find(|sequence| sequence.owner_id == owner)
            .unwrap();
        assert_eq!(sequence.player.active_voice_count(), 1);

        engine.unlock_channels(1 << 8);
        assert_eq!(engine.locked_channels(), 0);
        assert_eq!(engine.stop_unlocked_channels(1 << 9), 1);
        assert_eq!(engine.occupied_channel_count(), 0);
        let sequence = engine
            .sequences
            .iter()
            .flatten()
            .find(|sequence| sequence.owner_id == owner)
            .unwrap();
        assert_eq!(sequence.player.active_voice_count(), 0);
    }

    #[test]
    fn engine_stores_controls_for_future_and_active_sequences() {
        let mut engine = SdatAudioEngine::new();
        let controls = SdatPlayerControlState {
            paused: true,
            priority: 77,
            volume: 49,
            allocatable_channels: 0x0F00,
            muted_tracks: 0x0005,
            mute_mode: SdatPlayerMuteMode::NoStop,
        };
        engine.set_player_controls(6, controls).unwrap();
        assert_eq!(engine.player_controls(6), Some(controls));

        let owner = engine.add_sequence(9, 6, empty_player()).unwrap();
        assert_ne!(owner, 0);
        assert_eq!(engine.active_sequence_count(), 1);
    }

    #[test]
    fn player_controls_change_active_voice_gain_priority_and_mute() {
        let mut player = empty_player();
        let source =
            SdatAudioVoice::Square(crate::PsgSquareVoice::for_midi_note(32_768, 60, 0).unwrap());
        let base = SdatMixParameters::new(1.0, 64).unwrap();
        let voice = player
            .mixer
            .push_voice_with_envelope_and_handle(source, base, None)
            .unwrap();
        let mut runtime = SdatAudioRuntime::new();
        let channel = match runtime.reserve_voice(42, 9, voice).unwrap() {
            SdatAudioRuntimeAllocation::Allocated { channel_handle } => channel_handle,
            other => panic!("canal livre esperado, recebido {other:?}"),
        };
        player.channels[usize::from(channel.channel())] = Some(voice);
        player.active.push(ActiveVoice {
            handle: voice,
            channel_index: channel.channel(),
            global_channel: Some(channel),
            track: 2,
            player_priority: 64,
            track_priority: 64,
            velocity: 127,
            effective_key: 60,
            bend_offset_64: 0,
            base_parameters: base,
            off_frame: 100,
            stop_on_off: false,
            key_off_sent: false,
        });

        player.apply_control_state(
            &mut runtime,
            SdatPlayerControlState {
                muted_tracks: 1 << 2,
                mute_mode: SdatPlayerMuteMode::NoStop,
                ..SdatPlayerControlState::default()
            },
        );
        assert_eq!(player.mixer.voice_parameters(voice).unwrap().gain(), 0.0);
        assert!(player.mixer.contains_voice(voice));

        player.apply_control_state(
            &mut runtime,
            SdatPlayerControlState {
                priority: 80,
                volume: 64,
                ..SdatPlayerControlState::default()
            },
        );
        assert!(
            (player.mixer.voice_parameters(voice).unwrap().gain() - 64.0 / 127.0).abs() < 0.0001
        );
        assert_eq!(runtime.voice_priority(channel), Some(144));

        player.apply_control_state(
            &mut runtime,
            SdatPlayerControlState {
                muted_tracks: 1 << 2,
                mute_mode: SdatPlayerMuteMode::Stop,
                ..SdatPlayerControlState::default()
            },
        );
        assert!(!player.mixer.contains_voice(voice));
        assert_eq!(player.active_voice_count(), 0);
        assert_eq!(runtime.occupied_count(), 0);
    }

    #[test]
    fn engine_finishes_empty_sequence_and_releases_its_owner() {
        let mut engine = SdatAudioEngine::new();
        engine.add_sequence(1, 0, empty_player()).unwrap();
        let mut output = [123.0, -123.0, 456.0, -456.0];

        assert_eq!(engine.render(&mut output).unwrap(), 2);
        assert_eq!(output, [0.0; 4]);
        assert_eq!(engine.active_sequence_count(), 0);
        assert_eq!(engine.occupied_channel_count(), 0);
        assert_eq!(engine.occupied_track_count(), 0);
    }

    fn square_frequency(player: &SdatSequencePlayer<'_>, handle: SdatVoiceHandle) -> f64 {
        match player.mixer.voice_source(handle) {
            Some(SdatAudioVoice::Square(voice)) => voice.frequency_hz(),
            other => panic!("voz quadrada esperada, obtido {other:?}"),
        }
    }

    fn reference_square_frequency(midi_note: i16) -> f64 {
        crate::PsgSquareVoice::for_midi_note(32_768, midi_note, 0)
            .unwrap()
            .frequency_hz()
    }

    fn active_handle_of_track(player: &SdatSequencePlayer<'_>, track: u8) -> SdatVoiceHandle {
        player
            .active
            .iter()
            .find(|active| active.track == track)
            .expect("voz ativa da trilha")
            .handle
    }

    #[test]
    fn sseq_pitch_change_retunes_only_active_voices_of_that_track() {
        let mut player = player_with_scheduled_psg_notes(2);
        player.pitch_changes.push(ScheduledTrackPitchChange {
            frame: 10,
            source_event_index: 100,
            track: 0,
            bend_offset_64: 128,
        });

        player.process_due_events().expect("iniciar as duas notas");
        let track0 = active_handle_of_track(&player, 0);
        let track1 = active_handle_of_track(&player, 1);
        assert!((square_frequency(&player, track0) - reference_square_frequency(60)).abs() < 1e-9);

        player.current_frame = 10;
        player.process_due_events().expect("aplicar o pitch bend");

        // +128/64 = dois semitons na trilha 0; a trilha 1 não muda.
        assert!((square_frequency(&player, track0) - reference_square_frequency(62)).abs() < 1e-9);
        assert!((square_frequency(&player, track1) - reference_square_frequency(61)).abs() < 1e-9);
        assert_eq!(player.next_pitch_change, 1);
        assert_eq!(player.active_voice_count(), 2);
    }

    #[test]
    fn sseq_pitch_change_keeps_fractional_semitone_resolution() {
        let mut player = player_with_scheduled_psg_notes(1);
        player.pitch_changes.push(ScheduledTrackPitchChange {
            frame: 0,
            source_event_index: 100,
            track: 0,
            bend_offset_64: 32,
        });

        player
            .process_due_events()
            .expect("nota e bend fracionário");
        let handle = active_handle_of_track(&player, 0);
        let frequency = square_frequency(&player, handle);
        assert!(frequency > reference_square_frequency(60));
        assert!(frequency < reference_square_frequency(61));
    }

    #[test]
    fn sseq_negative_pitch_change_lowers_the_voice() {
        let mut player = player_with_scheduled_psg_notes(1);
        player.pitch_changes.push(ScheduledTrackPitchChange {
            frame: 0,
            source_event_index: 100,
            track: 0,
            bend_offset_64: -128,
        });

        player.process_due_events().expect("nota e bend negativo");
        let handle = active_handle_of_track(&player, 0);
        assert!((square_frequency(&player, handle) - reference_square_frequency(58)).abs() < 1e-9);
        assert_eq!(player.active[0].bend_offset_64, -128);
    }

    #[test]
    fn sseq_pitch_change_before_the_note_in_event_order_does_not_retune_it() {
        let mut player = player_with_scheduled_psg_notes(1);
        // A nota tem source_event_index 0; um bend com índice menor no mesmo
        // frame já está embutido na nota e não pode retunar a nova voz.
        player.scheduled[0].source_event_index = 5;
        player.pitch_changes.push(ScheduledTrackPitchChange {
            frame: 0,
            source_event_index: 2,
            track: 0,
            bend_offset_64: 192,
        });

        player.process_due_events().expect("bend antes da nota");
        let handle = active_handle_of_track(&player, 0);
        assert!((square_frequency(&player, handle) - reference_square_frequency(60)).abs() < 1e-9);
        assert_eq!(player.next_pitch_change, 1);
    }

    #[test]
    fn sseq_pitch_change_after_the_note_in_event_order_retunes_the_new_voice() {
        let mut player = player_with_scheduled_psg_notes(1);
        player.pitch_changes.push(ScheduledTrackPitchChange {
            frame: 0,
            source_event_index: 100,
            track: 0,
            bend_offset_64: 192,
        });

        player.process_due_events().expect("bend depois da nota");
        let handle = active_handle_of_track(&player, 0);
        assert!((square_frequency(&player, handle) - reference_square_frequency(63)).abs() < 1e-9);
    }

    #[test]
    fn tie_note_carries_its_own_pitch_bend_into_the_retune() {
        let mut player = empty_player();
        let parameters = SdatMixParameters::new(1.0, 64).unwrap();
        for (index, (key, bend_offset_64)) in [(60_u8, 0_i32), (72, 64)].into_iter().enumerate() {
            player.scheduled.push(ScheduledVoice {
                track: 0,
                source_event_index: index,
                player_priority: 64,
                track_priority: 64,
                velocity: 100,
                tie: true,
                effective_key: key,
                bend_offset_64,
                start_frame: 0,
                off_frame: u64::MAX,
                source: Some(SdatAudioVoice::Square(
                    crate::PsgSquareVoice::for_midi_note(32_768, i16::from(key), 3).unwrap(),
                )),
                parameters,
                envelope: None,
                stop_on_off: true,
            });
        }

        player.process_due_events().expect("primeira nota Tie");
        player
            .process_due_events()
            .expect("segunda nota Tie com bend");
        let handle = active_handle_of_track(&player, 0);
        // Tecla 72 com bend de +64/64 = um semitom.
        assert!((square_frequency(&player, handle) - reference_square_frequency(73)).abs() < 1e-9);
        assert_eq!(player.active[0].effective_key, 72);
        assert_eq!(player.active[0].bend_offset_64, 64);
    }

    #[test]
    fn frames_until_next_event_includes_pending_pitch_changes() {
        let mut player = empty_player();
        // O player vazio agenda o release de fim de trilha; isola o evento de pitch.
        player.track_releases.clear();
        assert_eq!(player.frames_until_next_event(), None);
        player.pitch_changes.push(ScheduledTrackPitchChange {
            frame: 7,
            source_event_index: 0,
            track: 0,
            bend_offset_64: 64,
        });
        assert_eq!(player.frames_until_next_event(), Some(7));
    }

    #[test]
    fn engine_splits_blocks_at_pitch_changes_and_retunes_active_global_voices() {
        let mut engine = SdatAudioEngine::new();
        let mut player = player_with_scheduled_psg_notes(1);
        player.pitch_changes.push(ScheduledTrackPitchChange {
            frame: 2,
            source_event_index: 100,
            track: 0,
            bend_offset_64: 128,
        });
        let owner = engine.add_sequence(21, 4, player).unwrap();

        let mut before = [0.0_f64; 4];
        engine.render(&mut before).unwrap();
        let handle_and_frequency = |engine: &SdatAudioEngine| {
            let player = &engine
                .sequences
                .iter()
                .flatten()
                .find(|sequence| sequence.owner_id == owner)
                .unwrap()
                .player;
            let handle = active_handle_of_track(player, 0);
            (handle, square_frequency(player, handle))
        };
        let (handle, frequency) = handle_and_frequency(&engine);
        assert!((frequency - reference_square_frequency(60)).abs() < 1e-9);

        let mut after = [0.0_f64; 2];
        engine.render(&mut after).unwrap();
        let (same_handle, retuned) = handle_and_frequency(&engine);
        assert_eq!(same_handle, handle);
        assert!((retuned - reference_square_frequency(62)).abs() < 1e-9);
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;

    #[test]
    fn empty_group_clears_the_output_buffer_to_silence() {
        let mut players: [&mut SdatSequencePlayer<'_>; 0] = [];
        let mut output = [40_000.0, -40_000.0, 123.0, -123.0];

        assert_eq!(render_sdat_players(&mut players, &mut output), Ok(2));
        assert_eq!(output, [0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn odd_output_buffer_is_rejected_without_mutation() {
        let mut players: [&mut SdatSequencePlayer<'_>; 0] = [];
        let mut output = [12.0, 34.0, 56.0];

        assert_eq!(
            render_sdat_players(&mut players, &mut output),
            Err(SdatPlayerGroupError::OddStereoBufferLength)
        );
        assert_eq!(output, [12.0, 34.0, 56.0]);
    }
}
