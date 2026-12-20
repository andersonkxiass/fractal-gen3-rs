//! The `edit` and `transplant` commands.

use fractal_gen3::{Preset, Target};
use serde_json::{Value, json};

pub const USAGE: &str = "\
edits:
  --name TEXT                      preset name
  --slot N | --edit-buffer         where the file is written when sent
  --clear                          empty the preset: nothing on the grid, named <EMPTY>
  --scene-name S=TEXT              scene 1..8 name
  --type BLOCK:CH=NAME|ID          block type of channel A..D, e.g. Delay:B=\"Stereo Tape\"
  --move-scene FROM:TO             move a scene to another position, with its name,
                                   channels, bypass states, level and controller values
  --set BLOCK:CH:PARAM=VALUE       a parameter by name, in display units (a type name for types),
                                   e.g. Amp:A:bass=6.5, Delay:B:type=\"Stereo Tape\" (see fg3 params)
  --param BLOCK:CH:P=RAW           raw value of stored column P (live id - 6)
  --delay-ms CH=MS                 delay time of a channel
  --channel BLOCK:S=CH             channel the block uses in scene S
  --bypass BLOCK:S=on|off          bypass the block in scene S (on = bypassed)
                                   (BLOCK may name an instance for --channel/--bypass: \"Drive 2\")
  --add-block SPEC@R:C[,FLAG]=DONOR.syx[#DONOR_SPEC]
                                   add block SPEC (e.g. \"Drive 2\") at grid row R, column C, copied
                                   from the donor's DONOR_SPEC (default: SPEC); the cell must be empty
                                   (then FLAG is needed: bit r = takes row r of the previous column)
                                   or a shunt (FLAG defaults to the shunt's)
  --remove-block SPEC              remove a block; its grid cell becomes a shunt
  --copy-channel SPEC:FROM=TO      copy every parameter of a channel to another, e.g. \"Drive 2:B=A\"
  --move-cell R:C=R:C              move a grid cell (block or shunt) to an empty cell or a shunt
  --grid-cell R:C=ID,FLAG          write a grid cell as is (0 = empty, 1024+ = shunt)";

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn split_once<'a>(s: &'a str, sep: char, what: &str) -> Res<(&'a str, &'a str)> {
    s.split_once(sep)
        .ok_or_else(|| format!("{what}: expected '{sep}' in \"{s}\"").into())
}

fn one_char(s: &str, what: &str) -> Res<char> {
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => Ok(c),
        _ => Err(format!("{what}: expected one letter, got \"{s}\"").into()),
    }
}

/// Applies edit flags in order and returns a log of what changed.
fn apply_edits(preset: &mut Preset, args: &[String]) -> Res<Vec<String>> {
    let mut log = Vec::new();
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        if flag == "--clear" {
            preset.clear();
            log.push("cleared: nothing on the grid, named <EMPTY>, no scene names".into());
            continue;
        }
        if flag == "--edit-buffer" {
            preset.set_target(Target::EditBuffer);
            log.push("target edit buffer".into());
            continue;
        }
        let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--name" => {
                preset.set_name(value);
                log.push(format!("name {:?}", preset.name()));
            }
            "--slot" => {
                let slot: u16 = value.parse()?;
                preset.set_target(Target::Slot(slot));
                log.push(format!("target slot {slot}"));
            }
            "--scene-name" => {
                let (scene, name) = split_once(value, '=', flag)?;
                preset.set_scene_name(scene.parse()?, name)?;
                log.push(format!("scene {scene} name {name:?}"));
            }
            "--type" => {
                let (lhs, ty) = split_once(value, '=', flag)?;
                let (block, ch) = split_once(lhs, ':', flag)?;
                let ch = one_char(ch, flag)?;
                let id = match ty.parse::<u16>() {
                    Ok(id) => {
                        preset.set_block_type(block, ch, id)?;
                        id
                    }
                    Err(_) => preset.set_block_type_by_name(block, ch, ty)?,
                };
                let name = fractal_gen3::body::type_name(block, id).unwrap_or("?");
                log.push(format!("{block} {ch} type {id} {name}"));
            }
            "--move-scene" => {
                let (from, to) = split_once(value, ':', flag)?;
                preset.move_scene(from.parse()?, to.parse()?)?;
                log.push(format!("scene {from} moved to {to}"));
            }
            "--set" => {
                let (lhs, v) = split_once(value, '=', flag)?;
                let mut parts = lhs.splitn(3, ':');
                let (Some(block), Some(ch), Some(name)) =
                    (parts.next(), parts.next(), parts.next())
                else {
                    return Err(format!("{flag}: expected BLOCK:CH:PARAM=VALUE").into());
                };
                let pv = match v.parse::<f64>() {
                    Ok(x) => fractal_gen3::ParamValue::Value(x),
                    Err(_) => fractal_gen3::ParamValue::Name(v),
                };
                let (p, raw) = preset.set_named_param(block, one_char(ch, flag)?, name, pv)?;
                log.push(format!(
                    "{block} {ch} {} ({}, id {}) = raw {raw}",
                    p.name, p.symbol, p.id
                ));
            }
            "--param" => {
                let (lhs, raw) = split_once(value, '=', flag)?;
                let mut parts = lhs.split(':');
                let (Some(block), Some(ch), Some(p), None) =
                    (parts.next(), parts.next(), parts.next(), parts.next())
                else {
                    return Err(format!("{flag}: expected BLOCK:CH:P=RAW").into());
                };
                preset.set_param(block, one_char(ch, flag)?, p.parse()?, raw.parse()?)?;
                log.push(format!("{block} {ch} param {p} = {raw}"));
            }
            "--delay-ms" => {
                let (ch, ms) = split_once(value, '=', flag)?;
                preset.set_delay_time_ms(one_char(ch, flag)?, ms.parse()?)?;
                log.push(format!("Delay {ch} time {ms} ms"));
            }
            "--channel" => {
                let (lhs, ch) = split_once(value, '=', flag)?;
                let (block, scene) = split_once(lhs, ':', flag)?;
                if block.trim_end().ends_with(|c: char| c.is_ascii_digit()) {
                    preset.set_instance_scene_channel(
                        block,
                        scene.parse()?,
                        one_char(ch, flag)?,
                    )?;
                } else {
                    preset.set_scene_channel(block, scene.parse()?, one_char(ch, flag)?)?;
                }
                log.push(format!("{block} scene {scene} channel {ch}"));
            }
            "--bypass" => {
                let (lhs, state) = split_once(value, '=', flag)?;
                let (block, scene) = split_once(lhs, ':', flag)?;
                let bypassed = match state {
                    "on" => true,
                    "off" => false,
                    _ => return Err(format!("{flag}: expected on or off").into()),
                };
                if block.trim_end().ends_with(|c: char| c.is_ascii_digit()) {
                    preset.set_instance_scene_bypass(block, scene.parse()?, bypassed)?;
                } else {
                    preset.set_scene_bypass(block, scene.parse()?, bypassed)?;
                }
                log.push(format!("{block} scene {scene} bypass {state}"));
            }
            "--add-block" => {
                let (lhs, donor) = split_once(value, '=', flag)?;
                let (spec, at) = split_once(lhs, '@', flag)?;
                let (cell, route) = match at.split_once(',') {
                    Some((c, f)) => (c, Some(f.parse::<u16>()?)),
                    None => (at, None),
                };
                let (row, col) = split_once(cell, ':', flag)?;
                let (file, donor_spec) = match donor.rsplit_once('#') {
                    Some((f, s)) => (f, s),
                    None => (donor, spec),
                };
                let donor_preset = Preset::from_syx(&crate::read(file)?)?;
                let placed = preset.add_block(
                    &donor_preset,
                    donor_spec,
                    spec,
                    row.parse()?,
                    col.parse()?,
                    route,
                )?;
                log.push(format!(
                    "added {} (id {}) at {}:{} route {} from {file} {donor_spec}: {} bytes at body offset {}{}",
                    placed.name,
                    placed.effect_id,
                    placed.row,
                    placed.col,
                    placed.route_flag,
                    placed.record_bytes,
                    placed.record_offset,
                    if placed.order_unverified { " (storage order inferred, not verified)" } else { "" }
                ));
            }
            "--copy-channel" => {
                let (lhs, to) = split_once(value, '=', flag)?;
                let (spec, from) = lhs
                    .rsplit_once(':')
                    .ok_or("--copy-channel: expected SPEC:FROM=TO")?;
                preset.copy_channel(spec, one_char(from, flag)?, one_char(to, flag)?)?;
                log.push(format!("{spec} channel {from} copied to {to}"));
            }
            "--remove-block" => {
                preset.remove_block(value)?;
                log.push(format!("removed {value}"));
            }
            "--move-cell" => {
                let (from, to) = split_once(value, '=', flag)?;
                let (fr, fc) = split_once(from, ':', flag)?;
                let (tr, tc) = split_once(to, ':', flag)?;
                preset.move_grid_cell((fr.parse()?, fc.parse()?), (tr.parse()?, tc.parse()?))?;
                log.push(format!("grid cell {from} moved to {to}"));
            }
            "--grid-cell" => {
                let (at, v) = split_once(value, '=', flag)?;
                let (r, c) = split_once(at, ':', flag)?;
                let (id, f) = split_once(v, ',', flag)?;
                preset.set_grid_cell(r.parse()?, c.parse()?, id.parse()?, f.parse()?)?;
                log.push(format!("grid cell {at} = id {id}, route {f}"));
            }
            _ => return Err(format!("unknown option {flag}\n{USAGE}").into()),
        }
    }
    if args.iter().any(|a| a == "--add-block") {
        log.extend(preset.idle_blocks_warning()?);
    }
    Ok(log)
}

fn write(preset: &Preset, output: &str, log: Vec<String>, extra: Value) -> Res<Value> {
    let bytes = preset.to_syx()?;
    std::fs::write(output, &bytes).map_err(|e| format!("cannot write {output}: {e}"))?;
    let check = fractal_gen3::DecodedPreset::from_syx(&bytes)?;
    Ok(json!({
        "wrote": output,
        "bytes": bytes.len(),
        "target": format!("{:?}", preset.target()),
        "name": check.preset_name,
        "crc_valid": check.crc_valid,
        "edits": log,
        "result": extra,
    }))
}

pub fn edit(input: &str, output: &str, args: &[String]) -> Res<Value> {
    let mut preset = Preset::from_syx(&crate::read(input)?)?;
    let log = apply_edits(&mut preset, args)?;
    write(&preset, output, log, Value::Null)
}

pub fn transplant(base: &str, donor: &str, output: &str, args: &[String]) -> Res<Value> {
    let mut preset = Preset::from_syx(&crate::read(base)?)?;
    let donor = Preset::from_syx(&crate::read(donor)?)?;

    let mut rest = args.to_vec();
    let scenes = match rest.iter().position(|a| a == "--scenes") {
        Some(i) => {
            let map = rest
                .get(i + 1)
                .ok_or("--scenes needs 8 letters A-D")?
                .clone();
            rest.drain(i..i + 2);
            let chans: Vec<u16> = map
                .chars()
                .map(|c| "ABCD".find(c.to_ascii_uppercase()).map(|i| i as u16))
                .collect::<Option<_>>()
                .ok_or("--scenes needs 8 letters A-D")?;
            Some(<[u16; 8]>::try_from(chans).map_err(|_| "--scenes needs 8 letters A-D")?)
        }
        None => None,
    };

    let report = preset.transplant_amp(&donor, scenes)?;
    let log = apply_edits(&mut preset, &rest)?;
    let amp = preset.block("Amp")?;
    let ch_a = amp
        .channels
        .as_ref()
        .and_then(|c| c.first())
        .and_then(|c| c.type_name);
    let scenes: String = report
        .scene_channels
        .iter()
        .map(|&c| (b'A' + c as u8) as char)
        .collect();
    write(
        &preset,
        output,
        log,
        json!({
            "amp_channel_a": ch_a,
            "scene_channels": scenes,
            "cleared_amp_modifiers": report.cleared_modifiers,
            "copied_amp_modifiers": report.copied_modifiers,
        }),
    )
}
