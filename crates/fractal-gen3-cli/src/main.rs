//! fg3: inspect and edit gen-3 Fractal Audio preset dumps.
//!
//!   fg3 decode <file.syx>                         print the decoded preset as JSON
//!   fg3 check <file.syx>                          run round-trip checks, print them as JSON
//!   fg3 edit <in.syx> <out.syx> [edits]           apply edits and write a new file
//!   fg3 transplant <base> <donor> <out> [--scenes ABBCAACA] [edits]
//!                                                 put the donor's amp and cab into the base
//!   fg3 device PORT ...                           talk to a unit over USB, see `live::USAGE`
//!
//! Edits (repeatable): see `edit::USAGE`.

mod edit;
mod live;

use std::process::ExitCode;

use fractal_gen3::container::{self, huffman_compress, huffman_decompress};
use fractal_gen3::{DecodedPreset, PresetDump, RawPatch};
use serde_json::{Value, json};

type CmdResult = Result<Value, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result: CmdResult = match args.split_first() {
        Some((cmd, rest)) => match (cmd.as_str(), rest) {
            ("decode", [path]) => read(path).and_then(|b| Ok(decode(&b)?)),
            ("check", [path]) => read(path).and_then(|b| Ok(check(&b)?)),
            ("edit", [input, output, edits @ ..]) => edit::edit(input, output, edits),
            ("transplant", [base, donor, output, edits @ ..]) => {
                edit::transplant(base, donor, output, edits)
            }
            ("params", [block]) => params(block, ""),
            ("params", [block, query]) => params(block, query),
            ("device", [port, rest @ ..]) => live::run(port, rest),
            _ => return usage(),
        },
        None => return usage(),
    };
    match result {
        Ok(v) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&v).expect("JSON values serialize")
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("{}", json!({ "error": e.to_string() }));
            ExitCode::FAILURE
        }
    }
}

fn read(path: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}").into())
}

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  fg3 decode|check <file.syx>\n  fg3 params BLOCK [QUERY]                    live parameters of a block\n  fg3 edit <in.syx> <out.syx> [edits]\n  \
         fg3 transplant <base.syx> <donor.syx> <out.syx> [--scenes ABBCAACA] [edits]\n\n{}\n\n{}",
        edit::USAGE,
        live::USAGE
    );
    ExitCode::from(2)
}

fn decode(bytes: &[u8]) -> Result<Value, fractal_gen3::Error> {
    let preset = DecodedPreset::from_syx(bytes)?;
    Ok(serde_json::to_value(&preset).expect("decoded preset serializes"))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn check(bytes: &[u8]) -> Result<Value, fractal_gen3::Error> {
    let (dump, len) = PresetDump::parse_at(bytes, 0, None)?;
    let input = &bytes[..len];

    // Frames: parse then serialize gives the input back.
    let framing_exact = dump.to_bytes() == input;

    // Raw patch: unpack, repack into the same chunks, recompute the footer.
    let raw_bytes = dump.raw_patch();
    let mut repacked = dump.clone();
    repacked.set_raw_patch(&raw_bytes)?;
    let repack_exact = repacked.to_bytes() == input;

    let raw = RawPatch::decode(raw_bytes.clone())?;
    let footer_matches =
        container::encode_footer_xor(container::raw_patch_xor(&raw_bytes)) == dump.footer_payload;

    // Body: our compressor's output decodes back to the same body.
    let recompressed = huffman_compress(&raw.body);
    let recompress_roundtrip = huffman_decompress(&recompressed, raw.body.len())? == raw.body;
    let stream_end =
        (container::RAW_PATCH_BODY_OFFSET + raw.compressed_size as usize).min(raw_bytes.len());
    let device_stream = &raw_bytes[container::RAW_PATCH_BODY_OFFSET.min(stream_end)..stream_end];
    let matches_device_stream = recompressed == device_stream;

    // A full rebuild from the body is a valid dump that decodes to the same preset.
    let rebuilt_raw = container::reencode_raw_patch(&raw_bytes, &raw.body)?;
    let mut rebuilt = dump.clone();
    rebuilt.set_raw_patch(&rebuilt_raw)?;
    let rebuilt_bytes = rebuilt.to_bytes();
    let rebuilt_decodes_same =
        DecodedPreset::from_syx(&rebuilt_bytes)? == DecodedPreset::from_dump(&dump)?;
    let rebuilt_crc_valid = RawPatch::decode(rebuilt.raw_patch())?.crc_valid();

    Ok(json!({
        "model_id": dump.model_id,
        "chunks": dump.chunk_payloads.len(),
        "target": format!("{:?}", dump.target()),
        "framing_exact": framing_exact,
        "repack_exact": repack_exact,
        "footer_matches": footer_matches,
        "crc_valid": raw.crc_valid(),
        "body_len": raw.body.len(),
        "compressed_size": raw.compressed_size,
        "recompress_roundtrip": recompress_roundtrip,
        "matches_device_stream": matches_device_stream,
        "recompressed_hex": hex(&recompressed),
        "rebuilt_decodes_same": rebuilt_decodes_same,
        "rebuilt_crc_valid": rebuilt_crc_valid,
    }))
}

fn params(block: &str, query: &str) -> CmdResult {
    let q = query.to_lowercase();
    let list: Vec<Value> = fractal_gen3::params::block_params(block)
        .iter()
        .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q) || p.symbol.to_lowercase().contains(&q))
        .map(|p| json!({ "id": p.id, "name": p.name, "symbol": p.symbol, "unit": format!("{:?}", p.unit), "range": p.range() }))
        .collect();
    if list.is_empty() && q.is_empty() {
        return Err(format!("no parameter table for {block:?}").into());
    }
    Ok(Value::Array(list))
}
