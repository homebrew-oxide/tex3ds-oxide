// SPDX-License-Identifier: ImageMagick
// Copyright (c) 1999 ImageMagick Studio LLC

//! The few parts of ImageMagick 7 (Q16 HDRI) that tex3ds needs.
//!
//! Reading, trimming and resizing give the same pixel values as the C library.
//! Embedded color profiles, gamma and orientation tags are ignored, as tex3ds
//! ignores them.

#![forbid(unsafe_code)]

mod bmp;
mod error;
mod read;
mod resize;
mod tga;

use read::scale8;

pub use error::Error;
pub use read::{MAX_SIDE, read};
pub use resize::Filter;

/// The value of a full color channel.
pub const QUANTUM_RANGE: f32 = 65535.0;

/// Differences and divisors below this count as zero.
const EPSILON: f64 = 1.0e-12;
const QUANTUM_SCALE: f64 = 1.0 / QUANTUM_RANGE as f64;

/// Red, green, blue and alpha from 0 to [`QUANTUM_RANGE`]. Resizing can leave
/// values outside of this range.
pub type Pixel = [f32; 4];

/// An RGBA image.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    width: usize,
    height: usize,
    pixels: Vec<Pixel>,
}

impl Image {
    /// A fully transparent image.
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0.0; 4]; width * height],
        }
    }

    /// Takes red, green, blue and alpha with 8 bits each, row by row.
    ///
    /// # Panics
    ///
    /// Panics if the number of pixels is not `width * height`.
    pub fn from_rgba8(width: usize, height: usize, pixels: &[[u8; 4]]) -> Self {
        assert_eq!(pixels.len(), width * height);
        Self::from_pixels(
            width,
            height,
            pixels.iter().map(|pixel| pixel.map(scale8)).collect(),
        )
    }

    fn from_pixels(width: usize, height: usize, pixels: Vec<Pixel>) -> Self {
        debug_assert_eq!(pixels.len(), width * height);
        Self {
            width,
            height,
            pixels,
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// All pixels, row by row.
    pub fn pixels(&self) -> &[Pixel] {
        &self.pixels
    }

    pub fn pixels_mut(&mut self) -> &mut [Pixel] {
        &mut self.pixels
    }

    fn rows(&self) -> impl DoubleEndedIterator<Item = &[Pixel]> {
        self.pixels.chunks_exact(self.width)
    }

    /// Draws `source` over a part of this image that is still transparent.
    /// Fully transparent pixels lose their color.
    ///
    /// # Panics
    ///
    /// Panics if `source` does not fit at this position.
    pub fn paste(&mut self, source: &Self, x: usize, y: usize) {
        for (row, line) in source.rows().enumerate() {
            let start = (y + row) * self.width + x;
            for (to, from) in self.pixels[start..start + source.width]
                .iter_mut()
                .zip(line)
            {
                *to = if from[3] == 0.0 { [0.0; 4] } else { *from };
            }
        }
    }

    /// Copies a part of this image.
    ///
    /// # Panics
    ///
    /// Panics if the part is not inside of the image.
    pub fn crop(&self, x: usize, y: usize, width: usize, height: usize) -> Self {
        let rows = self.rows().skip(y).take(height);
        Self::from_pixels(
            width,
            height,
            rows.flat_map(|row| &row[x..x + width]).copied().collect(),
        )
    }

    /// Mirrors the image from top to bottom.
    pub fn flip(&mut self) {
        self.pixels = self.rows().rev().flatten().copied().collect();
    }

    /// Mirrors the image from left to right.
    pub fn flop(&mut self) {
        self.pixels
            .chunks_exact_mut(self.width)
            .for_each(<[Pixel]>::reverse);
    }

    /// Turns the image to the left by a quarter.
    pub fn rotate_left(&self) -> Self {
        let columns = (0..self.width).rev();
        let pixels = columns
            .flat_map(|x| self.rows().map(move |row| row[x]))
            .collect();
        Self::from_pixels(self.height, self.width, pixels)
    }

    /// Removes the edges that have the color of the corners. Gives `None` if
    /// nothing would be left.
    pub fn trim(&self) -> Option<Self> {
        let (columns, rows) = (self.width as i64, self.height as i64);
        let last = self.pixels.len() - 1;
        let corners =
            [0, self.width - 1, last + 1 - self.width, last].map(|index| self.pixels[index]);
        let (mut left, mut top, mut right, mut bottom) = (columns, rows, 0, 0);
        for (y, row) in (0..).zip(self.rows()) {
            // A row only moves the bounds of the rows before it when it is done.
            let mut line = (left, top, right, bottom);
            for (x, pixel) in (0..).zip(row) {
                let differs = |corner: usize| !similar(pixel, &corners[corner]);
                if x < line.0 && differs(0) {
                    line.0 = x;
                }
                if x > line.2 && differs(1) {
                    line.2 = x;
                }
                if y < line.1 && differs(0) {
                    line.1 = y;
                }
                if y > line.3 && differs(2) {
                    line.3 = y;
                }
                if x < line.2 && y > line.3 && differs(3) {
                    (line.2, line.3) = (x, y);
                }
            }
            (left, top) = (left.min(line.0), top.min(line.1));
            (right, bottom) = (right.max(line.2), bottom.max(line.3));
        }
        let (width, height) = (right - left + 1, bottom - top + 1);
        if right == 0 || bottom == 0 || width <= 0 || height <= 0 {
            return None;
        }
        Some(self.crop(left as usize, top as usize, width as usize, height as usize))
    }

    /// Writes the image as a PNG file with 16 bits per channel.
    pub fn to_png(&self) -> Result<Vec<u8>, Error> {
        let mut data = Vec::new();
        let mut encoder = png::Encoder::new(&mut data, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Sixteen);
        let mut writer = encoder.write_header()?;
        let samples = self.pixels.iter().flatten();
        let bytes: Vec<u8> = samples
            .flat_map(|v| ((v + 0.5) as u16).to_be_bytes())
            .collect();
        writer.write_image_data(&bytes)?;
        writer.finish()?;
        Ok(data)
    }
}

/// Whether two colors are the same up to rounding. The color of a transparent
/// pixel does not matter.
fn similar(a: &Pixel, b: &Pixel) -> bool {
    const FUZZ: f64 = std::f64::consts::FRAC_1_SQRT_2 * std::f64::consts::FRAC_1_SQRT_2;

    let alpha = f64::from(a[3] - b[3]);
    let mut distance = alpha * alpha;
    if distance > FUZZ {
        return false;
    }
    let scale = QUANTUM_SCALE * f64::from(a[3]) * (QUANTUM_SCALE * f64::from(b[3]));
    if scale <= EPSILON {
        return true;
    }
    distance *= 3.0;
    (0..3).all(|channel| {
        let difference = f64::from(a[channel] - b[channel]);
        distance += difference * difference * scale;
        distance <= FUZZ * 3.0
    })
}

/// Like `1 / x`, but not infinite.
fn reciprocal(x: f64) -> f64 {
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    if sign * x >= EPSILON {
        1.0 / x
    } else {
        sign / EPSILON
    }
}
