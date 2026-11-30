// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! What the two "not saved" notices share: how a retry control keeps focus.
//!
//! A user who activates "Retry saving" from the keyboard must not lose their
//! place when the notice changes under them. While the retry runs the control
//! stays mounted (see [`SaveStatus::Retrying`]), inactive and marked
//! `aria-disabled`, so a failure leaves focus on it. When the retry takes and
//! the notice goes away with the control focused, focus moves to a stable
//! element of the same panel instead of dropping onto the page.

use std::rc::Rc;

use dioxus::prelude::{MountedData, ReadableExt, Signal, WritableExt, use_effect, use_signal};

use crate::focus::focus_element;
use crate::storage::SaveStatus;

/// Whether the retry control holds keyboard focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonFocus {
    /// Focus is elsewhere, or nowhere.
    #[default]
    Away,
    /// The control has focus.
    Held,
}

/// What to do with focus when the status changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusMove {
    /// Leave focus where it is.
    Stay,
    /// Move focus to the stable element, because the control that held it is
    /// gone.
    ToTarget,
}

/// What follows a change of status from `before` to `after`, given whether the
/// control `held` focus.
///
/// Focus moves only when the notice, and so the control, has just gone away
/// while it held focus. A control that still stands keeps focus (a retry that
/// failed again), and one that never held it, or lost it before the notice
/// went, leaves focus alone: the user has moved on.
#[must_use]
pub const fn focus_move_after(
    held: ButtonFocus,
    before: SaveStatus,
    after: SaveStatus,
) -> FocusMove {
    match (held, before.failure(), after.failure()) {
        (ButtonFocus::Held, Some(_), None) => FocusMove::ToTarget,
        _ => FocusMove::Stay,
    }
}

/// The `aria-disabled` value for the retry control: set while a retry runs, and
/// absent otherwise.
///
/// The control is not `disabled`, which would take focus from it.
#[must_use]
pub const fn retry_aria_disabled(status: SaveStatus) -> Option<&'static str> {
    match status {
        SaveStatus::Retrying(_) => Some("true"),
        SaveStatus::Saved | SaveStatus::Saving | SaveStatus::Unsaved(_) => None,
    }
}

/// Moves focus to `target` when a notice that held it goes away.
///
/// `read_status` is read inside an effect, so it reruns when the status
/// changes. The previous status is kept here, and `held` is reset once focus
/// has been moved, since the control that had it no longer exists. `what`
/// names the target in a log message.
pub fn use_focus_return(
    read_status: impl Fn() -> SaveStatus + 'static,
    mut held: Signal<ButtonFocus>,
    target: Signal<Option<Rc<MountedData>>>,
    what: &'static str,
) {
    let mut previous = use_signal(|| SaveStatus::Saved);
    use_effect(move || {
        let after = read_status();
        let before = *previous.peek();
        if before == after {
            return;
        }
        previous.set(after);
        if focus_move_after(*held.peek(), before, after) == FocusMove::ToTarget {
            held.set(ButtonFocus::Away);
            focus_element(target.peek().clone(), what);
        }
    });
}

#[cfg(test)]
mod tests {
    use std::any::Any;
    use std::cell::{Cell, RefCell};
    use std::future::Future;
    use std::pin::Pin;
    use std::rc::Rc;

    use dioxus::prelude::*;

    use super::*;
    use crate::storage::SaveFailure;

    const FAILED: SaveStatus = SaveStatus::Unsaved(SaveFailure::Storage);
    const RETRYING: SaveStatus = SaveStatus::Retrying(SaveFailure::Storage);

    #[test]
    fn focus_moves_only_when_the_notice_goes_while_the_control_held_it() {
        for (before, after, expected) in [
            // The retry took, or the change was undone: the control is gone.
            (RETRYING, SaveStatus::Saved, FocusMove::ToTarget),
            (FAILED, SaveStatus::Saved, FocusMove::ToTarget),
            // The retry failed again: the control stands.
            (RETRYING, FAILED, FocusMove::Stay),
            // A retry begins: the control stays mounted.
            (FAILED, RETRYING, FocusMove::Stay),
            // No notice before, none to lose.
            (SaveStatus::Saved, SaveStatus::Saving, FocusMove::Stay),
            (SaveStatus::Saving, SaveStatus::Saved, FocusMove::Stay),
        ] {
            assert_eq!(
                focus_move_after(ButtonFocus::Held, before, after),
                expected,
                "{before:?} to {after:?}"
            );
        }
    }

    #[test]
    fn focus_never_moves_when_the_control_did_not_hold_it() {
        for (before, after) in [
            (RETRYING, SaveStatus::Saved),
            (FAILED, SaveStatus::Saved),
            (RETRYING, FAILED),
        ] {
            assert_eq!(
                focus_move_after(ButtonFocus::Away, before, after),
                FocusMove::Stay,
                "{before:?} to {after:?}"
            );
        }
    }

    #[test]
    fn the_control_is_marked_aria_disabled_only_while_a_retry_runs() {
        assert_eq!(retry_aria_disabled(RETRYING), Some("true"));
        for status in [SaveStatus::Saved, SaveStatus::Saving, FAILED] {
            assert_eq!(retry_aria_disabled(status), None, "{status:?}");
        }
    }

    /// An element backing that records every focus request.
    #[derive(Clone, Default)]
    struct Recorder(Rc<RefCell<Vec<bool>>>);

    impl RenderedElementBacking for Recorder {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn set_focus(&self, focus: bool) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
            self.0.borrow_mut().push(focus);
            Box::pin(async { Ok(()) })
        }
    }

    /// What the harness hands to the test.
    #[derive(Clone)]
    struct Case {
        recorder: Recorder,
        status: Rc<Cell<Option<Signal<SaveStatus>>>>,
        held: Rc<Cell<Option<Signal<ButtonFocus>>>>,
    }

    #[component]
    fn Harness() -> Element {
        let case = use_context::<Case>();
        let status = use_signal(|| SaveStatus::Saved);
        let held = use_signal(ButtonFocus::default);
        let target = use_signal(|| Some(Rc::new(MountedData::new(case.recorder.clone()))));
        case.status.set(Some(status));
        case.held.set(Some(held));
        use_focus_return(move || *status.read(), held, target, "target");
        rsx! {}
    }

    fn start() -> (VirtualDom, Case) {
        let case = Case {
            recorder: Recorder::default(),
            status: Rc::default(),
            held: Rc::default(),
        };
        let mut dom = VirtualDom::new(Harness).with_root_context(case.clone());
        dom.rebuild_in_place();
        (dom, case)
    }

    fn settle(dom: &mut VirtualDom) {
        for _ in 0..4 {
            dom.render_immediate_to_vec();
        }
    }

    fn set_status(dom: &mut VirtualDom, case: &Case, status: SaveStatus) {
        let mut signal = case.status.get().expect("the harness stores its status");
        dom.in_runtime(|| signal.set(status));
        settle(dom);
    }

    fn set_held(dom: &VirtualDom, case: &Case, focus: ButtonFocus) {
        let mut signal = case.held.get().expect("the harness stores its focus state");
        dom.in_runtime(|| signal.set(focus));
    }

    #[test]
    fn a_retry_that_takes_while_the_control_is_focused_moves_focus_to_the_target() {
        let (mut dom, case) = start();
        settle(&mut dom);
        set_status(&mut dom, &case, FAILED);
        set_held(&dom, &case, ButtonFocus::Held);
        set_status(&mut dom, &case, RETRYING);
        assert_eq!(
            *case.recorder.0.borrow(),
            Vec::<bool>::new(),
            "still mounted"
        );

        set_status(&mut dom, &case, SaveStatus::Saved);
        assert_eq!(*case.recorder.0.borrow(), [true]);
    }

    #[test]
    fn a_retry_that_fails_again_leaves_focus_on_the_control() {
        let (mut dom, case) = start();
        settle(&mut dom);
        set_status(&mut dom, &case, FAILED);
        set_held(&dom, &case, ButtonFocus::Held);
        set_status(&mut dom, &case, RETRYING);
        set_status(&mut dom, &case, FAILED);
        assert_eq!(*case.recorder.0.borrow(), Vec::<bool>::new());
    }

    #[test]
    fn a_retry_that_takes_after_the_user_moved_focus_elsewhere_leaves_focus_alone() {
        let (mut dom, case) = start();
        settle(&mut dom);
        set_status(&mut dom, &case, FAILED);
        set_held(&dom, &case, ButtonFocus::Held);
        set_status(&mut dom, &case, RETRYING);
        set_held(&dom, &case, ButtonFocus::Away);
        set_status(&mut dom, &case, SaveStatus::Saved);
        assert_eq!(*case.recorder.0.borrow(), Vec::<bool>::new());
    }

    #[test]
    fn focus_is_returned_once_and_the_held_state_is_reset() {
        let (mut dom, case) = start();
        settle(&mut dom);
        set_status(&mut dom, &case, FAILED);
        set_held(&dom, &case, ButtonFocus::Held);
        set_status(&mut dom, &case, SaveStatus::Saved);
        // A later failure and success, with nothing focused, moves nothing.
        set_status(&mut dom, &case, FAILED);
        set_status(&mut dom, &case, SaveStatus::Saved);
        assert_eq!(*case.recorder.0.borrow(), [true]);
    }
}
