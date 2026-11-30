// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The sidebar: a right-hand column from the `md` breakpoint up, a bottom
//! sheet below it.

use dioxus::prelude::*;

use crate::solves::list::SolveList;

/// The id of the sidebar's content, referenced by the handle's
/// `aria-controls`.
const SHEET_CONTENT_ID: &str = "sidebar-content";

/// The keyboard focus ring for the sheet's handle.
///
/// It is drawn inside the handle (a negative offset) rather than outside it
/// like [`FOCUS_RING`](super::FOCUS_RING): the handle fills the sheet's width
/// and height, and the sheet clips anything outside its own bounds, so an
/// outside ring would never be seen. The literal classes live here so
/// Tailwind's source scanner emits them.
const HANDLE_FOCUS_RING: &str =
    "focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent";

/// The statistics shown in the placeholder table, in display order.
const STATISTIC_LABELS: [&str; 4] = ["single", "mo3", "ao5", "ao12"];

/// Whether the bottom sheet is showing only its handle or its content too.
///
/// From the `md` breakpoint up the sidebar is a column that always shows its
/// content, so the state has no visible effect there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SheetState {
    /// Only the handle is visible.
    Collapsed,
    /// The handle and the content are visible.
    Expanded,
}

impl SheetState {
    /// The state after the handle is pressed.
    const fn toggled(self) -> Self {
        match self {
            Self::Collapsed => Self::Expanded,
            Self::Expanded => Self::Collapsed,
        }
    }

    /// The `aria-expanded` value for the handle.
    const fn aria_expanded(self) -> &'static str {
        match self {
            Self::Collapsed => "false",
            Self::Expanded => "true",
        }
    }

    /// The height classes for the sheet.
    ///
    /// Collapsed, the sheet is as tall as its handle (`h-12` below). The
    /// `md:` classes lift the limit so the column is never clipped, and the
    /// transition applies only under `motion-safe` so reduced-motion users
    /// get none.
    const fn sheet_height_class(self) -> &'static str {
        match self {
            Self::Collapsed => {
                "max-h-12 overflow-hidden motion-safe:transition-[max-height] md:max-h-none md:overflow-y-auto"
            }
            Self::Expanded => {
                "max-h-[70dvh] overflow-y-auto motion-safe:transition-[max-height] md:max-h-none"
            }
        }
    }

    /// The visibility class for the sheet's content.
    ///
    /// A collapsed sheet only clips its content, so the content is also made
    /// invisible to keep it out of the keyboard tab order.
    const fn content_visibility_class(self) -> &'static str {
        match self {
            Self::Collapsed => "invisible md:visible",
            Self::Expanded => "visible",
        }
    }
}

/// The sidebar holding the solve list and the statistics.
#[component]
pub fn Sidebar() -> Element {
    let mut state = use_signal(|| SheetState::Collapsed);

    rsx! {
        aside {
            aria_label: "Solves and statistics",
            class: "fixed inset-x-0 bottom-0 z-10 rounded-t-lg border-t border-surface0 bg-mantle md:static md:z-auto md:w-80 md:shrink-0 md:rounded-none md:border-t-0 md:border-l {state().sheet_height_class()}",
            button {
                r#type: "button",
                class: "flex h-12 w-full flex-col items-center justify-center gap-1 rounded-t-lg text-sm text-subtext1 md:hidden {HANDLE_FOCUS_RING}",
                aria_expanded: state().aria_expanded(),
                aria_controls: SHEET_CONTENT_ID,
                onclick: move |_| state.set(state().toggled()),
                span { aria_hidden: "true", class: "h-1 w-8 rounded-full bg-overlay0" }
                "Solves and statistics"
            }
            div {
                id: SHEET_CONTENT_ID,
                class: "flex flex-col gap-6 p-4 {state().content_visibility_class()}",
                section {
                    h2 { class: "mb-2 text-lg font-semibold", "Solves" }
                    SolveList {}
                }
                section {
                    h2 { class: "mb-2 text-lg font-semibold", "Statistics" }
                    dl { class: "grid grid-cols-2 gap-x-4 gap-y-1",
                        for label in STATISTIC_LABELS {
                            dt { key: "{label}", class: "text-subtext1", "{label}" }
                            dd { class: "text-right font-mono tabular-nums text-text",
                                span { aria_hidden: "true", "—" }
                                span { class: "sr-only", "no value" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handle_focus_ring_is_drawn_inside_the_handle_in_the_accent() {
        let classes: Vec<&str> = HANDLE_FOCUS_RING.split_whitespace().collect();
        assert!(classes.contains(&"focus-visible:-outline-offset-2"));
        assert!(classes.contains(&"focus-visible:outline-accent"));
        assert!(classes.contains(&"focus-visible:outline-2"));
        assert!(
            !classes
                .iter()
                .any(|class| class.starts_with("focus-visible:outline-offset-")),
            "a positive offset would be clipped by the sheet"
        );
    }

    #[test]
    fn handle_uses_the_inset_focus_ring_and_not_the_shared_one() {
        let source = include_str!("sidebar.rs");
        let (production, _) = source
            .split_once("#[cfg(test)]")
            .expect("the file has a test module");
        // Built at run time so this test's own text never contains them.
        let handle_ring = format!("{{{}}}", "HANDLE_FOCUS_RING");
        let shared_ring = format!("{{{}}}", "FOCUS_RING");
        assert!(
            production.contains(&handle_ring),
            "the handle must interpolate its inset focus ring"
        );
        assert!(
            !production.contains(&shared_ring),
            "the shared ring's positive offset would be clipped by the sheet"
        );
    }

    #[test]
    fn toggling_a_collapsed_sheet_expands_it() {
        assert_eq!(SheetState::Collapsed.toggled(), SheetState::Expanded);
    }

    #[test]
    fn toggling_an_expanded_sheet_collapses_it() {
        assert_eq!(SheetState::Expanded.toggled(), SheetState::Collapsed);
    }

    #[test]
    fn sheet_state_reports_its_aria_expanded_value() {
        assert_eq!(SheetState::Collapsed.aria_expanded(), "false");
        assert_eq!(SheetState::Expanded.aria_expanded(), "true");
    }

    #[test]
    fn collapsed_sheet_clips_to_its_handle_and_expanded_sheet_is_capped() {
        assert!(
            SheetState::Collapsed
                .sheet_height_class()
                .contains("max-h-12")
        );
        assert!(
            SheetState::Expanded
                .sheet_height_class()
                .contains("max-h-[70dvh]")
        );
    }

    #[test]
    fn both_sheet_states_lift_the_height_limit_from_the_md_breakpoint() {
        for state in [SheetState::Collapsed, SheetState::Expanded] {
            assert!(state.sheet_height_class().contains("md:max-h-none"));
        }
    }

    #[test]
    fn sheet_height_transition_is_motion_safe_only() {
        for state in [SheetState::Collapsed, SheetState::Expanded] {
            let class = state.sheet_height_class();
            assert!(class.contains("motion-safe:transition-[max-height]"));
            assert!(class.split_whitespace().all(|part| part != "transition"));
        }
    }

    #[test]
    fn collapsed_sheet_content_is_invisible_below_md_but_visible_from_md() {
        assert_eq!(
            SheetState::Collapsed.content_visibility_class(),
            "invisible md:visible"
        );
        assert_eq!(SheetState::Expanded.content_visibility_class(), "visible");
    }
}
