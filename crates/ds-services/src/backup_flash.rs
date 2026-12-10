//! Dispositivo host de memória backup flash usado pelo CARD do NitroSDK.
//!
//! Esta camada representa apenas o chip de backup. Não é o cartão-ROM/NitroFS,
//! não persiste sozinha em disco e ainda não está conectada aos exports C CARD_*.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::ops::Range;
use std::sync::Mutex;

/// Capacidade de um chip de backup flash de 2 Mbit (256 KiB).
pub const BACKUP_FLASH_2MBIT_BYTES: usize = 256 * 1024;
/// Capacidade de um chip de backup flash de 4 Mbit (512 KiB).
pub const BACKUP_FLASH_4MBIT_BYTES: usize = 512 * 1024;
/// Valor de cada byte após o apagamento de um chip flash.
pub const BACKUP_FLASH_ERASED_VALUE: u8 = 0xFF;

/// Tipos de memória backup flash aceitos pelo backend Nitro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupFlashType {
    /// Flash com capacidade de 2 Mbit (256 KiB).
    Flash2Mbit,
    /// Flash com capacidade de 4 Mbit (512 KiB).
    Flash4Mbit,
}

impl BackupFlashType {
    /// Retorna a capacidade física representada por este tipo, em bytes.
    #[must_use]
    pub const fn capacity_bytes(self) -> usize {
        match self {
            Self::Flash2Mbit => BACKUP_FLASH_2MBIT_BYTES,
            Self::Flash4Mbit => BACKUP_FLASH_4MBIT_BYTES,
        }
    }
}

/// Falhas ao identificar, bloquear ou acessar o dispositivo backup flash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupFlashError {
    /// Outro proprietário já mantém o dispositivo bloqueado.
    Busy {
        /// Identificador do proprietário atual.
        owner_id: u32,
    },
    /// O dispositivo não está bloqueado por nenhum proprietário.
    NotLocked,
    /// A operação foi solicitada por um proprietário diferente do atual.
    WrongOwner {
        /// Identificador do proprietário solicitado.
        requested_owner_id: u32,
        /// Identificador do proprietário que mantém o bloqueio.
        current_owner_id: u32,
    },
    /// A faixa solicitada excede a capacidade física do chip.
    OutOfBounds {
        /// Endereço inicial solicitado.
        address: u32,
        /// Número de bytes solicitados.
        access_size: usize,
        /// Capacidade total do chip.
        capacity: usize,
    },
    /// A imagem carregada não possui exatamente a capacidade do chip.
    ImageLengthMismatch {
        /// Tamanho da imagem fornecida.
        actual: usize,
        /// Tamanho exigido pelo tipo de flash.
        expected: usize,
    },
    /// A verificação posterior à gravação não encontrou os bytes esperados.
    VerifyFailed,
    /// O mutex interno foi envenenado após um panic.
    LockPoisoned,
}

impl Display for BackupFlashError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy { owner_id } => {
                write!(
                    formatter,
                    "backup flash já está bloqueado pelo proprietário {owner_id}"
                )
            }
            Self::NotLocked => formatter.write_str("backup flash não está bloqueado"),
            Self::WrongOwner {
                requested_owner_id,
                current_owner_id,
            } => write!(
                formatter,
                "proprietário {requested_owner_id} não possui o bloqueio backup flash (dono: {current_owner_id})"
            ),
            Self::OutOfBounds {
                address,
                access_size,
                capacity,
            } => write!(
                formatter,
                "acesso backup flash [{address:#X}, +{access_size}) excede {capacity} bytes"
            ),
            Self::ImageLengthMismatch { actual, expected } => write!(
                formatter,
                "imagem backup flash tem {actual} bytes; o tipo exige exatamente {expected}"
            ),
            Self::VerifyFailed => {
                formatter.write_str("verificação da gravação backup flash falhou")
            }
            Self::LockPoisoned => formatter.write_str("mutex do backup flash foi envenenado"),
        }
    }
}

impl Error for BackupFlashError {}

#[derive(Debug)]
struct BackupFlashState {
    image: Vec<u8>,
    lock_owner: Option<u32>,
}

/// Chip backup flash host com tamanho Nitro e bloqueio explícito por proprietário.
///
/// O estado inicia apagado (0xFF) ou pode ser carregado de uma imagem completa.
/// As operações de leitura e gravação exigem que o chamador mantenha o bloqueio
/// com o mesmo identificador até concluir sua transação.
#[derive(Debug)]
pub struct BackupFlashDevice {
    flash_type: BackupFlashType,
    state: Mutex<BackupFlashState>,
}

impl BackupFlashDevice {
    /// Cria um chip apagado, com cada byte definido como 0xFF.
    #[must_use]
    pub fn new_erased(flash_type: BackupFlashType) -> Self {
        Self {
            flash_type,
            state: Mutex::new(BackupFlashState {
                image: vec![BACKUP_FLASH_ERASED_VALUE; flash_type.capacity_bytes()],
                lock_owner: None,
            }),
        }
    }

    /// Cria um chip a partir de uma imagem que deve ter o tamanho físico exato.
    pub fn from_image(
        flash_type: BackupFlashType,
        image: Vec<u8>,
    ) -> Result<Self, BackupFlashError> {
        let expected = flash_type.capacity_bytes();
        if image.len() != expected {
            return Err(BackupFlashError::ImageLengthMismatch {
                actual: image.len(),
                expected,
            });
        }

        Ok(Self {
            flash_type,
            state: Mutex::new(BackupFlashState {
                image,
                lock_owner: None,
            }),
        })
    }

    /// Tipo físico do chip.
    #[must_use]
    pub const fn flash_type(&self) -> BackupFlashType {
        self.flash_type
    }

    /// Capacidade física do chip, em bytes.
    #[must_use]
    pub const fn capacity_bytes(&self) -> usize {
        self.flash_type.capacity_bytes()
    }

    /// Adquire o bloqueio lógico do dispositivo para um proprietário Nitro.
    pub fn lock(&self, owner_id: u32) -> Result<(), BackupFlashError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| BackupFlashError::LockPoisoned)?;
        if let Some(current_owner_id) = state.lock_owner {
            return Err(BackupFlashError::Busy {
                owner_id: current_owner_id,
            });
        }
        state.lock_owner = Some(owner_id);
        Ok(())
    }

    /// Libera o bloqueio somente quando solicitado pelo proprietário atual.
    pub fn unlock(&self, owner_id: u32) -> Result<(), BackupFlashError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| BackupFlashError::LockPoisoned)?;
        match state.lock_owner {
            None => Err(BackupFlashError::NotLocked),
            Some(current_owner_id) if current_owner_id != owner_id => {
                Err(BackupFlashError::WrongOwner {
                    requested_owner_id: owner_id,
                    current_owner_id,
                })
            }
            Some(_) => {
                state.lock_owner = None;
                Ok(())
            }
        }
    }

    /// Informa se o chip corresponde ao tipo solicitado, exigindo o bloqueio.
    pub fn identify(
        &self,
        owner_id: u32,
        requested_type: BackupFlashType,
    ) -> Result<bool, BackupFlashError> {
        let state = self
            .state
            .lock()
            .map_err(|_| BackupFlashError::LockPoisoned)?;
        Self::require_owner(&state, owner_id)?;
        Ok(self.flash_type == requested_type)
    }

    /// Lê bytes do chip para o buffer do chamador, sem alterar o destino em erro.
    pub fn read_into(
        &self,
        owner_id: u32,
        address: u32,
        destination: &mut [u8],
    ) -> Result<(), BackupFlashError> {
        let range = self.checked_range(address, destination.len())?;
        let state = self
            .state
            .lock()
            .map_err(|_| BackupFlashError::LockPoisoned)?;
        Self::require_owner(&state, owner_id)?;
        destination.copy_from_slice(&state.image[range]);
        Ok(())
    }

    /// Grava bytes e confere o conteúdo escrito antes de retornar sucesso.
    ///
    /// A faixa é validada integralmente antes da primeira mutação, portanto um
    /// endereço ou tamanho inválido não pode produzir uma gravação parcial.
    pub fn write_and_verify(
        &self,
        owner_id: u32,
        address: u32,
        source: &[u8],
    ) -> Result<(), BackupFlashError> {
        let range = self.checked_range(address, source.len())?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| BackupFlashError::LockPoisoned)?;
        Self::require_owner(&state, owner_id)?;
        state.image[range.clone()].copy_from_slice(source);
        if state.image[range] != *source {
            return Err(BackupFlashError::VerifyFailed);
        }
        Ok(())
    }

    /// Retorna uma cópia integral da imagem enquanto o chamador mantém o bloqueio.
    pub fn image_snapshot(&self, owner_id: u32) -> Result<Vec<u8>, BackupFlashError> {
        let state = self
            .state
            .lock()
            .map_err(|_| BackupFlashError::LockPoisoned)?;
        Self::require_owner(&state, owner_id)?;
        Ok(state.image.clone())
    }

    fn checked_range(
        &self,
        address: u32,
        access_size: usize,
    ) -> Result<Range<usize>, BackupFlashError> {
        let start = address as usize;
        let end = start
            .checked_add(access_size)
            .ok_or(BackupFlashError::OutOfBounds {
                address,
                access_size,
                capacity: self.capacity_bytes(),
            })?;
        if end > self.capacity_bytes() {
            return Err(BackupFlashError::OutOfBounds {
                address,
                access_size,
                capacity: self.capacity_bytes(),
            });
        }
        Ok(start..end)
    }

    fn require_owner(state: &BackupFlashState, owner_id: u32) -> Result<(), BackupFlashError> {
        match state.lock_owner {
            None => Err(BackupFlashError::NotLocked),
            Some(current_owner_id) if current_owner_id != owner_id => {
                Err(BackupFlashError::WrongOwner {
                    requested_owner_id: owner_id,
                    current_owner_id,
                })
            }
            Some(_) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BACKUP_FLASH_2MBIT_BYTES, BACKUP_FLASH_4MBIT_BYTES, BACKUP_FLASH_ERASED_VALUE,
        BackupFlashDevice, BackupFlashError, BackupFlashType,
    };

    #[test]
    fn exposes_exact_nitro_backup_capacities_and_erased_state() {
        let flash_2_mbit = BackupFlashDevice::new_erased(BackupFlashType::Flash2Mbit);
        let flash_4_mbit = BackupFlashDevice::new_erased(BackupFlashType::Flash4Mbit);
        assert_eq!(flash_2_mbit.capacity_bytes(), BACKUP_FLASH_2MBIT_BYTES);
        assert_eq!(flash_4_mbit.capacity_bytes(), BACKUP_FLASH_4MBIT_BYTES);

        flash_4_mbit.lock(7).expect("bloquear flash");
        let image = flash_4_mbit.image_snapshot(7).expect("snapshot apagado");
        assert!(image.iter().all(|byte| *byte == BACKUP_FLASH_ERASED_VALUE));
        flash_4_mbit.unlock(7).expect("liberar flash");
    }

    #[test]
    fn requires_the_current_owner_for_identification_reads_writes_and_unlock() {
        let flash = BackupFlashDevice::new_erased(BackupFlashType::Flash2Mbit);
        assert!(matches!(
            flash.identify(1, BackupFlashType::Flash2Mbit),
            Err(BackupFlashError::NotLocked)
        ));
        flash.lock(1).expect("bloquear flash");
        assert!(matches!(
            flash.lock(2),
            Err(BackupFlashError::Busy { owner_id: 1 })
        ));
        assert!(matches!(
            flash.identify(2, BackupFlashType::Flash2Mbit),
            Err(BackupFlashError::WrongOwner {
                requested_owner_id: 2,
                current_owner_id: 1
            })
        ));
        assert!(matches!(
            flash.unlock(2),
            Err(BackupFlashError::WrongOwner {
                requested_owner_id: 2,
                current_owner_id: 1
            })
        ));
        assert!(
            flash
                .identify(1, BackupFlashType::Flash2Mbit)
                .expect("identificar tipo correto")
        );
        assert!(
            !flash
                .identify(1, BackupFlashType::Flash4Mbit)
                .expect("rejeitar tipo diferente")
        );
        flash.unlock(1).expect("liberar flash");
        assert!(matches!(flash.unlock(1), Err(BackupFlashError::NotLocked)));
    }

    #[test]
    fn writes_are_read_back_and_out_of_bounds_writes_are_atomic() {
        let flash = BackupFlashDevice::new_erased(BackupFlashType::Flash2Mbit);
        flash.lock(9).expect("bloquear flash");
        flash
            .write_and_verify(9, 0x100, b"PLATINUM")
            .expect("gravar e verificar bytes");

        let mut readback = [0; 8];
        flash
            .read_into(9, 0x100, &mut readback)
            .expect("ler bytes gravados");
        assert_eq!(&readback, b"PLATINUM");

        assert!(matches!(
            flash.write_and_verify(9, (BACKUP_FLASH_2MBIT_BYTES - 2) as u32, b"four"),
            Err(BackupFlashError::OutOfBounds {
                address,
                access_size: 4,
                capacity: BACKUP_FLASH_2MBIT_BYTES
            }) if address == (BACKUP_FLASH_2MBIT_BYTES - 2) as u32
        ));
        let mut unchanged = [0; 8];
        flash
            .read_into(9, 0x100, &mut unchanged)
            .expect("ler depois da escrita inválida");
        assert_eq!(&unchanged, b"PLATINUM");
        flash.unlock(9).expect("liberar flash");
    }

    #[test]
    fn rejects_incomplete_images_and_preserves_full_image_bytes() {
        assert!(matches!(
            BackupFlashDevice::from_image(BackupFlashType::Flash2Mbit, vec![0x12; 32]),
            Err(BackupFlashError::ImageLengthMismatch {
                actual: 32,
                expected: BACKUP_FLASH_2MBIT_BYTES
            })
        ));
        let image = vec![0x5A; BACKUP_FLASH_2MBIT_BYTES];
        let flash = BackupFlashDevice::from_image(BackupFlashType::Flash2Mbit, image.clone())
            .expect("imagem completa");
        flash.lock(3).expect("bloquear flash");
        assert_eq!(flash.image_snapshot(3).expect("snapshot"), image);
        flash.unlock(3).expect("liberar flash");
    }

    #[test]
    fn accepts_zero_length_access_at_the_end_but_rejects_nonempty_access() {
        let flash = BackupFlashDevice::new_erased(BackupFlashType::Flash2Mbit);
        flash.lock(4).expect("bloquear flash");
        flash
            .write_and_verify(4, BACKUP_FLASH_2MBIT_BYTES as u32, &[])
            .expect("escrita vazia no limite final");
        let mut empty = [];
        flash
            .read_into(4, BACKUP_FLASH_2MBIT_BYTES as u32, &mut empty)
            .expect("leitura vazia no limite final");
        let mut byte = [0];
        assert!(matches!(
            flash.read_into(4, BACKUP_FLASH_2MBIT_BYTES as u32, &mut byte),
            Err(BackupFlashError::OutOfBounds { .. })
        ));
        flash.unlock(4).expect("liberar flash");
    }
}
