// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2019-2021 Michael Theall (mtheall)
// Copyright (c) 2019-2021 piepie62

//! Makes fonts for the Nintendo 3DS.

use std::collections::BTreeSet;
use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::process::ExitCode;
use tex3ds::bcfnt::{Filter, Font};
use tex3ds::face::{self, Face};
use tex3ds::getopt::{Flag, Parser};

const VERSION: &str = concat!(
    "mkbcfnt v2.3.0 (tex3ds-oxide ",
    env!("CARGO_PKG_VERSION"),
    ")
Copyright (c) 2019 - 2021
    Michael Theall (mtheall)
    piepie62

mkbcfnt is free software: you can redistribute it and/or modify
it under the terms of the GNU General Public License as published by
the Free Software Foundation, either version 3 of the License, or
(at your option) any later version.

mkbcfnt is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
GNU General Public License for more details.

You should have received a copy of the GNU General Public License
along with mkbcfnt.  If not, see <http://www.gnu.org/licenses/>.
"
);

const fn flag(short: char, long: &'static str, has_value: bool) -> Flag {
    Flag {
        short,
        long,
        has_value,
    }
}

const FLAGS: [Flag; 6] = [
    flag('b', "blacklist", true),
    flag('h', "help", false),
    flag('o', "output", true),
    flag('s', "size", true),
    flag('v', "version", false),
    flag('w', "whitelist", true),
];

fn main() -> ExitCode {
    let mut args = env::args_os().map(|arg| arg.into_string());
    let program = args
        .next()
        .and_then(Result::ok)
        .unwrap_or_else(|| "mkbcfnt".to_owned());
    let result = args
        .collect::<Result<_, _>>()
        .map_err(|arg| format!("Not UTF-8: {}", arg.to_string_lossy()).into())
        .and_then(|args| run(&program, args));
    match result {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(program: &str, args: Vec<String>) -> Result<ExitCode, Box<dyn Error>> {
    let mut output = String::new();
    let mut size = 22.0;
    let mut filter = Filter {
        codes: BTreeSet::new(),
        is_blacklist: true,
    };
    // Nothing is left to do if the output cannot be shown.
    let mut stdout = io::stdout();
    let mut parser = Parser::new(&FLAGS, args);
    loop {
        let (option, value) = match parser.next_option() {
            Ok(Some(option)) => option,
            Ok(None) => break,
            Err(error) => {
                eprintln!("{program}: {error}");
                let _ = write_usage(&mut stdout, program);
                return Ok(ExitCode::FAILURE);
            }
        };
        match option {
            'o' => output = value,
            's' => {
                size = parse_size(&value).ok_or_else(|| format!("Invalid point size '{value}'"))?;
            }
            'b' | 'w' => {
                match fs::read(&value) {
                    Ok(text) => filter.codes.extend(parse_list(&text)),
                    Err(error) => eprintln!("Error opening list file '{value}': {error}"),
                }
                filter.is_blacklist = option == 'b';
            }
            'h' => {
                let _ = write_usage(&mut stdout, program);
                return Ok(ExitCode::SUCCESS);
            }
            _ => {
                let _ = stdout.write_all(VERSION.as_bytes());
                return Ok(ExitCode::SUCCESS);
            }
        }
    }
    let inputs = parser.into_operands();
    if output.is_empty() {
        return Err("No output file provided".into());
    }
    if inputs.is_empty() {
        return Err("No input file provided".into());
    }

    let mut font = Font::default();
    for path in &inputs {
        add(&mut font, path, size, &filter)?;
    }
    if font.is_empty() {
        return Err("Empty font".into());
    }
    let write = |path: &str| -> io::Result<()> {
        let mut file = BufWriter::new(File::create(path)?);
        font.write(&mut file)?;
        file.flush()
    };
    write(&output).map_err(|error| format!("Failed to write '{output}': {error}"))?;
    let _ = writeln!(stdout, "Generated font with {} glyphs", font.len());
    Ok(ExitCode::SUCCESS)
}

fn write_usage(mut out: impl Write, program: &str) -> io::Result<()> {
    let usage = include_str!("usage.txt");
    write!(
        out,
        "Usage: {program} [OPTIONS...] <input1> [input2...]\n{usage}"
    )
}

fn add(font: &mut Font, path: &str, size: f64, filter: &Filter) -> Result<(), Box<dyn Error>> {
    let data = fs::read(path).map_err(|error| format!("fopen '{path}': {error}"))?;
    if data.len() < 4 {
        return Err("fread: Unexpected end-of-file".into());
    }
    if data.starts_with(b"CFNT") {
        font.add_font(Font::read(&data)?, filter)?;
        return Ok(());
    }
    let face = Face::new(data, size).map_err(|error| {
        // The messages of the original.
        match error {
            face::Error::NoCharacters => "FT_Select_Charmap: invalid charmap handle".to_owned(),
            face::Error::Size => format!("FT_Set_Char_Size: {error}"),
            _ => format!("FT_New_Face: {error}"),
        }
    })?;
    for skipped in font.add_face(&face, filter)? {
        eprintln!("Skipped U+{:04X}: {}", skipped.code, skipped.error);
    }
    Ok(())
}

/// Reads the number at the start of a text.
fn parse_size(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let size: f64 = (1..=text.len())
        .rev()
        .find_map(|end| text.get(..end)?.parse().ok())?;
    (size.is_finite() && size != 0.0).then_some(size)
}

/// Reads decimal, hexadecimal and octal numbers up to the first thing that is
/// not a number.
fn parse_list(mut text: &[u8]) -> Vec<u16> {
    let mut codes = Vec::new();
    loop {
        let is_space = |byte: &u8| byte.is_ascii_whitespace() || *byte == 0x0B;
        text = &text[text.iter().take_while(|byte| is_space(byte)).count()..];
        let is_negative = text.first() == Some(&b'-');
        let digits = &text[usize::from(is_negative || text.first() == Some(&b'+'))..];
        let (radix, digits) = match digits {
            [b'0', b'x' | b'X', digit, ..] if digit.is_ascii_hexdigit() => (16, &digits[2..]),
            [b'0', ..] => (8, digits),
            _ => (10, digits),
        };
        let mut value = 0_i64;
        let mut count = 0;
        for byte in digits {
            let Some(digit) = char::from(*byte).to_digit(radix) else {
                break;
            };
            value = value
                .saturating_mul(radix.into())
                .saturating_add(digit.into());
            count += 1;
        }
        if count == 0 {
            return codes;
        }
        codes.push(if is_negative { -value } else { value } as u16);
        text = &digits[count..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_the_start_of_a_text() {
        assert_eq!(parse_size("22"), Some(22.0));
        assert_eq!(parse_size(" 1.5pt"), Some(1.5));
        assert_eq!(parse_size("1e1e"), Some(10.0));
        for text in ["", "pt", "0", "0.0x", "inf", "nan", "1e999"] {
            assert_eq!(parse_size(text), None, "{text}");
        }
    }

    #[test]
    fn lists_have_numbers_in_three_forms() {
        assert_eq!(parse_list(b" 65\n0x42\t0103 +68"), [65, 66, 67, 68]);
        assert_eq!(parse_list(b"65,66"), [65]);
        assert_eq!(parse_list(b"65 A 66"), [65]);
        assert_eq!(parse_list(b"-1 65601"), [0xFFFF, 65]);
        assert_eq!(parse_list(b"08"), [0, 8]);
        assert!(parse_list(b"").is_empty());
    }
}
