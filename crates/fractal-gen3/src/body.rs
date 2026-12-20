//! Decoder for the decompressed preset body: scene names, routing grid, placed
//! blocks with per-channel types and per-scene state, amp knobs, cab settings,
//! modifiers and scene controllers.
//!
//! The layout follows the TypeScript decoder in mcp-midi-control, which was
//! itself reimplemented from the fractal-syx-codec reference decoder (both
//! Apache-2.0, see NOTICE). Output is kept field-for-field identical so the two
//! can be compared on the same files.

use crate::container::{ascii_name, u16_at};
use crate::tables;

pub const MODEL_AXE_FX_III: u8 = 0x10;
pub const MODEL_FM3: u8 = 0x11;
pub const MODEL_FM9: u8 = 0x12;

/// Words in a block header, before its per-channel parameter array.
/// Word 15 = columns (params per channel), word 16 = rows (channels), word 17 = type for header-typed blocks.
pub const BLOCK_HEADER_WORDS: usize = 23;

pub const CHANNEL_LETTERS: [char; 4] = ['A', 'B', 'C', 'D'];

/// Where a block family keeps its type id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeLoc {
    /// At this header word (channel A); channels B..D at the previous channel's param `cols - 6`.
    Header(usize),
    /// At this word of each channel's parameter array.
    Param(usize),
}

/// Per-model layout facts.
#[derive(Debug, Clone, Copy)]
pub struct DeviceProfile {
    pub model_id: u8,
    pub name: &'static str,
    pub grid_rows: usize,
    pub grid_cols: usize,
}

impl DeviceProfile {
    /// Unknown models fall back to the FM3 layout.
    pub fn for_model(model_id: u8) -> Self {
        match model_id {
            MODEL_FM9 => DeviceProfile {
                model_id,
                name: "FM9",
                grid_rows: 6,
                grid_cols: 14,
            },
            MODEL_AXE_FX_III => DeviceProfile {
                model_id,
                name: "Axe-Fx III",
                grid_rows: 6,
                grid_cols: 14,
            },
            _ => DeviceProfile {
                model_id: MODEL_FM3,
                name: "FM3",
                grid_rows: 4,
                grid_cols: 12,
            },
        }
    }

    /// The block family a parameter-column count identifies.
    pub fn block_for_cols(&self, cols: u16) -> Option<&'static str> {
        let specific = match (self.model_id, cols) {
            (MODEL_FM3, 144) => Some("Amp"),
            (MODEL_FM3, 121) => Some("MultiTap"),
            (MODEL_FM3, 114 | 113) => Some("Pitch"), // 113: firmware 10
            (MODEL_FM3, 106 | 101) => Some("Cab"),   // 101: firmware 10
            (MODEL_FM3, 89 | 88) => Some("Delay"),   // 89: firmware 12
            (MODEL_FM3, 71) => Some("Reverb"),
            (MODEL_FM3, 42..=44) => Some("Drive"), // 44: firmware 12, 42: firmware 10
            (MODEL_FM3, 32) => Some("Chorus"),     // firmware 12
            (MODEL_FM9, 147) => Some("Amp"),
            (MODEL_FM9, 121) => Some("MultiTap"),
            (MODEL_FM9, 113) => Some("Pitch"),
            (MODEL_FM9, 101) => Some("Cab"),
            (MODEL_FM9, 90) => Some("Delay"),
            (MODEL_FM9, 73) => Some("Reverb"),
            (MODEL_FM9, 42) => Some("Drive"),
            (MODEL_AXE_FX_III, 142) => Some("Amp"),
            (MODEL_AXE_FX_III, 121) => Some("MultiTap"),
            (MODEL_AXE_FX_III, 113) => Some("Pitch"),
            (MODEL_AXE_FX_III, 105) => Some("Cab"),
            (MODEL_AXE_FX_III, 88) => Some("Delay"),
            (MODEL_AXE_FX_III, 71) => Some("Reverb"),
            (MODEL_AXE_FX_III, 42) => Some("Drive"),
            _ => None,
        };
        specific.or(match cols {
            96 => Some("Plex Delay"),
            48 => Some("Ten-Tap"),
            40 => Some("Resonator"),
            37 => Some("Comp"),
            35 => Some("Phaser"),
            33 => Some("Flanger"),
            29 => Some("Chorus"),
            26 => Some("PEQ"),
            25 => Some("Wah"),
            24 => Some("Looper"),
            22 => Some("Tremolo"),
            21 => Some("Rotary"),
            20 => Some("GEQ"),
            19 => Some("Gate"),
            17 => Some("Mixer"),
            13 => Some("RingMod"),
            12 | 11 => Some("Enhancer"),
            10 => Some("Vol/Pan"),
            7 => Some("Multiplexer"),
            6 => Some("Return"),
            2 => Some("Send"),
            _ => None,
        })
    }

    /// Where a block family keeps its type id, if it has one.
    pub fn type_loc(&self, block: &str) -> Option<TypeLoc> {
        match block {
            "Chorus" | "Drive" | "Filter" | "Flanger" | "Phaser" | "Tremolo" | "Wah"
            | "Enhancer" | "Rotary" => Some(TypeLoc::Header(17)),
            "Comp" => Some(TypeLoc::Param(6)),
            "Amp" | "Delay" => Some(match self.model_id {
                MODEL_FM3 => TypeLoc::Param(0),
                MODEL_FM9 => TypeLoc::Param(4),
                _ => TypeLoc::Header(17),
            }),
            "Reverb" => Some(match self.model_id {
                MODEL_FM9 => TypeLoc::Param(4),
                _ => TypeLoc::Header(17),
            }),
            _ => None,
        }
    }
}

/// The type name for an id in a block family.
pub fn type_name(block: &str, id: u16) -> Option<&'static str> {
    let table = tables::table(block)?;
    table
        .binary_search_by_key(&id, |&(i, _)| i)
        .ok()
        .map(|i| table[i].1)
}

/// All named types of a block family, sorted by id.
pub fn type_names(block: &str) -> &'static [(u16, &'static str)] {
    tables::table(block).unwrap_or(&[])
}

/// Resolves a type name: an exact match (case ignored), else a unique substring.
pub fn find_type(block: &str, query: &str) -> Result<u16, String> {
    let names = type_names(block);
    if names.is_empty() {
        return Err("no type names for this block".into());
    }
    let q = query.trim().to_lowercase();
    if let Some(&(id, _)) = names.iter().find(|(_, n)| n.to_lowercase() == q) {
        return Ok(id);
    }
    let hits: Vec<_> = names
        .iter()
        .filter(|(_, n)| n.to_lowercase().contains(&q))
        .collect();
    match hits.as_slice() {
        [(id, _)] => Ok(*id),
        [] => Err(format!("no type matching \"{query}\"")),
        _ => Err(format!(
            "\"{query}\" matches {}: {}",
            hits.len(),
            hits.iter()
                .take(8)
                .map(|(i, n)| format!("{i} {n}"))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Effect ids of the first instance of each block family; instances 2..4 follow.
const EFFECT_BASES: &[(u16, &str)] = &[
    (37, "Input"),
    (42, "Output"),
    (46, "Comp"),
    (50, "GEQ"),
    (54, "PEQ"),
    (58, "Amp"),
    (62, "Cab"),
    (66, "Reverb"),
    (70, "Delay"),
    (74, "MultiTap"),
    (78, "Chorus"),
    (82, "Flanger"),
    (86, "Rotary"),
    (90, "Phaser"),
    (94, "Wah"),
    (98, "Formant"),
    (102, "Vol/Pan"),
    (106, "Tremolo"),
    (110, "Pitch"),
    (114, "Filter"),
    (118, "Drive"),
    (122, "Enhancer"),
    (126, "Mixer"),
    (130, "Synth"),
    (138, "Megatap"),
    (146, "Gate"),
    (150, "RingMod"),
    (154, "MultiComp"),
    (158, "Ten-Tap"),
    (162, "Resonator"),
    (166, "Looper"),
    (178, "Plex Delay"),
    (182, "Send"),
    (186, "Return"),
    (191, "Multiplexer"),
];

/// Live parameter count of each block family on an FM3 (firmware 12), read
/// from a unit. A stored block of the family holds this many words: columns
/// times channels.
const FM3_SIZES: &[(&str, usize)] = &[
    ("Input", 40),
    ("Output", 104),
    ("Comp", 148),
    ("GEQ", 80),
    ("PEQ", 132),
    ("Amp", 576),
    ("Cab", 424),
    ("Reverb", 284),
    ("Delay", 356),
    ("MultiTap", 484),
    ("Chorus", 128),
    ("Flanger", 132),
    ("Rotary", 84),
    ("Phaser", 140),
    ("Wah", 100),
    ("Formant", 48),
    ("Vol/Pan", 60),
    ("Tremolo", 88),
    ("Pitch", 456),
    ("Filter", 148),
    ("Drive", 176),
    ("Enhancer", 48),
    ("Mixer", 84),
    ("Synth", 168),
    ("Megatap", 70),
    ("Gate", 76),
    ("RingMod", 26),
    ("MultiComp", 148),
    ("Ten-Tap", 192),
    ("Resonator", 80),
    ("Looper", 24),
    ("Plex Delay", 384),
    ("Send", 2),
    ("Return", 6),
    ("Multiplexer", 28),
];

/// Stored size (columns x channels) of a block family on an FM3 with firmware 12.
pub fn fm3_block_size(family: &str) -> Option<usize> {
    FM3_SIZES
        .iter()
        .find(|(f, _)| *f == family)
        .map(|(_, n)| *n)
}

/// Four-channel widths of FM3 blocks saved by firmware 10.
const FM3_FW10_COLS: &[(&str, u16)] = &[
    ("Cab", 101),
    ("Delay", 88),
    ("Drive", 42),
    ("Drive", 43),
    ("Pitch", 113),
];

/// The families a stored FM3 block of this shape can be: those placed in the
/// grid if any is (`true`), else every family of that size (`false`).
fn fm3_candidates(cols: u16, rows: u16, placed: &[u16]) -> (Vec<&'static str>, bool) {
    let size = cols as usize * rows as usize;
    let is_placed = |family: &str| {
        effect_base(family)
            .is_some_and(|base| placed.iter().any(|&e| (base..base + 4).contains(&e)))
    };
    let mut all: Vec<&'static str> = FM3_SIZES
        .iter()
        .filter(|(_, n)| *n == size)
        .map(|(f, _)| *f)
        .chain(
            FM3_FW10_COLS
                .iter()
                .filter(|(_, c)| *c == cols && rows == 4)
                .map(|(f, _)| *f),
        )
        .collect();
    all.dedup();
    let placed_only: Vec<_> = all.iter().copied().filter(|f| is_placed(f)).collect();
    if placed_only.is_empty() {
        (all, false)
    } else {
        (placed_only, true)
    }
}

/// Effect id of a block family's first instance, e.g. "Delay" -> 70.
pub fn effect_base(family: &str) -> Option<u16> {
    EFFECT_BASES
        .iter()
        .find(|(_, n)| *n == family)
        .map(|(b, _)| *b)
}

/// Display name of an effect id, e.g. 58 -> "Amp 1", 119 -> "Drive 2".
pub fn effect_name(eid: u16) -> Option<String> {
    if let Some((_, name)) = EFFECT_BASES.iter().find(|(base, _)| *base == eid) {
        return Some(format!("{name} 1"));
    }
    EFFECT_BASES
        .iter()
        .find(|(base, _)| eid > *base && eid - base <= 3)
        .map(|(base, name)| format!("{name} {}", eid - base + 1))
}

/// Display name of a modifier source id.
pub fn modifier_source_name(id: u16) -> Option<&'static str> {
    Some(match id {
        1 => "LFO 1A",
        2 => "LFO 1B",
        3 => "LFO 2A",
        4 => "LFO 2B",
        5 => "ADSR 1",
        6 => "ADSR 2",
        7 => "Sequencer",
        8 => "Envelope Follower",
        9 => "Pitch Follower",
        10 => "Pedal 1",
        14 => "External 1",
        15 => "External 2",
        16 => "External 3",
        17 => "External 4",
        18 => "External 5",
        30 => "Scene Controller 1",
        31 => "Scene Controller 2",
        32 => "Scene Controller 3",
        33 => "Scene Controller 4",
        34 => "FC Pedal 1",
        35 => "FC Pedal 2",
        50 => "Control Switch 1",
        51 => "Control Switch 2",
        52 => "Control Switch 3",
        53 => "Control Switch 4",
        54 => "Control Switch 5",
        55 => "Control Switch 6",
        56 => "Manual 1",
        57 => "Manual 2",
        58 => "Manual 3",
        59 => "Manual 4",
        60 => "Manual 5",
        _ => return None,
    })
}

fn cab_bank_name(id: u16) -> String {
    match id {
        0 => "FACTORY 1".into(),
        1 => "FACTORY 2".into(),
        3 => "LEGACY".into(),
        _ => format!("bank_{id}"),
    }
}

/// Raw 0..65535 to a 0..10 knob, two decimals.
fn scale10(raw: u16) -> f64 {
    (raw as f64 / 65535.0 * 1000.0).round() / 100.0
}

// ── output model ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct GridCell {
    pub effect_id: u16,
    pub row: usize,
    pub col: usize,
    pub route_flag: u16,
    pub name: String,
    /// Rows feeding this cell.
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub from_rows: Option<Vec<usize>>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub is_shunt: Option<bool>,
}

/// Amp knobs of one channel, 0..10.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct AmpKnobs {
    pub drive: f64,
    pub bass: f64,
    pub mid: f64,
    pub treble: f64,
    pub master_volume: f64,
    pub depth: f64,
    pub sag: f64,
    pub presence: f64,
    pub negative_feedback: f64,
}

/// Byte offsets of the amp knobs from the channel's type word.
const AMP_KNOB_OFFSETS: [usize; 9] = [2, 4, 6, 8, 10, 32, 38, 40, 42];

/// Cab settings of one channel.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CabChannel {
    pub mode: String,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub dynacab1_id: Option<u16>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub dynacab1: Option<&'static str>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub dynacab2: Option<&'static str>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub mic: Option<String>,
}

/// One channel (A..D) of a block.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Channel {
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub type_id: Option<u16>,
    #[cfg_attr(
        feature = "serde",
        serde(rename = "type", skip_serializing_if = "Option::is_none")
    )]
    pub type_name: Option<&'static str>,
    #[cfg_attr(feature = "serde", serde(flatten))]
    pub amp: Option<AmpKnobs>,
    #[cfg_attr(feature = "serde", serde(flatten))]
    pub cab: Option<CabChannel>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Block {
    /// Block family, e.g. "Amp", "Delay".
    pub block: &'static str,
    pub cols: u16,
    pub rows: u16,
    /// Byte offset of the block header in the body.
    pub offset: usize,
    /// Byte offset of the per-channel parameter array.
    pub params_offset: usize,
    /// Channel index (0 = A) used by each of the 8 scenes.
    #[cfg_attr(
        feature = "serde",
        serde(
            skip_serializing_if = "Option::is_none",
            serialize_with = "ser::scene_channels"
        )
    )]
    pub scene_channels: Option<[u16; 8]>,
    /// Whether the block is bypassed in each of the 8 scenes.
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub scene_bypass: Option<[bool; 8]>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub type_id: Option<u16>,
    #[cfg_attr(
        feature = "serde",
        serde(rename = "type", skip_serializing_if = "Option::is_none")
    )]
    pub type_name: Option<&'static str>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub bank1: Option<String>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub cab1: Option<u16>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub bank2: Option<String>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub cab2: Option<u16>,
    /// Channels A..D, when the block has per-channel state.
    #[cfg_attr(
        feature = "serde",
        serde(
            skip_serializing_if = "Option::is_none",
            serialize_with = "ser::channels"
        )
    )]
    pub channels: Option<Vec<Channel>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "kebab-case")
)]
pub enum ModifierOrigin {
    /// From the modifier table before the block chain.
    PreChain,
    /// From a modifier slot inside the block chain.
    Chain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Modifier {
    pub source: String,
    pub target: String,
    pub param: u16,
    pub origin: ModifierOrigin,
    #[cfg_attr(feature = "serde", serde(skip))]
    pub source_id: u16,
    #[cfg_attr(feature = "serde", serde(skip))]
    pub target_eid: u16,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SceneController {
    pub controller: String,
    /// Per-scene value in percent, one decimal.
    pub values: Vec<f64>,
    pub raw: Vec<u16>,
}

/// A decoded preset body.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct PresetBody {
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub scene_names: Option<Vec<String>>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub grid: Option<Vec<GridCell>>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub blocks: Option<Vec<Block>>,
    /// Channels of the first Amp block.
    #[cfg_attr(
        feature = "serde",
        serde(
            skip_serializing_if = "Option::is_none",
            serialize_with = "ser::channels"
        )
    )]
    pub amp1: Option<Vec<Channel>>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub modifiers: Option<Vec<Modifier>>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub scene_controllers: Option<Vec<SceneController>>,
}

#[cfg(feature = "serde")]
mod ser {
    use super::{CHANNEL_LETTERS, Channel};
    use serde::Serializer;
    use serde::ser::SerializeMap;

    pub fn scene_channels<S: Serializer>(v: &Option<[u16; 8]>, s: S) -> Result<S::Ok, S::Error> {
        let names: Vec<String> = v
            .iter()
            .flatten()
            .map(|&c| {
                CHANNEL_LETTERS
                    .get(c as usize)
                    .map(|l| l.to_string())
                    .unwrap_or(format!("ch_{c}"))
            })
            .collect();
        s.collect_seq(names)
    }

    pub fn channels<S: Serializer>(v: &Option<Vec<Channel>>, s: S) -> Result<S::Ok, S::Error> {
        let channels = v.as_deref().unwrap_or_default();
        let mut map = s.serialize_map(Some(channels.len()))?;
        for (letter, ch) in CHANNEL_LETTERS.iter().zip(channels) {
            map.serialize_entry(&letter.to_string(), ch)?;
        }
        map.end()
    }
}

// ── decoding ───────────────────────────────────────────────────────────

/// Body offset of the grid: (effect id, routing) word pairs, column by column.
pub(crate) const GRID_BASE: usize = 0x104;

fn parse_grid(data: &[u8], rows: usize, cols: usize) -> Vec<GridCell> {
    let mut out = Vec::new();
    for col in 0..cols {
        for row in 0..rows {
            let idx = col * rows * 2 + row * 2;
            let eid = u16_at(data, GRID_BASE + idx * 2);
            let flag = u16_at(data, GRID_BASE + (idx + 1) * 2);
            if eid == 0 {
                continue;
            }
            let (name, is_shunt) = if eid > 1000 {
                (format!("Shunt {}", eid as i32 - 1023), Some(true))
            } else {
                (effect_name(eid).unwrap_or(format!("eid_{eid}")), None)
            };
            let from: Vec<usize> = (0..rows).filter(|r| flag & (1 << r) != 0).collect();
            out.push(GridCell {
                effect_id: eid,
                row,
                col,
                route_flag: flag,
                name,
                from_rows: (!from.is_empty()).then_some(from),
                is_shunt,
            });
        }
    }
    out
}

/// The block chain starts at the first of two consecutive 25x1 modifier slots.
pub(crate) fn find_block_chain_start(data: &[u8]) -> Option<usize> {
    let size = (BLOCK_HEADER_WORDS + 25) * 2;
    let mut off = 0x200;
    while (off as isize) < data.len() as isize - 70 {
        if u16_at(data, off + 30) == 25 && u16_at(data, off + 32) == 1 {
            let next = off + size;
            if next + 34 <= data.len()
                && u16_at(data, next + 30) == 25
                && u16_at(data, next + 32) == 1
            {
                return Some(off);
            }
        }
        off += 2;
    }
    None
}

/// Iterates the chain's block headers: (offset, cols, rows, size in bytes).
pub(crate) fn chain_entries(
    data: &[u8],
    start: usize,
) -> impl Iterator<Item = (usize, u16, u16, usize)> + '_ {
    let mut pos = start;
    std::iter::from_fn(move || {
        if pos + BLOCK_HEADER_WORDS * 2 + 2 > data.len() {
            return None;
        }
        let cols = u16_at(data, pos + 30);
        let rows = u16_at(data, pos + 32);
        if cols == 0 || rows == 0 || cols > 500 || rows > 8 {
            return None;
        }
        let size = (BLOCK_HEADER_WORDS + cols as usize * rows as usize) * 2;
        let entry = (pos, cols, rows, size);
        pos += size;
        Some(entry)
    })
}

fn channel_with_type(block: &str, tid: u16) -> Channel {
    Channel {
        type_id: Some(tid),
        type_name: type_name(block, tid),
        ..Default::default()
    }
}

/// Walks the stored blocks. On an FM3 a block is identified by its size among
/// the families placed in the grid (`placed`: effect ids); otherwise, and when
/// the grid is unknown, by its column count.
fn walk_blocks(
    data: &[u8],
    chain_start: usize,
    profile: &DeviceProfile,
    placed: Option<&[u16]>,
) -> Vec<Block> {
    let mut out = Vec::new();
    for (pos, cols, rows, _) in chain_entries(data, chain_start) {
        if cols == 25 && rows == 1 {
            continue; // modifier slot
        }
        let by_width = profile.block_for_cols(cols);
        let mut in_grid = false;
        let mut name = match placed {
            Some(placed) if profile.model_id == MODEL_FM3 => {
                let (candidates, placed_match) = fm3_candidates(cols, rows, placed);
                in_grid = placed_match;
                match candidates.as_slice() {
                    [] => match by_width {
                        Some(n) => n,
                        None => continue,
                    },
                    [one] => *one,
                    several => by_width
                        .filter(|w| several.contains(w))
                        .unwrap_or(several[0]),
                }
            }
            _ => match by_width {
                Some(n) => n,
                None => continue,
            },
        };
        let params = pos + BLOCK_HEADER_WORDS * 2;
        let c = cols as usize;
        let tie = matches!(placed, Some(p) if profile.model_id == MODEL_FM3 && fm3_candidates(cols, rows, p).0.len() > 1);

        if (placed.is_none() || tie)
            && matches!(name, "Comp" | "Filter" | "MultiComp")
            && cols == 37
            && rows == 4
        {
            name = if u16_at(data, params) >= 32767 {
                "MultiComp"
            } else if u16_at(data, params + 8) >= 100 {
                "Filter"
            } else {
                "Comp"
            };
        }
        if !in_grid
            && matches!(name, "Flanger" | "PEQ")
            && cols == 33
            && rows == 4
            && u16_at(data, pos + 34) > 28
        {
            continue; // a system block with the same width
        }

        let mut block = Block {
            block: name,
            cols,
            rows,
            offset: pos,
            params_offset: params,
            scene_channels: None,
            scene_bypass: None,
            type_id: None,
            type_name: None,
            bank1: None,
            cab1: None,
            bank2: None,
            cab2: None,
            channels: None,
        };

        // Scene 1's channel sits in the word before the header; scenes 2..8 in words 0..6; bypass in 7..14.
        if pos >= 2 {
            let mut ch = [0u16; 8];
            ch[0] = u16_at(data, pos - 2);
            for i in 0..7 {
                ch[i + 1] = u16_at(data, pos + i * 2);
            }
            let byp = std::array::from_fn(|i| u16_at(data, pos + (7 + i) * 2) != 0);
            block.scene_channels = Some(ch);
            block.scene_bypass = Some(byp);
        }

        if name == "Cab" {
            let bank1 = u16_at(data, pos + 34);
            let bank2 = u16_at(data, pos + 36);
            let cab1 = u16_at(data, pos + 42);
            let cab2 = u16_at(data, pos + 44);
            block.bank1 = Some(cab_bank_name(bank1));
            block.cab1 = Some(cab1);
            if cab2 != 0 {
                block.bank2 = Some(cab_bank_name(bank2));
                block.cab2 = Some(cab2);
            }
            let channels = (0..4)
                .map(|ch| {
                    let base = params + ch * c * 2;
                    let mode_id = u16_at(data, base + 50);
                    let mode = match mode_id {
                        0 => "LEGACY".to_string(),
                        1 => "DYNA-CAB".to_string(),
                        _ => format!("mode_{mode_id}"),
                    };
                    let mut cab = CabChannel {
                        mode,
                        dynacab1_id: None,
                        dynacab1: None,
                        dynacab2: None,
                        mic: None,
                    };
                    if mode_id == 1 {
                        let dc1 = u16_at(data, base + 79 * 2);
                        cab.dynacab1_id = Some(dc1);
                        cab.dynacab1 = type_name("DynaCab", dc1);
                        cab.dynacab2 = type_name("DynaCab", u16_at(data, base + 80 * 2));
                        let mic = u16_at(data, base + 83 * 2);
                        cab.mic = Some(match mic {
                            0 => "Condenser".into(),
                            1 => "Ribbon".into(),
                            2 => "Dynamic 1".into(),
                            3 => "Dynamic 2".into(),
                            _ => format!("mic_{mic}"),
                        });
                    }
                    Channel {
                        cab: Some(cab),
                        ..Default::default()
                    }
                })
                .collect();
            block.channels = Some(channels);
        } else if let Some(loc) = profile.type_loc(name) {
            match loc {
                TypeLoc::Header(word) => {
                    let tid = u16_at(data, pos + word * 2);
                    block.type_id = Some(tid);
                    block.type_name = type_name(name, tid);
                    if rows >= 4 && cols > 6 {
                        let channels = (0..4)
                            .map(|ch| {
                                let t = if ch == 0 {
                                    tid
                                } else {
                                    u16_at(data, params + (ch - 1) * c * 2 + (c - 6) * 2)
                                };
                                channel_with_type(name, t)
                            })
                            .collect();
                        block.channels = Some(channels);
                    }
                }
                TypeLoc::Param(word) if name == "Amp" => {
                    let channels = (0..4)
                        .map(|ch| {
                            let base = params + ch * c * 2 + word * 2;
                            let k = AMP_KNOB_OFFSETS.map(|off| scale10(u16_at(data, base + off)));
                            Channel {
                                amp: Some(AmpKnobs {
                                    drive: k[0],
                                    bass: k[1],
                                    mid: k[2],
                                    treble: k[3],
                                    master_volume: k[4],
                                    depth: k[5],
                                    sag: k[6],
                                    presence: k[7],
                                    negative_feedback: k[8],
                                }),
                                ..channel_with_type("Amp", u16_at(data, base))
                            }
                        })
                        .collect();
                    block.channels = Some(channels);
                }
                TypeLoc::Param(word) if rows >= 4 => {
                    let channels = (0..4)
                        .map(|ch| {
                            channel_with_type(name, u16_at(data, params + ch * c * 2 + word * 2))
                        })
                        .collect();
                    block.channels = Some(channels);
                }
                TypeLoc::Param(word) => {
                    let tid = u16_at(data, params + word * 2);
                    block.type_id = Some(tid);
                    block.type_name = type_name(name, tid);
                }
            }
        }
        out.push(block);
    }
    out
}

const MODIFIER_TABLE_START: usize = 0x240;
const MODIFIER_FIRST_WORD: usize = 502;
const MODIFIER_ENTRY_WORDS: usize = 48;
const MODIFIER_MAX_ENTRIES: usize = 12;

fn modifier(source_id: u16, target_eid: u16, param: u16, origin: ModifierOrigin) -> Modifier {
    Modifier {
        source: modifier_source_name(source_id)
            .map(str::to_string)
            .unwrap_or(format!("source_{source_id}")),
        target: effect_name(target_eid).unwrap_or(format!("eid_{target_eid}")),
        param,
        origin,
        source_id,
        target_eid,
    }
}

fn pre_chain_modifiers(data: &[u8]) -> Vec<Modifier> {
    let mut out = Vec::new();
    for i in 0..MODIFIER_MAX_ENTRIES {
        let abs = MODIFIER_TABLE_START + (MODIFIER_FIRST_WORD + i * MODIFIER_ENTRY_WORDS) * 2;
        if abs + 24 > data.len() || u16_at(data, abs) != 25 {
            break;
        }
        let source = u16_at(data, abs + 4);
        let target = u16_at(data, abs + 20);
        let param = u16_at(data, abs + 22);
        if source == 0 && target == 0 && param == 0 {
            continue;
        }
        out.push(modifier(source, target, param, ModifierOrigin::PreChain));
    }
    out
}

fn chain_modifiers(data: &[u8], chain_start: usize) -> Vec<Modifier> {
    chain_entries(data, chain_start)
        .filter(|&(_, cols, rows, _)| cols == 25 && rows == 1)
        .filter_map(|(pos, ..)| {
            let params = pos + BLOCK_HEADER_WORDS * 2;
            let target = u16_at(data, params + 4);
            (target != 0).then(|| {
                modifier(
                    u16_at(data, pos + 34),
                    target,
                    u16_at(data, params + 6),
                    ModifierOrigin::Chain,
                )
            })
        })
        .collect()
}

const SCENE_CTRL_VALUE_WORD: usize = 42;

fn scene_controllers(data: &[u8]) -> Vec<SceneController> {
    let mut out = Vec::new();
    for sc in 0..4 {
        let off = MODIFIER_TABLE_START + (SCENE_CTRL_VALUE_WORD + sc * 8) * 2;
        if off + 16 > data.len() {
            break;
        }
        let raw: Vec<u16> = (0..8).map(|i| u16_at(data, off + i * 2)).collect();
        if raw.iter().any(|&v| v != 0) {
            out.push(SceneController {
                controller: format!("Scene Controller {}", sc + 1),
                values: raw
                    .iter()
                    .map(|&v| (v as f64 / 65535.0 * 1000.0).round() / 10.0)
                    .collect(),
                raw,
            });
        }
    }
    out
}

/// Decodes a decompressed preset body for the given model.
pub fn decode_body(body: &[u8], model_id: u8) -> PresetBody {
    let profile = DeviceProfile::for_model(model_id);
    let mut out = PresetBody::default();

    if body.len() >= 0x104 {
        out.scene_names = Some((0..8).map(|i| ascii_name(body, 4 + i * 32, 32)).collect());
    }
    if body.len() >= 0x1C4 {
        out.grid = Some(parse_grid(body, profile.grid_rows, profile.grid_cols));
    }

    let chain_start = find_block_chain_start(body);
    if let Some(start) = chain_start {
        let placed: Option<Vec<u16>> = out.grid.as_ref().map(|g| {
            g.iter()
                .map(|c| c.effect_id)
                .filter(|&e| e < 1024)
                .collect()
        });
        let blocks = walk_blocks(
            body,
            start,
            &profile,
            placed.as_deref().filter(|p| !p.is_empty()),
        );
        out.amp1 = blocks
            .iter()
            .find(|b| b.block == "Amp")
            .and_then(|b| b.channels.clone());
        out.blocks = Some(blocks);
    }

    // Pre-chain entries win over chain entries for the same (target, param).
    let mut merged = pre_chain_modifiers(body);
    if let Some(start) = chain_start {
        for m in chain_modifiers(body, start) {
            if !merged
                .iter()
                .any(|p| p.target == m.target && p.param == m.param)
            {
                merged.push(m);
            }
        }
    }
    if !merged.is_empty() {
        out.modifiers = Some(merged);
    }

    if body.len() >= MODIFIER_TABLE_START + SCENE_CTRL_VALUE_WORD * 2 + 64 {
        let sc = scene_controllers(body);
        if !sc.is_empty() {
            out.scene_controllers = Some(sc);
        }
    }
    out
}
