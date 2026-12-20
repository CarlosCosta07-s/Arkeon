//! Registro de vozes associado ao alocador global de canais DS.
//!
//! O runtime mantém a identidade da voz concreta de cada reserva. Ao ocorrer
//! roubo de canal, o chamador recebe o owner e o handle antigo para interromper
//! a voz no player correspondente antes de continuar o ciclo de áudio.
//!
//! Este componente não agenda eventos SSEQ, não chama o mixer e não escolhe a
//! prioridade Nitro/NNS. A política numérica do alocador continua provisória
//! até ser validada contra Pokémon Platinum.

use crate::{
    DS_AUDIO_CHANNEL_COUNT, DsAudioChannelAllocation, DsAudioChannelAllocator, DsAudioChannelClass,
    DsAudioChannelError, DsAudioChannelHandle, DsAudioChannelRequest, SdatTrackHandle,
    SdatTrackPool, SdatTrackPoolError, SdatVoiceHandle,
};
use std::error::Error;
use std::fmt::{self, Display, Formatter};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RegisteredVoice {
    channel_handle: DsAudioChannelHandle,
    owner_id: u64,
    voice_handle: SdatVoiceHandle,
}

/// Referência de uma voz removida por bloqueio ou parada de canais.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SdatRuntimeVoiceReference {
    /// Reserva física invalidada.
    pub channel_handle: DsAudioChannelHandle,
    /// Instância de sequência proprietária.
    pub owner_id: u64,
    /// Voz local a interromper no mixer proprietário.
    pub voice_handle: SdatVoiceHandle,
}

/// Resultado de uma reserva no runtime compartilhado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdatAudioRuntimeAllocation {
    /// Canal livre reservado para a nova voz.
    Allocated {
        /// Identidade geracional da reserva física criada.
        channel_handle: DsAudioChannelHandle,
    },
    /// Canal reservado após invalidar uma voz anterior.
    Stolen {
        /// Identidade da nova reserva.
        channel_handle: DsAudioChannelHandle,
        /// Player que perdeu o canal.
        previous_owner_id: u64,
        /// Handle que deve ser interrompido no player anterior.
        previous_voice_handle: SdatVoiceHandle,
        /// Reserva antiga, agora obsoleta.
        previous_channel_handle: DsAudioChannelHandle,
    },
    /// Nenhum canal pôde ser reservado.
    Rejected,
}

/// Erros do registro compartilhado de vozes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdatAudioRuntimeError {
    /// O alocador global não conseguiu avançar seus contadores.
    Allocator(DsAudioChannelError),
    /// Falha ao reservar ou liberar uma trilha SSEQ compartilhada.
    TrackPool(SdatTrackPoolError),
    /// O registro interno não correspondia à reserva substituída.
    RegistryDesynchronized {
        /// Índice do canal físico cujo registro divergiu do alocador.
        channel: u8,
    },
}

impl Display for SdatAudioRuntimeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Allocator(error) => write!(formatter, "falha no alocador de áudio: {error}"),
            Self::TrackPool(error) => write!(formatter, "falha no pool de trilhas SSEQ: {error}"),
            Self::RegistryDesynchronized { channel } => write!(
                formatter,
                "registro de voz do canal físico {channel} está dessincronizado"
            ),
        }
    }
}

impl Error for SdatAudioRuntimeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Allocator(error) => Some(error),
            Self::TrackPool(error) => Some(error),
            Self::RegistryDesynchronized { .. } => None,
        }
    }
}

impl From<DsAudioChannelError> for SdatAudioRuntimeError {
    fn from(error: DsAudioChannelError) -> Self {
        Self::Allocator(error)
    }
}

impl From<SdatTrackPoolError> for SdatAudioRuntimeError {
    fn from(error: SdatTrackPoolError) -> Self {
        Self::TrackPool(error)
    }
}

/// Estado de propriedade das 16 vozes físicas compartilhadas.
#[derive(Debug, Clone)]
pub struct SdatAudioRuntime {
    allocator: DsAudioChannelAllocator,
    voices: [Option<RegisteredVoice>; DS_AUDIO_CHANNEL_COUNT],
    tracks: SdatTrackPool,
}

impl Default for SdatAudioRuntime {
    fn default() -> Self {
        Self {
            allocator: DsAudioChannelAllocator::new(),
            voices: [None; DS_AUDIO_CHANNEL_COUNT],
            tracks: SdatTrackPool::new(),
        }
    }
}

impl SdatAudioRuntime {
    /// Cria um runtime sem canais reservados.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Quantidade de canais físicos atualmente registrados.
    #[must_use]
    pub fn occupied_count(&self) -> usize {
        self.allocator.occupied_count()
    }

    /// Máscara dos canais físicos atualmente registrados.
    #[must_use]
    pub fn occupied_mask(&self) -> u16 {
        self.allocator.occupied_mask()
    }

    /// Quantidade de trilhas SSEQ compartilhadas atualmente reservadas.
    #[must_use]
    pub fn occupied_track_count(&self) -> usize {
        self.tracks.occupied_count()
    }

    /// Máscara dos 32 slots de trilha SSEQ ocupados.
    #[must_use]
    pub fn occupied_track_mask(&self) -> u32 {
        self.tracks.occupied_mask()
    }

    /// Reserva um índice de trilha para uma instância de sequência.
    ///
    /// O owner deve ser um identificador estável e exclusivo da instância,
    /// não apenas o número reutilizável do player.
    ///
    /// # Errors
    ///
    /// Retorna erro para índices inválidos, duplicidade, pool cheio ou
    /// esgotamento da geração dos handles.
    pub fn reserve_track(
        &mut self,
        owner_id: u64,
        track_no: u8,
    ) -> Result<SdatTrackHandle, SdatAudioRuntimeError> {
        Ok(self.tracks.reserve(owner_id, track_no)?)
    }

    /// Reserva atomicamente as trilhas indicadas por uma máscara SSEQ de 16 bits.
    ///
    /// Cada bit representa um índice de trilha da sequência. Em caso de falha,
    /// somente as reservas criadas por esta chamada são revertidas; reservas
    /// anteriores do mesmo owner permanecem intactas.
    ///
    /// # Errors
    ///
    /// Retorna o erro original do pool se a capacidade for insuficiente ou se
    /// uma trilha já estiver reservada pelo owner.
    pub fn reserve_track_mask(
        &mut self,
        owner_id: u64,
        track_mask: u16,
    ) -> Result<[Option<SdatTrackHandle>; 16], SdatAudioRuntimeError> {
        let mut handles = [None; 16];
        for track_no in 0..16_u8 {
            if track_mask & (1_u16 << track_no) == 0 {
                continue;
            }
            match self.tracks.reserve(owner_id, track_no) {
                Ok(handle) => handles[usize::from(track_no)] = Some(handle),
                Err(error) => {
                    for handle in handles.iter().flatten().copied() {
                        self.tracks.release(handle);
                    }
                    return Err(SdatAudioRuntimeError::TrackPool(error));
                }
            }
        }
        Ok(handles)
    }

    /// Libera uma trilha se o handle ainda representar sua reserva atual.
    pub fn release_track(&mut self, handle: SdatTrackHandle) -> bool {
        self.tracks.release(handle)
    }

    /// Libera todas as trilhas de uma instância de sequência.
    pub fn release_tracks_for_owner(&mut self, owner_id: u64) -> usize {
        self.tracks.release_owner(owner_id)
    }

    /// Consulta o owner e o handle local da voz em um canal físico.
    #[must_use]
    pub fn voice_on_channel(&self, channel: usize) -> Option<(u64, SdatVoiceHandle)> {
        self.voices
            .get(channel)
            .copied()
            .flatten()
            .map(|voice| (voice.owner_id, voice.voice_handle))
    }

    /// Reserva um canal e registra o handle concreto da voz do player.
    ///
    /// Em caso de roubo, o chamador deve interromper imediatamente o handle
    /// anterior no player correspondente antes de renderizar o próximo bloco.
    ///
    /// # Errors
    ///
    /// Retorna erro se os contadores do alocador esgotarem ou se o registro
    /// interno não corresponder à reserva que foi substituída.
    pub fn reserve_voice(
        &mut self,
        owner_id: u64,
        priority: u8,
        voice_handle: SdatVoiceHandle,
    ) -> Result<SdatAudioRuntimeAllocation, SdatAudioRuntimeError> {
        self.reserve_voice_with_mask(owner_id, priority, u16::MAX, voice_handle)
    }

    /// Reserva uma voz respeitando a máscara de canais permitidos do player.
    pub fn reserve_voice_with_mask(
        &mut self,
        owner_id: u64,
        priority: u8,
        allowed_channels: u16,
        voice_handle: SdatVoiceHandle,
    ) -> Result<SdatAudioRuntimeAllocation, SdatAudioRuntimeError> {
        self.reserve_voice_for_class(
            owner_id,
            priority,
            DsAudioChannelClass::Pcm,
            0,
            allowed_channels,
            voice_handle,
        )
    }

    /// Reserva uma voz respeitando sua classe física, nível e máscara.
    pub fn reserve_voice_for_class(
        &mut self,
        owner_id: u64,
        priority: u8,
        class: DsAudioChannelClass,
        channel_level: i32,
        allowed_channels: u16,
        voice_handle: SdatVoiceHandle,
    ) -> Result<SdatAudioRuntimeAllocation, SdatAudioRuntimeError> {
        let allocation = self.allocator.allocate_for_voice(
            DsAudioChannelRequest { owner_id, priority },
            class,
            channel_level,
            allowed_channels,
        )?;

        match allocation {
            DsAudioChannelAllocation::Rejected => Ok(SdatAudioRuntimeAllocation::Rejected),
            DsAudioChannelAllocation::Allocated(channel_handle) => {
                let channel = usize::from(channel_handle.channel());
                self.voices[channel] = Some(RegisteredVoice {
                    channel_handle,
                    owner_id,
                    voice_handle,
                });
                Ok(SdatAudioRuntimeAllocation::Allocated { channel_handle })
            }
            DsAudioChannelAllocation::Stolen {
                handle: channel_handle,
                previous_owner_id,
                previous_handle: previous_channel_handle,
            } => {
                let channel = usize::from(channel_handle.channel());
                let Some(previous) = self.voices[channel].take() else {
                    return Err(SdatAudioRuntimeError::RegistryDesynchronized {
                        channel: channel_handle.channel(),
                    });
                };
                if previous.channel_handle != previous_channel_handle
                    || previous.owner_id != previous_owner_id
                {
                    self.voices[channel] = Some(previous);
                    return Err(SdatAudioRuntimeError::RegistryDesynchronized {
                        channel: channel_handle.channel(),
                    });
                }
                self.voices[channel] = Some(RegisteredVoice {
                    channel_handle,
                    owner_id,
                    voice_handle,
                });
                Ok(SdatAudioRuntimeAllocation::Stolen {
                    channel_handle,
                    previous_owner_id,
                    previous_voice_handle: previous.voice_handle,
                    previous_channel_handle,
                })
            }
        }
    }

    /// Consulta a prioridade numérica de uma reserva global válida.
    #[must_use]
    pub fn voice_priority(&self, channel_handle: DsAudioChannelHandle) -> Option<u8> {
        self.allocator.priority(channel_handle)
    }

    /// Atualiza o nível usado no desempate da reserva.
    pub fn update_voice_channel_level(
        &mut self,
        channel_handle: DsAudioChannelHandle,
        channel_level: i32,
    ) -> bool {
        self.allocator
            .update_channel_level(channel_handle, channel_level)
    }

    /// Máscara de canais bloqueados globalmente.
    #[must_use]
    pub fn locked_channels(&self) -> u16 {
        self.allocator.locked_channels()
    }

    /// Bloqueia canais, remove suas vozes atuais e devolve os mixers afetados.
    pub fn lock_channels(
        &mut self,
        channels: u16,
    ) -> (
        [Option<SdatRuntimeVoiceReference>; DS_AUDIO_CHANNEL_COUNT],
        usize,
    ) {
        self.allocator
            .set_locked_channels(self.allocator.locked_channels() | channels);
        self.take_channels(channels)
    }

    /// Libera bloqueios sem recriar vozes interrompidas anteriormente.
    pub fn unlock_channels(&mut self, channels: u16) {
        self.allocator
            .set_locked_channels(self.allocator.locked_channels() & !channels);
    }

    /// Interrompe canais selecionados que não estejam bloqueados.
    pub fn stop_unlocked_channels(
        &mut self,
        channels: u16,
    ) -> (
        [Option<SdatRuntimeVoiceReference>; DS_AUDIO_CHANNEL_COUNT],
        usize,
    ) {
        let eligible = channels & !self.allocator.locked_channels();
        self.take_channels(eligible)
    }

    fn take_channels(
        &mut self,
        channels: u16,
    ) -> (
        [Option<SdatRuntimeVoiceReference>; DS_AUDIO_CHANNEL_COUNT],
        usize,
    ) {
        let mut removed = [None; DS_AUDIO_CHANNEL_COUNT];
        let mut count = 0;
        for (channel, slot) in self.voices.iter_mut().enumerate() {
            if channels & (1_u16 << channel) == 0 {
                continue;
            }
            if let Some(registered) = slot.take() {
                self.allocator.release(registered.channel_handle);
                removed[channel] = Some(SdatRuntimeVoiceReference {
                    channel_handle: registered.channel_handle,
                    owner_id: registered.owner_id,
                    voice_handle: registered.voice_handle,
                });
                count += 1;
            }
        }
        (removed, count)
    }

    /// Marca uma voz como em release para que ela seja preferida no próximo roubo.
    pub fn mark_voice_releasing(&mut self, channel_handle: DsAudioChannelHandle) -> bool {
        self.allocator.mark_releasing(channel_handle)
    }

    /// Consulta o estado de release de uma reserva global válida.
    #[must_use]
    pub fn voice_is_releasing(&self, channel_handle: DsAudioChannelHandle) -> Option<bool> {
        self.allocator.is_releasing(channel_handle)
    }

    /// Libera uma voz somente se a reserva ainda for a mesma geração.
    pub fn release_voice(&mut self, channel_handle: DsAudioChannelHandle) -> bool {
        let channel = usize::from(channel_handle.channel());
        let Some(registered) = self.voices.get(channel).copied().flatten() else {
            return false;
        };
        if registered.channel_handle != channel_handle || !self.allocator.release(channel_handle) {
            return false;
        }
        self.voices[channel] = None;
        true
    }

    /// Libera todas as vozes de um player e retorna seus handles locais.
    ///
    /// O chamador deve parar essas vozes no respectivo player antes de
    /// descartá-lo. O array fixo evita alocação nesta operação.
    pub fn release_owner(
        &mut self,
        owner_id: u64,
    ) -> ([Option<SdatVoiceHandle>; DS_AUDIO_CHANNEL_COUNT], usize) {
        let mut handles = [None; DS_AUDIO_CHANNEL_COUNT];
        let mut released = 0;
        for slot in &mut self.voices {
            if let Some(voice) = *slot
                && voice.owner_id == owner_id
            {
                handles[released] = Some(voice.voice_handle);
                released += 1;
                *slot = None;
            }
        }
        self.allocator.release_owner(owner_id);
        (handles, released)
    }

    /// Encerra todos os recursos compartilhados de uma instância de sequência.
    ///
    /// Libera canais físicos e trilhas SSEQ pertencentes ao owner e devolve os
    /// handles locais das vozes que o chamador ainda precisa interromper no
    /// respectivo mixer. A operação usa somente arrays fixos e não aloca.
    ///
    /// O owner deve identificar uma instância de sequência, nunca somente um
    /// número de player reutilizável.
    pub fn release_sequence_owner(
        &mut self,
        owner_id: u64,
    ) -> (
        [Option<SdatVoiceHandle>; DS_AUDIO_CHANNEL_COUNT],
        usize,
        usize,
    ) {
        let (voices, voice_count) = self.release_owner(owner_id);
        let released_tracks = self.release_tracks_for_owner(owner_id);
        (voices, voice_count, released_tracks)
    }

    /// Atualiza a prioridade de uma reserva ainda válida.
    pub fn update_priority(&mut self, channel_handle: DsAudioChannelHandle, priority: u8) -> bool {
        self.allocator.update_priority(channel_handle, priority)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SdatVoiceHandle;

    fn voice(value: u64) -> SdatVoiceHandle {
        SdatVoiceHandle::for_test(value)
    }

    fn channel(result: SdatAudioRuntimeAllocation) -> DsAudioChannelHandle {
        match result {
            SdatAudioRuntimeAllocation::Allocated { channel_handle }
            | SdatAudioRuntimeAllocation::Stolen { channel_handle, .. } => channel_handle,
            SdatAudioRuntimeAllocation::Rejected => panic!("reserva esperada"),
        }
    }

    #[test]
    fn registers_a_voice_on_a_free_physical_channel() {
        let mut runtime = SdatAudioRuntime::new();
        let voice_handle = voice(1);
        let handle = channel(runtime.reserve_voice(7, 10, voice_handle).unwrap());

        assert_eq!(handle.channel(), 0);
        assert_eq!(runtime.voice_on_channel(0), Some((7, voice_handle)));
        assert_eq!(runtime.occupied_count(), 1);
        assert_eq!(runtime.occupied_mask(), 1);
    }

    #[test]
    fn stealing_returns_the_previous_player_and_voice_identity() {
        let mut runtime = SdatAudioRuntime::new();
        let mut old_handles = Vec::new();
        for owner in 0..DS_AUDIO_CHANNEL_COUNT as u64 {
            old_handles.push(channel(
                runtime
                    .reserve_voice(owner, 10, voice(owner + 100))
                    .unwrap(),
            ));
        }

        let replacement = runtime.reserve_voice(99, 11, voice(999)).unwrap();
        let SdatAudioRuntimeAllocation::Stolen {
            channel_handle,
            previous_owner_id,
            previous_voice_handle,
            previous_channel_handle,
        } = replacement
        else {
            panic!("a reserva deveria roubar o canal de menor prioridade");
        };

        assert_eq!(previous_owner_id, 0);
        assert_eq!(previous_voice_handle, voice(100));
        assert_eq!(previous_channel_handle, old_handles[0]);
        assert_eq!(runtime.voice_on_channel(0), Some((99, voice(999))));
        assert_eq!(runtime.occupied_count(), DS_AUDIO_CHANNEL_COUNT);
        assert_ne!(channel_handle, previous_channel_handle);
    }

    #[test]
    fn stale_channel_handle_cannot_release_a_replacement_voice() {
        let mut runtime = SdatAudioRuntime::new();
        let mut original_handles = Vec::new();
        for owner in 0..DS_AUDIO_CHANNEL_COUNT as u64 {
            original_handles.push(channel(
                runtime
                    .reserve_voice(owner, 10, voice(owner + 100))
                    .unwrap(),
            ));
        }

        let new = channel(runtime.reserve_voice(99, 11, voice(999)).unwrap());
        let old = original_handles[0];

        assert_eq!(old.channel(), new.channel());
        assert!(!runtime.release_voice(old));
        assert_eq!(runtime.voice_on_channel(0), Some((99, voice(999))));
        assert!(runtime.release_voice(new));
        assert_eq!(runtime.occupied_count(), DS_AUDIO_CHANNEL_COUNT - 1);
    }

    #[test]
    fn release_owner_returns_only_that_players_voice_handles() {
        let mut runtime = SdatAudioRuntime::new();
        runtime.reserve_voice(1, 10, voice(11)).unwrap();
        runtime.reserve_voice(2, 10, voice(22)).unwrap();
        runtime.reserve_voice(1, 10, voice(12)).unwrap();

        let (handles, released) = runtime.release_owner(1);
        assert_eq!(released, 2);
        assert_eq!(handles[0], Some(voice(11)));
        assert_eq!(handles[1], Some(voice(12)));
        assert_eq!(runtime.voice_on_channel(0), None);
        assert_eq!(runtime.voice_on_channel(2), Some((2, voice(22))));
        assert_eq!(runtime.occupied_count(), 1);
    }

    #[test]
    fn release_sequence_owner_cleans_channels_and_tracks_together() {
        let mut runtime = SdatAudioRuntime::new();
        let first_track = runtime.reserve_track(7, 0).unwrap();
        runtime.reserve_track(7, 3).unwrap();
        runtime.reserve_track(8, 0).unwrap();
        runtime.reserve_voice(7, 10, voice(70)).unwrap();
        runtime.reserve_voice(8, 10, voice(80)).unwrap();

        let (voices, voice_count, track_count) = runtime.release_sequence_owner(7);

        assert_eq!(voice_count, 1);
        assert_eq!(voices[0], Some(voice(70)));
        assert_eq!(track_count, 2);
        assert_eq!(runtime.occupied_count(), 1);
        assert_eq!(runtime.occupied_track_count(), 1);
        assert_eq!(runtime.voice_on_channel(0), None);
        assert_eq!(runtime.voice_on_channel(2), Some((8, voice(80))));
        assert!(!runtime.release_track(first_track));
    }

    #[test]
    fn shared_track_pool_is_owned_by_the_audio_runtime() {
        let mut runtime = SdatAudioRuntime::new();
        let first = runtime.reserve_track(100, 0).unwrap();
        let second = runtime.reserve_track(101, 0).unwrap();
        let third = runtime.reserve_track(100, 1).unwrap();

        assert_eq!(runtime.occupied_track_count(), 3);
        assert_eq!(runtime.occupied_track_mask(), 0b111);
        assert!(runtime.release_track(first));
        assert!(!runtime.release_track(first));
        assert_eq!(runtime.release_tracks_for_owner(100), 1);
        assert_eq!(runtime.occupied_track_count(), 1);
        assert_eq!(runtime.occupied_track_mask(), 0b010);
        assert!(!runtime.release_track(third));
        assert_eq!(runtime.tracks.track(second), Some((101, 0)));
    }

    #[test]
    fn track_mask_reservation_is_atomic_when_capacity_runs_out() {
        let mut runtime = SdatAudioRuntime::new();
        for owner in 0..2_u64 {
            for track in 0..16_u8 {
                runtime.reserve_track(owner, track).unwrap();
            }
        }
        runtime.release_tracks_for_owner(1);
        for track in 0..15_u8 {
            runtime.reserve_track(2, track).unwrap();
        }

        let result = runtime.reserve_track_mask(3, 0b11);
        assert!(matches!(
            result,
            Err(SdatAudioRuntimeError::TrackPool(
                SdatTrackPoolError::CapacityExhausted
            ))
        ));
        assert_eq!(runtime.occupied_track_count(), 31);
        assert_eq!(runtime.occupied_track_mask(), u32::MAX >> 1);
    }

    #[test]
    fn track_mask_reservation_returns_handles_by_sseq_track_number() {
        let mut runtime = SdatAudioRuntime::new();
        let handles = runtime.reserve_track_mask(42, 0b1001_0010).unwrap();

        assert!(handles[0].is_none());
        assert!(handles[1].is_some());
        assert!(handles[4].is_some());
        assert!(handles[7].is_some());
        assert_eq!(runtime.occupied_track_count(), 3);
    }

    #[test]
    fn track_pool_errors_are_preserved_by_audio_runtime() {
        let mut runtime = SdatAudioRuntime::new();
        for owner in 0..2_u64 {
            for track in 0..16_u8 {
                runtime.reserve_track(owner, track).unwrap();
            }
        }
        assert!(matches!(
            runtime.reserve_track(3, 0),
            Err(SdatAudioRuntimeError::TrackPool(
                SdatTrackPoolError::CapacityExhausted
            ))
        ));
    }

    #[test]
    fn priority_update_keeps_the_channel_handle_and_voice() {
        let mut runtime = SdatAudioRuntime::new();
        let voice_handle = voice(44);
        let handle = channel(runtime.reserve_voice(4, 1, voice_handle).unwrap());

        assert!(runtime.update_priority(handle, 99));
        assert_eq!(runtime.voice_on_channel(0), Some((4, voice_handle)));
        assert!(runtime.release_voice(handle));
    }
}
