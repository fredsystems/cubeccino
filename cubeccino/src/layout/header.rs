// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The page header: the app name, the puzzle selector and the theme menu.

use std::rc::Rc;

use dioxus::logger::tracing::warn;
use dioxus::prelude::*;

use super::FOCUS_RING;
use crate::theme::{Accent, Flavor, ThemeSettings};

/// The id of the theme menu's panel, referenced by the toggle button's
/// `aria-controls`.
const THEME_PANEL_ID: &str = "theme-menu-panel";

/// Classes for the theme menu's panel, positioned below its toggle button.
///
/// `z-30` puts it above the dismiss layer (`z-20`) and the bottom sheet
/// (`z-10`).
const THEME_PANEL_CLASS: &str = "absolute right-0 top-full z-30 mt-2 flex w-72 flex-col gap-3 \
                                 rounded border border-overlay0 bg-surface0 p-3 shadow";

/// Classes for the transparent layer behind the open panel that closes it
/// when the user clicks anywhere outside it. It carries no colour.
const DISMISS_LAYER_CLASS: &str = "fixed inset-0 z-20";

/// Classes for the legend naming a group of theme controls.
const LEGEND_CLASS: &str = "mb-1 text-sm text-subtext1";

/// Whether the theme menu's panel is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThemeMenuState {
    /// The panel is hidden.
    Closed,
    /// The panel is showing.
    Open,
}

impl ThemeMenuState {
    /// The state after the toggle button is pressed.
    const fn toggled(self) -> Self {
        match self {
            Self::Closed => Self::Open,
            Self::Open => Self::Closed,
        }
    }

    /// The `aria-expanded` value for the toggle button.
    const fn aria_expanded(self) -> &'static str {
        match self {
            Self::Closed => "false",
            Self::Open => "true",
        }
    }

    /// The display class for the panel.
    ///
    /// The panel stays in the document while closed so the toggle button's
    /// `aria-controls` always names an element that exists.
    const fn panel_visibility_class(self) -> &'static str {
        match self {
            Self::Closed => "hidden",
            Self::Open => "flex",
        }
    }
}

/// The Tailwind background class for an accent's swatch.
///
/// The classes are written out in full because Tailwind only emits utilities
/// whose complete name appears in the source; building them with `format!`
/// would leave the swatches unstyled.
const fn accent_swatch_class(accent: Accent) -> &'static str {
    match accent {
        Accent::Rosewater => "bg-rosewater",
        Accent::Flamingo => "bg-flamingo",
        Accent::Pink => "bg-pink",
        Accent::Mauve => "bg-mauve",
        Accent::Red => "bg-red",
        Accent::Maroon => "bg-maroon",
        Accent::Peach => "bg-peach",
        Accent::Yellow => "bg-yellow",
        Accent::Green => "bg-green",
        Accent::Teal => "bg-teal",
        Accent::Sky => "bg-sky",
        Accent::Sapphire => "bg-sapphire",
        Accent::Blue => "bg-blue",
        Accent::Lavender => "bg-lavender",
    }
}

/// The page header.
#[component]
pub fn Header() -> Element {
    rsx! {
        header { class: "flex items-center gap-4 border-b border-surface0 bg-mantle px-4 py-2",
            h1 { class: "text-lg font-semibold text-accent", "Cubeccino" }
            // Only 3x3x3 exists until puzzle switching is built.
            select {
                aria_label: "Puzzle",
                disabled: true,
                class: "rounded border border-overlay0 bg-surface0 px-2 py-1 text-subtext1 disabled:cursor-not-allowed",
                option { value: "3x3x3", "3x3x3" }
            }
            ThemeMenu {}
        }
    }
}

/// The "Theme" button and the popover panel it toggles.
#[component]
fn ThemeMenu() -> Element {
    let mut state = use_signal(|| ThemeMenuState::Closed);
    let mut toggle_button = use_signal(|| None::<Rc<MountedData>>);

    rsx! {
        // Key events from the button and from inside the panel both bubble
        // to this wrapper, so Escape closes the panel from either.
        div {
            class: "relative ml-auto",
            onkeydown: move |event| {
                if event.key() == Key::Escape && state() == ThemeMenuState::Open {
                    state.set(ThemeMenuState::Closed);
                    // The focused control inside the panel is about to be
                    // hidden, which would drop focus onto the page body.
                    focus_element(toggle_button());
                }
            },
            button {
                r#type: "button",
                class: "rounded bg-surface0 px-3 py-1 text-text hover:bg-surface1 {FOCUS_RING}",
                aria_expanded: state().aria_expanded(),
                aria_controls: THEME_PANEL_ID,
                onmounted: move |event| toggle_button.set(Some(event.data())),
                onclick: move |_| state.set(state().toggled()),
                "Theme"
            }
            if state() == ThemeMenuState::Open {
                div {
                    class: DISMISS_LAYER_CLASS,
                    aria_hidden: "true",
                    onclick: move |_| state.set(ThemeMenuState::Closed),
                }
            }
            div {
                id: THEME_PANEL_ID,
                class: "{THEME_PANEL_CLASS} {state().panel_visibility_class()}",
                FlavourPicker {}
                AccentPicker {}
            }
        }
    }
}

/// Moves keyboard focus to `element`, if it has been mounted.
///
/// A failure leaves focus where the browser puts it and is logged, since the
/// panel has already closed and nothing else depends on the focus move.
fn focus_element(element: Option<Rc<MountedData>>) {
    let Some(element) = element else {
        return;
    };
    spawn(async move {
        if let Err(error) = element.set_focus(true).await {
            warn!("could not return focus to the theme button: {error}");
        }
    });
}

/// The group of buttons that picks the flavour.
#[component]
fn FlavourPicker() -> Element {
    let mut theme = use_context::<Signal<ThemeSettings>>();
    let current = theme().flavor;

    rsx! {
        fieldset {
            legend { class: LEGEND_CLASS, "Flavour" }
            div { class: "flex flex-wrap gap-2",
                for flavor in Flavor::ALL {
                    button {
                        key: "{flavor.attribute_value()}",
                        r#type: "button",
                        aria_pressed: if flavor == current { "true" } else { "false" },
                        class: if flavor == current {
                            "rounded bg-accent px-2 py-1 text-sm text-base {FOCUS_RING}"
                        } else {
                            "rounded bg-surface1 px-2 py-1 text-sm text-text hover:bg-surface2 {FOCUS_RING}"
                        },
                        onclick: move |_| theme.write().flavor = flavor,
                        "{flavor.label()}"
                    }
                }
            }
        }
    }
}

/// The grid of swatches that picks the accent.
#[component]
fn AccentPicker() -> Element {
    let mut theme = use_context::<Signal<ThemeSettings>>();
    let current = theme().accent;

    rsx! {
        fieldset {
            legend { class: LEGEND_CLASS, "Accent" }
            div { class: "grid grid-cols-7 gap-2 p-1",
                for accent in Accent::ALL {
                    button {
                        key: "{accent.attribute_value()}",
                        r#type: "button",
                        aria_label: accent.label(),
                        title: accent.label(),
                        aria_pressed: if accent == current { "true" } else { "false" },
                        class: if accent == current {
                            "size-7 rounded-full {accent_swatch_class(accent)} ring-2 ring-text ring-offset-2 ring-offset-surface0 {FOCUS_RING}"
                        } else {
                            "size-7 rounded-full {accent_swatch_class(accent)} {FOCUS_RING}"
                        },
                        onclick: move |_| theme.write().accent = accent,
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
    fn toggling_a_closed_theme_menu_opens_it() {
        assert_eq!(ThemeMenuState::Closed.toggled(), ThemeMenuState::Open);
    }

    #[test]
    fn toggling_an_open_theme_menu_closes_it() {
        assert_eq!(ThemeMenuState::Open.toggled(), ThemeMenuState::Closed);
    }

    #[test]
    fn theme_menu_state_reports_its_aria_expanded_value() {
        assert_eq!(ThemeMenuState::Closed.aria_expanded(), "false");
        assert_eq!(ThemeMenuState::Open.aria_expanded(), "true");
    }

    #[test]
    fn closed_theme_menu_panel_is_hidden_and_open_one_is_shown() {
        assert_eq!(ThemeMenuState::Closed.panel_visibility_class(), "hidden");
        assert_eq!(ThemeMenuState::Open.panel_visibility_class(), "flex");
    }

    #[test]
    fn accent_swatch_class_names_the_accent_background_for_every_accent() {
        for accent in Accent::ALL {
            assert_eq!(
                accent_swatch_class(accent),
                format!("bg-{}", accent.attribute_value())
            );
        }
    }

    #[test]
    fn accent_swatch_classes_are_distinct() {
        for (index, accent) in Accent::ALL.iter().enumerate() {
            for earlier in &Accent::ALL[..index] {
                assert_ne!(
                    accent_swatch_class(*accent),
                    accent_swatch_class(*earlier),
                    "{accent:?} and {earlier:?} share a swatch class"
                );
            }
        }
    }
}
