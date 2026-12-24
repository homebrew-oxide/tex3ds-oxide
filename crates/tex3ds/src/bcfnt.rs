// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2019-2021 Michael Theall (mtheall)
// Copyright (c) 2019-2021 piepie62

//! Fonts in the BCFNT format.

use crate::encode::TILE;
use crate::face::{self, Face};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::{self, Write};

/// The width and height of the pictures that hold the glyphs.
const SHEET_SIDE: usize = 1024;
const SHEET_SIZE: usize = SHEET_SIDE * SHEET_SIDE / 2;
const SHEET_ALIGN: usize = 0x80;

/// The number of the format with 4 bits of alpha.
const ALPHA4: u16 = 0xB;

const HEADER_SIZE: usize = 0x14;
const INFO_SIZE: usize = 0x20;
const SHEETS_SIZE: usize = 0x20;
const WIDTHS_SIZE: usize = 0x10;
const MAP_SIZE: usize = 0x14;

/// Shorter runs of characters share one map.
const MIN_RUN: u16 = 7;

/// A limit for the memory that glyphs need.
const MAX_PIXELS: usize = 1 << 29;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The file ends too early, or a part of it makes no sense.
    Damaged,
    BigEndian,
    /// Only pictures with 4 bits of alpha can be read.
    Format,
    /// The glyphs do not fit into cells of 255x255 pixels.
    CellTooLarge,
    /// All glyphs together need too much memory.
    TooManyPixels,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Damaged => "The BCFNT file is damaged",
            Self::BigEndian => "No support for big-endian BCFNTs yet",
            Self::Format => "No formats except for 4-bit alpha currently supported",
            Self::CellTooLarge => "The font size is too large",
            Self::TooManyPixels => "The font has too many large glyphs",
        })
    }
}

impl std::error::Error for Error {}

/// Which characters to take from a font.
#[derive(Clone, Debug)]
pub struct Filter {
    pub codes: BTreeSet<u16>,
    /// Whether to leave out the codes instead of everything else.
    pub is_blacklist: bool,
}

impl Filter {
    fn allows(&self, code: u16) -> bool {
        self.codes.contains(&code) != self.is_blacklist
    }
}

/// A character that was left out, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub code: u16,
    pub error: face::Error,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Widths {
    left: i8,
    glyph: u8,
    advance: u8,
}

#[derive(Clone, Debug)]
struct Glyph {
    widths: Widths,
    /// The number of rows above the baseline.
    ascent: i32,
    width: usize,
    /// Alpha from 0 to 15, row by row from the top.
    pixels: Vec<u8>,
}

impl Glyph {
    /// The number of rows from the baseline down to the last visible pixel.
    fn descent(&self) -> i32 {
        let last = self.pixels.iter().rposition(|&alpha| alpha != 0);
        last.map_or(0, |last| (last / self.width) as i32 + 1 - self.ascent)
    }
}

/// A font that can be written as a BCFNT file.
#[derive(Clone, Debug, Default)]
pub struct Font {
    glyphs: BTreeMap<u16, Glyph>,
    /// The glyph for characters that the font does not have.
    alternative: u16,
    line_feed: u8,
    height: u8,
    width: u8,
    ascent: u8,
    max_width: u8,
    cell_width: u8,
    cell_height: u8,
    /// Whether short runs of characters share a map.
    joins_runs: bool,
}

/// How the glyphs are placed on sheets.
struct Grid {
    cell_width: usize,
    cell_height: usize,
    columns: usize,
    rows: usize,
}

impl Grid {
    fn cells(&self) -> usize {
        self.columns * self.rows
    }

    /// The first pixel of a cell on its sheet. Cells have a free pixel on
    /// the left and above.
    fn origin(&self, cell: usize) -> (usize, usize) {
        let (row, column) = (cell / self.columns, cell % self.columns);
        (
            column * (self.cell_width + 1) + 1,
            row * (self.cell_height + 1) + 1,
        )
    }
}

/// The byte of a pixel in a sheet, and by how much its value is shifted.
/// Tiles are stored in Morton order.
fn place(x: usize, y: usize, sheet_width: usize) -> (usize, u32) {
    let spread = |v: usize| v & 1 | (v & 2) << 1 | (v & 4) << 2;
    let tile = y / TILE * (sheet_width / TILE) + x / TILE;
    let index = tile * TILE * TILE + (spread(x % TILE) | spread(y % TILE) << 1);
    (index / 2, if index % 2 == 0 { 0 } else { 4 })
}

impl Font {
    pub fn is_empty(&self) -> bool {
        self.glyphs.is_empty()
    }

    /// The number of glyphs.
    pub fn len(&self) -> usize {
        self.glyphs.len()
    }

    /// Adds the characters of a face that the font does not have yet.
    pub fn add_face(&mut self, face: &Face, filter: &Filter) -> Result<Vec<Skipped>, Error> {
        // Upstream keeps only the low bits of all of these.
        let metrics = face.metrics();
        self.line_feed = self.line_feed.max(metrics.line_height as u8);
        self.width = self.width.max(metrics.box_size.0 as u8);
        self.height = self.height.max(metrics.box_size.1 as u8);
        self.max_width = self.max_width.max(metrics.max_advance as u8);
        let mut ascent = i32::from(self.ascent.max(metrics.ascent as u8));
        let mut descent = metrics.descent as i32;

        let mut skipped = Vec::new();
        let mut size: usize = self.glyphs.values().map(|glyph| glyph.pixels.len()).sum();
        for (code, index) in face.characters() {
            if self.glyphs.contains_key(&code) || !filter.allows(code) {
                continue;
            }
            let glyph = match face.draw(index) {
                Ok(glyph) => glyph,
                Err(error) => {
                    skipped.push(Skipped { code, error });
                    continue;
                }
            };
            size += glyph.pixels.len();
            if size > MAX_PIXELS {
                return Err(Error::TooManyPixels);
            }
            ascent = ascent.max(glyph.top);
            descent = descent.min(glyph.top - glyph.height as i32);
            self.max_width = self.max_width.max(glyph.width as u8);
            let glyph = Glyph {
                widths: Widths {
                    left: glyph.left as i8,
                    glyph: glyph.width as u8,
                    advance: glyph.advance as u8,
                },
                ascent: glyph.top,
                width: glyph.width,
                pixels: glyph.pixels.iter().map(|alpha| alpha >> 4).collect(),
            };
            self.glyphs.insert(code, glyph);
        }
        if self.glyphs.is_empty() {
            return Ok(skipped);
        }

        // Glyphs of an earlier font can go down further.
        let lowest = self.glyphs.values().map(Glyph::descent).max();
        let height = i32::from(self.cell_height)
            .max(ascent - descent)
            .max(ascent + lowest.unwrap_or(0));
        self.ascent = u8::try_from(ascent).map_err(|_| Error::CellTooLarge)?;
        self.cell_height = u8::try_from(height).map_err(|_| Error::CellTooLarge)?;
        self.cell_width = self.max_width.saturating_add(1);
        self.joins_runs = true;
        let index = |code| {
            let is_known = self.glyphs.contains_key(&code);
            is_known.then(|| self.glyphs.range(..code).count() as u16)
        };
        self.alternative = [0xFFFD, u16::from(b'?'), u16::from(b' ')]
            .into_iter()
            .find_map(index)
            .unwrap_or(0);
        Ok(skipped)
    }

    /// Adds the characters of another font that this one does not have yet.
    pub fn add_font(&mut self, other: Self, filter: &Filter) -> Result<(), Error> {
        let below = |font: &Self| i32::from(font.cell_height) - i32::from(font.ascent);
        let below = below(self).max(below(&other));
        for (code, glyph) in other.glyphs {
            if filter.allows(code) {
                self.glyphs.entry(code).or_insert(glyph);
            }
        }
        self.ascent = self.ascent.max(other.ascent);
        self.cell_height =
            u8::try_from(i32::from(self.ascent) + below).map_err(|_| Error::CellTooLarge)?;
        self.cell_width = self.cell_width.max(other.cell_width);
        self.line_feed = self.line_feed.max(other.line_feed);
        self.height = self.height.max(other.height);
        self.width = self.width.max(other.width);
        self.max_width = self.cell_width;
        self.joins_runs = false;
        Ok(())
    }

    fn grid(&self) -> Grid {
        let (cell_width, cell_height) = (self.cell_width.into(), self.cell_height.into());
        Grid {
            cell_width,
            cell_height,
            columns: SHEET_SIDE / (cell_width + 1),
            rows: SHEET_SIDE / (cell_height + 1),
        }
    }

    /// Writes a BCFNT file. The font must not be empty.
    pub fn write(&self, mut out: impl Write) -> io::Result<()> {
        let grid = self.grid();
        let glyphs: Vec<&Glyph> = self.glyphs.values().collect();
        let sheets = glyphs.chunks(grid.cells());
        let maps = self.maps();

        let sheets_info = HEADER_SIZE + INFO_SIZE;
        let sheet_data = (sheets_info + SHEETS_SIZE).next_multiple_of(SHEET_ALIGN);
        let widths = sheet_data + sheets.len() * SHEET_SIZE;
        let widths_size = WIDTHS_SIZE + (3 * glyphs.len()).next_multiple_of(4);
        let first_map = widths + widths_size;
        let file_size = first_map + maps.iter().map(Map::size).sum::<usize>();

        let mut data = Vec::new();
        data.extend(b"CFNT");
        put16(&mut data, &[0xFEFF, HEADER_SIZE]);
        data.extend([0, 0, 0, 3]);
        put32(&mut data, &[file_size, 3 + maps.len()]);

        data.extend(b"FINF");
        put32(&mut data, &[INFO_SIZE]);
        data.extend([1, self.line_feed]);
        put16(&mut data, &[self.alternative.into()]);
        // The width of unknown characters, and the encoding.
        data.extend([0, 0, 0, 1]);
        put32(&mut data, &[sheets_info + 8, widths + 8, first_map + 8]);
        data.extend([self.height, self.width, self.ascent, 0]);

        data.extend(b"TGLP");
        put32(&mut data, &[SHEETS_SIZE]);
        data.extend([
            self.cell_width,
            self.cell_height,
            self.ascent,
            self.max_width,
        ]);
        put32(&mut data, &[SHEET_SIZE]);
        let numbers = [
            sheets.len(),
            ALPHA4.into(),
            grid.columns,
            grid.rows,
            SHEET_SIDE,
            SHEET_SIDE,
        ];
        put16(&mut data, &numbers);
        put32(&mut data, &[sheet_data]);
        data.resize(sheet_data, 0);
        out.write_all(&data)?;

        for glyphs in sheets {
            out.write_all(&self.sheet(&grid, glyphs))?;
        }

        data.clear();
        data.extend(b"CWDH");
        put32(&mut data, &[widths_size]);
        put16(&mut data, &[0, glyphs.len()]);
        put32(&mut data, &[0]);
        for Glyph { widths, .. } in &glyphs {
            data.extend([widths.left as u8, widths.glyph, widths.advance]);
        }
        data.resize(widths_size, 0);

        let mut end = first_map;
        for (i, map) in maps.iter().enumerate() {
            end += map.size();
            let next = if i + 1 == maps.len() { 0 } else { end + 8 };
            map.write(&mut data, next);
        }
        out.write_all(&data)
    }

    fn sheet(&self, grid: &Grid, glyphs: &[&Glyph]) -> Vec<u8> {
        let mut sheet = vec![0; SHEET_SIZE];
        for (cell, glyph) in glyphs.iter().enumerate() {
            let (left, top) = grid.origin(cell);
            let top = top + (i32::from(self.ascent) - glyph.ascent) as usize;
            for (i, alpha) in glyph.pixels.iter().enumerate() {
                if *alpha != 0 {
                    let (x, y) = (left + i % glyph.width, top + i / glyph.width);
                    let (byte, shift) = place(x, y, SHEET_SIDE);
                    sheet[byte] |= alpha << shift;
                }
            }
        }
        sheet
    }

    /// The glyphs of all characters. A run of characters has a map of its
    /// own, unless it is short.
    fn maps(&self) -> Vec<Map> {
        let mut runs: Vec<(u16, u16, u16)> = Vec::new();
        for (&code, index) in self.glyphs.keys().zip(0..) {
            match runs.last_mut() {
                Some((_, last, _)) if *last + 1 == code => *last = code,
                _ => runs.push((code, code, index)),
            }
        }
        let is_long = |&(first, last, _): &(u16, u16, u16)| last - first >= MIN_RUN - 1;
        let (long, short): (Vec<_>, Vec<_>) = runs
            .into_iter()
            .partition(|run| !self.joins_runs || is_long(run));
        let mut maps: Vec<Map> = long
            .into_iter()
            .map(|(first, last, index)| Map::Direct { first, last, index })
            .collect();
        if !short.is_empty() {
            let pairs = short
                .into_iter()
                .flat_map(|(first, last, index)| (first..=last).zip(index..));
            maps.push(Map::Scan(pairs.collect()));
        }
        maps
    }

    /// Reads a BCFNT file.
    pub fn read(data: &[u8]) -> Result<Self, Error> {
        let info = HEADER_SIZE;
        match read16(data, 4)? {
            0xFEFF => {}
            0xFFFE => return Err(Error::BigEndian),
            _ => return Err(Error::Damaged),
        }
        let [line_feed] = bytes(data, info + 9)?;
        let [height, width, ascent] = bytes(data, info + 0x1C)?;
        let codes = read_maps(data, read32(data, info + 0x18)?)?;

        let sheets = read32(data, info + 0x10)?;
        let [cell_width, cell_height, _, max_width] = bytes(data, sheets)?;
        if read16(data, sheets + 10)? != ALPHA4 {
            return Err(Error::Format);
        }
        let grid = Grid {
            cell_width: cell_width.into(),
            cell_height: cell_height.into(),
            columns: read16(data, sheets + 12)?.into(),
            rows: read16(data, sheets + 14)?.into(),
        };
        let sheet_width = usize::from(read16(data, sheets + 16)?);
        let sheet_height = usize::from(read16(data, sheets + 18)?);
        let fits = sheet_width.is_multiple_of(TILE)
            && sheet_height.is_multiple_of(TILE)
            && grid.columns * (grid.cell_width + 1) <= sheet_width
            && grid.rows * (grid.cell_height + 1) <= sheet_height;
        let sheet_size = sheet_width * sheet_height / 2;
        if !fits || read32(data, sheets + 4)? != sheet_size {
            return Err(Error::Damaged);
        }
        let sheet_count = usize::from(read16(data, sheets + 8)?);
        let sheet_data = data
            .get(read32(data, sheets + 20)?..)
            .and_then(|data| data.get(..sheet_size * sheet_count))
            .ok_or(Error::Damaged)?;

        let mut glyphs = BTreeMap::new();
        let mut size = 0;
        for (&index, &code) in &codes {
            let index = usize::from(index);
            if index >= grid.cells() * sheet_count {
                continue;
            }
            let sheet = &sheet_data[index / grid.cells() * sheet_size..][..sheet_size];
            let (left, top) = grid.origin(index % grid.cells());
            let mut pixels = Vec::with_capacity(grid.cell_width * grid.cell_height);
            for y in top..top + grid.cell_height {
                for x in left..left + grid.cell_width {
                    let (byte, shift) = place(x, y, sheet_width);
                    pixels.push(sheet[byte] >> shift & 0xF);
                }
            }
            size += pixels.len();
            if size > MAX_PIXELS {
                return Err(Error::TooManyPixels);
            }
            let glyph = Glyph {
                widths: Widths::default(),
                ascent: ascent.into(),
                width: grid.cell_width,
                pixels,
            };
            glyphs.entry(code).or_insert(glyph);
        }
        read_widths(data, read32(data, info + 0x14)?, &codes, &mut glyphs)?;
        Ok(Self {
            glyphs,
            alternative: 0,
            line_feed,
            height,
            width,
            ascent,
            max_width,
            cell_width,
            cell_height,
            joins_runs: false,
        })
    }
}

/// The characters of glyphs. The offset points behind the size of a map.
fn read_maps(data: &[u8], mut offset: usize) -> Result<BTreeMap<u16, u16>, Error> {
    /// More than a font can use, so a damaged list that goes in circles ends.
    const MAX_ENTRIES: usize = 1 << 20;
    let mut codes = BTreeMap::new();
    let mut entries = 0;
    while offset != 0 {
        let (first, last) = (read16(data, offset)?, read16(data, offset + 2)?);
        let content = offset + 12;
        let method = read16(data, offset + 4)?;
        entries += 1 + match method {
            2 => read16(data, content)?.into(),
            _ => usize::from(last.checked_sub(first).ok_or(Error::Damaged)?),
        };
        if entries > MAX_ENTRIES {
            return Err(Error::Damaged);
        }
        let mut add = |index: u16, code: u16| {
            // U+FFFF is not a character.
            if code != 0xFFFF {
                codes.entry(index).or_insert(code);
            }
        };
        match method {
            0 => {
                let start = read16(data, content)?;
                (start..=0xFFFF)
                    .zip(first..=last)
                    .for_each(|(index, code)| add(index, code));
            }
            1 => {
                for (i, code) in (first..=last).enumerate() {
                    add(read16(data, content + 2 * i)?, code);
                }
            }
            2 => {
                let pairs = (0..read16(data, content)?).map(|i| {
                    let pair = content + 2 + 4 * usize::from(i);
                    Ok((read16(data, pair)?, read16(data, pair + 2)?))
                });
                // The first index counts if a character is there twice.
                let mut sorted = BTreeMap::new();
                for pair in pairs {
                    let (code, index) = pair?;
                    sorted.entry(code).or_insert(index);
                }
                sorted
                    .into_iter()
                    .for_each(|(code, index)| add(index, code));
            }
            _ => return Err(Error::Damaged),
        }
        offset = read32(data, offset + 8)?;
    }
    Ok(codes)
}

fn read_widths(
    data: &[u8],
    mut offset: usize,
    codes: &BTreeMap<u16, u16>,
    glyphs: &mut BTreeMap<u16, Glyph>,
) -> Result<(), Error> {
    let mut seen = BTreeSet::new();
    while offset != 0 {
        if !seen.insert(offset) {
            return Err(Error::Damaged);
        }
        let (first, last) = (read16(data, offset)?, read16(data, offset + 2)?);
        // Upstream writes the number of glyphs as the last index, for which
        // there is no glyph.
        for (i, index) in (first..=last).enumerate() {
            let glyph = codes.get(&index).and_then(|code| glyphs.get_mut(code));
            if let Some(glyph) = glyph {
                let [left, width, advance] = bytes(data, offset + 8 + 3 * i)?;
                glyph.widths = Widths {
                    left: left as i8,
                    glyph: width,
                    advance,
                };
            }
        }
        offset = read32(data, offset + 4)?;
    }
    Ok(())
}

/// A part of the table from characters to glyphs.
enum Map {
    /// The glyphs of a run of characters follow each other.
    Direct { first: u16, last: u16, index: u16 },
    /// Pairs of characters and glyphs.
    Scan(Vec<(u16, u16)>),
}

impl Map {
    fn size(&self) -> usize {
        MAP_SIZE
            + match self {
                Self::Direct { .. } => 4,
                Self::Scan(pairs) => 4 + 4 * pairs.len(),
            }
    }

    fn write(&self, data: &mut Vec<u8>, next: usize) {
        data.extend(b"CMAP");
        put32(data, &[self.size()]);
        let (range, method) = match self {
            Self::Direct { first, last, .. } => ([*first, *last], 0),
            Self::Scan(pairs) => ([pairs[0].0, pairs[pairs.len() - 1].0], 2),
        };
        put16(data, &[range[0].into(), range[1].into(), method, 0]);
        put32(data, &[next]);
        match self {
            Self::Direct { index, .. } => put16(data, &[(*index).into(), 0]),
            Self::Scan(pairs) => {
                put16(data, &[pairs.len()]);
                for &(code, index) in pairs {
                    put16(data, &[code.into(), index.into()]);
                }
                put16(data, &[0]);
            }
        }
    }
}

fn put16(data: &mut Vec<u8>, values: &[usize]) {
    data.extend(
        values
            .iter()
            .flat_map(|&value| (value as u16).to_le_bytes()),
    );
}

fn put32(data: &mut Vec<u8>, values: &[usize]) {
    data.extend(
        values
            .iter()
            .flat_map(|&value| (value as u32).to_le_bytes()),
    );
}

fn bytes<const N: usize>(data: &[u8], offset: usize) -> Result<[u8; N], Error> {
    let bytes = data.get(offset..).and_then(|data| data.first_chunk());
    bytes.copied().ok_or(Error::Damaged)
}

fn read16(data: &[u8], offset: usize) -> Result<u16, Error> {
    bytes(data, offset).map(u16::from_le_bytes)
}

fn read32(data: &[u8], offset: usize) -> Result<usize, Error> {
    bytes(data, offset).map(|bytes| u32::from_le_bytes(bytes) as usize)
}
