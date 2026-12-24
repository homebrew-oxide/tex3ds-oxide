// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2017-2022 Michael Theall (mtheall)

//! Builds textures in the format that the graphics libraries import.

use crate::atlas::{self, Border};
use crate::encode::{self, Format, TILE};
use magick_image::{Filter, Image};
use rg_etc1::Quality;
use std::fmt;

/// The largest width and height of a texture.
pub const MAX_SIZE: usize = 1024;

/// Why no texture could be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NoImages,
    NoAtlas,
    Width,
    Height,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoImages => "No image(s) provided",
            Self::NoAtlas => "No atlas solution found.",
            Self::Width => "Invalid width",
            Self::Height => "Invalid height",
        })
    }
}

impl std::error::Error for Error {}

/// A part of a texture. The coordinates go from 0 to 1 and start at the bottom
/// left. The part is rotated if the top is below the bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct SubImage {
    pub name: String,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// How the faces of a cube are arranged in the input image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cube {
    /// Seen from outside.
    Cubemap,
    /// Seen from inside.
    Skybox,
}

/// The names of the faces in the order in which they are stored.
pub const FACES: [&str; 6] = ["px", "nx", "py", "ny", "pz", "nz"];

/// Images that are ready to be encoded.
pub struct Source {
    /// The texture, or all six faces.
    images: Vec<Image>,
    subs: Vec<SubImage>,
}

/// The pixel format, or how to choose it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatChoice {
    Fixed(Format),
    /// L8, or LA88 if there is alpha.
    AutoL8,
    /// L4, or LA44 if there is alpha.
    AutoL4,
    /// ETC1, or ETC1A4 if there is alpha.
    AutoEtc1,
}

/// A finished texture.
pub struct Texture {
    pub format: Format,
    pub width: usize,
    pub height: usize,
    /// Number of smaller versions after the first one.
    pub mipmaps: usize,
    pub subs: Vec<SubImage>,
    /// The pixels of every face with its mipmaps. Not compressed.
    pub data: Vec<u8>,
    faces: usize,
}

fn padded_size(size: usize) -> usize {
    size.next_power_of_two().max(TILE)
}

/// Adds a frame of one pixel with the colors next to it.
pub fn add_edge(image: &Image) -> Image {
    let (width, height) = (image.width(), image.height());
    let mut out = Image::new(width + 2, height + 2);
    for y in 0..height + 2 {
        for x in 0..width + 2 {
            let from = [x.clamp(1, width) - 1, y.clamp(1, height) - 1];
            let pixel = image.pixels()[from[1] * width + from[0]];
            if pixel[3] != 0.0 {
                out.pixels_mut()[y * (width + 2) + x] = pixel;
            }
        }
    }
    out
}

impl Source {
    /// Uses one image as a texture.
    pub fn new(image: &Image, border: Border) -> Result<Self, Error> {
        let Border { transparent, edge } = border;
        let (width, height) = (image.width(), image.height());
        let canvas = canvas(width + 2 * transparent, height + 2 * transparent)?;
        let (canvas_width, canvas_height) = (canvas.width() as f32, canvas.height() as f32);
        let start = (transparent + edge) as f32;
        let sub = SubImage {
            name: String::new(),
            left: start / canvas_width,
            top: 1.0 - start / canvas_height,
            right: (transparent + width - edge) as f32 / canvas_width,
            bottom: 1.0 - (transparent + height - edge) as f32 / canvas_height,
        };
        Ok(Self {
            images: vec![paste(canvas, image, transparent)],
            subs: vec![sub],
        })
    }

    /// Packs many images with their names into one texture.
    pub fn atlas(images: Vec<(String, Image)>, border: Border) -> Result<Self, Error> {
        let (image, subs) = atlas::build(images, border)?;
        let space = border.transparent;
        let canvas = canvas(image.width() + space, image.height() + space)?;
        Ok(Self {
            images: vec![paste(canvas, &image, space)],
            subs,
        })
    }

    /// Cuts the six faces of a cube out of one image.
    pub fn cube(image: &Image, kind: Cube) -> Result<Self, Error> {
        let face_size = |size: usize, count: usize| {
            let face = size / count;
            let fits = size.is_multiple_of(count) && face.is_power_of_two();
            (fits && (TILE..=MAX_SIZE).contains(&face)).then_some(face)
        };
        let width = face_size(image.width(), 4).ok_or(Error::Width)?;
        let height = face_size(image.height(), 3).ok_or(Error::Height)?;
        let skybox = kind == Cube::Skybox;
        let (front, back) = if skybox { (3, 1) } else { (1, 3) };
        // The vertical axis of cube textures points down on the console.
        let faces = [
            (2, 1, skybox, true),
            (0, 1, skybox, true),
            (1, 0, false, !skybox),
            (1, 2, false, !skybox),
            (front, 1, skybox, true),
            (back, 1, skybox, true),
        ];
        let images = faces.map(|(column, row, flop, flip)| {
            let face = image.crop(column * width, row * height, width, height);
            let mut face = paste(Image::new(width, height), &face, 0);
            if flop {
                face.flop();
            }
            if flip {
                face.flip();
            }
            face
        });
        Ok(Self {
            images: images.into(),
            subs: Vec::new(),
        })
    }

    /// The parts of the texture. Cubes have none.
    pub fn subs(&self) -> &[SubImage] {
        &self.subs
    }

    /// Converts the pixels, with mipmaps if there is a filter.
    pub fn encode(self, format: FormatChoice, filter: Option<Filter>, quality: Quality) -> Texture {
        let alpha = |bits| {
            self.images
                .iter()
                .any(|image| encode::has_alpha(image, bits))
        };
        let format = match format {
            FormatChoice::Fixed(format) => format,
            FormatChoice::AutoL8 if alpha(8) => Format::La88,
            FormatChoice::AutoL8 => Format::L8,
            FormatChoice::AutoL4 if alpha(4) => Format::La44,
            FormatChoice::AutoL4 => Format::L4,
            FormatChoice::AutoEtc1 if alpha(4) => Format::Etc1A4,
            FormatChoice::AutoEtc1 => Format::Etc1,
        };
        let (width, height) = (self.images[0].width(), self.images[0].height());
        let mipmaps = if filter.is_some() {
            (width.min(height) / TILE).ilog2() as usize
        } else {
            0
        };
        let mut data = Vec::new();
        for image in &self.images {
            data.extend(encode::encode(image, format, quality));
            for level in 1..=mipmaps {
                let filter = filter.expect("mipmaps need a filter");
                let small = image.resize(width >> level, height >> level, filter);
                data.extend(encode::encode(&small, format, quality));
            }
        }
        let faces = self.images.len();
        Texture {
            format,
            width,
            height,
            mipmaps,
            subs: self.subs,
            data,
            faces,
        }
    }
}

/// A transparent image of the size that a texture needs for this content.
fn canvas(width: usize, height: usize) -> Result<Image, Error> {
    let (width, height) = (padded_size(width), padded_size(height));
    if width > MAX_SIZE {
        return Err(Error::Width);
    }
    if height > MAX_SIZE {
        return Err(Error::Height);
    }
    Ok(Image::new(width, height))
}

fn paste(mut canvas: Image, image: &Image, offset: usize) -> Image {
    canvas.paste(image, offset, offset);
    canvas
}

impl Texture {
    /// The header that goes before the compressed data.
    pub fn header(&self) -> Vec<u8> {
        let mut out = (self.subs.len() as u16).to_le_bytes().to_vec();
        let (width, height) = (self.width.ilog2() - 3, self.height.ilog2() - 3);
        let cube = u32::from(self.faces > 1);
        out.extend([(width | height << 3 | cube << 6) as u8, self.format as u8]);
        out.push(self.mipmaps as u8);
        let (width, height) = (self.width as f32, self.height as f32);
        for sub in &self.subs {
            let &SubImage {
                left,
                top,
                right,
                bottom,
                ..
            } = sub;
            let size = if top < bottom {
                [(right - left) * height, (bottom - top) * width]
            } else {
                [(right - left) * width, (top - bottom) * height]
            };
            let edges = [left, top, right, bottom].map(|edge| edge * 1024.0);
            let values = size.into_iter().chain(edges);
            out.extend(values.flat_map(|value| (value as u16).to_le_bytes()));
        }
        out
    }

    /// Shows how the texture will look: one image, or one for every face. The
    /// mipmaps are to the right of the full size.
    pub fn previews(&self) -> Vec<Image> {
        let face = |data: &[u8]| {
            let width = if self.mipmaps > 0 {
                self.width * 3 / 2
            } else {
                self.width
            };
            let mut preview = Image::new(width, self.height);
            let (mut start, mut x, mut y) = (0, 0, 0);
            for level in 0..=self.mipmaps {
                let (width, height) = (self.width >> level, self.height >> level);
                let image = encode::decode(&data[start..], width, height, self.format);
                preview.paste(&image, x, y);
                start += width * height * self.format.bits_per_pixel() / 8;
                if level == 0 {
                    x = width;
                } else {
                    y += height;
                }
            }
            preview
        };
        self.data
            .chunks_exact(self.data.len() / self.faces)
            .map(face)
            .collect()
    }
}
