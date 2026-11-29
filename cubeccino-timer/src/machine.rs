// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The timer state machine: how presses, releases and cancels become solves.

use conv2::ValueInto;
use cubeccino_core::{Penalty, RawTime};

use crate::{
    InspectionMode, MonotonicMillis, TimerConfig, TimerInput, TimerPhase, TimerView, inspection,
};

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
        /// press that stopped it. At most [`RawTime::MAX`]. A solve that
        /// started late enough to be a DNF still reports its measured time.
        raw_time: RawTime,
        /// The penalty to record with the solve: the inspection penalty, or
        /// [`Penalty::None`] when inspection is off.
        penalty: Penalty,
    },
    /// The solve, or an inspection that had been announced, was thrown away
    /// and there is nothing to record.
    ///
    /// This happens when the user cancels during inspection or a running
    /// solve, and when a solve ran longer than [`RawTime::MAX`] (about 24
    /// hours): no valid time can describe it, and the timer does not invent
    /// one.
    Discarded,
}

/// The state, carrying the timestamps its transitions need. The public
/// [`TimerPhase`] is derived from it, so the two cannot disagree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Idle,
    /// The trigger is down in `Idle` with inspection on; inspection starts
    /// when it is released. No hold threshold applies to this press.
    IdlePressed,
    Inspecting {
        started_at: MonotonicMillis,
    },
    /// The trigger is held. `inspection_started` is set when the hold happens
    /// during inspection, so the countdown keeps running.
    Holding {
        pressed_at: MonotonicMillis,
        inspection_started: Option<MonotonicMillis>,
    },
    /// `penalty` was decided by the release that started the solve.
    Running {
        started_at: MonotonicMillis,
        penalty: Penalty,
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
/// With [`InspectionMode::Wca`], a press and release from idle starts
/// inspection, timed from the release. The hold, ready and release sequence
/// then happens during inspection, and the inspection penalty is decided at
/// the release that starts the solve (WCA Regulations, version April 1, 2026,
/// article A3 and Regulation A4d). Inspection never ends by itself: past the
/// DNF point the timer keeps inspecting with a DNF pending, and the user starts
/// the solve, which is then recorded as a DNF with its raw time, or cancels.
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
    ///
    /// The event is how the app learns that inspection or a solve started,
    /// finished or was discarded, so dropping it loses a solve.
    #[must_use = "the event reports a started, finished or discarded solve"]
    pub fn handle(&mut self, input: TimerInput, at: MonotonicMillis) -> Option<TimerEvent> {
        match (self.state, input) {
            (State::Idle, TimerInput::Press) => {
                self.state = match self.config.inspection {
                    InspectionMode::Off => State::Holding {
                        pressed_at: at,
                        inspection_started: None,
                    },
                    InspectionMode::Wca => State::IdlePressed,
                };
                None
            }
            (State::IdlePressed, TimerInput::Release) => {
                self.state = State::Inspecting { started_at: at };
                Some(TimerEvent::InspectionStarted)
            }
            (State::Inspecting { started_at }, TimerInput::Press) => {
                self.state = State::Holding {
                    pressed_at: at,
                    inspection_started: Some(started_at),
                };
                None
            }
            (
                State::Holding {
                    pressed_at,
                    inspection_started,
                },
                TimerInput::Release,
            ) => {
                if self.is_held_long_enough(pressed_at, at) {
                    // Decided here, at the release that starts the solve, not
                    // at the press that began the hold.
                    let penalty = inspection_started.map_or(Penalty::None, |started| {
                        inspection::penalty_after(at.saturating_since(started))
                    });
                    self.state = State::Running {
                        started_at: at,
                        penalty,
                    };
                    Some(TimerEvent::SolveStarted)
                } else {
                    // Back to where the hold began; the countdown is not
                    // reset.
                    self.state = inspection_started
                        .map_or(State::Idle, |started_at| State::Inspecting { started_at });
                    None
                }
            }
            (
                State::Running {
                    started_at,
                    penalty,
                },
                TimerInput::Press,
            ) => {
                if let Some(raw_time) = measure(started_at, at) {
                    self.state = State::Stopped {
                        raw_time: Some(raw_time),
                    };
                    Some(TimerEvent::SolveFinished { raw_time, penalty })
                } else {
                    self.state = State::Stopped { raw_time: None };
                    Some(TimerEvent::Discarded)
                }
            }
            // The app was told inspection started or the solve started, so it
            // is told the attempt is gone.
            (
                State::Inspecting { .. }
                | State::Holding {
                    inspection_started: Some(_),
                    ..
                }
                | State::Running { .. },
                TimerInput::Cancel,
            ) => {
                self.state = State::Idle;
                Some(TimerEvent::Discarded)
            }
            // Nothing had started, or the finished solve was already reported.
            (
                State::IdlePressed
                | State::Holding {
                    inspection_started: None,
                    ..
                }
                | State::Stopped { .. },
                TimerInput::Cancel,
            )
            | (State::Stopped { .. }, TimerInput::Release) => {
                self.state = State::Idle;
                None
            }
            // Inputs that mean nothing in their state, listed explicitly so a
            // new state or input must be considered here. A duplicate press
            // while holding in particular must not restart the hold.
            (State::Idle, TimerInput::Release | TimerInput::Cancel)
            | (
                State::IdlePressed | State::Holding { .. } | State::Stopped { .. },
                TimerInput::Press,
            )
            | (State::Inspecting { .. } | State::Running { .. }, TimerInput::Release) => None,
        }
    }

    /// A snapshot of the timer at `now`, for display.
    #[must_use]
    pub fn view(&self, now: MonotonicMillis) -> TimerView {
        match self.state {
            State::Idle | State::IdlePressed => TimerView {
                phase: TimerPhase::Idle,
                elapsed: None,
                inspection: None,
            },
            State::Inspecting { started_at } => TimerView {
                phase: TimerPhase::Inspecting,
                elapsed: None,
                inspection: Some(inspection::view_after(now.saturating_since(started_at))),
            },
            State::Holding {
                pressed_at,
                inspection_started,
            } => TimerView {
                phase: if self.is_held_long_enough(pressed_at, now) {
                    TimerPhase::Ready
                } else {
                    TimerPhase::Holding
                },
                elapsed: None,
                inspection: inspection_started
                    .map(|started| inspection::view_after(now.saturating_since(started))),
            },
            State::Running { started_at, .. } => TimerView {
                phase: TimerPhase::Running,
                // The display stops counting at the cap instead of failing.
                elapsed: Some(
                    measure(started_at, now)
                        .unwrap_or(RawTime::MAX)
                        .as_solve_time(),
                ),
                inspection: None,
            },
            State::Stopped { raw_time } => TimerView {
                phase: TimerPhase::Stopped,
                elapsed: raw_time.map(RawTime::as_solve_time),
                inspection: None,
            },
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
    let millis: u32 = to.saturating_since(from).value_into().ok()?;
    RawTime::from_millis(millis).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InspectionView, InspectionWarning};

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
        let _ = timer.handle(TimerInput::Press, at(start - THRESHOLD));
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
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(
            timer.handle(TimerInput::Release, at(1_000 + THRESHOLD - 1)),
            None
        );
        assert_eq!(phase(&timer, 1_299), TimerPhase::Idle);
    }

    #[test]
    fn release_at_exactly_the_threshold_starts_the_solve() {
        let mut timer = timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(
            timer.handle(TimerInput::Release, at(1_000 + THRESHOLD)),
            Some(TimerEvent::SolveStarted)
        );
        assert_eq!(phase(&timer, 1_300), TimerPhase::Running);
    }

    #[test]
    fn release_well_past_the_threshold_starts_the_solve() {
        let mut timer = timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(
            timer.handle(TimerInput::Release, at(5_000)),
            Some(TimerEvent::SolveStarted)
        );
    }

    #[test]
    fn view_reports_holding_one_millisecond_before_the_threshold() {
        let mut timer = timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(phase(&timer, 1_000), TimerPhase::Holding);
        assert_eq!(phase(&timer, 1_000 + THRESHOLD - 1), TimerPhase::Holding);
    }

    #[test]
    fn view_reports_ready_at_exactly_the_threshold_and_after() {
        let mut timer = timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(phase(&timer, 1_000 + THRESHOLD), TimerPhase::Ready);
        assert_eq!(phase(&timer, 9_000), TimerPhase::Ready);
    }

    #[test]
    fn holding_and_ready_views_show_no_time() {
        let mut timer = timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(timer.view(at(1_100)).elapsed, None);
        assert_eq!(timer.view(at(2_000)).elapsed, None);
        assert_eq!(timer.view(at(2_000)).inspection, None);
    }

    #[test]
    fn press_while_holding_does_not_restart_the_hold() {
        let mut timer = timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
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
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(timer.handle(TimerInput::Cancel, at(1_100)), None);
        assert_eq!(phase(&timer, 1_100), TimerPhase::Idle);
    }

    #[test]
    fn cancel_while_ready_returns_to_idle_without_an_event() {
        let mut timer = timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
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
        let _ = timer.handle(TimerInput::Press, at(19_870));
        let view = timer.view(at(60_000));
        assert_eq!(view.phase, TimerPhase::Stopped);
        assert_eq!(view.elapsed, Some(raw(9_870).as_solve_time()));
    }

    #[test]
    fn solve_is_timed_from_the_start_release_not_the_start_press() {
        // Pressed at 1_000, released at 2_000, stopped at 3_500: 1_500 ms.
        let mut timer = timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
        let _ = timer.handle(TimerInput::Release, at(2_000));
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
        let _ = timer.handle(TimerInput::Press, at(19_870));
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
        let _ = timer.handle(TimerInput::Press, at(19_870));
        assert_eq!(timer.handle(TimerInput::Release, at(19_950)), None);
        assert_eq!(phase(&timer, 19_950), TimerPhase::Idle);
    }

    #[test]
    fn cancel_while_stopped_returns_to_idle_without_an_event() {
        let mut timer = running_since(10_000);
        let _ = timer.handle(TimerInput::Press, at(19_870));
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
        let _ = timer.handle(TimerInput::Press, at(12_000));
        let _ = timer.handle(TimerInput::Release, at(12_100));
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
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(phase(&timer, 1_000), TimerPhase::Ready);
        assert_eq!(
            timer.handle(TimerInput::Release, at(1_000)),
            Some(TimerEvent::SolveStarted)
        );
    }

    #[test]
    fn a_custom_threshold_is_respected_at_its_boundary() {
        let mut early = timer_with_threshold(500);
        let _ = early.handle(TimerInput::Press, at(1_000));
        assert_eq!(early.handle(TimerInput::Release, at(1_499)), None);

        let mut exact = timer_with_threshold(500);
        let _ = exact.handle(TimerInput::Press, at(1_000));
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
        let _ = timer.handle(TimerInput::Press, at(10_000 + 90_000_000));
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
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(timer.handle(TimerInput::Release, at(500)), None);
        assert_eq!(phase(&timer, 500), TimerPhase::Idle);
    }

    #[test]
    fn a_view_timestamp_before_the_press_or_start_does_not_panic() {
        let mut timer = timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(phase(&timer, 500), TimerPhase::Holding);

        let running = running_since(10_000);
        assert_eq!(
            running.view(at(5_000)).elapsed,
            Some(raw(0).as_solve_time())
        );
    }

    /// When inspection starts in the inspection tests, in milliseconds.
    const START: u64 = 100_000;

    fn wca_timer() -> Timer {
        Timer::new(TimerConfig {
            hold_threshold_ms: 300,
            inspection: InspectionMode::Wca,
        })
    }

    /// A timer inspecting since `START`: pressed shortly before, released at
    /// `START`.
    fn inspecting() -> Timer {
        let mut timer = wca_timer();
        let _ = timer.handle(TimerInput::Press, at(START - 50));
        assert_eq!(
            timer.handle(TimerInput::Release, at(START)),
            Some(TimerEvent::InspectionStarted)
        );
        timer
    }

    /// Holds the trigger so that the release lands `elapsed` ms after
    /// `START`, and returns the release's event.
    fn start_solve_at(timer: &mut Timer, elapsed: u64) -> Option<TimerEvent> {
        let _ = timer.handle(TimerInput::Press, at(START + elapsed - THRESHOLD));
        timer.handle(TimerInput::Release, at(START + elapsed))
    }

    fn inspection_at(timer: &Timer, elapsed: u64) -> InspectionView {
        timer
            .view(at(START + elapsed))
            .inspection
            .expect("an inspecting timer reports its countdown")
    }

    #[test]
    fn press_alone_in_idle_with_inspection_stays_idle() {
        let mut timer = wca_timer();
        assert_eq!(timer.handle(TimerInput::Press, at(1_000)), None);
        assert_eq!(timer.view(at(5_000)).phase, TimerPhase::Idle);
        assert_eq!(timer.view(at(5_000)).inspection, None);
    }

    #[test]
    fn press_and_release_in_idle_with_inspection_starts_inspecting() {
        let mut timer = wca_timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(
            timer.handle(TimerInput::Release, at(1_100)),
            Some(TimerEvent::InspectionStarted)
        );
        let view = timer.view(at(1_100));
        assert_eq!(view.phase, TimerPhase::Inspecting);
        assert_eq!(view.elapsed, None);
    }

    #[test]
    fn the_hold_threshold_does_not_apply_to_the_press_that_starts_inspection() {
        let mut timer = wca_timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(
            timer.handle(TimerInput::Release, at(1_001)),
            Some(TimerEvent::InspectionStarted)
        );
    }

    #[test]
    fn inspection_is_timed_from_the_release_not_the_press() {
        let mut timer = wca_timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
        let _ = timer.handle(TimerInput::Release, at(2_000));
        assert_eq!(
            timer.view(at(2_000)).inspection.map(|i| i.remaining_ms),
            Some(15_000)
        );
        assert_eq!(
            timer.view(at(3_000)).inspection.map(|i| i.remaining_ms),
            Some(14_000)
        );
    }

    #[test]
    fn duplicate_press_while_waiting_for_the_inspection_release_is_ignored() {
        let mut timer = wca_timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(timer.handle(TimerInput::Press, at(1_100)), None);
        assert_eq!(
            timer.handle(TimerInput::Release, at(1_200)),
            Some(TimerEvent::InspectionStarted)
        );
    }

    #[test]
    fn cancel_after_the_press_that_would_start_inspection_returns_to_idle_without_an_event() {
        let mut timer = wca_timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
        assert_eq!(timer.handle(TimerInput::Cancel, at(1_100)), None);
        assert_eq!(phase(&timer, 1_100), TimerPhase::Idle);
        // The release of the cancelled press must not start inspection.
        assert_eq!(timer.handle(TimerInput::Release, at(1_200)), None);
        assert_eq!(phase(&timer, 1_200), TimerPhase::Idle);
    }

    #[test]
    fn cancel_during_inspection_discards_and_returns_to_idle() {
        let mut timer = inspecting();
        assert_eq!(
            timer.handle(TimerInput::Cancel, at(START + 4_000)),
            Some(TimerEvent::Discarded)
        );
        let view = timer.view(at(START + 4_000));
        assert_eq!(view.phase, TimerPhase::Idle);
        assert_eq!(view.inspection, None);
    }

    #[test]
    fn cancel_while_holding_during_inspection_discards_and_returns_to_idle() {
        let mut timer = inspecting();
        let _ = timer.handle(TimerInput::Press, at(START + 4_000));
        assert_eq!(
            timer.handle(TimerInput::Cancel, at(START + 4_100)),
            Some(TimerEvent::Discarded)
        );
        assert_eq!(phase(&timer, START + 4_100), TimerPhase::Idle);
    }

    #[test]
    fn release_while_inspecting_is_ignored() {
        let mut timer = inspecting();
        assert_eq!(timer.handle(TimerInput::Release, at(START + 1_000)), None);
        assert_eq!(phase(&timer, START + 1_000), TimerPhase::Inspecting);
    }

    #[test]
    fn duplicate_press_while_holding_during_inspection_does_not_restart_the_hold() {
        let mut timer = inspecting();
        let _ = timer.handle(TimerInput::Press, at(START + 1_000));
        assert_eq!(timer.handle(TimerInput::Press, at(START + 1_200)), None);
        assert_eq!(
            timer.handle(TimerInput::Release, at(START + 1_300)),
            Some(TimerEvent::SolveStarted)
        );
    }

    #[test]
    fn inspection_warnings_arrive_at_eight_and_twelve_seconds() {
        let timer = inspecting();
        let cases = [
            (0, InspectionWarning::None),
            (7_999, InspectionWarning::None),
            (8_000, InspectionWarning::EightSeconds),
            (11_999, InspectionWarning::EightSeconds),
            (12_000, InspectionWarning::TwelveSeconds),
        ];
        for (elapsed, warning) in cases {
            assert_eq!(
                inspection_at(&timer, elapsed).warning,
                warning,
                "{elapsed} ms"
            );
        }
    }

    #[test]
    fn pending_penalty_changes_at_fifteen_and_seventeen_seconds() {
        let timer = inspecting();
        let cases = [
            (14_999, Penalty::None),
            (15_000, Penalty::PlusTwo),
            (16_999, Penalty::PlusTwo),
            (17_000, Penalty::Dnf),
        ];
        for (elapsed, penalty) in cases {
            assert_eq!(
                inspection_at(&timer, elapsed).pending_penalty,
                penalty,
                "{elapsed} ms"
            );
        }
    }

    #[test]
    fn remaining_time_counts_down_and_goes_negative_after_fifteen_seconds() {
        let timer = inspecting();
        assert_eq!(inspection_at(&timer, 0).remaining_ms, 15_000);
        assert_eq!(inspection_at(&timer, 14_999).remaining_ms, 1);
        assert_eq!(inspection_at(&timer, 15_000).remaining_ms, 0);
        assert_eq!(inspection_at(&timer, 15_001).remaining_ms, -1);
        assert_eq!(inspection_at(&timer, 17_001).remaining_ms, -2_001);
    }

    #[test]
    fn inspection_past_seventeen_seconds_keeps_inspecting_with_a_pending_dnf() {
        let timer = inspecting();
        let view = timer.view(at(START + 60_000));
        assert_eq!(view.phase, TimerPhase::Inspecting);
        let countdown = view.inspection.unwrap();
        assert_eq!(countdown.pending_penalty, Penalty::Dnf);
        assert_eq!(countdown.remaining_ms, -45_000);
    }

    #[test]
    fn the_countdown_keeps_running_while_holding_during_inspection() {
        let mut timer = inspecting();
        let _ = timer.handle(TimerInput::Press, at(START + 1_000));
        let holding = timer.view(at(START + 1_000 + THRESHOLD - 1));
        assert_eq!(holding.phase, TimerPhase::Holding);
        assert_eq!(holding.inspection.map(|i| i.remaining_ms), Some(13_701));
        let ready = timer.view(at(START + 1_000 + THRESHOLD));
        assert_eq!(ready.phase, TimerPhase::Ready);
        assert_eq!(ready.inspection.map(|i| i.remaining_ms), Some(13_700));
        assert_eq!(ready.elapsed, None);
    }

    #[test]
    fn early_release_during_inspection_returns_to_inspecting_without_resetting_the_countdown() {
        let mut timer = inspecting();
        let _ = timer.handle(TimerInput::Press, at(START + 1_000));
        assert_eq!(
            timer.handle(TimerInput::Release, at(START + 1_000 + THRESHOLD - 1)),
            None
        );
        assert_eq!(phase(&timer, START + 2_000), TimerPhase::Inspecting);
        assert_eq!(inspection_at(&timer, 2_000).remaining_ms, 13_000);
    }

    #[test]
    fn a_hold_can_be_retried_after_an_early_release_during_inspection() {
        let mut timer = inspecting();
        let _ = timer.handle(TimerInput::Press, at(START + 1_000));
        let _ = timer.handle(TimerInput::Release, at(START + 1_100));
        assert_eq!(
            start_solve_at(&mut timer, 5_000),
            Some(TimerEvent::SolveStarted)
        );
    }

    #[test]
    fn a_solve_started_during_inspection_reports_solve_started_and_runs() {
        let mut timer = inspecting();
        assert_eq!(
            start_solve_at(&mut timer, 5_000),
            Some(TimerEvent::SolveStarted)
        );
        let view = timer.view(at(START + 6_000));
        assert_eq!(view.phase, TimerPhase::Running);
        assert_eq!(view.inspection, None);
        assert_eq!(view.elapsed, Some(raw(1_000).as_solve_time()));
    }

    /// Penalty thresholds from WCA Regulations A4d1, A4d1+, A4d2 and A4d2+:
    /// exactly 15 seconds takes the `+2`, exactly 17 seconds is a DNF.
    #[test]
    fn the_penalty_follows_the_inspection_time_at_the_start_release() {
        let cases = [
            (14_999, Penalty::None),
            (15_000, Penalty::PlusTwo),
            (15_001, Penalty::PlusTwo),
            (16_999, Penalty::PlusTwo),
            (17_000, Penalty::Dnf),
            (17_001, Penalty::Dnf),
        ];
        for (elapsed, penalty) in cases {
            let mut timer = inspecting();
            assert_eq!(
                start_solve_at(&mut timer, elapsed),
                Some(TimerEvent::SolveStarted),
                "{elapsed} ms"
            );
            let start = START + elapsed;
            assert_eq!(
                timer.handle(TimerInput::Press, at(start + 4_321)),
                Some(TimerEvent::SolveFinished {
                    raw_time: raw(4_321),
                    penalty,
                }),
                "{elapsed} ms"
            );
        }
    }

    #[test]
    fn a_dnf_from_inspection_still_reports_the_measured_time_in_the_stopped_view() {
        let mut timer = inspecting();
        start_solve_at(&mut timer, 20_000);
        let _ = timer.handle(TimerInput::Press, at(START + 20_000 + 8_765));
        let view = timer.view(at(START + 40_000));
        assert_eq!(view.phase, TimerPhase::Stopped);
        assert_eq!(view.elapsed, Some(raw(8_765).as_solve_time()));
    }

    #[test]
    fn the_penalty_is_decided_at_the_start_release_not_the_hold_press() {
        // Pressed at 14 500 ms (no penalty yet) but released at 15 000 ms.
        let mut late = inspecting();
        let _ = late.handle(TimerInput::Press, at(START + 14_500));
        assert_eq!(
            late.handle(TimerInput::Release, at(START + 15_000)),
            Some(TimerEvent::SolveStarted)
        );
        assert_eq!(
            late.handle(TimerInput::Press, at(START + 20_000)),
            Some(TimerEvent::SolveFinished {
                raw_time: raw(5_000),
                penalty: Penalty::PlusTwo,
            })
        );

        // Pressed at 16 700 ms (+2 range) but released at 17 000 ms.
        let mut dnf = inspecting();
        let _ = dnf.handle(TimerInput::Press, at(START + 16_700));
        let _ = dnf.handle(TimerInput::Release, at(START + 17_000));
        assert_eq!(
            dnf.handle(TimerInput::Press, at(START + 22_000)),
            Some(TimerEvent::SolveFinished {
                raw_time: raw(5_000),
                penalty: Penalty::Dnf,
            })
        );

        // Pressed at 14 000 ms and released at 14 999 ms: still no penalty.
        let mut on_time = inspecting();
        let _ = on_time.handle(TimerInput::Press, at(START + 14_000));
        let _ = on_time.handle(TimerInput::Release, at(START + 14_999));
        assert_eq!(
            on_time.handle(TimerInput::Press, at(START + 19_999)),
            Some(TimerEvent::SolveFinished {
                raw_time: raw(5_000),
                penalty: Penalty::None,
            })
        );
    }

    #[test]
    fn cancel_while_running_after_inspection_discards() {
        let mut timer = inspecting();
        start_solve_at(&mut timer, 5_000);
        assert_eq!(
            timer.handle(TimerInput::Cancel, at(START + 6_000)),
            Some(TimerEvent::Discarded)
        );
        assert_eq!(phase(&timer, START + 6_000), TimerPhase::Idle);
    }

    #[test]
    fn an_over_long_solve_after_inspection_is_still_discarded() {
        let mut timer = inspecting();
        start_solve_at(&mut timer, 5_000);
        let over = u64::from(RawTime::MAX.millis()) + 1;
        assert_eq!(
            timer.handle(TimerInput::Press, at(START + 5_000 + over)),
            Some(TimerEvent::Discarded)
        );
    }

    #[test]
    fn after_a_solve_with_inspection_the_next_press_and_release_starts_a_new_inspection() {
        let mut timer = inspecting();
        start_solve_at(&mut timer, 5_000);
        let _ = timer.handle(TimerInput::Press, at(START + 10_000));
        assert_eq!(phase(&timer, START + 10_000), TimerPhase::Stopped);
        assert_eq!(timer.handle(TimerInput::Release, at(START + 10_100)), None);
        assert_eq!(phase(&timer, START + 10_100), TimerPhase::Idle);

        assert_eq!(timer.handle(TimerInput::Press, at(START + 20_000)), None);
        assert_eq!(phase(&timer, START + 20_000), TimerPhase::Idle);
        assert_eq!(
            timer.handle(TimerInput::Release, at(START + 20_050)),
            Some(TimerEvent::InspectionStarted)
        );
        let view = timer.view(at(START + 21_000));
        assert_eq!(view.phase, TimerPhase::Inspecting);
        assert_eq!(view.inspection.map(|i| i.remaining_ms), Some(14_050));
    }

    #[test]
    fn with_inspection_off_no_view_shows_inspection_and_no_inspection_event_is_emitted() {
        let mut timer = timer();
        let steps = [
            (TimerInput::Press, 1_000),
            (TimerInput::Release, 1_300),
            (TimerInput::Press, 5_000),
            (TimerInput::Release, 5_100),
        ];
        let mut events = Vec::new();
        for (input, now) in steps {
            events.push(timer.handle(input, at(now)));
            assert_eq!(timer.view(at(now)).inspection, None);
        }
        assert_eq!(
            events,
            vec![
                None,
                Some(TimerEvent::SolveStarted),
                Some(TimerEvent::SolveFinished {
                    raw_time: raw(3_700),
                    penalty: Penalty::None,
                }),
                None,
            ]
        );
    }

    #[test]
    fn with_inspection_off_a_long_wait_never_applies_a_penalty() {
        let mut timer = timer();
        let _ = timer.handle(TimerInput::Press, at(1_000));
        let _ = timer.handle(TimerInput::Release, at(100_000));
        assert_eq!(
            timer.handle(TimerInput::Press, at(105_000)),
            Some(TimerEvent::SolveFinished {
                raw_time: raw(5_000),
                penalty: Penalty::None,
            })
        );
    }

    #[test]
    fn release_in_idle_with_inspection_is_ignored() {
        let mut timer = wca_timer();
        assert_eq!(timer.handle(TimerInput::Release, at(1_000)), None);
        assert_eq!(phase(&timer, 1_000), TimerPhase::Idle);
        // The ignored release must not have armed inspection.
        assert_eq!(timer.handle(TimerInput::Release, at(1_100)), None);
        assert_eq!(phase(&timer, 1_100), TimerPhase::Idle);
    }

    #[test]
    fn cancel_in_idle_with_inspection_is_ignored() {
        let mut timer = wca_timer();
        assert_eq!(timer.handle(TimerInput::Cancel, at(1_000)), None);
        assert_eq!(phase(&timer, 1_000), TimerPhase::Idle);
    }

    /// Timestamps from the caller are not trusted to be ordered, so a solve
    /// start released before inspection began has no elapsed inspection time
    /// (`MonotonicMillis::saturating_since` clamps to zero) and takes no
    /// penalty.
    #[test]
    fn a_start_release_before_the_inspection_start_has_no_penalty() {
        let mut timer = Timer::new(TimerConfig {
            hold_threshold_ms: 0,
            inspection: InspectionMode::Wca,
        });
        let _ = timer.handle(TimerInput::Press, at(100_000));
        assert_eq!(
            timer.handle(TimerInput::Release, at(100_000)),
            Some(TimerEvent::InspectionStarted)
        );
        let _ = timer.handle(TimerInput::Press, at(90_000));
        assert_eq!(
            timer.handle(TimerInput::Release, at(90_000)),
            Some(TimerEvent::SolveStarted)
        );
        assert_eq!(
            timer.handle(TimerInput::Press, at(95_000)),
            Some(TimerEvent::SolveFinished {
                raw_time: raw(5_000),
                penalty: Penalty::None,
            })
        );
    }
}
