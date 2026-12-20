//! Codec for gen-3 Fractal Audio preset dumps (Axe-Fx III, FM3, FM9).
//!
//! The crate only converts bytes to data and back: it does no I/O, so the same
//! code runs on desktop, Android, iOS and WebAssembly, with each platform
//! supplying its own transport.
//!
//! ```no_run
//! let bytes = std::fs::read("preset.syx").unwrap();
//! let preset = fractal_gen3::DecodedPreset::from_syx(&bytes).unwrap();
//! println!("{} ({} blocks)", preset.preset_name, preset.body.blocks.as_ref().map_or(0, Vec::len));
//! ```

pub mod author;
pub mod body;
pub mod container;
pub mod device;
mod error;
pub mod params;
pub mod place;
pub mod protocol;
#[cfg(feature = "serial")]
pub mod serial;
mod tables;

pub use author::{EMPTY_NAME, EditError, ParamValue, Preset, TransplantReport};
pub use body::{PresetBody, decode_body};
pub use container::{PresetDump, RawPatch, Target};
pub use error::Error;
pub use place::PlacedBlock;

/// A fully decoded preset: framing facts, the raw-patch check, and the body.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct DecodedPreset {
    pub model_id: u8,
    pub model_name: String,
    /// Name from the raw patch header.
    pub preset_name: String,
    /// Whether the stored CRC matches the raw patch.
    pub crc_valid: bool,
    pub decompressed_size: u16,
    #[cfg_attr(feature = "serde", serde(flatten))]
    pub body: PresetBody,
}

impl DecodedPreset {
    /// Decodes the first preset dump in `bytes`. Bytes after it are ignored.
    pub fn from_syx(bytes: &[u8]) -> Result<Self, Error> {
        let (dump, _) = PresetDump::parse_at(bytes, 0, None)?;
        Self::from_dump(&dump)
    }

    pub fn from_dump(dump: &PresetDump) -> Result<Self, Error> {
        let raw = RawPatch::decode(dump.raw_patch())?;
        Ok(DecodedPreset {
            model_id: dump.model_id,
            model_name: model_name(dump.model_id),
            preset_name: raw.name(),
            crc_valid: raw.crc_valid(),
            decompressed_size: raw.decompressed_size,
            body: decode_body(&raw.body, dump.model_id),
        })
    }
}

/// Display name of a model byte.
pub fn model_name(model_id: u8) -> String {
    match model_id {
        body::MODEL_AXE_FX_III => "Axe-Fx III".into(),
        body::MODEL_FM3 => "FM3".into(),
        body::MODEL_FM9 => "FM9".into(),
        _ => format!("model_0x{model_id:x}"),
    }
}
