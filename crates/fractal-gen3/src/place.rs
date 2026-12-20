//! Adding and removing blocks offline, and editing grid cells.
//!
//! A preset stores one record per block on the grid, back to back after the 32
//! modifier slots, and a system record (effect id 201) last. A record is
//!
//! ```text
//! word 0        effect id (58 = Amp 1, 119 = Drive 2, ...)
//! words 1..4    0
//! word 5        channel used by scene 1
//! words 6..12   channel used by scenes 2..8      (the decoder's block header starts here)
//! words 13..20  bypass, scenes 1..8
//! word 21       columns, word 22 rows
//! then          rows x columns words: the channel parameter arrays, channel A's
//!               live ids 0..5 first
//! ```
//!
//! Records are sorted by the family's internal name, then by instance. The order
//! below was read off 219 presets saved by firmware 11 and 12, with no
//! contradiction. Families that no preset showed are placed by their parameter
//! symbol prefix, and are marked as unverified.
//!
//! No length, offset or block count is stored anywhere else in the body, and the
//! container rewrites the body size on rebuild. Adding a block therefore means:
//! inserting a record copied from a donor preset at its place, and writing its
//! effect id into a grid cell.

use crate::author::{EditError, Preset, channel_index, put_u16, scene_index};
use crate::body::{self, BLOCK_HEADER_WORDS};
use crate::container::u16_at;

/// Words of a record before the decoder's block header.
pub const RECORD_LEAD_WORDS: usize = 6;
/// Effect id of the system record that ends the block list.
pub const SYSTEM_RECORD_ID: u16 = 201;
/// Body offset of the grid.
const GRID_BASE: usize = 0x104;
/// Effect ids from here on are shunts.
const SHUNT_BASE: u16 = 1024;

/// Storage order of block families. Verified on presets: everything except the
/// families listed in [`UNVERIFIED_ORDER`].
pub const BLOCK_ORDER: &[&str] = &[
    "Amp",
    "Cab",
    "Chorus",
    "Comp",
    "Delay",
    "Enhancer",
    "Return",
    "Send",
    "Filter",
    "Flanger",
    "Formant",
    "Drive",
    "Gate",
    "GEQ",
    "MultiTap",
    "Input",
    "Megatap",
    "Mixer",
    "MultiComp",
    "Multiplexer",
    "Output",
    "PEQ",
    "Pitch",
    "Phaser",
    "Plex Delay",
    "Resonator",
    "Reverb",
    "RingMod",
    "Rotary",
    "Synth",
    "Ten-Tap",
    "Tremolo",
    "Looper",
    "Vol/Pan",
    "Wah",
];

/// Families whose place in [`BLOCK_ORDER`] comes from their symbol prefix, not
/// from a preset.
pub const UNVERIFIED_ORDER: &[&str] = &[
    "Formant",
    "Mixer",
    "Multiplexer",
    "Resonator",
    "RingMod",
    "Synth",
    "Ten-Tap",
];

/// What [`Preset::add_block`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct PlacedBlock {
    pub effect_id: u16,
    pub name: String,
    /// Body offset of the inserted record.
    pub record_offset: usize,
    pub record_bytes: usize,
    pub row: usize,
    pub col: usize,
    pub route_flag: u16,
    /// The family's storage place was inferred, not seen on a preset.
    pub order_unverified: bool,
}

/// A stored record: body offset of word 0, size in bytes, effect id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Record {
    start: usize,
    size: usize,
    effect_id: u16,
}

/// "Drive 2", "Drive2" or "Drive" -> ("Drive", 2|2|1).
pub fn parse_spec(spec: &str) -> Result<(&str, u16), EditError> {
    let s = spec.trim();
    let family = s.trim_end_matches(|c: char| c.is_ascii_digit());
    let instance = if family.len() < s.len() {
        s[family.len()..]
            .parse()
            .map_err(|_| EditError::NoBlock(spec.into()))?
    } else {
        1
    };
    let family = family.trim_end();
    if !(1..=4).contains(&instance) {
        return Err(EditError::OutOfRange("block instance"));
    }
    Ok((family, instance))
}

/// Effect id of a block spec, e.g. "Drive 2" -> 119.
pub fn effect_id(spec: &str) -> Result<u16, EditError> {
    let (family, instance) = parse_spec(spec)?;
    let base = body::effect_base(family).ok_or_else(|| EditError::NoBlock(spec.into()))?;
    Ok(base + instance - 1)
}

/// Family and instance of an effect id, e.g. 119 -> ("Drive", 2).
fn family_of(effect_id: u16) -> Option<(String, u16)> {
    let name = body::effect_name(effect_id)?;
    let (family, instance) = name.rsplit_once(' ')?;
    Some((family.to_string(), instance.parse().ok()?))
}

/// Sort key of a record: family place, then instance. The system record sorts last.
fn order_key(effect_id: u16) -> Option<(usize, u16)> {
    if effect_id == SYSTEM_RECORD_ID {
        return Some((usize::MAX, 0));
    }
    let (family, instance) = family_of(effect_id)?;
    let rank = BLOCK_ORDER.iter().position(|f| *f == family)?;
    Some((rank, instance))
}

impl Preset {
    fn records(&self) -> Result<Vec<Record>, EditError> {
        let start = body::find_block_chain_start(&self.body)
            .ok_or_else(|| EditError::LayoutMismatch("no block list in the body".into()))?;
        Ok(body::chain_entries(&self.body, start)
            .filter(|&(_, cols, rows, _)| !(cols == 25 && rows == 1))
            .map(|(pos, _, _, size)| {
                let start = pos - RECORD_LEAD_WORDS * 2;
                Record {
                    start,
                    size,
                    effect_id: u16_at(&self.body, start),
                }
            })
            .collect())
    }

    fn grid_shape(&self) -> (usize, usize) {
        let p = body::DeviceProfile::for_model(self.model_id());
        (p.grid_rows, p.grid_cols)
    }

    fn grid_offset(&self, row: usize, col: usize) -> Result<usize, EditError> {
        let (rows, cols) = self.grid_shape();
        if row >= rows || col >= cols {
            return Err(EditError::OutOfRange("grid cell"));
        }
        Ok(GRID_BASE + (col * rows * 2 + row * 2) * 2)
    }

    /// Effect id and route flag of a grid cell. Id 0 is an empty cell, ids from
    /// 1024 are shunts. Bit `r` of the flag: the cell takes row `r` of the
    /// previous column.
    pub fn grid_cell(&self, row: usize, col: usize) -> Result<(u16, u16), EditError> {
        let off = self.grid_offset(row, col)?;
        Ok((u16_at(&self.body, off), u16_at(&self.body, off + 2)))
    }

    /// Writes a grid cell as is. Placing a block id here does not add its record;
    /// use [`Preset::add_block`] for that.
    pub fn set_grid_cell(
        &mut self,
        row: usize,
        col: usize,
        effect_id: u16,
        route_flag: u16,
    ) -> Result<(), EditError> {
        let off = self.grid_offset(row, col)?;
        put_u16(&mut self.body, off, effect_id);
        put_u16(&mut self.body, off + 2, route_flag);
        Ok(())
    }

    /// Moves a grid cell (id and route flag) and empties its old place. The
    /// target must be empty or a shunt.
    pub fn move_grid_cell(
        &mut self,
        from: (usize, usize),
        to: (usize, usize),
    ) -> Result<(), EditError> {
        let cell = self.grid_cell(from.0, from.1)?;
        let (target, _) = self.grid_cell(to.0, to.1)?;
        if target != 0 && target < SHUNT_BASE && from != to {
            return Err(EditError::LayoutMismatch(format!(
                "grid cell {}:{} holds a block",
                to.0, to.1
            )));
        }
        self.set_grid_cell(from.0, from.1, 0, 0)?;
        self.set_grid_cell(to.0, to.1, cell.0, cell.1)?;
        self.renumber_shunts()
    }

    /// Numbers the shunts 1024, 1025, ... in grid order (column by column, top
    /// to bottom), as every preset the unit saved does. A preset whose shunt
    /// ids are out of that order loads with no sound.
    pub fn renumber_shunts(&mut self) -> Result<(), EditError> {
        let (rows, cols) = self.grid_shape();
        let mut next = SHUNT_BASE;
        for c in 0..cols {
            for r in 0..rows {
                let (eid, flag) = self.grid_cell(r, c)?;
                if eid >= SHUNT_BASE {
                    self.set_grid_cell(r, c, next, flag)?;
                    next += 1;
                }
            }
        }
        Ok(())
    }

    fn unused_shunt_id(&self) -> u16 {
        let (rows, cols) = self.grid_shape();
        let used: Vec<u16> = (0..rows)
            .flat_map(|r| (0..cols).map(move |c| (r, c)))
            .filter_map(|(r, c)| self.grid_cell(r, c).ok().map(|(e, _)| e))
            .collect();
        (SHUNT_BASE..).find(|id| !used.contains(id)).unwrap()
    }

    /// Adds block `spec` (e.g. "Drive 2") at grid cell `row`, `col`, with a copy of
    /// the donor's block `donor_spec` (e.g. "Drive", its first Drive): type,
    /// knobs of all four channels. The block uses channel A and is engaged in
    /// every scene.
    ///
    /// The cell must be empty or a shunt. `route_flag` defaults to the shunt's.
    /// Both presets must come from the same model, and the donor block must have
    /// the current firmware layout.
    pub fn add_block(
        &mut self,
        donor: &Preset,
        donor_spec: &str,
        spec: &str,
        row: usize,
        col: usize,
        route_flag: Option<u16>,
    ) -> Result<PlacedBlock, EditError> {
        if donor.model_id() != self.model_id() {
            return Err(EditError::LayoutMismatch("different device models".into()));
        }
        let (family, _) = parse_spec(spec)?;
        let (donor_family, _) = parse_spec(donor_spec)?;
        if family != donor_family {
            return Err(EditError::LayoutMismatch(format!(
                "{spec} and {donor_spec} are different blocks"
            )));
        }
        let eid = effect_id(spec)?;
        let key = order_key(eid).ok_or_else(|| EditError::NoBlock(spec.into()))?;

        let records = self.records()?;
        if records.iter().any(|r| r.effect_id == eid) {
            return Err(EditError::LayoutMismatch(format!(
                "the preset already has {spec}"
            )));
        }

        let (cell, shunt_flag) = self.grid_cell(row, col)?;
        if cell != 0 && cell < SHUNT_BASE {
            return Err(EditError::LayoutMismatch(format!(
                "grid cell {row}:{col} holds a block"
            )));
        }
        let flag = match (route_flag, cell) {
            (Some(f), _) => f,
            (None, c) if c >= SHUNT_BASE => shunt_flag,
            (None, _) => {
                return Err(EditError::LayoutMismatch(format!(
                    "grid cell {row}:{col} is empty: give the route flag"
                )));
            }
        };

        // The donor record, by effect id so that instances are exact.
        let donor_eid = effect_id(donor_spec)?;
        let donor_rec = donor
            .records()?
            .into_iter()
            .find(|r| r.effect_id == donor_eid)
            .ok_or_else(|| EditError::NoBlock(format!("{donor_spec} in the donor")))?;
        let header = donor_rec.start + RECORD_LEAD_WORDS * 2;
        let cols = u16_at(&donor.body, header + 30) as usize;
        let rows = u16_at(&donor.body, header + 32) as usize;
        if self.model_id() == body::MODEL_FM3 && body::fm3_block_size(family) != Some(cols * rows) {
            return Err(EditError::OldLayout(format!("donor {donor_spec}")));
        }
        debug_assert_eq!(donor_rec.size, (BLOCK_HEADER_WORDS + cols * rows) * 2);
        let mut record = donor.body[donor_rec.start..donor_rec.start + donor_rec.size].to_vec();
        put_u16(&mut record, 0, eid);
        let hdr = RECORD_LEAD_WORDS * 2;
        put_u16(&mut record, hdr - 2, 0); // scene 1: channel A
        for i in 0..7 {
            put_u16(&mut record, hdr + i * 2, 0); // scenes 2..8: channel A
        }
        for i in 0..8 {
            put_u16(&mut record, hdr + (7 + i) * 2, 0); // engaged
        }

        // Before the first record that sorts after it.
        let mut at = None;
        for r in &records {
            let k = order_key(r.effect_id).ok_or_else(|| {
                EditError::LayoutMismatch(format!("unknown stored block id {}", r.effect_id))
            })?;
            if k > key {
                at = Some(r.start);
                break;
            }
        }
        let at = at.ok_or_else(|| {
            EditError::LayoutMismatch("the block list has no system record".into())
        })?;
        self.body.splice(at..at, record.iter().copied());
        self.set_grid_cell(row, col, eid, flag)?;
        self.renumber_shunts()?;

        Ok(PlacedBlock {
            effect_id: eid,
            name: body::effect_name(eid).unwrap_or_else(|| spec.to_string()),
            record_offset: at,
            record_bytes: record.len(),
            row,
            col,
            route_flag: flag,
            order_unverified: UNVERIFIED_ORDER.contains(&family),
        })
    }

    /// Removes block `spec` (e.g. "Drive 2"): its record, and its grid cell, which
    /// becomes a shunt with the same route flag so the signal still passes.
    /// Modifiers that targeted it stay, inert.
    pub fn remove_block(&mut self, spec: &str) -> Result<(), EditError> {
        let eid = effect_id(spec)?;
        let rec = self
            .records()?
            .into_iter()
            .find(|r| r.effect_id == eid)
            .ok_or_else(|| EditError::NoBlock(spec.into()))?;
        self.body.drain(rec.start..rec.start + rec.size);
        let (rows, cols) = self.grid_shape();
        for r in 0..rows {
            for c in 0..cols {
                let (id, flag) = self.grid_cell(r, c)?;
                if id == eid {
                    let shunt = self.unused_shunt_id();
                    self.set_grid_cell(r, c, shunt, flag)?;
                    self.renumber_shunts()?;
                }
            }
        }
        Ok(())
    }

    /// Makes scene 1..8 use a channel of a block instance, e.g. "Drive 2".
    pub fn set_instance_scene_channel(
        &mut self,
        spec: &str,
        scene: usize,
        channel: char,
    ) -> Result<(), EditError> {
        let rec = self.record_of(spec)?;
        let (i, ch) = (scene_index(scene)?, channel_index(channel)?);
        let header = rec.start + RECORD_LEAD_WORDS * 2;
        let off = if i == 0 {
            header - 2
        } else {
            header + (i - 1) * 2
        };
        put_u16(&mut self.body, off, ch as u16);
        Ok(())
    }

    /// Bypasses or engages a block instance in scene 1..8.
    pub fn set_instance_scene_bypass(
        &mut self,
        spec: &str,
        scene: usize,
        bypassed: bool,
    ) -> Result<(), EditError> {
        let rec = self.record_of(spec)?;
        let i = scene_index(scene)?;
        let header = rec.start + RECORD_LEAD_WORDS * 2;
        put_u16(&mut self.body, header + (7 + i) * 2, bypassed as u16);
        Ok(())
    }

    /// Grid blocks that are bypassed in all 8 scenes, in storage order. They
    /// still cost CPU on the unit (a bypassed block keeps its DSP), so they
    /// are the first thing to remove when a preset runs out of CPU, unless a
    /// footswitch or controller engages them.
    pub fn idle_blocks(&self) -> Result<Vec<String>, EditError> {
        Ok(self
            .records()?
            .into_iter()
            .filter(|r| r.effect_id != SYSTEM_RECORD_ID)
            .filter(|r| {
                let header = r.start + RECORD_LEAD_WORDS * 2;
                (0..8).all(|i| u16_at(&self.body, header + (7 + i) * 2) != 0)
            })
            .map(|r| {
                body::effect_name(r.effect_id).unwrap_or_else(|| format!("id {}", r.effect_id))
            })
            .collect())
    }

    /// A warning naming the idle blocks, for edits that add a block.
    pub fn idle_blocks_warning(&self) -> Result<Option<String>, EditError> {
        let idle = self.idle_blocks()?;
        Ok((!idle.is_empty()).then(|| {
            format!(
                "WARNING: bypassed in all 8 scenes but still using CPU: {}. \
                 If the unit shows \"CPU limited\", remove them (unless a footswitch engages them).",
                idle.join(", ")
            )
        }))
    }

    /// Copies every parameter of channel `from` to channel `to` of a block
    /// instance ("Drive 2"): type, knobs and the hidden ones a type change on
    /// the unit would load, as the editor's channel copy does.
    pub fn copy_channel(&mut self, spec: &str, from: char, to: char) -> Result<(), EditError> {
        let rec = self.record_of(spec)?;
        let (family, _) = parse_spec(spec)?;
        let header = rec.start + RECORD_LEAD_WORDS * 2;
        let cols = u16_at(&self.body, header + 30) as usize;
        let rows = u16_at(&self.body, header + 32) as usize;
        if self.model_id() == body::MODEL_FM3 && body::fm3_block_size(family) != Some(cols * rows) {
            return Err(EditError::OldLayout(spec.to_string()));
        }
        let (f, t) = (channel_index(from)?, channel_index(to)?);
        if f >= rows || t >= rows {
            return Err(EditError::OutOfRange("channel"));
        }
        // A channel's live ids 0..cols-1 are contiguous; channel A's start at header word 17.
        let base = header + 17 * 2;
        let src = base + f * cols * 2;
        let dst = base + t * cols * 2;
        self.body.copy_within(src..src + cols * 2, dst);
        Ok(())
    }

    fn record_of(&self, spec: &str) -> Result<Record, EditError> {
        let eid = effect_id(spec)?;
        self.records()?
            .into_iter()
            .find(|r| r.effect_id == eid)
            .ok_or_else(|| EditError::NoBlock(spec.into()))
    }
}
