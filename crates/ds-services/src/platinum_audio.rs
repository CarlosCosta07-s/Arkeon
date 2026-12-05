//! Controle determinístico de players/handles para o serviço de áudio de Platinum.
//!
//! Esta camada implementa apenas o plano de controle host. Ela não declara
//! compatibilidade binária NitroSDK nem afirma que o mixer/dispositivo esteja
//! conectado. O dispatcher C/NNS será uma camada posterior sobre estes contratos.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Quantidade fixa de handles persistentes reservados para o runtime do jogo.
pub const PLATINUM_AUDIO_HANDLE_CAPACITY: usize = 32;

/// Quantidade de players de sequência expostos pelo driver de referência.
pub const PLATINUM_AUDIO_PLAYER_COUNT: usize = 16;

/// Modos de mute observados na interface do sequenciador Nitro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum PlatinumAudioMuteMode {
    /// Reprodução normal.
    #[default]
    Off = 0,
    /// Silencia sem interromper a execução da sequência.
    NoStop = 1,
    /// Silencia solicitando release das notas ativas.
    Release = 2,
    /// Interrompe as notas selecionadas.
    Stop = 3,
}

/// Estado de controle host de um player Nitro/NNS.
///
/// Os campos ainda não são aplicados às vozes do mixer até a integração
/// com o dispatcher de áudio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumAudioPlayerState {
    /// Indica se o sequenciador do player está pausado.
    pub paused: bool,
    /// Prioridade usada futuramente pela arbitragem de canais.
    pub priority: u8,
    /// Volume lógico do player (0–127).
    pub volume: u8,
    /// Máscara dos canais físicos que o player pode solicitar.
    pub allocatable_channels: u16,
    /// Máscara das trilhas sujeitas ao modo de mute.
    pub muted_tracks: u32,
    /// Comportamento de mute solicitado pelo jogo.
    pub mute_mode: PlatinumAudioMuteMode,
}

impl Default for PlatinumAudioPlayerState {
    fn default() -> Self {
        Self {
            paused: false,
            priority: 64,
            volume: 127,
            allocatable_channels: u16::MAX,
            muted_tracks: 0,
            mute_mode: PlatinumAudioMuteMode::Off,
        }
    }
}

/// Identificador estável de um handle de sequência.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlatinumAudioHandle(usize, u64);

impl PlatinumAudioHandle {
    /// Índice do handle dentro da tabela fixa.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Estado observável de uma sequência associada a um handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumAudioSequence {
    /// Identificador de sequência dentro do SDAT.
    pub sequence_id: u16,
    /// Número do player SDAT solicitado pelo jogo.
    pub player_no: u8,
    /// Máscara de trilhas habilitadas para a sequência.
    pub track_mask: u16,
    /// Pan solicitado para a sequência, em escala assinada do serviço.
    pub pan: i8,
}

/// Erros do plano de controle de áudio de Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumAudioError {
    /// O serviço ainda não foi inicializado.
    NotInitialized,
    /// O heap lógico de áudio ainda não foi criado.
    HeapUnavailable,
    /// O archive SDAT ainda não foi conectado.
    ArchiveUnavailable,
    /// Não há handle livre.
    HandleCapacityExhausted,
    /// O handle não pertence à tabela atual ou já foi liberado.
    InvalidHandle,
    /// A geração do handle excedeu o limite representável.
    HandleGenerationExhausted,
    /// O número de player está fora do intervalo suportado pelo driver.
    InvalidPlayerNumber,
}

impl Display for PlatinumAudioError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotInitialized => "serviço de áudio não inicializado",
            Self::HeapUnavailable => "heap de áudio indisponível",
            Self::ArchiveUnavailable => "archive SDAT indisponível",
            Self::HandleCapacityExhausted => "capacidade de handles de áudio esgotada",
            Self::InvalidHandle => "handle de áudio inválido ou liberado",
            Self::HandleGenerationExhausted => "geração do handle de áudio esgotada",
            Self::InvalidPlayerNumber => "número de player de áudio inválido",
        })
    }
}

impl Error for PlatinumAudioError {}

/// Estado host determinístico para o ciclo de vida SND de Pokémon Platinum.
///
/// Não realiza I/O, decodificação nem renderização. Os métodos representam
/// transições explícitas que deverão ser chamadas pelo futuro dispatcher NNS.
#[derive(Debug, Clone)]
pub struct PlatinumAudioService {
    initialized: bool,
    heap_ready: bool,
    archive_ready: bool,
    main_ticks: u64,
    handles: [Option<PlatinumAudioSequence>; PLATINUM_AUDIO_HANDLE_CAPACITY],
    generations: [u64; PLATINUM_AUDIO_HANDLE_CAPACITY],
    players: [PlatinumAudioPlayerState; PLATINUM_AUDIO_PLAYER_COUNT],
}

impl Default for PlatinumAudioService {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatinumAudioService {
    /// Cria um serviço desligado, sem heap, archive ou sequências.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            initialized: false,
            heap_ready: false,
            archive_ready: false,
            main_ticks: 0,
            handles: [None; PLATINUM_AUDIO_HANDLE_CAPACITY],
            generations: [0; PLATINUM_AUDIO_HANDLE_CAPACITY],
            players: [PlatinumAudioPlayerState {
                paused: false,
                priority: 64,
                volume: 127,
                allocatable_channels: u16::MAX,
                muted_tracks: 0,
                mute_mode: PlatinumAudioMuteMode::Off,
            }; PLATINUM_AUDIO_PLAYER_COUNT],
        }
    }

    /// Inicializa o serviço. A chamada é idempotente.
    pub fn initialize(&mut self) {
        if !self.initialized {
            self.initialized = true;
        }
    }

    /// Registra que o heap de áudio foi criado pelo gerenciador de memória.
    pub fn set_heap_ready(&mut self, ready: bool) -> Result<(), PlatinumAudioError> {
        self.require_initialized()?;
        if !ready && self.handles.iter().any(Option::is_some) {
            self.stop_all();
        }
        self.heap_ready = ready;
        if !ready {
            self.archive_ready = false;
        }
        Ok(())
    }

    /// Registra a disponibilidade do provider SDAT/NitroFS.
    pub fn set_archive_ready(&mut self, ready: bool) -> Result<(), PlatinumAudioError> {
        self.require_initialized()?;
        if ready && !self.heap_ready {
            return Err(PlatinumAudioError::HeapUnavailable);
        }
        if !ready {
            self.stop_all();
        }
        self.archive_ready = ready;
        Ok(())
    }

    /// Avança um tick do serviço, equivalente ao ponto de integração NNS_SndMain.
    pub fn tick(&mut self) -> Result<u64, PlatinumAudioError> {
        self.require_initialized()?;
        self.main_ticks = self.main_ticks.saturating_add(1);
        Ok(self.main_ticks)
    }

    /// Reserva o primeiro slot livre para uma sequência.
    pub fn start_sequence(
        &mut self,
        sequence_id: u16,
        player_no: u8,
        track_mask: u16,
    ) -> Result<PlatinumAudioHandle, PlatinumAudioError> {
        self.require_archive()?;
        self.player_index(player_no)?;
        let slot = self
            .handles
            .iter_mut()
            .position(|slot| slot.is_none())
            .ok_or(PlatinumAudioError::HandleCapacityExhausted)?;
        let generation = self.generations[slot]
            .checked_add(1)
            .ok_or(PlatinumAudioError::HandleGenerationExhausted)?;
        self.generations[slot] = generation;
        self.handles[slot] = Some(PlatinumAudioSequence {
            sequence_id,
            player_no,
            track_mask,
            pan: 0,
        });
        Ok(PlatinumAudioHandle(slot, generation))
    }

    /// Para a sequência associada ao handle sem liberar o handle lógico.
    pub fn stop_sequence(&mut self, handle: PlatinumAudioHandle) -> Result<(), PlatinumAudioError> {
        let slot = self
            .handles
            .get_mut(handle.0)
            .ok_or(PlatinumAudioError::InvalidHandle)?;
        if self.generations[handle.0] != handle.1 || slot.is_none() {
            return Err(PlatinumAudioError::InvalidHandle);
        }
        *slot = None;
        Ok(())
    }

    /// Para todas as instâncias da sequência SDAT indicada.
    ///
    /// Os handles permanecem válidos como identificadores históricos, mas os
    /// slots liberados podem ser reutilizados com uma nova geração.
    pub fn stop_sequence_by_id(&mut self, sequence_id: u16) -> usize {
        let mut stopped = 0;
        for slot in &mut self.handles {
            if slot.is_some_and(|sequence| sequence.sequence_id == sequence_id) {
                *slot = None;
                stopped += 1;
            }
        }
        stopped
    }

    /// Para todas as sequências atualmente associadas ao player indicado.
    pub fn stop_sequences_by_player(&mut self, player_no: u8) -> usize {
        let mut stopped = 0;
        for slot in &mut self.handles {
            if slot.is_some_and(|sequence| sequence.player_no == player_no) {
                *slot = None;
                stopped += 1;
            }
        }
        stopped
    }

    /// Atualiza a máscara de trilhas habilitadas para uma sequência.
    pub fn set_sequence_track_mask(
        &mut self,
        handle: PlatinumAudioHandle,
        track_mask: u16,
    ) -> Result<(), PlatinumAudioError> {
        if self.generations.get(handle.0).copied() != Some(handle.1) {
            return Err(PlatinumAudioError::InvalidHandle);
        }
        let sequence = self
            .handles
            .get_mut(handle.0)
            .ok_or(PlatinumAudioError::InvalidHandle)?
            .as_mut()
            .ok_or(PlatinumAudioError::InvalidHandle)?;
        sequence.track_mask = track_mask;
        Ok(())
    }

    /// Atualiza o pan da sequência associada ao handle.
    pub fn set_sequence_pan(
        &mut self,
        handle: PlatinumAudioHandle,
        pan: i8,
    ) -> Result<(), PlatinumAudioError> {
        if self.generations.get(handle.0).copied() != Some(handle.1) {
            return Err(PlatinumAudioError::InvalidHandle);
        }
        let sequence = self
            .handles
            .get_mut(handle.0)
            .ok_or(PlatinumAudioError::InvalidHandle)?
            .as_mut()
            .ok_or(PlatinumAudioError::InvalidHandle)?;
        sequence.pan = pan;
        Ok(())
    }

    /// Consulta o estado de controle de um player (0–15).
    pub fn player_state(
        &self,
        player_no: u8,
    ) -> Result<PlatinumAudioPlayerState, PlatinumAudioError> {
        Ok(self.players[self.player_index(player_no)?])
    }

    /// Pausa ou retoma a execução lógica de um player.
    pub fn set_player_paused(
        &mut self,
        player_no: u8,
        paused: bool,
    ) -> Result<(), PlatinumAudioError> {
        let index = self.player_index(player_no)?;
        self.players[index].paused = paused;
        Ok(())
    }

    /// Define a prioridade lógica do player para a futura arbitragem global.
    pub fn set_player_priority(
        &mut self,
        player_no: u8,
        priority: u8,
    ) -> Result<(), PlatinumAudioError> {
        let index = self.player_index(player_no)?;
        self.players[index].priority = priority;
        Ok(())
    }

    /// Define o volume lógico do player no intervalo 0–127.
    pub fn set_player_volume(
        &mut self,
        player_no: u8,
        volume: u8,
    ) -> Result<(), PlatinumAudioError> {
        let index = self.player_index(player_no)?;
        self.players[index].volume = volume.min(127);
        Ok(())
    }

    /// Define a máscara de canais físicos que o player pode alocar.
    pub fn set_player_allocatable_channels(
        &mut self,
        player_no: u8,
        channels: u16,
    ) -> Result<(), PlatinumAudioError> {
        let index = self.player_index(player_no)?;
        self.players[index].allocatable_channels = channels;
        Ok(())
    }

    /// Define quais trilhas recebem o modo de mute solicitado.
    pub fn set_player_mute(
        &mut self,
        player_no: u8,
        tracks: u32,
        mode: PlatinumAudioMuteMode,
    ) -> Result<(), PlatinumAudioError> {
        let index = self.player_index(player_no)?;
        self.players[index].muted_tracks = tracks;
        self.players[index].mute_mode = mode;
        Ok(())
    }

    /// Libera todas as sequências ativas, preservando o serviço inicializado.
    pub fn stop_all(&mut self) {
        self.handles.fill(None);
    }

    /// Consulta a sequência atualmente associada a um handle.
    #[must_use]
    pub fn sequence(&self, handle: PlatinumAudioHandle) -> Option<PlatinumAudioSequence> {
        if self.generations.get(handle.0).copied() != Some(handle.1) {
            return None;
        }
        self.handles.get(handle.0).copied().flatten()
    }

    /// Quantidade de sequências atualmente ativas.
    #[must_use]
    pub fn active_sequence_count(&self) -> usize {
        self.handles.iter().filter(|entry| entry.is_some()).count()
    }

    /// Quantidade de ticks processados pelo serviço.
    #[must_use]
    pub const fn main_ticks(&self) -> u64 {
        self.main_ticks
    }

    /// Indica se o archive está pronto para receber comandos de playback.
    #[must_use]
    pub const fn is_archive_ready(&self) -> bool {
        self.archive_ready
    }

    fn player_index(&self, player_no: u8) -> Result<usize, PlatinumAudioError> {
        let index = usize::from(player_no);
        if index < PLATINUM_AUDIO_PLAYER_COUNT {
            Ok(index)
        } else {
            Err(PlatinumAudioError::InvalidPlayerNumber)
        }
    }

    fn require_initialized(&self) -> Result<(), PlatinumAudioError> {
        if self.initialized {
            Ok(())
        } else {
            Err(PlatinumAudioError::NotInitialized)
        }
    }

    fn require_archive(&self) -> Result<(), PlatinumAudioError> {
        self.require_initialized()?;
        if !self.heap_ready {
            return Err(PlatinumAudioError::HeapUnavailable);
        }
        if !self.archive_ready {
            return Err(PlatinumAudioError::ArchiveUnavailable);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{PlatinumAudioError, PlatinumAudioService};

    fn ready_service() -> PlatinumAudioService {
        let mut service = PlatinumAudioService::new();
        service.initialize();
        service.set_heap_ready(true).unwrap();
        service.set_archive_ready(true).unwrap();
        service
    }

    #[test]
    fn playback_requires_initialized_heap_and_archive() {
        let mut service = PlatinumAudioService::new();
        assert_eq!(service.tick(), Err(PlatinumAudioError::NotInitialized));
        service.initialize();
        assert_eq!(
            service.start_sequence(1, 0, u16::MAX),
            Err(PlatinumAudioError::HeapUnavailable)
        );
        service.set_heap_ready(true).unwrap();
        assert_eq!(
            service.start_sequence(1, 0, u16::MAX),
            Err(PlatinumAudioError::ArchiveUnavailable)
        );
    }

    #[test]
    fn sequence_handle_lifecycle_is_explicit() {
        let mut service = ready_service();
        let handle = service.start_sequence(42, 2, 0x00ff).unwrap();
        assert_eq!(service.active_sequence_count(), 1);
        assert_eq!(service.sequence(handle).unwrap().sequence_id, 42);
        service.set_sequence_pan(handle, -24).unwrap();
        assert_eq!(service.sequence(handle).unwrap().pan, -24);
        service.stop_sequence(handle).unwrap();
        assert_eq!(service.active_sequence_count(), 0);
        assert_eq!(
            service.set_sequence_pan(handle, 0),
            Err(PlatinumAudioError::InvalidHandle)
        );
        let replacement = service.start_sequence(43, 2, 0x00ff).unwrap();
        assert_eq!(replacement.index(), handle.index());
        assert!(service.sequence(handle).is_none());
        assert_eq!(
            service.stop_sequence(handle),
            Err(PlatinumAudioError::InvalidHandle)
        );
    }

    #[test]
    fn stop_by_sequence_and_player_only_affects_matching_entries() {
        let mut service = ready_service();
        let first = service.start_sequence(10, 1, u16::MAX).unwrap();
        let second = service.start_sequence(10, 2, u16::MAX).unwrap();
        let third = service.start_sequence(11, 2, u16::MAX).unwrap();

        assert_eq!(service.stop_sequence_by_id(10), 2);
        assert!(service.sequence(first).is_none());
        assert!(service.sequence(second).is_none());
        assert!(service.sequence(third).is_some());

        let fourth = service.start_sequence(12, 2, u16::MAX).unwrap();
        assert_eq!(service.stop_sequences_by_player(2), 2);
        assert!(service.sequence(third).is_none());
        assert!(service.sequence(fourth).is_none());
        assert_eq!(service.active_sequence_count(), 0);
    }

    #[test]
    fn bulk_stop_invalidates_old_handle_after_slot_reuse() {
        let mut service = ready_service();
        let old = service.start_sequence(77, 3, u16::MAX).unwrap();

        assert_eq!(service.stop_sequence_by_id(77), 1);

        let replacement = service.start_sequence(78, 3, u16::MAX).unwrap();
        assert_eq!(replacement.index(), old.index());
        assert!(service.sequence(old).is_none());
        assert!(service.sequence(replacement).is_some());
        assert_eq!(
            service.set_sequence_track_mask(old, 0),
            Err(PlatinumAudioError::InvalidHandle)
        );
        assert_eq!(
            service.set_sequence_pan(old, 10),
            Err(PlatinumAudioError::InvalidHandle)
        );
    }

    #[test]
    fn player_stop_invalidates_only_handles_for_that_player() {
        let mut service = ready_service();
        let stopped = service.start_sequence(90, 4, u16::MAX).unwrap();
        let kept = service.start_sequence(91, 5, u16::MAX).unwrap();

        assert_eq!(service.stop_sequences_by_player(4), 1);
        assert!(service.sequence(stopped).is_none());
        assert!(service.sequence(kept).is_some());
        assert_eq!(service.active_sequence_count(), 1);
    }

    #[test]
    fn track_mask_can_be_updated_without_replacing_handle() {
        let mut service = ready_service();
        let handle = service.start_sequence(65_535, 0, 0x0001).unwrap();
        service.set_sequence_track_mask(handle, 0x00f0).unwrap();
        assert_eq!(service.sequence(handle).unwrap().track_mask, 0x00f0);
    }

    #[test]
    fn archive_shutdown_stops_active_sequences() {
        let mut service = ready_service();
        service.start_sequence(7, 0, u16::MAX).unwrap();
        service.set_archive_ready(false).unwrap();
        assert_eq!(service.active_sequence_count(), 0);
        assert!(!service.is_archive_ready());
    }

    #[test]
    fn player_controls_are_independent_and_validate_player_numbers() {
        use super::{PLATINUM_AUDIO_PLAYER_COUNT, PlatinumAudioMuteMode};

        let mut service = ready_service();
        service.set_player_paused(2, true).unwrap();
        service.set_player_priority(2, 91).unwrap();
        service.set_player_volume(2, 140).unwrap();
        service.set_player_allocatable_channels(2, 0x00f0).unwrap();
        service
            .set_player_mute(2, 0x0000_0003, PlatinumAudioMuteMode::Release)
            .unwrap();

        let state = service.player_state(2).unwrap();
        assert!(state.paused);
        assert_eq!(state.priority, 91);
        assert_eq!(state.volume, 127);
        assert_eq!(state.allocatable_channels, 0x00f0);
        assert_eq!(state.muted_tracks, 0x0000_0003);
        assert_eq!(state.mute_mode, PlatinumAudioMuteMode::Release);
        assert_eq!(service.player_state(1).unwrap(), Default::default());
        assert_eq!(
            service.player_state(PLATINUM_AUDIO_PLAYER_COUNT as u8),
            Err(PlatinumAudioError::InvalidPlayerNumber)
        );
        assert_eq!(
            service.set_player_paused(255, true),
            Err(PlatinumAudioError::InvalidPlayerNumber)
        );
    }

    #[test]
    fn tick_counter_saturates_and_is_deterministic() {
        let mut service = ready_service();
        assert_eq!(service.tick().unwrap(), 1);
        assert_eq!(service.tick().unwrap(), 2);
        assert_eq!(service.main_ticks(), 2);
    }
}
