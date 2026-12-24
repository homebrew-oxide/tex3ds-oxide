// SPDX-License-Identifier: FTL

use ft_smooth::{Bounds, Kind, Outline, Point};

fn contour(points: &[(i32, i32, Kind)]) -> Vec<Point> {
    points
        .iter()
        .map(|&(x, y, kind)| Point { x, y, kind })
        .collect()
}

fn outline(contours: &[&[(i32, i32, Kind)]]) -> Outline {
    let mut outline = Outline::default();
    for points in contours {
        outline.add_contour(contour(points));
    }
    outline
}

fn square(x: i32, y: i32, size: i32) -> Vec<(i32, i32, Kind)> {
    vec![
        (x, y, Kind::On),
        (x, y + size, Kind::On),
        (x + size, y + size, Kind::On),
        (x + size, y, Kind::On),
    ]
}

#[test]
fn covers_parts_of_pixels() {
    let outline = outline(&[&square(-32, -16, 96)]);
    let bounds = Bounds {
        left: -1,
        top: 2,
        width: 2,
        height: 3,
    };
    assert_eq!(outline.bounds(), bounds);
    assert_eq!(outline.render(), [32, 64, 128, 255, 32, 64]);
}

#[test]
fn empty_outlines_have_no_pixels() {
    assert_eq!(Outline::default().bounds(), Bounds::default());
    assert!(Outline::default().render().is_empty());
    let point = outline(&[&[(64, 64, Kind::On)], &[]]);
    assert_eq!((point.bounds().left, point.bounds().width), (1, 0));
    assert!(point.render().is_empty());
}

/// The values are from the original.
#[test]
fn draws_curves() {
    let conic = outline(&[&[
        (0, 0, Kind::On),
        (0, 256, Kind::Conic),
        (256, 256, Kind::On),
        (256, 0, Kind::On),
    ]]);
    let expected = [
        [0, 76, 197, 237],
        [76, 255, 255, 255],
        [197, 255, 255, 255],
        [238, 255, 255, 255],
    ];
    assert_eq!(conic.render(), expected.as_flattened());

    let cubic = outline(&[&[
        (0, 0, Kind::On),
        (0, 171, Kind::Cubic),
        (85, 256, Kind::Cubic),
        (256, 256, Kind::On),
        (256, 0, Kind::On),
    ]]);
    let expected = [
        [0, 77, 197, 237],
        [78, 255, 255, 255],
        [198, 255, 255, 255],
        [238, 255, 255, 255],
    ];
    assert_eq!(cubic.render(), expected.as_flattened());
}

#[test]
fn contours_can_start_anywhere() {
    let points = [
        (0, 100, Kind::On),
        (0, 200, Kind::Conic),
        (100, 200, Kind::On),
        (200, 200, Kind::Conic),
        (200, 100, Kind::On),
        (200, 0, Kind::Conic),
        (100, 0, Kind::On),
        (0, 0, Kind::Conic),
    ];
    let expected = outline(&[&points]).render();
    let mut rotated = points;
    rotated.rotate_left(1);
    assert_eq!(outline(&[&rotated]).render(), expected);
    let is_control = |point: &&(i32, i32, Kind)| point.2 == Kind::Conic;
    let controls: Vec<_> = points.iter().filter(is_control).copied().collect();
    assert_eq!(outline(&[&controls]).render(), expected);
}

#[test]
fn odd_control_points_do_no_harm() {
    let points = [(0, 0, Kind::Cubic), (99, 99, Kind::On), (9, 0, Kind::Cubic)];
    for count in 0..=points.len() {
        let _ = outline(&[&points[..count]]).render();
    }
}
