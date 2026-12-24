// SPDX-License-Identifier: FTL
// Copyright (C) 2000-2020 David Turner, Robert Wilhelm, and Werner Lemberg.

//! Exact area coverage of lines and curves.

const PIXEL_BITS: u32 = 8;
const ONE_PIXEL: i64 = 1 << PIXEL_BITS;

/// A position from the lower left corner.
pub type Vector = (i64, i64);

/// What the lines through a pixel cover.
#[derive(Clone, Copy, Default)]
struct Cell {
    /// Twice the area between the lines and the left side of the pixel.
    area: i64,
    /// The height of the lines.
    cover: i64,
}

/// All positions that the drawing functions take are in 1/64 pixels.
pub struct Raster {
    width: usize,
    height: usize,
    cells: Vec<Cell>,
    /// In 1/256 pixels.
    position: Vector,
}

/// Turns 1/64 pixels into 1/256 pixels.
fn upscale((x, y): Vector) -> Vector {
    (x * (ONE_PIXEL >> 6), y * (ONE_PIXEL >> 6))
}

fn whole(v: i64) -> i64 {
    v >> PIXEL_BITS
}

fn fraction(v: i64) -> i64 {
    v & (ONE_PIXEL - 1)
}

/// Prepares many divisions by the same number.
fn reciprocal(divisor: i64) -> i64 {
    (u64::MAX >> PIXEL_BITS) as i64 / divisor
}

/// A division that rounds slightly different than a normal one.
fn divide(dividend: i64, reciprocal: i64) -> i64 {
    ((dividend as u64).wrapping_mul(reciprocal as u64) >> (u64::BITS - PIXEL_BITS)) as i64
}

fn split_conic(arc: &mut [Vector]) {
    let split = |[p0, p1, p2]: [i64; 3]| {
        let (a, b) = (p0 + p1, p1 + p2);
        [p0, a >> 1, (a + b) >> 2, b >> 1, p2]
    };
    let x = split([arc[0].0, arc[1].0, arc[2].0]);
    let y = split([arc[0].1, arc[1].1, arc[2].1]);
    for (point, position) in arc.iter_mut().zip(x.into_iter().zip(y)) {
        *point = position;
    }
}

fn split_cubic(arc: &mut [Vector]) {
    let split = |[p0, p1, p2, p3]: [i64; 4]| {
        let (a, b, c) = (p0 + p1, p1 + p2, p2 + p3);
        let (d, e) = (a + b, c + b);
        [p0, a >> 1, d >> 2, (d + e) >> 3, e >> 2, c >> 1, p3]
    };
    let x = split([arc[0].0, arc[1].0, arc[2].0, arc[3].0]);
    let y = split([arc[0].1, arc[1].1, arc[2].1, arc[3].1]);
    for (point, position) in arc.iter_mut().zip(x.into_iter().zip(y)) {
        *point = position;
    }
}

impl Raster {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![Cell::default(); width * height],
            position: (0, 0),
        }
    }

    /// Adds a line inside of one pixel. Lines on the right and upper border
    /// of the picture belong to pixels outside of it.
    fn add(&mut self, (ex, ey): Vector, from: Vector, to: Vector) {
        let (Ok(x), Ok(y)) = (usize::try_from(ex), usize::try_from(ey)) else {
            return;
        };
        if x < self.width && y < self.height {
            let cell = &mut self.cells[y * self.width + x];
            cell.cover += to.1 - from.1;
            cell.area += (to.1 - from.1) * (from.0 + to.0);
        }
    }

    pub fn move_to(&mut self, to: Vector) {
        self.position = upscale(to);
    }

    pub fn line_to(&mut self, to: Vector) {
        self.draw_line(upscale(to));
    }

    fn draw_line(&mut self, to: Vector) {
        let from = std::mem::replace(&mut self.position, to);
        let (mut ex, mut ey) = (whole(from.0), whole(from.1));
        let (last_ex, last_ey) = (whole(to.0), whole(to.1));
        let (mut fx, mut fy) = (fraction(from.0), fraction(from.1));
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        if dy == 0 {
            return;
        }
        if dx == 0 {
            let (step, start, end) = if dy > 0 {
                (1, 0, ONE_PIXEL)
            } else {
                (-1, ONE_PIXEL, 0)
            };
            while ey != last_ey {
                self.add((ex, ey), (fx, fy), (fx, end));
                fy = start;
                ey += step;
            }
        } else if (ex, ey) != (last_ex, last_ey) {
            let mut product = dx * fy - dy * fx;
            let dx_reciprocal = if ex != last_ex { reciprocal(dx) } else { 0 };
            let dy_reciprocal = if ey != last_ey { reciprocal(dy) } else { 0 };
            let (across, up) = (dx * ONE_PIXEL, dy * ONE_PIXEL);
            // The product tells on which side the line leaves the pixel.
            while (ex, ey) != (last_ex, last_ey) {
                let pixel = (ex, ey);
                let start = (fx, fy);
                let end;
                if product <= 0 && product - across > 0 {
                    end = (0, divide(-product, -dx_reciprocal));
                    product -= up;
                    (fx, fy) = (ONE_PIXEL, end.1);
                    ex -= 1;
                } else if product - across <= 0 && product - across + up > 0 {
                    product -= across;
                    end = (divide(-product, dy_reciprocal), ONE_PIXEL);
                    (fx, fy) = (end.0, 0);
                    ey += 1;
                } else if product - across + up <= 0 && product + up >= 0 {
                    product += up;
                    end = (ONE_PIXEL, divide(product, dx_reciprocal));
                    (fx, fy) = (0, end.1);
                    ex += 1;
                } else {
                    end = (divide(product, -dy_reciprocal), 0);
                    product += across;
                    (fx, fy) = (end.0, ONE_PIXEL);
                    ey -= 1;
                }
                self.add(pixel, start, end);
            }
        }
        self.add((ex, ey), (fx, fy), (fraction(to.0), fraction(to.1)));
    }

    pub fn conic_to(&mut self, control: Vector, to: Vector) {
        let (control, to) = (upscale(control), upscale(to));
        // Enough for 16 splits, after which no curve is left.
        let mut arcs = [(0, 0); 16 * 2 + 1];
        let mut arc = 0;
        arcs[..3].copy_from_slice(&[to, control, self.position]);
        let deviation = |a: i64, b: i64, c: i64| (a + c - 2 * b).abs();
        let mut distance = deviation(self.position.0, control.0, to.0).max(deviation(
            self.position.1,
            control.1,
            to.1,
        ));
        let mut lines = 1_u32;
        while distance > ONE_PIXEL / 4 {
            distance >>= 2;
            lines <<= 1;
        }
        while lines > 0 {
            for _ in 0..lines.trailing_zeros() {
                split_conic(&mut arcs[arc..arc + 5]);
                arc += 2;
            }
            self.draw_line(arcs[arc]);
            arc = arc.saturating_sub(2);
            lines -= 1;
        }
    }

    pub fn cubic_to(&mut self, control1: Vector, control2: Vector, to: Vector) {
        let [control1, control2, to] = [control1, control2, to].map(upscale);
        let mut arcs = [(0, 0); 32 * 3 + 1];
        let mut arc = 0;
        arcs[..4].copy_from_slice(&[to, control2, control1, self.position]);
        loop {
            let [p0, p1, p2, p3] = [arcs[arc], arcs[arc + 1], arcs[arc + 2], arcs[arc + 3]];
            let is_flat = |p0: i64, p1: i64, p2: i64, p3: i64| {
                (2 * p0 - 3 * p1 + p3).abs() <= ONE_PIXEL / 2
                    && (p0 - 3 * p2 + 2 * p3).abs() <= ONE_PIXEL / 2
            };
            let flat = is_flat(p0.0, p1.0, p2.0, p3.0) && is_flat(p0.1, p1.1, p2.1, p3.1);
            if !flat && arc + 7 <= arcs.len() {
                split_cubic(&mut arcs[arc..arc + 7]);
                arc += 3;
                continue;
            }
            self.draw_line(p0);
            if arc == 0 {
                return;
            }
            arc -= 3;
        }
    }

    /// The coverage of all pixels, row by row from the top.
    pub fn finish(self) -> Vec<u8> {
        let mut pixels = Vec::with_capacity(self.cells.len());
        if self.width == 0 {
            return pixels;
        }
        for row in self.cells.chunks_exact(self.width).rev() {
            let mut cover = 0;
            for cell in row {
                cover += cell.cover * (ONE_PIXEL * 2);
                let coverage = (cover - cell.area) >> (PIXEL_BITS * 2 + 1 - 8);
                let coverage = if coverage < 0 { !coverage } else { coverage };
                pixels.push(coverage.min(255) as u8);
            }
        }
        pixels
    }
}
