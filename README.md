# tex3ds-oxide

[![Sponsor](https://img.shields.io/badge/Sponsor-DevYukine-EA4AAA?logo=githubsponsors&logoColor=white)](https://github.com/sponsors/DevYukine)

tex3ds-oxide converts images to textures and fonts to BCFNT files for Nintendo 3DS homebrew, a Rust rewrite of [tex3ds and mkbcfnt](https://github.com/devkitPro/tex3ds) and not a binding to them.

[Features](#supported-features) · [Install](#install) · [Quick start](#quick-start) · [Options](#options) · [Differences](#differences-from-the-original) · [Crates](#crates)

## Supported features

| Area | What is there |
|---|---|
| Image input | PNG, JPEG, BMP and TGA, up to 4096 pixels per side |
| Texture formats | RGBA, RGB, luminance and alpha, HILO, ETC1 and ETC1A4 |
| Layouts | Textures up to 1024x1024, atlases, cubemaps, skyboxes, mipmaps with 30 filters |
| Compression | LZ10, LZ11, Huffman, run-length, or the smallest of them |
| Extra output | C header, dependency file, preview as PNG |
| Font input | TrueType, OpenType, the first font of a collection, BCFNT |
| Font output | BCFNT with 4 bits per pixel, from one or more fonts |

Names, arguments and output files are those of version 2.3.0, so makefiles that call the tools keep working. [citro2d-oxide](https://github.com/homebrew-oxide/citro2d-oxide), [citro3d-oxide](https://github.com/homebrew-oxide/citro3d-oxide) and the original libraries load the files.

## Install

You need [rustup](https://rustup.rs/). Then run:

```sh
cargo install --locked --git https://github.com/homebrew-oxide/tex3ds-oxide tex3ds
```

This installs `tex3ds` and `mkbcfnt` to `~/.cargo/bin`. Put that folder in your `PATH` before `/opt/devkitpro/tools/bin` to use them instead of the devkitPro ones.

## Quick start

```sh
# One texture
tex3ds -f rgba8888 -o ball.t3x ball.png

# Two images in one atlas, and a header with their numbers
tex3ds --atlas -f rgba5551 -o sprites.t3x -H sprites.h ball.png coin.png

# ETC1 texture with mipmaps, and a preview
tex3ds -f etc1 -q high -m box -p wall-preview.png -o wall.t3x wall.jpg

# Font with a size of 22 points
mkbcfnt -s 22 -o font.bcfnt font.ttf
```

The header names the images `sprites_ball_idx` and `sprites_coin_idx`.

## Options

These are the options of `tex3ds`. Run `tex3ds --help` for all formats and filters.

| Option | Use it to |
|---|---|
| `-o`, `-H`, `-d`, `-p` | Set the texture, C header, dependency and preview file |
| `-f`, `--format` | Set the pixel format, `rgba8888` by default |
| `-z`, `--compress` | Choose `auto` (default), `none`, `lz10`, `lz11`, `huff` or `rle` |
| `-q`, `--quality` | Set the ETC1 quality: `low`, `medium` (default) or `high` |
| `-m`, `--mipmap` | Add mipmaps, made with the filter you name |
| `-a`, `--atlas` | Pack several images into one texture |
| `-c`, `-s` | Make a cubemap or a skybox |
| `-b`, `--border` | Put a `transparent` or `edge` border around each image |
| `-t`, `--trim` | Cut off the empty edges of images |
| `-r`, `--raw` | Leave out the header with the image positions |
| `-i`, `--include` | Read options and image paths from a file. The paths start at the folder of that file |

As in the original, `auto-l8`, `auto-l4` and `auto-etc1` choose the format with alpha for opaque images too.

`mkbcfnt` has these options. If a character is in several fonts, the first font wins.

| Option | Use it to |
|---|---|
| `-o`, `--output` | Set the output file |
| `-s`, `--size` | Set the size in points at 96 dpi, `22` by default |
| `-w`, `--whitelist` | Include only the characters in a file, for example `0x41 0x42 67` |
| `-b`, `--blacklist` | Leave out the characters in a file |

## Differences from the original

Textures are equal byte for byte, except where the original writes wrong pixels. Fonts have the same layout, and most have the same pixels.

| Area | Here |
|---|---|
| Short options | `-a`, `-b` and `-c` work, and `-s` takes no value |
| Mipmaps | Filters that sharpen, such as `lanczos` and `catrom`, give no pixels with wrong colors at hard edges |
| Trimming | An image of two solid halves stays whole. The original writes an empty one |
| C headers | A name that starts with a digit gets a `_` in front |
| Glyph pixels | 387 of 542 fonts gave the same file at 22 points. Most others differ in single pixels by one of 16 levels. A few, such as Monaco, Geneva and Comic Sans, differ more |
| Glyph widths | The same, except for some glyphs in 3 of the tested fonts |
| Embedded bitmaps | Fonts with bitmaps for a size are read right. The original draws noise |
| Several fonts | Cells grow for deep glyphs, so no parts of other glyphs show |
| Errors | Damaged files end with a message and exit code 1. Glyphs above 254 pixels are left out with a message |

GIF, TIFF, WebP, CMYK JPEG, Type 1, BDF, PCF and WOFF files are not supported. Rotation tags in JPEG files and the row order in TGA files have no effect, as in the original.

The tools are tested on macOS. Their output is compared with that of the originals, but not shown on a real console.

## Crates

| Crate | Contents | License |
|---|---|---|
| `tex3ds` | Both programs, and the conversion as a library | GPL-3.0-or-later |
| `magick-image` | Reading, trimming and resizing images like ImageMagick 7 | ImageMagick |
| `rg-etc1` | ETC1 compression | Zlib |
| `ft-smooth` | Glyph rasterizer of FreeType | FTL |
| `libcxx-sort` | Sort order of older libc++ versions | Apache-2.0 WITH LLVM-exception |

## Development

```sh
cargo test
```

The tests run on your computer and need nothing else.

## Built with

- **Rust**, without unsafe code in this repository.
- **png** and **zune-jpeg** for image files, **skrifa** for font files and hinting.

## Contributing

Issues are welcome, and so are changes with a test. Run `cargo test` first. Commit subjects follow [Conventional Commits](https://www.conventionalcommits.org/).

## License

[GPL-3.0-or-later](LICENSE), except for the crates that the [table](#crates) names. [NOTICE](NOTICE) names the upstream versions and all authors.

## Acknowledgments

The tools come from [tex3ds](https://github.com/devkitPro/tex3ds) by Michael Theall (mtheall), with mkbcfnt by piepie62.
