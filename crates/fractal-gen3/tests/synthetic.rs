//! Tests on presets built from scratch, so the repository carries no third-party preset files.

use fractal_gen3::body::{MODEL_FM3, ModifierOrigin};
use fractal_gen3::container::{
    self, CHUNK_PAYLOAD_LEN, crc16_ccitt, decode_3to16, encode_16to3, huffman_compress,
    huffman_decompress,
};
use fractal_gen3::{DecodedPreset, Error, PresetDump, RawPatch, Target};

const RAW_PATCH_LEN: usize = 8 * 3072 / 3 * 2; // 8 chunks, as on the FM3 and FM9
const BODY_LEN: usize = 0x2000;

fn put(body: &mut [u8], off: usize, v: u16) {
    body[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

/// Appends a block at `pos` and returns the position after it.
/// `scene_ch[0]` lands in the word before the header, as on the device.
fn put_block(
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

/// An FM3 body: two scene names, an Amp in the grid, two modifier slots, a Delay
/// with per-channel types, a Drive with header-located types, and a pre-chain modifier.
fn synthetic_body() -> Vec<u8> {
    let mut body = vec![0u8; BODY_LEN];
    body[4..4 + 5].copy_from_slice(b"INTRO");
    body[4 + 32..4 + 32 + 6].copy_from_slice(b"VERSE ");

    // Grid cell at column 2, row 1: Amp 1, fed from row 1.
    let idx = 2 * 4 * 2 + 2; // column 2 of 4-row columns, row 1
    put(&mut body, 0x104 + idx * 2, 58);
    put(&mut body, 0x104 + (idx + 1) * 2, 0b10);

    // Pre-chain modifier 0: Control Switch 3 -> Amp 1, param 12.
    let m = 0x240 + 502 * 2;
    put(&mut body, m, 25);
    put(&mut body, m + 4, 52);
    put(&mut body, m + 20, 58);
    put(&mut body, m + 22, 12);

    // Block chain: two empty modifier slots, then the blocks.
    let mut pos = 0x800;
    pos = put_block(&mut body, pos, 25, 1, [0; 8], [false; 8]);
    pos = put_block(&mut body, pos, 25, 1, [0; 8], [false; 8]);

    let delay = pos;
    pos = put_block(
        &mut body,
        pos,
        89,
        4,
        [0, 1, 1, 2, 3, 0, 0, 0],
        [true, false, false, false, false, false, true, true],
    );
    for (ch, ty) in [5u16, 18, 18, 3].into_iter().enumerate() {
        put(&mut body, delay + 46 + ch * 89 * 2, ty); // param 0 of each channel
    }

    let drive = pos;
    put_block(&mut body, pos, 44, 4, [0; 8], [true; 8]);
    put(&mut body, drive + 34, 26); // channel A type in header word 17
    for ch in 1..4u16 {
        // channel B..D type in the previous channel's param cols - 6
        put(
            &mut body,
            drive + 46 + (ch as usize - 1) * 44 * 2 + (44 - 6) * 2,
            13 + ch,
        );
    }
    body
}

fn synthetic_dump(body: &[u8]) -> PresetDump {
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

#[test]
fn septet_packing_round_trips() {
    let words: Vec<u8> = (0..=255u8).flat_map(|b| [b, b.wrapping_mul(7)]).collect();
    let packed = encode_16to3(&words);
    assert!(packed.iter().all(|&b| b < 0x80));
    assert_eq!(decode_3to16(&packed), words);
    assert_eq!(encode_16to3(&[0xFF, 0xFF]), [0x7F, 0x7F, 0x03]);
}

#[test]
fn crc_matches_the_ccitt_check_value() {
    assert_eq!(crc16_ccitt(b"123456789", 0xFFFF), 0x29B1);
}

#[test]
fn huffman_round_trips() {
    for data in [
        b"".to_vec(),
        vec![7u8; 100],
        b"abracadabra".to_vec(),
        synthetic_body(),
    ] {
        let comp = huffman_compress(&data);
        assert_eq!(huffman_decompress(&comp, data.len()).unwrap(), data);
    }
}

#[test]
fn huffman_rejects_a_degenerate_tree_without_overflowing_the_stack() {
    assert!(matches!(
        huffman_decompress(&[0u8; 64], 100),
        Err(Error::Huffman(_))
    ));
}

#[test]
fn dump_round_trips_byte_for_byte() {
    let bytes = synthetic_dump(&synthetic_body()).to_bytes();
    assert_eq!(bytes.len(), 13 + 8 * 3082 + 11);
    let parsed = PresetDump::parse(&bytes).unwrap();
    assert_eq!(parsed.to_bytes(), bytes);
    let raw = RawPatch::decode(parsed.raw_patch()).unwrap();
    assert!(raw.crc_valid());
    assert_eq!(raw.body, synthetic_body());
}

#[test]
fn corrupted_checksum_is_reported() {
    let mut bytes = synthetic_dump(&synthetic_body()).to_bytes();
    bytes[20] ^= 0x01;
    assert!(matches!(
        PresetDump::parse(&bytes),
        Err(Error::Checksum { .. })
    ));
}

#[test]
fn truncated_input_is_an_error_not_a_panic() {
    let bytes = synthetic_dump(&synthetic_body()).to_bytes();
    for len in (0..bytes.len()).step_by(97) {
        assert!(DecodedPreset::from_syx(&bytes[..len]).is_err());
    }
}

#[test]
fn garbage_bodies_decode_without_panicking() {
    let mut seed = 0x1234_5678u32;
    for _ in 0..200 {
        let body: Vec<u8> = (0..BODY_LEN)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                (seed % 7) as u8 // small values make plausible headers more likely
            })
            .collect();
        let _ = fractal_gen3::decode_body(&body, MODEL_FM3);
    }
}

#[test]
fn target_reads_and_writes_the_header() {
    let mut dump = synthetic_dump(&synthetic_body());
    assert_eq!(dump.target(), Target::EditBuffer);
    dump.set_target(Target::Slot(489));
    assert_eq!(dump.header_payload[..2], [0x03, 0x69]);
    let reparsed = PresetDump::parse(&dump.to_bytes()).unwrap();
    assert_eq!(reparsed.target(), Target::Slot(489));
}

#[test]
fn decodes_the_synthetic_preset() {
    let p = DecodedPreset::from_dump(&synthetic_dump(&synthetic_body())).unwrap();
    assert_eq!(p.model_name, "FM3");
    assert_eq!(p.preset_name, "Test Preset");
    assert!(p.crc_valid);
    assert_eq!(p.decompressed_size as usize, BODY_LEN);

    let scenes = p.body.scene_names.unwrap();
    assert_eq!(&scenes[..3], ["INTRO", "VERSE", ""]);

    let grid = p.body.grid.unwrap();
    assert_eq!(grid.len(), 1);
    assert_eq!(
        (grid[0].name.as_str(), grid[0].row, grid[0].col),
        ("Amp 1", 1, 2)
    );
    assert_eq!(grid[0].from_rows.as_deref(), Some(&[1][..]));

    let blocks = p.body.blocks.unwrap();
    assert_eq!(
        blocks.iter().map(|b| b.block).collect::<Vec<_>>(),
        ["Delay", "Drive"]
    );

    let delay = &blocks[0];
    assert_eq!(delay.scene_channels, Some([0, 1, 1, 2, 3, 0, 0, 0]));
    assert!(delay.scene_bypass.unwrap()[0]);
    let types: Vec<_> = delay
        .channels
        .as_ref()
        .unwrap()
        .iter()
        .map(|c| c.type_name.unwrap())
        .collect();
    assert_eq!(
        types,
        [
            "Stereo Tape",
            "Stereo Mind Guy",
            "Stereo Mind Guy",
            "Analog Stereo"
        ]
    );

    let drive = &blocks[1];
    let ids: Vec<_> = drive
        .channels
        .as_ref()
        .unwrap()
        .iter()
        .map(|c| c.type_id.unwrap())
        .collect();
    assert_eq!(ids, [26, 14, 15, 16]);
    assert_eq!(drive.type_name, Some("Zen Master"));

    let mods = p.body.modifiers.unwrap();
    assert_eq!(mods.len(), 1);
    assert_eq!(
        (
            mods[0].source.as_str(),
            mods[0].target.as_str(),
            mods[0].param
        ),
        ("Control Switch 3", "Amp 1", 12)
    );
    assert_eq!(mods[0].origin, ModifierOrigin::PreChain);
}
