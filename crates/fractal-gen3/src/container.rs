//! The gen-3 preset dump container.
//!
//! A stored preset travels as SysEx frames:
//!
//! ```text
//! header  13 B    F0 00 01 74 <model> 77 <5 payload bytes> <cs> F7
//! chunk   3082 B  F0 00 01 74 <model> 78 <2 discriminator + 3072 packed> <cs> F7   (N times)
//! footer  11 B    F0 00 01 74 <model> 79 <3 payload bytes> <cs> F7
//! ```
//!
//! `cs` is the XOR of every byte before it, masked to 7 bits. The chunk bodies,
//! concatenated, pack 16-bit words three bytes per word (7 + 7 + 2 bits, least
//! significant first). Those words form the *raw patch*:
//!
//! ```text
//! 0x04  u16  CRC-16/CCITT (init 0xAA55) over the raw patch with this field zeroed
//! 0x08  32 B preset name, ASCII, NUL/space padded
//! 0x48  u16  decompressed body size
//! 0x4A  u16  compressed body size
//! 0x4C  ...  Huffman bitstream: the code tree in pre-order, then the symbols
//! ```
//!
//! The footer payload is the XOR of all little-endian words of the raw patch,
//! packed into three 7-bit bytes.

use crate::error::Error;

pub const SYSEX_START: u8 = 0xF0;
pub const SYSEX_END: u8 = 0xF7;
pub const MANUFACTURER: [u8; 3] = [0x00, 0x01, 0x74];

pub const FUNC_HEADER: u8 = 0x77;
pub const FUNC_CHUNK: u8 = 0x78;
pub const FUNC_FOOTER: u8 = 0x79;

pub const HEADER_LEN: usize = 13;
pub const CHUNK_LEN: usize = 3082;
pub const FOOTER_LEN: usize = 11;
const ENVELOPE_OVERHEAD: usize = 8;
pub const HEADER_PAYLOAD_LEN: usize = HEADER_LEN - ENVELOPE_OVERHEAD;
pub const CHUNK_PAYLOAD_LEN: usize = CHUNK_LEN - ENVELOPE_OVERHEAD;
pub const FOOTER_PAYLOAD_LEN: usize = FOOTER_LEN - ENVELOPE_OVERHEAD;
/// Bytes of packed words in one chunk payload, after the 2-byte discriminator.
pub const CHUNK_BODY_LEN: usize = CHUNK_PAYLOAD_LEN - 2;

pub const RAW_PATCH_CRC_OFFSET: usize = 0x04;
pub const RAW_PATCH_NAME_OFFSET: usize = 0x08;
pub const RAW_PATCH_NAME_LEN: usize = 32;
pub const RAW_PATCH_DECOMP_SIZE_OFFSET: usize = 0x48;
pub const RAW_PATCH_COMP_SIZE_OFFSET: usize = 0x4A;
pub const RAW_PATCH_BODY_OFFSET: usize = 0x4C;
pub const CRC_INIT: u16 = 0xAA55;

/// One preset dump split into its frame payloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetDump {
    /// The model byte shared by every frame (0x10 Axe-Fx III, 0x11 FM3, 0x12 FM9).
    pub model_id: u8,
    /// Header payload. Bytes 1..2 of it hold the target slot as two septets;
    /// see [`PresetDump::target`].
    pub header_payload: [u8; HEADER_PAYLOAD_LEN],
    /// Chunk payloads, each a 2-byte discriminator followed by packed words.
    pub chunk_payloads: Vec<[u8; CHUNK_PAYLOAD_LEN]>,
    /// Footer payload: the packed XOR of the raw patch words.
    pub footer_payload: [u8; FOOTER_PAYLOAD_LEN],
}

/// Where a dump is written when sent to the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The working buffer (header bytes `7F 00`); nothing is stored.
    EditBuffer,
    /// A stored preset slot, 0-based as on the device screen.
    Slot(u16),
}

struct Frame<'a> {
    func: u8,
    len: usize,
    payload: &'a [u8],
}

fn read_frame(bytes: &[u8], offset: usize, model_id: u8) -> Result<Frame<'_>, Error> {
    let at = |i: usize| bytes.get(offset + i).copied();
    if at(0) != Some(SYSEX_START) {
        return Err(Error::Framing {
            offset,
            reason: "expected F0",
        });
    }
    if (0..3).any(|i| at(1 + i) != Some(MANUFACTURER[i])) {
        return Err(Error::Framing {
            offset,
            reason: "not a Fractal Audio frame",
        });
    }
    if at(4) != Some(model_id) {
        return Err(Error::Framing {
            offset,
            reason: "model byte differs from the header",
        });
    }
    let end = bytes[offset..]
        .iter()
        .skip(6)
        .position(|&b| b == SYSEX_END)
        .map(|p| offset + 6 + p)
        .ok_or(Error::Framing {
            offset,
            reason: "no F7 terminator",
        })?;
    let cs_index = end - 1;
    let expected = checksum(&bytes[offset..cs_index]);
    if bytes[cs_index] != expected {
        return Err(Error::Checksum {
            offset: cs_index,
            expected,
            found: bytes[cs_index],
        });
    }
    Ok(Frame {
        func: bytes[offset + 5],
        len: end - offset + 1,
        payload: &bytes[offset + 6..cs_index],
    })
}

fn expect_len(frame: &Frame<'_>, offset: usize, expected: usize) -> Result<(), Error> {
    if frame.len != expected {
        return Err(Error::FrameLength {
            offset,
            expected,
            found: frame.len,
        });
    }
    Ok(())
}

/// The frame checksum: XOR of all bytes, masked to 7 bits.
pub fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |acc, b| acc ^ b) & 0x7F
}

impl PresetDump {
    /// Parses one dump starting at `offset`. Returns the dump and its length in bytes.
    ///
    /// With `expected_model` set, every frame must carry that model byte;
    /// otherwise the header's model byte is used.
    pub fn parse_at(
        bytes: &[u8],
        offset: usize,
        expected_model: Option<u8>,
    ) -> Result<(Self, usize), Error> {
        if offset + HEADER_LEN > bytes.len() {
            return Err(Error::Truncated { offset });
        }
        let model_id = expected_model.unwrap_or(bytes[offset + 4]);

        let header = read_frame(bytes, offset, model_id)?;
        if header.func != FUNC_HEADER {
            return Err(Error::Framing {
                offset,
                reason: "first frame is not a preset header (0x77)",
            });
        }
        expect_len(&header, offset, HEADER_LEN)?;
        let header_payload: [u8; HEADER_PAYLOAD_LEN] =
            header.payload.try_into().expect("length checked");

        let mut chunk_payloads = Vec::new();
        let mut cursor = offset + header.len;
        loop {
            if cursor + 6 > bytes.len() {
                return Err(Error::Truncated { offset: cursor });
            }
            if bytes[cursor + 5] == FUNC_FOOTER {
                break;
            }
            let chunk = read_frame(bytes, cursor, model_id)?;
            if chunk.func != FUNC_CHUNK {
                return Err(Error::Framing {
                    offset: cursor,
                    reason: "expected a preset chunk (0x78)",
                });
            }
            expect_len(&chunk, cursor, CHUNK_LEN)?;
            chunk_payloads.push(chunk.payload.try_into().expect("length checked"));
            cursor += chunk.len;
        }
        if chunk_payloads.is_empty() {
            return Err(Error::Framing {
                offset,
                reason: "no chunk frames between header and footer",
            });
        }

        let footer = read_frame(bytes, cursor, model_id)?;
        expect_len(&footer, cursor, FOOTER_LEN)?;
        let footer_payload: [u8; FOOTER_PAYLOAD_LEN] =
            footer.payload.try_into().expect("length checked");
        cursor += footer.len;

        Ok((
            PresetDump {
                model_id,
                header_payload,
                chunk_payloads,
                footer_payload,
            },
            cursor - offset,
        ))
    }

    /// Parses a buffer holding exactly one dump.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let (dump, len) = Self::parse_at(bytes, 0, None)?;
        if len != bytes.len() {
            return Err(Error::Framing {
                offset: len,
                reason: "trailing bytes after the footer",
            });
        }
        Ok(dump)
    }

    /// Parses back-to-back dumps, as in a bank file.
    pub fn parse_bank(bytes: &[u8]) -> Result<Vec<Self>, Error> {
        let mut out = Vec::new();
        let mut cursor = 0;
        while cursor < bytes.len() {
            let (dump, len) = Self::parse_at(bytes, cursor, None)?;
            out.push(dump);
            cursor += len;
        }
        Ok(out)
    }

    /// Serializes the dump to SysEx bytes. A parsed dump serializes to its input exactly.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out =
            Vec::with_capacity(HEADER_LEN + CHUNK_LEN * self.chunk_payloads.len() + FOOTER_LEN);
        push_frame(&mut out, self.model_id, FUNC_HEADER, &self.header_payload);
        for chunk in &self.chunk_payloads {
            push_frame(&mut out, self.model_id, FUNC_CHUNK, chunk);
        }
        push_frame(&mut out, self.model_id, FUNC_FOOTER, &self.footer_payload);
        out
    }

    /// The slot this dump is written to when sent to the device.
    pub fn target(&self) -> Target {
        let (hi, lo) = (self.header_payload[0], self.header_payload[1]);
        if hi == 0x7F && lo == 0x00 {
            Target::EditBuffer
        } else {
            Target::Slot(((hi as u16) << 7) | lo as u16)
        }
    }

    /// Changes where the dump is written. Frame checksums are recomputed by [`PresetDump::to_bytes`].
    pub fn set_target(&mut self, target: Target) {
        let (hi, lo) = match target {
            Target::EditBuffer => (0x7F, 0x00),
            Target::Slot(slot) => (((slot >> 7) & 0x7F) as u8, (slot & 0x7F) as u8),
        };
        self.header_payload[0] = hi;
        self.header_payload[1] = lo;
    }

    /// Unpacks the chunk bodies into the raw patch (little-endian words).
    pub fn raw_patch(&self) -> Vec<u8> {
        let mut packed = Vec::with_capacity(self.chunk_payloads.len() * CHUNK_BODY_LEN);
        for chunk in &self.chunk_payloads {
            packed.extend_from_slice(&chunk[2..]);
        }
        decode_3to16(&packed)
    }

    /// Replaces the raw patch, keeping each chunk's discriminator, and recomputes the footer.
    /// The raw patch must have the same size as the one it replaces.
    pub fn set_raw_patch(&mut self, raw_patch: &[u8]) -> Result<(), Error> {
        let packed = encode_16to3(raw_patch);
        let expected = self.chunk_payloads.len() * CHUNK_BODY_LEN;
        if packed.len() != expected {
            return Err(Error::Size {
                what: "packed raw patch",
                expected,
                found: packed.len(),
            });
        }
        for (chunk, body) in self
            .chunk_payloads
            .iter_mut()
            .zip(packed.chunks_exact(CHUNK_BODY_LEN))
        {
            chunk[2..].copy_from_slice(body);
        }
        self.footer_payload = encode_footer_xor(raw_patch_xor(raw_patch));
        Ok(())
    }
}

fn push_frame(out: &mut Vec<u8>, model_id: u8, func: u8, payload: &[u8]) {
    let start = out.len();
    out.push(SYSEX_START);
    out.extend_from_slice(&MANUFACTURER);
    out.push(model_id);
    out.push(func);
    out.extend_from_slice(payload);
    let cs = checksum(&out[start..]);
    out.push(cs);
    out.push(SYSEX_END);
}

// ── 3-to-16 packing ────────────────────────────────────────────────────

/// Unpacks 3-byte septet groups into little-endian 16-bit words.
pub fn decode_3to16(packed: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(packed.len() / 3 * 2);
    for g in packed.chunks_exact(3) {
        let v = (g[0] as u32 | (g[1] as u32) << 7 | (g[2] as u32) << 14) as u16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Packs little-endian 16-bit words into 3-byte septet groups.
pub fn encode_16to3(words: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(words.len() / 2 * 3);
    for w in words.chunks_exact(2) {
        let v = u16::from_le_bytes([w[0], w[1]]);
        out.extend_from_slice(&[
            (v & 0x7F) as u8,
            ((v >> 7) & 0x7F) as u8,
            ((v >> 14) & 0x7F) as u8,
        ]);
    }
    out
}

// ── checksums ──────────────────────────────────────────────────────────

/// CRC-16/CCITT (polynomial 0x1021, MSB first).
pub fn crc16_ccitt(data: &[u8], init: u16) -> u16 {
    let mut crc = init;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// The CRC the device checks: over the raw patch with the CRC field zeroed.
pub fn raw_patch_crc(raw_patch: &[u8]) -> u16 {
    let mut tmp = raw_patch.to_vec();
    if tmp.len() >= RAW_PATCH_CRC_OFFSET + 2 {
        tmp[RAW_PATCH_CRC_OFFSET] = 0;
        tmp[RAW_PATCH_CRC_OFFSET + 1] = 0;
    }
    crc16_ccitt(&tmp, CRC_INIT)
}

/// XOR of all little-endian words of the raw patch (the footer value).
pub fn raw_patch_xor(raw_patch: &[u8]) -> u16 {
    raw_patch
        .chunks_exact(2)
        .fold(0, |acc, w| acc ^ u16::from_le_bytes([w[0], w[1]]))
}

/// Packs the footer XOR into its three 7-bit bytes.
pub fn encode_footer_xor(xor: u16) -> [u8; FOOTER_PAYLOAD_LEN] {
    [
        (xor & 0x7F) as u8,
        ((xor >> 7) & 0x7F) as u8,
        ((xor >> 14) & 0x7F) as u8,
    ]
}

// ── raw patch ──────────────────────────────────────────────────────────

/// The raw patch with its decompressed body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawPatch {
    pub bytes: Vec<u8>,
    pub stored_crc: u16,
    pub computed_crc: u16,
    pub decompressed_size: u16,
    pub compressed_size: u16,
    /// The decompressed body. Shorter than `decompressed_size` when the bitstream ends early.
    pub body: Vec<u8>,
}

impl RawPatch {
    pub fn decode(raw_patch: Vec<u8>) -> Result<Self, Error> {
        let stored_crc = u16_at(&raw_patch, RAW_PATCH_CRC_OFFSET);
        let computed_crc = raw_patch_crc(&raw_patch);
        let decompressed_size = u16_at(&raw_patch, RAW_PATCH_DECOMP_SIZE_OFFSET);
        let compressed_size = u16_at(&raw_patch, RAW_PATCH_COMP_SIZE_OFFSET);
        let start = RAW_PATCH_BODY_OFFSET.min(raw_patch.len());
        let end = (RAW_PATCH_BODY_OFFSET + compressed_size as usize).min(raw_patch.len());
        let body = huffman_decompress(&raw_patch[start..end], decompressed_size as usize)?;
        Ok(RawPatch {
            bytes: raw_patch,
            stored_crc,
            computed_crc,
            decompressed_size,
            compressed_size,
            body,
        })
    }

    pub fn crc_valid(&self) -> bool {
        self.stored_crc == self.computed_crc
    }

    /// The preset name stored in the raw patch header.
    pub fn name(&self) -> String {
        ascii_name(&self.bytes, RAW_PATCH_NAME_OFFSET, RAW_PATCH_NAME_LEN)
    }
}

/// Compresses `body` into a copy of `raw_patch`, keeping its header (name included),
/// and recomputes the CRC.
pub fn reencode_raw_patch(raw_patch: &[u8], body: &[u8]) -> Result<Vec<u8>, Error> {
    let comp = huffman_compress(body);
    let room = raw_patch.len().saturating_sub(RAW_PATCH_BODY_OFFSET);
    if comp.len() > room || body.len() > u16::MAX as usize {
        return Err(Error::Size {
            what: "compressed body",
            expected: room,
            found: comp.len(),
        });
    }
    let mut out = raw_patch.to_vec();
    out[RAW_PATCH_DECOMP_SIZE_OFFSET..][..2].copy_from_slice(&(body.len() as u16).to_le_bytes());
    out[RAW_PATCH_COMP_SIZE_OFFSET..][..2].copy_from_slice(&(comp.len() as u16).to_le_bytes());
    out[RAW_PATCH_BODY_OFFSET..].fill(0);
    out[RAW_PATCH_BODY_OFFSET..][..comp.len()].copy_from_slice(&comp);
    let crc = raw_patch_crc(&out);
    out[RAW_PATCH_CRC_OFFSET..][..2].copy_from_slice(&crc.to_le_bytes());
    Ok(out)
}

pub(crate) fn u16_at(data: &[u8], off: usize) -> u16 {
    let lo = data.get(off).copied().unwrap_or(0);
    let hi = data.get(off + 1).copied().unwrap_or(0);
    u16::from_le_bytes([lo, hi])
}

/// Reads up to `len` bytes as Latin-1 text, stopping at NUL, with surrounding whitespace trimmed.
pub(crate) fn ascii_name(data: &[u8], start: usize, len: usize) -> String {
    let s: String = data
        .iter()
        .skip(start)
        .take(len)
        .take_while(|&&b| b != 0)
        .map(|&b| b as char)
        .collect();
    // Same set as JavaScript's String.prototype.trim over Latin-1.
    s.trim_matches(|c: char| matches!(c, '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}'))
        .to_string()
}

// ── Huffman ────────────────────────────────────────────────────────────

/// A leaf holds a symbol; an internal node holds the indices of its children.
#[derive(Clone, Copy)]
enum Node {
    Leaf(u8),
    Inner(u32, u32),
}

/// A valid code tree for byte symbols is at most 255 levels deep.
const MAX_TREE_DEPTH: usize = 256;

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u8,
}

impl BitReader<'_> {
    /// Reads the next bit, most significant first. Past the end it reads zeros.
    fn bit(&mut self) -> u8 {
        let b = self.data.get(self.pos).copied().unwrap_or(0);
        let out = (b >> (7 - self.bit)) & 1;
        self.bit += 1;
        if self.bit == 8 {
            self.bit = 0;
            self.pos += 1;
        }
        out
    }

    fn byte(&mut self) -> u8 {
        (0..8).fold(0u8, |v, _| (v << 1) | self.bit())
    }

    fn exhausted(&self) -> bool {
        self.pos >= self.data.len()
    }
}

fn read_tree(r: &mut BitReader<'_>, nodes: &mut Vec<Node>, depth: usize) -> Result<u32, Error> {
    if depth > MAX_TREE_DEPTH {
        return Err(Error::Huffman(
            "code tree deeper than any byte alphabet allows",
        ));
    }
    if r.bit() == 1 {
        nodes.push(Node::Leaf(r.byte()));
    } else {
        let left = read_tree(r, nodes, depth + 1)?;
        let right = read_tree(r, nodes, depth + 1)?;
        nodes.push(Node::Inner(left, right));
    }
    Ok(nodes.len() as u32 - 1)
}

/// Decompresses up to `output_size` bytes. Stops early when the bitstream runs out.
pub fn huffman_decompress(data: &[u8], output_size: usize) -> Result<Vec<u8>, Error> {
    if output_size == 0 {
        return Ok(Vec::new()); // an empty body is stored as an empty stream, with no tree
    }
    let mut r = BitReader {
        data,
        pos: 0,
        bit: 0,
    };
    let mut nodes = Vec::new();
    let root = read_tree(&mut r, &mut nodes, 0)?;
    let mut out = Vec::with_capacity(output_size);
    while out.len() < output_size && !r.exhausted() {
        let mut node = nodes[root as usize];
        loop {
            match node {
                Node::Leaf(v) => {
                    out.push(v);
                    break;
                }
                Node::Inner(left, right) => {
                    node = nodes[if r.bit() == 1 { right } else { left } as usize]
                }
            }
        }
    }
    Ok(out)
}

struct BitWriter {
    bytes: Vec<u8>,
    cur: u8,
    nbits: u8,
}

impl BitWriter {
    fn bit(&mut self, bit: u8) {
        self.cur = (self.cur << 1) | (bit & 1);
        self.nbits += 1;
        if self.nbits == 8 {
            self.bytes.push(self.cur);
            self.cur = 0;
            self.nbits = 0;
        }
    }

    fn byte(&mut self, v: u8) {
        for i in (0..8).rev() {
            self.bit((v >> i) & 1);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 {
            self.bytes.push(self.cur << (8 - self.nbits));
        }
        self.bytes
    }
}

/// Compresses `data` with a code tree built from its byte frequencies.
///
/// Ties are broken by first appearance, then by creation order, so the output
/// is deterministic and identical to the TypeScript implementation.
pub fn huffman_compress(data: &[u8]) -> Vec<u8> {
    if data.is_empty() {
        return Vec::new();
    }
    let mut counts = [0usize; 256];
    let mut first_seen = Vec::new();
    for &b in data {
        if counts[b as usize] == 0 {
            first_seen.push(b);
        }
        counts[b as usize] += 1;
    }

    let mut nodes: Vec<Node> = Vec::new();
    // (node index, count, order)
    let mut pool: Vec<(u32, usize, usize)> = Vec::new();
    for (order, &sym) in first_seen.iter().enumerate() {
        nodes.push(Node::Leaf(sym));
        pool.push((nodes.len() as u32 - 1, counts[sym as usize], order));
    }
    let mut next_order = pool.len();
    let root = if pool.len() == 1 {
        let Node::Leaf(only) = nodes[0] else {
            unreachable!()
        };
        nodes.push(Node::Leaf(only.wrapping_add(1)));
        nodes.push(Node::Inner(0, 1));
        2
    } else {
        while pool.len() > 1 {
            pool.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.cmp(&b.2)));
            let a = pool.remove(0);
            let b = pool.remove(0);
            nodes.push(Node::Inner(a.0, b.0));
            pool.push((nodes.len() as u32 - 1, a.1 + b.1, next_order));
            next_order += 1;
        }
        pool[0].0
    };

    let mut w = BitWriter {
        bytes: Vec::new(),
        cur: 0,
        nbits: 0,
    };
    write_tree(&nodes, root, &mut w);
    let mut codes: Vec<Vec<u8>> = vec![Vec::new(); 256];
    build_codes(&nodes, root, &mut Vec::new(), &mut codes);
    for &b in data {
        for &bit in &codes[b as usize] {
            w.bit(bit);
        }
    }
    w.finish()
}

fn write_tree(nodes: &[Node], idx: u32, w: &mut BitWriter) {
    match nodes[idx as usize] {
        Node::Leaf(v) => {
            w.bit(1);
            w.byte(v);
        }
        Node::Inner(l, r) => {
            w.bit(0);
            write_tree(nodes, l, w);
            write_tree(nodes, r, w);
        }
    }
}

fn build_codes(nodes: &[Node], idx: u32, prefix: &mut Vec<u8>, codes: &mut [Vec<u8>]) {
    match nodes[idx as usize] {
        Node::Leaf(v) => {
            codes[v as usize] = if prefix.is_empty() {
                vec![0]
            } else {
                prefix.clone()
            }
        }
        Node::Inner(l, r) => {
            prefix.push(0);
            build_codes(nodes, l, prefix, codes);
            prefix.pop();
            prefix.push(1);
            build_codes(nodes, r, prefix, codes);
            prefix.pop();
        }
    }
}
