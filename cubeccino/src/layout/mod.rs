// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The responsive page layout: header, timer area and the solves sidebar.
//!
//! Below the `md` breakpoint the sidebar becomes a bottom sheet so the timer
//! keeps the full screen width; from `md` up it is a fixed-width column.

pub mod header;
pub mod sidebar;

use dioxus::prelude::*;

use header::Header;
use sidebar::Sidebar;

/// The visible keyboard focus ring shared by every interactive element.
///
/// It is drawn in the user's accent colour with an offset so it stays
/// visible against both the element and the surface behind it. Each use
/// site interpolates this into its `class` string; the literal classes live
/// here so Tailwind's source scanner emits them.
pub const FOCUS_RING: &str =
    "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent";

/// The page layout: the header on top, then the timer area beside the sidebar.
#[component]
pub fn Layout() -> Element {
    rsx! {
        div { class: "min-h-dvh flex flex-col bg-base text-text",
            Header {}
            div { class: "flex flex-1",
                // The bottom padding below `md` keeps the collapsed bottom
                // sheet's handle from covering the timer.
                main { class: "flex flex-1 flex-col items-center justify-center gap-4 p-4 pb-16 md:pb-4",
                    p { class: "font-mono tabular-nums text-7xl md:text-9xl text-timer-idle",
                        "0.00"
                    }
                    p { class: "text-subtext0 text-center", "The scramble appears here." }
                }
                Sidebar {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// The layout sources, scanned for colours that bypass the catppuccin
    /// tokens.
    const LAYOUT_SOURCES: [(&str, &str); 4] = [
        ("layout/header.rs", include_str!("header.rs")),
        ("layout/sidebar.rs", include_str!("sidebar.rs")),
        ("layout/mod.rs", include_str!("mod.rs")),
        ("app.rs", include_str!("../app.rs")),
    ];

    /// Fragments that only appear when a colour is written outside the
    /// catppuccin tokens: colour functions, inline styles and the names of
    /// Tailwind's removed default palette.
    ///
    /// Each needle is assembled at run time so this file does not contain
    /// them and trip its own scan.
    fn forbidden_colour_fragments() -> Vec<String> {
        vec![
            ["rgb", "("].concat(),
            ["hsl", "("].concat(),
            ["style", ":"].concat(),
            ["-", "white"].concat(),
            ["-", "black"].concat(),
            ["-", "gray", "-"].concat(),
            ["-", "slate", "-"].concat(),
            ["-", "zinc", "-"].concat(),
            ["-", "neutral", "-"].concat(),
            ["-", "stone", "-"].concat(),
        ]
    }

    #[test]
    fn layout_sources_contain_no_colour_outside_the_catppuccin_tokens() {
        for (path, source) in LAYOUT_SOURCES {
            for needle in forbidden_colour_fragments() {
                assert!(
                    !source.contains(&needle),
                    "{path} contains the forbidden colour fragment {needle:?}"
                );
            }
        }
    }

    #[test]
    fn focus_ring_is_drawn_in_the_accent() {
        assert!(super::FOCUS_RING.contains("focus-visible:outline-accent"));
    }
}
