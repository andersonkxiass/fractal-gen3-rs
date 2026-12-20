//! The tools: their schemas and what they do.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fractal_gen3::body::MODEL_FM3;
use fractal_gen3::device::Device;
use fractal_gen3::params::{Param, block_params, find_param};
use fractal_gen3::protocol::effect_id;
use fractal_gen3::serial::SerialTransport;
use fractal_gen3::{DecodedPreset, ParamValue, Preset, PresetDump, Target};
use serde_json::{Value, json};

type Res = Result<Value, String>;

// ── schemas ────────────────────────────────────────────────────────────

fn tool(
    name: &str,
    description: &str,
    properties: Value,
    required: &[&str],
    annotations: Value,
) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
        "annotations": annotations,
    })
}

fn read_only() -> Value {
    json!({ "readOnlyHint": true })
}

fn changes_unit() -> Value {
    json!({ "readOnlyHint": false, "destructiveHint": false })
}

fn overwrites() -> Value {
    json!({ "readOnlyHint": false, "destructiveHint": true })
}

pub fn list() -> Value {
    let slot = json!({ "type": "integer", "minimum": 0, "maximum": 511, "description": "Preset slot, 0-based as on the screen" });
    let block = json!({ "type": "string", "description": "Block family with an optional instance: Amp, Cab, Delay, Delay2, Drive, Reverb, Chorus, Comp, ..." });
    let channel = json!({ "type": "string", "enum": ["A", "B", "C", "D"] });
    let scene = json!({ "type": "integer", "minimum": 1, "maximum": 8 });
    let path = json!({ "type": "string", "description": "Path of a .syx file" });
    json!([
        tool(
            "fm3_status",
            "The unit's current preset (slot, name) and scene.",
            json!({}),
            &[],
            read_only()
        ),
        tool(
            "fm3_list_presets",
            "Names of stored presets in a range of slots (at most 128). Empty slots read <EMPTY>.",
            json!({ "first": slot, "last": slot }),
            &["first", "last"],
            read_only(),
        ),
        tool(
            "fm3_get_preset",
            "Decodes a preset: blocks, per-channel types, per-scene channels and bypass, scene names, modifiers. \
             Reads a stored slot from the unit, or a .syx file.",
            json!({ "slot": slot, "file": path }),
            &[],
            read_only(),
        ),
        tool(
            "fm3_export_preset",
            "Saves a stored preset to a .syx file (default: the backup folder). Returns the path.",
            json!({ "slot": slot, "path": path }),
            &["slot"],
            read_only(),
        ),
        tool(
            "fm3_write_preset",
            "Writes a .syx file to the unit: to `slot` if given, else where the file's header points (a slot or the edit buffer). \
             A slot is overwritten and stored at once; its previous content is backed up first. \
             The unit confirms every frame, and the slot is read back and compared. Only when the user asked to write or save.",
            json!({ "file": path, "slot": slot }),
            &["file"],
            overwrites(),
        ),
        tool(
            "fm3_switch_preset",
            "Loads a stored preset. Unsaved edits to the current preset are lost.",
            json!({ "slot": slot }),
            &["slot"],
            changes_unit(),
        ),
        tool(
            "fm3_set_scene",
            "Selects scene 1..8 of the current preset.",
            json!({ "scene": scene }),
            &["scene"],
            changes_unit()
        ),
        tool(
            "fm3_store_preset",
            "Stores the current preset, with its unsaved edits, into a slot. The slot's previous content is backed up first. \
             Only when the user asked to save.",
            json!({ "slot": slot }),
            &["slot"],
            overwrites(),
        ),
        tool(
            "fm3_block",
            "Reads a block's channel and bypass state in the current scene, and sets them when given. \
             Changes are unsaved until fm3_store_preset.",
            json!({ "block": block, "channel": channel, "bypassed": { "type": "boolean" } }),
            &["block"],
            changes_unit(),
        ),
        tool(
            "fm3_set_param",
            "Sets a parameter of a block on its current channel. `param` is a name (caption or symbol, see preset_params) or a \
             live id. Give `value` in display units (knob 0..10, dB, ms, Hz, %...; an option name, type name or ordinal for lists; preset_params lists the options), or `raw` \
             (0..65534) for a parameter without a known range. Unsaved until fm3_store_preset.",
            json!({
                "block": block,
                "param": { "type": ["string", "integer"], "description": "e.g. \"bass\", \"time\", \"DISTORT_MASTER\", 8" },
                "value": { "type": ["number", "string"] },
                "raw": { "type": "integer", "minimum": 0, "maximum": 65534 },
            }),
            &["block", "param"],
            changes_unit(),
        ),
        tool(
            "fm3_read_block",
            "Reads a block's live parameter values by name, with display values where the range is known. \
             Default: the channel the current scene uses; `channel` picks one, `all` all four. \
             `query` keeps only parameters whose name or symbol contains it.",
            json!({
                "block": block,
                "channel": { "type": "string", "enum": ["A", "B", "C", "D", "all"] },
                "query": { "type": "string" },
            }),
            &["block"],
            read_only(),
        ),
        tool(
            "preset_read_block",
            "Reads a block's stored values by name from a .syx file or a stored slot, without loading it. \
             Default channel: the one scene 1 uses; `channel` picks one, `all` all four.",
            json!({
                "block": block, "file": path, "slot": slot,
                "channel": { "type": "string", "enum": ["A", "B", "C", "D", "all"] },
                "query": { "type": "string" },
            }),
            &["block"],
            read_only(),
        ),
        tool(
            "preset_types",
            "Lists the type names of a block family with their ids, optionally filtered by a search text.",
            json!({ "block": block, "query": { "type": "string" } }),
            &["block"],
            read_only(),
        ),
        tool(
            "preset_params",
            "Lists a block's live parameters: id, name, symbol, unit and display range. Optional search text. \
             Units and ranges come from FM3-Edit's catalog; Amp and Delay type and Delay time are confirmed on the unit.",
            json!({ "block": block, "query": { "type": "string" } }),
            &["block"],
            read_only(),
        ),
        tool(
            "preset_edit",
            "Edits a .syx file offline and writes the result to `output`. Never touches the unit. \
             Edits apply in this order: name, slot, scene_order, scene_names, remove_blocks, move_cells, add_blocks, copy_channels, \
             types, values, params, delay_ms, scene_channels, scene_bypass. \
             Grid: `remove_blocks` turns each block's cell into a shunt; `move_cells` moves a block or shunt to an empty cell or a shunt; \
             `add_blocks` copies a block (all 4 channels) from a donor .syx into an empty or shunt cell, as channel A engaged in every scene: \
             set its scene_channels/scene_bypass after. Every placed block costs CPU even when bypassed: remove blocks bypassed in all scenes first. \
             `copy_channels` copies a whole channel (type and hidden per-type settings). Instances: \"Drive2\" or \"Drive 2\". \
             `scene_order` [s1..s8] rearranges scenes: new scene n is old scene s_n, with its name, channels, bypass, level and controllers. \
             `values` sets parameters by name, as fm3_set_param does live.",
            json!({
                "input": path,
                "output": path,
                "name": { "type": "string", "maxLength": 31 },
                "slot": { "description": "Destination slot when the file is sent, or \"edit_buffer\"", "oneOf": [slot, { "const": "edit_buffer" }] },
                "scene_order": { "type": "array", "items": { "type": "integer", "minimum": 1, "maximum": 8 }, "minItems": 8, "maxItems": 8 },
                "scene_names": { "type": "object", "description": "Scene number (1..8) to name", "additionalProperties": { "type": "string" } },
                "remove_blocks": { "type": "array", "items": { "type": "string" }, "description": "Blocks to remove, e.g. [\"Chorus\", \"PEQ 2\"]" },
                "move_cells": { "type": "array", "items": { "type": "object", "properties": {
                    "from": { "type": "array", "items": { "type": "integer" }, "minItems": 2, "maxItems": 2, "description": "[row, col]" },
                    "to": { "type": "array", "items": { "type": "integer" }, "minItems": 2, "maxItems": 2, "description": "[row, col]" } },
                    "required": ["from", "to"] } },
                "add_blocks": { "type": "array", "items": { "type": "object", "properties": {
                    "block": { "type": "string", "description": "Block to create, e.g. \"Drive 2\"" },
                    "row": { "type": "integer", "minimum": 0, "maximum": 3 },
                    "col": { "type": "integer", "minimum": 0, "maximum": 11 },
                    "route_flag": { "type": "integer", "minimum": 0, "maximum": 15, "description": "Bit r = takes row r of the previous column (main row 1 = 2). Required for an empty cell; a shunt keeps its own" },
                    "donor": path,
                    "donor_block": { "type": "string", "description": "Block of the donor to copy (default: `block`), e.g. \"Drive\"" } },
                    "required": ["block", "row", "col", "donor"] } },
                "copy_channels": { "type": "array", "items": { "type": "object", "properties": {
                    "block": block, "from": channel, "to": channel }, "required": ["block", "from", "to"] } },
                "types": { "type": "array", "items": { "type": "object", "properties": {
                    "block": block, "channel": channel,
                    "type": { "description": "Type id, or a name (exact, or a unique part of it)", "type": ["string", "integer"] } },
                    "required": ["block", "channel", "type"] } },
                "values": { "type": "array", "items": { "type": "object", "properties": {
                    "block": block, "channel": channel,
                    "param": { "type": ["string", "integer"], "description": "Name, symbol or live id (see preset_params)" },
                    "value": { "type": ["number", "string"], "description": "Display units, an ordinal or option name for lists, or a type name" },
                    "raw": { "type": "integer", "minimum": 0, "maximum": 65535 } },
                    "required": ["block", "channel", "param"] } },
                "params": { "type": "array", "items": { "type": "object", "properties": {
                    "block": block, "channel": channel,
                    "column": { "type": "integer", "minimum": 0, "description": "Stored parameter column (live id - 6); prefer `values`" },
                    "raw": { "type": "integer", "minimum": 0, "maximum": 65535 } },
                    "required": ["block", "channel", "column", "raw"] } },
                "delay_ms": { "type": "array", "items": { "type": "object", "properties": {
                    "channel": channel, "ms": { "type": "number", "minimum": 0 } }, "required": ["channel", "ms"] } },
                "scene_channels": { "type": "array", "items": { "type": "object", "properties": {
                    "block": block, "scene": scene, "channel": channel }, "required": ["block", "scene", "channel"] } },
                "scene_bypass": { "type": "array", "items": { "type": "object", "properties": {
                    "block": block, "scene": scene, "bypassed": { "type": "boolean" } }, "required": ["block", "scene", "bypassed"] } },
            }),
            &["input", "output"],
            json!({ "readOnlyHint": false, "destructiveHint": false }),
        ),
        tool(
            "preset_transplant_amp",
            "Builds a new preset from `base` with the Amp and Cab blocks (all channels, and their modifiers) of `donor`. \
             Both blocks are engaged in every scene. `scenes` sets the amp channel per scene, e.g. ABBCAACA. Writes `output`.",
            json!({
                "base": path, "donor": path, "output": path,
                "scenes": { "type": "string", "pattern": "^[A-Da-d]{8}$" },
            }),
            &["base", "donor", "output"],
            json!({ "readOnlyHint": false, "destructiveHint": false }),
        ),
    ])
}

// ── helpers ────────────────────────────────────────────────────────────

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("`{key}` is required"))
}

fn opt_u64(args: &Value, key: &str) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be a non-negative integer")),
    }
}

fn u64_arg(args: &Value, key: &str) -> Result<u64, String> {
    opt_u64(args, key)?.ok_or_else(|| format!("`{key}` is required"))
}

fn slot_arg(args: &Value, key: &str) -> Result<Option<u16>, String> {
    match opt_u64(args, key)? {
        Some(s) if s <= 511 => Ok(Some(s as u16)),
        Some(s) => Err(format!("slot {s} is outside 0..511")),
        None => Ok(None),
    }
}

fn channel_arg(v: &Value, key: &str) -> Result<char, String> {
    let s = v
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("`{key}` must be A..D"))?;
    match s.trim().to_ascii_uppercase().as_str() {
        c @ ("A" | "B" | "C" | "D") => Ok(c.chars().next().unwrap()),
        _ => Err(format!("`{key}` must be A..D, got {s:?}")),
    }
}

fn scene_arg(v: &Value) -> Result<usize, String> {
    match v.get("scene").and_then(Value::as_u64) {
        Some(s @ 1..=8) => Ok(s as usize),
        _ => Err("`scene` must be 1..8".into()),
    }
}

/// "Delay" or "Delay2".
fn block_id(spec: &str) -> Result<u16, String> {
    let family = spec.trim_end_matches(|c: char| c.is_ascii_digit());
    let instance = if family.len() < spec.len() {
        spec[family.len()..].parse().unwrap_or(0)
    } else {
        1
    };
    effect_id(family, instance).ok_or_else(|| format!("unknown block {spec:?}"))
}

fn read_file(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(expand(path)).map_err(|e| format!("cannot read {path}: {e}"))
}

fn expand(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => Path::new(&home).join(rest),
        _ => PathBuf::from(path),
    }
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn backup_dir() -> PathBuf {
    std::env::var_os("FG3_BACKUP_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| expand("~/fm3-backups"))
}

/// UTC time as YYYYMMDD-HHMMSS.
fn timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn safe_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
}

fn summary(bytes: &[u8]) -> Value {
    match DecodedPreset::from_syx(bytes) {
        Ok(p) => json!({ "name": p.preset_name, "crc_valid": p.crc_valid, "bytes": bytes.len() }),
        Err(e) => json!({ "error": e.to_string() }),
    }
}

// ── device ─────────────────────────────────────────────────────────────

fn open() -> Result<(Device<SerialTransport>, String), String> {
    let port = match std::env::var("FG3_PORT") {
        Ok(p) if !p.is_empty() => p,
        _ => fractal_gen3::serial::unit_ports()
            .map_err(|e| e.to_string())?
            .into_iter()
            .next()
            .ok_or("no unit found on USB; check the cable (it must carry data)")?,
    };
    let transport = SerialTransport::open(&port).map_err(|e| {
        format!("cannot open {port}: {e} (another program, such as FM3-Edit, may be using it)")
    })?;
    let mut device = Device::new(transport, MODEL_FM3);
    device.timeout = Duration::from_secs(3);
    Ok((device, port))
}

fn dev<T>(r: Result<T, fractal_gen3::device::DeviceError>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}

/// Exports a slot into the backup folder and returns the file's path.
fn backup(device: &mut Device<SerialTransport>, slot: u16) -> Result<PathBuf, String> {
    let bytes = dev(device.export_preset(slot))?.to_bytes();
    let name = DecodedPreset::from_syx(&bytes)
        .map(|p| p.preset_name)
        .unwrap_or_default();
    let path = backup_dir().join(format!(
        "{slot:03}-{}-{}.syx",
        timestamp(),
        safe_name(&name)
    ));
    write_file(&path, &bytes)?;
    Ok(path)
}

fn status() -> Res {
    let (mut d, port) = open()?;
    let (slot, name) = dev(d.current_preset())?;
    let scene = dev(d.scene())?;
    Ok(json!({ "slot": slot, "name": name, "scene": scene, "port": port }))
}

fn list_presets(args: &Value) -> Res {
    let (first, last) = (
        slot_arg(args, "first")?.unwrap_or(0),
        slot_arg(args, "last")?.unwrap_or(0),
    );
    if last < first || last - first >= 128 {
        return Err("give 1..128 slots, first <= last".into());
    }
    let (mut d, _) = open()?;
    let mut out = serde_json::Map::new();
    for slot in first..=last {
        out.insert(slot.to_string(), json!(dev(d.preset_name(slot))?));
    }
    Ok(Value::Object(out))
}

fn get_preset(args: &Value) -> Res {
    let bytes = match (
        slot_arg(args, "slot")?,
        args.get("file").and_then(Value::as_str),
    ) {
        (Some(slot), None) => open()?
            .0
            .export_preset(slot)
            .map_err(|e| e.to_string())?
            .to_bytes(),
        (None, Some(file)) => read_file(file)?,
        _ => return Err("give either `slot` or `file`".into()),
    };
    let preset = DecodedPreset::from_syx(&bytes).map_err(|e| e.to_string())?;
    serde_json::to_value(&preset).map_err(|e| e.to_string())
}

fn export_preset(args: &Value) -> Res {
    let slot = slot_arg(args, "slot")?.ok_or("`slot` is required")?;
    let (mut d, _) = open()?;
    let bytes = dev(d.export_preset(slot))?.to_bytes();
    let path = match args.get("path").and_then(Value::as_str) {
        Some(p) => expand(p),
        None => {
            let name = DecodedPreset::from_syx(&bytes)
                .map(|p| p.preset_name)
                .unwrap_or_default();
            backup_dir().join(format!(
                "{slot:03}-{}-{}.syx",
                timestamp(),
                safe_name(&name)
            ))
        }
    };
    write_file(&path, &bytes)?;
    Ok(json!({ "slot": slot, "path": path, "preset": summary(&bytes) }))
}

fn write_preset(args: &Value) -> Res {
    let file = str_arg(args, "file")?;
    let mut dump = PresetDump::parse(&read_file(file)?).map_err(|e| e.to_string())?;
    if let Some(slot) = slot_arg(args, "slot")? {
        dump.set_target(Target::Slot(slot));
    }
    let bytes = dump.to_bytes();
    let (mut d, _) = open()?;
    match dump.target() {
        Target::EditBuffer => {
            dev(d.send_dump(&dump))?;
            Ok(json!({ "written_to": "edit buffer", "preset": summary(&bytes), "stored": false }))
        }
        Target::Slot(slot) => {
            let previous = backup(&mut d, slot)?;
            dev(d.send_dump(&dump))?;
            let stored = dev(d.export_preset(slot))?.to_bytes();
            Ok(json!({
                "written_to": slot,
                "preset": summary(&bytes),
                "verified": stored == bytes,
                "previous_content_backup": previous,
            }))
        }
    }
}

fn switch_preset(args: &Value) -> Res {
    let slot = slot_arg(args, "slot")?.ok_or("`slot` is required")?;
    let (mut d, _) = open()?;
    dev(d.switch_preset(slot))?;
    let (slot, name) = dev(d.current_preset())?;
    Ok(json!({ "slot": slot, "name": name, "scene": dev(d.scene())? }))
}

fn set_scene(args: &Value) -> Res {
    let scene = scene_arg(args)? as u8;
    let (mut d, _) = open()?;
    Ok(json!({ "scene": dev(d.set_scene(scene))? }))
}

fn store_preset(args: &Value) -> Res {
    let slot = slot_arg(args, "slot")?.ok_or("`slot` is required")?;
    let (mut d, _) = open()?;
    let previous = backup(&mut d, slot)?;
    dev(d.store_preset(slot))?;
    Ok(
        json!({ "stored": slot, "name": dev(d.preset_name(slot))?, "previous_content_backup": previous }),
    )
}

fn block(args: &Value) -> Res {
    let spec = str_arg(args, "block")?;
    let eid = block_id(spec)?;
    let (mut d, _) = open()?;
    if args.get("channel").is_some_and(|v| !v.is_null()) {
        let ch = channel_arg(args, "channel")?;
        dev(d.set_channel(eid, ch as u8 - b'A'))?;
    }
    if let Some(b) = args.get("bypassed").and_then(Value::as_bool) {
        dev(d.set_bypass(eid, b))?;
    }
    let ch = dev(d.channel(eid))?;
    Ok(json!({
        "block": spec,
        "scene": dev(d.scene())?,
        "channel": ((b'A' + ch) as char).to_string(),
        "bypassed": dev(d.bypassed(eid))?,
    }))
}

/// The type parameter of a block takes type names from the type table.
fn is_type_param(p: &Param) -> bool {
    p.is_type()
}

fn param_json(p: &Param) -> Value {
    let mut v = json!({ "id": p.id, "name": p.name, "symbol": p.symbol, "unit": p.unit });
    if !p.options.is_empty() {
        v["options"] = json!(p.options);
    }
    if let Some((lo, hi)) = p.range() {
        v["min"] = json!(lo);
        v["max"] = json!(hi);
        if p.log {
            v["scale"] = json!("log");
        }
    }
    v
}

fn set_param(args: &Value) -> Res {
    let spec = str_arg(args, "block")?;
    let eid = block_id(spec)?;
    let query = match args.get("param") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => return Err("`param` is required".into()),
    };
    let p = find_param(spec, &query)?;
    let family = spec.trim_end_matches(|c: char| c.is_ascii_digit());
    enum Write {
        Ordinal(u16, Option<String>),
        Raw(u16),
    }
    let write = match (args.get("value"), opt_u64(args, "raw")?) {
        (Some(Value::String(name)), None) if p.is_discrete() => {
            let o = p.find_ordinal(family, name)?;
            Write::Ordinal(o, p.ordinal_name(family, o).map(String::from))
        }
        (Some(Value::Number(n)), None) if p.is_discrete() => {
            let o = n
                .as_u64()
                .filter(|&o| o <= u16::MAX as u64)
                .ok_or("a list value must be an ordinal (0, 1, 2...) or an option name")?;
            Write::Ordinal(o as u16, p.ordinal_name(family, o as u16).map(String::from))
        }
        (Some(Value::Number(n)), None) => Write::Raw(p.to_raw(n.as_f64().unwrap_or(f64::NAN))?),
        (None, Some(r)) if r <= 65534 => Write::Raw(r as u16),
        (Some(Value::String(_)), None) => return Err(format!("{} takes a number", p.symbol)),
        _ => return Err("give either `value` or `raw` (0..65534)".into()),
    };
    let (mut d, _) = open()?;
    let mut out = json!({ "block": spec, "param": param_json(p) });
    match write {
        Write::Ordinal(o, name) => {
            out["echo"] = json!(dev(d.set_param_ordinal(eid, p.id, o))?);
            out["ordinal"] = json!(o);
            if let Some(name) = name {
                out[if p.is_type() { "type_name" } else { "option" }] = json!(name);
            }
        }
        Write::Raw(r) => {
            out["echo"] = json!(dev(d.set_param_raw(eid, p.id, r))?);
            out["raw"] = json!(r);
            if let Some(v) = p.display(r) {
                out["value"] = json!((v * 1000.0).round() / 1000.0);
            }
        }
    }
    out["channel"] = json!(((b'A' + dev(d.channel(eid))?) as char).to_string());
    Ok(out)
}

/// Names a block's values: `values` is channel-major, `stride` values per channel.
fn named_values(
    spec: &str,
    values: &[u16],
    count: usize,
    stride: usize,
    wanted: &[usize],
    query: &str,
) -> Value {
    let family = spec.trim_end_matches(|c: char| c.is_ascii_digit());
    let params = block_params(spec);
    let mut channels = serde_json::Map::new();
    for &ch in wanted {
        let mut named = Vec::new();
        for (id, &raw) in values[ch * stride..(ch + 1) * stride].iter().enumerate() {
            let p = params.iter().find(|p| p.id as usize == id);
            let name = p.map_or_else(|| format!("#{id}"), |p| p.name.to_string());
            let symbol = p.map_or("", |p| p.symbol);
            if !query.is_empty()
                && !name.to_lowercase().contains(query)
                && !symbol.to_lowercase().contains(query)
            {
                continue;
            }
            let mut v = json!({ "id": id, "name": name, "raw": raw });
            if let Some(p) = p {
                v["symbol"] = json!(p.symbol);
                if let Some(x) = p.display(raw) {
                    v["value"] = json!((x * 1000.0).round() / 1000.0);
                    v["unit"] = json!(p.unit);
                } else if is_type_param(p) {
                    v["type_name"] = json!(fractal_gen3::body::type_name(family, raw));
                } else if let Some(o) = p.ordinal_name(family, raw) {
                    v["option"] = json!(o);
                }
            }
            named.push(v);
        }
        let key = if count == 4 {
            ((b'A' + ch as u8) as char).to_string()
        } else {
            "all".into()
        };
        channels.insert(key, Value::Array(named));
    }
    Value::Object(channels)
}

/// Channels to show: `channel` (A..D or all), else `current`.
fn wanted_channels(
    args: &Value,
    count: usize,
    current: impl FnOnce() -> Result<usize, String>,
) -> Result<Vec<usize>, String> {
    Ok(match args.get("channel").and_then(Value::as_str) {
        Some("all") => (0..count).collect(),
        Some(c) if count == 4 => {
            vec![channel_arg(&json!({ "c": c }), "c")? as usize - 'A' as usize]
        }
        _ if count == 4 => vec![current()?],
        _ => vec![0],
    })
}

fn query_arg(args: &Value) -> String {
    args.get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase()
}

fn read_block(args: &Value) -> Res {
    let spec = str_arg(args, "block")?;
    let eid = block_id(spec)?;
    let (mut d, _) = open()?;
    let r = dev(d.read_block(eid))?;
    let n = r.values.len();
    let (count, stride) = if n > 0 && n % 4 == 0 {
        (4, n / 4)
    } else {
        (1, n)
    };
    let wanted = wanted_channels(args, count, || Ok(dev(d.channel(eid))? as usize))?;
    let channels = named_values(spec, &r.values, count, stride, &wanted, &query_arg(args));
    Ok(json!({ "block": spec, "item_count": r.item_count, "channels": channels }))
}

fn preset_read_block(args: &Value) -> Res {
    let spec = str_arg(args, "block")?;
    let bytes = match (
        slot_arg(args, "slot")?,
        args.get("file").and_then(Value::as_str),
    ) {
        (Some(slot), None) => open()?
            .0
            .export_preset(slot)
            .map_err(|e| e.to_string())?
            .to_bytes(),
        (None, Some(file)) => read_file(file)?,
        _ => return Err("give either `slot` or `file`".into()),
    };
    let p = Preset::from_syx(&bytes).map_err(|e| e.to_string())?;
    let block = p.block_instance(spec).map_err(|e| e.to_string())?;
    let (cols, rows) = (block.cols as usize, block.rows as usize);
    let mut values = Vec::with_capacity(cols * rows);
    for ch in 0..rows {
        for id in 0..cols as u16 {
            values.push(
                p.live_param(spec, (b'A' + ch as u8) as char, id)
                    .map_err(|e| e.to_string())?,
            );
        }
    }
    let count = if rows == 4 { 4 } else { 1 };
    let stride = if rows == 4 { cols } else { cols * rows };
    let scene1 = block.scene_channels.map_or(0, |s| s[0] as usize);
    let wanted = wanted_channels(args, count, || Ok(scene1))?;
    let channels = named_values(spec, &values, count, stride, &wanted, &query_arg(args));
    Ok(json!({ "block": spec, "channels": channels }))
}

// ── offline ────────────────────────────────────────────────────────────

fn preset_params(args: &Value) -> Res {
    let block = str_arg(args, "block")?;
    let params = block_params(block);
    if params.is_empty() {
        let known: Vec<_> = fractal_gen3::params::blocks().collect();
        return Err(format!(
            "no parameter table for {block:?}; known: {}",
            known.join(", ")
        ));
    }
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase();
    let list: Vec<Value> = params
        .iter()
        .filter(|p| {
            query.is_empty()
                || p.name.to_lowercase().contains(&query)
                || p.symbol.to_lowercase().contains(&query)
        })
        .map(param_json)
        .collect();
    Ok(json!({ "block": block, "count": list.len(), "params": list }))
}

fn preset_types(args: &Value) -> Res {
    let block = str_arg(args, "block")?;
    let family = block.trim_end_matches(|c: char| c.is_ascii_digit());
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase();
    let types: Vec<Value> = fractal_gen3::body::type_names(family)
        .iter()
        .filter(|(_, name)| query.is_empty() || name.to_lowercase().contains(&query))
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect();
    if types.is_empty() && query.is_empty() {
        return Err(format!("no type table for {block:?}"));
    }
    Ok(json!({ "block": family, "types": types }))
}

fn each<'a>(args: &'a Value, key: &str) -> Result<Vec<&'a Value>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => Ok(items.iter().collect()),
        Some(_) => Err(format!("`{key}` must be a list")),
    }
}

fn apply_edits(p: &mut Preset, args: &Value) -> Result<Vec<String>, String> {
    let e = |r: Result<(), fractal_gen3::EditError>| r.map_err(|e| e.to_string());
    let mut log = Vec::new();
    if let Some(name) = args.get("name").and_then(Value::as_str) {
        p.set_name(name);
        log.push(format!("name {:?}", p.name()));
    }
    match args.get("slot") {
        Some(Value::String(s)) if s == "edit_buffer" => {
            p.set_target(Target::EditBuffer);
            log.push("target edit buffer".into());
        }
        Some(v) if !v.is_null() => {
            let slot = slot_arg(args, "slot")?.ok_or("bad slot")?;
            p.set_target(Target::Slot(slot));
            log.push(format!("target slot {slot}"));
        }
        _ => {}
    }
    if let Some(order) = args.get("scene_order") {
        let order: Vec<usize> = serde_json::from_value(order.clone())
            .map_err(|_| "scene_order must be 8 scene numbers")?;
        let order: [usize; 8] = order
            .try_into()
            .map_err(|_| "scene_order must list all 8 scenes")?;
        e(p.reorder_scenes(order))?;
        log.push(format!("scene order {order:?}"));
    }
    if let Some(Value::Object(names)) = args.get("scene_names") {
        for (scene, name) in names {
            let n: usize = scene
                .parse()
                .map_err(|_| format!("scene {scene:?} is not 1..8"))?;
            e(p.set_scene_name(n, name.as_str().unwrap_or("")))?;
            log.push(format!("scene {n} name {name}"));
        }
    }
    for b in each(args, "remove_blocks")? {
        let spec = b.as_str().ok_or("remove_blocks: names")?;
        e(p.remove_block(spec))?;
        log.push(format!("removed {spec}"));
    }
    for m in each(args, "move_cells")? {
        let cell = |k: &str| -> Result<(usize, usize), String> {
            let v: Vec<usize> = serde_json::from_value(m.get(k).cloned().unwrap_or(Value::Null))
                .map_err(|_| format!("`{k}` must be [row, col]"))?;
            match v[..] {
                [r, c] => Ok((r, c)),
                _ => Err(format!("`{k}` must be [row, col]")),
            }
        };
        let (from, to) = (cell("from")?, cell("to")?);
        e(p.move_grid_cell(from, to))?;
        log.push(format!("grid cell {from:?} moved to {to:?}"));
    }
    for a in each(args, "add_blocks")? {
        let spec = str_arg(a, "block")?;
        let donor_file = str_arg(a, "donor")?;
        let donor_spec = a.get("donor_block").and_then(Value::as_str).unwrap_or(spec);
        let donor = Preset::from_syx(&read_file(donor_file)?).map_err(|e| e.to_string())?;
        let flag = match opt_u64(a, "route_flag")? {
            Some(f) => Some(u16::try_from(f).map_err(|_| "bad route_flag")?),
            None => None,
        };
        let placed = p
            .add_block(
                &donor,
                donor_spec,
                spec,
                u64_arg(a, "row")? as usize,
                u64_arg(a, "col")? as usize,
                flag,
            )
            .map_err(|e| e.to_string())?;
        log.push(format!(
            "added {} (id {}) at {}:{} route {} from {donor_file} {donor_spec}{}",
            placed.name,
            placed.effect_id,
            placed.row,
            placed.col,
            placed.route_flag,
            if placed.order_unverified {
                " (storage order inferred, not verified)"
            } else {
                ""
            }
        ));
    }
    for c in each(args, "copy_channels")? {
        let block = str_arg(c, "block")?;
        let (from, to) = (channel_arg(c, "from")?, channel_arg(c, "to")?);
        e(p.copy_channel(block, from, to))?;
        log.push(format!("{block} channel {from} copied to {to}"));
    }
    for t in each(args, "types")? {
        let block = str_arg(t, "block")?;
        let ch = channel_arg(t, "channel")?;
        let id = match t.get("type") {
            Some(Value::Number(n)) => {
                let id = n.as_u64().ok_or("type id must be a non-negative integer")? as u16;
                p.set_block_type(block, ch, id).map_err(|e| e.to_string())?;
                id
            }
            Some(Value::String(name)) => p
                .set_block_type_by_name(block, ch, name)
                .map_err(|e| e.to_string())?,
            _ => return Err("`type` must be an id or a name".into()),
        };
        let name =
            fractal_gen3::body::type_name(block.trim_end_matches(|c: char| c.is_ascii_digit()), id)
                .unwrap_or("?");
        log.push(format!("{block} {ch} type {id} {name}"));
    }
    for q in each(args, "values")? {
        let (block, ch) = (str_arg(q, "block")?, channel_arg(q, "channel")?);
        let name = match q.get("param") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => return Err("`param` is required".into()),
        };
        let value = match (q.get("value"), opt_u64(q, "raw")?) {
            (Some(Value::String(s)), None) => ParamValue::Name(s),
            (Some(Value::Number(n)), None) => ParamValue::Value(n.as_f64().unwrap_or(f64::NAN)),
            (None, Some(r)) => {
                ParamValue::Raw(u16::try_from(r).map_err(|_| "raw must be 0..65535")?)
            }
            _ => return Err("give either `value` or `raw`".into()),
        };
        let (p, raw) = p
            .set_named_param(block, ch, &name, value)
            .map_err(|e| e.to_string())?;
        let shown = p
            .display(raw)
            .map_or(String::new(), |v| format!(" ({:.3} {:?})", v, p.unit));
        log.push(format!(
            "{block} {ch} {} ({}, id {}) = raw {raw}{shown}",
            p.name, p.symbol, p.id
        ));
    }
    for q in each(args, "params")? {
        let (block, ch) = (str_arg(q, "block")?, channel_arg(q, "channel")?);
        let (col, raw) = (u64_arg(q, "column")? as usize, u64_arg(q, "raw")?);
        let raw = u16::try_from(raw).map_err(|_| "raw must be 0..65535")?;
        e(p.set_param(block, ch, col, raw))?;
        log.push(format!("{block} {ch} column {col} = {raw}"));
    }
    for t in each(args, "delay_ms")? {
        let ch = channel_arg(t, "channel")?;
        let ms = t
            .get("ms")
            .and_then(Value::as_f64)
            .ok_or("`ms` is required")?;
        e(p.set_delay_time_ms(ch, ms))?;
        log.push(format!("Delay {ch} time {ms} ms"));
    }
    for s in each(args, "scene_channels")? {
        let (block, scene, ch) = (
            str_arg(s, "block")?,
            scene_arg(s)?,
            channel_arg(s, "channel")?,
        );
        if is_instance(block) {
            e(p.set_instance_scene_channel(block, scene, ch))?;
        } else {
            e(p.set_scene_channel(block, scene, ch))?;
        }
        log.push(format!("{block} scene {scene} channel {ch}"));
    }
    for s in each(args, "scene_bypass")? {
        let (block, scene) = (str_arg(s, "block")?, scene_arg(s)?);
        let bypassed = s
            .get("bypassed")
            .and_then(Value::as_bool)
            .ok_or("`bypassed` is required")?;
        if is_instance(block) {
            e(p.set_instance_scene_bypass(block, scene, bypassed))?;
        } else {
            e(p.set_scene_bypass(block, scene, bypassed))?;
        }
        log.push(format!(
            "{block} scene {scene} {}",
            if bypassed { "bypassed" } else { "engaged" }
        ));
    }
    if !each(args, "add_blocks")?.is_empty() {
        log.extend(p.idle_blocks_warning().map_err(|e| e.to_string())?);
    }
    Ok(log)
}

/// "Drive2" / "Drive 2": a numbered instance, edited through the block list.
fn is_instance(block: &str) -> bool {
    block.trim_end().ends_with(|c: char| c.is_ascii_digit())
}

fn save(p: &Preset, output: &str, log: Vec<String>, extra: Value) -> Res {
    let bytes = p.to_syx().map_err(|e| e.to_string())?;
    let path = expand(output);
    write_file(&path, &bytes)?;
    let target = match p.target() {
        Target::Slot(s) => json!(s),
        Target::EditBuffer => json!("edit_buffer"),
    };
    Ok(
        json!({ "wrote": path, "target": target, "preset": summary(&bytes), "edits": log, "result": extra }),
    )
}

fn preset_edit(args: &Value) -> Res {
    let mut p =
        Preset::from_syx(&read_file(str_arg(args, "input")?)?).map_err(|e| e.to_string())?;
    let log = apply_edits(&mut p, args)?;
    save(&p, str_arg(args, "output")?, log, Value::Null)
}

fn transplant_amp(args: &Value) -> Res {
    let mut p = Preset::from_syx(&read_file(str_arg(args, "base")?)?).map_err(|e| e.to_string())?;
    let donor =
        Preset::from_syx(&read_file(str_arg(args, "donor")?)?).map_err(|e| e.to_string())?;
    let scenes = match args.get("scenes").and_then(Value::as_str) {
        Some(map) => {
            let chans: Vec<u16> = map
                .chars()
                .map(|c| "ABCD".find(c.to_ascii_uppercase()).map(|i| i as u16))
                .collect::<Option<_>>()
                .ok_or("`scenes` needs 8 letters A-D")?;
            Some(<[u16; 8]>::try_from(chans).map_err(|_| "`scenes` needs 8 letters A-D")?)
        }
        None => None,
    };
    let report = p
        .transplant_amp(&donor, scenes)
        .map_err(|e| e.to_string())?;
    let scenes: String = report
        .scene_channels
        .iter()
        .map(|&c| (b'A' + c as u8) as char)
        .collect();
    save(
        &p,
        str_arg(args, "output")?,
        Vec::new(),
        json!({
            "scene_channels": scenes,
            "cleared_amp_modifiers": report.cleared_modifiers,
            "copied_amp_modifiers": report.copied_modifiers,
        }),
    )
}

/// Runs a tool; `None` if there is no such tool.
pub fn call(name: &str, args: &Value) -> Option<Res> {
    Some(match name {
        "fm3_status" => status(),
        "fm3_list_presets" => list_presets(args),
        "fm3_get_preset" => get_preset(args),
        "fm3_export_preset" => export_preset(args),
        "fm3_write_preset" => write_preset(args),
        "fm3_switch_preset" => switch_preset(args),
        "fm3_set_scene" => set_scene(args),
        "fm3_store_preset" => store_preset(args),
        "fm3_block" => block(args),
        "fm3_set_param" => set_param(args),
        "fm3_read_block" => read_block(args),
        "preset_types" => preset_types(args),
        "preset_params" => preset_params(args),
        "preset_read_block" => preset_read_block(args),
        "preset_edit" => preset_edit(args),
        "preset_transplant_amp" => transplant_amp(args),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_tool_is_callable() {
        for t in list().as_array().unwrap() {
            let name = t["name"].as_str().unwrap();
            // Offline tools fail on missing arguments; device tools may fail without a unit. Both must be known.
            if name.starts_with("preset_") {
                assert!(call(name, &json!({})).is_some(), "{name}");
            }
            assert!(t["inputSchema"]["type"] == "object", "{name}");
        }
        assert!(call("nope", &json!({})).is_none());
    }

    #[test]
    fn helpers() {
        assert_eq!(block_id("Delay").unwrap(), 70);
        assert_eq!(block_id("Delay2").unwrap(), 71);
        assert!(block_id("Nope").is_err());
        assert_eq!(timestamp().len(), 15);
        assert_eq!(safe_name("My Clean Vox (4.0)"), "My-Clean-Vox-4-0");
        assert!(
            !preset_types(&json!({ "block": "Delay", "query": "tape" })).unwrap()["types"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}
