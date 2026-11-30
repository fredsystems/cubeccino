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

use crate::scramble::bar::ScrambleBar;
use crate::scramble::preview::ScramblePreview;
use crate::solves::detail::{DetailState, SolveDetail};
use crate::timer::controller::{TimerActivity, TimerHandle};
use crate::timer::display::TimerDisplay;

/// The visible keyboard focus ring shared by every interactive element.
///
/// It is drawn in the user's accent colour with an offset so it stays
/// visible against both the element and the surface behind it. Each use
/// site interpolates this into its `class` string; the literal classes live
/// here so Tailwind's source scanner emits them.
pub const FOCUS_RING: &str =
    "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent";

/// The `inert` attribute value for the parts of the page around the timer.
///
/// While a solve is in progress, `inert` takes the header and the sidebar out
/// of the tab order and away from the pointer, so nothing but the timer can
/// take a key or a press. `None` removes the attribute: Dioxus's web
/// interpreter writes `inert="false"` for a `false` value, and any `inert`
/// attribute at all makes the element inert.
const fn inert_while(activity: TimerActivity) -> Option<&'static str> {
    match activity {
        TimerActivity::Active => Some("true"),
        TimerActivity::AtRest => None,
    }
}

/// Whether a modal dialog is open over the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Modal {
    /// No dialog is open.
    None,
    /// The solve dialog is open.
    Dialog,
}

/// The `inert` value for the header: inert while a solve is in progress, and
/// while a dialog is open.
///
/// The dialog's focus trap and its backdrop already keep the header out of
/// reach; this takes it out of the tab order and away from assistive
/// technology too, so a toggle cannot open a menu behind the dialog.
const fn header_inert(activity: TimerActivity, modal: Modal) -> Option<&'static str> {
    match (activity, modal) {
        (TimerActivity::Active, _) | (_, Modal::Dialog) => Some("true"),
        (TimerActivity::AtRest, Modal::None) => None,
    }
}

/// The `inert` value for the timer area: inert while a dialog is open, so no
/// key or press reaches the timer behind it.
///
/// It is never inert for a solve in progress: it is the timer.
const fn timer_area_inert(modal: Modal) -> Option<&'static str> {
    match modal {
        Modal::Dialog => Some("true"),
        Modal::None => None,
    }
}

/// The page layout: the header on top, then the timer area beside the sidebar,
/// and the solve dialog above all of them.
///
/// The timer area is the timer surface: the input shim reads presses on it as
/// touch input, and `touch-none` stops the browser scrolling or zooming under
/// a finger that is timing a solve. The wrappers around the header and the
/// sidebar use `contents` so they add no box to the layout.
///
/// The dialog is drawn here, at the end of the page, and not by the solve list
/// inside the sidebar: below the `md` breakpoint the sidebar is a `z-10`
/// stacking context, and nothing inside it can rise above the header's
/// toggles. Drawn here its `z-40` competes with them in the page's own context.
/// While it is open the header and the timer area are inert. The sidebar is
/// not: focus returns to a list row, or to the undo button, when the dialog
/// closes, and a focus request on an inert element is dropped.
///
/// It reads the [`TimerHandle`] that the app provides, and the
/// [`DetailState`] that the list and the dialog share.
#[component]
pub fn Layout() -> Element {
    let timer = use_context::<TimerHandle>();
    let detail = use_context::<DetailState>();
    let modal = if detail.current().is_some() {
        Modal::Dialog
    } else {
        Modal::None
    };
    let inert = inert_while(timer.activity());
    let header_inert = header_inert(timer.activity(), modal);
    let timer_inert = timer_area_inert(modal);
    rsx! {
        div { class: "min-h-dvh flex flex-col bg-base text-text",
            div { class: "contents", inert: header_inert,
                Header {}
            }
            div { class: "flex flex-1",
                // The bottom padding below `md` keeps the collapsed bottom
                // sheet's handle from covering the timer.
                main {
                    class: "flex flex-1 flex-col items-center justify-center gap-4 p-4 pb-16 md:pb-4 touch-none select-none",
                    "data-timer-surface": "true",
                    inert: timer_inert,
                    TimerDisplay {}
                    ScrambleBar {}
                    ScramblePreview {}
                }
                div { class: "contents", inert,
                    Sidebar {}
                }
            }
            // Keyed by the solve, so another solve is a fresh dialog with its
            // own comment draft.
            if let Some(id) = detail.current() {
                SolveDetail { key: "{id}" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fmt::Write;

    use crate::theme::{Accent, Flavor};
    use crate::timer::display::TimerTone;

    /// The sources scanned for colours that bypass the catppuccin tokens.
    const SCANNED_SOURCES: [(&str, &str); 17] = [
        ("layout/header.rs", include_str!("header.rs")),
        ("layout/sidebar.rs", include_str!("sidebar.rs")),
        ("layout/mod.rs", include_str!("mod.rs")),
        ("app.rs", include_str!("../app.rs")),
        ("settings.rs", include_str!("../settings.rs")),
        ("theme/mod.rs", include_str!("../theme/mod.rs")),
        ("theme/apply.rs", include_str!("../theme/apply.rs")),
        (
            "timer/controller.rs",
            include_str!("../timer/controller.rs"),
        ),
        ("timer/display.rs", include_str!("../timer/display.rs")),
        ("scramble/mod.rs", include_str!("../scramble/mod.rs")),
        ("scramble/bar.rs", include_str!("../scramble/bar.rs")),
        (
            "scramble/preview.rs",
            include_str!("../scramble/preview.rs"),
        ),
        ("solves/mod.rs", include_str!("../solves/mod.rs")),
        ("solves/store.rs", include_str!("../solves/store.rs")),
        ("solves/list.rs", include_str!("../solves/list.rs")),
        (
            "solves/stats_panel.rs",
            include_str!("../solves/stats_panel.rs"),
        ),
        ("solves/detail.rs", include_str!("../solves/detail.rs")),
    ];

    /// The generated palette that defines every flavour's colours.
    const CATPPUCCIN_CSS: &str = include_str!("../../styles/catppuccin.css");

    /// The stylesheet that maps the semantic tokens (timer states and cube
    /// stickers) to palette colours, with the Latte overrides.
    const MAIN_CSS: &str = include_str!("../../styles/main.css");

    /// The WCAG 2.2 AA minimum contrast ratio for normal-size text
    /// (success criterion 1.4.3).
    const MINIMUM_TEXT_CONTRAST: f64 = 4.5;

    /// The WCAG 2.2 AA minimum contrast ratio for large text (success
    /// criterion 1.4.3): at least 18 point, or 14 point bold. The timer digits
    /// are far above that size.
    const LARGE_TEXT_CONTRAST: f64 = 3.0;

    /// The sticker colours, as the `<colour>` in `--color-sticker-<colour>` and
    /// in `fill-sticker-<colour>`. Each is checked against the edge stroke,
    /// and `fill-sticker-*` classes are accepted only for these.
    const STICKER_COLOUR_TOKENS: [&str; 6] = ["white", "yellow", "green", "blue", "red", "orange"];

    /// The sticker token that outlines every sticker, as `--color-sticker-edge`
    /// and `stroke-sticker-edge`.
    const STICKER_EDGE_TOKEN: &str = "edge";

    /// The WCAG 2.2 minimum contrast ratio for graphical objects (success
    /// criterion 1.4.11): a sticker against its outline.
    const GRAPHICAL_CONTRAST: f64 = 3.0;

    /// The timer states, as the `<state>` in `--color-timer-<state>` and in
    /// `text-timer-<state>`. They are checked as large text on `base` in
    /// every flavour, and `text-timer-*` classes are accepted only for these.
    const LARGE_TEXT_TIMER_TOKENS: [&str; 5] =
        ["idle", "holding", "ready", "inspecting", "running"];

    /// Every text and background token pair the layout renders, as
    /// `(what it styles, text token, background token)`.
    ///
    /// This must list every text/background pair used in the files of
    /// [`SCANNED_SOURCES`], including hover states: a new pair that is not
    /// listed here escapes the contrast check. The timer digits are not here:
    /// they are large text, checked against [`LARGE_TEXT_CONTRAST`] for every
    /// timer state instead, and the sticker colours are graphics, checked
    /// against [`GRAPHICAL_CONTRAST`].
    const TEXT_BACKGROUND_PAIRS: [(&str, &str, &str); 24] = [
        ("page text", "text", "base"),
        ("timer label", "subtext1", "base"),
        ("scramble text", "text", "base"),
        ("new scramble button", "text", "base"),
        ("new scramble button hover", "text", "crust"),
        ("solve badge and toast", "text", "surface0"),
        ("app name", "text", "mantle"),
        ("puzzle select", "text", "mantle"),
        ("theme button", "text", "base"),
        ("theme button hover", "text", "crust"),
        ("theme panel group labels", "text", "surface0"),
        ("flavour button", "text", "base"),
        ("flavour button hover", "text", "mantle"),
        ("selected flavour button", "text", "base"),
        ("sidebar handle label", "subtext1", "mantle"),
        ("sidebar headings", "text", "mantle"),
        ("solve list muted text", "subtext1", "mantle"),
        ("statistic names", "subtext1", "mantle"),
        ("statistic values", "text", "mantle"),
        ("settings save notice", "text", "surface0"),
        ("settings retry button", "text", "base"),
        ("settings retry button hover", "text", "mantle"),
        ("solve list retry button", "text", "base"),
        ("solve list retry button hover", "text", "crust"),
    ];

    /// The neutral palette tokens: backgrounds, borders and text. Used as
    /// `text-*` they need a text entry in [`TEXT_BACKGROUND_PAIRS`], and used
    /// as `bg-*` a background entry.
    const NEUTRAL_TOKENS: [&str; 12] = [
        "text", "subtext1", "subtext0", "overlay2", "overlay1", "overlay0", "surface2", "surface1",
        "surface0", "base", "mantle", "crust",
    ];

    /// Neutral tokens used as a background only on elements that carry no
    /// text, so they have no contrast pair. The sidebar handle's grip bar is
    /// the only one. Adding a token here is a claim that nothing with that
    /// background contains text.
    const TEXTLESS_BACKGROUNDS: [&str; 1] = ["overlay0"];

    /// One flavour's colours: token name (without `--ctp-`) to RGB.
    type Palette = HashMap<String, [u8; 3]>;

    /// Parses `#rrggbb` into its channels.
    fn parse_hex(value: &str) -> Option<[u8; 3]> {
        let digits = value.strip_prefix('#')?;
        if digits.len() != 6 {
            return None;
        }
        let channel = |start: usize| u8::from_str_radix(digits.get(start..start + 2)?, 16).ok();
        Some([channel(0)?, channel(2)?, channel(4)?])
    }

    /// Parses the generated palette into one [`Palette`] per flavour,
    /// keyed by the `data-flavor` value.
    ///
    /// Blocks without a `data-flavor` selector (the accent blocks) are
    /// skipped, as are values that are not a literal `#rrggbb`. Mocha's
    /// selector also names `:root`, so the flavour is read from anywhere in
    /// the selector.
    fn parse_palettes(css: &str) -> HashMap<String, Palette> {
        let mut palettes = HashMap::new();
        for block in css.split('}') {
            let Some((selector, body)) = block.split_once('{') else {
                continue;
            };
            let Some((_, after)) = selector.split_once("[data-flavor=\"") else {
                continue;
            };
            let Some((flavor, _)) = after.split_once('"') else {
                continue;
            };
            let palette: Palette = body
                .lines()
                .filter_map(|line| {
                    let (name, value) = line.trim().strip_prefix("--ctp-")?.split_once(':')?;
                    let rgb = parse_hex(value.trim().strip_suffix(';')?)?;
                    Some((name.to_owned(), rgb))
                })
                .collect();
            palettes.insert(flavor.to_owned(), palette);
        }
        palettes
    }

    /// The WCAG 2.2 relative luminance of an sRGB colour.
    fn relative_luminance(rgb: [u8; 3]) -> f64 {
        let linear = |channel: u8| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.0722f64.mul_add(
            linear(rgb[2]),
            0.2126f64.mul_add(linear(rgb[0]), 0.7152 * linear(rgb[1])),
        )
    }

    /// The WCAG 2.2 contrast ratio between two colours.
    fn contrast_ratio(first: [u8; 3], second: [u8; 3]) -> f64 {
        let (first, second) = (relative_luminance(first), relative_luminance(second));
        (first.max(second) + 0.05) / (first.min(second) + 0.05)
    }

    /// Fragments that only appear when a colour is written outside the
    /// catppuccin tokens: colour functions, arbitrary colour values, inline
    /// styles and the names of Tailwind's removed default palette.
    ///
    /// Each needle is assembled at run time so this file does not contain
    /// them and trip its own scan. Shadow utilities are checked separately,
    /// by class token, because the word is common in prose.
    fn forbidden_colour_fragments() -> Vec<String> {
        vec![
            ["rgb", "("].concat(),
            ["hsl", "("].concat(),
            ["oklch", "("].concat(),
            ["style", ":"].concat(),
            ["[color", ":"].concat(),
            ["-[", "#"].concat(),
            ["-", "white"].concat(),
            ["-", "black"].concat(),
            ["-", "gray", "-"].concat(),
            ["-", "slate", "-"].concat(),
            ["-", "zinc", "-"].concat(),
            ["-", "neutral", "-"].concat(),
            ["-", "stone", "-"].concat(),
        ]
    }

    /// The part of `source` before its test module.
    ///
    /// The class-token scans read production code only: the tests' own
    /// fixtures and messages would otherwise trip them.
    fn production_part(source: &str) -> &str {
        source.split("#[cfg(test)]").next().unwrap_or(source)
    }

    /// The contents of every string literal in `source`, skipping comments.
    ///
    /// A backslash line continuation inside a literal becomes a space, so a
    /// class string wrapped across lines keeps its classes apart.
    fn string_literals(source: &str) -> Vec<String> {
        let mut literals = Vec::new();
        let mut current = String::new();
        let mut in_string = false;
        let mut chars = source.chars();
        while let Some(character) = chars.next() {
            if in_string {
                match character {
                    '\\' => {
                        chars.next();
                        current.push(' ');
                    }
                    '"' => {
                        in_string = false;
                        literals.push(std::mem::take(&mut current));
                    }
                    _ => current.push(character),
                }
                continue;
            }
            match character {
                '"' => in_string = true,
                '/' if chars.clone().next() == Some('/') => {
                    for next in chars.by_ref() {
                        if next == '\n' {
                            break;
                        }
                    }
                }
                '\'' => {
                    // A quote character literal must not open a string.
                    let mut ahead = chars.clone();
                    if ahead.next() == Some('"') && ahead.next() == Some('\'') {
                        chars.next();
                        chars.next();
                    }
                }
                _ => {}
            }
        }
        literals
    }

    /// The class tokens in `source`'s string literals, with any variant
    /// prefix (`hover:`, `md:`, `has-checked:`) removed.
    fn class_tokens(source: &str) -> Vec<String> {
        string_literals(source)
            .iter()
            .flat_map(|literal| literal.split_whitespace())
            .filter_map(|token| token.rsplit(':').next())
            .map(str::to_owned)
            .collect()
    }

    /// Describes each palette token in `source` that is used as text or as a
    /// background without a matching entry in [`TEXT_BACKGROUND_PAIRS`].
    ///
    /// Only palette token names are considered, so `text-sm`, `text-center`
    /// and the like are ignored. A `text-timer-<state>` token is accepted when
    /// `<state>` is in [`LARGE_TEXT_TIMER_TOKENS`], because the large-text
    /// check covers it; any other `timer-` token is reported. Accent swatch
    /// backgrounds (`bg-<accent>`) are exempt because a swatch carries no
    /// text. Any other accent token used as text, or `bg-accent` as a
    /// background, is reported: no contrast pair covers it. A
    /// `fill-sticker-<colour>` token is accepted when `<colour>` is in
    /// [`STICKER_COLOUR_TOKENS`] and `stroke-sticker-edge` is accepted; any
    /// other sticker token, and a sticker token as text or background, is
    /// reported.
    fn unchecked_palette_tokens(source: &str) -> Vec<String> {
        let is_accent_colour = |name: &str| {
            Accent::ALL
                .iter()
                .any(|accent| accent.attribute_value() == name)
        };
        let mut problems = Vec::new();
        for token in class_tokens(source) {
            if let Some(name) = token.strip_prefix("text-") {
                if let Some(state) = name.strip_prefix("timer-") {
                    if !LARGE_TEXT_TIMER_TOKENS.contains(&state) {
                        problems.push(format!("{token}: no large-text check covers this state"));
                    }
                } else if NEUTRAL_TOKENS.contains(&name) {
                    if !TEXT_BACKGROUND_PAIRS.iter().any(|pair| pair.1 == name) {
                        problems.push(format!("{token}: no text entry in the pair list"));
                    }
                } else if name == "accent" || name.starts_with("sticker-") || is_accent_colour(name)
                {
                    problems.push(format!("{token}: no contrast pair covers this text colour"));
                }
            } else if let Some(colour) = token.strip_prefix("fill-sticker-") {
                if !STICKER_COLOUR_TOKENS.contains(&colour) {
                    problems.push(format!("{token}: no contrast check covers this fill"));
                }
            } else if let Some(name) = token.strip_prefix("stroke-sticker-") {
                if name != STICKER_EDGE_TOKEN {
                    problems.push(format!("{token}: only the edge token may outline"));
                }
            } else if let Some(name) = token.strip_prefix("bg-") {
                if NEUTRAL_TOKENS.contains(&name) {
                    let listed = TEXT_BACKGROUND_PAIRS.iter().any(|pair| pair.2 == name);
                    if !listed && !TEXTLESS_BACKGROUNDS.contains(&name) {
                        problems.push(format!("{token}: no background entry in the pair list"));
                    }
                } else if name == "accent"
                    || name.starts_with("timer-")
                    || name.starts_with("sticker-")
                {
                    problems.push(format!("{token}: no contrast pair covers this background"));
                }
            }
        }
        problems
    }

    /// One scope's semantic tokens of one family: name (without
    /// `--color-<family>-`) to palette token (without `--ctp-`).
    type SemanticTokens = HashMap<String, String>;

    /// Parses the `--color-<family>-*: var(--ctp-*);` declarations in a block
    /// body.
    fn parse_semantic_tokens(body: &str, family: &str) -> SemanticTokens {
        let prefix = format!("--color-{family}-");
        body.lines()
            .filter_map(|line| {
                let (name, value) = line.trim().strip_prefix(prefix.as_str())?.split_once(':')?;
                let palette_token = value
                    .trim()
                    .strip_prefix("var(--ctp-")?
                    .strip_suffix(");")?;
                Some((name.to_owned(), palette_token.to_owned()))
            })
            .collect()
    }

    /// The `family` tokens `css` declares: the `@theme` defaults, and each
    /// `[data-flavor="..."]` block's overrides keyed by flavour.
    fn parse_semantic_blocks(
        css: &str,
        family: &str,
    ) -> (SemanticTokens, HashMap<String, SemanticTokens>) {
        let mut defaults = SemanticTokens::new();
        let mut overrides = HashMap::new();
        for block in css.split('}') {
            let Some((selector, body)) = block.split_once('{') else {
                continue;
            };
            if selector.trim_end().ends_with("@theme") {
                defaults.extend(parse_semantic_tokens(body, family));
            } else if let Some((_, after)) = selector.split_once("[data-flavor=\"")
                && let Some((flavor, _)) = after.split_once('"')
            {
                overrides
                    .entry(flavor.to_owned())
                    .or_insert_with(SemanticTokens::new)
                    .extend(parse_semantic_tokens(body, family));
            }
        }
        (defaults, overrides)
    }

    /// The `family` tokens in effect in `flavor`: the defaults with that
    /// flavour's overrides applied.
    fn resolved_semantic_tokens(css: &str, family: &str, flavor: &str) -> SemanticTokens {
        let (mut tokens, overrides) = parse_semantic_blocks(css, family);
        if let Some(own) = overrides.get(flavor) {
            tokens.extend(own.clone());
        }
        tokens
    }

    #[test]
    fn string_literals_skip_comments_and_quote_characters() {
        let source = "let a = \"one two\"; // \"in a comment\"\n\
                      let b = '\"'; let c = \"wrapped \\\n    next\";";
        let literals = string_literals(source);
        assert_eq!(literals.len(), 2, "{literals:?}");
        assert_eq!(literals[0], "one two");
        assert_eq!(
            literals[1].split_whitespace().collect::<Vec<_>>(),
            ["wrapped", "next"]
        );
    }

    #[test]
    fn class_tokens_drop_variant_prefixes() {
        let tokens = class_tokens("\"md:hover:bg-mantle text-text\"");
        assert_eq!(tokens, ["bg-mantle", "text-text"]);
    }

    #[test]
    fn token_scan_reports_text_and_backgrounds_missing_from_the_pair_list() {
        let source = "\"text-subtext0 md:bg-surface2 text-accent bg-accent text-timer-unknown\"";
        assert_eq!(unchecked_palette_tokens(source).len(), 5);
    }

    #[test]
    fn token_scan_accepts_listed_tokens_and_ignores_other_utilities() {
        let source = "\"text-text text-timer-running hover:bg-crust bg-base text-sm text-7xl \
                       text-center bg-mauve bg-overlay0\"";
        assert_eq!(unchecked_palette_tokens(source), Vec::<String>::new());
    }

    #[test]
    fn token_scan_accepts_every_timer_tone_class_but_no_timer_background() {
        for tone in [
            TimerTone::Idle,
            TimerTone::Holding,
            TimerTone::Ready,
            TimerTone::Inspecting,
            TimerTone::Running,
        ] {
            let source = format!("\"{}\"", tone.class());
            assert_eq!(
                unchecked_palette_tokens(&source),
                Vec::<String>::new(),
                "{tone:?}"
            );
        }
        assert_eq!(unchecked_palette_tokens("\"bg-timer-ready\"").len(), 1);
    }

    #[test]
    fn every_palette_token_the_sources_use_has_a_contrast_pair() {
        for (path, source) in SCANNED_SOURCES {
            let problems = unchecked_palette_tokens(production_part(source));
            assert!(problems.is_empty(), "{path}: {problems:#?}");
        }
        let layout_tokens = class_tokens(production_part(include_str!("header.rs")));
        assert!(
            layout_tokens.iter().any(|token| token == "text-text"),
            "the scan found no classes in layout/header.rs"
        );
    }

    #[test]
    fn sources_use_no_shadow_utility() {
        // Assembled at run time so the bare word never appears in this source:
        // Tailwind scans it, and a bare candidate would emit the utility.
        let utility = ["sha", "dow"].concat();
        for (path, source) in SCANNED_SOURCES {
            for token in class_tokens(production_part(source)) {
                assert!(
                    token != utility && !token.starts_with(&format!("{utility}-")),
                    "{path} uses the {utility} utility {token:?}, which emits a fixed black"
                );
            }
        }
    }

    #[test]
    fn sources_contain_no_colour_outside_the_catppuccin_tokens() {
        for (path, source) in SCANNED_SOURCES {
            // The white sticker's class is its own semantic token, not one of
            // Tailwind's removed palette names that the fragments look for.
            let source = source.replace("sticker-white", "sticker");
            for needle in forbidden_colour_fragments() {
                assert!(
                    !source.contains(&needle),
                    "{path} contains the forbidden colour fragment {needle:?}"
                );
            }
        }
    }

    #[test]
    fn palette_parser_reads_every_flavour_with_every_token() {
        let palettes = parse_palettes(CATPPUCCIN_CSS);
        assert_eq!(palettes.len(), Flavor::ALL.len());
        for flavor in Flavor::ALL {
            let palette = palettes
                .get(flavor.attribute_value())
                .unwrap_or_else(|| panic!("{flavor:?} is missing from the palette"));
            assert_eq!(palette.len(), 26, "{flavor:?} should define 26 colours");
        }
    }

    #[test]
    fn contrast_ratio_matches_the_wcag_extremes() {
        let ratio = contrast_ratio([0, 0, 0], [255, 255, 255]);
        assert!((ratio - 21.0).abs() < 1e-9, "black on white is {ratio}");
        let same = contrast_ratio([76, 79, 105], [76, 79, 105]);
        assert!((same - 1.0).abs() < 1e-9, "a colour on itself is {same}");
    }

    #[test]
    fn every_text_and_background_pair_meets_aa_contrast_in_every_flavour() {
        let palettes = parse_palettes(CATPPUCCIN_CSS);
        for flavor in Flavor::ALL {
            let name = flavor.attribute_value();
            let palette = palettes
                .get(name)
                .unwrap_or_else(|| panic!("{name} is missing from the palette"));
            for (what, text, background) in TEXT_BACKGROUND_PAIRS {
                let text_rgb = palette
                    .get(text)
                    .unwrap_or_else(|| panic!("{name} has no {text} token"));
                let background_rgb = palette
                    .get(background)
                    .unwrap_or_else(|| panic!("{name} has no {background} token"));
                let ratio = contrast_ratio(*text_rgb, *background_rgb);
                assert!(
                    ratio >= MINIMUM_TEXT_CONTRAST,
                    "{what}: {text} on {background} is {ratio:.2}:1 in {name}, below \
                     {MINIMUM_TEXT_CONTRAST}:1"
                );
            }
        }
    }

    #[test]
    fn timer_token_parser_reads_the_defaults_and_the_latte_overrides() {
        let (defaults, overrides) = parse_semantic_blocks(MAIN_CSS, "timer");
        assert_eq!(defaults.get("ready").map(String::as_str), Some("green"));
        assert_eq!(
            defaults.get("inspecting").map(String::as_str),
            Some("yellow")
        );
        assert_eq!(overrides.len(), 1, "only Latte overrides a timer token");
        let latte = overrides.get("latte").expect("Latte has overrides");
        assert_eq!(latte.get("ready").map(String::as_str), Some("teal"));
        assert_eq!(latte.get("inspecting").map(String::as_str), Some("maroon"));
        assert_eq!(latte.len(), 2);
    }

    #[test]
    fn latte_overrides_only_the_ready_and_inspecting_states() {
        let expected = [
            ("idle", "text"),
            ("holding", "red"),
            ("ready", "teal"),
            ("inspecting", "maroon"),
            ("running", "text"),
        ];
        let latte = resolved_semantic_tokens(MAIN_CSS, "timer", "latte");
        for (state, token) in expected {
            assert_eq!(
                latte.get(state).map(String::as_str),
                Some(token),
                "latte {state}"
            );
        }
        for flavor in ["frappe", "macchiato", "mocha"] {
            let tokens = resolved_semantic_tokens(MAIN_CSS, "timer", flavor);
            assert_eq!(
                tokens.get("ready").map(String::as_str),
                Some("green"),
                "{flavor}"
            );
            assert_eq!(
                tokens.get("inspecting").map(String::as_str),
                Some("yellow"),
                "{flavor}"
            );
        }
    }

    #[test]
    fn the_stylesheet_declares_exactly_the_timer_states_the_scan_accepts() {
        let (defaults, _) = parse_semantic_blocks(MAIN_CSS, "timer");
        let mut declared: Vec<&str> = defaults.keys().map(String::as_str).collect();
        declared.sort_unstable();
        let mut accepted = LARGE_TEXT_TIMER_TOKENS.to_vec();
        accepted.sort_unstable();
        assert_eq!(declared, accepted);
    }

    /// The timer digits are large text: 3:1 on `base` (WCAG 2.2, success
    /// criterion 1.4.3), in every flavour, with each flavour's overrides
    /// resolved.
    #[test]
    fn every_timer_state_meets_large_text_contrast_on_base_in_every_flavour() {
        let palettes = parse_palettes(CATPPUCCIN_CSS);
        for flavor in Flavor::ALL {
            let name = flavor.attribute_value();
            let palette = palettes
                .get(name)
                .unwrap_or_else(|| panic!("{name} is missing from the palette"));
            let base = palette.get("base").expect("every flavour defines base");
            let tokens = resolved_semantic_tokens(MAIN_CSS, "timer", name);
            for state in LARGE_TEXT_TIMER_TOKENS {
                let token = tokens
                    .get(state)
                    .unwrap_or_else(|| panic!("{name} resolves no timer-{state}"));
                let colour = palette
                    .get(token)
                    .unwrap_or_else(|| panic!("{name} has no {token} token"));
                let ratio = contrast_ratio(*colour, *base);
                assert!(
                    ratio >= LARGE_TEXT_CONTRAST,
                    "timer-{state} ({token}) on base is {ratio:.2}:1 in {name}, below \
                     {LARGE_TEXT_CONTRAST}:1"
                );
            }
        }
    }

    /// Without the Latte overrides the check fails, so it is the overrides,
    /// not a lenient test, that make Latte pass.
    #[test]
    fn the_default_ready_and_inspecting_colours_fail_large_text_contrast_in_latte() {
        let palettes = parse_palettes(CATPPUCCIN_CSS);
        let latte = palettes.get("latte").expect("Latte is in the palette");
        let base = latte.get("base").expect("Latte defines base");
        let (defaults, _) = parse_semantic_blocks(MAIN_CSS, "timer");
        for state in ["ready", "inspecting"] {
            let token = defaults.get(state).expect("the defaults declare the state");
            let colour = latte.get(token).expect("Latte defines the token");
            assert!(
                contrast_ratio(*colour, *base) < LARGE_TEXT_CONTRAST,
                "the default {token} for timer-{state} passes in Latte, so no override is needed"
            );
        }
    }

    /// The resolved palette colour of each sticker token of one flavour, as a
    /// table of its contrast against the edge, for a failure message.
    fn sticker_table(palette: &Palette, tokens: &SemanticTokens) -> String {
        let edge = tokens
            .get(STICKER_EDGE_TOKEN)
            .and_then(|token| palette.get(token));
        let mut rows = String::new();
        for colour in STICKER_COLOUR_TOKENS {
            let token = tokens.get(colour).map_or("?", String::as_str);
            let ratio = match (palette.get(token), edge) {
                (Some(sticker), Some(edge)) => contrast_ratio(*sticker, *edge),
                _ => f64::NAN,
            };
            write!(
                rows,
                "\n  {colour:<7} {token:<9} {ratio:.2}:1 against the edge"
            )
            .expect("writing to a String cannot fail");
        }
        rows
    }

    /// The sticker table of every flavour, for the message of a failing check
    /// and for `--nocapture`.
    fn sticker_tables(palettes: &HashMap<String, Palette>) -> String {
        let mut out = String::new();
        for flavor in Flavor::ALL {
            let name = flavor.attribute_value();
            let tokens = resolved_semantic_tokens(MAIN_CSS, "sticker", name);
            let edge = tokens.get(STICKER_EDGE_TOKEN).map_or("?", String::as_str);
            if let Some(palette) = palettes.get(name) {
                write!(
                    out,
                    "\n{name} (edge = {edge}){}",
                    sticker_table(palette, &tokens)
                )
                .expect("writing to a String cannot fail");
            }
        }
        out
    }

    #[test]
    fn sticker_tokens_resolve_to_the_decided_palette_colours_with_the_latte_overrides() {
        let expected = [
            ("white", "text", "base"),
            ("yellow", "yellow", "yellow"),
            ("green", "green", "green"),
            ("blue", "blue", "blue"),
            ("red", "red", "red"),
            ("orange", "peach", "peach"),
            ("edge", "crust", "text"),
        ];
        let (defaults, overrides) = parse_semantic_blocks(MAIN_CSS, "sticker");
        let latte = resolved_semantic_tokens(MAIN_CSS, "sticker", "latte");
        let mocha = resolved_semantic_tokens(MAIN_CSS, "sticker", "mocha");
        for (name, default, latte_token) in expected {
            assert_eq!(
                defaults.get(name).map(String::as_str),
                Some(default),
                "{name}"
            );
            assert_eq!(
                mocha.get(name).map(String::as_str),
                Some(default),
                "mocha {name}"
            );
            assert_eq!(
                latte.get(name).map(String::as_str),
                Some(latte_token),
                "latte {name}"
            );
        }
        let latte_own = overrides
            .get("latte")
            .expect("Latte overrides sticker tokens");
        assert_eq!(latte_own.len(), 2, "only white and edge differ in Latte");
        assert_eq!(overrides.len(), 1);
    }

    #[test]
    fn the_stylesheet_declares_exactly_the_sticker_tokens_the_scan_accepts() {
        let (defaults, _) = parse_semantic_blocks(MAIN_CSS, "sticker");
        let mut declared: Vec<&str> = defaults.keys().map(String::as_str).collect();
        declared.sort_unstable();
        let mut accepted = STICKER_COLOUR_TOKENS.to_vec();
        accepted.push(STICKER_EDGE_TOKEN);
        accepted.sort_unstable();
        assert_eq!(declared, accepted);
    }

    #[test]
    fn token_scan_accepts_sticker_fills_and_the_edge_stroke_and_nothing_else_sticker() {
        let accepted = "\"fill-sticker-white fill-sticker-orange stroke-sticker-edge\"";
        assert_eq!(unchecked_palette_tokens(accepted), Vec::<String>::new());
        let rejected = "\"fill-sticker-edge stroke-sticker-white text-sticker-red \
                        bg-sticker-blue fill-sticker-pink\"";
        assert_eq!(unchecked_palette_tokens(rejected).len(), 5);
    }

    /// WCAG 2.2 success criterion 1.4.11: the white sticker, the one that
    /// would otherwise vanish into a light page, reaches 3:1 against its
    /// outline in every flavour.
    #[test]
    fn the_white_sticker_reaches_graphical_contrast_against_the_edge_in_every_flavour() {
        let palettes = parse_palettes(CATPPUCCIN_CSS);
        let tables = sticker_tables(&palettes);
        for flavor in Flavor::ALL {
            let name = flavor.attribute_value();
            let palette = palettes.get(name).expect("every flavour is in the palette");
            let tokens = resolved_semantic_tokens(MAIN_CSS, "sticker", name);
            let colour = |token: &str| {
                let palette_token = tokens.get(token).expect("the token resolves");
                *palette
                    .get(palette_token)
                    .expect("the palette has the token")
            };
            let ratio = contrast_ratio(colour("white"), colour(STICKER_EDGE_TOKEN));
            assert!(
                ratio >= GRAPHICAL_CONTRAST,
                "white on the edge is {ratio:.2}:1 in {name}, below {GRAPHICAL_CONTRAST}:1\n{tables}"
            );
        }
    }

    /// The dark flavours: every sticker reaches 3:1 against the edge. Latte is
    /// not asserted: no single neutral reaches 3:1 against all six stickers
    /// there, and its table is in the failure message of the white check.
    #[test]
    fn every_sticker_reaches_graphical_contrast_against_the_edge_in_the_dark_flavours() {
        let palettes = parse_palettes(CATPPUCCIN_CSS);
        let tables = sticker_tables(&palettes);
        for name in ["frappe", "macchiato", "mocha"] {
            let palette = palettes.get(name).expect("every flavour is in the palette");
            let tokens = resolved_semantic_tokens(MAIN_CSS, "sticker", name);
            let colour = |token: &str| {
                let palette_token = tokens.get(token).expect("the token resolves");
                *palette
                    .get(palette_token)
                    .expect("the palette has the token")
            };
            let edge = colour(STICKER_EDGE_TOKEN);
            for sticker in STICKER_COLOUR_TOKENS {
                let ratio = contrast_ratio(colour(sticker), edge);
                assert!(
                    ratio >= GRAPHICAL_CONTRAST,
                    "{sticker} on the edge is {ratio:.2}:1 in {name}, below \
                     {GRAPHICAL_CONTRAST}:1\n{tables}"
                );
            }
        }
    }

    /// The Latte stickers accepted at less than [`GRAPHICAL_CONTRAST`] against
    /// the edge: green, blue, red and orange.
    ///
    /// This is the maintainer's decision. No single neutral palette token
    /// reaches 3:1 against all six stickers on Latte's light page: `text`, the
    /// best edge, gives white 7.06, yellow 3.05, green 2.39, blue 1.63, red
    /// 1.47 and orange 2.68. The preview only supplements the scramble text,
    /// which carries the whole scramble, so a sticker that is hard to tell from
    /// the page costs nothing the text does not give. White and yellow, the two
    /// that would otherwise vanish into the page, do reach it.
    ///
    /// The list is exact in both directions: a sticker that newly falls below
    /// 3:1 fails the test, and so does one that now reaches it, so an entry
    /// cannot go stale.
    const LATTE_ACCEPTED_LOW_CONTRAST: [&str; 4] = ["green", "blue", "red", "orange"];

    /// Latte's stickers below 3:1 against its edge are exactly the accepted
    /// ones, computed from the stylesheet with the Latte overrides resolved.
    #[test]
    fn the_latte_stickers_below_graphical_contrast_are_exactly_the_accepted_ones() {
        let palettes = parse_palettes(CATPPUCCIN_CSS);
        let tables = sticker_tables(&palettes);
        let latte = palettes.get("latte").expect("Latte is in the palette");
        let tokens = resolved_semantic_tokens(MAIN_CSS, "sticker", "latte");
        let colour = |token: &str| {
            let palette_token = tokens.get(token).expect("the token resolves");
            *latte.get(palette_token).expect("the palette has the token")
        };
        let edge = colour(STICKER_EDGE_TOKEN);
        let mut below: Vec<&str> = STICKER_COLOUR_TOKENS
            .into_iter()
            .filter(|sticker| contrast_ratio(colour(sticker), edge) < GRAPHICAL_CONTRAST)
            .collect();
        below.sort_unstable();
        let mut accepted = LATTE_ACCEPTED_LOW_CONTRAST.to_vec();
        accepted.sort_unstable();
        assert_eq!(
            below, accepted,
            "the Latte stickers below {GRAPHICAL_CONTRAST}:1 changed; update \
             LATTE_ACCEPTED_LOW_CONTRAST if that is intended\n{tables}"
        );
        assert!(
            LATTE_ACCEPTED_LOW_CONTRAST
                .iter()
                .all(|sticker| STICKER_COLOUR_TOKENS.contains(sticker)),
            "every accepted entry is a real sticker"
        );
    }

    /// Reports the sticker contrast of every flavour; run with `--nocapture`.
    #[test]
    fn the_sticker_contrast_table_can_be_printed() {
        let palettes = parse_palettes(CATPPUCCIN_CSS);
        let tables = sticker_tables(&palettes);
        assert!(tables.contains("latte"), "{tables}");
        println!("{tables}");
    }

    // ---- the layout, rendered headlessly ----

    use cubeccino_core::{SolveId, TimingSource, UtcMillis};
    use cubeccino_timer::{MonotonicMillis, TimerInput};
    use dioxus::prelude::*;

    use super::{Layout, Modal, header_inert, inert_while, timer_area_inert};
    use crate::scramble::{ActivePuzzle, use_scramble};
    use crate::settings::{use_persisted_settings, use_timer_config};
    use crate::solves::detail::DetailState;
    use crate::solves::{SolveLogHandle, use_solve_log};
    use crate::storage::{EvalStorage, LocalStore};
    use crate::theme::ThemeSettings;
    use crate::timer::controller::{
        FinishedSolve, TimerActivity, TimerHandle, use_timer_controller,
    };
    use crate::timer::input::RawTimerInput;

    #[derive(Clone, Default)]
    struct TimerProbe(std::rc::Rc<std::cell::Cell<Option<TimerHandle>>>);

    /// The solve log and the dialog state of the layout harness.
    #[derive(Clone, Default)]
    struct ModalProbe(std::rc::Rc<std::cell::Cell<Option<(SolveLogHandle, DetailState)>>>);

    /// The layout with everything the app provides it, over the evaluator
    /// backend, which has no document in a headless test and so reads nothing.
    #[component]
    fn LayoutHarness() -> Element {
        use_context_provider(|| Signal::new(ThemeSettings::default()));
        let settings = use_persisted_settings::<EvalStorage>();
        let puzzle = use_signal(|| cubeccino_core::Puzzle::Cube3x3);
        use_context_provider(|| ActivePuzzle(puzzle));
        let scramble = use_scramble(puzzle);
        use_context_provider(|| scramble);
        let solves = use_solve_log::<EvalStorage>();
        use_context_provider(|| solves);
        let detail = use_context_provider(DetailState::new);
        if let Some(probe) = try_consume_context::<ModalProbe>() {
            probe.0.set(Some((solves, detail)));
        }
        let on_start = use_callback(|()| {});
        let on_finish = use_callback(|_| {});
        let timer = use_timer_controller(on_start, on_finish);
        use_timer_config(settings, timer);
        use_context::<TimerProbe>().0.set(Some(timer));
        rsx! { Layout {} }
    }

    fn input(kind: TimerInput, t: u64) -> RawTimerInput {
        RawTimerInput {
            kind,
            source: TimingSource::Keyboard,
            at: MonotonicMillis::new(t),
            wall_clock: UtcMillis::from_millis(0),
            modifiers: crate::timer::input::PressModifiers::None,
            origin: crate::timer::input::EdgeOrigin::Observed,
        }
    }

    fn start_layout() -> (VirtualDom, TimerHandle) {
        let probe = TimerProbe::default();
        let mut dom = VirtualDom::new(LayoutHarness)
            .with_root_context(LocalStore::new(EvalStorage))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        for _ in 0..8 {
            dom.render_immediate_to_vec();
        }
        (dom, probe.0.get().expect("the harness stores the timer"))
    }

    fn drawn_after(dom: &mut VirtualDom) -> String {
        let mut drawn = String::new();
        for _ in 0..8 {
            write!(drawn, "{:?}", dom.render_immediate_to_vec())
                .expect("writing to a String cannot fail");
        }
        drawn
    }

    /// What the layout draws as the timer goes active and back to rest.
    fn active_then_rest() -> (String, String) {
        let (mut dom, timer) = start_layout();
        // A press from idle is a hold: the timer is active.
        dom.in_runtime(|| {
            let _ = timer.handle_input(input(TimerInput::Press, 1_000));
        });
        let active = drawn_after(&mut dom);
        // Released too soon to be ready, it goes back to rest.
        dom.in_runtime(|| {
            let _ = timer.handle_input(input(TimerInput::Release, 1_100));
        });
        (active, drawn_after(&mut dom))
    }

    #[test]
    fn the_header_and_the_sidebar_are_inert_while_a_solve_is_active() {
        let (active, rest) = active_then_rest();
        assert_eq!(
            active
                .matches("name: \"inert\", ns: None, value: Text(\"true\")")
                .count(),
            2,
            "the header and the sidebar wrappers: {active}"
        );
        assert_eq!(
            rest.matches("name: \"inert\", ns: None, value: None")
                .count(),
            2,
            "both lose the attribute at rest: {rest}"
        );
        assert!(!rest.contains("value: Text(\"true\")"), "{rest}");
    }

    /// The classes of the "New scramble" button, which the header's two menu
    /// buttons share: they are unchanged by an attempt, so in a diff of one
    /// the match is the scramble button. The stand-in that replaces it while
    /// active is a `div` with a literal class, which lives in its template
    /// and is not printed.
    const BUTTON_CLASS_SEEN: &str = "bg-base px-3 py-1 text-text hover:bg-crust";

    #[test]
    fn the_new_scramble_button_is_absent_while_a_solve_is_active_and_present_at_rest() {
        let (active, rest) = active_then_rest();
        assert_eq!(
            active.matches("ReplaceWith").count(),
            1,
            "one node, the button, is replaced: {active}"
        );
        assert!(
            !active.contains(BUTTON_CLASS_SEEN) && !active.contains("name: \"click\""),
            "no button or click listener is drawn while active: {active}"
        );
        assert!(!active.contains("name: \"disabled\""), "{active}");
        assert_eq!(
            rest.matches(BUTTON_CLASS_SEEN).count(),
            1,
            "the button comes back at rest: {rest}"
        );
        assert_eq!(
            rest.matches("NewEventListener { name: \"click\"").count(),
            1,
            "and it is live again: {rest}"
        );
    }

    /// The stand-in is not a button and carries no opt-out of the timer
    /// surface, so the input shim treats a tap on it as a tap on the timer.
    /// It is a literal element, so the source is checked.
    #[test]
    fn the_stand_in_for_the_button_is_not_something_the_shim_ignores() {
        let production = include_str!("../scramble/bar.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        let stand_in = production
            .split("if in_attempt {")
            .nth(1)
            .and_then(|rest| rest.split("} else {").next())
            .expect("the bar has a stand-in branch");
        assert!(stand_in.contains("div {"));
        for ignored in [
            "button", "a {", "input", "select", "textarea", "label", "summary",
        ] {
            assert!(!stand_in.contains(ignored), "the stand-in uses {ignored}");
        }
        assert!(!stand_in.contains("data-timer-ignore"));
    }

    /// Static attributes live in the element template, which a mutation list
    /// does not print, so the timer surface is checked in the source.
    #[test]
    fn the_main_element_is_the_timer_surface() {
        let production = production_part(include_str!("mod.rs"));
        assert!(production.contains("\"data-timer-surface\": \"true\""));
        assert!(production.contains("touch-none select-none"));
    }

    /// The layout with one solve recorded, and the dialog state to open it.
    fn start_with_a_solve() -> (VirtualDom, SolveLogHandle, DetailState, SolveId) {
        let probe = TimerProbe::default();
        let modal = ModalProbe::default();
        let mut dom = VirtualDom::new(LayoutHarness)
            .with_root_context(LocalStore::new(EvalStorage))
            .with_root_context(probe)
            .with_root_context(modal.clone());
        dom.rebuild_in_place();
        for _ in 0..8 {
            dom.render_immediate_to_vec();
        }
        let (solves, detail) = modal.0.get().expect("the harness stores its handles");
        dom.in_runtime(|| {
            solves.record_finished(
                FinishedSolve {
                    raw_time: cubeccino_core::RawTime::from_millis(9_870).unwrap(),
                    penalty: cubeccino_core::Penalty::None,
                    source: TimingSource::Keyboard,
                    recorded_at: UtcMillis::from_millis(0),
                },
                cubeccino_core::Puzzle::Cube3x3,
                cubeccino_core::ScrambleText::new("R U R' U'").unwrap(),
            );
        });
        for _ in 0..8 {
            dom.render_immediate_to_vec();
        }
        let id = dom.in_runtime(|| {
            solves.with_log(|log| log.solves_for(cubeccino_core::Puzzle::Cube3x3)[0].id)
        });
        (dom, solves, detail, id)
    }

    #[test]
    fn the_layout_draws_the_dialog_for_an_open_solve_and_stops_when_it_closes() {
        let (mut dom, _, detail, id) = start_with_a_solve();
        dom.in_runtime(|| detail.open(id));
        let open = drawn_after(&mut dom);
        assert!(open.contains("Solve 1"), "{open}");
        assert!(open.contains("R U R"), "{open}");
        dom.in_runtime(|| detail.close());
        let closed = drawn_after(&mut dom);
        assert!(!closed.contains("Solve 1"), "{closed}");
    }

    #[test]
    fn the_header_and_the_timer_area_are_inert_while_the_dialog_is_open() {
        let (mut dom, _, detail, id) = start_with_a_solve();
        dom.in_runtime(|| detail.open(id));
        let open = drawn_after(&mut dom);
        assert_eq!(
            open.matches("name: \"inert\", ns: None, value: Text(\"true\")")
                .count(),
            2,
            "the header wrapper and the timer area, not the sidebar: {open}"
        );
        dom.in_runtime(|| detail.close());
        let closed = drawn_after(&mut dom);
        assert_eq!(
            closed
                .matches("name: \"inert\", ns: None, value: None")
                .count(),
            2,
            "both lose it again: {closed}"
        );
    }

    #[test]
    fn what_is_inert_for_each_activity_and_modal() {
        for activity in [TimerActivity::Active, TimerActivity::AtRest] {
            assert_eq!(
                header_inert(activity, Modal::Dialog),
                Some("true"),
                "{activity:?}"
            );
        }
        assert_eq!(
            header_inert(TimerActivity::Active, Modal::None),
            Some("true")
        );
        assert_eq!(header_inert(TimerActivity::AtRest, Modal::None), None);
        assert_eq!(timer_area_inert(Modal::Dialog), Some("true"));
        assert_eq!(timer_area_inert(Modal::None), None);
        // The sidebar follows the timer alone: focus returns into it when the
        // dialog closes.
        assert_eq!(inert_while(TimerActivity::AtRest), None);
    }

    #[test]
    fn the_dialog_is_drawn_outside_the_sidebar_and_every_inert_wrapper() {
        let strip = |source: &str| {
            source
                .split("#[cfg(test)]\nmod tests")
                .next()
                .expect("a production part")
                .to_owned()
        };
        for (name, source) in [
            ("layout/sidebar.rs", include_str!("sidebar.rs")),
            ("solves/list.rs", include_str!("../solves/list.rs")),
        ] {
            assert!(
                !strip(source).contains("SolveDetail"),
                "{name} still draws the dialog inside the sidebar's stacking context"
            );
        }
        let layout = strip(include_str!("mod.rs"));
        let sidebar = layout
            .find("Sidebar {}")
            .expect("the layout draws the sidebar");
        let dialog = layout
            .find("SolveDetail { key")
            .expect("the layout draws the dialog");
        assert!(sidebar < dialog);
        let between = &layout[sidebar..dialog];
        assert!(
            !between.contains("inert"),
            "the dialog is not inside an inert wrapper: {between}"
        );
        assert!(
            between.matches('}').count() >= 3,
            "the sidebar's wrapper and the page row are closed before the dialog: {between}"
        );
    }
}
