//! Editing presets offline: names, slot target, block types and parameters,
//! per-scene channel and bypass, and moving the amp and cab between presets.
//!
//! Edits work on the decompressed body. [`Preset::to_syx`] recompresses it,
//! recomputes the CRC, frame checksums and footer, and returns a dump the
//! device accepts.

use crate::body::{self, BLOCK_HEADER_WORDS, Block, DeviceProfile, TypeLoc};
use crate::container::{self, RAW_PATCH_NAME_LEN, RAW_PATCH_NAME_OFFSET, u16_at};
use crate::params::{self, Param};
use crate::{DecodedPreset, Error, PresetBody, PresetDump, RawPatch, Target};

/// Body offset of the scene names: 8 fields of 32 bytes.
const SCENE_NAMES_OFFSET: usize = 4;
/// The Controllers block (LFOs, ADSRs, scene controllers) of an FM3 preset saved
/// by firmware 12: header offset and shape.
const CONTROLLERS_OFFSET: usize = 464;
const CONTROLLERS_SHAPE: (u16, u16) = (130, 4);
/// Live ids of the 4 scene controllers' values, 8 scenes each.
const SCENE_CONTROLLER_IDS: std::ops::Range<u16> = 72..104;
/// Live ids of the Output block's 8 scene levels.
const OUTPUT_SCENE_LEVEL_IDS: std::ops::Range<u16> = 18..26;
const SCENE_NAME_LEN: usize = 32;
/// The preset name keeps at least one NUL in its field.
const PRESET_NAME_MAX: usize = RAW_PATCH_NAME_LEN - 1;

/// The modifier table: 12 entries of 48 words.
/// The name preset lists show for an empty slot.
pub const EMPTY_NAME: &str = "<EMPTY>";

const MOD_TABLE: usize = 0x240 + 502 * 2;
const MOD_ENTRY_BYTES: usize = 48 * 2;
const MOD_ENTRIES: usize = 12;
const MOD_MARKER: u16 = 25;
/// Words a cleared entry keeps: marker, flag, two defaults, and the slot index.
const MOD_KEEP_WORDS: [usize; 5] = [0, 1, 23, 24, 27];
const MOD_SOURCE_WORD: usize = 2;
const MOD_TARGET_WORD: usize = 10;
const MOD_SLOT_INDEX_WORD: usize = 27;

const AMP_EID: u16 = 58;

/// A value for [`Preset::set_named_param`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ParamValue<'a> {
    /// In the parameter's display unit (knob 0..10, dB, ms...), or an ordinal for a list.
    Value(f64),
    /// A raw value, 0..=65534 for continuous parameters.
    Raw(u16),
    /// A type name, for the block's type.
    Name(&'a str),
}

/// Errors from editing a preset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// The preset has no block of this family.
    NoBlock(String),
    /// The block keeps no type, or none for that channel.
    NoTypeField(String),
    /// A type name matches no type, or several.
    UnknownType(String),
    /// Channel outside A..D, scene outside 1..8, or parameter outside the block.
    OutOfRange(&'static str),
    /// Base and donor do not share the layout the operation needs.
    LayoutMismatch(String),
    /// Every modifier entry is in use.
    NoFreeModifier,
    /// The block was saved by older firmware, whose layout differs.
    OldLayout(String),
    /// A parameter name or value that does not resolve.
    Param(String),
    /// The file could not be decoded or rebuilt.
    Codec(Error),
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditError::NoBlock(b) => write!(f, "the preset has no {b} block"),
            EditError::NoTypeField(b) => write!(f, "{b} keeps no type here"),
            EditError::UnknownType(why) => f.write_str(why),
            EditError::OutOfRange(what) => write!(f, "{what} is out of range"),
            EditError::LayoutMismatch(why) => write!(f, "base and donor differ: {why}"),
            EditError::NoFreeModifier => write!(f, "no free modifier entry in the base preset"),
            EditError::OldLayout(b) => write!(
                f,
                "the {b} block was saved by older firmware; load the preset on the unit and store it to update its layout"
            ),
            EditError::Param(why) => f.write_str(why),
            EditError::Codec(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for EditError {}

impl From<Error> for EditError {
    fn from(e: Error) -> Self {
        EditError::Codec(e)
    }
}

/// What [`Preset::transplant_amp`] changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransplantReport {
    /// Channel index (0 = A) the amp and cab use in each scene.
    pub scene_channels: [u16; 8],
    /// Base modifier entries that targeted the amp and were cleared.
    pub cleared_modifiers: usize,
    /// Donor amp modifiers copied into free entries.
    pub copied_modifiers: usize,
}

/// An editable preset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    pub(crate) dump: PresetDump,
    pub(crate) raw_patch: Vec<u8>,
    pub(crate) body: Vec<u8>,
}

pub(crate) fn put_u16(data: &mut [u8], off: usize, v: u16) {
    data[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

pub(crate) fn channel_index(channel: char) -> Result<usize, EditError> {
    body::CHANNEL_LETTERS
        .iter()
        .position(|&c| c == channel.to_ascii_uppercase())
        .ok_or(EditError::OutOfRange("channel"))
}

pub(crate) fn scene_index(scene: usize) -> Result<usize, EditError> {
    (1..=8)
        .contains(&scene)
        .then(|| scene - 1)
        .ok_or(EditError::OutOfRange("scene"))
}

impl Preset {
    /// Reads the first preset dump in `bytes`.
    pub fn from_syx(bytes: &[u8]) -> Result<Self, Error> {
        let (dump, _) = PresetDump::parse_at(bytes, 0, None)?;
        Self::from_dump(dump)
    }

    pub fn from_dump(dump: PresetDump) -> Result<Self, Error> {
        let raw = RawPatch::decode(dump.raw_patch())?;
        Ok(Preset {
            dump,
            raw_patch: raw.bytes,
            body: raw.body,
        })
    }

    /// Builds the dump: recompresses the body and recomputes every checksum.
    pub fn to_dump(&self) -> Result<PresetDump, Error> {
        let raw = container::reencode_raw_patch(&self.raw_patch, &self.body)?;
        let mut dump = self.dump.clone();
        dump.set_raw_patch(&raw)?;
        Ok(dump)
    }

    pub fn to_syx(&self) -> Result<Vec<u8>, Error> {
        Ok(self.to_dump()?.to_bytes())
    }

    pub fn model_id(&self) -> u8 {
        self.dump.model_id
    }

    /// The decompressed body, for edits this API does not cover.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    pub fn body_mut(&mut self) -> &mut [u8] {
        &mut self.body
    }

    /// Decodes the current state.
    pub fn decode(&self) -> PresetBody {
        body::decode_body(&self.body, self.dump.model_id)
    }

    /// Decodes the current state with its name and checks, as a reader would see the file.
    pub fn decoded(&self) -> Result<DecodedPreset, Error> {
        DecodedPreset::from_dump(&self.to_dump()?)
    }

    // ── names and target ──────────────────────────────────────────────

    pub fn name(&self) -> String {
        container::ascii_name(&self.raw_patch, RAW_PATCH_NAME_OFFSET, RAW_PATCH_NAME_LEN)
    }

    /// Sets the preset name, cut to 31 bytes.
    pub fn set_name(&mut self, name: &str) {
        let field = &mut self.raw_patch[RAW_PATCH_NAME_OFFSET..][..RAW_PATCH_NAME_LEN];
        field.fill(0);
        let bytes = &name.as_bytes()[..name.len().min(PRESET_NAME_MAX)];
        field[..bytes.len()].copy_from_slice(bytes);
    }

    /// Sets the name of scene 1..8, cut to 32 bytes.
    pub fn set_scene_name(&mut self, scene: usize, name: &str) -> Result<(), EditError> {
        let i = scene_index(scene)?;
        let field = &mut self.body[SCENE_NAMES_OFFSET + i * SCENE_NAME_LEN..][..SCENE_NAME_LEN];
        field.fill(0);
        let bytes = &name.as_bytes()[..name.len().min(SCENE_NAME_LEN)];
        field[..bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    /// Empties the preset the way the editor's "clear preset" does: nothing on
    /// the grid, named [`EMPTY_NAME`], no scene names. Block data stays in the body
    /// but nothing places it, so the preset is silent, and preset lists show the
    /// slot as empty. (The all-zero dump a never-used slot exports as is
    /// acknowledged by the unit but ignored, so it cannot erase a slot.)
    pub fn clear(&mut self) {
        let profile = DeviceProfile::for_model(self.dump.model_id);
        let end =
            (body::GRID_BASE + profile.grid_rows * profile.grid_cols * 4).min(self.body.len());
        self.body[body::GRID_BASE.min(end)..end].fill(0);
        self.set_name(EMPTY_NAME);
        for scene in 1..=8 {
            self.set_scene_name(scene, "").expect("scenes 1..8 exist");
        }
    }

    pub fn target(&self) -> Target {
        self.dump.target()
    }

    /// Where the file is written when sent: the edit buffer or a slot.
    pub fn set_target(&mut self, target: Target) {
        self.dump.set_target(target);
    }

    // ── blocks ─────────────────────────────────────────────────────────

    /// The first placed block of a family, e.g. "Delay".
    pub fn block(&self, family: &str) -> Result<Block, EditError> {
        self.decode()
            .blocks
            .into_iter()
            .flatten()
            .find(|b| b.block == family)
            .ok_or_else(|| EditError::NoBlock(family.to_string()))
    }

    /// Body offset of a block's type field for a channel; the inverse of the decoder.
    fn type_field(&self, block: &Block, channel: usize) -> Result<usize, EditError> {
        if block.block == "Cab" {
            return Err(EditError::NoTypeField("Cab".into()));
        }
        let profile = DeviceProfile::for_model(self.dump.model_id);
        let loc = profile
            .type_loc(block.block)
            .ok_or_else(|| EditError::NoTypeField(block.block.into()))?;
        let cols = block.cols as usize;
        Ok(match loc {
            TypeLoc::Header(word) if block.rows >= 4 && cols > 6 => {
                if channel == 0 {
                    block.offset + word * 2
                } else {
                    block.params_offset + ((channel - 1) * cols + cols - 6) * 2
                }
            }
            TypeLoc::Header(word) => block.offset + word * 2,
            TypeLoc::Param(word) if block.block == "Amp" || block.rows >= 4 => {
                block.params_offset + (channel * cols + word) * 2
            }
            TypeLoc::Param(word) => block.params_offset + word * 2,
        })
    }

    /// Sets the type id of a block's channel (A..D). Blocks without per-channel types ignore the channel.
    pub fn set_block_type(
        &mut self,
        family: &str,
        channel: char,
        type_id: u16,
    ) -> Result<(), EditError> {
        let block = self.block(family)?;
        let off = self.type_field(&block, channel_index(channel)?)?;
        put_u16(&mut self.body, off, type_id);
        Ok(())
    }

    /// Sets the type of a block's channel by name: an exact match, else a unique substring.
    pub fn set_block_type_by_name(
        &mut self,
        family: &str,
        channel: char,
        query: &str,
    ) -> Result<u16, EditError> {
        let id = body::find_type(family, query)
            .map_err(|why| EditError::UnknownType(format!("{family}: {why}")))?;
        self.set_block_type(family, channel, id)?;
        Ok(id)
    }

    /// Body offset of parameter `param` of a channel.
    fn param_field(block: &Block, channel: usize, param: usize) -> Result<usize, EditError> {
        if channel >= block.rows as usize {
            return Err(EditError::OutOfRange("channel"));
        }
        if param >= block.cols as usize {
            return Err(EditError::OutOfRange("parameter"));
        }
        Ok(block.params_offset + (channel * block.cols as usize + param) * 2)
    }

    /// Raw value of parameter `param` (0-based column) of a block's channel.
    pub fn param(&self, family: &str, channel: char, param: usize) -> Result<u16, EditError> {
        let block = self.block(family)?;
        Ok(u16_at(
            &self.body,
            Self::param_field(&block, channel_index(channel)?, param)?,
        ))
    }

    pub fn set_param(
        &mut self,
        family: &str,
        channel: char,
        param: usize,
        raw: u16,
    ) -> Result<(), EditError> {
        let block = self.block(family)?;
        let off = Self::param_field(&block, channel_index(channel)?, param)?;
        put_u16(&mut self.body, off, raw);
        Ok(())
    }

    // ── scene order ────────────────────────────────────────────────────

    /// Rearranges the scenes: scene `n` becomes what scene `order[n - 1]` was.
    /// A scene takes along its name, each block's channel and bypass state, its
    /// Output level and its 4 scene controller values. Needs a preset saved by
    /// firmware 12 (checked through the Output and Controllers blocks).
    pub fn reorder_scenes(&mut self, order: [usize; 8]) -> Result<(), EditError> {
        let mut seen = [false; 8];
        for &s in &order {
            let i = scene_index(s)?;
            if std::mem::replace(&mut seen[i], true) {
                return Err(EditError::OutOfRange("scene order (each scene once)"));
            }
        }
        let from = order.map(|s| s - 1);

        // Every group of 8 per-scene words, found before anything changes.
        let mut groups: Vec<[usize; 8]> = Vec::new();
        for block in self.decode().blocks.into_iter().flatten() {
            groups.push(std::array::from_fn(|i| {
                Self::scene_channel_field(&block, i)
            }));
            groups.push(std::array::from_fn(|i| block.offset + (7 + i) * 2));
        }
        let output = self.block_instance("Output")?;
        for row in 0..output.rows as usize {
            let ids: Vec<u16> = OUTPUT_SCENE_LEVEL_IDS.collect();
            let mut g = [0; 8];
            for (i, &id) in ids.iter().enumerate() {
                g[i] = self.live_field(&output, row, id)?;
            }
            groups.push(g);
        }
        let (cols, rows) = CONTROLLERS_SHAPE;
        let c = CONTROLLERS_OFFSET;
        if self.body.len() < c + 34
            || u16_at(&self.body, c + 30) != cols
            || u16_at(&self.body, c + 32) != rows
        {
            return Err(EditError::OldLayout("Controllers".into()));
        }
        let params = c + BLOCK_HEADER_WORDS * 2;
        for row in 0..rows as usize {
            for ctl in 0..4u16 {
                groups.push(std::array::from_fn(|i| {
                    let id = (SCENE_CONTROLLER_IDS.start + ctl * 8 + i as u16) as usize;
                    params - 12 + (row * cols as usize + id) * 2
                }));
            }
        }

        for g in groups {
            let old = g.map(|o| u16_at(&self.body, o));
            for i in 0..8 {
                put_u16(&mut self.body, g[i], old[from[i]]);
            }
        }
        let names: Vec<Vec<u8>> = (0..8)
            .map(|i| {
                self.body[SCENE_NAMES_OFFSET + i * SCENE_NAME_LEN..][..SCENE_NAME_LEN].to_vec()
            })
            .collect();
        for i in 0..8 {
            self.body[SCENE_NAMES_OFFSET + i * SCENE_NAME_LEN..][..SCENE_NAME_LEN]
                .copy_from_slice(&names[from[i]]);
        }
        Ok(())
    }

    /// Moves scene `from` to position `to`, shifting the scenes between them.
    pub fn move_scene(&mut self, from: usize, to: usize) -> Result<(), EditError> {
        let (f, t) = (scene_index(from)?, scene_index(to)?);
        let mut order: Vec<usize> = (1..=8).collect();
        let s = order.remove(f);
        order.insert(t, s);
        self.reorder_scenes(order.try_into().expect("8 scenes"))
    }

    // ── live parameters ────────────────────────────────────────────────

    /// A placed block by family and instance: "Delay" (the first) or "Delay2".
    pub fn block_instance(&self, spec: &str) -> Result<Block, EditError> {
        let family = spec.trim_end_matches(|c: char| c.is_ascii_digit());
        let instance: usize = if family.len() < spec.len() {
            spec[family.len()..]
                .parse()
                .map_err(|_| EditError::NoBlock(spec.into()))?
        } else {
            1
        };
        self.decode()
            .blocks
            .into_iter()
            .flatten()
            .filter(|b| b.block == family)
            .nth(instance.saturating_sub(1))
            .ok_or_else(|| EditError::NoBlock(spec.to_string()))
    }

    /// Body offset of live parameter `id` of a channel. A block stores its live
    /// parameter list contiguously, starting 6 words before the channel values,
    /// so channel A's ids 0..5 sit in the block header (confirmed on an FM3,
    /// firmware 12, for 27 block families).
    fn live_field(&self, block: &Block, channel: usize, id: u16) -> Result<usize, EditError> {
        let (cols, rows) = (block.cols as usize, block.rows as usize);
        if self.dump.model_id == body::MODEL_FM3
            && body::fm3_block_size(block.block) != Some(cols * rows)
        {
            return Err(EditError::OldLayout(block.block.to_string()));
        }
        if channel >= rows {
            return Err(EditError::OutOfRange("channel"));
        }
        if id as usize >= cols {
            return Err(EditError::OutOfRange("parameter"));
        }
        Ok(block.params_offset - 12 + (channel * cols + id as usize) * 2)
    }

    /// Raw value of a live parameter id of a block's channel.
    pub fn live_param(&self, spec: &str, channel: char, id: u16) -> Result<u16, EditError> {
        let block = self.block_instance(spec)?;
        Ok(u16_at(
            &self.body,
            self.live_field(&block, channel_index(channel)?, id)?,
        ))
    }

    /// Sets a live parameter id of a block's channel to a raw value.
    pub fn set_live_param(
        &mut self,
        spec: &str,
        channel: char,
        id: u16,
        raw: u16,
    ) -> Result<(), EditError> {
        let block = self.block_instance(spec)?;
        let off = self.live_field(&block, channel_index(channel)?, id)?;
        put_u16(&mut self.body, off, raw);
        Ok(())
    }

    /// A named parameter's raw value (see [`crate::params::find_param`]).
    pub fn named_param(
        &self,
        spec: &str,
        channel: char,
        name: &str,
    ) -> Result<(&'static Param, u16), EditError> {
        let p = params::find_param(spec, name).map_err(EditError::Param)?;
        Ok((p, self.live_param(spec, channel, p.id)?))
    }

    /// Sets a named parameter: a display value, a raw value, an ordinal for a
    /// list, or a type name for the block's type. Returns the parameter and the
    /// raw value written.
    pub fn set_named_param(
        &mut self,
        spec: &str,
        channel: char,
        name: &str,
        value: ParamValue<'_>,
    ) -> Result<(&'static Param, u16), EditError> {
        let p = params::find_param(spec, name).map_err(EditError::Param)?;
        let family = spec.trim_end_matches(|c: char| c.is_ascii_digit());
        let raw = match value {
            ParamValue::Raw(r) => r,
            ParamValue::Name(n) if p.is_type() => {
                p.find_ordinal(family, n).map_err(EditError::UnknownType)?
            }
            ParamValue::Name(n) => p.find_ordinal(family, n).map_err(EditError::Param)?,
            ParamValue::Value(v) if p.is_discrete() => {
                if v < 0.0 || v.fract() != 0.0 || v > u16::MAX as f64 {
                    return Err(EditError::Param(format!(
                        "{} is a list: give an ordinal (0, 1, 2...)",
                        p.symbol
                    )));
                }
                v as u16
            }
            ParamValue::Value(v) => p.to_raw(v).map_err(EditError::Param)?,
        };
        self.set_live_param(spec, channel, p.id, raw)?;
        Ok((p, raw))
    }

    /// Delay time of a channel in milliseconds (parameter 2 on the FM3; raw = ms x 8.192).
    pub fn set_delay_time_ms(&mut self, channel: char, ms: f64) -> Result<(), EditError> {
        if !(0.0..=8000.0).contains(&ms) {
            return Err(EditError::OutOfRange("delay time"));
        }
        self.set_param("Delay", channel, 2, (ms * 8.192).round() as u16)
    }

    /// Word offset of scene `i`'s channel: scene 1 sits just before the header.
    fn scene_channel_field(block: &Block, i: usize) -> usize {
        if i == 0 {
            block.offset - 2
        } else {
            block.offset + (i - 1) * 2
        }
    }

    /// Makes scene 1..8 use a channel of the block.
    pub fn set_scene_channel(
        &mut self,
        family: &str,
        scene: usize,
        channel: char,
    ) -> Result<(), EditError> {
        let block = self.block(family)?;
        let (i, ch) = (scene_index(scene)?, channel_index(channel)?);
        put_u16(
            &mut self.body,
            Self::scene_channel_field(&block, i),
            ch as u16,
        );
        Ok(())
    }

    /// Bypasses or engages the block in scene 1..8.
    pub fn set_scene_bypass(
        &mut self,
        family: &str,
        scene: usize,
        bypassed: bool,
    ) -> Result<(), EditError> {
        let block = self.block(family)?;
        let i = scene_index(scene)?;
        put_u16(&mut self.body, block.offset + (7 + i) * 2, bypassed as u16);
        Ok(())
    }

    // ── amp transplant ─────────────────────────────────────────────────

    /// Replaces this preset's Amp and Cab with the donor's, keeping everything else.
    ///
    /// - Copies the body from the word before the Amp header to the end of the Cab
    ///   (both blocks, all channels, knobs, model, cab and IR references). Both
    ///   presets must have the Amp and Cab at the same offsets and sizes.
    /// - Sets the amp and cab channel per scene (`scene_channels`, default: the
    ///   donor's) and engages both in every scene.
    /// - Clears this preset's modifiers that target the amp and copies the donor's
    ///   (for example control-switch boosts) into free entries, so the amp behaves
    ///   as in the donor with those switches off.
    pub fn transplant_amp(
        &mut self,
        donor: &Preset,
        scene_channels: Option<[u16; 8]>,
    ) -> Result<TransplantReport, EditError> {
        if donor.model_id() != self.model_id() {
            return Err(EditError::LayoutMismatch("different device models".into()));
        }
        let (amp, cab) = (self.block("Amp")?, self.block("Cab")?);
        let (donor_amp, donor_cab) = (donor.block("Amp")?, donor.block("Cab")?);
        for (a, b) in [(&amp, &donor_amp), (&cab, &donor_cab)] {
            if a.offset != b.offset || a.cols != b.cols || a.rows != b.rows {
                return Err(EditError::LayoutMismatch(format!(
                    "{} at body offset {} vs {}",
                    a.block, a.offset, b.offset
                )));
            }
        }
        let start = amp.offset - 2;
        let end = cab.offset + (BLOCK_HEADER_WORDS + cab.cols as usize * cab.rows as usize) * 2;
        if end <= start || end > self.body.len() || end > donor.body.len() {
            return Err(EditError::LayoutMismatch(
                "the Cab must follow the Amp".into(),
            ));
        }
        // A block right after the Cab keeps its scene 1 channel, which is the word
        // just before its header: it belongs to that block, not to the Cab.
        let next_here = self
            .decode()
            .blocks
            .into_iter()
            .flatten()
            .any(|b| b.offset == end);
        let copy_end = if next_here { end - 2 } else { end };
        self.body[start..copy_end].copy_from_slice(&donor.body[start..copy_end]);

        let channels = match scene_channels {
            Some(c) => c,
            None => donor_amp.scene_channels.ok_or(EditError::LayoutMismatch(
                "donor amp has no scene map".into(),
            ))?,
        };
        if channels.iter().any(|&c| c > 3) {
            return Err(EditError::OutOfRange("channel"));
        }
        for block in [&amp, &cab] {
            for (i, &c) in channels.iter().enumerate() {
                put_u16(&mut self.body, Self::scene_channel_field(block, i), c);
                put_u16(&mut self.body, block.offset + (7 + i) * 2, 0);
            }
        }

        let entry = |i: usize| MOD_TABLE + i * MOD_ENTRY_BYTES;
        let word = |d: &[u8], i: usize, w: usize| u16_at(d, entry(i) + w * 2);
        let targets_amp = |d: &[u8], i: usize| {
            word(d, i, 0) == MOD_MARKER && word(d, i, MOD_TARGET_WORD) == AMP_EID
        };
        // Free: an empty entry, or a dead one left from a template: no source and
        // a target block that is not on the grid, so it can never act.
        let placed: Vec<u16> = self
            .decode()
            .grid
            .unwrap_or_default()
            .iter()
            .map(|c| c.effect_id)
            .collect();
        let is_free = |d: &[u8], i: usize| {
            let target = word(d, i, MOD_TARGET_WORD);
            word(d, i, 0) == MOD_MARKER
                && word(d, i, MOD_SOURCE_WORD) == 0
                && (target == 0 || (target != AMP_EID && !placed.contains(&target)))
        };
        if entry(MOD_ENTRIES) > self.body.len() || entry(MOD_ENTRIES) > donor.body.len() {
            return Err(EditError::LayoutMismatch(
                "body too short for the modifier table".into(),
            ));
        }

        let mut cleared = 0;
        for i in 0..MOD_ENTRIES {
            if targets_amp(&self.body, i) {
                for w in (0..48).filter(|w| !MOD_KEEP_WORDS.contains(w)) {
                    put_u16(&mut self.body, entry(i) + w * 2, 0);
                }
                cleared += 1;
            }
        }
        let mut copied = 0;
        for i in (0..MOD_ENTRIES).filter(|&i| targets_amp(&donor.body, i)) {
            let free = (0..MOD_ENTRIES)
                .find(|&j| is_free(&self.body, j))
                .ok_or(EditError::NoFreeModifier)?;
            let slot_index = word(&self.body, free, MOD_SLOT_INDEX_WORD);
            self.body[entry(free)..entry(free) + MOD_ENTRY_BYTES]
                .copy_from_slice(&donor.body[entry(i)..entry(i) + MOD_ENTRY_BYTES]);
            put_u16(
                &mut self.body,
                entry(free) + MOD_SLOT_INDEX_WORD * 2,
                slot_index,
            );
            copied += 1;
        }

        Ok(TransplantReport {
            scene_channels: channels,
            cleared_modifiers: cleared,
            copied_modifiers: copied,
        })
    }
}
