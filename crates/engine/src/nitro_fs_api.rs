//! Adaptador comportamental Rust para as operações síncronas do Nitro FS.
//!
//! Esta camada mapeia os resultados do serviço hospedeiro para os contratos
//! observáveis de FS_ReadFile, FS_WriteFile e FS_SeekFile. Ela não declara
//! FSFile, valores binários de enums C ou qualquer layout da ABI NitroSDK.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{Read, Seek};
use std::path::Path;

use arkeon_cartridge::NitroFs;

use crate::data_vfs::DataVfs;
use crate::host_fs::FileSeekOrigin;
use crate::host_fs_session::{SessionFileHandle, SessionFileSystemError, SessionHostFileSystem};

/// Erros encontrados ao aplicar os limites da API síncrona Nitro FS.
#[derive(Debug)]
pub enum NitroFileApiError {
    /// O serviço hospedeiro ou o handle de sessão falhou.
    Session(SessionFileSystemError),
    /// O comprimento assinado recebido pela API é negativo.
    NegativeLength(i32),
    /// O buffer Rust fornecido não cobre o comprimento solicitado.
    BufferTooSmall {
        /// Comprimento pedido pela operação Nitro.
        requested: usize,
        /// Capacidade do slice fornecido pelo chamador.
        available: usize,
    },
    /// A contagem de bytes não cabe no retorno s32.
    TransferCountOverflow(usize),
}

impl Display for NitroFileApiError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Session(error) => write!(formatter, "{error}"),
            Self::NegativeLength(length) => {
                write!(
                    formatter,
                    "comprimento negativo na operação Nitro FS: {length}"
                )
            }
            Self::BufferTooSmall {
                requested,
                available,
            } => write!(
                formatter,
                "buffer Nitro FS insuficiente: solicitados {requested} bytes, disponíveis {available}"
            ),
            Self::TransferCountOverflow(count) => {
                write!(
                    formatter,
                    "contagem de transferência não cabe em s32: {count}"
                )
            }
        }
    }
}

impl Error for NitroFileApiError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Session(error) => Some(error),
            Self::NegativeLength(_)
            | Self::BufferTooSmall { .. }
            | Self::TransferCountOverflow(_) => None,
        }
    }
}

impl From<SessionFileSystemError> for NitroFileApiError {
    fn from(error: SessionFileSystemError) -> Self {
        Self::Session(error)
    }
}

/// Serviço síncrono com semântica de leitura/seek compatível com Nitro FS.
///
/// O tipo mantém o backend e a tabela de handles encapsulados. A futura ponte
/// C deverá armazenar SessionFileHandle numa tabela associada ao FSFile
/// medido de Platinum, nunca gravar ponteiros ou layouts hospedeiros no objeto.
pub struct NitroFileApi<R> {
    files: SessionHostFileSystem<R>,
}

impl<R: Read + Seek + Send> NitroFileApi<R> {
    /// Cria uma sessão de arquivos sobre um NitroFS já validado.
    pub fn new(nitrofs: NitroFs<R>) -> Result<Self, SessionFileSystemError> {
        Self::new_with_vfs(nitrofs, DataVfs::empty())
    }

    /// Cria o adaptador com roots locais/mods configuradas no VFS.
    pub fn new_with_vfs(nitrofs: NitroFs<R>, vfs: DataVfs) -> Result<Self, SessionFileSystemError> {
        Ok(Self {
            files: SessionHostFileSystem::new_with_vfs(nitrofs, vfs)?,
        })
    }

    /// Identidade da sessão usada para isolar os handles.
    #[must_use]
    pub const fn session_id(&self) -> u64 {
        self.files.session_id()
    }

    /// Abre um caminho NitroFS; corresponde ao comportamento de FS_OpenFile.
    pub fn open_file(&self, path: &str) -> Result<SessionFileHandle, SessionFileSystemError> {
        self.files.open_path(path)
    }

    /// Resolve um caminho NitroFS para o File ID sem criar um handle.
    ///
    /// O resultado é válido somente no archive ROM principal desta sessão.
    #[must_use]
    pub fn file_id_by_path(&self, path: &str) -> Option<u16> {
        self.files.file_id_by_path(path)
    }

    /// Extensão FAT absoluta de um arquivo nomeado no ROM principal.
    #[must_use]
    pub fn file_extent_by_id(&self, file_id: u16) -> Option<(u32, u32)> {
        self.files.file_extent_by_id(file_id)
    }

    /// Abre uma entrada FAT do ROM principal pelo ID.
    ///
    /// Esta operação não representa ainda o FSFileID completo do NitroSDK,
    /// que também carrega uma referência de FSArchive.
    pub fn open_rom_file_id(
        &self,
        file_id: u16,
    ) -> Result<SessionFileHandle, SessionFileSystemError> {
        self.files.open_file_id(file_id)
    }

    /// Abre uma janela absoluta contida numa única entrada FAT do ROM.
    ///
    /// Esta operação não é ainda a assinatura completa de FS_OpenFileDirect,
    /// que recebe archive, limites e índice de arquivo.
    pub fn open_rom_range(
        &self,
        start: u32,
        end: u32,
    ) -> Result<SessionFileHandle, SessionFileSystemError> {
        self.files.open_rom_range(start, end)
    }

    /// Abre uma faixa do archive ROM principal com a semântica de FS_OpenFileDirect.
    pub fn open_rom_direct(
        &self,
        start: u32,
        end: u32,
        file_id_hint: u32,
    ) -> Result<SessionFileHandle, SessionFileSystemError> {
        self.files.open_rom_direct(start, end, file_id_hint)
    }

    /// Abre um arquivo temporário de comprimento fixo em memória.
    pub fn create_file_from_memory(
        &self,
        bytes: Vec<u8>,
    ) -> Result<SessionFileHandle, SessionFileSystemError> {
        self.files.open_memory_file(bytes)
    }

    /// Lê até requested_length bytes e devolve a quantidade efetivamente lida.
    ///
    /// Assim como FS_ReadFile, uma leitura que alcança o EOF é curta e uma
    /// leitura iniciada no EOF retorna zero. A fronteira C poderá converter
    /// Err em -1 (s32); o núcleo Rust mantém o erro tipado.
    pub fn read_file(
        &self,
        handle: SessionFileHandle,
        destination: &mut [u8],
        requested_length: i32,
    ) -> Result<i32, NitroFileApiError> {
        let requested = checked_length(requested_length)?;
        validate_buffer(requested, destination.len())?;
        let bytes_read = self.files.read(handle, &mut destination[..requested])?;
        i32::try_from(bytes_read).map_err(|_| NitroFileApiError::TransferCountOverflow(bytes_read))
    }

    /// Lê uma faixa absoluta e validada da imagem ROM.
    ///
    /// Este acesso serve ao backend de FSArchive, não a um handle FSFile:
    /// percorre o espaço bruto do cartucho e não aplica resolução de mods/VFS.
    pub fn read_rom_image_range(
        &self,
        offset: u32,
        destination: &mut [u8],
    ) -> Result<(), SessionFileSystemError> {
        self.files.read_rom_image_range(offset, destination)
    }

    /// Escreve até o limite de um arquivo temporário em memória.
    ///
    /// Arquivos originados do cartucho permanecem somente leitura.
    pub fn write_file(
        &self,
        handle: SessionFileHandle,
        source: &[u8],
        requested_length: i32,
    ) -> Result<i32, NitroFileApiError> {
        let requested = checked_length(requested_length)?;
        validate_buffer(requested, source.len())?;
        let bytes_written = self.files.write(handle, &source[..requested])?;
        i32::try_from(bytes_written)
            .map_err(|_| NitroFileApiError::TransferCountOverflow(bytes_written))
    }

    /// Move o cursor usando o clamp de limites documentado pelo NitroSDK.
    ///
    /// A API Rust interna de baixo nível é deliberadamente estrita. Esta camada
    /// calcula o destino e o limita a [0, file_length], depois faz um seek
    /// absoluto seguro. A futura função C FS_SeekFile poderá devolver TRUE
    /// quando este método retorna Ok e FALSE para handles/operações inválidos.
    pub fn seek_file(
        &self,
        handle: SessionFileHandle,
        offset: i32,
        origin: FileSeekOrigin,
    ) -> Result<u32, NitroFileApiError> {
        let length = self.files.file_length(handle)?;
        let base = match origin {
            FileSeekOrigin::Start => 0_i128,
            FileSeekOrigin::Current => i128::from(self.files.file_position(handle)?),
            FileSeekOrigin::End => i128::from(length),
        };

        let requested = base + i128::from(offset);
        let clamped = requested.clamp(0, i128::from(length));
        let absolute = i64::try_from(clamped)
            .map_err(|_| NitroFileApiError::TransferCountOverflow(usize::MAX))?;

        Ok(self.files.seek(handle, absolute, FileSeekOrigin::Start)?)
    }

    /// Comprimento atual do arquivo.
    pub fn get_length(&self, handle: SessionFileHandle) -> Result<u32, SessionFileSystemError> {
        self.files.file_length(handle)
    }

    /// Cursor atual do arquivo.
    pub fn get_position(&self, handle: SessionFileHandle) -> Result<u32, SessionFileSystemError> {
        self.files.file_position(handle)
    }

    /// Fecha o arquivo e invalida o handle.
    pub fn close_file(&self, handle: SessionFileHandle) -> Result<(), SessionFileSystemError> {
        self.files.close(handle)
    }

    /// Monta um mod nesta sessão; novas aberturas passam a usar a nova precedência.
    pub fn add_mod_root(&self, root: impl AsRef<Path>) -> Result<(), SessionFileSystemError> {
        self.files.add_mod_root(root)
    }

    /// Desmonta um mod pelo caminho canônico; retorna false se não estiver montado.
    pub fn remove_mod_root(&self, root: impl AsRef<Path>) -> Result<bool, SessionFileSystemError> {
        self.files.remove_mod_root(root)
    }

    /// Desmonta todos os mods desta sessão.
    pub fn clear_mod_roots(&self) -> usize {
        self.files.clear_mod_roots()
    }

    /// Substitui a raiz de dados extraídos.
    pub fn set_data_root(&self, root: Option<&Path>) -> Result<(), SessionFileSystemError> {
        self.files.set_data_root(root)
    }

    /// Quantidade de raízes de mods montadas.
    #[must_use]
    pub fn mod_count(&self) -> usize {
        self.files.mod_count()
    }

    /// Quantidade de arquivos abertos nesta sessão.
    #[must_use]
    pub fn open_file_count(&self) -> usize {
        self.files.open_handle_count()
    }
}

fn checked_length(length: i32) -> Result<usize, NitroFileApiError> {
    usize::try_from(length).map_err(|_| NitroFileApiError::NegativeLength(length))
}

fn validate_buffer(requested: usize, available: usize) -> Result<(), NitroFileApiError> {
    if requested > available {
        return Err(NitroFileApiError::BufferTooSmall {
            requested,
            available,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use arkeon_cartridge::{NitroFs, crc16_nintendo_ds};

    use crate::host_fs::FileSeekOrigin;

    use super::{NitroFileApi, NitroFileApiError};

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

    fn service() -> NitroFileApi<Cursor<Vec<u8>>> {
        let nitrofs =
            NitroFs::open(Cursor::new(synthetic_rom())).expect("NitroFS sintético válido");
        NitroFileApi::new(nitrofs).expect("criar adaptador Nitro FS")
    }

    #[test]
    fn read_returns_short_count_at_eof_and_zero_after_eof() {
        let fs = service();
        let handle = fs.open_file("ROM:/A.B").expect("abrir arquivo");
        let mut output = [0; 8];

        assert_eq!(fs.read_file(handle, &mut output, 8).unwrap(), 4);
        assert_eq!(&output[..4], b"DATA");
        assert_eq!(fs.get_position(handle).unwrap(), 4);
        assert_eq!(fs.read_file(handle, &mut output, 8).unwrap(), 0);
    }

    #[test]
    fn seek_clamps_both_before_start_and_after_end() {
        let fs = service();
        let handle = fs.open_rom_file_id(0).expect("abrir por file ID");

        assert_eq!(fs.seek_file(handle, -10, FileSeekOrigin::Start).unwrap(), 0);
        assert_eq!(fs.seek_file(handle, 99, FileSeekOrigin::Start).unwrap(), 4);
        assert_eq!(fs.seek_file(handle, -99, FileSeekOrigin::End).unwrap(), 0);
        assert_eq!(
            fs.seek_file(handle, 99, FileSeekOrigin::Current).unwrap(),
            4
        );
        assert_eq!(fs.get_position(handle).unwrap(), 4);
    }

    #[test]
    fn rejects_negative_lengths_and_slices_smaller_than_requested() {
        let fs = service();
        let handle = fs.open_rom_file_id(0).expect("abrir arquivo");

        assert!(matches!(
            fs.read_file(handle, &mut [0; 4], -1),
            Err(NitroFileApiError::NegativeLength(-1))
        ));
        assert!(matches!(
            fs.read_file(handle, &mut [0; 2], 4),
            Err(NitroFileApiError::BufferTooSmall {
                requested: 4,
                available: 2,
            })
        ));
    }

    #[test]
    fn memory_files_accept_bounded_writes_and_cartridge_files_are_read_only() {
        let fs = service();
        let memory = fs
            .create_file_from_memory(b"temporary".to_vec())
            .expect("criar arquivo temporário");
        assert_eq!(fs.write_file(memory, b"123456", 6).unwrap(), 6);
        assert_eq!(fs.seek_file(memory, 0, FileSeekOrigin::Start).unwrap(), 0);
        let mut output = [0; 6];
        assert_eq!(fs.read_file(memory, &mut output, 6).unwrap(), 6);
        assert_eq!(&output, b"123456");

        let cartridge = fs.open_rom_file_id(0).expect("abrir arquivo de cartucho");
        assert!(matches!(
            fs.write_file(cartridge, b"x", 1),
            Err(NitroFileApiError::Session(_))
        ));
    }

    #[test]
    fn closes_handles_and_rejects_subsequent_operations() {
        let fs = service();
        let handle = fs.open_file("ROM:/A.B").expect("abrir arquivo");
        assert_eq!(fs.open_file_count(), 1);
        fs.close_file(handle).expect("fechar arquivo");
        assert_eq!(fs.open_file_count(), 0);
        assert!(fs.get_length(handle).is_err());
    }
}
