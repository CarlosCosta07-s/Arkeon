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
    DS_AUDIO_CHANNEL_COUNT, DsAudioChannelAllocation, DsAudioChannelAllocator, DsAudioChannelError,
    DsAudioChannelHandle, DsAudioChannelRequest, SdatVoiceHandle,
};
use std::error::Error;
use std::fmt::{self, Display, Formatter};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RegisteredVoice {
    channel_handle: DsAudioChannelHandle,
    owner_id: u64,
    voice_handle: SdatVoiceHandle,
}

/// Resultado de uma reserva no runtime compartilhado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdatAudioRuntimeAllocation {
    /// Canal livre reservado para a nova voz.
    Allocated {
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
    /// O registro interno não correspondia à reserva substituída.
    RegistryDesynchronized { channel: u8 },
}

impl Display for SdatAudioRuntimeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Allocator(error) => write!(formatter, "falha no alocador de áudio: {error}"),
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
            Self::RegistryDesynchronized { .. } => None,
        }
    }
}

impl From<DsAudioChannelError> for SdatAudioRuntimeError {
    fn from(error: DsAudioChannelError) -> Self {
        Self::Allocator(error)
    }
}

/// Estado de propriedade das 16 vozes físicas compartilhadas.
#[derive(Debug, Clone)]
pub struct SdatAudioRuntime {
    allocator: DsAudioChannelAllocator,
    voices: [Option<RegisteredVoice>; DS_AUDIO_CHANNEL_COUNT],
}

impl Default for SdatAudioRuntime {
    fn default() -> Self {
        Self {
            allocator: DsAudioChannelAllocator::new(),
            voices: [None; DS_AUDIO_CHANNEL_COUNT],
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
        let allocation = self
            .allocator
            .allocate(DsAudioChannelRequest { owner_id, priority })?;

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
            if let Some(voice) = *slot {
                if voice.owner_id == owner_id {
                    handles[released] = Some(voice.voice_handle);
                    released += 1;
                    *slot = None;
                }
            }
        }
        self.allocator.release_owner(owner_id);
        (handles, released)
    }

    /// Atualiza a prioridade de uma reserva ainda válida.
    pub fn update_priority(&mut self, channel_handle: DsAudioChannelHandle, priority: u8) -> bool {
        self.allocator.update_priority(channel_handle, priority)
    }
}
