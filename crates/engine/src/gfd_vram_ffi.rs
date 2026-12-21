//! NNS GFD allocation callbacks bound to the active ARM9 guest session.
//!
//! The C-facing Nitro entry points live with the Platinum adapters. These
//! callbacks route allocation state to GuestMemorySession so separate emulator
//! instances cannot share free lists or receive colliding keys.

use std::sync::Once;

use crate::ds_address_ffi::with_active_session_mut;
use crate::guest_memory::GuestMemoryDomain;

static NNS_GFD_CALLBACKS: Once = Once::new();

/// Applies a G3DPipeline VRAM window to the currently bound ARM9 session.
extern "C" fn arkeon_gfd_configure_vram_limits(texture_bytes: u32, palette_bytes: u32) -> i32 {
    let configured = with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9
            && session.gfd_configure_vram_limits(texture_bytes, palette_bytes)
    });
    i32::from(configured == Some(true))
}

/// Installs process-stable C callbacks; allocations themselves remain per session.
#[allow(unsafe_code)]
pub(crate) fn install_nns_gfd_callbacks() {
    NNS_GFD_CALLBACKS.call_once(|| {
        unsafe extern "C" {
            fn Arkeon_NNS_GfdSetCallbacks(
                alloc_texture: extern "C" fn(u32, u32, u32) -> u32,
                free_texture: extern "C" fn(u32) -> i32,
                alloc_palette: extern "C" fn(u32, u32, u32) -> u32,
                free_palette: extern "C" fn(u32) -> i32,
                configure_vram_limits: extern "C" fn(u32, u32) -> i32,
            );
        }

        // SAFETY: C retains only process-lifetime function pointers. Each
        // callback consults the current thread binding and no session pointer
        // is captured or stored by the C adapter.
        unsafe {
            Arkeon_NNS_GfdSetCallbacks(
                nns_gfd_alloc_texture,
                nns_gfd_free_texture,
                nns_gfd_alloc_palette,
                nns_gfd_free_palette,
                arkeon_gfd_configure_vram_limits,
            );
        }
    });
}

extern "C" fn nns_gfd_alloc_texture(size: u32, compressed_4x4: u32, _options: u32) -> u32 {
    with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return 0;
        }
        session
            .gfd_alloc_texture_vram(size, compressed_4x4 != 0)
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

extern "C" fn nns_gfd_free_texture(key: u32) -> i32 {
    let freed = with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9 && session.gfd_free_texture_vram(key)
    });
    i32::from(freed == Some(true))
}

extern "C" fn nns_gfd_alloc_palette(size: u32, four_colour: u32, _options: u32) -> u32 {
    with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return 0;
        }
        session
            .gfd_alloc_palette_vram(size, four_colour != 0)
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

extern "C" fn nns_gfd_free_palette(key: u32) -> i32 {
    let freed = with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9 && session.gfd_free_palette_vram(key)
    });
    i32::from(freed == Some(true))
}

#[cfg(test)]
mod tests {
    use super::{
        arkeon_gfd_configure_vram_limits, nns_gfd_alloc_palette, nns_gfd_alloc_texture,
        nns_gfd_free_palette, nns_gfd_free_texture, with_active_session_mut,
    };
    use crate::ds_address_ffi::bind_ds_address_api;
    use crate::guest_memory::{GuestMemoryDomain, GuestMemorySession};
    use crate::gx_vram_ffi::{gx_set_bank_for_tex, gx_set_bank_for_tex_pltt};

    #[test]
    fn pipeline_vram_limits_are_applied_to_the_current_arm9_session() {
        assert_eq!(arkeon_gfd_configure_vram_limits(0x40000, 0x8000), 0);

        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        assert_eq!(arkeon_gfd_configure_vram_limits(0x40000, 0x8000), 1);

        gx_set_bank_for_tex(0x003); // A/B texture slots expose 256 KiB.
        gx_set_bank_for_tex_pltt(0x010); // E texture-palette slot exposes 64 KiB.

        let texture = nns_gfd_alloc_texture(0x40000, 0, 0);
        assert_ne!(
            texture, 0,
            "configured 256 KiB texture window is allocatable"
        );
        assert_eq!(
            nns_gfd_alloc_texture(16, 0, 0),
            0,
            "texture allocation cannot cross the configured window"
        );

        let palette = nns_gfd_alloc_palette(0x8000, 0, 0);
        assert_ne!(palette, 0, "configured palette window is allocatable");
        assert_eq!(
            nns_gfd_alloc_palette(8, 0, 0),
            0,
            "palette allocation cannot cross the configured window"
        );
    }

    #[test]
    fn gfd_callbacks_allocate_and_free_against_the_bound_session() {
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        gx_set_bank_for_tex(0x003); // A/B texture slots.
        gx_set_bank_for_tex_pltt(0x010); // E texture-palette slot.

        let normal = nns_gfd_alloc_texture(32, 0, 0);
        let compressed = nns_gfd_alloc_texture(32, 1, 0);
        let palette = nns_gfd_alloc_palette(8, 1, 0);

        assert_ne!(normal, 0);
        assert_ne!(compressed, 0);
        assert_ne!(palette, 0);
        assert_ne!(normal, compressed);
        assert_eq!(normal >> 31, 0);
        assert_eq!(compressed >> 31, 1);
        assert_eq!((palette & 0xffff) << 3, 0);

        assert_eq!(nns_gfd_free_texture(normal), 1);
        assert_eq!(nns_gfd_free_texture(normal), 0);
        assert_eq!(nns_gfd_free_texture(compressed), 1);
        assert_eq!(nns_gfd_free_palette(palette), 1);
        assert_eq!(nns_gfd_free_palette(palette), 0);
    }

    #[test]
    fn platinum_c_gfd_symbols_allocate_and_release_session_vram_keys() {
        unsafe extern "C" {
            fn Arkeon_Pokeplatinum_NnsGfdAllocatorProbe() -> i32;
        }

        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        gx_set_bank_for_tex(0x003); // A/B texture slots.
        gx_set_bank_for_tex_pltt(0x010); // E texture-palette slot.

        // SAFETY: the C probe makes synchronous calls through the callbacks
        // installed by the live ARM9 binding and does not retain session pointers.
        let status = unsafe { Arkeon_Pokeplatinum_NnsGfdAllocatorProbe() };
        assert_eq!(status, 0, "Platinum NNS GFD probe failed at stage {status}");
    }

    #[test]
    fn platinum_material_texture_and_palette_bind_probe_updates_nitro_records() {
        unsafe extern "C" {
            fn Arkeon_NNS_G3dMaterialBindProbe() -> i32;
        }

        // SAFETY: the C probe builds all model/TEX0 data on its own stack and
        // invokes the bounded material-dictionary binding helpers synchronously.
        let status = unsafe { Arkeon_NNS_G3dMaterialBindProbe() };
        assert_eq!(
            status, 0,
            "NNS material bind probe failed at stage {status}"
        );
    }

    #[test]
    fn nns_default_setup_uploads_a_btx0_resource_into_session_vram() {
        use crate::gx_vram_ffi::{gx_set_bank_for_tex, gx_set_bank_for_tex_pltt};
        use arkeon_ds_services::DsVramView;

        unsafe extern "C" {
            fn Arkeon_Pokeplatinum_NnsG3dDefaultSetupProbe() -> i32;
        }

        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        gx_set_bank_for_tex(0x001); // VRAM A, 128 KiB texture slot.
        gx_set_bank_for_tex_pltt(0x010); // VRAM E, texture-palette slot.

        // SAFETY: the C probe owns the outer BTX0 and TEX0 buffers on its
        // stack and executes default setup synchronously under this session.
        let status = unsafe { Arkeon_Pokeplatinum_NnsG3dDefaultSetupProbe() };
        assert_eq!(
            status, 0,
            "NNS default setup probe failed at stage {status}"
        );

        let snapshot = with_active_session_mut(|active, _| active.vram_memory_snapshot())
            .expect("session remains bound");
        let expected_texture: [u8; 16] = core::array::from_fn(|index| 0x21 + index as u8);
        let expected_palette: [u8; 8] = core::array::from_fn(|index| 0x61 + index as u8);
        let mut texture = [0_u8; 16];
        let mut palette = [0_u8; 8];

        assert!(snapshot.read_view(DsVramView::TextureData, 0, &mut texture));
        assert!(snapshot.read_view(DsVramView::TexturePalette, 0, &mut palette));
        assert_eq!(texture, expected_texture);
        assert_eq!(palette, expected_palette);
    }

    #[test]
    fn material_register_merge_matches_nitro_global_and_local_masks() {
        unsafe extern "C" {
            fn Arkeon_NNS_G3dMaterialStateMergeProbe() -> i32;
        }

        // SAFETY: the probe only combines stack-owned material fields and
        // deterministic global-state arrays; it does not access guest memory.
        let status = unsafe { Arkeon_NNS_G3dMaterialStateMergeProbe() };
        assert_eq!(
            status, 0,
            "NNS material register merge probe failed at stage {status}"
        );
    }

    #[test]
    fn eidos_sbc_parser_preserves_material_per_draw_occurrence() {
        unsafe extern "C" {
            fn arkeon_eidos_sbc_draw_material_probe() -> i32;
        }

        // SAFETY: the Eidos probe builds a bounded in-memory SBC stream and
        // frees its temporary draw list before returning.
        let status = unsafe { arkeon_eidos_sbc_draw_material_probe() };
        assert_eq!(
            status, 0,
            "Eidos SBC material/draw probe failed at stage {status}"
        );
    }

    #[test]
    #[allow(unsafe_code)]
    fn easy3d_pipeline_lifecycle_is_session_bound_and_idempotent() {
        use arkeon_ds_services::os_arena_ffi::{
            Arkeon_ConfigurePlatinumMainArena, OS_InitArena, bind_platinum_main_arena_backing,
        };
        use arkeon_ds_services::platinum_arm9_memory::{
            PLATINUM_ARM9_MAIN_ARENA_HI, PLATINUM_ARM9_MAIN_RAM_BASE,
            PLATINUM_ARM9_MAIN_RAM_END,
        };
        use arkeon_ds_services::platinum_heap_ffi::Arkeon_InitializePlatinumHeapSystem;

        unsafe extern "C" {
            fn Arkeon_Easy3D_PipelineLifecycleProbe() -> i32;
        }

        // Easy3D allocates G3DPipelineBuffers from HEAP_ID_SYSTEM. Recreate the
        // same prerequisites as the real startup path: a four-MiB guest Main
        // RAM region, Main Arena aliasing that exact backing, and Platinum's
        // root ExpHeaps. The previous 4-KiB-only fixture omitted all of this.
        let _global_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // SAFETY: the shared test lock guarantees there is no active Platinum
        // worker, IRQ callback or outstanding arena pointer from another test.
        unsafe { crate::platinum_machine_reset::reset_platinum_machine_globals() };

        let main_ram_bytes = (PLATINUM_ARM9_MAIN_RAM_END - PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let mut session = GuestMemorySession::new(main_ram_bytes, main_ram_bytes);
        let main_ram_region = session
            .allocate_arm9_main_ram()
            .expect("allocate full ARM9 Main RAM for Easy3D");
        let main_ram_backing = session
            .shared_backing(GuestMemoryDomain::Arm9, main_ram_region)
            .expect("share the exact guest Main RAM backing");

        let main_arena_low = 0x0210_0000;
        let arena_offset = (main_arena_low - PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let arena_capacity = (PLATINUM_ARM9_MAIN_ARENA_HI - main_arena_low) as usize;
        assert_eq!(
            Arkeon_ConfigurePlatinumMainArena(
                main_arena_low,
                PLATINUM_ARM9_MAIN_ARENA_HI,
                32,
            ),
            1,
            "configure the Platinum Main Arena"
        );
        assert!(bind_platinum_main_arena_backing(
            main_ram_backing
                .subrange(arena_offset, arena_capacity)
                .expect("Main Arena is a subrange of guest Main RAM")
        ));
        OS_InitArena();
        assert_eq!(
            Arkeon_InitializePlatinumHeapSystem(0),
            1,
            "initialize Platinum's four root heaps before Easy3D"
        );

        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        gx_set_bank_for_tex(0x003); // VRAM A/B expose the 256 KiB texture window.
        gx_set_bank_for_tex_pltt(0x010); // VRAM E exposes the palette window.

        // SAFETY: the probe initializes and shuts down the original Easy3D
        // pipeline synchronously under the fully initialized ARM9 session.
        let status = unsafe { Arkeon_Easy3D_PipelineLifecycleProbe() };
        assert_eq!(
            status, 0,
            "Easy3D pipeline lifecycle failed at stage {status}"
        );

        let texture = nns_gfd_alloc_texture(0x40000, 0, 0);
        assert_ne!(
            texture, 0,
            "Easy3D's configured texture window is available"
        );
        assert_eq!(
            nns_gfd_alloc_texture(16, 0, 0),
            0,
            "texture allocations must remain inside Easy3D's configured window"
        );
        assert_eq!(nns_gfd_free_texture(texture), 1);

        let palette = nns_gfd_alloc_palette(0x8000, 0, 0);
        assert_ne!(
            palette, 0,
            "Easy3D's configured palette window is available"
        );
        assert_eq!(
            nns_gfd_alloc_palette(8, 0, 0),
            0,
            "palette allocations must remain inside Easy3D's configured window"
        );
        assert_eq!(nns_gfd_free_palette(palette), 1);

        drop(_binding);
        // SAFETY: the probe has freed its pipeline allocation, the explicit
        // GFD keys above are released, and no C code retains a heap pointer.
        unsafe { crate::platinum_machine_reset::reset_platinum_machine_globals() };
    }

    #[test]
    fn gfd_callbacks_fail_closed_without_an_arm9_binding() {
        assert_eq!(nns_gfd_alloc_texture(32, 0, 0), 0);
        assert_eq!(nns_gfd_alloc_palette(8, 0, 0), 0);
        assert_eq!(nns_gfd_free_texture(0x0001_0000), 0);
        assert_eq!(nns_gfd_free_palette(0x0001_0000), 0);
    }
}
