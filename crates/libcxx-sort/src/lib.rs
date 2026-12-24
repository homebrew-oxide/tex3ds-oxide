// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.

//! `std::sort` as it was in libc++ before LLVM 14.
//!
//! The sort is not stable. Tools that were built with it leave equal elements
//! in an order that ends up in their output, so the exact steps matter.

#![forbid(unsafe_code)]

/// Up to this length an insertion sort is used. libc++ uses 30 for types that
/// are trivial to copy and this value for all others.
const INSERTION_LIMIT: usize = 6;

/// Sorts a slice of elements whose C++ type is not trivial to copy. `less`
/// tells whether the first element belongs before the second.
pub fn sort<T>(items: &mut [T], mut less: impl FnMut(&T, &T) -> bool) {
    sort_range(items, &mut less);
}

type Less<'a, T> = dyn FnMut(&T, &T) -> bool + 'a;

/// Sorts the elements at these ascending positions and gives the number of swaps.
fn sort_few<T>(items: &mut [T], at: &[usize], less: &mut Less<'_, T>) -> usize {
    let &[a, b, c, ref more @ ..] = at else {
        return 0;
    };
    let mut swaps = match (less(&items[b], &items[a]), less(&items[c], &items[b])) {
        (false, false) => 0,
        (false, true) => {
            items.swap(b, c);
            if less(&items[b], &items[a]) {
                items.swap(a, b);
                2
            } else {
                1
            }
        }
        (true, true) => {
            items.swap(a, c);
            1
        }
        (true, false) => {
            items.swap(a, b);
            if less(&items[c], &items[b]) {
                items.swap(b, c);
                2
            } else {
                1
            }
        }
    };
    for done in 3..3 + more.len() {
        for i in (1..=done).rev() {
            if !less(&items[at[i]], &items[at[i - 1]]) {
                break;
            }
            items.swap(at[i], at[i - 1]);
            swaps += 1;
        }
    }
    swaps
}

/// Sorts up to five elements. Gives `false` if there are more.
fn sort_small<T>(items: &mut [T], less: &mut Less<'_, T>) -> bool {
    match items.len() {
        0 | 1 => {}
        2 => {
            if less(&items[1], &items[0]) {
                items.swap(0, 1);
            }
        }
        len @ 3..=5 => {
            sort_few(items, &[0, 1, 2, 3, 4][..len], less);
        }
        _ => return false,
    }
    true
}

/// Insertion sort that gives up after `limit` moved elements. Tells whether
/// everything is sorted.
fn insertion_sort<T>(items: &mut [T], limit: usize, less: &mut Less<'_, T>) -> bool {
    sort_few(items, &[0, 1, 2], less);
    let mut moved = 0;
    for i in 3..items.len() {
        if less(&items[i], &items[i - 1]) {
            let mut to = i - 1;
            while to > 0 && less(&items[i], &items[to - 1]) {
                to -= 1;
            }
            items[to..=i].rotate_right(1);
            moved += 1;
            if moved == limit {
                return i + 1 == items.len();
            }
        }
    }
    true
}

fn sort_range<T>(mut items: &mut [T], less: &mut Less<'_, T>) {
    loop {
        if sort_small(items, less) {
            return;
        }
        if items.len() <= INSERTION_LIMIT {
            insertion_sort(items, usize::MAX, less);
            return;
        }
        let last = items.len() - 1;
        let mut middle = items.len() / 2;
        let mut swaps = if items.len() >= 1000 {
            let quarter = middle / 2;
            sort_few(items, &[0, quarter, middle, middle + quarter, last], less)
        } else {
            sort_few(items, &[0, middle, last], less)
        };

        let mut i = 0;
        let mut j = last;
        if !less(&items[0], &items[middle]) {
            // The first element equals the pivot. Look for a smaller one.
            loop {
                j -= 1;
                if j == 0 {
                    // There is none: split into elements equal to the first
                    // one and larger ones.
                    let Some(larger) = split_equal(items, less) else {
                        return;
                    };
                    items = &mut items[larger..];
                    break;
                }
                if less(&items[j], &items[middle]) {
                    items.swap(0, j);
                    swaps += 1;
                    break;
                }
            }
            if j == 0 {
                continue;
            }
        }
        i += 1;
        if i < j {
            loop {
                while less(&items[i], &items[middle]) {
                    i += 1;
                }
                loop {
                    j -= 1;
                    if less(&items[j], &items[middle]) {
                        break;
                    }
                }
                if i > j {
                    break;
                }
                items.swap(i, j);
                swaps += 1;
                if middle == i {
                    middle = j;
                }
                i += 1;
            }
        }
        if i != middle && less(&items[middle], &items[i]) {
            items.swap(i, middle);
            swaps += 1;
        }

        let (left, rest) = items.split_at_mut(i);
        let right = &mut rest[1..];
        if swaps == 0 {
            // Without any swap both parts may be sorted already.
            let left_done = insertion_sort_part(left, less);
            if insertion_sort_part(right, less) {
                if left_done {
                    return;
                }
                items = left;
                continue;
            }
            if left_done {
                items = right;
                continue;
            }
        }
        if left.len() <= right.len() {
            sort_range(left, less);
            items = right;
        } else {
            sort_range(right, less);
            items = left;
        }
    }
}

fn insertion_sort_part<T>(items: &mut [T], less: &mut Less<'_, T>) -> bool {
    sort_small(items, less) || insertion_sort(items, 8, less)
}

/// Moves all elements that equal the first one to the front, when no element is
/// smaller. Gives the position of the first larger one.
fn split_equal<T>(items: &mut [T], less: &mut Less<'_, T>) -> Option<usize> {
    let mut i = 1;
    let mut j = items.len() - 1;
    if !less(&items[0], &items[j]) {
        loop {
            if i == j {
                return None;
            }
            if less(&items[0], &items[i]) {
                items.swap(i, j);
                i += 1;
                break;
            }
            i += 1;
        }
    }
    if i == j {
        return None;
    }
    loop {
        while !less(&items[0], &items[i]) {
            i += 1;
        }
        loop {
            j -= 1;
            if !less(&items[0], &items[j]) {
                break;
            }
        }
        if i >= j {
            return Some(i);
        }
        items.swap(i, j);
        i += 1;
    }
}
