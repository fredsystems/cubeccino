// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The solve detail dialog: change the penalty, edit the comment, copy the
//! scramble or delete the solve.
//!
//! Comments and scrambles are user-supplied text, possibly imported or
//! hand-edited in storage. They are drawn as text nodes, never as markup, and
//! the scramble is JSON-escaped before it goes into the clipboard script.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use cubeccino_core::{Comment, CoreError, Penalty, SolveId, format_result};
use dioxus::document;
use dioxus::logger::tracing::warn;
use dioxus::prelude::*;

use super::SolveLogHandle;
use crate::eval_reply::{Reply, guarded, ok_reply};
use crate::focus::focus_element;
use crate::layout::FOCUS_RING;
use crate::settings::use_precision;

/// The id of the dialog's heading, referenced by `aria-labelledby`.
const TITLE_ID: &str = "solve-detail-title";

/// The shared `name` of the penalty radio inputs, which makes them one group.
const PENALTY_RADIO_NAME: &str = "solve-penalty";

/// The penalty choices, in display order, with their labels.
const PENALTY_CHOICES: [(Penalty, &str); 3] = [
    (Penalty::None, "None"),
    (Penalty::PlusTwo, "+2"),
    (Penalty::Dnf, "DNF"),
];

/// Classes shared by the dialog's buttons.
const BUTTON_CLASS: &str =
    "rounded border border-overlay0 bg-base px-3 py-1 text-text hover:bg-crust";

/// What happened to the comment the user last tried to save.
#[derive(Clone, Debug, PartialEq, Eq)]
enum CommentStatus {
    /// Nothing has been saved or rejected since the dialog opened.
    Pending,
    /// The comment was saved.
    Saved,
    /// The comment was rejected; holds the message to show.
    Invalid(String),
}

/// What happened to the scramble the user last tried to copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CopyStatus {
    /// Nothing has been copied since the dialog opened.
    Pending,
    /// The scramble is on the clipboard.
    Copied,
    /// The clipboard refused it.
    Failed,
}

/// Turns the text in the comment box into a comment: empty or whitespace
/// becomes `None`, which removes the comment.
///
/// # Errors
///
/// Returns [`CoreError::TextTooLong`] when the trimmed text is longer than a
/// comment may be.
pub fn comment_from_input(text: &str) -> Result<Option<Comment>, CoreError> {
    match Comment::new(text) {
        Ok(comment) => Ok(Some(comment)),
        Err(CoreError::EmptyText) => Ok(None),
        Err(other) => Err(other),
    }
}

/// The message shown beside the comment box for a rejected comment.
#[must_use]
pub fn comment_error_message(error: &CoreError) -> String {
    match error {
        CoreError::TextTooLong { max, actual } => {
            format!("A comment can be at most {max} characters; this one is {actual}.")
        }
        other => format!("This comment cannot be saved: {other}."),
    }
}

/// The script that puts `text` on the clipboard.
///
/// `text` is embedded as a JSON string, which is a valid JavaScript string
/// literal, so quotes, backslashes and control characters in a scramble can
/// never end the literal early or inject script. A refused clipboard write
/// rejects, so the script is [`guarded`]: the refusal comes back as a reply and
/// the script still resolves.
fn copy_script(text: &str) -> String {
    let literal = serde_json::Value::String(text.to_owned()).to_string();
    guarded(&format!(
        "await navigator.clipboard.writeText({literal});\n{}",
        ok_reply("null")
    ))
}

/// One of the two empty focusable elements that bracket the dialog and keep
/// Tab inside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sentinel {
    /// Before the dialog: Shift+Tab from the first control lands here.
    Start,
    /// After the dialog: Tab from the last control lands here.
    End,
}

/// The control a sentinel sends focus to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrapTarget {
    /// The first control in the dialog.
    FirstControl,
    /// The last control in the dialog.
    LastControl,
}

/// Where focus goes when it reaches `sentinel`: round the dialog to the far
/// end, so Tab from the last control reaches the first and Shift+Tab from the
/// first reaches the last.
///
/// The sentinels sit outside the dialog element, with the dialog itself
/// focusable but not a tab stop. Focus placed on the dialog when it opens then
/// tabs forward into its first control, and never lands on the start sentinel.
const fn trap_target(sentinel: Sentinel) -> TrapTarget {
    match sentinel {
        Sentinel::Start => TrapTarget::LastControl,
        Sentinel::End => TrapTarget::FirstControl,
    }
}

/// Moves focus from `sentinel` to the control it stands for.
fn focus_from_sentinel(
    sentinel: Sentinel,
    first_control: Option<Rc<MountedData>>,
    last_control: Option<Rc<MountedData>>,
) {
    let target = match trap_target(sentinel) {
        TrapTarget::FirstControl => first_control,
        TrapTarget::LastControl => last_control,
    };
    focus_element(target, "solve dialog control");
}

/// Where focus goes when a control that mounts later is ready for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PendingFocus {
    /// Nothing is waiting for focus.
    #[default]
    Nothing,
    /// The toast's Undo button takes focus when it mounts: a solve was just
    /// deleted from the dialog, whose row, the usual place focus returns to,
    /// is gone.
    UndoButton,
}

/// Which solve's dialog is open, and the rows to return focus to, shared by
/// the list and the dialog through context.
///
/// Only the solve's id is kept: its number in the list changes when history is
/// merged in, so the dialog works the number out from the log each time it is
/// drawn.
///
/// The dialog is a component with no props because every Dioxus props struct
/// expands to empty enums that the workspace's `clippy::empty_enums` denies.
#[derive(Clone, Copy)]
pub struct DetailState {
    open: Signal<Option<SolveId>>,
    rows: Signal<HashMap<SolveId, Rc<MountedData>>>,
    pending_focus: Signal<PendingFocus>,
}

impl DetailState {
    /// Creates the state with no dialog open.
    pub fn new() -> Self {
        Self {
            open: Signal::new(None),
            rows: Signal::new(HashMap::new()),
            pending_focus: Signal::new(PendingFocus::default()),
        }
    }

    /// The solve whose dialog is open, if any. Subscribes the caller.
    #[must_use]
    pub fn current(self) -> Option<SolveId> {
        *self.open.read()
    }

    /// Remembers the mounted button of the row for `id`, so closing the
    /// dialog can return focus to it.
    pub fn register_row(self, id: SolveId, element: Rc<MountedData>) {
        let mut rows = self.rows;
        rows.write().insert(id, element);
    }

    /// Forgets the rows whose id is not in `shown`.
    ///
    /// The list calls this from an effect whenever its rows change, so the
    /// map holds only the rows on screen, not every row ever mounted. A write
    /// happens only when something is dropped.
    pub fn retain_rows(self, shown: &HashSet<SolveId>) {
        let mut rows = self.rows;
        let stale = rows.peek().keys().any(|id| !shown.contains(id));
        if stale {
            rows.write().retain(|id, _| shown.contains(id));
        }
    }

    /// The ids of the remembered rows, for tests.
    #[cfg(test)]
    pub fn remembered_rows(self) -> HashSet<SolveId> {
        self.rows.peek().keys().copied().collect()
    }

    /// Opens the dialog for the solve `id`.
    pub fn open(self, id: SolveId) {
        let (mut open, mut pending) = (self.open, self.pending_focus);
        pending.set(PendingFocus::Nothing);
        open.set(Some(id));
    }

    /// Closes the dialog and returns focus to the row that opened it.
    pub fn close(self) {
        let mut open = self.open;
        let closed = open.write().take();
        if let Some(closed) = closed {
            let element = self.rows.peek().get(&closed).cloned();
            focus_element(element, "solve row");
        }
    }

    /// Closes the dialog after its solve was deleted. Its row is gone, so
    /// focus is not returned to it, and its remembered button is dropped.
    /// Focus goes to the toast's Undo button instead, once that mounts: see
    /// [`DetailState::undo_button_mounted`].
    pub fn close_after_delete(self) {
        let (mut open, mut rows, mut pending) = (self.open, self.rows, self.pending_focus);
        if let Some(closed) = open.write().take() {
            rows.write().remove(&closed);
            pending.set(PendingFocus::UndoButton);
        }
    }

    /// The toast's Undo button has mounted. If a delete is waiting for it,
    /// focus moves there, so a keyboard user is not dropped onto the page;
    /// otherwise the button is left alone.
    pub fn undo_button_mounted(self, element: Rc<MountedData>) {
        let mut pending = self.pending_focus;
        let waiting = std::mem::take(&mut *pending.write());
        if waiting == PendingFocus::UndoButton {
            focus_element(Some(element), "undo button");
        }
    }
}

/// The dialog for the open solve.
///
/// It closes through [`DetailState::close`] (Close, Escape, the backdrop),
/// which returns focus to the row; a delete uses
/// [`DetailState::close_after_delete`] instead, since that row no longer
/// exists. Focus moves to the dialog when it opens. While it is open the input
/// shim ignores Space, because it is a modal dialog.
///
/// It reads the [`SolveLogHandle`] that the app provides and the
/// [`DetailState`] that the list provides.
#[component]
pub fn SolveDetail() -> Element {
    let solves = use_context::<SolveLogHandle>();
    let state = use_context::<DetailState>();
    let precision = use_precision();
    // The list mounts the dialog keyed by the solve's id, so a different solve
    // is a freshly mounted dialog and the draft is read once, for this id.
    let opened = use_hook(|| *state.open.peek());
    let mut draft = use_signal(|| {
        opened
            .and_then(|id| {
                solves.with_log(|log| log.solve(id).and_then(|solve| solve.comment.clone()))
            })
            .map(|comment| comment.as_str().to_owned())
            .unwrap_or_default()
    });
    let mut first_control = use_signal(|| None::<Rc<MountedData>>);
    let mut last_control = use_signal(|| None::<Rc<MountedData>>);
    let mut comment_status = use_signal(|| CommentStatus::Pending);
    let mut copy_status = use_signal(|| CopyStatus::Pending);

    let Some(id) = state.current() else {
        return rsx! {};
    };
    // The number is worked out from the log now, not taken from when the
    // dialog opened, so it follows history merged in meanwhile.
    let Some((solve, number)) = solves.with_log(|log| {
        log.solve(id)
            .cloned()
            .map(|solve| (solve, log.number_of(id)))
    }) else {
        return rsx! {};
    };
    let title = number.map_or_else(|| "Solve".to_owned(), |number| format!("Solve {number}"));
    let time = format_result(solve.result(), precision);
    let scramble = solve.scramble.as_str().to_owned();
    let copy_text = scramble.clone();
    let copy_message = match copy_status() {
        CopyStatus::Pending => "",
        CopyStatus::Copied => "Copied.",
        CopyStatus::Failed => "Could not copy.",
    };
    let comment_message = match comment_status() {
        CommentStatus::Pending => String::new(),
        CommentStatus::Saved => "Comment saved.".to_owned(),
        CommentStatus::Invalid(message) => message,
    };

    rsx! {
        div { class: "fixed inset-0 z-40 flex items-center justify-center p-4",
            div {
                class: "fixed inset-0",
                aria_hidden: "true",
                onclick: move |_| state.close(),
            }
            div {
                tabindex: "0",
                class: "sr-only",
                onfocus: move |_| {
                    focus_from_sentinel(Sentinel::Start, first_control(), last_control());
                },
            }
            div {
                role: "dialog",
                "aria-modal": "true",
                aria_labelledby: TITLE_ID,
                tabindex: "-1",
                class: "relative z-10 flex max-h-full w-full max-w-md flex-col gap-3 overflow-y-auto rounded border border-overlay0 bg-surface0 p-4 text-text",
                onmounted: move |event| focus_element(Some(event.data()), "solve dialog"),
                onkeydown: move |event| {
                    if event.key() == Key::Escape {
                        state.close();
                    }
                },
                h2 { id: TITLE_ID, class: "text-lg font-semibold", "{title}" }
                p { class: "font-mono text-3xl tabular-nums", "{time}" }
                section { class: "flex flex-col gap-2",
                    h3 { class: "text-sm", "Scramble" }
                    p { class: "font-mono text-sm break-words", "{scramble}" }
                    div { class: "flex items-center gap-2",
                        button {
                            r#type: "button",
                            class: "{BUTTON_CLASS} {FOCUS_RING}",
                            onmounted: move |event| first_control.set(Some(event.data())),
                            onclick: move |_| {
                                let script = copy_script(&copy_text);
                                spawn(async move {
                                    match document::eval(&script).join::<Reply<()>>().await {
                                        Ok(Reply::Ok { .. }) => copy_status.set(CopyStatus::Copied),
                                        Ok(Reply::Refused { kind }) => {
                                            warn!("the clipboard refused the scramble: {kind}");
                                            copy_status.set(CopyStatus::Failed);
                                        }
                                        Err(error) => {
                                            warn!("could not copy the scramble: {error}");
                                            copy_status.set(CopyStatus::Failed);
                                        }
                                    }
                                });
                            },
                            "Copy scramble"
                        }
                        p { role: "status", class: "text-sm", "{copy_message}" }
                    }
                }
                fieldset { class: "flex flex-wrap items-center gap-4",
                    legend { class: "mb-1 text-sm", "Penalty" }
                    for (penalty , label) in PENALTY_CHOICES {
                        label { key: "{label}", class: "flex items-center gap-2",
                            input {
                                r#type: "radio",
                                name: PENALTY_RADIO_NAME,
                                class: "accent-accent {FOCUS_RING}",
                                checked: solve.penalty == penalty,
                                onchange: move |_| solves.set_penalty(id, penalty),
                            }
                            "{label}"
                        }
                    }
                }
                section { class: "flex flex-col gap-2",
                    label { r#for: "solve-comment", class: "text-sm", "Comment" }
                    textarea {
                        id: "solve-comment",
                        class: "min-h-20 rounded border border-overlay0 bg-base p-2 text-text {FOCUS_RING}",
                        value: "{draft}",
                        oninput: move |event| {
                            draft.set(event.value());
                            comment_status.set(CommentStatus::Pending);
                        },
                    }
                    div { class: "flex items-center gap-2",
                        button {
                            r#type: "button",
                            class: "{BUTTON_CLASS} {FOCUS_RING}",
                            onclick: move |_| {
                                match comment_from_input(&draft.peek()) {
                                    Ok(comment) => {
                                        solves.set_comment(id, comment);
                                        comment_status.set(CommentStatus::Saved);
                                    }
                                    Err(error) => {
                                        comment_status.set(CommentStatus::Invalid(comment_error_message(&error)));
                                    }
                                }
                            },
                            "Save comment"
                        }
                        p { role: "status", class: "text-sm", "{comment_message}" }
                    }
                }
                div { class: "flex justify-between gap-2",
                    button {
                        r#type: "button",
                        class: "{BUTTON_CLASS} {FOCUS_RING}",
                        onclick: move |_| {
                            solves.delete(id);
                            state.close_after_delete();
                        },
                        "Delete"
                    }
                    button {
                        r#type: "button",
                        class: "{BUTTON_CLASS} {FOCUS_RING}",
                        onmounted: move |event| last_control.set(Some(event.data())),
                        onclick: move |_| state.close(),
                        "Close"
                    }
                }
            }
            div {
                tabindex: "0",
                class: "sr-only",
                onfocus: move |_| {
                    focus_from_sentinel(Sentinel::End, first_control(), last_control());
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval_reply::testing::assert_guarded;

    #[test]
    fn empty_and_whitespace_comment_input_removes_the_comment() {
        assert_eq!(comment_from_input(""), Ok(None));
        assert_eq!(comment_from_input(" \t\n "), Ok(None));
    }

    #[test]
    fn comment_input_is_trimmed_and_kept() {
        let comment = comment_from_input("  clean cross\n").unwrap().unwrap();
        assert_eq!(comment.as_str(), "clean cross");
    }

    #[test]
    fn a_comment_at_the_limit_is_accepted_and_one_over_is_rejected_with_its_length() {
        assert!(comment_from_input(&"a".repeat(500)).unwrap().is_some());
        let error = comment_from_input(&"a".repeat(501)).unwrap_err();
        assert_eq!(
            error,
            CoreError::TextTooLong {
                max: 500,
                actual: 501
            }
        );
        assert_eq!(
            comment_error_message(&error),
            "A comment can be at most 500 characters; this one is 501."
        );
    }

    #[test]
    fn the_length_limit_counts_characters_not_bytes() {
        assert!(comment_from_input(&"é".repeat(500)).unwrap().is_some());
        assert!(comment_from_input(&"é".repeat(501)).is_err());
    }

    #[test]
    fn surrounding_whitespace_does_not_count_towards_the_limit() {
        let padded = format!("  {}  ", "a".repeat(500));
        assert!(comment_from_input(&padded).unwrap().is_some());
    }

    #[test]
    fn the_copy_script_embeds_the_scramble_as_a_json_string() {
        assert_eq!(
            copy_script("R U R' U'"),
            guarded(&format!(
                "await navigator.clipboard.writeText(\"R U R' U'\");\n{}",
                ok_reply("null")
            ))
        );
        assert_guarded(&copy_script("R U R' U'"));
    }

    #[test]
    fn the_copy_script_cannot_be_broken_out_of_by_the_text() {
        let hostile = "x\"); alert(1); (\"\\\n";
        assert_eq!(
            copy_script(hostile),
            guarded(&format!(
                "await navigator.clipboard.writeText(\"x\\\"); alert(1); (\\\"\\\\\\n\");\n{}",
                ok_reply("null")
            ))
        );
    }

    // ---- where focus goes when the dialog closes ----

    /// An element backing that records every focus request.
    #[derive(Clone, Default)]
    struct Recorder(std::rc::Rc<std::cell::RefCell<Vec<bool>>>);

    impl dioxus::prelude::RenderedElementBacking for Recorder {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }

        fn set_focus(
            &self,
            focus: bool,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = dioxus::prelude::MountedResult<()>>>>
        {
            self.0.borrow_mut().push(focus);
            Box::pin(async { Ok(()) })
        }
    }

    fn element(recorder: &Recorder) -> Rc<MountedData> {
        Rc::new(MountedData::new(recorder.clone()))
    }

    /// A root component that runs `request` once, in its runtime.
    #[component]
    fn Harness() -> Element {
        let request = use_context::<Rc<dyn Fn()>>();
        use_hook(|| request());
        rsx! {}
    }

    fn run(request: impl Fn() + 'static) {
        let request: Rc<dyn Fn()> = Rc::new(request);
        let mut dom = VirtualDom::new(Harness).with_root_context(request);
        dom.rebuild_in_place();
        for _ in 0..4 {
            dom.render_immediate_to_vec();
        }
    }

    #[test]
    fn after_a_delete_the_undo_button_takes_focus_when_it_mounts() {
        let (row, undo) = (Recorder::default(), Recorder::default());
        let (row_seen, undo_seen) = (row.0.clone(), undo.0.clone());
        run(move || {
            let state = DetailState::new();
            let id = SolveId::generate();
            state.register_row(id, element(&row));
            state.open(id);
            state.close_after_delete();
            // The toast's button mounts after the delete.
            state.undo_button_mounted(element(&undo));
        });
        assert_eq!(*undo_seen.borrow(), [true], "the Undo button is focused");
        assert!(
            row_seen.borrow().is_empty(),
            "the deleted solve's row is not"
        );
    }

    #[test]
    fn an_ordinary_close_returns_focus_to_the_row_and_not_to_undo() {
        let (row, undo) = (Recorder::default(), Recorder::default());
        let (row_seen, undo_seen) = (row.0.clone(), undo.0.clone());
        run(move || {
            let state = DetailState::new();
            let id = SolveId::generate();
            state.register_row(id, element(&row));
            state.open(id);
            state.close();
            // A toast from some earlier deletion mounts, or remounts.
            state.undo_button_mounted(element(&undo));
        });
        assert_eq!(*row_seen.borrow(), [true]);
        assert!(undo_seen.borrow().is_empty());
    }

    #[test]
    fn an_undo_button_that_mounts_with_no_delete_waiting_is_left_alone() {
        let undo = Recorder::default();
        let undo_seen = undo.0.clone();
        run(move || {
            let state = DetailState::new();
            state.undo_button_mounted(element(&undo));
        });
        assert!(undo_seen.borrow().is_empty());
    }

    #[test]
    fn the_delete_focus_is_used_once_and_forgotten_when_another_dialog_opens() {
        let undo = Recorder::default();
        let undo_seen = undo.0.clone();
        run(move || {
            let state = DetailState::new();
            let id = SolveId::generate();
            state.open(id);
            state.close_after_delete();
            state.undo_button_mounted(element(&undo));
            // Remounting, as for a later delete's toast, does not refocus.
            state.undo_button_mounted(element(&undo));
            // A delete whose toast never mounted is forgotten by the next open.
            state.open(id);
            state.close_after_delete();
            state.open(SolveId::generate());
            state.undo_button_mounted(element(&undo));
        });
        assert_eq!(*undo_seen.borrow(), [true]);
    }

    /// The sentinels send focus round the dialog: Shift+Tab from the first
    /// control lands on the start one and goes to the last control, and Tab
    /// from the last control lands on the end one and goes to the first.
    #[test]
    fn each_sentinel_sends_focus_to_the_far_end_of_the_dialog() {
        assert_eq!(trap_target(Sentinel::Start), TrapTarget::LastControl);
        assert_eq!(trap_target(Sentinel::End), TrapTarget::FirstControl);
    }

    #[test]
    fn the_dialog_sits_between_its_two_sentinels_with_the_first_and_last_controls_marked() {
        let production = include_str!("detail.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        let start = production.find("Sentinel::Start, first_control()").unwrap();
        let dialog = production.find("role: \"dialog\"").unwrap();
        let end = production.find("Sentinel::End, first_control()").unwrap();
        assert!(start < dialog && dialog < end, "the dialog is bracketed");
        assert!(production.contains("first_control.set(Some(event.data()))"));
        assert!(production.contains("last_control.set(Some(event.data()))"));
    }

    #[test]
    fn the_penalty_choices_cover_every_penalty_once() {
        let penalties: Vec<Penalty> = PENALTY_CHOICES
            .iter()
            .map(|(penalty, _)| *penalty)
            .collect();
        assert_eq!(penalties, [Penalty::None, Penalty::PlusTwo, Penalty::Dnf]);
    }

    /// `role` and `aria-modal` are literals, so they live in the dialog's
    /// element template, which a mutation list does not print; the input shim
    /// depends on them, so the source is checked. That the dialog is labelled
    /// by its heading, which is rendered, is checked in the headless tests.
    #[test]
    fn the_dialog_is_marked_modal_so_the_input_shim_ignores_the_timer_keys() {
        // The test module, not the first `cfg(test)`: a test-only accessor
        // sits in the production part.
        let production = include_str!("detail.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        assert!(production.contains("role: \"dialog\""));
        assert!(production.contains("\"aria-modal\": \"true\""));
    }
}
