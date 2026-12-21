//! Teste de fumaça opcional do overlay de abertura contra uma ROM Platinum local.

use std::env;
use std::fs::File;
use std::path::PathBuf;

use arkeon_cartridge::{NitroFs, OverlayProcessor};

const MAX_OVERLAY_BYTES: usize = 16 * 1024 * 1024;

/// Exercises the real ARM9 opening overlay without checking a ROM into the repository.
///
/// Set ARKEON_PLATINUM_ROM to a local, legally obtained Platinum image and run:
/// cargo test -p arkeon-cartridge --test local_platinum_overlay -- --ignored --nocapture
#[test]
#[ignore = "requires a local Platinum ROM supplied through ARKEON_PLATINUM_ROM"]
fn reads_and_validates_the_real_opening_overlay() {
    let rom_path = PathBuf::from(
        env::var_os("ARKEON_PLATINUM_ROM")
            .expect("set ARKEON_PLATINUM_ROM to a local Platinum .nds file"),
    );
    let mut filesystem = NitroFs::open(File::open(&rom_path).expect("open local Platinum ROM"))
        .expect("parse Platinum NitroFS and ARM9 overlay table");

    let entry = *filesystem
        .arm9_overlays()
        .by_id(77)
        .expect("Platinum ARM9 overlay 77 must be present");
    assert!(entry.ram_size > 0, "opening overlay must have an image");

    let payload = filesystem
        .read_overlay_payload(
            OverlayProcessor::Arm9,
            77,
            MAX_OVERLAY_BYTES,
            MAX_OVERLAY_BYTES,
        )
        .expect("read and, when required, decompress opening overlay 77");

    assert_eq!(payload.processor(), OverlayProcessor::Arm9);
    assert_eq!(payload.entry(), &entry);
    assert_eq!(payload.bytes().len(), entry.ram_size as usize);
    assert!(payload.matches_declared_ram_size());

    let image = payload
        .validate_image_layout()
        .expect("opening overlay image and static initializer range must be valid");
    assert!(
        image.static_init_offsets().is_some(),
        "opening overlay should retain its static initializer range",
    );

    eprintln!(
        "ARM9 overlay 77 validated: file_id={}, ram={:#010x}, image={} bytes, bss={} bytes, BLZ={}, static_init={:?}",
        entry.file_id,
        entry.ram_address,
        payload.bytes().len(),
        entry.bss_size,
        payload.was_decompressed(),
        image.static_init_offsets(),
    );
}
