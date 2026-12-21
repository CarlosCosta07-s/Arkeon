//! Auditoria opcional de recursos BTA0 reais em uma ROM Platinum local.

use std::env;
use std::fs::File;
use std::path::PathBuf;

use arkeon_cartridge::{NarcArchive, NitroFs};
use arkeon_renderer::EidosNsbtaArchive;

/// Parses and evaluates real Platinum BTA0 resources without storing game data in Git.
///
/// Set ARKEON_PLATINUM_ROM to a local, legally obtained Platinum image and run:
/// cargo test -p arkeon-renderer --test local_platinum_bta -- --ignored --nocapture
#[test]
#[ignore = "requires a local Platinum ROM supplied through ARKEON_PLATINUM_ROM"]
fn parses_and_samples_every_bta_material_curve_in_the_local_rom() {
    let rom_path = PathBuf::from(
        env::var_os("ARKEON_PLATINUM_ROM")
            .expect("set ARKEON_PLATINUM_ROM to a local Platinum .nds file"),
    );
    let mut filesystem = NitroFs::open(File::open(&rom_path).expect("open local Platinum ROM"))
        .expect("parse Platinum NitroFS");

    let archive_paths = filesystem
        .files()
        .iter()
        .filter(|file| file.path().to_ascii_lowercase().ends_with(".narc"))
        .map(|file| file.path().to_owned())
        .collect::<Vec<_>>();
    assert!(
        !archive_paths.is_empty(),
        "Platinum ROM must contain NARC archives"
    );

    let mut resource_count = 0_usize;
    let mut animation_count = 0_usize;
    let mut material_track_count = 0_usize;
    let mut sampled_curve_frames = 0_u64;
    let mut matrix_modes = [0_usize; 4];

    for archive_path in archive_paths {
        let archive_bytes = filesystem
            .read_file(&archive_path)
            .expect("read NitroFS archive")
            .unwrap_or_else(|| panic!("NARC listed in FNT but missing from FAT: {archive_path}"));
        let archive = NarcArchive::parse(&archive_bytes)
            .unwrap_or_else(|error| panic!("{archive_path}: {error}"));

        for (member_index, member) in archive.members().enumerate() {
            if !member.starts_with(b"BTA0") {
                continue;
            }

            resource_count += 1;
            let bta = EidosNsbtaArchive::parse(member).unwrap_or_else(|error| {
                panic!("{archive_path} member {member_index}: BTA0 parse failed: {error}")
            });

            for animation_index in 0..bta.animation_count() {
                let animation = bta
                    .animation(animation_index)
                    .expect("animation index must be in range");
                animation_count += 1;

                let mode_index = usize::from(animation.texture_matrix_mode);
                let mode_count = matrix_modes
                    .get_mut(mode_index)
                    .unwrap_or_else(|| panic!("unsupported texture matrix mode {mode_index}"));
                *mode_count += 1;

                material_track_count += animation.material_count();
                for material_index in 0..animation.material_count() {
                    // A zero-frame record is still sampled at frame zero so its
                    // constant channels pass through the same public evaluator.
                    let frames = if animation.frame_count == 0 {
                        1
                    } else {
                        animation.frame_count
                    };
                    for frame in 0..frames {
                        let sample = animation
                            .sample_material(material_index, frame)
                            .unwrap_or_else(|error| {
                                panic!(
                                    "{archive_path} member {member_index}, animation {animation_index}, material {material_index}, frame {frame}: {error}"
                                )
                            });
                        assert!(
                            sample.is_some(),
                            "{archive_path} member {member_index}: material track disappeared during sampling",
                        );
                        sampled_curve_frames += 1;
                    }
                }
            }
        }
    }

    assert!(
        resource_count > 0,
        "no BTA0 resources were found in the local Platinum NARCs",
    );
    assert!(
        animation_count > 0,
        "BTA0 resources contained no SRT animations"
    );

    eprintln!(
        "Real Platinum BTA audit: {resource_count} resources, {animation_count} animations, {material_track_count} material tracks, {sampled_curve_frames} material/frame samples; texture matrix modes 0..3 = {matrix_modes:?}.",
    );
}
