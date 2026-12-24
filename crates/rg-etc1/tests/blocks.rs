// SPDX-License-Identifier: Zlib
// Copyright (c) 2012 Rich Geldreich

use rg_etc1::{Quality, Rgb, pack_block, unpack_block};

fn block(pixel: impl Fn(i32, i32) -> [i32; 3]) -> [Rgb; 16] {
    std::array::from_fn(|i| pixel(i as i32 % 4, i as i32 / 4).map(|value| value as u8))
}

/// The expected blocks were made by the original.
#[test]
fn packs_like_the_original() {
    let gradient = block(|x, y| [x * 60 + 10, y * 60 + 10, 200 - (x + y) * 20]);
    let noise = block(|x, y| [(x * 97 + y * 41) * 7, (x * 13 + y * 89) * 5, x * y * 31 + 7]);
    let edge = block(|x, y| {
        if x < 2 {
            [240, 30, 30]
        } else {
            [20, 40, 200 + y * 10]
        }
    });
    for (quality, expected) in [
        (
            Quality::Low,
            [0x2966974813138181, 0x86A935F1639F0C4D, 0xE1222D0033FF8800],
        ),
        (
            Quality::Medium,
            [0x2966974813138181, 0x86A905F1639F0C4D, 0xE1222C0000FFEE00],
        ),
        (
            Quality::High,
            [0x2966974813138181, 0x86A905F1639F0C4D, 0xE1222C0000FFCC00],
        ),
    ] {
        let blocks = [gradient, noise, edge].map(|pixels| pack_block(&pixels, quality));
        assert_eq!(blocks.map(u64::from_be_bytes), expected, "{quality:?}");
    }
}

#[test]
fn solid_colors_stay_close() {
    for value in 0..=255 {
        let pixels = [[value, 255 - value, value / 2]; 16];
        let unpacked = unpack_block(&pack_block(&pixels, Quality::Medium));
        assert!(unpacked.iter().all(|pixel| pixel == &unpacked[0]));
        let distance = |i: usize| unpacked[0][i].abs_diff(pixels[0][i]);
        assert!(
            (0..3).all(|i| distance(i) <= 8),
            "{:?} {:?}",
            pixels[0],
            unpacked[0]
        );
    }
}

/// Any eight bytes are a block.
#[test]
fn unpacks_everything() {
    for i in 0..=255 {
        for at in 0..8 {
            let mut block = [0xA5; 8];
            block[at] = i;
            unpack_block(&block);
        }
    }
}
