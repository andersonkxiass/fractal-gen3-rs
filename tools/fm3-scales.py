#!/usr/bin/env python3
"""Turns a parameter sweep into the measured scales the parameter table uses.

    fg3 device auto sweep > sweep.json      # load a preset first; nothing is stored
    python3 tools/fm3-scales.py sweep.json tools/fm3-scales.json
    node tools/gen-params.mjs <path-to-mcp-midi-control>

A parameter is kept when every point shows a number with one unit and the
points fit one curve: whole steps (the unit cuts toward zero), a line, or a
log10 curve. Lists, tempo-synced values ("(857 ms)"), values that show no text,
constants and other curves are left to the catalog.
"""
import json, math, re, sys
from collections import Counter

RAW_MAX = 65534
NUMBER = re.compile(r'^\s*([-+]?\d+(?:\.\d+)?)\s*([A-Za-z%]*)\s*$')
UNITS = {'%': 'percent', 'Hz': 'hz', 'dB': 'db', 'ms': 'ms', 'sec': 'seconds', 'ct': 'cents',
         'deg': 'degrees', 'cm': 'centimeters', 'pF': 'picofarad', 'm': 'meters'}


def toward_zero(x):
    return math.trunc(x + 1e-9) if x >= 0 else -math.trunc(-x + 1e-9)


def scale(entry):
    texts = [t for _, t in entry['points']]
    if any(t is None or '(' in t for t in texts):
        return None, 'no text or synced'
    found = [NUMBER.match(t) for t in texts]
    if not all(found):
        return None, 'words'
    values = [float(m.group(1)) for m in found]
    labels = {m.group(2) for m in found}
    if len(labels) != 1:
        return None, 'mixed units'
    label = labels.pop()
    ts = [raw / RAW_MAX for raw, _ in entry['points']]
    lo, hi = values[0], values[-1]
    if lo == hi:
        return None, 'constant'
    line = lambda t: lo + (hi - lo) * t

    def fits(f):
        span = max(abs(lo), abs(hi))
        return all(abs(f(t) - v) <= max(abs(v) * 0.006, span * 0.006, 0.011) for t, v in zip(ts, values))

    stepped, log = False, False
    if all(v == int(v) for v in values) and all(toward_zero(line(t)) == v for t, v in zip(ts, values)):
        stepped = True
    elif fits(line):
        pass
    elif lo > 0 and hi > 0 and fits(lambda t: lo * (hi / lo) ** t):
        log = True
    else:
        return None, 'other curve'
    if label:
        unit = UNITS[label]
    elif entry['catalog_unit'] == 'semitones':
        unit = 'semitones'
    else:
        unit = {(0, 10): 'knob10', (0, 20): 'knob20'}.get((lo, hi), 'plain')
    if unit == 'percent' and lo < 0:
        unit = 'bipolar_percent'
    return dict(block=entry['block'], id=entry['id'], symbol=entry['symbol'], unit=unit,
                min=lo, max=hi, log=log, stepped=stepped), None


def main(src, dest):
    kept, left = [], Counter()
    for entry in json.load(open(src)):
        s, why = scale(entry)
        if s:
            kept.append(s)
        else:
            left[why] += 1
    with open(dest, 'w') as f:
        json.dump(kept, f, separators=(',', ':'))
        f.write('\n')
    print(f'{len(kept)} scales kept; left to the catalog: {dict(left)}')


if __name__ == '__main__':
    main(*sys.argv[1:3])
