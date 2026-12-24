// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2019-2021 Michael Theall (mtheall)
// Copyright (c) 2019-2021 piepie62

//! Draws the glyphs of TrueType and OpenType fonts.
//!
//! Sizes and rounding are the same as in FreeType 2.10. The instructions of a
//! few fonts move points differently, because skrifa follows newer versions.

use ft_smooth::{Kind, Outline, Point};
use skrifa::font::charmap::{Encoding, EncodingKind};
use skrifa::font::glyph::bitmap::{Pixels, Strike};
use skrifa::raw::tables::os2::SelectionFlags;
use skrifa::raw::{FontRef, TableProvider};
use skrifa::{DrawMemory, Font, GlyphId, HintOptions, OutlineSource, PathSink, ScalerFont, Tag};
use std::fmt;

/// The dots per inch that turn points into pixels.
const RESOLUTION: i64 = 96;

/// The largest width and height of a glyph in pixels.
pub const MAX_GLYPH_SIZE: usize = 254;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// This is not a font, or not one in a supported format.
    Format,
    /// A table that every font needs is missing or broken.
    Table(&'static str),
    /// The font does not say which characters it has.
    NoCharacters,
    /// The font size is out of range, or the font has pictures for a few sizes
    /// instead of outlines.
    Size,
    /// The outline of a glyph is broken.
    Outline(String),
    /// A glyph has more than [`MAX_GLYPH_SIZE`] pixels in a direction.
    TooLarge(usize, usize),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format => f.write_str("unknown file format"),
            Self::Table(name) => write!(f, "{name} table missing or broken"),
            Self::NoCharacters => f.write_str("no Unicode character map"),
            Self::Size => f.write_str("invalid pixel size"),
            Self::Outline(error) => f.write_str(error),
            Self::TooLarge(width, height) => {
                write!(f, "too large for a font ({width}x{height} pixels)")
            }
        }
    }
}

impl std::error::Error for Error {}

/// Sizes of a whole font in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    pub line_height: i64,
    pub ascent: i64,
    /// Negative if it is below the baseline.
    pub descent: i64,
    pub max_advance: i64,
    /// The size of the box around all glyphs in 64 font units.
    pub box_size: (i64, i64),
}

/// A drawn glyph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glyph {
    /// The distance from the origin to the first column.
    pub left: i32,
    /// The distance from the baseline up to the top of the first row.
    pub top: i32,
    pub advance: i32,
    pub width: usize,
    pub height: usize,
    /// The coverage of the pixels, row by row from the top.
    pub pixels: Vec<u8>,
}

/// A font at a size.
pub struct Face {
    scaler: ScalerFont,
    /// The index of the bitmaps for exactly this size.
    strike: Option<u32>,
    encoding: Encoding,
    /// Pixels per font unit in 1/65536, with pixels in 1/64.
    scale: i64,
    metrics: Metrics,
}

fn multiply(value: i64, scale: i64) -> i64 {
    let product = value * scale;
    (product + 0x8000 - i64::from(product < 0)) >> 16
}

fn round(value: i64) -> i64 {
    (value + 32) >> 6
}

impl Face {
    /// Opens the first font of a file.
    pub fn new(mut data: Vec<u8>, points: f64) -> Result<Self, Error> {
        raise_function_limit(&mut data);
        adapt_bitmap_tables(&mut data);
        let is_drawable = FontRef::from_index(&data, 0).is_ok_and(|font| has_outlines(&font));
        let font = Font::new(data, 0).ok_or(Error::Format)?;
        let encoding = unicode_encoding(&font).ok_or(Error::NoCharacters)?;

        let points = ((points * 64.0) as i64).max(64);
        let mut size = points.saturating_mul(RESOLUTION).saturating_add(36) / 72;
        let pixels = round(size);
        let fits =
            |strike: Strike| [strike.ppem_x(), strike.ppem_y()].map(i64::from) == [pixels; 2];
        let strike = font.bitmap_strikes().iter().position(fits);
        if strike.is_some() {
            size = pixels << 6;
        }
        if size >> 6 > i64::from(u16::MAX) || !is_drawable {
            return Err(Error::Size);
        }
        let head = font.tables().head().map_err(|_| Error::Table("head"))?;
        let units = i64::from(head.units_per_em());
        if !(16..=16384).contains(&units) {
            return Err(Error::Table("head"));
        }
        let scale = ((size << 16) + units / 2) / units;

        let hhea = font.tables().hhea().map_err(|_| Error::Table("hhea"))?;
        let (ascender, descender, line_height) = vertical_metrics(&font, &hhea);
        // Upstream takes this from a signed number.
        let max_advance = i64::from(hhea.advance_width_max().to_u16() as i16);
        let extent = |min: i16, max: i16| (i64::from(max) - i64::from(min)) >> 6;
        let metrics = Metrics {
            line_height: round(multiply(line_height, scale)),
            ascent: (multiply(ascender, scale) + 63) >> 6,
            descent: multiply(descender, scale) >> 6,
            max_advance: round(multiply(max_advance, scale)),
            box_size: (
                extent(head.x_min(), head.x_max()),
                extent(head.y_min(), head.y_max()),
            ),
        };
        let hinting = HintOptions::auto_fallback().with_classic_cleartype(true);
        Ok(Self {
            scaler: ScalerFont::hinted(font, size as f32 / 64.0, hinting),
            strike: strike.map(|index| index as u32),
            encoding,
            scale,
            metrics,
        })
    }

    pub fn metrics(&self) -> Metrics {
        self.metrics
    }

    /// The 16-bit characters of the font in ascending order.
    pub fn characters(&self) -> impl Iterator<Item = (u16, GlyphId)> {
        let font = self.scaler.font();
        let map = font.charmap();
        // U+FFFF is not a character.
        (0..u16::MAX).filter_map(move |code| {
            let glyph = map.map_code(self.encoding, code.into())?;
            (glyph.to_u32() < font.num_glyphs()).then_some((code, glyph))
        })
    }

    pub fn draw(&self, glyph: GlyphId) -> Result<Glyph, Error> {
        if let Some(bitmap) = self.bitmap(glyph) {
            return Ok(bitmap);
        }
        let mut pen = Pen::default();
        let missing = || Error::Outline("the glyph has no outline".to_owned());
        let outline = self.scaler.outline(glyph).ok_or_else(missing)?;
        let drawn = outline
            .draw(DrawMemory::Scratch, &mut pen)
            .map_err(|error| Error::Outline(error.to_string()))?;
        let advance = match drawn.h_advance {
            Some(advance) if outline.source() == OutlineSource::Glyf => advance as i32,
            _ => round(self.table_advance(glyph)) as i32,
        };
        let outline = pen.finish();
        let bounds = outline.bounds();
        if bounds.width.max(bounds.height) > MAX_GLYPH_SIZE {
            return Err(Error::TooLarge(bounds.width, bounds.height));
        }
        Ok(Glyph {
            left: bounds.left,
            top: bounds.top,
            advance,
            width: bounds.width,
            height: bounds.height,
            pixels: outline.render(),
        })
    }

    /// The advance in 1/64 pixels.
    fn table_advance(&self, glyph: GlyphId) -> i64 {
        let advance = self.scaler.font().glyph_metrics().h_advance_exact(glyph);
        multiply(advance.round().to_i32().into(), self.scale)
    }

    /// The glyph from the bitmaps for this size.
    fn bitmap(&self, glyph: GlyphId) -> Option<Glyph> {
        let strikes = self.scaler.font().bitmap_strikes();
        let bitmap = strikes.get(self.strike?)?.get(glyph)?;
        let Pixels::Mask(mask) = bitmap.pixels() else {
            return None;
        };
        let advance = match bitmap.h_advance()? {
            0 => (self.table_advance(glyph) >> 6) as i32,
            advance => advance as i32,
        };
        Some(Glyph {
            left: bitmap.inner_x_bearing(),
            top: bitmap.inner_y_bearing(),
            advance,
            width: bitmap.width() as usize,
            height: bitmap.height() as usize,
            pixels: mask.pixels().collect(),
        })
    }
}

fn number<const N: usize>(data: &[u8], offset: usize) -> Option<usize> {
    let bytes = data.get(offset..)?.first_chunk::<N>()?;
    Some(
        bytes
            .iter()
            .fold(0, |value, &byte| value << 8 | usize::from(byte)),
    )
}

/// The offset of a table's entry in the directory of the first font.
fn find_entry(data: &[u8], tag: &[u8; 4]) -> Option<usize> {
    let directory = if data.starts_with(b"ttcf") {
        number::<4>(data, 12)?
    } else {
        0
    };
    let count = number::<2>(data, directory + 4)?;
    let mut entries = (0..count).map(|i| directory + 12 + 16 * i);
    entries.find(|&entry| data.get(entry..entry + 4) == Some(tag))
}

/// Some fonts define more functions than they announce. FreeType has room for
/// at least 64 in every font.
fn raise_function_limit(data: &mut [u8]) {
    const LIMIT: usize = 20;
    let Some(entry) = find_entry(data, b"maxp") else {
        return;
    };
    let (start, len) = (number::<4>(data, entry + 8), number::<4>(data, entry + 12));
    if let (Some(start), Some(LIMIT..)) = (start, len.map(|len| len.saturating_sub(2)))
        && number::<2>(data, start + LIMIT).is_some_and(|limit| limit < 64)
    {
        data[start + LIMIT..][..2].copy_from_slice(&64_u16.to_be_bytes());
    }
}

/// Fonts from Apple have the tables for bitmaps under other names, and the
/// index lacks the end of the last bitmap.
fn adapt_bitmap_tables(data: &mut Vec<u8>) {
    if find_entry(data, b"EBLC").is_some() {
        return;
    }
    let (Some(index), Some(bitmaps)) = (find_entry(data, b"bloc"), find_entry(data, b"bdat"))
    else {
        return;
    };
    let table = number::<4>(data, index + 8)
        .zip(number::<4>(data, index + 12))
        .and_then(|(start, len)| data.get(start..)?.get(..len));
    let Some(mut table) = table.map(<[u8]>::to_vec) else {
        return;
    };
    table.extend([0; 4]);
    let place = [data.len() as u32, table.len() as u32].map(u32::to_be_bytes);
    data.extend(table);
    data[index..index + 4].copy_from_slice(b"EBLC");
    data[index + 8..index + 16].copy_from_slice(place.as_flattened());
    data[bitmaps..bitmaps + 4].copy_from_slice(b"EBDT");
}

/// Fonts with colored pictures can have outlines too, but only as placeholders.
fn has_outlines(font: &FontRef) -> bool {
    let has = |tag: &[u8; 4]| font.data_for_tag(Tag::new(tag)).is_some();
    [b"glyf", b"CFF ", b"CFF2"].into_iter().any(has)
        && ![b"sbix", b"CBLC", b"CBDT"].into_iter().any(has)
}

/// The last encoding for all of Unicode, or else the last one for a part.
fn unicode_encoding(font: &Font) -> Option<Encoding> {
    let encodings: Vec<Encoding> = font
        .charmap()
        .encodings()
        .filter(|encoding| encoding.kind() == EncodingKind::Unicode)
        .collect();
    let is_full = |encoding: &&Encoding| matches!(encoding.sfnt_ids(), Some((3, 10) | (0, 4)));
    let full = encodings.iter().rfind(is_full);
    full.or(encodings.last()).copied()
}

/// The ascender, the descender and the line height in font units.
fn vertical_metrics(font: &Font, hhea: &skrifa::raw::tables::hhea::Hhea) -> (i64, i64, i64) {
    let with_gap = |ascender: i16, descender: i16, gap: i16| {
        let [ascender, descender, gap] = [ascender, descender, gap].map(i64::from);
        (ascender, descender, ascender - descender + gap)
    };
    let table = with_gap(
        hhea.ascender().to_i16(),
        hhea.descender().to_i16(),
        hhea.line_gap().to_i16(),
    );
    let Ok(os2) = font.tables().os2() else {
        return table;
    };
    let typographic = with_gap(
        os2.s_typo_ascender(),
        os2.s_typo_descender(),
        os2.s_typo_line_gap(),
    );
    if os2
        .fs_selection()
        .contains(SelectionFlags::USE_TYPO_METRICS)
    {
        typographic
    } else if (table.0, table.1) != (0, 0) {
        table
    } else if (typographic.0, typographic.1) != (0, 0) {
        typographic
    } else {
        let descent = (os2.us_win_descent() as i16).wrapping_neg();
        with_gap(os2.us_win_ascent() as i16, descent, 0)
    }
}

/// Collects the contours of an outline.
#[derive(Default)]
struct Pen {
    outline: Outline,
    contour: Vec<Point>,
}

fn point(x: f32, y: f32, kind: Kind) -> Point {
    let convert = |v: f32| (v * 64.0).floor() as i32;
    Point {
        x: convert(x),
        y: convert(y),
        kind,
    }
}

/// Whether a font can leave out a point because it is halfway between two
/// control points. The path has it rounded towards zero, but the rasterizer
/// needs it unrounded.
fn is_implied(a: Point, point: Point, b: Point) -> bool {
    let middle = |a: i32, b: i32| (i64::from(a) + i64::from(b)) / 2;
    (a.kind, b.kind) == (Kind::Conic, Kind::Conic)
        && point.kind == Kind::On
        && i64::from(point.x) == middle(a.x, b.x)
        && i64::from(point.y) == middle(a.y, b.y)
}

impl Pen {
    fn end_contour(&mut self) {
        let mut points = std::mem::take(&mut self.contour);
        if points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        let count = points.len();
        let needed = (0..count).map(|i| {
            let (before, after) = (points[(i + count - 1) % count], points[(i + 1) % count]);
            !is_implied(before, points[i], after)
        });
        let needed: Vec<bool> = needed.collect();
        let mut needed = needed.into_iter();
        points.retain(|_| needed.next() == Some(true));
        if !points.is_empty() {
            self.outline.add_contour(points);
        }
    }

    fn finish(mut self) -> Outline {
        self.end_contour();
        self.outline
    }
}

impl PathSink for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.end_contour();
        self.contour.push(point(x, y, Kind::On));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.contour.push(point(x, y, Kind::On));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.contour
            .extend([point(cx0, cy0, Kind::Conic), point(x, y, Kind::On)]);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.contour.extend([
            point(cx0, cy0, Kind::Cubic),
            point(cx1, cy1, Kind::Cubic),
            point(x, y, Kind::On),
        ]);
    }

    fn close(&mut self) {
        self.end_contour();
    }
}
