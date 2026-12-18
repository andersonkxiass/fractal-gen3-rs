# fractal-gen3-rs

A Rust codec for gen-3 Fractal Audio preset dumps (Axe-Fx III, FM3, FM9): the
`.syx` files the devices export and accept.

The library does no I/O. It turns bytes into data and back, so the same code can
run on desktop, Android, iOS and in the browser (WebAssembly), with each
platform supplying its own USB or file access.

## Status

Steps 0 and 1 of the port: the file format and offline editing.

| Part | State |
|---|---|
| Dump framing (0x77 header, 0x78 chunks, 0x79 footer), frame checksums | done |
| 3-to-16 packing, Huffman decompress and compress, raw-patch CRC, footer XOR | done |
| Slot target in the header (edit buffer or slot N) | done |
| Body decode: scene names, grid, blocks, per-channel types, per-scene channel and bypass, amp knobs, cab, modifiers, scene controllers | done |
| Editing: names, scene names, slot target, block type by id or name, raw parameters, delay time, per-scene channel and bypass | done |
| Amp transplant: amp and cab from another preset, scene map, the amp's modifiers | done |
| Live protocol (parameter get/set, scenes, store, export) | later |
| Kotlin/Android, Swift, WebAssembly and Node bindings | later |

Decoding matches the TypeScript implementation field for field on every
preset dump tested (34 real files, FM3 firmware 12). Edits reproduce,
byte for byte, files built by the TypeScript tools that were loaded and
played on an FM3.

## Layout

```
crates/fractal-gen3       the library (no dependencies; optional `serde` feature)
crates/fractal-gen3-cli   `fg3`, a command-line tool for testing
tools/gen-tables.mjs      regenerates src/tables.rs from the TypeScript tables
tools/parity.mjs          compares this crate with the TypeScript decoder on real files
```

## Usage

```rust
let bytes = std::fs::read("preset.syx")?;
let preset = fractal_gen3::DecodedPreset::from_syx(&bytes)?;
for block in preset.body.blocks.iter().flatten() {
    println!("{} {:?}", block.block, block.scene_bypass);
}

let mut edit = fractal_gen3::Preset::from_syx(&bytes)?;
edit.set_block_type_by_name("Delay", 'B', "Stereo Tape")?;
edit.set_target(fractal_gen3::Target::Slot(494));
std::fs::write("out.syx", edit.to_syx()?)?;
```

```sh
cargo run --release -p fractal-gen3-cli -- decode preset.syx   # JSON
cargo run --release -p fractal-gen3-cli -- check preset.syx    # round-trip checks

# put the donor's amp and cab into the base, map scenes, write to slot 494
fg3 transplant base.syx donor.syx out.syx --scenes ABBCAACA --name "Lead" --slot 494
# edits work on any preset
fg3 edit in.syx out.syx --type Delay:B="Stereo Tape" --delay-ms B=375 --bypass Comp:3=on --scene-name 3=CHORUS
```

## Tests

```sh
cargo test                                         # synthetic presets only
FRACTAL_GEN3_CORPUS=/path/to/presets cargo test    # also round-trips real files
node tools/parity.mjs <path-to-mcp-midi-control> /path/to/presets
```

The repository holds no real preset files: most are copyrighted. Point the
corpus tests at your own exports.

## Building for other targets

```sh
# Android (NDK linker for the target ABI)
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$NDK/toolchains/llvm/prebuilt/<host>/bin/aarch64-linux-android24-clang \
  cargo rustc --release -p fractal-gen3 --target aarch64-linux-android --crate-type cdylib

# WebAssembly
cargo build --release -p fractal-gen3 --target wasm32-unknown-unknown
```

## License

Apache-2.0. This is a port of parts of MCP MIDI Control; see NOTICE for
attribution and trademarks.
