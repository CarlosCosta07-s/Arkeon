//! Tipos do proprietário persistente do `InitSystem` original de Platinum.
//!
//! Referência Eidos consultada: `Project-Holon/eidos` main
//! `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce` (08/12/2026), `docs/boot.md`
//! e `docs/runtime.md`. No Eidos, o código de boot do jogo roda uma única vez
//! sobre um espaço de endereços DS mantido vivo pelo port; o frame posterior é
//! dirigido pelo mesmo proprietário, e um reset só ocorre depois de parar
//! todas as threads do jogo. O Arkeon aplica o mesmo contrato com código
//! próprio: o `GameRuntime` mantém a sessão ARM9, o NitroFS e o relatório do
//! `InitSystem` até `Stopped`, e reabre as bindings C para cada chamada de jogo
//! seguinte, em vez de um diagnóstico que descarta tudo ao retornar.

use std::fmt::{self, Debug, Formatter};
use std::io::{Read, Seek};

use crate::nitro_fs_runtime::NitroFsRuntime;
use crate::platinum_init_system::PlatinumInitSystemReport;
use crate::platinum_post_init::PlatinumPostInitReport;

/// Leitor de cartucho que o runtime pode possuir durante toda a sessão.
pub trait PlatinumCartridgeRead: Read + Seek + Send {}

impl<T: Read + Seek + Send> PlatinumCartridgeRead for T {}

/// Leitor de cartucho apagado por tipo, possuído pelo NitroFS persistente.
pub type PlatinumCartridgeReader = Box<dyn PlatinumCartridgeRead>;

/// NitroFS possuído pelo `GameRuntime` e vinculado a `FS_*` durante o jogo.
pub type PlatinumNitroFsRuntime = NitroFsRuntime<'static, PlatinumCartridgeReader>;

/// Envoltório que permite guardar o NitroFS no `GameRuntime` (que é `Debug`).
pub(crate) struct PlatinumNitroFsSlot(pub(crate) PlatinumNitroFsRuntime);

impl Debug for PlatinumNitroFsSlot {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PlatinumNitroFsSlot")
            .field("initialized", &self.0.is_initialized())
            .field("tables_loaded", &self.0.loaded_tables().is_some())
            .finish_non_exhaustive()
    }
}

/// Estado do `InitSystem` original dentro do proprietário persistente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatinumSystemBootState {
    /// `InitSystem` ainda não foi chamado nesta sessão.
    NotStarted,
    /// `InitSystem`, `InitVRAM` e `InitKeypadAndTouchpad` concluíram.
    Initialized(Box<PlatinumSystemBootReport>),
    /// Uma das rotinas originais falhou; a sessão não pode repetir o boot.
    ///
    /// Heaps, `gSystem` e a Main RAM podem ter sido parcialmente escritos pelo
    /// código C. Como no Eidos, a recuperação é descartar a sessão inteira
    /// depois de `Stopped`, nunca reexecutar o boot sobre o mesmo estado.
    Failed,
}

/// Evidências do boot original retidas pelo runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatinumSystemBootReport {
    /// Resultado observado depois de `InitSystem`.
    pub init_system: PlatinumInitSystemReport,
    /// Resultado observado depois de `InitVRAM` e `InitKeypadAndTouchpad`.
    pub post_init: PlatinumPostInitReport,
}

/// Resultado de `GameRuntime::reset_platinum_machine`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatinumMachineResetReport {
    /// Estado do boot original antes do reset.
    pub previous_boot_state: PlatinumSystemBootState,
    /// A sessão ARM9 (Main RAM guest) foi liberada depois do reset.
    pub released_guest_session: bool,
    /// O NitroFS da sessão foi liberado depois do reset.
    pub released_nitro_fs: bool,
    /// O arquivo .sav da sessão foi liberado depois do reset.
    pub released_backup_session: bool,
    /// O objeto SaveData foi devolvido ao heap SAVE antes do reset.
    pub released_save_data: bool,
}
