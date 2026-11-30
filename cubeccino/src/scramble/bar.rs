// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The scramble bar: the current scramble's text and a button for another.

use dioxus::prelude::*;

use super::ScrambleHandle;
use crate::layout::FOCUS_RING;
use crate::timer::controller::{TimerActivity, TimerHandle};

/// The current scramble in monospace, wrapped, with a "New scramble" button.
///
/// The text area keeps a minimum height before the first scramble is drawn,
/// so the timer below does not jump when it appears. The button is disabled
/// while an attempt is in progress: drawing another scramble then would
/// replace the one being solved. So the button is not drawn at all then: a
/// disabled one still matches the input shim's "leave buttons alone" filter,
/// and some browsers deliver no pointer events to a disabled control, so a tap
/// on it would not stop the timer. An invisible stand-in of the same size
/// keeps the layout still, and is a `div` the shim does not ignore. A tap on
/// the scramble text is a tap on the timer surface and drives the timer like
/// any other.
///
/// It reads the [`ScrambleHandle`] and the [`TimerHandle`] that the app
/// provides.
#[component]
pub fn ScrambleBar() -> Element {
    let scramble = use_context::<ScrambleHandle>();
    let timer = use_context::<TimerHandle>();
    let in_attempt = timer.activity() == TimerActivity::Active;
    let current = scramble.current();
    let text = current
        .as_ref()
        .map_or("", |current| current.text().as_str());
    rsx! {
        div { class: "flex w-full max-w-3xl flex-col items-center gap-2",
            p { class: "min-h-16 text-center font-mono text-lg break-words text-text md:text-xl",
                "{text}"
            }
            if in_attempt {
                div {
                    class: "invisible rounded border border-overlay0 px-3 py-1",
                    aria_hidden: "true",
                    "New scramble"
                }
            } else {
                button {
                    class: "rounded border border-overlay0 bg-base px-3 py-1 text-text hover:bg-crust {FOCUS_RING}",
                    r#type: "button",
                    onclick: move |_| scramble.regenerate(),
                    "New scramble"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// A tap on the scramble text is a tap on the timer surface, so the bar
    /// must not opt out of the input shim; the shim already leaves the button
    /// itself alone. The attribute would be a literal, so it would sit in the
    /// element template, which a mutation list does not print: the source is
    /// checked.
    #[test]
    fn the_bar_does_not_opt_out_of_the_timer_surface() {
        let production = include_str!("bar.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        assert!(!production.contains("data-timer-ignore"));
    }
}
