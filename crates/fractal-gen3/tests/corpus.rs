//! Round-trip checks over a local folder of real preset files.
//!
//!   FRACTAL_GEN3_CORPUS=/path/to/presets cargo test --test corpus
//!
//! Skipped when the variable is unset. Files that are not preset dumps are ignored.

use std::path::{Path, PathBuf};

use fractal_gen3::container::reencode_raw_patch;
use fractal_gen3::{DecodedPreset, PresetDump, RawPatch};

fn syx_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir)
        .expect("corpus folder is readable")
        .flatten()
    {
        let path = entry.path();
        if path.is_dir() {
            syx_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "syx")
            && !path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("._")
        {
            out.push(path);
        }
    }
}

#[test]
fn corpus_round_trips() {
    let Ok(dirs) = std::env::var("FRACTAL_GEN3_CORPUS") else {
        eprintln!("FRACTAL_GEN3_CORPUS not set; skipping");
        return;
    };
    let mut files = Vec::new();
    for dir in std::env::split_paths(&dirs) {
        syx_files(&dir, &mut files);
    }
    let mut checked = 0;
    for path in &files {
        let bytes = std::fs::read(path).unwrap();
        let Ok((dump, len)) = PresetDump::parse_at(&bytes, 0, None) else {
            continue;
        };
        let name = path.display();

        assert_eq!(
            dump.to_bytes(),
            bytes[..len],
            "{name}: serialize differs from input"
        );

        let raw = dump.raw_patch();
        let mut repacked = dump.clone();
        repacked.set_raw_patch(&raw).unwrap();
        assert_eq!(
            repacked.to_bytes(),
            bytes[..len],
            "{name}: repack differs from input"
        );

        let decoded = RawPatch::decode(raw.clone()).unwrap();
        assert!(decoded.crc_valid(), "{name}: stored CRC invalid");

        let mut rebuilt = dump.clone();
        rebuilt
            .set_raw_patch(&reencode_raw_patch(&raw, &decoded.body).unwrap())
            .unwrap();
        assert_eq!(
            DecodedPreset::from_syx(&rebuilt.to_bytes()).unwrap(),
            DecodedPreset::from_dump(&dump).unwrap(),
            "{name}: rebuilt preset decodes differently",
        );
        checked += 1;
    }
    eprintln!(
        "checked {checked} preset dumps out of {} files",
        files.len()
    );
    assert!(checked > 0, "no preset dumps found in FRACTAL_GEN3_CORPUS");
}
