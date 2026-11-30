// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Moving keyboard focus to an element, or off it.
//!
//! Both go through [`MountedData::set_focus`], which focuses an element for
//! `true` and blurs it for `false` (`HtmlElement.focus` and `.blur` in the
//! browser). A move is a convenience, so a failure is logged and nothing
//! depends on it.

use std::rc::Rc;

use dioxus::logger::tracing::warn;
use dioxus::prelude::{MountedData, spawn};

/// Moves keyboard focus to `element`, if it has been mounted.
///
/// A failure leaves focus where the browser puts it and is logged, naming
/// `what` the element is.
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

/// Takes keyboard focus off `element`, if it has been mounted, so focus falls
/// back to the page.
///
/// A control that keeps focus after use, such as a `select` after its value
/// changed, swallows the page's keys; the timer's Space among them. A failure
/// is logged, naming `what` the element is.
pub fn blur_element(element: Option<Rc<MountedData>>, what: &'static str) {
    let Some(element) = element else {
        return;
    };
    spawn(async move {
        if let Err(error) = element.set_focus(false).await {
            warn!("could not take focus off the {what}: {error}");
        }
    });
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::future::Future;
    use std::pin::Pin;

    use dioxus::prelude::*;

    use super::*;

    /// An element backing that records every focus request.
    #[derive(Clone, Default)]
    struct Recorder(Rc<RefCell<Vec<bool>>>);

    impl RenderedElementBacking for Recorder {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }

        fn set_focus(&self, focus: bool) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
            self.0.borrow_mut().push(focus);
            Box::pin(async { Ok(()) })
        }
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
    fn focusing_an_element_requests_focus_and_blurring_requests_blur() {
        let recorder = Recorder::default();
        let seen = recorder.0.clone();
        run(move || {
            let element = Rc::new(MountedData::new(recorder.clone()));
            focus_element(Some(element.clone()), "test element");
            blur_element(Some(element), "test element");
        });
        assert_eq!(*seen.borrow(), [true, false]);
    }

    #[test]
    fn an_element_that_was_never_mounted_is_left_alone() {
        run(|| {
            focus_element(None, "test element");
            blur_element(None, "test element");
        });
    }
}
