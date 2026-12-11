//! Ponte tipada entre a tabela ARM9 y9 do cartucho e o loader Nitro nativo.
//!
//! A tabela é validada por arkeon-cartridge antes de chegar aqui. Esta camada
//! apenas converte cada registro para o wire ABI de FSOverlayInfoHeader e
//! instala a cópia no registry C; ela não carrega payloads nem executa overlays.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_cartridge::{NdsOverlayTable, OverlayProcessor};

const MAX_NATIVE_OVERLAY_ENTRIES: usize = 256;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct FsOverlayInfoHeader {
    id: u32,
    ram_address: u32,
    ram_size: u32,
    bss_size: u32,
    static_init_start: u32,
    static_init_end: u32,
    file_id: u32,
    compressed_and_flags: u32,
}

unsafe extern "C" {
    fn Arkeon_NitroOverlay_InstallTable(
        entries: *const FsOverlayInfoHeader,
        count: u32,
    ) -> i32;
    fn Arkeon_NitroOverlay_Reset();
}

/// Falha ao instalar a tabela y9 no registry C do loader nativo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayTableInstallError {
    /// O loader nativo deste crate executa somente overlays ARM9.
    WrongProcessor(OverlayProcessor),
    /// O registry C tem capacidade fixa de 256 registros.
    TooManyEntries(usize),
    /// O loader Nitro indexa a tabela por ID; a tabela precisa estar em ordem.
    NonContiguousId {
        /// Índice esperado do registro.
        index: usize,
        /// ID encontrado no registro.
        actual: u32,
    },
    /// O número de registros não cabe no contador u32 do contrato C.
    CountOverflow,
    /// A conversão não conseguiu reservar o buffer de ABI.
    AllocationFailed(usize),
    /// O registry C recusou o conteúdo depois da validação Rust.
    RegistryRejected(i32),
}

impl Display for OverlayTableInstallError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongProcessor(processor) => write!(
                formatter,
                "o loader nativo Platinum aceita somente a tabela ARM9, não {processor}"
            ),
            Self::TooManyEntries(count) => write!(
                formatter,
                "a tabela y9 contém {count} registros; o limite do loader é {MAX_NATIVE_OVERLAY_ENTRIES}"
            ),
            Self::NonContiguousId { index, actual } => write!(
                formatter,
                "a tabela y9 está fora de ordem no índice {index}: ID encontrado {actual}"
            ),
            Self::CountOverflow => formatter.write_str(
                "a quantidade de registros y9 não cabe no contador u32 do loader",
            ),
            Self::AllocationFailed(count) => write!(
                formatter,
                "não foi possível reservar a conversão ABI de {count} registros y9"
            ),
            Self::RegistryRejected(status) => write!(
                formatter,
                "o registry C do loader recusou a tabela y9 (código {status})"
            ),
        }
    }
}

impl Error for OverlayTableInstallError {}

/// Instala a tabela ARM9 real da sessão no registry usado por game_overlay.c.
///
/// NdsOverlayTable já validou limites FAT, intervalos RAM, duplicidade de IDs
/// e tamanho dos registros. O contrato C adicionalmente exige IDs contíguos e
/// em ordem, pois FS_LoadOverlayInfo indexa a tabela diretamente pelo ID.
pub fn install_arm9_overlay_table(
    table: &NdsOverlayTable,
) -> Result<(), OverlayTableInstallError> {
    if table.processor() != OverlayProcessor::Arm9 {
        return Err(OverlayTableInstallError::WrongProcessor(table.processor()));
    }

    let count = table.len();
    if count > MAX_NATIVE_OVERLAY_ENTRIES {
        return Err(OverlayTableInstallError::TooManyEntries(count));
    }
    let count_u32 = u32::try_from(count).map_err(|_| OverlayTableInstallError::CountOverflow)?;

    let mut wire_entries = Vec::new();
    wire_entries
        .try_reserve_exact(count)
        .map_err(|_| OverlayTableInstallError::AllocationFailed(count))?;

    for (index, entry) in table.entries().iter().enumerate() {
        let expected_id =
            u32::try_from(index).map_err(|_| OverlayTableInstallError::CountOverflow)?;
        if entry.id != expected_id {
            return Err(OverlayTableInstallError::NonContiguousId {
                index,
                actual: entry.id,
            });
        }

        wire_entries.push(FsOverlayInfoHeader {
            id: entry.id,
            ram_address: entry.ram_address,
            ram_size: entry.ram_size,
            bss_size: entry.bss_size,
            static_init_start: entry.static_init_start,
            static_init_end: entry.static_init_end,
            file_id: entry.file_id,
            compressed_and_flags: (entry.compressed_size & 0x00FF_FFFF)
                | (u32::from(entry.flags) << 24),
        });
    }

    // SAFETY: FsOverlayInfoHeader tem representação C de oito palavras (32
    // bytes). O buffer permanece vivo e imutável pela duração síncrona da
    // chamada; o loader C valida e copia todos os registros antes de retornar.
    let status = unsafe {
        Arkeon_NitroOverlay_InstallTable(wire_entries.as_ptr(), count_u32)
    };
    if status != 0 {
        return Err(OverlayTableInstallError::RegistryRejected(status));
    }

    Ok(())
}

/// Remove a tabela e os estados de residência antes de descartar uma sessão.
///
/// Deve ser chamado somente depois que nenhuma thread, callback ou aplicação
/// do jogo puder acessar o loader nativo.
pub fn reset_arm9_overlay_table() {
    // SAFETY: o chamador do reset de máquina garante que não há código do jogo
    // em execução nem callbacks ativos.
    unsafe { Arkeon_NitroOverlay_Reset() };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fs_overlay_info_header_matches_the_nitro_wire_record() {
        assert_eq!(std::mem::size_of::<FsOverlayInfoHeader>(), 32);
        assert_eq!(std::mem::align_of::<FsOverlayInfoHeader>(), 4);
    }
}
