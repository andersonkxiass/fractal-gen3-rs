# FM3 preset body: block layout findings (2026-12-20)

Offline analysis of decompressed preset bodies, done before adding a "place block"
feature. Corpus: 453 dumps (60 presets of the "FM3 Cleans, Ambient & SFX" pack for firmware
12, the two FM3 +PlusPack bank files, 3 Periphery presets, the user's own exports
and backups), plus 420 older-firmware copies of the same pack (firmware 1.05 to 10).
272 bodies have a block chain; 219 of them place blocks on the grid. The scripts
were throwaway and were not kept.

## Body structure (firmware 11/12, every body checked)

```
0x0000 .. 0x060D   fixed region: scene names (0x04), grid (0x104), modifier table (0x240) ...
0x060E (1550)      32 modifier slots, each a 25x1 "block"
...                one record per block, back to back (see order below)
...                system block, always last, 350 columns x 1 row
end - 3086         trailer, always 3086 bytes (2760 of them identical in every preset)
```

- The chain always starts at byte 1550 and always holds 32 modifier slots.
- Number of block records = number of distinct effects on the grid + 1 (the system block).
- No length, offset or block count is stored anywhere in the fixed region or the
  trailer. Searched every u16 for the body length, chain end, chain size and block
  count: no hit. The raw-patch header holds the decompressed size and
  `reencode_raw_patch` already rewrites it, so the body may grow.
- Nothing outside the grid and the modifier table refers to a block by effect id.
  For each effect placed in 5+ presets, no fixed-offset u16 equals its id only when it is placed.

## Block record

A record starts 6 words before the decoder's "block header":

```
word -6        effect id (58 = Amp 1, 119 = Drive 2, 201 = system record)
words -5..-2   0
word -1        channel used by scene 1   (the word just before the header)
words 0..6     channel used by scenes 2..8
words 7..14    bypass, scenes 1..8
word 15        columns (params per channel)
word 16        rows (channels: 4, or 1)
words 17..22   live params 0..5 of the block (level, balance, bypass mode, ...)
then           rows x columns words: the channel parameter arrays (stored column = live id - 6)
```

Correction to a first reading: the record does carry its effect id, in word -6. In
all 219 presets, the record ids are exactly the grid's effect ids plus 201.

## Storage order

Records are sorted by family and, within a family, by instance (Comp 1 < Comp 2,
Delay 1 < Delay 2, Drive 1 < Drive 2). The family order was inferred from precedence pairs in every firmware 11/12 body (26 families seen, no
contradiction):

```
Amp < Cab < Chorus < Comp < Delay < Enhancer? Return < Send < Filter, Flanger < Drive
    < Gate? GEQ < MultiTap < Input < Megatap, MultiComp < Output < PEQ < Pitch < Phaser
    < Plex Delay < Reverb < Rotary < Tremolo < Looper? Vol/Pan < Wah        (then the system block)
```

This is an alphabetical sort of the families' internal names. They are mostly the
parameter symbol prefixes: FDBKRET/FDBKSEND sit between ENHANCER and FILTER, and
Drive = FUZZ sorts after FLANGER. Exceptions to the prefix: Amp comes first (DISTORT
would sort after DELAY; its name is probably "AMP"). MultiTap, Pitch and Looper are
also out of place for their prefixes. Ties marked "?" or "," are not separated by
the corpus; by prefix: Gate < GEQ, Enhancer < Return, Filter < Flanger, Megatap < MultiComp.

Families never seen in the corpus, placed by prefix (unverified):
- Formant: between Flanger and Drive
- Mixer and Multiplexer: between Megatap/MultiComp and Output
- Resonator: between Plex Delay and Reverb
- RingMod: between Reverb and Rotary
- Synth and Ten-Tap: between Rotary and Tremolo

The order of several instances of one family (Delay 1, Delay 2) is presumably by
instance number. This is not verified on a firmware 12 body.

## Older layouts (firmware 10 vs 12), from one preset before and after the unit re-stored it

| Block | cols | New stored columns (live ids) | Value written by the unit |
|---|---|---|---|
| Chorus | 29 -> 32 | 23, 24, 25 (live 29-31) | 65534 |
| Delay | 88 -> 89 | 82 (live 88) | 0 |
| Drive | 43 -> 44 | 37 (live 43) | 0 |

These positions come from the best alignment. The leftover differences are exactly
the knobs set live before the store. A column with the same value as its neighbour
could be shifted by one: confirm with a second preset.

The store also rewrote, on every channel, five Amp columns (live 18, 35, 40, 44, 82)
and the Input block's live 13 and header word 21. These look like model or
firmware defaults that the unit refreshes. Cab (101 -> 106) and Pitch (113 -> 114)
were not in that preset.

## Implemented: `Preset::add_block` / `remove_block` (src/place.rs), `fg3 edit --add-block`

The new block is a copy of a donor's record with its effect id rewritten. It goes in
front of the first record that sorts after it, and its effect id is written into a grid cell.

Checks:
- `tests/place.rs`: synthetic cases for order, instances, scene state and refusals.
- `tests/corpus.rs` `corpus_blocks_remove_and_add_back`: in 322 real presets, 2036
  blocks were removed and added back, and every body came out identical byte for byte.
  634 blocks were refused on purpose because their donor had an old layout.
- On an FM3 (firmware 12), written to empty slots:
  - Test 1 (slot 489): a Drive 2 copied from Drive 1.
  - Test 2 (slot 491): a Gate copied from another preset, and a Delay 2.

  Each preset loaded, and the new blocks answered live with the donor's values. After a
  store on the unit, the exported body was identical, byte for byte, to the one sent.

## Original plan for "add a block"

1. A donor record of the same family and current layout. The corpus has one for 26 of
   the 35 families, and a block a cleared preset kept (`clear` leaves the records) works too.
2. Insert it at its place in the order: from the word before its header to the end
   of its parameters.
3. Write the grid cell: effect id, and the route flag from the previous column. Fill
   shunts as needed.
4. Set the scene channels and bypass in the record.
5. Recompress. The container already handles the size change.

To check on the unit:
- that it reads blocks purely by order;
- the families and instances placed only by inference;
- the CPU limit.
