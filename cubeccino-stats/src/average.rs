// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Means and trimmed averages over a slice of results.
//!
//! Every average keeps the exact sum and count of the results it counts
//! ([`AverageResult::Mean`]); nothing is rounded until it is displayed, through
//! `cubeccino_core::format_average`. Rounding to milliseconds first would
//! round twice and can display the wrong hundredth.

use std::cmp::Ordering;
use std::num::NonZeroU32;

use conv2::ValueFrom;
use cubeccino_core::{Precision, SolveResult, format_average, format_result};

/// The result of a mean or an average: the exact value of the counted results,
/// or a DNF.
///
/// A `Mean` holds the exact sum (in milliseconds) and the number of counted
/// results, never a pre-rounded quotient. Format it with
/// [`AverageResult::format`], which rounds the exact quotient once.
///
/// Values are ordered best to worst by exact value, and a DNF is greater than
/// every mean: an average that counts a DNF is itself a DNF (WCA Regulations
/// 9f9 and 9f11), and rankings go by the smaller recorded result (Regulation
/// 9f13), so a DNF average is the worst. Two means are compared by
/// cross-multiplying (`sum_a * count_b` against `sum_b * count_a` in `u128`),
/// so rounded values never decide a comparison.
/// Equality agrees with that order: `Mean { 30, 3 }` equals `Mean { 20, 2 }`.
///
/// `Hash` is deliberately not implemented. Structurally different values can
/// be equal, so a derived or field-wise hash would disagree with `Eq`.
///
/// # Examples
///
/// ```
/// use std::num::NonZeroU32;
///
/// use cubeccino_core::Precision;
/// use cubeccino_stats::AverageResult;
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let three = NonZeroU32::new(3).ok_or("zero count")?;
/// let two = NonZeroU32::new(2).ok_or("zero count")?;
/// let a = AverageResult::Mean { sum_millis: 30_000, count: three };
/// let b = AverageResult::Mean { sum_millis: 20_000, count: two };
/// assert_eq!(a, b);
/// assert!(a < AverageResult::Dnf);
/// assert_eq!(a.format(Precision::Hundredths), "10.00");
/// assert_eq!(AverageResult::Dnf.format(Precision::Hundredths), "DNF");
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Copy, Debug)]
pub enum AverageResult {
    /// The exact sum (ms) and count of the counted results; never pre-rounded.
    Mean {
        /// Sum of the counted results, in milliseconds.
        sum_millis: u64,
        /// How many results were counted. Never zero.
        count: NonZeroU32,
    },
    /// Did not finish.
    Dnf,
}

impl AverageResult {
    /// Formats the result, rounding the exact quotient once.
    ///
    /// A mean is formatted by `cubeccino_core::format_average`; a DNF is
    /// `"DNF"`.
    ///
    /// # Examples
    ///
    /// ```
    /// use cubeccino_core::{Precision, SolveResult, SolveTime};
    /// use cubeccino_stats::mean_of;
    ///
    /// # fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// // 12.344, 12.345 and 12.345 average to 12.3446..., which is 12.34 to
    /// // the hundredth. Rounding to 12.345 first would wrongly give 12.35.
    /// let results = [
    ///     SolveResult::Time(SolveTime::from_millis(12_344)?),
    ///     SolveResult::Time(SolveTime::from_millis(12_345)?),
    ///     SolveResult::Time(SolveTime::from_millis(12_345)?),
    /// ];
    /// let mean = mean_of(&results).ok_or("no mean")?;
    /// assert_eq!(mean.format(Precision::Hundredths), "12.34");
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn format(self, precision: Precision) -> String {
        match self {
            Self::Mean { sum_millis, count } => format_average(sum_millis, count, precision),
            Self::Dnf => format_result(SolveResult::Dnf, precision),
        }
    }
}

impl Ord for AverageResult {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (
                Self::Mean {
                    sum_millis: sum_a,
                    count: count_a,
                },
                Self::Mean {
                    sum_millis: sum_b,
                    count: count_b,
                },
            ) => {
                let a = u128::from(*sum_a) * u128::from(count_b.get());
                let b = u128::from(*sum_b) * u128::from(count_a.get());
                a.cmp(&b)
            }
            (Self::Mean { .. }, Self::Dnf) => Ordering::Less,
            (Self::Dnf, Self::Mean { .. }) => Ordering::Greater,
            (Self::Dnf, Self::Dnf) => Ordering::Equal,
        }
    }
}

impl PartialOrd for AverageResult {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for AverageResult {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for AverageResult {}

/// How many results are trimmed from each end of an average of `n` results, or
/// `None` if `n` results do not form an average.
///
/// The convention is "5% trimmed from each end, rounded up":
/// `ceil(n * 5 / 100)` per side. This is a community convention (csTimer and
/// others use it), not a WCA rule: the only WCA average is the average of 5,
/// which removes the best and the worst result (WCA Regulation 9f8) and is
/// the `n = 5` case of the formula. Sizes 6 to 11 follow the same formula and
/// trim one from each end.
///
/// Fewer than 5 results are not an average; use [`mean_of`] for those.
///
/// # Examples
///
/// ```
/// use cubeccino_stats::trim_count;
///
/// assert_eq!(trim_count(4), None);
/// assert_eq!(trim_count(5), Some(1));
/// assert_eq!(trim_count(12), Some(1));
/// assert_eq!(trim_count(100), Some(5));
/// ```
#[must_use]
pub const fn trim_count(n: usize) -> Option<usize> {
    if n < 5 {
        return None;
    }
    // `ceil(n * 5 / 100)` is `ceil(n / 20)`, written so it cannot overflow.
    Some(n / 20 + if n.is_multiple_of(20) { 0 } else { 1 })
}

/// The mean of all `results`, or `None` if there are none.
///
/// If any result is a DNF the mean is a DNF: this is the WCA rule for a mean
/// of 3 (Regulation 9f11, see also 9f10), applied here to every mean. Nothing
/// is trimmed.
///
/// Also `None` if there are more than `u32::MAX` results, because the count
/// cannot be represented; that is unreachable in practice.
///
/// # Examples
///
/// ```
/// use cubeccino_core::{Precision, SolveResult, SolveTime};
/// use cubeccino_stats::mean_of;
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let results = [
///     SolveResult::Time(SolveTime::from_millis(10_000)?),
///     SolveResult::Time(SolveTime::from_millis(11_000)?),
///     SolveResult::Time(SolveTime::from_millis(12_000)?),
/// ];
/// let mean = mean_of(&results).ok_or("no mean")?;
/// assert_eq!(mean.format(Precision::Hundredths), "11.00");
///
/// let with_dnf = [results[0], SolveResult::Dnf, results[2]];
/// assert_eq!(mean_of(&with_dnf).ok_or("no mean")?.format(Precision::Hundredths), "DNF");
/// # Ok(())
/// # }
/// ```
#[must_use]
pub fn mean_of(results: &[SolveResult]) -> Option<AverageResult> {
    counted_mean(results)
}

/// The trimmed average of `results`, or `None` if `results.len()` is too small
/// to form an average (see [`trim_count`]).
///
/// With `t = trim_count(results.len())`, the `t` best and `t` worst results
/// are removed and the exact mean of the rest is kept. A DNF may count as the
/// competitor's worst result (WCA Regulation 9f9), so DNFs are removed as
/// worst results first. If there are more than `t` DNFs, a DNF would be
/// counted and the average is a DNF.
///
/// For an average of 5 the WCA trimming and DNF rules are applied to the
/// results as given: the best and worst results are removed and the mean of
/// the remaining three is taken (Regulation 9f8); one DNF is allowed because
/// it is removed as the worst, and two or more make the average a DNF
/// (Regulation 9f9). For other sizes the trim and the DNF rule are a community
/// convention, not a WCA rule.
///
/// The results are averaged exactly as passed in: this crate does not
/// truncate singles. A caller that wants averages to match WCA-recorded
/// singles (Regulation 9f1 truncates to hundredths under 10 minutes, and 9f2
/// records whole seconds from 10 minutes) maps each single to its recorded
/// value before calling.
///
/// Results are in any order; the order does not matter here. Ties are
/// harmless: equal results are interchangeable, so removing any of them leaves
/// the same sum.
///
/// Also `None` if there are more than `u32::MAX` counted results (after
/// trimming), because the count cannot be represented; that is unreachable in
/// practice.
///
/// # Examples
///
/// ```
/// use cubeccino_core::{Precision, SolveResult, SolveTime};
/// use cubeccino_stats::average_of;
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let times = [9_000, 10_000, 11_000, 12_000, 40_000];
/// let mut results = Vec::new();
/// for millis in times {
///     results.push(SolveResult::Time(SolveTime::from_millis(millis)?));
/// }
/// // The best (9.00) and worst (40.00) are removed: (10 + 11 + 12) / 3.
/// let ao5 = average_of(&results).ok_or("too few results")?;
/// assert_eq!(ao5.format(Precision::Hundredths), "11.00");
///
/// // A single DNF is removed as the worst result.
/// results[4] = SolveResult::Dnf;
/// let ao5 = average_of(&results).ok_or("too few results")?;
/// assert_eq!(ao5.format(Precision::Hundredths), "11.00");
/// # Ok(())
/// # }
/// ```
#[must_use]
pub fn average_of(results: &[SolveResult]) -> Option<AverageResult> {
    let trim = trim_count(results.len())?;
    let mut sorted = results.to_vec();
    sorted.sort_unstable();
    // DNFs sort last, so when there are more than `trim` of them one is still
    // in the counted range and `counted_mean` turns the average into a DNF.
    let counted = sorted.get(trim..sorted.len().saturating_sub(trim))?;
    counted_mean(counted)
}

/// Builds a mean from an exact sum and a count, or `None` if the count is zero
/// or does not fit in a `u32`.
fn exact_mean(sum_millis: u64, count: usize) -> Option<AverageResult> {
    let count = NonZeroU32::new(u32::value_from(count).ok()?)?;
    Some(AverageResult::Mean { sum_millis, count })
}

/// The mean of every result in `results`, a DNF if any is a DNF, and `None` if
/// the slice is empty or too long to count.
///
/// The sum cannot overflow `u64`: a `SolveTime` is at most 86 400 000 ms and
/// the count is at most `u32::MAX`, which gives at most about 3.7e17. The
/// addition is checked anyway, so a longer slice yields `None` instead of
/// wrapping or panicking.
fn counted_mean(results: &[SolveResult]) -> Option<AverageResult> {
    let sum = results.iter().try_fold(0_u64, |sum, result| match result {
        SolveResult::Time(time) => sum.checked_add(u64::from(time.millis())),
        SolveResult::Dnf => Some(sum),
    })?;
    let mean = exact_mean(sum, results.len())?;
    if results
        .iter()
        .any(|result| matches!(result, SolveResult::Dnf))
    {
        Some(AverageResult::Dnf)
    } else {
        Some(mean)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubeccino_core::SolveTime;

    const DNF: SolveResult = SolveResult::Dnf;

    fn t(millis: u32) -> SolveResult {
        SolveResult::Time(SolveTime::from_millis(millis).unwrap())
    }

    fn times(millis: &[u32]) -> Vec<SolveResult> {
        millis.iter().map(|&m| t(m)).collect()
    }

    fn mean(sum_millis: u64, count: u32) -> AverageResult {
        AverageResult::Mean {
            sum_millis,
            count: NonZeroU32::new(count).unwrap(),
        }
    }

    /// Asserts that `actual` is a `Mean` with exactly this sum and count.
    /// `AverageResult` equality is by value, so comparing against `mean(..)`
    /// would also accept `{14, 1}` for `{42, 3}`.
    #[track_caller]
    fn assert_mean(actual: Option<AverageResult>, sum_millis: u64, count: u32) {
        match actual {
            Some(AverageResult::Mean {
                sum_millis: actual_sum,
                count: actual_count,
            }) => {
                assert_eq!(actual_sum, sum_millis, "sum of {actual:?}");
                assert_eq!(actual_count.get(), count, "count of {actual:?}");
            }
            other => panic!("expected Some(Mean {{ {sum_millis}, {count} }}), got {other:?}"),
        }
    }

    // trim_count

    #[test]
    fn trim_count_is_none_below_five() {
        for n in 0..=4 {
            assert_eq!(trim_count(n), None, "n = {n}");
        }
    }

    #[test]
    fn trim_count_of_five_removes_best_and_worst() {
        assert_eq!(trim_count(5), Some(1));
    }

    #[test]
    fn trim_count_matches_five_percent_rounded_up() {
        assert_eq!(trim_count(12), Some(1));
        assert_eq!(trim_count(50), Some(3));
        assert_eq!(trim_count(100), Some(5));
        assert_eq!(trim_count(1000), Some(50));
    }

    #[test]
    fn trim_count_rounds_up_just_past_a_multiple_of_twenty() {
        assert_eq!(trim_count(6), Some(1));
        assert_eq!(trim_count(11), Some(1));
        assert_eq!(trim_count(20), Some(1));
        assert_eq!(trim_count(21), Some(2));
        assert_eq!(trim_count(40), Some(2));
        assert_eq!(trim_count(41), Some(3));
    }

    #[test]
    fn trim_count_does_not_overflow_at_the_largest_size() {
        assert_eq!(trim_count(usize::MAX), Some(usize::MAX / 20 + 1));
    }

    // mean_of

    #[test]
    fn mean_of_nothing_is_none() {
        assert_eq!(mean_of(&[]), None);
    }

    #[test]
    fn mean_of_three_keeps_the_exact_sum_and_count() {
        assert_mean(mean_of(&times(&[10_000, 11_000, 12_345])), 33_345, 3);
    }

    #[test]
    fn mean_of_three_with_a_dnf_is_dnf() {
        assert_eq!(
            mean_of(&[t(10_000), DNF, t(12_000)]),
            Some(AverageResult::Dnf)
        );
    }

    #[test]
    fn mean_of_only_dnfs_is_dnf() {
        assert_eq!(mean_of(&[DNF, DNF]), Some(AverageResult::Dnf));
    }

    #[test]
    fn mean_of_one_result_is_that_result() {
        assert_mean(mean_of(&[t(9_870)]), 9_870, 1);
        assert_eq!(mean_of(&[DNF]), Some(AverageResult::Dnf));
    }

    #[test]
    fn mean_of_does_not_trim() {
        assert_mean(
            mean_of(&times(&[1_000, 2_000, 3_000, 4_000, 100_000])),
            110_000,
            5,
        );
    }

    #[test]
    fn mean_of_the_maximum_time_keeps_the_exact_sum() {
        assert_mean(mean_of(&times(&[86_400_000, 86_400_000])), 172_800_000, 2);
    }

    // average_of

    #[test]
    fn average_of_fewer_than_five_results_is_none() {
        assert_eq!(average_of(&[]), None);
        assert_eq!(average_of(&times(&[1_000, 2_000, 3_000, 4_000])), None);
    }

    #[test]
    fn average_of_five_without_dnf_removes_best_and_worst() {
        let results = times(&[11_000, 9_000, 40_000, 10_000, 12_000]);
        assert_mean(average_of(&results), 33_000, 3);
    }

    #[test]
    fn average_of_five_with_one_dnf_removes_it_as_the_worst() {
        let results = [t(11_000), DNF, t(9_000), t(10_000), t(12_000)];
        assert_mean(average_of(&results), 33_000, 3);
    }

    #[test]
    fn average_of_five_with_two_dnfs_is_dnf() {
        let results = [t(11_000), DNF, t(9_000), DNF, t(12_000)];
        assert_eq!(average_of(&results), Some(AverageResult::Dnf));
    }

    #[test]
    fn average_of_five_with_only_dnfs_is_dnf() {
        assert_eq!(average_of(&[DNF; 5]), Some(AverageResult::Dnf));
    }

    #[test]
    fn average_of_five_with_tied_best_and_worst_removes_one_of_each() {
        // Two equal bests and two equal worsts: only one of each is removed,
        // so the counted results are a best, a worst and the middle one.
        let results = times(&[9_000, 9_000, 10_000, 15_000, 15_000]);
        assert_mean(average_of(&results), 34_000, 3);
    }

    #[test]
    fn average_of_five_with_all_equal_results_is_that_value() {
        let results = times(&[10_000; 5]);
        assert_mean(average_of(&results), 30_000, 3);
    }

    #[test]
    fn average_of_twelve_with_one_dnf_trims_it() {
        let mut results = times(&[10_000; 12]);
        results[7] = DNF;
        results[3] = t(5_000);
        // Best (5.00) and the DNF are removed; ten 10.00 results remain.
        assert_mean(average_of(&results), 100_000, 10);
    }

    #[test]
    fn average_of_twelve_with_two_dnfs_is_dnf() {
        let mut results = times(&[10_000; 12]);
        results[2] = DNF;
        results[9] = DNF;
        assert_eq!(average_of(&results), Some(AverageResult::Dnf));
    }

    #[test]
    fn average_of_fifty_allows_as_many_dnfs_as_it_trims() {
        let mut results = times(&[10_000; 50]);
        for slot in [1, 20, 49] {
            results[slot] = DNF;
        }
        // Three DNFs are the three worst; the three best are 10.00 as well.
        assert_mean(average_of(&results), 440_000, 44);
        results[0] = DNF;
        assert_eq!(average_of(&results), Some(AverageResult::Dnf));
    }

    #[test]
    fn average_of_does_not_depend_on_input_order() {
        let ascending = times(&[9_000, 10_000, 11_000, 12_000, 40_000]);
        let descending = times(&[40_000, 12_000, 11_000, 10_000, 9_000]);
        assert_eq!(average_of(&ascending), average_of(&descending));
    }

    #[test]
    fn average_of_does_not_modify_its_input() {
        let results = times(&[40_000, 9_000, 11_000, 10_000, 12_000]);
        let before = results.clone();
        let _ = average_of(&results);
        assert_eq!(results, before);
    }

    // exact_mean

    #[test]
    fn exact_mean_of_zero_count_is_none() {
        assert_eq!(exact_mean(0, 0), None);
    }

    #[test]
    fn exact_mean_keeps_sum_and_count() {
        assert_mean(exact_mean(42, 3), 42, 3);
        assert_mean(exact_mean(0, 1), 0, 1);
        assert_mean(
            exact_mean(7, usize::try_from(u32::MAX).unwrap()),
            7,
            u32::MAX,
        );
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn exact_mean_of_a_count_beyond_u32_is_none() {
        assert_eq!(exact_mean(0, usize::try_from(u32::MAX).unwrap() + 1), None);
    }

    // AverageResult

    #[test]
    fn equal_values_with_different_sum_and_count_are_equal() {
        assert_eq!(mean(30, 3), mean(20, 2));
        assert_eq!(mean(10, 1), mean(30_000, 3_000));
        assert_eq!(
            mean(30, 3).cmp(&mean(20, 2)),
            Ordering::Equal,
            "Eq must agree with Ord"
        );
    }

    #[test]
    fn means_are_ordered_by_exact_value_not_rounded_value() {
        // 37034 / 3 = 12344.67 and 12345 / 1 = 12345: they would tie if the
        // first were rounded to whole milliseconds.
        let lower = mean(37_034, 3);
        let higher = mean(12_345, 1);
        assert!(lower < higher);
        assert!(higher > lower);
        assert_ne!(lower, higher);
    }

    #[test]
    fn dnf_is_greater_than_every_mean() {
        assert!(AverageResult::Dnf > mean(u64::MAX, 1));
        assert!(mean(0, 1) < AverageResult::Dnf);
    }

    #[test]
    fn dnf_equals_dnf() {
        assert_eq!(AverageResult::Dnf, AverageResult::Dnf);
        assert_eq!(AverageResult::Dnf.cmp(&AverageResult::Dnf), Ordering::Equal);
    }

    #[test]
    fn dnf_does_not_equal_a_mean() {
        assert_ne!(AverageResult::Dnf, mean(0, 1));
    }

    #[test]
    fn comparison_of_the_largest_sums_does_not_overflow() {
        let a = mean(u64::MAX, u32::MAX);
        let b = mean(u64::MAX - 1, u32::MAX);
        assert!(b < a);
    }

    #[test]
    fn the_best_of_several_averages_is_found_by_exact_comparison() {
        let averages = [mean(37_034, 3), mean(12_345, 1), AverageResult::Dnf];
        assert_eq!(averages.iter().copied().min(), Some(mean(37_034, 3)));
        assert_eq!(averages.iter().copied().max(), Some(AverageResult::Dnf));
    }

    // format

    #[test]
    fn format_rounds_the_exact_mean_once() {
        let results = times(&[12_344, 12_345, 12_345]);
        let result = mean_of(&results).unwrap();
        assert_mean(Some(result), 37_034, 3);
        // Rounding to 12.345 first and then to the hundredth would give 12.35.
        assert_eq!(result.format(Precision::Hundredths), "12.34");
        assert_eq!(result.format(Precision::Thousandths), "12.345");
    }

    #[test]
    fn format_of_dnf_is_dnf() {
        assert_eq!(AverageResult::Dnf.format(Precision::Hundredths), "DNF");
        assert_eq!(AverageResult::Dnf.format(Precision::Thousandths), "DNF");
    }

    #[test]
    fn format_of_an_average_uses_the_trimmed_mean() {
        let results = times(&[9_000, 10_000, 11_000, 12_000, 40_000]);
        let result = average_of(&results).unwrap();
        assert_eq!(result.format(Precision::Hundredths), "11.00");
    }
}
