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

/// Where an edge comes from: the user, or the shim giving up a trigger.
///
/// An abandoned trigger is one the shim can no longer watch (the window lost
/// focus or the page was hidden), reported as a [`TimerInput::Cancel`] that
/// the controller may disregard: it ends what that trigger started, if the
/// timer took it, and means nothing otherwise. A [`TimerInput::Cancel`] that
/// was observed (Escape, a touch the system cancelled) is the user's, and the
/// timer always gets it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeOrigin {
    /// The edge was seen.
    #[default]
    Observed,
    /// The shim gave up the trigger. Only ever with [`TimerInput::Cancel`].
    Abandoned,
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
    /// Whether the edge was seen or the trigger was abandoned.
    pub origin: EdgeOrigin,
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
    /// `press`, `release`, `cancel` or `abandon`.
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
    let (kind, origin) = match wire.kind.as_str() {
        "press" => (TimerInput::Press, EdgeOrigin::Observed),
        "release" => (TimerInput::Release, EdgeOrigin::Observed),
        "cancel" => (TimerInput::Cancel, EdgeOrigin::Observed),
        "abandon" => (TimerInput::Cancel, EdgeOrigin::Abandoned),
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
        origin,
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
                origin: EdgeOrigin::Observed,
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
    fn blur_and_hiding_abandon_each_held_trigger_and_escape_still_cancels() {
        let flat = SHIM.split_whitespace().collect::<Vec<_>>().join(" ");
        let abandon = flat
            .split("function abandonHeld(t, wall) {")
            .nth(1)
            .and_then(|rest| rest.split("function onBlur()").next())
            .map(str::trim_start)
            .expect("the shim has abandonHeld");
        // Both triggers are noted before either is cleared, and one message
        // goes out for each that was held, never a single message for one.
        assert!(abandon.starts_with(
            "const keyboardHeld = spaceDown; const touchHeld = activePointers.size > 0; spaceDown = false; activePointers.clear();"
        ));
        assert!(
            abandon.contains("if (keyboardHeld) { send(\"abandon\", \"keyboard\", t, wall); }")
        );
        assert!(abandon.contains("if (touchHeld) { send(\"abandon\", \"touch\", t, wall); }"));
        assert!(
            !abandon.contains("send(\"cancel\""),
            "a lost edge is not a cancel"
        );
        // Blur and a hidden page both go through it.
        let blur = flat
            .split("function onBlur() {")
            .nth(1)
            .and_then(|rest| rest.split("function onVisibilityChange").next())
            .unwrap();
        assert!(blur.contains("abandonHeld(t, wall);"));
        assert!(
            flat.contains("if (document.visibilityState === \"hidden\") { abandonHeld(t, wall); }")
        );
        // Escape is the user's cancel, and so is the system's pointer cancel.
        let keydown = keydown_source();
        assert!(keydown.contains("send(\"cancel\", \"keyboard\", t, wall);"));
        assert!(!keydown.contains("abandon"));
        assert!(flat.contains("send(\"cancel\", \"touch\", t, wall);"));
    }

    /// The shim's behaviour is checked by a separate harness; here the source
    /// is checked, whitespace-insensitively since prettier reflows it.
    ///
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
    fn an_abandon_message_is_a_cancel_that_was_not_seen() {
        for source in ["keyboard", "touch"] {
            let parsed = parse_message(message("abandon", source)).unwrap();
            assert_eq!(parsed.kind, TimerInput::Cancel);
            assert_eq!(parsed.origin, EdgeOrigin::Abandoned);
        }
        // A cancel, a press and a release are seen.
        for kind in ["press", "release", "cancel"] {
            let parsed = parse_message(message(kind, "keyboard")).unwrap();
            assert_eq!(parsed.origin, EdgeOrigin::Observed, "{kind}");
        }
        // An abandon names a source like any other message.
        assert_eq!(
            parse_message(message("abandon", "stackmat")),
            Err(InputMessageError::UnknownSource("stackmat".to_owned()))
        );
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
        // And it ends right there: the flagged send is followed at once by
        // `return;` and the branch's closing brace. Without the `return` the
        // press would fall through, cancel the browser's action and be sent
        // again, unflagged.
        assert!(
            branch[flagged..]
                .starts_with("send(\"press\", \"keyboard\", t, wall, true); return; }"),
            "the modified branch exits after sending: {}",
            &branch[flagged..]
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

    /// The page owns Space only for a text field, a select or an open dialog.
    /// No control yields it, a focused button included: the timer takes Space
    /// wherever else focus is, so a dialog or menu that returned focus to its
    /// opener is not reopened by the Space that starts the timer.
    #[test]
    fn no_control_yields_space_to_the_page() {
        let flat = SHIM.split_whitespace().collect::<Vec<_>>().join(" ");
        // The one page rule is the field and dialog rule.
        assert!(flat.contains(
            "function keyBelongsToPage(event) { return insideField(event) || dialogOpen(); }"
        ));
        assert!(flat.contains(
            "const FIELD_SELECTOR = 'input, textarea, select, [contenteditable]:not([contenteditable=\"false\"])';"
        ));
        // Nothing else consults the focus: no control selector, no marker, no
        // `:focus-visible` exception.
        for text in [
            "CONTROL_SELECTOR",
            "YIELDS_SPACE",
            "yields-space",
            ":focus-visible",
            "controlYieldsSpace",
            "spaceBelongsToPage",
            ":not([tabindex",
        ] {
            assert!(!flat.contains(text), "the shim mentions {text}");
        }
        assert_eq!(
            flat.matches("document.activeElement").count(),
            1,
            "only the field rule reads the focused element"
        );
        // Both edges of Space and Escape use that rule and no other.
        let keydown = keydown_source();
        assert!(keydown.contains("if (keyBelongsToPage(event)) { return; }"));
        assert!(keydown.contains("if (event.repeat || keyBelongsToPage(event)) {"));
        let keyup = flat
            .split("function onKeyUp(event) {")
            .nth(1)
            .and_then(|rest| rest.split("function surfaceTarget").next())
            .expect("the shim has a keyup handler");
        assert!(keyup.contains("keyBelongsToPage(event)"));
        // The release of a press already forwarded is decided first.
        let forwarded = keyup
            .find("if (spaceDown) {")
            .expect("a held Space is released");
        assert!(forwarded < keyup.find("keyBelongsToPage(event)").unwrap());
    }

    #[test]
    fn nothing_in_the_shim_handles_enter_so_a_focused_button_is_still_activated_by_it() {
        // The comment names the key; no code does.
        assert!(!SHIM.contains("\"Enter\""));
        assert!(!SHIM.contains("\"NumpadEnter\""));
        assert!(!SHIM.contains("event.key"));
        // The only keys it looks at, by `event.code`.
        let mut keys: Vec<&str> = SHIM
            .lines()
            .filter_map(|line| line.split("event.code ").nth(1))
            .map(|rest| rest.split('"').nth(1).expect("a quoted key"))
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["Escape", "Space", "Space"]);
    }

    #[test]
    fn no_control_in_the_app_carries_a_space_marker() {
        for (name, source) in [
            ("list", include_str!("../solves/list.rs")),
            ("header", include_str!("../layout/header.rs")),
            ("detail", include_str!("../solves/detail.rs")),
            ("sidebar", include_str!("../layout/sidebar.rs")),
            ("layout", include_str!("../layout/mod.rs")),
            ("scramble bar", include_str!("../scramble/bar.rs")),
        ] {
            let production = source.split("#[cfg(test)]\nmod tests").next().unwrap();
            assert!(!production.contains("yields-space"), "{name}");
        }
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
