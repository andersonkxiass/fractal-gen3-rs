//! The `device` command: talks to a unit over its USB serial port.

use std::time::Duration;

use fractal_gen3::body::MODEL_FM3;
use fractal_gen3::device::Device;
use fractal_gen3::protocol::effect_id;
use fractal_gen3::serial::SerialTransport;
use fractal_gen3::{DecodedPreset, PresetDump};
use serde_json::{Value, json};

pub const USAGE: &str = "\
device commands (PORT is a serial device path, or `auto`):
  fg3 device PORT info                      current preset and scene
  fg3 device PORT names FIRST LAST          names of stored presets
  fg3 device PORT export SLOT OUT.syx       save a stored preset to a file
  fg3 device PORT send FILE.syx             write a file where its header points
  fg3 device PORT switch SLOT               load a stored preset
  fg3 device PORT scene [1..8]              read or select the scene
  fg3 device PORT read BLOCK [N]            all parameters of block instance N (default 1)
  fg3 device PORT set BLOCK PARAM VALUE     set a parameter by name, in display units (a type name for types)
  fg3 device PORT set-type BLOCK PID ORD    set a list parameter on the current channel
  fg3 device PORT set-raw BLOCK PID RAW     set a continuous parameter (0..65534)
  fg3 device PORT channel BLOCK [A..D]      read or set the channel the current scene uses
  fg3 device PORT bypass BLOCK [on|off]     read or set bypass in the current scene
  fg3 device PORT store SLOT                store the working buffer
  fg3 device PORT sweep [BLOCK...]          set each continuous parameter to 9 points and record
                                            the unit's display text, restoring it after
                                            (input of tools/fm3-scales.py; does not store)
  fg3 device PORT raw FILE.syx              send bytes unchecked, list every reply (diagnostics)";

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// A serial port. With `FG3_TRACE` set, traffic is printed to stderr.
fn open(port: &str) -> Res<Device<SerialTransport>> {
    let path = match port {
        "auto" => fractal_gen3::serial::unit_ports()?
            .into_iter()
            .next()
            .ok_or("no USB serial device found")?,
        p => p.to_string(),
    };
    let t = SerialTransport::open(&path)?.with_trace(std::env::var_os("FG3_TRACE").is_some());
    Ok(Device::new(t, MODEL_FM3))
}

/// A block family name, optionally with an instance: "Delay" or "Delay2".
fn block_id(spec: &str) -> Res<u16> {
    let (family, instance) = match spec.trim_end_matches(|c: char| c.is_ascii_digit()) {
        f if f.len() < spec.len() => (f, spec[f.len()..].parse()?),
        f => (f, 1),
    };
    effect_id(family, instance).ok_or_else(|| format!("unknown block {spec:?}").into())
}

fn slot(s: &str) -> Res<u16> {
    let n: u16 = s.parse()?;
    if n > 511 {
        return Err(format!("slot {n} is outside 0..511").into());
    }
    Ok(n)
}

pub fn run(port: &str, args: &[String]) -> Res<Value> {
    let mut d = open(port)?;
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    Ok(match a.as_slice() {
        ["sweep", blocks @ ..] => sweep(&mut d, blocks)?,
        ["info"] => {
            let (slot, name) = d.current_preset()?;
            json!({ "slot": slot, "name": name, "scene": d.scene()? })
        }
        ["names", first, last] => {
            let (a, b) = (slot(first)?, slot(last)?);
            let mut out = serde_json::Map::new();
            for n in a..=b {
                out.insert(n.to_string(), json!(d.preset_name(n)?));
            }
            Value::Object(out)
        }
        ["export", s, out] => {
            let dump = d.export_preset(slot(s)?)?;
            let bytes = dump.to_bytes();
            std::fs::write(out, &bytes)?;
            let p = DecodedPreset::from_dump(&dump)?;
            json!({ "wrote": out, "bytes": bytes.len(), "name": p.preset_name, "crc_valid": p.crc_valid })
        }
        ["send", file] => {
            let dump = PresetDump::parse(&std::fs::read(file)?)?;
            let target = format!("{:?}", dump.target());
            d.send_dump(&dump)?;
            json!({ "sent": file, "target": target })
        }
        ["switch", s] => {
            d.switch_preset(slot(s)?)?;
            json!({ "switched": s.parse::<u16>()? })
        }
        ["scene"] => json!({ "scene": d.scene()? }),
        ["scene", n] => json!({ "scene": d.set_scene(n.parse()?)? }),
        ["read", block] | ["read", block, _] => {
            let id = block_id(block)?;
            let r = d.read_block(id)?;
            json!({ "effect_id": id, "item_count": r.item_count, "values": r.values })
        }
        ["set", block, param, value] => {
            let p = fractal_gen3::params::find_param(block, param)?;
            let id = block_id(block)?;
            let family = block.trim_end_matches(|c: char| c.is_ascii_digit());
            if p.is_discrete() {
                let ord = match value.parse::<u16>() {
                    Ok(o) => o,
                    Err(_) if p.is_type() => fractal_gen3::body::find_type(family, value)?,
                    Err(_) => return Err(format!("{} takes an ordinal", p.symbol).into()),
                };
                json!({ "param": p.symbol, "ordinal": ord, "echo": d.set_param_ordinal(id, p.id, ord)? })
            } else {
                let raw = p.to_raw(value.parse()?)?;
                json!({ "param": p.symbol, "raw": raw, "echo": d.set_param_raw(id, p.id, raw)? })
            }
        }
        ["set-type", block, pid, ord] => {
            let echo = d.set_param_ordinal(block_id(block)?, pid.parse()?, ord.parse()?)?;
            json!({ "echo": echo })
        }
        ["set-raw", block, pid, raw] => {
            let echo = d.set_param_raw(block_id(block)?, pid.parse()?, raw.parse()?)?;
            json!({ "echo": echo })
        }
        ["channel", block] => {
            let c = d.channel(block_id(block)?)?;
            json!({ "channel": "ABCD".chars().nth(c as usize).map(String::from).unwrap_or(c.to_string()) })
        }
        ["bypass", block] => json!({ "bypassed": d.bypassed(block_id(block)?)? }),
        ["channel", block, ch] => {
            let c = "ABCD"
                .find(ch.to_ascii_uppercase().as_str())
                .ok_or("channel must be A..D")?;
            d.set_channel(block_id(block)?, c as u8)?;
            json!({ "channel": ch })
        }
        ["bypass", block, state @ ("on" | "off")] => {
            d.set_bypass(block_id(block)?, *state == "on")?;
            json!({ "bypass": state })
        }
        ["raw", file] => {
            let replies = d.send_raw(&std::fs::read(file)?, Duration::from_millis(1500))?;
            let hex: Vec<String> = replies
                .iter()
                .map(|f| {
                    f.iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect();
            json!({ "sent": file, "replies": hex })
        }
        ["store", s] => {
            d.store_preset(slot(s)?)?;
            json!({ "stored": s.parse::<u16>()? })
        }
        _ => return Err(USAGE.into()),
    })
}

/// Raw values a sweep sets: both ends and points between.
const SWEEP_POINTS: [u16; 9] = [0, 1638, 6553, 16384, 26214, 32767, 45874, 58981, 65534];

/// Sets each continuous parameter of the blocks (all when none is named) to
/// [`SWEEP_POINTS`] on the current channel and records what the unit shows,
/// then puts the parameter back.
fn sweep(d: &mut Device<SerialTransport>, blocks: &[&str]) -> Res<Value> {
    let all: Vec<&str> = fractal_gen3::params::blocks().collect();
    let blocks = if blocks.is_empty() { &all[..] } else { blocks };
    let mut out = Vec::new();
    for &block in blocks {
        let eid = block_id(block)?;
        let r = d.read_block(eid)?;
        let n = r.values.len();
        let (stride, ch) = if n > 0 && n % 4 == 0 {
            (n / 4, d.channel(eid)? as usize)
        } else {
            (n, 0)
        };
        let mut seen = std::collections::HashSet::new();
        for p in fractal_gen3::params::block_params(block) {
            if p.is_discrete() || p.id as usize >= stride || !seen.insert(p.id) {
                continue;
            }
            let mut points = Vec::new();
            for raw in SWEEP_POINTS {
                points.push(json!([raw, d.set_param_raw(eid, p.id, raw)?.text]));
            }
            d.set_param_raw(eid, p.id, r.values[ch * stride + p.id as usize])?;
            out.push(json!({ "block": block, "id": p.id, "symbol": p.symbol, "catalog_unit": p.unit, "points": points }));
        }
    }
    Ok(Value::Array(out))
}
