// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The timer state machine: how presses, releases and cancels become solves.

use cubeccino_core::{Penalty, RawTime};

use crate::{MonotonicMillis, TimerConfig, TimerInput, TimerPhase, TimerView};

/// Something the app should react to, returned by [`Timer::handle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerEvent {
    /// Inspection began.
    InspectionStarted,
    /// The solve started running.
    SolveStarted,
    /// The solve stopped and has a recordable time.
    SolveFinished {
        /// The measured time, from the release that started the solve to the
        /// press that stopped it. At most [`RawTime::MAX`].
        raw_time: RawTime,
        /// The penalty to record with the solve.
        penalty: Penalty,
    },
    /// The solve was thrown away and there is nothing to record.
    ///
    /// This happens when the user cancels a running solve, and when a solve
    /// ran longer than [`RawTime::MAX`] (about 24 hours): no valid time can
    /// describe it, and the timer does not invent one.
    Discarded,
}

/// The state, carrying the timestamps its transitions need. The public
/// [`TimerPhase`] is derived from it, so the two cannot disagree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Idle,
    Holding {
        pressed_at: MonotonicMillis,
    },
    Running {
        started_at: MonotonicMillis,
    },
    /// `raw_time` is `None` when the solve was too long to record.
    Stopped {
        raw_time: Option<RawTime>,
    },
}

/// The timer state machine.
///
/// It is deterministic and reads no clock: every input carries a
/// [`MonotonicMillis`] supplied by the caller. A solve is timed from the
/// release that starts it to the press that stops it, so the time of the later
/// release is never part of the result.
///
/// A solve longer than [`RawTime::MAX`] (about 24 hours) cannot be recorded.
/// Stopping it produces [`TimerEvent::Discarded`] and a stopped view with no
/// time, rather than a clamped or invented time. While such a solve is still
/// running, the displayed time stops counting at [`RawTime::MAX`].
#[derive(Clone, Debug)]
pub struct Timer {
    config: TimerConfig,
    state: State,
}

impl Timer {
    /// Creates an idle timer.
    #[must_use]
    pub const fn new(config: TimerConfig) -> Self {
        Self {
            config,
            state: State::Idle,
        }
    }

    /// Feeds one input to the timer. Returns the event it caused, if any.
    ///
    /// An input that means nothing in the current state is ignored: the state
    /// is unchanged and no event is returned.
    pub fn handle(&mut self, input: TimerInput, at: MonotonicMillis) -> Option<TimerEvent> {
        match (self.state, input) {
            (State::Idle, TimerInput::Press) => {
                self.state = State::Holding { pressed_at: at };
                None
            }
            (State::Holding { pressed_at }, TimerInput::Release) => {
                if self.is_held_long_enough(pressed_at, at) {
                    self.state = State::Running { started_at: at };
                    Some(TimerEvent::SolveStarted)
                } else {
                    self.state = State::Idle;
                    None
                }
            }
            (State::Running { started_at }, TimerInput::Press) => {
                if let Some(raw_time) = measure(started_at, at) {
                    self.state = State::Stopped {
                        raw_time: Some(raw_time),
                    };
                    Some(TimerEvent::SolveFinished {
                        raw_time,
                        penalty: Penalty::None,
                    })
                } else {
                    self.state = State::Stopped { raw_time: None };
                    Some(TimerEvent::Discarded)
                }
            }
            (State::Running { .. }, TimerInput::Cancel) => {
                self.state = State::Idle;
                Some(TimerEvent::Discarded)
            }
            // Nothing had started, or the finished solve was already reported.
            (State::Holding { .. } | State::Stopped { .. }, TimerInput::Cancel)
            | (State::Stopped { .. }, TimerInput::Release) => {
                self.state = State::Idle;
                None
            }
            // A duplicate press while holding must not restart the hold, and
            // the remaining combinations have no meaning.
            _ => None,
        }
    }

    /// A snapshot of the timer at `now`, for display.
    #[must_use]
    pub fn view(&self, now: MonotonicMillis) -> TimerView {
        let (phase, elapsed) = match self.state {
            State::Idle => (TimerPhase::Idle, None),
            State::Holding { pressed_at } => {
                let phase = if self.is_held_long_enough(pressed_at, now) {
                    TimerPhase::Ready
                } else {
                    TimerPhase::Holding
                };
                (phase, None)
            }
            State::Running { started_at } => {
                // The display stops counting at the cap instead of failing.
                let shown = measure(started_at, now).unwrap_or(RawTime::MAX);
                (TimerPhase::Running, Some(shown.as_solve_time()))
            }
            State::Stopped { raw_time } => {
                (TimerPhase::Stopped, raw_time.map(RawTime::as_solve_time))
            }
        };
        TimerView {
            phase,
            elapsed,
            inspection: None,
        }
    }

    /// Whether the trigger pressed at `pressed_at` has been held for at least
    /// the hold threshold by `now`.
    fn is_held_long_enough(&self, pressed_at: MonotonicMillis, now: MonotonicMillis) -> bool {
        now.saturating_since(pressed_at) >= u64::from(self.config.hold_threshold_ms)
    }
}

/// The time from `from` to `to` as a [`RawTime`], or `None` if it is longer
/// than [`RawTime::MAX`].
fn measure(from: MonotonicMillis, to: MonotonicMillis) -> Option<RawTime> {
    let millis = u32::try_from(to.saturating_since(from)).ok()?;
    RawTime::from_millis(millis).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::InspectionMode;

    const THRESHOLD: u64 = 300;

    fn at(millis: u64) -> MonotonicMillis {
        MonotonicMillis::new(millis)
    }

    fn timer() -> Timer {
        Timer::new(TimerConfig::default())
    }

    fn timer_with_threshold(hold_threshold_ms: u32) -> Timer {
        Timer::new(TimerConfig {
            hold_threshold_ms,
            inspection: InspectionMode::Off,
        })
    }

    fn phase(timer: &Timer, now: u64) -> TimerPhase {
        timer.view(at(now)).phase
    }

    /// A timer that is running, started by a release at `start`.
    fn running_since(start: u64) -> Timer {
        let mut timer = timer();
        timer.handle(TimerInput::Press, at(start - THRESHOLD));
        assert_eq!(
            timer.handle(TimerInput::Release, at(start)),
            Some(TimerEvent::SolveStarted)
        );
        timer
    }

    fn raw(millis: u32) -> RawTime {
        RawTime::from_millis(millis).unwrap()
    }

    #[test]
    fn new_timer_is_idle_with_nothing_to_show() {
        let view = timer().view(at(0));
        assert_eq!(
            view,
            TimerView {
                phase: TimerPhase::Idle,
                elapsed: None,
                inspection: None,
            }
        );
    }

    #[test]
    fn press_in_idle_starts_holding_without_an_event() {
        let mut timer = timer();
        assert_eq!(timer.handle(TimerInput::Press, at(1_000)), None);
        assert_eq!(phase(&timer, 1_000), TimerPhase::Holding);
    }

    #[test]
    fn release_in_idle_is_ignored() {
        let mut timer = timer();
        assert_eq!(timer.handle(TimerInput::Release, at(1_000)), None);
        assert_eq!(phase(&timer, 1_000), TimerPhase::Idle);
    }

    #[test]
    fn cancel_in_idle_is_ignored() {
        let mut timer = timer();
        assert_eq!(timer.handle(TimerInput::Cancel, at(1_000)), None);
        assert_eq!(phase(&timer, 1_000), TimerPhase::Idle);
    }

    #[test]
    fn release_one_millisecond_before_the_threshold_returns_to_idle_without_an_event() {
        let mut timer = timer();
        timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(
            timer.handle(TimerInput::Release, at(1_000 + THRESHOLD - 1)),
            None
        );
        assert_eq!(phase(&timer, 1_299), TimerPhase::Idle);
    }

    #[test]
    fn release_at_exactly_the_threshold_starts_the_solve() {
        let mut timer = timer();
        timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(
            timer.handle(TimerInput::Release, at(1_000 + THRESHOLD)),
            Some(TimerEvent::SolveStarted)
        );
        assert_eq!(phase(&timer, 1_300), TimerPhase::Running);
    }

    #[test]
    fn release_well_past_the_threshold_starts_the_solve() {
        let mut timer = timer();
        timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(
            timer.handle(TimerInput::Release, at(5_000)),
            Some(TimerEvent::SolveStarted)
        );
    }

    #[test]
    fn view_reports_holding_one_millisecond_before_the_threshold() {
        let mut timer = timer();
        timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(phase(&timer, 1_000), TimerPhase::Holding);
        assert_eq!(phase(&timer, 1_000 + THRESHOLD - 1), TimerPhase::Holding);
    }

    #[test]
    fn view_reports_ready_at_exactly_the_threshold_and_after() {
        let mut timer = timer();
        timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(phase(&timer, 1_000 + THRESHOLD), TimerPhase::Ready);
        assert_eq!(phase(&timer, 9_000), TimerPhase::Ready);
    }

    #[test]
    fn holding_and_ready_views_show_no_time() {
        let mut timer = timer();
        timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(timer.view(at(1_100)).elapsed, None);
        assert_eq!(timer.view(at(2_000)).elapsed, None);
        assert_eq!(timer.view(at(2_000)).inspection, None);
    }

    #[test]
    fn press_while_holding_does_not_restart_the_hold() {
        let mut timer = timer();
        timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(timer.handle(TimerInput::Press, at(1_200)), None);
        // Measured from the first press: ready at 1_300, not 1_500.
        assert_eq!(phase(&timer, 1_300), TimerPhase::Ready);
        assert_eq!(
            timer.handle(TimerInput::Release, at(1_300)),
            Some(TimerEvent::SolveStarted)
        );
    }

    #[test]
    fn cancel_while_holding_returns_to_idle_without_an_event() {
        let mut timer = timer();
        timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(timer.handle(TimerInput::Cancel, at(1_100)), None);
        assert_eq!(phase(&timer, 1_100), TimerPhase::Idle);
    }

    #[test]
    fn cancel_while_ready_returns_to_idle_without_an_event() {
        let mut timer = timer();
        timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(timer.handle(TimerInput::Cancel, at(2_000)), None);
        assert_eq!(phase(&timer, 2_000), TimerPhase::Idle);
    }

    #[test]
    fn release_while_running_is_ignored() {
        let mut timer = running_since(10_000);
        assert_eq!(timer.handle(TimerInput::Release, at(10_500)), None);
        assert_eq!(phase(&timer, 10_500), TimerPhase::Running);
    }

    #[test]
    fn press_while_running_stops_the_solve_and_reports_the_time() {
        let mut timer = running_since(10_000);
        assert_eq!(
            timer.handle(TimerInput::Press, at(19_870)),
            Some(TimerEvent::SolveFinished {
                raw_time: raw(9_870),
                penalty: Penalty::None,
            })
        );
        let view = timer.view(at(19_870));
        assert_eq!(view.phase, TimerPhase::Stopped);
        assert_eq!(view.elapsed, Some(raw(9_870).as_solve_time()));
    }

    #[test]
    fn the_stop_is_measured_at_the_press_not_the_release() {
        let mut timer = running_since(10_000);
        let stop = timer.handle(TimerInput::Press, at(19_870));
        assert_eq!(
            stop,
            Some(TimerEvent::SolveFinished {
                raw_time: raw(9_870),
                penalty: Penalty::None,
            })
        );
        // The release arrives long after the press; it must not change the
        // reported time or produce another event.
        assert_eq!(timer.handle(TimerInput::Release, at(20_500)), None);
        assert_eq!(phase(&timer, 20_500), TimerPhase::Idle);
        assert_eq!(timer.view(at(20_500)).elapsed, None);
    }

    #[test]
    fn stopped_view_keeps_the_time_until_the_release_no_matter_when_it_is_read() {
        let mut timer = running_since(10_000);
        timer.handle(TimerInput::Press, at(19_870));
        let view = timer.view(at(60_000));
        assert_eq!(view.phase, TimerPhase::Stopped);
        assert_eq!(view.elapsed, Some(raw(9_870).as_solve_time()));
    }

    #[test]
    fn solve_is_timed_from_the_start_release_not_the_start_press() {
        // Pressed at 1_000, released at 2_000, stopped at 3_500: 1_500 ms.
        let mut timer = timer();
        timer.handle(TimerInput::Press, at(1_000));
        timer.handle(TimerInput::Release, at(2_000));
        assert_eq!(
            timer.handle(TimerInput::Press, at(3_500)),
            Some(TimerEvent::SolveFinished {
                raw_time: raw(1_500),
                penalty: Penalty::None,
            })
        );
    }

    #[test]
    fn press_while_stopped_is_ignored() {
        let mut timer = running_since(10_000);
        timer.handle(TimerInput::Press, at(19_870));
        assert_eq!(timer.handle(TimerInput::Press, at(19_900)), None);
        assert_eq!(phase(&timer, 19_900), TimerPhase::Stopped);
        assert_eq!(
            timer.view(at(19_900)).elapsed,
            Some(raw(9_870).as_solve_time())
        );
    }

    #[test]
    fn release_while_stopped_returns_to_idle_without_an_event() {
        let mut timer = running_since(10_000);
        timer.handle(TimerInput::Press, at(19_870));
        assert_eq!(timer.handle(TimerInput::Release, at(19_950)), None);
        assert_eq!(phase(&timer, 19_950), TimerPhase::Idle);
    }

    #[test]
    fn cancel_while_stopped_returns_to_idle_without_an_event() {
        let mut timer = running_since(10_000);
        timer.handle(TimerInput::Press, at(19_870));
        assert_eq!(timer.handle(TimerInput::Cancel, at(19_900)), None);
        assert_eq!(phase(&timer, 19_900), TimerPhase::Idle);
    }

    #[test]
    fn cancel_while_running_discards_the_solve_and_returns_to_idle() {
        let mut timer = running_since(10_000);
        assert_eq!(
            timer.handle(TimerInput::Cancel, at(12_000)),
            Some(TimerEvent::Discarded)
        );
        let view = timer.view(at(12_000));
        assert_eq!(view.phase, TimerPhase::Idle);
        assert_eq!(view.elapsed, None);
    }

    #[test]
    fn a_new_solve_can_start_after_a_finished_one() {
        let mut timer = running_since(10_000);
        timer.handle(TimerInput::Press, at(12_000));
        timer.handle(TimerInput::Release, at(12_100));
        assert_eq!(timer.handle(TimerInput::Press, at(20_000)), None);
        assert_eq!(
            timer.handle(TimerInput::Release, at(20_300)),
            Some(TimerEvent::SolveStarted)
        );
        assert_eq!(
            timer.handle(TimerInput::Press, at(25_000)),
            Some(TimerEvent::SolveFinished {
                raw_time: raw(4_700),
                penalty: Penalty::None,
            })
        );
    }

    #[test]
    fn zero_threshold_starts_a_solve_on_a_release_at_the_same_instant() {
        let mut timer = timer_with_threshold(0);
        timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(phase(&timer, 1_000), TimerPhase::Ready);
        assert_eq!(
            timer.handle(TimerInput::Release, at(1_000)),
            Some(TimerEvent::SolveStarted)
        );
    }

    #[test]
    fn a_custom_threshold_is_respected_at_its_boundary() {
        let mut early = timer_with_threshold(500);
        early.handle(TimerInput::Press, at(1_000));
        assert_eq!(early.handle(TimerInput::Release, at(1_499)), None);

        let mut exact = timer_with_threshold(500);
        exact.handle(TimerInput::Press, at(1_000));
        assert_eq!(
            exact.handle(TimerInput::Release, at(1_500)),
            Some(TimerEvent::SolveStarted)
        );
    }

    #[test]
    fn running_view_elapsed_grows_with_now() {
        let timer = running_since(10_000);
        assert_eq!(timer.view(at(10_000)).elapsed, Some(raw(0).as_solve_time()));
        assert_eq!(timer.view(at(10_001)).elapsed, Some(raw(1).as_solve_time()));
        assert_eq!(
            timer.view(at(15_432)).elapsed,
            Some(raw(5_432).as_solve_time())
        );
        assert_eq!(timer.view(at(15_432)).phase, TimerPhase::Running);
        assert_eq!(timer.view(at(15_432)).inspection, None);
    }

    #[test]
    fn running_view_elapsed_stops_counting_at_the_raw_time_cap() {
        let timer = running_since(10_000);
        let cap = u64::from(RawTime::MAX.millis());
        assert_eq!(
            timer.view(at(10_000 + cap)).elapsed,
            Some(RawTime::MAX.as_solve_time())
        );
        assert_eq!(
            timer.view(at(10_000 + cap + 1)).elapsed,
            Some(RawTime::MAX.as_solve_time())
        );
        assert_eq!(
            timer.view(at(10_000 + u64::from(u32::MAX) + 5_000)).elapsed,
            Some(RawTime::MAX.as_solve_time())
        );
    }

    #[test]
    fn a_solve_of_exactly_the_raw_time_cap_finishes_with_that_time() {
        let mut timer = running_since(10_000);
        let cap = u64::from(RawTime::MAX.millis());
        assert_eq!(
            timer.handle(TimerInput::Press, at(10_000 + cap)),
            Some(TimerEvent::SolveFinished {
                raw_time: RawTime::MAX,
                penalty: Penalty::None,
            })
        );
        assert_eq!(
            timer.view(at(10_000 + cap)).elapsed,
            Some(RawTime::MAX.as_solve_time())
        );
    }

    #[test]
    fn a_solve_one_millisecond_over_the_raw_time_cap_is_discarded() {
        let mut timer = running_since(10_000);
        let over = u64::from(RawTime::MAX.millis()) + 1;
        assert_eq!(
            timer.handle(TimerInput::Press, at(10_000 + over)),
            Some(TimerEvent::Discarded)
        );
        let view = timer.view(at(10_000 + over));
        assert_eq!(view.phase, TimerPhase::Stopped);
        assert_eq!(view.elapsed, None);
    }

    #[test]
    fn a_solve_longer_than_24_hours_is_discarded() {
        let mut timer = running_since(10_000);
        assert_eq!(
            timer.handle(TimerInput::Press, at(10_000 + 90_000_000)),
            Some(TimerEvent::Discarded)
        );
        let view = timer.view(at(10_000 + 90_000_000));
        assert_eq!(view.phase, TimerPhase::Stopped);
        assert_eq!(view.elapsed, None);
    }

    #[test]
    fn a_solve_longer_than_u32_max_milliseconds_is_discarded() {
        let mut timer = running_since(10_000);
        let stop = 10_000 + u64::from(u32::MAX) + 1;
        assert_eq!(
            timer.handle(TimerInput::Press, at(stop)),
            Some(TimerEvent::Discarded)
        );
        assert_eq!(phase(&timer, stop), TimerPhase::Stopped);
        assert_eq!(timer.view(at(stop)).elapsed, None);
    }

    #[test]
    fn a_discarded_over_long_solve_returns_to_idle_on_release() {
        let mut timer = running_since(10_000);
        timer.handle(TimerInput::Press, at(10_000 + 90_000_000));
        assert_eq!(
            timer.handle(TimerInput::Release, at(10_000 + 90_000_100)),
            None
        );
        assert_eq!(phase(&timer, 10_000 + 90_000_100), TimerPhase::Idle);
    }

    #[test]
    fn a_stop_timestamp_before_the_start_finishes_with_zero_time_without_panicking() {
        let mut timer = running_since(10_000);
        assert_eq!(
            timer.handle(TimerInput::Press, at(9_000)),
            Some(TimerEvent::SolveFinished {
                raw_time: raw(0),
                penalty: Penalty::None,
            })
        );
    }

    #[test]
    fn a_release_timestamp_before_the_press_returns_to_idle_without_panicking() {
        let mut timer = timer();
        timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(timer.handle(TimerInput::Release, at(500)), None);
        assert_eq!(phase(&timer, 500), TimerPhase::Idle);
    }

    #[test]
    fn a_view_timestamp_before_the_press_or_start_does_not_panic() {
        let mut timer = timer();
        timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(phase(&timer, 500), TimerPhase::Holding);

        let running = running_since(10_000);
        assert_eq!(
            running.view(at(5_000)).elapsed,
            Some(raw(0).as_solve_time())
        );
    }
}
