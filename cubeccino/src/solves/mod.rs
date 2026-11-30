// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The solve log as the app uses it: recording, persistence and statistics.
//!
//! [`store::SolveLog`] is the plain data and its mutations.
//! [`use_solve_log`] keeps one in a signal, loads it from local storage at
//! start and saves it after every change; [`SolveLogHandle`] is how components
//! edit it. [`list::SolveList`] and [`detail::SolveDetail`] show it, and
//! [`stats_panel::StatsPanel`] summarises it.
//!
//! Saving never overwrites stored solves the app could not read: see
//! [`SolveLogPhase`]. A save is a conditional write that succeeds only if
//! storage still holds the text this tab last read or wrote. That narrows the
//! window in which a stale tab overwrites another tab's solves, to the time a
//! write takes to reach the other tab's process, but does not close it:
//! `localStorage` is not atomic across tabs. Two tabs can both pass the check
//! before either write reaches the other; the later write then replaces the
//! earlier tab's solves in storage, and those solves survive only in the
//! earlier tab's memory, which goes read-only when the `storage` event for the
//! other tab's write arrives. The list says so if a write does not take: see
//! [`SaveStatus`].

pub mod detail;
pub mod list;
pub mod stats_panel;
pub mod store;

use cubeccino_core::{
    Penalty, Precision, Puzzle, ScrambleText, SessionId, Solve, SolveId, SolveResult,
};
use dioxus::document;
use dioxus::logger::tracing::{debug, warn};
use dioxus::prelude::{
    Callback, ReadableExt, Signal, WritableExt, spawn, use_callback, use_context,
    use_context_provider, use_drop, use_effect, use_hook, use_memo, use_signal,
};
use stats_panel::{Highlight, StatKey};
use store::{DeletedSolve, SolveLog, SolveLogError};

use crate::scramble::{ActivePuzzle, CurrentScramble};
use crate::settings::use_settings;
use crate::storage::{
    AfterFailure, ConditionalSave, Expected, LoadOutcome, LoadedText, LocalStore, SaveError,
    SaveFailure, SaveRequest, SaveStatus, StorageBackend, after_failed_write, begin_save,
    clear_stale_failure, js_string, storage_key,
};
use crate::timer::controller::{FinishedSolve, SolveContext, build_solve};

/// The name the solve log is saved under (`cubeccino.v1.solves`).
const SOLVES_STORAGE_NAME: &str = "solves";

/// Where the solve log is in its life with local storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolveLogPhase {
    /// The stored log is still being read. Solves recorded now are kept in
    /// memory and merged with it when it arrives; nothing is saved yet.
    Loading,
    /// The stored log was read, or there was none. Every change is saved.
    Ready,
    /// Solves work in memory but are never saved, for the given reason.
    ReadOnly(ReadOnlyReason),
}

/// Why the solve log is read-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadOnlyReason {
    /// Something is stored that could not be read. Writing would replace it,
    /// and it may be recoverable, with a log that lacks it.
    Unreadable,
    /// Another tab changed the stored log. This tab's copy is out of date, so
    /// saving it would erase that tab's solves. This tab's own solves since
    /// stay in memory. If the other tab's write replaced solves this tab had
    /// already saved (both passed the check before either write arrived), they
    /// survive only here, until the tab closes.
    ChangedElsewhere,
}

impl ReadOnlyReason {
    /// The one-line notice the list shows.
    #[must_use]
    pub const fn notice(self) -> &'static str {
        match self {
            Self::Unreadable => "Saved solves could not be read; new solves are not being saved.",
            Self::ChangedElsewhere => {
                "Solves were changed in another tab; new solves here are not being saved, \
                 and reloading to continue discards them."
            }
        }
    }
}

/// Whether the log should be written to storage now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolveSave {
    /// Leave storage as it is.
    Skip,
    /// Write the log.
    Save,
}

/// The solve log as storage is known to hold it: what the next save is
/// compared with and what it expects to find there.
#[derive(Clone, Debug, PartialEq)]
struct StoredLog {
    /// The decoded log, to tell whether the log in memory has changed.
    log: SolveLog,
    /// The exact stored text, or `None` when nothing is stored. A conditional
    /// write expects to find precisely this, so it is the text as read or as
    /// last written, never one encoded again from `log`.
    text: Option<String>,
    /// The text of a write of this tab that got no reply in time, which may
    /// have landed, until a write is confirmed; `None` when every write of
    /// this tab has been answered.
    ///
    /// While it is set, storage holds either `text` or this, and the next
    /// write goes ahead over either: a write of this tab that landed is not a
    /// conflict with another tab. Anything else stored is. Only the latest
    /// attempt is remembered, so if two unanswered writes of different
    /// snapshots follow each other, and the first landed while the second
    /// did not, the next write finds the first's text and reads it as a
    /// conflict.
    unconfirmed: Option<String>,
}

impl StoredLog {
    /// What a write over this baseline expects to find stored.
    fn expected(&self) -> Expected<'_> {
        Expected {
            confirmed: self.text.as_deref(),
            attempted: self.unconfirmed.as_deref(),
        }
    }

    /// This baseline after a write of `attempted` got no reply: the confirmed
    /// log and text stay, and the attempt is remembered as possibly stored.
    fn after_unanswered_write(self, attempted: String) -> Self {
        Self {
            unconfirmed: Some(attempted),
            ..self
        }
    }
}

/// Merges what storage held into `log` and says what phase follows.
///
/// Also returns the log as it is stored, if it is known: the baseline that
/// the next save is compared with, so loading alone writes nothing back.
fn apply_load(
    log: &mut SolveLog,
    loaded: LoadedText<SolveLog>,
) -> (SolveLogPhase, Option<StoredLog>) {
    match loaded.outcome {
        LoadOutcome::Loaded(stored) => {
            let baseline = StoredLog {
                log: stored.clone(),
                text: loaded.text,
                unconfirmed: None,
            };
            log.merge_loaded(stored);
            (SolveLogPhase::Ready, Some(baseline))
        }
        LoadOutcome::Absent => (
            SolveLogPhase::Ready,
            Some(StoredLog {
                log: SolveLog::default(),
                text: None,
                unconfirmed: None,
            }),
        ),
        LoadOutcome::Unreadable => (SolveLogPhase::ReadOnly(ReadOnlyReason::Unreadable), None),
    }
}

/// Whether the stored log changed while it was being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadWatch {
    /// No storage event has arrived since the read began.
    Quiet,
    /// Another tab changed the stored log after the read began, so what the
    /// read returns may already be out of date.
    ChangedDuringRead,
}

/// How many times the stored log is read before giving up on it standing
/// still.
const MAX_LOAD_ATTEMPTS: u32 = 3;

/// What to do with a read that has finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadStep {
    /// Merge it: nothing changed while it ran.
    Merge,
    /// Throw it away and read again.
    ReadAgain,
    /// The stored log keeps changing: stop trying to load it.
    GiveUp,
}

/// What to do with the read that was the `attempt`th (counting from 1), given
/// what was seen while it ran.
///
/// A read that overlapped a change is thrown away and not merged. What this
/// guarantees is that a stale read never becomes a write, not that none is
/// ever merged: a read whose `storage` event arrives only after its reply is
/// merged, and that event then makes the log read-only, while the conditional
/// write refuses the stale baseline in any case.
const fn after_read(attempt: u32, watch: LoadWatch) -> LoadStep {
    match watch {
        LoadWatch::Quiet => LoadStep::Merge,
        LoadWatch::ChangedDuringRead if attempt >= MAX_LOAD_ATTEMPTS => LoadStep::GiveUp,
        LoadWatch::ChangedDuringRead => LoadStep::ReadAgain,
    }
}

/// The phase after another tab changed the stored log.
///
/// A log that is being saved is no longer safe to save, so it goes read-only.
/// A log still loading keeps its phase: the change is remembered separately,
/// see [`watch_after_storage_event`]. One that is already read-only stays so,
/// with its own reason.
const fn phase_after_storage_event(phase: SolveLogPhase) -> SolveLogPhase {
    match phase {
        SolveLogPhase::Ready => SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere),
        SolveLogPhase::Loading | SolveLogPhase::ReadOnly(_) => phase,
    }
}

/// What a read in progress should remember after another tab changed the
/// stored log.
///
/// Only a log still loading has a read whose result the change makes stale.
const fn watch_after_storage_event(phase: SolveLogPhase, watch: LoadWatch) -> LoadWatch {
    match phase {
        SolveLogPhase::Loading => LoadWatch::ChangedDuringRead,
        SolveLogPhase::Ready | SolveLogPhase::ReadOnly(_) => watch,
    }
}

/// Handles a `storage` event for the solve log's key: stops saving, or marks
/// the read in progress as stale.
///
/// The receive loop of [`use_storage_listener`] calls this for every message.
fn storage_changed(mut phase: Signal<SolveLogPhase>, mut watch: Signal<LoadWatch>) {
    let current = *phase.peek();
    let next = phase_after_storage_event(current);
    if next != current {
        warn!("the saved solves were changed in another tab; this tab will not save");
        phase.set(next);
    }
    let seen = *watch.peek();
    let noted = watch_after_storage_event(current, seen);
    if noted != seen {
        debug!("the saved solves changed while they were being read");
        watch.set(noted);
    }
}

/// The script that reports `storage` events for `key`, until it is told to stop.
///
/// Following the input shim, it runs for as long as the component is mounted:
/// each event sends a message, and any message from Rust removes the listener
/// and ends it. Only the events of `localStorage` are heard, and only for
/// `key`, or for a `clear()` (key `null`), which removes it too. The key is
/// embedded as a JSON string, a valid JavaScript literal. The browser fires
/// the event in the other tabs only, never in the tab that wrote, so the app's
/// own saves do not trigger it.
fn storage_listener_script(key: &str) -> String {
    let key = js_string(key);
    format!(
        "const key = {key};\n\
         function onStorage(event) {{\n  \
           if (event.storageArea === window.localStorage\n      \
               && (event.key === null || event.key === key)) {{\n    \
             dioxus.send(\"changed\");\n  \
           }}\n\
         }}\n\
         window.addEventListener(\"storage\", onStorage);\n\
         await dioxus.recv();\n\
         window.removeEventListener(\"storage\", onStorage);\n\
         return null;"
    )
}

/// Listens for another tab changing the stored solve log, for as long as the
/// calling component is mounted, and goes read-only when it does, or, while
/// the log is loading, marks the read as stale.
///
/// Without a document, such as a headless test, the script fails: the loop
/// logs once and ends.
fn use_storage_listener(phase: Signal<SolveLogPhase>, watch: Signal<LoadWatch>) {
    let eval = use_hook(|| {
        let script = storage_listener_script(&storage_key(SOLVES_STORAGE_NAME));
        let eval = document::eval(&script);
        let mut messages = eval;
        spawn(async move {
            loop {
                match messages.recv::<serde_json::Value>().await {
                    Ok(_) => storage_changed(phase, watch),
                    Err(error) => {
                        warn!("cannot watch for changes from other tabs: {error}");
                        break;
                    }
                }
            }
        });
        eval
    });
    use_drop(move || {
        if let Err(error) = eval.send("stop") {
            debug!("the storage listener was already gone at unmount: {error}");
        }
    });
}

/// Whether to write `log`, given the phase and the log as last stored.
///
/// Only a [`SolveLogPhase::Ready`] log is written, and only when it differs
/// from what storage holds, or may differ: after a write got no reply storage
/// may hold that write, so even a log equal to the confirmed one is written
/// back, and the save is not done until that write is answered. Without a
/// known stored log there is nothing to compare a write against, so nothing is
/// written.
fn save_decision(phase: SolveLogPhase, log: &SolveLog, stored: Option<&StoredLog>) -> SolveSave {
    match (phase, stored) {
        (SolveLogPhase::Loading | SolveLogPhase::ReadOnly(_), _) | (SolveLogPhase::Ready, None) => {
            SolveSave::Skip
        }
        (SolveLogPhase::Ready, Some(stored))
            if stored.unconfirmed.is_none() && stored.log == *log =>
        {
            SolveSave::Skip
        }
        (SolveLogPhase::Ready, Some(_)) => SolveSave::Save,
    }
}

/// The signals a save of the solve log works on.
#[derive(Clone, Copy)]
struct LogSaveSignals {
    log: Signal<SolveLog>,
    phase: Signal<SolveLogPhase>,
    stored: Signal<Option<StoredLog>>,
    status: Signal<SaveStatus>,
}

/// Saves the log, one conditional write at a time, until storage holds it.
///
/// Each write expects storage to still hold the text this tab last read or
/// wrote. If it does not, another tab has written since: nothing is written,
/// and the log goes read-only with its solves kept in memory. The check is
/// not atomic across tabs, so it narrows the window for a lost race rather
/// than closing it, and a tab that loses one finds out from the `storage`
/// event, not from this loop: see [`StorageBackend::compare_and_set`]. A
/// failed write
/// leaves the baseline alone and ends in [`SaveStatus::Unsaved`]; it is not
/// retried here. After a confirmed write the log is looked at again, which is
/// where changes made during the write are coalesced into the next one.
#[expect(
    clippy::future_not_send,
    reason = "Dioxus runs futures on a single-threaded executor and `document::eval`'s \
              future is not `Send` on wasm32"
)]
async fn save_log_until_settled<B: StorageBackend + Clone>(
    store: LocalStore<B>,
    signals: LogSaveSignals,
) {
    let LogSaveSignals {
        log,
        mut phase,
        mut stored,
        mut status,
    } = signals;
    // The snapshot whose write was refused last, and why.
    let mut failed: Option<(SolveLog, SaveFailure)> = None;
    loop {
        let snapshot = log.peek().clone();
        let baseline = stored.peek().clone();
        let current_phase = *phase.peek();
        let wanted = (save_decision(current_phase, &snapshot, baseline.as_ref())
            == SolveSave::Save)
            .then_some(snapshot);
        if let Some((last, failure)) = &failed {
            match after_failed_write(last, wanted.as_ref()) {
                AfterFailure::Settled => {
                    status.set(SaveStatus::Saved);
                    return;
                }
                AfterFailure::GiveUp => {
                    status.set(SaveStatus::Unsaved(*failure));
                    return;
                }
                // The notice stays up while the newer snapshot is tried, as it
                // would for a retry the user asked for.
                AfterFailure::AttemptNewer => status.set(SaveStatus::Retrying(*failure)),
            }
        }
        let Some(snapshot) = wanted else {
            status.set(SaveStatus::Saved);
            return;
        };
        let expected = baseline
            .as_ref()
            .map(StoredLog::expected)
            .unwrap_or_default();
        match store
            .compare_and_save(SOLVES_STORAGE_NAME, expected, &snapshot)
            .await
        {
            Ok(ConditionalSave::Written(text)) => {
                failed = None;
                stored.set(Some(StoredLog {
                    log: snapshot,
                    text: Some(text),
                    unconfirmed: None,
                }));
            }
            Ok(ConditionalSave::Changed) => {
                warn!("the saved solves were changed in another tab; this tab will not save");
                let now = *phase.peek();
                let next = phase_after_storage_event(now);
                if next != now {
                    phase.set(next);
                }
                // No write is in flight and none failed, so the status is
                // `Saved`; the read-only phase is what says nothing more is
                // written, and the list shows its notice, not a save one.
                status.set(SaveStatus::Saved);
                return;
            }
            Err(error) => {
                warn!("could not save the solves to local storage: {error}");
                // A refusal wrote nothing. A missing reply may have been a
                // write that landed: remember what was sent, so the next
                // write is not at odds with it.
                if let SaveError::NoReply { attempted } = &error {
                    stored.set(
                        baseline.map(|baseline| baseline.after_unanswered_write(attempted.clone())),
                    );
                }
                failed = Some((snapshot, SaveFailure::from(&error)));
            }
        }
    }
}

/// Starts saving the log in the background, unless a write is in flight.
fn save_log_in_background<B: StorageBackend + Clone + 'static>(
    store: &LocalStore<B>,
    signals: LogSaveSignals,
) {
    if begin_save(signals.status) == SaveRequest::Begin {
        spawn(save_log_until_settled(store.clone(), signals));
    }
}

/// Records a finished solve of `puzzle` with the scramble it was solved from.
///
/// The solve joins the puzzle's default session, which is created on demand
/// with the id from `new_session`. There is no cube selection, so the solve has
/// no cube.
///
/// # Errors
///
/// Returns the error from [`SolveLog::session_for`].
fn record_into(
    log: &mut SolveLog,
    finished: FinishedSolve,
    puzzle: Puzzle,
    scramble: ScrambleText,
    new_session: impl FnOnce() -> SessionId,
    solve_id: SolveId,
) -> Result<(), SolveLogError> {
    let session_id = log.session_for(puzzle, finished.recorded_at, new_session)?;
    let context = SolveContext {
        puzzle,
        session_id,
        scramble,
        cube_id: None,
    };
    log.record(build_solve(finished, context, solve_id));
    Ok(())
}

/// The results of `solves`, in the order given, as `precision` records them.
///
/// Statistics are computed from these, not from the raw milliseconds: with
/// [`Precision::Hundredths`] each single is first truncated as a competition
/// records it (WCA Regulations 9f1 and 9f2), so an average matches one worked
/// out from the written times. `cubeccino-stats` stays precision-agnostic.
#[must_use]
pub fn recorded_results(solves: &[&Solve], precision: Precision) -> Vec<SolveResult> {
    solves
        .iter()
        .map(|solve| solve.result().recorded(precision))
        .collect()
}

/// What became of a finished attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptRecord {
    /// The solve was recorded.
    Recorded,
    /// There was no scramble to record it against, so it was not recorded.
    NoScramble,
}

/// Records the solve of an attempt that has just finished.
///
/// The solve belongs to the scramble `captured` when the attempt started, with
/// that scramble's puzzle, not to whatever `current` has become: a new scramble
/// drawn mid-attempt, or a puzzle switched, must not change what the solver
/// actually solved. `current` stands in only when nothing was captured. With
/// neither the solve is not recorded, rather than invent a scramble.
pub fn record_attempt(
    solves: SolveLogHandle,
    captured: Option<CurrentScramble>,
    current: Option<CurrentScramble>,
    finished: FinishedSolve,
) -> AttemptRecord {
    captured.or(current).map_or_else(
        || {
            warn!("a solve finished with no scramble, so it was not recorded");
            AttemptRecord::NoScramble
        },
        |solved| {
            solves.record_finished(finished, solved.puzzle(), solved.text().clone());
            AttemptRecord::Recorded
        },
    )
}

/// The solve log and its edit operations, shared through context.
#[derive(Clone, Copy)]
pub struct SolveLogHandle {
    log: Signal<SolveLog>,
    phase: Signal<SolveLogPhase>,
    /// The most recently deleted solve, offered for undo until it is
    /// dismissed, undone or the next solve is recorded.
    undo: Signal<Option<DeletedSolve>>,
    /// Where saving the log stands.
    status: Signal<SaveStatus>,
    /// Makes one attempt to save the log: see [`SolveLogHandle::retry_save`].
    retry: Callback<()>,
    /// Whether the read in progress overlapped a change; tests deliver storage
    /// events to it, as the listener does.
    #[cfg(test)]
    watch: Signal<LoadWatch>,
}

impl SolveLogHandle {
    /// Reads the log. Subscribes the caller.
    pub fn with_log<R>(self, read: impl FnOnce(&SolveLog) -> R) -> R {
        read(&self.log.read())
    }

    /// The phase of the log. Subscribes the caller.
    #[must_use]
    pub fn phase(self) -> SolveLogPhase {
        *self.phase.read()
    }

    /// Where saving the log stands. Subscribes the caller.
    #[must_use]
    pub fn save_status(self) -> SaveStatus {
        *self.status.read()
    }

    /// Makes one attempt to save the log now.
    ///
    /// For the user to ask after a failed save. Nothing retries by itself, and
    /// this retries once: if the write fails again the status says so again.
    pub fn retry_save(self) {
        self.retry.call(());
    }

    /// The solve whose deletion can be undone, if any. Subscribes the caller.
    #[must_use]
    pub fn undoable(self) -> Option<SolveId> {
        self.undo.read().as_ref().map(|deleted| deleted.solve().id)
    }

    /// Records a finished solve of `puzzle` and dismisses the undo offer.
    ///
    /// The puzzle is the one the solved scramble was for, which can differ
    /// from the active puzzle if it changed meanwhile. A failure is logged and
    /// nothing is recorded.
    pub fn record_finished(self, finished: FinishedSolve, puzzle: Puzzle, scramble: ScrambleText) {
        let (mut log, mut undo) = (self.log, self.undo);
        let outcome = record_into(
            &mut log.write(),
            finished,
            puzzle,
            scramble,
            SessionId::generate,
            SolveId::generate(),
        );
        match outcome {
            Ok(()) => undo.set(None),
            Err(error) => warn!("could not record the solve: {error}"),
        }
    }

    /// Changes a solve's penalty. A failure is logged.
    pub fn set_penalty(self, id: SolveId, penalty: Penalty) {
        let mut log = self.log;
        if let Err(error) = log.write().set_penalty(id, penalty) {
            warn!("could not change the penalty: {error}");
        }
    }

    /// Changes a solve's comment. A failure is logged.
    pub fn set_comment(self, id: SolveId, comment: Option<cubeccino_core::Comment>) {
        let mut log = self.log;
        if let Err(error) = log.write().set_comment(id, comment) {
            warn!("could not change the comment: {error}");
        }
    }

    /// Deletes a solve and offers to undo it. A failure is logged.
    pub fn delete(self, id: SolveId) {
        let (mut log, mut undo) = (self.log, self.undo);
        match log.write().delete(id) {
            Ok(deleted) => undo.set(Some(deleted)),
            Err(error) => warn!("could not delete the solve: {error}"),
        }
    }

    /// Puts the last deleted solve back and clears the offer.
    pub fn undo(self) {
        let (mut log, mut undo) = (self.log, self.undo);
        let deleted = undo.write().take();
        if let Some(deleted) = deleted {
            log.write().restore(deleted);
        }
    }

    /// Drops the offer to undo the last deletion.
    pub fn dismiss_undo(self) {
        let mut undo = self.undo;
        undo.set(None);
    }
}

/// The statistic whose solves the list highlights, shared through context.
///
/// A highlight is a set of solves picked out by position in the active
/// puzzle's list, so it is dropped when the puzzle or the log changes: see
/// [`use_highlighted_solves`].
#[derive(Clone, Copy)]
pub struct HighlightedSolves(Signal<Option<Highlight>>);

impl HighlightedSolves {
    /// Whether the list highlights the solve `id`. Subscribes the caller.
    #[must_use]
    pub fn contains(self, id: SolveId) -> bool {
        self.0
            .read()
            .as_ref()
            .is_some_and(|highlight| highlight.solves.contains(&id))
    }

    /// Whether `key` is the highlighted statistic. Subscribes the caller.
    #[must_use]
    pub fn is_pressed(self, key: StatKey) -> bool {
        self.0
            .read()
            .as_ref()
            .is_some_and(|highlight| highlight.key == key)
    }

    /// Highlights a statistic's solves, or clears the highlight if that
    /// statistic is already the highlighted one.
    pub fn toggle(self, highlight: Highlight) {
        let mut state = self.0;
        let pressed = state
            .peek()
            .as_ref()
            .is_some_and(|current| current.key == highlight.key);
        state.set(if pressed { None } else { Some(highlight) });
    }

    /// Clears the highlight.
    pub fn clear(self) {
        let mut state = self.0;
        if state.peek().is_some() {
            state.set(None);
        }
    }
}

/// Creates the [`HighlightedSolves`], provides it through context, and clears
/// it whenever the active puzzle, the solve log or the display precision
/// changes.
///
/// A highlight comes from the statistics as the precision records them, so a
/// change of precision can change which solves a statistic covers. A change of
/// any other setting leaves it alone.
///
/// Reads the [`SolveLogHandle`], the [`ActivePuzzle`] and the settings from
/// context, so it is called below the components that provide them. The
/// clearing is an effect because it writes.
pub fn use_highlighted_solves() -> HighlightedSolves {
    let solves = use_context::<SolveLogHandle>();
    let active = use_context::<ActivePuzzle>();
    let settings = use_settings();
    // A memo of the one field that matters: the effect then wakes for a change
    // of precision and not for any other setting, such as inspection.
    let precision = use_memo(move || settings.read().precision);
    let highlighted = use_context_provider(|| HighlightedSolves(Signal::new(None)));
    // The reads subscribe the effect; none of the values is needed.
    use_effect(move || {
        let _puzzle = active.get();
        let _precision = precision();
        solves.with_log(|_| ());
        highlighted.clear();
    });
    highlighted
}

/// Creates the solve log, loads it from the [`LocalStore`] over backend `B`
/// in context, and saves it after every change once it is ready.
///
/// A stored log that cannot be read puts the log in
/// [`SolveLogPhase::ReadOnly`] and is logged once; it is never overwritten.
/// Another tab changing the stored log does the same, from then on. A change
/// during the read throws that read away and reads again, up to
/// [`MAX_LOAD_ATTEMPTS`] times, and only a read that no event overlapped is
/// merged in; solves recorded meanwhile are kept in memory throughout. An
/// event that arrives after the reply makes the log read-only instead, so a
/// stale read never becomes a write.
pub fn use_solve_log<B: StorageBackend + Clone + 'static>() -> SolveLogHandle {
    let store = use_context::<LocalStore<B>>();
    let mut log = use_signal(SolveLog::default);
    let mut phase = use_signal(|| SolveLogPhase::Loading);
    let mut stored = use_signal(|| None::<StoredLog>);
    let mut undo = use_signal(|| None::<DeletedSolve>);
    let status = use_signal(|| SaveStatus::Saved);
    let mut watch = use_signal(|| LoadWatch::Quiet);

    // Listening starts before the first read, so no change can fall between.
    use_storage_listener(phase, watch);

    let load_store = store.clone();
    use_hook(move || {
        spawn(async move {
            let mut attempt = 0;
            let (next, baseline) = loop {
                attempt += 1;
                watch.set(LoadWatch::Quiet);
                let loaded = load_store
                    .load_with_text::<SolveLog>(SOLVES_STORAGE_NAME)
                    .await;
                match after_read(attempt, *watch.peek()) {
                    LoadStep::Merge => break apply_load(&mut log.write(), loaded),
                    LoadStep::ReadAgain => {
                        debug!("the saved solves changed during read {attempt}; reading again");
                    }
                    LoadStep::GiveUp => {
                        warn!("the saved solves keep changing; this tab will not save");
                        break (
                            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere),
                            None,
                        );
                    }
                }
            };
            // The stored solves now precede everything recorded in memory, so a
            // deleted solve's remembered index moves with them. Without this an
            // undo would put it before the history it is newer than.
            if let Some(stored_log) = &baseline
                && undo.peek().is_some()
                && let Some(deleted) = undo.write().as_mut()
            {
                deleted.shift_index(stored_log.log.solve_count());
            }
            if next == SolveLogPhase::ReadOnly(ReadOnlyReason::Unreadable) {
                warn!("saved solves could not be read; new solves will not be saved");
            }
            stored.set(baseline);
            phase.set(next);
        })
    });

    let signals = LogSaveSignals {
        log,
        phase,
        stored,
        status,
    };
    let retry_store = store.clone();
    let retry = use_callback(move |()| save_log_in_background(&retry_store, signals));

    // The phase and the log are read so the effect reruns for a change to
    // either. The status is not: a failed save is not retried by rerunning.
    use_effect(move || {
        let current_phase = phase();
        let current = log.read();
        let wanted =
            save_decision(current_phase, &current, stored.peek().as_ref()) == SolveSave::Save;
        drop(current);
        if wanted {
            save_log_in_background(&store, signals);
        } else {
            // The log is back to what storage holds, so a failed write that
            // was waiting to be retried no longer matters.
            clear_stale_failure(status);
        }
    });

    SolveLogHandle {
        log,
        phase,
        undo,
        status,
        retry,
        #[cfg(test)]
        watch,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::{HashMap, HashSet};
    use std::fmt::Write;
    use std::future::Future;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::task::{Poll, Waker};

    use cubeccino_core::{RawTime, TimingSource, UtcMillis};
    use cubeccino_stats::{Window, rolling_averages};
    use dioxus::prelude::*;

    use super::*;
    use crate::storage::testing::{WriteMode, Writes};
    use crate::storage::{CompareAndSet, Expected, RETRY_SAVE_LABEL, StorageError};

    const H: Precision = Precision::Hundredths;
    const T: Precision = Precision::Thousandths;

    fn finished(millis: u32, penalty: Penalty) -> FinishedSolve {
        FinishedSolve {
            raw_time: RawTime::from_millis(millis).unwrap(),
            penalty,
            source: TimingSource::Keyboard,
            recorded_at: UtcMillis::from_millis(1_764_374_400_000),
        }
    }

    fn scramble() -> ScrambleText {
        ScrambleText::new("R U R' U'").unwrap()
    }

    fn recorded_log(times: &[u32]) -> SolveLog {
        let mut log = SolveLog::default();
        for &millis in times {
            record_into(
                &mut log,
                finished(millis, Penalty::None),
                Puzzle::Cube3x3,
                scramble(),
                SessionId::generate,
                SolveId::generate(),
            )
            .unwrap();
        }
        log
    }

    fn raw_times(log: &SolveLog) -> Vec<u32> {
        log.solves_for(Puzzle::Cube3x3)
            .iter()
            .map(|solve| solve.raw_time.millis())
            .collect()
    }

    #[test]
    fn recording_creates_the_default_session_once_and_uses_the_finished_stamp() {
        let log = recorded_log(&[9_000, 8_000]);
        assert_eq!(log.solves_for(Puzzle::Cube3x3).len(), 2);
        let solve = log.solves_for(Puzzle::Cube3x3)[0];
        assert_eq!(solve.puzzle, Puzzle::Cube3x3);
        assert_eq!(solve.recorded_at, UtcMillis::from_millis(1_764_374_400_000));
        assert_eq!(solve.cube_id, None);
        assert_eq!(solve.comment, None);
        assert_eq!(
            log.solves_for(Puzzle::Cube3x3)[0].session_id,
            log.solves_for(Puzzle::Cube3x3)[1].session_id
        );
    }

    #[test]
    fn recording_uses_the_puzzle_it_is_given_not_another() {
        let mut log = SolveLog::default();
        record_into(
            &mut log,
            finished(3_000, Penalty::None),
            Puzzle::Cube2x2,
            scramble(),
            SessionId::generate,
            SolveId::generate(),
        )
        .unwrap();
        assert_eq!(log.solves_for(Puzzle::Cube3x3), Vec::<&Solve>::new());
        assert_eq!(log.solves_for(Puzzle::Cube2x2).len(), 1);
    }

    /// A read that found `outcome`, with the text it came from.
    fn read(outcome: LoadOutcome<SolveLog>, text: Option<&str>) -> LoadedText<SolveLog> {
        LoadedText {
            outcome,
            text: text.map(str::to_owned),
        }
    }

    #[test]
    fn loading_a_stored_log_merges_it_and_the_phase_is_ready() {
        let mut memory = recorded_log(&[3_000]);
        let stored = recorded_log(&[1_000, 2_000]);
        let text = r#"{ "spelled": "its own way" }"#;
        let (phase, baseline) = apply_load(
            &mut memory,
            read(LoadOutcome::Loaded(stored.clone()), Some(text)),
        );
        assert_eq!(phase, SolveLogPhase::Ready);
        assert_eq!(
            baseline,
            Some(StoredLog {
                log: stored,
                text: Some(text.to_owned()),
                unconfirmed: None,
            }),
            "the baseline keeps the text exactly as it was read"
        );
        assert_eq!(raw_times(&memory), [1_000, 2_000, 3_000]);
    }

    #[test]
    fn loading_nothing_is_ready_with_an_empty_baseline_and_keeps_memory() {
        let mut memory = recorded_log(&[3_000]);
        let (phase, baseline) = apply_load(&mut memory, read(LoadOutcome::Absent, None));
        assert_eq!(phase, SolveLogPhase::Ready);
        assert_eq!(
            baseline,
            Some(StoredLog {
                log: SolveLog::default(),
                text: None,
                unconfirmed: None,
            }),
            "no text is stored, and a write expects to find none"
        );
        assert_eq!(raw_times(&memory), [3_000]);
    }

    #[test]
    fn an_unreadable_store_is_read_only_with_no_baseline_and_keeps_memory() {
        let mut memory = recorded_log(&[3_000]);
        let (phase, baseline) = apply_load(
            &mut memory,
            read(LoadOutcome::Unreadable, Some("{ not a log")),
        );
        assert_eq!(phase, SolveLogPhase::ReadOnly(ReadOnlyReason::Unreadable));
        assert_eq!(baseline, None);
        assert_eq!(raw_times(&memory), [3_000]);
    }

    fn stored_as(log: &SolveLog) -> StoredLog {
        StoredLog {
            log: log.clone(),
            text: Some(serde_json::to_string(log).unwrap()),
            unconfirmed: None,
        }
    }

    #[test]
    fn only_a_ready_log_that_differs_from_storage_is_saved() {
        let log = recorded_log(&[1_000]);
        let other = recorded_log(&[2_000]);
        let empty = SolveLog::default();
        let (stored_log, stored_other, stored_empty) =
            (stored_as(&log), stored_as(&other), stored_as(&empty));
        for phase in [
            SolveLogPhase::Loading,
            SolveLogPhase::ReadOnly(ReadOnlyReason::Unreadable),
            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere),
        ] {
            assert_eq!(
                save_decision(phase, &log, None),
                SolveSave::Skip,
                "{phase:?}"
            );
            assert_eq!(
                save_decision(phase, &log, Some(&stored_other)),
                SolveSave::Skip,
                "{phase:?}"
            );
        }
        let ready = SolveLogPhase::Ready;
        assert_eq!(
            save_decision(ready, &log, Some(&stored_log)),
            SolveSave::Skip
        );
        assert_eq!(
            save_decision(ready, &log, Some(&stored_other)),
            SolveSave::Save
        );
        assert_eq!(
            save_decision(ready, &log, Some(&stored_empty)),
            SolveSave::Save
        );
        assert_eq!(
            save_decision(ready, &empty, Some(&stored_empty)),
            SolveSave::Skip
        );
    }

    #[test]
    fn a_ready_log_with_no_known_stored_log_is_not_written() {
        // Nothing to compare a write against: it could overwrite anything.
        assert_eq!(
            save_decision(SolveLogPhase::Ready, &recorded_log(&[1_000]), None),
            SolveSave::Skip
        );
    }

    #[test]
    fn a_decoded_equal_log_is_not_saved_even_if_its_text_is_spelled_differently() {
        let log = recorded_log(&[1_000]);
        let spelled = StoredLog {
            log: log.clone(),
            text: Some(format!(" {} ", serde_json::to_string(&log).unwrap())),
            unconfirmed: None,
        };
        assert_eq!(
            save_decision(SolveLogPhase::Ready, &log, Some(&spelled)),
            SolveSave::Skip,
            "loading alone writes nothing back"
        );
    }

    #[test]
    fn a_read_that_nothing_overlapped_is_merged() {
        for attempt in 1..=MAX_LOAD_ATTEMPTS {
            assert_eq!(after_read(attempt, LoadWatch::Quiet), LoadStep::Merge);
        }
    }

    #[test]
    fn a_read_that_overlapped_a_change_is_read_again_until_the_attempts_run_out() {
        assert_eq!(MAX_LOAD_ATTEMPTS, 3);
        assert_eq!(
            after_read(1, LoadWatch::ChangedDuringRead),
            LoadStep::ReadAgain
        );
        assert_eq!(
            after_read(2, LoadWatch::ChangedDuringRead),
            LoadStep::ReadAgain
        );
        assert_eq!(
            after_read(3, LoadWatch::ChangedDuringRead),
            LoadStep::GiveUp
        );
        assert_eq!(
            after_read(4, LoadWatch::ChangedDuringRead),
            LoadStep::GiveUp
        );
    }

    #[test]
    fn only_a_log_still_loading_notes_a_storage_event_for_its_read() {
        assert_eq!(
            watch_after_storage_event(SolveLogPhase::Loading, LoadWatch::Quiet),
            LoadWatch::ChangedDuringRead
        );
        for phase in [
            SolveLogPhase::Ready,
            SolveLogPhase::ReadOnly(ReadOnlyReason::Unreadable),
            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere),
        ] {
            assert_eq!(
                watch_after_storage_event(phase, LoadWatch::Quiet),
                LoadWatch::Quiet,
                "{phase:?}"
            );
        }
    }

    /// Five singles of 10.009 s: recorded as 10.00 s each, the average is
    /// `10.00` in hundredths; the raw milliseconds average to `10.009`.
    #[test]
    fn an_average_of_recorded_singles_differs_from_one_of_raw_milliseconds() {
        let log = recorded_log(&[10_009; 5]);
        let solves = log.solves_for(Puzzle::Cube3x3);
        for (precision, expected) in [(H, "10.00"), (T, "10.009")] {
            let recorded = recorded_results(&solves, precision);
            let averages = rolling_averages(&recorded, Window::AverageOf(5));
            let text = averages
                .last()
                .copied()
                .flatten()
                .expect("five solves make an ao5")
                .format(precision);
            assert_eq!(text, expected, "{precision:?}");
        }
    }

    #[test]
    fn recorded_results_apply_the_penalty_before_recording() {
        let mut log = SolveLog::default();
        record_into(
            &mut log,
            finished(10_009, Penalty::PlusTwo),
            Puzzle::Cube3x3,
            scramble(),
            SessionId::generate,
            SolveId::generate(),
        )
        .unwrap();
        record_into(
            &mut log,
            finished(10_009, Penalty::Dnf),
            Puzzle::Cube3x3,
            scramble(),
            SessionId::generate,
            SolveId::generate(),
        )
        .unwrap();
        let recorded = recorded_results(&log.solves_for(Puzzle::Cube3x3), H);
        assert_eq!(recorded.len(), 2);
        assert_eq!(
            recorded[0],
            SolveResult::Time(cubeccino_core::SolveTime::from_millis(12_000).unwrap())
        );
        assert_eq!(recorded[1], SolveResult::Dnf);
    }

    // ---- headless tests over an in-memory storage backend ----

    /// Whether reads of the backend complete.
    enum ReadGate {
        Open,
        /// The next read to complete passes, then the gate closes again.
        OpenOnce,
        Closed(Option<Waker>),
    }

    /// Whether reads succeed.
    #[derive(Clone, Copy)]
    enum ReadOutcome {
        Succeed,
        Fail,
    }

    /// Whether a read gets through `gate` now; if not, remembers its waker.
    fn passes(gate: &Mutex<ReadGate>, context: &std::task::Context<'_>) -> Poll<()> {
        match &mut *gate.lock().unwrap() {
            ReadGate::Open => Poll::Ready(()),
            state @ ReadGate::OpenOnce => {
                *state = ReadGate::Closed(None);
                Poll::Ready(())
            }
            ReadGate::Closed(waker) => {
                *waker = Some(context.waker().clone());
                Poll::Pending
            }
        }
    }

    #[derive(Clone)]
    struct Memory {
        entries: Arc<Mutex<HashMap<String, String>>>,
        gate: Arc<Mutex<ReadGate>>,
        outcome: ReadOutcome,
        writes: Writes,
        /// How many reads were started.
        reads: Arc<AtomicUsize>,
    }

    impl Memory {
        fn new() -> Self {
            Self {
                entries: Arc::default(),
                gate: Arc::new(Mutex::new(ReadGate::Open)),
                outcome: ReadOutcome::Succeed,
                writes: Writes::default(),
                reads: Arc::default(),
            }
        }

        /// Puts `raw` under `key` directly, as another tab's write would.
        fn seed(&self, key: &str, raw: &str) {
            self.entries
                .lock()
                .unwrap()
                .insert(key.to_owned(), raw.to_owned());
        }

        fn holding(raw: &str) -> Self {
            let memory = Self::new();
            memory
                .entries
                .lock()
                .unwrap()
                .insert("cubeccino.v1.solves".to_owned(), raw.to_owned());
            memory
        }

        fn with_closed_reads(self) -> Self {
            *self.gate.lock().unwrap() = ReadGate::Closed(None);
            self
        }

        fn with_failing_reads(mut self) -> Self {
            self.outcome = ReadOutcome::Fail;
            self
        }

        /// Lets the pending read complete, and holds every later one.
        fn release_one_read(&self) {
            let previous = std::mem::replace(&mut *self.gate.lock().unwrap(), ReadGate::OpenOnce);
            if let ReadGate::Closed(Some(waker)) = previous {
                waker.wake();
            }
        }

        fn open_reads(&self) {
            let previous = std::mem::replace(&mut *self.gate.lock().unwrap(), ReadGate::Open);
            if let ReadGate::Closed(Some(waker)) = previous {
                waker.wake();
            }
        }

        fn stored(&self) -> Option<String> {
            self.entries
                .lock()
                .unwrap()
                .get("cubeccino.v1.solves")
                .cloned()
        }

        fn stored_log(&self) -> Option<SolveLog> {
            self.stored()
                .map(|raw| serde_json::from_str(&raw).expect("the saved log decodes"))
        }
    }

    impl StorageBackend for Memory {
        /// A read returns what was stored when it was started, however late
        /// it completes, as a read in a browser does: a write that lands in
        /// between makes it stale.
        fn get(&self, key: &str) -> impl Future<Output = Result<Option<String>, StorageError>> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            let snapshot = self.entries.lock().unwrap().get(key).cloned();
            let gate = Arc::clone(&self.gate);
            let outcome = self.outcome;
            std::future::poll_fn(move |context| {
                passes(&gate, context).map(|()| match outcome {
                    ReadOutcome::Succeed => Ok(snapshot.clone()),
                    ReadOutcome::Fail => Err(StorageError::Script("storage disabled".to_owned())),
                })
            })
        }

        fn set(&self, key: &str, value: String) -> impl Future<Output = Result<(), StorageError>> {
            self.writes.set(&self.entries, key, value)
        }

        fn compare_and_set(
            &self,
            key: &str,
            expected: Expected<'_>,
            value: String,
        ) -> impl Future<Output = Result<CompareAndSet, StorageError>> {
            self.writes
                .compare_and_set(&self.entries, key, expected, value)
        }
    }

    #[derive(Clone, Default)]
    struct Probe(Rc<Cell<Option<SolveLogHandle>>>);

    #[component]
    fn LogHarness() -> Element {
        let handle = use_solve_log::<Memory>();
        use_context::<Probe>().0.set(Some(handle));
        rsx! {}
    }

    fn start(memory: &Memory) -> (VirtualDom, SolveLogHandle) {
        let probe = Probe::default();
        let mut dom = VirtualDom::new(LogHarness)
            .with_root_context(LocalStore::new(memory.clone()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        let handle = probe.0.get().expect("the harness stores its handle");
        (dom, handle)
    }

    fn settle(dom: &mut VirtualDom) {
        for _ in 0..8 {
            dom.render_immediate_to_vec();
        }
    }

    fn snapshot(dom: &VirtualDom, handle: SolveLogHandle) -> SolveLog {
        dom.in_runtime(|| handle.with_log(Clone::clone))
    }

    fn record(dom: &VirtualDom, handle: SolveLogHandle, millis: u32) {
        dom.in_runtime(|| {
            handle.record_finished(finished(millis, Penalty::None), Puzzle::Cube3x3, scramble());
        });
    }

    #[test]
    fn a_stored_log_is_loaded_and_a_new_solve_is_saved_after_it() {
        let stored = recorded_log(&[1_000, 2_000]);
        let memory = Memory::holding(&serde_json::to_string(&stored).unwrap());
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);

        assert_eq!(dom.in_runtime(|| handle.phase()), SolveLogPhase::Ready);
        assert_eq!(snapshot(&dom, handle), stored);
        assert_eq!(
            memory.stored_log(),
            Some(stored),
            "loading alone writes nothing new"
        );

        record(&dom, handle, 3_000);
        settle(&mut dom);
        let saved = memory.stored_log().unwrap();
        assert_eq!(raw_times(&saved), [1_000, 2_000, 3_000]);
        assert_eq!(saved, snapshot(&dom, handle));
    }

    #[test]
    fn nothing_is_written_until_the_first_solve_when_nothing_was_stored() {
        let memory = Memory::new();
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        assert_eq!(dom.in_runtime(|| handle.phase()), SolveLogPhase::Ready);
        assert_eq!(memory.stored(), None);

        record(&dom, handle, 1_000);
        settle(&mut dom);
        assert_eq!(raw_times(&memory.stored_log().unwrap()), [1_000]);
    }

    #[test]
    fn unreadable_stored_text_is_never_overwritten() {
        let memory = Memory::holding("{ this is not a solve log");
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        assert_eq!(
            dom.in_runtime(|| handle.phase()),
            SolveLogPhase::ReadOnly(ReadOnlyReason::Unreadable)
        );

        record(&dom, handle, 1_000);
        dom.in_runtime(|| {
            handle.set_penalty(
                handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[0].id),
                Penalty::Dnf,
            );
        });
        settle(&mut dom);

        assert_eq!(
            memory.stored().as_deref(),
            Some("{ this is not a solve log")
        );
        assert_eq!(
            raw_times(&snapshot(&dom, handle)),
            [1_000],
            "solves still work in memory"
        );
    }

    #[test]
    fn a_failed_read_leaves_the_log_read_only_and_saves_nothing() {
        let memory = Memory::new().with_failing_reads();
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        assert_eq!(
            dom.in_runtime(|| handle.phase()),
            SolveLogPhase::ReadOnly(ReadOnlyReason::Unreadable)
        );
        assert_eq!(memory.stored(), None);
    }

    #[test]
    fn a_stored_log_whose_records_contradict_each_other_is_unreadable_and_kept() {
        let stored = recorded_log(&[1_000, 2_000]);
        let mut value = serde_json::to_value(&stored).unwrap();
        let duplicate = value["solves"][0].clone();
        value["solves"].as_array_mut().unwrap().push(duplicate);
        let raw = value.to_string();

        let memory = Memory::holding(&raw);
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        assert_eq!(
            dom.in_runtime(|| handle.phase()),
            SolveLogPhase::ReadOnly(ReadOnlyReason::Unreadable)
        );
        record(&dom, handle, 3_000);
        settle(&mut dom);
        assert_eq!(memory.stored().as_deref(), Some(raw.as_str()));
    }

    #[test]
    fn stored_text_with_an_over_long_comment_is_unreadable_and_kept() {
        let mut stored = recorded_log(&[1_000]);
        let id = stored.solves_for(Puzzle::Cube3x3)[0].id;
        stored
            .set_comment(
                id,
                Some(cubeccino_core::Comment::new("placeholder").unwrap()),
            )
            .unwrap();
        let raw = serde_json::to_string(&stored)
            .unwrap()
            .replace("placeholder", &"a".repeat(501));
        let memory = Memory::holding(&raw);
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        assert_eq!(
            dom.in_runtime(|| handle.phase()),
            SolveLogPhase::ReadOnly(ReadOnlyReason::Unreadable)
        );
        assert_eq!(memory.stored().as_deref(), Some(raw.as_str()));
    }

    #[test]
    fn a_solve_recorded_while_the_read_is_pending_is_merged_not_lost() {
        let stored = recorded_log(&[1_000, 2_000]);
        let memory = Memory::holding(&serde_json::to_string(&stored).unwrap()).with_closed_reads();
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        assert_eq!(dom.in_runtime(|| handle.phase()), SolveLogPhase::Loading);

        record(&dom, handle, 3_000);
        settle(&mut dom);
        assert_eq!(
            memory.stored_log(),
            Some(stored),
            "nothing is saved while the read is pending"
        );

        memory.open_reads();
        settle(&mut dom);
        assert_eq!(dom.in_runtime(|| handle.phase()), SolveLogPhase::Ready);
        let merged = snapshot(&dom, handle);
        assert_eq!(raw_times(&merged), [1_000, 2_000, 3_000]);
        assert_eq!(memory.stored_log(), Some(merged));
    }

    #[test]
    fn edits_and_deletes_are_saved_and_undo_restores_the_solve() {
        let memory = Memory::new();
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        for millis in [1_000, 2_000, 3_000] {
            record(&dom, handle, millis);
        }
        let ids: Vec<SolveId> = dom.in_runtime(|| {
            handle.with_log(|log| {
                log.solves_for(Puzzle::Cube3x3)
                    .iter()
                    .map(|s| s.id)
                    .collect()
            })
        });

        dom.in_runtime(|| handle.set_penalty(ids[0], Penalty::PlusTwo));
        dom.in_runtime(|| handle.delete(ids[1]));
        settle(&mut dom);
        assert_eq!(dom.in_runtime(|| handle.undoable()), Some(ids[1]));
        let saved = memory.stored_log().unwrap();
        assert_eq!(raw_times(&saved), [1_000, 3_000]);
        assert_eq!(saved.solve(ids[0]).unwrap().penalty, Penalty::PlusTwo);

        dom.in_runtime(|| handle.undo());
        settle(&mut dom);
        assert_eq!(dom.in_runtime(|| handle.undoable()), None);
        assert_eq!(
            raw_times(&memory.stored_log().unwrap()),
            [1_000, 2_000, 3_000]
        );
    }

    #[test]
    fn recording_the_next_solve_dismisses_the_undo_offer() {
        let memory = Memory::new();
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        record(&dom, handle, 1_000);
        let id = dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[0].id));
        dom.in_runtime(|| handle.delete(id));
        assert_eq!(dom.in_runtime(|| handle.undoable()), Some(id));

        record(&dom, handle, 2_000);
        assert_eq!(dom.in_runtime(|| handle.undoable()), None);
    }

    #[test]
    fn dismissing_the_undo_offer_keeps_the_solve_deleted() {
        let memory = Memory::new();
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        record(&dom, handle, 1_000);
        let id = dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[0].id));
        dom.in_runtime(|| handle.delete(id));
        dom.in_runtime(|| handle.dismiss_undo());
        assert_eq!(dom.in_runtime(|| handle.undoable()), None);
        assert_eq!(raw_times(&snapshot(&dom, handle)), Vec::<u32>::new());
    }

    // ---- the list and the dialog, rendered headlessly ----

    #[derive(Clone, Default)]
    struct DetailProbe(Rc<Cell<Option<(SolveLogHandle, detail::DetailState)>>>);

    #[component]
    fn ListHarness() -> Element {
        use_context_provider(|| Signal::new(crate::settings::Settings::default()));
        let handle = use_solve_log::<Memory>();
        use_context_provider(|| handle);
        let puzzle = use_signal(|| Puzzle::Cube3x3);
        use_context_provider(|| crate::scramble::ActivePuzzle(puzzle));
        use_highlighted_solves();
        use_context_provider(detail::DetailState::new);
        use_context::<Probe>().0.set(Some(handle));
        rsx! { list::SolveList {} }
    }

    #[component]
    fn DialogHarness() -> Element {
        use_context_provider(|| Signal::new(crate::settings::Settings::default()));
        let handle = use_solve_log::<Memory>();
        use_context_provider(|| handle);
        let state = use_context_provider(detail::DetailState::new);
        use_context::<DetailProbe>().0.set(Some((handle, state)));
        // As in the list, the dialog is mounted only while a solve is open.
        rsx! {
            if state.current().is_some() {
                detail::SolveDetail {}
            }
        }
    }

    fn rendered(dom: &mut VirtualDom) -> String {
        format!("{:?}", dom.render_immediate_to_vec())
    }

    fn position(haystack: &str, needle: &str) -> usize {
        haystack
            .find(needle)
            .unwrap_or_else(|| panic!("{needle:?} is not rendered in {haystack}"))
    }

    #[test]
    fn the_list_renders_the_newest_solve_first() {
        let probe = Probe::default();
        let mut dom = VirtualDom::new(ListHarness)
            .with_root_context(LocalStore::new(Memory::new()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let handle = probe.0.get().unwrap();
        record(&dom, handle, 9_000);
        record(&dom, handle, 8_000);
        record(&dom, handle, 7_000);

        let drawn = rendered(&mut dom);
        let (newest, middle, oldest) = (
            position(&drawn, "7.00"),
            position(&drawn, "8.00"),
            position(&drawn, "9.00"),
        );
        assert!(newest < middle && middle < oldest, "{drawn}");
    }

    #[test]
    fn the_list_marks_an_unreadable_store_and_keeps_showing_new_solves() {
        let probe = Probe::default();
        let memory = Memory::holding("garbage");
        let mut dom = VirtualDom::new(ListHarness)
            .with_root_context(LocalStore::new(memory.clone()))
            .with_root_context(probe.clone());
        // Everything drawn from the first render on: the notice appears when
        // the read fails, before any solve.
        let mut drawn = format!("{:?}", dom.rebuild_to_vec());
        drawn.push_str(&settled_output(&mut dom));
        let handle = probe.0.get().unwrap();
        record(&dom, handle, 9_000);
        drawn.push_str(&rendered(&mut dom));
        assert!(drawn.contains("9.00"), "{drawn}");
        assert!(
            drawn.contains("Saved solves could not be read; new solves are not being saved."),
            "{drawn}"
        );
        assert_eq!(memory.stored().as_deref(), Some("garbage"));
    }

    #[test]
    fn the_dialog_shows_the_open_solve_with_its_number_time_scramble_and_comment() {
        let probe = DetailProbe::default();
        let mut dom = VirtualDom::new(DialogHarness)
            .with_root_context(LocalStore::new(Memory::new()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let (handle, state) = probe.0.get().unwrap();
        record(&dom, handle, 9_870);
        let id = dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[0].id));
        let comment = cubeccino_core::Comment::new("good <b>cross</b>").unwrap();
        dom.in_runtime(|| handle.set_comment(id, Some(comment)));
        dom.in_runtime(|| state.open(id));

        let drawn = rendered(&mut dom);
        assert!(drawn.contains("Solve 1"), "{drawn}");
        assert!(drawn.contains("9.87"), "{drawn}");
        assert!(drawn.contains("R U R"), "{drawn}");
        assert!(
            drawn.contains("good <b>cross</b>"),
            "the comment is data: {drawn}"
        );
    }

    #[test]
    fn the_dialog_draws_nothing_once_its_solve_is_deleted() {
        let probe = DetailProbe::default();
        let mut dom = VirtualDom::new(DialogHarness)
            .with_root_context(LocalStore::new(Memory::new()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let (handle, state) = probe.0.get().unwrap();
        record(&dom, handle, 9_870);
        let id = dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[0].id));
        dom.in_runtime(|| state.open(id));
        dom.in_runtime(|| handle.delete(id));
        let drawn = rendered(&mut dom);
        assert!(!drawn.contains("9.87"), "{drawn}");
    }

    /// The handle, dialog state and active-puzzle signal of the pruning
    /// harness.
    type PruneSignals = (SolveLogHandle, detail::DetailState, Signal<Puzzle>);

    /// Hands the pruning harness's signals to the test.
    #[derive(Clone, Default)]
    struct PruneProbe(Rc<Cell<Option<PruneSignals>>>);

    /// A list whose `DetailState` the test can reach, with the active puzzle
    /// as a signal the test can change.
    #[component]
    fn PruneHarness() -> Element {
        use_context_provider(|| Signal::new(crate::settings::Settings::default()));
        let handle = use_solve_log::<Memory>();
        use_context_provider(|| handle);
        let puzzle = use_signal(|| Puzzle::Cube3x3);
        use_context_provider(|| crate::scramble::ActivePuzzle(puzzle));
        use_highlighted_solves();
        let state = use_context_provider(detail::DetailState::new);
        use_context::<PruneProbe>()
            .0
            .set(Some((handle, state, puzzle)));
        rsx! { list::SolveList {} }
    }

    fn solve_ids(dom: &VirtualDom, handle: SolveLogHandle, puzzle: Puzzle) -> Vec<SolveId> {
        dom.in_runtime(|| {
            handle.with_log(|log| {
                log.solves_for(puzzle)
                    .iter()
                    .map(|solve| solve.id)
                    .collect()
            })
        })
    }

    #[test]
    fn switching_the_puzzle_prunes_the_remembered_rows_to_the_ones_shown() {
        let probe = PruneProbe::default();
        let mut dom = VirtualDom::new(PruneHarness)
            .with_root_context(LocalStore::new(Memory::new()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let (handle, state, mut puzzle) = probe.0.get().unwrap();

        for millis in [9_000, 8_000] {
            record(&dom, handle, millis);
        }
        dom.in_runtime(|| {
            handle.record_finished(finished(3_000, Penalty::None), Puzzle::Cube2x2, scramble());
        });
        settle(&mut dom);
        let three = solve_ids(&dom, handle, Puzzle::Cube3x3);
        let two = solve_ids(&dom, handle, Puzzle::Cube2x2);
        assert_eq!((three.len(), two.len()), (2, 1));

        // A headless render fires no mounted events, so stand in for them: a
        // row registers after it mounts, which is after the list's effect ran.
        for id in &three {
            dom.in_runtime(|| state.register_row(*id, Rc::new(MountedData::new(()))));
        }
        assert_eq!(state.remembered_rows(), three.iter().copied().collect());

        // Switching puzzles changes the rows, which runs the effect.
        dom.in_runtime(|| puzzle.set(Puzzle::Cube2x2));
        settle(&mut dom);
        let remembered = state.remembered_rows();
        assert!(
            three.iter().all(|id| !remembered.contains(id)),
            "no 3x3 row is remembered after switching to 2x2: {remembered:?}"
        );

        for id in &two {
            dom.in_runtime(|| state.register_row(*id, Rc::new(MountedData::new(()))));
        }
        assert_eq!(state.remembered_rows(), two.iter().copied().collect());

        // Switching back drops the 2x2 row and the 3x3 rows are shown again.
        dom.in_runtime(|| puzzle.set(Puzzle::Cube3x3));
        settle(&mut dom);
        assert_eq!(state.remembered_rows(), HashSet::new());
    }

    #[test]
    fn a_deleted_solves_row_is_pruned_too() {
        let probe = PruneProbe::default();
        let mut dom = VirtualDom::new(PruneHarness)
            .with_root_context(LocalStore::new(Memory::new()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let (handle, state, _) = probe.0.get().unwrap();
        for millis in [9_000, 8_000] {
            record(&dom, handle, millis);
        }
        settle(&mut dom);
        let ids = solve_ids(&dom, handle, Puzzle::Cube3x3);
        for id in &ids {
            dom.in_runtime(|| state.register_row(*id, Rc::new(MountedData::new(()))));
        }
        dom.in_runtime(|| handle.delete(ids[0]));
        settle(&mut dom);
        assert_eq!(state.remembered_rows(), HashSet::from([ids[1]]));
    }

    // ---- the statistics panel, the highlight and puzzle switching ----

    /// Everything the statistics harness hands to the test.
    struct StatsSignals {
        handle: SolveLogHandle,
        puzzle: Signal<Puzzle>,
        highlight: HighlightedSolves,
        scramble: crate::scramble::ScrambleHandle,
        settings: Signal<crate::settings::Settings>,
    }

    #[derive(Clone, Default)]
    struct StatsProbe(Rc<RefCell<Option<StatsSignals>>>);

    /// The list and the panel, as the sidebar composes them, over a log, an
    /// active puzzle and the scramble hook.
    #[component]
    fn StatsHarness() -> Element {
        let settings = use_context_provider(|| Signal::new(crate::settings::Settings::default()));
        let handle = use_solve_log::<Memory>();
        use_context_provider(|| handle);
        let puzzle = use_signal(|| Puzzle::Cube3x3);
        use_context_provider(|| crate::scramble::ActivePuzzle(puzzle));
        let scramble = crate::scramble::use_scramble(puzzle);
        use_context_provider(detail::DetailState::new);
        let highlight = use_highlighted_solves();
        *use_context::<StatsProbe>().0.borrow_mut() = Some(StatsSignals {
            handle,
            puzzle,
            highlight,
            scramble,
            settings,
        });
        rsx! {
            list::SolveList {}
            stats_panel::StatsPanel {}
        }
    }

    fn stats_session(times: &[u32]) -> (VirtualDom, StatsProbe) {
        let probe = StatsProbe::default();
        let mut dom = VirtualDom::new(StatsHarness)
            .with_root_context(LocalStore::new(Memory::new()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let handle = probe.0.borrow().as_ref().unwrap().handle;
        for &millis in times {
            record(&dom, handle, millis);
        }
        settle(&mut dom);
        (dom, probe)
    }

    /// Everything drawn while the app settles after a change.
    fn settled_output(dom: &mut VirtualDom) -> String {
        let mut drawn = String::new();
        for _ in 0..8 {
            write!(drawn, "{:?}", dom.render_immediate_to_vec())
                .expect("writing to a String cannot fail");
        }
        drawn
    }

    fn row_highlight(
        dom: &VirtualDom,
        handle: SolveLogHandle,
        label: &str,
    ) -> stats_panel::Highlight {
        let model = dom.in_runtime(|| {
            handle.with_log(|log| stats_panel::panel_model(&log.solves_for(Puzzle::Cube3x3), H))
        });
        model
            .rows
            .into_iter()
            .find(|row| row.label == label)
            .and_then(|row| row.highlight)
            .unwrap_or_else(|| panic!("{label} has no highlight"))
    }

    const MARKED: &str = "border-l-4 border-text";

    /// The solves of the 3x3 list that the list highlights, by 1-based number.
    fn highlighted_numbers(
        dom: &VirtualDom,
        handle: SolveLogHandle,
        highlight: HighlightedSolves,
    ) -> Vec<usize> {
        dom.in_runtime(|| {
            handle.with_log(|log| {
                log.solves_for(Puzzle::Cube3x3)
                    .iter()
                    .enumerate()
                    .filter(|(_, solve)| highlight.contains(solve.id))
                    .map(|(index, _)| index + 1)
                    .collect()
            })
        })
    }

    #[test]
    fn pressing_a_statistic_highlights_exactly_its_rows_in_the_list() {
        let (mut dom, probe) = stats_session(&[9_000, 8_000, 7_000, 10_000, 11_000, 9_500, 8_500]);
        let (handle, highlight) = {
            let signals = probe.0.borrow();
            let signals = signals.as_ref().unwrap();
            (signals.handle, signals.highlight)
        };
        let best_single = row_highlight(&dom, handle, "best single");
        let ao5 = row_highlight(&dom, handle, "ao5 current");

        // The best single is solve 3 (7.00), and the current ao5 is solves 3
        // to 7. The state of every row is read back, not the redraw diff.
        dom.in_runtime(|| highlight.toggle(best_single.clone()));
        settle(&mut dom);
        assert_eq!(highlighted_numbers(&dom, handle, highlight), [3]);
        assert!(dom.in_runtime(|| highlight.is_pressed(best_single.key)));

        // Another statistic replaces it.
        dom.in_runtime(|| highlight.toggle(ao5.clone()));
        settle(&mut dom);
        assert_eq!(
            highlighted_numbers(&dom, handle, highlight),
            [3, 4, 5, 6, 7]
        );
        assert!(!dom.in_runtime(|| highlight.is_pressed(best_single.key)));
        assert!(dom.in_runtime(|| highlight.is_pressed(ao5.key)));
    }

    #[test]
    fn pressing_the_highlighted_statistic_again_clears_the_highlight() {
        let (mut dom, probe) = stats_session(&[9_000, 8_000, 7_000, 10_000, 11_000]);
        let (handle, highlight) = {
            let signals = probe.0.borrow();
            let signals = signals.as_ref().unwrap();
            (signals.handle, signals.highlight)
        };
        let ao5 = row_highlight(&dom, handle, "ao5 current");

        dom.in_runtime(|| highlight.toggle(ao5.clone()));
        let marked = settled_output(&mut dom);
        assert_eq!(marked.matches(MARKED).count(), 5, "{marked}");

        dom.in_runtime(|| highlight.toggle(ao5.clone()));
        let cleared = settled_output(&mut dom);
        assert!(
            !cleared.contains(MARKED),
            "no row stays marked after pressing it again: {cleared}"
        );
        for id in &ao5.solves {
            assert!(!dom.in_runtime(|| highlight.contains(*id)));
        }
        assert!(!dom.in_runtime(|| highlight.is_pressed(ao5.key)));
    }

    #[test]
    fn recording_a_solve_clears_the_highlight() {
        let (mut dom, probe) = stats_session(&[9_000, 8_000, 7_000, 10_000, 11_000]);
        let (handle, highlight) = {
            let signals = probe.0.borrow();
            let signals = signals.as_ref().unwrap();
            (signals.handle, signals.highlight)
        };
        let ao5 = row_highlight(&dom, handle, "ao5 current");
        dom.in_runtime(|| highlight.toggle(ao5.clone()));
        settle(&mut dom);
        assert!(dom.in_runtime(|| highlight.is_pressed(ao5.key)));

        record(&dom, handle, 6_000);
        settle(&mut dom);
        assert!(!dom.in_runtime(|| highlight.is_pressed(ao5.key)));
    }

    #[test]
    fn switching_the_puzzle_clears_the_highlight_and_shows_the_other_puzzles_statistics() {
        let (mut dom, probe) = stats_session(&[9_000, 8_000, 7_000, 10_000, 11_000]);
        let (handle, highlight, mut puzzle) = {
            let signals = probe.0.borrow();
            let signals = signals.as_ref().unwrap();
            (signals.handle, signals.highlight, signals.puzzle)
        };
        for millis in [3_000, 4_000, 5_000] {
            dom.in_runtime(|| {
                handle.record_finished(
                    finished(millis, Penalty::None),
                    Puzzle::Cube2x2,
                    scramble(),
                );
            });
        }
        settle(&mut dom);
        let best = row_highlight(&dom, handle, "ao5 current");
        dom.in_runtime(|| highlight.toggle(best.clone()));
        settle(&mut dom);
        assert!(dom.in_runtime(|| highlight.is_pressed(best.key)));

        dom.in_runtime(|| puzzle.set(Puzzle::Cube2x2));
        let drawn = settled_output(&mut dom);
        assert!(!dom.in_runtime(|| highlight.is_pressed(best.key)));
        for id in &best.solves {
            assert!(!dom.in_runtime(|| highlight.contains(*id)));
        }
        assert!(
            drawn.contains("mean (3/3)"),
            "the 2x2 session has three solves: {drawn}"
        );
    }

    #[test]
    fn recording_after_a_puzzle_switch_uses_the_new_puzzles_session() {
        let (mut dom, probe) = stats_session(&[9_000]);
        let (handle, mut puzzle, scramble_handle) = {
            let signals = probe.0.borrow();
            let signals = signals.as_ref().unwrap();
            (signals.handle, signals.puzzle, signals.scramble)
        };
        dom.in_runtime(|| puzzle.set(Puzzle::Cube2x2));
        settle(&mut dom);

        // What the app does when a solve finishes.
        dom.in_runtime(|| {
            let solved = scramble_handle
                .current()
                .expect("a scramble is drawn for the new puzzle");
            assert_eq!(solved.puzzle(), Puzzle::Cube2x2);
            handle.record_finished(
                finished(4_000, Penalty::None),
                solved.puzzle(),
                solved.text().clone(),
            );
        });
        settle(&mut dom);

        let (three, two, sessions) = dom.in_runtime(|| {
            handle.with_log(|log| {
                (
                    log.solves_for(Puzzle::Cube3x3).len(),
                    log.solves_for(Puzzle::Cube2x2).len(),
                    log.solves_for(Puzzle::Cube2x2)
                        .iter()
                        .map(|solve| solve.session_id)
                        .collect::<HashSet<_>>()
                        .len(),
                )
            })
        });
        assert_eq!((three, two, sessions), (1, 1, 1));
    }

    // ---- recording an attempt, the dialog's focus trap and the highlight ----

    fn drawn(puzzle: Puzzle, seed: u64) -> CurrentScramble {
        use rand::SeedableRng;
        crate::scramble::draw_scramble(puzzle, &mut rand_chacha::ChaCha8Rng::seed_from_u64(seed))
            .unwrap()
    }

    /// The one solve in `puzzle`'s list: its puzzle and scramble text.
    fn only_solve(dom: &VirtualDom, handle: SolveLogHandle, puzzle: Puzzle) -> (Puzzle, String) {
        dom.in_runtime(|| {
            handle.with_log(|log| {
                let solves = log.solves_for(puzzle);
                assert_eq!(solves.len(), 1, "{puzzle:?}");
                (solves[0].puzzle, solves[0].scramble.as_str().to_owned())
            })
        })
    }

    #[test]
    fn a_solve_is_recorded_against_the_scramble_captured_at_the_start() {
        let memory = Memory::new();
        let probe = Probe::default();
        let mut dom = VirtualDom::new(LogHarness)
            .with_root_context(LocalStore::new(memory))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let handle = probe.0.get().unwrap();

        // The attempt started on a 3x3 scramble; meanwhile another scramble,
        // for another puzzle, was drawn.
        let captured = drawn(Puzzle::Cube3x3, 1);
        let regenerated = drawn(Puzzle::Cube2x2, 2);
        assert_ne!(captured.text(), regenerated.text());

        let outcome = dom.in_runtime(|| {
            record_attempt(
                handle,
                Some(captured.clone()),
                Some(regenerated.clone()),
                finished(9_000, Penalty::None),
            )
        });
        assert_eq!(outcome, AttemptRecord::Recorded);
        let (puzzle, text) = only_solve(&dom, handle, Puzzle::Cube3x3);
        assert_eq!(puzzle, Puzzle::Cube3x3);
        assert_eq!(text, captured.text().as_str());
        assert_eq!(
            dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube2x2).len())),
            0,
            "nothing is recorded against the regenerated scramble's puzzle"
        );
    }

    #[test]
    fn the_current_scramble_stands_in_only_when_none_was_captured() {
        let probe = Probe::default();
        let mut dom = VirtualDom::new(LogHarness)
            .with_root_context(LocalStore::new(Memory::new()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let handle = probe.0.get().unwrap();
        let current = drawn(Puzzle::Cube4x4, 3);

        let outcome = dom.in_runtime(|| {
            record_attempt(
                handle,
                None,
                Some(current.clone()),
                finished(9_000, Penalty::None),
            )
        });
        assert_eq!(outcome, AttemptRecord::Recorded);
        let (puzzle, text) = only_solve(&dom, handle, Puzzle::Cube4x4);
        assert_eq!(puzzle, Puzzle::Cube4x4);
        assert_eq!(text, current.text().as_str());
    }

    #[test]
    fn with_no_scramble_at_all_nothing_is_recorded() {
        let probe = Probe::default();
        let mut dom = VirtualDom::new(LogHarness)
            .with_root_context(LocalStore::new(Memory::new()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let handle = probe.0.get().unwrap();

        let outcome =
            dom.in_runtime(|| record_attempt(handle, None, None, finished(9_000, Penalty::None)));
        assert_eq!(outcome, AttemptRecord::NoScramble);
        assert_eq!(snapshot(&dom, handle), SolveLog::default());
    }

    #[test]
    fn the_dialog_is_bracketed_by_two_focus_sentinels() {
        let probe = DetailProbe::default();
        let mut dom = VirtualDom::new(DialogHarness)
            .with_root_context(LocalStore::new(Memory::new()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let (handle, state) = probe.0.get().unwrap();
        record(&dom, handle, 9_870);
        let id = dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[0].id));
        dom.in_runtime(|| state.open(id));

        let drawn = rendered(&mut dom);
        assert_eq!(
            drawn.matches("NewEventListener { name: \"focus\"").count(),
            2,
            "a start and an end sentinel listen for focus: {drawn}"
        );
    }

    #[test]
    fn changing_the_precision_clears_the_highlight() {
        let (mut dom, probe) = stats_session(&[9_000, 8_000, 7_000, 10_000, 11_000]);
        let (handle, highlight, settings) = {
            let signals = probe.0.borrow();
            let signals = signals.as_ref().unwrap();
            (signals.handle, signals.highlight, signals.settings)
        };
        let ao5 = row_highlight(&dom, handle, "ao5 current");
        dom.in_runtime(|| highlight.toggle(ao5.clone()));
        settle(&mut dom);
        assert!(dom.in_runtime(|| highlight.is_pressed(ao5.key)));

        dom.in_runtime(|| {
            crate::settings::change_settings(settings, |s| {
                s.precision = Precision::Thousandths;
            });
        });
        settle(&mut dom);
        assert!(!dom.in_runtime(|| highlight.is_pressed(ao5.key)));
    }

    #[test]
    fn the_dialog_is_labelled_by_its_heading() {
        let probe = DetailProbe::default();
        let mut dom = VirtualDom::new(DialogHarness)
            .with_root_context(LocalStore::new(Memory::new()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let (handle, state) = probe.0.get().unwrap();
        record(&dom, handle, 9_870);
        let id = dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[0].id));
        dom.in_runtime(|| state.open(id));

        let drawn = rendered(&mut dom);
        assert_eq!(
            drawn
                .matches("name: \"aria-labelledby\", ns: None, value: Text(\"solve-detail-title\")")
                .count(),
            1,
            "{drawn}"
        );
        assert_eq!(
            drawn
                .matches("name: \"id\", ns: None, value: Text(\"solve-detail-title\")")
                .count(),
            1,
            "the heading it names carries that id: {drawn}"
        );
    }

    /// The list is recomputed once per change of the log, never per render:
    /// toggling a highlight redraws the list but does not recompute its rows.
    #[test]
    fn the_list_computes_its_rows_once_per_change_and_not_per_render() {
        let (mut dom, probe) = stats_session(&[9_000, 8_000, 7_000]);
        let (handle, highlight) = {
            let signals = probe.0.borrow();
            let signals = signals.as_ref().unwrap();
            (signals.handle, signals.highlight)
        };
        let after_setup = list::row_computations();
        assert!(after_setup >= 1, "the rows were computed at least once");

        let best = row_highlight(&dom, handle, "best single");
        dom.in_runtime(|| highlight.toggle(best.clone()));
        settle(&mut dom);
        dom.in_runtime(|| highlight.toggle(best.clone()));
        settle(&mut dom);
        assert_eq!(
            list::row_computations(),
            after_setup,
            "two highlight redraws recomputed no rows"
        );

        record(&dom, handle, 6_000);
        settle(&mut dom);
        assert_eq!(
            list::row_computations(),
            after_setup + 1,
            "one new solve means one recomputation"
        );
    }

    // ---- another tab changing the stored log ----

    #[test]
    fn a_log_that_is_ready_goes_read_only_when_another_tab_changes_the_store() {
        assert_eq!(
            phase_after_storage_event(SolveLogPhase::Ready),
            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere)
        );
    }

    #[test]
    fn a_log_that_is_loading_or_already_read_only_keeps_its_phase_on_a_storage_event() {
        for phase in [
            SolveLogPhase::Loading,
            SolveLogPhase::ReadOnly(ReadOnlyReason::Unreadable),
            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere),
        ] {
            assert_eq!(phase_after_storage_event(phase), phase, "{phase:?}");
        }
    }

    #[test]
    fn the_two_read_only_reasons_have_different_notices() {
        assert_eq!(
            ReadOnlyReason::Unreadable.notice(),
            "Saved solves could not be read; new solves are not being saved."
        );
        assert_eq!(
            ReadOnlyReason::ChangedElsewhere.notice(),
            "Solves were changed in another tab; new solves here are not being saved, and reloading to continue discards them."
        );
    }

    #[test]
    fn a_change_from_another_tab_stops_saving_and_shows_the_notice() {
        let memory = Memory::new();
        let probe = Probe::default();
        let mut dom = VirtualDom::new(ListHarness)
            .with_root_context(LocalStore::new(memory.clone()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let handle = probe.0.get().unwrap();
        record(&dom, handle, 9_000);
        settle(&mut dom);
        assert_eq!(dom.in_runtime(|| handle.phase()), SolveLogPhase::Ready);
        assert_eq!(raw_times(&memory.stored_log().unwrap()), [9_000]);

        // What the receive loop does for a message from the script.
        dom.in_runtime(|| storage_changed(handle.phase, handle.watch));
        let drawn = rendered(&mut dom);
        assert_eq!(
            dom.in_runtime(|| handle.phase()),
            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere)
        );
        assert!(
            drawn.contains("Solves were changed in another tab; new solves here are not being saved, and reloading to continue discards them."),
            "{drawn}"
        );
        assert!(
            !drawn.contains("Saved solves could not be read"),
            "the notice names the right reason: {drawn}"
        );

        // This tab still works in memory but no longer writes.
        record(&dom, handle, 8_000);
        settle(&mut dom);
        assert_eq!(raw_times(&snapshot(&dom, handle)), [9_000, 8_000]);
        assert_eq!(
            raw_times(&memory.stored_log().unwrap()),
            [9_000],
            "the stored log is what the other tab left"
        );
    }

    #[test]
    fn a_storage_event_before_the_log_is_ready_changes_nothing() {
        let memory = Memory::new().with_closed_reads();
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        assert_eq!(dom.in_runtime(|| handle.phase()), SolveLogPhase::Loading);
        dom.in_runtime(|| storage_changed(handle.phase, handle.watch));
        assert_eq!(dom.in_runtime(|| handle.phase()), SolveLogPhase::Loading);
    }

    #[test]
    fn the_listener_script_hears_storage_events_for_the_solve_log_key_only() {
        let script = storage_listener_script(&storage_key(SOLVES_STORAGE_NAME));
        assert!(
            script.starts_with("const key = \"cubeccino.v1.solves\";"),
            "{script}"
        );
        assert!(script.contains("window.addEventListener(\"storage\", onStorage);"));
        assert!(script.contains("event.key === key"), "the exact key");
        assert!(
            script.contains("event.key === null"),
            "clear() removes it too"
        );
        assert!(script.contains("event.storageArea === window.localStorage"));
        assert!(script.contains("dioxus.send(\"changed\");"));
        assert!(script.contains("await dioxus.recv();"));
        assert!(script.contains("window.removeEventListener(\"storage\", onStorage);"));
        assert!(script.ends_with("return null;"));
    }

    #[test]
    fn the_listener_script_embeds_the_key_as_a_json_string() {
        let script = storage_listener_script("a\"; alert(1); (\"");
        assert!(
            script.starts_with("const key = \"a\\\"; alert(1); (\\\"\";"),
            "{script}"
        );
    }

    #[test]
    fn the_listener_key_is_the_key_the_log_is_saved_under() {
        assert_eq!(storage_key(SOLVES_STORAGE_NAME), "cubeccino.v1.solves");
        let memory = Memory::new();
        memory.seed(&storage_key(SOLVES_STORAGE_NAME), "x");
        assert_eq!(memory.stored().as_deref(), Some("x"));
    }

    /// A dialog opened on a solve recorded in memory while the stored history
    /// is still being read: the history arrives in front of it.
    #[test]
    fn the_dialog_number_follows_history_merged_in_while_it_is_open() {
        let stored = recorded_log(&[1_000]);
        let memory = Memory::holding(&serde_json::to_string(&stored).unwrap()).with_closed_reads();
        let probe = DetailProbe::default();
        let mut dom = VirtualDom::new(DialogHarness)
            .with_root_context(LocalStore::new(memory.clone()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let (handle, state) = probe.0.get().unwrap();
        record(&dom, handle, 9_870);
        let id = dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[0].id));
        dom.in_runtime(|| state.open(id));
        let opened = rendered(&mut dom);
        assert!(opened.contains("Solve 1"), "{opened}");

        memory.open_reads();
        let after = settled_output(&mut dom);
        assert!(
            after.contains("Solve 2"),
            "the stored solve is now first, so this is the second: {after}"
        );
    }

    /// The deleted solve is newer than every stored solve, so undoing it after
    /// the history arrives must put it after them, not at the index it held.
    #[test]
    fn undo_after_the_history_arrives_puts_the_only_in_memory_solve_after_it() {
        let stored = recorded_log(&[1_000, 2_000, 3_000]);
        let memory = Memory::holding(&serde_json::to_string(&stored).unwrap()).with_closed_reads();
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        assert_eq!(dom.in_runtime(|| handle.phase()), SolveLogPhase::Loading);

        // The only solve in memory is recorded and deleted while loading.
        record(&dom, handle, 9_000);
        let id = dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[0].id));
        dom.in_runtime(|| handle.delete(id));

        memory.open_reads();
        settle(&mut dom);
        assert_eq!(dom.in_runtime(|| handle.undoable()), Some(id));
        assert_eq!(raw_times(&snapshot(&dom, handle)), [1_000, 2_000, 3_000]);

        dom.in_runtime(|| handle.undo());
        settle(&mut dom);
        assert_eq!(
            raw_times(&snapshot(&dom, handle)),
            [1_000, 2_000, 3_000, 9_000],
            "chronological: the history, then the newer solve"
        );
        assert_eq!(
            raw_times(&memory.stored_log().unwrap()),
            [1_000, 2_000, 3_000, 9_000]
        );
    }

    #[test]
    fn an_undo_with_nothing_stored_still_restores_in_place() {
        let (mut dom, handle) = start(&Memory::new());
        settle(&mut dom);
        for millis in [1_000, 2_000, 3_000] {
            record(&dom, handle, millis);
        }
        let ids: Vec<SolveId> = dom.in_runtime(|| {
            handle.with_log(|log| {
                log.solves_for(Puzzle::Cube3x3)
                    .iter()
                    .map(|s| s.id)
                    .collect()
            })
        });
        dom.in_runtime(|| handle.delete(ids[1]));
        dom.in_runtime(|| handle.undo());
        assert_eq!(raw_times(&snapshot(&dom, handle)), [1_000, 2_000, 3_000]);
    }

    #[test]
    fn changing_a_setting_other_than_the_precision_keeps_the_highlight() {
        let (mut dom, probe) = stats_session(&[9_000, 8_000, 7_000, 10_000, 11_000]);
        let (handle, highlight, settings) = {
            let signals = probe.0.borrow();
            let signals = signals.as_ref().unwrap();
            (signals.handle, signals.highlight, signals.settings)
        };
        let ao5 = row_highlight(&dom, handle, "ao5 current");
        dom.in_runtime(|| highlight.toggle(ao5.clone()));
        settle(&mut dom);
        assert!(dom.in_runtime(|| highlight.is_pressed(ao5.key)));

        dom.in_runtime(|| {
            crate::settings::change_settings(settings, |s| {
                s.timer.inspection = cubeccino_timer::InspectionMode::Wca;
            });
        });
        settle(&mut dom);
        assert!(
            dom.in_runtime(|| highlight.is_pressed(ao5.key)),
            "inspection does not change which solves a statistic covers"
        );
        dom.in_runtime(|| {
            crate::settings::change_settings(settings, |s| s.timer.hold_threshold_ms = 500);
        });
        settle(&mut dom);
        assert!(dom.in_runtime(|| highlight.is_pressed(ao5.key)));

        // The precision does, and still clears it.
        dom.in_runtime(|| {
            crate::settings::change_settings(settings, |s| s.precision = Precision::Thousandths);
        });
        settle(&mut dom);
        assert!(!dom.in_runtime(|| highlight.is_pressed(ao5.key)));
    }

    // ---- confirmed writes, conditional writes and the read watch ----

    const SOLVES_KEY: &str = "cubeccino.v1.solves";

    fn log_text(log: &SolveLog) -> String {
        serde_json::to_string(log).unwrap()
    }

    fn stored_times(memory: &Memory) -> Vec<u32> {
        raw_times(&memory.stored_log().expect("something is saved"))
    }

    fn phase_of(dom: &VirtualDom, handle: SolveLogHandle) -> SolveLogPhase {
        dom.in_runtime(|| handle.phase())
    }

    fn status_of(dom: &VirtualDom, handle: SolveLogHandle) -> SaveStatus {
        dom.in_runtime(|| handle.save_status())
    }

    /// `log` with one more 3x3 solve on the end, as another tab would write.
    fn with_solve(log: &SolveLog, millis: u32) -> SolveLog {
        let mut next = log.clone();
        record_into(
            &mut next,
            finished(millis, Penalty::None),
            Puzzle::Cube3x3,
            scramble(),
            SessionId::generate,
            SolveId::generate(),
        )
        .unwrap();
        next
    }

    #[test]
    fn a_tab_with_a_stale_baseline_cannot_overwrite_another_tabs_save() {
        // Two tabs, two `VirtualDom`s over one shared backend: each has its own
        // signals and effects, and the backend is the only thing they share,
        // as two tabs share `localStorage`.
        let memory = Memory::holding(&log_text(&recorded_log(&[1_000])));
        let (mut dom_a, a) = start(&memory);
        let (mut dom_b, b) = start(&memory);
        settle(&mut dom_a);
        settle(&mut dom_b);
        assert_eq!(phase_of(&dom_a, a), SolveLogPhase::Ready);
        assert_eq!(phase_of(&dom_b, b), SolveLogPhase::Ready);

        record(&dom_a, a, 2_000);
        settle(&mut dom_a);
        assert_eq!(stored_times(&memory), [1_000, 2_000]);

        // B saves before any storage event reaches it.
        record(&dom_b, b, 3_000);
        settle(&mut dom_b);
        assert_eq!(
            stored_times(&memory),
            [1_000, 2_000],
            "A's solve was not overwritten"
        );
        assert_eq!(
            phase_of(&dom_b, b),
            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere)
        );
        assert_eq!(
            raw_times(&snapshot(&dom_b, b)),
            [1_000, 3_000],
            "B still shows its own solve"
        );

        // B stays read-only; nothing it does later is written either.
        record(&dom_b, b, 4_000);
        settle(&mut dom_b);
        assert_eq!(stored_times(&memory), [1_000, 2_000]);
        assert_eq!(phase_of(&dom_a, a), SolveLogPhase::Ready);
    }

    #[test]
    fn a_save_expects_the_text_as_it_was_read_not_as_it_would_be_written() {
        // Valid JSON for the same log, spelled with extra whitespace.
        let stored = recorded_log(&[1_000]);
        let spelled = format!("  {}  ", log_text(&stored));
        let memory = Memory::holding(&spelled);
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        record(&dom, handle, 2_000);
        settle(&mut dom);
        assert_eq!(phase_of(&dom, handle), SolveLogPhase::Ready);
        assert_eq!(stored_times(&memory), [1_000, 2_000]);

        // The next save expects the text just written.
        record(&dom, handle, 3_000);
        settle(&mut dom);
        assert_eq!(stored_times(&memory), [1_000, 2_000, 3_000]);
        assert_eq!(phase_of(&dom, handle), SolveLogPhase::Ready);
    }

    #[test]
    fn an_event_during_the_read_discards_it_and_reads_again_before_merging() {
        let stored = recorded_log(&[1_000]);
        let memory = Memory::holding(&log_text(&stored)).with_closed_reads();
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        record(&dom, handle, 9_000);

        // Another tab writes, and its event arrives, while the read is out.
        let newer = with_solve(&stored, 2_000);
        memory.seed(SOLVES_KEY, &log_text(&newer));
        dom.in_runtime(|| storage_changed(handle.phase, handle.watch));
        memory.open_reads();
        settle(&mut dom);

        assert_eq!(memory.reads.load(Ordering::SeqCst), 2, "it read again");
        assert_eq!(phase_of(&dom, handle), SolveLogPhase::Ready);
        assert_eq!(
            raw_times(&snapshot(&dom, handle)),
            [1_000, 2_000, 9_000],
            "the other tab's solve and this tab's pending one, not the stale read"
        );
        assert_eq!(
            stored_times(&memory),
            [1_000, 2_000, 9_000],
            "saved over the fresh read, not the stale one"
        );
    }

    #[test]
    fn events_on_three_reads_in_a_row_leave_the_log_read_only_with_this_tabs_solves() {
        let stored = recorded_log(&[1_000]);
        let memory = Memory::holding(&log_text(&stored)).with_closed_reads();
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        record(&dom, handle, 9_000);

        for read in 1..=3 {
            dom.in_runtime(|| storage_changed(handle.phase, handle.watch));
            memory.release_one_read();
            settle(&mut dom);
            if read < 3 {
                assert_eq!(
                    phase_of(&dom, handle),
                    SolveLogPhase::Loading,
                    "read {read} was thrown away and another began"
                );
            }
        }
        assert_eq!(memory.reads.load(Ordering::SeqCst), 3);
        assert_eq!(
            phase_of(&dom, handle),
            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere)
        );
        assert_eq!(
            raw_times(&snapshot(&dom, handle)),
            [9_000],
            "this tab's solve is kept and no stale read was merged"
        );
        record(&dom, handle, 9_500);
        settle(&mut dom);
        assert_eq!(memory.stored_log(), Some(stored), "nothing was written");
    }

    #[test]
    fn a_quiet_read_is_merged_after_an_earlier_one_was_thrown_away() {
        let stored = recorded_log(&[1_000]);
        let memory = Memory::holding(&log_text(&stored)).with_closed_reads();
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        dom.in_runtime(|| storage_changed(handle.phase, handle.watch));
        memory.release_one_read();
        settle(&mut dom);
        assert_eq!(phase_of(&dom, handle), SolveLogPhase::Loading);

        // The second read sees no event.
        memory.release_one_read();
        settle(&mut dom);
        assert_eq!(phase_of(&dom, handle), SolveLogPhase::Ready);
        assert_eq!(raw_times(&snapshot(&dom, handle)), [1_000]);
        assert_eq!(memory.reads.load(Ordering::SeqCst), 2);
    }

    /// The list over a backend, for tests that read what it draws.
    fn list_over(memory: &Memory) -> (VirtualDom, SolveLogHandle) {
        let probe = Probe::default();
        let mut dom = VirtualDom::new(ListHarness)
            .with_root_context(LocalStore::new(memory.clone()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let handle = probe.0.get().expect("the harness stores its handle");
        (dom, handle)
    }

    #[test]
    fn a_write_that_fails_leaves_the_log_unsaved_and_retries_only_on_request() {
        let memory = Memory::new();
        let (mut dom, handle) = list_over(&memory);
        memory.writes.set_mode(WriteMode::Fail);

        record(&dom, handle, 1_000);
        let drawn = settled_output(&mut dom);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );
        assert!(
            drawn.contains("Recent solves are not saved: storage is full or unavailable."),
            "{drawn}"
        );
        assert!(drawn.contains("Retry saving"), "{drawn}");
        assert_eq!(memory.stored(), None);
        assert_eq!(memory.writes.attempts(), 1);
        assert_eq!(
            raw_times(&snapshot(&dom, handle)),
            [1_000],
            "the solve stays in memory"
        );

        // No automatic retry, however long it is left.
        for _ in 0..3 {
            settle(&mut dom);
        }
        assert_eq!(memory.writes.attempts(), 1);

        // One request makes exactly one attempt, which fails again.
        dom.in_runtime(|| handle.retry_save());
        settle(&mut dom);
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 2);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );

        // Once storage works again a request saves the solve: the baseline had
        // not moved, so the log still differs from what storage holds.
        memory.writes.set_mode(WriteMode::Succeed);
        dom.in_runtime(|| handle.retry_save());
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 3);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saved);
        assert_eq!(stored_times(&memory), [1_000]);
    }

    #[test]
    fn a_new_change_after_a_failed_write_makes_one_new_attempt() {
        let memory = Memory::new();
        let (mut dom, handle) = list_over(&memory);
        memory.writes.set_mode(WriteMode::Fail);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 1);

        memory.writes.set_mode(WriteMode::Succeed);
        record(&dom, handle, 2_000);
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 2);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saved);
        assert_eq!(
            stored_times(&memory),
            [1_000, 2_000],
            "the earlier solve is in the write that finally took"
        );
    }

    #[test]
    fn nothing_is_unsaved_or_shown_while_writes_succeed() {
        let memory = Memory::new();
        let (mut dom, handle) = list_over(&memory);
        record(&dom, handle, 1_000);
        let drawn = settled_output(&mut dom);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saved);
        assert!(!drawn.contains("are not saved"), "{drawn}");
        assert!(!drawn.contains("Retry saving"), "{drawn}");
    }

    #[test]
    fn overlapping_saves_are_coalesced_and_written_in_order() {
        let memory = Memory::new();
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        memory.writes.set_mode(WriteMode::Hold);

        record(&dom, handle, 1_000);
        settle(&mut dom);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saving);
        record(&dom, handle, 2_000);
        settle(&mut dom);
        record(&dom, handle, 3_000);
        settle(&mut dom);
        assert_eq!(
            memory.writes.attempts(),
            1,
            "changes made while a write is out wait for it"
        );

        memory.writes.set_mode(WriteMode::Succeed);
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 2, "one more write holds the rest");
        let applied: Vec<Vec<u32>> = memory
            .writes
            .applied()
            .iter()
            .map(|text| raw_times(&serde_json::from_str(text).unwrap()))
            .collect();
        assert_eq!(applied, [vec![1_000], vec![1_000, 2_000, 3_000]]);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saved);
    }

    #[test]
    fn a_failed_read_of_the_baseline_text_still_leaves_no_write_without_one() {
        // Nothing is stored and reads work: the baseline is "nothing", and the
        // first save writes only if still nothing is there.
        let memory = Memory::new();
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        memory.seed(SOLVES_KEY, &log_text(&recorded_log(&[5_000])));
        record(&dom, handle, 1_000);
        settle(&mut dom);
        assert_eq!(
            stored_times(&memory),
            [5_000],
            "another tab got there first"
        );
        assert_eq!(
            phase_of(&dom, handle),
            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere)
        );
    }

    #[test]
    fn an_unsaved_notice_goes_when_the_unsaved_solve_is_deleted() {
        let memory = Memory::holding(&log_text(&recorded_log(&[500])));
        let (mut dom, handle) = list_over(&memory);
        memory.writes.set_mode(WriteMode::Fail);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );

        // The log is back to what storage holds. (Deleting a first-ever solve
        // would not do: its session stays, and differs from an empty store.)
        let id = dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[1].id));
        dom.in_runtime(|| handle.delete(id));
        settle(&mut dom);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saved);
        assert_eq!(memory.writes.attempts(), 1, "clearing it writes nothing");
    }

    #[test]
    fn a_failure_stays_while_the_log_still_differs_from_storage() {
        let memory = Memory::holding(&log_text(&recorded_log(&[500])));
        let (mut dom, handle) = list_over(&memory);
        memory.writes.set_mode(WriteMode::Fail);
        record(&dom, handle, 1_000);
        record(&dom, handle, 2_000);
        settle(&mut dom);
        let id = dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[1].id));
        dom.in_runtime(|| handle.delete(id));
        settle(&mut dom);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Unsaved(SaveFailure::Storage),
            "one solve is still unsaved"
        );
    }

    #[test]
    fn a_conflict_found_on_save_shows_the_read_only_notice_and_no_save_notice() {
        let memory = Memory::holding(&log_text(&recorded_log(&[1_000])));
        let (mut dom_a, a) = list_over(&memory);
        let (mut dom_b, b) = list_over(&memory);
        record(&dom_a, a, 2_000);
        settle(&mut dom_a);

        record(&dom_b, b, 3_000);
        let drawn = settled_output(&mut dom_b);
        assert_eq!(
            phase_of(&dom_b, b),
            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere)
        );
        assert!(
            drawn.contains(ReadOnlyReason::ChangedElsewhere.notice()),
            "{drawn}"
        );
        assert!(!drawn.contains("are not saved"), "{drawn}");
        assert!(!drawn.contains(RETRY_SAVE_LABEL), "{drawn}");
        assert_eq!(status_of(&dom_b, b), SaveStatus::Saved);
    }

    #[test]
    fn an_event_after_the_read_completed_makes_the_log_read_only_before_any_write() {
        // The read completed and was merged; the other tab wrote just after
        // it, and its event reaches this tab later.
        let memory = Memory::holding(&log_text(&recorded_log(&[1_000])));
        let (mut dom, handle) = start(&memory);
        settle(&mut dom);
        assert_eq!(phase_of(&dom, handle), SolveLogPhase::Ready);
        memory.seed(SOLVES_KEY, &log_text(&recorded_log(&[1_000, 2_000])));

        dom.in_runtime(|| storage_changed(handle.phase, handle.watch));
        assert_eq!(
            phase_of(&dom, handle),
            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere),
            "the event stops saving before anything is attempted"
        );
        record(&dom, handle, 3_000);
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 0, "nothing was written");
        assert_eq!(stored_times(&memory), [1_000, 2_000]);
    }

    #[test]
    fn a_write_refused_after_the_user_reverted_leaves_the_log_saved() {
        let memory = Memory::holding(&log_text(&recorded_log(&[500])));
        let (mut dom, handle) = list_over(&memory);
        memory.writes.set_mode(WriteMode::Hold);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        let id = dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[1].id));
        dom.in_runtime(|| handle.delete(id));
        settle(&mut dom);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saving);

        memory.writes.set_mode(WriteMode::Fail);
        settle(&mut dom);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Saved,
            "the log is what storage confirmed again"
        );
        assert_eq!(memory.writes.attempts(), 1, "and nothing is retried");
    }

    #[test]
    fn a_newer_snapshot_that_came_in_behind_a_refused_write_gets_one_attempt() {
        let memory = Memory::new();
        let (mut dom, handle) = list_over(&memory);
        memory.writes.set_mode(WriteMode::Hold);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        record(&dom, handle, 2_000);
        settle(&mut dom);

        memory.writes.set_mode(WriteMode::Fail);
        settle(&mut dom);
        let attempted: Vec<Vec<u32>> = memory
            .writes
            .attempted()
            .iter()
            .map(|text| raw_times(&serde_json::from_str(text).unwrap()))
            .collect();
        assert_eq!(attempted, [vec![1_000], vec![1_000, 2_000]]);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );
        for _ in 0..3 {
            settle(&mut dom);
        }
        assert_eq!(
            memory.writes.attempts(),
            2,
            "no snapshot is retried by itself"
        );
    }

    #[test]
    fn a_newer_snapshot_that_the_store_accepts_is_saved_after_a_refused_one() {
        let memory = Memory::new();
        let (mut dom, handle) = list_over(&memory);
        memory.writes.set_mode(WriteMode::Hold);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        record(&dom, handle, 2_000);
        settle(&mut dom);

        memory.writes.fail_next(1);
        memory.writes.set_mode(WriteMode::Succeed);
        settle(&mut dom);
        assert_eq!(stored_times(&memory), [1_000, 2_000]);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saved);
        assert_eq!(memory.writes.attempts(), 2);
    }

    #[test]
    fn two_tabs_that_both_pass_the_check_both_stop_saving_and_the_loser_keeps_its_solves() {
        // Both tabs hold the baseline [X]. A saves [X, A]. B's write passed its
        // own check before A's reached it, so it replaced A's text in storage:
        // that is simulated by writing [X, B] directly, the one thing the
        // atomic in-memory backend cannot do. Each tab then hears of the
        // other's write.
        let base = recorded_log(&[1_000]);
        let memory = Memory::holding(&log_text(&base));
        let (mut dom_a, a) = start(&memory);
        let (mut dom_b, b) = start(&memory);
        settle(&mut dom_a);
        settle(&mut dom_b);

        record(&dom_a, a, 2_000);
        settle(&mut dom_a);
        assert_eq!(stored_times(&memory), [1_000, 2_000]);
        record(&dom_b, b, 3_000);
        memory.seed(SOLVES_KEY, &log_text(&with_solve(&base, 3_000)));

        dom_a.in_runtime(|| storage_changed(a.phase, a.watch));
        dom_b.in_runtime(|| storage_changed(b.phase, b.watch));
        settle(&mut dom_a);
        settle(&mut dom_b);
        let read_only = SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere);
        assert_eq!(phase_of(&dom_a, a), read_only);
        assert_eq!(phase_of(&dom_b, b), read_only);
        assert_eq!(
            raw_times(&snapshot(&dom_a, a)),
            [1_000, 2_000],
            "the replaced solve survives in the earlier tab's memory"
        );

        // Neither tab writes again.
        let attempts = memory.writes.attempts();
        record(&dom_a, a, 4_000);
        record(&dom_b, b, 5_000);
        settle(&mut dom_a);
        settle(&mut dom_b);
        assert_eq!(memory.writes.attempts(), attempts);
        assert_eq!(stored_times(&memory), [1_000, 3_000]);
    }

    #[test]
    fn the_list_opens_the_dialog_but_does_not_draw_it() {
        // The page layer draws the dialog: inside the sidebar it would sit in
        // the sheet's stacking context, under the header's toggles.
        let probe = PruneProbe::default();
        let mut dom = VirtualDom::new(PruneHarness)
            .with_root_context(LocalStore::new(Memory::new()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let (handle, state, _) = probe.0.get().unwrap();
        record(&dom, handle, 9_870);
        let id = dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[0].id));
        dom.in_runtime(|| state.open(id));
        let drawn = settled_output(&mut dom);
        assert_eq!(dom.in_runtime(|| state.current()), Some(id));
        assert!(!drawn.contains("Solve 1"), "{drawn}");
    }

    const ARIA_DISABLED_SET: &str = "name: \"aria-disabled\", ns: None, value: Text(\"true\")";

    #[test]
    fn the_retry_button_stays_mounted_and_inactive_while_a_retry_runs() {
        let memory = Memory::new();
        let (mut dom, handle) = list_over(&memory);
        memory.writes.set_mode(WriteMode::Fail);
        record(&dom, handle, 1_000);
        let first = settled_output(&mut dom);
        assert!(first.contains(RETRY_SAVE_LABEL), "{first}");
        assert!(!first.contains(ARIA_DISABLED_SET), "{first}");

        // A retry begins and is held in flight.
        memory.writes.set_mode(WriteMode::Hold);
        dom.in_runtime(|| handle.retry_save());
        let retrying = settled_output(&mut dom);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Retrying(SaveFailure::Storage)
        );
        assert!(
            retrying.contains(ARIA_DISABLED_SET),
            "the button is marked inactive: {retrying}"
        );
        assert!(
            !retrying.contains("ReplaceWith") && !retrying.contains("Remove {"),
            "nothing is taken out of the page, so the focused button stays: {retrying}"
        );

        // Activating it again starts nothing.
        let attempts = memory.writes.attempts();
        dom.in_runtime(|| handle.retry_save());
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), attempts);

        // The retry fails again: the same button, active again.
        memory.writes.set_mode(WriteMode::Fail);
        let failed = settled_output(&mut dom);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );
        assert!(
            failed.contains("name: \"aria-disabled\", ns: None, value: None"),
            "{failed}"
        );
        assert!(
            !failed.contains("ReplaceWith") && !failed.contains("Remove {"),
            "{failed}"
        );
    }

    #[test]
    fn the_list_container_that_takes_focus_when_the_notice_goes_is_registered_on_mount() {
        let production = include_str!("list.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        assert!(production.contains("onmounted: move |event| list_target.set(Some(event.data()))"));
        assert!(production.contains("tabindex: \"-1\""));
        let flat = production.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(flat.contains(
            "use_focus_return( move || solves.save_status(), held, target, \"solve list\", focus_place, );"
        ));
        assert!(production.contains("onfocus: move |_| held.set(ButtonFocus::Held)"));
        assert!(!production.contains("onblur"));
    }

    #[test]
    fn the_list_focus_target_shows_a_focus_ring_inside_its_box() {
        let classes: Vec<&str> = list::LIST_TARGET_CLASS.split_whitespace().collect();
        for class in [
            "focus-visible:outline-2",
            "focus-visible:-outline-offset-2",
            "focus-visible:outline-accent",
        ] {
            assert!(classes.contains(&class), "the target lacks {class}");
        }
        // An outside ring would be clipped by the scrolling sidebar.
        assert!(
            !classes
                .iter()
                .any(|class| class.starts_with("focus-visible:outline-offset-"))
        );
        let production = include_str!("list.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        assert!(production.contains("class: LIST_TARGET_CLASS"));
        assert!(
            !production.contains("outline-none"),
            "the target would show nothing"
        );
    }

    #[test]
    fn the_notice_stays_up_while_a_newer_snapshot_is_tried_after_a_refused_write() {
        let memory = Memory::new();
        let (mut dom, handle) = list_over(&memory);
        memory.writes.set_mode(WriteMode::Hold);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        record(&dom, handle, 2_000);
        settle(&mut dom);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saving);

        // The first write fails; the second, of the newer snapshot, is held.
        memory.writes.set_mode(WriteMode::FailThenHold);
        let drawn = settled_output(&mut dom);
        assert_eq!(memory.writes.attempts(), 2);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Retrying(SaveFailure::Storage),
            "the notice is up, with its button mounted but inactive"
        );
        assert!(drawn.contains(RETRY_SAVE_LABEL), "{drawn}");
        assert!(drawn.contains(ARIA_DISABLED_SET), "{drawn}");

        memory.writes.set_mode(WriteMode::Succeed);
        settle(&mut dom);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saved);
        assert_eq!(stored_times(&memory), [1_000, 2_000]);
    }

    /// The list over a backend whose replies are timed by `timer`, which the
    /// test fires itself.
    fn list_over_with_timer(
        memory: &Memory,
        timer: &'static crate::storage::testing::ManualTimer,
    ) -> (VirtualDom, SolveLogHandle) {
        let probe = Probe::default();
        let mut dom = VirtualDom::new(ListHarness)
            .with_root_context(LocalStore::new(memory.clone()).with_reply_timer(timer))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let handle = probe.0.get().expect("the harness stores its handle");
        (dom, handle)
    }

    /// The reply timer fires, and the app notices.
    fn time_out_the_reply(dom: &mut VirtualDom, timer: &crate::storage::testing::ManualTimer) {
        timer.fire();
        settle(dom);
    }

    #[test]
    fn a_write_with_no_reply_ends_unsaved_and_a_later_change_is_attempted() {
        let memory = Memory::new();
        let timer = crate::storage::testing::ManualTimer::leaked();
        let (mut dom, handle) = list_over_with_timer(&memory, timer);
        // The write is never answered, as if its script was never dispatched.
        memory.writes.set_mode(WriteMode::Hold);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saving);

        time_out_the_reply(&mut dom, timer);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Unsaved(SaveFailure::Storage),
            "a terminal state, with the notice and Retry"
        );
        assert_eq!(memory.stored(), None);
        assert_eq!(memory.writes.attempts(), 1);

        // Not stuck: the next change is attempted, over the baseline that
        // never advanced.
        memory.writes.set_mode(WriteMode::Succeed);
        record(&dom, handle, 2_000);
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 2);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saved);
        assert_eq!(stored_times(&memory), [1_000, 2_000]);
    }

    #[test]
    fn a_retry_after_a_write_that_landed_but_was_never_answered_succeeds() {
        let memory = Memory::new();
        let timer = crate::storage::testing::ManualTimer::leaked();
        let (mut dom, handle) = list_over_with_timer(&memory, timer);
        // The write takes effect and its reply is lost.
        memory.writes.set_mode(WriteMode::LoseReply);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        time_out_the_reply(&mut dom, timer);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );
        assert_eq!(stored_times(&memory), [1_000], "the write did land");

        // The baseline is still the empty store, which no longer holds. The
        // retry is the same value, which the store holds already: not a
        // conflict with itself.
        memory.writes.set_mode(WriteMode::Succeed);
        dom.in_runtime(|| handle.retry_save());
        settle(&mut dom);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saved);
        assert_eq!(phase_of(&dom, handle), SolveLogPhase::Ready);
        assert_eq!(memory.writes.applied().len(), 1, "nothing is written twice");
    }

    #[test]
    fn a_write_that_landed_unanswered_is_not_a_conflict_with_the_next_save() {
        let memory = Memory::new();
        let timer = crate::storage::testing::ManualTimer::leaked();
        let (mut dom, handle) = list_over_with_timer(&memory, timer);
        // The first solve is written and its reply never comes.
        memory.writes.set_mode(WriteMode::LoseReply);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        time_out_the_reply(&mut dom, timer);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );
        assert_eq!(stored_times(&memory), [1_000], "the write did land");

        // The next solve is a different snapshot over a baseline that never
        // saw the landed write. It is this tab's own write, not another tab's.
        memory.writes.set_mode(WriteMode::Succeed);
        record(&dom, handle, 2_000);
        settle(&mut dom);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saved);
        assert_eq!(phase_of(&dom, handle), SolveLogPhase::Ready);
        assert_eq!(stored_times(&memory), [1_000, 2_000]);

        // And the baseline is confirmed again: another write follows as usual.
        record(&dom, handle, 3_000);
        settle(&mut dom);
        assert_eq!(stored_times(&memory), [1_000, 2_000, 3_000]);
        assert_eq!(phase_of(&dom, handle), SolveLogPhase::Ready);
    }

    #[test]
    fn another_tabs_text_is_still_a_conflict_while_an_unanswered_write_is_pending() {
        let memory = Memory::new();
        let timer = crate::storage::testing::ManualTimer::leaked();
        let (mut dom, handle) = list_over_with_timer(&memory, timer);
        memory.writes.set_mode(WriteMode::LoseReply);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        time_out_the_reply(&mut dom, timer);

        // Another tab wrote something that is neither the confirmed text (an
        // empty store) nor what this tab sent.
        memory.seed(SOLVES_KEY, &log_text(&recorded_log(&[7_000])));
        memory.writes.set_mode(WriteMode::Succeed);
        record(&dom, handle, 2_000);
        settle(&mut dom);
        assert_eq!(
            phase_of(&dom, handle),
            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere)
        );
        assert_eq!(stored_times(&memory), [7_000], "the other tab's text stays");
    }

    #[test]
    fn a_refused_write_wrote_nothing_so_it_is_not_remembered_as_possibly_stored() {
        let memory = Memory::new();
        let timer = crate::storage::testing::ManualTimer::leaked();
        let (mut dom, handle) = list_over_with_timer(&memory, timer);
        memory.writes.set_mode(WriteMode::Fail);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );
        // Text equal to what the refused write sent shows up in storage, from
        // another tab. The refusal means this tab wrote none of it.
        memory.seed(SOLVES_KEY, &log_text(&snapshot(&dom, handle)));
        memory.writes.set_mode(WriteMode::Succeed);
        record(&dom, handle, 2_000);
        settle(&mut dom);
        assert_eq!(
            phase_of(&dom, handle),
            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere)
        );
    }

    #[test]
    fn a_log_back_at_the_confirmed_one_after_an_unanswered_write_is_written_back() {
        let memory = Memory::holding(&log_text(&recorded_log(&[500])));
        let timer = crate::storage::testing::ManualTimer::leaked();
        let (mut dom, handle) = list_over_with_timer(&memory, timer);
        memory.writes.set_mode(WriteMode::LoseReply);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        time_out_the_reply(&mut dom, timer);
        assert_eq!(stored_times(&memory), [500, 1_000], "the write landed");

        // The solve is deleted: the log equals what was last confirmed, but
        // storage may hold the unanswered write, so it must not read `Saved`
        // until the confirmed log is written back.
        memory.writes.set_mode(WriteMode::Succeed);
        let id = dom.in_runtime(|| handle.with_log(|log| log.solves_for(Puzzle::Cube3x3)[1].id));
        dom.in_runtime(|| handle.delete(id));
        settle(&mut dom);
        assert_eq!(stored_times(&memory), [500]);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saved);
        assert_eq!(phase_of(&dom, handle), SolveLogPhase::Ready);
    }

    #[test]
    fn a_log_equal_to_the_confirmed_one_is_saved_while_a_write_is_unconfirmed() {
        let log = recorded_log(&[1_000]);
        let confirmed = stored_as(&log);
        assert_eq!(
            save_decision(SolveLogPhase::Ready, &log, Some(&confirmed)),
            SolveSave::Skip
        );
        let unconfirmed = confirmed.after_unanswered_write("sent".to_owned());
        assert_eq!(
            save_decision(SolveLogPhase::Ready, &log, Some(&unconfirmed)),
            SolveSave::Save,
            "storage may hold what was sent"
        );
        assert_eq!(
            unconfirmed.expected().attempted,
            Some("sent"),
            "and the next write goes ahead over it"
        );
        assert_eq!(
            unconfirmed.expected().confirmed,
            unconfirmed.text.as_deref()
        );
    }

    /// A write lands, then its answer is an error: the next, different
    /// snapshot must not read the landed write as another tab's.
    fn a_landed_write_answered_with_an_error_is_not_a_conflict(mode: WriteMode) {
        let memory = Memory::new();
        let (mut dom, handle) = list_over(&memory);
        memory.writes.set_mode(mode);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        assert_eq!(
            status_of(&dom, handle),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );
        assert_eq!(stored_times(&memory), [1_000], "the write did land");

        memory.writes.set_mode(WriteMode::Succeed);
        record(&dom, handle, 2_000);
        settle(&mut dom);
        assert_eq!(status_of(&dom, handle), SaveStatus::Saved);
        assert_eq!(phase_of(&dom, handle), SolveLogPhase::Ready);
        assert_eq!(stored_times(&memory), [1_000, 2_000]);
    }

    #[test]
    fn a_script_error_after_a_landed_write_is_not_a_conflict_with_the_next_save() {
        a_landed_write_answered_with_an_error_is_not_a_conflict(WriteMode::LandThenScriptError);
    }

    #[test]
    fn an_unreadable_reply_after_a_landed_write_is_not_a_conflict_with_the_next_save() {
        a_landed_write_answered_with_an_error_is_not_a_conflict(WriteMode::LandThenReplyError);
    }

    #[test]
    fn another_tabs_text_is_still_a_conflict_after_a_script_error() {
        let memory = Memory::new();
        let (mut dom, handle) = list_over(&memory);
        memory.writes.set_mode(WriteMode::LandThenScriptError);
        record(&dom, handle, 1_000);
        settle(&mut dom);
        memory.seed(SOLVES_KEY, &log_text(&recorded_log(&[7_000])));
        memory.writes.set_mode(WriteMode::Succeed);
        record(&dom, handle, 2_000);
        settle(&mut dom);
        assert_eq!(
            phase_of(&dom, handle),
            SolveLogPhase::ReadOnly(ReadOnlyReason::ChangedElsewhere)
        );
    }
}
