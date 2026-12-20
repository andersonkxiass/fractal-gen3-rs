//! Adding and removing blocks on synthetic FM3 bodies.

mod common;

use common::{dump_from_body, put};
use fractal_gen3::{DecodedPreset, EditError, Preset};

const GRID: usize = 0x104;

/// Writes a record (effect id, scene channels, bypass, shape) at `start` and
/// returns where the next one starts.
fn record(body: &mut [u8], start: usize, eid: u16, cols: u16, rows: u16, fill: u16) -> usize {
    put(body, start, eid);
    let header = start + 12;
    put(body, header + 30, cols);
    put(body, header + 32, rows);
    let params = header + 46;
    for i in 0..(cols as usize * rows as usize).saturating_sub(6) {
        put(body, params + i * 2, fill);
    }
    start + (23 + cols as usize * rows as usize) * 2
}

fn cell(body: &mut [u8], row: usize, col: usize, eid: u16, flag: u16) {
    let off = GRID + (col * 8 + row * 2) * 2;
    put(body, off, eid);
    put(body, off + 2, flag);
}

/// Input, Comp, Amp, Cab, Drive, a shunt, Output on row 1, in that grid order.
/// Records in storage order: Amp, Cab, Comp, Drive, Input, Output, system.
fn preset() -> Preset {
    let mut body = vec![0u8; 0x4000];
    let mut pos = 1550 - 12;
    for i in 0..32 {
        pos = record(&mut body, pos, 4 + i, 25, 1, 0);
    }
    for (eid, cols, fill) in [
        (58, 144, 0x0A0A), // Amp
        (62, 106, 0x0B0B), // Cab
        (46, 37, 0x0C0C),  // Comp
        (118, 44, 0x0D0D), // Drive 1
        (37, 10, 0x0E0E),  // Input
        (42, 26, 0x0F0F),  // Output
    ] {
        pos = record(&mut body, pos, eid, cols, 4, fill);
    }
    let end = record(&mut body, pos, 201, 350, 1, 0);
    body.truncate(end + 3086);
    for (col, eid, flag) in [
        (0, 37, 0),
        (1, 46, 2),
        (2, 118, 2),
        (3, 1024, 2),
        (4, 58, 2),
        (5, 62, 2),
        (6, 42, 2),
    ] {
        cell(&mut body, 1, col, eid, flag);
    }
    Preset::from_dump(dump_from_body(&body)).unwrap()
}

/// A donor with a Chorus and a Drive that holds other knobs.
fn donor() -> Preset {
    let mut body = vec![0u8; 0x4000];
    let mut pos = 1550 - 12;
    for i in 0..32 {
        pos = record(&mut body, pos, 4 + i, 25, 1, 0);
    }
    pos = record(&mut body, pos, 78, 32, 4, 0x7878); // Chorus 1
    pos = record(&mut body, pos, 118, 44, 4, 0x1818); // Drive 1
    let end = record(&mut body, pos, 201, 350, 1, 0);
    body.truncate(end + 3086);
    cell(&mut body, 1, 0, 78, 0);
    cell(&mut body, 1, 1, 118, 2);
    Preset::from_dump(dump_from_body(&body)).unwrap()
}

fn record_ids(p: &Preset) -> Vec<u16> {
    let body = p.body();
    let u = |o: usize| u16::from_le_bytes([body[o], body[o + 1]]);
    let mut pos = 1550;
    let mut out = Vec::new();
    while pos + 48 <= body.len() {
        let (cols, rows) = (u(pos + 30) as usize, u(pos + 32) as usize);
        if cols == 0 || rows == 0 || cols > 500 {
            break;
        }
        if !(cols == 25 && rows == 1) {
            out.push(u(pos - 12));
        }
        pos += (23 + cols * rows) * 2;
    }
    out
}

#[test]
fn a_second_drive_goes_after_the_first_and_reads_back() {
    let mut p = preset();
    let placed = p
        .add_block(&donor(), "Drive", "Drive 2", 1, 3, None)
        .unwrap();
    assert_eq!((placed.effect_id, placed.route_flag), (119, 2));
    assert_eq!(record_ids(&p), vec![58, 62, 46, 118, 119, 37, 42, 201]);
    assert_eq!(p.grid_cell(1, 3).unwrap(), (119, 2));

    let d = DecodedPreset::from_syx(&p.to_syx().unwrap()).unwrap();
    let drives = d
        .body
        .blocks
        .unwrap()
        .into_iter()
        .filter(|b| b.block == "Drive")
        .count();
    assert_eq!(drives, 2);
}

#[test]
fn a_chorus_goes_between_cab_and_comp() {
    let mut p = preset();
    p.move_grid_cell((1, 6), (1, 7)).unwrap(); // Output one column right
    p.add_block(&donor(), "Chorus", "Chorus", 1, 6, Some(2))
        .unwrap();
    assert_eq!(record_ids(&p), vec![58, 62, 78, 46, 118, 37, 42, 201]);
}

#[test]
fn the_new_block_is_engaged_on_channel_a_with_the_donor_knobs() {
    let mut p = preset();
    let placed = p
        .add_block(&donor(), "Drive", "Drive 2", 1, 3, None)
        .unwrap();
    let body = p.body();
    let header = placed.record_offset + 12;
    let word = |o: usize| u16::from_le_bytes([body[o], body[o + 1]]);
    assert!(
        (0..15).all(|i| word(header - 2 + i * 2) == 0),
        "channel A, engaged"
    );
    assert_eq!(word(header + 46), 0x1818, "donor knobs");
}

#[test]
fn remove_then_add_back_gives_the_same_body() {
    let original = preset();
    let mut p = original.clone();
    p.remove_block("Drive").unwrap();
    assert!(
        p.grid_cell(1, 2).unwrap().0 >= 1024,
        "a shunt keeps the path"
    );
    p.add_block(&original, "Drive", "Drive", 1, 2, Some(2))
        .unwrap();
    assert_eq!(p.body(), original.body());
}

#[test]
fn scene_state_of_one_instance() {
    let mut p = preset();
    p.add_block(&donor(), "Drive", "Drive 2", 1, 3, None)
        .unwrap();
    p.set_instance_scene_channel("Drive 2", 3, 'C').unwrap();
    p.set_instance_scene_bypass("Drive 2", 1, true).unwrap();
    let d = DecodedPreset::from_syx(&p.to_syx().unwrap()).unwrap();
    let drives: Vec<_> = d
        .body
        .blocks
        .unwrap()
        .into_iter()
        .filter(|b| b.block == "Drive")
        .collect();
    assert_eq!(drives[0].scene_channels.unwrap()[2], 0, "Drive 1 untouched");
    assert_eq!(drives[1].scene_channels.unwrap()[2], 2);
    assert!(drives[1].scene_bypass.unwrap()[0]);
}

#[test]
fn refusals() {
    let mut p = preset();
    let d = donor();
    assert!(
        matches!(
            p.add_block(&d, "Drive", "Drive 2", 1, 4, None),
            Err(EditError::LayoutMismatch(_))
        ),
        "cell holds the amp"
    );
    assert!(
        matches!(
            p.add_block(&d, "Drive", "Drive", 1, 3, None),
            Err(EditError::LayoutMismatch(_))
        ),
        "already has Drive 1"
    );
    assert!(
        matches!(
            p.add_block(&d, "Drive", "Drive 2", 2, 3, None),
            Err(EditError::LayoutMismatch(_))
        ),
        "empty cell without a route flag"
    );
    assert!(
        matches!(
            p.add_block(&d, "Chorus", "Drive 2", 1, 3, None),
            Err(EditError::LayoutMismatch(_))
        ),
        "different families"
    );
    assert!(matches!(
        p.add_block(&d, "Drive", "Drive 5", 1, 3, None),
        Err(EditError::OutOfRange(_))
    ));
    assert_eq!(p, preset(), "nothing changed");
}

#[test]
fn an_old_layout_donor_is_refused() {
    let mut body = donor().body().to_vec();
    // Drive saved by firmware 10: 43 columns
    let mut pos = 1550 - 12;
    for _ in 0..32 {
        pos += (23 + 25) * 2;
    }
    pos += (23 + 32 * 4) * 2; // past the Chorus
    put(&mut body, pos + 12 + 30, 43);
    let old = Preset::from_dump(dump_from_body(&body)).unwrap();
    let mut p = preset();
    assert!(matches!(
        p.add_block(&old, "Drive", "Drive 2", 1, 3, None),
        Err(EditError::OldLayout(_))
    ));
}

#[test]
fn copy_channel_moves_the_whole_parameter_array() {
    let mut p = preset();
    p.add_block(&donor(), "Drive", "Drive 2", 1, 3, None)
        .unwrap();
    // mark channel B of Drive 2, then copy it to A
    for id in 0..44u16 {
        p.set_live_param("Drive2", 'B', id, 1000 + id).unwrap();
    }
    p.copy_channel("Drive 2", 'B', 'A').unwrap();
    for id in 0..44u16 {
        assert_eq!(
            p.live_param("Drive2", 'A', id).unwrap(),
            1000 + id,
            "id {id}"
        );
    }
    assert_eq!(
        p.live_param("Drive", 'A', 10).unwrap(),
        0x0D0D,
        "Drive 1 untouched"
    );
}

#[test]
fn shunts_stay_numbered_in_grid_order() {
    let mut p = preset();
    // shunt 1024 sits at column 3; removing Comp (column 1) puts a new one before it
    p.remove_block("Comp").unwrap();
    assert_eq!(p.grid_cell(1, 1).unwrap(), (1024, 2));
    assert_eq!(p.grid_cell(1, 3).unwrap(), (1025, 2));
    // moving the first shunt past the second swaps their numbers
    p.move_grid_cell((1, 1), (1, 7)).unwrap();
    assert_eq!(p.grid_cell(1, 3).unwrap(), (1024, 2));
    assert_eq!(p.grid_cell(1, 7).unwrap(), (1025, 2));
}

#[test]
fn idle_blocks_are_the_ones_bypassed_in_every_scene() {
    let mut p = preset();
    assert!(p.idle_blocks().unwrap().is_empty());
    assert!(p.idle_blocks_warning().unwrap().is_none());
    for s in 1..=8 {
        p.set_instance_scene_bypass("Comp", s, true).unwrap();
    }
    p.set_instance_scene_bypass("Drive", 1, true).unwrap(); // engaged elsewhere
    assert_eq!(p.idle_blocks().unwrap(), vec!["Comp 1"]);
    assert!(p.idle_blocks_warning().unwrap().unwrap().contains("Comp 1"));
}
