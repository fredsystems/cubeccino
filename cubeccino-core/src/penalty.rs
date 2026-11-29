// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Penalties a judge can apply to a solve.

use serde::{Deserialize, Serialize};

use crate::SolveTime;

/// The penalty applied to a solve.
///
/// A `+2` penalty adds two seconds to the measured time (WCA Regulation 10e3,
/// and for example WCA Regulation A4d1 for a late start after the inspection
/// period). A DNF ("did not finish") turns the solve into a result without a
/// time (WCA Regulation 9f4). The meaning of each penalty comes from the WCA
/// Regulations; this type only records which one applies.
/// [`SolveResult::from_raw`](crate::SolveResult::from_raw) turns a raw time and
/// a penalty into the result that statistics operate on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Penalty {
    /// No penalty: the raw time stands.
    #[default]
    None,
    /// Two seconds are added to the raw time (WCA Regulation 10e3).
    PlusTwo,
    /// Did not finish: the solve has no time (WCA Regulation 9f4).
    Dnf,
}

impl Penalty {
    /// The duration a `+2` penalty adds to a solve: two seconds (WCA
    /// Regulation 10e3).
    pub const PLUS_TWO: SolveTime = SolveTime::TWO_SECONDS;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_penalty_is_none() {
        assert_eq!(Penalty::default(), Penalty::None);
    }

    #[test]
    fn each_penalty_serialises_to_its_snake_case_name() {
        let cases = [
            (Penalty::None, "\"none\""),
            (Penalty::PlusTwo, "\"plus_two\""),
            (Penalty::Dnf, "\"dnf\""),
        ];
        for (penalty, wire) in cases {
            assert_eq!(serde_json::to_string(&penalty).unwrap(), wire);
            assert_eq!(serde_json::from_str::<Penalty>(wire).unwrap(), penalty);
        }
    }

    #[test]
    fn unknown_penalty_name_is_rejected() {
        assert!(serde_json::from_str::<Penalty>("\"plus2\"").is_err());
    }

    /// A `+2` penalty is two seconds (WCA Regulation 10e3).
    #[test]
    fn plus_two_penalty_is_two_seconds() {
        assert_eq!(Penalty::PLUS_TWO.millis(), 2000);
    }
}
