// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The scramble bar: the current scramble's text and a button for another.

use dioxus::prelude::*;

use super::ScrambleHandle;
use crate::layout::FOCUS_RING;

/// The current scramble in monospace, wrapped, with a "New scramble" button.
///
/// The text area keeps a minimum height before the first scramble is drawn,
/// so the timer below does not jump when it appears. The container carries
/// `data-timer-ignore`, which the input shim reads: a press on the bar is
/// never a timer press, so the button works under a touch screen's whole-area
/// trigger.
///
/// It reads the [`ScrambleHandle`] that the app provides.
#[component]
pub fn ScrambleBar() -> Element {
    let scramble = use_context::<ScrambleHandle>();
    let current = scramble.current();
    let text = current
        .as_ref()
        .map_or("", |current| current.text().as_str());
    rsx! {
        div {
            class: "flex w-full max-w-3xl flex-col items-center gap-2",
            "data-timer-ignore": "true",
            p { class: "min-h-16 text-center font-mono text-lg break-words text-text md:text-xl",
                "{text}"
            }
            button {
                class: "rounded border border-overlay0 bg-base px-3 py-1 text-text hover:bg-crust {FOCUS_RING}",
                r#type: "button",
                onclick: move |_| scramble.regenerate(),
                "New scramble"
            }
        }
    }
}
