//! Consumidor host incremental da FIFO GX e executor de geometria 3D.
//!
//! Este adaptador liga a fila MMIO mantida pela GuestMemorySession ao executor
//! de software GX do renderer. O dono do loop guest deve chamar drain_guest_fifo
//! em seus pontos de sincronização e apresentar front_buffer ao compositor.

use core::fmt::{self, Display, Formatter};
use std::error::Error;
use std::mem;

use arkeon_ds_services::{DsVramMemorySnapshot, DsVramView};
use arkeon_eidos_native::hardware_3d::{
    EidosHardware3dBinding, EidosHardware3dDiagnostics, EidosHardware3dError,
    EidosHardware3dSession,
};
use arkeon_engine::guest_memory::GuestMemorySession;
use arkeon_renderer::g3d::{G3dError, G3dFrameBuffer};
use arkeon_renderer::gx_fifo::{GxFifoAssemblerError, GxFifoCommandAssembler, GxOpcode};
use arkeon_renderer::gx_vertex::{GxVertexEngine, GxVertexError};
use arkeon_renderer::vram::{Vram, VramError};

/// Largura do framebuffer de saída da Geometry Engine do DS.
pub const GX_FRAMEBUFFER_WIDTH: u32 = 256;
/// Altura do framebuffer de saída da Geometry Engine do DS.
pub const GX_FRAMEBUFFER_HEIGHT: u32 = 192;

const GX_IO_SNAPSHOT_BYTES: usize = 0x1_0000;
const GX_TEXTURE_DATA_BYTES: usize = 0x8_0000;
const GX_TEXTURE_PALETTE_BYTES: usize = 0x1_8000;

/// Erro durante o consumo da FIFO e execução dos comandos GX.
#[derive(Debug)]
pub enum GxGeometryHostError {
    /// Erro ao montar uma instrução a partir das entradas do PIPE.
    Assembler(GxFifoAssemblerError),
    /// Erro ao alocar o framebuffer 3D.
    Framebuffer(G3dError),
    /// Erro fatal ao executar ou rasterizar um comando GX.
    Vertex(GxVertexError),
    /// O snapshot físico ou o mapa dos bancos de VRAM é inválido.
    Vram(VramError),
    /// O motor 3D de hardware Eidos recusou o estado/comando GX.
    EidosHardware3d(EidosHardware3dError),
}

impl Display for GxGeometryHostError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Assembler(error) => write!(formatter, "falha ao montar comando GX: {error}"),
            Self::Framebuffer(error) => write!(formatter, "falha no framebuffer GX: {error}"),
            Self::Vertex(error) => write!(formatter, "falha ao executar geometria GX: {error}"),
            Self::Vram(error) => write!(formatter, "falha ao sincronizar VRAM para GX: {error}"),
            Self::EidosHardware3d(error) => write!(formatter, "motor 3D Eidos: {error}"),
        }
    }
}

impl Error for GxGeometryHostError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Assembler(error) => Some(error),
            Self::Framebuffer(error) => Some(error),
            Self::Vertex(error) => Some(error),
            Self::Vram(error) => Some(error),
            Self::EidosHardware3d(error) => Some(error),
        }
    }
}

impl From<GxFifoAssemblerError> for GxGeometryHostError {
    fn from(error: GxFifoAssemblerError) -> Self {
        Self::Assembler(error)
    }
}

impl From<G3dError> for GxGeometryHostError {
    fn from(error: G3dError) -> Self {
        Self::Framebuffer(error)
    }
}

impl From<GxVertexError> for GxGeometryHostError {
    fn from(error: GxVertexError) -> Self {
        Self::Vertex(error)
    }
}

impl From<VramError> for GxGeometryHostError {
    fn from(error: VramError) -> Self {
        Self::Vram(error)
    }
}

impl From<EidosHardware3dError> for GxGeometryHostError {
    fn from(error: EidosHardware3dError) -> Self {
        Self::EidosHardware3d(error)
    }
}

/// Resultado de uma chamada limitada de consumo do PIPE GX.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GxGeometryDrainReport {
    /// Entradas de opcode+parâmetro retiradas do PIPE.
    pub entries_consumed: usize,
    /// Comandos suportados que foram aplicados ao executor.
    pub commands_executed: usize,
    /// Comandos ainda não suportados pelo renderer.
    pub unsupported_commands: usize,
    /// Último opcode não suportado nesta chamada, se houver.
    pub last_unsupported_opcode: Option<u8>,
    /// Quantidade de fronteiras SWAP_BUFFERS rasterizadas nesta chamada.
    pub frame_boundaries: usize,
    /// Pixels que passaram no teste Z do renderer Rust de referência.
    pub rasterized_pixels: usize,
    /// Máscara de funcionalidades de hardware que o Eidos não reproduziu.
    pub eidos_unsupported_features: u32,
    /// Geometria, rejeições e lookup de textura do último SWAP_BUFFERS.
    pub eidos_diagnostics: EidosHardware3dDiagnostics,
    /// Indica que uma instrução ainda aguarda parâmetros para a próxima chamada.
    pub incomplete_command_pending: bool,
}

/// Empréstimos disjuntos usados durante uma drenagem da FIFO GX.
struct GxDrainContext<'state, 'session, 'memory> {
    assembler: &'state mut GxFifoCommandAssembler,
    vertex_engine: &'state mut GxVertexEngine,
    front_buffer: &'state mut G3dFrameBuffer,
    back_buffer: &'state mut G3dFrameBuffer,
    vram: &'state Vram,
    binding: &'state mut EidosHardware3dBinding<'session, 'memory>,
}

/// Adaptador host que monta comandos FIFO e os executa no GxVertexEngine.
///
/// A sessão não possui o loop guest: o host deve chamar drain_guest_fifo com
/// um orçamento por frame/tick. O assembler preserva parâmetros parciais entre
/// chamadas; SWAP_BUFFERS rasteriza para um framebuffer traseiro e troca os
/// buffers de software.
pub struct GxGeometryHostSession {
    assembler: GxFifoCommandAssembler,
    vertex_engine: GxVertexEngine,
    front_buffer: G3dFrameBuffer,
    back_buffer: G3dFrameBuffer,
    vram: Vram,
    vram_snapshot: DsVramMemorySnapshot,
    io_snapshot: Vec<u8>,
    texture_data_snapshot: Vec<u8>,
    texture_palette_snapshot: Vec<u8>,
    eidos: EidosHardware3dSession,
}

impl GxGeometryHostSession {
    /// Cria o executor GX e seus dois buffers RGBA/depth de 256×192.
    ///
    /// # Errors
    ///
    /// Retorna erro se os framebuffers não puderem ser alocados.
    pub fn new() -> Result<Self, GxGeometryHostError> {
        let front_buffer = G3dFrameBuffer::new(GX_FRAMEBUFFER_WIDTH, GX_FRAMEBUFFER_HEIGHT)?;
        let back_buffer = G3dFrameBuffer::new(GX_FRAMEBUFFER_WIDTH, GX_FRAMEBUFFER_HEIGHT)?;
        Ok(Self {
            assembler: GxFifoCommandAssembler::new(),
            vertex_engine: GxVertexEngine::new(),
            front_buffer,
            back_buffer,
            vram: Vram::new(),
            vram_snapshot: DsVramMemorySnapshot::default(),
            io_snapshot: vec![0; GX_IO_SNAPSHOT_BYTES],
            texture_data_snapshot: vec![0; GX_TEXTURE_DATA_BYTES],
            texture_palette_snapshot: vec![0; GX_TEXTURE_PALETTE_BYTES],
            eidos: EidosHardware3dSession::new(),
        })
    }

    /// Drena até max_entries entradas do PIPE e executa comandos completos.
    ///
    /// Comandos que ainda aguardam parâmetros permanecem no assembler para a
    /// próxima chamada. O serviço recebe o estado matricial atual ao final.
    ///
    /// # Errors
    ///
    /// Retorna erro para fluxo de opcodes intercalado, falha matricial/geométrica
    /// ou falha na rasterização. Comandos ainda não suportados são contabilizados
    /// no relatório e não interrompem a drenagem.
    pub fn drain_guest_fifo(
        &mut self,
        guest: &mut GuestMemorySession,
        max_entries: usize,
    ) -> Result<GxGeometryDrainReport, GxGeometryHostError> {
        let display = guest.display_memory_snapshot();
        guest.refresh_vram_memory_snapshot(&mut self.vram_snapshot);
        self.vram.sync_physical_snapshot(
            self.vram_snapshot.physical_bytes(),
            self.vram_snapshot.bank_controls(),
        )?;

        self.io_snapshot.fill(0);
        self.io_snapshot[..display.main_registers().len()]
            .copy_from_slice(display.main_registers());
        self.io_snapshot[0x304..0x306].copy_from_slice(display.power_control());
        self.io_snapshot[0x330..0x400]
            .copy_from_slice(guest.geometry_hardware_registers_snapshot());

        if !self.vram_snapshot.read_view(
            DsVramView::TextureData,
            0,
            &mut self.texture_data_snapshot,
        ) || !self.vram_snapshot.read_view(
            DsVramView::TexturePalette,
            0,
            &mut self.texture_palette_snapshot,
        ) {
            return Err(GxGeometryHostError::EidosHardware3d(
                EidosHardware3dError::NativeFailure(-3),
            ));
        }

        let mut binding = self.eidos.bind(
            &mut self.io_snapshot,
            &self.texture_data_snapshot,
            &self.texture_palette_snapshot,
        )?;
        if guest.take_geometry_matrix_stack_reset_request() {
            self.vertex_engine.acknowledge_gxstat_write();
            binding.acknowledge_stack_reset(guest.geometry_fifo_irq_mode())?;
        }

        guest.set_geometry_engine_busy(true);
        let drain_result = {
            let mut context = GxDrainContext {
                assembler: &mut self.assembler,
                vertex_engine: &mut self.vertex_engine,
                front_buffer: &mut self.front_buffer,
                back_buffer: &mut self.back_buffer,
                vram: &self.vram,
                binding: &mut binding,
            };
            Self::drain_inner(&mut context, guest, max_entries)
        };
        guest.set_geometry_engine_busy(false);

        let native_result = binding.finish()?;
        let mut report = drain_result?;
        guest.set_geometry_matrix_status(
            ((native_result.gxstat >> 8) & 0x1F) as u8,
            ((native_result.gxstat >> 13) & 1) as u8,
            false,
            native_result.gxstat & 0x8000 != 0,
        );
        guest.set_geometry_test_results(
            native_result.position_test.map(|value| value as i32),
            native_result.vector_test.map(|value| value as i16),
            native_result.gxstat & (1 << 1) != 0,
        );
        guest.set_geometry_hardware_results(
            native_result.ram_count,
            native_result.clip_matrix,
            native_result.vector_matrix,
        );
        if let Some(rgba) = native_result.rgba {
            self.front_buffer.replace_rgba8_bytes(&rgba)?;
        }
        report.eidos_unsupported_features = native_result.unsupported;
        report.eidos_diagnostics = native_result.diagnostics;
        report.incomplete_command_pending = self.assembler.is_waiting_for_parameters();
        Ok(report)
    }

    /// Framebuffer publicado no último SWAP_BUFFERS.
    #[must_use]
    pub const fn front_buffer(&self) -> &G3dFrameBuffer {
        &self.front_buffer
    }

    /// Estado do executor para diagnóstico e inspeção do host.
    #[must_use]
    pub const fn vertex_engine(&self) -> &GxVertexEngine {
        &self.vertex_engine
    }

    /// Indica se o assembler mantém um comando parcial entre chamadas.
    #[must_use]
    pub const fn has_incomplete_command(&self) -> bool {
        self.assembler.is_waiting_for_parameters()
    }

    fn drain_inner(
        context: &mut GxDrainContext<'_, '_, '_>,
        guest: &mut GuestMemorySession,
        max_entries: usize,
    ) -> Result<GxGeometryDrainReport, GxGeometryHostError> {
        let mut report = GxGeometryDrainReport::default();
        while report.entries_consumed < max_entries {
            let Some(entry) = guest.take_geometry_fifo_pipe_entry() else {
                break;
            };
            report.entries_consumed += 1;

            let Some(command) = context
                .assembler
                .push_entry(entry.opcode, entry.parameter)?
            else {
                continue;
            };

            match context
                .binding
                .submit_command(command.raw_opcode, &command.parameters)
            {
                Ok(()) => {
                    report.commands_executed += 1;
                }
                Err(EidosHardware3dError::NativeFailure(-2)) => {
                    report.unsupported_commands += 1;
                    report.last_unsupported_opcode = Some(command.raw_opcode);
                    continue;
                }
                Err(error) => return Err(error.into()),
            }

            let is_swap = command.opcode == GxOpcode::SwapBuffers;
            match context.vertex_engine.apply(&command) {
                Ok(()) => {
                    if is_swap {
                        let written = context
                            .vertex_engine
                            .rasterize_textured_into(context.back_buffer, context.vram)?;
                        report.rasterized_pixels = report.rasterized_pixels.saturating_add(written);
                        let _completed_triangles = context.vertex_engine.take_triangles();
                        mem::swap(context.front_buffer, context.back_buffer);
                        context.back_buffer.clear([0, 0, 0, 0], u32::MAX);
                        report.frame_boundaries += 1;
                    }
                }
                Err(GxVertexError::UnsupportedOpcode(_)) => {}
                Err(_) => {
                    // Eidos is the authoritative hardware 3D engine. The Rust
                    // executor remains a reference path and may not implement
                    // every legal DS matrix/lighting operation yet.
                }
            }
        }

        report.incomplete_command_pending = context.assembler.is_waiting_for_parameters();
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arkeon_ds_services::geometry_fifo::{
        GX_COMMAND_PORTS_ADDRESS_BASE, GX_GXFIFO_ADDRESS_BASE, GX_STATUS_ADDRESS,
    };
    use arkeon_ds_services::{DsVramView, VRAM_LCDC_ADDRESS_BASE, VRAMCNT_REGISTER_BASE};
    use arkeon_engine::guest_memory::{GuestAddress, GuestMemoryDomain};

    fn write_gxfifo(guest: &mut GuestMemorySession, value: u32) {
        guest
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(GX_GXFIFO_ADDRESS_BASE),
                value,
            )
            .unwrap();
    }

    fn write_gx_command(guest: &mut GuestMemorySession, opcode: u8, parameters: &[u32]) {
        let port = GuestAddress::new(GX_COMMAND_PORTS_ADDRESS_BASE + u32::from(opcode - 0x10) * 4);
        for parameter in parameters {
            guest
                .write_u32_le(GuestMemoryDomain::Arm9, port, *parameter)
                .unwrap();
        }
    }

    fn pack_vertex16(x: i16, y: i16, z: i16) -> [u32; 2] {
        [
            u32::from(x as u16) | (u32::from(y as u16) << 16),
            u32::from(z as u16),
        ]
    }

    #[test]
    fn consumer_preserves_matrix_command_across_drain_budgets() {
        let mut guest = GuestMemorySession::new(32, 16);
        write_gxfifo(&mut guest, 0x16);
        for parameter in 0..16 {
            write_gxfifo(&mut guest, parameter);
        }

        let mut host = GxGeometryHostSession::new().unwrap();
        let first = host.drain_guest_fifo(&mut guest, 3).unwrap();
        assert_eq!(first.entries_consumed, 3);
        assert_eq!(first.commands_executed, 0);
        assert!(first.incomplete_command_pending);

        let second = host.drain_guest_fifo(&mut guest, 13).unwrap();
        assert_eq!(second.entries_consumed, 13);
        assert_eq!(second.commands_executed, 1);
        assert!(!second.incomplete_command_pending);
        assert_eq!(host.vertex_engine().matrices().projection().rows()[0][0], 0);
    }

    #[test]
    fn swap_buffers_rasterizes_and_publishes_a_front_buffer() {
        let mut guest = GuestMemorySession::new(32, 16);
        write_gxfifo(&mut guest, 0x50);
        write_gxfifo(&mut guest, 0);

        let mut host = GxGeometryHostSession::new().unwrap();
        let report = host.drain_guest_fifo(&mut guest, 1).unwrap();
        assert_eq!(report.entries_consumed, 1);
        assert_eq!(report.commands_executed, 1);
        assert_eq!(report.frame_boundaries, 1);
        assert_eq!(host.front_buffer().width(), GX_FRAMEBUFFER_WIDTH);
        assert_eq!(host.front_buffer().height(), GX_FRAMEBUFFER_HEIGHT);
    }

    #[test]
    fn swap_buffers_samples_a_texture_written_through_guest_lcdc_vram() {
        let mut guest = GuestMemorySession::new(32, 16);

        // A é colocado temporariamente na janela LCDC para que o guest escreva
        // a imagem da textura no banco físico; depois é remapeado ao slot GX.
        guest
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(VRAMCNT_REGISTER_BASE),
                &[0x80],
            )
            .unwrap();
        let mut texture = Vec::with_capacity(8 * 8 * 2);
        for _ in 0..8 * 8 {
            texture.extend_from_slice(&0x801F_u16.to_le_bytes());
        }
        guest
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(VRAM_LCDC_ADDRESS_BASE),
                &texture,
            )
            .unwrap();
        guest
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(VRAMCNT_REGISTER_BASE),
                &[0x83],
            )
            .unwrap();

        // DISP3DCNT bit 0 habilita o acesso às texturas pela Geometry Engine.
        guest
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0400_0060),
                &1_u16.to_le_bytes(),
            )
            .unwrap();

        // O teste Z do DS só aceita o polígono se o plano de limpeza estiver
        // na profundidade distante (0x7FFF), como a inicialização GX Platinum.
        guest
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0400_0354),
                &0x7FFF_u16.to_le_bytes(),
            )
            .unwrap();

        // O slot GX recebe os mesmos bytes que o guest gravou no banco A.
        let snapshot = guest.vram_memory_snapshot();
        let mut first_texel = [0_u8; 2];
        assert!(snapshot.read_view(DsVramView::TextureData, 0, &mut first_texel));
        assert_eq!(first_texel, 0x801F_u16.to_le_bytes());

        // Configura textura direta 8×8, paleta não usada, cor branca e alpha
        // máximo. Habilita ambas as faces: o Eidos aplica o culling real do DS.
        // O triângulo cobre o centro do framebuffer 256×192.
        write_gx_command(&mut guest, 0x29, &[(31 << 16) | (1 << 6) | (1 << 7)]);
        write_gx_command(&mut guest, 0x2A, &[7 << 26]);
        write_gx_command(&mut guest, 0x2B, &[0]);
        write_gx_command(&mut guest, 0x20, &[0x7FFF]);
        write_gx_command(&mut guest, 0x22, &[0]);
        write_gx_command(&mut guest, 0x40, &[0]);

        for [xy, z] in [
            pack_vertex16(-4096, -4096, 0),
            pack_vertex16(4096, -4096, 0),
            pack_vertex16(0, 4096, 0),
        ] {
            write_gx_command(&mut guest, 0x23, &[xy, z]);
        }
        write_gx_command(&mut guest, 0x50, &[0]);

        let mut host = GxGeometryHostSession::new().unwrap();
        let report = host.drain_guest_fifo(&mut guest, 13).unwrap();

        assert_eq!(report.entries_consumed, 13);
        assert_eq!(report.frame_boundaries, 1);
        assert!(report.rasterized_pixels > 0);
        assert_eq!(
            host.front_buffer().color()[96 * 256 + 128],
            [255, 0, 0, 255],
            "Eidos 3D diagnostics: {:#?}",
            report.eidos_diagnostics
        );
    }

    #[test]
    fn box_test_executes_and_publishes_its_result_without_stalling_pipe() {
        let mut guest = GuestMemorySession::new(32, 16);
        let box_test_port = GuestAddress::new(GX_COMMAND_PORTS_ADDRESS_BASE + 0x60 * 4);
        for parameter in [0x10, 0x20, 0x30] {
            guest
                .write_u32_le(GuestMemoryDomain::Arm9, box_test_port, parameter)
                .unwrap();
        }

        let mut host = GxGeometryHostSession::new().unwrap();
        let report = host.drain_guest_fifo(&mut guest, 3).unwrap();

        assert_eq!(report.entries_consumed, 3);
        assert_eq!(report.commands_executed, 1);
        assert_eq!(report.unsupported_commands, 0);
        assert_eq!(report.last_unsupported_opcode, None);
        assert!(host.vertex_engine().box_test_result());
        let gxstat = guest
            .read_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(GX_STATUS_ADDRESS),
            )
            .unwrap();
        assert_ne!(gxstat & (1 << 1), 0);
    }

    #[test]
    fn gxstat_write_resets_projection_and_texture_stack_pointers() {
        let mut guest = GuestMemorySession::new(32, 16);
        let status = GuestAddress::new(GX_STATUS_ADDRESS);
        let mut host = GxGeometryHostSession::new().unwrap();

        // O hardware inicia em POSITION. Seleciona PROJECTION explicitamente
        // para que esta verificação teste o ponteiro do modo correto.
        write_gx_command(&mut guest, 0x10, &[0]);
        host.drain_guest_fifo(&mut guest, 1).unwrap();
        write_gxfifo(&mut guest, 0x11);
        write_gxfifo(&mut guest, 0);
        host.drain_guest_fifo(&mut guest, 1).unwrap();
        assert_eq!(
            (guest.read_u32_le(GuestMemoryDomain::Arm9, status).unwrap() >> 13) & 1,
            1
        );

        write_gxfifo(&mut guest, 0x10);
        write_gxfifo(&mut guest, 3);
        host.drain_guest_fifo(&mut guest, 1).unwrap();
        host.drain_guest_fifo(&mut guest, 1).unwrap();
        write_gxfifo(&mut guest, 0x11);
        write_gxfifo(&mut guest, 0);
        host.drain_guest_fifo(&mut guest, 1).unwrap();
        assert_eq!(host.vertex_engine().matrices().texture_stack_pointer(), 1);

        guest
            .write_u32_le(GuestMemoryDomain::Arm9, status, 1 << 15)
            .unwrap();
        host.drain_guest_fifo(&mut guest, 0).unwrap();
        assert_eq!(
            host.vertex_engine().matrices().projection_stack_pointer(),
            0
        );
        assert_eq!(host.vertex_engine().matrices().texture_stack_pointer(), 0);
        assert!(!host.vertex_engine().matrices().stack_error());
    }

    #[test]
    fn original_platinum_scene_swap_flows_through_session_and_eidos_renderer() {
        let _irq_guard = arkeon_engine::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut guest = GuestMemorySession::new(16 * 1024, 16 * 1024);

        {
            let _binding = arkeon_engine::platinum_boot_ffi::bind_platinum_boot_api(&mut guest);
            arkeon_engine::platinum_scene_ffi::run_original_platinum_scene_state_init();

            assert!(
                arkeon_engine::platinum_scene_ffi::run_original_platinum_g3x_reset(),
                "G3_ResetG3X original deve ser aceito pela sessão"
            );
            assert!(
                arkeon_engine::platinum_scene_ffi::run_original_platinum_scene_swap_request(0, 0),
                "G3_RequestSwapBuffers/sub_020241CC original deve enfileirar o swap"
            );
        }

        let mut host = GxGeometryHostSession::new().unwrap();
        let report = host.drain_guest_fifo(&mut guest, 4).unwrap();

        assert_eq!(report.entries_consumed, 4);
        assert_eq!(report.commands_executed, 4);
        assert_eq!(report.unsupported_commands, 0);
        assert_eq!(report.frame_boundaries, 1);
        assert_eq!(host.front_buffer().width(), GX_FRAMEBUFFER_WIDTH);
        assert_eq!(host.front_buffer().height(), GX_FRAMEBUFFER_HEIGHT);
    }

    #[test]
    fn repeated_drains_reuse_snapshot_buffers() {
        let mut guest = GuestMemorySession::new(32, 16);
        let mut host = GxGeometryHostSession::new().unwrap();

        let io_pointer = host.io_snapshot.as_ptr();
        let texture_pointer = host.texture_data_snapshot.as_ptr();
        let palette_pointer = host.texture_palette_snapshot.as_ptr();
        let vram_pointer = host.vram_snapshot.physical_bytes().as_ptr();

        host.drain_guest_fifo(&mut guest, 1).unwrap();
        host.drain_guest_fifo(&mut guest, 1).unwrap();

        assert_eq!(host.io_snapshot.as_ptr(), io_pointer);
        assert_eq!(host.texture_data_snapshot.as_ptr(), texture_pointer);
        assert_eq!(host.texture_palette_snapshot.as_ptr(), palette_pointer);
        assert_eq!(host.vram_snapshot.physical_bytes().as_ptr(), vram_pointer);
    }
}
