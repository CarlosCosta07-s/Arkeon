//! Acesso tipado e delimitado ao wire FSArchive dentro da memória guest.
//!
//! Este módulo conecta o mapa de endereços guest ao wire model definido pelo
//! crate de Platinum. Acesso exige alinhamento de quatro bytes e que todos os
//! 0x5C bytes da estrutura caibam em uma única região mapeada. Tokens internos
//! continuam sendo valores u32; nenhum deles é convertido em ponteiro host.
//!
//! A camada não aloca o objeto, não registra o archive rom e não executa
//! callbacks. O bootstrap do runtime continua sendo o proprietário dessas
//! operações e do ciclo de vida da região de memória.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_pokeplatinum::{FS_ARCHIVE_WIRE_SIZE, FsArchiveWire, FsArchiveWireError};

use crate::guest_memory::{GuestAddress, GuestMemoryError, GuestMemoryMap};

/// Erros ao ler ou gravar um FSArchive na memória guest mapeada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestArchiveAccessError {
    /// O endereço guest não respeita o alinhamento de FSArchive.
    MisalignedAddress {
        /// Endereço informado pelo chamador.
        address: GuestAddress,
        /// Alinhamento obrigatório em bytes.
        required: u32,
    },
    /// A região guest não cobre o objeto completo.
    GuestMemory(GuestMemoryError),
    /// O wire model não pôde ser decodificado.
    Wire(FsArchiveWireError),
}

impl Display for GuestArchiveAccessError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::MisalignedAddress { address, required } => write!(
                formatter,
                "FSArchive em {:#010x} precisa de alinhamento de {required} bytes",
                address.get()
            ),
            Self::GuestMemory(error) => Display::fmt(error, formatter),
            Self::Wire(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for GuestArchiveAccessError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::GuestMemory(error) => Some(error),
            Self::Wire(error) => Some(error),
            Self::MisalignedAddress { .. } => None,
        }
    }
}

impl From<GuestMemoryError> for GuestArchiveAccessError {
    fn from(error: GuestMemoryError) -> Self {
        Self::GuestMemory(error)
    }
}

impl From<FsArchiveWireError> for GuestArchiveAccessError {
    fn from(error: FsArchiveWireError) -> Self {
        Self::Wire(error)
    }
}

/// Lê e valida um FSArchive completo de uma região guest mapeada.
pub fn read_fs_archive(
    memory: &GuestMemoryMap<'_>,
    address: GuestAddress,
) -> Result<FsArchiveWire, GuestArchiveAccessError> {
    validate_archive_address(address)?;

    let mut bytes = [0_u8; FS_ARCHIVE_WIRE_SIZE];
    memory.read(address, &mut bytes)?;
    Ok(FsArchiveWire::decode(&bytes)?)
}

/// Codifica e grava um FSArchive completo em uma região guest mapeada.
///
/// A validação da extensão ocorre antes de qualquer byte ser escrito.
pub fn write_fs_archive(
    memory: &mut GuestMemoryMap<'_>,
    address: GuestAddress,
    archive: &FsArchiveWire,
) -> Result<(), GuestArchiveAccessError> {
    validate_archive_address(address)?;
    let bytes = archive.encode();
    memory.write(address, &bytes)?;
    Ok(())
}

fn validate_archive_address(address: GuestAddress) -> Result<(), GuestArchiveAccessError> {
    const REQUIRED_ALIGNMENT: u32 = 4;
    if !address.get().is_multiple_of(REQUIRED_ALIGNMENT) {
        return Err(GuestArchiveAccessError::MisalignedAddress {
            address,
            required: REQUIRED_ALIGNMENT,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use arkeon_pokeplatinum::{
        FS_ARCHIVE_FLAG_LOADED, FS_ARCHIVE_FLAG_REGISTER, FsArchiveNameWire,
        FsArchivePointerWire, FsArchiveWire,
    };

    use crate::guest_memory::{GuestAddress, GuestMemoryError, GuestMemoryMap};

    use super::{GuestArchiveAccessError, read_fs_archive, write_fs_archive};

    #[test]
    fn reads_and_writes_fsarchive_through_guest_memory_without_pointer_casts() {
        let mut backing = [0_u8; 0x100];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(0x0200_0000), &mut backing)
            .expect("mapear região guest sintética");

        let archive = FsArchiveWire {
            name: FsArchiveNameWire { bytes: *b"rom\0" },
            flag: FS_ARCHIVE_FLAG_REGISTER | FS_ARCHIVE_FLAG_LOADED,
            base: 0,
            fat: 0x1000,
            fat_size: 0x80,
            fnt: 0x2000,
            fnt_size: 0x40,
            fat_bak: 0x1000,
            fnt_bak: 0x2000,
            read_func: FsArchivePointerWire::new(0x0200_0100),
            write_func: FsArchivePointerWire::new(0x0200_0104),
            ..FsArchiveWire::default()
        };

        let address = GuestAddress::new(0x0200_0040);
        write_fs_archive(&mut memory, address, &archive).expect("gravar FSArchive guest");
        assert_eq!(read_fs_archive(&memory, address), Ok(archive));
    }

    #[test]
    fn rejects_misaligned_guest_archive_addresses() {
        let mut backing = [0_u8; 0x100];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(0x0200_0000), &mut backing)
            .expect("mapear região guest");

        assert!(matches!(
            read_fs_archive(&memory, GuestAddress::new(0x0200_0001)),
            Err(GuestArchiveAccessError::MisalignedAddress {
                address: GuestAddress::new(0x0200_0001),
                required: 4,
            })
        ));
    }

    #[test]
    fn rejects_archive_ranges_that_cross_the_mapped_region() {
        let mut backing = [0_u8; 0x5B];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(0x0200_0000), &mut backing)
            .expect("mapear região menor que FSArchive");

        assert!(matches!(
            write_fs_archive(
                &mut memory,
                GuestAddress::new(0x0200_0000),
                &FsArchiveWire::default()
            ),
            Err(GuestArchiveAccessError::GuestMemory(
                GuestMemoryError::CrossesRegionBoundary { .. }
            ))
        ));
    }
}
