// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Writing the theme onto the document root.

use dioxus::document;
use dioxus::logger::tracing::warn;
use dioxus::prelude::spawn;

use super::ThemeSettings;

/// Builds the script that sets `data-flavor` and `data-accent` on
/// `document.documentElement`.
///
/// The embedded values are the static ASCII strings from
/// [`attribute_value`](super::Flavor::attribute_value), so no escaping is
/// needed.
///
/// The script ends in `return null;` because the web evaluator treats a
/// script that returns nothing as a failed one.
fn theme_script(settings: ThemeSettings) -> String {
    format!(
        "document.documentElement.setAttribute(\"data-flavor\", \"{}\");\n\
         document.documentElement.setAttribute(\"data-accent\", \"{}\");\n\
         return null;",
        settings.flavor.attribute_value(),
        settings.accent.attribute_value(),
    )
}

/// Applies `settings` to the document root so the palette stylesheet
/// recolours the app.
///
/// A failure to run the script is logged and otherwise ignored: the app stays
/// usable in whichever theme was last applied.
pub fn apply_theme(settings: ThemeSettings) {
    let eval = document::eval(&theme_script(settings));
    spawn(async move {
        if let Err(error) = eval.await {
            warn!("could not apply the theme: {error}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Accent, Flavor};

    #[test]
    fn theme_script_sets_both_attributes_to_the_chosen_values() {
        let script = theme_script(ThemeSettings {
            flavor: Flavor::Frappe,
            accent: Accent::Teal,
        });
        assert!(
            script.contains("document.documentElement.setAttribute(\"data-flavor\", \"frappe\")")
        );
        assert!(
            script.contains("document.documentElement.setAttribute(\"data-accent\", \"teal\")")
        );
    }

    #[test]
    fn theme_script_returns_null_so_the_web_evaluator_does_not_report_failure() {
        let script = theme_script(ThemeSettings::default());
        assert!(script.ends_with("\nreturn null;"));
    }

    #[test]
    fn theme_script_for_the_default_theme_selects_mocha_and_mauve() {
        let script = theme_script(ThemeSettings::default());
        assert!(script.contains("\"data-flavor\", \"mocha\""));
        assert!(script.contains("\"data-accent\", \"mauve\""));
    }
}
