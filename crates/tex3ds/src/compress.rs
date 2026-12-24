// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2017-2022 Michael Theall (mtheall)

//! The compression formats that the console can unpack.
//!
//! All of them start with one byte for the type and three bytes for the size
//! of the unpacked data, and are padded to four bytes.

pub use crate::huffman::huffman;

/// How far a match can be away.
const WINDOW: usize = 4096;
/// Shorter matches are not worth it.
const MIN_MATCH: usize = 3;

/// How to compress the data of a texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compression {
    /// The smallest result of all others.
    Auto,
    None,
    Lz10,
    Lz11,
    Huffman,
    Rle,
}

impl Compression {
    /// Compresses `data`. Also names the method that was used.
    pub fn compress(self, data: &[u8]) -> (&'static str, Vec<u8>) {
        match self {
            Self::None => ("none", none(data)),
            Self::Lz10 => ("lzss", lz10(data)),
            Self::Lz11 => ("lz11", lz11(data)),
            Self::Huffman => ("huff", huffman(data)),
            Self::Rle => ("rle", rle(data)),
            Self::Auto => [Self::None, Self::Lz10, Self::Lz11, Self::Huffman, Self::Rle]
                .map(|method| method.compress(data))
                .into_iter()
                .min_by_key(|(_, packed)| packed.len())
                .expect("there are five methods"),
        }
    }
}

pub(crate) fn header(kind: u8, size: usize) -> Vec<u8> {
    let [a, b, c, d] = (size as u32).to_le_bytes();
    if d == 0 {
        vec![kind, a, b, c]
    } else {
        vec![kind | 0x80, a, b, c, d, 0, 0, 0]
    }
}

pub(crate) fn pad(mut out: Vec<u8>) -> Vec<u8> {
    out.resize(out.len().next_multiple_of(4), 0);
    out
}

/// Stores the data with a header only.
pub fn none(data: &[u8]) -> Vec<u8> {
    let mut out = header(0x00, data.len());
    out.extend_from_slice(data);
    pad(out)
}

/// Run-length encoding.
pub fn rle(data: &[u8]) -> Vec<u8> {
    const MAX_RUN: usize = 130;
    const MAX_COPY: usize = 128;

    let mut out = header(0x30, data.len());
    let copy = |out: &mut Vec<u8>, bytes: &[u8]| {
        if !bytes.is_empty() {
            out.push(bytes.len() as u8 - 1);
            out.extend_from_slice(bytes);
        }
    };
    let (mut saved, mut at) = (0, 0);
    while at < data.len() {
        let same = data[at..]
            .iter()
            .take(MAX_RUN)
            .take_while(|&&byte| byte == data[at]);
        let run = same.count();
        if run < MIN_MATCH {
            at += 1;
            if at - saved == MAX_COPY {
                copy(&mut out, &data[saved..at]);
                saved = at;
            }
        } else {
            copy(&mut out, &data[saved..at]);
            out.extend([0x80 | (run - MIN_MATCH) as u8, data[at]]);
            at += run;
            saved = at;
        }
    }
    copy(&mut out, &data[saved..]);
    pad(out)
}

/// Finds repeated data.
struct Matcher<'a> {
    data: &'a [u8],
    max_length: usize,
    /// For every position the last one before it that may start with the same
    /// three bytes, or `u32::MAX`.
    previous: Vec<u32>,
}

impl<'a> Matcher<'a> {
    fn new(data: &'a [u8], max_length: usize) -> Self {
        let mut last = vec![u32::MAX; 1 << 16];
        let previous = data.windows(MIN_MATCH).enumerate().map(|(at, bytes)| {
            let key = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0]);
            let slot = key.wrapping_mul(0x9E37_79B1) >> 16;
            std::mem::replace(&mut last[slot as usize], at as u32)
        });
        Self {
            data,
            max_length,
            previous: previous.collect(),
        }
    }

    /// The position and length of the longest match, the farthest one if there
    /// are more. The length is 1 if there is no match worth it.
    fn find(&self, at: usize) -> (usize, usize) {
        let rest = &self.data[at.min(self.data.len())..];
        let rest = &rest[..rest.len().min(self.max_length)];
        let mut best = (at, 1);
        if rest.len() < MIN_MATCH {
            return best;
        }
        let mut length = MIN_MATCH;
        let mut from = self.previous[at] as usize;
        while from != u32::MAX as usize && at - from <= WINDOW {
            let other = &self.data[from..];
            if other[..length] == rest[..length] {
                let more = rest[length..].iter().zip(&other[length..]);
                length += more.take_while(|(a, b)| a == b).count();
                best = (from, length);
                if length == rest.len() {
                    break;
                }
            }
            from = self.previous[from] as usize;
        }
        best
    }
}

/// LZSS compression with matches of up to 18 bytes.
pub fn lz10(data: &[u8]) -> Vec<u8> {
    lz(data, 0x10, 18, |out, length, distance| {
        out.push(((length - 3) << 4 | distance >> 8) as u8);
        out.push(distance as u8);
    })
}

/// LZ11 compression with matches of up to 65808 bytes.
pub fn lz11(data: &[u8]) -> Vec<u8> {
    lz(data, 0x11, 65808, |out, length, distance| {
        let last = |length: usize| [(length << 4 | distance >> 8) as u8, distance as u8];
        if length <= 0x10 {
            out.extend(last(length - 1));
        } else if length <= 0x110 {
            let length = length - 0x11;
            out.push((length >> 4) as u8);
            out.extend(last(length));
        } else {
            let length = length - 0x111;
            out.extend([(0x10 | length >> 12) as u8, (length >> 4) as u8]);
            out.extend(last(length));
        }
    })
}

fn lz(
    data: &[u8],
    kind: u8,
    max_length: usize,
    push_match: impl Fn(&mut Vec<u8>, usize, usize),
) -> Vec<u8> {
    let matcher = Matcher::new(data, max_length);
    let mut out = header(kind, data.len());
    let mut flags = out.len();
    out.push(0);
    let (mut at, mut bit) = (0, 7);
    while at < data.len() {
        let (from, mut length) = matcher.find(at);
        if length >= MIN_MATCH && at + length < data.len() {
            // A plain byte now can allow a longer match for the next one.
            let skipped = matcher.find(at + 1).1;
            let next = matcher.find(at + length).1;
            if length + next <= skipped + 1 {
                length = 1;
            }
        }
        if length < MIN_MATCH {
            out.push(data[at]);
        } else {
            out[flags] |= 1 << bit;
            push_match(&mut out, length, at - from - 1);
        }
        at += length;
        if bit > 0 {
            bit -= 1;
        } else if at < data.len() {
            bit = 7;
            flags = out.len();
            out.push(0);
        }
    }
    pad(out)
}
