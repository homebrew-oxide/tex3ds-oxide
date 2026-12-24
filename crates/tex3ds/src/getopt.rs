// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2017-2022 Michael Theall (mtheall)

//! Command line options in the style of `getopt_long`.
//!
//! Options and other arguments can be mixed, long options can be shortened as
//! long as they stay unique, and `--` ends the options.

use std::fmt;

/// An option of a program.
#[derive(Clone, Copy, Debug)]
pub struct Flag {
    pub short: char,
    pub long: &'static str,
    /// Whether a value has to follow.
    pub has_value: bool,
}

/// An argument that makes no sense.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    message: String,
    /// The option without its value.
    pub option: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

fn error(message: String, option: impl Into<String>) -> Error {
    Error {
        message,
        option: option.into(),
    }
}

/// Goes through the arguments of a program.
pub struct Parser<'a> {
    flags: &'a [Flag],
    args: std::vec::IntoIter<String>,
    /// What is left of an argument with short options.
    cluster: String,
    operands: Vec<String>,
}

impl<'a> Parser<'a> {
    /// `args` does not contain the name of the program.
    pub fn new(flags: &'a [Flag], args: Vec<String>) -> Self {
        Self {
            flags,
            args: args.into_iter(),
            cluster: String::new(),
            operands: Vec::new(),
        }
    }

    /// The next option by its short name, with its value or an empty string.
    pub fn next_option(&mut self) -> Result<Option<(char, String)>, Error> {
        while self.cluster.is_empty() {
            let Some(arg) = self.args.next() else {
                return Ok(None);
            };
            if arg == "--" {
                self.operands.extend(&mut self.args);
            } else if let Some(long) = arg.strip_prefix("--") {
                return self.long_option(long).map(Some);
            } else if arg.len() > 1 && arg.starts_with('-') {
                self.cluster = arg[1..].to_owned();
            } else {
                self.operands.push(arg);
            }
        }
        self.short_option().map(Some)
    }

    /// All arguments that are not options, once there are no more options.
    pub fn into_operands(self) -> Vec<String> {
        self.operands
    }

    fn short_option(&mut self) -> Result<(char, String), Error> {
        let name = self.cluster.remove(0);
        let flag = self.flags.iter().find(|flag| flag.short == name);
        let flag = flag.ok_or_else(|| error(format!("invalid option -- {name}"), name))?;
        if !flag.has_value {
            return Ok((name, String::new()));
        }
        let rest = std::mem::take(&mut self.cluster);
        let value = if rest.is_empty() {
            self.args.next()
        } else {
            Some(rest)
        };
        let missing = || error(format!("option requires an argument -- {name}"), name);
        Ok((name, value.ok_or_else(missing)?))
    }

    fn long_option(&mut self, arg: &str) -> Result<(char, String), Error> {
        let (name, value) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (arg, None),
        };
        let exact = self.flags.iter().find(|flag| flag.long == name);
        let mut similar = self.flags.iter().filter(|flag| flag.long.starts_with(name));
        let flag = match (exact, similar.next(), similar.next()) {
            (Some(flag), ..) | (None, Some(flag), None) => flag,
            (None, Some(_), Some(_)) => {
                return Err(error(
                    format!("option `--{name}' is ambiguous"),
                    format!("--{name}"),
                ));
            }
            (None, None, _) => {
                return Err(error(
                    format!("unrecognized option `--{name}'"),
                    format!("--{name}"),
                ));
            }
        };
        let value = match (flag.has_value, value) {
            (false, None) => String::new(),
            (false, Some(_)) => {
                let message = format!("option `--{}' doesn't allow an argument", flag.long);
                return Err(error(message, flag.short));
            }
            (true, value) => value.or_else(|| self.args.next()).ok_or_else(|| {
                error(
                    format!("option `--{}' requires an argument", flag.long),
                    flag.short,
                )
            })?,
        };
        Ok((flag.short, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAGS: [Flag; 4] = [
        Flag {
            short: 'h',
            long: "help",
            has_value: false,
        },
        Flag {
            short: 'H',
            long: "header",
            has_value: true,
        },
        Flag {
            short: 'o',
            long: "output",
            has_value: true,
        },
        Flag {
            short: 'r',
            long: "raw",
            has_value: false,
        },
    ];

    fn parse(args: &str) -> Result<(String, String), Error> {
        let args = args.split(' ').map(str::to_owned).collect();
        let mut parser = Parser::new(&FLAGS, args);
        let mut options = String::new();
        while let Some((name, value)) = parser.next_option()? {
            options += &format!("{name}{value} ");
        }
        Ok((options, parser.into_operands().join(" ")))
    }

    #[test]
    fn mixes_options_and_operands() {
        let expected = ("ofile r ".to_owned(), "a - b".to_owned());
        assert_eq!(parse("a -o file - -r b").as_ref(), Ok(&expected));
        assert_eq!(parse("a -rofile - b").unwrap().0, "r ofile ");
        assert_eq!(parse("-o -r a").unwrap(), ("o-r ".into(), "a".into()));
        assert_eq!(parse("-r -- -r a").unwrap(), ("r ".into(), "-r a".into()));
    }

    #[test]
    fn accepts_shortened_long_options() {
        let expected = "ofile Hx=y h r ";
        assert_eq!(
            parse("--o=file --head x=y --hel --raw").unwrap().0,
            expected
        );
    }

    #[test]
    fn names_the_wrong_option() {
        let message = |args| parse(args).unwrap_err().to_string();
        assert_eq!(message("-rq"), "invalid option -- q");
        assert_eq!(message("-o"), "option requires an argument -- o");
        assert_eq!(message("--he"), "option `--he' is ambiguous");
        assert_eq!(message("--size"), "unrecognized option `--size'");
        assert_eq!(
            message("--output"),
            "option `--output' requires an argument"
        );
        assert_eq!(
            message("--raw=1"),
            "option `--raw' doesn't allow an argument"
        );
    }
}
