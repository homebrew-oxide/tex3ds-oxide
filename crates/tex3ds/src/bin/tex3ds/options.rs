// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2017-2022 Michael Theall (mtheall)

use rg_etc1::Quality;
use std::cmp::Ordering;
use std::fs;
use tex3ds::atlas::Border;
use tex3ds::compress::Compression;
use tex3ds::encode::Format;
use tex3ds::getopt::{Flag, Parser};
use tex3ds::image::Filter;
use tex3ds::texture::{Cube, FormatChoice};

/// Stops files that include each other.
const MAX_INCLUDES: usize = 256;

const fn flag(short: char, long: &'static str, has_value: bool) -> Flag {
    Flag {
        short,
        long,
        has_value,
    }
}

const FLAGS: [Flag; 17] = [
    flag('a', "atlas", false),
    flag('b', "border", true),
    flag('c', "cubemap", false),
    flag('d', "depends", true),
    flag('f', "format", true),
    flag('H', "header", true),
    flag('h', "help", false),
    flag('i', "include", true),
    flag('m', "mipmap", true),
    flag('o', "output", true),
    flag('p', "preview", true),
    flag('q', "quality", true),
    flag('r', "raw", false),
    flag('s', "skybox", false),
    flag('t', "trim", false),
    flag('v', "version", false),
    flag('z', "compress", true),
];

const FORMATS: [(&str, FormatChoice); 30] = [
    ("a", FormatChoice::Fixed(Format::A8)),
    ("a4", FormatChoice::Fixed(Format::A4)),
    ("a8", FormatChoice::Fixed(Format::A8)),
    ("auto-etc1", FormatChoice::AutoEtc1),
    ("auto-l4", FormatChoice::AutoL4),
    ("auto-l8", FormatChoice::AutoL8),
    ("etc1", FormatChoice::Fixed(Format::Etc1)),
    ("etc1a4", FormatChoice::Fixed(Format::Etc1A4)),
    ("hilo", FormatChoice::Fixed(Format::Hilo88)),
    ("hilo8", FormatChoice::Fixed(Format::Hilo88)),
    ("hilo88", FormatChoice::Fixed(Format::Hilo88)),
    ("l", FormatChoice::Fixed(Format::L8)),
    ("l4", FormatChoice::Fixed(Format::L4)),
    ("l8", FormatChoice::Fixed(Format::L8)),
    ("la", FormatChoice::Fixed(Format::La88)),
    ("la4", FormatChoice::Fixed(Format::La44)),
    ("la44", FormatChoice::Fixed(Format::La44)),
    ("la8", FormatChoice::Fixed(Format::La88)),
    ("la88", FormatChoice::Fixed(Format::La88)),
    ("rgb", FormatChoice::Fixed(Format::Rgb888)),
    ("rgb565", FormatChoice::Fixed(Format::Rgb565)),
    ("rgb8", FormatChoice::Fixed(Format::Rgb888)),
    ("rgb888", FormatChoice::Fixed(Format::Rgb888)),
    ("rgba", FormatChoice::Fixed(Format::Rgba8888)),
    ("rgba4", FormatChoice::Fixed(Format::Rgba4444)),
    ("rgba444", FormatChoice::Fixed(Format::Rgba4444)),
    ("rgba4444", FormatChoice::Fixed(Format::Rgba4444)),
    ("rgba5551", FormatChoice::Fixed(Format::Rgba5551)),
    ("rgba8", FormatChoice::Fixed(Format::Rgba8888)),
    ("rgba8888", FormatChoice::Fixed(Format::Rgba8888)),
];

const COMPRESSIONS: [(&str, Compression); 8] = [
    ("auto", Compression::Auto),
    ("huff", Compression::Huffman),
    ("huffman", Compression::Huffman),
    ("lz10", Compression::Lz10),
    ("lz11", Compression::Lz11),
    ("lzss", Compression::Lz10),
    ("none", Compression::None),
    ("rle", Compression::Rle),
];

const FILTERS: [(&str, Filter); 30] = [
    ("bartlett", Filter::Bartlett),
    ("bessel", Filter::Jinc),
    ("blackman", Filter::Blackman),
    ("bohman", Filter::Bohman),
    ("box", Filter::Box),
    ("catrom", Filter::Catrom),
    ("cosine", Filter::Cosine),
    ("cubic", Filter::Cubic),
    ("gaussian", Filter::Gaussian),
    ("hamming", Filter::Hamming),
    ("hanning", Filter::Hann),
    ("hermite", Filter::Hermite),
    ("jinc", Filter::Jinc),
    ("kaiser", Filter::Kaiser),
    ("lagrange", Filter::Lagrange),
    ("lanczos", Filter::Lanczos),
    ("lanczos-radius", Filter::LanczosRadius),
    ("lanczos-sharp", Filter::LanczosSharp),
    ("lanczos2", Filter::Lanczos2),
    ("lanczos2-sharp", Filter::Lanczos2Sharp),
    ("mitchell", Filter::Mitchell),
    ("parzen", Filter::Parzen),
    ("point", Filter::Point),
    ("quadratic", Filter::Quadratic),
    ("robidoux", Filter::Robidoux),
    ("robidoux-sharp", Filter::RobidouxSharp),
    ("sinc", Filter::Sinc),
    ("spline", Filter::Spline),
    ("triangle", Filter::Triangle),
    ("welsh", Filter::Welch),
];

const QUALITIES: [(&str, Quality); 4] = [
    ("low", Quality::Low),
    ("medium", Quality::Medium),
    ("med", Quality::Medium),
    ("high", Quality::High),
];

const BORDERS: [(&str, Border); 3] = [
    (
        "none",
        Border {
            transparent: 0,
            edge: 0,
        },
    ),
    (
        "transparent",
        Border {
            transparent: 1,
            edge: 0,
        },
    ),
    (
        "edge",
        Border {
            transparent: 0,
            edge: 1,
        },
    ),
];

/// What the texture is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Single,
    Atlas,
    Cube(Cube),
}

/// What the program should do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Convert,
    ShowHelp,
    ShowVersion,
}

#[derive(Debug)]
pub struct Options {
    pub depends: Option<String>,
    pub header: Option<String>,
    pub output: Option<String>,
    pub preview: Option<String>,
    pub inputs: Vec<String>,
    pub format: FormatChoice,
    pub filter: Option<Filter>,
    pub quality: Quality,
    pub compression: Compression,
    pub mode: Mode,
    pub border: Border,
    pub trim: bool,
    pub raw: bool,
    includes: usize,
}

impl Options {
    pub fn new() -> Self {
        Self {
            depends: None,
            header: None,
            output: None,
            preview: None,
            inputs: Vec::new(),
            format: FormatChoice::Fixed(Format::Rgba8888),
            filter: None,
            quality: Quality::Medium,
            compression: Compression::Auto,
            mode: Mode::Single,
            border: Border::default(),
            trim: false,
            raw: false,
            includes: 0,
        }
    }

    /// Reads arguments. Relative paths start at `directory`.
    pub fn parse(&mut self, args: Vec<String>, directory: &str) -> Result<Action, String> {
        let mut parser = Parser::new(&FLAGS, args);
        loop {
            let (name, value) = match parser.next_option() {
                Ok(Some(option)) => option,
                Ok(None) => break,
                Err(error) => {
                    return Err(format!(
                        "tex3ds: {error}\nInvalid option '{}'",
                        error.option
                    ));
                }
            };
            let path = || resolve(directory, &value);
            match name {
                'a' => self.mode = Mode::Atlas,
                'b' => self.border = exact(&BORDERS, &value, "border option")?,
                'c' => self.mode = Mode::Cube(Cube::Cubemap),
                'd' => self.depends = Some(path()),
                'f' => self.format = closest(&FORMATS, &value, "format option")?,
                'H' => self.header = Some(path()),
                'h' => return Ok(Action::ShowHelp),
                'i' => match self.include(&path())? {
                    Action::Convert => {}
                    action => return Ok(action),
                },
                'm' => self.filter = Some(closest(&FILTERS, &value, "mipmap filter type")?),
                'o' => self.output = Some(path()),
                'p' => self.preview = Some(path()),
                'q' => self.quality = exact(&QUALITIES, &value, "ETC1 quality")?,
                'r' => self.raw = true,
                's' => self.mode = Mode::Cube(Cube::Skybox),
                't' => self.trim = true,
                'v' => return Ok(Action::ShowVersion),
                'z' => self.compression = closest(&COMPRESSIONS, &value, "compression option")?,
                _ => unreachable!("every option is handled"),
            }
        }
        if let (Mode::Cube(cube), true) = (self.mode, self.border != Border::default()) {
            let kind = if cube == Cube::Cubemap {
                "cubemaps"
            } else {
                "skyboxes"
            };
            return Err(format!("--border cannot be applied to {kind}"));
        }
        let operands = parser.into_operands();
        self.inputs
            .extend(operands.iter().map(|path| resolve(directory, path)));
        Ok(Action::Convert)
    }

    fn include(&mut self, path: &str) -> Result<Action, String> {
        self.includes += 1;
        if self.includes > MAX_INCLUDES {
            return Err("Too many options files".to_owned());
        }
        let text = fs::read(path)
            .map_err(|error| format!("Failed to open options file '{path}': {error}"))?;
        let directory = match path.rsplit_once('/') {
            Some(("", _)) => "/",
            Some((directory, _)) => directory,
            None => "",
        };
        self.parse(split_options(&text)?, directory)
    }
}

/// Finds the value with this name.
fn exact<T: Copy>(table: &[(&str, T)], name: &str, what: &str) -> Result<T, String> {
    let entry = table
        .iter()
        .find(|(entry, _)| entry.eq_ignore_ascii_case(name));
    entry
        .map(|&(_, value)| value)
        .ok_or_else(|| format!("Invalid {what} '{name}'"))
}

/// Finds the value with this name, or the next one in alphabetical order.
/// Build scripts may depend on that by accident, so this is not an error.
fn closest<T: Copy>(table: &[(&str, T)], name: &str, what: &str) -> Result<T, String> {
    let lower = |text: &str| text.to_ascii_lowercase();
    let mut entries = table.iter();
    let entry = entries.find(|(entry, _)| (*entry).cmp(lower(name).as_str()) != Ordering::Less);
    let &(entry, value) = entry.ok_or_else(|| format!("Invalid {what} '{name}'"))?;
    if entry != lower(name) {
        eprintln!("Unknown {what} '{name}', using '{entry}'");
    }
    Ok(value)
}

fn resolve(directory: &str, path: &str) -> String {
    let path = if path.len() > 1 && path.starts_with('/') {
        path.to_owned()
    } else if directory.is_empty() || directory.ends_with('/') {
        format!("{directory}{path}")
    } else {
        format!("{directory}/{path}")
    };
    path.strip_prefix("./").map(str::to_owned).unwrap_or(path)
}

/// Splits the text of an options file at white space. Double quotes keep white
/// space, and inside of them a backslash keeps the next character.
fn split_options(text: &[u8]) -> Result<Vec<String>, String> {
    let mut options = Vec::new();
    let mut option = Vec::new();
    let mut quoted = false;
    let mut bytes = text.iter().copied();
    while let Some(byte) = bytes.next() {
        match byte {
            b'"' => quoted = !quoted,
            b'\\' if quoted => option.push(
                bytes
                    .next()
                    .ok_or("Reached end of options file at partially escaped character")?,
            ),
            b' ' | b'\t'..=b'\r' if !quoted => {
                if !option.is_empty() {
                    options.push(std::mem::take(&mut option));
                }
            }
            _ => option.push(byte),
        }
    }
    if quoted {
        return Err("Reached end of options file at partially quoted string".to_owned());
    }
    if !option.is_empty() {
        options.push(option);
    }
    let text = |option| String::from_utf8(option).map_err(|_| "Options file is not UTF-8 text");
    Ok(options.into_iter().map(text).collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_sorted_and_documented() {
        let usage = include_str!("usage.txt");
        let documented = |flag: &str, name: &str| {
            let text = format!("-{flag} {name}");
            let ends = |rest: &str| rest.starts_with([',', '\n', ' ']);
            usage
                .match_indices(&text)
                .any(|(at, _)| ends(&usage[at + text.len()..]))
        };
        fn names<T>(table: &[(&'static str, T)]) -> Vec<&'static str> {
            table.iter().map(|&(name, _)| name).collect()
        }
        for (flag, names, hidden) in [
            ("f", names(&FORMATS), &["rgba4444"][..]),
            ("m", names(&FILTERS), &[]),
            ("z", names(&COMPRESSIONS), &[]),
        ] {
            assert!(names.is_sorted());
            for name in names {
                assert!(documented(flag, name) || hidden.contains(&name), "{name}");
            }
        }
    }

    #[test]
    fn splits_options_files() {
        let text = b" -o  \"a b\\\"\\\\.t3x\"\n\tc\\d \"\" e\"f g\"h";
        let expected = ["-o", "a b\"\\.t3x", "c\\d", "ef gh"];
        assert_eq!(split_options(text).unwrap(), expected);
        assert!(split_options(b"\"abc").is_err());
        assert!(split_options(b"\"abc\\").is_err());
    }

    #[test]
    fn resolves_paths() {
        assert_eq!(resolve("", "a.png"), "a.png");
        assert_eq!(resolve("dir", "a.png"), "dir/a.png");
        assert_eq!(resolve("dir", "/a.png"), "/a.png");
        assert_eq!(resolve("./dir", "a.png"), "dir/a.png");
        assert_eq!(resolve("/", "a.png"), "/a.png");
    }

    #[test]
    fn picks_the_next_name() {
        assert_eq!(
            closest(&FORMATS, "RGBA4", ""),
            Ok(FormatChoice::Fixed(Format::Rgba4444))
        );
        assert_eq!(
            closest(&FORMATS, "rgb5", ""),
            Ok(FormatChoice::Fixed(Format::Rgb565))
        );
        assert!(closest(&FORMATS, "xyz", "").is_err());
    }

    #[test]
    fn rejects_borders_for_cubes() {
        let args = ["-c", "-b", "edge", "a.png"].map(str::to_owned).to_vec();
        assert!(Options::new().parse(args, "").is_err());
    }
}
