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
/// never end the literal early or inject script. It ends in `return null;`
/// because the web evaluator treats a script that returns nothing as failed.
fn copy_script(text: &str) -> String {
    let literal = serde_json::Value::String(text.to_owned()).to_string();
    format!("await navigator.clipboard.writeText({literal});\nreturn null;")
}

/// Moves keyboard focus to `element`, if it has been mounted.
///
/// A failure leaves focus where the browser puts it and is logged, since the
/// move is a convenience and nothing depends on it.
pub fn focus_element(element: Option<Rc<MountedData>>, what: &'static str) {
    let Some(element) = element else {
        return;
    };
    spawn(async move {
        if let Err(error) = element.set_focus(true).await {
            warn!("could not move focus to the {what}: {error}");
        }
    });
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

/// The solve whose dialog is open, and its place in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenSolve {
    /// The solve.
    pub id: SolveId,
    /// The solve's 1-based number in its puzzle's list.
    pub number: usize,
}

/// Which solve's dialog is open, and the rows to return focus to, shared by
/// the list and the dialog through context.
///
/// The dialog is a component with no props because every Dioxus props struct
/// expands to empty enums that the workspace's `clippy::empty_enums` denies.
#[derive(Clone, Copy)]
pub struct DetailState {
    open: Signal<Option<OpenSolve>>,
    rows: Signal<HashMap<SolveId, Rc<MountedData>>>,
}

impl DetailState {
    /// Creates the state with no dialog open.
    pub fn new() -> Self {
        Self {
            open: Signal::new(None),
            rows: Signal::new(HashMap::new()),
        }
    }

    /// The open dialog, if any. Subscribes the caller.
    #[must_use]
    pub fn current(self) -> Option<OpenSolve> {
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

    /// Opens the dialog for `solve`.
    pub fn open(self, solve: OpenSolve) {
        let mut open = self.open;
        open.set(Some(solve));
    }

    /// Closes the dialog and returns focus to the row that opened it.
    pub fn close(self) {
        let mut open = self.open;
        let closed = open.write().take();
        if let Some(closed) = closed {
            let element = self.rows.peek().get(&closed.id).cloned();
            focus_element(element, "solve row");
        }
    }

    /// Closes the dialog after its solve was deleted. Its row is gone, so
    /// focus is not returned, and its remembered button is dropped.
    pub fn close_after_delete(self) {
        let (mut open, mut rows) = (self.open, self.rows);
        if let Some(closed) = open.write().take() {
            rows.write().remove(&closed.id);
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
    // The dialog is mounted only while a solve is open, and a different solve
    // opens a freshly mounted dialog, so the id is read once.
    let opened = use_hook(|| state.open.peek().as_ref().copied());
    let mut draft = use_signal(|| {
        opened
            .and_then(|open| {
                solves.with_log(|log| log.solve(open.id).and_then(|solve| solve.comment.clone()))
            })
            .map(|comment| comment.as_str().to_owned())
            .unwrap_or_default()
    });
    let mut first_control = use_signal(|| None::<Rc<MountedData>>);
    let mut last_control = use_signal(|| None::<Rc<MountedData>>);
    let mut comment_status = use_signal(|| CommentStatus::Pending);
    let mut copy_status = use_signal(|| CopyStatus::Pending);

    let Some(OpenSolve { id, number }) = state.current() else {
        return rsx! {};
    };
    let Some(solve) = solves.with_log(|log| log.solve(id).cloned()) else {
        return rsx! {};
    };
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
                h2 { id: TITLE_ID, class: "text-lg font-semibold", "Solve {number}" }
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
                                    match document::eval(&script).join::<serde_json::Value>().await {
                                        Ok(_) => copy_status.set(CopyStatus::Copied),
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
            "await navigator.clipboard.writeText(\"R U R' U'\");\nreturn null;"
        );
    }

    #[test]
    fn the_copy_script_cannot_be_broken_out_of_by_the_text() {
        let hostile = "x\"); alert(1); (\"\\\n";
        assert_eq!(
            copy_script(hostile),
            "await navigator.clipboard.writeText(\"x\\\"); alert(1); (\\\"\\\\\\n\");\nreturn null;"
        );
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

    #[test]
    fn the_dialog_is_modal_and_labelled_so_the_input_shim_ignores_the_timer_keys() {
        // The test module, not the first `cfg(test)`: a test-only accessor
        // sits in the production part.
        let production = include_str!("detail.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        assert!(production.contains("role: \"dialog\""));
        assert!(production.contains("\"aria-modal\": \"true\""));
        assert!(production.contains("aria_labelledby: TITLE_ID"));
        assert!(!production.contains("dangerous_inner_html"));
    }
}
