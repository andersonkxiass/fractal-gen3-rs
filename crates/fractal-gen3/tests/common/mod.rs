//! Helpers for building presets from scratch.
#![allow(dead_code)]

use fractal_gen3::PresetDump;
use fractal_gen3::body::MODEL_FM3;
use fractal_gen3::container::{self, CHUNK_PAYLOAD_LEN};

pub const RAW_PATCH_LEN: usize = 8 * 3072 / 3 * 2; // 8 chunks, as on the FM3 and FM9
pub const BODY_LEN: usize = 0x2000;

pub fn put(body: &mut [u8], off: usize, v: u16) {
    body[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

/// Appends a block at `pos` and returns the position after it.
/// `scene_ch[0]` lands in the word before the header, as on the device.
pub fn put_block(
    body: &mut [u8],
    pos: usize,
    cols: u16,
    rows: u16,
    scene_ch: [u16; 8],
    bypass: [bool; 8],
) -> usize {
    put(body, pos - 2, scene_ch[0]);
    for i in 0..7 {
        put(body, pos + i * 2, scene_ch[i + 1]);
    }
    for (i, &b) in bypass.iter().enumerate() {
        put(body, pos + (7 + i) * 2, b as u16);
    }
    put(body, pos + 30, cols);
    put(body, pos + 32, rows);
    pos + (23 + cols as usize * rows as usize) * 2
}

pub fn dump_from_body(body: &[u8]) -> PresetDump {
    let mut raw = vec![0u8; RAW_PATCH_LEN];
    raw[0x08..0x08 + 11].copy_from_slice(b"Test Preset");
    let raw = container::reencode_raw_patch(&raw, body).unwrap();
    let mut dump = PresetDump {
        model_id: MODEL_FM3,
        header_payload: [0x7F, 0x00, 0x00, 0x40, 0x00],
        chunk_payloads: (0..8)
            .map(|i| {
                let mut c = [0u8; CHUNK_PAYLOAD_LEN];
                c[1] = i;
                c
            })
            .collect(),
        footer_payload: [0; 3],
    };
    dump.set_raw_patch(&raw).unwrap();
    dump
}
