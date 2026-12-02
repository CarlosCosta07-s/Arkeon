//! Ponte segura entre objetos FSFile na memória guest e o runtime NitroFS.
//!
//! Esta camada lê/grava o wire completo de FSFile, interpreta ponteiros apenas
//! como endereços guest e valida buffers/caminhos antes de executar operações.
//! Ela não exporta a ABI C; fornece a fronteira Rust que uma futura ABI estreita
//! poderá chamar sem converter tokens guest em ponteiros host.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_pokeplatinum::{FS_FILE_STATUS_BUSY, FS_FILE_STATUS_IS_FILE, FsFileWire};

use crate::guest_file::{GuestFileAccessError, read_fs_file, write_fs_file};
use crate::guest_memory::{GuestAddress, GuestMemoryError, GuestMemoryMap};
use crate::nitro_fs_file_registry::FsFileAddress;
use crate::nitro_fs_file_runtime::{
    NitroFsFileRegistryAccess, NitroFsFileRuntime, NitroFsFileRuntimeError,
};

/// Limite defensivo para uma string de caminho terminada em NUL na memória guest.
pub const MAX_GUEST_NITRO_FS_PATH_BYTES: usize = 4096;

/// Erros ao acessar FSFile, FSFileID, caminhos e buffers guest.
#[derive(Debug)]
pub enum GuestNitroFsFileBridgeError {
    /// Acesso ao objeto FSFile falhou.
    GuestFile(GuestFileAccessError),
    /// Acesso a um buffer/caminho/ID guest falhou.
    GuestMemory(GuestMemoryError),
    /// A operação do runtime FSFile foi rejeitada ou falhou.
    Runtime(NitroFsFileRuntimeError),
    /// Um ponteiro guest obrigatório é nulo.
    NullGuestPointer(&'static str),
    /// O FSFileID não respeita o alinhamento de palavras do NitroSDK.
    MisalignedFileIdPointer(u32),
    /// A string de caminho não possui NUL dentro do limite defensivo.
    UnterminatedPath {
        /// Endereço guest inicial da string.
        address: u32,
        /// Máximo de bytes lidos.
        limit: usize,
    },
    /// O caminho guest contém bytes que não formam UTF-8.
    InvalidPathEncoding,
    /// Não foi possível reservar memória temporária para a transferência.
    AllocationFailed,
}

impl Display for GuestNitroFsFileBridgeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::GuestFile(error) => Display::fmt(error, formatter),
            Self::GuestMemory(error) => Display::fmt(error, formatter),
            Self::Runtime(error) => Display::fmt(error, formatter),
            Self::NullGuestPointer(kind) => write!(formatter, "ponteiro guest nulo para {kind}"),
            Self::MisalignedFileIdPointer(address) => write!(
                formatter,
                "FSFileID em {address:#010x} precisa de alinhamento de 4 bytes"
            ),
            Self::UnterminatedPath { address, limit } => write!(
                formatter,
                "caminho guest em {address:#010x} não terminou em NUL nos primeiros {limit} bytes"
            ),
            Self::InvalidPathEncoding => {
                formatter.write_str("caminho guest NitroFS não é uma sequência UTF-8 válida")
            }
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar o buffer temporário guest")
            }
        }
    }
}

impl Error for GuestNitroFsFileBridgeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::GuestFile(error) => Some(error),
            Self::GuestMemory(error) => Some(error),
            Self::Runtime(error) => Some(error),
            Self::NullGuestPointer(_)
            | Self::MisalignedFileIdPointer(_)
            | Self::UnterminatedPath { .. }
            | Self::InvalidPathEncoding
            | Self::AllocationFailed => None,
        }
    }
}

impl From<GuestFileAccessError> for GuestNitroFsFileBridgeError {
    fn from(error: GuestFileAccessError) -> Self {
        Self::GuestFile(error)
    }
}

impl From<GuestMemoryError> for GuestNitroFsFileBridgeError {
    fn from(error: GuestMemoryError) -> Self {
        Self::GuestMemory(error)
    }
}

impl From<NitroFsFileRuntimeError> for GuestNitroFsFileBridgeError {
    fn from(error: NitroFsFileRuntimeError) -> Self {
        Self::Runtime(error)
    }
}

fn file_address(address: GuestAddress) -> Result<FsFileAddress, GuestNitroFsFileBridgeError> {
    let address = usize::try_from(address.get())
        .map_err(|_| GuestNitroFsFileBridgeError::NullGuestPointer("FSFile"))?;
    FsFileAddress::new(address).map_err(|error| {
        GuestNitroFsFileBridgeError::Runtime(NitroFsFileRuntimeError::Registry(error))
    })
}

fn load_file(
    memory: &GuestMemoryMap<'_>,
    address: GuestAddress,
) -> Result<(FsFileAddress, FsFileWire), GuestNitroFsFileBridgeError> {
    Ok((file_address(address)?, read_fs_file(memory, address)?))
}

fn store_file(
    memory: &mut GuestMemoryMap<'_>,
    address: GuestAddress,
    file: &FsFileWire,
) -> Result<(), GuestNitroFsFileBridgeError> {
    write_fs_file(memory, address, file)?;
    Ok(())
}

fn read_guest_path(
    memory: &GuestMemoryMap<'_>,
    address: GuestAddress,
) -> Result<String, GuestNitroFsFileBridgeError> {
    if address.get() == 0 {
        return Err(GuestNitroFsFileBridgeError::NullGuestPointer(
            "caminho NitroFS",
        ));
    }

    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(64)
        .map_err(|_| GuestNitroFsFileBridgeError::AllocationFailed)?;

    for offset in 0..MAX_GUEST_NITRO_FS_PATH_BYTES {
        let offset_u32 =
            u32::try_from(offset).map_err(|_| GuestNitroFsFileBridgeError::UnterminatedPath {
                address: address.get(),
                limit: MAX_GUEST_NITRO_FS_PATH_BYTES,
            })?;
        let byte_address = address
            .get()
            .checked_add(offset_u32)
            .map(GuestAddress::new)
            .ok_or(GuestMemoryError::AddressRangeOverflow {
                start: address,
                length: u64::from(offset_u32) + 1,
            })?;

        let mut byte = [0_u8; 1];
        memory.read(byte_address, &mut byte)?;
        if byte[0] == 0 {
            return String::from_utf8(bytes)
                .map_err(|_| GuestNitroFsFileBridgeError::InvalidPathEncoding);
        }
        bytes.push(byte[0]);
    }

    Err(GuestNitroFsFileBridgeError::UnterminatedPath {
        address: address.get(),
        limit: MAX_GUEST_NITRO_FS_PATH_BYTES,
    })
}

/// Operações Rust que aplicam transições NitroFS ao FSFile realmente mapeado.
///
/// O tipo não possui estado global. Runtime e memória guest são fornecidos a
/// cada chamada, permitindo que o dono da sessão controle locks e ciclo de vida.
pub struct GuestNitroFsFileBridge;

impl GuestNitroFsFileBridge {
    /// Aplica FS_InitFile no objeto armazenado na região guest.
    pub fn init_file<R, B: NitroFsFileRegistryAccess>(
        runtime: &NitroFsFileRuntime<R, B>,
        memory: &mut GuestMemoryMap<'_>,
        address: GuestAddress,
    ) -> Result<(), GuestNitroFsFileBridgeError> {
        let (identity, mut file) = load_file(memory, address)?;
        let operation = runtime.init_file(identity, &mut file);
        store_file(memory, address, &file)?;
        operation?;
        Ok(())
    }

    /// Resolve um caminho NUL-terminated guest e escreve FSFileID {arc,id}.
    ///
    /// Se o caminho não existir, retorna Ok(false) sem escrever no destino.
    pub fn convert_path_to_file_id<R, B: NitroFsFileRegistryAccess>(
        runtime: &NitroFsFileRuntime<R, B>,
        memory: &mut GuestMemoryMap<'_>,
        output_file_id: GuestAddress,
        path_address: GuestAddress,
    ) -> Result<bool, GuestNitroFsFileBridgeError> {
        if output_file_id.get() == 0 {
            return Err(GuestNitroFsFileBridgeError::NullGuestPointer(
                "destino FSFileID",
            ));
        }
        if !output_file_id.get().is_multiple_of(4) {
            return Err(GuestNitroFsFileBridgeError::MisalignedFileIdPointer(
                output_file_id.get(),
            ));
        }

        let path = read_guest_path(memory, path_address)?;
        let Some([archive, file_id]) = runtime.convert_path_to_file_id(&path) else {
            return Ok(false);
        };
        let mut bytes = [0_u8; 8];
        bytes[..4].copy_from_slice(&archive.to_le_bytes());
        bytes[4..].copy_from_slice(&file_id.to_le_bytes());
        memory.write(output_file_id, &bytes)?;
        Ok(true)
    }

    /// Abre FSFile pelo caminho guest NUL-terminated.
    pub fn open_file_path<R, B: NitroFsFileRegistryAccess>(
        runtime: &NitroFsFileRuntime<R, B>,
        memory: &mut GuestMemoryMap<'_>,
        file_address: GuestAddress,
        path_address: GuestAddress,
    ) -> Result<bool, GuestNitroFsFileBridgeError> {
        let path = read_guest_path(memory, path_address)?;
        Self::open_file(runtime, memory, file_address, &path)
    }

    /// Abre um FSFile pelo caminho Rust já validado pelo chamador.
    pub fn open_file<R, B: NitroFsFileRegistryAccess>(
        runtime: &NitroFsFileRuntime<R, B>,
        memory: &mut GuestMemoryMap<'_>,
        file_address: GuestAddress,
        path: &str,
    ) -> Result<bool, GuestNitroFsFileBridgeError> {
        let (identity, mut file) = load_file(memory, file_address)?;
        let operation = runtime.open_file(identity, &mut file, path);
        store_file(memory, file_address, &file)?;
        Ok(operation?)
    }

    /// Abre a partir do FSFileID wire de oito bytes na memória guest.
    pub fn open_file_fast_from_guest<R, B: NitroFsFileRegistryAccess>(
        runtime: &NitroFsFileRuntime<R, B>,
        memory: &mut GuestMemoryMap<'_>,
        file_address: GuestAddress,
        file_id_address: GuestAddress,
    ) -> Result<bool, GuestNitroFsFileBridgeError> {
        if file_id_address.get() == 0 {
            return Err(GuestNitroFsFileBridgeError::NullGuestPointer("FSFileID"));
        }
        if !file_id_address.get().is_multiple_of(4) {
            return Err(GuestNitroFsFileBridgeError::MisalignedFileIdPointer(
                file_id_address.get(),
            ));
        }

        let mut bytes = [0_u8; 8];
        memory.read(file_id_address, &mut bytes)?;
        let archive = u32::from_le_bytes(bytes[..4].try_into().expect("quatro bytes"));
        let file_id = u32::from_le_bytes(bytes[4..].try_into().expect("quatro bytes"));

        Self::open_file_fast(runtime, memory, file_address, archive, file_id)
    }

    /// Abre pelo par {archive_token, file_id} já lido/validado.
    pub fn open_file_fast<R, B: NitroFsFileRegistryAccess>(
        runtime: &NitroFsFileRuntime<R, B>,
        memory: &mut GuestMemoryMap<'_>,
        file_address: GuestAddress,
        archive_token: u32,
        file_id: u32,
    ) -> Result<bool, GuestNitroFsFileBridgeError> {
        let (identity, mut file) = load_file(memory, file_address)?;
        let operation = runtime.open_file_fast(identity, &mut file, archive_token, file_id);
        store_file(memory, file_address, &file)?;
        Ok(operation?)
    }

    /// Abre um intervalo do archive ROM usando a semântica de FS_OpenFileDirect.
    ///
    /// archive_token permanece um u32 opaco; não é convertido nem dereferenciado
    /// como ponteiro host. O objeto FSFile atualizado é gravado no mapa guest.
    pub fn open_file_direct<R, B: NitroFsFileRegistryAccess>(
        runtime: &NitroFsFileRuntime<R, B>,
        memory: &mut GuestMemoryMap<'_>,
        file_address: GuestAddress,
        archive_token: u32,
        image_top: u32,
        image_bottom: u32,
        file_index: u32,
    ) -> Result<bool, GuestNitroFsFileBridgeError> {
        let (identity, mut file) = load_file(memory, file_address)?;
        let operation = runtime.open_file_direct(
            identity,
            &mut file,
            archive_token,
            image_top,
            image_bottom,
            file_index,
        );
        store_file(memory, file_address, &file)?;
        Ok(operation?)
    }

    /// Lê para o endereço dst guest do FS_ReadFile.
    ///
    /// O buffer de destino é validado antes de chamar o runtime; assim um
    /// ponteiro não mapeado ou um intervalo truncado não avança o cursor FSFile.
    pub fn read_file<R, B: NitroFsFileRegistryAccess>(
        runtime: &NitroFsFileRuntime<R, B>,
        memory: &mut GuestMemoryMap<'_>,
        file_address: GuestAddress,
        destination_address: GuestAddress,
        requested_length: i32,
    ) -> Result<i32, GuestNitroFsFileBridgeError> {
        let (identity, mut file) = load_file(memory, file_address)?;

        if requested_length < 0 {
            return Err(NitroFsFileRuntimeError::NegativeLength(requested_length).into());
        }
        if destination_address.get() == 0 {
            return Err(NitroFsFileRuntimeError::NullBufferToken.into());
        }
        if file.stat & FS_FILE_STATUS_IS_FILE == 0 {
            return Err(NitroFsFileRuntimeError::NotOpenFile.into());
        }
        if file.stat & FS_FILE_STATUS_BUSY != 0 {
            return Err(NitroFsFileRuntimeError::Busy.into());
        }

        let requested = u32::try_from(requested_length)
            .map_err(|_| NitroFsFileRuntimeError::NegativeLength(requested_length))?;
        let remaining = file.prop.word2.saturating_sub(file.prop.word3);
        let bounded = usize::try_from(requested.min(remaining)).unwrap_or(usize::MAX);

        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(bounded)
            .map_err(|_| GuestNitroFsFileBridgeError::AllocationFailed)?;
        buffer.resize(bounded, 0);

        // Além de comprovar o intervalo, a leitura inicial valida o endereço
        // mesmo para transferências de zero bytes no limite da região.
        memory.read(destination_address, &mut buffer)?;

        let operation = runtime.read_file(
            identity,
            &mut file,
            destination_address.get(),
            &mut buffer,
            requested_length,
        );

        match operation {
            Ok(bytes_read) => {
                let count = usize::try_from(bytes_read).unwrap_or(0);
                let buffer_write = memory.write(destination_address, &buffer[..count]);
                let file_write = store_file(memory, file_address, &file);
                buffer_write?;
                file_write?;
                Ok(bytes_read)
            }
            Err(error) => {
                store_file(memory, file_address, &file)?;
                Err(error.into())
            }
        }
    }

    /// Executa FS_SeekFile e grava a nova posição no FSFile guest.
    pub fn seek_file<R, B: NitroFsFileRegistryAccess>(
        runtime: &NitroFsFileRuntime<R, B>,
        memory: &mut GuestMemoryMap<'_>,
        file_address: GuestAddress,
        offset: i32,
        origin: u32,
    ) -> Result<u32, GuestNitroFsFileBridgeError> {
        let (identity, mut file) = load_file(memory, file_address)?;
        let operation = runtime.seek_file(identity, &mut file, offset, origin);
        store_file(memory, file_address, &file)?;
        Ok(operation?)
    }

    /// Fecha o arquivo e persiste o estado FSFile atualizado.
    pub fn close_file<R, B: NitroFsFileRegistryAccess>(
        runtime: &NitroFsFileRuntime<R, B>,
        memory: &mut GuestMemoryMap<'_>,
        file_address: GuestAddress,
    ) -> Result<(), GuestNitroFsFileBridgeError> {
        let (identity, mut file) = load_file(memory, file_address)?;
        let operation = runtime.close_file(identity, &mut file);
        store_file(memory, file_address, &file)?;
        operation?;
        Ok(())
    }

    /// Consulta FS_GetLength diretamente do FSFile armazenado em memória.
    pub fn get_length(
        memory: &GuestMemoryMap<'_>,
        file_address: GuestAddress,
    ) -> Result<u32, GuestNitroFsFileBridgeError> {
        let file = read_fs_file(memory, file_address)?;
        Ok(file.prop.file_length())
    }

    /// Consulta FS_GetPosition diretamente do FSFile armazenado em memória.
    pub fn get_position(
        memory: &GuestMemoryMap<'_>,
        file_address: GuestAddress,
    ) -> Result<u32, GuestNitroFsFileBridgeError> {
        let file = read_fs_file(memory, file_address)?;
        Ok(file.prop.file_position())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use arkeon_cartridge::{NitroFs, crc16_nintendo_ds};
    use arkeon_pokeplatinum::{FS_COMMAND_INVALID, FS_FILE_STATUS_IS_FILE, FsFileWire};

    use crate::guest_file::{read_fs_file, write_fs_file};
    use crate::guest_memory::{GuestAddress, GuestMemoryError, GuestMemoryMap};
    use crate::nitro_fs_file_runtime::NitroFsFileRuntime;

    use super::{GuestNitroFsFileBridge, GuestNitroFsFileBridgeError};

    const ROM_ARCHIVE_TOKEN: u32 = 0x0200_1000;
    const FILE_ADDRESS: GuestAddress = GuestAddress::new(0x0200_0000);
    const PATH_ADDRESS: GuestAddress = GuestAddress::new(0x0200_0100);
    const FILE_ID_ADDRESS: GuestAddress = GuestAddress::new(0x0200_0120);
    const BUFFER_ADDRESS: GuestAddress = GuestAddress::new(0x0200_0200);

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn synthetic_rom() -> Vec<u8> {
        const FNT_OFFSET: usize = 0x180;
        const FAT_OFFSET: usize = 0x194;
        const FILE_OFFSET: usize = 0x200;
        const FILE_END: usize = 0x204;

        let mut image = vec![0_u8; FILE_END];
        image[..10].copy_from_slice(b"POKEMON PL");
        image[0x0C..0x10].copy_from_slice(b"CPUE");
        image[0x10..0x12].copy_from_slice(b"01");
        write_u32(&mut image, 0x40, FNT_OFFSET as u32);
        write_u32(&mut image, 0x44, 13);
        write_u32(&mut image, 0x48, FAT_OFFSET as u32);
        write_u32(&mut image, 0x4C, 8);
        write_u32(&mut image, 0x80, FILE_END as u32);

        write_u32(&mut image, FNT_OFFSET, 8);
        write_u16(&mut image, FNT_OFFSET + 4, 0);
        write_u16(&mut image, FNT_OFFSET + 6, 1);
        image[FNT_OFFSET + 8..FNT_OFFSET + 13].copy_from_slice(&[3, b'a', b'.', b'b', 0]);

        write_u32(&mut image, FAT_OFFSET, FILE_OFFSET as u32);
        write_u32(&mut image, FAT_OFFSET + 4, FILE_END as u32);
        image[FILE_OFFSET..FILE_END].copy_from_slice(b"DATA");

        let crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(&mut image, 0x15E, crc);
        image
    }

    fn runtime() -> NitroFsFileRuntime<Cursor<Vec<u8>>> {
        let nitrofs = NitroFs::open(Cursor::new(synthetic_rom())).expect("NitroFS sintético");
        NitroFsFileRuntime::new(nitrofs, ROM_ARCHIVE_TOKEN).expect("runtime FSFile")
    }

    #[test]
    fn guest_path_id_open_read_seek_and_close_update_the_fsfile_object() {
        let runtime = runtime();
        let mut file_bytes = [0_u8; 0x48];
        let mut path_bytes = *b"ROM:/A.B\0";
        let mut id_bytes = [0_u8; 8];
        let mut output_bytes = [0xAA_u8; 8];
        let mut memory = GuestMemoryMap::new();
        memory.map_region(FILE_ADDRESS, &mut file_bytes).unwrap();
        memory.map_region(PATH_ADDRESS, &mut path_bytes).unwrap();
        memory.map_region(FILE_ID_ADDRESS, &mut id_bytes).unwrap();
        memory
            .map_region(BUFFER_ADDRESS, &mut output_bytes)
            .unwrap();

        write_fs_file(&mut memory, FILE_ADDRESS, &FsFileWire::default()).unwrap();
        GuestNitroFsFileBridge::init_file(&runtime, &mut memory, FILE_ADDRESS).unwrap();
        assert_eq!(
            read_fs_file(&memory, FILE_ADDRESS).unwrap().command,
            FS_COMMAND_INVALID
        );

        assert!(
            GuestNitroFsFileBridge::convert_path_to_file_id(
                &runtime,
                &mut memory,
                FILE_ID_ADDRESS,
                PATH_ADDRESS
            )
            .unwrap()
        );
        let mut observed_id = [0_u8; 8];
        memory.read(FILE_ID_ADDRESS, &mut observed_id).unwrap();
        assert_eq!(
            u32::from_le_bytes(observed_id[..4].try_into().unwrap()),
            ROM_ARCHIVE_TOKEN
        );
        assert_eq!(u32::from_le_bytes(observed_id[4..].try_into().unwrap()), 0);

        assert!(
            GuestNitroFsFileBridge::open_file_fast_from_guest(
                &runtime,
                &mut memory,
                FILE_ADDRESS,
                FILE_ID_ADDRESS
            )
            .unwrap()
        );
        let opened = read_fs_file(&memory, FILE_ADDRESS).unwrap();
        assert_eq!(opened.stat, FS_FILE_STATUS_IS_FILE);
        assert_eq!(opened.prop.word1, 0x200);
        assert_eq!(opened.prop.word2, 0x204);
        assert_eq!(
            GuestNitroFsFileBridge::get_length(&memory, FILE_ADDRESS).unwrap(),
            4
        );

        assert_eq!(
            GuestNitroFsFileBridge::read_file(
                &runtime,
                &mut memory,
                FILE_ADDRESS,
                BUFFER_ADDRESS,
                8
            )
            .unwrap(),
            4
        );
        let mut observed_output = [0_u8; 8];
        memory.read(BUFFER_ADDRESS, &mut observed_output).unwrap();
        assert_eq!(&observed_output[..4], b"DATA");
        assert_eq!(
            GuestNitroFsFileBridge::get_position(&memory, FILE_ADDRESS).unwrap(),
            4
        );

        assert_eq!(
            GuestNitroFsFileBridge::seek_file(&runtime, &mut memory, FILE_ADDRESS, -2, 2).unwrap(),
            2
        );
        assert_eq!(
            GuestNitroFsFileBridge::get_position(&memory, FILE_ADDRESS).unwrap(),
            2
        );

        GuestNitroFsFileBridge::close_file(&runtime, &mut memory, FILE_ADDRESS).unwrap();
        let closed = read_fs_file(&memory, FILE_ADDRESS).unwrap();
        assert_eq!(closed.arc, 0);
        assert_eq!(closed.stat & FS_FILE_STATUS_IS_FILE, 0);
        assert_eq!(runtime.open_file_count(), 0);
    }

    #[test]
    fn invalid_guest_destination_does_not_advance_fsfile_cursor() {
        let runtime = runtime();
        let mut file_bytes = [0_u8; 0x48];
        let mut path_bytes = *b"A.B\0";
        let mut small_buffer = [0xAA_u8; 3];
        let mut memory = GuestMemoryMap::new();
        memory.map_region(FILE_ADDRESS, &mut file_bytes).unwrap();
        memory.map_region(PATH_ADDRESS, &mut path_bytes).unwrap();
        memory
            .map_region(BUFFER_ADDRESS, &mut small_buffer)
            .unwrap();

        write_fs_file(&mut memory, FILE_ADDRESS, &FsFileWire::default()).unwrap();
        GuestNitroFsFileBridge::init_file(&runtime, &mut memory, FILE_ADDRESS).unwrap();
        GuestNitroFsFileBridge::open_file_path(&runtime, &mut memory, FILE_ADDRESS, PATH_ADDRESS)
            .unwrap();

        assert!(matches!(
            GuestNitroFsFileBridge::read_file(
                &runtime,
                &mut memory,
                FILE_ADDRESS,
                BUFFER_ADDRESS,
                8
            ),
            Err(GuestNitroFsFileBridgeError::GuestMemory(
                GuestMemoryError::CrossesRegionBoundary { .. }
            ))
        ));
        assert_eq!(
            GuestNitroFsFileBridge::get_position(&memory, FILE_ADDRESS).unwrap(),
            0
        );
        assert_eq!(runtime.open_file_count(), 1);
    }

    #[test]
    fn rejects_unterminated_or_unmapped_guest_paths_without_touching_fsfile() {
        let runtime = runtime();
        let mut file_bytes = [0_u8; 0x48];
        let mut path_bytes = [b'A'; 16];
        let mut memory = GuestMemoryMap::new();
        memory.map_region(FILE_ADDRESS, &mut file_bytes).unwrap();
        memory.map_region(PATH_ADDRESS, &mut path_bytes).unwrap();

        write_fs_file(&mut memory, FILE_ADDRESS, &FsFileWire::default()).unwrap();
        GuestNitroFsFileBridge::init_file(&runtime, &mut memory, FILE_ADDRESS).unwrap();
        let before = read_fs_file(&memory, FILE_ADDRESS).unwrap();

        assert!(matches!(
            GuestNitroFsFileBridge::open_file_path(
                &runtime,
                &mut memory,
                FILE_ADDRESS,
                PATH_ADDRESS
            ),
            Err(GuestNitroFsFileBridgeError::GuestMemory(
                GuestMemoryError::UnmappedRange { .. }
            ))
        ));
        assert_eq!(read_fs_file(&memory, FILE_ADDRESS).unwrap(), before);
        assert_eq!(runtime.open_file_count(), 0);
    }

    #[test]
    fn rejects_bad_guest_file_id_alignment_before_reading_it() {
        let runtime = runtime();
        let mut file_bytes = [0_u8; 0x48];
        let mut memory = GuestMemoryMap::new();
        memory.map_region(FILE_ADDRESS, &mut file_bytes).unwrap();
        write_fs_file(&mut memory, FILE_ADDRESS, &FsFileWire::default()).unwrap();
        GuestNitroFsFileBridge::init_file(&runtime, &mut memory, FILE_ADDRESS).unwrap();

        assert!(matches!(
            GuestNitroFsFileBridge::open_file_fast_from_guest(
                &runtime,
                &mut memory,
                FILE_ADDRESS,
                GuestAddress::new(FILE_ID_ADDRESS.get() + 2)
            ),
            Err(GuestNitroFsFileBridgeError::MisalignedFileIdPointer(_))
        ));
    }
}
