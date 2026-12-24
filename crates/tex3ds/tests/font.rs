// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2019-2021 Michael Theall (mtheall)
// Copyright (c) 2019-2021 piepie62

//! Makes fonts from a small TrueType font. The hashes are from files that
//! mkbcfnt 2.3.0 writes for the same font.

use std::collections::BTreeSet;
use tex3ds::bcfnt::{self, Filter, Font};
use tex3ds::face::{Error, Face, Glyph};

/// Points in font units, and whether they are on the curve.
type Contour = Vec<(i16, i16, bool)>;

fn polygon(points: &[(i16, i16)]) -> Contour {
    points.iter().map(|&(x, y)| (x, y, true)).collect()
}

fn rectangle(left: i16, bottom: i16, right: i16, top: i16) -> Contour {
    polygon(&[(left, bottom), (left, top), (right, top), (right, bottom)])
}

/// A round shape without any point on its curve.
fn round(x: i16, y: i16, radius: i16) -> Contour {
    let near = radius * 2 / 5;
    let points = [
        (-near, radius),
        (near, radius),
        (radius, near),
        (radius, -near),
        (near, -radius),
        (-near, -radius),
        (-radius, -near),
        (-radius, near),
    ];
    points
        .iter()
        .map(|&(dx, dy)| (x + dx, y + dy, false))
        .collect()
}

fn glyph(contours: &[Contour]) -> Vec<u8> {
    if contours.is_empty() {
        return Vec::new();
    }
    let points: Vec<_> = contours.concat();
    let x = || points.iter().map(|point| point.0);
    let y = || points.iter().map(|point| point.1);
    let mut numbers = vec![
        contours.len() as i16,
        x().min().unwrap(),
        y().min().unwrap(),
        x().max().unwrap(),
        y().max().unwrap(),
    ];
    let mut end = -1;
    for contour in contours {
        end += contour.len() as i16;
        numbers.push(end);
    }
    numbers.push(0);
    let mut data = words(&numbers);
    data.extend(points.iter().map(|point| u8::from(point.2)));
    let differences = |values: Vec<i16>| {
        let before = std::iter::once(0).chain(values.clone());
        let differences: Vec<i16> = values.iter().zip(before).map(|(b, a)| b - a).collect();
        words(&differences)
    };
    data.extend(differences(x().collect()));
    data.extend(differences(y().collect()));
    data.resize(data.len().next_multiple_of(4), 0);
    data
}

fn words(values: &[i16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

fn longs(values: &[usize]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|&v| (v as u32).to_be_bytes())
        .collect()
}

/// A character, its advance and its shape.
type Character = (u16, i16, Vec<Contour>);

type Table = (&'static [u8; 4], Vec<u8>);

/// The tables of a TrueType font. The characters have to ascend. The program
/// is empty or defines functions, for which the font reserves no room.
fn tables(ascender: i16, descender: i16, program: &[u8], characters: &[Character]) -> Vec<Table> {
    let missing = (0, 500, vec![rectangle(50, 0, 450, 700)]);
    let glyphs: Vec<_> = std::iter::once(&missing).chain(characters).collect();
    let count = glyphs.len() as i16;
    let (mut glyf, mut loca, mut hmtx) = (Vec::new(), vec![0], Vec::new());
    for (_, advance, contours) in &glyphs {
        glyf.extend(glyph(contours));
        loca.push(glyf.len());
        let left = contours.iter().flatten().map(|point| point.0).min();
        hmtx.extend([*advance, left.unwrap_or(0)]);
    }

    let segments = characters.len() as i16 + 1;
    let codes: Vec<i16> = characters
        .iter()
        .map(|character| character.0 as i16)
        .chain([-1])
        .collect();
    let mut cmap = vec![0, 1, 3, 1, 0, 12, 4, 16 + 8 * segments, 0];
    cmap.extend([2 * segments, 0, 0, 0]);
    cmap.extend(&codes);
    cmap.push(0);
    cmap.extend(&codes);
    let deltas = (1..)
        .zip(&codes)
        .map(|(index, &code)| if code == -1 { 1 } else { index - code });
    cmap.extend(deltas);
    cmap.extend(vec![0; segments as usize]);

    let mut head = longs(&[0x10000, 0x10000, 0, 0x5F0F_3CF5]);
    head.extend(words(&[0, 1000, 0, 0, 0, 0, 0, 0, 0, 0]));
    head.extend(words(&[-200, -300, 1000, 900, 0, 8, 2, 1, 0]));
    let mut hhea = longs(&[0x10000]);
    hhea.extend(words(&[ascender, descender, 90, 1000]));
    hhea.extend(words(&[0; 11]));
    hhea.extend(words(&[count]));
    let mut maxp = longs(&[0x10000]);
    maxp.extend(words(&[count, 100, 10, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]));

    vec![
        (b"cmap", words(&cmap)),
        (b"fpgm", program.to_vec()),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", words(&hmtx)),
        (b"loca", longs(&loca)),
        (b"maxp", maxp),
    ]
}

fn assemble(tables: &[Table]) -> Vec<u8> {
    let tables = tables.iter().filter(|(_, data)| !data.is_empty());
    let count = tables.clone().count();
    let mut font = longs(&[0x10000]);
    font.extend(words(&[count as i16, 0, 0, 0]));
    let mut offset = 12 + 16 * count;
    for (tag, data) in tables.clone() {
        font.extend(*tag);
        font.extend(longs(&[0, offset, data.len()]));
        offset += data.len().next_multiple_of(4);
    }
    for (_, data) in tables {
        font.extend(data);
        font.resize(font.len().next_multiple_of(4), 0);
    }
    font
}

fn truetype(ascender: i16, descender: i16, program: &[u8], characters: &[Character]) -> Vec<u8> {
    assemble(&tables(ascender, descender, program, characters))
}

fn characters() -> Vec<Character> {
    let mut characters = vec![
        (0x20, 300, vec![]),
        (
            0x3F,
            400,
            vec![rectangle(100, 0, 233, 133), round(200, 500, 180)],
        ),
        (
            0x41,
            700,
            vec![
                polygon(&[(20, 0), (300, 711), (400, 711), (680, 0)]),
                polygon(&[(200, 100), (500, 100), (350, 500)]),
            ],
        ),
    ];
    // A run that is long enough for a map of its own.
    for i in 0..8 {
        let size = 60 * i;
        let shapes = vec![round(260, 100 + size / 2, 110 + size / 2)];
        characters.push((0x61 + i as u16, 540 + size, shapes));
    }
    let hook = vec![
        round(250, 250, 240),
        polygon(&[
            (-90, -250),
            (490, -250),
            (490, 500),
            (400, 500),
            (400, -170),
        ]),
    ];
    characters.push((0x71, 560, hook));
    characters.push((0x3042, 1000, vec![rectangle(33, -50, 966, 850)]));
    characters
}

fn test_font() -> Vec<u8> {
    truetype(820, -260, &[], &characters())
}

/// Has a few characters of the other font and a few new ones.
fn second_font() -> Vec<u8> {
    let shape = |i: i16| vec![rectangle(40, 0, 300 + 20 * i, 600), round(400, 300, 200)];
    let characters: Vec<_> = (0x3F..0x4A)
        .zip(0..)
        .map(|(code, i)| (code, 640, shape(i)))
        .collect();
    truetype(900, -210, &[], &characters)
}

fn everything() -> Filter {
    Filter {
        codes: BTreeSet::new(),
        is_blacklist: true,
    }
}

fn from_face(data: Vec<u8>, points: f64, filter: &Filter) -> Font {
    let mut font = Font::default();
    let face = Face::new(data, points).unwrap();
    assert_eq!(font.add_face(&face, filter), Ok(vec![]));
    font
}

fn write(font: &Font) -> Vec<u8> {
    let mut data = Vec::new();
    font.write(&mut data).unwrap();
    data
}

/// FNV-1a
fn hash(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn half(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}

fn word(data: &[u8], offset: usize) -> usize {
    usize::from(half(data, offset)) | usize::from(half(data, offset + 2)) << 16
}

fn read(data: &[u8]) -> Font {
    Font::read(data).unwrap()
}

fn only(codes: &[u16]) -> Filter {
    Filter {
        codes: codes.iter().copied().collect(),
        is_blacklist: false,
    }
}

#[test]
fn fonts_are_the_same_as_the_original() {
    let functions = [0xB0, 0, 0x2C, 0x2D, 0xB0, 1, 0x2C, 0x2D];
    let programmed = truetype(820, -260, &functions, &characters());
    let cases = [
        (test_font(), 22.0, 0x7cc6_16e0_59ce_0aed),
        (test_font(), 9.7, 0xd365_79de_c220_76af),
        (test_font(), 60.0, 0xda4b_998f_e4ef_e223),
        (second_font(), 22.0, 0xaa6a_2e22_43dd_3ad7),
        (programmed, 22.0, 0x55e6_b396_f970_b34d),
    ];
    for (data, points, expected) in cases {
        let font = write(&from_face(data, points, &everything()));
        assert_eq!(hash(&font), expected, "{points} points");
    }
}

#[test]
fn merged_fonts_are_the_same_as_the_original() {
    let first = from_face(test_font(), 22.0, &everything());
    let face = Face::new(test_font(), 22.0).unwrap();

    let mut faces = from_face(second_font(), 22.0, &everything());
    assert_eq!(faces.add_face(&face, &everything()), Ok(vec![]));
    assert_eq!(faces.len(), 22);
    assert_eq!(hash(&write(&faces)), 0x2035_7577_f228_9a7f);

    let mut files = Font::default();
    files.add_font(read(&write(&first)), &everything()).unwrap();
    assert_eq!(hash(&write(&files)), 0x95ed_dd99_65e9_fce9);
    let small = write(&from_face(second_font(), 9.7, &everything()));
    files.add_font(read(&small), &everything()).unwrap();
    assert_eq!(hash(&write(&files)), 0x3268_f174_01ed_60a7);

    let mut mixed = Font::default();
    mixed.add_font(read(&small), &everything()).unwrap();
    assert_eq!(mixed.add_face(&face, &everything()), Ok(vec![]));
    assert_eq!(hash(&write(&mixed)), 0x9dda_fbc7_923e_6634);
}

#[test]
fn filters_choose_characters() {
    let allowed = only(&[0x41, 0x63, 0x3042, 0x4000]);
    let chosen = from_face(test_font(), 22.0, &allowed);
    assert_eq!(chosen.len(), 3);
    assert_eq!(hash(&write(&chosen)), 0xe055_2264_08ad_bac4);

    let denied = Filter {
        is_blacklist: true,
        ..allowed.clone()
    };
    let rest = from_face(test_font(), 22.0, &denied);
    assert_eq!(rest.len(), 10);
    assert_eq!(hash(&write(&rest)), 0xb91d_62bc_b93e_4a29);

    let mut font = Font::default();
    let all = from_face(test_font(), 22.0, &everything());
    font.add_font(all, &allowed).unwrap();
    assert_eq!(font.len(), 3);
    let none = from_face(test_font(), 22.0, &only(&[]));
    assert!(none.is_empty());
}

/// Fonts from other programs have the last index at the end of the widths,
/// not the number of glyphs.
#[test]
fn reads_the_widths_of_the_last_glyph() {
    let data = write(&from_face(test_font(), 22.0, &everything()));
    let widths = word(&data, 0x28);
    let count = half(&data, widths + 2);
    let mut other = data.clone();
    other[widths + 2..widths + 4].copy_from_slice(&(count - 1).to_le_bytes());
    assert_eq!(write(&read(&other)), write(&read(&data)));
}

/// The original draws the bottom of such glyphs into the next row.
#[test]
fn cells_have_room_for_all_glyphs() {
    let deep = truetype(
        300,
        -20,
        &[],
        &[(0x67, 500, vec![rectangle(0, -300, 400, 300)])],
    );
    let high = truetype(
        900,
        -20,
        &[],
        &[(0x68, 500, vec![rectangle(0, 0, 400, 900)])],
    );
    let mut font = from_face(deep, 30.0, &everything());
    let face = Face::new(high, 30.0).unwrap();
    assert_eq!(font.add_face(&face, &everything()), Ok(vec![]));
    let data = write(&font);
    let [height, ascent] = [data[0x3D], data[0x3E]];
    assert_eq!((height, ascent), (48, 36));
}

#[test]
fn sizes_have_limits() {
    for points in [1e6, 1e300] {
        assert_eq!(Face::new(test_font(), points).err(), Some(Error::Size));
    }
    let face = Face::new(test_font(), 300.0).unwrap();
    let mut font = Font::default();
    let skipped = bcfnt::Skipped {
        code: 0x41,
        error: Error::TooLarge(264, 285),
    };
    let codes = only(&[0x20, 0x41, 0x61]);
    assert_eq!(font.add_face(&face, &codes), Ok(vec![skipped]));
    assert_eq!(font.len(), 2);
}

/// The original reads such bitmaps as if they had a byte for every pixel.
#[test]
fn draws_embedded_bitmaps() {
    let mut index = longs(&[0x20000, 1, 56, 24, 1, 0]);
    index.extend([0; 24]);
    index.extend([0, 1, 0, 2, 16, 16, 1, 1]);
    // Only the first of two glyphs has a bitmap. The end of the last one is
    // missing, as in fonts from Apple.
    index.extend(words(&[1, 2, 0, 8, 3, 6]));
    index.extend(longs(&[4]));
    index.extend(words(&[0, 10]));
    let bitmap = [2, 3, 1, 9, 0, 0, 0, 0, 0b1010_0000, 0b0100_0000];
    let bitmaps = [longs(&[0x20000]), bitmap.to_vec()].concat();

    let square = |code| (code, 500, vec![rectangle(0, 0, 500, 500)]);
    let mut tables = tables(820, -260, &[], &[square(0x41), square(0x42)]);
    tables.push((b"bdat", bitmaps));
    tables.push((b"bloc", index));
    let data = assemble(&tables);

    let draw = |points| {
        let face = Face::new(data.clone(), points).unwrap();
        let glyphs = face
            .characters()
            .map(|(_, glyph)| face.draw(glyph).unwrap());
        (face.metrics().line_height, glyphs.collect::<Vec<_>>())
    };
    // 11.8 points are 15.73 pixels, for which the font has bitmaps with 16.
    let (line_height, glyphs) = draw(11.8);
    assert_eq!(line_height, 19);
    let bitmap = Glyph {
        left: 1,
        top: 9,
        advance: 8,
        width: 3,
        height: 2,
        pixels: vec![255, 0, 255, 0, 255, 0],
    };
    assert_eq!(glyphs[0], bitmap);
    assert_eq!((glyphs[1].width, glyphs[1].height), (8, 8));
    let (_, glyphs) = draw(13.0);
    assert_eq!((glyphs[0].width, glyphs[0].height), (9, 9));
}

/// Such fonts have outlines only as placeholders, or none at all.
#[test]
fn fonts_with_pictures_are_errors() {
    let data = test_font();
    let glyf = data.windows(4).position(|tag| tag == b"glyf").unwrap();
    let mut pictures = data.clone();
    pictures[glyf..glyf + 4].copy_from_slice(b"sbix");
    assert_eq!(Face::new(pictures, 22.0).err(), Some(Error::Size));
}

#[test]
fn damaged_faces_do_no_harm() {
    let data = test_font();
    let try_draw = |data: Vec<u8>| {
        if let Ok(face) = Face::new(data, 9.0) {
            let _ = Font::default().add_face(&face, &everything());
        }
    };
    for len in (0..data.len()).step_by(16) {
        try_draw(data[..len].to_vec());
    }
    for (i, flip) in (0..data.len()).zip([0x01, 0x80, 0xFF].into_iter().cycle()) {
        let mut data = data.clone();
        data[i] ^= flip;
        try_draw(data);
    }
}

#[test]
fn damaged_files_do_no_harm() {
    let mut data = write(&from_face(test_font(), 9.0, &only(&[0x20, 0x41, 0x61])));
    let pixels = 0x80..word(&data, 0x28) - 8;
    for i in (0..pixels.start).chain(pixels.end..data.len()) {
        // The last two bytes only fill up the file.
        if i < data.len() - 2 {
            assert_eq!(Font::read(&data[..i]).err(), Some(bcfnt::Error::Damaged));
        }
        for flip in [0x01, 0x80, 0xFF] {
            data[i] ^= flip;
            let mut font = Font::default();
            let result = Font::read(&data).and_then(|other| font.add_font(other, &everything()));
            if result.is_ok() && !font.is_empty() {
                write(&font);
            }
            data[i] ^= flip;
        }
    }
}

#[test]
fn unsupported_files_are_errors() {
    let data = write(&from_face(test_font(), 22.0, &everything()));
    let mut big_endian = data.clone();
    big_endian[4..6].reverse();
    let error = Font::read(&big_endian).err();
    assert_eq!(error, Some(bcfnt::Error::BigEndian));
    let mut other_format = data;
    other_format[0x34 + 18] = 0xA;
    let error = Font::read(&other_format).err();
    assert_eq!(error, Some(bcfnt::Error::Format));
    assert_eq!(
        Face::new(b"no font".to_vec(), 22.0).err(),
        Some(Error::Format)
    );
}
