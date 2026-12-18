//! Bindings for Kotlin (Android, desktop JVM) and Swift, generated with UniFFI.
//!
//! - [`decode_preset_json`] and [`summarize_preset`] read `.syx` files.
//! - [`PresetFile`] edits a preset offline.
//! - [`Fm3`] talks to a unit, through a [`UsbTransport`] the host app implements
//!   (Android's USB host connection) or a serial port on desktop systems
//!   ([`Fm3::open_serial`], [`unit_ports`]). Its calls block until the device
//!   confirms; call them off the main thread.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fractal_gen3::body::MODEL_FM3;
use fractal_gen3::device::{Device, Transport};

type AnyTransport = Box<dyn Transport + Send>;
use fractal_gen3::protocol::effect_id;
use fractal_gen3::{DecodedPreset, Preset, PresetDump, Target};

uniffi::setup_scaffolding!();

#[derive(Debug, uniffi::Error)]
#[uniffi(flat_error)]
pub enum FfiError {
    /// The file is not a valid preset dump.
    Codec(String),
    /// An edit could not be applied.
    Edit(String),
    /// The device refused, did not answer, or the transport failed.
    Device(String),
    /// An argument is invalid.
    Argument(String),
}

impl std::fmt::Display for FfiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FfiError::Codec(m)
            | FfiError::Edit(m)
            | FfiError::Device(m)
            | FfiError::Argument(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for FfiError {}

impl From<fractal_gen3::Error> for FfiError {
    fn from(e: fractal_gen3::Error) -> Self {
        FfiError::Codec(e.to_string())
    }
}

impl From<fractal_gen3::EditError> for FfiError {
    fn from(e: fractal_gen3::EditError) -> Self {
        FfiError::Edit(e.to_string())
    }
}

impl From<fractal_gen3::device::DeviceError> for FfiError {
    fn from(e: fractal_gen3::device::DeviceError) -> Self {
        FfiError::Device(e.to_string())
    }
}

fn channel_letter(channel: &str) -> Result<char, FfiError> {
    match channel.trim().to_ascii_uppercase().as_str() {
        c @ ("A" | "B" | "C" | "D") => Ok(c.chars().next().unwrap()),
        _ => Err(FfiError::Argument(format!(
            "channel must be A..D, got {channel:?}"
        ))),
    }
}

fn block_id(block: &str) -> Result<u16, FfiError> {
    effect_id(block, 1).ok_or_else(|| FfiError::Argument(format!("unknown block {block:?}")))
}

// ── files ──────────────────────────────────────────────────────────────

/// The whole decoded preset as JSON (same shape as `fg3 decode`).
#[uniffi::export]
pub fn decode_preset_json(syx: Vec<u8>) -> Result<String, FfiError> {
    let preset = DecodedPreset::from_syx(&syx)?;
    Ok(serde_json::to_string(&preset).expect("decoded preset serializes"))
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PresetSummary {
    pub name: String,
    /// Slot the file is written to when sent; `None` for the edit buffer.
    pub target_slot: Option<u16>,
    pub crc_valid: bool,
    /// Block families the preset holds, e.g. "Amp", "Cab", "Delay".
    pub blocks: Vec<String>,
    pub scene_names: Vec<String>,
}

/// The facts a list or a confirmation screen needs.
#[uniffi::export]
pub fn summarize_preset(syx: Vec<u8>) -> Result<PresetSummary, FfiError> {
    let (dump, _) = PresetDump::parse_at(&syx, 0, None)?;
    let p = DecodedPreset::from_dump(&dump)?;
    Ok(PresetSummary {
        name: p.preset_name,
        target_slot: match dump.target() {
            Target::Slot(s) => Some(s),
            Target::EditBuffer => None,
        },
        crc_valid: p.crc_valid,
        blocks: p
            .body
            .blocks
            .unwrap_or_default()
            .iter()
            .map(|b| b.block.to_string())
            .collect(),
        scene_names: p.body.scene_names.unwrap_or_default(),
    })
}

/// A preset being edited offline.
#[derive(uniffi::Object)]
pub struct PresetFile {
    inner: Mutex<Preset>,
}

#[uniffi::export]
impl PresetFile {
    #[uniffi::constructor]
    pub fn new(syx: Vec<u8>) -> Result<Arc<Self>, FfiError> {
        Ok(Arc::new(PresetFile {
            inner: Mutex::new(Preset::from_syx(&syx)?),
        }))
    }

    pub fn name(&self) -> String {
        self.inner.lock().unwrap().name()
    }

    pub fn set_name(&self, name: String) {
        self.inner.lock().unwrap().set_name(&name);
    }

    pub fn set_scene_name(&self, scene: u8, name: String) -> Result<(), FfiError> {
        Ok(self
            .inner
            .lock()
            .unwrap()
            .set_scene_name(scene as usize, &name)?)
    }

    /// Where the file is written when sent: a slot, or `None` for the edit buffer.
    pub fn set_target_slot(&self, slot: Option<u16>) {
        self.inner
            .lock()
            .unwrap()
            .set_target(slot.map_or(Target::EditBuffer, Target::Slot));
    }

    /// Sets a block type by name (exact, or a unique part of it). Returns the type id.
    pub fn set_block_type(
        &self,
        block: String,
        channel: String,
        type_name: String,
    ) -> Result<u16, FfiError> {
        Ok(self.inner.lock().unwrap().set_block_type_by_name(
            &block,
            channel_letter(&channel)?,
            &type_name,
        )?)
    }

    pub fn set_scene_bypass(
        &self,
        block: String,
        scene: u8,
        bypassed: bool,
    ) -> Result<(), FfiError> {
        Ok(self
            .inner
            .lock()
            .unwrap()
            .set_scene_bypass(&block, scene as usize, bypassed)?)
    }

    pub fn set_scene_channel(
        &self,
        block: String,
        scene: u8,
        channel: String,
    ) -> Result<(), FfiError> {
        Ok(self.inner.lock().unwrap().set_scene_channel(
            &block,
            scene as usize,
            channel_letter(&channel)?,
        )?)
    }

    pub fn set_delay_time_ms(&self, channel: String, ms: f64) -> Result<(), FfiError> {
        Ok(self
            .inner
            .lock()
            .unwrap()
            .set_delay_time_ms(channel_letter(&channel)?, ms)?)
    }

    pub fn to_syx(&self) -> Result<Vec<u8>, FfiError> {
        Ok(self.inner.lock().unwrap().to_syx()?)
    }
}

// ── device ─────────────────────────────────────────────────────────────

#[derive(Debug, uniffi::Error)]
#[uniffi(flat_error)]
pub enum TransportError {
    Failed(String),
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TransportError::Failed(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for TransportError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for TransportError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        TransportError::Failed(e.reason)
    }
}

/// A byte pipe to the unit, implemented by the host app.
#[uniffi::export(with_foreign)]
pub trait UsbTransport: Send + Sync {
    fn send(&self, bytes: Vec<u8>) -> Result<(), TransportError>;
    /// Returns up to `max_len` bytes that arrive within `timeout_ms`; empty on timeout.
    fn recv(&self, max_len: u32, timeout_ms: u32) -> Result<Vec<u8>, TransportError>;
}

struct Bridge(Arc<dyn UsbTransport>);

fn io_err(e: TransportError) -> std::io::Error {
    std::io::Error::other(e.to_string())
}

impl Transport for Bridge {
    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.0.send(bytes.to_vec()).map_err(io_err)
    }

    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> std::io::Result<usize> {
        let got = self
            .0
            .recv(buf.len() as u32, timeout.as_millis().max(1) as u32)
            .map_err(io_err)?;
        let n = got.len().min(buf.len());
        buf[..n].copy_from_slice(&got[..n]);
        Ok(n)
    }
}

/// Serial ports that look like a unit, on desktop systems; empty on Android.
#[uniffi::export]
pub fn unit_ports() -> Vec<String> {
    #[cfg(not(target_os = "android"))]
    {
        fractal_gen3::serial::unit_ports().unwrap_or_default()
    }
    #[cfg(target_os = "android")]
    {
        Vec::new()
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CurrentPreset {
    pub slot: u16,
    pub name: String,
    /// 1..8
    pub scene: u8,
}

/// An FM3 reached through a host-supplied transport. Every call waits for the
/// device's confirmation.
#[derive(uniffi::Object)]
pub struct Fm3 {
    device: Mutex<Device<AnyTransport>>,
}

#[uniffi::export]
impl Fm3 {
    #[uniffi::constructor]
    pub fn new(transport: Arc<dyn UsbTransport>) -> Arc<Self> {
        Arc::new(Fm3 {
            device: Mutex::new(Device::new(Box::new(Bridge(transport)), MODEL_FM3)),
        })
    }

    /// Opens a unit's serial port (desktop systems; see [`unit_ports`]).
    #[uniffi::constructor]
    pub fn open_serial(path: String) -> Result<Arc<Self>, FfiError> {
        #[cfg(not(target_os = "android"))]
        {
            let t = fractal_gen3::serial::SerialTransport::open(&path)
                .map_err(|e| FfiError::Device(format!("cannot open {path}: {e}")))?;
            Ok(Arc::new(Fm3 {
                device: Mutex::new(Device::new(Box::new(t), MODEL_FM3)),
            }))
        }
        #[cfg(target_os = "android")]
        {
            let _ = path;
            Err(FfiError::Argument(
                "serial ports are not available on Android; use a UsbTransport".into(),
            ))
        }
    }

    pub fn current(&self) -> Result<CurrentPreset, FfiError> {
        let mut d = self.device.lock().unwrap();
        let (slot, name) = d.current_preset()?;
        Ok(CurrentPreset {
            slot,
            name,
            scene: d.scene()?,
        })
    }

    pub fn preset_name(&self, slot: u16) -> Result<String, FfiError> {
        Ok(self.device.lock().unwrap().preset_name(slot)?)
    }

    /// The stored preset as `.syx` bytes.
    pub fn export_preset(&self, slot: u16) -> Result<Vec<u8>, FfiError> {
        Ok(self.device.lock().unwrap().export_preset(slot)?.to_bytes())
    }

    /// Writes a `.syx` file where its header points (a slot, or the edit buffer).
    pub fn send_preset(&self, syx: Vec<u8>) -> Result<(), FfiError> {
        let dump = PresetDump::parse(&syx)?;
        Ok(self.device.lock().unwrap().send_dump(&dump)?)
    }

    pub fn switch_preset(&self, slot: u16) -> Result<(), FfiError> {
        Ok(self.device.lock().unwrap().switch_preset(slot)?)
    }

    pub fn store_preset(&self, slot: u16) -> Result<(), FfiError> {
        Ok(self.device.lock().unwrap().store_preset(slot)?)
    }

    /// Selects scene 1..8 and returns the scene the device reports.
    pub fn set_scene(&self, scene: u8) -> Result<u8, FfiError> {
        Ok(self.device.lock().unwrap().set_scene(scene)?)
    }

    pub fn bypassed(&self, block: String) -> Result<bool, FfiError> {
        Ok(self.device.lock().unwrap().bypassed(block_id(&block)?)?)
    }

    pub fn set_bypass(&self, block: String, bypassed: bool) -> Result<(), FfiError> {
        Ok(self
            .device
            .lock()
            .unwrap()
            .set_bypass(block_id(&block)?, bypassed)?)
    }
}
