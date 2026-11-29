// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Rolling means and averages over a chronological list of results.
//!
//! The functions take results oldest first. A [`Window`] says what is
//! computed over each run of consecutive results, and each window evaluates to
//! exactly what [`mean_of`] or [`average_of`] gives for the same slice.
//!
//! [`best_average`] and [`rolling_averages`] share one sliding pass. It keeps
//! the current window in an order-statistics structure, so each step costs
//! `O(log V)` instead of sorting the window again, and a whole series costs
//! `O(N log N)`.

use std::num::NonZeroU32;

use conv2::ValueFrom;
use cubeccino_core::SolveResult;

use crate::average::{AverageResult, average_of, mean_of, trim_count};
use crate::order_statistics::RankedMultiset;

/// What is computed over each run of consecutive results.
///
/// # Examples
///
/// ```
/// use cubeccino_stats::Window;
///
/// assert_eq!(Window::MeanOf(3).size(), 3);
/// assert_eq!(Window::AverageOf(12).size(), 12);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Window {
    /// The mean of `n` consecutive results (mo3): nothing is trimmed, and any
    /// DNF makes it a DNF (WCA Regulations 9f10 and 9f11 for `n = 3`).
    ///
    /// `MeanOf(0)` is not a window.
    MeanOf(usize),
    /// The trimmed average of `n` consecutive results (ao5, ao12, ...), trimmed
    /// by `trim_count(n)` (see [`trim_count`]) from each end.
    ///
    /// For `n = 5` the WCA trimming and DNF rules (Regulations 9f8 and 9f9)
    /// are applied to the results as given; the results are not truncated to
    /// the hundredths that Regulation 9f1 records, so a caller that wants that
    /// maps each single to its recorded value first. For other sizes the
    /// trimming is a community convention. Fewer than 5 results do not form an
    /// average, so `AverageOf(n)` with `n < 5` is not a window.
    AverageOf(usize),
}

impl Window {
    /// How many consecutive results the window covers.
    ///
    /// # Examples
    ///
    /// ```
    /// use cubeccino_stats::Window;
    ///
    /// assert_eq!(Window::MeanOf(3).size(), 3);
    /// assert_eq!(Window::AverageOf(100).size(), 100);
    /// ```
    #[must_use]
    pub const fn size(self) -> usize {
        match self {
            Self::MeanOf(n) | Self::AverageOf(n) => n,
        }
    }

    /// How many results are trimmed from each end, or `None` if this is not a
    /// valid window.
    const fn trim(self) -> Option<usize> {
        match self {
            Self::MeanOf(0) => None,
            Self::MeanOf(_) => Some(0),
            Self::AverageOf(n) => trim_count(n),
        }
    }
}

/// The window ending at the last result: the mean or average of the last
/// `window.size()` results.
///
/// `None` if there are fewer results than the window needs, if the window is
/// not valid (see [`Window`]), or if the count cannot be represented (more
/// than `u32::MAX` counted results, which is unreachable in practice).
///
/// # Examples
///
/// ```
/// use cubeccino_core::{Precision, SolveResult, SolveTime};
/// use cubeccino_stats::{Window, current_average};
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let mut results = Vec::new();
/// for millis in [30_000, 9_000, 10_000, 11_000, 12_000, 40_000] {
///     results.push(SolveResult::Time(SolveTime::from_millis(millis)?));
/// }
/// // The last five are 9, 10, 11, 12 and 40; the best and worst are trimmed.
/// let ao5 = current_average(&results, Window::AverageOf(5)).ok_or("too few results")?;
/// assert_eq!(ao5.format(Precision::Hundredths), "11.00");
/// assert_eq!(current_average(&results[..2], Window::AverageOf(5)), None);
/// # Ok(())
/// # }
/// ```
#[must_use]
pub fn current_average(results: &[SolveResult], window: Window) -> Option<AverageResult> {
    let start = results.len().checked_sub(window.size())?;
    let tail = results.get(start..)?;
    match window {
        Window::MeanOf(_) => mean_of(tail),
        Window::AverageOf(_) => average_of(tail),
    }
}

/// The best (smallest) window over `results`, with the index of the last
/// result of that window.
///
/// The index is into `results` and inclusive: the best window is
/// `results[index + 1 - window.size()..=index]`. Averages compare by exact
/// value, and a DNF is worse than every mean. If several windows are equally
/// good the earliest wins, so a later equal average does not replace an
/// earlier personal best. If every window is a DNF the result is a DNF at the
/// first window's end.
///
/// `None` if no window is complete (fewer results than the window needs), if
/// the window is not valid (see [`Window`]), or if the count cannot be
/// represented.
///
/// # Examples
///
/// ```
/// use cubeccino_core::{Precision, SolveResult, SolveTime};
/// use cubeccino_stats::{Window, best_average};
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let mut results = Vec::new();
/// for millis in [20_000, 20_000, 20_000, 10_000, 10_000, 10_000, 20_000] {
///     results.push(SolveResult::Time(SolveTime::from_millis(millis)?));
/// }
/// let (best, end) = best_average(&results, Window::MeanOf(3)).ok_or("no window")?;
/// assert_eq!(best.format(Precision::Hundredths), "10.00");
/// assert_eq!(end, 5);
/// # Ok(())
/// # }
/// ```
#[must_use]
pub fn best_average(results: &[SolveResult], window: Window) -> Option<(AverageResult, usize)> {
    Slides::new(results, window)?
        .enumerate()
        .filter_map(|(end, average)| average.map(|average| (average, end)))
        // Replacing only on a strictly smaller value keeps the earliest window
        // among equals.
        .reduce(|best, candidate| {
            if candidate.0 < best.0 {
                candidate
            } else {
                best
            }
        })
}

/// The window ending at every result, for charts.
///
/// The list has one entry per result: entry `i` is the window ending at
/// `results[i]`, and is `None` while fewer than `window.size()` results have
/// been seen. For a window that is not valid (see [`Window`]), or whose count
/// cannot be represented, every entry is `None`.
///
/// # Examples
///
/// ```
/// use cubeccino_core::{Precision, SolveResult, SolveTime};
/// use cubeccino_stats::{Window, rolling_averages};
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let mut results = Vec::new();
/// for millis in [10_000, 11_000, 12_000, 14_000] {
///     results.push(SolveResult::Time(SolveTime::from_millis(millis)?));
/// }
/// let series = rolling_averages(&results, Window::MeanOf(3));
/// assert_eq!(series.len(), 4);
/// assert_eq!(series[1], None);
/// assert_eq!(
///     series[2].ok_or("no mean")?.format(Precision::Hundredths),
///     "11.00"
/// );
/// assert_eq!(
///     series[3].ok_or("no mean")?.format(Precision::Hundredths),
///     "12.33"
/// );
/// # Ok(())
/// # }
/// ```
#[must_use]
pub fn rolling_averages(results: &[SolveResult], window: Window) -> Vec<Option<AverageResult>> {
    Slides::new(results, window).map_or_else(
        || std::iter::repeat_n(None, results.len()).collect(),
        Iterator::collect,
    )
}

/// One pass of a window sliding over the results, yielding the window ending
/// at each result in turn (`None` until the window is full).
struct Slides<'a> {
    results: &'a [SolveResult],
    /// The finite values currently inside the window.
    finite: RankedMultiset,
    /// How many DNFs are currently inside the window.
    dnf_count: usize,
    size: usize,
    trim: usize,
    /// How many of the `size` results a window counts: `size - 2 * trim`.
    counted: NonZeroU32,
    /// The index of the result the next step adds.
    next_index: usize,
}

impl<'a> Slides<'a> {
    /// `None` if `window` is not valid or its counted size does not fit in a
    /// `u32`.
    fn new(results: &'a [SolveResult], window: Window) -> Option<Self> {
        let size = window.size();
        let trim = window.trim()?;
        let counted =
            NonZeroU32::new(u32::value_from(size.checked_sub(trim.checked_mul(2)?)?).ok()?)?;
        let values = results
            .iter()
            .filter_map(|result| match result {
                SolveResult::Time(time) => Some(time.millis()),
                SolveResult::Dnf => None,
            })
            .collect();
        Some(Self {
            results,
            finite: RankedMultiset::new(values),
            dnf_count: 0,
            size,
            trim,
            counted,
            next_index: 0,
        })
    }

    fn add(&mut self, result: SolveResult) -> Option<()> {
        match result {
            SolveResult::Time(time) => self.finite.insert(time.millis()),
            SolveResult::Dnf => {
                self.dnf_count = self.dnf_count.checked_add(1)?;
                Some(())
            }
        }
    }

    fn remove(&mut self, result: SolveResult) -> Option<()> {
        match result {
            SolveResult::Time(time) => self.finite.remove(time.millis()),
            SolveResult::Dnf => {
                self.dnf_count = self.dnf_count.checked_sub(1)?;
                Some(())
            }
        }
    }

    /// Slides the window to end at `index`, then evaluates it. `None` while
    /// the window is not yet full.
    fn advance(&mut self, index: usize, incoming: SolveResult) -> Option<AverageResult> {
        self.add(incoming)?;
        if let Some(outgoing_index) = index.checked_sub(self.size) {
            let outgoing = *self.results.get(outgoing_index)?;
            self.remove(outgoing)?;
        }
        if index.checked_add(1)? < self.size {
            return None;
        }
        self.evaluate()
    }

    /// The average of the full window.
    ///
    /// DNFs are the worst results, so while there are at most `trim` of them
    /// they all fall in the trimmed top, and the counted results are ranks
    /// `trim..size - trim` of the finite values: the sum of the
    /// `size - trim` smallest minus the sum of the `trim` smallest. More DNFs
    /// than `trim` puts a DNF in the counted range.
    fn evaluate(&self) -> Option<AverageResult> {
        if self.dnf_count > self.trim {
            return Some(AverageResult::Dnf);
        }
        let upper = self
            .finite
            .sum_smallest(self.size.checked_sub(self.trim)?)?;
        let lower = self.finite.sum_smallest(self.trim)?;
        Some(AverageResult::Mean {
            sum_millis: upper.checked_sub(lower)?,
            count: self.counted,
        })
    }
}

impl Iterator for Slides<'_> {
    type Item = Option<AverageResult>;

    fn next(&mut self) -> Option<Self::Item> {
        let index = self.next_index;
        let incoming = *self.results.get(index)?;
        self.next_index = index.checked_add(1)?;
        // Updates cannot fail: every finite value was registered up front and
        // every removal undoes an earlier addition. If one did, the current
        // entry is `None` and the window state would no longer be trustworthy.
        Some(self.advance(index, incoming))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.results.len().saturating_sub(self.next_index);
        (remaining, Some(remaining))
    }
}

impl ExactSizeIterator for Slides<'_> {}

#[cfg(test)]
mod tests {
    use super::*;
    use cubeccino_core::SolveTime;
    use proptest::prelude::*;

    const DNF: SolveResult = SolveResult::Dnf;

    fn t(millis: u32) -> SolveResult {
        SolveResult::Time(SolveTime::from_millis(millis).unwrap())
    }

    fn times(millis: &[u32]) -> Vec<SolveResult> {
        millis.iter().map(|&m| t(m)).collect()
    }

    const DNF_AVG: Option<AverageResult> = Some(AverageResult::Dnf);

    /// The exact fields of an average, so equality is structural and not only
    /// by value: `AverageResult` equality would accept `{14, 1}` for `{42, 3}`.
    #[derive(Debug, PartialEq, Eq)]
    enum Parts {
        Dnf,
        Mean { sum_millis: u64, count: u32 },
    }

    fn parts(average: AverageResult) -> Parts {
        match average {
            AverageResult::Mean { sum_millis, count } => Parts::Mean {
                sum_millis,
                count: count.get(),
            },
            AverageResult::Dnf => Parts::Dnf,
        }
    }

    fn all_parts(series: &[Option<AverageResult>]) -> Vec<Option<Parts>> {
        series.iter().map(|entry| entry.map(parts)).collect()
    }

    /// The expected structure of a mean entry in a series.
    const fn mean_parts(sum_millis: u64, count: u32) -> Parts {
        Parts::Mean { sum_millis, count }
    }

    const DNF_PARTS: Option<Parts> = Some(Parts::Dnf);

    /// Asserts that `actual` is a `Mean` with exactly this sum and count.
    #[track_caller]
    fn assert_mean(actual: Option<AverageResult>, sum_millis: u64, count: u32) {
        assert_eq!(
            actual.map(parts),
            Some(mean_parts(sum_millis, count)),
            "structure of {actual:?}"
        );
    }

    /// Asserts that `actual` is a `Mean` with exactly this sum and count, ending
    /// at exactly this index.
    #[track_caller]
    fn assert_best_mean(
        actual: Option<(AverageResult, usize)>,
        sum_millis: u64,
        count: u32,
        end: usize,
    ) {
        assert_eq!(
            actual.map(|(average, index)| (parts(average), index)),
            Some((Parts::Mean { sum_millis, count }, end)),
            "structure of {actual:?}"
        );
    }

    // Window

    #[test]
    fn window_size_is_the_number_of_results() {
        assert_eq!(Window::MeanOf(3).size(), 3);
        assert_eq!(Window::AverageOf(5).size(), 5);
        assert_eq!(Window::AverageOf(100).size(), 100);
        assert_eq!(Window::MeanOf(0).size(), 0);
    }

    #[test]
    fn invalid_windows_have_no_trim() {
        assert_eq!(Window::MeanOf(0).trim(), None);
        for n in 0..5 {
            assert_eq!(Window::AverageOf(n).trim(), None, "n = {n}");
        }
    }

    #[test]
    fn valid_windows_trim_like_their_definition() {
        assert_eq!(Window::MeanOf(1).trim(), Some(0));
        assert_eq!(Window::MeanOf(3).trim(), Some(0));
        assert_eq!(Window::AverageOf(5).trim(), Some(1));
        assert_eq!(Window::AverageOf(100).trim(), Some(5));
    }

    // current_average

    #[test]
    fn current_average_with_too_few_results_is_none() {
        assert_eq!(current_average(&[], Window::MeanOf(3)), None);
        assert_eq!(current_average(&times(&[1, 2]), Window::MeanOf(3)), None);
        assert_eq!(
            current_average(&times(&[1, 2, 3, 4]), Window::AverageOf(5)),
            None
        );
    }

    #[test]
    fn current_average_uses_only_the_last_results() {
        let results = times(&[500, 10_000, 11_000, 12_000]);
        assert_mean(current_average(&results, Window::MeanOf(3)), 33_000, 3);
        assert_mean(current_average(&results, Window::MeanOf(4)), 33_500, 4);
    }

    #[test]
    fn current_average_of_a_trimmed_window_removes_best_and_worst() {
        let results = times(&[1, 10_000, 11_000, 12_000, 13_000, 40_000]);
        assert_mean(current_average(&results, Window::AverageOf(5)), 36_000, 3);
    }

    #[test]
    fn current_average_with_a_dnf_in_the_window() {
        let results = [t(10_000), t(11_000), DNF];
        assert_eq!(current_average(&results, Window::MeanOf(3)), DNF_AVG);
        assert_eq!(current_average(&results, Window::MeanOf(2)), DNF_AVG);
        assert_eq!(current_average(&results, Window::MeanOf(1)), DNF_AVG);
    }

    #[test]
    fn current_average_of_an_invalid_window_is_none() {
        let results = times(&[1, 2, 3, 4, 5, 6]);
        assert_eq!(current_average(&results, Window::MeanOf(0)), None);
        assert_eq!(current_average(&results, Window::AverageOf(4)), None);
        assert_eq!(current_average(&results, Window::AverageOf(0)), None);
    }

    // best_average

    #[test]
    fn best_average_of_too_few_results_is_none() {
        assert_eq!(best_average(&[], Window::MeanOf(3)), None);
        assert_eq!(best_average(&times(&[1, 2]), Window::MeanOf(3)), None);
        assert_eq!(
            best_average(&times(&[1, 2, 3, 4]), Window::AverageOf(5)),
            None
        );
    }

    #[test]
    fn best_average_of_an_invalid_window_is_none() {
        let results = times(&[1, 2, 3, 4, 5, 6]);
        assert_eq!(best_average(&results, Window::MeanOf(0)), None);
        assert_eq!(best_average(&results, Window::AverageOf(4)), None);
    }

    #[test]
    fn best_average_end_index_is_the_last_result_of_the_window() {
        let results = times(&[20_000, 20_000, 20_000, 10_000, 10_000, 10_000, 20_000]);
        assert_best_mean(best_average(&results, Window::MeanOf(3)), 30_000, 3, 5);
    }

    #[test]
    fn best_average_of_exactly_one_window_ends_at_its_last_result() {
        let results = times(&[3_000, 1_000, 2_000]);
        assert_best_mean(best_average(&results, Window::MeanOf(3)), 6_000, 3, 2);
    }

    #[test]
    fn best_average_tie_goes_to_the_earliest_window() {
        let results = times(&[10_000; 6]);
        assert_best_mean(best_average(&results, Window::MeanOf(3)), 30_000, 3, 2);
        let results = times(&[10_000, 12_000, 14_000, 12_000, 14_000, 10_000, 12_000]);
        // Windows ending at 2, 3, 4, 5 and 6 are 12.00, 12.67, 13.33, 12.00
        // and 12.00: the first of the equal bests is at index 2.
        assert_best_mean(best_average(&results, Window::MeanOf(3)), 36_000, 3, 2);
    }

    #[test]
    fn best_average_of_all_dnf_windows_is_a_dnf_at_the_first_window() {
        let results = [DNF; 6];
        assert_eq!(
            best_average(&results, Window::MeanOf(3)),
            Some((AverageResult::Dnf, 2))
        );
        assert_eq!(
            best_average(&results, Window::AverageOf(5)),
            Some((AverageResult::Dnf, 4))
        );
    }

    #[test]
    fn best_average_prefers_any_mean_to_a_dnf_window() {
        let results = [DNF, DNF, DNF, t(5_000), t(6_000), t(7_000)];
        assert_best_mean(best_average(&results, Window::MeanOf(3)), 18_000, 3, 5);
    }

    #[test]
    fn best_average_uses_exact_value_not_rounded_value() {
        // The first window sums to 37035 ms; the windows from index 3 on sum
        // to 37034 ms, one millisecond less. The tie among those is won by
        // the earliest, which ends at index 3.
        let results = times(&[12_345, 12_345, 12_345, 12_344, 12_345, 12_345]);
        assert_best_mean(best_average(&results, Window::MeanOf(3)), 37_034, 3, 3);
    }

    // rolling_averages

    #[test]
    fn rolling_averages_has_one_entry_per_result() {
        for len in 0..10 {
            let results = times(&vec![1_000; len]);
            assert_eq!(rolling_averages(&results, Window::MeanOf(3)).len(), len);
            assert_eq!(rolling_averages(&results, Window::AverageOf(5)).len(), len);
        }
    }

    #[test]
    fn rolling_averages_is_none_until_the_window_is_full() {
        let results = times(&[1_000; 8]);
        let series = rolling_averages(&results, Window::AverageOf(5));
        assert_eq!(&series[..4], &[None, None, None, None]);
        assert!(series[4..].iter().all(Option::is_some));
    }

    #[test]
    fn rolling_averages_of_a_window_larger_than_the_input_is_all_none() {
        let results = times(&[1_000; 4]);
        assert_eq!(
            rolling_averages(&results, Window::AverageOf(5)),
            vec![None; 4]
        );
    }

    #[test]
    fn rolling_averages_of_an_invalid_window_is_all_none() {
        let results = times(&[1_000; 6]);
        assert_eq!(rolling_averages(&results, Window::MeanOf(0)), vec![None; 6]);
        assert_eq!(
            rolling_averages(&results, Window::AverageOf(4)),
            vec![None; 6]
        );
    }

    #[test]
    fn rolling_averages_of_nothing_is_empty() {
        assert_eq!(rolling_averages(&[], Window::MeanOf(3)), Vec::new());
    }

    #[test]
    fn rolling_average_of_five_without_dnf() {
        let results = times(&[10_000, 11_000, 12_000, 13_000, 40_000, 20_000, 14_000]);
        let series = rolling_averages(&results, Window::AverageOf(5));
        assert_eq!(
            all_parts(&series),
            vec![
                None,
                None,
                None,
                None,
                Some(mean_parts(36_000, 3)),
                Some(mean_parts(45_000, 3)),
                Some(mean_parts(47_000, 3)),
            ]
        );
        assert_best_mean(best_average(&results, Window::AverageOf(5)), 36_000, 3, 4);
        assert_mean(current_average(&results, Window::AverageOf(5)), 47_000, 3);
    }

    #[test]
    fn rolling_average_of_five_with_one_dnf_trims_it_as_the_worst() {
        let results = [
            t(10_000),
            t(11_000),
            t(12_000),
            DNF,
            t(13_000),
            t(14_000),
            t(15_000),
        ];
        assert_eq!(
            all_parts(&rolling_averages(&results, Window::AverageOf(5))),
            vec![
                None,
                None,
                None,
                None,
                Some(mean_parts(36_000, 3)),
                Some(mean_parts(39_000, 3)),
                Some(mean_parts(42_000, 3)),
            ]
        );
    }

    #[test]
    fn rolling_average_of_five_with_two_dnfs_is_dnf() {
        let results = [
            t(10_000),
            DNF,
            t(12_000),
            DNF,
            t(13_000),
            t(14_000),
            t(15_000),
        ];
        assert_eq!(
            all_parts(&rolling_averages(&results, Window::AverageOf(5))),
            vec![
                None,
                None,
                None,
                None,
                DNF_PARTS,
                DNF_PARTS,
                Some(mean_parts(42_000, 3)),
            ]
        );
        assert_best_mean(best_average(&results, Window::AverageOf(5)), 42_000, 3, 6);
    }

    #[test]
    fn rolling_mean_of_three_with_a_dnf_is_dnf_while_it_is_in_the_window() {
        let results = [
            t(10_000),
            t(11_000),
            t(12_000),
            DNF,
            t(13_000),
            t(14_000),
            t(15_000),
        ];
        assert_eq!(
            all_parts(&rolling_averages(&results, Window::MeanOf(3))),
            vec![
                None,
                None,
                Some(mean_parts(33_000, 3)),
                DNF_PARTS,
                DNF_PARTS,
                DNF_PARTS,
                Some(mean_parts(42_000, 3)),
            ]
        );
        assert_best_mean(best_average(&results, Window::MeanOf(3)), 33_000, 3, 2);
    }

    #[test]
    fn rolling_averages_does_not_modify_its_input() {
        let results = times(&[40_000, 9_000, 11_000, 10_000, 12_000, 8_000]);
        let before = results.clone();
        let _ = rolling_averages(&results, Window::AverageOf(5));
        let _ = best_average(&results, Window::AverageOf(5));
        assert_eq!(results, before);
    }

    #[test]
    fn rolling_averages_of_a_large_window_removes_five_percent_each_end() {
        // 100 results of 10.00 s, with the five best at 1 s and the five
        // worst at 99 s: all ten are trimmed, leaving ninety 10.00 s.
        let mut millis = vec![10_000; 100];
        for slot in millis.iter_mut().take(5) {
            *slot = 1_000;
        }
        for slot in millis.iter_mut().skip(95) {
            *slot = 99_000;
        }
        let results = times(&millis);
        let series = rolling_averages(&results, Window::AverageOf(100));
        assert_mean(series.last().copied().flatten(), 900_000, 90);
        assert_eq!(series.iter().filter(|entry| entry.is_some()).count(), 1);
    }

    // Property tests against a brute-force reference.

    /// The reference for one window: the slice evaluated by `mean_of` or
    /// `average_of`, `None` for a window that is not valid.
    fn reference_window(results: &[SolveResult], window: Window) -> Option<AverageResult> {
        match window {
            Window::MeanOf(0) => None,
            Window::MeanOf(_) => mean_of(results),
            Window::AverageOf(_) => average_of(results),
        }
    }

    fn reference_rolling(results: &[SolveResult], window: Window) -> Vec<Option<AverageResult>> {
        let size = window.size();
        (0..results.len())
            .map(|end| {
                let start = (end + 1).checked_sub(size)?;
                reference_window(&results[start..=end], window)
            })
            .collect()
    }

    /// The first minimum over every complete window.
    fn reference_best(results: &[SolveResult], window: Window) -> Option<(AverageResult, usize)> {
        let mut best: Option<(AverageResult, usize)> = None;
        for (end, average) in reference_rolling(results, window).into_iter().enumerate() {
            if let Some(average) = average
                && best.is_none_or(|(current, _)| average < current)
            {
                best = Some((average, end));
            }
        }
        best
    }

    fn reference_current(results: &[SolveResult], window: Window) -> Option<AverageResult> {
        reference_rolling(results, window).last().copied().flatten()
    }

    fn result_strategy(max_millis: u32) -> impl Strategy<Value = SolveResult> {
        prop_oneof![
            1 => Just(SolveResult::Dnf),
            4 => (0..=max_millis).prop_map(t),
        ]
    }

    fn window_strategy() -> impl Strategy<Value = Window> {
        prop_oneof![
            (0_usize..=6).prop_map(Window::MeanOf),
            (0_usize..=30).prop_map(Window::AverageOf),
            prop::sample::select(vec![41_usize, 50, 60, 80, 100]).prop_map(Window::AverageOf),
        ]
    }

    /// Results for a large trimmed window whose last `size` results hold
    /// exactly `trim` or `trim + 1` DNFs at random positions: the boundary at
    /// which the average turns into a DNF.
    fn dnf_boundary_case() -> impl Strategy<Value = (Vec<SolveResult>, Window, usize, usize)> {
        (
            prop::sample::select(vec![41_usize, 50, 60, 80, 100]),
            0_usize..=20,
            0_usize..=1,
        )
            .prop_flat_map(|(size, extra, over)| {
                let trim = trim_count(size).unwrap();
                let dnfs = trim + over;
                let len = size + extra;
                (
                    prop::collection::vec(0_u32..=30, len),
                    prop::sample::subsequence((extra..len).collect::<Vec<_>>(), dnfs),
                )
                    .prop_map(move |(millis, positions)| {
                        let mut results = times(&millis);
                        for position in positions {
                            results[position] = DNF;
                        }
                        (results, Window::AverageOf(size), trim, dnfs)
                    })
            })
    }

    fn check_against_reference(results: &[SolveResult], window: Window) {
        let expected_series = reference_rolling(results, window);
        let series = rolling_averages(results, window);
        assert_eq!(series.len(), results.len());
        assert_eq!(series, expected_series, "series for {window:?}");
        assert_eq!(
            all_parts(&series),
            all_parts(&expected_series),
            "structure of the series for {window:?}"
        );

        let best = best_average(results, window);
        let expected_best = reference_best(results, window);
        assert_eq!(best, expected_best, "best for {window:?}");
        assert_eq!(
            best.map(|(average, end)| (parts(average), end)),
            expected_best.map(|(average, end)| (parts(average), end)),
            "structure of the best for {window:?}"
        );

        let current = current_average(results, window);
        let expected_current = reference_current(results, window);
        assert_eq!(current, expected_current, "current for {window:?}");
        assert_eq!(
            current.map(parts),
            expected_current.map(parts),
            "structure of the current for {window:?}"
        );

        // The count of a mean is exactly `size - 2 * trim`.
        if let Some(trim) = window.trim() {
            let counted = u32::try_from(window.size() - 2 * trim).unwrap();
            for average in series.iter().flatten() {
                if let AverageResult::Mean { count, .. } = average {
                    assert_eq!(count.get(), counted, "count for {window:?}");
                }
            }
        }
    }

    proptest! {
        #[test]
        fn rolling_statistics_match_the_reference_with_frequent_ties(
            results in prop::collection::vec(result_strategy(20), 0..=300),
            window in window_strategy(),
        ) {
            check_against_reference(&results, window);
        }

        #[test]
        fn rolling_statistics_match_the_reference_with_large_values(
            results in prop::collection::vec(result_strategy(SolveTime::MAX.millis()), 0..=300),
            window in window_strategy(),
        ) {
            check_against_reference(&results, window);
        }

        #[test]
        fn rolling_statistics_match_the_reference_with_many_dnfs(
            results in prop::collection::vec(
                prop_oneof![
                    3 => Just(SolveResult::Dnf),
                    2 => (0_u32..=50).prop_map(t),
                ],
                0..=120,
            ),
            window in window_strategy(),
        ) {
            check_against_reference(&results, window);
        }

        #[test]
        fn large_averages_turn_into_a_dnf_exactly_when_the_dnfs_exceed_the_trim(
            (results, window, trim, dnfs) in dnf_boundary_case(),
        ) {
            check_against_reference(&results, window);
            let last = current_average(&results, window);
            if dnfs > trim {
                prop_assert_eq!(last, Some(AverageResult::Dnf));
            } else {
                prop_assert!(last.is_some_and(|average| average != AverageResult::Dnf));
            }
        }
    }
}
