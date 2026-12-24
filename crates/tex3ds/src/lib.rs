// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2017-2022 Michael Theall (mtheall)

//! Textures and fonts for the Nintendo 3DS.
//!
//! This is the library behind the `tex3ds` and `mkbcfnt` programs.

#![forbid(unsafe_code)]

pub mod atlas;
pub mod bcfnt;
pub mod compress;
pub mod encode;
pub mod face;
pub mod getopt;
mod huffman;
pub mod texture;

pub use magick_image as image;
