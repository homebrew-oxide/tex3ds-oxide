// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2017-2022 Michael Theall (mtheall)

use crate::compress::{header, pad};
use std::collections::VecDeque;

/// The largest distance to the children that fits into a tree entry.
const MAX_OFFSET: usize = 0x3F;

#[derive(Default)]
struct Node {
    count: usize,
    /// The byte of a leaf, or the distance to the children in the stored tree.
    value: usize,
    children: Option<[usize; 2]>,
    leaves: usize,
}

struct Tree {
    nodes: Vec<Node>,
    root: usize,
}

impl Tree {
    fn new(data: &[u8]) -> Self {
        let mut histogram = [0; 256];
        for &byte in data {
            histogram[usize::from(byte)] += 1;
        }
        let used = histogram
            .into_iter()
            .enumerate()
            .filter(|&(_, count)| count > 0);
        let leaf = |(value, count)| Node {
            count,
            value,
            children: None,
            leaves: 1,
        };
        let mut nodes: Vec<Node> = used.map(leaf).collect();
        // The format needs at least two leaves.
        while nodes.len() < 2 {
            nodes.push(leaf((0, 0)));
        }

        let mut open: Vec<usize> = (0..nodes.len()).collect();
        if nodes[1].count > 0 {
            while open.len() > 1 {
                let key = |&index: &usize| (nodes[index].count, nodes[index].value);
                libcxx_sort::sort(&mut open, |a, b| key(a) < key(b));
                open[0] = join(&mut nodes, open[0], open[1]);
                open.swap_remove(1);
            }
        } else {
            open = vec![join(&mut nodes, 0, 1)];
        }
        Self {
            nodes,
            root: open[0],
        }
    }

    /// The code and its length for every byte.
    fn codes(&self) -> [(u64, u32); 256] {
        let mut codes = [(0, 0); 256];
        let mut open = vec![(self.root, 0, 0)];
        while let Some((index, code, length)) = open.pop() {
            match self.nodes[index].children {
                Some([left, right]) => {
                    open.push((right, code << 1 | 1, length + 1));
                    open.push((left, code << 1, length + 1));
                }
                None => codes[self.nodes[index].value] = (code, length),
            }
        }
        codes
    }

    /// Puts the children of `node` at `next` and after it.
    fn place(&mut self, order: &mut [usize], node: usize, mut next: usize) {
        let Some(children) = self.nodes[node].children else {
            return;
        };
        if self.nodes[node].leaves > MAX_OFFSET + 1 {
            // Level by level the offsets would become too large. Put the whole
            // smaller side first.
            order[next..next + 2].copy_from_slice(&children);
            let [mut small, mut large] = children;
            if self.nodes[large].leaves < self.nodes[small].leaves {
                (small, large) = (large, small);
            }
            let leaves = self.nodes[small].leaves;
            for (child, distance) in [(small, 0), (large, leaves - 1)] {
                if self.nodes[child].children.is_some() {
                    self.nodes[child].value = distance;
                    self.place(order, child, next + 2 * (distance + 1));
                }
            }
            return;
        }
        let mut queue = VecDeque::from(children);
        while let Some(index) = queue.pop_front() {
            order[next] = index;
            next += 1;
            if let Some(children) = self.nodes[index].children {
                self.nodes[index].value = queue.len() / 2;
                queue.extend(children);
            }
        }
    }

    /// Moves nodes until every offset fits.
    fn fix_offsets(&mut self, order: &mut [usize]) {
        let mut i = 1;
        while i < order.len() {
            let node = &self.nodes[order[i]];
            if node.children.is_none() || node.value <= MAX_OFFSET {
                i += 1;
                continue;
            }
            let mut shift = node.value - MAX_OFFSET;
            if i % 2 == 1 {
                let left = &self.nodes[order[i - 1]];
                if left.children.is_some() && left.value == MAX_OFFSET {
                    // The left sibling would not fit any more, so move the
                    // children of that one first.
                    i -= 1;
                    shift = 1;
                }
            }
            let end = i / 2 + 1 + self.nodes[order[i]].value;
            let begin = end - shift;
            order[2 * begin..2 * end + 2].rotate_right(2);

            self.nodes[order[i]].value -= shift;
            for index in i + 1..2 * end + 2 {
                let node = &mut self.nodes[order[index]];
                if node.children.is_none() {
                    continue;
                }
                let target = index / 2 + 1 + node.value;
                if index < 2 * begin {
                    node.value += usize::from((begin..end).contains(&target));
                } else if index < 2 * begin + 2 {
                    node.value += shift;
                } else {
                    node.value -= usize::from(target > end);
                }
            }
            i += 1;
        }
    }

    fn encode(mut self) -> Vec<u8> {
        let count = 2 * self.nodes[self.root].leaves;
        let mut order = vec![self.root; count];
        self.place(&mut order, self.root, 2);
        self.fix_offsets(&mut order[..]);

        let mut tree = vec![(count / 2 - 1) as u8];
        tree.extend(order[1..].iter().map(|&index| {
            let node = &self.nodes[index];
            let leaf = |child: usize| u8::from(self.nodes[child].children.is_none());
            let flags = node
                .children
                .map_or(0, |[l, r]| leaf(l) << 7 | leaf(r) << 6);
            node.value as u8 | flags
        }));
        tree
    }
}

fn join(nodes: &mut Vec<Node>, left: usize, right: usize) -> usize {
    nodes.push(Node {
        count: nodes[left].count + nodes[right].count,
        value: 0,
        children: Some([left, right]),
        leaves: nodes[left].leaves + nodes[right].leaves,
    });
    nodes.len() - 1
}

/// Huffman coding of whole bytes.
pub fn huffman(data: &[u8]) -> Vec<u8> {
    let tree = Tree::new(data);
    let codes = tree.codes();
    let mut out = header(0x28, data.len());
    out.extend(tree.encode());

    let (mut word, mut free) = (0u32, 32);
    for &byte in data {
        let (code, length) = codes[usize::from(byte)];
        for bit in (0..length).rev() {
            free -= 1;
            word |= ((code >> bit & 1) as u32) << free;
            if free == 0 {
                out.extend(word.to_le_bytes());
                (word, free) = (0, 32);
            }
        }
    }
    if free < 32 {
        out.extend(word.to_le_bytes());
    }
    pad(out)
}
