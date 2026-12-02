//! Acesso tipado e delimitado ao wire FSFile na memória guest.
//!
//! O módulo lê e grava somente os 0x48 bytes validados do objeto Nitro FS.
//! Tokens u32 permanecem valores de dados; nenhum campo é convertido em
//! ponteiro host. O registry de arquivos e a futura ABI C continuam donos
//! do ciclo de vida e da sincronização do objeto.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_pokeplatinum::{FS_FILE_WIRE_SIZE, FsFileWire, FsFileWireError};

use crate::guest_memory::{GuestAddress, GuestMemoryError, GuestMemoryMap};

/// Erros ao acessar um FSFile na memória guest mapeada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestFileAccessError {
    /// O endereço guest não respeita o alinhamento do FSFile.
    MisalignedAddress {
        /// Endereço informado pelo chamador.
        address: GuestAddress,
        /// Alinhamento obrigatório em bytes.
        required: u32,
    },
    /// A região mapeada não cobre o objeto completo.
    GuestMemory(GuestMemoryError),
    /// O wire model não pôde ser decodificado.
    Wire(FsFileWireError),
}

impl Display for GuestFileAccessError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::MisalignedAddress { address, required } => write!(
                formatter,
                "FSFile em {:#010x} precisa de alinhamento de {required} bytes",
                address.get()
            ),
            Self::GuestMemory(error) => Display::fmt(error, formatter),
            Self::Wire(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for GuestFileAccessError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::GuestMemory(error) => Some(error),
            Self::Wire(error) => Some(error),
            Self::MisalignedAddress { .. } => None,
        }
    }
}

impl From<GuestMemoryError> for GuestFileAccessError {
    fn from(error: GuestMemoryError) -> Self {
        Self::GuestMemory(error)
    }
}

impl From<FsFileWireError> for GuestFileAccessError {
    fn from(error: FsFileWireError) -> Self {
        Self::Wire(error)
    }
}

/// Lê e valida um FSFile completo de uma região guest mapeada.
pub fn read_fs_file(
    memory: &GuestMemoryMap<'_>,
    address: GuestAddress,
) -> Result<FsFileWire, GuestFileAccessError> {
    validate_file_address(address)?;

    let mut bytes = [0_u8; FS_FILE_WIRE_SIZE];
    memory.read(address, &mut bytes)?;
    Ok(FsFileWire::decode(&bytes)?)
}

/// Codifica e grava um FSFile completo na memória guest mapeada.
///
/// O wire é codificado e a extensão inteira é validada antes de qualquer byte
/// ser escrito. Campos de token continuam sendo u32 sem resolução automática.
pub fn write_fs_file(
    memory: &mut GuestMemoryMap<'_>,
    address: GuestAddress,
    file: &FsFileWire,
) -> Result<(), GuestFileAccessError> {
    validate_file_address(address)?;
    let bytes = file.encode();
    memory.write(address, &bytes)?;
    Ok(())
}

fn validate_file_address(address: GuestAddress) -> Result<(), GuestFileAccessError> {
    const REQUIRED_ALIGNMENT: u32 = 4;
    if !address.get().is_multiple_of(REQUIRED_ALIGNMENT) {
        return Err(GuestFileAccessError::MisalignedAddress {
            address,
            required: REQUIRED_ALIGNMENT,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use arkeon_pokeplatinum::{
        FsFileArgumentsWire, FsFileLinkWire, FsFilePropertiesWire, FsFileThreadQueueWire,
        FsFileWire, FS_FILE_STATUS_IS_FILE,
    };

    use crate::guest_memory::{GuestAddress, GuestMemoryError, GuestMemoryMap};

    use super::{GuestFileAccessError, read_fs_file, write_fs_file};

    fn sample_file() -> FsFileWire {
        FsFileWire {
            link: FsFileLinkWire {
                prev: 0x0200_0100,
                next: 0x0200_0200,
            },
            arc: 0x0200_0300,
            stat: FS_FILE_STATUS_IS_FILE,
            command: 0,
            error: 0,
            queue: FsFileThreadQueueWire {
                head: 0x0200_0400,
                tail: 0x0200_0500,
            },
            prop: FsFilePropertiesWire {
                word0: 7,
                word1: 0x0200_6000,
                word2: 0x0200_6100,
                word3: 0x0200_6020,
            },
            arg: FsFileArgumentsWire {
                words: [0x0200_7000, 32, 32, 0, 0, 0],
            },
        }
    }

    #[test]
    fn reads_and_writes_fsfile_without_interpreting_guest_tokens() {
        let address = GuestAddress::new(0x0200_0000);
        let mut backing = [0_u8; 0x100];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(address, &mut backing)
            .expect("mapear região guest sintética");

        let file = sample_file();
        write_fs_file(&mut memory, address, &file).expect("gravar FSFile guest");
        assert_eq!(read_fs_file(&memory, address), Ok(file));
    }

    #[test]
    fn rejects_unaligned_fsfile_address() {
        let address = GuestAddress::new(0x0200_0001);
        let mut backing = [0_u8; 0x100];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(0x0200_0000), &mut backing)
            .expect("mapear região guest sintética");

        assert!(matches!(
            read_fs_file(&memory, address),
            Err(GuestFileAccessError::MisalignedAddress {
                required: 4,
                ..
            })
        ));
        assert!(matches!(
            write_fs_file(&mut memory, address, &sample_file()),
            Err(GuestFileAccessError::MisalignedAddress {
                required: 4,
                ..
            })
        ));
    }

    #[test]
    fn rejects_an_fsfile_that_crosses_the_mapped_region() {
        let address = GuestAddress::new(0x0200_0000);
        let mut backing = [0xA5_u8; 0x47];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(address, &mut backing)
            .expect("mapear região menor que FSFile");

        let original = [0xA5_u8; 0x47];
        assert!(matches!(
            write_fs_file(&mut memory, address, &sample_file()),
            Err(GuestFileAccessError::GuestMemory(
                GuestMemoryError::CrossesRegionBoundary { .. }
            ))
        ));

        let mut observed = [0_u8; 0x47];
        memory
            .read(address, &mut observed)
            .expect("ler backing ainda mapeado");
        assert_eq!(observed, original);
    }

    #[test]
    fn reads_the_wire_file_only_when_the_full_object_is_mapped() {
        let address = GuestAddress::new(0x0200_0000);
        let mut backing = [0_u8; 0x48];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(address, &mut backing)
            .expect("mapear FSFile completo");

        write_fs_file(&mut memory, address, &sample_file()).expect("gravar FSFile");
        let readback = read_fs_file(&memory, address).expect("ler FSFile completo");
        assert_eq!(readback.prop.file_length(), 0x100);
        assert_eq!(readback.prop.file_position(), 0x20);
    }
}
