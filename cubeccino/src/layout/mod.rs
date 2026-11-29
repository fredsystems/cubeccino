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
                    p { class: "text-subtext1 text-center", "The scramble appears here." }
                }
                Sidebar {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::theme::Flavor;

    /// The sources scanned for colours that bypass the catppuccin tokens.
    const SCANNED_SOURCES: [(&str, &str); 6] = [
        ("layout/header.rs", include_str!("header.rs")),
        ("layout/sidebar.rs", include_str!("sidebar.rs")),
        ("layout/mod.rs", include_str!("mod.rs")),
        ("app.rs", include_str!("../app.rs")),
        ("theme/mod.rs", include_str!("../theme/mod.rs")),
        ("theme/apply.rs", include_str!("../theme/apply.rs")),
    ];

    /// The generated palette that defines every flavour's colours.
    const CATPPUCCIN_CSS: &str = include_str!("../../styles/catppuccin.css");

    /// The WCAG 2.2 AA minimum contrast ratio for normal-size text
    /// (success criterion 1.4.3).
    const MINIMUM_TEXT_CONTRAST: f64 = 4.5;

    /// Every text and background token pair the layout renders, as
    /// `(what it styles, text token, background token)`.
    ///
    /// This must list every text/background pair used in `layout/` and
    /// `app.rs`, including hover states: a new pair that is not listed here
    /// escapes the contrast check. The timer placeholder is listed with
    /// `text` because the `timer-idle` token maps to it.
    const TEXT_BACKGROUND_PAIRS: [(&str, &str, &str); 16] = [
        ("page text", "text", "base"),
        ("timer placeholder (timer-idle)", "text", "base"),
        ("scramble placeholder", "subtext1", "base"),
        ("app name", "text", "mantle"),
        ("disabled puzzle select", "subtext1", "mantle"),
        ("theme button", "text", "base"),
        ("theme button hover", "text", "crust"),
        ("theme panel group labels", "text", "surface0"),
        ("flavour button", "text", "base"),
        ("flavour button hover", "text", "mantle"),
        ("selected flavour button", "text", "base"),
        ("sidebar handle label", "subtext1", "mantle"),
        ("sidebar headings", "text", "mantle"),
        ("solves placeholder", "subtext1", "mantle"),
        ("statistic names", "subtext1", "mantle"),
        ("statistic values", "text", "mantle"),
    ];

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
    /// styles, elevation utilities (which emit a fixed black) and the names of
    /// Tailwind's removed default palette.
    ///
    /// Each needle is assembled at run time so this file does not contain
    /// them and trip its own scan.
    fn forbidden_colour_fragments() -> Vec<String> {
        vec![
            ["rgb", "("].concat(),
            ["hsl", "("].concat(),
            ["oklch", "("].concat(),
            ["style", ":"].concat(),
            ["[color", ":"].concat(),
            ["-[", "#"].concat(),
            ["sha", "dow"].concat(),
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
    fn sources_contain_no_colour_outside_the_catppuccin_tokens() {
        for (path, source) in SCANNED_SOURCES {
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
}
