// SPDX-License-Identifier: FTL
// Copyright (C) 1996-2020 David Turner, Robert Wilhelm, and Werner Lemberg.

//! Draws glyph outlines with 256 levels of coverage.
//!
//! This is a Rust version of the smooth rasterizer of FreeType 2.10.4 and
//! gives the same pixels. Contours that cover each other get no special
//! treatment, as in FreeType before 2.10.3.

#![forbid(unsafe_code)]

mod raster;

use raster::{Raster, Vector};

/// What a point of a contour does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The contour goes through the point.
    On,
    /// The control point of a curve with one control point. Between two of
    /// them there is another point on the contour, halfway.
    Conic,
    /// One of the two control points of a curve. They always come in pairs.
    Cubic,
}

/// A position in 1/64 pixels. `y` grows upwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
    pub kind: Kind,
}

/// The contours of a glyph.
#[derive(Clone, Debug, Default)]
pub struct Outline {
    contours: Vec<Vec<Point>>,
}

/// The pixels that an outline touches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bounds {
    /// The distance from the origin to the first column.
    pub left: i32,
    /// The distance from the baseline up to the top of the first row.
    pub top: i32,
    pub width: usize,
    pub height: usize,
}

impl Outline {
    /// Adds a contour. It is closed with a line if necessary.
    pub fn add_contour(&mut self, points: Vec<Point>) {
        self.contours.push(points);
    }

    /// The box around all points, control points included.
    pub fn bounds(&self) -> Bounds {
        let mut points = self.contours.iter().flatten();
        let Some(first) = points.next() else {
            return Bounds::default();
        };
        let (mut min, mut max) = ((first.x, first.y), (first.x, first.y));
        for point in points {
            min = (min.0.min(point.x), min.1.min(point.y));
            max = (max.0.max(point.x), max.1.max(point.y));
        }
        let floor = |v: i32| v >> 6;
        let ceil = |v: i32| (v >> 6) + i32::from(v & 63 != 0);
        Bounds {
            left: floor(min.0),
            top: ceil(max.1),
            width: ceil(max.0).abs_diff(floor(min.0)) as usize,
            height: ceil(max.1).abs_diff(floor(min.1)) as usize,
        }
    }

    /// The coverage of every pixel in the [bounds](Self::bounds), row by row
    /// from the top.
    ///
    /// The memory that this needs depends on the bounds only, so check them
    /// before drawing an outline from an unknown source.
    pub fn render(&self) -> Vec<u8> {
        let bounds = self.bounds();
        if bounds.width == 0 || bounds.height == 0 {
            return Vec::new();
        }
        let mut raster = Raster::new(bounds.width, bounds.height);
        let left = i64::from(bounds.left) * 64;
        let bottom = (i64::from(bounds.top) - bounds.height as i64) * 64;
        for contour in &self.contours {
            let points = contour.iter().map(|point| {
                let position = (i64::from(point.x) - left, i64::from(point.y) - bottom);
                (position, point.kind)
            });
            draw_contour(&mut raster, &points.collect::<Vec<_>>());
        }
        raster.finish()
    }
}

fn middle(a: Vector, b: Vector) -> Vector {
    ((a.0 + b.0) / 2, (a.1 + b.1) / 2)
}

fn draw_contour(raster: &mut Raster, points: &[(Vector, Kind)]) {
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
        return;
    };
    let (start, mut points) = match (first.1, last.1) {
        (Kind::Conic, Kind::On) => (last.0, &points[..points.len() - 1]),
        (Kind::Conic, _) => (middle(first.0, last.0), points),
        _ => (first.0, &points[1..]),
    };
    raster.move_to(start);
    while let [(position, kind), rest @ ..] = points {
        points = rest;
        match kind {
            Kind::On => raster.line_to(*position),
            Kind::Conic => {
                let to = match rest {
                    [] => start,
                    [(next, Kind::Conic), ..] => middle(*position, *next),
                    [(next, _), rest @ ..] => {
                        points = rest;
                        *next
                    }
                };
                raster.conic_to(*position, to);
            }
            Kind::Cubic => {
                let Some(((control, _), rest)) = rest.split_first() else {
                    break;
                };
                let to = rest.first().map_or(start, |(to, _)| *to);
                points = rest.get(1..).unwrap_or_default();
                raster.cubic_to(*position, *control, to);
            }
        }
    }
    raster.line_to(start);
}
