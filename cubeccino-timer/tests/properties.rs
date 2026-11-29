// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Property tests for the timer state machine.
//!
//! Random input sequences with non-decreasing timestamps are replayed through
//! the public API. The properties are the invariants the app relies on
//! whatever the user does: the machine never panics, a solve is only finished
//! after it started, and the reported time is exactly the time between the
//! start release and the stop press.

use cubeccino_core::{Penalty, RawTime};
use cubeccino_timer::{
    InspectionMode, MonotonicMillis, Timer, TimerConfig, TimerEvent, TimerInput,
};
use proptest::prelude::*;

/// An input and the time that passes before it arrives.
type Step = (TimerInput, u64);

fn any_input() -> impl Strategy<Value = TimerInput> {
    prop_oneof![
        4 => Just(TimerInput::Press),
        4 => Just(TimerInput::Release),
        1 => Just(TimerInput::Cancel),
    ]
}

/// Gaps are mostly short, so the hold threshold is crossed about half the time,
/// with a tail long enough to cross every inspection boundary (up to 20 s) and
/// rare gaps of up to about 55 hours and about 58 days, so solves cross the raw
/// time cap and `u32::MAX` milliseconds.
fn any_gap_ms() -> impl Strategy<Value = u64> {
    prop_oneof![
        60 => 0_u64..=400,
        30 => 0_u64..=20_000,
        8 => 0_u64..=200_000_000,
        2 => 0_u64..=5_000_000_000,
    ]
}

fn any_config() -> impl Strategy<Value = TimerConfig> {
    (
        0_u32..=1_000,
        prop_oneof![Just(InspectionMode::Off), Just(InspectionMode::Wca)],
    )
        .prop_map(|(hold_threshold_ms, inspection)| TimerConfig {
            hold_threshold_ms,
            inspection,
        })
}

fn any_steps() -> impl Strategy<Value = Vec<Step>> {
    prop::collection::vec((any_input(), any_gap_ms()), 0..200)
}

/// Mostly a modest start, occasionally a reading far into the `u64` range so
/// large timestamps are exercised. `replay` adds gaps with `saturating_add`, so
/// no start can overflow.
fn any_start_ms() -> impl Strategy<Value = u64> {
    prop_oneof![
        9 => 0_u64..=1_000_000_000,
        1 => (u64::MAX / 2)..=(u64::MAX / 2 + 1_000_000),
    ]
}

/// What one input did: what it was, when it arrived and the event it
/// produced.
struct Observation {
    input: TimerInput,
    at: u64,
    event: Option<TimerEvent>,
}

/// Replays `steps` from `start_ms`, reading the view after every input, and
/// returns the events with the timestamps that produced them.
fn replay(config: TimerConfig, start_ms: u64, steps: &[Step]) -> Vec<Observation> {
    let mut timer = Timer::new(config);
    let mut now = start_ms;
    let mut observations = Vec::with_capacity(steps.len());
    let _ = timer.view(MonotonicMillis::new(now));
    for &(input, gap_ms) in steps {
        // Saturating, so a start near `u64::MAX` cannot overflow; timestamps
        // stay non-decreasing either way.
        now = now.saturating_add(gap_ms);
        let at = MonotonicMillis::new(now);
        let event = timer.handle(input, at);
        let _ = timer.view(at);
        observations.push(Observation {
            input,
            at: now,
            event,
        });
    }
    observations
}

proptest! {
    /// Any sequence of inputs is handled and viewed without panicking; a panic
    /// fails the case.
    #[test]
    fn no_input_sequence_panics(
        config in any_config(),
        start_ms in any_start_ms(),
        steps in any_steps(),
    ) {
        let _ = replay(config, start_ms, &steps);
    }

    /// A solve can only finish after it started, and each start finishes at
    /// most once: between a `SolveStarted` and its `SolveFinished` there is no
    /// other finish or discard.
    #[test]
    fn a_solve_finishes_only_after_it_started(
        config in any_config(),
        start_ms in any_start_ms(),
        steps in any_steps(),
    ) {
        let mut solve_open = false;
        for observation in replay(config, start_ms, &steps) {
            match observation.event {
                Some(TimerEvent::SolveStarted) => {
                    prop_assert!(!solve_open, "a solve started while another was open");
                    solve_open = true;
                }
                Some(TimerEvent::SolveFinished { .. }) => {
                    prop_assert!(solve_open, "a solve finished without having started");
                    solve_open = false;
                }
                Some(TimerEvent::Discarded) => solve_open = false,
                Some(TimerEvent::InspectionStarted) | None => {}
            }
        }
    }

    /// The reported time is the stop press minus the start release, exactly.
    #[test]
    fn a_finished_solve_reports_the_stop_press_minus_the_start_release(
        config in any_config(),
        start_ms in any_start_ms(),
        steps in any_steps(),
    ) {
        let mut started_at: Option<u64> = None;
        for observation in replay(config, start_ms, &steps) {
            match observation.event {
                Some(TimerEvent::SolveStarted) => started_at = Some(observation.at),
                Some(TimerEvent::SolveFinished { raw_time, .. }) => {
                    let started = started_at.take();
                    prop_assert!(started.is_some(), "a solve finished without having started");
                    if let Some(started) = started {
                        prop_assert_eq!(u64::from(raw_time.millis()), observation.at - started);
                    }
                }
                Some(TimerEvent::Discarded) => started_at = None,
                Some(TimerEvent::InspectionStarted) | None => {}
            }
        }
    }

    /// Without inspection there is no inspection event and no penalty.
    #[test]
    fn with_inspection_off_there_is_no_inspection_event_and_no_penalty(
        hold_threshold_ms in 0_u32..=1_000,
        start_ms in any_start_ms(),
        steps in any_steps(),
    ) {
        let config = TimerConfig {
            hold_threshold_ms,
            inspection: InspectionMode::Off,
        };
        for observation in replay(config, start_ms, &steps) {
            match observation.event {
                Some(TimerEvent::InspectionStarted) => {
                    prop_assert!(false, "inspection started with inspection off");
                }
                Some(TimerEvent::SolveFinished { penalty, .. }) => {
                    prop_assert_eq!(penalty, Penalty::None);
                }
                Some(TimerEvent::SolveStarted | TimerEvent::Discarded) | None => {}
            }
        }
    }

    /// A stop press discards the solve only when it ran longer than the raw
    /// time cap, and the cap is the only reason it can: a solve that fits is
    /// always finished, never discarded.
    #[test]
    fn a_stop_press_discards_only_a_solve_longer_than_the_raw_time_cap(
        config in any_config(),
        start_ms in any_start_ms(),
        steps in any_steps(),
    ) {
        let cap = u64::from(RawTime::MAX.millis());
        let mut started_at: Option<u64> = None;
        for observation in replay(config, start_ms, &steps) {
            match observation.event {
                Some(TimerEvent::SolveStarted) => started_at = Some(observation.at),
                Some(TimerEvent::SolveFinished { .. }) => started_at = None,
                Some(TimerEvent::Discarded) => {
                    if let (TimerInput::Press, Some(started)) = (observation.input, started_at) {
                        prop_assert!(
                            observation.at - started > cap,
                            "a solve of {} ms was discarded below the cap of {cap} ms",
                            observation.at - started,
                        );
                    }
                    started_at = None;
                }
                Some(TimerEvent::InspectionStarted) | None => {}
            }
        }
    }

    /// With WCA inspection the penalty follows the time from the start of
    /// inspection to the release that starts the solve: none below 15 s, `+2`
    /// from 15 s up to but excluding 17 s, and a DNF from 17 s (WCA
    /// Regulations A4d1, A4d1+, A4d2 and A4d2+). The finished solve carries
    /// that penalty.
    #[test]
    fn with_wca_inspection_the_penalty_follows_the_time_to_the_start_release(
        hold_threshold_ms in 0_u32..=1_000,
        start_ms in any_start_ms(),
        steps in any_steps(),
    ) {
        let config = TimerConfig {
            hold_threshold_ms,
            inspection: InspectionMode::Wca,
        };
        let mut inspection_started: Option<u64> = None;
        let mut expected: Option<Penalty> = None;
        for observation in replay(config, start_ms, &steps) {
            match observation.event {
                Some(TimerEvent::InspectionStarted) => inspection_started = Some(observation.at),
                Some(TimerEvent::SolveStarted) => {
                    prop_assert!(
                        inspection_started.is_some(),
                        "a solve started without an inspection"
                    );
                    if let Some(inspected) = inspection_started {
                        let elapsed = observation.at - inspected;
                        expected = Some(if elapsed >= 17_000 {
                            Penalty::Dnf
                        } else if elapsed >= 15_000 {
                            Penalty::PlusTwo
                        } else {
                            Penalty::None
                        });
                    }
                }
                Some(TimerEvent::SolveFinished { penalty, .. }) => {
                    prop_assert_eq!(Some(penalty), expected);
                    inspection_started = None;
                    expected = None;
                }
                Some(TimerEvent::Discarded) => {
                    inspection_started = None;
                    expected = None;
                }
                None => {}
            }
        }
    }
}
