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

use cubeccino_core::Penalty;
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
/// with a tail long enough to cross every inspection boundary (up to 20 s).
fn any_gap_ms() -> impl Strategy<Value = u64> {
    prop_oneof![
        6 => 0_u64..=400,
        3 => 0_u64..=20_000,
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

fn any_start_ms() -> impl Strategy<Value = u64> {
    0_u64..=1_000_000_000
}

/// What one input did: when it arrived and the event it produced.
struct Observation {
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
        now += gap_ms;
        let at = MonotonicMillis::new(now);
        let event = timer.handle(input, at);
        let _ = timer.view(at);
        observations.push(Observation { at: now, event });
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
}
