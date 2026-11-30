// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The timer controller: owns the `cubeccino-timer` state machine, turns its
//! events into solves, and paces the display while the timer is active.
//!
//! [`TimerController`] is plain Rust with no Dioxus in it, so every mapping
//! from raw input to solve is unit-tested against a fake clock.
//! [`use_timer_controller`] wires it to the input shim and to a
//! `requestAnimationFrame` tick, and provides a [`TimerHandle`] through
//! context for the display and the layout.

use cubeccino_core::{
    CubeId, Penalty, Puzzle, RawTime, ScrambleText, SessionId, Solve, SolveId, SolveResult,
    TimingSource, UtcMillis,
};
use cubeccino_timer::{MonotonicMillis, Timer, TimerConfig, TimerEvent, TimerPhase, TimerView};
use dioxus::document;
use dioxus::logger::tracing::warn;
use dioxus::prelude::{
    Callback, Memo, ReadableExt, Signal, WritableExt, use_callback, use_context_provider, use_memo,
    use_resource, use_signal,
};

use super::input::{RawTimerInput, use_timer_input};

/// Resolves, in the webview, with `performance.now()` floored to whole
/// milliseconds at the next animation frame.
///
/// It returns a value because the web evaluator treats a script that returns
/// nothing as a failed one.
const FRAME_SCRIPT: &str = "return await new Promise(resolve => \
                            requestAnimationFrame(() => resolve(Math.floor(performance.now()))));";

/// A solve the timer has just finished, before it is paired with the context
/// it was timed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FinishedSolve {
    /// The measured time, before the penalty.
    pub raw_time: RawTime,
    /// The inspection penalty, or [`Penalty::None`] without inspection.
    pub penalty: Penalty,
    /// The adapter that started the solve.
    pub source: TimingSource,
    /// The wall clock at the press that stopped the solve.
    pub recorded_at: UtcMillis,
}

/// What a solve is recorded against: everything about it the timer does not
/// know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SolveContext {
    /// The puzzle being solved.
    pub puzzle: Puzzle,
    /// The session the solve belongs to.
    pub session_id: SessionId,
    /// The scramble the solve started from.
    pub scramble: ScrambleText,
    /// The cube used, `None` when none is selected.
    pub cube_id: Option<CubeId>,
}

/// Builds the [`Solve`] for a finished timer run in `context`.
///
/// The identifier is a parameter so tests are deterministic; production passes
/// [`SolveId::generate`].
#[must_use]
pub fn build_solve(finished: FinishedSolve, context: SolveContext, id: SolveId) -> Solve {
    Solve {
        id,
        session_id: context.session_id,
        puzzle: context.puzzle,
        cube_id: context.cube_id,
        scramble: context.scramble,
        raw_time: finished.raw_time,
        penalty: finished.penalty,
        timing_source: finished.source,
        recorded_at: finished.recorded_at,
        comment: None,
    }
}

/// Whether the display needs a fresh time on every animation frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ticking {
    /// Nothing on screen changes with time alone.
    AtRest,
    /// The time, the inspection countdown or the hold-to-ready threshold
    /// moves with the clock, so the display needs every frame.
    EveryFrame,
}

/// Whether a solve is in progress, for suppressing the rest of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerActivity {
    /// No solve is in progress: the page is usable.
    AtRest,
    /// Inspecting, holding, ready or running: the page must not take focus or
    /// pointer actions.
    Active,
}

/// The timer state machine plus what the app needs to turn its events into
/// solves and to show the last result.
#[derive(Clone, Debug)]
pub struct TimerController {
    timer: Timer,
    /// The adapter of the release that started the running solve.
    started_by: Option<TimingSource>,
    /// The penalised result of the last finished solve, shown at rest.
    last: Option<SolveResult>,
    /// A configuration set while a solve was in progress, applied as soon as
    /// the timer is at rest again.
    pending: Option<TimerConfig>,
}

impl TimerController {
    /// Creates an idle controller.
    #[must_use]
    pub const fn new(config: TimerConfig) -> Self {
        Self {
            timer: Timer::new(config),
            started_by: None,
            last: None,
            pending: None,
        }
    }

    /// Whether the timer has nothing in progress: idle, or stopped with the
    /// solve already reported. Neither phase depends on the clock, so any
    /// reading will do.
    fn at_rest(&self) -> bool {
        matches!(
            self.timer.view(MonotonicMillis::new(0)).phase,
            TimerPhase::Idle | TimerPhase::Stopped
        )
    }

    /// Changes the timer's configuration.
    ///
    /// At rest it takes effect at once, with a fresh timer; the last result
    /// is kept. A solve in progress, inspection or a hold is never disturbed:
    /// the new configuration waits and is applied by [`TimerController::handle`]
    /// as soon as an input brings the timer back to rest. A later call replaces
    /// a waiting one.
    pub fn set_config(&mut self, config: TimerConfig) {
        self.pending = Some(config);
        self.apply_pending();
    }

    /// Applies a waiting configuration if the timer is at rest.
    fn apply_pending(&mut self) {
        if !self.at_rest() {
            return;
        }
        if let Some(config) = self.pending.take() {
            self.timer = Timer::new(config);
            self.started_by = None;
        }
    }

    /// Feeds one raw input to the timer. Returns the solve it finished, if any.
    ///
    /// The solve's source is the adapter whose release started it; the stop
    /// press's adapter stands in only if no start was recorded. Its
    /// `recorded_at` is the wall clock of the stop press. A discarded solve
    /// clears the result being shown. A configuration that is waiting for the
    /// timer to be at rest is applied once the input leaves it there.
    pub fn handle(&mut self, input: RawTimerInput) -> Option<FinishedSolve> {
        let finished = self.apply_event(input);
        self.apply_pending();
        finished
    }

    /// Feeds `input` to the timer and turns the event it causes into a
    /// finished solve, if it finished one.
    fn apply_event(&mut self, input: RawTimerInput) -> Option<FinishedSolve> {
        match self.timer.handle(input.kind, input.at)? {
            TimerEvent::SolveStarted => {
                self.started_by = Some(input.source);
                None
            }
            TimerEvent::SolveFinished { raw_time, penalty } => {
                self.last = Some(SolveResult::from_raw(raw_time, penalty));
                Some(FinishedSolve {
                    raw_time,
                    penalty,
                    source: self.started_by.take().unwrap_or(input.source),
                    recorded_at: input.wall_clock,
                })
            }
            TimerEvent::Discarded => {
                self.started_by = None;
                self.last = None;
                None
            }
            TimerEvent::InspectionStarted => None,
        }
    }

    /// A snapshot of the timer at `now`, for display.
    #[must_use]
    pub fn view(&self, now: MonotonicMillis) -> TimerView {
        self.timer.view(now)
    }

    /// The penalised result of the last finished solve, `None` before the
    /// first one and after a discard.
    #[must_use]
    pub const fn last_result(&self) -> Option<SolveResult> {
        self.last
    }

    /// Whether the display needs every animation frame at `now`.
    ///
    /// Holding counts: it turns into ready by time alone, with no input.
    #[must_use]
    pub fn ticking(&self, now: MonotonicMillis) -> Ticking {
        match self.view(now).phase {
            TimerPhase::Inspecting
            | TimerPhase::Holding
            | TimerPhase::Ready
            | TimerPhase::Running => Ticking::EveryFrame,
            TimerPhase::Idle | TimerPhase::Stopped => Ticking::AtRest,
        }
    }

    /// Whether a solve is in progress at `now`.
    #[must_use]
    pub fn activity(&self, now: MonotonicMillis) -> TimerActivity {
        match self.view(now).phase {
            TimerPhase::Inspecting
            | TimerPhase::Holding
            | TimerPhase::Ready
            | TimerPhase::Running => TimerActivity::Active,
            TimerPhase::Idle | TimerPhase::Stopped => TimerActivity::AtRest,
        }
    }
}

/// Moves `now` forward to `reading`, never back.
///
/// A frame reading can reach the app after a later input's timestamp, and the
/// display must not step backwards.
fn advance(now: &mut Signal<MonotonicMillis>, reading: MonotonicMillis) {
    let latest = (*now.peek()).max(reading);
    if latest != *now.peek() {
        now.set(latest);
    }
}

/// The timer's reactive state, shared through context.
#[derive(Clone, Copy)]
pub struct TimerHandle {
    controller: Signal<TimerController>,
    /// The latest tick or input timestamp.
    now: Signal<MonotonicMillis>,
}

impl TimerHandle {
    /// The timer's snapshot at the latest tick. Subscribes the caller to both
    /// the controller and the clock.
    #[must_use]
    pub fn view(self) -> TimerView {
        self.controller.read().view(*self.now.read())
    }

    /// The last finished solve's penalised result. Subscribes the caller.
    #[must_use]
    pub fn last_result(self) -> Option<SolveResult> {
        self.controller.read().last_result()
    }

    /// Whether a solve is in progress. Subscribes the caller.
    #[must_use]
    pub fn activity(self) -> TimerActivity {
        self.controller.read().activity(*self.now.read())
    }

    /// Changes the timer's configuration; see [`TimerController::set_config`]
    /// for when it takes effect.
    pub fn set_config(self, config: TimerConfig) {
        let mut controller = self.controller;
        controller.write().set_config(config);
    }
}

/// Creates the timer controller, feeds it the keyboard and touch input, ticks
/// it while it is active, and provides the [`TimerHandle`] through context.
///
/// `on_finish` is called once per finished solve, in order.
pub fn use_timer_controller(on_finish: Callback<FinishedSolve>) -> TimerHandle {
    let controller = use_signal(|| TimerController::new(TimerConfig::default()));
    let now = use_signal(|| MonotonicMillis::new(0));
    let handle = TimerHandle { controller, now };

    let on_input = use_callback(move |input: RawTimerInput| {
        let (mut controller, mut now) = (controller, now);
        advance(&mut now, input.at);
        // The write guard is a temporary of this statement, so it is released
        // before `on_finish` runs.
        let finished = controller.write().handle(input);
        if let Some(finished) = finished {
            on_finish.call(finished);
        }
    });
    use_timer_input(on_input);
    use_frame_ticks(handle);

    use_context_provider(|| handle);
    handle
}

/// Keeps `handle`'s clock moving, one animation frame at a time, for as long
/// as the controller asks for frames.
///
/// A resource does this because it restarts, cancelling the previous run,
/// whenever a signal it reads changes. It reads only a memo of [`Ticking`],
/// which changes at most when the timer enters or leaves a phase that needs
/// frames, so each such change cancels any running loop and starts at most one
/// new one. Entering [`Ticking::AtRest`] therefore stops the loop at once, and
/// two loops can never run together.
///
/// Without a document, such as a headless test, the frame script fails: the
/// loop logs once and ends rather than spinning.
fn use_frame_ticks(handle: TimerHandle) {
    let ticking: Memo<Ticking> =
        use_memo(move || handle.controller.read().ticking(*handle.now.read()));
    // The resource's value is unused: it exists for its restart behaviour.
    let _loop = use_resource(move || async move {
        // Every read while the future is polled subscribes the resource, so
        // this is the only one; everything else peeks or only writes.
        if ticking() == Ticking::AtRest {
            return;
        }
        let mut now = handle.now;
        while *ticking.peek() == Ticking::EveryFrame {
            match document::eval(FRAME_SCRIPT).join::<u64>().await {
                Ok(reading) => advance(&mut now, MonotonicMillis::new(reading)),
                Err(error) => {
                    warn!("timer frame ticks are unavailable: {error}");
                    break;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use cubeccino_core::Solve;
    use cubeccino_timer::{InspectionMode, TimerInput};
    use dioxus::prelude::*;

    use super::*;

    const THRESHOLD_MS: u64 = 300;

    fn at(millis: u64) -> MonotonicMillis {
        MonotonicMillis::new(millis)
    }

    /// An input whose wall clock is `1_000_000 + t`, so a test can tell which
    /// input a wall clock came from.
    fn input(kind: TimerInput, source: TimingSource, t: u64) -> RawTimerInput {
        RawTimerInput {
            kind,
            source,
            at: at(t),
            wall_clock: UtcMillis::from_millis(
                1_000_000 + i64::try_from(t).expect("test times fit i64"),
            ),
        }
    }

    fn press(source: TimingSource, t: u64) -> RawTimerInput {
        input(TimerInput::Press, source, t)
    }

    fn release(source: TimingSource, t: u64) -> RawTimerInput {
        input(TimerInput::Release, source, t)
    }

    fn cancel(t: u64) -> RawTimerInput {
        input(TimerInput::Cancel, TimingSource::Keyboard, t)
    }

    fn controller() -> TimerController {
        TimerController::new(TimerConfig::default())
    }

    fn wca_controller() -> TimerController {
        TimerController::new(TimerConfig {
            hold_threshold_ms: 300,
            inspection: InspectionMode::Wca,
        })
    }

    /// Holds and releases the keyboard trigger so the solve starts at
    /// `start`.
    fn start_solve(controller: &mut TimerController, source: TimingSource, start: u64) {
        assert_eq!(controller.handle(press(source, start - THRESHOLD_MS)), None);
        assert_eq!(controller.handle(release(source, start)), None);
    }

    fn raw(millis: u32) -> RawTime {
        RawTime::from_millis(millis).unwrap()
    }

    #[test]
    fn stopping_a_solve_yields_the_time_between_start_release_and_stop_press() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let finished = controller
            .handle(press(TimingSource::Keyboard, 15_250))
            .expect("the stop press finishes the solve");
        assert_eq!(finished.raw_time, raw(10_250));
        assert_eq!(finished.penalty, Penalty::None);
    }

    #[test]
    fn the_solve_is_stamped_with_the_stop_inputs_wall_clock() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let finished = controller
            .handle(press(TimingSource::Keyboard, 15_250))
            .unwrap();
        assert_eq!(finished.recorded_at, UtcMillis::from_millis(1_015_250));
    }

    #[test]
    fn the_solve_keeps_the_source_of_the_input_that_started_it() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let finished = controller
            .handle(press(TimingSource::Touch, 15_250))
            .unwrap();
        assert_eq!(finished.source, TimingSource::Keyboard);

        // The stop press's own release returns the timer to idle.
        assert_eq!(
            controller.handle(release(TimingSource::Touch, 16_000)),
            None
        );
        start_solve(&mut controller, TimingSource::Touch, 20_000);
        let finished = controller
            .handle(press(TimingSource::Keyboard, 21_000))
            .unwrap();
        assert_eq!(finished.source, TimingSource::Touch);
    }

    #[test]
    fn the_last_result_is_the_penalised_result_of_the_finished_solve() {
        let mut controller = controller();
        assert_eq!(controller.last_result(), None);
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let _ = controller.handle(press(TimingSource::Keyboard, 15_250));
        assert_eq!(
            controller.last_result(),
            Some(SolveResult::Time(raw(10_250).as_solve_time()))
        );
    }

    /// WCA Regulation A4d1: starting at 15 seconds or later, but before 17,
    /// takes a `+2`.
    #[test]
    fn starting_between_fifteen_and_seventeen_seconds_of_inspection_is_plus_two() {
        let mut controller = wca_controller();
        let _ = controller.handle(press(TimingSource::Keyboard, 900));
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 1_000)),
            None
        );
        // Inspection started at 1 000; the solve starts at 16 300, 15.3 s in.
        let _ = controller.handle(press(TimingSource::Keyboard, 16_000));
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 16_300)),
            None
        );
        let finished = controller
            .handle(press(TimingSource::Keyboard, 26_300))
            .unwrap();
        assert_eq!(finished.raw_time, raw(10_000));
        assert_eq!(finished.penalty, Penalty::PlusTwo);
        assert_eq!(
            controller.last_result(),
            Some(SolveResult::Time(raw(12_000).as_solve_time()))
        );
    }

    /// WCA Regulation A4d2: starting at 17 seconds or later is a DNF, and the
    /// measured time is kept.
    #[test]
    fn starting_after_seventeen_seconds_of_inspection_is_a_dnf_that_keeps_the_raw_time() {
        let mut controller = wca_controller();
        let _ = controller.handle(press(TimingSource::Keyboard, 900));
        let _ = controller.handle(release(TimingSource::Keyboard, 1_000));
        // The solve starts at 18 800, 17.8 s into inspection.
        let _ = controller.handle(press(TimingSource::Keyboard, 18_500));
        let _ = controller.handle(release(TimingSource::Keyboard, 18_800));
        let finished = controller
            .handle(press(TimingSource::Keyboard, 28_800))
            .unwrap();
        assert_eq!(finished.raw_time, raw(10_000));
        assert_eq!(finished.penalty, Penalty::Dnf);
        assert_eq!(controller.last_result(), Some(SolveResult::Dnf));
    }

    #[test]
    fn cancelling_a_running_solve_clears_the_last_result_and_finishes_nothing() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let _ = controller.handle(press(TimingSource::Keyboard, 6_000));
        assert!(controller.last_result().is_some());
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 6_100)),
            None
        );

        start_solve(&mut controller, TimingSource::Keyboard, 10_000);
        assert_eq!(controller.handle(cancel(11_000)), None);
        assert_eq!(controller.last_result(), None);
        assert_eq!(
            controller.view(at(11_000)).phase,
            TimerPhase::Idle,
            "a cancel returns the timer to idle"
        );
    }

    #[test]
    fn a_cancelled_solve_does_not_lend_its_source_to_the_next_one() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Touch, 5_000);
        let _ = controller.handle(cancel(6_000));
        start_solve(&mut controller, TimingSource::Keyboard, 10_000);
        let finished = controller
            .handle(press(TimingSource::Touch, 11_000))
            .unwrap();
        assert_eq!(finished.source, TimingSource::Keyboard);
    }

    #[test]
    fn releasing_before_the_hold_threshold_starts_nothing() {
        let mut controller = controller();
        assert_eq!(
            controller.handle(press(TimingSource::Keyboard, 1_000)),
            None
        );
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 1_000 + THRESHOLD_MS - 1)),
            None
        );
        assert_eq!(controller.view(at(2_000)).phase, TimerPhase::Idle);
        assert_eq!(controller.last_result(), None);
    }

    /// The phases at which ticking and activity are decided, each reached by
    /// real inputs.
    fn controller_in(phase: TimerPhase) -> (TimerController, MonotonicMillis) {
        let mut controller = controller();
        let now = match phase {
            TimerPhase::Idle => 0,
            TimerPhase::Holding => {
                let _ = controller.handle(press(TimingSource::Keyboard, 1_000));
                1_100
            }
            TimerPhase::Ready => {
                let _ = controller.handle(press(TimingSource::Keyboard, 1_000));
                1_000 + THRESHOLD_MS
            }
            TimerPhase::Running => {
                start_solve(&mut controller, TimingSource::Keyboard, 5_000);
                6_000
            }
            TimerPhase::Stopped => {
                start_solve(&mut controller, TimingSource::Keyboard, 5_000);
                let _ = controller.handle(press(TimingSource::Keyboard, 6_000));
                6_000
            }
            TimerPhase::Inspecting => {
                controller = wca_controller();
                let _ = controller.handle(press(TimingSource::Keyboard, 900));
                let _ = controller.handle(release(TimingSource::Keyboard, 1_000));
                2_000
            }
        };
        assert_eq!(controller.view(at(now)).phase, phase);
        (controller, at(now))
    }

    #[test]
    fn frames_are_needed_exactly_while_inspecting_holding_ready_or_running() {
        let expected = [
            (TimerPhase::Idle, Ticking::AtRest),
            (TimerPhase::Holding, Ticking::EveryFrame),
            (TimerPhase::Ready, Ticking::EveryFrame),
            (TimerPhase::Running, Ticking::EveryFrame),
            (TimerPhase::Stopped, Ticking::AtRest),
            (TimerPhase::Inspecting, Ticking::EveryFrame),
        ];
        for (phase, ticking) in expected {
            let (controller, now) = controller_in(phase);
            assert_eq!(controller.ticking(now), ticking, "{phase:?}");
        }
    }

    #[test]
    fn the_page_is_active_exactly_while_inspecting_holding_ready_or_running() {
        let expected = [
            (TimerPhase::Idle, TimerActivity::AtRest),
            (TimerPhase::Holding, TimerActivity::Active),
            (TimerPhase::Ready, TimerActivity::Active),
            (TimerPhase::Running, TimerActivity::Active),
            (TimerPhase::Stopped, TimerActivity::AtRest),
            (TimerPhase::Inspecting, TimerActivity::Active),
        ];
        for (phase, activity) in expected {
            let (controller, now) = controller_in(phase);
            assert_eq!(controller.activity(now), activity, "{phase:?}");
        }
    }

    #[test]
    fn holding_turns_ready_with_time_alone_so_it_needs_frames() {
        let (controller, _) = controller_in(TimerPhase::Holding);
        assert_eq!(
            controller.view(at(1_000 + THRESHOLD_MS)).phase,
            TimerPhase::Ready
        );
        assert_eq!(controller.ticking(at(1_100)), Ticking::EveryFrame);
    }

    fn wca() -> TimerConfig {
        TimerConfig {
            hold_threshold_ms: TimerConfig::DEFAULT_HOLD_THRESHOLD_MS,
            inspection: InspectionMode::Wca,
        }
    }

    #[test]
    fn an_idle_config_change_applies_at_once() {
        let mut controller = controller();
        controller.set_config(wca());
        // With inspection on, a press and release from idle starts inspection.
        assert_eq!(
            controller.handle(press(TimingSource::Keyboard, 1_000)),
            None
        );
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 1_100)),
            None
        );
        assert_eq!(controller.view(at(2_000)).phase, TimerPhase::Inspecting);
    }

    #[test]
    fn without_the_change_the_same_inputs_hold_and_start_no_inspection() {
        let mut controller = controller();
        let _ = controller.handle(press(TimingSource::Keyboard, 1_000));
        let _ = controller.handle(release(TimingSource::Keyboard, 1_100));
        assert_eq!(controller.view(at(2_000)).phase, TimerPhase::Idle);
    }

    #[test]
    fn a_change_keeps_the_last_result() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let _ = controller.handle(press(TimingSource::Keyboard, 6_000));
        let shown = controller.last_result();
        assert!(shown.is_some());
        // The timer is stopped, which is at rest.
        controller.set_config(wca());
        assert_eq!(controller.last_result(), shown);
        assert_eq!(controller.view(at(7_000)).phase, TimerPhase::Idle);
    }

    #[test]
    fn a_new_hold_threshold_applies_at_once_when_idle() {
        let mut controller = controller();
        controller.set_config(TimerConfig {
            hold_threshold_ms: 1_000,
            inspection: InspectionMode::Off,
        });
        let _ = controller.handle(press(TimingSource::Keyboard, 1_000));
        assert_eq!(controller.view(at(1_300)).phase, TimerPhase::Holding);
        assert_eq!(controller.view(at(2_000)).phase, TimerPhase::Ready);
    }

    #[test]
    fn a_change_while_running_waits_for_the_stop_and_the_solve_finishes_under_the_old_config() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        controller.set_config(wca());
        assert_eq!(
            controller.view(at(8_000)).phase,
            TimerPhase::Running,
            "the running solve is not disturbed"
        );

        let finished = controller
            .handle(press(TimingSource::Keyboard, 15_250))
            .expect("the stop press finishes the solve");
        assert_eq!(finished.raw_time, raw(10_250));
        assert_eq!(finished.penalty, Penalty::None, "no inspection ran");

        // The waiting config is in force now: inspection starts.
        let _ = controller.handle(release(TimingSource::Keyboard, 15_400));
        let _ = controller.handle(press(TimingSource::Keyboard, 16_000));
        let _ = controller.handle(release(TimingSource::Keyboard, 16_100));
        assert_eq!(controller.view(at(17_000)).phase, TimerPhase::Inspecting);
    }

    #[test]
    fn a_change_while_inspecting_applies_after_the_attempt_is_cancelled() {
        let mut controller = wca_controller();
        let _ = controller.handle(press(TimingSource::Keyboard, 900));
        let _ = controller.handle(release(TimingSource::Keyboard, 1_000));
        controller.set_config(controller_config_off());
        assert_eq!(controller.view(at(2_000)).phase, TimerPhase::Inspecting);

        assert_eq!(controller.handle(cancel(3_000)), None);
        // Inspection is off now: a press holds straight away.
        let _ = controller.handle(press(TimingSource::Keyboard, 4_000));
        assert_eq!(controller.view(at(4_100)).phase, TimerPhase::Holding);
    }

    fn controller_config_off() -> TimerConfig {
        TimerConfig::default()
    }

    #[test]
    fn a_change_while_holding_applies_when_the_hold_is_released_early() {
        let mut controller = controller();
        let _ = controller.handle(press(TimingSource::Keyboard, 1_000));
        controller.set_config(wca());
        assert_eq!(controller.view(at(1_100)).phase, TimerPhase::Holding);
        let _ = controller.handle(release(TimingSource::Keyboard, 1_100));
        assert_eq!(controller.view(at(1_200)).phase, TimerPhase::Idle);
        // Now inspection is on.
        let _ = controller.handle(press(TimingSource::Keyboard, 2_000));
        let _ = controller.handle(release(TimingSource::Keyboard, 2_100));
        assert_eq!(controller.view(at(2_200)).phase, TimerPhase::Inspecting);
    }

    #[test]
    fn a_later_change_replaces_a_waiting_one() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        controller.set_config(wca());
        controller.set_config(TimerConfig::default());
        let _ = controller.handle(press(TimingSource::Keyboard, 6_000));
        // The last config, inspection off, is the one in force.
        let _ = controller.handle(release(TimingSource::Keyboard, 6_100));
        let _ = controller.handle(press(TimingSource::Keyboard, 7_000));
        assert_eq!(controller.view(at(7_100)).phase, TimerPhase::Holding);
    }

    #[test]
    fn the_handle_applies_a_config_to_the_controller_it_owns() {
        let probe = HandleProbe::default();
        let mut dom = VirtualDom::new(ControllerHarness).with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let handle = probe.0.get().expect("the harness stores its handle");

        dom.in_runtime(|| {
            handle.set_config(wca());
            let mut controller = handle.controller;
            let _ = controller
                .write()
                .handle(press(TimingSource::Keyboard, 1_000));
            let _ = controller
                .write()
                .handle(release(TimingSource::Keyboard, 1_100));
        });
        assert_eq!(
            dom.in_runtime(|| handle.controller.peek().view(at(2_000)).phase),
            TimerPhase::Inspecting
        );
    }

    #[test]
    fn build_solve_copies_every_field() {
        let finished = FinishedSolve {
            raw_time: raw(9_870),
            penalty: Penalty::PlusTwo,
            source: TimingSource::Touch,
            recorded_at: UtcMillis::from_millis(1_764_374_400_000),
        };
        let context = SolveContext {
            puzzle: Puzzle::Cube3x3,
            session_id: SessionId::generate(),
            scramble: ScrambleText::new("R U R' U'").unwrap(),
            cube_id: Some(CubeId::generate()),
        };
        let id = SolveId::generate();

        let solve = build_solve(finished, context.clone(), id);

        let Solve {
            id: solve_id,
            session_id,
            puzzle,
            cube_id,
            scramble,
            raw_time,
            penalty,
            timing_source,
            recorded_at,
            comment,
        } = solve;
        assert_eq!(solve_id, id);
        assert_eq!(session_id, context.session_id);
        assert_eq!(puzzle, context.puzzle);
        assert_eq!(cube_id, context.cube_id);
        assert_eq!(scramble, context.scramble);
        assert_eq!(raw_time, finished.raw_time);
        assert_eq!(penalty, finished.penalty);
        assert_eq!(timing_source, finished.source);
        assert_eq!(recorded_at, finished.recorded_at);
        assert_eq!(comment, None);
    }

    #[test]
    fn build_solve_without_a_cube_records_none() {
        let finished = FinishedSolve {
            raw_time: raw(1_000),
            penalty: Penalty::None,
            source: TimingSource::Keyboard,
            recorded_at: UtcMillis::from_millis(0),
        };
        let context = SolveContext {
            puzzle: Puzzle::Cube2x2,
            session_id: SessionId::generate(),
            scramble: ScrambleText::new("R U").unwrap(),
            cube_id: None,
        };
        assert_eq!(
            build_solve(finished, context, SolveId::generate()).cube_id,
            None
        );
    }

    /// The signals a harness component creates, handed back to the test.
    #[derive(Clone, Default)]
    struct HandleProbe(Rc<Cell<Option<TimerHandle>>>);

    /// A root component that runs only the frame ticks, over a timer that is
    /// already running.
    #[component]
    fn TickHarness() -> Element {
        let controller = use_signal(|| {
            let mut controller = controller();
            start_solve(&mut controller, TimingSource::Keyboard, 5_000);
            controller
        });
        let now = use_signal(|| at(6_000));
        let handle = TimerHandle { controller, now };
        use_context::<HandleProbe>().0.set(Some(handle));
        use_frame_ticks(handle);
        rsx! {}
    }

    fn settle(dom: &mut VirtualDom) {
        for _ in 0..8 {
            dom.render_immediate_to_vec();
        }
    }

    #[test]
    fn the_frame_loop_ends_without_a_document_instead_of_spinning() {
        let probe = HandleProbe::default();
        let mut dom = VirtualDom::new(TickHarness).with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);

        let handle = probe.0.get().expect("the harness stores its handle");
        assert_eq!(
            dom.in_runtime(|| handle.view().phase),
            TimerPhase::Running,
            "the timer is still running; only its ticks are unavailable"
        );
        assert_eq!(
            dom.in_runtime(|| *handle.now.peek()),
            at(6_000),
            "no frame reading arrived, so the clock did not move"
        );
    }

    /// A root component that runs the whole controller hook.
    #[component]
    fn ControllerHarness() -> Element {
        let on_finish = use_callback(|_: FinishedSolve| {});
        let handle = use_timer_controller(on_finish);
        use_context::<HandleProbe>().0.set(Some(handle));
        rsx! {}
    }

    #[test]
    fn the_controller_hook_starts_idle_and_provides_its_handle() {
        let probe = HandleProbe::default();
        let mut dom = VirtualDom::new(ControllerHarness).with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);

        let handle = probe.0.get().expect("the harness stores its handle");
        dom.in_runtime(|| {
            assert_eq!(handle.view().phase, TimerPhase::Idle);
            assert_eq!(handle.activity(), TimerActivity::AtRest);
            assert_eq!(handle.last_result(), None);
        });
    }
}
