//! Live messages: building requests, splitting a byte stream into frames, and
//! parsing what the device sends back. No I/O happens here; see [`crate::device`]
//! for the conversation over a transport.
//!
//! Every message is a SysEx frame `F0 00 01 74 <model> <func> <payload> <cs> F7`
//! with the same checksum as the preset dump frames.

use crate::container::{MANUFACTURER, SYSEX_END, SYSEX_START, checksum};

pub const FUNC_PARAMETER: u8 = 0x01;
pub const FUNC_REQUEST_PRESET_DUMP: u8 = 0x03;
pub const FUNC_BYPASS: u8 = 0x0A;
pub const FUNC_CHANNEL: u8 = 0x0B;
pub const FUNC_SCENE: u8 = 0x0C;
pub const FUNC_PATCH_NAME: u8 = 0x0D;
pub const FUNC_BLOCK_READ: u8 = 0x1F;
pub const FUNC_RESULT: u8 = 0x64;
pub const FUNC_BROADCAST_HEAD: u8 = 0x74;
pub const FUNC_BROADCAST_BODY: u8 = 0x75;
pub const FUNC_BROADCAST_END: u8 = 0x76;

const SUB_SET_DISCRETE: [u8; 2] = [0x09, 0x00];
const SUB_SET_CONTINUOUS: [u8; 2] = [0x52, 0x00];
pub const SUB_STORE: u8 = 0x26;
pub const SUB_SWITCH_PRESET: u8 = 0x27;
const QUERY: u8 = 0x7F;

/// Largest raw parameter value; continuous sets send `raw / RAW_MAX` as a float.
pub const RAW_MAX: u16 = 65534;

/// Builds one frame.
pub fn frame(model: u8, func: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 8);
    out.push(SYSEX_START);
    out.extend_from_slice(&MANUFACTURER);
    out.push(model);
    out.push(func);
    out.extend_from_slice(payload);
    out.push(checksum(&out));
    out.push(SYSEX_END);
    out
}

/// A 14-bit number as two septets, low first.
pub fn encode14(n: u16) -> [u8; 2] {
    [(n & 0x7F) as u8, ((n >> 7) & 0x7F) as u8]
}

pub fn decode14(lo: u8, hi: u8) -> u16 {
    (lo as u16 & 0x7F) | (hi as u16 & 0x7F) << 7
}

/// An IEEE-754 float as five septets, least significant first.
pub fn encode_f32(v: f32) -> [u8; 5] {
    let b = v.to_bits();
    [0, 7, 14, 21, 28].map(|s| ((b >> s) & 0x7F) as u8)
}

pub fn decode_f32(s: &[u8]) -> f32 {
    f32::from_bits(
        s.iter()
            .take(5)
            .enumerate()
            .fold(0u32, |acc, (i, &b)| acc | ((b as u32 & 0x7F) << (7 * i))),
    )
}

fn unpack16(s: &[u8]) -> u16 {
    (s[0] as u32 | (s[1] as u32) << 7 | (s[2] as u32) << 14) as u16
}

/// Requests a stored preset; the device answers with a preset dump.
pub fn request_preset_dump(model: u8, slot: u16) -> Vec<u8> {
    frame(
        model,
        FUNC_REQUEST_PRESET_DUMP,
        &[((slot >> 7) & 0x7F) as u8, (slot & 0x7F) as u8, 0],
    )
}

/// Loads a stored preset.
pub fn switch_preset(model: u8, slot: u16) -> Vec<u8> {
    let mut p = Vec::with_capacity(17);
    p.extend_from_slice(&[SUB_SWITCH_PRESET, 0]);
    p.extend_from_slice(&[0; 4]);
    p.extend_from_slice(&encode14(slot));
    p.extend_from_slice(&[0; 7]);
    frame(model, FUNC_PARAMETER, &p)
}

/// Stores the working buffer into a slot.
pub fn store_preset(model: u8, slot: u16) -> Vec<u8> {
    let mut p = vec![SUB_STORE, 0, 0, 0, 0, 0];
    p.extend_from_slice(&encode14(slot));
    p.extend_from_slice(&[0; 7]);
    frame(model, FUNC_PARAMETER, &p)
}

/// Selects scene 0..7.
pub fn set_scene(model: u8, scene: u8) -> Vec<u8> {
    frame(model, FUNC_SCENE, &[scene & 0x07])
}

/// Asks for the current scene.
pub fn get_scene(model: u8) -> Vec<u8> {
    frame(model, FUNC_SCENE, &[QUERY])
}

/// Asks for the name of a stored preset.
pub fn get_preset_name(model: u8, slot: u16) -> Vec<u8> {
    frame(model, FUNC_PATCH_NAME, &encode14(slot))
}

/// Asks for the current preset's number and name.
pub fn get_patch_name(model: u8) -> Vec<u8> {
    frame(model, FUNC_PATCH_NAME, &[QUERY, QUERY])
}

/// Bypasses or engages a block in the current scene.
pub fn set_bypass(model: u8, effect_id: u16, bypassed: bool) -> Vec<u8> {
    let id = encode14(effect_id);
    frame(model, FUNC_BYPASS, &[id[0], id[1], bypassed as u8])
}

/// Asks which channel the current scene uses for a block.
pub fn get_channel(model: u8, effect_id: u16) -> Vec<u8> {
    let id = encode14(effect_id);
    frame(model, FUNC_CHANNEL, &[id[0], id[1], QUERY])
}

/// Asks whether a block is bypassed in the current scene.
pub fn get_bypass(model: u8, effect_id: u16) -> Vec<u8> {
    let id = encode14(effect_id);
    frame(model, FUNC_BYPASS, &[id[0], id[1], QUERY])
}

/// Makes the current scene use channel 0..3 of a block.
pub fn set_channel(model: u8, effect_id: u16, channel: u8) -> Vec<u8> {
    let id = encode14(effect_id);
    frame(model, FUNC_CHANNEL, &[id[0], id[1], channel & 0x03])
}

fn set_param_float(model: u8, sub: [u8; 2], effect_id: u16, param_id: u16, value: f32) -> Vec<u8> {
    let mut p = Vec::with_capacity(15);
    p.extend_from_slice(&sub);
    p.extend_from_slice(&encode14(effect_id));
    p.extend_from_slice(&encode14(param_id));
    p.extend_from_slice(&encode_f32(value));
    p.extend_from_slice(&[0; 4]);
    frame(model, FUNC_PARAMETER, &p)
}

/// Sets a type or other list parameter to an ordinal, on the block's current channel.
pub fn set_param_ordinal(model: u8, effect_id: u16, param_id: u16, ordinal: u16) -> Vec<u8> {
    set_param_float(model, SUB_SET_DISCRETE, effect_id, param_id, ordinal as f32)
}

/// Sets a continuous parameter to a raw value (0..=65534), on the block's current channel.
pub fn set_param_raw(model: u8, effect_id: u16, param_id: u16, raw: u16) -> Vec<u8> {
    // Divide in double precision, then round once, as the editor does.
    let normalized = (raw.min(RAW_MAX) as f64 / RAW_MAX as f64) as f32;
    set_param_float(model, SUB_SET_CONTINUOUS, effect_id, param_id, normalized)
}

/// Asks for every parameter of a block, all channels; answered by a broadcast burst.
pub fn read_block(model: u8, effect_id: u16) -> Vec<u8> {
    frame(model, FUNC_BLOCK_READ, &encode14(effect_id))
}

// ── incoming ───────────────────────────────────────────────────────────

/// Splits a byte stream into SysEx frames. Bytes outside F0..F7 are dropped.
#[derive(Debug, Default)]
pub struct FrameSplitter {
    buf: Vec<u8>,
    inside: bool,
}

impl FrameSplitter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds bytes and returns the frames they complete.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for &b in bytes {
            if b == SYSEX_START {
                self.buf.clear();
                self.inside = true;
            }
            if !self.inside {
                continue;
            }
            self.buf.push(b);
            if b == SYSEX_END {
                out.push(std::mem::take(&mut self.buf));
                self.inside = false;
            }
        }
        out
    }
}

/// A frame from the device, decoded as far as this crate understands it.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// The device's result for a frame it received: `code` 0 means accepted.
    /// Seen on an FM3: 0x01 for a chunk with a bad checksum, 0x12 on the footer of a rejected dump.
    Result {
        func: u8,
        code: u8,
    },
    /// The current scene, 0..7.
    Scene(u8),
    /// The current preset's number and name.
    PatchName {
        slot: u16,
        name: String,
    },
    /// Start of a block's parameter burst.
    BlockHead {
        effect_id: u16,
        item_count: u16,
    },
    /// Raw parameter values, in parameter order.
    BlockValues(Vec<u16>),
    BlockEnd,
    /// The answer to a parameter set, a preset switch (sub 0x27) or a store (sub 0x26).
    ParamEcho {
        sub: u8,
        effect_id: u16,
        param_id: u16,
        value: f32,
        /// The value as the unit shows it, e.g. "10.09 sec" (parameter sets only).
        text: Option<String>,
    },
    /// The channel a block uses in the current scene (answer to a channel set or query).
    Channel {
        effect_id: u16,
        channel: u8,
    },
    /// Whether a block is bypassed in the current scene (answer to a bypass set or query).
    Bypass {
        effect_id: u16,
        bypassed: bool,
    },
    /// A preset dump frame (header, chunk or footer).
    Dump(u8),
    Other(u8),
}

/// Decodes a frame from the device. Returns `None` for frames that are not
/// Fractal Audio frames for `model` or whose checksum is wrong.
pub fn parse(model: u8, frame: &[u8]) -> Option<Message> {
    if frame.len() < 8
        || frame[0] != SYSEX_START
        || frame[1..4] != MANUFACTURER
        || frame[4] != model
        || frame[frame.len() - 1] != SYSEX_END
    {
        return None;
    }
    let cs = frame.len() - 2;
    if checksum(&frame[..cs]) != frame[cs] {
        return None;
    }
    let func = frame[5];
    let p = &frame[6..cs];
    Some(match func {
        FUNC_RESULT if p.len() >= 2 => Message::Result {
            func: p[0],
            code: p[1],
        },
        FUNC_SCENE if !p.is_empty() => Message::Scene(p[0]),
        FUNC_PATCH_NAME if p.len() >= 2 => Message::PatchName {
            slot: decode14(p[0], p[1]),
            name: p[2..]
                .iter()
                .take_while(|&&b| b != 0)
                .map(|&b| b as char)
                .collect::<String>()
                .trim()
                .to_string(),
        },
        FUNC_BROADCAST_HEAD if p.len() >= 4 => Message::BlockHead {
            effect_id: decode14(p[0], p[1]),
            item_count: decode14(p[2], p[3]),
        },
        FUNC_BROADCAST_BODY if p.len() >= 2 => {
            Message::BlockValues(p[2..].chunks_exact(3).map(unpack16).collect())
        }
        FUNC_BROADCAST_END => Message::BlockEnd,
        FUNC_CHANNEL if p.len() >= 3 => Message::Channel {
            effect_id: decode14(p[0], p[1]),
            channel: p[2],
        },
        FUNC_BYPASS if p.len() >= 3 => Message::Bypass {
            effect_id: decode14(p[0], p[1]),
            bypassed: p[2] != 0,
        },
        FUNC_PARAMETER if p.len() >= 11 => Message::ParamEcho {
            sub: p[0],
            effect_id: decode14(p[2], p[3]),
            param_id: decode14(p[4], p[5]),
            value: decode_f32(&p[6..11]),
            text: p.get(15..).and_then(display_text),
        },
        0x77..=0x79 => Message::Dump(func),
        _ => Message::Other(func),
    })
}

/// Unpacks a parameter echo's display text: 7-bit groups, most significant bit
/// first, ending at a zero byte.
fn display_text(packed: &[u8]) -> Option<String> {
    let (mut acc, mut bits, mut out) = (0u32, 0, Vec::new());
    for &b in packed {
        acc = (acc << 7) | (b & 0x7f) as u32;
        bits += 7;
        if bits >= 8 {
            bits -= 8;
            let byte = ((acc >> bits) & 0xff) as u8;
            if byte == 0 {
                break;
            }
            out.push(byte);
        }
    }
    let text = String::from_utf8_lossy(&out).trim().to_string();
    (!text.is_empty() && text.chars().all(|c| !c.is_control())).then_some(text)
}

/// All parameters of a block, as read live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockRead {
    pub effect_id: u16,
    /// Values the device announced; `values.len()` should match.
    pub item_count: u16,
    /// Channel-major: channel `c`'s parameter `p` is at `c * stride + p`.
    pub values: Vec<u16>,
}

impl BlockRead {
    /// The value of parameter `param_id` in channel 0..channels.
    pub fn value(&self, channels: usize, channel: usize, param_id: usize) -> Option<u16> {
        if channels == 0 || channel >= channels || self.values.len() % channels != 0 {
            return None;
        }
        let stride = self.values.len() / channels;
        (param_id < stride).then(|| self.values[channel * stride + param_id])
    }
}

/// Effect id of a block family's instance 1..4 (e.g. Delay 1 = 70).
pub fn effect_id(family: &str, instance: u16) -> Option<u16> {
    if !(1..=4).contains(&instance) {
        return None;
    }
    crate::body::effect_base(family).map(|base| base + instance - 1)
}
