#!/usr/bin/env node
// Compares this crate with the TypeScript implementation on real preset files.
//
//   cargo build --release
//   node tools/parity.mjs <path-to-mcp-midi-control> <file-or-dir>...
//
// For every .syx file it checks that:
//  - both decoders produce the same preset (deep equality of the JSON), or both reject the file;
//  - the Rust compressor emits the same bytes as the TypeScript one;
//  - the Rust round-trip checks (`fg3 check`) all hold.
// Preset files stay outside the repository: most are copyrighted.

import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, dirname, basename } from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [root, ...inputs] = process.argv.slice(2);
if (!root || inputs.length === 0) {
  console.error('usage: node tools/parity.mjs <path-to-mcp-midi-control> <file-or-dir>...');
  process.exit(2);
}
const dist = join(root, 'packages/fractal-gen3/dist');
const { decodeGen3PresetDump } = await import(pathToFileURL(join(dist, 'presetBody.js')).href);
const { parsePresetDump } = await import(pathToFileURL(join(dist, 'presetDump.js')).href);
const { decodeRawPatch, huffmanCompress } = await import(pathToFileURL(join(dist, 'presetHuffman.js')).href);

const fg3 = join(dirname(fileURLToPath(import.meta.url)), '../target/release/fg3');

function collect(p, out) {
  if (statSync(p).isDirectory()) {
    for (const e of readdirSync(p).sort()) collect(join(p, e), out);
  } else if (p.endsWith('.syx') && !basename(p).startsWith('._')) {
    out.push(p);
  }
  return out;
}

function runFg3(cmd, file) {
  try {
    return JSON.parse(execFileSync(fg3, [cmd, file], { encoding: 'utf8', maxBuffer: 64 << 20 }));
  } catch (e) {
    if (e.stdout) return JSON.parse(e.stdout);
    throw e;
  }
}

function firstDiff(a, b, path = '$') {
  if (isDeepStrictEqual(a, b)) return null;
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) {
    return `${path}: ts=${JSON.stringify(a)} rust=${JSON.stringify(b)}`;
  }
  for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
    const d = firstDiff(a[k], b[k], `${path}.${k}`);
    if (d) return d;
  }
  return `${path}: differs`;
}

const files = inputs.flatMap((p) => collect(p, []));
const CHECKS = ['framing_exact', 'repack_exact', 'footer_matches', 'recompress_roundtrip', 'rebuilt_decodes_same', 'rebuilt_crc_valid'];
let failures = 0;
const stats = { decoded: 0, rejected: 0, deviceStreamSame: 0 };

for (const file of files) {
  const label = file.replace(process.env.HOME, '~');
  const bytes = new Uint8Array(readFileSync(file));
  let ts;
  try {
    ts = JSON.parse(JSON.stringify(decodeGen3PresetDump(bytes)));
  } catch (e) {
    ts = { error: String(e.message ?? e) };
  }
  const rust = runFg3('decode', file);
  const problems = [];

  if ('error' in ts || 'error' in rust) {
    if (!('error' in ts && 'error' in rust)) {
      problems.push(`only one side rejected it: ts=${ts.error ?? 'ok'} rust=${rust.error ?? 'ok'}`);
    } else {
      stats.rejected++;
    }
  } else {
    const d = firstDiff(ts, rust);
    if (d) problems.push(`decode differs at ${d}`);
    const check = runFg3('check', file);
    for (const k of CHECKS) if (check[k] !== true) problems.push(`check ${k} = ${check[k]}`);
    const tsComp = Buffer.from(huffmanCompress(decodeRawPatch(parsePresetDump(bytes).chunkPayloads).body)).toString('hex');
    if (tsComp !== check.recompressed_hex) problems.push('compressor output differs from TypeScript');
    if (check.matches_device_stream) stats.deviceStreamSame++;
    stats.decoded++;
  }

  if (problems.length) {
    failures++;
    console.log(`FAIL ${label}\n  ${problems.join('\n  ')}`);
  } else {
    const kind = 'error' in rust ? `rejected by both (${rust.error})` : `${rust.preset_name} (${rust.blocks?.length ?? 0} blocks)`;
    console.log(`ok   ${label}: ${kind}`);
  }
}

console.log(
  `\n${files.length} files: ${stats.decoded} decoded identically, ${stats.rejected} rejected by both, ` +
    `${failures} failures. Recompressed stream identical to the device's in ${stats.deviceStreamSame}/${stats.decoded}.`,
);
process.exit(failures ? 1 : 0);
