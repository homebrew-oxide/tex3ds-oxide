// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2017-2022 Michael Theall (mtheall)

//! Converts images to textures for the Nintendo 3DS.

mod options;

use options::{Action, Mode, Options};
use std::collections::BTreeSet;
use std::env;
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write};
use std::process::ExitCode;
use tex3ds::image::{self, Image};
use tex3ds::texture::{self, FACES, MAX_SIZE, Source, SubImage};

const VERSION: &str = concat!(
    "tex3ds v2.3.0 (tex3ds-oxide ",
    env!("CARGO_PKG_VERSION"),
    ")
Copyright (c) 2017-2021 Michael Theall (mtheall)

tex3ds is free software: you can redistribute it and/or modify
it under the terms of the GNU General Public License as published by
the Free Software Foundation, either version 3 of the License, or
(at your option) any later version.

tex3ds is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
GNU General Public License for more details.

You should have received a copy of the GNU General Public License
along with tex3ds.  If not, see <http://www.gnu.org/licenses/>.
"
);

fn main() -> ExitCode {
    let mut args = env::args_os().map(|arg| arg.into_string());
    let program = args
        .next()
        .and_then(Result::ok)
        .unwrap_or_else(|| "tex3ds".to_owned());
    let mut options = Options::new();
    let action = args
        .collect::<Result<_, _>>()
        .map_err(|arg| format!("Not UTF-8: {}", arg.to_string_lossy()))
        .and_then(|args| options.parse(args, ""));
    // Nothing is left to do if the output cannot be shown.
    let mut stdout = io::stdout();
    let result = match action {
        Ok(Action::Convert) => convert(&options),
        Ok(Action::ShowHelp) => {
            let usage = include_str!("usage.txt");
            let _ = write!(stdout, "Usage: {program} [OPTIONS...] <input>\n{usage}");
            Ok(())
        }
        Ok(Action::ShowVersion) => {
            let _ = stdout.write_all(VERSION.as_bytes());
            Ok(())
        }
        Err(message) => Err(message.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn convert(options: &Options) -> Result<(), Box<dyn Error>> {
    let source = match (options.mode, options.inputs.as_slice()) {
        (_, []) => return Err(texture::Error::NoImages.into()),
        (Mode::Atlas, inputs) => {
            let mut images = Vec::new();
            let mut area = 0;
            for path in inputs {
                let image = load(path, options)?;
                area += image.width() * image.height();
                if area > MAX_SIZE * MAX_SIZE {
                    return Err(texture::Error::NoAtlas.into());
                }
                images.push((file_name(path).to_owned(), image));
            }
            Source::atlas(images, options.border)?
        }
        (Mode::Single, [path]) => Source::new(&load(path, options)?, options.border)?,
        (Mode::Cube(cube), [path]) => Source::cube(&load(path, options)?, cube)?,
        _ => return Err("Multiple inputs only supported with atlas mode".into()),
    };
    let subs = source.subs().to_vec();
    if options.output.is_some() || options.preview.is_some() {
        write_texture(source, options)?;
    }
    if let Some(path) = &options.depends {
        write(path, dependencies(options), "dependency file")?;
    }
    if let Some(path) = &options.header {
        write(path, c_header(path, &subs), "header")?;
    }
    Ok(())
}

fn load(path: &str, options: &Options) -> Result<Image, String> {
    let data = fs::read(path).map_err(|error| format!("Failed to open '{path}': {error}"))?;
    let extension = file_name(path)
        .rsplit_once('.')
        .map_or("", |(_, extension)| extension);
    let mut image = image::read(&data, extension)
        .map_err(|error| format!("Failed to read '{path}': {error}"))?;
    if options.trim
        && let Some(trimmed) = image.trim()
    {
        image = trimmed;
    }
    if options.border.edge > 0 {
        image = texture::add_edge(&image);
    }
    Ok(image)
}

fn write(path: &str, data: impl AsRef<[u8]>, what: &str) -> Result<(), String> {
    fs::write(path, data).map_err(|error| format!("Failed to open output {what}: {error}"))
}

fn write_texture(source: Source, options: &Options) -> Result<(), String> {
    let texture = source.encode(options.format, options.filter, options.quality);
    if let Some(path) = &options.preview {
        let (directory, name) = path.split_at(path.len() - file_name(path).len());
        let previews = texture.previews();
        for (i, image) in previews.iter().enumerate() {
            let face = if previews.len() > 1 {
                format!("{}_", FACES[i])
            } else {
                String::new()
            };
            let path = format!("{directory}{face}{name}");
            let written = image.to_png().map(|data| fs::write(path, data));
            if !matches!(written, Ok(Ok(()))) {
                eprintln!("Failed to output preview");
            }
        }
    }
    if let Some(path) = &options.output {
        let mut file = if options.raw {
            Vec::new()
        } else {
            texture.header()
        };
        let (method, data) = options.compression.compress(&texture.data);
        file.extend(data);
        write(path, file, "file")?;
        if options.compression == tex3ds::compress::Compression::Auto {
            let _ = writeln!(io::stdout(), "Used {method} for compression");
        }
    }
    Ok(())
}

/// A rule for make.
fn dependencies(options: &Options) -> String {
    let mut text = "# Generated by tex3ds\n".to_owned();
    let targets: Vec<&str> = options
        .output
        .iter()
        .chain(&options.header)
        .map(|s| &**s)
        .collect();
    if !targets.is_empty() {
        text += &format!("{}:", targets.join(" "));
        for path in BTreeSet::from_iter(&options.inputs) {
            text += &format!(" {path}");
        }
        text.push('\n');
    }
    text
}

/// Definitions with the index of every image.
fn c_header(path: &str, subs: &[SubImage]) -> String {
    let mut text = "/* Generated by tex3ds */\n#pragma once\n\n".to_owned();
    let prefix = identifier(file_name(path));
    // The other names are not at the start of an identifier.
    let digit = if prefix.starts_with(|c: char| c.is_ascii_digit()) {
        "_"
    } else {
        ""
    };
    for (i, sub) in subs.iter().enumerate() {
        let name = if sub.name.is_empty() {
            String::new()
        } else {
            identifier(&sub.name)
        };
        let line = if name.is_empty() || name.starts_with('_') {
            ""
        } else {
            "_"
        };
        let _ = writeln!(text, "#define {digit}{prefix}{line}{name}_idx {i}");
    }
    text
}

fn file_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// Makes an identifier from a file name without its extension.
fn identifier(name: &str) -> String {
    let name = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let first = name.bytes().next().is_some_and(is_plain);
    let start = if first { "" } else { "_" };
    let rest = name
        .bytes()
        .map(|byte| if is_plain(byte) { byte.into() } else { '_' });
    start.chars().chain(rest).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_identifiers() {
        assert_eq!(identifier("a-b.c.png"), "a_b_c");
        assert_eq!(identifier("-a.png"), "__a");
        assert_eq!(identifier(".png"), "_");
        assert_eq!(identifier("1a"), "1a");
    }

    #[test]
    fn headers_name_every_image() {
        let sub = |name: &str| SubImage {
            name: name.to_owned(),
            left: 0.0,
            top: 1.0,
            right: 1.0,
            bottom: 0.0,
        };
        let text = c_header("out/3d-art.h", &[sub("a.png"), sub("_b c.png"), sub("")]);
        let defines: Vec<&str> = text.lines().skip(3).collect();
        let expected = [
            "#define _3d_art_a_idx 0",
            "#define _3d_art_b_c_idx 1",
            "#define _3d_art_idx 2",
        ];
        assert_eq!(defines, expected);
    }
}
