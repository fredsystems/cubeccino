// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! An order-statistics multiset of millisecond values.
//!
//! A sliding window needs "the sum of the `k` smallest values currently in the
//! window" after every step. Re-sorting each window costs `O(n log n)` per
//! step; this structure answers it in `O(log V)` per step, where `V` is the
//! number of distinct values in the whole input.
//!
//! It is a Fenwick tree (binary indexed tree) over the coordinate-compressed
//! distinct values: each node holds the count and the sum of the values it
//! covers, and the `k` smallest are found by binary lifting down the tree.

use conv2::ValueFrom;

/// Whether an update adds or removes one occurrence of a value.
#[derive(Clone, Copy)]
enum Change {
    Add,
    Remove,
}

/// A multiset of `u32` values drawn from a fixed, known set, supporting
/// "sum of the `k` smallest" queries.
///
/// The set of values that may ever be inserted is fixed at construction (it is
/// the coordinate compression of the Fenwick tree). Inserting or removing a
/// value outside that set, or removing a value that is not present, is
/// refused rather than corrupting the tree.
pub struct RankedMultiset {
    /// The distinct values that may be stored, ascending. Rank `r` is
    /// `values[r]`.
    values: Vec<u32>,
    /// How many times each rank is currently stored, to refuse removing a
    /// value that is not there.
    multiplicity: Vec<usize>,
    /// Fenwick tree of occurrence counts. Index 0 is unused.
    counts: Vec<usize>,
    /// Fenwick tree of value sums. Index 0 is unused.
    sums: Vec<u64>,
    /// The largest power of two not above `values.len()`, or 0 if there are no
    /// values. The first step of the binary lifting descent.
    top_step: usize,
}

impl RankedMultiset {
    /// An empty multiset that can hold any of `values`. Duplicates in `values`
    /// are collapsed.
    pub fn new(mut values: Vec<u32>) -> Self {
        values.sort_unstable();
        values.dedup();
        let distinct = values.len();
        Self {
            multiplicity: vec![0; distinct],
            counts: vec![0; distinct + 1],
            sums: vec![0; distinct + 1],
            top_step: distinct.checked_ilog2().map_or(0, |bit| 1_usize << bit),
            values,
        }
    }

    /// Adds one occurrence of `value`, or `None` if `value` is not in the set
    /// this multiset was built for. A refusal leaves the multiset unchanged.
    ///
    /// Updating the tree cannot fail part way in practice: counts are bounded
    /// by the number of values inserted and sums by that number times
    /// 86 400 000, far below `u64::MAX`. If it did, the multiset would be
    /// unspecified.
    pub fn insert(&mut self, value: u32) -> Option<()> {
        let rank = self.rank_of(value)?;
        let multiplicity = self.multiplicity.get(rank)?.checked_add(1)?;
        self.update(rank, value, Change::Add)?;
        *self.multiplicity.get_mut(rank)? = multiplicity;
        Some(())
    }

    /// Removes one occurrence of `value`, or `None` if there is none to
    /// remove. A refusal leaves the multiset unchanged.
    ///
    /// As for [`RankedMultiset::insert`], a failure part way through updating
    /// the tree is impossible in practice and would leave the multiset
    /// unspecified.
    pub fn remove(&mut self, value: u32) -> Option<()> {
        let rank = self.rank_of(value)?;
        let multiplicity = self.multiplicity.get(rank)?.checked_sub(1)?;
        self.update(rank, value, Change::Remove)?;
        *self.multiplicity.get_mut(rank)? = multiplicity;
        Some(())
    }

    /// The sum of the `k` smallest stored values, counting repeated values
    /// separately, or `None` if fewer than `k` values are stored.
    ///
    /// `sum_smallest(0)` is 0. When the `k`-th smallest value occurs more
    /// often than needed, only as many occurrences as required are summed.
    pub fn sum_smallest(&self, k: usize) -> Option<u64> {
        let mut position = 0_usize;
        let mut remaining = k;
        let mut sum = 0_u64;
        let mut step = self.top_step;
        // Take every whole node whose count still fits in `remaining`. This
        // ends at the largest prefix holding at most `k` values.
        while step > 0 {
            if let Some(next) = position.checked_add(step)
                && let Some((&count, &node_sum)) = self.counts.get(next).zip(self.sums.get(next))
                && count <= remaining
            {
                position = next;
                remaining -= count;
                sum = sum.checked_add(node_sum)?;
            }
            step /= 2;
        }
        if remaining == 0 {
            return Some(sum);
        }
        // The next value up supplies the rest; it holds more occurrences than
        // `remaining`, or there are not `k` values stored and `get` fails.
        let value = self.values.get(position)?;
        let rest = u64::value_from(remaining)
            .ok()?
            .checked_mul(u64::from(*value))?;
        sum.checked_add(rest)
    }

    fn rank_of(&self, value: u32) -> Option<usize> {
        self.values.binary_search(&value).ok()
    }

    /// Applies one occurrence of `value` at `rank` to every Fenwick node that
    /// covers it.
    fn update(&mut self, rank: usize, value: u32, change: Change) -> Option<()> {
        let amount = u64::from(value);
        let mut node = rank.checked_add(1)?;
        while node < self.counts.len() {
            let count = self.counts.get_mut(node)?;
            let sum = self.sums.get_mut(node)?;
            match change {
                Change::Add => {
                    *count = count.checked_add(1)?;
                    *sum = sum.checked_add(amount)?;
                }
                Change::Remove => {
                    *count = count.checked_sub(1)?;
                    *sum = sum.checked_sub(amount)?;
                }
            }
            // Move to the next node that covers this rank: add the lowest set
            // bit.
            let Some(next) = node.checked_add(node & node.wrapping_neg()) else {
                break;
            };
            node = next;
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(universe: &[u32], stored: &[u32]) -> RankedMultiset {
        let mut set = RankedMultiset::new(universe.to_vec());
        for &value in stored {
            set.insert(value).unwrap();
        }
        set
    }

    #[test]
    fn sum_smallest_of_zero_is_zero_even_when_empty() {
        let set = RankedMultiset::new(vec![3, 5]);
        assert_eq!(set.sum_smallest(0), Some(0));
    }

    #[test]
    fn sum_smallest_of_an_empty_universe_is_zero_or_none() {
        let set = RankedMultiset::new(Vec::new());
        assert_eq!(set.sum_smallest(0), Some(0));
        assert_eq!(set.sum_smallest(1), None);
    }

    #[test]
    fn sum_smallest_adds_the_k_smallest_values() {
        let set = filled(&[3, 5, 9], &[5, 5, 3, 9]);
        assert_eq!(set.sum_smallest(1), Some(3));
        assert_eq!(set.sum_smallest(2), Some(8));
        assert_eq!(set.sum_smallest(3), Some(13));
        assert_eq!(set.sum_smallest(4), Some(22));
    }

    #[test]
    fn sum_smallest_of_more_than_stored_is_none() {
        let set = filled(&[3, 5, 9], &[5, 5, 3, 9]);
        assert_eq!(set.sum_smallest(5), None);
    }

    #[test]
    fn sum_smallest_takes_a_partial_count_of_a_repeated_value() {
        let set = filled(&[7], &[7, 7, 7, 7]);
        assert_eq!(set.sum_smallest(3), Some(21));
        let set = filled(&[1, 7, 20], &[7, 7, 7, 1, 20]);
        assert_eq!(set.sum_smallest(2), Some(8));
        assert_eq!(set.sum_smallest(3), Some(15));
        assert_eq!(set.sum_smallest(4), Some(22));
    }

    #[test]
    fn sum_smallest_ignores_values_in_the_universe_that_are_not_stored() {
        let set = filled(&[1, 2, 3, 4, 5, 6, 7, 8, 9], &[2, 9]);
        assert_eq!(set.sum_smallest(1), Some(2));
        assert_eq!(set.sum_smallest(2), Some(11));
        assert_eq!(set.sum_smallest(3), None);
    }

    #[test]
    fn duplicates_in_the_universe_are_collapsed() {
        let set = filled(&[4, 4, 2, 2], &[4, 2]);
        assert_eq!(set.sum_smallest(2), Some(6));
    }

    #[test]
    fn removing_a_value_updates_the_sums() {
        let mut set = filled(&[3, 5, 9], &[5, 5, 3, 9]);
        set.remove(5).unwrap();
        assert_eq!(set.sum_smallest(3), Some(17));
        assert_eq!(set.sum_smallest(4), None);
        set.remove(3).unwrap();
        assert_eq!(set.sum_smallest(1), Some(5));
        assert_eq!(set.sum_smallest(2), Some(14));
    }

    #[test]
    fn a_removed_value_can_be_inserted_again() {
        let mut set = filled(&[3, 5], &[3, 5]);
        set.remove(3).unwrap();
        set.insert(3).unwrap();
        assert_eq!(set.sum_smallest(2), Some(8));
    }

    #[test]
    fn removing_a_value_that_is_not_stored_is_refused() {
        let mut set = filled(&[3, 5], &[3]);
        assert_eq!(set.remove(5), None);
        assert_eq!(set.remove(3), Some(()));
        assert_eq!(set.remove(3), None);
        assert_eq!(set.sum_smallest(1), None);
    }

    #[test]
    fn a_value_outside_the_universe_is_refused() {
        let mut set = filled(&[3, 5], &[3]);
        assert_eq!(set.insert(4), None);
        assert_eq!(set.remove(4), None);
        assert_eq!(set.sum_smallest(1), Some(3));
    }

    #[test]
    fn sum_smallest_matches_a_sorted_prefix_for_every_k() {
        let universe: Vec<u32> = (0..40).map(|n| n * 3).collect();
        let stored: Vec<u32> = (0..100_u32).map(|n| (n * 7) % 40 * 3).collect();
        let set = filled(&universe, &stored);
        let mut sorted = stored;
        sorted.sort_unstable();
        let mut expected = 0_u64;
        assert_eq!(set.sum_smallest(0), Some(0));
        for (index, value) in sorted.iter().enumerate() {
            expected += u64::from(*value);
            assert_eq!(
                set.sum_smallest(index + 1),
                Some(expected),
                "k = {}",
                index + 1
            );
        }
    }

    #[test]
    fn the_largest_values_sum_without_overflow() {
        let set = filled(&[86_400_000], &[86_400_000; 1000]);
        assert_eq!(set.sum_smallest(1000), Some(86_400_000_000));
    }
}
