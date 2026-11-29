// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The WCA inspection rules: the countdown, its warnings and the penalty for
//! starting late.
//!
//! The rules come from the WCA Regulations (version April 1, 2026), article
//! A3 and Regulation A4d. Every function takes the milliseconds elapsed since
//! inspection started.

use conv2::ValueInto;
use cubeccino_core::Penalty;

use crate::view::{InspectionView, InspectionWarning};

/// Elapsed time at which the "8 SECONDS" warning is called.
///
/// WCA Regulation A3b3: "When 8 seconds of inspection have elapsed, the judge
/// calls "8 SECONDS"."
const EIGHT_SECONDS_MS: u32 = 8_000;

/// Elapsed time at which the "12 SECONDS" warning is called.
///
/// WCA Regulation A3b4: "When 12 seconds of inspection have elapsed, the judge
/// calls "12 SECONDS"."
const TWELVE_SECONDS_MS: u32 = 12_000;

/// Elapsed time at which the `+2` penalty begins, and the end of the
/// inspection allowance.
///
/// WCA Regulation A3a1: "The competitor is allotted strictly less than 15
/// seconds to inspect the puzzle and start the solve." WCA Regulation A4d1:
/// "The competitor must start the solve within 15 seconds of the start of the
/// inspection. Penalty: time penalty (+2 seconds)." Its clarification A4d1+
/// requires the time penalty when the inspection took exactly 15 seconds, so
/// the penalty applies from 15 000 ms inclusive.
const PLUS_TWO_FROM_MS: u32 = 15_000;

/// Elapsed time at which the attempt is disqualified.
///
/// WCA Regulation A4d2: "The competitor must start the solve within 17
/// seconds of the start of the inspection. Penalty: disqualification of the
/// attempt (DNF)." Its clarification A4d2+ requires the disqualification when
/// the inspection took exactly 17 seconds, so the DNF applies from 17 000 ms
/// inclusive.
const DNF_FROM_MS: u32 = 17_000;

/// The penalty for starting the solve `elapsed_ms` after inspection started.
///
/// Nothing below 15 s, `+2` from 15 s up to but excluding 17 s, and a DNF from
/// 17 s (WCA Regulations A4d1, A4d1+, A4d2 and A4d2+).
pub fn penalty_after(elapsed_ms: u64) -> Penalty {
    if elapsed_ms >= u64::from(DNF_FROM_MS) {
        Penalty::Dnf
    } else if elapsed_ms >= u64::from(PLUS_TWO_FROM_MS) {
        Penalty::PlusTwo
    } else {
        Penalty::None
    }
}

/// The warning reached `elapsed_ms` after inspection started (WCA
/// Regulations A3b3 and A3b4).
pub fn warning_after(elapsed_ms: u64) -> InspectionWarning {
    if elapsed_ms >= u64::from(TWELVE_SECONDS_MS) {
        InspectionWarning::TwelveSeconds
    } else if elapsed_ms >= u64::from(EIGHT_SECONDS_MS) {
        InspectionWarning::EightSeconds
    } else {
        InspectionWarning::None
    }
}

/// The countdown `elapsed_ms` after inspection started.
///
/// `remaining_ms` is measured against the 15 s allowance and goes negative
/// once it is used up. Inspection does not end by itself: the countdown keeps
/// going and the pending penalty reaches a DNF.
pub fn view_after(elapsed_ms: u64) -> InspectionView {
    let allowance = i64::from(PLUS_TWO_FROM_MS);
    let elapsed: i64 = elapsed_ms.value_into().unwrap_or(i64::MAX);
    InspectionView {
        remaining_ms: allowance.saturating_sub(elapsed),
        warning: warning_after(elapsed_ms),
        pending_penalty: penalty_after(elapsed_ms),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_penalty_up_to_one_millisecond_before_fifteen_seconds() {
        assert_eq!(penalty_after(0), Penalty::None);
        assert_eq!(penalty_after(14_999), Penalty::None);
    }

    /// WCA Regulation A4d1+: exactly 15 seconds takes the `+2`.
    #[test]
    fn plus_two_from_exactly_fifteen_seconds() {
        assert_eq!(penalty_after(15_000), Penalty::PlusTwo);
        assert_eq!(penalty_after(15_001), Penalty::PlusTwo);
    }

    #[test]
    fn plus_two_holds_until_one_millisecond_before_seventeen_seconds() {
        assert_eq!(penalty_after(16_999), Penalty::PlusTwo);
    }

    /// WCA Regulation A4d2+: exactly 17 seconds is a DNF.
    #[test]
    fn dnf_from_exactly_seventeen_seconds() {
        assert_eq!(penalty_after(17_000), Penalty::Dnf);
        assert_eq!(penalty_after(17_001), Penalty::Dnf);
        assert_eq!(penalty_after(u64::MAX), Penalty::Dnf);
    }

    #[test]
    fn no_warning_before_eight_seconds() {
        assert_eq!(warning_after(0), InspectionWarning::None);
        assert_eq!(warning_after(7_999), InspectionWarning::None);
    }

    #[test]
    fn eight_second_warning_from_exactly_eight_seconds() {
        assert_eq!(warning_after(8_000), InspectionWarning::EightSeconds);
        assert_eq!(warning_after(11_999), InspectionWarning::EightSeconds);
    }

    #[test]
    fn twelve_second_warning_from_exactly_twelve_seconds() {
        assert_eq!(warning_after(12_000), InspectionWarning::TwelveSeconds);
        assert_eq!(warning_after(17_001), InspectionWarning::TwelveSeconds);
    }

    #[test]
    fn remaining_counts_down_from_the_fifteen_second_allowance() {
        assert_eq!(view_after(0).remaining_ms, 15_000);
        assert_eq!(view_after(5_000).remaining_ms, 10_000);
    }

    #[test]
    fn remaining_is_zero_at_fifteen_seconds_and_negative_after() {
        assert_eq!(view_after(14_999).remaining_ms, 1);
        assert_eq!(view_after(15_000).remaining_ms, 0);
        assert_eq!(view_after(15_001).remaining_ms, -1);
        assert_eq!(view_after(17_001).remaining_ms, -2_001);
    }

    #[test]
    fn remaining_saturates_instead_of_overflowing_for_an_absurd_elapsed_time() {
        assert_eq!(view_after(u64::MAX).remaining_ms, 15_000 - i64::MAX);
    }

    #[test]
    fn view_combines_the_warning_and_the_pending_penalty() {
        assert_eq!(
            view_after(7_999),
            InspectionView {
                remaining_ms: 7_001,
                warning: InspectionWarning::None,
                pending_penalty: Penalty::None,
            }
        );
        assert_eq!(
            view_after(12_000),
            InspectionView {
                remaining_ms: 3_000,
                warning: InspectionWarning::TwelveSeconds,
                pending_penalty: Penalty::None,
            }
        );
        assert_eq!(
            view_after(16_999),
            InspectionView {
                remaining_ms: -1_999,
                warning: InspectionWarning::TwelveSeconds,
                pending_penalty: Penalty::PlusTwo,
            }
        );
        assert_eq!(
            view_after(17_000),
            InspectionView {
                remaining_ms: -2_000,
                warning: InspectionWarning::TwelveSeconds,
                pending_penalty: Penalty::Dnf,
            }
        );
    }
}
