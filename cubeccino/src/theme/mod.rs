// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Flavour and accent selection.
//!
//! The variants' [`attribute_value`](Flavor::attribute_value)s are the
//! selectors in the generated `styles/catppuccin.css`; [`apply`] writes them
//! onto the document root so the stylesheet recolours the whole app.

pub mod apply;

use serde::{Deserialize, Serialize};

/// A catppuccin flavour: the four palettes the app can be themed with.
///
/// Each variant serialises to the lower-case value of the `data-flavor`
/// attribute that selects it in the generated `styles/catppuccin.css`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Flavor {
    /// The catppuccin Latte flavour.
    Latte,
    /// The catppuccin Frappe flavour.
    Frappe,
    /// The catppuccin Macchiato flavour.
    Macchiato,
    /// The catppuccin Mocha flavour.
    #[default]
    Mocha,
}

impl Flavor {
    /// Every variant, in catppuccin order.
    pub const ALL: [Self; 4] = [Self::Latte, Self::Frappe, Self::Macchiato, Self::Mocha];

    /// The value of the `data-flavor` attribute that selects this variant.
    pub const fn attribute_value(self) -> &'static str {
        match self {
            Self::Latte => "latte",
            Self::Frappe => "frappe",
            Self::Macchiato => "macchiato",
            Self::Mocha => "mocha",
        }
    }

    /// The display name shown in the theme menu.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Latte => "Latte",
            Self::Frappe => "Frappé",
            Self::Macchiato => "Macchiato",
            Self::Mocha => "Mocha",
        }
    }

    /// Looks a variant up by its `data-flavor` attribute value.
    ///
    /// Matching is exact: the value is case-sensitive, like the CSS
    /// selector it mirrors.
    pub fn from_attribute_value(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|candidate| candidate.attribute_value() == value)
    }
}

/// A catppuccin accent colour, used for primary actions and focus rings.
///
/// Each variant serialises to the lower-case value of the `data-accent`
/// attribute that selects it in the generated `styles/catppuccin.css`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    /// The catppuccin Rosewater accent.
    Rosewater,
    /// The catppuccin Flamingo accent.
    Flamingo,
    /// The catppuccin Pink accent.
    Pink,
    /// The catppuccin Mauve accent.
    #[default]
    Mauve,
    /// The catppuccin Red accent.
    Red,
    /// The catppuccin Maroon accent.
    Maroon,
    /// The catppuccin Peach accent.
    Peach,
    /// The catppuccin Yellow accent.
    Yellow,
    /// The catppuccin Green accent.
    Green,
    /// The catppuccin Teal accent.
    Teal,
    /// The catppuccin Sky accent.
    Sky,
    /// The catppuccin Sapphire accent.
    Sapphire,
    /// The catppuccin Blue accent.
    Blue,
    /// The catppuccin Lavender accent.
    Lavender,
}

impl Accent {
    /// Every variant, in catppuccin order.
    pub const ALL: [Self; 14] = [
        Self::Rosewater,
        Self::Flamingo,
        Self::Pink,
        Self::Mauve,
        Self::Red,
        Self::Maroon,
        Self::Peach,
        Self::Yellow,
        Self::Green,
        Self::Teal,
        Self::Sky,
        Self::Sapphire,
        Self::Blue,
        Self::Lavender,
    ];

    /// The value of the `data-accent` attribute that selects this variant.
    pub const fn attribute_value(self) -> &'static str {
        match self {
            Self::Rosewater => "rosewater",
            Self::Flamingo => "flamingo",
            Self::Pink => "pink",
            Self::Mauve => "mauve",
            Self::Red => "red",
            Self::Maroon => "maroon",
            Self::Peach => "peach",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Teal => "teal",
            Self::Sky => "sky",
            Self::Sapphire => "sapphire",
            Self::Blue => "blue",
            Self::Lavender => "lavender",
        }
    }

    /// The display name shown in the theme menu.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rosewater => "Rosewater",
            Self::Flamingo => "Flamingo",
            Self::Pink => "Pink",
            Self::Mauve => "Mauve",
            Self::Red => "Red",
            Self::Maroon => "Maroon",
            Self::Peach => "Peach",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Teal => "Teal",
            Self::Sky => "Sky",
            Self::Sapphire => "Sapphire",
            Self::Blue => "Blue",
            Self::Lavender => "Lavender",
        }
    }

    /// Looks a variant up by its `data-accent` attribute value.
    ///
    /// Matching is exact: the value is case-sensitive, like the CSS
    /// selector it mirrors.
    pub fn from_attribute_value(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|candidate| candidate.attribute_value() == value)
    }
}

/// The user's chosen theme: a flavour and an accent.
///
/// The default is mocha with mauve, matching the maintainer's desktop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ThemeSettings {
    /// The palette that supplies every background, border and text colour.
    pub flavor: Flavor,
    /// The accent colour for primary actions and focus rings.
    pub accent: Accent,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The generated palette, whose selectors the attribute values must match.
    const CATPPUCCIN_CSS: &str = include_str!("../../styles/catppuccin.css");

    #[test]
    fn every_flavor_serialises_to_a_selector_in_the_palette_css() {
        for flavor in Flavor::ALL {
            let json = serde_json::to_string(&flavor).unwrap();
            assert_eq!(json, format!("\"{}\"", flavor.attribute_value()));
            let selector = format!("[data-flavor=\"{}\"]", flavor.attribute_value());
            assert!(CATPPUCCIN_CSS.contains(&selector), "missing {selector}");
        }
    }

    #[test]
    fn every_accent_serialises_to_a_selector_in_the_palette_css() {
        for accent in Accent::ALL {
            let json = serde_json::to_string(&accent).unwrap();
            assert_eq!(json, format!("\"{}\"", accent.attribute_value()));
            let selector = format!("[data-accent=\"{}\"]", accent.attribute_value());
            assert!(CATPPUCCIN_CSS.contains(&selector), "missing {selector}");
        }
    }

    #[test]
    fn flavor_all_lists_every_variant_once() {
        assert_eq!(Flavor::ALL.len(), 4);
        for (index, flavor) in Flavor::ALL.iter().enumerate() {
            assert!(!Flavor::ALL[..index].contains(flavor), "{flavor:?} repeats");
        }
    }

    #[test]
    fn accent_all_lists_every_variant_once() {
        assert_eq!(Accent::ALL.len(), 14);
        for (index, accent) in Accent::ALL.iter().enumerate() {
            assert!(!Accent::ALL[..index].contains(accent), "{accent:?} repeats");
        }
    }

    #[test]
    fn flavor_from_attribute_value_round_trips_every_variant() {
        for flavor in Flavor::ALL {
            assert_eq!(
                Flavor::from_attribute_value(flavor.attribute_value()),
                Some(flavor)
            );
        }
    }

    #[test]
    fn accent_from_attribute_value_round_trips_every_variant() {
        for accent in Accent::ALL {
            assert_eq!(
                Accent::from_attribute_value(accent.attribute_value()),
                Some(accent)
            );
        }
    }

    #[test]
    fn from_attribute_value_rejects_unknown_values() {
        assert_eq!(Flavor::from_attribute_value("solarized"), None);
        assert_eq!(Flavor::from_attribute_value(""), None);
        assert_eq!(Accent::from_attribute_value("orange"), None);
        assert_eq!(Accent::from_attribute_value(""), None);
    }

    #[test]
    fn from_attribute_value_rejects_wrong_case_values() {
        assert_eq!(Flavor::from_attribute_value("Mocha"), None);
        assert_eq!(Flavor::from_attribute_value("Frappé"), None);
        assert_eq!(Accent::from_attribute_value("Mauve"), None);
        assert_eq!(Accent::from_attribute_value("MAUVE"), None);
    }

    #[test]
    fn labels_are_the_display_names() {
        assert_eq!(Flavor::Frappe.label(), "Frappé");
        assert_eq!(Flavor::Latte.label(), "Latte");
        assert_eq!(Accent::Rosewater.label(), "Rosewater");
        assert_eq!(Accent::Lavender.label(), "Lavender");
    }

    #[test]
    fn default_theme_is_mocha_with_mauve() {
        let settings = ThemeSettings::default();
        assert_eq!(settings.flavor, Flavor::Mocha);
        assert_eq!(settings.accent, Accent::Mauve);
    }

    #[test]
    fn default_theme_serialises_and_deserialises_back() {
        let settings = ThemeSettings::default();
        let json = serde_json::to_string(&settings).unwrap();
        assert_eq!(json, r#"{"flavor":"mocha","accent":"mauve"}"#);
        assert_eq!(
            serde_json::from_str::<ThemeSettings>(&json).unwrap(),
            settings
        );
    }
}
