//! Execução inicial de SSEQ em uma linha do tempo determinística.
//!
//! O módulo transforma os comandos estruturais já validados em eventos por
//! trilha. Não sintetiza samples nem substitui o driver de som do Nintendo DS.
//! Comandos cuja semântica ainda não foi confirmada são recusados explicitamente.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{
    SseqCommandKind, SseqError, SseqFile, SseqOperandSource, SseqParameter, SseqVariables,
};

/// Quantidade de identificadores de trilha disponíveis no formato suportado.
pub const SSEQ_TRACK_COUNT: usize = 16;

/// Limites defensivos para a execução de uma sequência SSEQ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SseqRunLimits {
    /// Máximo de comandos executados entre todas as trilhas.
    pub max_command_steps: usize,
    /// Máximo de eventos de saída (notas, programas e parâmetros).
    pub max_events: usize,
    /// Profundidade máxima da pilha de chamadas por trilha.
    pub max_call_depth: usize,
    /// Profundidade máxima de loops aninhados por trilha.
    pub max_loop_depth: usize,
}

impl Default for SseqRunLimits {
    fn default() -> Self {
        Self {
            max_command_steps: 1_000_000,
            max_events: 100_000,
            max_call_depth: 64,
            max_loop_depth: 64,
        }
    }
}

/// Erro encontrado durante a execução de uma sequência SSEQ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SseqTimelineError {
    /// Um comando da trilha não pôde ser decodificado.
    Decode {
        /// Identificador da trilha que continha o comando.
        track: u8,
        /// Erro retornado pelo decodificador estrutural.
        source: SseqError,
    },
    /// A sequência excedeu o limite global de comandos.
    CommandLimitExceeded {
        /// Limite configurado.
        limit: usize,
    },
    /// A sequência excedeu o limite de eventos.
    EventLimitExceeded {
        /// Limite configurado.
        limit: usize,
    },
    /// Uma trilha excedeu a profundidade máxima de chamadas.
    CallStackLimitExceeded {
        /// Identificador da trilha.
        track: u8,
        /// Profundidade máxima configurada.
        limit: usize,
    },
    /// Uma trilha excedeu a profundidade máxima de loops aninhados.
    LoopStackLimitExceeded {
        /// Identificador da trilha.
        track: u8,
        /// Profundidade máxima configurada.
        limit: usize,
    },
    /// O comando OpenTrack informou um identificador fora de 0 a 15.
    InvalidTrackId {
        /// Identificador informado no comando.
        track: u8,
    },
    /// OpenTrack tentou iniciar novamente uma trilha que ainda está ativa.
    TrackAlreadyActive {
        /// Identificador da trilha.
        track: u8,
    },
    /// O incremento do relógio da trilha excederia u64.
    TickOverflow {
        /// Identificador da trilha.
        track: u8,
    },
    /// O comando exige semântica ainda não implementada/confirmada.
    UnsupportedCommand {
        /// Identificador da trilha.
        track: u8,
        /// Offset relativo do comando.
        offset: usize,
        /// Nome do comando que não pode ser executado com segurança.
        command: &'static str,
    },
}

impl Display for SseqTimelineError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decode { track, source } => {
                write!(
                    formatter,
                    "falha ao decodificar SSEQ na trilha {track}: {source}"
                )
            }
            Self::CommandLimitExceeded { limit } => {
                write!(
                    formatter,
                    "execução SSEQ excedeu o limite de {limit} comandos"
                )
            }
            Self::EventLimitExceeded { limit } => {
                write!(
                    formatter,
                    "execução SSEQ excedeu o limite de {limit} eventos"
                )
            }
            Self::CallStackLimitExceeded { track, limit } => write!(
                formatter,
                "pilha de chamadas da trilha {track} excedeu a profundidade {limit}"
            ),
            Self::LoopStackLimitExceeded { track, limit } => write!(
                formatter,
                "pilha de loops da trilha {track} excedeu a profundidade {limit}"
            ),
            Self::InvalidTrackId { track } => {
                write!(formatter, "identificador de trilha SSEQ inválido: {track}")
            }
            Self::TrackAlreadyActive { track } => {
                write!(formatter, "trilha SSEQ {track} já está ativa")
            }
            Self::TickOverflow { track } => {
                write!(formatter, "relógio da trilha SSEQ {track} excedeu u64")
            }
            Self::UnsupportedCommand {
                track,
                offset,
                command,
            } => write!(
                formatter,
                "comando SSEQ {command} na trilha {track}, offset {offset:#x}, ainda não pode ser executado"
            ),
        }
    }
}

impl Error for SseqTimelineError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Decode { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Overrides ADSR definidos pelos comandos SSEQ D0–D3 da trilha.
///
/// None indica que a nota deve usar o valor correspondente do NoteInfo SBNK.
/// Os bytes são preservados sem conversão para tempo ou amplitude.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SseqAdsrOverrides {
    attack_rate: Option<u8>,
    decay_rate: Option<u8>,
    sustain_level: Option<u8>,
    release_rate: Option<u8>,
}

impl SseqAdsrOverrides {
    /// Override de Attack Rate (SSEQ D0).
    #[must_use]
    pub const fn attack_rate(self) -> Option<u8> {
        self.attack_rate
    }

    /// Override de Decay Rate (SSEQ D1).
    #[must_use]
    pub const fn decay_rate(self) -> Option<u8> {
        self.decay_rate
    }

    /// Override de Sustain Level (SSEQ D2).
    #[must_use]
    pub const fn sustain_level(self) -> Option<u8> {
        self.sustain_level
    }

    /// Override de Release Rate (SSEQ D3); 255 preserva o sentinela sem release.
    #[must_use]
    pub const fn release_rate(self) -> Option<u8> {
        self.release_rate
    }
}

/// Evento ordenado produzido pela execução de uma sequência.
///
/// Os tempos são ticks SSEQ, não frames de áudio ou milissegundos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SseqTimelineEvent {
    /// Nota iniciada por uma trilha.
    Note {
        /// Tick em que a nota começa.
        tick: u64,
        /// Trilha que iniciou a nota.
        track: u8,
        /// Tecla MIDI original (0–127).
        key: u8,
        /// Velocidade original da nota.
        velocity: u8,
        /// Duração codificada no comando, em ticks.
        duration: u32,
        /// Tie ativo nesta trilha; as notas seguintes reutilizam a voz atual.
        tie: bool,
        /// Seleção de banco MIDI explicitada pelo último comando Program.
        ///
        /// None significa que a sequência ainda usa o banco associado pelo INFO SEQ.
        bank_id: Option<u32>,
        /// Instrumento selecionado pelo último comando Program.
        instrument_id: u8,
        /// Volume atual da trilha.
        volume: i16,
        /// Segundo volume da trilha, usado como expressão do canal.
        expression: i16,
        /// Volume principal atual.
        main_volume: i16,
        /// Pan atual da trilha.
        pan: i16,
        /// Transposição atual em semitons.
        transpose: i16,
        /// Pitch bend SSEQ atual, preservado como valor assinado original.
        pitch_bend: i16,
        /// Alcance de pitch bend SSEQ (valor bruto 0..=127).
        bend_range: i16,
        /// Overrides ADSR atualmente ativos nesta trilha.
        adsr_overrides: SseqAdsrOverrides,
        /// Prioridade explícita da trilha definida por SSEQ 0xC6.
        ///
        /// None preserva o estado não definido pela sequência sem inventar
        /// um valor padrão; a prioridade de canal vem separada do INFO SEQ.
        track_priority: Option<u8>,
    },
    /// Mudança de banco/programa.
    Program {
        /// Tick da mudança.
        tick: u64,
        /// Trilha que selecionou o programa.
        track: u8,
        /// Banco selecionado.
        bank_id: u32,
        /// Instrumento selecionado.
        instrument_id: u8,
    },
    /// Mudança de parâmetro preservada para o mixer ou serviço seguinte.
    Parameter {
        /// Tick da mudança.
        tick: u64,
        /// Trilha que alterou o parâmetro.
        track: u8,
        /// Parâmetro SSEQ alterado.
        parameter: SseqParameter,
        /// Valor bruto decodificado.
        value: i16,
    },
    /// O pitch bend/alcance mudou e atualiza as vozes já ativas da trilha.
    PitchChange {
        /// Tick da mudança.
        tick: u64,
        /// Trilha que alterou o pitch.
        track: u8,
        /// Deslocamento de pitch em unidades de 1/64 de semitom.
        bend_offset_64: i32,
    },
    /// Um comando C8 foi executado; o driver libera as vozes atuais da trilha.
    ///
    /// A liberação acontece em todo C8, mesmo quando enabled repete o estado
    /// anterior da trilha.
    TieCommand {
        /// Tick do comando C8.
        tick: u64,
        /// Trilha que executou C8.
        track: u8,
        /// Estado Tie após o comando.
        enabled: bool,
    },
    /// A trilha encerrou sua execução e libera vozes sem gate (Tie/loop).
    TrackEnd {
        /// Tick em que a trilha terminou.
        tick: u64,
        /// Trilha que terminou.
        track: u8,
    },
}

/// Linha do tempo produzida a partir de uma sequência SSEQ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseqTimeline {
    events: Vec<SseqTimelineEvent>,
    command_steps: usize,
    tracks_started: u8,
    track_mask: u16,
    duration_ticks: u64,
}

impl SseqTimeline {
    /// Executa a sequência com variáveis novas (todas em -1).
    ///
    /// # Errors
    ///
    /// Os mesmos de [`SseqTimeline::run_with_variables`].
    pub fn run(sequence: SseqFile<'_>, limits: SseqRunLimits) -> Result<Self, SseqTimelineError> {
        Self::run_with_variables(sequence, limits, &mut SseqVariables::default())
    }

    /// Executa a sequência a partir da trilha zero e produz eventos em ordem temporal.
    ///
    /// Trilhas independentes são agendadas pelo menor tick atual; empates são
    /// resolvidos pelo identificador da trilha. Saltos para frente são
    /// incondicionais. Cada destino de salto para trás sem condição é executado
    /// uma vez por trilha; um salto sob o prefixo A2 vale sempre que a condição
    /// valer. Call/Return usam uma pilha de retorno limitada.
    ///
    /// `variables` entra com os valores definidos pelo chamador e sai com o
    /// resultado da execução. A condição de cada trilha começa falsa. Como no
    /// comportamento de referência, End encerra a trilha mesmo sob A2.
    ///
    /// Notas avançam o relógio pelo comprimento informado quando NoteWait está
    /// ativo (o padrão); Wait sempre avança. O limite global de comandos protege
    /// contra sequências com saltos sem progresso temporal.
    ///
    /// # Errors
    ///
    /// Retorna erro para comandos truncados/desconhecidos, limites excedidos,
    /// trilhas inválidas ou comandos cuja semântica de execução ainda não foi
    /// confirmada.
    pub fn run_with_variables(
        sequence: SseqFile<'_>,
        limits: SseqRunLimits,
        variables: &mut SseqVariables,
    ) -> Result<Self, SseqTimelineError> {
        let mut tracks: [Option<TrackState>; SSEQ_TRACK_COUNT] = std::array::from_fn(|_| None);
        tracks[0] = Some(TrackState::new(0, 0));
        let mut allocated_tracks = u16::MAX;
        let mut events = Vec::new();
        let mut command_steps = 0_usize;
        let mut tracks_started = 1_u8;
        let mut track_mask = 1_u16;

        loop {
            let next_track = tracks
                .iter()
                .enumerate()
                .filter_map(|(track_id, state)| {
                    state
                        .as_ref()
                        .filter(|track| track.active)
                        .map(|track| (track.tick, track_id))
                })
                .min()
                .map(|(_, track_id)| track_id);

            let Some(track_index) = next_track else {
                break;
            };

            if command_steps >= limits.max_command_steps {
                return Err(SseqTimelineError::CommandLimitExceeded {
                    limit: limits.max_command_steps,
                });
            }

            let track_id = track_index as u8;
            let command = {
                let Some(track) = tracks[track_index].as_mut() else {
                    continue;
                };
                let command = sequence.decode_command(track.offset).map_err(|source| {
                    SseqTimelineError::Decode {
                        track: track_id,
                        source,
                    }
                })?;
                track.offset = command.next_offset();
                command
            };
            command_steps += 1;

            // O argumento é resolvido antes da condição, como na referência:
            // um comando sorteado e não executado também consome o sorteio.
            let resolved = match command.operand_source() {
                None => command.kind(),
                Some(SseqOperandSource::Random { minimum, maximum }) => command
                    .kind()
                    .with_last_argument(variables.random_between(minimum, maximum)),
                Some(SseqOperandSource::Variable { index }) => command
                    .kind()
                    .with_last_argument(variables.get(index).unwrap_or(0)),
            };
            if command.conditional()
                && resolved != SseqCommandKind::End
                && !tracks[track_index]
                    .as_ref()
                    .is_some_and(|track| track.condition)
            {
                continue;
            }

            match resolved {
                SseqCommandKind::Note {
                    key,
                    velocity,
                    duration,
                } => {
                    if events.len() >= limits.max_events {
                        return Err(SseqTimelineError::EventLimitExceeded {
                            limit: limits.max_events,
                        });
                    }
                    let Some(track) = tracks[track_index].as_mut() else {
                        continue;
                    };
                    events.push(SseqTimelineEvent::Note {
                        tick: track.tick,
                        track: track_id,
                        key,
                        velocity,
                        duration,
                        tie: track.tie,
                        bank_id: track.bank_id,
                        instrument_id: track.instrument_id,
                        volume: track.volume,
                        expression: track.expression,
                        main_volume: track.main_volume,
                        pan: track.pan,
                        transpose: track.transpose,
                        pitch_bend: track.pitch_bend,
                        bend_range: track.bend_range,
                        adsr_overrides: track.adsr_overrides,
                        track_priority: track.priority,
                    });
                    if track.note_wait {
                        track.tick = track
                            .tick
                            .checked_add(u64::from(duration))
                            .ok_or(SseqTimelineError::TickOverflow { track: track_id })?;
                    }
                }
                SseqCommandKind::Wait { duration } => {
                    let Some(track) = tracks[track_index].as_mut() else {
                        continue;
                    };
                    track.tick = track
                        .tick
                        .checked_add(u64::from(duration))
                        .ok_or(SseqTimelineError::TickOverflow { track: track_id })?;
                }
                SseqCommandKind::Program {
                    bank_id,
                    instrument_id,
                } => {
                    if events.len() >= limits.max_events {
                        return Err(SseqTimelineError::EventLimitExceeded {
                            limit: limits.max_events,
                        });
                    }
                    let Some(track) = tracks[track_index].as_mut() else {
                        continue;
                    };
                    track.bank_id = Some(bank_id);
                    track.instrument_id = instrument_id;
                    events.push(SseqTimelineEvent::Program {
                        tick: track.tick,
                        track: track_id,
                        bank_id,
                        instrument_id,
                    });
                }
                SseqCommandKind::OpenTrack { track, target } => {
                    let child_index = usize::from(track);
                    if child_index >= SSEQ_TRACK_COUNT {
                        return Err(SseqTimelineError::InvalidTrackId { track });
                    }
                    if allocated_tracks & (1_u16 << child_index) != 0 {
                        if tracks[child_index]
                            .as_ref()
                            .is_some_and(|child| child.active)
                        {
                            return Err(SseqTimelineError::TrackAlreadyActive { track });
                        }
                        let start_tick =
                            tracks[track_index].as_ref().map_or(0, |parent| parent.tick);
                        tracks[child_index] = Some(TrackState::new(target as usize, start_tick));
                        tracks_started = tracks_started.saturating_add(1);
                        track_mask |= 1_u16 << child_index;
                    }
                }
                SseqCommandKind::Jump { target } => {
                    let Some(track) = tracks[track_index].as_mut() else {
                        continue;
                    };
                    let target_offset = target as usize;
                    if command.conditional() || target_offset >= command.offset() {
                        // Um laço condicional termina pela condição; o limite
                        // global de comandos cobre o que nunca terminar.
                        track.offset = target_offset;
                    } else if !track.backward_jumps.contains(&target_offset) {
                        track.backward_jumps.push(target_offset);
                        track.offset = target_offset;
                    }
                }
                SseqCommandKind::Call { target } => {
                    let Some(track) = tracks[track_index].as_mut() else {
                        continue;
                    };
                    if track.call_stack.len() >= limits.max_call_depth {
                        return Err(SseqTimelineError::CallStackLimitExceeded {
                            track: track_id,
                            limit: limits.max_call_depth,
                        });
                    }
                    track.call_stack.push(command.next_offset());
                    track.offset = target as usize;
                }
                SseqCommandKind::Return => {
                    let Some(track) = tracks[track_index].as_mut() else {
                        continue;
                    };
                    if let Some(return_offset) = track.call_stack.pop() {
                        track.offset = return_offset;
                    } else {
                        if events.len() >= limits.max_events {
                            return Err(SseqTimelineError::EventLimitExceeded {
                                limit: limits.max_events,
                            });
                        }
                        events.push(SseqTimelineEvent::TrackEnd {
                            tick: track.tick,
                            track: track_id,
                        });
                        track.active = false;
                    }
                }
                SseqCommandKind::Parameter { parameter, value } => {
                    if parameter == SseqParameter::LoopStart {
                        let Some(track) = tracks[track_index].as_mut() else {
                            continue;
                        };
                        if track.loop_stack.len() >= limits.max_loop_depth {
                            return Err(SseqTimelineError::LoopStackLimitExceeded {
                                track: track_id,
                                limit: limits.max_loop_depth,
                            });
                        }
                        let remaining = u8::try_from(value).map_err(|_| {
                            SseqTimelineError::UnsupportedCommand {
                                track: track_id,
                                offset: command.offset(),
                                command: "LoopStartCount",
                            }
                        })?;
                        track.loop_stack.push(TrackLoop {
                            body_offset: command.next_offset(),
                            remaining,
                        });
                        continue;
                    }
                    if events.len() >= limits.max_events {
                        return Err(SseqTimelineError::EventLimitExceeded {
                            limit: limits.max_events,
                        });
                    }
                    let Some(track) = tracks[track_index].as_mut() else {
                        continue;
                    };
                    match parameter {
                        SseqParameter::Pan => track.pan = value,
                        SseqParameter::Volume => track.volume = value,
                        SseqParameter::MainVolume => track.main_volume = value,
                        SseqParameter::Transpose => track.transpose = value,
                        SseqParameter::PitchBend => track.pitch_bend = value,
                        SseqParameter::BendRange => track.bend_range = value,
                        SseqParameter::Priority => track.priority = u8::try_from(value).ok(),
                        SseqParameter::NoteWait => track.note_wait = value != 0,
                        SseqParameter::Tie => track.tie = value != 0,
                        SseqParameter::Volume2 => track.expression = value,
                        SseqParameter::Attack => {
                            track.adsr_overrides.attack_rate = u8::try_from(value).ok();
                        }
                        SseqParameter::Decay => {
                            track.adsr_overrides.decay_rate = u8::try_from(value).ok();
                        }
                        SseqParameter::Sustain => {
                            track.adsr_overrides.sustain_level = u8::try_from(value).ok();
                        }
                        SseqParameter::Release => {
                            track.adsr_overrides.release_rate = u8::try_from(value).ok();
                        }
                        _ => {}
                    }
                    events.push(SseqTimelineEvent::Parameter {
                        tick: track.tick,
                        track: track_id,
                        parameter,
                        value,
                    });
                    if parameter == SseqParameter::Tie {
                        if events.len() >= limits.max_events {
                            return Err(SseqTimelineError::EventLimitExceeded {
                                limit: limits.max_events,
                            });
                        }
                        events.push(SseqTimelineEvent::TieCommand {
                            tick: track.tick,
                            track: track_id,
                            enabled: value != 0,
                        });
                    }
                    if matches!(
                        parameter,
                        SseqParameter::PitchBend | SseqParameter::BendRange
                    ) {
                        if events.len() >= limits.max_events {
                            return Err(SseqTimelineError::EventLimitExceeded {
                                limit: limits.max_events,
                            });
                        }
                        let bend_offset_64 =
                            pitch_bend_offset_64(track.pitch_bend, track.bend_range);
                        events.push(SseqTimelineEvent::PitchChange {
                            tick: track.tick,
                            track: track_id,
                            bend_offset_64,
                        });
                    }
                }
                SseqCommandKind::AllocateTracks { mask } => {
                    allocated_tracks = mask;
                }
                SseqCommandKind::End => {
                    if events.len() >= limits.max_events {
                        return Err(SseqTimelineError::EventLimitExceeded {
                            limit: limits.max_events,
                        });
                    }
                    if let Some(track) = tracks[track_index].as_mut() {
                        events.push(SseqTimelineEvent::TrackEnd {
                            tick: track.tick,
                            track: track_id,
                        });
                        track.active = false;
                    }
                }
                SseqCommandKind::Variable {
                    operation,
                    variable,
                    value,
                } => variables.apply(operation, variable, value),
                SseqCommandKind::Compare {
                    comparison,
                    variable,
                    value,
                } => {
                    if let Some(track) = tracks[track_index].as_mut()
                        && let Some(result) = variables.compare(comparison, variable, value)
                    {
                        track.condition = result;
                    }
                }
                SseqCommandKind::LoopEnd => {
                    let Some(track) = tracks[track_index].as_mut() else {
                        continue;
                    };
                    if let Some(loop_state) = track.loop_stack.last_mut() {
                        if loop_state.remaining == 0 {
                            track.offset = loop_state.body_offset;
                        } else if loop_state.remaining > 1 {
                            loop_state.remaining -= 1;
                            track.offset = loop_state.body_offset;
                        } else {
                            track.loop_stack.pop();
                        }
                    }
                }
            }
        }

        let track_duration = tracks
            .iter()
            .filter_map(Option::as_ref)
            .map(|track| track.tick)
            .max()
            .unwrap_or(0);
        let note_duration = events
            .iter()
            .filter_map(|event| match event {
                SseqTimelineEvent::Note { tick, duration, .. } => {
                    tick.checked_add(u64::from(*duration))
                }
                _ => None,
            })
            .max()
            .unwrap_or(0);

        Ok(Self {
            events,
            command_steps,
            tracks_started,
            track_mask,
            duration_ticks: track_duration.max(note_duration),
        })
    }

    /// Eventos produzidos pela execução.
    #[must_use]
    pub fn events(&self) -> &[SseqTimelineEvent] {
        &self.events
    }

    /// Total de comandos decodificados e executados em todas as trilhas.
    #[must_use]
    pub const fn command_steps(&self) -> usize {
        self.command_steps
    }

    /// Total de trilhas iniciadas, incluindo a trilha zero.
    #[must_use]
    pub const fn tracks_started(&self) -> u8 {
        self.tracks_started
    }

    /// Máscara das trilhas que a sequência iniciou, incluindo trilhas sem notas.
    #[must_use]
    pub const fn track_mask(&self) -> u16 {
        self.track_mask
    }

    /// Maior duração observada, em ticks SSEQ.
    #[must_use]
    pub const fn duration_ticks(&self) -> u64 {
        self.duration_ticks
    }
}

struct TrackLoop {
    body_offset: usize,
    /// Zero representa repetição sem limite, protegida pelo orçamento global.
    remaining: u8,
}

struct TrackState {
    active: bool,
    offset: usize,
    tick: u64,
    bank_id: Option<u32>,
    instrument_id: u8,
    volume: i16,
    expression: i16,
    main_volume: i16,
    pan: i16,
    transpose: i16,
    pitch_bend: i16,
    bend_range: i16,
    priority: Option<u8>,
    note_wait: bool,
    tie: bool,
    /// Resultado da última comparação, consultado pelo prefixo A2.
    condition: bool,
    adsr_overrides: SseqAdsrOverrides,
    call_stack: Vec<usize>,
    loop_stack: Vec<TrackLoop>,
    backward_jumps: Vec<usize>,
}

impl TrackState {
    fn new(offset: usize, tick: u64) -> Self {
        Self {
            active: true,
            offset,
            tick,
            bank_id: None,
            instrument_id: 0,
            volume: 127,
            expression: 127,
            main_volume: 127,
            pan: 64,
            transpose: 0,
            pitch_bend: 0,
            bend_range: 2,
            priority: None,
            note_wait: true,
            tie: false,
            condition: false,
            adsr_overrides: SseqAdsrOverrides::default(),
            call_stack: Vec::new(),
            loop_stack: Vec::new(),
            backward_jumps: Vec::new(),
        }
    }
}

/// Converte pitch bend e alcance SSEQ em unidades de 1/64 de semitom.
///
/// O driver multiplica o bend assinado (−128..=127) pelo alcance em semitons e
/// divide por 128; o resultado mantém a fração de 1/64 de semitom para o pitch
/// fracionário das vozes.
#[must_use]
pub(crate) const fn pitch_bend_offset_64(pitch_bend: i16, bend_range: i16) -> i32 {
    (pitch_bend as i32 * bend_range as i32 * 64) >> 7
}

#[cfg(test)]
mod tests {
    use super::*;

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
        put_u32(&mut bytes, 8, file_size as u32);
        put_u16(&mut bytes, 0x0C, 0x10);
        put_u16(&mut bytes, 0x0E, 1);
        bytes[0x10..0x14].copy_from_slice(b"DATA");
        put_u32(&mut bytes, 0x14, (0x0C + commands.len()) as u32);
        put_u32(&mut bytes, 0x18, 0x1C);
        bytes[0x1C..].copy_from_slice(commands);
        bytes
    }

    fn run(commands: &[u8]) -> Result<SseqTimeline, SseqTimelineError> {
        let bytes = make_sseq(commands);
        let sequence = SseqFile::parse(&bytes).expect("SSEQ sintético válido");
        SseqTimeline::run(sequence, SseqRunLimits::default())
    }

    #[test]
    fn emits_program_and_notes_on_the_track_clock() {
        let timeline = run(&[
            0x81, 0x82, 0x2A, // bank 2, instrument 42
            0x3C, 0x64, 0x05, // note C4, five ticks
            0x80, 0x02, // wait two more ticks
            0x40, 0x70, 0x03, // note E4
            0xFF,
        ])
        .expect("sequência executável");

        assert_eq!(timeline.tracks_started(), 1);
        assert_eq!(timeline.duration_ticks(), 10);
        assert!(matches!(
            timeline.events()[0],
            SseqTimelineEvent::Program {
                tick: 0,
                track: 0,
                bank_id: 2,
                instrument_id: 42,
            }
        ));
        assert!(matches!(
            timeline.events()[1],
            SseqTimelineEvent::Note {
                tick: 0,
                key: 0x3C,
                duration: 5,
                bank_id: Some(2),
                instrument_id: 42,
                ..
            }
        ));
        assert!(matches!(
            timeline.events()[2],
            SseqTimelineEvent::Note {
                tick: 7,
                key: 0x40,
                duration: 3,
                ..
            }
        ));
    }

    #[test]
    fn carries_tie_state_into_notes_and_emits_track_end() {
        let timeline = run(&[
            0xC8, 0x01, // Tie on; releases voices already on the track
            0x3C, 0x64, 0x04, // note C4
            0x40, 0x70, 0x03, // tied note E4
            0xC8, 0x00, // Tie off; releases tied voice
            0x41, 0x70, 0x02, // new attack F4
            0xFF, // track end
        ])
        .expect("sequência com Tie");

        let notes: Vec<(u64, u8, bool)> = timeline
            .events()
            .iter()
            .filter_map(|event| match event {
                SseqTimelineEvent::Note { tick, key, tie, .. } => Some((*tick, *key, *tie)),
                _ => None,
            })
            .collect();
        assert_eq!(notes, [(0, 0x3C, true), (4, 0x40, true), (7, 0x41, false)]);
        assert!(matches!(
            timeline.events().last(),
            Some(SseqTimelineEvent::TrackEnd { tick: 9, track: 0 })
        ));
    }

    #[test]
    fn emits_tie_command_for_each_c8_even_when_value_repeats() {
        let timeline = run(&[
            0xC8, 0x01, // Tie on
            0xC8, 0x01, // same state: no second release
            0x3C, 0x64, 0x02, // tied note
            0xC8, 0x00, // Tie off
            0x40, 0x64, 0x01, // normal note
            0xFF,
        ])
        .expect("sequência com transições Tie");

        let changes: Vec<(u64, u8, bool)> = timeline
            .events()
            .iter()
            .filter_map(|event| match event {
                SseqTimelineEvent::TieCommand {
                    tick,
                    track,
                    enabled,
                } => Some((*tick, *track, *enabled)),
                _ => None,
            })
            .collect();
        assert_eq!(changes, [(0, 0, true), (0, 0, true), (2, 0, false)]);
    }

    #[test]
    fn return_without_call_emits_track_end() {
        let timeline = run(&[0x3C, 0x64, 0x02, 0xFD]).expect("Return encerra a trilha");
        assert!(matches!(
            timeline.events().last(),
            Some(SseqTimelineEvent::TrackEnd { tick: 2, track: 0 })
        ));
    }

    #[test]
    fn notes_without_program_keep_the_sequence_default_bank_unselected() {
        let timeline = run(&[0x3C, 0x64, 0x01, 0xFF]).expect("nota sem comando Program");

        assert!(matches!(
            timeline.events()[0],
            SseqTimelineEvent::Note {
                bank_id: None,
                instrument_id: 0,
                key: 0x3C,
                ..
            }
        ));
    }

    #[test]
    fn opens_tracks_and_schedules_them_by_tick_then_track_id() {
        let timeline = run(&[
            0x93, 0x01, 0x09, 0x00, 0x00, // track 1 starts at offset 9
            0x3C, 0x64, 0x02, // track 0 note at tick 0
            0xFF, 0x40, 0x50, 0x03, // track 1 note at tick 0
            0xFF,
        ])
        .expect("sequência com duas trilhas");

        assert_eq!(timeline.tracks_started(), 2);
        assert_eq!(timeline.track_mask(), 0b11);
        assert!(matches!(
            timeline.events()[0],
            SseqTimelineEvent::Note {
                track: 0,
                tick: 0,
                key: 0x3C,
                ..
            }
        ));
        assert!(matches!(
            timeline.events()[1],
            SseqTimelineEvent::Note {
                track: 1,
                tick: 0,
                key: 0x40,
                ..
            }
        ));
    }

    #[test]
    fn calls_return_and_takes_each_backward_jump_once() {
        let called = run(&[
            0x95, 0x08, 0x00, 0x00, // call offset 8
            0x3C, 0x64, 0x01, // return here
            0xFF, 0x40, 0x64, 0x02, // subroutine
            0xFD,
        ])
        .expect("chamada e retorno válidos");
        assert!(matches!(
            called.events()[0],
            SseqTimelineEvent::Note {
                tick: 0,
                key: 0x40,
                ..
            }
        ));
        assert!(matches!(
            called.events()[1],
            SseqTimelineEvent::Note {
                tick: 2,
                key: 0x3C,
                ..
            }
        ));

        let jumped = run(&[
            0x3C, 0x64, 0x01, // first note
            0x94, 0x00, 0x00, 0x00, // jump back once
            0x40, 0x64, 0x01, // second note
            0xFF,
        ])
        .expect("salto para trás executado uma vez");
        let note_ticks: Vec<u64> = jumped
            .events()
            .iter()
            .filter_map(|event| match event {
                SseqTimelineEvent::Note { tick, .. } => Some(*tick),
                _ => None,
            })
            .collect();
        assert_eq!(note_ticks, [0, 1, 2]);
    }

    #[test]
    fn newly_opened_track_inherits_the_parent_tick() {
        let timeline = run(&[
            0x80, 0x05, // root waits until tick 5
            0x93, 0x01, 0x0B, 0x00, 0x00, // track 1 opens at tick 5
            0x3C, 0x64, 0x01, // root note at tick 5
            0xFF, 0x40, 0x50, 0x02, // child note at tick 5
            0xFF,
        ])
        .expect("trilha filha herda o tick de abertura");

        assert!(timeline.events().iter().any(|event| matches!(
            event,
            SseqTimelineEvent::Note {
                track: 1,
                tick: 5,
                key: 0x40,
                ..
            }
        )));
    }

    #[test]
    fn allocation_mask_skips_unallocated_tracks() {
        let timeline = run(&[
            0xFE, 0x00, 0x00, // allocate no child tracks
            0x93, 0x01, 0x0C, 0x00, 0x00, // track 1 is not allocated
            0x3C, 0x64, 0x01, 0xFF, 0x40, 0x64, 0x01, 0xFF,
        ])
        .expect("máscara de trilhas válida");

        assert_eq!(timeline.tracks_started(), 1);
        // Somente a trilha 0 executa: uma nota e o TrackEnd dela (a trilha 1 não foi alocada).
        assert_eq!(note_keys(&timeline), vec![0x3C]);
        assert_eq!(timeline.events().len(), 2);
        assert!(matches!(
            timeline.events().last(),
            Some(SseqTimelineEvent::TrackEnd { track: 0, .. })
        ));
    }

    fn note_keys(timeline: &SseqTimeline) -> Vec<u8> {
        timeline
            .events()
            .iter()
            .filter_map(|event| match event {
                SseqTimelineEvent::Note { key, .. } => Some(*key),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn ignores_unmatched_loop_end() {
        let timeline = run(&[0xFC, 0xFF]).expect("FC sem D4 não repete a trilha");
        // FC sem D4 é ignorado: o único evento é o fim da trilha em FF.
        assert!(matches!(
            timeline.events(),
            [SseqTimelineEvent::TrackEnd { track: 0, .. }]
        ));
    }

    #[test]
    fn comparison_selects_which_guarded_commands_run() {
        let timeline = run(&[
            0xA2, 0x30, 0x64, 0x01, // condição começa falsa
            0xB0, 0x00, 0x07, 0x00, // var0 = 7
            0xB8, 0x00, 0x07, 0x00, // var0 == 7
            0xA2, 0x3C, 0x64, 0x01, // toca
            0xBD, 0x00, 0x07, 0x00, // var0 != 7
            0xA2, 0x40, 0x64, 0x01, // não toca nem avança o relógio
            0x43, 0x64, 0x01, 0xFF,
        ])
        .expect("condições válidas");

        assert_eq!(note_keys(&timeline), [0x3C, 0x43]);
        assert_eq!(timeline.duration_ticks(), 2);
    }

    #[test]
    fn conditional_backward_jump_loops_while_the_condition_holds() {
        let timeline = run(&[
            0xB0, 0x00, 0x00, 0x00, // @0 var0 = 0
            0x3C, 0x64, 0x01, // @4 nota
            0xB1, 0x00, 0x01, 0x00, // @7 var0 += 1
            0xBC, 0x00, 0x04, 0x00, // @11 var0 < 4
            0xA2, 0x94, 0x04, 0x00, 0x00, // @15 se: volta para @4
            0xFF,
        ])
        .expect("laço condicional finito");

        assert_eq!(note_keys(&timeline).len(), 4);
        assert_eq!(timeline.duration_ticks(), 4);
    }

    #[test]
    fn caller_variables_drive_arguments_and_receive_results() {
        let bytes = make_sseq(&[
            0xA1, 0x80, 0x10, // espera var16
            0xA1, 0xC3, 0x01, // transpose = var1
            0xA0, 0x3C, 0x64, 0x02, 0x00, 0x02, 0x00, // duração sorteada em 2..=2
            0xB0, 0x02, 0x2A, 0x00, // var2 = 42
            0xFF,
        ]);
        let sequence = SseqFile::parse(&bytes).expect("SSEQ sintético válido");
        let mut variables = SseqVariables::default();
        variables.set(16, 5);
        variables.set(1, -3);

        let timeline =
            SseqTimeline::run_with_variables(sequence, SseqRunLimits::default(), &mut variables)
                .expect("variáveis do chamador");

        assert!(timeline.events().iter().any(|event| matches!(
            event,
            SseqTimelineEvent::Note {
                tick: 5,
                duration: 2,
                transpose: -3,
                ..
            }
        )));
        assert_eq!(variables.get(2), Some(42));
    }

    #[test]
    fn executes_a_finite_counted_loop_exactly_the_requested_number_of_times() {
        let timeline = run(&[
            0xD4, 0x03, // loop body three times
            0x3C, 0x64, 0x01, // C4, one tick
            0xFC, // loop end
            0xFF,
        ])
        .expect("loop finito");

        let note_ticks: Vec<u64> = timeline
            .events()
            .iter()
            .filter_map(|event| match event {
                SseqTimelineEvent::Note { tick, .. } => Some(*tick),
                _ => None,
            })
            .collect();
        assert_eq!(note_ticks, [0, 1, 2]);
        assert_eq!(timeline.duration_ticks(), 3);
    }

    #[test]
    fn executes_nested_counted_loops_with_independent_counters() {
        let timeline = run(&[
            0xD4, 0x02, // outer loop twice
            0xD4, 0x02, // inner loop twice
            0x3C, 0x64, 0x01, // one note per inner iteration
            0xFC, // inner loop end
            0xFC, // outer loop end
            0xFF,
        ])
        .expect("loops aninhados");

        let note_ticks: Vec<u64> = timeline
            .events()
            .iter()
            .filter_map(|event| match event {
                SseqTimelineEvent::Note { tick, .. } => Some(*tick),
                _ => None,
            })
            .collect();
        assert_eq!(note_ticks, [0, 1, 2, 3]);
        assert_eq!(timeline.duration_ticks(), 4);
    }

    #[test]
    fn infinite_loop_is_stopped_by_the_global_command_budget() {
        let bytes = make_sseq(&[
            0xD4, 0x00, // infinite loop
            0x3C, 0x64, 0x01, 0xFC,
        ]);
        let sequence = SseqFile::parse(&bytes).expect("SSEQ sintético válido");
        let result = SseqTimeline::run(
            sequence,
            SseqRunLimits {
                max_command_steps: 10,
                max_events: 100,
                ..SseqRunLimits::default()
            },
        );

        assert_eq!(
            result,
            Err(SseqTimelineError::CommandLimitExceeded { limit: 10 })
        );
    }

    #[test]
    fn loop_nesting_obeys_its_own_configured_limit() {
        let bytes = make_sseq(&[0xD4, 0x02, 0xFC, 0xFF]);
        let sequence = SseqFile::parse(&bytes).expect("SSEQ sintético válido");
        let result = SseqTimeline::run(
            sequence,
            SseqRunLimits {
                max_loop_depth: 0,
                ..SseqRunLimits::default()
            },
        );

        assert_eq!(
            result,
            Err(SseqTimelineError::LoopStackLimitExceeded { track: 0, limit: 0 })
        );
    }

    #[test]
    fn command_budget_stops_zero_time_control_flow() {
        let bytes = make_sseq(&[0x94, 0x00, 0x00, 0x00]);
        let sequence = SseqFile::parse(&bytes).expect("SSEQ sintético válido");
        let result = SseqTimeline::run(
            sequence,
            SseqRunLimits {
                max_command_steps: 3,
                ..SseqRunLimits::default()
            },
        );

        assert_eq!(
            result,
            Err(SseqTimelineError::CommandLimitExceeded { limit: 3 })
        );
    }
    #[test]
    fn carries_explicit_track_priority_into_notes_without_inventing_a_default() {
        let timeline =
            run(&[0xC6, 0x73, 0x3C, 0x64, 0x01, 0xFF]).expect("prioridade de trilha válida");

        let Some(SseqTimelineEvent::Note { track_priority, .. }) = timeline
            .events()
            .iter()
            .find(|event| matches!(event, SseqTimelineEvent::Note { .. }))
        else {
            panic!("esperava uma nota após o comando Priority");
        };
        assert_eq!(*track_priority, Some(0x73));

        let default_timeline = run(&[0x3C, 0x64, 0x01, 0xFF]).unwrap();
        let Some(SseqTimelineEvent::Note { track_priority, .. }) = default_timeline
            .events()
            .iter()
            .find(|event| matches!(event, SseqTimelineEvent::Note { .. }))
        else {
            panic!("esperava nota sem prioridade explícita");
        };
        assert_eq!(*track_priority, None);
    }

    #[test]
    fn carries_adsr_overrides_into_notes() {
        let timeline = run(&[
            0xD0, 0x50, // attack 80
            0xD1, 0x40, // decay 64
            0xD2, 0x20, // sustain 32
            0xD3, 0xFF, // disable release sentinel
            0x3C, 0x64, 0x01, 0xFF,
        ])
        .expect("overrides ADSR válidos");

        let SseqTimelineEvent::Note { adsr_overrides, .. } = timeline.events()[4] else {
            panic!("esperava nota após os overrides ADSR");
        };
        assert_eq!(adsr_overrides.attack_rate(), Some(80));
        assert_eq!(adsr_overrides.decay_rate(), Some(64));
        assert_eq!(adsr_overrides.sustain_level(), Some(32));
        assert_eq!(adsr_overrides.release_rate(), Some(255));

        let default_timeline = run(&[0x3C, 0x64, 0x01, 0xFF]).unwrap();
        let SseqTimelineEvent::Note { adsr_overrides, .. } = default_timeline.events()[0] else {
            panic!("esperava nota");
        };
        assert_eq!(adsr_overrides, SseqAdsrOverrides::default());
    }

    #[test]
    fn emits_pitch_bend_changes_and_carries_range_into_following_notes() {
        let timeline = run(&[
            0xC4, 0x40, // Pitch bend +64; default range is two semitones
            0x3C, 0x64, 0x03, // C4 keeps the current bend
            0xC5, 0x04, // Expand bend range to four semitones
            0xC4, 0xC0, // Pitch bend -64
            0x40, 0x64, 0x02, // E4 uses the updated bend and range
            0xFF,
        ])
        .expect("sequência com pitch bend");

        let pitch_changes: Vec<(u64, u8, i32)> = timeline
            .events()
            .iter()
            .filter_map(|event| match event {
                SseqTimelineEvent::PitchChange {
                    tick,
                    track,
                    bend_offset_64,
                } => Some((*tick, *track, *bend_offset_64)),
                _ => None,
            })
            .collect();

        assert_eq!(pitch_changes, [(0, 0, 64), (3, 0, 128), (3, 0, -128)]);

        let notes: Vec<(u64, u8, i16, i16)> = timeline
            .events()
            .iter()
            .filter_map(|event| match event {
                SseqTimelineEvent::Note {
                    tick,
                    key,
                    pitch_bend,
                    bend_range,
                    ..
                } => Some((*tick, *key, *pitch_bend, *bend_range)),
                _ => None,
            })
            .collect();

        assert_eq!(notes, [(0, 0x3C, 64, 2), (3, 0x40, -64, 4)]);
    }

    #[test]
    fn pitch_bend_offset_uses_signed_fractional_semitone_units() {
        assert_eq!(pitch_bend_offset_64(0, 2), 0);
        assert_eq!(pitch_bend_offset_64(64, 2), 64);
        assert_eq!(pitch_bend_offset_64(-64, 2), -64);
        assert_eq!(pitch_bend_offset_64(127, 12), 762);
        assert_eq!(pitch_bend_offset_64(-128, 12), -768);
        // O deslocamento aritmético arredonda para baixo, como no driver.
        assert_eq!(pitch_bend_offset_64(-1, 2), -1);
    }
}
