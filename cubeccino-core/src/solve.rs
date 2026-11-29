// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! A recorded solve.

use serde::{Deserialize, Serialize};

use crate::{
    Comment, CubeId, Penalty, Puzzle, RawTime, ScrambleText, SessionId, SolveId, SolveResult,
    UtcMillis,
};

/// How a solve's time was captured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimingSource {
    /// Started and stopped with the keyboard.
    Keyboard,
    /// Started and stopped by touch.
    Touch,
    /// Read from a StackMat timer.
    Stackmat,
}

/// One recorded solve.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Solve {
    /// Unique identifier.
    pub id: SolveId,
    /// The session this solve belongs to.
    pub session_id: SessionId,
    /// The puzzle that was solved.
    pub puzzle: Puzzle,
    /// The cube used, `None` when the solver did not pick one.
    pub cube_id: Option<CubeId>,
    /// The scramble the solve started from.
    pub scramble: ScrambleText,
    /// The measured time before the penalty. Penalties are stored separately
    /// so they can be changed later without losing the measurement.
    pub raw_time: RawTime,
    /// The penalty applied to the raw time.
    pub penalty: Penalty,
    /// How the time was captured.
    pub timing_source: TimingSource,
    /// When the solve was recorded.
    pub recorded_at: UtcMillis,
    /// A comment on the solve, absent rather than empty when there is none.
    pub comment: Option<Comment>,
}

impl Solve {
    /// The outcome of this solve once its penalty is applied.
    ///
    /// This cannot fail: a [`RawTime`] is capped so that adding a `+2`
    /// penalty always yields a valid [`SolveTime`](crate::SolveTime).
    #[must_use]
    pub const fn result(&self) -> SolveResult {
        SolveResult::from_raw(self.raw_time, self.penalty)
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::SolveTime;

    const SOLVE_ID: &str = "018f3b3e-7c1a-7d2b-9a4e-5b6c7d8e9f03";
    const SESSION_ID: &str = "018f3b3e-7c1a-7d2b-9a4e-5b6c7d8e9f02";
    const CUBE_ID: &str = "018f3b3e-7c1a-7d2b-9a4e-5b6c7d8e9f01";

    fn uuid(text: &str) -> Uuid {
        Uuid::parse_str(text).unwrap()
    }

    fn sample() -> Solve {
        Solve {
            id: SolveId::from_uuid(uuid(SOLVE_ID)),
            session_id: SessionId::from_uuid(uuid(SESSION_ID)),
            puzzle: Puzzle::Cube3x3,
            cube_id: Some(CubeId::from_uuid(uuid(CUBE_ID))),
            scramble: ScrambleText::new("R U R' U'").unwrap(),
            raw_time: RawTime::from_millis(9_870).unwrap(),
            penalty: Penalty::None,
            timing_source: TimingSource::Keyboard,
            recorded_at: UtcMillis::from_millis(1_764_374_400_000),
            comment: Some(Comment::new("PB attempt").unwrap()),
        }
    }

    #[test]
    fn timing_source_serialises_to_snake_case_names() {
        let cases = [
            (TimingSource::Keyboard, "\"keyboard\""),
            (TimingSource::Touch, "\"touch\""),
            (TimingSource::Stackmat, "\"stackmat\""),
        ];
        for (source, wire) in cases {
            assert_eq!(serde_json::to_string(&source).unwrap(), wire);
            assert_eq!(serde_json::from_str::<TimingSource>(wire).unwrap(), source);
        }
    }

    #[test]
    fn solve_serialises_to_the_expected_json_and_round_trips() {
        let solve = sample();
        let json = serde_json::to_string(&solve).unwrap();
        assert_eq!(
            json,
            format!(
                r#"{{"id":"{SOLVE_ID}","session_id":"{SESSION_ID}","puzzle":"333","cube_id":"{CUBE_ID}","scramble":"R U R' U'","raw_time":9870,"penalty":"none","timing_source":"keyboard","recorded_at":1764374400000,"comment":"PB attempt"}}"#
            )
        );
        assert_eq!(serde_json::from_str::<Solve>(&json).unwrap(), solve);
    }

    #[test]
    fn solve_without_cube_or_comment_round_trips() {
        let solve = Solve {
            cube_id: None,
            comment: None,
            penalty: Penalty::PlusTwo,
            timing_source: TimingSource::Stackmat,
            ..sample()
        };
        let json = serde_json::to_string(&solve).unwrap();
        assert!(json.contains(r#""cube_id":null"#));
        assert!(json.contains(r#""comment":null"#));
        assert!(json.contains(r#""penalty":"plus_two""#));
        assert_eq!(serde_json::from_str::<Solve>(&json).unwrap(), solve);
    }

    #[test]
    fn result_with_no_penalty_is_the_raw_time() {
        assert_eq!(
            sample().result(),
            SolveResult::Time(SolveTime::from_millis(9_870).unwrap())
        );
    }

    /// A `+2` penalty adds two seconds (WCA Regulation 10e3).
    #[test]
    fn result_with_plus_two_adds_two_thousand_milliseconds() {
        let solve = Solve {
            penalty: Penalty::PlusTwo,
            ..sample()
        };
        assert_eq!(
            solve.result(),
            SolveResult::Time(SolveTime::from_millis(11_870).unwrap())
        );
    }

    #[test]
    fn result_with_dnf_is_dnf() {
        let solve = Solve {
            penalty: Penalty::Dnf,
            ..sample()
        };
        assert_eq!(solve.result(), SolveResult::Dnf);
    }

    /// A `+2` penalty on the largest raw time reaches exactly the largest
    /// solve time (WCA Regulation 10e3).
    #[test]
    fn result_with_plus_two_at_the_raw_time_cap_reaches_the_solve_time_max() {
        let solve = Solve {
            raw_time: RawTime::MAX,
            penalty: Penalty::PlusTwo,
            ..sample()
        };
        assert_eq!(solve.result(), SolveResult::Time(SolveTime::MAX));
    }

    #[test]
    fn deserialising_a_solve_with_an_empty_scramble_fails() {
        let json = serde_json::to_string(&sample())
            .unwrap()
            .replace(r#""scramble":"R U R' U'""#, r#""scramble":"""#);
        assert!(serde_json::from_str::<Solve>(&json).is_err());
    }

    #[test]
    fn deserialising_a_solve_with_an_unknown_field_ignores_it() {
        let json =
            serde_json::to_string(&sample())
                .unwrap()
                .replacen('{', r#"{"added_later":42,"#, 1);
        assert_eq!(serde_json::from_str::<Solve>(&json).unwrap(), sample());
    }

    #[test]
    fn deserialising_a_solve_with_an_unknown_puzzle_timing_source_or_penalty_fails() {
        let base = serde_json::to_string(&sample()).unwrap();
        let broken = [
            base.replace(r#""puzzle":"333""#, r#""puzzle":"333oh""#),
            base.replace(
                r#""timing_source":"keyboard""#,
                r#""timing_source":"voice""#,
            ),
            base.replace(r#""penalty":"none""#, r#""penalty":"plus_four""#),
        ];
        for json in broken {
            assert!(serde_json::from_str::<Solve>(&json).is_err(), "{json}");
        }
    }

    #[test]
    fn deserialising_a_solve_with_a_raw_time_at_the_cap_succeeds() {
        let json = serde_json::to_string(&sample())
            .unwrap()
            .replace(r#""raw_time":9870"#, r#""raw_time":86398000"#);
        let solve = serde_json::from_str::<Solve>(&json).unwrap();
        assert_eq!(solve.raw_time, RawTime::MAX);
    }

    #[test]
    fn deserialising_a_solve_with_a_raw_time_one_millisecond_over_the_cap_fails() {
        let json = serde_json::to_string(&sample())
            .unwrap()
            .replace(r#""raw_time":9870"#, r#""raw_time":86398001"#);
        assert!(serde_json::from_str::<Solve>(&json).is_err());
    }
}
