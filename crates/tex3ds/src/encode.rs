// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2017-2022 Michael Theall (mtheall)

//! Turns images into the pixel formats of the PICA200 and back.

use magick_image::{Image, Pixel, QUANTUM_RANGE};
use rg_etc1::{Quality, Rgb, pack_block, unpack_block};
use std::thread;

/// The width and height of a tile. The data of a texture is a list of tiles.
pub const TILE: usize = 8;

/// A pixel format, numbered as in the graphics library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Format {
    Rgba8888 = 0x0,
    Rgb888 = 0x1,
    Rgba5551 = 0x2,
    Rgb565 = 0x3,
    Rgba4444 = 0x4,
    La88 = 0x5,
    Hilo88 = 0x6,
    L8 = 0x7,
    A8 = 0x8,
    La44 = 0x9,
    L4 = 0xA,
    A4 = 0xB,
    Etc1 = 0xC,
    Etc1A4 = 0xD,
}

impl Format {
    pub fn bits_per_pixel(self) -> usize {
        match self {
            Self::Rgba8888 => 32,
            Self::Rgb888 => 24,
            Self::Rgba5551 | Self::Rgb565 | Self::Rgba4444 | Self::La88 | Self::Hilo88 => 16,
            Self::L8 | Self::A8 | Self::La44 | Self::Etc1A4 => 8,
            Self::L4 | Self::A4 | Self::Etc1 => 4,
        }
    }

    fn tile_size(self) -> usize {
        self.bits_per_pixel() * TILE * TILE / 8
    }
}

/// Rounds a color channel down to this many bits.
fn to_bits(value: f32, bits: u32) -> u16 {
    let steps = (1u16 << bits) as f32;
    (steps * value / (QUANTUM_RANGE + 1.0)).clamp(0.0, steps - 1.0) as u16
}

fn from_bits(value: u16, bits: u32) -> f32 {
    f32::from(value) * QUANTUM_RANGE / ((1u16 << bits) - 1) as f32
}

/// The brightness by ITU recommendation BT.709, with the sRGB curve.
fn luminance([r, g, b, _]: &Pixel) -> f32 {
    let linear = |value: &f32| {
        let value = f64::from(*value) / f64::from(QUANTUM_RANGE);
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let sum = 0.212655 * linear(r) + 0.715158 * linear(g) + 0.072187 * linear(b);
    let value = if sum <= 0.0031308 {
        sum * 12.92
    } else {
        1.055 * sum.powf(1.0 / 2.4) - 0.055
    };
    (value.clamp(0.0, 1.0) * f64::from(QUANTUM_RANGE)) as f32
}

/// The place of pixel `index` in a tile. Tiles are stored in Morton order.
fn position(index: usize) -> (usize, usize) {
    let bits = |i: usize| i & 1 | i >> 1 & 2 | i >> 2 & 4;
    (bits(index), bits(index >> 1))
}

/// Whether any pixel has visible alpha at this precision.
pub fn has_alpha(image: &Image, bits: u32) -> bool {
    image
        .pixels()
        .iter()
        .any(|pixel| to_bits(pixel[3], bits) != 0)
}

/// Converts an image. The quality only matters for ETC1.
///
/// # Panics
///
/// Panics if the width or height is not a multiple of [`TILE`].
pub fn encode(image: &Image, format: Format, quality: Quality) -> Vec<u8> {
    let (width, height) = (image.width(), image.height());
    assert!(width.is_multiple_of(TILE) && height.is_multiple_of(TILE));
    let rows = height / TILE;
    let encode_rows = |rows: std::ops::Range<usize>| {
        let mut out = Vec::with_capacity(rows.len() * width / TILE * format.tile_size());
        for y in rows {
            for x in 0..width / TILE {
                let start = (y * width + x) * TILE;
                encode_tile(&image.pixels()[start..], width, format, quality, &mut out);
            }
        }
        out
    };
    let threads = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(rows);
    let encode_rows = &encode_rows;
    thread::scope(|scope| {
        let parts = (0..threads).map(|i| rows * i / threads..rows * (i + 1) / threads);
        let workers: Vec<_> = parts
            .map(|rows| scope.spawn(move || encode_rows(rows)))
            .collect();
        let parts = workers
            .into_iter()
            .map(|worker| worker.join().expect("encoding cannot fail"));
        parts.collect::<Vec<_>>().concat()
    })
}

fn encode_tile(
    pixels: &[Pixel],
    stride: usize,
    format: Format,
    quality: Quality,
    out: &mut Vec<u8>,
) {
    if matches!(format, Format::Etc1 | Format::Etc1A4) {
        for (left, top) in [(0, 0), (4, 0), (0, 4), (4, 4)] {
            let block: [&Pixel; 16] =
                std::array::from_fn(|i| &pixels[(top + i / 4) * stride + left + i % 4]);
            if format == Format::Etc1A4 {
                // Alpha is stored column by column.
                let alpha = |x: usize, y: usize| to_bits(block[y * 4 + x][3], 4) as u8;
                out.extend((0..8).map(|i| {
                    let (x, y) = (i / 2, i % 2 * 2);
                    alpha(x, y) | alpha(x, y + 1) << 4
                }));
            }
            let colors = block.map(|p| [p[0], p[1], p[2]].map(|value| to_bits(value, 8) as u8));
            // The console reads the block as one little endian number.
            out.extend(pack_block(&colors, quality).into_iter().rev());
        }
        return;
    }

    let tile: [&Pixel; TILE * TILE] = std::array::from_fn(|i| {
        let (x, y) = position(i);
        &pixels[y * stride + x]
    });
    let byte = |value| to_bits(value, 8) as u8;
    let nibbles = |values: [f32; 2]| (to_bits(values[0], 4) | to_bits(values[1], 4) << 4) as u8;
    match format {
        Format::Rgba8888 => out.extend(
            tile.iter()
                .flat_map(|&&[r, g, b, a]| [a, b, g, r].map(byte)),
        ),
        Format::Rgb888 => out.extend(tile.iter().flat_map(|&&[r, g, b, _]| [b, g, r].map(byte))),
        Format::Rgba5551 | Format::Rgb565 | Format::Rgba4444 => {
            let widths = layout(format);
            out.extend(tile.iter().flat_map(|pixel| {
                let channels = pixel.iter().zip(widths);
                let value = channels.fold(0u16, |sum, (&v, bits)| match bits {
                    0 => sum,
                    _ => sum << bits | to_bits(v, bits),
                });
                value.to_le_bytes()
            }));
        }
        Format::La88 => out.extend(tile.iter().flat_map(|p| [byte(p[3]), byte(luminance(p))])),
        Format::Hilo88 => out.extend(tile.iter().flat_map(|p| [byte(p[1]), byte(p[0])])),
        Format::L8 => out.extend(tile.iter().map(|p| byte(luminance(p)))),
        Format::A8 => out.extend(tile.iter().map(|p| byte(p[3]))),
        Format::La44 => out.extend(tile.iter().map(|p| nibbles([p[3], luminance(p)]))),
        Format::L4 => {
            let pairs = tile.as_chunks::<2>().0.iter();
            out.extend(pairs.map(|pair| nibbles(pair.map(luminance))));
        }
        Format::A4 => {
            let pairs = tile.as_chunks::<2>().0.iter();
            out.extend(pairs.map(|pair| nibbles(pair.map(|p| p[3]))));
        }
        Format::Etc1 | Format::Etc1A4 => unreachable!("handled above"),
    }
}

/// The bits of red, green, blue and alpha in a format of 16 bits.
fn layout(format: Format) -> [u32; 4] {
    match format {
        Format::Rgba5551 => [5, 5, 5, 1],
        Format::Rgb565 => [5, 6, 5, 0],
        _ => [4; 4],
    }
}

/// Shows what is left of an image in this format. `data` holds at least the
/// data of an image of this size.
///
/// # Panics
///
/// Panics if there is not enough data, or if the width or height is not a
/// multiple of [`TILE`].
pub fn decode(data: &[u8], width: usize, height: usize, format: Format) -> Image {
    assert!(width.is_multiple_of(TILE) && height.is_multiple_of(TILE));
    let mut image = Image::new(width, height);
    let tiles = data.chunks_exact(format.tile_size());
    let starts = (0..height / TILE).flat_map(|y| (0..width / TILE).map(move |x| (x, y)));
    assert!(tiles.len() >= width * height / (TILE * TILE));
    for ((x, y), tile) in starts.zip(tiles) {
        let start = (y * width + x) * TILE;
        decode_tile(tile, &mut image.pixels_mut()[start..], width, format);
    }
    image
}

fn decode_tile(data: &[u8], pixels: &mut [Pixel], stride: usize, format: Format) {
    if matches!(format, Format::Etc1 | Format::Etc1A4) {
        let corners = [(0, 0), (4, 0), (0, 4), (4, 4)];
        for ((left, top), data) in corners.into_iter().zip(data.chunks_exact(data.len() / 4)) {
            let (alpha, block) = data.split_at(data.len() - 8);
            let block: [u8; 8] = std::array::from_fn(|i| block[7 - i]);
            for (i, color) in unpack_block(&block).into_iter().enumerate() {
                let (x, y) = (i % 4, i / 4);
                let alpha = alpha
                    .get(x * 2 + y / 2)
                    .map_or(15, |byte| byte >> (y % 2 * 4) & 15);
                let [r, g, b]: Rgb = color;
                pixels[(top + y) * stride + left + x] = [
                    from_bits(r.into(), 8),
                    from_bits(g.into(), 8),
                    from_bits(b.into(), 8),
                    from_bits(alpha.into(), 4),
                ];
            }
        }
        return;
    }

    let byte = |i: usize| from_bits(data[i].into(), 8);
    let nibble = |i: usize| from_bits(u16::from(data[i / 2] >> (i % 2 * 4) & 15), 4);
    for i in 0..TILE * TILE {
        let (x, y) = position(i);
        pixels[y * stride + x] = match format {
            Format::Rgba8888 => [
                byte(i * 4 + 3),
                byte(i * 4 + 2),
                byte(i * 4 + 1),
                byte(i * 4),
            ],
            Format::Rgb888 => [byte(i * 3 + 2), byte(i * 3 + 1), byte(i * 3), QUANTUM_RANGE],
            Format::Rgba5551 | Format::Rgb565 | Format::Rgba4444 => {
                let mut value = u16::from_le_bytes([data[i * 2], data[i * 2 + 1]]);
                let mut pixel = [QUANTUM_RANGE; 4];
                for (channel, bits) in pixel.iter_mut().zip(layout(format)).rev() {
                    if bits > 0 {
                        *channel = from_bits(value & ((1 << bits) - 1), bits);
                        value >>= bits;
                    }
                }
                pixel
            }
            Format::La88 => {
                let l = byte(i * 2 + 1);
                [l, l, l, byte(i * 2)]
            }
            Format::Hilo88 => [byte(i * 2 + 1), byte(i * 2), 0.0, QUANTUM_RANGE],
            Format::L8 => [byte(i), byte(i), byte(i), QUANTUM_RANGE],
            Format::A8 => [0.0, 0.0, 0.0, byte(i)],
            Format::La44 => {
                let l = nibble(i * 2 + 1);
                [l, l, l, nibble(i * 2)]
            }
            Format::L4 => [nibble(i), nibble(i), nibble(i), QUANTUM_RANGE],
            Format::A4 => [0.0, 0.0, 0.0, nibble(i)],
            Format::Etc1 | Format::Etc1A4 => unreachable!("handled above"),
        };
    }
}
