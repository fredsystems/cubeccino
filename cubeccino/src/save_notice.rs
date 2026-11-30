// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! What the two "not saved" notices share: how a retry control keeps focus.
//!
//! A user who activates "Retry saving" from the keyboard must not lose their
//! place when the notice changes under them. While the retry runs the control
//! stays mounted (see [`SaveStatus::Retrying`]), inactive and `aria-disabled`,
//! so a failure leaves focus on it. When the notice goes away after the
//! control held focus, focus moves to a stable element of the same panel, but
//! only if focus has fallen to the page: if the user has since moved to
//! another control, they are left there.
//!
//! The control is not told when it loses focus: a browser may or may not fire
//! `blur` as it removes the focused element, so nothing here depends on it.
//! The control records only that it was focused, and the document is asked
//! where focus is at the moment the notice goes.

use std::future::Future;
use std::rc::Rc;

use dioxus::document;
use dioxus::logger::tracing::warn;
use dioxus::prelude::{
    MountedData, ReadableExt, Signal, WritableExt, spawn, use_effect, use_signal,
};

use crate::eval_reply::{Reply, guarded, ok_reply};
use crate::focus::focus_element;
use crate::storage::SaveStatus;

/// Whether the retry control has been focused since its notice appeared.
///
/// Set when it takes focus and never cleared by it losing focus: see the
/// module documentation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonFocus {
    /// The control has not been focused.
    #[default]
    Away,
    /// The control has been focused.
    Held,
}

/// Whether a change of status calls for asking where focus is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusCheck {
    /// Leave focus alone.
    Skip,
    /// The notice has gone after the control held focus: ask the document.
    Ask,
}

/// What follows a change of status from `before` to `after`, given whether the
/// control was `held`.
///
/// Only a notice that has just gone away after the control was focused calls
/// for a check. A control that still stands keeps its focus (a retry that
/// failed again), and one that was never focused has nothing to hand back.
#[must_use]
pub const fn focus_check_after(
    held: ButtonFocus,
    before: SaveStatus,
    after: SaveStatus,
) -> FocusCheck {
    match (held, before.failure(), after.failure()) {
        (ButtonFocus::Held, Some(_), None) => FocusCheck::Ask,
        _ => FocusCheck::Skip,
    }
}

/// Where the document's focus is, as far as handing focus back is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusPlace {
    /// On nothing, or on the page itself: the control that held it is gone.
    Page,
    /// On some element: the user moved on.
    Elsewhere,
}

impl FocusPlace {
    /// Reads the reply of [`focus_place_script`]; anything but `"page"` is
    /// taken as elsewhere, so an unclear answer never takes focus.
    #[must_use]
    pub fn from_reply(reply: &str) -> Self {
        if reply == PAGE_REPLY {
            Self::Page
        } else {
            Self::Elsewhere
        }
    }
}

/// What to do with focus given where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusMove {
    /// Leave focus where it is.
    Stay,
    /// Move focus to the stable element.
    ToTarget,
}

/// What to do once the document says where focus is.
#[must_use]
pub const fn focus_move_for(place: FocusPlace) -> FocusMove {
    match place {
        FocusPlace::Page => FocusMove::ToTarget,
        FocusPlace::Elsewhere => FocusMove::Stay,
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

/// What [`focus_place_script`] replies when focus is on the page.
const PAGE_REPLY: &str = "page";

/// What [`focus_place_script`] replies when focus is on an element.
const ELSEWHERE_REPLY: &str = "elsewhere";

/// The script that says where focus is: on the page (no element, or the
/// document's body) or elsewhere. It is [`guarded`], and replies with strings
/// rather than a flag.
#[must_use]
pub fn focus_place_script() -> String {
    guarded(&format!(
        "const active = document.activeElement;\n{}",
        ok_reply(&format!(
            "(active === null || active === document.body) ? \"{PAGE_REPLY}\" : \"{ELSEWHERE_REPLY}\""
        ))
    ))
}

/// Asks the document where focus is. When it cannot tell, focus is taken to be
/// elsewhere, so that nothing is moved on a guess.
#[expect(
    clippy::future_not_send,
    reason = "Dioxus runs futures on a single-threaded executor and `document::eval`'s \
              future is not `Send` on wasm32"
)]
pub async fn focus_place() -> FocusPlace {
    match document::eval(&focus_place_script())
        .join::<Reply<String>>()
        .await
    {
        Ok(Reply::Ok { value }) => FocusPlace::from_reply(&value),
        Ok(Reply::Refused { kind }) => {
            warn!("could not tell where focus is ({kind}); leaving it");
            FocusPlace::Elsewhere
        }
        Err(error) => {
            warn!("could not tell where focus is: {error}; leaving it");
            FocusPlace::Elsewhere
        }
    }
}

/// Moves focus to `target` when a notice that its control had focused goes
/// away and focus has fallen to the page.
///
/// `read_status` is read inside an effect, so it reruns when the status
/// changes. `place` tells where focus is: [`focus_place`] in the app. `held`
/// is cleared when a notice appears and again once the check is under way, so
/// one episode's focus is not mistaken for the next's. `what` names the target
/// in a log message.
///
/// `held` means "focused at some point since the notice appeared", not "focused
/// now": it is never cleared by the control losing focus. So if the user
/// focused the control and then clicked elsewhere on the page, focus can still
/// move to the target when the notice goes. That is harmless: the target does
/// not take Space (it is no field and no dialog, and the timer takes Space
/// wherever else focus is), and focus given to it by a program after a mouse
/// click is not `:focus-visible`, so it shows no ring.
///
/// A target that is hidden when the notice goes (the Settings panel closed, the
/// bottom sheet collapsed) cannot take focus; the request does nothing and
/// focus stays on the page body, where it had already fallen.
pub fn use_focus_return<Place, Asked>(
    read_status: impl Fn() -> SaveStatus + 'static,
    mut held: Signal<ButtonFocus>,
    target: Signal<Option<Rc<MountedData>>>,
    what: &'static str,
    place: Place,
) where
    Place: Fn() -> Asked + 'static,
    Asked: Future<Output = FocusPlace> + 'static,
{
    let mut previous = use_signal(|| SaveStatus::Saved);
    use_effect(move || {
        let after = read_status();
        let before = *previous.peek();
        if before == after {
            return;
        }
        previous.set(after);
        if before.failure().is_none() && after.failure().is_some() {
            held.set(ButtonFocus::Away);
        }
        if focus_check_after(*held.peek(), before, after) == FocusCheck::Ask {
            held.set(ButtonFocus::Away);
            let asked = place();
            spawn(async move {
                if focus_move_for(asked.await) == FocusMove::ToTarget {
                    focus_element(target.peek().clone(), what);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use std::any::Any;
    use std::cell::{Cell, RefCell};
    use std::pin::Pin;
    use std::rc::Rc;

    use dioxus::prelude::*;

    use super::*;
    use crate::eval_reply::testing::assert_guarded;
    use crate::storage::SaveFailure;

    const FAILED: SaveStatus = SaveStatus::Unsaved(SaveFailure::Storage);
    const RETRYING: SaveStatus = SaveStatus::Retrying(SaveFailure::Storage);

    #[test]
    fn focus_is_asked_about_only_when_the_notice_goes_after_the_control_was_focused() {
        for (before, after, expected) in [
            // The retry took, or the change was undone: the control is gone.
            (RETRYING, SaveStatus::Saved, FocusCheck::Ask),
            (FAILED, SaveStatus::Saved, FocusCheck::Ask),
            // The retry failed again: the control stands.
            (RETRYING, FAILED, FocusCheck::Skip),
            // A retry begins: the control stays mounted.
            (FAILED, RETRYING, FocusCheck::Skip),
            // No notice before, none to lose.
            (SaveStatus::Saved, SaveStatus::Saving, FocusCheck::Skip),
            (SaveStatus::Saving, SaveStatus::Saved, FocusCheck::Skip),
        ] {
            assert_eq!(
                focus_check_after(ButtonFocus::Held, before, after),
                expected,
                "{before:?} to {after:?}"
            );
        }
    }

    #[test]
    fn focus_is_never_asked_about_when_the_control_was_not_focused() {
        for (before, after) in [
            (RETRYING, SaveStatus::Saved),
            (FAILED, SaveStatus::Saved),
            (RETRYING, FAILED),
        ] {
            assert_eq!(
                focus_check_after(ButtonFocus::Away, before, after),
                FocusCheck::Skip,
                "{before:?} to {after:?}"
            );
        }
    }

    #[test]
    fn focus_moves_only_if_it_has_fallen_to_the_page() {
        assert_eq!(focus_move_for(FocusPlace::Page), FocusMove::ToTarget);
        assert_eq!(focus_move_for(FocusPlace::Elsewhere), FocusMove::Stay);
    }

    #[test]
    fn only_the_pages_reply_means_the_page_and_anything_else_means_elsewhere() {
        assert_eq!(FocusPlace::from_reply("page"), FocusPlace::Page);
        for reply in ["elsewhere", "", "Page", "body", "page "] {
            assert_eq!(
                FocusPlace::from_reply(reply),
                FocusPlace::Elsewhere,
                "{reply:?}"
            );
        }
    }

    #[test]
    fn the_focus_script_is_guarded_and_asks_whether_focus_is_on_nothing_or_the_body() {
        let script = focus_place_script();
        assert_guarded(&script);
        assert!(
            script.contains("const active = document.activeElement;"),
            "{script}"
        );
        assert!(
            script.contains("(active === null || active === document.body)"),
            "{script}"
        );
        assert!(script.contains("\"page\""), "{script}");
        assert!(script.contains("\"elsewhere\""), "{script}");
        assert!(!script.contains("focus()"), "it only asks: {script}");
    }

    #[test]
    fn the_control_is_marked_aria_disabled_only_while_a_retry_runs() {
        assert_eq!(retry_aria_disabled(RETRYING), Some("true"));
        for status in [SaveStatus::Saved, SaveStatus::Saving, FAILED] {
            assert_eq!(retry_aria_disabled(status), None, "{status:?}");
        }
    }

    #[test]
    fn the_controls_record_focus_and_never_blur() {
        // `blur` may or may not fire as the focused control is removed, so
        // nothing may depend on it.
        for (name, source) in [
            ("list", include_str!("solves/list.rs")),
            ("header", include_str!("layout/header.rs")),
        ] {
            let production = source.split("#[cfg(test)]\nmod tests").next().unwrap();
            assert!(
                production.contains("onfocus: move |_| held.set(ButtonFocus::Held)"),
                "{name}"
            );
            assert!(!production.contains("onblur"), "{name} handles blur");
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
        /// What the document says about where focus is, as a fake reply.
        place: Rc<Cell<FocusPlace>>,
        /// How many times the document was asked.
        asked: Rc<Cell<usize>>,
    }

    #[component]
    fn Harness() -> Element {
        let case = use_context::<Case>();
        let status = use_signal(|| SaveStatus::Saved);
        let held = use_signal(ButtonFocus::default);
        let target = use_signal(|| Some(Rc::new(MountedData::new(case.recorder.clone()))));
        case.status.set(Some(status));
        case.held.set(Some(held));
        let (place, asked) = (Rc::clone(&case.place), Rc::clone(&case.asked));
        use_focus_return(
            move || *status.read(),
            held,
            target,
            "target",
            move || {
                asked.set(asked.get() + 1);
                let reply = place.get();
                async move { reply }
            },
        );
        rsx! {}
    }

    fn start(place: FocusPlace) -> (VirtualDom, Case) {
        let case = Case {
            recorder: Recorder::default(),
            status: Rc::default(),
            held: Rc::default(),
            place: Rc::new(Cell::new(place)),
            asked: Rc::default(),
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

    fn focus_requests(case: &Case) -> Vec<bool> {
        case.recorder.0.borrow().clone()
    }

    #[test]
    fn a_retry_that_takes_while_focus_has_fallen_to_the_page_moves_focus_to_the_target() {
        let (mut dom, case) = start(FocusPlace::Page);
        settle(&mut dom);
        set_status(&mut dom, &case, FAILED);
        set_held(&dom, &case, ButtonFocus::Held);
        set_status(&mut dom, &case, RETRYING);
        assert_eq!(focus_requests(&case), Vec::<bool>::new(), "still mounted");
        assert_eq!(case.asked.get(), 0);

        set_status(&mut dom, &case, SaveStatus::Saved);
        assert_eq!(case.asked.get(), 1);
        assert_eq!(focus_requests(&case), [true]);
    }

    #[test]
    fn a_retry_that_takes_while_focus_is_on_another_element_leaves_focus_alone() {
        let (mut dom, case) = start(FocusPlace::Elsewhere);
        settle(&mut dom);
        set_status(&mut dom, &case, FAILED);
        set_held(&dom, &case, ButtonFocus::Held);
        set_status(&mut dom, &case, RETRYING);
        set_status(&mut dom, &case, SaveStatus::Saved);
        assert_eq!(case.asked.get(), 1, "the document was asked");
        assert_eq!(focus_requests(&case), Vec::<bool>::new());
    }

    #[test]
    fn a_retry_that_fails_again_leaves_focus_on_the_control_and_asks_nothing() {
        let (mut dom, case) = start(FocusPlace::Page);
        settle(&mut dom);
        set_status(&mut dom, &case, FAILED);
        set_held(&dom, &case, ButtonFocus::Held);
        set_status(&mut dom, &case, RETRYING);
        set_status(&mut dom, &case, FAILED);
        assert_eq!(focus_requests(&case), Vec::<bool>::new());
        assert_eq!(case.asked.get(), 0);
    }

    #[test]
    fn a_notice_whose_control_was_never_focused_asks_nothing() {
        let (mut dom, case) = start(FocusPlace::Page);
        settle(&mut dom);
        set_status(&mut dom, &case, FAILED);
        set_status(&mut dom, &case, SaveStatus::Saved);
        assert_eq!(case.asked.get(), 0);
        assert_eq!(focus_requests(&case), Vec::<bool>::new());
    }

    #[test]
    fn focus_is_returned_once_and_the_held_state_is_reset() {
        let (mut dom, case) = start(FocusPlace::Page);
        settle(&mut dom);
        set_status(&mut dom, &case, FAILED);
        set_held(&dom, &case, ButtonFocus::Held);
        set_status(&mut dom, &case, SaveStatus::Saved);
        // A later failure and success, with the control never focused again,
        // moves nothing.
        set_status(&mut dom, &case, FAILED);
        set_status(&mut dom, &case, SaveStatus::Saved);
        assert_eq!(focus_requests(&case), [true]);
        assert_eq!(case.asked.get(), 1);
    }

    #[test]
    fn a_focus_left_over_from_an_earlier_notice_does_not_count_for_a_new_one() {
        let (mut dom, case) = start(FocusPlace::Page);
        settle(&mut dom);
        // Left over: the control was focused, but no notice was showing.
        set_held(&dom, &case, ButtonFocus::Held);
        set_status(&mut dom, &case, FAILED);
        set_status(&mut dom, &case, SaveStatus::Saved);
        assert_eq!(
            case.asked.get(),
            0,
            "a new notice starts from a clean slate"
        );
        assert_eq!(focus_requests(&case), Vec::<bool>::new());
    }
}
