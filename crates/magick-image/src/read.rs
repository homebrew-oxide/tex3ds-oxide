// SPDX-License-Identifier: ImageMagick
// Copyright (c) 1999 ImageMagick Studio LLC

use crate::{Error, Image, Pixel, QUANTUM_RANGE, bmp, tga};
use png::{BitDepth, ColorType};
use std::io::Cursor;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::{colorspace::ColorSpace, options::DecoderOptions};

/// The largest width and height that is read. Textures are at most 1024 pixels
/// wide, and a cubemap holds four of them side by side.
pub const MAX_SIDE: usize = 4096;

/// Reads a PNG, JPEG, BMP or TGA file. TGA files have no signature and are
/// found by the file name `extension`.
pub fn read(data: &[u8], extension: &str) -> Result<Image, Error> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(data)
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        jpeg(data)
    } else if data.starts_with(b"BM") {
        bmp::read(data)
    } else if ["tga", "icb", "vda", "vst"]
        .iter()
        .any(|name| extension.eq_ignore_ascii_case(name))
    {
        tga::read(data)
    } else {
        Err(Error::UnknownFormat)
    }
}

/// Checks the size of an image before memory is taken for it.
pub(crate) fn check_size(width: usize, height: usize) -> Result<(), Error> {
    match (width, height) {
        (0, _) | (_, 0) => Err(Error::Damaged("the image is empty")),
        (1..=MAX_SIDE, 1..=MAX_SIDE) => Ok(()),
        _ => Err(Error::TooLarge),
    }
}

/// Scales a value of 8 bits.
pub(crate) fn scale8(value: u8) -> f32 {
    f32::from(value) * 257.0
}

fn png(data: &[u8]) -> Result<Image, Error> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(png::Transformations::IDENTITY);
    let info = decoder.read_header_info()?;
    let (width, height) = (info.width as usize, info.height as usize);
    check_size(width, height)?;
    decoder.set_limits(png::Limits {
        bytes: MAX_SIDE * MAX_SIDE * 8,
    });

    let mut reader = decoder.read_info()?;
    let size = reader.output_buffer_size().ok_or(Error::TooLarge)?;
    let mut bytes = vec![0; size];
    let frame = reader.next_frame(&mut bytes)?;
    let info = reader.info();
    let channels = frame.color_type.samples();
    // The decoder keeps whole bytes for the transparent color.
    let key = info
        .trns
        .as_deref()
        .filter(|_| info.color_type != ColorType::Indexed);
    let key_depth = match frame.bit_depth {
        BitDepth::Sixteen => BitDepth::Sixteen,
        _ => BitDepth::Eight,
    };
    let is_key = |raw: &[u16]| {
        let mut samples = raw.iter().enumerate();
        key.is_some_and(|key| samples.all(|(i, &sample)| sample == png_sample(key, i, key_depth)))
    };

    let mut pixels = Vec::with_capacity(width * height);
    for row in bytes[..frame.buffer_size()].chunks_exact(frame.line_size) {
        for x in 0..width {
            let mut raw = [0; 4];
            for (channel, sample) in raw[..channels].iter_mut().enumerate() {
                *sample = png_sample(row, x * channels + channel, frame.bit_depth);
            }
            let mut pixel = png_pixel(raw, frame.color_type, frame.bit_depth, info)?;
            if is_key(&raw[..channels]) {
                pixel[3] = 0.0;
            }
            pixels.push(pixel);
        }
    }
    Ok(Image::from_pixels(width, height, pixels))
}

/// The sample at `index` in a row, not scaled.
fn png_sample(row: &[u8], index: usize, depth: BitDepth) -> u16 {
    let packed = |bits: usize| {
        let bit = index * bits;
        u16::from(row[bit / 8] >> (8 - bits - bit % 8) & ((1 << bits) - 1))
    };
    match depth {
        BitDepth::One => packed(1),
        BitDepth::Two => packed(2),
        BitDepth::Four => packed(4),
        BitDepth::Eight => row[index].into(),
        BitDepth::Sixteen => u16::from_be_bytes([row[index * 2], row[index * 2 + 1]]),
    }
}

fn png_pixel(
    raw: [u16; 4],
    color: ColorType,
    depth: BitDepth,
    info: &png::Info<'_>,
) -> Result<Pixel, Error> {
    let top = (1u32 << depth as u8) - 1;
    let [a, b, c, d] = raw.map(|sample| f32::from(sample) * (65535 / top) as f32);
    Ok(match color {
        ColorType::Grayscale => [a, a, a, QUANTUM_RANGE],
        ColorType::GrayscaleAlpha => [a, a, a, b],
        ColorType::Rgb => [a, b, c, QUANTUM_RANGE],
        ColorType::Rgba => [a, b, c, d],
        ColorType::Indexed => {
            let index = usize::from(raw[0]);
            let palette = info.palette.as_deref().unwrap_or_default();
            let color = palette.get(index * 3..index * 3 + 3);
            let color = color.ok_or(Error::Damaged("a pixel is not in the palette"))?;
            let alpha = info.trns.as_deref().and_then(|trns| trns.get(index));
            let [r, g, b] = [color[0], color[1], color[2]].map(scale8);
            [r, g, b, alpha.map_or(QUANTUM_RANGE, |&alpha| scale8(alpha))]
        }
    })
}

fn jpeg(data: &[u8]) -> Result<Image, Error> {
    let options = DecoderOptions::default()
        .set_max_width(MAX_SIDE)
        .set_max_height(MAX_SIDE);
    let mut decoder = JpegDecoder::new_with_options(Cursor::new(data), options);
    decoder.decode_headers()?;
    let (width, height) = decoder.dimensions().ok_or(Error::Truncated)?;
    check_size(width, height)?;
    let color = match decoder.input_colorspace() {
        Some(ColorSpace::Luma) => ColorSpace::Luma,
        Some(ColorSpace::YCbCr | ColorSpace::RGB) => ColorSpace::RGB,
        _ => return Err(Error::Unsupported("CMYK colors in a JPEG file")),
    };
    decoder.set_options(options.jpeg_set_out_colorspace(color));
    let bytes = decoder.decode()?;
    let pixels = bytes
        .chunks_exact(color.num_components())
        .map(|sample| match *sample {
            [r, g, b] => [scale8(r), scale8(g), scale8(b), QUANTUM_RANGE],
            _ => [
                scale8(sample[0]),
                scale8(sample[0]),
                scale8(sample[0]),
                QUANTUM_RANGE,
            ],
        });
    Ok(Image::from_pixels(width, height, pixels.collect()))
}
