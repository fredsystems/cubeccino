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

use std::borrow::Cow;

use cubeccino_core::{
    CubeId, Penalty, Puzzle, RawTime, ScrambleText, SessionId, Solve, SolveId, SolveResult,
    TimingSource, UtcMillis,
};
use cubeccino_timer::{
    MonotonicMillis, Timer, TimerConfig, TimerEvent, TimerInput, TimerPhase, TimerView,
};
use dioxus::document::{self, EvalError};
use dioxus::logger::tracing::warn;
use dioxus::prelude::{
    Callback, Memo, ReadableExt, Signal, WritableExt, use_callback, use_context_provider, use_memo,
    use_resource, use_signal,
};

use super::input::{EdgeOrigin, PressModifiers, RawTimerInput, use_timer_input};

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

/// The last finished solve, as the display shows it at rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastSolve {
    /// The result with its penalty applied.
    pub result: SolveResult,
    /// The penalty that was applied, so the display can label a `+2` or a DNF
    /// for as long as the result is shown.
    pub penalty: Penalty,
}

/// What the controller reports to the app for an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControllerEvent {
    /// An attempt began: inspection started, or the solve started with no
    /// inspection before it. Exactly one per attempt, so the app can capture
    /// the scramble the attempt is solved from.
    AttemptStarted,
    /// A solve finished and can be recorded.
    Finished(FinishedSolve),
}

impl ControllerEvent {
    /// The solve, if this is [`ControllerEvent::Finished`].
    #[cfg(test)]
    const fn finished(self) -> Option<FinishedSolve> {
        match self {
            Self::Finished(finished) => Some(finished),
            Self::AttemptStarted => None,
        }
    }
}

/// Whether the attempt's start has been announced yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Attempt {
    /// No attempt is in progress, or its start has not been announced.
    NotAnnounced,
    /// Inspection started and was announced; the solve that follows is the
    /// same attempt.
    Announced,
}

/// The last edge the controller saw, from any adapter: a press or a release
/// (a cancel counts as a release).
///
/// It is not whether something is physically held. The keyboard and a finger
/// share it, so a press from one and a release from the other leave it as the
/// later edge says. That is safe because it only ever delays a configuration
/// change: [`TimerController::at_rest`] also needs the timer to be `Idle` or
/// `Stopped`, so a stale `Down` merely keeps a change waiting, and a stray
/// release in `Idle` is ignored by the timer and puts it back to `Up`.
///
/// It also says whose press is down, which is what lets an abandoned trigger
/// be told from one that merely shared the adapter: only the adapter whose
/// press the timer accepted can have it abandoned. A press the timer ignores
/// (a finger on a timer a key is already holding) takes no ownership, so the
/// key's hold stays the key's: see [`TimerController::takes_press`].
///
/// The shim abandons every trigger it was watching together, one message each,
/// when the window loses focus, so the order of those messages does not matter:
/// the owner's cancels the hold, and the others find nothing of theirs to end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trigger {
    /// Nothing is pressed.
    Up,
    /// A press of this adapter has been accepted and its release has not
    /// arrived.
    Down(TimingSource),
}

/// The timer state machine plus what the app needs to turn its events into
/// solves and to show the last result.
#[derive(Clone, Debug)]
pub struct TimerController {
    timer: Timer,
    /// The configuration `timer` was built with.
    config: TimerConfig,
    /// The adapter of the release that started the running solve.
    started_by: Option<TimingSource>,
    /// The last finished solve, shown at rest.
    last: Option<LastSolve>,
    /// A configuration set while the timer was busy, applied as soon as it is
    /// at rest again.
    pending: Option<TimerConfig>,
    attempt: Attempt,
    trigger: Trigger,
    /// The adapter of a press with a modifier held that was dropped, whose
    /// release (or cancel) is still to come and is dropped with it.
    dropped_press: Option<TimingSource>,
}

impl TimerController {
    /// Creates an idle controller.
    #[must_use]
    pub const fn new(config: TimerConfig) -> Self {
        Self {
            timer: Timer::new(config),
            config,
            started_by: None,
            last: None,
            pending: None,
            attempt: Attempt::NotAnnounced,
            trigger: Trigger::Up,
            dropped_press: None,
        }
    }

    /// Whether the timer has nothing in progress: idle or stopped, and no
    /// press waiting for its release.
    ///
    /// The press that is outstanding in `Idle` with inspection on is the one
    /// whose release starts inspection, and one outstanding after a stop is
    /// the stop press; replacing the timer under either would swallow the
    /// release. Neither phase depends on the clock, so any reading will do.
    fn at_rest(&self) -> bool {
        self.trigger == Trigger::Up
            && matches!(
                self.timer.view(MonotonicMillis::new(0)).phase,
                TimerPhase::Idle | TimerPhase::Stopped
            )
    }

    /// Whether the timer takes a press at `at`, as opposed to ignoring it.
    ///
    /// The timer takes a press from `Idle`, from inspection and while running;
    /// it ignores one while a hold is under way (a second trigger cannot
    /// restart it) and once a solve has stopped. Its `Idle` view also covers
    /// the state that follows a press when inspection is on, where the press
    /// is down and a second one is ignored: that is when [`Trigger`] is still
    /// `Down`. This is the same as the timer having answered with an event or
    /// moved to another phase, except that the move into that state shows no
    /// change in the view.
    fn takes_press(&self, at: MonotonicMillis) -> bool {
        match self.timer.view(at).phase {
            TimerPhase::Idle => self.trigger == Trigger::Up,
            TimerPhase::Inspecting | TimerPhase::Running => true,
            TimerPhase::Holding | TimerPhase::Ready | TimerPhase::Stopped => false,
        }
    }

    /// Changes the timer's configuration.
    ///
    /// A configuration equal to the one in force changes nothing, and drops a
    /// different one that was waiting. Otherwise, at rest, it takes effect at
    /// once with a fresh timer, keeping the last result. A solve, inspection,
    /// a hold or an outstanding press is never disturbed: the new
    /// configuration waits and is applied by [`TimerController::handle`] as
    /// soon as an input brings the timer back to rest. A later call replaces a
    /// waiting one.
    pub fn set_config(&mut self, config: TimerConfig) {
        if config == self.config {
            self.pending = None;
            return;
        }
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
            self.config = config;
            self.started_by = None;
            self.attempt = Attempt::NotAnnounced;
        }
    }

    /// Feeds one raw input to the timer. Returns what the app should react to,
    /// if anything.
    ///
    /// A press with [`PressModifiers::Held`] reaches the timer only while a
    /// solve is running, where it stops the solve like any press; in every
    /// other phase it is ignored.
    ///
    /// [`ControllerEvent::AttemptStarted`] is returned once per attempt: when
    /// inspection starts, or when the solve starts if no inspection came
    /// first. [`ControllerEvent::Finished`] carries the solve; its source is
    /// the adapter whose release started it (the stop press's adapter stands
    /// in only if no start was recorded) and its `recorded_at` is the wall
    /// clock of the stop press. A discarded solve clears the result being
    /// shown. A configuration that is waiting for the timer to be at rest is
    /// applied once the input leaves it there.
    pub fn handle(&mut self, input: RawTimerInput) -> Option<ControllerEvent> {
        let event = self.apply_event(input);
        self.apply_pending();
        event
    }

    /// Feeds `input` to the timer and turns the event it causes into a
    /// controller event, if it causes one.
    fn apply_event(&mut self, input: RawTimerInput) -> Option<ControllerEvent> {
        // A trigger the shim gave up: its release can no longer be seen.
        // That ends something only if the timer took a press from this
        // adapter and has not seen it released; otherwise the adapter had
        // nothing the timer is waiting on (a key dropped below, say), and a
        // solve that something else started must not be cancelled for it.
        // Either way the shim no longer owes the dropped press's release.
        if input.origin == EdgeOrigin::Abandoned {
            if self.dropped_press == Some(input.source) {
                self.dropped_press = None;
            }
            if self.trigger != Trigger::Down(input.source) {
                return None;
            }
        }
        // A press with a modifier held is the page's or the system's, not a
        // trigger, except that it stops a solve in progress: the shim cannot
        // know the phase, so the decision is made here. Anywhere else it is
        // dropped whole, as if it had not been forwarded, so Shift+Space never
        // starts a hold or inspection.
        //
        // Its release is dropped with it. Left alone it would reach the timer
        // as any release, and a release is only ignored when nothing is held:
        // with a finger holding the timer at ready, a keyboard release would
        // start the solve. The adapter is remembered, so a release from the
        // same adapter is the dropped press's own, whenever it comes: an
        // Escape between the two reaches the timer, being the user's, but does
        // not end the key's hold, so the release is still owed.
        if input.kind == TimerInput::Press
            && input.modifiers == PressModifiers::Held
            && self.timer.view(input.at).phase != TimerPhase::Running
        {
            self.dropped_press = Some(input.source);
            return None;
        }
        match (input.kind, self.dropped_press) {
            (TimerInput::Release, Some(source)) if source == input.source => {
                self.dropped_press = None;
                return None;
            }
            // A press the adapter did forward means the dropped one's release
            // never came: the mark is spent, and the press is the timer's.
            (TimerInput::Press, Some(source)) if source == input.source => {
                self.dropped_press = None;
            }
            _ => {}
        }
        self.trigger = match input.kind {
            TimerInput::Press if self.takes_press(input.at) => Trigger::Down(input.source),
            TimerInput::Press => self.trigger,
            TimerInput::Release | TimerInput::Cancel => Trigger::Up,
        };
        match self.timer.handle(input.kind, input.at)? {
            TimerEvent::InspectionStarted => {
                self.attempt = Attempt::Announced;
                Some(ControllerEvent::AttemptStarted)
            }
            TimerEvent::SolveStarted => {
                self.started_by = Some(input.source);
                match std::mem::replace(&mut self.attempt, Attempt::Announced) {
                    Attempt::NotAnnounced => Some(ControllerEvent::AttemptStarted),
                    Attempt::Announced => None,
                }
            }
            TimerEvent::SolveFinished { raw_time, penalty } => {
                self.attempt = Attempt::NotAnnounced;
                self.last = Some(LastSolve {
                    result: SolveResult::from_raw(raw_time, penalty),
                    penalty,
                });
                Some(ControllerEvent::Finished(FinishedSolve {
                    raw_time,
                    penalty,
                    source: self.started_by.take().unwrap_or(input.source),
                    recorded_at: input.wall_clock,
                }))
            }
            TimerEvent::Discarded => {
                self.attempt = Attempt::NotAnnounced;
                self.started_by = None;
                self.last = None;
                None
            }
        }
    }

    /// A snapshot of the timer at `now`, for display.
    #[must_use]
    pub fn view(&self, now: MonotonicMillis) -> TimerView {
        self.timer.view(now)
    }

    /// The last finished solve with its penalty, `None` before the first one
    /// and after a discard.
    #[must_use]
    pub const fn last_solve(&self) -> Option<LastSolve> {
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
    /// Whether a solve is in progress. A memo, so a reader is only woken when
    /// it changes, not on every tick of `now`.
    activity: Memo<TimerActivity>,
}

impl TimerHandle {
    /// The timer's snapshot at the latest tick. Subscribes the caller to both
    /// the controller and the clock.
    #[must_use]
    pub fn view(self) -> TimerView {
        self.controller.read().view(*self.now.read())
    }

    /// The last finished solve. Subscribes the caller to the controller.
    #[must_use]
    pub fn last_solve(self) -> Option<LastSolve> {
        self.controller.read().last_solve()
    }

    /// Whether a solve is in progress. Subscribes the caller to a memo that
    /// changes only when the timer enters or leaves activity, not on every
    /// tick, so a component that reads only this does not redraw per frame.
    #[must_use]
    pub fn activity(self) -> TimerActivity {
        *self.activity.read()
    }

    /// Changes the timer's configuration; see [`TimerController::set_config`]
    /// for when it takes effect.
    pub fn set_config(self, config: TimerConfig) {
        let mut controller = self.controller;
        controller.write().set_config(config);
    }

    /// Feeds an input as the shim would, without calling any callback, so a
    /// test can drive the timer.
    #[cfg(test)]
    pub fn handle_input(self, input: RawTimerInput) -> Option<ControllerEvent> {
        let (mut controller, mut now) = (self.controller, self.now);
        advance(&mut now, input.at);
        controller.write().handle(input)
    }
}

/// Builds the [`TimerHandle`] over a controller and a clock, with its
/// activity memo.
fn use_timer_handle(
    controller: Signal<TimerController>,
    now: Signal<MonotonicMillis>,
) -> TimerHandle {
    let activity = use_memo(move || controller.read().activity(*now.read()));
    TimerHandle {
        controller,
        now,
        activity,
    }
}

/// Creates the timer controller, feeds it the keyboard and touch input, ticks
/// it while it is active, and provides the [`TimerHandle`] through context.
///
/// `on_start` is called once per attempt when it begins, and `on_finish` once
/// per finished solve, both in order.
pub fn use_timer_controller(
    on_start: Callback<()>,
    on_finish: Callback<FinishedSolve>,
) -> TimerHandle {
    let controller = use_signal(|| TimerController::new(TimerConfig::default()));
    let now = use_signal(|| MonotonicMillis::new(0));
    let handle = use_timer_handle(controller, now);

    let on_input = use_callback(move |input: RawTimerInput| {
        let (mut controller, mut now) = (controller, now);
        advance(&mut now, input.at);
        // The write guard is a temporary of this statement, so it is released
        // before a callback runs.
        let event = controller.write().handle(input);
        match event {
            Some(ControllerEvent::AttemptStarted) => on_start.call(()),
            Some(ControllerEvent::Finished(finished)) => on_finish.call(finished),
            None => {}
        }
    });
    use_timer_input(on_input);
    use_frame_ticks(handle);

    use_context_provider(|| handle);
    handle
}

/// How many frame readings in a row may fail before the ticks slow down.
///
/// One failure can be a hiccup in the webview, so it is retried at once.
const MAX_CONSECUTIVE_FRAME_FAILURES: u32 = 3;

/// How long, in milliseconds, a slowed-down attempt waits before it reads the
/// clock.
///
/// While readings keep failing the timer is still running, so the display
/// keeps trying, but not every frame: a quarter of a second is quick enough to
/// pick the clock up again soon after the evaluator recovers, and slow enough
/// that a failing evaluator is not asked sixty times a second. The wait is part
/// of the attempt's own script, so it passes whether or not the attempt works.
const SLOW_FRAME_RETRY_MS: u32 = 250;

/// How many communication failures in a row end the ticks even though each
/// could be a hiccup.
///
/// A broken evaluator can fail at once, every time, and a retry loop that
/// never waits would then keep the page from drawing. This is far beyond a
/// recovery worth waiting for (at a quarter of a second each, if every attempt
/// waited, it is over half an hour) and a few thousand instant failures cost
/// next to nothing.
const GIVE_UP_AFTER_FAILURES: u32 = 10_000;

/// What a failed frame reading says about the evaluator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FailureKind {
    /// There is no evaluator to ask: no document at all, whose evaluator is
    /// never usable, or an evaluation that has already finished.
    NoEvaluator,
    /// A failure that may pass: a problem communicating with the page.
    Transient,
    /// A failure that the fixed frame script would meet every time, so
    /// retrying cannot help: the script is not valid JavaScript, or its result
    /// cannot be read as a number.
    Permanent,
}

/// Classifies a failed frame reading.
///
/// Every [`EvalError`] of dioxus-document 0.7.10 is accounted for:
///
/// - `Unsupported` and `Finished` mean there is no evaluator. A missing
///   document gives `Finished`, not `Unsupported`, even though its evaluator
///   reports the latter: `NoOpDocument::eval` drops the box that holds its
///   evaluator before it returns, so `Eval::join` finds it gone
///   (`dioxus-document-0.7.10/src/document.rs` and `eval.rs`).
/// - `InvalidJs` and `Serialization` are permanent: the script is a fixed
///   string and its reply a plain number, so what failed once fails every
///   time.
/// - `Communication` is the one that may pass.
///
/// The enum is `#[non_exhaustive]`, so the compiler requires a wildcard arm,
/// and clippy rejects a separate arm with the same result. The wildcard
/// therefore carries `InvalidJs` and `Serialization` together with any variant
/// a later version adds, and a test pins both known ones: a failure not known
/// to pass is not retried.
const fn failure_kind(error: &EvalError) -> FailureKind {
    match error {
        EvalError::Unsupported | EvalError::Finished => FailureKind::NoEvaluator,
        EvalError::Communication(_) => FailureKind::Transient,
        // `InvalidJs` and `Serialization`, and any variant added later.
        _ => FailureKind::Permanent,
    }
}

/// What the frame ticks do after a failed reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameTicks {
    /// Try the next frame at once.
    Retry,
    /// Keep trying, but wait [`SLOW_FRAME_RETRY_MS`] before each attempt.
    RetrySlowly,
    /// Stop ticking.
    GiveUp,
}

/// What to do after `consecutive` failed frame readings in a row, the last of
/// the given `kind`.
const fn after_frame_failure(consecutive: u32, kind: FailureKind) -> FrameTicks {
    match kind {
        FailureKind::NoEvaluator | FailureKind::Permanent => FrameTicks::GiveUp,
        FailureKind::Transient if consecutive >= GIVE_UP_AFTER_FAILURES => FrameTicks::GiveUp,
        FailureKind::Transient if consecutive >= MAX_CONSECUTIVE_FRAME_FAILURES => {
            FrameTicks::RetrySlowly
        }
        FailureKind::Transient => FrameTicks::Retry,
    }
}

/// How often the frame ticks try to read the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FramePace {
    /// At the next animation frame.
    EveryFrame,
    /// After [`SLOW_FRAME_RETRY_MS`], while readings keep failing.
    Slowly,
}

/// The script for an attempt at `pace`.
///
/// A slowed-down attempt waits in its own script, then reports the clock.
fn frame_script(pace: FramePace) -> Cow<'static, str> {
    match pace {
        FramePace::EveryFrame => Cow::Borrowed(FRAME_SCRIPT),
        FramePace::Slowly => Cow::Owned(format!(
            "return await new Promise(resolve => \
             setTimeout(() => resolve(Math.floor(performance.now())), {SLOW_FRAME_RETRY_MS}));"
        )),
    }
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
/// A failed reading is logged and retried at once; after
/// [`MAX_CONSECUTIVE_FRAME_FAILURES`] in a row, attempts are slowed to one per
/// [`SLOW_FRAME_RETRY_MS`] for as long as the timer is active, so the display
/// picks the clock up again if the evaluator recovers mid-solve. The loop ends
/// where there is no evaluator at all, such as a headless test, and at
/// [`GIVE_UP_AFTER_FAILURES`] as a last resort.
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
        let mut failures = 0_u32;
        let mut pace = FramePace::EveryFrame;
        while *ticking.peek() == Ticking::EveryFrame {
            match document::eval(&frame_script(pace)).join::<u64>().await {
                Ok(reading) => {
                    failures = 0;
                    pace = FramePace::EveryFrame;
                    advance(&mut now, MonotonicMillis::new(reading));
                }
                Err(error) => {
                    failures = failures.saturating_add(1);
                    let next = after_frame_failure(failures, failure_kind(&error));
                    // Logged when it starts, when it slows down and when it
                    // ends, not at every retry.
                    if failures == 1
                        || failures == MAX_CONSECUTIVE_FRAME_FAILURES
                        || next == FrameTicks::GiveUp
                    {
                        warn!("timer frame reading failed ({failures} in a row): {error}");
                    }
                    match next {
                        FrameTicks::Retry => pace = FramePace::EveryFrame,
                        FrameTicks::RetrySlowly => pace = FramePace::Slowly,
                        FrameTicks::GiveUp => break,
                    }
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
            modifiers: PressModifiers::None,
            origin: EdgeOrigin::Observed,
        }
    }

    /// A keyboard press with a modifier held: Shift+Space, say.
    fn modified_press(t: u64) -> RawTimerInput {
        RawTimerInput {
            modifiers: PressModifiers::Held,
            ..press(TimingSource::Keyboard, t)
        }
    }

    /// The shim giving up the trigger of `source`: the window lost focus.
    fn abandon(source: TimingSource, t: u64) -> RawTimerInput {
        RawTimerInput {
            origin: EdgeOrigin::Abandoned,
            ..input(TimerInput::Cancel, source, t)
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
        assert_eq!(
            controller.handle(release(source, start)),
            Some(ControllerEvent::AttemptStarted),
            "a solve with no inspection starts its attempt at the release"
        );
    }

    /// The result of the last finished solve.
    fn last_result(controller: &TimerController) -> Option<SolveResult> {
        controller.last_solve().map(|last| last.result)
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
            .and_then(ControllerEvent::finished)
            .expect("the stop press finishes the solve");
        assert_eq!(finished.raw_time, raw(10_250));
        assert_eq!(finished.penalty, Penalty::None);
    }

    #[test]
    fn a_press_with_a_modifier_stops_a_running_solve() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let finished = controller
            .handle(modified_press(15_250))
            .and_then(ControllerEvent::finished)
            .expect("Shift+Space stops the solve");
        assert_eq!(finished.raw_time, raw(10_250));
        // Its release is the normal way back to rest.
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 15_400)),
            None
        );
        assert_eq!(
            controller.view(at(15_500)).phase,
            TimerPhase::Idle,
            "the release after a stop ends in Idle as usual"
        );
    }

    #[test]
    fn a_press_with_a_modifier_in_idle_starts_nothing() {
        for mut controller in [controller(), wca_controller()] {
            assert_eq!(controller.handle(modified_press(1_000)), None);
            assert_eq!(controller.view(at(1_000)).phase, TimerPhase::Idle);
            // Held as long as you like, then released: still nothing.
            assert_eq!(
                controller.handle(release(TimingSource::Keyboard, 2_000)),
                None
            );
            assert_eq!(controller.view(at(2_000)).phase, TimerPhase::Idle);
            assert!(controller.at_rest(), "no press is left outstanding");
        }
    }

    #[test]
    fn a_press_with_a_modifier_during_inspection_starts_nothing() {
        let mut controller = wca_controller();
        let started = events(
            &mut controller,
            &[
                press(TimingSource::Keyboard, 1_000),
                release(TimingSource::Keyboard, 1_050),
            ],
        );
        assert_eq!(attempt_started(&started), 1, "inspection is under way");
        assert_eq!(controller.view(at(2_000)).phase, TimerPhase::Inspecting);

        assert_eq!(controller.handle(modified_press(2_000)), None);
        assert_eq!(
            controller.view(at(2_100)).phase,
            TimerPhase::Inspecting,
            "no hold began"
        );
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 2_500)),
            None
        );
        assert_eq!(controller.view(at(2_600)).phase, TimerPhase::Inspecting);
    }

    /// A touch hold carried to ready: pressed, then held past the threshold.
    fn touch_held_to_ready() -> TimerController {
        let mut controller = controller();
        assert_eq!(controller.handle(press(TimingSource::Touch, 1_000)), None);
        assert_eq!(controller.view(at(1_400)).phase, TimerPhase::Ready);
        controller
    }

    #[test]
    fn the_release_of_a_dropped_modified_press_does_not_start_a_solve_held_by_a_finger() {
        let mut controller = touch_held_to_ready();
        assert_eq!(controller.handle(modified_press(1_500)), None);
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 1_600)),
            None,
            "the keyboard release belongs to the dropped press"
        );
        assert_eq!(controller.view(at(1_650)).phase, TimerPhase::Ready);

        let started = controller.handle(release(TimingSource::Touch, 1_700));
        assert_eq!(started, Some(ControllerEvent::AttemptStarted));
        assert_eq!(controller.view(at(1_800)).phase, TimerPhase::Running);
    }

    #[test]
    fn an_escape_from_the_adapter_of_the_dropped_press_reaches_the_timer() {
        let mut controller = touch_held_to_ready();
        let _ = controller.handle(modified_press(1_500));
        // Escape, the user's cancel, reaches the timer and ends the hold.
        assert_eq!(controller.handle(cancel(1_550)), None);
        assert_eq!(controller.view(at(1_600)).phase, TimerPhase::Idle);
        // Nothing is held now, so a later touch release starts nothing.
        assert_eq!(controller.handle(release(TimingSource::Touch, 1_700)), None);
        assert_eq!(controller.view(at(1_800)).phase, TimerPhase::Idle);
    }

    #[test]
    fn escape_while_the_modified_space_is_down_cancels_and_the_space_release_starts_nothing() {
        let mut controller = touch_held_to_ready();
        let _ = controller.handle(modified_press(1_500));
        // Escape is a keyboard cancel and spends the dropped press's mark.
        assert_eq!(controller.handle(cancel(1_550)), None);
        assert_eq!(controller.view(at(1_600)).phase, TimerPhase::Idle);
        // The Space release that follows reaches the timer, which is idle.
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 1_700)),
            None
        );
        assert_eq!(controller.view(at(1_800)).phase, TimerPhase::Idle);
    }

    #[test]
    fn escape_leaves_the_dropped_space_release_owed_so_it_cannot_start_a_later_touch_hold() {
        let mut controller = controller();
        assert_eq!(controller.handle(modified_press(1_000)), None);
        // Escape while Space is still down: the timer gets it (and has
        // nothing to cancel), but the key's release is still to come.
        assert_eq!(controller.handle(cancel(1_100)), None);
        // A finger holds the timer to ready.
        assert_eq!(controller.handle(press(TimingSource::Touch, 2_000)), None);
        assert_eq!(controller.view(at(2_400)).phase, TimerPhase::Ready);
        // The Space release arrives: it is the dropped press's, not the hold's.
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 2_500)),
            None
        );
        assert_eq!(controller.view(at(2_550)).phase, TimerPhase::Ready);
        // The finger's release starts the solve, and the source is the touch.
        assert_eq!(
            controller.handle(release(TimingSource::Touch, 2_600)),
            Some(ControllerEvent::AttemptStarted)
        );
        let finished = controller
            .handle(press(TimingSource::Touch, 3_000))
            .and_then(ControllerEvent::finished)
            .expect("the stop press finishes the solve");
        assert_eq!(finished.source, TimingSource::Touch);
    }

    #[test]
    fn an_abandoned_modified_space_does_not_cancel_a_solve_a_finger_started() {
        let mut controller = controller();
        // Shift+Space at rest: dropped, but the shim still tracks the key.
        assert_eq!(controller.handle(modified_press(1_000)), None);
        // A touch hold and release start a solve.
        let _ = controller.handle(press(TimingSource::Touch, 2_000));
        assert_eq!(
            controller.handle(release(TimingSource::Touch, 2_500)),
            Some(ControllerEvent::AttemptStarted)
        );
        assert_eq!(controller.view(at(2_600)).phase, TimerPhase::Running);

        // The window loses focus: the shim abandons the key it was tracking.
        assert_eq!(
            controller.handle(abandon(TimingSource::Keyboard, 3_000)),
            None
        );
        assert_eq!(
            controller.view(at(3_100)).phase,
            TimerPhase::Running,
            "the solve is still going"
        );
        let finished = controller
            .handle(press(TimingSource::Touch, 4_000))
            .and_then(ControllerEvent::finished)
            .expect("it can still be stopped");
        assert_eq!(finished.raw_time, raw(1_500));
    }

    #[test]
    fn an_abandoned_keyboard_hold_cancels_it() {
        let mut controller = controller();
        let _ = controller.handle(press(TimingSource::Keyboard, 1_000));
        assert_eq!(controller.view(at(1_400)).phase, TimerPhase::Ready);
        assert_eq!(
            controller.handle(abandon(TimingSource::Keyboard, 1_500)),
            None
        );
        assert_eq!(controller.view(at(1_600)).phase, TimerPhase::Idle);
        // A release from elsewhere afterwards starts nothing.
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 1_700)),
            None
        );
        assert_eq!(controller.view(at(1_800)).phase, TimerPhase::Idle);
    }

    #[test]
    fn an_abandoned_touch_hold_cancels_it() {
        let mut controller = touch_held_to_ready();
        assert_eq!(controller.handle(abandon(TimingSource::Touch, 1_500)), None);
        assert_eq!(controller.view(at(1_600)).phase, TimerPhase::Idle);
        assert_eq!(controller.handle(release(TimingSource::Touch, 1_700)), None);
        assert_eq!(controller.view(at(1_800)).phase, TimerPhase::Idle);
    }

    #[test]
    fn a_press_the_timer_ignores_takes_no_ownership_of_the_hold() {
        // Space held to ready.
        let mut controller = controller();
        let _ = controller.handle(press(TimingSource::Keyboard, 1_000));
        assert_eq!(controller.view(at(1_400)).phase, TimerPhase::Ready);
        // A finger lands on the timer meanwhile: the timer ignores it.
        assert_eq!(controller.handle(press(TimingSource::Touch, 1_500)), None);
        assert_eq!(controller.view(at(1_550)).phase, TimerPhase::Ready);

        // The finger's trigger is abandoned: it owns nothing, so the key's
        // hold is left alone.
        assert_eq!(controller.handle(abandon(TimingSource::Touch, 1_600)), None);
        assert_eq!(controller.view(at(1_650)).phase, TimerPhase::Ready);
        // The key's is abandoned: that one ends the hold.
        assert_eq!(
            controller.handle(abandon(TimingSource::Keyboard, 1_700)),
            None
        );
        assert_eq!(controller.view(at(1_750)).phase, TimerPhase::Idle);
    }

    #[test]
    fn with_inspection_on_a_second_press_while_the_first_is_down_is_ignored_too() {
        let mut controller = wca_controller();
        let _ = controller.handle(press(TimingSource::Keyboard, 1_000));
        // The timer shows `Idle` but has taken the press; a finger is ignored.
        assert_eq!(controller.handle(press(TimingSource::Touch, 1_100)), None);
        assert_eq!(controller.handle(abandon(TimingSource::Touch, 1_200)), None);
        // The key's release still starts inspection, so the hold was the key's
        // until it ended.
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 1_300)),
            Some(ControllerEvent::AttemptStarted)
        );
    }

    #[test]
    fn a_press_the_timer_takes_does_own_the_hold_in_every_phase_that_takes_one() {
        // From idle.
        let mut controller = controller();
        let _ = controller.handle(press(TimingSource::Touch, 1_000));
        assert_eq!(controller.handle(abandon(TimingSource::Touch, 1_100)), None);
        assert_eq!(controller.view(at(1_150)).phase, TimerPhase::Idle);
        // From inspection.
        let mut controller = wca_controller();
        let _ = controller.handle(press(TimingSource::Keyboard, 1_000));
        let _ = controller.handle(release(TimingSource::Keyboard, 1_050));
        let _ = controller.handle(press(TimingSource::Touch, 2_000));
        assert_eq!(controller.view(at(2_100)).phase, TimerPhase::Holding);
        assert_eq!(controller.handle(abandon(TimingSource::Touch, 2_200)), None);
        assert_eq!(
            controller.view(at(2_300)).phase,
            TimerPhase::Idle,
            "a hold under inspection abandoned discards the attempt"
        );
        // From a running solve: the stop press is down until it is released.
        let mut controller = self::controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let _ = controller.handle(press(TimingSource::Touch, 6_000));
        assert_eq!(controller.view(at(6_100)).phase, TimerPhase::Stopped);
        assert_eq!(controller.handle(abandon(TimingSource::Touch, 6_200)), None);
        assert!(controller.at_rest(), "the abandoned stop press is released");
    }

    #[test]
    fn an_abandon_from_the_other_adapter_leaves_a_hold_alone() {
        let mut controller = touch_held_to_ready();
        assert_eq!(
            controller.handle(abandon(TimingSource::Keyboard, 1_500)),
            None
        );
        assert_eq!(controller.view(at(1_600)).phase, TimerPhase::Ready);
        assert_eq!(
            controller.handle(release(TimingSource::Touch, 1_700)),
            Some(ControllerEvent::AttemptStarted)
        );
    }

    #[test]
    fn blur_abandons_both_triggers_and_only_the_one_the_timer_took_cancels() {
        // A finger holds to ready while the dropped Shift+Space is still down.
        let mut controller = touch_held_to_ready();
        let _ = controller.handle(modified_press(1_500));
        // The shim sends one abandon for each trigger it was tracking.
        assert_eq!(
            controller.handle(abandon(TimingSource::Keyboard, 1_600)),
            None
        );
        assert_eq!(
            controller.view(at(1_650)).phase,
            TimerPhase::Ready,
            "the key had nothing the timer was waiting on"
        );
        assert_eq!(controller.handle(abandon(TimingSource::Touch, 1_600)), None);
        assert_eq!(controller.view(at(1_700)).phase, TimerPhase::Idle);
    }

    #[test]
    fn a_blur_after_a_dropped_press_leaves_the_timer_idle_and_the_keyboard_usable() {
        // A finger holds to ready while the dropped Shift+Space is still down.
        let mut controller = touch_held_to_ready();
        let _ = controller.handle(modified_press(1_500));
        // The shim abandons both triggers it was watching, the key first.
        assert_eq!(
            controller.handle(abandon(TimingSource::Keyboard, 1_600)),
            None
        );
        assert_eq!(controller.handle(abandon(TimingSource::Touch, 1_600)), None);
        assert_eq!(controller.view(at(1_700)).phase, TimerPhase::Idle);
        assert!(controller.at_rest());
        assert_eq!(
            controller.dropped_press, None,
            "the key is no longer tracked, so no release of it is owed"
        );

        // The shim forwards no release for either trigger now. A fresh key
        // press and release afterwards behave as ever: the abandon spent the
        // dropped press's debt, so nothing is swallowed.
        assert_eq!(
            controller.handle(press(TimingSource::Keyboard, 2_000)),
            None
        );
        assert_eq!(controller.view(at(2_000)).phase, TimerPhase::Holding);
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 2_500)),
            Some(ControllerEvent::AttemptStarted)
        );
        assert_eq!(controller.view(at(2_600)).phase, TimerPhase::Running);
    }

    #[test]
    fn only_the_adapter_of_the_dropped_press_is_dropped() {
        let mut controller = touch_held_to_ready();
        let _ = controller.handle(modified_press(1_500));
        // The finger's release is the other adapter's, not the dropped
        // press's: it starts the solve.
        assert_eq!(
            controller.handle(release(TimingSource::Touch, 1_600)),
            Some(ControllerEvent::AttemptStarted)
        );
        // The keyboard's own release still arrives, and is dropped.
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 1_700)),
            None
        );
        assert_eq!(controller.view(at(1_800)).phase, TimerPhase::Running);

        // Dropped once: the next keyboard hold is an ordinary one.
        let mut controller = self::controller();
        let _ = controller.handle(modified_press(1_000));
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 1_200)),
            None
        );
        let _ = controller.handle(press(TimingSource::Keyboard, 2_000));
        assert_eq!(controller.view(at(2_000)).phase, TimerPhase::Holding);
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 2_500)),
            Some(ControllerEvent::AttemptStarted)
        );
    }

    #[test]
    fn a_stale_dropped_mark_does_not_swallow_a_later_press_and_its_release() {
        let mut controller = controller();
        // The release of the dropped press never arrived.
        let _ = controller.handle(modified_press(1_000));
        let _ = controller.handle(press(TimingSource::Keyboard, 2_000));
        assert_eq!(controller.view(at(2_000)).phase, TimerPhase::Holding);
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 2_500)),
            Some(ControllerEvent::AttemptStarted),
            "an ordinary hold and release still starts the solve"
        );
    }

    #[test]
    fn a_press_with_a_modifier_after_a_stop_does_not_leave_the_stopped_phase() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let _ = controller.handle(press(TimingSource::Keyboard, 6_000));
        let _ = controller.handle(release(TimingSource::Keyboard, 6_100));
        let before = controller.view(at(7_000)).phase;
        assert_eq!(controller.handle(modified_press(7_000)), None);
        assert_eq!(controller.view(at(7_000)).phase, before);
    }

    #[test]
    fn the_solve_is_stamped_with_the_stop_inputs_wall_clock() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let finished = controller
            .handle(press(TimingSource::Keyboard, 15_250))
            .and_then(ControllerEvent::finished)
            .unwrap();
        assert_eq!(finished.recorded_at, UtcMillis::from_millis(1_015_250));
    }

    #[test]
    fn the_solve_keeps_the_source_of_the_input_that_started_it() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let finished = controller
            .handle(press(TimingSource::Touch, 15_250))
            .and_then(ControllerEvent::finished)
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
            .and_then(ControllerEvent::finished)
            .unwrap();
        assert_eq!(finished.source, TimingSource::Touch);
    }

    #[test]
    fn the_last_result_is_the_penalised_result_of_the_finished_solve() {
        let mut controller = controller();
        assert_eq!(last_result(&controller), None);
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let _ = controller.handle(press(TimingSource::Keyboard, 15_250));
        assert_eq!(
            last_result(&controller),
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
            Some(ControllerEvent::AttemptStarted)
        );
        // Inspection started at 1 000; the solve starts at 16 300, 15.3 s in.
        let _ = controller.handle(press(TimingSource::Keyboard, 16_000));
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 16_300)),
            None
        );
        let finished = controller
            .handle(press(TimingSource::Keyboard, 26_300))
            .and_then(ControllerEvent::finished)
            .unwrap();
        assert_eq!(finished.raw_time, raw(10_000));
        assert_eq!(finished.penalty, Penalty::PlusTwo);
        assert_eq!(
            last_result(&controller),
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
            .and_then(ControllerEvent::finished)
            .unwrap();
        assert_eq!(finished.raw_time, raw(10_000));
        assert_eq!(finished.penalty, Penalty::Dnf);
        assert_eq!(last_result(&controller), Some(SolveResult::Dnf));
    }

    #[test]
    fn cancelling_a_running_solve_clears_the_last_result_and_finishes_nothing() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let _ = controller.handle(press(TimingSource::Keyboard, 6_000));
        assert!(last_result(&controller).is_some());
        assert_eq!(
            controller.handle(release(TimingSource::Keyboard, 6_100)),
            None
        );

        start_solve(&mut controller, TimingSource::Keyboard, 10_000);
        assert_eq!(controller.handle(cancel(11_000)), None);
        assert_eq!(last_result(&controller), None);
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
            .and_then(ControllerEvent::finished)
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
        assert_eq!(last_result(&controller), None);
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
            Some(ControllerEvent::AttemptStarted)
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
        let _ = controller.handle(release(TimingSource::Keyboard, 6_100));
        let shown = last_result(&controller);
        assert!(shown.is_some());
        // The stop press has been released, so the timer is at rest.
        controller.set_config(wca());
        assert_eq!(last_result(&controller), shown);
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
            .and_then(ControllerEvent::finished)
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

    /// The events an attempt reports, from a press at `first` onwards.
    fn events(controller: &mut TimerController, inputs: &[RawTimerInput]) -> Vec<ControllerEvent> {
        inputs
            .iter()
            .filter_map(|input| controller.handle(*input))
            .collect()
    }

    fn attempt_started(events: &[ControllerEvent]) -> usize {
        events
            .iter()
            .filter(|event| **event == ControllerEvent::AttemptStarted)
            .count()
    }

    #[test]
    fn an_attempt_without_inspection_starts_once_at_the_release_that_starts_the_solve() {
        let mut controller = controller();
        let key = TimingSource::Keyboard;
        let seen = events(
            &mut controller,
            &[
                press(key, 1_000),
                release(key, 1_300),
                press(key, 6_000),
                release(key, 6_100),
            ],
        );
        assert_eq!(attempt_started(&seen), 1);
        assert!(matches!(
            seen.first(),
            Some(ControllerEvent::AttemptStarted)
        ));
        assert!(matches!(seen.get(1), Some(ControllerEvent::Finished(_))));
        assert_eq!(seen.len(), 2);
    }

    #[test]
    fn an_attempt_with_inspection_starts_once_at_the_inspection_not_again_at_the_solve() {
        let mut controller = wca_controller();
        let key = TimingSource::Keyboard;
        let seen = events(
            &mut controller,
            &[
                press(key, 900),
                release(key, 1_000),
                press(key, 5_000),
                release(key, 5_300),
                press(key, 15_000),
                release(key, 15_100),
            ],
        );
        assert_eq!(attempt_started(&seen), 1, "{seen:?}");
        assert!(matches!(
            seen.first(),
            Some(ControllerEvent::AttemptStarted)
        ));
        assert!(matches!(seen.last(), Some(ControllerEvent::Finished(_))));
    }

    #[test]
    fn each_attempt_starts_once_including_a_later_one() {
        for mut controller in [controller(), wca_controller()] {
            let key = TimingSource::Keyboard;
            let inspecting = controller.config.inspection == InspectionMode::Wca;
            let mut inputs = Vec::new();
            for base in [1_000_u64, 100_000] {
                if inspecting {
                    inputs.extend([
                        press(key, base),
                        release(key, base + 100),
                        press(key, base + 1_000),
                        release(key, base + 1_300),
                    ]);
                } else {
                    inputs.extend([press(key, base), release(key, base + 300)]);
                }
                inputs.extend([press(key, base + 9_000), release(key, base + 9_100)]);
            }
            let seen = events(&mut controller, &inputs);
            assert_eq!(attempt_started(&seen), 2, "{seen:?}");
        }
    }

    #[test]
    fn a_cancelled_attempt_is_followed_by_a_new_one_that_starts_again() {
        let mut controller = wca_controller();
        let key = TimingSource::Keyboard;
        let seen = events(
            &mut controller,
            &[
                press(key, 900),
                release(key, 1_000),
                cancel(3_000),
                press(key, 4_000),
                release(key, 4_100),
            ],
        );
        assert_eq!(attempt_started(&seen), 2, "{seen:?}");
    }

    #[test]
    fn a_hold_released_too_early_starts_no_attempt() {
        let mut controller = controller();
        let key = TimingSource::Keyboard;
        let seen = events(&mut controller, &[press(key, 1_000), release(key, 1_100)]);
        assert_eq!(seen, Vec::<ControllerEvent>::new());
    }

    #[test]
    fn the_last_solve_keeps_the_penalty_beside_the_result() {
        let mut controller = wca_controller();
        let key = TimingSource::Keyboard;
        // A start 15.3 s into inspection takes a +2, 17.8 s a DNF.
        for (start_offset, penalty) in [(15_300, Penalty::PlusTwo), (17_800, Penalty::Dnf)] {
            let base = 100_000;
            let _ = events(
                &mut controller,
                &[
                    press(key, base - 900),
                    release(key, base),
                    press(key, base + start_offset - 300),
                    release(key, base + start_offset),
                    press(key, base + start_offset + 10_000),
                    release(key, base + start_offset + 10_100),
                ],
            );
            let last = controller.last_solve().expect("a solve finished");
            assert_eq!(last.penalty, penalty);
            assert_eq!(
                last.result,
                SolveResult::from_raw(raw(10_000), penalty),
                "{penalty:?}"
            );
        }
    }

    #[test]
    fn a_discard_clears_the_last_penalty_with_the_result() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let _ = controller.handle(press(TimingSource::Keyboard, 6_000));
        assert!(controller.last_solve().is_some());
        let _ = controller.handle(release(TimingSource::Keyboard, 6_100));
        start_solve(&mut controller, TimingSource::Keyboard, 10_000);
        let _ = controller.handle(cancel(11_000));
        assert_eq!(controller.last_solve(), None);
    }

    #[test]
    fn an_unchanged_config_is_a_no_op_and_drops_a_waiting_change() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        controller.set_config(wca());
        // Back to the config in force: the waiting change is dropped.
        controller.set_config(TimerConfig::default());
        let _ = controller.handle(press(TimingSource::Keyboard, 6_000));
        let _ = controller.handle(release(TimingSource::Keyboard, 6_100));
        // Inspection is still off: a press holds straight away.
        let _ = controller.handle(press(TimingSource::Keyboard, 7_000));
        assert_eq!(controller.view(at(7_100)).phase, TimerPhase::Holding);
    }

    #[test]
    fn an_unchanged_config_leaves_nothing_waiting_and_a_changed_one_waits_while_busy() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        controller.set_config(TimerConfig::default());
        assert_eq!(controller.pending, None, "the config in force is no change");
        controller.set_config(wca());
        assert_eq!(controller.pending, Some(wca()), "a real change waits");
        controller.set_config(TimerConfig::default());
        assert_eq!(
            controller.pending, None,
            "going back drops the waiting change"
        );
    }

    #[test]
    fn an_unchanged_config_keeps_a_press_that_is_waiting_for_its_release() {
        let mut controller = wca_controller();
        let key = TimingSource::Keyboard;
        // With inspection on, this press is held in idle until its release.
        let _ = controller.handle(press(key, 900));
        controller.set_config(wca());
        let started = controller.handle(release(key, 1_000));
        assert_eq!(started, Some(ControllerEvent::AttemptStarted));
        assert_eq!(controller.view(at(2_000)).phase, TimerPhase::Inspecting);
    }

    #[test]
    fn a_change_between_the_inspection_press_and_its_release_still_starts_inspection() {
        let mut controller = wca_controller();
        let key = TimingSource::Keyboard;
        let _ = controller.handle(press(key, 900));
        // A different config arrives while the key is down.
        controller.set_config(TimerConfig::default());
        assert_eq!(
            controller.handle(release(key, 1_000)),
            Some(ControllerEvent::AttemptStarted),
            "the release still starts inspection"
        );
        assert_eq!(controller.view(at(2_000)).phase, TimerPhase::Inspecting);
        // The change applies once the attempt is over.
        let _ = controller.handle(cancel(3_000));
        let _ = controller.handle(press(key, 4_000));
        assert_eq!(controller.view(at(4_100)).phase, TimerPhase::Holding);
    }

    #[test]
    fn a_change_while_stopped_waits_for_the_stop_press_to_be_released() {
        let mut controller = controller();
        start_solve(&mut controller, TimingSource::Keyboard, 5_000);
        let _ = controller.handle(press(TimingSource::Keyboard, 6_000));
        controller.set_config(wca());
        assert_eq!(
            controller.view(at(6_100)).phase,
            TimerPhase::Stopped,
            "the stopped display stays while the key is still down"
        );
        let _ = controller.handle(release(TimingSource::Keyboard, 6_200));
        assert_eq!(controller.view(at(6_300)).phase, TimerPhase::Idle);
        // Inspection is on now.
        let _ = controller.handle(press(TimingSource::Keyboard, 7_000));
        let _ = controller.handle(release(TimingSource::Keyboard, 7_100));
        assert_eq!(controller.view(at(7_200)).phase, TimerPhase::Inspecting);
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
        let handle = use_timer_handle(controller, now);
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
        let on_start = use_callback(|()| {});
        let on_finish = use_callback(|_: FinishedSolve| {});
        let handle = use_timer_controller(on_start, on_finish);
        use_context::<HandleProbe>().0.set(Some(handle));
        rsx! {}
    }

    /// How many times [`ActivityHarness`] has rendered.
    #[derive(Clone, Default)]
    struct RenderCount(Rc<Cell<usize>>);

    /// A root component that reads only the activity, as the layout and the
    /// scramble bar do, and counts its renders.
    #[component]
    fn ActivityHarness() -> Element {
        let on_start = use_callback(|()| {});
        let on_finish = use_callback(|_: FinishedSolve| {});
        let handle = use_timer_controller(on_start, on_finish);
        use_context::<HandleProbe>().0.set(Some(handle));
        let renders = use_context::<RenderCount>().0;
        renders.set(renders.get() + 1);
        let _activity = handle.activity();
        rsx! {}
    }

    #[test]
    fn a_reader_of_the_activity_is_not_redrawn_by_ticks() {
        let probe = HandleProbe::default();
        let renders = RenderCount::default();
        let mut dom = VirtualDom::new(ActivityHarness)
            .with_root_context(probe.clone())
            .with_root_context(renders.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let handle = probe.0.get().expect("the harness stores its handle");

        // Holding is activity: the reader is woken once for the change.
        dom.in_runtime(|| {
            let _ = handle.handle_input(press(TimingSource::Keyboard, 1_000));
        });
        settle(&mut dom);
        assert_eq!(dom.in_runtime(|| handle.activity()), TimerActivity::Active);
        let after_the_change = renders.0.get();

        // Sixty frames go by with the timer active: the clock moves, the
        // activity does not, and the reader is not drawn again.
        for frame in 1..=60 {
            dom.in_runtime(|| {
                let mut now = handle.now;
                advance(&mut now, at(1_000 + frame * 16));
            });
            dom.render_immediate_to_vec();
        }
        assert_eq!(renders.0.get(), after_the_change);
        assert_eq!(dom.in_runtime(|| handle.activity()), TimerActivity::Active);
    }

    #[test]
    fn no_evaluator_ends_the_ticks_at_the_first_failure() {
        for consecutive in [1, 2, 50] {
            assert_eq!(
                after_frame_failure(consecutive, FailureKind::NoEvaluator),
                FrameTicks::GiveUp
            );
        }
    }

    #[test]
    fn a_missing_document_and_a_finished_evaluation_both_mean_no_evaluator() {
        // `NoOpDocument` gives `Finished`: it drops its evaluator before use.
        assert_eq!(
            failure_kind(&EvalError::Unsupported),
            FailureKind::NoEvaluator
        );
        assert_eq!(failure_kind(&EvalError::Finished), FailureKind::NoEvaluator);
    }

    #[test]
    fn only_a_communication_failure_is_transient() {
        assert_eq!(
            failure_kind(&EvalError::Communication("lost".to_owned())),
            FailureKind::Transient
        );
    }

    #[test]
    fn a_script_that_cannot_run_or_be_read_is_a_permanent_failure() {
        let bad_number = serde_json::from_str::<u64>("\"x\"").unwrap_err();
        for error in [
            EvalError::InvalidJs("oops".to_owned()),
            EvalError::Serialization(bad_number),
        ] {
            assert_eq!(failure_kind(&error), FailureKind::Permanent, "{error}");
        }
    }

    #[test]
    fn a_permanent_failure_ends_the_ticks_at_the_first_failure() {
        for consecutive in [1, 2, 50] {
            assert_eq!(
                after_frame_failure(consecutive, FailureKind::Permanent),
                FrameTicks::GiveUp
            );
        }
    }

    #[test]
    fn a_transient_failure_is_retried_at_once_then_slowly_and_not_given_up_on() {
        let transient = FailureKind::Transient;
        assert_eq!(after_frame_failure(1, transient), FrameTicks::Retry);
        assert_eq!(after_frame_failure(2, transient), FrameTicks::Retry);
        for consecutive in [
            MAX_CONSECUTIVE_FRAME_FAILURES,
            MAX_CONSECUTIVE_FRAME_FAILURES + 1,
            100,
            GIVE_UP_AFTER_FAILURES - 1,
        ] {
            assert_eq!(
                after_frame_failure(consecutive, transient),
                FrameTicks::RetrySlowly,
                "{consecutive} failures in a row"
            );
        }
    }

    #[test]
    fn a_transient_failure_that_never_passes_is_given_up_on_as_a_last_resort() {
        assert_eq!(
            after_frame_failure(GIVE_UP_AFTER_FAILURES, FailureKind::Transient),
            FrameTicks::GiveUp
        );
        assert_eq!(MAX_CONSECUTIVE_FRAME_FAILURES, 3);
        assert_eq!(SLOW_FRAME_RETRY_MS, 250);
    }

    #[test]
    fn the_slow_attempt_waits_in_its_own_script_before_reading_the_clock() {
        assert_eq!(
            frame_script(FramePace::Slowly),
            "return await new Promise(resolve => \
             setTimeout(() => resolve(Math.floor(performance.now())), 250));"
        );
        assert_eq!(frame_script(FramePace::EveryFrame), FRAME_SCRIPT);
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
            assert_eq!(handle.last_solve(), None);
        });
    }
}
