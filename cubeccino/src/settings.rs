// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The user's settings: how the timer behaves and how times are shown.
//!
//! [`Settings`] is plain data. [`use_persisted_settings`] keeps one in a
//! signal, restores it from local storage once, and saves every later change.
//! Components read it through [`use_settings`] and [`use_precision`], and the
//! app pushes [`Settings::timer`] into the timer controller.
//!
//! Anything that sets a value, from storage or from a control, goes through
//! [`Settings::sanitized`], so a hand-edited stored value or a stray input
//! cannot produce a hold threshold the timer was never meant to have.

use cubeccino_core::Precision;
use cubeccino_timer::TimerConfig;
use dioxus::logger::tracing::warn;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

use crate::storage::{
    LoadOutcome, LocalStore, SaveStatus, StorageBackend, clear_stale_failure, save_in_background,
};
use crate::timer::controller::TimerHandle;

/// The name the settings are saved under (`cubeccino.v1.settings`).
const SETTINGS_STORAGE_NAME: &str = "settings";

/// The longest hold threshold the settings allow, in milliseconds.
pub const HOLD_THRESHOLD_MAX_MS: u32 = 1_000;

/// The step of the hold threshold, in milliseconds. A threshold is always a
/// multiple of it.
pub const HOLD_THRESHOLD_STEP_MS: u32 = 50;

/// What the user can change.
///
/// Every field has a default, so a stored value that lacks one still loads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// How the timer interprets its inputs: inspection and the hold
    /// threshold.
    pub timer: TimerConfig,
    /// How much of the fraction of a second times show. All time text goes
    /// through `cubeccino_core::format_result` and `format_average` with this.
    pub precision: Precision,
}

impl Settings {
    /// The settings with the hold threshold brought into range: at most
    /// [`HOLD_THRESHOLD_MAX_MS`], and the nearest multiple of
    /// [`HOLD_THRESHOLD_STEP_MS`] (halves round up).
    #[must_use]
    pub fn sanitized(self) -> Self {
        let clamped = self.timer.hold_threshold_ms.min(HOLD_THRESHOLD_MAX_MS);
        // `clamped` is at most 1000, so adding half a step cannot overflow.
        let stepped = (clamped + HOLD_THRESHOLD_STEP_MS / 2) / HOLD_THRESHOLD_STEP_MS
            * HOLD_THRESHOLD_STEP_MS;
        Self {
            timer: TimerConfig {
                hold_threshold_ms: stepped.min(HOLD_THRESHOLD_MAX_MS),
                ..self.timer
            },
            ..self
        }
    }
}

/// The hold threshold a range control's text stands for, `None` if it is not a
/// non-negative whole number. The caller's change goes through
/// [`Settings::sanitized`], which brings it into range.
#[must_use]
pub fn hold_threshold_from_input(text: &str) -> Option<u32> {
    text.trim().parse().ok()
}

/// Changes `settings` with `change`, sanitising the result. The signal is only
/// written when the settings actually differ.
pub fn change_settings(mut settings: Signal<Settings>, change: impl FnOnce(&mut Settings)) {
    let mut next = *settings.peek();
    change(&mut next);
    let next = next.sanitized();
    if next != *settings.peek() {
        settings.set(next);
    }
}

/// The settings, provided through context by [`use_persisted_settings`].
#[must_use]
pub fn use_settings() -> Signal<Settings> {
    use_context::<Signal<Settings>>()
}

/// The precision times are shown in. Subscribes the component.
///
/// A memo or effect that needs the precision reads [`use_settings`]'s signal
/// inside itself, so it follows a change; a value read here would be fixed
/// when the memo was created.
#[must_use]
pub fn use_precision() -> Precision {
    use_settings().read().precision
}

/// Keeps the timer's configuration in step with `settings`.
///
/// The effect reads the signal, so it runs for the restored settings and for
/// every change, and calls [`TimerHandle::set_config`], which never disturbs a
/// solve in progress.
pub fn use_timer_config(settings: Signal<Settings>, timer: TimerHandle) {
    use_effect(move || timer.set_config(settings().timer));
}

/// Where the restore of the settings from storage has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsRestore {
    /// The read has not finished and the settings are still the defaults.
    Restoring,
    /// The user changed a setting before the read finished. Their choice wins
    /// over what is stored.
    UserEdited,
    /// The read has finished. Holds the settings that storage is known to
    /// hold, if known; saving is skipped while the settings equal it.
    Restored(Option<Settings>),
    /// A write got no reply, so it may have landed: storage holds `confirmed`
    /// (if that is known) or `attempted`, and which is not known.
    ///
    /// Settings equal to `confirmed` are still written, to put storage back to
    /// what it is known to hold, and nothing reads as saved until a write is
    /// confirmed, which makes the baseline `Restored` again.
    Uncertain {
        /// What storage held when last confirmed, if known.
        confirmed: Option<Settings>,
        /// What the unanswered write sent.
        attempted: Settings,
    },
}

/// Whether to write the settings to storage now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsSave {
    /// Leave storage as it is.
    Skip,
    /// Write the settings.
    Save,
}

/// The phase after the settings became `current`.
///
/// Settings that differ from the defaults while the read is pending can only
/// be the user's.
fn phase_after_change(phase: SettingsRestore, current: Settings) -> SettingsRestore {
    match phase {
        SettingsRestore::Restoring if current != Settings::default() => SettingsRestore::UserEdited,
        other => other,
    }
}

/// The settings to use once the read has finished with `loaded`.
///
/// A stored value replaces untouched defaults, sanitised. Anything else keeps
/// the current settings: the user's edit, or the defaults when nothing could
/// be read.
fn restored_settings(
    phase: SettingsRestore,
    current: Settings,
    loaded: &LoadOutcome<Settings>,
) -> Settings {
    match (phase, loaded) {
        (SettingsRestore::Restoring, LoadOutcome::Loaded(stored)) => stored.sanitized(),
        _ => current,
    }
}

/// The baseline to record once the read has finished with `loaded`.
///
/// A stored value is the baseline, as the settings use it (sanitised), so it
/// is not written straight back. When nothing was read, an untouched default
/// is the baseline, so it is never written, and neither is unreadable text
/// until the user changes something; after a user edit there is no baseline,
/// so the choice is saved even when it equals the default. A `Restored` phase
/// does not occur here and keeps its baseline.
fn baseline_after_read(phase: SettingsRestore, loaded: &LoadOutcome<Settings>) -> Option<Settings> {
    match (phase, loaded) {
        (SettingsRestore::Restored(baseline), _) => baseline,
        (SettingsRestore::Uncertain { confirmed, .. }, _) => confirmed,
        (_, LoadOutcome::Loaded(stored)) => Some(stored.sanitized()),
        (SettingsRestore::Restoring, LoadOutcome::Absent | LoadOutcome::Unreadable) => {
            Some(Settings::default())
        }
        (SettingsRestore::UserEdited, LoadOutcome::Absent | LoadOutcome::Unreadable) => None,
    }
}

/// Decides whether `settings` must be written to storage.
///
/// Nothing is saved before the restore has finished, so the defaults cannot
/// overwrite stored settings. Afterwards settings equal to the baseline are
/// not written; without a baseline they are.
fn should_save(restore: SettingsRestore, settings: Settings) -> SettingsSave {
    match restore {
        SettingsRestore::Restoring | SettingsRestore::UserEdited => SettingsSave::Skip,
        SettingsRestore::Restored(Some(baseline)) if baseline == settings => SettingsSave::Skip,
        SettingsRestore::Restored(Some(_) | None) | SettingsRestore::Uncertain { .. } => {
            SettingsSave::Save
        }
    }
}

/// Decides whether a change to `settings` calls for a write, as the effect that
/// watches them asks it.
///
/// It differs from [`should_save`] after a write got no reply. Writing the
/// settings back is owed, and a retry or a change makes it; but the effect also
/// runs when the baseline itself changes to say so, and that must not start
/// the write over again by itself. So settings still equal to what was
/// attempted are left until the user changes something or asks to retry, and
/// anything else is written.
fn should_save_after_change(restore: SettingsRestore, settings: Settings) -> SettingsSave {
    match restore {
        SettingsRestore::Uncertain { attempted, .. } if attempted == settings => SettingsSave::Skip,
        other => should_save(other, settings),
    }
}

/// The phase after a write of `attempted` got no reply.
///
/// The baseline last confirmed is kept, with the attempt beside it. Before the
/// restore has finished nothing is written, so there is nothing to note.
const fn after_unanswered_write(restore: SettingsRestore, attempted: Settings) -> SettingsRestore {
    match restore {
        SettingsRestore::Restored(confirmed) | SettingsRestore::Uncertain { confirmed, .. } => {
            SettingsRestore::Uncertain {
                confirmed,
                attempted,
            }
        }
        SettingsRestore::Restoring | SettingsRestore::UserEdited => restore,
    }
}

/// Where saving the settings stands, and the way to try again, provided
/// through context by [`use_persisted_settings`].
#[derive(Clone, Copy)]
pub struct SettingsSaveHandle {
    status: Signal<SaveStatus>,
    retry: Callback<()>,
}

impl SettingsSaveHandle {
    /// Where saving the settings stands. Subscribes the caller.
    #[must_use]
    pub fn status(self) -> SaveStatus {
        *self.status.read()
    }

    /// Makes one attempt to save the settings now.
    ///
    /// For the user to ask after a failed save. Nothing retries by itself, and
    /// this retries once.
    pub fn retry(self) {
        self.retry.call(());
    }

    /// A handle at `status` that retries nothing, for tests that draw the
    /// settings without persistence. Call it inside a component.
    #[cfg(test)]
    pub fn with_status(status: SaveStatus) -> Self {
        Self {
            status: Signal::new(status),
            retry: Callback::new(|()| ()),
        }
    }
}

/// The saving state of the settings, from context.
///
/// Provided by [`use_persisted_settings`], so it is called below it.
#[must_use]
pub fn use_settings_save() -> SettingsSaveHandle {
    use_context::<SettingsSaveHandle>()
}

/// What storage should hold for the settings now, or `None` if it holds it.
fn pending_settings(
    settings: Signal<Settings>,
    restore: Signal<SettingsRestore>,
) -> impl Fn() -> Option<Settings> {
    move || {
        let current = *settings.peek();
        (should_save(*restore.peek(), current) == SettingsSave::Save).then_some(current)
    }
}

/// Records that storage confirmed `saved`: the baseline moves only for a write
/// that took, so a later change back to the old baseline is saved too.
fn confirmed_settings(restore: Signal<SettingsRestore>) -> impl Fn(Settings) {
    move |saved| {
        let mut restore = restore;
        restore.set(SettingsRestore::Restored(Some(saved)));
    }
}

/// Records that a write of the settings got no reply, so storage may hold it.
fn unconfirmed_settings(restore: Signal<SettingsRestore>) -> impl Fn(&Settings) {
    move |attempted| {
        let mut restore = restore;
        let now = *restore.peek();
        restore.set(after_unanswered_write(now, *attempted));
    }
}

/// Creates the settings signal, provides it through context, restores it from
/// the [`LocalStore`] over backend `B` once, and saves every later change.
///
/// A stored value that cannot be read leaves the defaults in place and the
/// stored text untouched until the user changes a setting; then the new
/// settings replace it, which is the point of the change and costs little,
/// unlike a solve log.
///
/// Writes are confirmed: the baseline moves only when storage took the write.
/// A write that fails leaves the settings in memory, the baseline unchanged
/// and the [`SettingsSaveHandle`] in [`SaveStatus::Unsaved`]; nothing retries
/// by itself, a further change makes one new attempt, and so does
/// [`SettingsSaveHandle::retry`].
pub fn use_persisted_settings<B: StorageBackend + Clone + 'static>() -> Signal<Settings> {
    let store = use_context::<LocalStore<B>>();
    let mut settings = use_context_provider(|| Signal::new(Settings::default()));
    let mut restore = use_signal(|| SettingsRestore::Restoring);
    let status = use_signal(|| SaveStatus::Saved);

    let load_store = store.clone();
    use_hook(move || {
        spawn(async move {
            let loaded = load_store
                .load_checked::<Settings>(SETTINGS_STORAGE_NAME)
                .await;
            if loaded == LoadOutcome::Unreadable {
                warn!("saved settings could not be read; the defaults are used");
            }
            // `peek` reads without subscribing: the task must not rerun. The
            // phase is brought up to date first because the effect below may
            // not have observed the user's latest edit yet.
            let current = *settings.peek();
            let phase = phase_after_change(*restore.peek(), current);
            let restored = restored_settings(phase, current, &loaded);
            if restored != current {
                settings.set(restored);
            }
            restore.set(SettingsRestore::Restored(baseline_after_read(
                phase, &loaded,
            )));
        })
    });

    let retry_store = store.clone();
    let retry = use_callback(move |()| {
        save_in_background(
            &retry_store,
            SETTINGS_STORAGE_NAME,
            status,
            pending_settings(settings, restore),
            confirmed_settings(restore),
            unconfirmed_settings(restore),
        );
    });
    use_context_provider(|| SettingsSaveHandle { status, retry });

    // Both signals are read on every run so the effect stays subscribed to
    // both while the restore is pending. The status is not read: a failed save
    // is not retried by rerunning.
    use_effect(move || {
        let current = settings();
        let before = restore();
        let phase = phase_after_change(before, current);
        if phase != before {
            restore.set(phase);
        }
        match should_save_after_change(phase, current) {
            SettingsSave::Save => save_in_background(
                &store,
                SETTINGS_STORAGE_NAME,
                status,
                pending_settings(settings, restore),
                confirmed_settings(restore),
                unconfirmed_settings(restore),
            ),
            // A write that got no reply may have landed, so storage may hold
            // what was sent: the notice stays until a write is confirmed.
            SettingsSave::Skip if matches!(phase, SettingsRestore::Uncertain { .. }) => {}
            // The settings are back to what storage holds, so a failed write
            // that was waiting to be retried no longer matters.
            SettingsSave::Skip => clear_stale_failure(status),
        }
    });
    settings
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::fmt::Write;
    use std::future::Future;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::task::{Poll, Waker};

    use cubeccino_core::Puzzle;
    use cubeccino_timer::InspectionMode;

    use super::*;
    use crate::scramble::ActivePuzzle;
    use crate::solves::list::SolveList;
    use crate::solves::{use_highlighted_solves, use_solve_log};
    use crate::storage::SaveFailure;
    use crate::storage::testing::{WriteMode, Writes};
    use crate::storage::{CompareAndSet, Expected, StorageError};
    use crate::timer::controller::{FinishedSolve, use_timer_controller};
    use crate::timer::display::TimerDisplay;
    use cubeccino_timer::TimerPhase;

    fn wca_thousandths(threshold: u32) -> Settings {
        Settings {
            timer: TimerConfig {
                hold_threshold_ms: threshold,
                inspection: InspectionMode::Wca,
            },
            precision: Precision::Thousandths,
        }
    }

    #[test]
    fn the_defaults_are_the_timer_defaults_and_wca_precision() {
        let defaults = Settings::default();
        assert_eq!(defaults.timer, TimerConfig::default());
        assert_eq!(defaults.precision, Precision::Hundredths);
        assert_eq!(defaults.sanitized(), defaults, "the defaults are in range");
    }

    #[test]
    fn settings_round_trip_through_json() {
        for settings in [
            Settings::default(),
            wca_thousandths(450),
            wca_thousandths(0),
        ] {
            let json = serde_json::to_string(&settings).unwrap();
            assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), settings);
        }
    }

    #[test]
    fn settings_serialise_with_snake_case_names() {
        assert_eq!(
            serde_json::to_string(&wca_thousandths(300)).unwrap(),
            r#"{"timer":{"hold_threshold_ms":300,"inspection":"wca"},"precision":"thousandths"}"#
        );
    }

    #[test]
    fn an_empty_object_and_missing_fields_decode_to_the_defaults() {
        assert_eq!(
            serde_json::from_str::<Settings>("{}").unwrap(),
            Settings::default()
        );
        assert_eq!(
            serde_json::from_str::<Settings>(r#"{"timer":{}}"#).unwrap(),
            Settings::default()
        );
        let only_precision: Settings =
            serde_json::from_str(r#"{"precision":"thousandths"}"#).unwrap();
        assert_eq!(only_precision.precision, Precision::Thousandths);
        assert_eq!(only_precision.timer, TimerConfig::default());
    }

    #[test]
    fn unknown_names_and_wrong_shapes_do_not_decode() {
        for raw in [
            r#"{"precision":"millis"}"#,
            r#"{"timer":{"inspection":"always"}}"#,
            r#"{"timer":{"hold_threshold_ms":-5}}"#,
            "42",
            "[1]",
            "null",
        ] {
            assert!(serde_json::from_str::<Settings>(raw).is_err(), "{raw}");
        }
    }

    fn sanitized_threshold(ms: u32) -> u32 {
        Settings {
            timer: TimerConfig {
                hold_threshold_ms: ms,
                ..TimerConfig::default()
            },
            ..Settings::default()
        }
        .sanitized()
        .timer
        .hold_threshold_ms
    }

    #[test]
    fn a_hold_threshold_is_clamped_to_one_second_and_rounded_to_the_nearest_step() {
        for (given, expected) in [
            (0, 0),
            (24, 0),
            (25, 50),
            (49, 50),
            (50, 50),
            (74, 50),
            (75, 100),
            (300, 300),
            (975, 1_000),
            (1_000, 1_000),
            (1_001, 1_000),
            (4_000, 1_000),
            (u32::MAX, 1_000),
        ] {
            assert_eq!(sanitized_threshold(given), expected, "{given} ms");
        }
    }

    #[test]
    fn sanitising_keeps_inspection_and_precision_and_is_idempotent() {
        let settings = wca_thousandths(130).sanitized();
        assert_eq!(settings.timer.inspection, InspectionMode::Wca);
        assert_eq!(settings.precision, Precision::Thousandths);
        assert_eq!(settings.timer.hold_threshold_ms, 150);
        assert_eq!(settings.sanitized(), settings);
    }

    #[test]
    fn control_text_is_a_threshold_only_when_it_is_a_whole_non_negative_number() {
        assert_eq!(hold_threshold_from_input("250"), Some(250));
        assert_eq!(hold_threshold_from_input(" 250 "), Some(250));
        assert_eq!(hold_threshold_from_input("0"), Some(0));
        for text in ["", "-50", "2.5", "abc", "1e3", "99999999999"] {
            assert_eq!(hold_threshold_from_input(text), None, "{text:?}");
        }
    }

    #[test]
    fn untouched_defaults_become_user_edited_only_once_they_differ() {
        let defaults = Settings::default();
        assert_eq!(
            phase_after_change(SettingsRestore::Restoring, defaults),
            SettingsRestore::Restoring
        );
        assert_eq!(
            phase_after_change(SettingsRestore::Restoring, wca_thousandths(300)),
            SettingsRestore::UserEdited
        );
        assert_eq!(
            phase_after_change(SettingsRestore::UserEdited, defaults),
            SettingsRestore::UserEdited,
            "a user edit stays one even back on the defaults"
        );
        let restored = SettingsRestore::Restored(None);
        assert_eq!(phase_after_change(restored, wca_thousandths(300)), restored);
    }

    #[test]
    fn a_stored_value_replaces_untouched_defaults_sanitised() {
        let stored = LoadOutcome::Loaded(wca_thousandths(4_000));
        let restored = restored_settings(SettingsRestore::Restoring, Settings::default(), &stored);
        assert_eq!(restored, wca_thousandths(1_000));
    }

    #[test]
    fn a_user_edit_wins_over_a_stored_value_and_nothing_stored_keeps_the_current_settings() {
        let edited = wca_thousandths(300);
        let stored = LoadOutcome::Loaded(Settings::default());
        assert_eq!(
            restored_settings(SettingsRestore::UserEdited, edited, &stored),
            edited
        );
        for outcome in [LoadOutcome::Absent, LoadOutcome::Unreadable] {
            assert_eq!(
                restored_settings(SettingsRestore::Restoring, Settings::default(), &outcome),
                Settings::default()
            );
        }
    }

    #[test]
    fn the_baseline_is_the_stored_value_or_the_untouched_default() {
        let stored = LoadOutcome::Loaded(wca_thousandths(130));
        for phase in [SettingsRestore::Restoring, SettingsRestore::UserEdited] {
            assert_eq!(
                baseline_after_read(phase, &stored),
                Some(wca_thousandths(150)),
                "{phase:?}"
            );
        }
        for outcome in [LoadOutcome::Absent, LoadOutcome::Unreadable] {
            assert_eq!(
                baseline_after_read(SettingsRestore::Restoring, &outcome),
                Some(Settings::default()),
                "an untouched default is not written"
            );
            assert_eq!(
                baseline_after_read(SettingsRestore::UserEdited, &outcome),
                None,
                "a user's choice is saved even when it equals the default"
            );
        }
    }

    #[test]
    fn nothing_is_saved_before_the_restore_and_equal_settings_are_not_written() {
        let edited = wca_thousandths(300);
        assert_eq!(
            should_save(SettingsRestore::Restoring, edited),
            SettingsSave::Skip
        );
        assert_eq!(
            should_save(SettingsRestore::UserEdited, edited),
            SettingsSave::Skip
        );
        assert_eq!(
            should_save(SettingsRestore::Restored(Some(edited)), edited),
            SettingsSave::Skip
        );
        assert_eq!(
            should_save(SettingsRestore::Restored(Some(Settings::default())), edited),
            SettingsSave::Save
        );
        assert_eq!(
            should_save(SettingsRestore::Restored(None), Settings::default()),
            SettingsSave::Save
        );
    }

    // ---- headless tests over an in-memory storage backend ----

    /// Whether reads of the backend complete.
    enum ReadGate {
        Open,
        Closed(Option<Waker>),
    }

    #[derive(Clone)]
    struct Memory {
        entries: Arc<Mutex<HashMap<String, String>>>,
        gate: Arc<Mutex<ReadGate>>,
        writes: Writes,
    }

    impl Memory {
        fn new() -> Self {
            Self {
                entries: Arc::default(),
                gate: Arc::new(Mutex::new(ReadGate::Open)),
                writes: Writes::default(),
            }
        }

        fn holding(raw: &str) -> Self {
            let memory = Self::new();
            memory
                .entries
                .lock()
                .unwrap()
                .insert("cubeccino.v1.settings".to_owned(), raw.to_owned());
            memory
        }

        fn with_closed_reads(self) -> Self {
            *self.gate.lock().unwrap() = ReadGate::Closed(None);
            self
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
                .get("cubeccino.v1.settings")
                .cloned()
        }
    }

    impl StorageBackend for Memory {
        fn get(&self, key: &str) -> impl Future<Output = Result<Option<String>, StorageError>> {
            let entries = Arc::clone(&self.entries);
            let gate = Arc::clone(&self.gate);
            let key = key.to_owned();
            std::future::poll_fn(move |context| match &mut *gate.lock().unwrap() {
                ReadGate::Open => Poll::Ready(Ok(entries.lock().unwrap().get(&key).cloned())),
                ReadGate::Closed(waker) => {
                    *waker = Some(context.waker().clone());
                    Poll::Pending
                }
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

    /// The settings signal and save handle the harness hands to the test.
    type SettingsPieces = (Signal<Settings>, SettingsSaveHandle);

    #[derive(Clone, Default)]
    struct Probe(Rc<Cell<Option<SettingsPieces>>>);

    #[component]
    fn SettingsHarness() -> Element {
        let settings = use_persisted_settings::<Memory>();
        use_context::<Probe>()
            .0
            .set(Some((settings, use_settings_save())));
        rsx! {}
    }

    fn start_with_save(memory: &Memory) -> (VirtualDom, Signal<Settings>, SettingsSaveHandle) {
        let probe = Probe::default();
        let mut dom = VirtualDom::new(SettingsHarness)
            .with_root_context(LocalStore::new(memory.clone()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        let (settings, save) = probe.0.get().expect("the harness stores its signals");
        (dom, settings, save)
    }

    fn start(memory: &Memory) -> (VirtualDom, Signal<Settings>) {
        let (dom, settings, _) = start_with_save(memory);
        (dom, settings)
    }

    fn settle(dom: &mut VirtualDom) {
        for _ in 0..8 {
            dom.render_immediate_to_vec();
        }
    }

    fn current(dom: &VirtualDom, settings: Signal<Settings>) -> Settings {
        dom.in_runtime(|| *settings.peek())
    }

    fn stored_settings(memory: &Memory) -> Settings {
        serde_json::from_str(&memory.stored().expect("something is saved")).unwrap()
    }

    #[test]
    fn stored_settings_are_applied_and_not_written_straight_back() {
        let raw = r#"{ "precision": "thousandths", "timer": { "inspection": "wca", "hold_threshold_ms": 450 } }"#;
        let memory = Memory::holding(raw);
        let (mut dom, settings) = start(&memory);
        settle(&mut dom);
        assert_eq!(current(&dom, settings), wca_thousandths(450));
        assert_eq!(
            memory.stored().as_deref(),
            Some(raw),
            "the stored text is untouched"
        );
    }

    #[test]
    fn an_out_of_range_stored_threshold_is_sanitised_when_loaded() {
        let memory = Memory::holding(r#"{"timer":{"hold_threshold_ms":4000}}"#);
        let (mut dom, settings) = start(&memory);
        settle(&mut dom);
        assert_eq!(current(&dom, settings).timer.hold_threshold_ms, 1_000);

        let memory = Memory::holding(r#"{"timer":{"hold_threshold_ms":130}}"#);
        let (mut dom, settings) = start(&memory);
        settle(&mut dom);
        assert_eq!(current(&dom, settings).timer.hold_threshold_ms, 150);
    }

    #[test]
    fn untouched_defaults_are_never_written() {
        let memory = Memory::new();
        let (mut dom, settings) = start(&memory);
        settle(&mut dom);
        assert_eq!(current(&dom, settings), Settings::default());
        assert_eq!(memory.stored(), None);
    }

    #[test]
    fn a_change_after_the_restore_is_saved() {
        let memory = Memory::new();
        let (mut dom, settings) = start(&memory);
        settle(&mut dom);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        assert_eq!(stored_settings(&memory).precision, Precision::Thousandths);
    }

    #[test]
    fn a_change_made_while_the_read_is_pending_wins_and_is_saved() {
        let memory = Memory::holding(r#"{"precision":"thousandths"}"#).with_closed_reads();
        let (mut dom, settings) = start(&memory);
        settle(&mut dom);
        dom.in_runtime(|| {
            change_settings(settings, |s| s.timer.inspection = InspectionMode::Wca);
        });
        settle(&mut dom);
        assert_eq!(
            memory.stored().as_deref(),
            Some(r#"{"precision":"thousandths"}"#),
            "nothing is saved while the read is pending"
        );

        memory.open_reads();
        settle(&mut dom);
        let now = current(&dom, settings);
        assert_eq!(now.timer.inspection, InspectionMode::Wca, "the edit wins");
        assert_eq!(
            now.precision,
            Precision::Hundredths,
            "the stored value did not replace the edited settings"
        );
        assert_eq!(stored_settings(&memory), now);
    }

    #[test]
    fn unreadable_stored_text_is_kept_until_the_user_changes_a_setting() {
        let memory = Memory::holding(r#"{"precision":"millis"}"#);
        let (mut dom, settings) = start(&memory);
        settle(&mut dom);
        assert_eq!(current(&dom, settings), Settings::default());
        assert_eq!(
            memory.stored().as_deref(),
            Some(r#"{"precision":"millis"}"#),
            "the unreadable text is not overwritten by the restore"
        );

        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        assert_eq!(stored_settings(&memory).precision, Precision::Thousandths);
    }

    #[test]
    fn a_user_input_is_sanitised_before_it_is_stored() {
        let memory = Memory::new();
        let (mut dom, settings) = start(&memory);
        settle(&mut dom);
        dom.in_runtime(|| change_settings(settings, |s| s.timer.hold_threshold_ms = 120));
        settle(&mut dom);
        assert_eq!(current(&dom, settings).timer.hold_threshold_ms, 100);
        assert_eq!(stored_settings(&memory).timer.hold_threshold_ms, 100);

        dom.in_runtime(|| change_settings(settings, |s| s.timer.hold_threshold_ms = u32::MAX));
        settle(&mut dom);
        assert_eq!(current(&dom, settings).timer.hold_threshold_ms, 1_000);
    }

    #[test]
    fn a_change_that_leaves_the_settings_equal_writes_nothing() {
        let memory = Memory::new();
        let (mut dom, settings) = start(&memory);
        settle(&mut dom);
        dom.in_runtime(|| change_settings(settings, |s| s.timer.hold_threshold_ms = 310));
        settle(&mut dom);
        // 310 rounds to the default 300, so nothing changed.
        assert_eq!(current(&dom, settings), Settings::default());
        assert_eq!(memory.stored(), None);
    }

    fn save_status(dom: &VirtualDom, save: SettingsSaveHandle) -> SaveStatus {
        dom.in_runtime(|| save.status())
    }

    fn stored_precision(memory: &Memory) -> Option<Precision> {
        memory
            .stored()
            .map(|raw| serde_json::from_str::<Settings>(&raw).unwrap().precision)
    }

    #[test]
    fn a_failed_write_keeps_the_old_baseline_and_is_retried_only_on_request() {
        let memory = Memory::new();
        let (mut dom, settings, save) = start_with_save(&memory);
        settle(&mut dom);
        memory.writes.set_mode(WriteMode::Fail);

        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        assert_eq!(
            save_status(&dom, save),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );
        assert_eq!(memory.stored(), None);
        assert_eq!(memory.writes.attempts(), 1);
        assert_eq!(
            current(&dom, settings).precision,
            Precision::Thousandths,
            "the change stays in effect"
        );

        // No automatic retry, however long it is left.
        for _ in 0..3 {
            settle(&mut dom);
        }
        assert_eq!(memory.writes.attempts(), 1);

        // One request, one attempt, which fails again.
        dom.in_runtime(|| save.retry());
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 2);
        assert_eq!(
            save_status(&dom, save),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );

        // Storage recovers. The baseline never moved, so the settings still
        // differ from it and the retry writes them.
        memory.writes.set_mode(WriteMode::Succeed);
        dom.in_runtime(|| save.retry());
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 3);
        assert_eq!(save_status(&dom, save), SaveStatus::Saved);
        assert_eq!(stored_precision(&memory), Some(Precision::Thousandths));
    }

    #[test]
    fn an_unsaved_notice_goes_when_the_settings_return_to_the_baseline() {
        let memory = Memory::new();
        let (mut dom, settings, save) = start_with_save(&memory);
        settle(&mut dom);
        memory.writes.set_mode(WriteMode::Fail);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        assert_eq!(
            save_status(&dom, save),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );

        // Back to the defaults, which is what storage holds: nothing.
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Hundredths));
        settle(&mut dom);
        assert_eq!(save_status(&dom, save), SaveStatus::Saved);
        assert_eq!(memory.writes.attempts(), 1, "clearing it writes nothing");
    }

    #[test]
    fn a_settings_failure_stays_while_the_settings_still_differ_from_storage() {
        let memory = Memory::new();
        let (mut dom, settings, save) = start_with_save(&memory);
        settle(&mut dom);
        memory.writes.set_mode(WriteMode::Fail);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        dom.in_runtime(|| change_settings(settings, |s| s.timer.inspection = InspectionMode::Wca));
        settle(&mut dom);
        assert_eq!(
            save_status(&dom, save),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );
    }

    #[test]
    fn a_further_change_after_a_failed_write_makes_one_new_attempt() {
        let memory = Memory::new();
        let (mut dom, settings, save) = start_with_save(&memory);
        settle(&mut dom);
        memory.writes.set_mode(WriteMode::Fail);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);

        memory.writes.set_mode(WriteMode::Succeed);
        dom.in_runtime(|| change_settings(settings, |s| s.timer.inspection = InspectionMode::Wca));
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 2);
        assert_eq!(save_status(&dom, save), SaveStatus::Saved);
        assert_eq!(stored_settings(&memory), wca_thousandths(300));
    }

    #[test]
    fn a_confirmed_write_moves_the_baseline_so_a_change_back_is_saved_too() {
        let memory = Memory::new();
        let (mut dom, settings, _) = start_with_save(&memory);
        settle(&mut dom);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        assert_eq!(stored_precision(&memory), Some(Precision::Thousandths));

        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Hundredths));
        settle(&mut dom);
        assert_eq!(stored_precision(&memory), Some(Precision::Hundredths));
    }

    #[test]
    fn overlapping_settings_saves_are_coalesced_and_written_in_order() {
        let memory = Memory::new();
        let (mut dom, settings, save) = start_with_save(&memory);
        settle(&mut dom);
        memory.writes.set_mode(WriteMode::Hold);

        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        assert_eq!(save_status(&dom, save), SaveStatus::Saving);
        dom.in_runtime(|| change_settings(settings, |s| s.timer.inspection = InspectionMode::Wca));
        settle(&mut dom);
        dom.in_runtime(|| change_settings(settings, |s| s.timer.hold_threshold_ms = 500));
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 1);

        memory.writes.set_mode(WriteMode::Succeed);
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 2);
        let applied: Vec<Settings> = memory
            .writes
            .applied()
            .iter()
            .map(|text| serde_json::from_str(text).unwrap())
            .collect();
        assert_eq!(
            applied,
            [
                Settings {
                    precision: Precision::Thousandths,
                    ..Settings::default()
                },
                wca_thousandths(500)
            ]
        );
        assert_eq!(save_status(&dom, save), SaveStatus::Saved);
    }

    /// The solve log handle of the reach harness.
    #[derive(Clone, Default)]
    struct ReachProbe(Rc<Cell<Option<crate::solves::SolveLogHandle>>>);

    /// The timer display and the solve list over the stored settings.
    #[component]
    fn ReachHarness() -> Element {
        use_persisted_settings::<Memory>();
        let handle = use_solve_log::<Memory>();
        use_context_provider(|| handle);
        let puzzle = use_signal(|| Puzzle::Cube3x3);
        use_context_provider(|| ActivePuzzle(puzzle));
        use_highlighted_solves();
        use_context_provider(crate::solves::detail::DetailState::new);
        let on_start = use_callback(|()| {});
        let on_finish = use_callback(|_: FinishedSolve| {});
        let _timer = use_timer_controller(on_start, on_finish);
        use_context::<ReachProbe>().0.set(Some(handle));
        rsx! {
            TimerDisplay {}
            SolveList {}
        }
    }

    fn reach(settings_json: &str) -> String {
        use cubeccino_core::{Penalty, RawTime, ScrambleText, TimingSource, UtcMillis};

        let memory = Memory::holding(settings_json);
        let probe = ReachProbe::default();
        let mut dom = VirtualDom::new(ReachHarness)
            .with_root_context(LocalStore::new(memory))
            .with_root_context(probe.clone());
        // Everything drawn from the first render on: the display changes when
        // the stored settings arrive, before any solve.
        let mut drawn = format!("{:?}", dom.rebuild_to_vec());
        let settle = |dom: &mut VirtualDom, drawn: &mut String| {
            for _ in 0..8 {
                write!(drawn, "{:?}", dom.render_immediate_to_vec())
                    .expect("writing to a String cannot fail");
            }
        };
        settle(&mut dom, &mut drawn);
        let handle = probe.0.get().unwrap();
        dom.in_runtime(|| {
            handle.record_finished(
                FinishedSolve {
                    raw_time: RawTime::from_millis(9_876).unwrap(),
                    penalty: Penalty::None,
                    source: TimingSource::Keyboard,
                    recorded_at: UtcMillis::from_millis(0),
                },
                Puzzle::Cube3x3,
                ScrambleText::new("R U").unwrap(),
            );
        });
        settle(&mut dom, &mut drawn);
        drawn
    }

    #[test]
    fn a_stored_thousandths_precision_reaches_the_timer_display_and_the_list() {
        let drawn = reach(r#"{"precision":"thousandths"}"#);
        assert!(
            drawn.contains("9.876"),
            "the list shows the milliseconds: {drawn}"
        );
        assert!(
            drawn.contains("0.000"),
            "the display shows the milliseconds: {drawn}"
        );
    }

    #[test]
    fn the_default_precision_shows_hundredths_in_the_display_and_the_list() {
        let drawn = reach("{}");
        assert!(drawn.contains("9.87"), "{drawn}");
        assert!(!drawn.contains("9.876"), "{drawn}");
        assert!(drawn.contains("0.00"), "{drawn}");
        assert!(!drawn.contains("0.000"), "{drawn}");
    }

    /// The settings signal and the timer handle of the config harness.
    type ConfigPieces = (Signal<Settings>, TimerHandle);

    /// Hands the config harness's pieces to the test.
    #[derive(Clone, Default)]
    struct ConfigProbe(Rc<Cell<Option<ConfigPieces>>>);

    /// The settings and the timer, wired as the app wires them.
    #[component]
    fn ConfigHarness() -> Element {
        let settings = use_persisted_settings::<Memory>();
        let on_start = use_callback(|()| {});
        let on_finish = use_callback(|_: FinishedSolve| {});
        let timer = use_timer_controller(on_start, on_finish);
        use_timer_config(settings, timer);
        use_context::<ConfigProbe>().0.set(Some((settings, timer)));
        rsx! {}
    }

    fn start_config(memory: &Memory) -> (VirtualDom, Signal<Settings>, TimerHandle) {
        let probe = ConfigProbe::default();
        let mut dom = VirtualDom::new(ConfigHarness)
            .with_root_context(LocalStore::new(memory.clone()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let (settings, timer) = probe.0.get().expect("the harness stores its pieces");
        (dom, settings, timer)
    }

    /// Presses and releases the keyboard trigger from idle, and says what phase
    /// the timer is in a moment later.
    fn press_and_release(dom: &VirtualDom, timer: TimerHandle, held_ms: u64) -> TimerPhase {
        use cubeccino_core::{TimingSource, UtcMillis};
        use cubeccino_timer::{MonotonicMillis, TimerInput};

        use crate::timer::input::RawTimerInput;

        let input = |kind, t: u64| RawTimerInput {
            kind,
            source: TimingSource::Keyboard,
            at: MonotonicMillis::new(t),
            wall_clock: UtcMillis::from_millis(0),
            modifiers: crate::timer::input::PressModifiers::None,
            origin: crate::timer::input::EdgeOrigin::Observed,
        };
        dom.in_runtime(|| {
            let _ = timer.handle_input(input(TimerInput::Press, 1_000));
            let _ = timer.handle_input(input(TimerInput::Release, 1_000 + held_ms));
            timer.view().phase
        })
    }

    #[test]
    fn a_change_to_the_settings_reaches_the_timer_controller() {
        let (mut dom, settings, timer) = start_config(&Memory::new());
        // Defaults: inspection is off, so a long enough hold starts the solve.
        assert_eq!(press_and_release(&dom, timer, 300), TimerPhase::Running);
        dom.in_runtime(|| {
            let _ = timer.handle_input(crate::timer::input::RawTimerInput {
                kind: cubeccino_timer::TimerInput::Cancel,
                source: cubeccino_core::TimingSource::Keyboard,
                at: cubeccino_timer::MonotonicMillis::new(2_000),
                wall_clock: cubeccino_core::UtcMillis::from_millis(0),
                modifiers: crate::timer::input::PressModifiers::None,
                origin: crate::timer::input::EdgeOrigin::Observed,
            });
        });

        dom.in_runtime(|| change_settings(settings, |s| s.timer.inspection = InspectionMode::Wca));
        settle(&mut dom);
        assert_eq!(
            press_and_release(&dom, timer, 300),
            TimerPhase::Inspecting,
            "with inspection on, the same inputs start inspection"
        );
    }

    #[test]
    fn a_stored_inspection_setting_reaches_the_timer_controller_at_start() {
        let memory = Memory::holding(r#"{"timer":{"inspection":"wca"}}"#);
        let (dom, _settings, timer) = start_config(&memory);
        assert_eq!(press_and_release(&dom, timer, 300), TimerPhase::Inspecting);
    }

    #[test]
    fn a_new_hold_threshold_reaches_the_timer_controller() {
        let (mut dom, settings, timer) = start_config(&Memory::new());
        dom.in_runtime(|| change_settings(settings, |s| s.timer.hold_threshold_ms = 1_000));
        settle(&mut dom);
        // 300 ms is no longer a long enough hold: nothing starts.
        assert_eq!(press_and_release(&dom, timer, 300), TimerPhase::Idle);
    }

    #[test]
    fn a_write_refused_after_the_settings_were_reverted_leaves_them_saved() {
        let memory = Memory::new();
        let (mut dom, settings, save) = start_with_save(&memory);
        settle(&mut dom);
        memory.writes.set_mode(WriteMode::Hold);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Hundredths));
        settle(&mut dom);
        assert_eq!(save_status(&dom, save), SaveStatus::Saving);

        memory.writes.set_mode(WriteMode::Fail);
        settle(&mut dom);
        assert_eq!(
            save_status(&dom, save),
            SaveStatus::Saved,
            "storage already holds what the settings are again"
        );
        assert_eq!(memory.writes.attempts(), 1);
    }

    #[test]
    fn a_newer_setting_that_came_in_behind_a_refused_write_gets_one_attempt() {
        let memory = Memory::new();
        let (mut dom, settings, save) = start_with_save(&memory);
        settle(&mut dom);
        memory.writes.set_mode(WriteMode::Hold);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        dom.in_runtime(|| change_settings(settings, |s| s.timer.inspection = InspectionMode::Wca));
        settle(&mut dom);

        memory.writes.set_mode(WriteMode::Fail);
        settle(&mut dom);
        let attempted: Vec<Settings> = memory
            .writes
            .attempted()
            .iter()
            .map(|text| serde_json::from_str(text).unwrap())
            .collect();
        assert_eq!(
            attempted,
            [
                Settings {
                    precision: Precision::Thousandths,
                    ..Settings::default()
                },
                wca_thousandths(300)
            ]
        );
        assert_eq!(
            save_status(&dom, save),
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
    fn a_newer_setting_that_the_store_accepts_is_saved_after_a_refused_one() {
        let memory = Memory::new();
        let (mut dom, settings, save) = start_with_save(&memory);
        settle(&mut dom);
        memory.writes.set_mode(WriteMode::Hold);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        dom.in_runtime(|| change_settings(settings, |s| s.timer.inspection = InspectionMode::Wca));
        settle(&mut dom);

        memory.writes.fail_next(1);
        memory.writes.set_mode(WriteMode::Succeed);
        settle(&mut dom);
        assert_eq!(stored_settings(&memory), wca_thousandths(300));
        assert_eq!(save_status(&dom, save), SaveStatus::Saved);
        assert_eq!(memory.writes.attempts(), 2);
    }

    #[test]
    fn the_notice_stays_up_while_a_newer_setting_is_tried_after_a_refused_write() {
        let memory = Memory::new();
        let (mut dom, settings, save) = start_with_save(&memory);
        settle(&mut dom);
        memory.writes.set_mode(WriteMode::Hold);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        dom.in_runtime(|| change_settings(settings, |s| s.timer.inspection = InspectionMode::Wca));
        settle(&mut dom);
        assert_eq!(save_status(&dom, save), SaveStatus::Saving);

        memory.writes.set_mode(WriteMode::FailThenHold);
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 2);
        assert_eq!(
            save_status(&dom, save),
            SaveStatus::Retrying(SaveFailure::Storage)
        );

        memory.writes.set_mode(WriteMode::Succeed);
        settle(&mut dom);
        assert_eq!(save_status(&dom, save), SaveStatus::Saved);
        assert_eq!(stored_settings(&memory), wca_thousandths(300));
    }

    #[test]
    fn a_settings_write_with_no_reply_ends_unsaved_and_a_later_change_is_attempted() {
        let memory = Memory::new();
        let timer = crate::storage::testing::ManualTimer::leaked();
        let probe = Probe::default();
        let mut dom = VirtualDom::new(SettingsHarness)
            .with_root_context(LocalStore::new(memory.clone()).with_reply_timer(timer))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        let (settings, save) = probe.0.get().expect("the harness stores its signals");
        settle(&mut dom);

        memory.writes.set_mode(WriteMode::Hold);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        assert_eq!(save_status(&dom, save), SaveStatus::Saving);
        timer.fire();
        settle(&mut dom);
        assert_eq!(
            save_status(&dom, save),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );

        memory.writes.set_mode(WriteMode::Succeed);
        dom.in_runtime(|| change_settings(settings, |s| s.timer.inspection = InspectionMode::Wca));
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 2);
        assert_eq!(save_status(&dom, save), SaveStatus::Saved);
        assert_eq!(stored_settings(&memory), wca_thousandths(300));
    }

    /// The settings harness over `memory`, whose replies are timed by `timer`.
    fn start_with_timer(
        memory: &Memory,
        timer: &'static crate::storage::testing::ManualTimer,
    ) -> (VirtualDom, Signal<Settings>, SettingsSaveHandle) {
        let probe = Probe::default();
        let mut dom = VirtualDom::new(SettingsHarness)
            .with_root_context(LocalStore::new(memory.clone()).with_reply_timer(timer))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        let (settings, save) = probe.0.get().expect("the harness stores its signals");
        settle(&mut dom);
        (dom, settings, save)
    }

    #[test]
    fn a_write_that_landed_unanswered_is_written_back_when_the_user_reverted_before_the_check() {
        let memory = Memory::new();
        let timer = crate::storage::testing::ManualTimer::leaked();
        let (mut dom, settings, save) = start_with_timer(&memory, timer);

        // The write lands and its reply is lost; before the timeout the user
        // changes back to what was stored.
        memory.writes.set_mode(WriteMode::LoseReply);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Hundredths));
        settle(&mut dom);
        assert_eq!(stored_precision(&memory), Some(Precision::Thousandths));

        memory.writes.set_mode(WriteMode::Succeed);
        timer.fire();
        settle(&mut dom);
        assert_eq!(
            stored_precision(&memory),
            Some(Precision::Hundredths),
            "storage no longer holds the landed write"
        );
        assert_eq!(save_status(&dom, save), SaveStatus::Saved);
    }

    #[test]
    fn a_write_that_landed_unanswered_is_written_back_when_the_user_reverts_after_the_notice() {
        let memory = Memory::new();
        let timer = crate::storage::testing::ManualTimer::leaked();
        let (mut dom, settings, save) = start_with_timer(&memory, timer);
        memory.writes.set_mode(WriteMode::LoseReply);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        timer.fire();
        settle(&mut dom);
        assert_eq!(
            save_status(&dom, save),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );
        assert_eq!(stored_precision(&memory), Some(Precision::Thousandths));

        // Back to what was last confirmed: the notice must not simply go,
        // while storage holds the other value.
        memory.writes.set_mode(WriteMode::Succeed);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Hundredths));
        settle(&mut dom);
        assert_eq!(stored_precision(&memory), Some(Precision::Hundredths));
        assert_eq!(save_status(&dom, save), SaveStatus::Saved);
    }

    #[test]
    fn an_unanswered_write_with_no_change_stays_unsaved_and_retry_writes_it_again() {
        let memory = Memory::new();
        let timer = crate::storage::testing::ManualTimer::leaked();
        let (mut dom, settings, save) = start_with_timer(&memory, timer);
        memory.writes.set_mode(WriteMode::LoseReply);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        timer.fire();
        settle(&mut dom);
        assert_eq!(
            save_status(&dom, save),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );
        // Nothing retries by itself, however long it is left.
        for _ in 0..3 {
            settle(&mut dom);
        }
        assert_eq!(memory.writes.attempts(), 1);
        assert_eq!(
            save_status(&dom, save),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );

        memory.writes.set_mode(WriteMode::Succeed);
        dom.in_runtime(|| save.retry());
        settle(&mut dom);
        assert_eq!(memory.writes.attempts(), 2);
        assert_eq!(save_status(&dom, save), SaveStatus::Saved);
        assert_eq!(stored_precision(&memory), Some(Precision::Thousandths));
    }

    #[test]
    fn an_unanswered_write_makes_the_baseline_uncertain_and_the_next_confirmed_write_ends_it() {
        let edited = Settings {
            precision: Precision::Thousandths,
            ..Settings::default()
        };
        let confirmed = SettingsRestore::Restored(Some(Settings::default()));
        let uncertain = after_unanswered_write(confirmed, edited);
        assert_eq!(
            uncertain,
            SettingsRestore::Uncertain {
                confirmed: Some(Settings::default()),
                attempted: edited
            }
        );
        // Settings equal to the confirmed ones are still written back.
        assert_eq!(
            should_save(uncertain, Settings::default()),
            SettingsSave::Save
        );
        assert_eq!(should_save(uncertain, edited), SettingsSave::Save);
        // The effect leaves what was attempted for the user or Retry.
        assert_eq!(
            should_save_after_change(uncertain, edited),
            SettingsSave::Skip
        );
        assert_eq!(
            should_save_after_change(uncertain, Settings::default()),
            SettingsSave::Save
        );
        // A second unanswered write keeps what was last confirmed.
        let other = wca_thousandths(500);
        assert_eq!(
            after_unanswered_write(uncertain, other),
            SettingsRestore::Uncertain {
                confirmed: Some(Settings::default()),
                attempted: other
            }
        );
        // Before the restore there is nothing to note.
        assert_eq!(
            after_unanswered_write(SettingsRestore::Restoring, edited),
            SettingsRestore::Restoring
        );
    }

    /// A write lands, then its answer is an error; the user reverts. Storage
    /// must be written back, not left holding the landed value under a `Saved`.
    fn a_landed_write_answered_with_an_error_is_written_back_on_revert(mode: WriteMode) {
        let memory = Memory::new();
        let (mut dom, settings, save) = start_with_save(&memory);
        settle(&mut dom);
        memory.writes.set_mode(mode);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Thousandths));
        settle(&mut dom);
        assert_eq!(
            save_status(&dom, save),
            SaveStatus::Unsaved(SaveFailure::Storage)
        );
        assert_eq!(stored_precision(&memory), Some(Precision::Thousandths));

        memory.writes.set_mode(WriteMode::Succeed);
        dom.in_runtime(|| change_settings(settings, |s| s.precision = Precision::Hundredths));
        settle(&mut dom);
        assert_eq!(stored_precision(&memory), Some(Precision::Hundredths));
        assert_eq!(save_status(&dom, save), SaveStatus::Saved);
    }

    #[test]
    fn a_script_error_after_a_landed_write_is_written_back_when_the_user_reverts() {
        a_landed_write_answered_with_an_error_is_written_back_on_revert(
            WriteMode::LandThenScriptError,
        );
    }

    #[test]
    fn an_unreadable_reply_after_a_landed_write_is_written_back_when_the_user_reverts() {
        a_landed_write_answered_with_an_error_is_written_back_on_revert(
            WriteMode::LandThenReplyError,
        );
    }
}
