// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Formatting solve results and averages as text.
//!
//! In [`Precision::Hundredths`] the output follows the WCA Regulations:
//!
//! - WCA Regulation 9f1: timed results under 10 minutes are truncated to
//!   hundredths of a second, and timed averages and means under 10 minutes are
//!   rounded to the nearest hundredth.
//! - WCA Regulation 9f2: timed results of 10 minutes or more are truncated to
//!   seconds, and timed averages and means over 10 minutes are rounded to the
//!   nearest second (X.49 becomes X, X.50 becomes X+1).
//!
//! Halves round up everywhere: 9f1 only says "rounded to the nearest
//! hundredth", so the half-up rule follows the example given in 9f2.
//!
//! WCA Regulation 9f1 says "under 10 minutes" and 9f2 says "over 10 minutes"
//! for averages, which leaves exactly 10 minutes uncovered. This module reads
//! the two as one threshold, "10 minutes or more", for singles and averages
//! alike.
//!
//! The threshold is applied to the exact value, before any truncation or
//! rounding. The layout is then chosen from the truncated or rounded value, so
//! an average of 9:59.995 rounds to `10:00.00` and an average of 59.996 s is
//! shown as `1:00.00`.
//!
//! [`Precision::Thousandths`] is not a WCA rule. It shows every millisecond,
//! with no 10-minute rule.
//!
//! All arithmetic is integer arithmetic widened to `u128`, so no input can
//! overflow and no floating point is involved. Each average is rounded exactly
//! once, from the exact quotient of the sum and the count.

use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use crate::{SolveResult, SolveTime};

/// From this duration up, [`Precision::Hundredths`] drops the fraction
/// (WCA Regulations 9f1 and 9f2). Read as "10 minutes or more" for both
/// singles and averages, so exactly 10 minutes is displayed in whole seconds.
const TEN_MINUTES_MILLIS: u128 = 600_000;

/// How much of the fraction of a second to show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Precision {
    /// Follows the WCA Regulations (9f1 and 9f2): hundredths of a second
    /// below 10 minutes, whole seconds from 10 minutes up.
    #[default]
    Hundredths,
    /// Shows every millisecond at every length. This is not a WCA rule: there
    /// is no 10-minute cut-off, and averages are rounded half up to the nearest
    /// millisecond.
    Thousandths,
}

/// A value ready to render, in the unit it is shown in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    /// Hundredths of a second.
    Centis(u128),
    /// Milliseconds.
    Millis(u128),
    /// Whole seconds.
    Seconds(u128),
}

impl Shown {
    /// The value in milliseconds.
    const fn millis(self) -> u128 {
        match self {
            Self::Centis(centis) => centis * 10,
            Self::Millis(millis) => millis,
            Self::Seconds(seconds) => seconds * 1000,
        }
    }
}

impl SolveResult {
    /// The result as a competition records it: a time truncated to the unit
    /// `precision` shows, and a DNF unchanged.
    ///
    /// In [`Precision::Hundredths`] a time under 10 minutes is truncated to
    /// hundredths (WCA Regulation 9f1) and a time of 10 minutes or more to
    /// whole seconds (WCA Regulation 9f2), by the same rule as
    /// [`format_result`], so `format_result(result.recorded(p), p)` is always
    /// `format_result(result, p)`. In [`Precision::Thousandths`], which is not
    /// a WCA rule, nothing is truncated.
    ///
    /// Averages are computed from recorded singles, so an average built from
    /// these values matches one built from the times as written down. The
    /// statistics crate does not truncate; the caller maps each single through
    /// this first.
    ///
    /// # Examples
    ///
    /// ```
    /// use cubeccino_core::{Precision, SolveResult, SolveTime};
    ///
    /// # fn main() -> Result<(), cubeccino_core::CoreError> {
    /// let time = SolveResult::Time(SolveTime::from_millis(10_009)?);
    /// assert_eq!(
    ///     time.recorded(Precision::Hundredths),
    ///     SolveResult::Time(SolveTime::from_millis(10_000)?)
    /// );
    /// assert_eq!(time.recorded(Precision::Thousandths), time);
    /// assert_eq!(
    ///     SolveResult::Dnf.recorded(Precision::Hundredths),
    ///     SolveResult::Dnf
    /// );
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn recorded(self, precision: Precision) -> Self {
        match self {
            Self::Dnf => Self::Dnf,
            Self::Time(time) => {
                let truncated = truncate_single(u128::from(time.millis()), precision).millis();
                // Truncation never raises a value, so it fits a `SolveTime`
                // again; the fallback is the unchanged time, never reached.
                u32::try_from(truncated)
                    .ok()
                    .and_then(|millis| SolveTime::from_millis(millis).ok())
                    .map_or(self, Self::Time)
            }
        }
    }
}

/// Formats a single result.
///
/// In [`Precision::Hundredths`], times under 10 minutes are truncated to
/// hundredths (WCA Regulation 9f1) and times of 10 minutes or more are
/// truncated to whole seconds (WCA Regulation 9f2). In
/// [`Precision::Thousandths`], which is not a WCA rule, the stored
/// milliseconds are shown exactly. A DNF is `"DNF"`.
///
/// # Examples
///
/// ```
/// use cubeccino_core::{format_result, Precision, SolveResult, SolveTime};
///
/// # fn main() -> Result<(), cubeccino_core::CoreError> {
/// let time = SolveResult::Time(SolveTime::from_millis(12_345)?);
/// assert_eq!(format_result(time, Precision::Hundredths), "12.34");
/// assert_eq!(format_result(time, Precision::Thousandths), "12.345");
///
/// let long = SolveResult::Time(SolveTime::from_millis(600_999)?);
/// assert_eq!(format_result(long, Precision::Hundredths), "10:00");
///
/// assert_eq!(format_result(SolveResult::Dnf, Precision::Hundredths), "DNF");
/// # Ok(())
/// # }
/// ```
#[must_use]
pub fn format_result(result: SolveResult, precision: Precision) -> String {
    match result {
        SolveResult::Time(time) => render(truncate_single(u128::from(time.millis()), precision)),
        SolveResult::Dnf => "DNF".to_owned(),
    }
}

/// Formats an average or mean from the exact sum of its millisecond values and
/// the number of values.
///
/// The exact quotient `sum_millis / count` is rounded once. In
/// [`Precision::Hundredths`], an exact value under 10 minutes is rounded to
/// the nearest hundredth (WCA Regulation 9f1) and one of 10 minutes or more
/// to the nearest second (WCA Regulation 9f2). Halves round up, following the
/// example given in 9f2. In
/// [`Precision::Thousandths`], which is not a WCA rule, it is rounded half up
/// to the nearest millisecond.
///
/// An average that is a DNF has no sum: display it with
/// `format_result(SolveResult::Dnf, precision)`.
///
/// # Examples
///
/// ```
/// use std::num::NonZeroU32;
///
/// use cubeccino_core::{format_average, Precision};
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let three = NonZeroU32::new(3).ok_or("zero count")?;
/// // 12.344, 12.345 and 12.345 average to 12.3446..., which rounds to 12.34.
/// assert_eq!(format_average(37_034, three, Precision::Hundredths), "12.34");
/// assert_eq!(format_average(37_034, three, Precision::Thousandths), "12.345");
/// # Ok(())
/// # }
/// ```
#[must_use]
pub fn format_average(sum_millis: u64, count: NonZeroU32, precision: Precision) -> String {
    render(round_average(
        u128::from(sum_millis),
        u128::from(count.get()),
        precision,
    ))
}

/// Truncates a single result's milliseconds to the unit `precision` shows
/// (WCA Regulations 9f1 and 9f2). The only place singles are truncated.
const fn truncate_single(millis: u128, precision: Precision) -> Shown {
    match precision {
        Precision::Thousandths => Shown::Millis(millis),
        Precision::Hundredths if millis < TEN_MINUTES_MILLIS => Shown::Centis(millis / 10),
        Precision::Hundredths => Shown::Seconds(millis / 1000),
    }
}

/// Rounds the exact quotient `sum / count` to the unit `precision` shows
/// (WCA Regulations 9f1 and 9f2). Halves round up, following the example given
/// in 9f2. The only place averages are rounded. The 10-minute threshold is
/// applied to the exact quotient.
const fn round_average(sum: u128, count: u128, precision: Precision) -> Shown {
    match precision {
        Precision::Thousandths => Shown::Millis((2 * sum + count) / (2 * count)),
        Precision::Hundredths if sum < TEN_MINUTES_MILLIS * count => {
            Shown::Centis((sum + 5 * count) / (10 * count))
        }
        Precision::Hundredths => Shown::Seconds((sum + 500 * count) / (1000 * count)),
    }
}

/// Renders a value, choosing the layout from the value as it will be shown:
/// `S.ss` below a minute, `M:SS.ss` below an hour, `H:MM:SS.ss` from an hour.
/// Hours are unpadded and unbounded; minutes and seconds are zero-padded
/// wherever a larger unit precedes them.
fn render(shown: Shown) -> String {
    let (total_seconds, fraction) = match shown {
        Shown::Centis(centis) => (centis / 100, format!(".{:02}", centis % 100)),
        Shown::Millis(millis) => (millis / 1000, format!(".{:03}", millis % 1000)),
        // Hundredths mode only produces whole seconds from 10 minutes up, but
        // the renderer stays total: a short value renders as bare seconds.
        Shown::Seconds(seconds) => (seconds, String::new()),
    };
    let hours = total_seconds / 3600;
    let minutes = total_seconds % 3600 / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}{fraction}")
    } else if minutes > 0 {
        format!("{minutes}:{seconds:02}{fraction}")
    } else {
        format!("{seconds}{fraction}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SolveTime;

    const H: Precision = Precision::Hundredths;
    const T: Precision = Precision::Thousandths;

    fn single(millis: u32, precision: Precision) -> String {
        format_result(
            SolveResult::Time(SolveTime::from_millis(millis).unwrap()),
            precision,
        )
    }

    fn average(sum: u64, count: u32, precision: Precision) -> String {
        format_average(sum, NonZeroU32::new(count).unwrap(), precision)
    }

    /// Checks one single against its expected text in both precisions.
    fn assert_single(millis: u32, hundredths: &str, thousandths: &str) {
        assert_eq!(single(millis, H), hundredths, "{millis} ms, hundredths");
        assert_eq!(single(millis, T), thousandths, "{millis} ms, thousandths");
    }

    fn recorded_millis(millis: u32, precision: Precision) -> SolveResult {
        SolveResult::Time(SolveTime::from_millis(millis).unwrap()).recorded(precision)
    }

    fn time(millis: u32) -> SolveResult {
        SolveResult::Time(SolveTime::from_millis(millis).unwrap())
    }

    /// Singles under 10 minutes are recorded in hundredths (WCA Regulation
    /// 9f1): the thousandths are dropped, not rounded.
    #[test]
    fn recorded_truncates_a_single_below_ten_minutes_to_hundredths() {
        assert_eq!(recorded_millis(12_349, H), time(12_340));
        assert_eq!(recorded_millis(10_009, H), time(10_000));
        assert_eq!(recorded_millis(9, H), time(0));
        assert_eq!(recorded_millis(599_999, H), time(599_990));
    }

    /// From 10 minutes a single is recorded in whole seconds (WCA Regulation
    /// 9f2), exactly 10 minutes included.
    #[test]
    fn recorded_truncates_a_single_of_ten_minutes_or_more_to_whole_seconds() {
        assert_eq!(recorded_millis(600_000, H), time(600_000));
        assert_eq!(recorded_millis(600_999, H), time(600_000));
        assert_eq!(recorded_millis(601_999, H), time(601_000));
        assert_eq!(
            recorded_millis(SolveTime::MAX.millis(), H),
            time(SolveTime::MAX.millis())
        );
    }

    #[test]
    fn recorded_leaves_a_dnf_unchanged_in_both_precisions() {
        assert_eq!(SolveResult::Dnf.recorded(H), SolveResult::Dnf);
        assert_eq!(SolveResult::Dnf.recorded(T), SolveResult::Dnf);
    }

    #[test]
    fn recorded_in_thousandths_is_the_identity() {
        for millis in [0, 9, 10_009, 599_999, 600_000, 600_999, 3_723_456] {
            assert_eq!(recorded_millis(millis, T), time(millis), "{millis} ms");
        }
    }

    /// Recording and then formatting reads the same as formatting directly, so
    /// the displayed single and the single an average uses cannot drift.
    #[test]
    fn recorded_and_format_result_agree_on_every_boundary() {
        for millis in [
            0, 9, 10, 999, 1_239, 10_009, 59_999, 60_000, 599_990, 599_999, 600_000, 600_999,
            601_000, 3_599_999, 3_600_000, 3_723_456, 86_400_000,
        ] {
            for precision in [H, T] {
                let result = time(millis);
                assert_eq!(
                    format_result(result.recorded(precision), precision),
                    format_result(result, precision),
                    "{millis} ms, {precision:?}"
                );
                assert_eq!(
                    result.recorded(precision).recorded(precision),
                    result.recorded(precision),
                    "recording twice changes nothing: {millis} ms, {precision:?}"
                );
            }
        }
    }

    #[test]
    fn precision_defaults_to_hundredths() {
        assert_eq!(Precision::default(), Precision::Hundredths);
    }

    #[test]
    fn precision_serialises_to_snake_case_names() {
        let cases = [
            (Precision::Hundredths, "\"hundredths\""),
            (Precision::Thousandths, "\"thousandths\""),
        ];
        for (precision, wire) in cases {
            assert_eq!(serde_json::to_string(&precision).unwrap(), wire);
            assert_eq!(serde_json::from_str::<Precision>(wire).unwrap(), precision);
        }
    }

    #[test]
    fn dnf_is_displayed_as_dnf_in_both_precisions() {
        assert_eq!(format_result(SolveResult::Dnf, H), "DNF");
        assert_eq!(format_result(SolveResult::Dnf, T), "DNF");
    }

    #[test]
    fn zero_and_sub_second_times_keep_a_leading_zero() {
        assert_single(0, "0.00", "0.000");
        assert_single(500, "0.50", "0.500");
        assert_single(9, "0.00", "0.009");
    }

    /// Singles under 10 minutes are truncated to hundredths (WCA Regulation
    /// 9f1), never rounded.
    #[test]
    fn single_below_ten_minutes_is_truncated_to_hundredths() {
        assert_single(1_239, "1.23", "1.239");
        assert_single(1_999, "1.99", "1.999");
        assert_single(9_870, "9.87", "9.870");
    }

    #[test]
    fn layout_moves_to_minutes_at_exactly_sixty_seconds() {
        assert_single(59_999, "59.99", "59.999");
        assert_single(60_000, "1:00.00", "1:00.000");
        assert_single(61_050, "1:01.05", "1:01.050");
    }

    #[test]
    fn single_just_below_ten_minutes_keeps_hundredths() {
        assert_single(599_990, "9:59.99", "9:59.990");
        assert_single(599_999, "9:59.99", "9:59.999");
    }

    /// Singles of 10 minutes or more are truncated to whole seconds (WCA
    /// Regulation 9f2); exactly 10 minutes is read as covered by it.
    #[test]
    fn single_of_ten_minutes_or_more_is_truncated_to_whole_seconds() {
        assert_single(600_000, "10:00", "10:00.000");
        assert_single(600_999, "10:00", "10:00.999");
        assert_single(601_000, "10:01", "10:01.000");
    }

    #[test]
    fn single_just_below_an_hour_and_at_an_hour() {
        assert_single(3_599_990, "59:59", "59:59.990");
        assert_single(3_600_000, "1:00:00", "1:00:00.000");
    }

    #[test]
    fn hours_are_unpadded_and_minutes_and_seconds_padded() {
        assert_single(3_723_456, "1:02:03", "1:02:03.456");
    }

    #[test]
    fn largest_solve_time_renders_as_twenty_four_hours() {
        assert_eq!(
            format_result(SolveResult::Time(SolveTime::MAX), H),
            "24:00:00"
        );
        assert_eq!(
            format_result(SolveResult::Time(SolveTime::MAX), T),
            "24:00:00.000"
        );
    }

    /// Averages under 10 minutes are rounded to the nearest hundredth (WCA
    /// Regulation 9f1), halves up, following the example given in 9f2.
    #[test]
    fn average_below_ten_minutes_rounds_half_up_to_hundredths() {
        assert_eq!(average(12_344, 1, H), "12.34");
        assert_eq!(average(12_345, 1, H), "12.35");
        assert_eq!(average(1_004, 1, H), "1.00");
        assert_eq!(average(1_005, 1, H), "1.01");
        // 12344.5 ms and 12345.0 ms with a count of two.
        assert_eq!(average(24_689, 2, H), "12.34");
        assert_eq!(average(24_690, 2, H), "12.35");
    }

    /// A single truncates where an average of the same value rounds.
    #[test]
    fn single_truncates_where_an_average_of_one_rounds() {
        assert_eq!(single(12_345, H), "12.34");
        assert_eq!(average(12_345, 1, H), "12.35");
    }

    #[test]
    fn average_and_single_coincide_when_no_rounding_happens() {
        for millis in [0_u32, 500, 9_870, 12_340, 59_990, 60_000, 599_990] {
            assert_eq!(average(u64::from(millis), 1, H), single(millis, H));
        }
    }

    /// Regression: 12.344, 12.345 and 12.345 average to 12.3446..., which is
    /// 12.34 when rounded once, not 12.35 as rounding the parts would give.
    #[test]
    fn mean_of_12_344_12_345_12_345_is_12_34() {
        assert_eq!(average(37_034, 3, H), "12.34");
    }

    #[test]
    fn average_just_below_a_minute_that_rounds_up_shows_a_minute() {
        assert_eq!(average(59_996, 1, H), "1:00.00");
    }

    /// An average that rounds up to exactly 10 minutes keeps hundredths,
    /// because the threshold is applied to the exact value (WCA Regulation
    /// 9f1: it is under 10 minutes before rounding).
    #[test]
    fn average_of_9_59_995_rounds_up_to_ten_minutes_with_hundredths() {
        assert_eq!(average(599_995, 1, H), "10:00.00");
        // Exactly 599_999.67 ms: still under the threshold.
        assert_eq!(average(1_799_999, 3, H), "10:00.00");
    }

    /// Averages of 10 minutes or more are rounded to the nearest second, half
    /// up: X.49 becomes X, X.50 becomes X+1 (WCA Regulation 9f2).
    #[test]
    fn average_of_ten_minutes_or_more_rounds_half_up_to_whole_seconds() {
        assert_eq!(average(600_000, 1, H), "10:00");
        assert_eq!(average(600_499, 1, H), "10:00");
        assert_eq!(average(600_500, 1, H), "10:01");
        assert_eq!(average(1_800_000, 3, H), "10:00");
        assert_eq!(average(1_801_499, 3, H), "10:00");
        assert_eq!(average(1_801_500, 3, H), "10:01");
    }

    #[test]
    fn average_of_an_hour_or_more_uses_hours_layout() {
        assert_eq!(average(3_723_456, 1, H), "1:02:03");
        assert_eq!(average(3_723_500, 1, H), "1:02:04");
    }

    #[test]
    fn thousandths_average_rounds_half_up_to_the_millisecond() {
        assert_eq!(average(3, 2, T), "0.002");
        assert_eq!(average(1, 2, T), "0.001");
        assert_eq!(average(4, 3, T), "0.001");
        assert_eq!(average(5, 3, T), "0.002");
        assert_eq!(average(37_034, 3, T), "12.345");
    }

    #[test]
    fn thousandths_average_has_no_ten_minute_rule() {
        assert_eq!(average(600_000, 1, T), "10:00.000");
        assert_eq!(average(3_723_456, 1, T), "1:02:03.456");
    }

    #[test]
    fn u64_max_sum_with_a_count_of_one_does_not_overflow() {
        // 18_446_744_073_709_551_615 ms is 5_124_095_576_030 h 25 min 51.615 s.
        assert_eq!(average(u64::MAX, 1, T), "5124095576030:25:51.615");
        // Rounded to whole seconds: 18_446_744_073_709_552 s.
        assert_eq!(average(u64::MAX, 1, H), "5124095576030:25:52");
    }

    #[test]
    fn u64_max_sum_with_the_largest_count_does_not_overflow() {
        // u64::MAX is exactly u32::MAX * 4_294_967_297, so the quotient is
        // 4_294_967_297 ms.
        assert_eq!(average(u64::MAX, u32::MAX, T), "1193:02:47.297");
        assert_eq!(average(u64::MAX, u32::MAX, H), "1193:02:47");
    }

    #[test]
    fn the_renderer_stays_total_for_a_short_seconds_value() {
        assert_eq!(render(Shown::Seconds(5)), "5");
        assert_eq!(render(Shown::Seconds(65)), "1:05");
    }
}
