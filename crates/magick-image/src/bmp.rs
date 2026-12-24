// SPDX-License-Identifier: ImageMagick
// Copyright (c) 1999 ImageMagick Studio LLC

use crate::read::{check_size, scale8};
use crate::{Error, Image, Pixel, QUANTUM_RANGE};

const RGB: u32 = 0;
const RLE8: u32 = 1;
const RLE4: u32 = 2;
const BITFIELDS: u32 = 3;

fn bytes<const N: usize>(data: &[u8], offset: usize) -> Result<[u8; N], Error> {
    data.get(offset..)
        .and_then(|rest| rest.first_chunk())
        .copied()
        .ok_or(Error::Truncated)
}

fn u16_at(data: &[u8], offset: usize) -> Result<u16, Error> {
    bytes(data, offset).map(u16::from_le_bytes)
}

fn u32_at(data: &[u8], offset: usize) -> Result<u32, Error> {
    bytes(data, offset).map(u32::from_le_bytes)
}

/// The bits of one color channel in a pixel.
struct Channel {
    mask: u32,
    shift: u32,
    bits: u32,
}

impl Channel {
    fn new(mask: u32) -> Self {
        let shift = mask.leading_zeros() % 32;
        Self {
            mask,
            shift,
            bits: (mask << shift).leading_ones(),
        }
    }

    /// Moves the channel to the top of 16 bits and repeats it below.
    fn get(&self, pixel: u32, depth: u16, alpha: bool) -> f32 {
        let mut value = ((pixel & self.mask) << self.shift) >> 16;
        if depth == 16 {
            if self.bits == 5 && !alpha {
                value |= (value & 0xE000) >> 5;
            }
            if self.bits == 6 && !alpha {
                value |= (value & 0xC000) >> 6;
            }
            if self.bits <= 8 {
                value |= (value & 0xFF00) >> 8;
            }
        } else if self.bits == 8 {
            value |= value >> 8;
        }
        value as f32
    }
}

pub fn read(data: &[u8]) -> Result<Image, Error> {
    if u32_at(data, 2)? as usize != data.len() {
        return Err(Error::Damaged(
            "the size in the header is not the size of the file",
        ));
    }
    let start = u32_at(data, 10)? as usize;
    let header = u32_at(data, 14)? as usize;
    let (width, height, planes, depth, compression, colors);
    if header == 12 {
        width = i32::from(u16_at(data, 18)? as i16);
        height = i32::from(u16_at(data, 20)? as i16);
        planes = u16_at(data, 22)?;
        depth = u16_at(data, 24)?;
        (compression, colors) = (RGB, 0);
    } else {
        width = u32_at(data, 18)? as i32;
        height = u32_at(data, 22)? as i32;
        planes = u16_at(data, 26)?;
        depth = u16_at(data, 28)?;
        compression = u32_at(data, 30)?;
        colors = if header > 16 { u32_at(data, 46)? } else { 0 };
    }
    if width <= 0 {
        return Err(Error::Damaged("the image is empty"));
    }
    let (columns, rows) = (width as usize, height.unsigned_abs() as usize);
    check_size(columns, rows)?;
    let fits = match compression {
        RGB => matches!(depth, 1 | 4 | 8 | 16 | 24 | 32),
        RLE8 => depth == 8,
        RLE4 => depth == 4,
        BITFIELDS => matches!(depth, 16 | 24 | 32),
        _ => return Err(Error::Unsupported("the compression of this BMP file")),
    };
    if !fits || planes != 1 || (depth < 16 && colors > 1 << depth) {
        return Err(Error::Damaged("the BMP header makes no sense"));
    }

    let raster = data.get(start..).ok_or(Error::Truncated)?;
    let mut image = Image::new(columns, rows);
    if depth < 16 {
        let colors = if colors == 0 {
            1 << depth
        } else {
            colors as usize
        };
        let entry = if header == 12 || header == 64 { 3 } else { 4 };
        let palette = data
            .get(14 + header..)
            .and_then(|rest| rest.get(..entry * colors));
        let palette: Vec<Pixel> = palette
            .ok_or(Error::Truncated)?
            .chunks_exact(entry)
            .map(|c| [scale8(c[2]), scale8(c[1]), scale8(c[0]), QUANTUM_RANGE])
            .collect();
        let indices = if compression == RGB {
            unpack(raster, columns, rows, depth.into())?
        } else {
            decode_runs(raster, columns, rows, compression)?
        };
        for (pixel, index) in image.pixels.iter_mut().zip(indices) {
            let color = palette.get(usize::from(index));
            *pixel = *color.ok_or(Error::Damaged("a pixel is not in the palette"))?;
        }
    } else {
        let stride = (columns * usize::from(depth)).div_ceil(32) * 4;
        let raster = raster.get(..stride * rows).ok_or(Error::Truncated)?;
        read_direct(&mut image, raster, stride, depth, compression, data, header)?;
    }
    // Rows are stored from bottom to top unless the height is negative.
    if height > 0 {
        image.flip();
    }
    Ok(image)
}

fn read_direct(
    image: &mut Image,
    raster: &[u8],
    stride: usize,
    depth: u16,
    compression: u32,
    data: &[u8],
    header: usize,
) -> Result<(), Error> {
    let size = usize::from(depth / 8);
    let texels = raster.chunks_exact(stride).flat_map(|row| {
        row.chunks_exact(size).take(image.width).map(|bytes| {
            bytes
                .iter()
                .rev()
                .fold(0, |texel, &byte| texel << 8 | u32::from(byte))
        })
    });
    let mut masks = [0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0];
    if compression == BITFIELDS && depth != 24 {
        for (i, mask) in masks[..if header > 40 { 4 } else { 3 }]
            .iter_mut()
            .enumerate()
        {
            *mask = u32_at(data, 54 + i * 4)?;
        }
    } else if depth == 16 {
        masks = [0x7C00, 0x03E0, 0x001F, 0];
    } else if depth == 32 && header == 40 && raster.iter().skip(3).step_by(4).any(|&a| a != 0) {
        // The fourth byte is unused by the standard, but some programs store
        // the alpha channel there.
        masks[3] = 0xFF00_0000;
    }
    let channels = masks.map(Channel::new);
    // Masks do not apply to 24 bits.
    let depth = if depth == 24 { 32 } else { depth };
    for (pixel, texel) in image.pixels.iter_mut().zip(texels) {
        *pixel = std::array::from_fn(|i| match &channels[i] {
            Channel { mask: 0, .. } if i == 3 => QUANTUM_RANGE,
            channel => channel.get(texel, depth, i == 3),
        });
    }
    Ok(())
}

/// Gives one byte per pixel.
fn unpack(raster: &[u8], columns: usize, rows: usize, depth: usize) -> Result<Vec<u8>, Error> {
    let stride = (columns * depth).div_ceil(32) * 4;
    let raster = raster.get(..stride * rows).ok_or(Error::Truncated)?;
    let mask = ((1u16 << depth) - 1) as u8;
    let index = |row: &[u8], x: usize| {
        let bit = x * depth;
        row[bit / 8] >> (8 - depth - bit % 8) & mask
    };
    let rows = raster.chunks_exact(stride);
    Ok(rows
        .flat_map(|row| (0..columns).map(move |x| index(row, x)))
        .collect())
}

fn decode_runs(data: &[u8], columns: usize, rows: usize, mode: u32) -> Result<Vec<u8>, Error> {
    let nibble = |byte: u8, i: usize| if i % 2 == 0 { byte >> 4 } else { byte & 15 };
    let mut data = data.iter().copied();
    let mut next = || data.next().ok_or(Error::Truncated);
    let mut pixels = vec![0; columns * rows];
    let (mut x, mut y) = (0, 0);
    while y < rows {
        let count = usize::from(next()?);
        let position = y * columns + x;
        let rest = pixels
            .get_mut(position..)
            .ok_or(Error::Damaged("a run is not in the image"))?;
        if count > 0 {
            let value = next()?;
            let count = count.min(rest.len());
            for (i, pixel) in rest[..count].iter_mut().enumerate() {
                *pixel = if mode == RLE8 {
                    value
                } else {
                    nibble(value, i)
                };
            }
            x += count;
            continue;
        }
        match usize::from(next()?) {
            0 => (x, y) = (0, y + 1),
            1 => break,
            2 => {
                x += usize::from(next()?);
                y += usize::from(next()?);
            }
            count => {
                let count = count.min(rest.len());
                let mut value = 0;
                for (i, pixel) in rest[..count].iter_mut().enumerate() {
                    if mode == RLE8 {
                        *pixel = next()?;
                    } else {
                        if i % 2 == 0 {
                            value = next()?;
                        }
                        *pixel = nibble(value, i);
                    }
                }
                x += count;
                let odd = if mode == RLE8 {
                    count % 2 == 1
                } else {
                    matches!(count % 4, 1 | 2)
                };
                if odd {
                    next()?;
                }
            }
        }
    }
    Ok(pixels)
}
