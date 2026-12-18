# fractal-gen3-rs

A Rust codec for gen-3 Fractal Audio preset dumps (Axe-Fx III, FM3, FM9): the
`.syx` files the devices export and accept.

The library does no I/O. It turns bytes into data and back, so the same code can
run on desktop, Android, iOS and in the browser (WebAssembly), with each
platform supplying its own USB or file access.

## Status

Steps 0 to 4 of the port: the file format, offline editing, the live protocol, an Android and macOS app, and an MCP server.

| Part | State |
|---|---|
| Dump framing (0x77 header, 0x78 chunks, 0x79 footer), frame checksums | done |
| 3-to-16 packing, Huffman decompress and compress, raw-patch CRC, footer XOR | done |
| Slot target in the header (edit buffer or slot N) | done |
| Body decode: scene names, grid, blocks, per-channel types, per-scene channel and bypass, amp knobs, cab, modifiers, scene controllers | done |
| Editing: names, scene names, slot target, block type by id or name, raw parameters, delay time, per-scene channel and bypass | done |
| Amp transplant: amp and cab from another preset, scene map, the amp's modifiers | done |
| Live protocol: export, write a dump, switch, store, scene, block read, parameter set, channel and bypass (set and query) | done, tested on an FM3 |
| Kotlin/Android, Swift, WebAssembly and Node bindings | later |

Decoding matches the TypeScript implementation field for field on every
preset dump tested (34 real files, FM3 firmware 12). Edits reproduce,
byte for byte, files built by the TypeScript tools that were loaded and
played on an FM3.

## Layout

```
crates/fractal-gen3       the library (no dependencies; optional `serde` feature)
crates/fractal-gen3-cli   `fg3`, a command-line tool, including USB access to a unit
crates/fractal-gen3-ffi   Kotlin (and Swift) bindings, generated with UniFFI
crates/fractal-gen3-mcp   `fg3-mcp`, an MCP server (stdio) for a unit and preset files
crates/uniffi-bindgen     the binding generator
apps/                     FM3 Remote, a Compose Multiplatform app for Android and desktop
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

## Live protocol

`protocol` builds requests and parses answers; `device::Device` runs the
conversation over any `Transport` (two methods: send bytes, receive with a
timeout). The desktop CLI uses a USB serial port; on Android the app supplies
a USB host connection.

Every request gets an answer, observed on an FM3 (firmware 12): a dump write
returns one result per frame (`64 <func> 00` when accepted; a bad chunk returns
`01` and the footer then `12`, and nothing is written), switch and store echo
their sub-action, channel and bypass report the resulting state. Each method
waits for its answer, so a call that returns `Ok` was confirmed by the device.

```sh
fg3 device auto info
fg3 device auto export 491 backup.syx
fg3 device auto send edited.syx            # lands in the slot its header names
fg3 device auto scene 2
fg3 device auto channel Delay C
fg3 device auto set-type Delay 6 5         # live parameter ids; delay type is 6
fg3 device auto store 491
FG3_TRACE=1 fg3 device auto read Delay     # print the raw traffic
```

Live parameter ids are not the stored column numbers. For the FM3 Delay the
live list has the same 89 columns per channel, shifted by 6 (stored column 0,
the type, is live id 6; stored column 2, the time, is live id 8).

`device` uses `std::time::Instant`, which does not exist on
`wasm32-unknown-unknown`; in a browser, drive `protocol` from an async
WebSerial transport instead.

## MCP server

`fg3-mcp` gives an MCP client (Claude Code, Claude Desktop) 16 tools:

| Tool | Does |
|---|---|
| `fm3_status`, `fm3_list_presets`, `fm3_get_preset`, `fm3_read_block` | read the unit: current preset and scene, slot names, a decoded preset, live block values |
| `fm3_export_preset` | save a slot to a `.syx` file |
| `fm3_write_preset`, `fm3_store_preset` | overwrite a slot; its previous content is exported to the backup folder first, and a write is read back and compared |
| `fm3_switch_preset`, `fm3_set_scene`, `fm3_block`, `fm3_set_param` | live changes (channel, bypass, parameters), unsaved until stored |
| `preset_types`, `preset_params`, `preset_read_block`, `preset_edit`, `preset_transplant_amp` | offline: type and parameter catalogs, a file's or slot's values by name, structured edits of a file (parameters by name too), amp and cab transplant |

The port is opened for each call and closed after it, so the app or FM3-Edit
can use the unit between calls. `FG3_PORT` picks a port; `FG3_BACKUP_DIR`
(default `~/fm3-backups`) holds the backups.

```sh
cargo build --release -p fractal-gen3-mcp
claude mcp add --scope user fractal-gen3 -- "$PWD/target/release/fg3-mcp"
```

## Named parameters

`params` names the live parameters of 35 blocks (1458 in all) with their
display units and ranges, generated by `tools/gen-params.mjs` from the FM3
catalog of mcp-midi-control, which was mined from FM3-Edit. `find_param`
takes a caption, a symbol or an id; `to_raw` and `display` convert between
display values and raw values.

The same names work on the unit and in files:

```sh
fg3 params Amp bass
fg3 device auto set Amp bass 6.5                               # live
fg3 edit in.syx out.syx --set Amp:A:bass=6.5 \
    --set "Reverb:B:type=Medium Plate" --set Delay:A:time=420   # offline
```

### Stored layout

A block stores its live parameter list contiguously, channel after channel,
starting 6 words before the channel values: live id `k` of channel `c` is body
word `params_offset/2 - 6 + c*cols + k`. Channel A's ids 0..5 sit in the block
header; channel B's in the last 6 columns of channel A, and so on. Measured on
an FM3 (firmware 12) by comparing every live value with the stored preset:
12,350 of 12,350 values across 19 blocks of firmware-12 presets, and 27 block
families in all. `Preset::live_param`, `set_live_param` and `set_named_param`
use it.

Presets saved by older firmware have other block widths (Delay 88, Drive 42,
Cab 101, Amp 132...); the unit converts them when it loads them. Named edits
refuse such blocks: load the preset on the unit and store it to update it.

On the FM3 the decoder identifies a stored block by its size (columns x
channels, one size per family, read from the unit) among the families placed
in the grid, so Input, Output and Vol/Pan decode as such; the TypeScript
decoder names the first two PEQ and Vol/Pan by width.

Also confirmed on an FM3: the type lists (Amp and Delay at id 6, Reverb,
Chorus and Drive at id 0, Comp at id 12), the Delay time scale (id 8,
0..8000 ms), and ten named offline edits that the unit reported back unchanged
after loading the file.

### Measured scales

Every parameter set is answered with the value as the unit shows it ("30.59
sec"); `fg3 device ... set` and `fm3_set_param` return it as `echo.text`.
`fg3 device PORT sweep` uses it to measure scales: it sets each continuous
parameter of every block to 9 points across its raw range, records the text and
puts the parameter back (nothing is stored). `tools/fm3-scales.py` fits each
result to whole steps, a line or a log10 curve and writes
`tools/fm3-scales.json`, which `tools/gen-params.mjs` merges over the catalog:

```sh
fg3 device auto sweep > sweep.json
python3 tools/fm3-scales.py sweep.json tools/fm3-scales.json
node tools/gen-params.mjs ~/mcp-midi-control
```

On an FM3 with firmware 12, 853 of 1,003 continuous parameters (Param
`measured`) fit one of the three. Converted back with `to_raw`, 4,250 of 4,251
test values across them displayed as asked; the other displayed to one decimal
less than asked. What the measurement changed:

- 629 parameters had no catalog range and now take display values.
- Cut and corner frequencies, LFO rates, attack and release times and the
  Delay master time map logarithmically (Reverb High Cut: 2000 Hz at the
  midpoint), where the catalog had them linear.
- About 30 ranges differ from the catalog, e.g. Reverb pre-delay 0..1000 ms
  (not 250), Amp Variac 50..150 %, Input Dynamics -10..10, Comp level
  -20..20 dB, Gate attack 0.1..1000 ms, Tremolo width 0..400 %.
- Semitone shifts, tap counts and Cab IR numbers show whole steps, cut toward
  zero (`stepped`); `to_raw` aims at the middle of the step.

Left to the catalog: 68 lists that show words, 77 values that showed no text
or a tempo-synced time (the Delay time, confirmed separately), 2 constants
and 4 other curves. Ranges were measured with the types of the preset loaded
at the time; a type may change a range, so the echo text stays the reference.

### List options

`fg3 device PORT lists BLOCK` names the options of list parameters: setting
ordinal 1 echoes 1/(options - 1), and each ordinal is then set and its display
text recorded; a parameter counts as a list when every echo is
ordinal/(options - 1). `tools/fm3-lists.py` collects the reads into
`tools/fm3-lists.json`, which `tools/gen-params.mjs` merges (Param `options`):

```sh
fg3 device auto lists Delay > lists/Delay.json      # one block per run
python3 tools/fm3-lists.py lists/*.json tools/fm3-lists.json
```

On an FM3 with firmware 12 this named 270 lists, among them parameters the
catalog had as continuous or unverified (Delay Config, Amp feedback and drive
types, Cab mute and mode). Setting the first, middle and last option of each by
name showed that option on the unit in 940 of 949 checks; the misses were the
Pitch harmony intervals, whose names repeat (left unnamed), and one late echo.
Names are accepted wherever values are (`fg3 device ... set`, `fm3_set_param`,
`edit --set`, `preset_edit` values) and shown by `fm3_read_block` and
`preset_read_block`.

Left out of the read: type and model lists (named by the type tables),
bypass, bypass mode and scene-ignore settings, and the Input, Output and
Looper blocks. Read one block per run: stepping through every list of every
block in one fast run once left an FM3 unresponsive over USB until it was
powered off; one block at a time, paced, it worked through all of them.

### Scene order

`Preset::move_scene(from, to)` and `reorder_scenes` rearrange the scenes of a
preset saved by firmware 12. A scene takes along its name, the channel and
bypass state of every block, its Output level (Output ids 18..25) and its
values of the 4 scene controllers (Controllers block, ids 72..103, stored at
byte 464). `fg3 edit --move-scene 4:1` and `preset_edit` `scene_order` use it.

Checked on an FM3: a preset with a different name, level and controller value
in every scene, written to a slot as is and then with scene 4 moved to 1, read
back 216 of 216 per-scene values (channels and bypass states per scene, levels,
controllers) where they were expected; checked against the unmoved order, 35
differed. Scene MIDI messages (effect 190) are not part of a preset on the FM3:
a message set and stored stayed when another preset was loaded, so they do not
move with a scene.

### Erasing a slot

`fg3 device PORT erase SLOT BACKUP.syx` saves the slot to a new file, then
writes an empty preset there and checks that the unit lists it as `<EMPTY>`.
It refuses a backup file that exists, and does nothing to a slot that is
already empty. `Preset::clear` (`fg3 edit --clear` for files) makes the empty
preset the way the editor's clear-preset does: nothing on the grid, named
`<EMPTY>`, no scene names. The blocks stay in the file but nothing places them,
so the preset is silent.

The unit does not accept what it exports for a never-used slot (an all-zero
body): it acknowledges the dump and keeps the old preset. Checked on an FM3:
16 slots erased this way listed as `<EMPTY>` and loaded without complaint.

## FM3 Remote (apps/)

A Kotlin Multiplatform app on top of the Rust library. One screen, shared by
Android and desktop, made to be read like a piece of studio hardware (printed
labels, lit lamps, knobs), for players who don't know the unit's menus:

- **Scenes**: pick one of 8; turn its volume up or down (the Output block's scene level).
- **Effects**: switch each block on the grid on or off in the current scene.
- **Amp, Delay, Reverb**: gain and tone knobs; mix, time and feedback; delay and
  reverb types by name. Knobs set the channel the current scene uses.
- **Arrange scenes**: rename a scene, or move it up or down with everything in it
  (channels, bypass, level, scene controllers). Done on a copy of the stored
  preset and played from the edit buffer, so knob changes must be saved or
  discarded first.
- **Save**: every change is heard at once and stored only on Save, which first
  backs up what the slot holds (desktop: `~/Documents/FM3 Remote/Backups`;
  Android: the app's files folder). Discard reloads the stored preset.
- **Presets**: a bank of 16 slots (tap to load, export to a file), and writing a
  `.syx` file after a confirmation that shows what the destination slot holds.

| Module | Holds |
|---|---|
| `shared` | state, UI, and the generated bindings (`commonMain`); Android USB host access and file picker (`androidMain`); serial port and file dialogs (`desktopMain`) |
| `androidApp` | the activity; the Gradle build runs `cargo ndk` for arm64-v8a and x86_64 |
| `desktopApp` | the window; the Gradle build places the Rust library for this machine where JNA finds it |

Both targets run on a JVM, so the bindings (Kotlin over JNA) live in
`commonMain`. On Android the app reaches the unit through the USB host API
(`UsbSerialTransport`, a CDC serial port); on desktop the Rust library opens the
serial port itself (`Fm3.openSerial`, feature `serial` of `fractal-gen3`).

```sh
cd apps
./gradlew :desktopApp:run                # needs cargo; uses the unit plugged into this machine
./gradlew :androidApp:assembleDebug      # needs cargo-ndk and the Android NDK

# Screenshots in desktopApp/build/screenshots/, from a preset file of your own
FM3_SAMPLE_SYX=/path/to/preset.syx ./gradlew :desktopApp:test
# The screen's actions on a unit: edits, saves and moves scenes on a scratch slot
# (491..493), then writes the slot's original bytes back and checks them
FM3_LIVE=1 FM3_LIVE_SLOT=492 ./gradlew :desktopApp:test --tests '*LiveTest*'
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
