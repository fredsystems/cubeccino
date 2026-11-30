// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The page header: the app name, the puzzle selector and the theme menu.

use std::rc::Rc;

use cubeccino_core::Puzzle;
use dioxus::logger::tracing::warn;
use dioxus::prelude::*;

use super::FOCUS_RING;
use crate::scramble::ActivePuzzle;
use crate::theme::{Accent, Flavor, ThemeSettings};

/// The id of the theme menu's panel, referenced by the toggle button's
/// `aria-controls`.
const THEME_PANEL_ID: &str = "theme-menu-panel";

/// Classes for the theme menu's panel, positioned below its toggle button.
///
/// `z-30` puts it above the dismiss layer (`z-20`) and the bottom sheet
/// (`z-10`). The display class comes from
/// [`ThemeMenuState::panel_visibility_class`], so it is not set here.
const THEME_PANEL_CLASS: &str = "absolute right-0 top-full z-30 mt-2 w-72 flex-col gap-3 \
                                 rounded border border-overlay0 bg-surface0 p-3";

/// Classes for the transparent layer behind the open panel that closes it
/// when the user clicks anywhere outside it. It carries no colour.
const DISMISS_LAYER_CLASS: &str = "fixed inset-0 z-20";

/// The shared `name` of the flavour radio inputs, which makes them one group.
const FLAVOR_RADIO_NAME: &str = "theme-flavor";

/// The shared `name` of the accent radio inputs, which makes them one group.
const ACCENT_RADIO_NAME: &str = "theme-accent";

/// Classes for the legend naming a group of theme controls.
const LEGEND_CLASS: &str = "mb-1 text-sm text-text";

/// The keyboard focus ring for a label whose visually hidden radio input
/// holds the focus.
///
/// It is [`FOCUS_RING`] expressed with `has-focus-visible:` so the ring is
/// drawn on the visible label when its input is focused from the keyboard.
/// The literal classes live here so Tailwind's source scanner emits them.
const FOCUS_RING_WITHIN: &str = "has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-accent";

/// The keyboard focus ring for an accent swatch.
///
/// It is [`FOCUS_RING_WITHIN`] with a larger offset. A checked swatch draws a
/// selection ring and a gap in the panel's colour just outside itself, so the
/// focus outline sits beyond them and both stay visible. The literal classes
/// live here so Tailwind's source scanner emits them.
const SWATCH_FOCUS_RING: &str = "has-focus-visible:outline-2 has-focus-visible:outline-offset-4 has-focus-visible:outline-accent";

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

/// The puzzle for a `select` option value, which is the puzzle's WCA event
/// id.
fn puzzle_from_option(value: &str) -> Option<Puzzle> {
    value.parse().ok()
}

/// Makes the puzzle named by the option `value` the active one.
///
/// A value that names no puzzle is logged and the active puzzle is kept: the
/// options are generated from [`Puzzle::ALL`], so this only guards against a
/// malformed event.
fn switch_puzzle(active: ActivePuzzle, value: &str) {
    if let Some(puzzle) = puzzle_from_option(value) {
        let mut signal = active.0;
        signal.set(puzzle);
    } else {
        warn!("ignoring an unknown puzzle option {value:?}");
    }
}

/// The page header.
///
/// It reads the [`ActivePuzzle`] that the app provides; choosing a puzzle in
/// the selector writes it, and the scramble, the solve list and the
/// statistics follow it.
#[component]
pub fn Header() -> Element {
    let active = use_context::<ActivePuzzle>();
    rsx! {
        header { class: "flex items-center gap-4 border-b border-surface0 bg-mantle px-4 py-2",
            h1 { class: "border-b-2 border-accent text-lg font-semibold text-text", "Cubeccino" }
            select {
                aria_label: "Puzzle",
                class: "rounded border border-overlay0 bg-mantle px-2 py-1 text-text {FOCUS_RING}",
                onchange: move |event| switch_puzzle(active, &event.value()),
                for puzzle in Puzzle::ALL {
                    option {
                        key: "{puzzle.wca_event_id()}",
                        value: puzzle.wca_event_id(),
                        selected: puzzle == active.get(),
                        "{puzzle.display_name()}"
                    }
                }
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
                class: "rounded border border-overlay0 bg-base px-3 py-1 text-text hover:bg-crust {FOCUS_RING}",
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
                FlavorPicker {}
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

/// The group of radio inputs that picks the flavour.
///
/// Native radio inputs give arrow-key navigation and a single tab stop. Each
/// input is visually hidden inside a label that is styled from the input's
/// state. The selected flavour is marked with a check glyph as well as the
/// accent border, so it is not conveyed by colour alone. The glyph is always
/// rendered, and only hidden when unselected, so selecting never reflows the
/// row.
#[component]
fn FlavorPicker() -> Element {
    let mut theme = use_context::<Signal<ThemeSettings>>();
    let current = theme().flavor;

    rsx! {
        fieldset {
            legend { class: LEGEND_CLASS, "Flavour" }
            div { class: "flex flex-wrap gap-2",
                for flavor in Flavor::ALL {
                    label {
                        key: "{flavor.attribute_value()}",
                        class: "relative inline-flex cursor-pointer items-center gap-1 rounded border border-overlay0 bg-base px-2 py-1 text-sm text-text hover:bg-mantle has-checked:border-accent {FOCUS_RING_WITHIN}",
                        input {
                            r#type: "radio",
                            name: FLAVOR_RADIO_NAME,
                            value: flavor.attribute_value(),
                            checked: flavor == current,
                            class: "peer sr-only",
                            onchange: move |_| theme.write().flavor = flavor,
                        }
                        span { aria_hidden: "true", class: "invisible peer-checked:visible", "✓" }
                        "{flavor.label()}"
                    }
                }
            }
        }
    }
}

/// The group of swatch radio inputs that picks the accent.
///
/// As with the flavour picker, each swatch is a label around a visually
/// hidden native radio input, which is named by its `aria-label`.
#[component]
fn AccentPicker() -> Element {
    let mut theme = use_context::<Signal<ThemeSettings>>();
    let current = theme().accent;

    rsx! {
        fieldset {
            legend { class: LEGEND_CLASS, "Accent" }
            div { class: "grid grid-cols-7 gap-2 p-1",
                for accent in Accent::ALL {
                    label {
                        key: "{accent.attribute_value()}",
                        title: accent.label(),
                        class: "relative size-7 cursor-pointer rounded-full {accent_swatch_class(accent)} has-checked:ring-2 has-checked:ring-text has-checked:ring-offset-2 has-checked:ring-offset-surface0 {SWATCH_FOCUS_RING}",
                        input {
                            r#type: "radio",
                            name: ACCENT_RADIO_NAME,
                            value: accent.attribute_value(),
                            aria_label: accent.label(),
                            checked: accent == current,
                            class: "sr-only",
                            onchange: move |_| theme.write().accent = accent,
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

    #[test]
    fn every_puzzles_option_value_maps_back_to_it() {
        for puzzle in Puzzle::ALL {
            assert_eq!(puzzle_from_option(puzzle.wca_event_id()), Some(puzzle));
        }
    }

    #[test]
    fn option_values_that_name_no_puzzle_map_to_none() {
        for value in ["", "3x3x3", "3x3", "333 ", "000", "Cube3x3", "888"] {
            assert_eq!(puzzle_from_option(value), None, "{value:?}");
        }
    }

    /// The puzzle signal and the active-puzzle context built from it.
    #[derive(Clone, Default)]
    struct PuzzleProbe(std::rc::Rc<std::cell::Cell<Option<Signal<Puzzle>>>>);

    #[component]
    fn SelectorHarness() -> Element {
        let puzzle = use_signal(|| Puzzle::Cube3x3);
        use_context_provider(|| ActivePuzzle(puzzle));
        use_context_provider(|| Signal::new(ThemeSettings::default()));
        use_context::<PuzzleProbe>().0.set(Some(puzzle));
        rsx! { Header {} }
    }

    #[test]
    fn a_change_writes_the_chosen_puzzle_to_the_active_puzzle() {
        let probe = PuzzleProbe::default();
        let mut dom = VirtualDom::new(SelectorHarness).with_root_context(probe.clone());
        dom.rebuild_in_place();
        let puzzle = probe.0.get().unwrap();
        let active = ActivePuzzle(puzzle);

        for chosen in Puzzle::ALL {
            dom.in_runtime(|| switch_puzzle(active, chosen.wca_event_id()));
            assert_eq!(dom.in_runtime(|| active.get()), chosen);
        }
    }

    #[test]
    fn an_unknown_value_keeps_the_active_puzzle() {
        let probe = PuzzleProbe::default();
        let mut dom = VirtualDom::new(SelectorHarness).with_root_context(probe.clone());
        dom.rebuild_in_place();
        let active = ActivePuzzle(probe.0.get().unwrap());

        dom.in_runtime(|| switch_puzzle(active, "222"));
        dom.in_runtime(|| switch_puzzle(active, "nonsense"));
        assert_eq!(dom.in_runtime(|| active.get()), Puzzle::Cube2x2);
    }

    #[test]
    fn the_selector_lists_every_puzzle_by_event_id_and_selects_the_active_one() {
        let probe = PuzzleProbe::default();
        let mut dom = VirtualDom::new(SelectorHarness).with_root_context(probe);
        let drawn = format!("{:?}", dom.rebuild_to_vec());
        for puzzle in Puzzle::ALL {
            let value = format!("Text(\"{}\")", puzzle.wca_event_id());
            assert!(drawn.contains(&value), "no option {value} in {drawn}");
        }
        assert_eq!(
            drawn.matches("name: \"selected\"").count(),
            Puzzle::ALL.len(),
            "every option sets its selected state"
        );
        assert!(!drawn.contains("disabled"), "the selector is enabled");
    }

    #[test]
    fn the_selector_no_longer_claims_only_one_puzzle_exists() {
        let production = include_str!("header.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        assert!(!production.contains("disabled: true"));
        assert!(!production.contains("3x3x3"));
    }
}
