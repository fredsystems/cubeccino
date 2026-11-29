// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The root component and its context providers.

use dioxus::prelude::*;

use crate::storage::{EvalStorage, LocalStore};
use crate::theme::apply::apply_theme;
use crate::theme::{Accent, Flavor, ThemeSettings};

/// The compiled Tailwind stylesheet.
///
/// `cargo xtask css` generates this file from `cubeccino/styles/`; it is a
/// build artefact and is not committed. `asset!` fails the build when it is
/// missing, which is why every xtask path that builds the app compiles it
/// first.
#[expect(
    clippy::volatile_composites,
    reason = "Dioxus 0.7's `asset!` (manganis) expands to a `read_volatile` of its `&[u8]` \
              link-section data so the linker keeps the asset; the read is in third-party \
              macro code this crate cannot change"
)]
const MAIN_CSS: Asset = asset!("/assets/main.css");

/// Classes shared by the theme pickers' `select` elements.
const SELECT_CLASS: &str = "bg-surface0 text-text border border-overlay0 rounded px-2 py-1 \
                            focus-visible:outline-2 focus-visible:outline-accent";

/// The name the theme is saved under in the [`LocalStore`].
const THEME_STORAGE_NAME: &str = "theme";

/// Whether the saved theme has been read back yet.
///
/// Saving is held until the read finishes, so the default theme can never
/// overwrite a stored one before it has been loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThemeRestore {
    /// The stored theme is still being read.
    Pending,
    /// The stored theme, if any, has been applied; changes are now saved.
    Restored,
}

/// The root component.
///
/// Provides the [`ThemeSettings`] signal and the [`LocalStore`] to the tree,
/// restores the saved theme, saves each change to it, and keeps the document
/// root's `data-flavor` / `data-accent` attributes in step with it.
#[component]
pub fn App() -> Element {
    let theme = use_context_provider(|| Signal::new(ThemeSettings::default()));
    let store = use_context_provider(|| LocalStore::new(EvalStorage));

    use_persisted_theme(theme, store);

    // Reading the signal inside the effect subscribes it, so the attributes
    // are rewritten on every change as well as on first render.
    use_effect(move || apply_theme(theme()));

    rsx! {
        document::Stylesheet { href: MAIN_CSS }
        main {
            h1 { "Cubeccino" }
            p { "Scaffold only; the timer arrives with v0.1.0." }
            ThemePicker {}
        }
    }
}

/// Restores the saved theme into `theme` once, then saves every later change.
fn use_persisted_theme(mut theme: Signal<ThemeSettings>, store: LocalStore) {
    let mut restore = use_signal(|| ThemeRestore::Pending);

    use_hook(move || {
        spawn(async move {
            if let Some(saved) = store.load::<ThemeSettings>(THEME_STORAGE_NAME).await {
                theme.set(saved);
            }
            restore.set(ThemeRestore::Restored);
        })
    });

    // Both signals are read on every run so the effect stays subscribed to
    // both while the restore is pending.
    use_effect(move || {
        let settings = theme();
        match restore() {
            ThemeRestore::Pending => {}
            ThemeRestore::Restored => store.save(THEME_STORAGE_NAME, &settings),
        }
    });
}

/// A minimal flavour and accent switcher.
#[component]
fn ThemePicker() -> Element {
    let mut theme = use_context::<Signal<ThemeSettings>>();
    let current = theme();

    rsx! {
        div { class: "flex gap-4",
            label { r#for: "theme-flavor", "Flavour" }
            select {
                id: "theme-flavor",
                class: SELECT_CLASS,
                onchange: move |event| {
                    if let Some(flavor) = Flavor::from_attribute_value(&event.value()) {
                        theme.write().flavor = flavor;
                    }
                },
                for flavor in Flavor::ALL {
                    option {
                        value: flavor.attribute_value(),
                        selected: flavor == current.flavor,
                        "{flavor.label()}"
                    }
                }
            }
            label { r#for: "theme-accent", "Accent" }
            select {
                id: "theme-accent",
                class: SELECT_CLASS,
                onchange: move |event| {
                    if let Some(accent) = Accent::from_attribute_value(&event.value()) {
                        theme.write().accent = accent;
                    }
                },
                for accent in Accent::ALL {
                    option {
                        value: accent.attribute_value(),
                        selected: accent == current.accent,
                        "{accent.label()}"
                    }
                }
            }
        }
    }
}
