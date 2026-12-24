// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2017-2022 Michael Theall (mtheall)

//! Packs many images into one texture.

use crate::texture::{Error, SubImage};
use magick_image::Image;
use std::collections::BTreeSet;

/// The space around the images of an atlas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Border {
    /// Width of the transparent space, which neighbors share.
    pub transparent: usize,
    /// Width of the frame that is already part of every image.
    pub edge: usize,
}

struct Block {
    /// Place in the sorted list of images.
    image: usize,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    rotated: bool,
}

/// Finds a place for images in an area of a fixed size.
struct Packer {
    width: usize,
    height: usize,
    /// One byte per pixel, not zero where a block is.
    used: Vec<u8>,
    blocks: Vec<Block>,
    /// Corners where the next block can go, ordered by column.
    free: BTreeSet<(usize, usize)>,
}

impl Packer {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            used: vec![0; width * height],
            blocks: Vec::new(),
            free: BTreeSet::from([(0, 0)]),
        }
    }

    fn is_used(&self, x: usize, y: usize) -> bool {
        self.used[y * self.width + x] != 0
    }

    /// Moves a corner up or left as far as possible.
    fn slide(&self, mut x: usize, mut y: usize) -> (usize, usize) {
        let blocked_left = |x: usize| x == 0 || self.is_used(x - 1, y);
        let blocked_above = |y: usize| y == 0 || self.is_used(x, y - 1);
        if blocked_left(x) {
            while !blocked_above(y) {
                y -= 1;
            }
        } else if blocked_above(y) {
            while !blocked_left(x) {
                x -= 1;
            }
        }
        (x, y)
    }

    /// How much of the border of a block would touch other blocks or the sides.
    /// 0 means that it does not fit.
    fn score(&self, (x, y): (usize, usize), width: usize, height: usize) -> usize {
        let (right, bottom) = (x + width, y + height);
        if right > self.width || bottom > self.height {
            return 0;
        }
        let line = |y: usize| &self.used[y * self.width + x..][..width];
        if (y..bottom).any(|y| line(y).contains(&1)) {
            return 0;
        }
        let touching = |y: usize| line(y).iter().map(|&used| usize::from(used)).sum::<usize>();
        let column = |x: usize| (y..bottom).filter(|&y| self.is_used(x, y)).count();
        (if x == 0 { height } else { column(x - 1) })
            + (if right == self.width {
                height
            } else {
                column(right)
            })
            + (if y == 0 { width } else { touching(y - 1) })
            + (if bottom == self.height {
                width
            } else {
                touching(bottom)
            })
    }

    fn place(&mut self, image: usize, width: usize, height: usize) -> bool {
        let mut best = (0, (0, 0), false);
        for &corner in &self.free {
            let at = self.slide(corner.0, corner.1);
            for (rotated, width, height) in [(false, width, height), (true, height, width)] {
                if rotated && width == height {
                    break;
                }
                let score = self.score(at, width, height);
                if score > best.0 {
                    best = (score, corner, rotated);
                }
            }
        }
        let (score, corner, rotated) = best;
        if score == 0 {
            return false;
        }
        let (x, y) = self.slide(corner.0, corner.1);
        let (width, height) = if rotated {
            (height, width)
        } else {
            (width, height)
        };
        for row in y..y + height {
            self.used[row * self.width + x..][..width].fill(1);
        }
        self.blocks.push(Block {
            image,
            x,
            y,
            width,
            height,
            rotated,
        });

        self.free.remove(&corner);
        for (x, y) in [(x + width, y), (x, y + height)] {
            if x < self.width && y < self.height && !self.is_used(x, y) {
                self.free.insert((x, y));
            }
        }
        let (used, stride) = (&self.used, self.width);
        self.free.retain(|&(x, y)| used[y * stride + x] == 0);
        true
    }
}

/// Orders sizes by area, then by the longer side, then by width.
fn size_key((width, height): (usize, usize)) -> (usize, usize, usize) {
    (width * height, width.max(height), width)
}

/// Packs images with their names into the smallest texture that fits. The
/// result has no border at the top and left.
pub fn build(
    mut images: Vec<(String, Image)>,
    border: Border,
) -> Result<(Image, Vec<SubImage>), Error> {
    let space = border.transparent;
    let mut order: Vec<usize> = (0..images.len()).collect();
    let size = |index: &usize| (images[*index].1.width(), images[*index].1.height());
    libcxx_sort::sort(&mut order, |a, b| size_key(size(a)) < size_key(size(b)));
    let sizes: Vec<_> = order
        .iter()
        .map(size)
        .map(|(w, h)| (w + space, h + space))
        .collect();

    let area: usize = sizes.iter().map(|(width, height)| width * height).sum();
    let largest = order.last().map(size).ok_or(Error::NoImages)?;
    let smallest_side = largest.0.min(largest.1).next_power_of_two().max(8);
    let sides = || {
        (3..=10)
            .map(|bit| 1 << bit)
            .filter(|&side| side >= smallest_side)
    };
    let mut candidates: Vec<(usize, usize)> = sides()
        .flat_map(|height: usize| sides().map(move |width: usize| (width - space, height - space)))
        .filter(|(width, height)| width * height >= area)
        .collect();
    candidates.sort_by_key(|&size| size_key(size));

    let packer = candidates.into_iter().find_map(|(width, height)| {
        let mut packer = Packer::new(width, height);
        let mut largest_first = sizes.iter().enumerate().rev();
        largest_first
            .all(|(image, &(w, h))| packer.place(image, w, h))
            .then_some(packer)
    });
    let packer = packer.ok_or(Error::NoAtlas)?;

    let mut atlas = Image::new(packer.width, packer.height);
    let mut subs = Vec::new();
    for block in &packer.blocks {
        let index = order[block.image];
        let (name, image) = &mut images[index];
        if block.rotated {
            *image = image.rotate_left();
        }
        atlas.paste(image, block.x, block.y);
        subs.push((
            index,
            block.sub_image(std::mem::take(name), &packer, border),
        ));
    }
    subs.sort_by_key(|&(index, _)| index);
    Ok((atlas, subs.into_iter().map(|(_, sub)| sub).collect()))
}

impl Block {
    fn sub_image(&self, name: String, packer: &Packer, border: Border) -> SubImage {
        let Border { transparent, edge } = border;
        let width = (packer.width + transparent) as f32;
        let height = (packer.height + transparent) as f32;
        let left = (self.x + transparent + edge) as f32 / width;
        let top = 1.0 - (self.y + transparent + edge) as f32 / height;
        let right = (self.x + self.width - edge) as f32 / width;
        let bottom = 1.0 - (self.y + self.height - edge) as f32 / height;
        if self.rotated {
            SubImage {
                name,
                left: bottom,
                top: left,
                right: top,
                bottom: right,
            }
        } else {
            SubImage {
                name,
                left,
                top,
                right,
                bottom,
            }
        }
    }
}
