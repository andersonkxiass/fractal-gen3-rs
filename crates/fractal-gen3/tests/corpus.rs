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

/// Every block of every preset (banks included): remove it, add it back from the
/// original at the same grid cell, restore its scene state, and the body must be
/// the original again, byte for byte. This checks the storage order and the
/// record bounds on real presets.
#[test]
fn corpus_blocks_remove_and_add_back() {
    use fractal_gen3::Preset;
    use fractal_gen3::body::effect_name;

    let Ok(dirs) = std::env::var("FRACTAL_GEN3_CORPUS") else {
        eprintln!("FRACTAL_GEN3_CORPUS not set; skipping");
        return;
    };
    let mut files = Vec::new();
    for dir in std::env::split_paths(&dirs) {
        syx_files(&dir, &mut files);
    }
    let (mut moved, mut old_layout, mut presets) = (0, 0, 0);
    let mut no_record: Vec<String> = Vec::new();
    for path in &files {
        let bytes = std::fs::read(path).unwrap();
        let Ok(dumps) = PresetDump::parse_bank(&bytes) else {
            continue;
        };
        for (n, dump) in dumps.into_iter().enumerate() {
            let Ok(mut original) = Preset::from_dump(dump) else {
                continue;
            };
            // grid edits number the shunts from 1024; a few presets start higher
            original.renumber_shunts().unwrap();
            let Some(grid) = original.decode().grid else {
                continue;
            };
            presets += 1;
            for cell in grid.iter().filter(|c| c.effect_id < 1024) {
                let spec = effect_name(cell.effect_id).unwrap();
                let name = format!("{}#{n} {spec}", path.display());
                // scene 1 channel, scenes 2..8, bypass 1..8: 16 words from lead word 5
                let Some(orig_start) = record_start(original.body(), cell.effect_id) else {
                    no_record.push(name);
                    continue;
                };
                let before = original.body()[orig_start + 10..orig_start + 42].to_vec();

                let mut p = original.clone();
                p.remove_block(&spec).unwrap();
                match p.add_block(
                    &original,
                    &spec,
                    &spec,
                    cell.row,
                    cell.col,
                    Some(cell.route_flag),
                ) {
                    Err(fractal_gen3::EditError::OldLayout(_)) => {
                        old_layout += 1;
                        continue;
                    }
                    r => {
                        r.unwrap_or_else(|e| panic!("{name}: {e}"));
                    }
                }
                let start = record_start(p.body(), cell.effect_id).unwrap();
                let mut body = p.body().to_vec();
                body[start + 10..start + 42].copy_from_slice(&before);
                assert!(
                    body == original.body(),
                    "{name}: body differs after remove + add"
                );
                moved += 1;
            }
        }
    }
    eprintln!(
        "{presets} presets: {moved} blocks removed and added back, {old_layout} skipped (old layout), {} grid blocks without a record: {:?}",
        no_record.len(),
        &no_record[..no_record.len().min(8)]
    );
}

/// Body offset of the record with this effect id, walking the block list.
fn record_start(body: &[u8], eid: u16) -> Option<usize> {
    let u16_at = |o: usize| u16::from_le_bytes([body[o], body[o + 1]]);
    // the list starts at the first of two consecutive 25x1 modifier slots
    let slot = (23 + 25) * 2;
    let mut pos = (0x200..body.len() - 70).step_by(2).find(|&o| {
        u16_at(o + 30) == 25
            && u16_at(o + 32) == 1
            && u16_at(o + slot + 30) == 25
            && u16_at(o + slot + 32) == 1
    })?;
    while pos + 48 <= body.len() {
        let (cols, rows) = (u16_at(pos + 30) as usize, u16_at(pos + 32) as usize);
        if cols == 0 || rows == 0 || cols > 500 || rows > 8 {
            return None;
        }
        if !(cols == 25 && rows == 1) && u16_at(pos - 12) == eid {
            return Some(pos - 12);
        }
        pos += (23 + cols * rows) * 2;
    }
    None
}
