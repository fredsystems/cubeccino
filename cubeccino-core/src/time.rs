// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Solve durations and the outcome of a solve: a time or a DNF.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::{CoreError, Penalty};

/// A solve duration in whole milliseconds, at most [`SolveTime::MAX`].
///
/// Durations are integers so that sums, comparisons and averages are exact;
/// floating point only appears when presenting a value.
///
/// The wire format is a bare JSON number, exactly what `#[serde(transparent)]`
/// would produce. `try_from` / `into` are used instead so that deserialising
/// re-validates the bound: transparent would accept any `u32` and let an
/// out-of-range value bypass [`SolveTime::from_millis`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct SolveTime(u32);

impl SolveTime {
    /// Zero milliseconds: the time shown before the first solve.
    pub const ZERO: Self = Self(0);

    /// The longest accepted solve: 24 hours.
    ///
    /// The bound is far above any real solve and exists to reject malformed
    /// input. It also leaves `u32` headroom (24 hours is about 86 million of a
    /// possible 4.29 billion milliseconds), so adding a penalty to any valid
    /// time cannot overflow `u32`.
    pub const MAX: Self = Self(86_400_000);

    /// Two seconds, the duration a `+2` penalty adds. Kept here because the
    /// field is private to this module; [`Penalty::PLUS_TWO`] is the public
    /// name for it.
    pub(crate) const TWO_SECONDS: Self = Self(2000);

    /// Builds a solve time from milliseconds.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::SolveTimeOutOfRange`] if `millis` exceeds
    /// [`SolveTime::MAX`].
    pub const fn from_millis(millis: u32) -> Result<Self, CoreError> {
        if millis > Self::MAX.0 {
            Err(CoreError::SolveTimeOutOfRange {
                millis,
                max: Self::MAX.0,
            })
        } else {
            Ok(Self(millis))
        }
    }

    /// The duration in milliseconds.
    #[must_use]
    pub const fn millis(self) -> u32 {
        self.0
    }

    /// Adds two durations, returning `None` if the sum overflows or exceeds
    /// [`SolveTime::MAX`].
    #[must_use]
    pub const fn checked_add(self, other: Self) -> Option<Self> {
        match self.0.checked_add(other.0) {
            Some(sum) if sum <= Self::MAX.0 => Some(Self(sum)),
            _ => None,
        }
    }
}

impl TryFrom<u32> for SolveTime {
    type Error = CoreError;

    fn try_from(millis: u32) -> Result<Self, Self::Error> {
        Self::from_millis(millis)
    }
}

impl From<SolveTime> for u32 {
    fn from(time: SolveTime) -> Self {
        time.millis()
    }
}

/// A measured solve time before any penalty, at most [`RawTime::MAX`].
///
/// The cap is [`SolveTime::MAX`] minus the two seconds a `+2` penalty adds
/// (WCA Regulation 10e3), so every raw time plus its penalty is a valid
/// [`SolveTime`] and applying a penalty cannot fail.
///
/// The wire format is a bare JSON number; `try_from` / `into` make
/// deserialising re-validate the cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct RawTime(u32);

// Applying a `+2` penalty to the largest raw time must land exactly on the
// largest solve time; `SolveResult::from_raw` relies on it to add without
// overflow checks.
const _: () = assert!(RawTime::MAX.0 + Penalty::PLUS_TWO.0 == SolveTime::MAX.0);

impl RawTime {
    /// The longest accepted raw time: [`SolveTime::MAX`] minus two seconds.
    ///
    /// It leaves room for a `+2` penalty (WCA Regulation 10e3), so a raw time
    /// plus its penalty is always a valid [`SolveTime`].
    pub const MAX: Self = Self(SolveTime::MAX.0 - Penalty::PLUS_TWO.0);

    /// Builds a raw time from milliseconds.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::RawTimeOutOfRange`] if `millis` exceeds
    /// [`RawTime::MAX`].
    pub const fn from_millis(millis: u32) -> Result<Self, CoreError> {
        if millis > Self::MAX.0 {
            Err(CoreError::RawTimeOutOfRange {
                millis,
                max: Self::MAX.0,
            })
        } else {
            Ok(Self(millis))
        }
    }

    /// The duration in milliseconds.
    #[must_use]
    pub const fn millis(self) -> u32 {
        self.0
    }

    /// The same duration as a [`SolveTime`]. A raw time is always a valid
    /// solve time.
    #[must_use]
    pub const fn as_solve_time(self) -> SolveTime {
        SolveTime(self.0)
    }
}

impl TryFrom<u32> for RawTime {
    type Error = CoreError;

    fn try_from(millis: u32) -> Result<Self, Self::Error> {
        Self::from_millis(millis)
    }
}

impl TryFrom<SolveTime> for RawTime {
    type Error = CoreError;

    fn try_from(time: SolveTime) -> Result<Self, Self::Error> {
        Self::from_millis(time.millis())
    }
}

impl From<RawTime> for u32 {
    fn from(time: RawTime) -> Self {
        time.millis()
    }
}

impl From<RawTime> for SolveTime {
    fn from(time: RawTime) -> Self {
        time.as_solve_time()
    }
}

/// The outcome of a solve once its penalty is applied: a time, or a DNF.
///
/// Results are ordered best to worst, so a DNF is greater than every time: a
/// DNF is the worst possible result (WCA Regulation 9f7).
///
/// A result is derived from a solve's raw time and penalty (`Solve::result`)
/// and is not a storage format; persist the raw time and penalty instead.
///
/// # Examples
///
/// ```
/// use cubeccino_core::{Penalty, RawTime, SolveResult, SolveTime};
///
/// # fn main() -> Result<(), cubeccino_core::CoreError> {
/// let raw = RawTime::from_millis(9_870)?;
/// assert_eq!(
///     SolveResult::from_raw(raw, Penalty::PlusTwo),
///     SolveResult::Time(SolveTime::from_millis(11_870)?)
/// );
/// assert_eq!(SolveResult::from_raw(raw, Penalty::Dnf), SolveResult::Dnf);
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SolveResult {
    /// A finished solve with its (penalty-adjusted) time.
    Time(SolveTime),
    /// Did not finish (WCA Regulation 9f4).
    Dnf,
}

impl SolveResult {
    /// Applies a penalty to a raw measured time: `+2` adds two seconds
    /// (WCA Regulation 10e3) and a DNF discards the time (WCA Regulation 9f4).
    ///
    /// This cannot fail: [`RawTime::MAX`] plus two seconds is exactly
    /// [`SolveTime::MAX`], so the sum is always a valid [`SolveTime`].
    #[must_use]
    pub const fn from_raw(raw: RawTime, penalty: Penalty) -> Self {
        match penalty {
            Penalty::None => Self::Time(raw.as_solve_time()),
            // Cannot exceed `SolveTime::MAX`: the compile-time assertion above
            // pins `RawTime::MAX + 2 s == SolveTime::MAX`, and neither operand
            // is near `u32::MAX`.
            Penalty::PlusTwo => Self::Time(SolveTime(raw.0 + Penalty::PLUS_TWO.0)),
            Penalty::Dnf => Self::Dnf,
        }
    }
}

/// Orders results best to worst; a DNF is the worst possible result (WCA
/// Regulation 9f7), so it is greater than every time and equal to another DNF.
impl Ord for SolveResult {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Time(a), Self::Time(b)) => a.cmp(b),
            (Self::Time(_), Self::Dnf) => Ordering::Less,
            (Self::Dnf, Self::Time(_)) => Ordering::Greater,
            (Self::Dnf, Self::Dnf) => Ordering::Equal,
        }
    }
}

impl PartialOrd for SolveResult {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(millis: u32) -> SolveTime {
        SolveTime::from_millis(millis).unwrap()
    }

    #[test]
    fn zero_milliseconds_is_accepted() {
        assert_eq!(time(0).millis(), 0);
    }

    #[test]
    fn the_zero_constant_is_zero_milliseconds_and_the_shortest_time() {
        assert_eq!(SolveTime::ZERO.millis(), 0);
        assert_eq!(SolveTime::ZERO, time(0));
        assert!(SolveTime::ZERO < time(1));
        assert!(SolveTime::ZERO < SolveTime::MAX);
    }

    #[test]
    fn max_is_accepted() {
        assert_eq!(time(86_400_000), SolveTime::MAX);
        assert_eq!(SolveTime::MAX.millis(), 86_400_000);
    }

    #[test]
    fn one_millisecond_over_max_is_rejected_with_the_bound() {
        assert_eq!(
            SolveTime::from_millis(86_400_001),
            Err(CoreError::SolveTimeOutOfRange {
                millis: 86_400_001,
                max: 86_400_000,
            })
        );
    }

    #[test]
    fn checked_add_within_range_sums_the_durations() {
        assert_eq!(time(1_500).checked_add(time(2_500)), Some(time(4_000)));
    }

    #[test]
    fn checked_add_reaching_max_exactly_is_accepted() {
        assert_eq!(time(1).checked_add(time(86_399_999)), Some(SolveTime::MAX));
    }

    #[test]
    fn checked_add_past_max_is_none() {
        assert_eq!(SolveTime::MAX.checked_add(time(1)), None);
    }

    #[test]
    fn checked_add_of_two_maxima_is_none() {
        // Valid times are far below u32::MAX / 2, so the u32 overflow guard is
        // unreachable through the public API; the bound is what rejects this.
        assert_eq!(SolveTime::MAX.checked_add(SolveTime::MAX), None);
    }

    fn raw(millis: u32) -> RawTime {
        RawTime::from_millis(millis).unwrap()
    }

    #[test]
    fn raw_time_cap_is_two_seconds_below_the_solve_time_max() {
        assert_eq!(RawTime::MAX.millis(), 86_398_000);
        assert_eq!(RawTime::MAX.millis() + 2_000, SolveTime::MAX.millis());
    }

    #[test]
    fn raw_time_at_the_cap_is_accepted() {
        assert_eq!(RawTime::from_millis(86_398_000), Ok(RawTime::MAX));
    }

    #[test]
    fn raw_time_one_millisecond_over_the_cap_is_rejected_with_the_bound() {
        assert_eq!(
            RawTime::from_millis(86_398_001),
            Err(CoreError::RawTimeOutOfRange {
                millis: 86_398_001,
                max: 86_398_000,
            })
        );
    }

    #[test]
    fn raw_time_from_a_solve_time_is_accepted_at_the_cap_and_rejected_above() {
        assert_eq!(RawTime::try_from(time(86_398_000)), Ok(RawTime::MAX));
        assert_eq!(
            RawTime::try_from(time(86_398_001)),
            Err(CoreError::RawTimeOutOfRange {
                millis: 86_398_001,
                max: 86_398_000,
            })
        );
    }

    #[test]
    fn raw_time_try_from_u32_validates_the_cap() {
        assert_eq!(RawTime::try_from(0_u32), Ok(raw(0)));
        assert!(RawTime::try_from(86_398_001_u32).is_err());
    }

    #[test]
    fn raw_time_converts_to_the_same_milliseconds_as_a_solve_time_and_u32() {
        let value = raw(9_870);
        assert_eq!(value.as_solve_time(), time(9_870));
        assert_eq!(SolveTime::from(value), time(9_870));
        assert_eq!(u32::from(value), 9_870);
    }

    #[test]
    fn raw_time_serialises_as_a_bare_number_and_round_trips() {
        assert_eq!(serde_json::to_string(&raw(1_234)).unwrap(), "1234");
        assert_eq!(serde_json::from_str::<RawTime>("1234").unwrap(), raw(1_234));
    }

    #[test]
    fn deserialising_a_raw_time_at_the_cap_succeeds() {
        assert_eq!(
            serde_json::from_str::<RawTime>("86398000").unwrap(),
            RawTime::MAX
        );
    }

    #[test]
    fn deserialising_a_raw_time_one_millisecond_over_the_cap_fails() {
        assert!(serde_json::from_str::<RawTime>("86398001").is_err());
    }

    #[test]
    fn from_raw_with_no_penalty_keeps_the_raw_time() {
        assert_eq!(
            SolveResult::from_raw(raw(9_870), Penalty::None),
            SolveResult::Time(time(9_870))
        );
    }

    /// A `+2` penalty adds two seconds (WCA Regulation 10e3).
    #[test]
    fn from_raw_plus_two_adds_exactly_two_thousand_milliseconds() {
        assert_eq!(
            SolveResult::from_raw(raw(9_870), Penalty::PlusTwo),
            SolveResult::Time(time(11_870))
        );
    }

    /// A `+2` penalty on the largest raw time reaches exactly the largest
    /// solve time (WCA Regulation 10e3).
    #[test]
    fn from_raw_plus_two_at_the_raw_time_cap_reaches_the_solve_time_max() {
        assert_eq!(
            SolveResult::from_raw(RawTime::MAX, Penalty::PlusTwo),
            SolveResult::Time(SolveTime::MAX)
        );
    }

    #[test]
    fn from_raw_dnf_discards_the_time() {
        assert_eq!(
            SolveResult::from_raw(raw(9_870), Penalty::Dnf),
            SolveResult::Dnf
        );
    }

    /// A DNF is the worst possible result (WCA Regulation 9f7).
    #[test]
    fn sorting_results_puts_dnf_last() {
        let mut results = vec![
            SolveResult::Dnf,
            SolveResult::Time(time(12_000)),
            SolveResult::Dnf,
            SolveResult::Time(time(9_000)),
            SolveResult::Time(SolveTime::MAX),
        ];
        results.sort();
        assert_eq!(
            results,
            vec![
                SolveResult::Time(time(9_000)),
                SolveResult::Time(time(12_000)),
                SolveResult::Time(SolveTime::MAX),
                SolveResult::Dnf,
                SolveResult::Dnf,
            ]
        );
    }

    #[test]
    fn dnf_is_greater_than_the_largest_time() {
        assert!(SolveResult::Dnf > SolveResult::Time(SolveTime::MAX));
        assert!(SolveResult::Time(SolveTime::MAX) < SolveResult::Dnf);
    }

    #[test]
    fn two_dnfs_are_equal() {
        assert_eq!(SolveResult::Dnf.cmp(&SolveResult::Dnf), Ordering::Equal);
        assert_eq!(SolveResult::Dnf, SolveResult::Dnf);
    }

    #[test]
    fn solve_time_serialises_as_a_bare_number() {
        assert_eq!(serde_json::to_string(&time(1_234)).unwrap(), "1234");
        assert_eq!(
            serde_json::from_str::<SolveTime>("1234").unwrap(),
            time(1_234)
        );
    }

    #[test]
    fn deserialising_a_negative_fractional_or_string_time_is_rejected() {
        assert!(serde_json::from_str::<SolveTime>("-1").is_err());
        assert!(serde_json::from_str::<SolveTime>("1.5").is_err());
        assert!(serde_json::from_str::<SolveTime>("\"1234\"").is_err());
    }

    #[test]
    fn solve_time_at_max_round_trips() {
        let json = serde_json::to_string(&SolveTime::MAX).unwrap();
        assert_eq!(json, "86400000");
        assert_eq!(
            serde_json::from_str::<SolveTime>(&json).unwrap(),
            SolveTime::MAX
        );
    }

    #[test]
    fn deserialising_a_time_over_max_is_rejected() {
        assert!(serde_json::from_str::<SolveTime>("86400001").is_err());
    }

    #[test]
    fn solve_result_variants_round_trip_with_their_wire_format() {
        let cases = [
            (SolveResult::Time(time(1_234)), r#"{"time":1234}"#),
            (SolveResult::Dnf, r#""dnf""#),
        ];
        for (result, wire) in cases {
            assert_eq!(serde_json::to_string(&result).unwrap(), wire);
            assert_eq!(serde_json::from_str::<SolveResult>(wire).unwrap(), result);
        }
    }

    #[test]
    fn deserialising_a_result_with_an_out_of_range_time_is_rejected() {
        assert!(serde_json::from_str::<SolveResult>(r#"{"time":86400001}"#).is_err());
    }
}
