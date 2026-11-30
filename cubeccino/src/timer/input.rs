// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The keyboard and touch adapter for the timer.
//!
//! A JavaScript shim (`assets/timer_input.js`) installs the DOM listeners and
//! stamps `performance.now()` and `Date.now()` inside each one, so
//! event-dispatch latency stays out of the solve time. It forwards each edge
//! as a small JSON message through `document::eval`; [`parse_message`] turns
//! that message into a [`RawTimerInput`] and [`use_timer_input`] hands it to
//! the caller. Nothing here knows the timer's state.

use cubeccino_core::{TimingSource, UtcMillis};
use cubeccino_timer::{MonotonicMillis, TimerInput};
use dioxus::document;
use dioxus::logger::tracing::{debug, warn};
use dioxus::prelude::{Callback, spawn, use_drop, use_hook};
use serde::Deserialize;

/// The listener script, run by `document::eval` for as long as the hook's
/// component is mounted.
const SHIM: &str = include_str!("../../assets/timer_input.js");

/// Whether a modifier key (Shift, Ctrl, Alt or Meta) was held with a press.
///
/// Only the keyboard's Space can carry one. The timer takes such a press only
/// to stop a solve in progress; see [`TimerController::handle`].
///
/// [`TimerController::handle`]: super::controller::TimerController::handle
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "bool")]
pub enum PressModifiers {
    /// No modifier was held.
    #[default]
    None,
    /// At least one modifier was held.
    Held,
}

impl From<bool> for PressModifiers {
    /// Reads the shim's `modified` flag, where JSON has no other way to say it.
    fn from(held: bool) -> Self {
        if held { Self::Held } else { Self::None }
    }
}

/// One edge reported by the shim, before the timer state machine sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawTimerInput {
    /// Whether the trigger went down, came up or was cancelled.
    pub kind: TimerInput,
    /// Which adapter reported the edge: the keyboard or touch.
    pub source: TimingSource,
    /// `performance.now()` read inside the DOM listener; the clock durations
    /// are measured on.
    pub at: MonotonicMillis,
    /// `Date.now()` read beside `at`, for stamping the solve it ends. The
    /// wall clock is read here because `SystemTime::now()` panics on wasm32.
    pub wall_clock: UtcMillis,
    /// Whether a modifier key was held with a press. [`PressModifiers::None`]
    /// for every other edge.
    pub modifiers: PressModifiers,
}

/// Why a message from the shim was rejected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InputMessageError {
    /// The message is not an object with the expected fields, for example a
    /// field is missing, has the wrong type, or `t` is negative or fractional.
    /// Holds the deserialiser's message.
    #[error("malformed timer input message: {0}")]
    Malformed(String),
    /// `kind` is not `press`, `release` or `cancel`. Holds the text received.
    #[error("unknown timer input kind {0:?}")]
    UnknownKind(String),
    /// `source` is not `keyboard` or `touch`. Holds the text received.
    ///
    /// `stackmat` is rejected too: only the StackMat adapter may claim that
    /// source, never this shim.
    #[error("unknown timer input source {0:?}")]
    UnknownSource(String),
}

/// The message exactly as the shim sends it.
#[derive(Deserialize)]
struct WireMessage {
    /// `press`, `release` or `cancel`.
    kind: String,
    /// `keyboard` or `touch`.
    source: String,
    /// `Math.floor(performance.now())`: a non-negative whole number.
    t: u64,
    /// `Date.now()`.
    wall: i64,
    /// Whether a modifier key was held; absent from the message when not.
    #[serde(default)]
    modified: PressModifiers,
}

/// Turns one message from the shim into a [`RawTimerInput`].
///
/// # Errors
///
/// Returns [`InputMessageError`] when the value is not an object with a text
/// `kind` and `source`, a non-negative integer `t` and an integer `wall`, or
/// a `modified` that is present and not a boolean, or when `kind` or `source`
/// names nothing the shim may send.
pub fn parse_message(value: serde_json::Value) -> Result<RawTimerInput, InputMessageError> {
    // A derived `Deserialize` also reads a positional array into the struct, so
    // `["release", "touch", 1250, 0]` would pass; only an object is a message.
    if !value.is_object() {
        return Err(InputMessageError::Malformed(
            "the message is not an object".to_owned(),
        ));
    }
    let wire: WireMessage = serde_json::from_value(value)
        .map_err(|error| InputMessageError::Malformed(error.to_string()))?;
    let kind = match wire.kind.as_str() {
        "press" => TimerInput::Press,
        "release" => TimerInput::Release,
        "cancel" => TimerInput::Cancel,
        _ => return Err(InputMessageError::UnknownKind(wire.kind)),
    };
    let source = match wire.source.as_str() {
        "keyboard" => TimingSource::Keyboard,
        "touch" => TimingSource::Touch,
        _ => return Err(InputMessageError::UnknownSource(wire.source)),
    };
    Ok(RawTimerInput {
        kind,
        source,
        at: MonotonicMillis::new(wire.t),
        wall_clock: UtcMillis::from_millis(wire.wall),
        modifiers: wire.modified,
    })
}

/// Installs the keyboard and touch listeners for as long as the calling
/// component is mounted, and calls `on_input` once per edge, in order.
///
/// The callback takes every edge rather than the hook exposing the latest one
/// as a signal: `Eval::recv` can hand back several queued messages in one
/// task poll, so a quick tap's stop press and its release would merge and the
/// press would be lost. A message the shim should never send is logged and
/// skipped. When the evaluator is unavailable, as in a headless test or a
/// renderer without a document, the hook logs once and delivers nothing.
///
/// The shim removes its listeners when the component unmounts.
pub fn use_timer_input(on_input: Callback<RawTimerInput>) {
    let eval = use_hook(|| {
        let eval = document::eval(SHIM);
        let mut messages = eval;
        spawn(async move {
            loop {
                match messages.recv::<serde_json::Value>().await {
                    Ok(value) => match parse_message(value) {
                        Ok(input) => on_input.call(input),
                        Err(error) => warn!("ignoring timer input message: {error}"),
                    },
                    Err(error) => {
                        warn!("timer input is unavailable: {error}");
                        break;
                    }
                }
            }
        });
        eval
    });
    use_drop(move || {
        if let Err(error) = eval.send("stop") {
            debug!("timer input shim already gone at unmount: {error}");
        }
    });
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use dioxus::prelude::*;
    use serde_json::json;

    use super::*;

    fn message(kind: &str, source: &str) -> serde_json::Value {
        json!({ "kind": kind, "source": source, "t": 1_250, "wall": 1_764_374_400_000_i64 })
    }

    #[test]
    fn every_kind_maps_to_its_timer_input() {
        for (text, expected) in [
            ("press", TimerInput::Press),
            ("release", TimerInput::Release),
            ("cancel", TimerInput::Cancel),
        ] {
            let parsed = parse_message(message(text, "keyboard"));
            assert_eq!(parsed.map(|input| input.kind), Ok(expected), "{text}");
        }
    }

    #[test]
    fn every_source_maps_to_its_timing_source() {
        for (text, expected) in [
            ("keyboard", TimingSource::Keyboard),
            ("touch", TimingSource::Touch),
        ] {
            let parsed = parse_message(message("press", text));
            assert_eq!(parsed.map(|input| input.source), Ok(expected), "{text}");
        }
    }

    #[test]
    fn timestamps_are_carried_through_unchanged() {
        let parsed = parse_message(message("release", "touch"));
        assert_eq!(
            parsed,
            Ok(RawTimerInput {
                kind: TimerInput::Release,
                source: TimingSource::Touch,
                at: MonotonicMillis::new(1_250),
                wall_clock: UtcMillis::from_millis(1_764_374_400_000),
                modifiers: PressModifiers::None,
            })
        );
    }

    #[test]
    fn a_wall_clock_before_the_epoch_is_accepted() {
        let value = json!({ "kind": "press", "source": "keyboard", "t": 0, "wall": -5 });
        assert_eq!(
            parse_message(value).map(|input| input.wall_clock),
            Ok(UtcMillis::from_millis(-5))
        );
    }

    #[test]
    fn an_unknown_kind_is_rejected() {
        assert_eq!(
            parse_message(message("tap", "keyboard")),
            Err(InputMessageError::UnknownKind("tap".to_owned()))
        );
    }

    #[test]
    fn an_unknown_source_is_rejected() {
        assert_eq!(
            parse_message(message("press", "mouse")),
            Err(InputMessageError::UnknownSource("mouse".to_owned()))
        );
    }

    #[test]
    fn the_stackmat_source_cannot_be_claimed_by_the_shim() {
        assert_eq!(
            parse_message(message("press", "stackmat")),
            Err(InputMessageError::UnknownSource("stackmat".to_owned()))
        );
    }

    #[test]
    fn a_missing_field_is_malformed() {
        for missing in ["kind", "source", "t", "wall"] {
            let mut value = message("press", "keyboard");
            value.as_object_mut().map(|object| object.remove(missing));
            assert!(
                matches!(parse_message(value), Err(InputMessageError::Malformed(_))),
                "without {missing}"
            );
        }
    }

    #[test]
    fn a_negative_or_fractional_or_text_time_is_malformed() {
        for bad in [json!(-1), json!(1.5), json!("12")] {
            let value = json!({ "kind": "press", "source": "keyboard", "t": bad, "wall": 0 });
            assert!(
                matches!(parse_message(value), Err(InputMessageError::Malformed(_))),
                "t = {bad}"
            );
        }
    }

    #[test]
    fn a_message_that_is_not_an_object_is_malformed() {
        for bad in [
            json!(null),
            json!("press"),
            json!(7),
            json!([1, 2]),
            // A positional array in the field order of the wire struct.
            json!(["release", "touch", 1_250, 0]),
        ] {
            assert!(
                matches!(
                    parse_message(bad.clone()),
                    Err(InputMessageError::Malformed(_))
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn the_shim_takes_its_timestamp_in_the_listener_and_ignores_key_repeat() {
        assert!(SHIM.contains("performance.now()"));
        assert!(SHIM.contains("event.repeat"));
    }

    #[test]
    fn the_shim_holds_no_timer_phase_logic() {
        for phase in [
            "Idle",
            "Holding",
            "Ready",
            "Running",
            "Stopped",
            "Inspecting",
        ] {
            assert!(!SHIM.contains(phase), "the shim mentions {phase}");
        }
    }

    /// A held key or finger whose release can no longer be seen must not leave
    /// the timer holding: the shim cancels when the window loses focus or the
    /// page is hidden, and takes the listeners off again on teardown.
    #[test]
    fn the_shim_listens_for_the_window_blurring_and_the_page_hiding_and_stops_on_teardown() {
        for listener in [
            "window.addEventListener(\"blur\", onBlur)",
            "document.addEventListener(\"visibilitychange\", onVisibilityChange, capture)",
            "window.removeEventListener(\"blur\", onBlur)",
            "document.removeEventListener(\"visibilitychange\", onVisibilityChange, capture)",
        ] {
            assert!(SHIM.contains(listener), "the shim lacks {listener}");
        }
        // Only a hidden page abandons the hold, not every visibility change.
        assert!(SHIM.contains("document.visibilityState === \"hidden\""));
    }

    #[test]
    fn the_shim_cancels_with_the_source_of_what_was_held_and_only_when_something_was() {
        assert!(SHIM.contains(
            "if (spaceDown) {\n    source = \"keyboard\";\n  } else if (activePointers.size > 0) {\n    source = \"touch\";\n  }"
        ));
        assert!(SHIM.contains("if (source === null) {\n    return;\n  }"));
        assert!(SHIM.contains("send(\"cancel\", source, t, wall)"));
    }

    /// The shim's behaviour is checked by a separate harness; here the source
    /// is checked, whitespace-insensitively since prettier reflows it.
    /// The shim's `onKeyDown` handler, whitespace-flattened.
    fn keydown_source() -> String {
        let flat = SHIM.split_whitespace().collect::<Vec<_>>().join(" ");
        flat.split("function onKeyDown(event) {")
            .nth(1)
            .and_then(|rest| rest.split("function onKeyUp(event) {").next())
            .expect("the shim has a keydown handler")
            .to_owned()
    }

    #[test]
    fn a_modified_space_press_is_forwarded_flagged_and_not_prevented() {
        let keydown = keydown_source();
        let space = keydown
            .split("if (event.code === \"Space\") {")
            .nth(1)
            .expect("keydown handles Space");
        let modifiers = [
            "event.ctrlKey",
            "event.altKey",
            "event.metaKey",
            "event.shiftKey",
        ];
        let branch_start = space
            .find("if (event.ctrlKey")
            .expect("the modifier branch");
        let branch = &space[branch_start..];
        for modifier in modifiers {
            assert!(
                branch
                    .split(") {")
                    .next()
                    .is_some_and(|test| test.contains(modifier)),
                "a press with {modifier} takes the modifier branch"
            );
        }
        // The branch ends at its `return;` after the flagged send; it has no
        // `preventDefault`, and the flagged send comes before the unmodified
        // path's `preventDefault`.
        let flagged = branch
            .find("send(\"press\", \"keyboard\", t, wall, true)")
            .expect("a modified press is sent with the flag");
        let prevented = branch
            .find("event.preventDefault()")
            .expect("an unmodified press is prevented");
        assert!(
            flagged < prevented,
            "the modified branch returns before any preventDefault: {branch}"
        );
        let modified_branch = &branch[..flagged];
        assert!(
            !modified_branch.contains("preventDefault"),
            "a modified press is not prevented: {modified_branch}"
        );
        // It still owes its release, and a repeat is not a second press: the
        // repeat guard is the one early return before the send.
        assert!(modified_branch.contains("spaceDown = true;"));
        assert!(modified_branch.contains("if (event.repeat) { return; }"));
        assert_eq!(
            modified_branch.matches("return;").count(),
            1,
            "nothing else leaves the branch before the send: {modified_branch}"
        );
    }

    #[test]
    fn an_unmodified_space_press_is_still_prevented_and_sent_without_the_flag() {
        let keydown = keydown_source();
        assert!(keydown.contains(
            "event.preventDefault(); if (event.repeat) { return; } spaceDown = true; send(\"press\", \"keyboard\", t, wall);"
        ));
    }

    #[test]
    fn the_shim_adds_the_modified_key_only_to_a_flagged_message() {
        let flat = SHIM.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            flat.contains(
                "if (modified === true) { message.modified = true; } dioxus.send(message);"
            )
        );
    }

    /// The shim's Space ownership rule, in the shim and on the page.
    #[test]
    fn only_the_marked_controls_with_keyboard_focus_yield_space_and_other_buttons_do_not() {
        let flat = SHIM.split_whitespace().collect::<Vec<_>>().join(" ");
        // The general control rule is gone: no selector of buttons, links,
        // summaries or tab stops decides who owns Space.
        assert!(!flat.contains("CONTROL_SELECTOR"));
        assert!(!flat.contains("controlHasKeyboardFocus"));
        assert!(!flat.contains(":not([tabindex"));
        // The one exception: the marker, under `:focus-visible`.
        assert!(flat.contains("const YIELDS_SPACE_SELECTOR = \"[data-timer-yields-space]\";"));
        let yields = flat
            .split("function controlYieldsSpace() {")
            .nth(1)
            .and_then(|rest| rest.split("function spaceBelongsToPage").next())
            .expect("the shim has the exception");
        assert!(
            yields.contains("focused.matches(`${YIELDS_SPACE_SELECTOR}:focus-visible`)"),
            "{yields}"
        );
        assert_eq!(yields.matches("matches(").count(), 1, "{yields}");
        // The page owns Space for a field or dialog, or the exception, and
        // nothing else.
        assert!(flat.contains(
            "function spaceBelongsToPage(event) { return keyBelongsToPage(event) || controlYieldsSpace(); }"
        ));
        // Both edges of Space consult it, so the keyup that activates the
        // button is not cancelled either.
        let keydown = keydown_source();
        assert!(keydown.contains("if (spaceBelongsToPage(event)) { return; }"));
        let keyup = flat
            .split("function onKeyUp(event) {")
            .nth(1)
            .and_then(|rest| rest.split("function surfaceTarget").next())
            .expect("the shim has a keyup handler");
        assert!(keyup.contains("spaceBelongsToPage(event)"));
        // Escape is not a Space: it keeps the narrower rule.
        assert!(
            keydown.contains("if (event.repeat || keyBelongsToPage(event)) {"),
            "Escape does not give way to a focused control"
        );
        // The release of a press already forwarded is decided first.
        let forwarded = keyup
            .find("if (spaceDown) {")
            .expect("a held Space is released");
        let consulted = keyup.find("spaceBelongsToPage(event)").unwrap();
        assert!(forwarded < consulted);
    }

    /// The text of the part of `source` that opens the `button` element whose
    /// label is `label`, up to the label.
    fn button_markup(source: &str, label: &str) -> String {
        let production = source
            .split("#[cfg(test)]\nmod tests")
            .next()
            .expect("a production part");
        let flat = production.split_whitespace().collect::<Vec<_>>().join(" ");
        let at = flat
            .find(label)
            .unwrap_or_else(|| panic!("no {label} in the source"));
        let start = flat[..at]
            .rfind("button {")
            .expect("a button opens before it");
        flat[start..at].to_owned()
    }

    #[test]
    fn the_retry_buttons_and_the_undo_button_carry_the_yield_marker_and_no_other_button_does() {
        let marker = "\"data-timer-yields-space\": \"true\"";
        let list = include_str!("../solves/list.rs");
        let header = include_str!("../layout/header.rs");
        for (name, markup) in [
            (
                "the list's retry",
                button_markup(list, "\"{RETRY_SAVE_LABEL}\""),
            ),
            (
                "the settings' retry",
                button_markup(header, "\"{RETRY_SAVE_LABEL}\""),
            ),
            ("the toast's undo", button_markup(list, "\"Undo\"")),
        ] {
            assert!(markup.contains(marker), "{name} lacks the marker: {markup}");
        }
        // Exactly three uses in the app: nothing else yields Space.
        let mut uses = 0;
        for (name, source) in [
            ("list", list),
            ("header", header),
            ("detail", include_str!("../solves/detail.rs")),
            ("sidebar", include_str!("../layout/sidebar.rs")),
            ("layout", include_str!("../layout/mod.rs")),
            ("scramble bar", include_str!("../scramble/bar.rs")),
        ] {
            let production = source.split("#[cfg(test)]\nmod tests").next().unwrap();
            let count = production.matches("data-timer-yields-space\": ").count();
            uses += count;
            assert!(
                name == "list" && count == 2 || name == "header" && count == 1 || count == 0,
                "{name} marks {count} controls"
            );
        }
        assert_eq!(uses, 3);
        // The "Dismiss" button beside Undo does not.
        assert!(!button_markup(list, "\"Dismiss\"").contains(marker));
    }

    #[test]
    fn a_release_already_forwarded_is_not_held_back_by_a_modifier() {
        let flat = SHIM.split_whitespace().collect::<Vec<_>>().join(" ");
        let keyup = flat
            .split("function onKeyUp(event) {")
            .nth(1)
            .and_then(|rest| rest.split("function surfaceTarget").next())
            .expect("the shim has a keyup handler");
        let forwarded = keyup
            .find("if (spaceDown) {")
            .expect("a held Space is released");
        let first_modifier = keyup.find("event.shiftKey").expect("keyup filters Shift");
        assert!(
            forwarded < first_modifier,
            "the release of a forwarded press is decided before any modifier filter"
        );
    }

    #[test]
    fn the_blur_listener_is_not_a_capture_listener_so_element_blurs_do_not_cancel() {
        assert!(!SHIM.contains("addEventListener(\"blur\", onBlur, capture)"));
    }

    /// Counts the edges the hook delivers.
    #[derive(Clone, Default)]
    struct Delivered(Rc<Cell<usize>>);

    /// A root component that runs only the input hook.
    #[component]
    fn InputHarness() -> Element {
        let delivered = use_context::<Delivered>();
        use_timer_input(Callback::new(move |_| {
            delivered.0.set(delivered.0.get() + 1);
        }));
        rsx! {}
    }

    #[test]
    fn the_hook_renders_and_delivers_nothing_without_a_document() {
        let delivered = Delivered::default();
        let mut dom = VirtualDom::new(InputHarness).with_root_context(delivered.clone());
        dom.rebuild_in_place();
        for _ in 0..4 {
            dom.render_immediate_to_vec();
        }
        assert_eq!(delivered.0.get(), 0);
    }

    #[test]
    fn the_modified_flag_is_read_true_false_and_absent() {
        let with = |modified: serde_json::Value| json!({ "kind": "press", "source": "keyboard", "t": 5, "wall": 0, "modified": modified });
        assert_eq!(
            parse_message(with(json!(true))).map(|input| input.modifiers),
            Ok(PressModifiers::Held)
        );
        assert_eq!(
            parse_message(with(json!(false))).map(|input| input.modifiers),
            Ok(PressModifiers::None)
        );
        assert_eq!(
            parse_message(message("press", "keyboard")).map(|input| input.modifiers),
            Ok(PressModifiers::None),
            "absent means no modifier"
        );
    }

    #[test]
    fn a_modified_flag_that_is_not_a_boolean_is_malformed() {
        for bad in [json!("true"), json!(1), json!(null)] {
            let value = json!({ "kind": "press", "source": "keyboard", "t": 5, "wall": 0, "modified": bad });
            assert!(
                matches!(parse_message(value), Err(InputMessageError::Malformed(_))),
                "modified = {bad}"
            );
        }
    }
}
