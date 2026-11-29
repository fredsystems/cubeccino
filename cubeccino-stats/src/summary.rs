// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The statistics a session shows at a glance.
//!
//! [`summarize`] computes a [`SessionSummary`]: the counts, the best single,
//! the session mean, and the current and best average for each of the window
//! sizes in [`SUMMARY_WINDOWS`].

use cubeccino_core::SolveResult;

use crate::average::{AverageResult, mean_of};
use crate::basic::best_single;
use crate::rolling::{Window, best_average, current_average};

/// The windows a summary reports, in the order of
/// [`SessionSummary::current`] and [`SessionSummary::best`]: a mean of 3 and
/// the averages of 5, 12, 50 and 100.
///
/// For the mean of 3 the WCA rule (Regulations 9f10 and 9f11: any DNF makes it
/// a DNF) is applied to the results as given. For the average of 5 the WCA
/// trimming and DNF rules (Regulations 9f8 and 9f9) are applied the same way;
/// the larger averages follow the trimming convention of
/// [`crate::trim_count`].
///
/// The results are averaged as given and are not truncated to the hundredths
/// that Regulation 9f1 records (nor to whole seconds from 10 minutes, 9f2). A
/// caller that wants summaries to match WCA-recorded singles maps each single
/// to its recorded value first.
pub const SUMMARY_WINDOWS: [Window; 5] = [
    Window::MeanOf(3),
    Window::AverageOf(5),
    Window::AverageOf(12),
    Window::AverageOf(50),
    Window::AverageOf(100),
];

/// The statistics of one session, computed by [`summarize`].
///
/// # Examples
///
/// ```
/// use cubeccino_core::{Precision, SolveResult, SolveTime};
/// use cubeccino_stats::summarize;
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let mut results = Vec::new();
/// for millis in [10_000, 11_000, 12_000, 13_000, 14_000] {
///     results.push(SolveResult::Time(SolveTime::from_millis(millis)?));
/// }
/// let summary = summarize(&results);
/// assert_eq!(summary.count, 5);
/// // The best and worst are trimmed: (11 + 12 + 13) / 3.
/// let ao5 = summary.current[1].ok_or("no ao5")?;
/// assert_eq!(ao5.format(Precision::Hundredths), "12.00");
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionSummary {
    /// How many results there are, DNFs included.
    pub count: usize,
    /// How many of the results are DNFs.
    pub dnf_count: usize,
    /// The best single result: a DNF only when every result is a DNF, and
    /// `None` when there are no results.
    pub best_single: Option<SolveResult>,
    /// The session mean: the mean of the finished solves, DNFs excluded.
    ///
    /// This is the mean that csTimer shows as "mean (n/m)". It is a community
    /// convention, not a WCA rule, and differs from the mean of 3 in
    /// `SUMMARY_WINDOWS[0]` (WCA Regulations 9f10 and 9f11), where any DNF
    /// makes the mean a DNF. It is therefore never [`AverageResult::Dnf`], and
    /// `None` when no solve finished.
    ///
    /// A UI labels it with the counted solves, for example "mean (118/120)",
    /// from `count - dnf_count` and `count`.
    pub mean: Option<AverageResult>,
    /// The current average for each window in [`SUMMARY_WINDOWS`], in the same
    /// order: the window ending at the last result, or `None` if there are
    /// too few results.
    pub current: [Option<AverageResult>; 5],
    /// The best average for each window in [`SUMMARY_WINDOWS`], in the same
    /// order, with the inclusive index of the last result of that window (the
    /// earliest window among equals), or `None` if there are too few results.
    pub best: [Option<(AverageResult, usize)>; 5],
}

/// Summarizes a session. Results are oldest first.
///
/// See [`SessionSummary`] for what each field means, and [`SUMMARY_WINDOWS`]
/// for the windows behind `current` and `best`.
///
/// # Examples
///
/// ```
/// use cubeccino_core::{Precision, SolveResult, SolveTime};
/// use cubeccino_stats::summarize;
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let results = [
///     SolveResult::Time(SolveTime::from_millis(10_000)?),
///     SolveResult::Dnf,
///     SolveResult::Time(SolveTime::from_millis(20_000)?),
/// ];
/// let summary = summarize(&results);
/// assert_eq!((summary.count, summary.dnf_count), (3, 1));
/// // The session mean leaves the DNF out; the mean of 3 does not.
/// let mean = summary.mean.ok_or("no mean")?;
/// assert_eq!(mean.format(Precision::Hundredths), "15.00");
/// let mo3 = summary.current[0].ok_or("no mo3")?;
/// assert_eq!(mo3.format(Precision::Hundredths), "DNF");
/// # Ok(())
/// # }
/// ```
#[must_use]
pub fn summarize(results: &[SolveResult]) -> SessionSummary {
    let dnf_count = results
        .iter()
        .filter(|result| matches!(result, SolveResult::Dnf))
        .count();
    let finished: Vec<SolveResult> = results
        .iter()
        .copied()
        .filter(|result| matches!(result, SolveResult::Time(_)))
        .collect();
    SessionSummary {
        count: results.len(),
        dnf_count,
        best_single: best_single(results),
        mean: mean_of(&finished),
        current: SUMMARY_WINDOWS.map(|window| current_average(results, window)),
        best: SUMMARY_WINDOWS.map(|window| best_average(results, window)),
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use super::*;
    use cubeccino_core::SolveTime;

    const DNF: SolveResult = SolveResult::Dnf;

    fn t(millis: u32) -> SolveResult {
        SolveResult::Time(SolveTime::from_millis(millis).unwrap())
    }

    fn mean(sum_millis: u64, count: u32) -> AverageResult {
        AverageResult::Mean {
            sum_millis,
            count: NonZeroU32::new(count).unwrap(),
        }
    }

    /// The exact fields of an average, so equality is structural and not only
    /// by value (`Mean { 30, 3 }` equals `Mean { 20, 2 }` as an
    /// `AverageResult`).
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

    /// Every average of a summary in its exact structure.
    #[derive(Debug, PartialEq, Eq)]
    struct SummaryParts {
        mean: Option<Parts>,
        current: Vec<Option<Parts>>,
        best: Vec<Option<(Parts, usize)>>,
    }

    fn summary_parts(summary: &SessionSummary) -> SummaryParts {
        SummaryParts {
            mean: summary.mean.map(parts),
            current: summary.current.iter().map(|a| a.map(parts)).collect(),
            best: summary
                .best
                .iter()
                .map(|b| b.map(|(average, end)| (parts(average), end)))
                .collect(),
        }
    }

    /// Asserts a summary equals `expected` by value and by exact structure.
    fn assert_summary(summary: &SessionSummary, expected: &SessionSummary) {
        assert_eq!(summary, expected);
        assert_eq!(summary_parts(summary), summary_parts(expected));
    }

    /// The fixed 120-result session:
    ///
    /// - result `i` is `12_000 + 10 * (i % 10)` ms, so every run of ten
    ///   consecutive results holds each last digit once;
    /// - results 20, 22, 40, 85 and 117 are DNFs;
    /// - results 60 to 71 (twelve in a row) are 9 000 ms, the best stretch.
    fn fixture() -> Vec<SolveResult> {
        (0..120)
            .map(|i| match i {
                20 | 22 | 40 | 85 | 117 => DNF,
                60..=71 => t(9_000),
                _ => t(12_000 + 10 * (i % 10)),
            })
            .collect()
    }

    #[test]
    fn summary_of_a_fixed_120_result_session_matches_hand_computed_values() {
        let summary = summarize(&fixture());

        // Session mean. Twelve blocks of ten hold 12 * (10 * 12 000 + 450) =
        // 1 445 400 ms. Replacing the five DNFs (bases 12 000, 12 020,
        // 12 000, 12 050, 12 070 = 60 140) and results 60 to 71 (bases
        // 12 * 12 000 + 10 * (0 + ... + 9 + 0 + 1) = 144 460, replaced by
        // 12 * 9 000 = 108 000) leaves 1 445 400 - 60 140 - 144 460 +
        // 108 000 = 1 348 800 ms over 120 - 5 = 115 results.
        let session_mean = mean(1_348_800, 115);

        let current = [
            // mo3: results 117 to 119 contain the DNF at 117.
            Some(AverageResult::Dnf),
            // ao5: results 115 to 119 are 12 050, 12 060, DNF, 12 080 and
            // 12 090. The best (12 050) and the DNF are trimmed:
            // 12 060 + 12 080 + 12 090 = 36 230 over 3.
            Some(mean(36_230, 3)),
            // ao12: results 108 to 119 are 12 080, 12 090, 12 000, 12 010,
            // 12 020, 12 030, 12 040, 12 050, 12 060, DNF, 12 080 and
            // 12 090. The best (12 000) and the DNF are trimmed, leaving
            // 12 010 + 12 020 + 12 030 + 12 040 + 12 050 + 12 060 +
            // 12 080 + 12 080 + 12 090 + 12 090 = 120 550 over 10.
            Some(mean(120_550, 10)),
            // ao50: results 70 to 119 hold each last digit five times:
            // 5 * 120 450 = 602 250. Replacing the DNFs at 85 and 117 (bases
            // 12 050 and 12 070) and results 70 and 71 (bases 12 000 and
            // 12 010, now 9 000 each) leaves 602 250 - 12 050 - 12 070 -
            // 12 000 - 12 010 + 18 000 = 572 120 over 48 finite results.
            // Trimmed from the top: both DNFs and one 12 090 (result 79).
            // Trimmed from the bottom: 9 000, 9 000 and one 12 000 (result
            // 80). 572 120 - 12 090 - 30 000 = 530 030 over 50 - 6 = 44.
            Some(mean(530_030, 44)),
            // ao100: results 20 to 119 hold each last digit ten times:
            // 1 204 500. Replacing the five DNFs (bases 12 000, 12 020,
            // 12 000, 12 050, 12 070 = 60 140) and results 60 to 71
            // (144 460 -> 108 000) leaves 1 204 500 - 60 140 - 36 460 =
            // 1 107 900 over 95 finite results. The five DNFs are exactly
            // the trimmed top, and the trimmed bottom is five 9 000s:
            // 1 107 900 - 45 000 = 1 062 900 over 100 - 10 = 90.
            Some(mean(1_062_900, 90)),
        ];

        let best = [
            // mo3: results 60 to 71 are all 9 000, so every window ending at
            // 62 to 71 sums to 27 000; the window ending at 61 includes the
            // 12 090 at 59. The earliest tie ends at 62.
            Some((mean(27_000, 3), 62)),
            // ao5: the window ending at 63 is 12 090 and four 9 000s: the
            // 12 090 and one 9 000 are trimmed, leaving 27 000 over 3. The
            // same holds for every window ending at 63 to 72 (the window
            // ending at 72 is four 9 000s and 12 020); the window ending at
            // 62 has only three 9 000s (30 080). The earliest tie ends at 63.
            Some((mean(27_000, 3), 63)),
            // ao12: the window ending at 71 is twelve 9 000s, leaving ten
            // after trimming: 90 000 over 10. The windows ending at 70 (a
            // 12 090 and eleven 9 000s) and 72 (eleven 9 000s and 12 020)
            // trim the odd one out and tie; the window ending at 69 leaves
            // 12 080 in the count (93 080). The earliest tie ends at 70.
            Some((mean(90_000, 10), 70)),
            // ao50: the window ending at 90 is results 41 to 90. It holds
            // each last digit five times (602 250), the DNF at 85 (-12 050)
            // and the stretch 60 to 71 (-36 460), so 553 740 over 49
            // finite results. Trimmed from the top: the DNF and two of the
            // 12 090s (results 49, 59, 79, 89); from the bottom: three
            // 9 000s. 553 740 - 24 180 - 27 000 = 502 560 over 44. Every
            // window starting at 41 to 60 (ending 90 to 109) counts the same
            // multiset, and one starting at 40 also holds the DNF at 40. The
            // earliest tie ends at 90.
            Some((mean(502_560, 44), 90)),
            // ao100: the window ending at 99 is results 0 to 99 with four
            // DNFs (20, 22, 40, 85): 1 204 500 - 48 070 - 36 460 =
            // 1 119 970 over 96 finite results. Trimmed from the top: the
            // four DNFs and one 12 090; from the bottom: five 9 000s.
            // 1 119 970 - 12 090 - 45 000 = 1 062 880 over 90. The windows
            // ending at 99 to 116 tie; the earliest ends at 99. This beats
            // the current ao100 (1 062 900) by 20 ms.
            Some((mean(1_062_880, 90), 99)),
        ];

        let expected = SessionSummary {
            count: 120,
            dnf_count: 5,
            best_single: Some(t(9_000)),
            mean: Some(session_mean),
            current,
            best,
        };
        assert_summary(&summary, &expected);
    }

    #[test]
    fn summary_of_no_results_has_nothing() {
        let summary = summarize(&[]);
        assert_eq!(summary.count, 0);
        assert_eq!(summary.dnf_count, 0);
        assert_eq!(summary.best_single, None);
        assert_eq!(summary.mean, None);
        assert_eq!(summary.current, [None; 5]);
        assert_eq!(summary.best, [None; 5]);
    }

    #[test]
    fn summary_of_only_dnfs() {
        let summary = summarize(&[DNF; 6]);
        assert_eq!(summary.count, 6);
        assert_eq!(summary.dnf_count, 6);
        assert_eq!(summary.best_single, Some(DNF));
        assert_eq!(summary.mean, None);
        assert_eq!(
            summary.current,
            [
                Some(AverageResult::Dnf),
                Some(AverageResult::Dnf),
                None,
                None,
                None
            ]
        );
        // Every window is a DNF, so the best is the first window.
        assert_eq!(
            summary.best,
            [
                Some((AverageResult::Dnf, 2)),
                Some((AverageResult::Dnf, 4)),
                None,
                None,
                None
            ]
        );
    }

    #[test]
    fn summary_with_fewer_results_than_the_larger_windows() {
        let results = [
            t(12_000),
            t(11_000),
            t(10_000),
            t(13_000),
            t(14_000),
            t(9_000),
            t(15_000),
        ];
        let summary = summarize(&results);
        let expected = SessionSummary {
            count: 7,
            dnf_count: 0,
            best_single: Some(t(9_000)),
            // 12 + 11 + 10 + 13 + 14 + 9 + 15 = 84 s over 7.
            mean: Some(mean(84_000, 7)),
            current: [
                // Last three: 14 + 9 + 15.
                Some(mean(38_000, 3)),
                // Last five are 10, 13, 14, 9 and 15; trim 9 and 15.
                Some(mean(37_000, 3)),
                None,
                None,
                None,
            ],
            best: [
                // Windows of three sum to 33, 34, 37, 36 and 38 s; the first
                // ends at index 2.
                Some((mean(33_000, 3), 2)),
                // Windows of five: 12 + 11 + 13 = 36 s (ends at 4),
                // 11 + 10 + 13 = 34 s (ends at 5, trimming 9 and 14), and
                // 10 + 13 + 14 = 37 s (ends at 6).
                Some((mean(34_000, 3), 5)),
                None,
                None,
                None,
            ],
        };
        assert_summary(&summary, &expected);
    }

    #[test]
    fn session_mean_excludes_dnfs_while_the_mean_of_three_does_not() {
        let summary = summarize(&[t(10_000), DNF, t(20_000)]);
        assert_eq!(summary.count, 3);
        assert_eq!(summary.dnf_count, 1);
        assert_eq!(summary.best_single, Some(t(10_000)));
        assert_eq!(summary.mean.map(parts), Some(parts(mean(30_000, 2))));
        assert_eq!(summary.current[0], Some(AverageResult::Dnf));
        assert_eq!(summary.best[0], Some((AverageResult::Dnf, 2)));
        assert_eq!(&summary.current[1..], &[None; 4]);
        assert_eq!(&summary.best[1..], &[None; 4]);
    }

    #[test]
    fn summary_windows_are_the_mean_of_three_and_the_four_averages() {
        assert_eq!(
            SUMMARY_WINDOWS,
            [
                Window::MeanOf(3),
                Window::AverageOf(5),
                Window::AverageOf(12),
                Window::AverageOf(50),
                Window::AverageOf(100),
            ]
        );
    }
}
