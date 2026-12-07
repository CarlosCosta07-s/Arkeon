//! Ponte entre snapshots guest de Platinum, o renderer 2D e o presenter host.
//!
//! A máquina de jogo continua em arkeon-engine, independente de GPU e janela.
//! Este crate de plataforma lê snapshots imutáveis da GuestMemorySession,
//! transforma-os em uma cena de hardware 2D e opcionalmente envia o canvas ao
//! WGPU. Nenhuma API de janela entra no renderer puro.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_engine::guest_memory::GuestMemorySession;
use arkeon_renderer::hardware_2d::{
    Hardware2dError, Hardware2dMemory, Hardware2dPairFrame, Hardware2dRenderer,
};
use arkeon_renderer::present::PresentationLayout;

use crate::{HostRenderError, HostRenderHandle};

/// Erros ao obter snapshots, renderizar ou apresentar um frame 2D.
#[derive(Debug)]
pub enum Hardware2dHostError {
    /// O renderer encontrou estado guest inválido ou recurso ainda não suportado.
    Renderer(Hardware2dError),
    /// O presenter host recusou o canvas final.
    Presenter(HostRenderError),
}

impl Display for Hardware2dHostError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Renderer(error) => write!(formatter, "renderer 2D: {error}"),
            Self::Presenter(error) => write!(formatter, "presenter 2D: {error}"),
        }
    }
}

impl Error for Hardware2dHostError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Renderer(error) => Some(error),
            Self::Presenter(error) => Some(error),
        }
    }
}

impl From<Hardware2dError> for Hardware2dHostError {
    fn from(error: Hardware2dError) -> Self {
        Self::Renderer(error)
    }
}

impl From<HostRenderError> for Hardware2dHostError {
    fn from(error: HostRenderError) -> Self {
        Self::Presenter(error)
    }
}

/// Sessão de renderização 2D host, com mapas VRAM reutilizados entre quadros.
///
/// O objeto não possui ROM nem dados extraídos. Em cada chamada, lê snapshots
/// da GuestMemorySession e usa o estado que o código guest escreveu.
pub struct Hardware2dHostSession {
    renderer: Hardware2dRenderer,
    layout: PresentationLayout,
}

impl Hardware2dHostSession {
    /// Cria uma sessão host para o layout dual/single informado.
    #[must_use]
    pub fn new(layout: PresentationLayout) -> Self {
        Self {
            renderer: Hardware2dRenderer::new(),
            layout,
        }
    }

    /// Atualiza o layout sem recriar os mapas persistentes de VRAM.
    pub fn set_layout(&mut self, layout: PresentationLayout) {
        self.layout = layout;
    }

    /// Layout usado no próximo quadro.
    #[must_use]
    pub const fn layout(&self) -> PresentationLayout {
        self.layout
    }

    /// Renderiza as duas telas a partir do estado atual da sessão guest.
    ///
    /// Os snapshots são capturados sequencialmente. O chamador deve executar
    /// este método na fronteira do frame em que o estado visual já foi
    /// confirmado, depois das escritas guest e do commit de VBlank.
    pub fn render(
        &mut self,
        guest: &GuestMemorySession,
    ) -> Result<Hardware2dPairFrame, Hardware2dHostError> {
        let display = guest.display_memory_snapshot();
        let vram = guest.vram_memory_snapshot();
        let memory = Hardware2dMemory {
            main_registers: display.main_registers(),
            sub_registers: display.sub_registers(),
            palette_ram: display.palette_ram(),
            oam: display.oam(),
            vram_physical_bytes: vram.physical_bytes(),
            vram_bank_controls: vram.bank_controls(),
        };
        self.renderer
            .render_pair(&memory, self.layout)
            .map_err(Hardware2dHostError::Renderer)
    }

    /// Renderiza o estado guest e envia o canvas composto para o presenter.
    ///
    /// O frame completo é retornado para diagnóstico/captura depois que o
    /// presenter aceita o upload. Uma falha de apresentação não altera o estado
    /// guest nem descarta a sessão persistente do renderer.
    pub fn render_and_submit(
        &mut self,
        guest: &GuestMemorySession,
        output: &HostRenderHandle,
    ) -> Result<Hardware2dPairFrame, Hardware2dHostError> {
        let frame = self.render(guest)?;
        output.submit_frame(&frame.presented)?;
        Ok(frame)
    }

    /// Geração atual do mapa/dados VRAM do renderer persistente.
    #[must_use]
    pub const fn vram_generation(&self) -> u64 {
        self.renderer.vram_generation()
    }
}

#[cfg(test)]
mod tests {
    use arkeon_ds_services::{
        DISPLAY_MAIN_REGISTERS_BASE, DS_PALETTE_RAM_BASE, VRAMCNT_REGISTER_BASE,
    };
    use arkeon_engine::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
    use arkeon_renderer::present::{PresentationLayout, ScreenArrangement};

    use super::Hardware2dHostSession;

    fn guest_with_text_bg() -> GuestMemorySession {
        let mut guest = GuestMemorySession::new(64, 64);
        let domain = GuestMemoryDomain::Arm9;
        guest
            .write(
                domain,
                GuestAddress::new(VRAMCNT_REGISTER_BASE),
                &[0x81],
            )
            .expect("mapear banco A para Main BG");
        guest
            .write(
                domain,
                GuestAddress::new(DISPLAY_MAIN_REGISTERS_BASE),
                &0x0001_0100_u32.to_le_bytes(),
            )
            .expect("habilitar BG0 no main engine");
        guest
            .write(
                domain,
                GuestAddress::new(DISPLAY_MAIN_REGISTERS_BASE + 0x08),
                &0_u16.to_le_bytes(),
            )
            .expect("configurar BG0 texto");
        guest
            .write(
                domain,
                GuestAddress::new(DS_PALETTE_RAM_BASE + 2),
                &0x001F_u16.to_le_bytes(),
            )
            .expect("definir vermelho na paleta BG");

        let mut tile_map_and_data = vec![0_u8; 64];
        tile_map_and_data[..2].copy_from_slice(&1_u16.to_le_bytes());
        tile_map_and_data[32..64].fill(0x11);
        guest
            .write(
                domain,
                GuestAddress::new(0x0600_0000),
                &tile_map_and_data,
            )
            .expect("escrever mapa e tile BG");
        guest
    }

    #[test]
    fn guest_memory_snapshot_flows_through_renderer_into_dual_screen_canvas() {
        let guest = guest_with_text_bg();
        let layout = PresentationLayout::Dual {
            arrangement: ScreenArrangement::Stacked,
            gap: 0,
            swap_screens: false,
        };
        let mut renderer = Hardware2dHostSession::new(layout);
        let frame = renderer.render(&guest).expect("renderizar snapshots guest");

        assert_eq!(frame.main.pixels[0], [255, 0, 0, 255]);
        assert_eq!(frame.sub.pixels[0], [0, 0, 0, 255]);
        assert_eq!((frame.presented.width, frame.presented.height), (256, 384));
        assert!(frame.main.warnings.is_empty());
        assert_eq!(renderer.vram_generation(), 1);
    }

    #[test]
    fn repeated_frames_reuse_vram_maps_and_follow_palette_writes() {
        let mut guest = guest_with_text_bg();
        let mut renderer = Hardware2dHostSession::new(PresentationLayout::default());

        let first = renderer.render(&guest).expect("primeiro quadro");
        assert_eq!(first.main.pixels[0], [255, 0, 0, 255]);
        let first_generation = renderer.vram_generation();

        guest
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(DS_PALETTE_RAM_BASE + 2),
                &0x03E0_u16.to_le_bytes(),
            )
            .expect("atualizar a paleta em guest memory");
        let second = renderer.render(&guest).expect("segundo quadro");

        assert_eq!(second.main.pixels[0], [0, 255, 0, 255]);
        assert_eq!(renderer.vram_generation(), first_generation);
    }
}
