//! Bindings for Kotlin (Android, desktop JVM) and Swift, generated with UniFFI.
//!
//! - [`decode_preset_json`] and [`summarize_preset`] read `.syx` files.
//! - [`PresetFile`] edits a preset offline.
//! - [`param_info`], [`block_params`] and [`block_types`] describe parameters.
//! - [`Fm3`] talks to a unit, through a [`UsbTransport`] the host app implements
//!   (Android's USB host connection) or a serial port on desktop systems
//!   ([`Fm3::open_serial`], [`unit_ports`]). Its calls block until the device
//!   confirms; call them off the main thread.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fractal_gen3::body::MODEL_FM3;
use fractal_gen3::device::{Device, Transport};

type AnyTransport = Box<dyn Transport + Send>;
use fractal_gen3::params::{self, Param};
use fractal_gen3::protocol::effect_id;
use fractal_gen3::{DecodedPreset, ParamValue, Preset, PresetDump, Target};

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

/// Effect id of a block name with an optional instance: "Delay" or "Delay2".
fn block_id(block: &str) -> Result<u16, FfiError> {
    let family = block.trim_end_matches(|c: char| c.is_ascii_digit());
    let instance = if family.len() < block.len() {
        block[family.len()..].parse().unwrap_or(0)
    } else {
        1
    };
    effect_id(family, instance)
        .ok_or_else(|| FfiError::Argument(format!("unknown block {block:?}")))
}

fn find(block: &str, param: &str) -> Result<&'static Param, FfiError> {
    params::find_param(block, param).map_err(FfiError::Argument)
}

// ── parameters ─────────────────────────────────────────────────────────

/// What a parameter is and how it is shown.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ParamInfo {
    pub id: u16,
    pub symbol: String,
    pub name: String,
    /// "knob10", "db", "ms", "hz", "percent", "enum"...
    pub unit: String,
    /// Display range of a continuous parameter.
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub log: bool,
    /// A list: set it with an ordinal or an option name.
    pub discrete: bool,
    /// Option names by ordinal (a type list's names for the block's type).
    pub options: Vec<String>,
}

fn info(block: &str, p: &Param) -> ParamInfo {
    let family = block.trim_end_matches(|c: char| c.is_ascii_digit());
    let options = if p.is_type() {
        let names = fractal_gen3::body::type_names(family);
        let len = names
            .iter()
            .map(|(id, _)| *id as usize + 1)
            .max()
            .unwrap_or(0);
        let mut out = vec![String::new(); len];
        for (id, name) in names {
            out[*id as usize] = name.to_string();
        }
        out
    } else {
        p.options.iter().map(|s| s.to_string()).collect()
    };
    let unit = serde_json::to_value(p.unit)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default();
    ParamInfo {
        id: p.id,
        symbol: p.symbol.into(),
        name: p.name.into(),
        unit,
        min: p.range().map(|r| r.0),
        max: p.range().map(|r| r.1),
        log: p.log,
        discrete: p.is_discrete(),
        options,
    }
}

/// A parameter by name, symbol or id (see `fg3 params`).
#[uniffi::export]
pub fn param_info(block: String, param: String) -> Result<ParamInfo, FfiError> {
    Ok(info(&block, find(&block, &param)?))
}

/// All named parameters of a block, by id.
#[uniffi::export]
pub fn block_params(block: String) -> Vec<ParamInfo> {
    params::block_params(&block)
        .iter()
        .map(|p| info(&block, p))
        .collect()
}

/// A block's type names by type id.
#[uniffi::export]
pub fn block_types(block: String) -> Vec<TypeName> {
    let family = block.trim_end_matches(|c: char| c.is_ascii_digit());
    fractal_gen3::body::type_names(family)
        .iter()
        .map(|(id, name)| TypeName {
            id: *id,
            name: name.to_string(),
        })
        .collect()
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TypeName {
    pub id: u16,
    pub name: String,
}

/// A block on the grid.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PlacedBlock {
    /// What the other calls take: "Amp", "Drive2".
    pub id: String,
    pub family: String,
    /// "Amp", "Drive 2".
    pub label: String,
    pub effect_id: u16,
}

/// A parameter's value on the unit.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ParamReading {
    pub param: ParamInfo,
    /// Raw value (0..65534), or the ordinal of a list.
    pub raw: u16,
    /// In display units, for a continuous parameter with a known range.
    pub value: Option<f64>,
    /// The option or type name, for a list.
    pub option: Option<String>,
}

fn reading(block: &str, p: &Param, raw: u16) -> ParamReading {
    ParamReading {
        param: info(block, p),
        raw,
        value: if p.is_discrete() {
            None
        } else {
            p.display(raw)
        },
        option: if p.is_discrete() {
            p.ordinal_name(block, raw).map(String::from)
        } else {
            None
        },
    }
}

/// The unit's answer to a set: the value as its screen shows it.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SetResult {
    pub raw: u16,
    /// e.g. "6.50", "375 ms", "PING-PONG".
    pub shown: Option<String>,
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

    /// Effect blocks on the grid, in signal order (Input, Output and shunts left out).
    pub fn placed_blocks(&self) -> Vec<PlacedBlock> {
        let mut cells = self.inner.lock().unwrap().decode().grid.unwrap_or_default();
        cells.sort_by_key(|c| (c.col, c.row));
        let mut out: Vec<PlacedBlock> = Vec::new();
        for c in cells {
            let Some(name) = fractal_gen3::body::effect_name(c.effect_id) else {
                continue;
            };
            let (family, instance) = name.rsplit_once(' ').unwrap_or((&name, "1"));
            if matches!(family, "Input" | "Output")
                || out.iter().any(|b| b.effect_id == c.effect_id)
            {
                continue;
            }
            let id = if instance == "1" {
                family.to_string()
            } else {
                format!("{family}{instance}")
            };
            let label = if instance == "1" {
                family.to_string()
            } else {
                name.clone()
            };
            out.push(PlacedBlock {
                id,
                family: family.into(),
                label,
                effect_id: c.effect_id,
            });
        }
        out
    }

    pub fn scene_names(&self) -> Vec<String> {
        self.inner
            .lock()
            .unwrap()
            .decode()
            .scene_names
            .unwrap_or_default()
    }

    /// Moves scene `from` (1..8) to position `to`, with its name, channels,
    /// bypass states, level and scene controller values.
    pub fn move_scene(&self, from: u8, to: u8) -> Result<(), FfiError> {
        Ok(self
            .inner
            .lock()
            .unwrap()
            .move_scene(from as usize, to as usize)?)
    }

    /// Rearranges all scenes: new scene n is old scene `order[n - 1]`.
    pub fn reorder_scenes(&self, order: Vec<u8>) -> Result<(), FfiError> {
        let order: [usize; 8] = order
            .iter()
            .map(|&s| s as usize)
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| FfiError::Argument("give all 8 scenes".into()))?;
        Ok(self.inner.lock().unwrap().reorder_scenes(order)?)
    }

    /// A parameter of a block's channel, stored in the file.
    pub fn value(
        &self,
        block: String,
        channel: String,
        param: String,
    ) -> Result<ParamReading, FfiError> {
        let p = find(&block, &param)?;
        let raw = self
            .inner
            .lock()
            .unwrap()
            .live_param(&block, channel_letter(&channel)?, p.id)?;
        Ok(reading(&block, p, raw))
    }

    /// Sets a parameter in display units (an ordinal for a list).
    pub fn set_value(
        &self,
        block: String,
        channel: String,
        param: String,
        value: f64,
    ) -> Result<u16, FfiError> {
        let mut f = self.inner.lock().unwrap();
        Ok(f.set_named_param(
            &block,
            channel_letter(&channel)?,
            &param,
            ParamValue::Value(value),
        )?
        .1)
    }

    /// Sets a list parameter by option or type name.
    pub fn set_option(
        &self,
        block: String,
        channel: String,
        param: String,
        option: String,
    ) -> Result<u16, FfiError> {
        let mut f = self.inner.lock().unwrap();
        Ok(f.set_named_param(
            &block,
            channel_letter(&channel)?,
            &param,
            ParamValue::Name(&option),
        )?
        .1)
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

    /// The channel (A..D) a block uses in the current scene.
    pub fn channel(&self, block: String) -> Result<String, FfiError> {
        let c = self.device.lock().unwrap().channel(block_id(&block)?)?;
        Ok(((b'A' + c) as char).to_string())
    }

    /// Selects the channel a block uses in the current scene.
    pub fn set_channel(&self, block: String, channel: String) -> Result<(), FfiError> {
        let c = channel_letter(&channel)? as u8 - b'A';
        Ok(self
            .device
            .lock()
            .unwrap()
            .set_channel(block_id(&block)?, c)?)
    }

    /// Parameters of a block, on the channel the current scene uses, in one read.
    pub fn values(
        &self,
        block: String,
        params: Vec<String>,
    ) -> Result<Vec<ParamReading>, FfiError> {
        let eid = block_id(&block)?;
        let wanted = params
            .iter()
            .map(|q| find(&block, q))
            .collect::<Result<Vec<_>, _>>()?;
        let mut d = self.device.lock().unwrap();
        let r = d.read_block(eid)?;
        let n = r.values.len();
        let (stride, ch) = if n > 0 && n % 4 == 0 {
            (n / 4, d.channel(eid)? as usize)
        } else {
            (n, 0)
        };
        wanted
            .into_iter()
            .map(|p| {
                let raw = *r.values.get(ch * stride + p.id as usize).ok_or_else(|| {
                    FfiError::Device(format!("{block} has no value {} on the unit", p.id))
                })?;
                Ok(reading(&block, p, raw))
            })
            .collect()
    }

    /// Sets a parameter on the current scene's channel: display units for a
    /// continuous parameter, an ordinal for a list.
    pub fn set_value(
        &self,
        block: String,
        param: String,
        value: f64,
    ) -> Result<SetResult, FfiError> {
        let p = find(&block, &param)?;
        let eid = block_id(&block)?;
        let mut d = self.device.lock().unwrap();
        let (raw, echo) = if p.is_discrete() {
            if value < 0.0 || value.fract() != 0.0 || value > u16::MAX as f64 {
                return Err(FfiError::Argument(format!(
                    "{} is a list: give an ordinal",
                    p.symbol
                )));
            }
            (value as u16, d.set_param_ordinal(eid, p.id, value as u16)?)
        } else {
            let raw = p.to_raw(value).map_err(FfiError::Argument)?;
            (raw, d.set_param_raw(eid, p.id, raw)?)
        };
        Ok(SetResult {
            raw,
            shown: echo.text,
        })
    }

    /// Sets a list parameter by option or type name.
    pub fn set_option(
        &self,
        block: String,
        param: String,
        option: String,
    ) -> Result<SetResult, FfiError> {
        let p = find(&block, &param)?;
        let ord = p
            .find_ordinal(&block, &option)
            .map_err(FfiError::Argument)?;
        let echo = self
            .device
            .lock()
            .unwrap()
            .set_param_ordinal(block_id(&block)?, p.id, ord)?;
        Ok(SetResult {
            raw: ord,
            shown: echo.text,
        })
    }

    /// A scene's output level in dB (the Output block's scene level, -20..20).
    pub fn scene_level(&self, scene: u8) -> Result<f64, FfiError> {
        let r = self.values("Output".into(), vec![scene_level_param(scene)?])?;
        r[0].value
            .ok_or_else(|| FfiError::Device("no scene level".into()))
    }

    pub fn set_scene_level(&self, scene: u8, db: f64) -> Result<SetResult, FfiError> {
        self.set_value("Output".into(), scene_level_param(scene)?, db)
    }
}

fn scene_level_param(scene: u8) -> Result<String, FfiError> {
    if !(1..=8).contains(&scene) {
        return Err(FfiError::Argument(format!(
            "scene must be 1..8, got {scene}"
        )));
    }
    Ok(format!("OUTPUT_SCENE{scene}"))
}
