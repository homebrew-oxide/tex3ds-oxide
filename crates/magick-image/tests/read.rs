// SPDX-License-Identifier: ImageMagick
// Copyright (c) 1999 ImageMagick Studio LLC

use magick_image::{Image, Pixel, read};
use png::{BitDepth, ColorType};

fn png(
    (width, height): (u32, u32),
    color: ColorType,
    depth: BitDepth,
    data: &[u8],
    palette: &[u8],
    transparent: &[u8],
) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(color);
    encoder.set_depth(depth);
    if !palette.is_empty() {
        encoder.set_palette(palette);
    }
    if !transparent.is_empty() {
        encoder.set_trns(transparent);
    }
    encoder
        .write_header()
        .unwrap()
        .write_image_data(data)
        .unwrap();
    file
}

fn pixels(file: &[u8], extension: &str) -> Vec<Pixel> {
    read(file, extension).unwrap().pixels().to_vec()
}

const FULL: f32 = 65535.0;

#[test]
fn png_grayscale() {
    let file = png(
        (4, 1),
        ColorType::Grayscale,
        BitDepth::Two,
        &[0b0001_1011],
        &[],
        &[0, 2],
    );
    let gray = |value: f32, alpha| [value, value, value, alpha];
    let third = FULL / 3.0;
    let expected = [
        gray(0.0, FULL),
        gray(third, FULL),
        gray(third * 2.0, 0.0),
        gray(FULL, FULL),
    ];
    assert_eq!(pixels(&file, ""), expected);

    let data = [0x12, 0x34, 0x80, 0x01];
    let file = png(
        (1, 1),
        ColorType::GrayscaleAlpha,
        BitDepth::Sixteen,
        &data,
        &[],
        &[],
    );
    assert_eq!(pixels(&file, ""), [gray(4660.0, 32769.0)]);
}

#[test]
fn png_colors() {
    let data = [1, 2, 3, 4, 5, 6];
    let file = png(
        (2, 1),
        ColorType::Rgb,
        BitDepth::Eight,
        &data,
        &[],
        &[0, 4, 0, 5, 0, 6],
    );
    let expected = [[257.0, 514.0, 771.0, FULL], [1028.0, 1285.0, 1542.0, 0.0]];
    assert_eq!(pixels(&file, ""), expected);

    let palette = [255, 0, 0, 0, 255, 0];
    let file = png(
        (2, 1),
        ColorType::Indexed,
        BitDepth::Four,
        &[0x10],
        &palette,
        &[128],
    );
    assert_eq!(
        pixels(&file, ""),
        [[0.0, FULL, 0.0, FULL], [FULL, 0.0, 0.0, 32896.0]]
    );
    let file = png(
        (2, 1),
        ColorType::Indexed,
        BitDepth::Four,
        &[0x12],
        &palette,
        &[],
    );
    assert!(read(&file, "").is_err());
}

#[test]
fn png_round_trip() {
    let image = Image::from_rgba8(2, 2, &[[1, 2, 3, 4], [5, 6, 7, 8], [0; 4], [255; 4]]);
    assert_eq!(read(&image.to_png().unwrap(), "").unwrap(), image);
}

fn bmp(width: i32, height: i32, depth: u16, compression: u32, rest: &[u8], offset: u32) -> Vec<u8> {
    let mut file = b"BM".to_vec();
    file.extend((54 + rest.len() as u32).to_le_bytes());
    file.extend([0; 4]);
    file.extend((54 + offset).to_le_bytes());
    file.extend(40u32.to_le_bytes());
    file.extend(width.to_le_bytes());
    file.extend(height.to_le_bytes());
    file.extend([1, 0]);
    file.extend(depth.to_le_bytes());
    file.extend(compression.to_le_bytes());
    file.extend([0; 12]);
    file.extend(if depth < 16 { 2u32 } else { 0 }.to_le_bytes());
    file.extend([0; 4]);
    file.extend(rest);
    file
}

const RED: Pixel = [FULL, 0.0, 0.0, FULL];
const BLUE: Pixel = [0.0, 0.0, FULL, FULL];

#[test]
fn bmp_from_bottom_to_top() {
    let rows = [255, 0, 0, 0, 0, 0, 255, 0];
    assert_eq!(pixels(&bmp(1, 2, 24, 0, &rows, 0), ""), [RED, BLUE]);
    assert_eq!(pixels(&bmp(1, -2, 24, 0, &rows, 0), ""), [BLUE, RED]);
}

#[test]
fn bmp_with_palette() {
    let palette = [255, 0, 0, 0, 0, 0, 255, 0];
    let plain = [&palette[..], &[0b0100_0000, 0, 0, 0]].concat();
    assert_eq!(pixels(&bmp(2, 1, 1, 0, &plain, 8), ""), [BLUE, RED]);
    let packed = [&palette[..], &[2, 1, 0, 3, 0, 1, 0, 0, 0, 1]].concat();
    assert_eq!(
        pixels(&bmp(5, 1, 8, 1, &packed, 8), ""),
        [RED, RED, BLUE, RED, BLUE]
    );
}

#[test]
fn tga_with_runs() {
    let mut file = vec![0, 0, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 1, 0, 24, 0x20];
    file.extend([0x81, 0, 0, 255, 0x00, 255, 0, 0]);
    assert_eq!(pixels(&file, "TGA"), [RED, RED, BLUE]);
    assert!(read(&file, "").is_err());
}

/// No start of a file and no file with a changed byte may cause a panic.
#[test]
fn damaged_files() {
    let palette = [255, 0, 0, 0, 0, 0, 255, 0];
    let packed = [&palette[..], &[2, 1, 0, 3, 0, 1, 0, 0, 0, 1]].concat();
    let mut tga = vec![2, 1, 9, 0, 0, 2, 0, 24, 0, 0, 0, 0, 3, 0, 1, 0, 8, 0];
    tga.extend([9, 9, 1, 2, 3, 4, 5, 6, 0x81, 0, 0, 1]);
    let files = [
        png((4, 4), ColorType::Rgba, BitDepth::Eight, &[7; 64], &[], &[]),
        png(
            (4, 4),
            ColorType::Indexed,
            BitDepth::Two,
            &[0x1B; 4],
            &[1; 12],
            &[5, 6],
        ),
        bmp(5, 1, 8, 1, &packed, 8),
        bmp(2, 2, 32, 0, &[9; 16], 0),
        tga,
    ];
    for file in files {
        assert!(read(&file, "tga").is_ok());
        for end in 0..file.len() {
            let _ = read(&file[..end], "tga");
            for value in [0, 1, 0x7F, 0x80, 0xFF] {
                let mut file = file.clone();
                file[end] = value;
                let _ = read(&file, "tga");
            }
        }
    }
}

#[test]
fn refuses_huge_images() {
    let mut file = vec![
        0, 0, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 24, 0,
    ];
    assert!(matches!(
        read(&file, "tga"),
        Err(magick_image::Error::TooLarge)
    ));
    file[12..16].fill(0);
    assert!(read(&file, "tga").is_err());
}
