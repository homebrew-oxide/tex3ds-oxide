// SPDX-License-Identifier: ImageMagick
// Copyright (c) 1999 ImageMagick Studio LLC

use crate::read::{check_size, scale8};
use crate::{Error, Image, Pixel, QUANTUM_RANGE, reciprocal};

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], Error> {
        let (head, rest) = self.0.split_at_checked(count).ok_or(Error::Truncated)?;
        self.0 = rest;
        Ok(head)
    }

    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, Error> {
        self.take(2)
            .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
    }
}

fn scale5(value: u16) -> f32 {
    (f64::from(QUANTUM_RANGE) * (f64::from(value & 31) * reciprocal(31.0))) as f32
}

/// Reads a color of 8, 16, 24 or 32 bits. The top bit of 16 bits is alpha if
/// `alpha` is set.
fn color(bytes: &[u8], alpha: bool) -> Pixel {
    match *bytes {
        [gray] => [scale8(gray), scale8(gray), scale8(gray), QUANTUM_RANGE],
        [low, high] => {
            let value = u16::from_le_bytes([low, high]);
            let opaque = !alpha || value & 0x8000 != 0;
            let a = if opaque { QUANTUM_RANGE } else { 0.0 };
            [scale5(value >> 10), scale5(value >> 5), scale5(value), a]
        }
        [b, g, r] => [scale8(r), scale8(g), scale8(b), QUANTUM_RANGE],
        _ => [
            scale8(bytes[2]),
            scale8(bytes[1]),
            scale8(bytes[0]),
            scale8(bytes[3]),
        ],
    }
}

fn size(bits: u8) -> Result<usize, Error> {
    match bits {
        8 => Ok(1),
        15 | 16 => Ok(2),
        24 => Ok(3),
        32 => Ok(4),
        _ => Err(Error::Damaged("the TGA header makes no sense")),
    }
}

pub fn read(data: &[u8]) -> Result<Image, Error> {
    let mut data = Bytes(data);
    let id_length = data.u8()?;
    let has_palette = data.u8()? != 0;
    let kind = data.u8()?;
    let first = usize::from(data.u16()?);
    let length = usize::from(data.u16()?);
    let entry_bits = data.u8()?;
    data.take(4)?;
    let (width, height) = (usize::from(data.u16()?), usize::from(data.u16()?));
    let bits = data.u8()?;
    let attributes = data.u8()?;
    let (packed, kind) = (kind & 8 != 0, kind & !8);
    let indexed = kind == 1;
    if attributes & 0xC0 != 0 {
        return Err(Error::Unsupported("interleaved rows in a TGA file"));
    }
    if !(1..=3).contains(&kind) || (indexed && !has_palette) || (indexed && bits != 8) {
        return Err(Error::Damaged("the TGA header makes no sense"));
    }
    let size_of_pixel = size(bits)?;
    check_size(width, height)?;
    data.take(id_length.into())?;

    let palette = if has_palette {
        let size = size(entry_bits)?;
        let entries = data.take(length * size)?.chunks_exact(size);
        let mut palette = vec![[0.0, 0.0, 0.0, QUANTUM_RANGE]; first];
        palette.extend(entries.map(|entry| color(entry, false)));
        palette
    } else {
        Vec::new()
    };
    let has_alpha = kind != 3 && attributes & 15 != 0;
    let texel = |data: &mut Bytes<'_>| -> Result<Pixel, Error> {
        let bytes = data.take(size_of_pixel)?;
        let mut pixel = color(bytes, has_alpha);
        if indexed {
            let entry = palette.get(usize::from(bytes[0]));
            pixel = *entry.ok_or(Error::Damaged("a pixel is not in the palette"))?;
        } else if kind == 3 {
            pixel[3] = QUANTUM_RANGE;
        }
        Ok(pixel)
    };

    let count = width * height;
    let mut pixels: Vec<Pixel> = Vec::new();
    while pixels.len() < count {
        let left = count - pixels.len();
        if !packed {
            pixels.push(texel(&mut data)?);
            continue;
        }
        let head = data.u8()?;
        let run = left.min(usize::from(head & 127) + 1);
        if head & 128 != 0 {
            let pixel = texel(&mut data)?;
            pixels.extend(std::iter::repeat_n(pixel, run));
        } else {
            for _ in 0..run {
                pixels.push(texel(&mut data)?);
            }
        }
    }
    Ok(Image::from_pixels(width, height, pixels))
}
