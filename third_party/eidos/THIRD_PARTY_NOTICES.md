# Third-party notices — Eidos

The files under `third_party/eidos/` are copied from:

- Repository: https://github.com/Project-Holon/eidos
- Upstream revision: `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce`
- License: MIT
- Copyright: Oukil Ilias (2026)
- License text: `third_party/eidos/LICENSE`

The MIT license requires preservation of the copyright and permission notice in copies or substantial portions. The license text is retained unmodified.

## Imported component groups

- `engine/g2d/`: DS 2D composition, BG/OBJ processing, affine transforms, resource decoding and hardware-state composition.
- `engine/g3d/`: fixed-point matrices, GX command execution, texture decoding, NSBMD/NSBTX model loading, lighting and software rasterization.
- `engine/audio/`: SDAT/SSEQ/SBNK/SWAR/SWAV readers, sequencer, voices, mixer and player.
- `engine/frame/`: DS frame/VBlank timing and frame profiling.
- `engine/platform/`: SDL3 host, keyboard handling, OpenGL and SDL3 GPU backends, settings helpers, and HLSL shader sources.
- `sdk/`: scalar types and selected host/DS memory, threading, input and platform contracts required by the imported modules.
- `tools/`: upstream shader generation and shader-tool fetch scripts.

## Integration status

The portable native core is compiled by `crates/eidos-native` from a selected source list using the C11 language mode supported by MSVC and modern GCC/Clang. `engine/g3d/texture.c` has one narrowly scoped portability adaptation: its optional weak avatar-recolour hook is compiled only on GCC/Clang; MSVC receives a no-op for that Eidos/Black-White-specific hook while all seven generic DS texture formats remain enabled. `engine/g2d/hwcompose.c` is now compiled through an Arkeon-owned explicit-state bridge: its DS-global-memory convenience wrappers are excluded, Black/White avatar recolouring hooks are disabled, pool locking uses a serial-only adapter, and profiler calls resolve to no-op ABI stubs. This is safe only while Arkeon's `g2d_par_run` bridge remains serial; enabling concurrent workers requires replacing that lock adapter. `engine/g2d/par.c` is excluded because its worker pool exposes a WebAssembly export attribute and depends on the Eidos host-thread contract. `engine/frame/prof.c` is excluded because it is coupled to that same host-thread/profiling layer. `engine/g3d/hw3d.c` is compiled and used by the Platinum frame host through an Arkeon-owned explicit-state bridge. The bridge binds the guest I/O window and mapped TextureData/TexturePalette views only for the duration of a GX drain, routes completed FIFO commands through the Eidos direct ports, and unbinds borrowed pointers before guest snapshots can be released. Eidos frame output and hardware results are copied back to the Arkeon framebuffer/MMIO backing. The Black/White-only `avatar_version` hook is disabled; the capture hook resolves to the integrated Eidos 2D compositor; compiler-specific frame-address diagnostics are guarded for GCC/Clang. The Eidos engine remains a single static instance, protected by a Rust global lock, and its `g2d_par_run` worker adapter remains serial. This is software GX geometry/rasterization, not a hardware GPU backend. Shadow polygons and any other features reported by the Eidos unsupported mask remain explicit limitations. The current Rust hardware-state compositor and format readers remain available for Platinum integration.

The platform frame host now drives both Eidos hardware compositors. The 2D compositor consumes Platinum guest registers including POWCNT1, palette RAM, OAM, mapped BG/OBJ windows, extended palettes and LCDC capture banks. The 3D `hw3d.c` engine consumes the guest GX FIFO, 3D register block, TextureData and TexturePalette VRAM views; `SWAP_BUFFERS` publishes its RGBA frame and register/test results are copied back to the guest device. Per-frame diagnostics report geometry counts, raster rejection reasons and texture lookup/decode outcomes. Rust 2D/GX paths remain available for reference and fallback. A host-provided texture lookup callback connects decoded RGBA8 images to the names referenced by model shapes; pixel buffers are borrowed for the call and are not owned by the model. Model data is supplied by Arkeon's own NARC/VFS layer; it is copied into the model object and does not require Eidos' original archive implementation. Synthetic tests exercise a complete GX display-list-to-framebuffer path and direct BGR555 texture decoding. SDL3/OpenGL/SDL3 GPU source and HLSL files are vendored for the platform integration phase. The original path-backed Eidos archive hooks are namespaced and disabled with explicit errors; they cannot collide with Platinum's `bw_arc_*` layer. The Eidos `platform.c` is not wired into Arkeon's active application loop yet because it also references Eidos UI/embedding components and settings flows that are not appropriate to transplant wholesale from Pokémon Black/White. Arkeon's existing Winit/WGPU host remains the active fallback until an Arkeon-owned SDL3 adapter builds and passes the Windows, Linux and Android checks.

No source from the separate `Project-Holon/aletheia` repository, no Pokémon Black/White gameplay code, no game data and no game assets are included by this import.

## Dependency boundary

The Eidos root MIT license does not automatically cover third-party dependencies, submodules, `aletheia`, game data or assets. Any additional dependency must be audited separately and carry its own license/notice. This notice describes only the Eidos repository files copied into this tree.
