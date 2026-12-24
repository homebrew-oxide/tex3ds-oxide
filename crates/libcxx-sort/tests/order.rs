// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use libcxx_sort::sort;

/// Sorts numbers with a tag by the number only, and checks the result.
fn check(numbers: impl Iterator<Item = u32>) {
    let mut items: Vec<(u32, usize)> = numbers.zip(0..).collect();
    let mut expected = items.clone();
    sort(&mut items, |a, b| a.0 < b.0);
    assert!(items.is_sorted_by_key(|item| item.0));
    items.sort();
    expected.sort();
    assert_eq!(items, expected);
}

#[test]
fn sorts_everything() {
    for length in (0..40).chain([100, 999, 1000, 1001, 3000]) {
        check(0..length);
        check((0..length).rev());
        check((0..length).map(|_| 1));
        for values in [2, 7, 1000] {
            check((0..length).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) % values));
        }
    }
}

/// Equal elements end up in the order that the partition step leaves.
#[test]
fn is_not_stable() {
    let mut items = [
        (1, 'a'),
        (0, 'b'),
        (1, 'c'),
        (0, 'd'),
        (1, 'e'),
        (0, 'f'),
        (1, 'g'),
    ];
    sort(&mut items, |a, b| a.0 < b.0);
    let order: String = items.iter().map(|item| item.1).collect();
    assert_eq!(order, "dbfaecg");
}
