// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The page header: the app name, the puzzle selector, and the settings and
//! theme menus.
//!
//! The two menus are popovers that share one rule set: only one is open at a
//! time, Escape closes the open one and returns focus to its button, a click
//! outside closes it, and so does focus moving outside it (for example by
//! tabbing out).

use std::rc::Rc;

use cubeccino_core::{Precision, Puzzle};
use cubeccino_timer::InspectionMode;
use dioxus::document;
use dioxus::logger::tracing::warn;
use dioxus::prelude::*;

use super::FOCUS_RING;
use crate::focus::{blur_element, focus_element};
use crate::save_notice::{ButtonFocus, focus_place, retry_aria_disabled, use_focus_return};
use crate::scramble::ActivePuzzle;
use crate::settings::{
    HOLD_THRESHOLD_MAX_MS, HOLD_THRESHOLD_STEP_MS, change_settings, hold_threshold_from_input,
    use_settings, use_settings_save,
};
use crate::storage::RETRY_SAVE_LABEL;
use crate::theme::{Accent, Flavor, ThemeSettings};
use crate::timer::controller::{TimerActivity, TimerHandle};

/// The id of the range input for the hold threshold, referenced by its label.
const HOLD_THRESHOLD_ID: &str = "settings-hold-threshold";

/// The shared `name` of the inspection radio inputs, which makes them one
/// group.
const INSPECTION_RADIO_NAME: &str = "settings-inspection";

/// The shared `name` of the precision radio inputs, which makes them one
/// group.
const PRECISION_RADIO_NAME: &str = "settings-precision";

/// The inspection choices, in display order, with their labels.
const INSPECTION_CHOICES: [(InspectionMode, &str); 2] = [
    (InspectionMode::Off, "Off"),
    (InspectionMode::Wca, "WCA (15 s)"),
];

/// The precision choices, in display order, with their labels.
const PRECISION_CHOICES: [(Precision, &str); 2] = [
    (Precision::Hundredths, "0.01 s (WCA)"),
    (Precision::Thousandths, "0.001 s"),
];

/// Classes for a menu's panel, positioned below the header.
///
/// Below `sm` the panel is positioned against the header ([`HEADER_CLASS`] is
/// `relative`, and [`MENU_WRAPPER_CLASS`] is not positioned there), spanning it
/// between `inset-x-2` margins, so it is always inside the viewport however
/// wide the header's items are. From `sm` it is `w-72` (288 px) and right-aligned
/// to its toggle's wrapper, which `sm:relative` makes the positioned parent;
/// there the toggle is always far enough from the left edge for it to fit.
///
/// `z-30` puts it above the dismiss layer (`z-20`) and the bottom sheet
/// (`z-10`). The display class comes from
/// [`MenuState::panel_visibility_class`], so it is not set here.
const PANEL_CLASS: &str = "absolute inset-x-2 top-full z-30 mt-2 flex-col gap-3 \
                           rounded border border-overlay0 bg-surface0 p-3 \
                           sm:inset-x-auto sm:right-0 sm:w-72";

/// Classes for the page header. `relative` makes it the positioned parent of
/// the panels below `sm`, without a stacking context of its own.
///
/// `flex-wrap` lets the items that do not fit on one row, as at 320 px, drop to
/// a second one instead of overflowing past the viewport's right edge, with
/// `gap-y-2` between the rows. The header grows taller and pushes the page
/// down: it is in the flow, above the timer area, so nothing is covered. The
/// panels' `top-full` is a share of the header's own height, so they sit
/// directly under it on one row or two.
const HEADER_CLASS: &str = "relative flex flex-wrap items-center gap-x-4 gap-y-2 border-b border-surface0 bg-mantle px-4 py-2";

/// Classes for the group holding both menu toggles. `ml-auto` keeps it at the
/// right, on whichever row it falls; its two toggles never separate.
const TOGGLE_GROUP_CLASS: &str = "ml-auto flex items-center gap-2";

/// Classes for a menu's wrapper. It is positioned only from `sm`: below it the
/// panel is positioned against the header instead.
const MENU_WRAPPER_CLASS: &str = "outline-none sm:relative";

/// Classes for the transparent layer behind the open panel that closes it
/// when the user clicks anywhere outside it. It carries no colour.
const DISMISS_LAYER_CLASS: &str = "fixed inset-0 z-20";

/// The stacking classes of a menu's toggle button: above the dismiss layer
/// (`z-20`), below the panels (`z-30`).
///
/// The layer covers the whole viewport, so a toggle that is not stacked above
/// it sits underneath: with one menu open, the first click on the other menu's
/// button would only close the open one. `relative` is what lets `z-25` apply.
/// The literal classes live here so Tailwind's source scanner emits them.
const TOGGLE_STACKING: &str = "relative z-25";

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

/// Which header menu the user can open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuKind {
    /// The settings menu.
    Settings,
    /// The theme menu.
    Theme,
}

impl MenuKind {
    /// The id of the menu's wrapper, which the focus check looks inside.
    const fn wrapper_id(self) -> &'static str {
        match self {
            Self::Settings => "settings-menu",
            Self::Theme => "theme-menu",
        }
    }

    /// The id of the menu's panel, referenced by the toggle button's
    /// `aria-controls`.
    const fn panel_id(self) -> &'static str {
        match self {
            Self::Settings => "settings-menu-panel",
            Self::Theme => "theme-menu-panel",
        }
    }

    /// What the focus move on closing is called in a log message.
    const fn button_name(self) -> &'static str {
        match self {
            Self::Settings => "settings button",
            Self::Theme => "theme button",
        }
    }
}

/// Which header menu is open, if any. At most one is, so opening a menu
/// closes the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpenMenu {
    /// Both panels are hidden.
    Neither,
    /// The settings panel is showing.
    Settings,
    /// The theme panel is showing.
    Theme,
}

impl OpenMenu {
    /// The menu `kind`'s state.
    const fn state_of(self, kind: MenuKind) -> MenuState {
        match (self, kind) {
            (Self::Settings, MenuKind::Settings) | (Self::Theme, MenuKind::Theme) => {
                MenuState::Open
            }
            (Self::Neither | Self::Settings | Self::Theme, _) => MenuState::Closed,
        }
    }

    /// What is open after the toggle button of `kind` is pressed: its menu
    /// opens, or closes if it was the open one, and any other menu closes.
    const fn toggled(self, kind: MenuKind) -> Self {
        match (self.state_of(kind), kind) {
            (MenuState::Open, _) => Self::Neither,
            (MenuState::Closed, MenuKind::Settings) => Self::Settings,
            (MenuState::Closed, MenuKind::Theme) => Self::Theme,
        }
    }

    /// What is open after the menu of `kind` is closed: the same, unless
    /// another menu has been opened since, which stays open.
    const fn closed(self, kind: MenuKind) -> Self {
        match self.state_of(kind) {
            MenuState::Open => Self::Neither,
            MenuState::Closed => self,
        }
    }
}

/// Whether a menu's panel is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuState {
    /// The panel is hidden.
    Closed,
    /// The panel is showing.
    Open,
}

impl MenuState {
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

/// Where keyboard focus is once a focus move has settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FocusAfter {
    /// Still inside the menu's wrapper.
    Inside,
    /// Outside it, on another control or on the page.
    Outside,
}

/// Whether the menu of `kind` closes now that focus has settled at `focus`:
/// only if it is the open menu and focus is outside it. A menu that another
/// menu's button has just replaced is already closed and is left alone.
const fn closes_on_focus_out(open: OpenMenu, kind: MenuKind, focus: FocusAfter) -> bool {
    matches!(
        (open.state_of(kind), focus),
        (MenuState::Open, FocusAfter::Outside)
    )
}

/// The script that reports whether keyboard focus is inside the element with
/// `wrapper_id`, once the focus move that triggered a `focusout` has settled.
///
/// Dioxus's focus events carry no related target, so the question is asked of
/// the document. During `focusout` the document's active element is not yet
/// the element receiving focus, so the script waits one task first. The id is
/// embedded as a JSON string, a valid JavaScript literal.
fn focus_inside_script(wrapper_id: &str) -> String {
    let id = serde_json::Value::String(wrapper_id.to_owned()).to_string();
    format!(
        "await new Promise(resolve => setTimeout(resolve, 0));\n\
         const wrapper = document.getElementById({id});\n\
         return wrapper !== null && wrapper.contains(document.activeElement);"
    )
}

/// Closes the menu of `kind` if keyboard focus has left its wrapper.
///
/// Focus is not moved: it is already where the user put it. If the check
/// cannot run the menu stays open, as it did before this rule existed.
fn close_when_focus_leaves(mut open: Signal<OpenMenu>, kind: MenuKind) {
    if open.peek().state_of(kind) != MenuState::Open {
        return;
    }
    let script = focus_inside_script(kind.wrapper_id());
    spawn(async move {
        let focus = match document::eval(&script).join::<bool>().await {
            Ok(true) => FocusAfter::Inside,
            Ok(false) => FocusAfter::Outside,
            Err(error) => {
                warn!("could not tell where focus went: {error}");
                FocusAfter::Inside
            }
        };
        // Read now, after the wait: another menu may have opened meanwhile.
        let current = *open.peek();
        if closes_on_focus_out(current, kind, focus) {
            open.set(current.closed(kind));
        }
    });
}

/// The wrapper, toggle button, dismiss layer and panel shared by both menus.
///
/// The wrapper is focusable (`tabindex="-1"`, so not a tab stop) so that a
/// click on the panel's padding or on a button that takes no focus on click
/// leaves focus inside it instead of on the page, which would otherwise look
/// like focus leaving.
fn menu_chrome(
    kind: MenuKind,
    label: &'static str,
    mut open: Signal<OpenMenu>,
    mut toggle_button: Signal<Option<Rc<MountedData>>>,
    panel: Element,
) -> Element {
    let state = open().state_of(kind);
    rsx! {
        // Key events from the button and from inside the panel both bubble
        // to this wrapper, so Escape closes the panel from either, and so do
        // focus events.
        div {
            id: kind.wrapper_id(),
            tabindex: "-1",
            class: MENU_WRAPPER_CLASS,
            onkeydown: move |event| {
                if event.key() == Key::Escape && open().state_of(kind) == MenuState::Open {
                    open.set(open().closed(kind));
                    // The focused control inside the panel is about to be
                    // hidden, which would drop focus onto the page body.
                    focus_element(toggle_button(), kind.button_name());
                }
            },
            onfocusout: move |_| close_when_focus_leaves(open, kind),
            button {
                r#type: "button",
                class: "{TOGGLE_STACKING} rounded border border-overlay0 bg-base px-3 py-1 text-text hover:bg-crust {FOCUS_RING}",
                aria_expanded: state.aria_expanded(),
                aria_controls: kind.panel_id(),
                onmounted: move |event| toggle_button.set(Some(event.data())),
                onclick: move |_| open.set(open().toggled(kind)),
                "{label}"
            }
            if state == MenuState::Open {
                div {
                    class: DISMISS_LAYER_CLASS,
                    aria_hidden: "true",
                    onclick: move |_| open.set(open().closed(kind)),
                }
            }
            div {
                id: kind.panel_id(),
                class: "{PANEL_CLASS} {state.panel_visibility_class()}",
                {panel}
            }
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

/// How the user last worked the puzzle selector.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SelectInput {
    /// With a pointer: the native list was opened by a click or a tap.
    Pointer,
    /// With the keyboard, or with nothing seen: the default.
    #[default]
    Keyboard,
}

/// What the selector does with focus once its value has changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FocusAfterChange {
    /// Give focus back to the page.
    Blur,
    /// Leave focus on the selector.
    Keep,
}

/// What to do with focus after a change made with `input`.
///
/// A pointer user is done with the selector once they have picked, and a
/// focused select would keep the page's keys, Space among them, from the
/// timer. A keyboard user is not: the arrow keys on a closed select change its
/// value on every press, and blurring would end their selection after the
/// first.
const fn focus_after_change(input: SelectInput) -> FocusAfterChange {
    match input {
        SelectInput::Pointer => FocusAfterChange::Blur,
        SelectInput::Keyboard => FocusAfterChange::Keep,
    }
}

/// Closes whichever menu is open when an attempt starts.
///
/// The header becomes inert while the timer is active, which would leave an
/// open panel showing but unreachable. The effect reads the activity memo, so
/// it runs when the timer enters or leaves activity and not on every tick, and
/// it writes only when a menu is open.
fn use_close_menus_when_active(mut open: Signal<OpenMenu>, timer: TimerHandle) {
    use_effect(move || {
        if timer.activity() == TimerActivity::Active && *open.peek() != OpenMenu::Neither {
            open.set(OpenMenu::Neither);
        }
    });
}

/// The page header.
///
/// It reads the [`ActivePuzzle`] and the [`TimerHandle`] that the app
/// provides. Choosing a puzzle in the selector writes the active puzzle, and
/// the scramble, the solve list and the statistics follow it. A selector
/// changed with a pointer then gives up focus so the timer's Space works
/// without a click elsewhere; one changed with the keyboard keeps it. It
/// provides which menu is open to the two menus, and closes it when an
/// attempt starts.
#[component]
pub fn Header() -> Element {
    let active = use_context::<ActivePuzzle>();
    let timer = use_context::<TimerHandle>();
    let open = use_context_provider(|| Signal::new(OpenMenu::Neither));
    use_close_menus_when_active(open, timer);
    let mut selector = use_signal(|| None::<Rc<MountedData>>);
    let mut select_input = use_signal(SelectInput::default);
    rsx! {
        header { class: HEADER_CLASS,
            h1 { class: "border-b-2 border-accent text-lg font-semibold text-text", "Cubeccino" }
            select {
                aria_label: "Puzzle",
                class: "rounded border border-overlay0 bg-mantle px-2 py-1 text-text {FOCUS_RING}",
                onmounted: move |event| selector.set(Some(event.data())),
                onpointerdown: move |_| select_input.set(SelectInput::Pointer),
                onkeydown: move |_| select_input.set(SelectInput::Keyboard),
                onchange: move |event| {
                    switch_puzzle(active, &event.value());
                    if focus_after_change(select_input()) == FocusAfterChange::Blur {
                        blur_element(selector(), "puzzle selector");
                    }
                    // The next change is a keyboard one until a pointer says
                    // otherwise.
                    select_input.set(SelectInput::Keyboard);
                },
                for puzzle in Puzzle::ALL {
                    option {
                        key: "{puzzle.wca_event_id()}",
                        value: puzzle.wca_event_id(),
                        selected: puzzle == active.get(),
                        "{puzzle.display_name()}"
                    }
                }
            }
            div { class: TOGGLE_GROUP_CLASS,
                SettingsMenu {}
                ThemeMenu {}
            }
        }
    }
}

/// The "Settings" button and the popover panel it toggles.
#[component]
fn SettingsMenu() -> Element {
    let open = use_context::<Signal<OpenMenu>>();
    let toggle_button = use_signal(|| None::<Rc<MountedData>>);
    // The toggle takes focus back when the save notice goes: see
    // [`SettingsFocusTarget`].
    use_context_provider(|| SettingsFocusTarget(toggle_button));
    menu_chrome(
        MenuKind::Settings,
        "Settings",
        open,
        toggle_button,
        rsx! {
            InspectionPicker {}
            HoldThresholdSlider {}
            PrecisionPicker {}
            SettingsSaveNotice {}
        },
    )
}

/// Where focus goes when the save notice goes away while its button held it:
/// the Settings toggle button, provided by [`SettingsMenu`].
///
/// It is a stable element that is always there, shows a focus ring, and is a
/// button, so the timer keeps Space while it is focused. A form control in the
/// panel would not do: the timer leaves Space to an input, and a Space meant to
/// start the timer could change a setting instead. The panel's controls stay in
/// the tab order, one Tab away.
#[derive(Clone, Copy)]
struct SettingsFocusTarget(Signal<Option<Rc<MountedData>>>);

/// The notice that recent settings changes are not saved, with the button that
/// tries once more. Draws nothing while the settings are saved or being saved
/// for the first time.
///
/// The settings keep working in memory, and storage still holds what it last
/// confirmed. Nothing retries by itself, so this is how a user whose storage
/// has since freed up gets the changes saved without making another.
///
/// The button stays mounted while a retry runs, inactive and `aria-disabled`,
/// so a keyboard user who activated it keeps their place. If the retry takes
/// while the button holds focus, focus moves to the Settings toggle: see
/// [`use_focus_return`]. The component is always mounted, so that it can see
/// the notice go.
#[component]
fn SettingsSaveNotice() -> Element {
    let save = use_settings_save();
    let target = use_context::<SettingsFocusTarget>();
    let mut held = use_signal(ButtonFocus::default);
    use_focus_return(
        move || save.status(),
        held,
        target.0,
        "settings toggle",
        focus_place,
    );
    let status = save.status();
    let Some(failure) = status.failure() else {
        return rsx! {};
    };
    let notice = failure.notice("Recent settings changes");
    rsx! {
        div { role: "status", class: "flex flex-col items-start gap-2 text-sm text-text",
            p { "{notice}" }
            button {
                r#type: "button",
                class: "rounded border border-overlay0 bg-base px-2 py-1 text-sm text-text hover:bg-mantle {FOCUS_RING}",
                aria_disabled: retry_aria_disabled(status),
                onfocus: move |_| held.set(ButtonFocus::Held),
                onclick: move |_| save.retry(),
                "{RETRY_SAVE_LABEL}"
            }
        }
    }
}

/// The "Theme" button and the popover panel it toggles.
#[component]
fn ThemeMenu() -> Element {
    let open = use_context::<Signal<OpenMenu>>();
    let toggle_button = use_signal(|| None::<Rc<MountedData>>);
    menu_chrome(
        MenuKind::Theme,
        "Theme",
        open,
        toggle_button,
        rsx! {
            FlavorPicker {}
            AccentPicker {}
        },
    )
}

/// The group of radio inputs that picks the inspection mode.
///
/// Built like the flavour picker: native radios, visually hidden inside
/// labels, with a check glyph so the choice is not conveyed by colour alone.
#[component]
fn InspectionPicker() -> Element {
    let settings = use_settings();
    let current = settings().timer.inspection;

    rsx! {
        fieldset {
            legend { class: LEGEND_CLASS, "Inspection" }
            div { class: "flex flex-wrap gap-2",
                for (mode , label) in INSPECTION_CHOICES {
                    label {
                        key: "{label}",
                        class: "relative inline-flex cursor-pointer items-center gap-1 rounded border border-overlay0 bg-base px-2 py-1 text-sm text-text hover:bg-mantle has-checked:border-accent {FOCUS_RING_WITHIN}",
                        input {
                            r#type: "radio",
                            name: INSPECTION_RADIO_NAME,
                            checked: mode == current,
                            class: "peer sr-only",
                            onchange: move |_| {
                                change_settings(settings, |s| s.timer.inspection = mode);
                            },
                        }
                        span { aria_hidden: "true", class: "invisible peer-checked:visible", "✓" }
                        "{label}"
                    }
                }
            }
        }
    }
}

/// The range input that sets how long the trigger is held before the timer is
/// ready, with its value shown in milliseconds.
#[component]
fn HoldThresholdSlider() -> Element {
    let settings = use_settings();
    let threshold = settings().timer.hold_threshold_ms;

    rsx! {
        div { class: "flex flex-col gap-1",
            label { r#for: HOLD_THRESHOLD_ID, class: LEGEND_CLASS, "Hold threshold" }
            div { class: "flex items-center gap-2",
                input {
                    id: HOLD_THRESHOLD_ID,
                    r#type: "range",
                    min: "0",
                    max: "{HOLD_THRESHOLD_MAX_MS}",
                    step: "{HOLD_THRESHOLD_STEP_MS}",
                    value: "{threshold}",
                    class: "flex-1 accent-accent {FOCUS_RING}",
                    oninput: move |event| {
                        if let Some(ms) = hold_threshold_from_input(&event.value()) {
                            change_settings(settings, |s| s.timer.hold_threshold_ms = ms);
                        }
                    },
                }
                output { class: "w-16 text-right font-mono tabular-nums text-text",
                    "{threshold} ms"
                }
            }
        }
    }
}

/// The group of radio inputs that picks how much of a second times show.
#[component]
fn PrecisionPicker() -> Element {
    let settings = use_settings();
    let current = settings().precision;

    rsx! {
        fieldset {
            legend { class: LEGEND_CLASS, "Time precision" }
            div { class: "flex flex-wrap gap-2",
                for (precision , label) in PRECISION_CHOICES {
                    label {
                        key: "{label}",
                        class: "relative inline-flex cursor-pointer items-center gap-1 rounded border border-overlay0 bg-base px-2 py-1 text-sm text-text hover:bg-mantle has-checked:border-accent {FOCUS_RING_WITHIN}",
                        input {
                            r#type: "radio",
                            name: PRECISION_RADIO_NAME,
                            checked: precision == current,
                            class: "peer sr-only",
                            onchange: move |_| change_settings(settings, |s| s.precision = precision),
                        }
                        span { aria_hidden: "true", class: "invisible peer-checked:visible", "✓" }
                        "{label}"
                    }
                }
            }
        }
    }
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
    use std::fmt::Write;

    use super::*;
    use crate::storage::{SaveFailure, SaveStatus};

    #[test]
    fn pressing_a_closed_menus_button_opens_it() {
        assert_eq!(OpenMenu::Neither.toggled(MenuKind::Theme), OpenMenu::Theme);
        assert_eq!(
            OpenMenu::Neither.toggled(MenuKind::Settings),
            OpenMenu::Settings
        );
    }

    #[test]
    fn pressing_the_open_menus_button_closes_it() {
        assert_eq!(OpenMenu::Theme.toggled(MenuKind::Theme), OpenMenu::Neither);
        assert_eq!(
            OpenMenu::Settings.toggled(MenuKind::Settings),
            OpenMenu::Neither
        );
    }

    #[test]
    fn opening_one_menu_closes_the_other() {
        assert_eq!(
            OpenMenu::Theme.toggled(MenuKind::Settings),
            OpenMenu::Settings
        );
        assert_eq!(OpenMenu::Settings.toggled(MenuKind::Theme), OpenMenu::Theme);
    }

    #[test]
    fn at_most_one_menu_is_open_in_every_state() {
        for open in [OpenMenu::Neither, OpenMenu::Settings, OpenMenu::Theme] {
            let showing = [MenuKind::Settings, MenuKind::Theme]
                .into_iter()
                .filter(|kind| open.state_of(*kind) == MenuState::Open)
                .count();
            assert!(showing <= 1, "{open:?}");
            assert_eq!(showing, usize::from(open != OpenMenu::Neither), "{open:?}");
        }
    }

    #[test]
    fn closing_a_menu_closes_only_that_menu() {
        assert_eq!(OpenMenu::Theme.closed(MenuKind::Theme), OpenMenu::Neither);
        assert_eq!(
            OpenMenu::Settings.closed(MenuKind::Settings),
            OpenMenu::Neither
        );
        // Another menu opened since: it stays open.
        assert_eq!(
            OpenMenu::Settings.closed(MenuKind::Theme),
            OpenMenu::Settings
        );
        assert_eq!(OpenMenu::Theme.closed(MenuKind::Settings), OpenMenu::Theme);
        assert_eq!(OpenMenu::Neither.closed(MenuKind::Theme), OpenMenu::Neither);
    }

    #[test]
    fn menu_state_reports_its_aria_expanded_value() {
        assert_eq!(MenuState::Closed.aria_expanded(), "false");
        assert_eq!(MenuState::Open.aria_expanded(), "true");
    }

    #[test]
    fn a_closed_menu_panel_is_hidden_and_an_open_one_is_shown() {
        assert_eq!(MenuState::Closed.panel_visibility_class(), "hidden");
        assert_eq!(MenuState::Open.panel_visibility_class(), "flex");
    }

    #[test]
    fn the_two_menus_have_distinct_ids() {
        let kinds = [MenuKind::Settings, MenuKind::Theme];
        for (index, kind) in kinds.iter().enumerate() {
            assert_ne!(kind.wrapper_id(), kind.panel_id());
            for other in &kinds[index + 1..] {
                assert_ne!(kind.wrapper_id(), other.wrapper_id());
                assert_ne!(kind.panel_id(), other.panel_id());
            }
        }
    }

    #[test]
    fn a_menu_closes_when_focus_settles_outside_it_and_not_when_it_stays_inside() {
        for kind in [MenuKind::Settings, MenuKind::Theme] {
            let open = match kind {
                MenuKind::Settings => OpenMenu::Settings,
                MenuKind::Theme => OpenMenu::Theme,
            };
            assert!(
                closes_on_focus_out(open, kind, FocusAfter::Outside),
                "{kind:?}"
            );
            assert!(
                !closes_on_focus_out(open, kind, FocusAfter::Inside),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn focus_leaving_a_menu_that_is_no_longer_open_closes_nothing() {
        // Focus moved from the theme menu to the settings button, which has
        // opened the settings menu: the theme menu must not close it.
        assert!(!closes_on_focus_out(
            OpenMenu::Settings,
            MenuKind::Theme,
            FocusAfter::Outside
        ));
        assert!(!closes_on_focus_out(
            OpenMenu::Neither,
            MenuKind::Settings,
            FocusAfter::Outside
        ));
    }

    #[test]
    fn the_focus_script_waits_a_task_then_asks_whether_the_wrapper_holds_focus() {
        let script = focus_inside_script("theme-menu");
        assert_eq!(
            script,
            "await new Promise(resolve => setTimeout(resolve, 0));\n\
             const wrapper = document.getElementById(\"theme-menu\");\n\
             return wrapper !== null && wrapper.contains(document.activeElement);"
        );
    }

    #[test]
    fn the_focus_script_embeds_the_id_as_a_json_string() {
        let script = focus_inside_script("a\"); alert(1); (\"");
        assert!(
            script.contains("getElementById(\"a\\\"); alert(1); (\\\"\")"),
            "{script}"
        );
    }

    #[test]
    fn the_inspection_choices_cover_both_modes_once_with_labels() {
        let modes: Vec<InspectionMode> = INSPECTION_CHOICES.iter().map(|(mode, _)| *mode).collect();
        assert_eq!(modes, [InspectionMode::Off, InspectionMode::Wca]);
        let labels: Vec<&str> = INSPECTION_CHOICES.iter().map(|(_, label)| *label).collect();
        assert_eq!(labels, ["Off", "WCA (15 s)"]);
    }

    #[test]
    fn the_precision_choices_cover_both_precisions_once_with_labels() {
        let precisions: Vec<Precision> = PRECISION_CHOICES.iter().map(|(p, _)| *p).collect();
        assert_eq!(precisions, [Precision::Hundredths, Precision::Thousandths]);
        let labels: Vec<&str> = PRECISION_CHOICES.iter().map(|(_, label)| *label).collect();
        assert_eq!(labels, ["0.01 s (WCA)", "0.001 s"]);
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
        use_context_provider(|| Signal::new(crate::settings::Settings::default()));
        // A test that wants the settings unsaved puts a status in the root.
        let status = try_consume_context::<SaveStatus>().unwrap_or(SaveStatus::Saved);
        use_context_provider(|| crate::settings::SettingsSaveHandle::with_status(status));
        let on_start = use_callback(|()| {});
        let on_finish = use_callback(|_| {});
        let _timer = crate::timer::controller::use_timer_controller(on_start, on_finish);
        use_context::<PuzzleProbe>().0.set(Some(puzzle));
        rsx! { Header {} }
    }

    #[test]
    fn both_menus_listen_for_focus_leaving() {
        let probe = PuzzleProbe::default();
        let mut dom = VirtualDom::new(SelectorHarness).with_root_context(probe);
        let drawn = format!("{:?}", dom.rebuild_to_vec());
        assert_eq!(
            drawn
                .matches("NewEventListener { name: \"focusout\"")
                .count(),
            2,
            "one focusout listener on each menu's wrapper: {drawn}"
        );
    }

    /// The range input's `max` and `step` are interpolated from the settings
    /// constants, so they are rendered attributes. Its `min` is the literal
    /// `"0"`, which lives in the element template that a mutation list does
    /// not print, so it is not checked here.
    #[test]
    fn the_hold_threshold_range_input_renders_the_settings_range_and_step() {
        let probe = PuzzleProbe::default();
        let mut dom = VirtualDom::new(SelectorHarness).with_root_context(probe);
        let drawn = format!("{:?}", dom.rebuild_to_vec());
        assert!(
            drawn.contains("name: \"max\", ns: None, value: Text(\"1000\")"),
            "{drawn}"
        );
        assert!(
            drawn.contains("name: \"step\", ns: None, value: Text(\"50\")"),
            "{drawn}"
        );
        assert!(drawn.contains("name: \"value\", ns: None, value: Text(\"300\")"));
        assert_eq!(HOLD_THRESHOLD_MAX_MS % HOLD_THRESHOLD_STEP_MS, 0);
    }

    /// The pieces of the menu-closing harness.
    type ClosePieces = (Signal<OpenMenu>, TimerHandle);

    /// Hands the closing harness's pieces to the test.
    #[derive(Clone, Default)]
    struct CloseProbe(std::rc::Rc<std::cell::Cell<Option<ClosePieces>>>);

    /// A header-like owner of the open-menu signal, with the closing hook.
    #[component]
    fn CloseHarness() -> Element {
        let open = use_signal(|| OpenMenu::Neither);
        let on_start = use_callback(|()| {});
        let on_finish = use_callback(|_| {});
        let timer = crate::timer::controller::use_timer_controller(on_start, on_finish);
        use_close_menus_when_active(open, timer);
        use_context::<CloseProbe>().0.set(Some((open, timer)));
        rsx! {}
    }

    fn press_input(
        kind: cubeccino_timer::TimerInput,
        t: u64,
    ) -> crate::timer::input::RawTimerInput {
        crate::timer::input::RawTimerInput {
            kind,
            source: cubeccino_core::TimingSource::Keyboard,
            at: cubeccino_timer::MonotonicMillis::new(t),
            wall_clock: cubeccino_core::UtcMillis::from_millis(0),
            modifiers: crate::timer::input::PressModifiers::None,
            origin: crate::timer::input::EdgeOrigin::Observed,
        }
    }

    fn settle(dom: &mut VirtualDom) {
        for _ in 0..8 {
            dom.render_immediate_to_vec();
        }
    }

    #[test]
    fn an_open_menu_closes_when_the_timer_becomes_active() {
        use cubeccino_timer::TimerInput;
        for opened in [OpenMenu::Theme, OpenMenu::Settings] {
            let probe = CloseProbe::default();
            let mut dom = VirtualDom::new(CloseHarness).with_root_context(probe.clone());
            dom.rebuild_in_place();
            settle(&mut dom);
            let (mut open, timer) = probe.0.get().unwrap();

            dom.in_runtime(|| open.set(opened));
            settle(&mut dom);
            assert_eq!(dom.in_runtime(|| *open.peek()), opened, "at rest it stays");

            dom.in_runtime(|| {
                let _ = timer.handle_input(press_input(TimerInput::Press, 1_000));
            });
            settle(&mut dom);
            assert_eq!(
                dom.in_runtime(|| *open.peek()),
                OpenMenu::Neither,
                "{opened:?} closes when a hold begins"
            );
        }
    }

    #[test]
    fn a_menu_opened_at_rest_after_an_attempt_stays_open() {
        use cubeccino_timer::TimerInput;
        let probe = CloseProbe::default();
        let mut dom = VirtualDom::new(CloseHarness).with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let (mut open, timer) = probe.0.get().unwrap();
        dom.in_runtime(|| {
            let _ = timer.handle_input(press_input(TimerInput::Press, 1_000));
            let _ = timer.handle_input(press_input(TimerInput::Release, 1_100));
        });
        settle(&mut dom);

        dom.in_runtime(|| open.set(OpenMenu::Theme));
        settle(&mut dom);
        assert_eq!(dom.in_runtime(|| *open.peek()), OpenMenu::Theme);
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
        assert!(!drawn.contains("disabled"), "the selector is enabled");
    }

    /// The `selected` states in the order the options are drawn, which is the
    /// order of [`Puzzle::ALL`].
    fn selected_states(drawn: &str) -> Vec<bool> {
        drawn
            .split("name: \"selected\", ns: None, value: Bool(")
            .skip(1)
            .map(|rest| rest.starts_with("true"))
            .collect()
    }

    #[test]
    fn only_the_active_puzzles_option_is_selected() {
        let probe = PuzzleProbe::default();
        let mut dom = VirtualDom::new(SelectorHarness).with_root_context(probe);
        let drawn = format!("{:?}", dom.rebuild_to_vec());
        let expected: Vec<bool> = Puzzle::ALL
            .iter()
            .map(|puzzle| *puzzle == Puzzle::Cube3x3)
            .collect();
        assert_eq!(
            expected.iter().filter(|selected| **selected).count(),
            1,
            "the harness starts on 3x3, so one option is selected"
        );
        assert_eq!(selected_states(&drawn), expected, "{drawn}");
    }

    #[test]
    fn after_a_switch_the_new_puzzles_option_is_the_selected_one() {
        let probe = PuzzleProbe::default();
        let mut dom = VirtualDom::new(SelectorHarness).with_root_context(probe.clone());
        dom.rebuild_in_place();
        let active = ActivePuzzle(probe.0.get().unwrap());
        dom.in_runtime(|| switch_puzzle(active, "555"));
        let mut drawn = String::new();
        for _ in 0..4 {
            write!(drawn, "{:?}", dom.render_immediate_to_vec())
                .expect("writing to a String cannot fail");
        }
        let expected: Vec<bool> = Puzzle::ALL
            .iter()
            .map(|puzzle| *puzzle == Puzzle::Cube5x5)
            .collect();
        assert_eq!(selected_states(&drawn), expected, "{drawn}");
        assert_eq!(dom.in_runtime(|| active.get()), Puzzle::Cube5x5);
    }

    /// `disabled: true` was a literal, so it lives in the element template,
    /// which a mutation list does not print; the rendered selector cannot show
    /// its absence, so the source is checked.
    #[test]
    fn the_selector_is_not_disabled() {
        let production = include_str!("header.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        assert!(!production.contains("disabled: true"));
    }

    #[test]
    fn a_pointer_change_gives_focus_back_and_a_keyboard_change_keeps_it() {
        assert_eq!(
            focus_after_change(SelectInput::Pointer),
            FocusAfterChange::Blur
        );
        assert_eq!(
            focus_after_change(SelectInput::Keyboard),
            FocusAfterChange::Keep
        );
    }

    #[test]
    fn the_selector_is_worked_by_keyboard_until_a_pointer_says_otherwise() {
        assert_eq!(SelectInput::default(), SelectInput::Keyboard);
        assert_eq!(
            focus_after_change(SelectInput::default()),
            FocusAfterChange::Keep,
            "a change with no pointer seen never takes focus away"
        );
    }

    /// Both listeners that set the input kind are rendered, so a pointer or a
    /// key reaches the decision above.
    #[test]
    fn the_selector_listens_for_pointer_and_key_input() {
        let probe = PuzzleProbe::default();
        let mut dom = VirtualDom::new(SelectorHarness).with_root_context(probe);
        let drawn = format!("{:?}", dom.rebuild_to_vec());
        assert_eq!(
            drawn
                .matches("NewEventListener { name: \"pointerdown\"")
                .count(),
            1,
            "{drawn}"
        );
        // One keydown listener on the selector, one on each menu's wrapper.
        assert_eq!(
            drawn
                .matches("NewEventListener { name: \"keydown\"")
                .count(),
            3,
            "{drawn}"
        );
    }

    /// The `z-<n>` level among `classes`.
    fn z_level(classes: &str) -> u32 {
        classes
            .split_whitespace()
            .find_map(|class| class.strip_prefix("z-"))
            .and_then(|level| level.parse().ok())
            .unwrap_or_else(|| panic!("no z-level in {classes:?}"))
    }

    /// The toggle sits above the layer that closes the open menu and below the
    /// panels, so a click on the other menu's button reaches it.
    #[test]
    fn a_toggle_is_stacked_above_the_dismiss_layer_and_below_the_panels() {
        let layer = z_level(DISMISS_LAYER_CLASS);
        let toggle = z_level(TOGGLE_STACKING);
        let panel = z_level(PANEL_CLASS);
        assert!(
            layer < toggle && toggle < panel,
            "{layer} < {toggle} < {panel}"
        );
        assert!(
            TOGGLE_STACKING
                .split_whitespace()
                .any(|class| class == "relative"),
            "a z-index only applies to a positioned element"
        );
    }

    #[test]
    fn both_rendered_toggle_buttons_carry_the_stacking_classes() {
        let probe = PuzzleProbe::default();
        let mut dom = VirtualDom::new(SelectorHarness).with_root_context(probe);
        let drawn = format!("{:?}", dom.rebuild_to_vec());
        assert_eq!(
            drawn.matches("Text(\"relative z-25 rounded border").count(),
            2,
            "the Settings and Theme buttons: {drawn}"
        );
    }

    // ---- the unsaved-settings notice ----

    #[component]
    fn NoticeHarness() -> Element {
        let status = use_context::<SaveStatus>();
        use_context_provider(|| crate::settings::SettingsSaveHandle::with_status(status));
        use_context_provider(|| SettingsFocusTarget(Signal::new(None)));
        rsx! { SettingsSaveNotice {} }
    }

    fn draw_notice(status: SaveStatus) -> String {
        let mut dom = VirtualDom::new(NoticeHarness).with_root_context(status);
        format!("{:?}", dom.rebuild_to_vec())
    }

    #[test]
    fn a_failed_save_shows_the_notice_and_a_retry_button() {
        for (failure, reason) in [
            (SaveFailure::Storage, "storage is full or unavailable"),
            (SaveFailure::Encoding, "the data could not be encoded"),
        ] {
            let drawn = draw_notice(SaveStatus::Unsaved(failure));
            assert!(
                drawn.contains(&format!("Recent settings changes are not saved: {reason}.")),
                "{drawn}"
            );
            assert!(drawn.contains(RETRY_SAVE_LABEL), "{drawn}");
            // Headless, a click cannot be delivered: that needs the renderer's
            // event converter. The button's listener is what can be checked.
            assert_eq!(
                drawn.matches("NewEventListener { name: \"click\"").count(),
                1,
                "{drawn}"
            );
        }
    }

    #[test]
    fn the_settings_panel_carries_the_unsaved_notice() {
        let probe = PuzzleProbe::default();
        let status = SaveStatus::Unsaved(SaveFailure::Storage);
        let mut dom = VirtualDom::new(SelectorHarness)
            .with_root_context(probe)
            .with_root_context(status);
        let drawn = format!("{:?}", dom.rebuild_to_vec());
        assert!(
            drawn.contains("Recent settings changes are not saved"),
            "{drawn}"
        );
    }

    #[test]
    fn a_saved_or_saving_settings_state_shows_no_notice() {
        for status in [SaveStatus::Saved, SaveStatus::Saving] {
            let drawn = draw_notice(status);
            assert!(!drawn.contains("not saved"), "{status:?}: {drawn}");
            assert!(!drawn.contains(RETRY_SAVE_LABEL), "{status:?}: {drawn}");
        }
    }

    // ---- where the panels sit ----

    /// Tailwind's `sm` breakpoint in pixels.
    const SM_BREAKPOINT: u32 = 640;

    /// The classes of `classes` that apply at a viewport `width`: the ones
    /// with no prefix, and from `sm` the `sm:` ones, which win.
    fn active_classes(classes: &str, width: u32) -> Vec<String> {
        let mut active: Vec<String> = classes
            .split_whitespace()
            .filter(|class| !class.contains(':'))
            .map(str::to_owned)
            .collect();
        if width >= SM_BREAKPOINT {
            for class in classes.split_whitespace() {
                if let Some(plain) = class.strip_prefix("sm:") {
                    // `inset-x-auto` takes back what `inset-x-2` set.
                    if plain == "inset-x-auto" {
                        active.retain(|set| !set.starts_with("inset-x-"));
                    }
                    active.push(plain.to_owned());
                }
            }
        }
        active
    }

    /// The horizontal span `(left, right)` in pixels of a menu's panel at a
    /// viewport `width`, for the layout of the header: 16 px of padding at each
    /// side, the Settings toggle then the Theme toggle at the right with an 8 px
    /// gap, `theme_toggle` px wide, the Settings toggle ending where the gap
    /// before it begins.
    ///
    /// `inset-x-2` is 8 px on each side, against the viewport (the header is
    /// as wide as it, and is the positioned parent). `w-72` is 288 px, and
    /// `right-0` aligns the panel's right edge to its toggle's.
    fn panel_span(classes: &str, width: u32, menu: MenuKind, theme_toggle: u32) -> (i64, i64) {
        let width_px = i64::from(width);
        let active = active_classes(classes, width);
        let has = |class: &str| active.iter().any(|set| set == class);
        if has("inset-x-2") {
            return (8, width_px - 8);
        }
        assert!(
            has("right-0") && has("w-72"),
            "a panel with no inset is right-aligned and 288 px wide"
        );
        let toggle_right = match menu {
            MenuKind::Theme => width_px - 16,
            MenuKind::Settings => width_px - 16 - i64::from(theme_toggle) - 8,
        };
        (toggle_right - 288, toggle_right)
    }

    /// The Theme toggle's width: 12 px of padding and a 1 px border each side
    /// around the label, so at least 26 px, and no more than 120 px for any
    /// face and size the page could use.
    const THEME_TOGGLE_RANGE: [u32; 2] = [26, 120];

    #[test]
    fn the_old_panel_ran_past_the_left_edge_below_the_sm_breakpoint() {
        // The classes before the fix: always 288 px, right-aligned to the
        // toggle. When the header's items fit in 320 px, the toggles end at
        // the right padding, so the Settings toggle ends at 296 - Theme's
        // width and the left edge is at 8 - Theme's width: below 0 for any
        // Theme toggle, which is at least 26 px wide. (If the items do not fit
        // the toggles are pushed right instead, and the Theme panel runs off
        // the right edge; the spans below cover both sides.)
        let old = "absolute right-0 top-full z-30 mt-2 w-72 flex-col gap-3 \
                   rounded border border-overlay0 bg-surface0 p-3";
        for theme_toggle in THEME_TOGGLE_RANGE {
            let (left, _) = panel_span(old, 320, MenuKind::Settings, theme_toggle);
            assert_eq!(left, 8 - i64::from(theme_toggle));
            assert!(left < 0, "{left}");
        }
        // The Theme panel did fit: its right edge is at 304.
        assert_eq!(panel_span(old, 320, MenuKind::Theme, 66).0, 16);
    }

    #[test]
    fn both_panels_stay_inside_the_viewport_at_every_width() {
        for width in [320, 360, 390, 480, 639, 640, 768, 1024, 1280, 1920] {
            for menu in [MenuKind::Settings, MenuKind::Theme] {
                for theme_toggle in THEME_TOGGLE_RANGE {
                    let (left, right) = panel_span(PANEL_CLASS, width, menu, theme_toggle);
                    assert!(
                        left >= 8,
                        "{menu:?} at {width} px with a {theme_toggle} px Theme toggle: left {left}"
                    );
                    assert!(
                        right <= i64::from(width) - 8,
                        "{menu:?} at {width} px: right {right}"
                    );
                }
            }
        }
    }

    #[test]
    fn below_sm_the_panel_spans_the_header_and_from_sm_it_is_288_px() {
        assert_eq!(
            panel_span(PANEL_CLASS, 320, MenuKind::Settings, 120),
            (8, 312)
        );
        assert_eq!(panel_span(PANEL_CLASS, 639, MenuKind::Theme, 120), (8, 631));
        let (left, right) = panel_span(PANEL_CLASS, 640, MenuKind::Theme, 120);
        assert_eq!(right - left, 288);
        let (left, right) = panel_span(PANEL_CLASS, 1280, MenuKind::Settings, 66);
        assert_eq!(right - left, 288);
    }

    #[test]
    fn the_fixed_width_and_right_alignment_apply_only_from_sm() {
        for class in PANEL_CLASS.split_whitespace() {
            if class.ends_with("w-72") || class.ends_with("right-0") {
                assert!(class.starts_with("sm:"), "{class} applies below sm too");
            }
        }
    }

    #[test]
    fn the_header_is_the_positioned_parent_below_sm_and_the_menu_wrapper_from_sm() {
        assert!(
            HEADER_CLASS
                .split_whitespace()
                .any(|class| class == "relative")
        );
        assert!(
            !MENU_WRAPPER_CLASS
                .split_whitespace()
                .any(|class| class == "relative"),
            "an unprefixed relative would anchor the panel to its toggle below sm"
        );
        assert!(
            MENU_WRAPPER_CLASS
                .split_whitespace()
                .any(|class| class == "sm:relative")
        );
        // A positioned header with no z-index makes no stacking context, so
        // the toggles, layer and panels keep their order among themselves and
        // against the sidebar.
        assert!(
            !HEADER_CLASS
                .split_whitespace()
                .any(|class| class.starts_with("z-"))
        );
    }

    #[test]
    fn the_stacking_order_of_the_toggle_layer_and_panel_is_unchanged() {
        assert!(z_level(DISMISS_LAYER_CLASS) < z_level(TOGGLE_STACKING));
        assert!(z_level(TOGGLE_STACKING) < z_level(PANEL_CLASS));
    }

    #[test]
    fn a_retrying_save_keeps_the_notice_and_marks_the_button_inactive() {
        let drawn = draw_notice(SaveStatus::Retrying(SaveFailure::Storage));
        assert!(
            drawn
                .contains("Recent settings changes are not saved: storage is full or unavailable."),
            "{drawn}"
        );
        assert!(drawn.contains(RETRY_SAVE_LABEL), "{drawn}");
        assert_eq!(
            drawn
                .matches("name: \"aria-disabled\", ns: None, value: Text(\"true\")")
                .count(),
            1,
            "{drawn}"
        );
        let idle = draw_notice(SaveStatus::Unsaved(SaveFailure::Storage));
        assert!(
            idle.contains("name: \"aria-disabled\", ns: None, value: None"),
            "{idle}"
        );
        assert!(!idle.contains("value: Text(\"true\")"), "{idle}");
    }

    #[test]
    fn the_settings_focus_target_is_the_toggle_button_and_not_an_input() {
        let production = include_str!("header.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        let flat = production.split_whitespace().collect::<Vec<_>>().join(" ");
        // The target is the very signal the toggle button registers into.
        assert!(flat.contains("use_context_provider(|| SettingsFocusTarget(toggle_button));"));
        assert!(flat.contains(
            "class: \"{TOGGLE_STACKING} rounded border border-overlay0 bg-base px-3 py-1 text-text hover:bg-crust {FOCUS_RING}\", aria_expanded: state.aria_expanded(), aria_controls: kind.panel_id(), onmounted: move |event| toggle_button.set(Some(event.data())),"
        ));
        assert!(flat.contains(
            "use_focus_return( move || save.status(), held, target.0, \"settings toggle\", focus_place, );"
        ));
        // No form control registers itself as a focus target, and the
        // radios have not left the tab order.
        let picker = flat
            .split("fn InspectionPicker() -> Element {")
            .nth(1)
            .and_then(|rest| rest.split("fn HoldThresholdSlider").next())
            .expect("the inspection picker");
        assert!(!picker.contains("onmounted"), "{picker}");
        assert!(!picker.contains("tabindex"), "{picker}");
        assert!(!flat.contains("FirstSettingsControl"));
        assert!(production.contains("onfocus: move |_| held.set(ButtonFocus::Held)"));
        assert!(!production.contains("onblur"));
    }

    #[test]
    fn the_header_wraps_and_keeps_both_toggles_in_one_group_at_the_right() {
        let classes: Vec<&str> = HEADER_CLASS.split_whitespace().collect();
        assert!(classes.contains(&"flex-wrap"), "{HEADER_CLASS}");
        assert!(classes.contains(&"gap-y-2"), "{HEADER_CLASS}");
        assert!(classes.contains(&"gap-x-4"), "{HEADER_CLASS}");
        assert!(
            !classes.contains(&"gap-4"),
            "a shorthand gap would set the row gap too: {HEADER_CLASS}"
        );
        let group: Vec<&str> = TOGGLE_GROUP_CLASS.split_whitespace().collect();
        assert!(group.contains(&"ml-auto") && group.contains(&"flex"));

        // Both toggles are the only children of one group, so a wrap moves
        // them together.
        let production = include_str!("header.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        let flat = production.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(flat.matches("class: TOGGLE_GROUP_CLASS").count(), 1);
        assert!(flat.contains("div { class: TOGGLE_GROUP_CLASS, SettingsMenu {} ThemeMenu {} }"));
        // The panels hang from the header's bottom edge, whatever its height.
        assert!(
            PANEL_CLASS
                .split_whitespace()
                .any(|class| class == "top-full")
        );
    }

    #[test]
    fn at_320_px_every_header_row_fits_once_the_header_wraps() {
        // Generous upper bounds for the items, in pixels: the app name, the
        // puzzle select, and the Settings and Theme toggles (about 85 and 68
        // by estimate, bounded by the toggles' own padding and a label).
        let (name, select, settings, theme, toggle_gap) = (120, 100, 140, 120, 8);
        let content = 320 - 2 * 16;
        let group = settings + toggle_gap + theme;
        // Each item is alone on a row at worst, so the widest item must fit.
        for item in [name, select, group] {
            assert!(item <= content, "{item} px in {content} px");
        }
        // And on one row they would not, which is why the header wraps.
        let one_row = name + 16 + select + 16 + group;
        assert!(one_row > content, "{one_row} px would fit without wrapping");
    }
}
