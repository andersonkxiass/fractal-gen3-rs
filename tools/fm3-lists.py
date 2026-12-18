#!/usr/bin/env python3
"""Collects list reads into the option names the parameter table uses.

    fg3 device auto lists BLOCK > lists/BLOCK.json   # per block; nothing is stored
    python3 tools/fm3-lists.py lists/*.json tools/fm3-lists.json
    node tools/gen-params.mjs <path-to-mcp-midi-control>

`lists` sets every ordinal of each candidate parameter and records the text the
unit shows; a parameter is kept when each echo is ordinal/(options - 1) and
its option names are unique (Pitch harmonies show intervals that repeat).
"""
import json, sys


def main(sources, dest):
    kept = {}
    for src in sources:
        for e in json.load(open(src)):
            if e['list'] and len(set(e['options'])) == len(e['options']):
                kept[(e['block'], e['id'])] = dict(block=e['block'], id=e['id'], symbol=e['symbol'],
                                                   options=e['options'])
    out = [kept[k] for k in sorted(kept)]
    with open(dest, 'w') as f:
        json.dump(out, f, separators=(',', ':'), ensure_ascii=False)
        f.write('\n')
    print(f'{len(out)} lists from {len(sources)} reads')


if __name__ == '__main__':
    main(sys.argv[1:-1], sys.argv[-1])
