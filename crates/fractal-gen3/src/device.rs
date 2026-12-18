//! Talking to a device over any byte transport (USB serial on desktop, a USB
//! host connection on Android, a test double in tests).
//!
//! Every request gets an answer, as observed on an FM3 (firmware 12):
//!
//! | request | answer |
//! |---|---|
//! | preset dump frames (0x77, 0x78, 0x79) | one result `64 <func> <code>` per frame; code 0 = accepted |
//! | preset switch, store | an echo of the request's sub-action |
//! | parameter set | an echo with the device's normalized value |
//! | channel, bypass (set or query) | the block's current channel or bypass state |
//! | scene (set or query) | the current scene |
//! | dump request, block read | the dump frames, or a 0x74/0x75/0x76 burst |
//!
//! Each method waits for its answer and fails on a refusal or a timeout.

use std::fmt;
use std::time::{Duration, Instant};

use crate::container::{CHUNK_LEN, FOOTER_LEN, HEADER_LEN};
use crate::protocol::{self, BlockRead, FrameSplitter, Message};
use crate::{Error, PresetDump};

/// A byte pipe to the device.
pub trait Transport {
    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()>;
    /// Reads whatever arrives within `timeout`; returns 0 bytes on timeout.
    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> std::io::Result<usize>;
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        (**self).send(bytes)
    }

    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> std::io::Result<usize> {
        (**self).recv(buf, timeout)
    }
}

#[derive(Debug)]
pub enum DeviceError {
    Io(std::io::Error),
    /// No complete answer in time.
    Timeout(&'static str),
    /// The device refused a frame (function, result code).
    Refused {
        func: u8,
        code: u8,
    },
    /// The answer could not be decoded.
    Codec(Error),
    /// The answer was not what the request asks for.
    Unexpected(String),
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeviceError::Io(e) => write!(f, "transport: {e}"),
            DeviceError::Timeout(what) => write!(f, "no answer from the device for {what}"),
            DeviceError::Refused { func: 0x79, code } => {
                write!(
                    f,
                    "the device rejected the preset dump (code {code:#04x}); nothing was written"
                )
            }
            DeviceError::Refused { func, code } => {
                write!(
                    f,
                    "the device refused function {func:#04x} (code {code:#04x})"
                )
            }
            DeviceError::Codec(e) => write!(f, "{e}"),
            DeviceError::Unexpected(what) => write!(f, "unexpected answer: {what}"),
        }
    }
}

impl std::error::Error for DeviceError {}

impl From<std::io::Error> for DeviceError {
    fn from(e: std::io::Error) -> Self {
        DeviceError::Io(e)
    }
}

impl From<Error> for DeviceError {
    fn from(e: Error) -> Self {
        DeviceError::Codec(e)
    }
}

/// The unit's answer to a parameter set.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ParamEcho {
    /// The value, normalized to 0..1 over the parameter's range.
    pub value: f32,
    /// The value as the unit shows it, e.g. "10.09 sec".
    pub text: Option<String>,
}

/// What to do with a frame while waiting for an answer.
enum Step<T> {
    Continue,
    Done(T),
}

pub struct Device<T: Transport> {
    transport: T,
    model: u8,
    splitter: FrameSplitter,
    /// How long to wait for an answer.
    pub timeout: Duration,
}

impl<T: Transport> Device<T> {
    pub fn new(transport: T, model: u8) -> Self {
        Device {
            transport,
            model,
            splitter: FrameSplitter::new(),
            timeout: Duration::from_millis(2000),
        }
    }

    pub fn model(&self) -> u8 {
        self.model
    }

    pub fn into_transport(self) -> T {
        self.transport
    }

    /// Sends `request` (if any) and feeds incoming frames to `step` until it is done.
    /// A nonzero result for `func` ends the wait with an error.
    fn exchange<R>(
        &mut self,
        request: &[u8],
        func: Option<u8>,
        what: &'static str,
        mut step: impl FnMut(&[u8], &Message) -> Result<Step<R>, DeviceError>,
    ) -> Result<R, DeviceError> {
        if !request.is_empty() {
            self.transport.send(request)?;
        }
        let deadline = Instant::now() + self.timeout;
        let mut buf = [0u8; 4096];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(DeviceError::Timeout(what));
            }
            let n = self
                .transport
                .recv(&mut buf, left.min(Duration::from_millis(50)))?;
            for frame in self.splitter.push(&buf[..n]) {
                let Some(msg) = protocol::parse(self.model, &frame) else {
                    continue;
                };
                if let (Message::Result { func: f, code }, Some(expected)) = (&msg, func) {
                    if *f == expected && *code != 0 {
                        return Err(DeviceError::Refused {
                            func: *f,
                            code: *code,
                        });
                    }
                }
                if let Step::Done(r) = step(&frame, &msg)? {
                    return Ok(r);
                }
            }
        }
    }

    /// Reads a stored preset.
    pub fn export_preset(&mut self, slot: u16) -> Result<PresetDump, DeviceError> {
        let req = protocol::request_preset_dump(self.model, slot);
        let mut bytes = Vec::new();
        self.exchange(
            &req,
            Some(protocol::FUNC_REQUEST_PRESET_DUMP),
            "the preset dump",
            |frame, msg| {
                match msg {
                    Message::Dump(0x77) => bytes = frame.to_vec(),
                    Message::Dump(0x78) if !bytes.is_empty() => bytes.extend_from_slice(frame),
                    Message::Dump(0x79) if !bytes.is_empty() => {
                        bytes.extend_from_slice(frame);
                        return Ok(Step::Done(()));
                    }
                    _ => {}
                }
                Ok(Step::Continue)
            },
        )?;
        Ok(PresetDump::parse(&bytes)?)
    }

    /// Writes a dump where its header points: a slot, stored at once, or the edit buffer.
    /// Succeeds only when the device accepts every frame.
    pub fn send_dump(&mut self, dump: &PresetDump) -> Result<(), DeviceError> {
        let bytes = dump.to_bytes();
        let mut pos = 0;
        while pos < bytes.len() {
            let len = match bytes[pos + 5] {
                0x77 => HEADER_LEN,
                0x79 => FOOTER_LEN,
                _ => CHUNK_LEN,
            };
            self.transport.send(&bytes[pos..pos + len])?;
            pos += len;
        }
        let expected = 2 + dump.chunk_payloads.len();
        let mut accepted = 0;
        self.exchange(&[], None, "the dump write results", |_, msg| {
            if let Message::Result {
                func: func @ 0x77..=0x79,
                code,
            } = *msg
            {
                if code != 0 {
                    return Err(DeviceError::Refused { func, code });
                }
                accepted += 1;
                if func == 0x79 {
                    return if accepted == expected {
                        Ok(Step::Done(()))
                    } else {
                        Err(DeviceError::Unexpected(format!(
                            "{accepted} of {expected} frames confirmed"
                        )))
                    };
                }
            }
            Ok(Step::Continue)
        })
    }

    /// Waits for the echo of a preset switch or store.
    fn sub_action(&mut self, req: Vec<u8>, sub: u8, what: &'static str) -> Result<(), DeviceError> {
        self.exchange(&req, Some(protocol::FUNC_PARAMETER), what, |_, msg| {
            Ok(match msg {
                Message::ParamEcho { sub: s, .. } if *s == sub => Step::Done(()),
                _ => Step::Continue,
            })
        })
    }

    /// Loads a stored preset into the working buffer, dropping unsaved edits.
    pub fn switch_preset(&mut self, slot: u16) -> Result<(), DeviceError> {
        let req = protocol::switch_preset(self.model, slot);
        self.sub_action(req, protocol::SUB_SWITCH_PRESET, "the preset switch")
    }

    /// Stores the working buffer into a slot.
    pub fn store_preset(&mut self, slot: u16) -> Result<(), DeviceError> {
        let req = protocol::store_preset(self.model, slot);
        self.sub_action(req, protocol::SUB_STORE, "the store")
    }

    /// The current scene, 1..8.
    pub fn scene(&mut self) -> Result<u8, DeviceError> {
        let req = protocol::get_scene(self.model);
        self.scene_exchange(&req)
    }

    /// Selects scene 1..8 and returns the scene the device reports.
    pub fn set_scene(&mut self, scene: u8) -> Result<u8, DeviceError> {
        if !(1..=8).contains(&scene) {
            return Err(DeviceError::Unexpected(format!(
                "scene {scene} is outside 1..8"
            )));
        }
        let req = protocol::set_scene(self.model, scene - 1);
        self.scene_exchange(&req)
    }

    fn scene_exchange(&mut self, req: &[u8]) -> Result<u8, DeviceError> {
        self.exchange(req, Some(protocol::FUNC_SCENE), "the scene", |_, msg| {
            Ok(match msg {
                Message::Scene(s) => Step::Done(s + 1),
                _ => Step::Continue,
            })
        })
    }

    /// The name of a stored preset.
    pub fn preset_name(&mut self, slot: u16) -> Result<String, DeviceError> {
        let req = protocol::get_preset_name(self.model, slot);
        self.exchange(
            &req,
            Some(protocol::FUNC_PATCH_NAME),
            "the preset name",
            |_, msg| {
                Ok(match msg {
                    Message::PatchName { slot: s, name } if *s == slot => Step::Done(name.clone()),
                    _ => Step::Continue,
                })
            },
        )
    }

    /// The current preset's slot and name.
    pub fn current_preset(&mut self) -> Result<(u16, String), DeviceError> {
        let req = protocol::get_patch_name(self.model);
        self.exchange(
            &req,
            Some(protocol::FUNC_PATCH_NAME),
            "the preset name",
            |_, msg| {
                Ok(match msg {
                    Message::PatchName { slot, name } => Step::Done((*slot, name.clone())),
                    _ => Step::Continue,
                })
            },
        )
    }

    /// Reads every parameter of a block, all channels.
    pub fn read_block(&mut self, effect_id: u16) -> Result<BlockRead, DeviceError> {
        let mut head: Option<u16> = None;
        let mut values = Vec::new();
        let req = protocol::read_block(self.model, effect_id);
        self.exchange(
            &req,
            Some(protocol::FUNC_BLOCK_READ),
            "the block read",
            |_, msg| {
                match msg {
                    Message::BlockHead {
                        effect_id: id,
                        item_count,
                    } if *id == effect_id => {
                        head = Some(*item_count);
                        values.clear();
                    }
                    Message::BlockValues(v) if head.is_some() => values.extend_from_slice(v),
                    Message::BlockEnd if head.is_some() => return Ok(Step::Done(())),
                    _ => {}
                }
                Ok(Step::Continue)
            },
        )?;
        Ok(BlockRead {
            effect_id,
            item_count: head.unwrap_or(0),
            values,
        })
    }

    /// Sets a parameter on the block's current channel and returns the unit's echo.
    fn set_param(
        &mut self,
        req: Vec<u8>,
        effect_id: u16,
        param_id: u16,
    ) -> Result<ParamEcho, DeviceError> {
        self.exchange(
            &req,
            Some(protocol::FUNC_PARAMETER),
            "the parameter echo",
            |_, msg| {
                Ok(match msg {
                    Message::ParamEcho {
                        effect_id: e,
                        param_id: p,
                        value,
                        text,
                        ..
                    } if *e == effect_id && *p == param_id => Step::Done(ParamEcho {
                        value: *value,
                        text: text.clone(),
                    }),
                    _ => Step::Continue,
                })
            },
        )
    }

    /// Sets a type or list parameter to an ordinal.
    pub fn set_param_ordinal(
        &mut self,
        effect_id: u16,
        param_id: u16,
        ordinal: u16,
    ) -> Result<ParamEcho, DeviceError> {
        let req = protocol::set_param_ordinal(self.model, effect_id, param_id, ordinal);
        self.set_param(req, effect_id, param_id)
    }

    /// Sets a continuous parameter to a raw value (0..=65534).
    pub fn set_param_raw(
        &mut self,
        effect_id: u16,
        param_id: u16,
        raw: u16,
    ) -> Result<ParamEcho, DeviceError> {
        let req = protocol::set_param_raw(self.model, effect_id, param_id, raw);
        self.set_param(req, effect_id, param_id)
    }

    fn channel_exchange(&mut self, req: &[u8], effect_id: u16) -> Result<u8, DeviceError> {
        self.exchange(
            req,
            Some(protocol::FUNC_CHANNEL),
            "the channel",
            |_, msg| {
                Ok(match msg {
                    Message::Channel {
                        effect_id: e,
                        channel,
                    } if *e == effect_id => Step::Done(*channel),
                    _ => Step::Continue,
                })
            },
        )
    }

    fn bypass_exchange(&mut self, req: &[u8], effect_id: u16) -> Result<bool, DeviceError> {
        self.exchange(
            req,
            Some(protocol::FUNC_BYPASS),
            "the bypass state",
            |_, msg| {
                Ok(match msg {
                    Message::Bypass {
                        effect_id: e,
                        bypassed,
                    } if *e == effect_id => Step::Done(*bypassed),
                    _ => Step::Continue,
                })
            },
        )
    }

    /// The channel (0 = A) the current scene uses for a block.
    pub fn channel(&mut self, effect_id: u16) -> Result<u8, DeviceError> {
        let req = protocol::get_channel(self.model, effect_id);
        self.channel_exchange(&req, effect_id)
    }

    /// Makes the current scene use channel 0..3 of a block; fails if the device reports another.
    pub fn set_channel(&mut self, effect_id: u16, channel: u8) -> Result<(), DeviceError> {
        let req = protocol::set_channel(self.model, effect_id, channel);
        match self.channel_exchange(&req, effect_id)? {
            c if c == channel => Ok(()),
            c => Err(DeviceError::Unexpected(format!(
                "asked for channel {channel}, the device reports {c}"
            ))),
        }
    }

    /// Whether a block is bypassed in the current scene.
    pub fn bypassed(&mut self, effect_id: u16) -> Result<bool, DeviceError> {
        let req = protocol::get_bypass(self.model, effect_id);
        self.bypass_exchange(&req, effect_id)
    }

    /// Bypasses or engages a block in the current scene; fails if the device reports the other state.
    pub fn set_bypass(&mut self, effect_id: u16, bypassed: bool) -> Result<(), DeviceError> {
        let req = protocol::set_bypass(self.model, effect_id, bypassed);
        match self.bypass_exchange(&req, effect_id)? {
            b if b == bypassed => Ok(()),
            b => Err(DeviceError::Unexpected(format!(
                "asked for bypassed={bypassed}, the device reports {b}"
            ))),
        }
    }

    /// Sends frames as they are, without checking them, and returns every frame
    /// received within `listen`. For diagnostics.
    pub fn send_raw(
        &mut self,
        bytes: &[u8],
        listen: Duration,
    ) -> Result<Vec<Vec<u8>>, DeviceError> {
        let mut frames = FrameSplitter::new().push(bytes);
        if frames.is_empty() {
            frames.push(bytes.to_vec());
        }
        for f in &frames {
            self.transport.send(f)?;
        }
        let mut got = Vec::new();
        let deadline = Instant::now() + listen;
        let mut buf = [0u8; 4096];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(got);
            }
            let n = self
                .transport
                .recv(&mut buf, left.min(Duration::from_millis(50)))?;
            got.extend(self.splitter.push(&buf[..n]));
        }
    }
}
