// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2017-2022 Michael Theall (mtheall)

//! Compares hashes of whole files with the ones that tex3ds 2.3.0 writes for
//! the same images.

use rg_etc1::Quality;
use tex3ds::atlas::Border;
use tex3ds::compress::Compression;
use tex3ds::encode::Format;
use tex3ds::image::{Filter, Image};
use tex3ds::texture::{Cube, FormatChoice, Source, add_edge};

const FORMATS: [(Format, u64); 14] = [
    (Format::Rgba8888, 0x16e8_635f_926a_30c2),
    (Format::Rgb888, 0x0153_11b5_65be_017f),
    (Format::Rgba5551, 0x2000_c5b1_6a4f_5bd2),
    (Format::Rgb565, 0x5df8_2cee_ffba_90c7),
    (Format::Rgba4444, 0x14e0_0928_6687_b11e),
    (Format::La88, 0x2342_506b_6db7_910c),
    (Format::Hilo88, 0xe0ae_8015_a9fa_09d8),
    (Format::L8, 0xd262_c0df_50ac_37a8),
    (Format::A8, 0xb5e0_8044_95b6_acba),
    (Format::La44, 0x0921_966e_aacc_8967),
    (Format::L4, 0xbac9_7e41_be6f_7973),
    (Format::A4, 0x5038_e0aa_094f_7623),
    (Format::Etc1, 0x0cf9_f345_4ef9_66b2),
    (Format::Etc1A4, 0x2997_83dd_fbe4_5d2d),
];

const QUALITIES: [(Quality, u64); 2] = [
    (Quality::Low, 0xb577_3977_97e2_41a8),
    (Quality::High, 0x9718_45ba_02df_71c8),
];

const METHODS: [(Compression, u64); 5] = [
    (Compression::None, 0x1c24_6336_7ef9_33a9),
    (Compression::Lz10, 0x113e_8f3c_86b3_21e7),
    (Compression::Lz11, 0xbfe0_4753_6588_d310),
    (Compression::Huffman, 0x7490_9d65_7fb5_0691),
    (Compression::Rle, 0x9ba0_b50e_f208_5723),
];

const FILTERS: [(Filter, u64); 29] = [
    (Filter::Bartlett, 0xb50d_cb66_c5f8_7286),
    (Filter::Blackman, 0x6cb0_35b4_192c_963e),
    (Filter::Bohman, 0x8b67_142e_168d_fb7b),
    (Filter::Box, 0xbde4_a95b_7845_4ea2),
    (Filter::Catrom, 0xe571_809b_9532_7703),
    (Filter::Cosine, 0xfd11_270f_8521_ef95),
    (Filter::Cubic, 0x5c14_3823_fdd5_2bd5),
    (Filter::Gaussian, 0x6db6_f751_5280_a925),
    (Filter::Hamming, 0x4abc_3223_9071_7945),
    (Filter::Hann, 0xebb8_fd0c_46d5_febf),
    (Filter::Hermite, 0xda2f_86d8_9b32_6112),
    (Filter::Jinc, 0x654d_050f_531c_296e),
    (Filter::Kaiser, 0x8c08_5871_5c3a_7246),
    (Filter::Lagrange, 0x6dbf_23b0_c525_397d),
    (Filter::Lanczos, 0x0d77_b7f1_a571_65b3),
    (Filter::Lanczos2, 0x5d4c_8c50_ca75_f9cb),
    (Filter::Lanczos2Sharp, 0xc20f_3f05_06e7_3408),
    (Filter::LanczosRadius, 0x0d77_b7f1_a571_65b3),
    (Filter::LanczosSharp, 0xfe7e_d02d_e936_9c84),
    (Filter::Mitchell, 0x5d3a_b0a2_579b_1adc),
    (Filter::Parzen, 0xb3a0_c331_a75f_c7a2),
    (Filter::Point, 0x1ed6_ee2d_d480_e69e),
    (Filter::Quadratic, 0x2d74_6c3b_3327_573a),
    (Filter::Robidoux, 0x3fd1_8c64_1d17_7a69),
    (Filter::RobidouxSharp, 0x99eb_0abc_d6b1_fd5c),
    (Filter::Sinc, 0x6e50_e3b7_7607_db52),
    (Filter::Spline, 0x5c14_3823_fdd5_2bd5),
    (Filter::Triangle, 0x0793_ed8b_0403_e74c),
    (Filter::Welch, 0x44aa_c4c9_8a45_befa),
];

const BORDERS: [(Border, u64); 3] = [
    (
        Border {
            transparent: 0,
            edge: 0,
        },
        0x799e_22a4_bd37_010a,
    ),
    (
        Border {
            transparent: 1,
            edge: 0,
        },
        0x1b75_5cf5_abfb_be1f,
    ),
    (
        Border {
            transparent: 0,
            edge: 1,
        },
        0xc00c_fd05_40a7_611e,
    ),
];

const CUBES: [(Cube, u64); 2] = [
    (Cube::Cubemap, 0x0a4e_98eb_e471_a63c),
    (Cube::Skybox, 0x08a8_6544_b24e_d72c),
];

/// A picture with gradients and holes that is different for every `seed`.
fn picture(width: usize, height: usize, seed: usize) -> Image {
    let pixel = |x: usize, y: usize| {
        let alpha = if (x + y).is_multiple_of(5) {
            0
        } else {
            255 - x * 3 % 128
        };
        [x * seed * 7, y * seed * 5, x * y + seed * 31, alpha].map(|value| value as u8)
    };
    image(width, height, pixel)
}

/// The same without holes or strong colors, so that no filter overflows.
fn soft_picture(width: usize, height: usize, seed: usize) -> Image {
    let soft = |value: usize| 96 + value as u8 / 4;
    let pixel = |x, y| {
        [
            soft(x * seed * 7),
            soft(y * seed * 5),
            soft(x * y + seed * 31),
            255,
        ]
    };
    image(width, height, pixel)
}

fn image(width: usize, height: usize, pixel: impl Fn(usize, usize) -> [u8; 4]) -> Image {
    let pixels: Vec<_> = (0..width * height)
        .map(|i| pixel(i % width, i / width))
        .collect();
    Image::from_rgba8(width, height, &pixels)
}

/// FNV-1a.
fn hash(data: &[u8]) -> u64 {
    data.iter().fold(0xCBF2_9CE4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3)
    })
}

fn file(
    source: Source,
    format: Format,
    filter: Option<Filter>,
    quality: Quality,
    compression: Compression,
) -> u64 {
    let texture = source.encode(FormatChoice::Fixed(format), filter, quality);
    let mut file = texture.header();
    file.extend(compression.compress(&texture.data).1);
    hash(&file)
}

const TRANSPARENT: Border = Border {
    transparent: 1,
    edge: 0,
};

#[test]
fn formats() {
    for (format, expected) in FORMATS {
        let source = Source::new(&picture(27, 20, 3), TRANSPARENT).unwrap();
        let actual = file(source, format, None, Quality::Medium, Compression::None);
        assert_eq!(actual, expected, "{format:?}");
    }
}

#[test]
fn etc1_qualities() {
    for (quality, expected) in QUALITIES {
        let source = Source::new(&picture(27, 20, 3), Border::default()).unwrap();
        let actual = file(source, Format::Etc1, None, quality, Compression::None);
        assert_eq!(actual, expected, "{quality:?}");
    }
}

#[test]
fn compression_of_a_trimmed_image() {
    let image = picture(27, 20, 3);
    let image = image.trim().unwrap_or(image);
    for (method, expected) in METHODS {
        let source = Source::new(&image, Border::default()).unwrap();
        let actual = file(source, Format::La88, None, Quality::Medium, method);
        assert_eq!(actual, expected, "{method:?}");
    }
}

#[test]
fn mipmap_filters() {
    for (filter, expected) in FILTERS {
        let source = Source::new(&soft_picture(32, 64, 5), Border::default()).unwrap();
        let actual = file(
            source,
            Format::Rgb888,
            Some(filter),
            Quality::Medium,
            Compression::None,
        );
        assert_eq!(actual, expected, "{filter:?}");
    }
}

/// Equal sizes are packed in the order that the sort of the original leaves.
#[test]
fn atlases() {
    let sizes = [
        (9, 17),
        (17, 9),
        (12, 12),
        (12, 12),
        (30, 5),
        (9, 17),
        (12, 12),
        (5, 5),
        (12, 12),
        (40, 3),
        (9, 17),
        (12, 12),
    ];
    for (border, expected) in BORDERS {
        let images = sizes.iter().zip(1..).map(|(&(width, height), seed)| {
            let image = picture(width, height, seed);
            (
                String::new(),
                if border.edge > 0 {
                    add_edge(&image)
                } else {
                    image
                },
            )
        });
        let source = Source::atlas(images.collect(), border).unwrap();
        let actual = file(
            source,
            Format::Rgba8888,
            None,
            Quality::Medium,
            Compression::None,
        );
        assert_eq!(actual, expected, "{border:?}");
    }
}

#[test]
fn cubes() {
    for (cube, expected) in CUBES {
        let source = Source::cube(&picture(64, 24, 3), cube).unwrap();
        let actual = file(
            source,
            Format::Rgb565,
            None,
            Quality::Medium,
            Compression::None,
        );
        assert_eq!(actual, expected, "{cube:?}");
    }
}
