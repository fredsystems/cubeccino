// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The root component and its context providers.

use dioxus::prelude::*;

use crate::layout;
use crate::storage::{EvalStorage, LocalStore, StorageBackend};
use crate::theme::ThemeSettings;
use crate::theme::apply::apply_theme;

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
    /// The read has finished. Holds the baseline: the theme last read from or
    /// written to the store, or the default when none was read (including
    /// after a failed or corrupt read). A theme equal to the baseline needs no
    /// save.
    Restored(ThemeSettings),
}

/// Whether the current theme should be written to the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThemeSave {
    /// Leave the store as it is.
    Skip,
    /// Write the current theme.
    Save,
}

/// The theme to show once the stored theme has been read.
///
/// The stored theme wins only while `current` is still the default: a theme
/// the user picked while the read was pending is kept.
///
/// An explicit pick of the default while the read is pending is
/// indistinguishable from an untouched default, so the stored theme wins in
/// that short window.
fn restored_theme(current: ThemeSettings, saved: Option<ThemeSettings>) -> ThemeSettings {
    match saved {
        Some(saved) if current == ThemeSettings::default() => saved,
        Some(_) | None => current,
    }
}

/// Decides whether `settings` must be written to the store.
///
/// Nothing is saved before the restore has finished, so the default cannot
/// overwrite a stored theme. Afterwards a theme equal to the baseline is not
/// written: that skips writing a restored theme straight back and keeps an
/// untouched default out of the store.
fn should_save(restore: ThemeRestore, settings: ThemeSettings) -> ThemeSave {
    match restore {
        ThemeRestore::Pending => ThemeSave::Skip,
        ThemeRestore::Restored(baseline) if baseline == settings => ThemeSave::Skip,
        ThemeRestore::Restored(_) => ThemeSave::Save,
    }
}

/// The root component.
///
/// Provides the [`ThemeSettings`] signal and the [`LocalStore`] to the tree,
/// restores the saved theme, saves each change to it, and keeps the document
/// root's `data-flavor` / `data-accent` attributes in step with it.
#[component]
pub fn App() -> Element {
    let theme = use_context_provider(|| Signal::new(ThemeSettings::default()));
    use_context_provider(|| LocalStore::new(EvalStorage));

    use_persisted_theme::<EvalStorage>(theme);

    // Reading the signal inside the effect subscribes it, so the attributes
    // are rewritten on every change as well as on first render.
    use_effect(move || apply_theme(theme()));

    rsx! {
        document::Stylesheet { href: MAIN_CSS }
        layout::Layout {}
    }
}

/// Restores the saved theme into `theme` once, then saves every later change.
///
/// The [`LocalStore`] over backend `B` is read from context.
fn use_persisted_theme<B: StorageBackend + Clone + 'static>(mut theme: Signal<ThemeSettings>) {
    let store = use_context::<LocalStore<B>>();
    let mut restore = use_signal(|| ThemeRestore::Pending);

    let restore_store = store.clone();
    use_hook(move || {
        spawn(async move {
            let saved = restore_store
                .load::<ThemeSettings>(THEME_STORAGE_NAME)
                .await;
            // `peek` reads without subscribing: the task must not rerun.
            let current = *theme.peek();
            let restored = restored_theme(current, saved);
            if restored != current {
                theme.set(restored);
            }
            restore.set(ThemeRestore::Restored(saved.unwrap_or_default()));
        })
    });

    // Both signals are read on every run so the effect stays subscribed to
    // both while the restore is pending.
    use_effect(move || {
        let settings = theme();
        match should_save(restore(), settings) {
            ThemeSave::Skip => {}
            ThemeSave::Save => {
                store.save(THEME_STORAGE_NAME, &settings);
                // The store now holds `settings`; moving the baseline lets a
                // later change back to the old baseline be saved too.
                restore.set(ThemeRestore::Restored(settings));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::future::Future;
    use std::rc::Rc;

    use super::*;
    use crate::storage::StorageError;
    use crate::theme::{Accent, Flavor};

    fn latte() -> ThemeSettings {
        ThemeSettings {
            flavor: Flavor::Latte,
            accent: Accent::Teal,
        }
    }

    fn frappe() -> ThemeSettings {
        ThemeSettings {
            flavor: Flavor::Frappe,
            accent: Accent::Red,
        }
    }

    #[test]
    fn restore_without_a_saved_theme_keeps_the_current_theme() {
        assert_eq!(
            restored_theme(ThemeSettings::default(), None),
            ThemeSettings::default()
        );
        assert_eq!(restored_theme(frappe(), None), frappe());
    }

    #[test]
    fn restore_applies_the_saved_theme_while_the_current_one_is_the_default() {
        assert_eq!(
            restored_theme(ThemeSettings::default(), Some(latte())),
            latte()
        );
    }

    #[test]
    fn restore_keeps_a_theme_the_user_picked_while_the_read_was_pending() {
        assert_eq!(restored_theme(frappe(), Some(latte())), frappe());
    }

    #[test]
    fn nothing_is_saved_while_the_restore_is_pending() {
        assert_eq!(
            should_save(ThemeRestore::Pending, ThemeSettings::default()),
            ThemeSave::Skip
        );
        assert_eq!(should_save(ThemeRestore::Pending, latte()), ThemeSave::Skip);
    }

    #[test]
    fn an_untouched_default_is_not_saved_after_the_restore() {
        let restore = ThemeRestore::Restored(ThemeSettings::default());
        assert_eq!(
            should_save(restore, ThemeSettings::default()),
            ThemeSave::Skip
        );
    }

    #[test]
    fn a_restored_non_default_theme_is_not_written_straight_back() {
        let restore = ThemeRestore::Restored(latte());
        assert_eq!(should_save(restore, latte()), ThemeSave::Skip);
    }

    #[test]
    fn a_theme_that_differs_from_the_baseline_is_saved() {
        assert_eq!(
            should_save(ThemeRestore::Restored(ThemeSettings::default()), latte()),
            ThemeSave::Save
        );
        assert_eq!(
            should_save(ThemeRestore::Restored(latte()), ThemeSettings::default()),
            ThemeSave::Save
        );
        assert_eq!(
            should_save(ThemeRestore::Restored(latte()), frappe()),
            ThemeSave::Save
        );
    }

    /// An in-memory backend whose clones share one set of entries.
    #[derive(Clone, Default)]
    struct SharedMemory {
        entries: Rc<RefCell<HashMap<String, String>>>,
    }

    impl SharedMemory {
        fn stored(&self, name: &str) -> Option<String> {
            self.entries
                .borrow()
                .get(&format!("cubeccino.v1.{name}"))
                .cloned()
        }
    }

    impl StorageBackend for SharedMemory {
        fn get(&self, key: &str) -> impl Future<Output = Result<Option<String>, StorageError>> {
            std::future::ready(Ok(self.entries.borrow().get(key).cloned()))
        }

        fn set(&self, key: &str, value: String) {
            self.entries.borrow_mut().insert(key.to_owned(), value);
        }
    }

    /// Hands the theme signal created inside the test component to the test.
    #[derive(Clone, Default)]
    struct ThemeProbe(Rc<Cell<Option<Signal<ThemeSettings>>>>);

    /// A root component that runs only the persistence hook.
    #[component]
    fn PersistenceHarness() -> Element {
        let theme = use_signal(ThemeSettings::default);
        use_context::<ThemeProbe>().0.set(Some(theme));
        use_persisted_theme::<SharedMemory>(theme);
        rsx! {}
    }

    /// Builds the harness over `storage` and runs it to quiescence.
    fn start(storage: &SharedMemory) -> (VirtualDom, Signal<ThemeSettings>) {
        let probe = ThemeProbe::default();
        let mut dom = VirtualDom::new(PersistenceHarness)
            .with_root_context(LocalStore::new(storage.clone()))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        let theme = probe.0.get().expect("the harness stores its theme signal");
        (dom, theme)
    }

    /// Renders a fixed number of times, enough for the restore task, the
    /// effects it triggers and the save that follows to all run.
    ///
    /// `VirtualDom` exposes no synchronous way to ask whether work is still
    /// pending, so this does not detect quiescence: a chain longer than the
    /// count would be cut short.
    fn settle(dom: &mut VirtualDom) {
        for _ in 0..8 {
            dom.render_immediate_to_vec();
        }
    }

    fn set_theme(dom: &VirtualDom, mut theme: Signal<ThemeSettings>, settings: ThemeSettings) {
        dom.in_runtime(|| theme.set(settings));
    }

    #[test]
    fn a_stored_theme_is_applied_and_not_overwritten_by_the_default() {
        let storage = SharedMemory::default();
        let stored = r#"{"flavor":"latte","accent":"teal"}"#;
        storage.set("cubeccino.v1.theme", stored.to_owned());

        let (mut dom, theme) = start(&storage);
        settle(&mut dom);

        assert_eq!(dom.in_runtime(|| *theme.peek()), latte());
        assert_eq!(storage.stored("theme").as_deref(), Some(stored));
    }

    #[test]
    fn an_untouched_default_is_never_written_to_the_store() {
        let storage = SharedMemory::default();
        let (mut dom, theme) = start(&storage);
        settle(&mut dom);

        assert_eq!(dom.in_runtime(|| *theme.peek()), ThemeSettings::default());
        assert_eq!(storage.stored("theme"), None);
    }

    #[test]
    fn a_change_after_the_restore_is_written_to_the_store() {
        let storage = SharedMemory::default();
        let (mut dom, theme) = start(&storage);
        settle(&mut dom);

        set_theme(&dom, theme, frappe());
        settle(&mut dom);

        assert_eq!(
            storage.stored("theme").as_deref(),
            Some(r#"{"flavor":"frappe","accent":"red"}"#)
        );
    }

    #[test]
    fn changing_back_to_the_default_after_a_save_is_written_too() {
        let storage = SharedMemory::default();
        let (mut dom, theme) = start(&storage);
        settle(&mut dom);

        set_theme(&dom, theme, frappe());
        settle(&mut dom);
        set_theme(&dom, theme, ThemeSettings::default());
        settle(&mut dom);

        assert_eq!(
            storage.stored("theme").as_deref(),
            Some(r#"{"flavor":"mocha","accent":"mauve"}"#)
        );
    }

    #[test]
    fn a_theme_picked_while_the_read_is_pending_wins_and_is_saved() {
        let storage = SharedMemory::default();
        let stored = r#"{"flavor":"latte","accent":"teal"}"#;
        storage.set("cubeccino.v1.theme", stored.to_owned());

        let (mut dom, theme) = start(&storage);
        // The restore task has not run yet: the first poll comes in `settle`.
        // Were it to have run, the theme would already be the stored one.
        assert_eq!(dom.in_runtime(|| *theme.peek()), ThemeSettings::default());
        assert_eq!(storage.stored("theme").as_deref(), Some(stored));
        set_theme(&dom, theme, frappe());
        settle(&mut dom);

        assert_eq!(dom.in_runtime(|| *theme.peek()), frappe());
        assert_eq!(
            storage.stored("theme").as_deref(),
            Some(r#"{"flavor":"frappe","accent":"red"}"#)
        );
    }
}
