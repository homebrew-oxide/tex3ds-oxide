// SPDX-License-Identifier: ImageMagick
// Copyright (c) 1999 ImageMagick Studio LLC

use std::fmt;

/// Why an image could not be read or written.
#[derive(Debug)]
pub enum Error {
    /// Not one of the file formats that are read.
    UnknownFormat,
    /// Wider or higher than [`MAX_SIDE`](crate::MAX_SIDE).
    TooLarge,
    /// The file ends too early.
    Truncated,
    /// The file is damaged.
    Damaged(&'static str),
    /// The file is fine but uses something that is not read.
    Unsupported(&'static str),
    Decode(png::DecodingError),
    Encode(png::EncodingError),
    Jpeg(zune_jpeg::errors::DecodeErrors),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFormat => f.write_str("not a PNG, JPEG, BMP or TGA file"),
            Self::TooLarge => {
                write!(f, "larger than {} pixels in one direction", crate::MAX_SIDE)
            }
            Self::Truncated => f.write_str("the file ends too early"),
            Self::Damaged(what) => write!(f, "damaged file: {what}"),
            Self::Unsupported(what) => write!(f, "not supported: {what}"),
            Self::Decode(error) => write!(f, "damaged file: {error}"),
            Self::Encode(error) => write!(f, "cannot write PNG: {error}"),
            Self::Jpeg(error) => write!(f, "damaged file: {error:?}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<png::DecodingError> for Error {
    fn from(error: png::DecodingError) -> Self {
        Self::Decode(error)
    }
}

impl From<png::EncodingError> for Error {
    fn from(error: png::EncodingError) -> Self {
        Self::Encode(error)
    }
}

impl From<zune_jpeg::errors::DecodeErrors> for Error {
    fn from(error: zune_jpeg::errors::DecodeErrors) -> Self {
        Self::Jpeg(error)
    }
}
