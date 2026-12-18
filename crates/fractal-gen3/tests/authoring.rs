//! Offline editing, checked by decoding the result.

mod common;

use common::{dump_from_body, put, put_block};
use fractal_gen3::body::{CHANNEL_LETTERS, find_type};
use fractal_gen3::{DecodedPreset, EditError, Preset, Target};

const MOD_TABLE: usize = 0x240 + 502 * 2;
const MOD_ENTRY: usize = 48 * 2;

fn modifier_word(body: &[u8], entry: usize, word: usize) -> u16 {
    let off = MOD_TABLE + entry * MOD_ENTRY + word * 2;
    u16::from_le_bytes([body[off], body[off + 1]])
}

fn set_modifier(body: &mut [u8], entry: usize, source: u16, target: u16, param: u16) {
    let e = MOD_TABLE + entry * MOD_ENTRY;
    put(body, e + 4, source);
    put(body, e + 20, target);
    put(body, e + 22, param);
    put(body, e + 30, 0x1111 * (entry as u16 + 1)); // stands for the rest of the entry
}

/// An FM3 body with Amp, Cab, Delay, Drive and Comp. `amp_types` sets the amp
/// type of channels A..D; `amp_mods` lists (entry, source, param) amp modifiers;
/// `fillers` inserts small blocks before the amp, moving it.
fn preset(
    amp_types: [u16; 4],
    cab_id: u16,
    amp_mods: &[(usize, u16, u16)],
    fillers: usize,
) -> Preset {
    let mut body = vec![0u8; 0x3000];
    for e in 0..12 {
        put(&mut body, MOD_TABLE + e * MOD_ENTRY, 25); // marker
        put(
            &mut body,
            MOD_TABLE + e * MOD_ENTRY + 27 * 2,
            100 + e as u16,
        ); // slot index
    }
    set_modifier(&mut body, 0, 51, 58, 5); // Control Switch 2 -> Amp
    set_modifier(&mut body, 1, 1, 70, 3); // LFO 1A -> Delay
    for &(entry, source, param) in amp_mods {
        set_modifier(&mut body, entry, source, 58, param);
    }

    let mut pos = put_block(&mut body, 0x1300, 25, 1, [0; 8], [false; 8]);
    pos = put_block(&mut body, pos, 25, 1, [0; 8], [false; 8]);
    for _ in 0..fillers {
        pos = put_block(&mut body, pos, 2, 1, [0; 8], [false; 8]); // Send
    }
    let amp = pos;
    pos = put_block(&mut body, pos, 144, 4, [0, 0, 1, 1, 2, 2, 3, 3], [true; 8]);
    for (ch, t) in amp_types.iter().enumerate() {
        put(&mut body, amp + 46 + ch * 144 * 2, *t);
        put(&mut body, amp + 46 + ch * 144 * 2 + 2, 0x8000 + ch as u16); // drive knob
    }
    let cab = pos;
    pos = put_block(&mut body, pos, 106, 4, [0; 8], [true; 8]);
    put(&mut body, cab + 42, cab_id);
    pos = put_block(&mut body, pos, 89, 4, [0; 8], [false; 8]); // Delay
    pos = put_block(&mut body, pos, 44, 4, [0; 8], [false; 8]); // Drive
    put_block(&mut body, pos, 37, 4, [0; 8], [false; 8]); // Comp
    Preset::from_dump(dump_from_body(&body)).unwrap()
}

fn base() -> Preset {
    preset([10, 10, 10, 10], 7, &[], 0)
}

fn donor() -> Preset {
    preset([326, 327, 328, 329], 42, &[(4, 52, 12), (5, 53, 20)], 0)
}

fn reread(p: &Preset) -> DecodedPreset {
    DecodedPreset::from_syx(&p.to_syx().unwrap()).unwrap()
}

fn block<'a>(d: &'a DecodedPreset, family: &str) -> &'a fractal_gen3::body::Block {
    d.body
        .blocks
        .as_ref()
        .unwrap()
        .iter()
        .find(|b| b.block == family)
        .unwrap()
}

#[test]
fn unedited_preset_rebuilds_unchanged() {
    let p = base();
    assert_eq!(Preset::from_syx(&p.to_syx().unwrap()).unwrap(), p);
}

#[test]
fn block_types_read_back_on_every_channel() {
    let mut p = base();
    for (family, ids) in [
        ("Amp", [326u16, 1, 2, 3]),
        ("Delay", [5, 18, 3, 0]),
        ("Drive", [26, 14, 39, 35]),
        ("Comp", [8, 0, 7, 4]),
    ] {
        for (ch, id) in CHANNEL_LETTERS.iter().zip(ids) {
            p.set_block_type(family, *ch, id).unwrap();
        }
        let d = reread(&p);
        let got: Vec<u16> = block(&d, family)
            .channels
            .as_ref()
            .unwrap()
            .iter()
            .map(|c| c.type_id.unwrap())
            .collect();
        assert_eq!(got, ids, "{family}");
    }
}

#[test]
fn types_resolve_by_name() {
    let mut p = base();
    assert_eq!(
        p.set_block_type_by_name("Delay", 'B', "stereo tape")
            .unwrap(),
        5
    );
    assert_eq!(p.set_block_type_by_name("Drive", 'A', "Zen").unwrap(), 26);
    assert!(find_type("Delay", "Stereo").is_err(), "ambiguous");
    assert!(find_type("Delay", "no such delay").is_err());
    let d = reread(&p);
    assert_eq!(
        block(&d, "Delay").channels.as_ref().unwrap()[1].type_name,
        Some("Stereo Tape")
    );
    assert_eq!(block(&d, "Drive").type_name, Some("Zen Master"));
}

#[test]
fn names_target_and_scene_state_read_back() {
    let mut p = base();
    p.set_name("Worship Lead");
    p.set_scene_name(3, "REFRAO").unwrap();
    p.set_target(Target::Slot(494));
    p.set_scene_channel("Delay", 1, 'C').unwrap();
    p.set_scene_channel("Delay", 8, 'D').unwrap();
    p.set_scene_bypass("Comp", 3, true).unwrap();
    p.set_delay_time_ms('B', 375.0).unwrap();

    let bytes = p.to_syx().unwrap();
    let d = DecodedPreset::from_syx(&bytes).unwrap();
    assert!(d.crc_valid);
    assert_eq!(d.preset_name, "Worship Lead");
    assert_eq!(d.body.scene_names.as_ref().unwrap()[2], "REFRAO");
    assert_eq!(
        Preset::from_syx(&bytes).unwrap().target(),
        Target::Slot(494)
    );
    let delay = block(&d, "Delay");
    assert_eq!(delay.scene_channels.unwrap()[0], 2);
    assert_eq!(delay.scene_channels.unwrap()[7], 3);
    assert_eq!(
        block(&d, "Comp").scene_bypass.unwrap(),
        [false, false, true, false, false, false, false, false]
    );
    assert_eq!(p.param("Delay", 'B', 2).unwrap(), 3072);
}

#[test]
fn a_cleared_preset_reads_as_empty() {
    let mut p = scene_preset();
    p.clear();
    let d = reread(&p);
    assert!(d.crc_valid);
    assert_eq!(d.preset_name, fractal_gen3::EMPTY_NAME);
    assert!(
        d.body.grid.as_ref().unwrap().is_empty(),
        "nothing on the grid"
    );
    assert!(
        d.body
            .scene_names
            .as_ref()
            .unwrap()
            .iter()
            .all(String::is_empty)
    );
}

#[test]
fn long_names_are_cut_to_their_fields() {
    let mut p = base();
    p.set_name(&"x".repeat(40));
    p.set_scene_name(1, &"y".repeat(40)).unwrap();
    let d = reread(&p);
    assert_eq!(d.preset_name.len(), 31);
    assert_eq!(d.body.scene_names.as_ref().unwrap()[0].len(), 32);
    assert_eq!(
        d.body.scene_names.as_ref().unwrap()[1],
        "",
        "scene 2 untouched"
    );
}

#[test]
fn bad_arguments_are_refused() {
    let mut p = base();
    assert_eq!(
        p.set_scene_bypass("Comp", 9, true),
        Err(EditError::OutOfRange("scene"))
    );
    assert_eq!(
        p.set_scene_channel("Comp", 1, 'E'),
        Err(EditError::OutOfRange("channel"))
    );
    assert_eq!(
        p.set_param("Delay", 'A', 89, 0),
        Err(EditError::OutOfRange("parameter"))
    );
    assert!(matches!(
        p.set_block_type("Reverb", 'A', 1),
        Err(EditError::NoBlock(_))
    ));
    assert!(matches!(
        p.set_block_type("Cab", 'A', 1),
        Err(EditError::NoTypeField(_))
    ));
}

#[test]
fn transplant_moves_amp_cab_and_amp_modifiers() {
    let mut p = base();
    let before = p.body().to_vec();
    let report = p
        .transplant_amp(&donor(), Some([0, 1, 1, 2, 0, 0, 3, 0]))
        .unwrap();
    assert_eq!((report.cleared_modifiers, report.copied_modifiers), (1, 3));

    let d = reread(&p);
    let amp = block(&d, "Amp");
    let types: Vec<u16> = amp
        .channels
        .as_ref()
        .unwrap()
        .iter()
        .map(|c| c.type_id.unwrap())
        .collect();
    assert_eq!(types, [326, 327, 328, 329]);
    assert_eq!(amp.scene_channels, Some([0, 1, 1, 2, 0, 0, 3, 0]));
    assert_eq!(amp.scene_bypass, Some([false; 8]), "engaged in every scene");
    let cab = block(&d, "Cab");
    assert_eq!(cab.cab1, Some(42));
    assert_eq!(cab.scene_channels, amp.scene_channels);

    let body = p.body();
    // The base's amp modifier (entry 0) was cleared; the donor's three went to the
    // first free entries, 0, 2 and 3, keeping the base's slot indexes.
    let copied: Vec<(u16, u16, u16)> = (0..12)
        .filter(|&e| modifier_word(body, e, 10) == 58)
        .map(|e| {
            (
                modifier_word(body, e, 2),
                modifier_word(body, e, 27),
                modifier_word(body, e, 15),
            )
        })
        .collect();
    assert_eq!(
        copied,
        [(51, 100, 0x1111), (52, 102, 0x5555), (53, 103, 0x6666)]
    );
    // The delay modifier is untouched.
    assert_eq!(
        (modifier_word(body, 1, 2), modifier_word(body, 1, 10)),
        (1, 70)
    );

    // Nothing outside the amp/cab span and the modifier table changed.
    let amp_start = amp.offset - 2;
    let cab_end = cab.offset + (23 + 106 * 4) * 2;
    let mods = MOD_TABLE..MOD_TABLE + 12 * MOD_ENTRY;
    for (i, (a, b)) in before.iter().zip(body).enumerate() {
        if !(amp_start..cab_end).contains(&i) && !mods.contains(&i) {
            assert_eq!(a, b, "byte {i} changed");
        }
    }
}

#[test]
fn cleared_modifiers_keep_marker_and_slot_index() {
    let mut p = base();
    let mut plain = donor();
    for e in [0, 4, 5] {
        let off = MOD_TABLE + e * MOD_ENTRY + 20;
        plain.body_mut()[off..off + 2].copy_from_slice(&0u16.to_le_bytes()); // no amp modifiers
    }
    let report = p.transplant_amp(&plain, None).unwrap();
    assert_eq!((report.cleared_modifiers, report.copied_modifiers), (1, 0));
    let body = p.body();
    assert_eq!(
        (
            modifier_word(body, 0, 2),
            modifier_word(body, 0, 10),
            modifier_word(body, 0, 15)
        ),
        (0, 0, 0)
    );
    assert_eq!(
        (modifier_word(body, 0, 0), modifier_word(body, 0, 27)),
        (25, 100)
    );
}

#[test]
fn transplant_leaves_the_next_blocks_scene_1_channel() {
    let mut p = base();
    p.set_scene_channel("Delay", 1, 'C').unwrap();
    p.transplant_amp(&donor(), None).unwrap();
    let delay = block(&reread(&p), "Delay").clone();
    assert_eq!(
        delay.scene_channels.unwrap()[0],
        2,
        "the Delay right after the Cab keeps channel C in scene 1"
    );
}

#[test]
fn transplant_keeps_the_donor_scene_map_by_default() {
    let mut p = base();
    let report = p.transplant_amp(&donor(), None).unwrap();
    assert_eq!(report.scene_channels, [0, 0, 1, 1, 2, 2, 3, 3]);
}

#[test]
fn transplant_refuses_a_different_layout() {
    let mut p = base();
    let moved = preset([1; 4], 1, &[], 1);
    assert!(matches!(
        p.transplant_amp(&moved, None),
        Err(EditError::LayoutMismatch(_))
    ));
    assert_eq!(p, base(), "nothing changed");
}

#[test]
fn transplant_reports_a_full_modifier_table() {
    let mut p = base();
    for e in 1..12 {
        let off = MOD_TABLE + e * MOD_ENTRY;
        p.body_mut()[off + 4..off + 6].copy_from_slice(&1u16.to_le_bytes());
        p.body_mut()[off + 20..off + 22].copy_from_slice(&70u16.to_le_bytes()); // used by the delay
    }
    // Only entry 0 frees up; the donor brings three amp modifiers.
    assert_eq!(
        p.transplant_amp(&donor(), None),
        Err(EditError::NoFreeModifier)
    );
}

#[test]
fn transplant_reuses_dead_modifiers_of_blocks_not_on_the_grid() {
    let mut p = base();
    // The grid places the amp chain and the Delay; nothing places a Rotary.
    for (col, eid) in [(0usize, 58u16), (1, 62), (2, 70), (3, 118), (4, 46)] {
        let cell = 0x104 + col * 4 * 2 * 2 + 2 * 2; // row 1
        p.body_mut()[cell..cell + 2].copy_from_slice(&eid.to_le_bytes());
        p.body_mut()[cell + 2..cell + 4].copy_from_slice(&1u16.to_le_bytes());
    }
    // Entry 0 is the base's amp modifier and entry 1 its LFO on the Delay. The rest
    // have no source: entries 2..4 point at a Rotary (86) the preset does not place,
    // the others at the Delay (70), which it does.
    for e in 2..12 {
        let off = MOD_TABLE + e * MOD_ENTRY;
        let target: u16 = if e <= 4 { 86 } else { 70 };
        p.body_mut()[off + 20..off + 22].copy_from_slice(&target.to_le_bytes());
    }
    let report = p.transplant_amp(&donor(), None).unwrap();
    assert_eq!(report.copied_modifiers, 3);
    let body = p.body();
    let amp_entries: Vec<usize> = (0..12)
        .filter(|&e| modifier_word(body, e, 10) == 58)
        .collect();
    assert_eq!(
        amp_entries,
        [0, 2, 3],
        "the cleared entry, then dead Rotary ones"
    );
    assert_eq!(modifier_word(body, 1, 10), 70, "the LFO in use stays");
    assert_eq!(
        modifier_word(body, 4, 10),
        86,
        "a dead entry not needed stays"
    );
    assert!(
        (5..12).all(|e| modifier_word(body, e, 10) == 70),
        "entries on a placed block stay"
    );
}

// ── live parameters by id and name ─────────────────────────────────────

#[test]
fn live_ids_are_stored_columns_plus_six() {
    let mut p = base();
    // Delay time: live id 8 is stored column 2 (raw = ms x 8.192).
    let (param, raw) = p
        .set_named_param("Delay", 'C', "time", fractal_gen3::ParamValue::Value(375.0))
        .unwrap();
    assert_eq!((param.id, raw), (8, 3072));
    assert_eq!(p.param("Delay", 'C', 2).unwrap(), 3072);
    // Amp type: live id 6 is stored column 0, where the decoder reads the type.
    p.set_named_param("Amp", 'B', "type", fractal_gen3::ParamValue::Value(42.0))
        .unwrap();
    assert_eq!(p.param("Amp", 'B', 0).unwrap(), 42);
    assert_eq!(p.live_param("Amp", 'B', 6).unwrap(), 42);
}

#[test]
fn ids_below_six_sit_in_the_header_or_the_previous_channel() {
    let mut p = base();
    let drive = find_type("Drive", "Klone Chiron").unwrap();
    // Drive keeps its type at live id 0: channel A in header word 17, channel B
    // at the end of channel A. The decoder reads types from the same places.
    p.set_named_param(
        "Drive",
        'A',
        "type",
        fractal_gen3::ParamValue::Name("Klone Chiron"),
    )
    .unwrap();
    p.set_named_param(
        "Drive",
        'B',
        "type",
        fractal_gen3::ParamValue::Name("Klone Chiron"),
    )
    .unwrap();
    let block = p.block("Drive").unwrap();
    let w = |off: usize| u16::from_le_bytes([p.body()[off], p.body()[off + 1]]);
    assert_eq!(w(block.offset + 17 * 2), drive);
    assert_eq!(w(block.params_offset + (44 - 6) * 2), drive);
    let decoded = reread(&p);
    let d = decoded
        .body
        .blocks
        .unwrap()
        .into_iter()
        .find(|b| b.block == "Drive")
        .unwrap();
    let types: Vec<_> = d.channels.unwrap().iter().map(|c| c.type_id).collect();
    assert_eq!(&types[..2], &[Some(drive), Some(drive)]);
}

#[test]
fn named_values_check_their_range_and_layout() {
    let mut p = base();
    assert!(matches!(
        p.set_named_param("Amp", 'A', "gain", fractal_gen3::ParamValue::Value(11.0)),
        Err(EditError::Param(_))
    ));
    assert!(matches!(
        p.set_named_param("Amp", 'A', "nonsense", fractal_gen3::ParamValue::Value(1.0)),
        Err(EditError::Param(_))
    ));
    assert!(
        p.set_live_param("Amp", 'A', 144, 0).is_err(),
        "id past the block"
    );
    assert!(
        p.set_named_param("Delay2", 'A', "time", fractal_gen3::ParamValue::Value(1.0))
            .is_err(),
        "no second delay"
    );

    // A block saved by firmware 10 (Delay 88 wide) has another layout.
    let mut body = vec![0u8; 0x3000];
    let pos = put_block(&mut body, 0x1300, 25, 1, [0; 8], [false; 8]);
    let pos = put_block(&mut body, pos, 25, 1, [0; 8], [false; 8]);
    put_block(&mut body, pos, 88, 4, [0; 8], [false; 8]);
    let mut old = Preset::from_dump(dump_from_body(&body)).unwrap();
    assert!(matches!(
        old.set_live_param("Delay", 'A', 8, 1),
        Err(EditError::OldLayout(_))
    ));
}

// ── scene order ────────────────────────────────────────────────────────

/// A firmware-12 shaped body: Controllers at 464, then a Delay and an Output
/// block with per-scene channels, bypass states and Output scene levels.
fn scene_preset() -> Preset {
    let mut body = vec![0u8; 0x3000];
    // Grid cells (effect id, input rows) at 0x104: Delay, then Output, in row 1.
    let output_id = fractal_gen3::protocol::effect_id("Output", 1).unwrap();
    for (col, eid) in [(0usize, 70u16), (1, output_id)] {
        put(&mut body, 0x104 + col * 4 * 2 * 2, eid);
        put(&mut body, 0x104 + col * 4 * 2 * 2 + 2, 1);
    }
    put(&mut body, 464 + 30, 130);
    put(&mut body, 464 + 32, 4);
    let ctrl_params = 464 + 46;
    for s in 0..8 {
        let name = format!("Scene {}", s + 1);
        body[4 + s * 32..][..name.len()].copy_from_slice(name.as_bytes());
        for c in 0..4 {
            put(
                &mut body,
                ctrl_params - 12 + (72 + c * 8 + s) * 2,
                1000 * (c as u16 + 1) + s as u16,
            );
        }
    }
    let pos = put_block(&mut body, 0x1300, 25, 1, [0; 8], [false; 8]);
    let pos = put_block(&mut body, pos, 25, 1, [0; 8], [false; 8]);
    let delay = pos;
    let pos = put_block(
        &mut body,
        pos,
        89,
        4,
        [0, 1, 2, 3, 0, 1, 2, 3],
        [true, false, true, false, false, false, false, true],
    );
    let _ = delay;
    let output = pos;
    put_block(&mut body, pos, 26, 4, [0; 8], [false; 8]);
    for s in 0..8 {
        put(&mut body, output + 46 - 12 + (18 + s) * 2, 100 + s as u16); // channel A scene levels
    }
    Preset::from_dump(dump_from_body(&body)).unwrap()
}

#[test]
fn moving_a_scene_takes_everything_of_it_along() {
    let mut p = scene_preset();
    p.move_scene(4, 1).unwrap();
    let order = [4, 1, 2, 3, 5, 6, 7, 8];
    let d = reread(&p);
    let names = d.body.scene_names.clone().unwrap();
    let blocks = d.body.blocks.unwrap();
    let delay = blocks.iter().find(|b| b.block == "Delay").unwrap();
    let was_channels = [0u16, 1, 2, 3, 0, 1, 2, 3];
    let was_bypass = [true, false, true, false, false, false, false, true];
    for (new, &old) in order.iter().enumerate() {
        assert_eq!(names[new], format!("Scene {old}"));
        assert_eq!(delay.scene_channels.unwrap()[new], was_channels[old - 1]);
        assert_eq!(delay.scene_bypass.unwrap()[new], was_bypass[old - 1]);
        assert_eq!(
            p.live_param("Output", 'A', 18 + new as u16).unwrap(),
            100 + old as u16 - 1
        );
        let w = |o: usize| u16::from_le_bytes([p.body()[o], p.body()[o + 1]]);
        assert_eq!(
            w(464 + 46 - 12 + (72 + 8 + new) * 2),
            2000 + old as u16 - 1,
            "controller 2"
        );
    }
    // Moving it back restores the file exactly.
    let before = scene_preset().to_syx().unwrap();
    p.move_scene(1, 4).unwrap();
    assert_eq!(p.to_syx().unwrap(), before);
}

#[test]
fn scene_order_must_be_a_permutation_of_a_current_layout() {
    let mut p = scene_preset();
    assert!(p.reorder_scenes([1, 1, 2, 3, 4, 5, 6, 7]).is_err());
    assert!(p.reorder_scenes([0, 1, 2, 3, 4, 5, 6, 7]).is_err());
    assert!(matches!(
        base().move_scene(2, 1),
        Err(EditError::NoBlock(_)) | Err(EditError::OldLayout(_))
    ));
}
