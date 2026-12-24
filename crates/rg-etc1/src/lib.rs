// SPDX-License-Identifier: Zlib
// Copyright (c) 2012 Rich Geldreich

//! Packs 4x4 pixels into 8-byte ETC1 blocks and back.
//!
//! This is an altered version of rg_etc1 1.04 by Rich Geldreich, rewritten in
//! Rust. It gives the same blocks as the original. Dithering is left out.

#![forbid(unsafe_code)]

mod table;

use std::sync::LazyLock;
use table::EXACT;

/// Red, green and blue.
pub type Rgb = [u8; 3];

/// How long to search for a good block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Quality {
    Low,
    Medium,
    High,
}

const INTENSITY: [[i32; 4]; 8] = [
    [-8, -2, 2, 8],
    [-17, -5, 5, 17],
    [-29, -9, 9, 29],
    [-42, -13, 13, 42],
    [-60, -18, 18, 60],
    [-80, -24, 24, 80],
    [-106, -33, 33, 106],
    [-183, -47, 47, 183],
];

/// Order of the selectors in a block, by index into a row of [`INTENSITY`].
const SELECTOR_CODE: [u8; 4] = [3, 2, 0, 1];
const SELECTOR_INDEX: [usize; 4] = [2, 3, 1, 0];

/// `[diff | table << 1 | selector << 4][value]`: the closest base color and its error.
static INVERSE: LazyLock<Vec<[(u8, u8); 256]>> = LazyLock::new(|| {
    (0..64)
        .map(|key| {
            let (diff, offset) = (key & 1 != 0, INTENSITY[key >> 1 & 7][key >> 4]);
            std::array::from_fn(|value| {
                (0..if diff { 32 } else { 16 })
                    .map(|base| {
                        let shade = (i32::from(expand(base, !diff)) + offset).clamp(0, 255);
                        (base, shade.abs_diff(value as i32) as u8)
                    })
                    .min_by_key(|&(_, error)| error)
                    .unwrap_or_default()
            })
        })
        .collect()
});

fn expand(base: u8, color4: bool) -> u8 {
    if color4 {
        base << 4 | base
    } else {
        base << 3 | base >> 2
    }
}

fn shades(base: Rgb, color4: bool, table: usize) -> [Rgb; 4] {
    INTENSITY[table]
        .map(|offset| base.map(|c| (i32::from(expand(c, color4)) + offset).clamp(0, 255) as u8))
}

fn distance(a: Rgb, b: Rgb) -> u32 {
    a.iter()
        .zip(b)
        .map(|(&a, b)| u32::from(a.abs_diff(b)).pow(2))
        .sum()
}

fn sum(color: Rgb) -> u32 {
    color.iter().map(|&c| u32::from(c)).sum()
}

fn is_solid(pixels: &[Rgb]) -> bool {
    pixels.iter().all(|p| *p == pixels[0])
}

/// Colors of one half of a block.
#[derive(Clone, Copy)]
struct Half {
    error: u64,
    base: Rgb,
    table: usize,
    selectors: [u8; 8],
}

struct Optimizer<'a> {
    pixels: &'a [Rgb; 8],
    quality: Quality,
    color4: bool,
    /// Base color of the first half, which the second one has to stay close to.
    first: Option<Rgb>,
    limit: i32,
    average: [f32; 3],
    start: [i32; 3],
    /// Pixel numbers and brightness, both from dark to bright.
    order: [usize; 8],
    luma: [u32; 8],
    best: Option<Half>,
}

impl<'a> Optimizer<'a> {
    fn new(pixels: &'a [Rgb; 8], quality: Quality, color4: bool, first: Option<Rgb>) -> Self {
        let limit = if color4 { 15 } else { 31 };
        let average =
            std::array::from_fn(|c| pixels.iter().map(|p| f32::from(p[c])).sum::<f32>() * 0.125);
        let mut order = std::array::from_fn(|i| i);
        order.sort_by_key(|&i| sum(pixels[i]));
        Self {
            pixels,
            quality,
            color4,
            first,
            limit,
            average,
            start: average.map(|c| Self::quantize(c, limit)),
            order,
            luma: order.map(|i| sum(pixels[i])),
            best: None,
        }
    }

    fn quantize(value: f32, limit: i32) -> i32 {
        ((value * limit as f32 / 255.0 + 0.5) as u32).min(limit as u32) as i32
    }

    /// Tries the base colors around the average and refines the good ones.
    fn search(&mut self, deltas: &[i32]) -> bool {
        let near = |start: i32| {
            let limit = self.limit;
            deltas
                .iter()
                .map(move |d| (*d, start + d))
                .filter(move |(_, v)| (0..=limit).contains(v))
        };
        let [red, green, blue] = self.start.map(|c| near(c).collect::<Vec<_>>());
        for &(zd, b) in &blue {
            for &(yd, g) in &green {
                for &(xd, r) in &red {
                    if self.evaluate([r, g, b]) {
                        let center = xd == 0 && yd == 0 && zd == 0;
                        let rounds = if self.quality > Quality::Low && center {
                            4
                        } else {
                            2
                        };
                        self.refine([r, g, b], rounds);
                    }
                }
            }
        }
        self.best.is_some()
    }

    /// The best base color is the average of the pixels minus the average
    /// offset, so try that with the offsets of the best solution.
    fn refine(&mut self, tried: [i32; 3], rounds: u32) {
        for _ in 0..rounds {
            let Some(best) = self.best else { return };
            let base = best.base.map(|c| i32::from(expand(c, self.color4)));
            let mut change = [0i32; 3];
            for selector in best.selectors {
                let offset = INTENSITY[best.table][usize::from(selector)];
                for (change, base) in change.iter_mut().zip(base) {
                    *change += (base + offset).clamp(0, 255) - base;
                }
            }
            if change == [0; 3] {
                return;
            }
            let next = std::array::from_fn(|c| {
                Self::quantize(self.average[c] - change[c] as f32 / 8.0, self.limit)
            });
            if next == tried
                || next == best.base.map(i32::from)
                || next == self.start
                || !self.evaluate(next)
            {
                return;
            }
        }
    }

    /// Keeps the base color if it is better than the best so far.
    fn evaluate(&mut self, base: [i32; 3]) -> bool {
        if let Some(first) = self.first {
            let close = |(b, f): (i32, u8)| (-4..=3).contains(&(b - i32::from(f)));
            if !base.into_iter().zip(first).all(close) {
                return false;
            }
        }
        let base = base.map(|c| c as u8);
        let trial = if self.quality == Quality::High {
            self.assign_nearest(base)
        } else {
            self.assign_by_luma(base)
        };
        let better = self.best.is_none_or(|best| trial.error < best.error);
        if better {
            self.best = Some(trial);
        }
        better
    }

    /// Finds the nearest shade for every pixel.
    fn assign_nearest(&self, base: Rgb) -> Half {
        let mut trial = Half {
            error: u64::MAX,
            base,
            table: 0,
            selectors: [0; 8],
        };
        for table in 0..INTENSITY.len() {
            let shades = shades(base, self.color4, table);
            let mut error = 0;
            let selectors = self.pixels.map(|pixel| {
                let mut nearest = (0, distance(pixel, shades[0]));
                for (i, &shade) in shades.iter().enumerate().skip(1) {
                    let distance = distance(pixel, shade);
                    if distance < nearest.1 {
                        nearest = (i, distance);
                    }
                }
                error += u64::from(nearest.1);
                nearest.0 as u8
            });
            if error < trial.error {
                trial = Half {
                    error,
                    base,
                    table,
                    selectors,
                };
            }
        }
        trial
    }

    /// Both the pixels and the shades are sorted by brightness, so one walk
    /// over them assigns every pixel. Faster, but not always the nearest shade.
    fn assign_by_luma(&self, base: Rgb) -> Half {
        let mut trial = Half {
            error: u64::MAX,
            base,
            table: 0,
            selectors: [0; 8],
        };
        for table in (0..INTENSITY.len()).rev() {
            let shades = shades(base, self.color4, table);
            let bright = shades.map(sum);
            let middle = [
                bright[0] + bright[1],
                bright[1] + bright[2],
                bright[2] + bright[3],
            ];
            let (darkest, brightest) = (self.luma[0], self.luma[7]);
            let outside = if brightest * 2 < middle[0] {
                bright[0].checked_sub(brightest)
            } else if darkest * 2 >= middle[2] {
                darkest.checked_sub(bright[3])
            } else {
                None
            };
            if outside.is_some_and(|gap| gap > 0 && u64::from(gap) >= trial.error) {
                continue;
            }

            let mut selectors = [0; 8];
            let mut selector = 0;
            let mut error = 0;
            for (pixel, luma) in self.order.into_iter().zip(self.luma) {
                while selector < 3 && luma * 2 >= middle[selector] {
                    selector += 1;
                }
                selectors[pixel] = selector as u8;
                error += u64::from(distance(shades[selector], self.pixels[pixel]));
            }
            if error < trial.error {
                trial = Half {
                    error,
                    base,
                    table,
                    selectors,
                };
                if error == 0 {
                    break;
                }
            }
        }
        trial
    }
}

/// The best way to encode one color, from the table of exact values.
/// Gives the table entry, the channel that it is for, and the other channels.
fn solid(
    color: Rgb,
    allowed: impl Fn(bool, usize, u8) -> bool,
) -> Option<(u32, u16, usize, [u8; 2])> {
    let mut best: Option<(u32, u16, usize, [u8; 2])> = None;
    for channel in 0..3 {
        let others = [(channel + 1) % 3, (channel + 2) % 3];
        for delta in -1..=1 {
            let value = (i32::from(color[channel]) + delta).clamp(0, 255);
            for &entry in EXACT[value as usize] {
                let diff = entry & 1 != 0;
                let found =
                    others.map(|c| INVERSE[usize::from(entry & 0xFF)][usize::from(color[c])]);
                if !allowed(diff, channel, (entry >> 8) as u8)
                    || !allowed(diff, others[0], found[0].0)
                    || !allowed(diff, others[1], found[1].0)
                {
                    continue;
                }
                let error = (value - i32::from(color[channel])).unsigned_abs().pow(2)
                    + u32::from(found[0].1).pow(2)
                    + u32::from(found[1].1).pow(2);
                if best.is_none_or(|best| error < best.0) {
                    best = Some((error, entry, channel, found.map(|f| f.0)));
                    if error == 0 {
                        return best;
                    }
                }
            }
        }
    }
    best
}

fn place(channel: usize, base: u8, others: [u8; 2]) -> Rgb {
    let mut color = [0; 3];
    color[channel] = base;
    color[(channel + 1) % 3] = others[0];
    color[(channel + 2) % 3] = others[1];
    color
}

fn solid_block(color: Rgb) -> [u8; 8] {
    // Every value has an entry, so there is always a result.
    let (_, entry, channel, others) = solid(color, |_, _, _| true).unwrap_or_default();
    let (diff, table) = (entry & 1 != 0, (entry >> 1 & 7) as u8);
    let base = place(channel, (entry >> 8) as u8, others);
    let [r, g, b] = base.map(|c| if diff { c << 3 } else { c << 4 | c });
    let code = SELECTOR_CODE[usize::from(entry >> 4 & 3)];
    let fill = |bit: u8| if code & bit != 0 { 0xFF } else { 0 };
    let flags = table << 5 | table << 2 | u8::from(diff) << 1;
    [r, g, b, flags, fill(2), fill(2), fill(1), fill(1)]
}

fn solid_half(color: Rgb, color4: bool, first: Option<Rgb>) -> Option<Half> {
    let allowed = |diff: bool, channel: usize, base: u8| {
        diff != color4
            && first.is_none_or(|first| {
                (-4..=3).contains(&(i32::from(base) - i32::from(first[channel])))
            })
    };
    let (error, entry, channel, others) = solid(color, allowed)?;
    Some(Half {
        error: u64::from(error) * 8,
        base: place(channel, (entry >> 8) as u8, others),
        table: usize::from(entry >> 1 & 7),
        selectors: [(entry >> 4 & 3) as u8; 8],
    })
}

/// Position in the block of pixel `i` of one half.
fn position(flip: bool, half: usize, i: usize) -> (usize, usize) {
    if flip {
        (i % 4, half * 2 + i / 4)
    } else {
        (half * 2 + i / 4, i % 4)
    }
}

fn pack_half(
    pixels: &[Rgb; 8],
    quality: Quality,
    color4: bool,
    first: Option<Rgb>,
    second: bool,
) -> Option<Half> {
    let solid = if quality >= Quality::Medium && (second || color4) && is_solid(pixels) {
        solid_half(pixels[0], color4, first)
    } else {
        None
    };

    let mut optimizer = Optimizer::new(pixels, quality, color4, first);
    let found = optimizer.search(match quality {
        Quality::Low => &[0],
        Quality::Medium => &[-1, 0, 1],
        Quality::High => &[-4, -3, -2, -1, 0, 1, 2, 3, 4],
    });
    if !found {
        return None;
    }
    let error = optimizer.best?.error;
    if quality >= Quality::Medium && error > 3000 {
        optimizer.search(match quality {
            Quality::High if error > 6000 => &[-8, -7, -6, -5, 5, 6, 7, 8],
            Quality::High => &[-5, 5],
            _ => &[-3, -2, 2, 3],
        });
    }
    let best = optimizer.best?;
    Some(
        solid
            .filter(|solid| solid.error < best.error)
            .unwrap_or(best),
    )
}

/// Packs 4x4 pixels, row by row, into a block in the big endian order of the
/// ETC1 specification.
pub fn pack_block(pixels: &[Rgb; 16], quality: Quality) -> [u8; 8] {
    if is_solid(pixels) {
        return solid_block(pixels[0]);
    }

    let mut best: Option<(u64, bool, bool, [Half; 2])> = None;
    for flip in [false, true] {
        let halves: [[Rgb; 8]; 2] = std::array::from_fn(|half| {
            std::array::from_fn(|i| {
                let (x, y) = position(flip, half, i);
                pixels[y * 4 + x]
            })
        });
        for color4 in [false, true] {
            let limit = best.map_or(u64::MAX, |best| best.0);
            let Some(one) = pack_half(&halves[0], quality, color4, None, false) else {
                continue;
            };
            if one.error >= limit {
                continue;
            }
            let first = (!color4).then_some(one.base);
            let Some(two) = pack_half(&halves[1], quality, color4, first, true) else {
                continue;
            };
            if one.error + two.error < limit {
                best = Some((one.error + two.error, flip, color4, [one, two]));
            }
        }
    }
    // Separate 4-bit colors work for every block.
    let Some((_, flip, color4, [one, two])) = best else {
        return solid_block(pixels[0]);
    };

    let mut block = [0; 8];
    for (byte, (a, b)) in block.iter_mut().zip(one.base.into_iter().zip(two.base)) {
        *byte = if color4 {
            a << 4 | b
        } else {
            a << 3 | b.wrapping_sub(a) & 7
        };
    }
    block[3] = (one.table << 5 | two.table << 2) as u8 | u8::from(!color4) << 1 | u8::from(flip);
    for (half, colors) in [one, two].into_iter().enumerate() {
        for (i, selector) in colors.selectors.into_iter().enumerate() {
            let (x, y) = position(flip, half, i);
            let (byte, bit) = ((x * 4 + y) / 8, (x * 4 + y) % 8);
            let code = SELECTOR_CODE[usize::from(selector)];
            block[7 - byte] |= (code & 1) << bit;
            block[5 - byte] |= (code >> 1) << bit;
        }
    }
    block
}

/// Unpacks a block into 4x4 pixels, row by row. Colors out of range are clamped.
pub fn unpack_block(block: &[u8; 8]) -> [Rgb; 16] {
    let (diff, flip) = (block[3] & 2 != 0, block[3] & 1 != 0);
    let base: Rgb = [block[0], block[1], block[2]];
    let (one, two) = if diff {
        let second = base.map(|c| {
            let change = i32::from(c & 7);
            let change = if change >= 4 { change - 8 } else { change };
            (i32::from(c >> 3) + change).clamp(0, 31) as u8
        });
        (base.map(|c| c >> 3), second)
    } else {
        (base.map(|c| c >> 4), base.map(|c| c & 15))
    };
    let halves = [
        shades(one, !diff, usize::from(block[3] >> 5)),
        shades(two, !diff, usize::from(block[3] >> 2 & 7)),
    ];
    std::array::from_fn(|i| {
        let (x, y) = (i % 4, i / 4);
        let (byte, bit) = ((x * 4 + y) / 8, (x * 4 + y) % 8);
        let code = block[7 - byte] >> bit & 1 | (block[5 - byte] >> bit & 1) << 1;
        halves[(if flip { y } else { x }) / 2][SELECTOR_INDEX[usize::from(code)]]
    })
}
