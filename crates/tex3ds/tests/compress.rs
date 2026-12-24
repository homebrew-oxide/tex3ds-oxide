// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2017-2022 Michael Theall (mtheall)

//! Unpacks what the compressors make.

use tex3ds::compress::Compression;

fn unpack(packed: &[u8]) -> Vec<u8> {
    let size = u32::from_le_bytes([packed[1], packed[2], packed[3], 0]) as usize;
    let data = &packed[4..];
    match packed[0] {
        0x00 => data[..size].to_vec(),
        0x10 | 0x11 => unpack_lz(data, size, packed[0] == 0x11),
        0x28 => unpack_huffman(data, size),
        0x30 => unpack_rle(data, size),
        kind => panic!("unknown type {kind:#x}"),
    }
}

fn unpack_lz(data: &[u8], size: usize, lz11: bool) -> Vec<u8> {
    let mut data = data.iter().map(|&byte| usize::from(byte));
    let mut next = || data.next().unwrap();
    let mut out = Vec::new();
    while out.len() < size {
        let flags = next();
        for bit in (0..8).rev() {
            if out.len() == size {
                break;
            }
            if flags >> bit & 1 == 0 {
                out.push(next() as u8);
                continue;
            }
            let mut head = next();
            let length = match (lz11, head >> 4) {
                (false, length) => length + 3,
                (true, 0) => {
                    let high = head << 4;
                    head = next();
                    (high | head >> 4) + 0x11
                }
                (true, 1) => {
                    let high = (head & 15) << 12 | next() << 4;
                    head = next();
                    (high | head >> 4) + 0x111
                }
                (true, length) => length + 1,
            };
            let distance = ((head & 15) << 8 | next()) + 1;
            for _ in 0..length {
                out.push(out[out.len() - distance]);
            }
        }
    }
    out
}

fn unpack_huffman(data: &[u8], size: usize) -> Vec<u8> {
    let (tree, words) = data.split_at((usize::from(data[0]) + 1) * 2);
    let words = words
        .as_chunks()
        .0
        .iter()
        .map(|&word| u32::from_le_bytes(word));
    let mut bits = words.flat_map(|word| (0..32).rev().map(move |bit| (word >> bit & 1) as usize));
    let mut out = Vec::new();
    let mut node = 1;
    while out.len() < size {
        let bit = bits.next().unwrap();
        let child = (node & !1) + usize::from(tree[node] & 0x3F) * 2 + 2 + bit;
        if tree[node] & (0x80 >> bit) != 0 {
            out.push(tree[child]);
            node = 1;
        } else {
            node = child;
        }
    }
    out
}

fn unpack_rle(mut data: &[u8], size: usize) -> Vec<u8> {
    let mut out = Vec::new();
    while out.len() < size {
        let length = usize::from(data[0] & 0x7F);
        if data[0] & 0x80 != 0 {
            out.extend(std::iter::repeat_n(data[1], length + 3));
            data = &data[2..];
        } else {
            out.extend(&data[1..length + 2]);
            data = &data[length + 2..];
        }
    }
    out
}

#[track_caller]
fn check(data: &[u8]) {
    for method in [
        Compression::None,
        Compression::Lz10,
        Compression::Lz11,
        Compression::Huffman,
        Compression::Rle,
    ] {
        let (_, packed) = method.compress(data);
        assert!(packed.len().is_multiple_of(4));
        assert!(
            unpack(&packed) == data,
            "{method:?} with {} bytes",
            data.len()
        );
    }
}

/// Numbers that look random.
fn noise(seed: u32) -> impl Iterator<Item = u32> {
    let step = |state: &u32| Some(state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223));
    std::iter::successors(Some(seed), step).map(|state| state >> 12)
}

#[test]
fn short_and_uniform_data() {
    for length in [0, 1, 2, 3, 4, 17, 18, 19, 128, 129, 130, 131, 300] {
        check(&vec![7; length]);
        check(&(0..length).map(|i| i as u8).collect::<Vec<_>>());
    }
    check(&vec![0; 70_000]);
}

#[test]
fn noisy_data() {
    for seed in 0..18 {
        let colors = 1 << (seed % 9);
        let data: Vec<u8> = noise(seed)
            .take(5000)
            .map(|value| (value % colors) as u8)
            .collect();
        check(&data);
        // Long repeats with small changes.
        let repeated = data.iter().take(700).cycle().zip(noise(seed)).take(9000);
        check(
            &repeated
                .map(|(&a, b)| a ^ u8::from(b % 500 == 0))
                .collect::<Vec<_>>(),
        );
    }
}

/// Every symbol is as common as all rarer ones together, so the codes get long.
#[test]
fn skewed_data() {
    let mut data = vec![0];
    for symbol in 1..=13 {
        data.extend(vec![symbol; data.len()]);
    }
    check(&data);
}

#[test]
fn auto_takes_the_smallest() {
    assert_eq!(Compression::Auto.compress(&[1; 64]).0, "rle");
    // LZ11 gives the same size here.
    assert_eq!(Compression::Auto.compress(&[1, 2, 3].repeat(6)).0, "lzss");
    assert_eq!(Compression::Auto.compress(&[1; 5000]).0, "lz11");
    assert_eq!(Compression::Auto.compress(&[1, 2, 3, 4]).0, "none");
}

#[test]
fn large_sizes_use_a_longer_header() {
    let (_, packed) = Compression::None.compress(&vec![0; 0x0100_0000]);
    assert_eq!(packed[..8], [0x80, 0, 0, 0, 1, 0, 0, 0]);
}
