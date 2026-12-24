// SPDX-License-Identifier: ImageMagick
// Copyright (c) 1999 ImageMagick Studio LLC

use magick_image::{Filter, Image};

/// Makes an image where every letter is a color. A space is transparent.
fn image(rows: &[&str]) -> Image {
    let pixels: Vec<[u8; 4]> = rows
        .concat()
        .bytes()
        .map(|b| [b, b, b, if b == b' ' { 0 } else { 255 }])
        .collect();
    Image::from_rgba8(rows[0].len(), rows.len(), &pixels)
}

#[test]
fn turns_and_mirrors() {
    let mut abc = image(&["abc", "def"]);
    assert_eq!(abc.rotate_left(), image(&["cf", "be", "ad"]));
    assert_eq!(abc.crop(1, 0, 2, 2), image(&["bc", "ef"]));
    abc.flip();
    assert_eq!(abc, image(&["def", "abc"]));
    abc.flop();
    assert_eq!(abc, image(&["fed", "cba"]));
}

#[test]
fn paste_clears_transparent_colors() {
    let mut canvas = Image::new(3, 1);
    canvas.paste(
        &Image::from_rgba8(2, 1, &[[9, 9, 9, 0], [1, 2, 3, 4]]),
        1,
        0,
    );
    assert_eq!(
        canvas,
        Image::from_rgba8(3, 1, &[[0; 4], [0; 4], [1, 2, 3, 4]])
    );
}

#[test]
fn trims_the_color_of_the_corners() {
    let trimmed = image(&["     ", " ab  ", " c   ", "     "]).trim();
    assert_eq!(trimmed, Some(image(&["ab", "c "])));
    let trimmed = image(&["xxxx", "xabx", "xxxx"]).trim();
    assert_eq!(trimmed, Some(image(&["ab"])));
    assert_eq!(image(&["aaa", "aaa"]).trim(), None);
    assert_eq!(image(&["aabb", "aabb"]).trim(), None);
}

#[test]
fn halves_an_image() {
    let pixels = [
        [0, 0, 0, 255],
        [100, 0, 0, 255],
        [40, 40, 40, 0],
        [200, 0, 0, 255],
    ];
    let small = Image::from_rgba8(4, 1, &pixels).resize(2, 1, Filter::Box);
    // A transparent pixel adds nothing to the color.
    let [left, right] = [small.pixels()[0], small.pixels()[1]];
    assert_eq!(left.map(f32::round), [12850.0, 0.0, 0.0, 65535.0]);
    assert_eq!(right.map(f32::round), [51400.0, 0.0, 0.0, 32768.0]);
}
