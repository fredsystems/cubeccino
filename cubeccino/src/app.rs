// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The root component and its context providers.

use cubeccino_core::Puzzle;
use dioxus::prelude::*;

use crate::layout;
use crate::scramble::{ActivePuzzle, CurrentScramble, use_scramble};
use crate::settings::{use_persisted_settings, use_timer_config};
use crate::solves::detail::DetailState;
use crate::solves::{record_attempt, use_solve_log};
use crate::storage::{EvalStorage, LocalStore, SaveStatus, StorageBackend, save_in_background};
use crate::theme::ThemeSettings;
use crate::theme::apply::apply_theme;
use crate::timer::controller::{FinishedSolve, use_timer_controller};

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

/// Inter, the upright variable face, as published upstream (woff2).
///
/// Declared with `asset!` so the bundler copies it into every renderer's
/// bundle and [`font_face_css`] can name the URL it ends up at.
#[expect(
    clippy::volatile_composites,
    reason = "Dioxus 0.7's `asset!` (manganis) expands to a `read_volatile` of its `&[u8]` \
              link-section data so the linker keeps the asset; the read is in third-party \
              macro code this crate cannot change"
)]
const INTER_VARIABLE: Asset = asset!("/assets/fonts/InterVariable.woff2");

/// `JetBrains Mono`, the upright variable face, as published upstream (TTF:
/// upstream publishes no variable woff2, and converting the format would make
/// a modified version under the font licence).
#[expect(
    clippy::volatile_composites,
    reason = "Dioxus 0.7's `asset!` (manganis) expands to a `read_volatile` of its `&[u8]` \
              link-section data so the linker keeps the asset; the read is in third-party \
              macro code this crate cannot change"
)]
const JETBRAINS_MONO_VARIABLE: Asset = asset!("/assets/fonts/JetBrainsMono[wght].ttf");

/// The licence text that covers [`INTER_VARIABLE`].
///
/// The SIL Open Font License 1.1 (clause 2) requires every copy of the font
/// to carry the copyright notice and the licence, so the file is declared as
/// an asset and referenced from [`App`], which is what makes the bundler ship
/// it beside the font in every bundle.
#[expect(
    clippy::volatile_composites,
    reason = "Dioxus 0.7's `asset!` (manganis) expands to a `read_volatile` of its `&[u8]` \
              link-section data so the linker keeps the asset; the read is in third-party \
              macro code this crate cannot change"
)]
const INTER_LICENSE: Asset = asset!("/assets/fonts/LICENSE.txt");

/// The licence text that covers [`JETBRAINS_MONO_VARIABLE`]; see
/// [`INTER_LICENSE`] for why it is an asset.
#[expect(
    clippy::volatile_composites,
    reason = "Dioxus 0.7's `asset!` (manganis) expands to a `read_volatile` of its `&[u8]` \
              link-section data so the linker keeps the asset; the read is in third-party \
              macro code this crate cannot change"
)]
const JETBRAINS_MONO_LICENSE: Asset = asset!("/assets/fonts/OFL.txt");

/// The font file formats the bundled faces use, as `@font-face` names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FontFormat {
    /// A woff2 file.
    Woff2,
    /// A TrueType file.
    TrueType,
}

impl FontFormat {
    /// The value inside `format("...")`.
    const fn css_name(self) -> &'static str {
        match self {
            Self::Woff2 => "woff2",
            Self::TrueType => "truetype",
        }
    }
}

/// One upright variable face to declare with `@font-face`.
struct FontFace<'a> {
    /// The family name, which must be the first name in the matching font
    /// stack in `styles/main.css`.
    family: &'a str,
    /// The URL the bundler serves the file at.
    url: &'a str,
    /// The format of the file at `url`.
    format: FontFormat,
    /// The lowest and highest weight of the file's `wght` axis.
    weights: (u16, u16),
}

impl FontFace<'_> {
    /// The `@font-face` rule for this face.
    ///
    /// `font-display: swap` shows the fallback stack straight away and swaps
    /// the bundled face in once it has loaded, so text is never held back.
    ///
    /// No `font-style` descriptor is written: its initial value in `@font-face`
    /// is `normal` (CSS Fonts Level 4, the `font-style` descriptor), so the
    /// rule declares an upright face.
    fn css(&self) -> String {
        let Self {
            family,
            url,
            format,
            weights: (lightest, heaviest),
        } = self;
        let format = format.css_name();
        format!(
            "@font-face {{\n  font-family: \"{family}\";\n  \
             font-weight: {lightest} {heaviest};\n  font-display: swap;\n  \
             src: url(\"{url}\") format(\"{format}\");\n}}\n"
        )
    }
}

/// The `@font-face` rules for the bundled fonts, given the URLs of the files.
///
/// The rules are emitted from Rust instead of living in the Tailwind-compiled
/// `main.css` because the bundler renames each asset with a content hash: a
/// relative `url()` in `main.css` would keep naming the unhashed file, which is
/// not served, whereas the URL of an `asset!` is the final one. The family
/// names are the first entries of `--font-sans` and `--font-mono` in
/// `styles/main.css`, so the existing stacks pick the faces up and keep their
/// system fallbacks.
///
/// The weight ranges are the files' own `wght` axes: Inter 100 to 900,
/// `JetBrains Mono` 100 to 800.
fn font_face_css(inter_url: &str, jetbrains_mono_url: &str) -> String {
    let inter = FontFace {
        family: "Inter Variable",
        url: inter_url,
        format: FontFormat::Woff2,
        weights: (100, 900),
    };
    let jetbrains_mono = FontFace {
        family: "JetBrains Mono Variable",
        url: jetbrains_mono_url,
        format: FontFormat::TrueType,
        weights: (100, 800),
    };
    format!("{}{}", inter.css(), jetbrains_mono.css())
}

/// The name the theme is saved under in the [`LocalStore`].
const THEME_STORAGE_NAME: &str = "theme";

/// Where the restore of the saved theme stands, and whether the user has
/// changed the theme meanwhile.
///
/// Saving is held until the read finishes, so the default theme can never
/// overwrite a stored one before it has been loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThemeRestore {
    /// The stored theme is still being read and the user has not changed the
    /// theme.
    Restoring,
    /// The stored theme is still being read and the user has changed the
    /// theme: their choice must win over whatever the read returns.
    UserEdited,
    /// The read has finished. Holds the baseline: the theme last read from or
    /// written to the store, or the default when nothing was read and the user
    /// has not edited the theme. A theme equal to the baseline needs no save.
    ///
    /// `None` means the store's contents are unknown (the read found nothing
    /// or failed) after the user edited the theme, so their choice is saved
    /// whatever it is, even the default.
    Restored(Option<ThemeSettings>),
    /// A write got no reply, so it may have landed: the store holds
    /// `confirmed` (if that is known) or `attempted`, and which is not known.
    ///
    /// A theme equal to `confirmed` is still written, to put the store back to
    /// what it is known to hold; a confirmed write makes the baseline
    /// `Restored` again.
    Uncertain {
        /// What the store held when last confirmed, if known.
        confirmed: Option<ThemeSettings>,
        /// What the unanswered write sent.
        attempted: ThemeSettings,
    },
}

/// Whether the current theme should be written to the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThemeSave {
    /// Leave the store as it is.
    Skip,
    /// Write the current theme.
    Save,
}

/// The restore phase after the theme became `settings`.
///
/// While the phase is `Restoring` nothing but the user writes the theme, and
/// the first edit necessarily moves it off the default. A theme other than
/// the default therefore means the user has edited it, and the phase stays
/// `UserEdited` even if they later pick the default again.
///
/// This relies on the save effect observing each edit: every user event is its
/// own turn, so effects run between clicks, whereas two writes within one turn
/// merge into a single observation. Clicking the already-selected default
/// while `Restoring` changes nothing, so the stored theme still wins.
fn phase_after_change(phase: ThemeRestore, settings: ThemeSettings) -> ThemeRestore {
    match phase {
        ThemeRestore::Restoring if settings != ThemeSettings::default() => ThemeRestore::UserEdited,
        ThemeRestore::Restoring
        | ThemeRestore::UserEdited
        | ThemeRestore::Restored(_)
        | ThemeRestore::Uncertain { .. } => phase,
    }
}

/// The theme to show once the stored theme has been read.
///
/// The stored theme wins only while the user has not edited the theme
/// (`Restoring`) and one was stored. Otherwise `current` is kept; a `Restored`
/// phase does not occur here, and keeps `current` too.
const fn restored_theme(
    phase: ThemeRestore,
    current: ThemeSettings,
    saved: Option<ThemeSettings>,
) -> ThemeSettings {
    match (phase, saved) {
        (ThemeRestore::Restoring, Some(saved)) => saved,
        _ => current,
    }
}

/// The baseline to record once the read has finished with `saved`.
///
/// A stored theme is the baseline. When nothing was read, an untouched
/// default (`Restoring`) is the baseline, so it is never persisted; after a
/// user edit (`UserEdited`) there is no baseline, so the user's choice is
/// saved even when it equals the default. A `Restored` phase does not occur
/// here and keeps its baseline.
fn baseline_after_read(phase: ThemeRestore, saved: Option<ThemeSettings>) -> Option<ThemeSettings> {
    match (phase, saved) {
        (_, Some(saved)) => Some(saved),
        (ThemeRestore::Restoring, None) => Some(ThemeSettings::default()),
        (ThemeRestore::UserEdited, None) => None,
        (ThemeRestore::Restored(baseline), None) => baseline,
        (ThemeRestore::Uncertain { confirmed, .. }, None) => confirmed,
    }
}

/// The phase after a write of `attempted` got no reply: the baseline last
/// confirmed is kept, with the attempt beside it.
const fn after_unanswered_write(restore: ThemeRestore, attempted: ThemeSettings) -> ThemeRestore {
    match restore {
        ThemeRestore::Restored(confirmed) | ThemeRestore::Uncertain { confirmed, .. } => {
            ThemeRestore::Uncertain {
                confirmed,
                attempted,
            }
        }
        ThemeRestore::Restoring | ThemeRestore::UserEdited => restore,
    }
}

/// Decides whether `settings` must be written to the store.
///
/// Nothing is saved before the restore has finished, so the default cannot
/// overwrite a stored theme. Afterwards a theme equal to the baseline is not
/// written: that skips writing a restored theme straight back and keeps an
/// untouched default out of the store. Without a baseline the theme is saved.
fn should_save(restore: ThemeRestore, settings: ThemeSettings) -> ThemeSave {
    match restore {
        ThemeRestore::Restoring | ThemeRestore::UserEdited => ThemeSave::Skip,
        ThemeRestore::Restored(Some(baseline)) if baseline == settings => ThemeSave::Skip,
        ThemeRestore::Restored(Some(_) | None) | ThemeRestore::Uncertain { .. } => ThemeSave::Save,
    }
}

/// Decides whether a change to `settings` calls for a write, as the effect that
/// watches the theme asks it: like [`should_save`], except that after a write
/// got no reply, a theme still equal to what was attempted is left alone. The
/// effect also runs when the baseline changes to say so, which must not start
/// the write over by itself.
fn should_save_after_change(restore: ThemeRestore, settings: ThemeSettings) -> ThemeSave {
    match restore {
        ThemeRestore::Uncertain { attempted, .. } if attempted == settings => ThemeSave::Skip,
        other => should_save(other, settings),
    }
}

/// The root component.
///
/// Provides the [`ThemeSettings`] signal and the [`LocalStore`] to the tree,
/// restores the saved theme, saves each change to it, and keeps the document
/// root's `data-flavor` / `data-accent` attributes in step with it. It does the
/// same for the user's settings, and pushes their timer configuration into
/// the timer. It also declares the bundled fonts and links their licences so
/// the bundler ships them.
#[component]
pub fn App() -> Element {
    let theme = use_context_provider(|| Signal::new(ThemeSettings::default()));
    use_context_provider(|| LocalStore::new(EvalStorage));

    use_persisted_theme::<EvalStorage>(theme);
    let settings = use_persisted_settings::<EvalStorage>();

    // Reading the signal inside the effect subscribes it, so the attributes
    // are rewritten on every change as well as on first render.
    use_effect(move || apply_theme(theme()));

    let puzzle = use_signal(|| Puzzle::Cube3x3);
    use_context_provider(|| ActivePuzzle(puzzle));
    let scramble = use_scramble(puzzle);
    use_context_provider(|| scramble);

    let solves = use_solve_log::<EvalStorage>();
    use_context_provider(|| solves);
    // Shared by the solve list, which opens the dialog, and the layout, which
    // draws it at the page layer.
    use_context_provider(DetailState::new);

    // The scramble is captured when the attempt starts. The solve is recorded
    // against that one, so a scramble drawn mid-attempt, or a puzzle switched,
    // cannot change what was solved; then the next scramble is drawn.
    let mut attempt_scramble = use_signal(|| None::<CurrentScramble>);
    let on_start = use_callback(move |()| attempt_scramble.set(scramble.current()));
    let on_finish = use_callback(move |finished: FinishedSolve| {
        let captured = attempt_scramble.write().take();
        record_attempt(solves, captured, scramble.current(), finished);
        scramble.regenerate();
    });
    let timer = use_timer_controller(on_start, on_finish);

    // The timer's configuration follows the settings.
    use_timer_config(settings, timer);

    let font_faces = font_face_css(
        &INTER_VARIABLE.to_string(),
        &JETBRAINS_MONO_VARIABLE.to_string(),
    );

    rsx! {
        document::Stylesheet { href: MAIN_CSS }
        document::Style { "{font_faces}" }
        document::Link { rel: "license", href: INTER_LICENSE }
        document::Link { rel: "license", href: JETBRAINS_MONO_LICENSE }
        layout::Layout {}
    }
}

/// Restores the saved theme into `theme` once, then saves every later change.
///
/// The [`LocalStore`] over backend `B` is read from context. Writes are
/// confirmed: the baseline moves only when storage took the write, and a
/// failure is logged and leaves the baseline, so the next change writes again.
/// There is no notice: losing a theme choice is not worth interrupting for.
fn use_persisted_theme<B: StorageBackend + Clone + 'static>(mut theme: Signal<ThemeSettings>) {
    let store = use_context::<LocalStore<B>>();
    let mut restore = use_signal(|| ThemeRestore::Restoring);
    let status = use_signal(|| SaveStatus::Saved);

    let restore_store = store.clone();
    use_hook(move || {
        spawn(async move {
            let saved = restore_store
                .load::<ThemeSettings>(THEME_STORAGE_NAME)
                .await;
            // `peek` reads without subscribing: the task must not rerun. The
            // phase is brought up to date first because the effect below may
            // not have observed the user's latest edit yet.
            let current = *theme.peek();
            let phase = phase_after_change(*restore.peek(), current);
            let restored = restored_theme(phase, current, saved);
            if restored != current {
                theme.set(restored);
            }
            restore.set(ThemeRestore::Restored(baseline_after_read(phase, saved)));
        })
    });

    // Both signals are read on every run so the effect stays subscribed to
    // both while the restore is pending.
    use_effect(move || {
        let settings = theme();
        let before = restore();
        let phase = phase_after_change(before, settings);
        if phase != before {
            restore.set(phase);
        }
        match should_save_after_change(phase, settings) {
            ThemeSave::Skip => {}
            ThemeSave::Save => save_in_background(
                &store,
                THEME_STORAGE_NAME,
                status,
                pending_theme(theme, restore),
                confirmed_theme(restore),
                unconfirmed_theme(restore),
            ),
        }
    });
}

/// What storage should hold for the theme now, or `None` if it holds it.
fn pending_theme(
    theme: Signal<ThemeSettings>,
    restore: Signal<ThemeRestore>,
) -> impl Fn() -> Option<ThemeSettings> {
    move || {
        let current = *theme.peek();
        (should_save(*restore.peek(), current) == ThemeSave::Save).then_some(current)
    }
}

/// Records that a write of the theme got no reply, so the store may hold it.
fn unconfirmed_theme(restore: Signal<ThemeRestore>) -> impl Fn(&ThemeSettings) {
    move |attempted| {
        let mut restore = restore;
        let now = *restore.peek();
        restore.set(after_unanswered_write(now, *attempted));
    }
}

/// Records that storage confirmed `saved`: the baseline moves only for a write
/// that took, so a later change back to the old baseline is saved too.
fn confirmed_theme(restore: Signal<ThemeRestore>) -> impl Fn(ThemeSettings) {
    move |saved| {
        let mut restore = restore;
        restore.set(ThemeRestore::Restored(Some(saved)));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::future::Future;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::task::{Poll, Waker};

    use super::*;
    use crate::storage::testing::{WriteMode, Writes};
    use crate::storage::{CompareAndSet, Expected, StorageError};
    use crate::theme::{Accent, Flavor};

    /// The first family named in the `property` custom property of
    /// `styles/main.css`.
    fn first_family(property: &str) -> &'static str {
        let css = include_str!("../styles/main.css");
        let declaration = css
            .split(&format!("{property}:"))
            .nth(1)
            .expect("main.css declares the font property");
        let value = declaration
            .split(';')
            .next()
            .expect("the declaration ends with a semicolon");
        value
            .split('"')
            .nth(1)
            .expect("the stack starts with a quoted family")
    }

    /// The `@font-face` rule that declares `family`.
    fn rule_for(css: &str, family: &str) -> String {
        let declaration = format!("font-family: \"{family}\";");
        css.split("@font-face")
            .find(|rule| rule.contains(&declaration))
            .map(str::to_owned)
            .expect("a rule declares the family")
    }

    #[test]
    fn font_faces_are_named_after_the_first_family_of_each_stack() {
        let css = font_face_css("/assets/inter.woff2", "/assets/mono.ttf");
        let sans = first_family("--font-sans");
        let mono = first_family("--font-mono");

        assert_eq!(sans, "Inter Variable");
        assert_eq!(mono, "JetBrains Mono Variable");
        assert!(rule_for(&css, sans).contains("/assets/inter.woff2"));
        assert!(rule_for(&css, mono).contains("/assets/mono.ttf"));
    }

    #[test]
    fn font_faces_swap_and_declare_the_format_of_each_file() {
        let css = font_face_css("/assets/inter.woff2", "/assets/mono.ttf");

        let inter = rule_for(&css, first_family("--font-sans"));
        assert!(inter.contains("font-display: swap;"));
        assert!(inter.contains("format(\"woff2\")"));
        assert!(!inter.contains("format(\"truetype\")"));

        let mono = rule_for(&css, first_family("--font-mono"));
        assert!(mono.contains("font-display: swap;"));
        assert!(mono.contains("format(\"truetype\")"));
        assert!(!mono.contains("format(\"woff2\")"));
    }

    #[test]
    fn font_faces_are_upright_and_cover_each_files_weight_axis() {
        let css = font_face_css("/assets/inter.woff2", "/assets/mono.ttf");

        let inter = rule_for(&css, "Inter Variable");
        assert!(!inter.contains("italic") && !inter.contains("oblique"));
        assert!(inter.contains("font-weight: 100 900;"));

        let mono = rule_for(&css, "JetBrains Mono Variable");
        assert!(!mono.contains("italic") && !mono.contains("oblique"));
        assert!(mono.contains("font-weight: 100 800;"));
    }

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
            restored_theme(ThemeRestore::Restoring, ThemeSettings::default(), None),
            ThemeSettings::default()
        );
        assert_eq!(
            restored_theme(ThemeRestore::Restoring, frappe(), None),
            frappe()
        );
    }

    #[test]
    fn restore_applies_the_saved_theme_when_the_user_has_not_edited() {
        assert_eq!(
            restored_theme(
                ThemeRestore::Restoring,
                ThemeSettings::default(),
                Some(latte())
            ),
            latte()
        );
    }

    #[test]
    fn restore_keeps_the_current_theme_once_the_user_has_edited() {
        assert_eq!(
            restored_theme(ThemeRestore::UserEdited, frappe(), Some(latte())),
            frappe()
        );
        assert_eq!(
            restored_theme(
                ThemeRestore::UserEdited,
                ThemeSettings::default(),
                Some(latte())
            ),
            ThemeSettings::default()
        );
    }

    #[test]
    fn restore_keeps_the_current_theme_when_already_restored() {
        assert_eq!(
            restored_theme(
                ThemeRestore::Restored(Some(latte())),
                frappe(),
                Some(latte())
            ),
            frappe()
        );
    }

    #[test]
    fn a_theme_off_the_default_while_restoring_marks_the_phase_user_edited() {
        assert_eq!(
            phase_after_change(ThemeRestore::Restoring, frappe()),
            ThemeRestore::UserEdited
        );
    }

    #[test]
    fn the_default_while_restoring_leaves_the_phase_restoring() {
        assert_eq!(
            phase_after_change(ThemeRestore::Restoring, ThemeSettings::default()),
            ThemeRestore::Restoring
        );
    }

    #[test]
    fn user_edited_stays_user_edited_even_back_on_the_default() {
        for settings in [frappe(), ThemeSettings::default()] {
            assert_eq!(
                phase_after_change(ThemeRestore::UserEdited, settings),
                ThemeRestore::UserEdited
            );
        }
    }

    #[test]
    fn a_restored_phase_is_unchanged_by_later_themes() {
        let phase = ThemeRestore::Restored(Some(latte()));
        for settings in [frappe(), ThemeSettings::default(), latte()] {
            assert_eq!(phase_after_change(phase, settings), phase);
        }
    }

    #[test]
    fn nothing_is_saved_while_the_restore_is_pending() {
        for phase in [ThemeRestore::Restoring, ThemeRestore::UserEdited] {
            assert_eq!(
                should_save(phase, ThemeSettings::default()),
                ThemeSave::Skip
            );
            assert_eq!(should_save(phase, latte()), ThemeSave::Skip);
        }
    }

    #[test]
    fn a_stored_theme_is_the_baseline_whatever_the_phase() {
        for phase in [ThemeRestore::Restoring, ThemeRestore::UserEdited] {
            assert_eq!(baseline_after_read(phase, Some(latte())), Some(latte()));
        }
    }

    #[test]
    fn an_empty_read_leaves_an_untouched_default_as_the_baseline() {
        assert_eq!(
            baseline_after_read(ThemeRestore::Restoring, None),
            Some(ThemeSettings::default())
        );
    }

    #[test]
    fn an_empty_read_after_a_user_edit_leaves_no_baseline() {
        assert_eq!(baseline_after_read(ThemeRestore::UserEdited, None), None);
    }

    #[test]
    fn a_restored_phase_keeps_its_baseline_through_an_empty_read() {
        assert_eq!(
            baseline_after_read(ThemeRestore::Restored(Some(latte())), None),
            Some(latte())
        );
        assert_eq!(
            baseline_after_read(ThemeRestore::Restored(None), None),
            None
        );
    }

    #[test]
    fn without_a_baseline_every_theme_is_saved_including_the_default() {
        for settings in [ThemeSettings::default(), latte(), frappe()] {
            assert_eq!(
                should_save(ThemeRestore::Restored(None), settings),
                ThemeSave::Save
            );
        }
    }

    #[test]
    fn an_untouched_default_is_not_saved_after_the_restore() {
        let restore = ThemeRestore::Restored(Some(ThemeSettings::default()));
        assert_eq!(
            should_save(restore, ThemeSettings::default()),
            ThemeSave::Skip
        );
    }

    #[test]
    fn a_restored_non_default_theme_is_not_written_straight_back() {
        let restore = ThemeRestore::Restored(Some(latte()));
        assert_eq!(should_save(restore, latte()), ThemeSave::Skip);
    }

    #[test]
    fn a_theme_that_differs_from_the_baseline_is_saved() {
        assert_eq!(
            should_save(
                ThemeRestore::Restored(Some(ThemeSettings::default())),
                latte()
            ),
            ThemeSave::Save
        );
        assert_eq!(
            should_save(
                ThemeRestore::Restored(Some(latte())),
                ThemeSettings::default()
            ),
            ThemeSave::Save
        );
        assert_eq!(
            should_save(ThemeRestore::Restored(Some(latte())), frappe()),
            ThemeSave::Save
        );
    }

    /// Whether reads from [`SharedMemory`] complete.
    enum ReadGate {
        /// Reads complete on their first poll.
        Open,
        /// Reads stay pending; holds the waker of the read to wake on opening.
        Closed(Option<Waker>),
    }

    /// What a [`SharedMemory`] read returns once it completes.
    #[derive(Clone, Copy)]
    enum ReadOutcome {
        /// The stored text, or `None` when absent.
        Succeed,
        /// A backend error, as with disabled storage.
        Fail,
    }

    /// An in-memory backend whose clones share one set of entries and one
    /// read gate.
    ///
    /// The shared state is `Arc<Mutex<..>>`, not `Rc<RefCell<..>>`, only so
    /// the future returned by `get` is `Send` and `clippy::future_not_send`
    /// stays quiet without a suppression.
    #[derive(Clone)]
    struct SharedMemory {
        entries: Arc<Mutex<HashMap<String, String>>>,
        gate: Arc<Mutex<ReadGate>>,
        outcome: ReadOutcome,
        writes: Writes,
    }

    impl Default for SharedMemory {
        fn default() -> Self {
            Self {
                entries: Arc::default(),
                gate: Arc::new(Mutex::new(ReadGate::Open)),
                outcome: ReadOutcome::Succeed,
                writes: Writes::default(),
            }
        }
    }

    impl SharedMemory {
        /// Puts `raw` under `key` directly, as another tab's write would.
        fn seed(&self, key: &str, raw: &str) {
            self.entries
                .lock()
                .unwrap()
                .insert(key.to_owned(), raw.to_owned());
        }

        /// A backend whose reads stay pending until [`Self::open_reads`].
        fn with_closed_reads() -> Self {
            let storage = Self::default();
            *storage.gate.lock().unwrap() = ReadGate::Closed(None);
            storage
        }

        /// Makes every read fail once it completes.
        fn with_failing_reads(mut self) -> Self {
            self.outcome = ReadOutcome::Fail;
            self
        }

        /// Lets pending and future reads complete.
        fn open_reads(&self) {
            let previous = std::mem::replace(&mut *self.gate.lock().unwrap(), ReadGate::Open);
            if let ReadGate::Closed(Some(waker)) = previous {
                waker.wake();
            }
        }

        fn stored(&self, name: &str) -> Option<String> {
            self.entries
                .lock()
                .unwrap()
                .get(&format!("cubeccino.v1.{name}"))
                .cloned()
        }
    }

    impl StorageBackend for SharedMemory {
        fn get(&self, key: &str) -> impl Future<Output = Result<Option<String>, StorageError>> {
            let entries = Arc::clone(&self.entries);
            let gate = Arc::clone(&self.gate);
            let key = key.to_owned();
            let outcome = self.outcome;
            std::future::poll_fn(move |context| match &mut *gate.lock().unwrap() {
                ReadGate::Open => Poll::Ready(match outcome {
                    ReadOutcome::Succeed => Ok(entries.lock().unwrap().get(&key).cloned()),
                    ReadOutcome::Fail => Err(StorageError::Script("storage disabled".to_owned())),
                }),
                ReadGate::Closed(waker) => {
                    *waker = Some(context.waker().clone());
                    Poll::Pending
                }
            })
        }

        fn set(&self, key: &str, value: String) -> impl Future<Output = Result<(), StorageError>> {
            self.writes.set(&self.entries, key, value)
        }

        fn compare_and_set(
            &self,
            key: &str,
            expected: Expected<'_>,
            value: String,
        ) -> impl Future<Output = Result<CompareAndSet, StorageError>> {
            self.writes
                .compare_and_set(&self.entries, key, expected, value)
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
        storage.seed("cubeccino.v1.theme", stored);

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
        storage.seed("cubeccino.v1.theme", stored);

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

    #[test]
    fn a_pick_and_return_to_the_default_while_the_read_is_pending_is_kept_and_saved() {
        let storage = SharedMemory::with_closed_reads();
        let stored = r#"{"flavor":"latte","accent":"teal"}"#;
        storage.seed("cubeccino.v1.theme", stored);

        let (mut dom, theme) = start(&storage);
        // The first render starts the restore task, which stays pending on
        // the closed read, and runs the effect on the default theme.
        settle(&mut dom);
        assert_eq!(dom.in_runtime(|| *theme.peek()), ThemeSettings::default());
        assert_eq!(storage.stored("theme").as_deref(), Some(stored));

        // The effect must render between the two edits to observe the first:
        // written back to back, they coalesce into one effect run that sees
        // only the default and cannot tell it from an untouched theme.
        let picked = ThemeSettings {
            accent: Accent::Red,
            ..ThemeSettings::default()
        };
        set_theme(&dom, theme, picked);
        settle(&mut dom);
        set_theme(&dom, theme, ThemeSettings::default());
        settle(&mut dom);

        storage.open_reads();
        settle(&mut dom);

        assert_eq!(dom.in_runtime(|| *theme.peek()), ThemeSettings::default());
        assert_eq!(
            storage.stored("theme").as_deref(),
            Some(r#"{"flavor":"mocha","accent":"mauve"}"#)
        );
    }

    #[test]
    fn a_failed_read_after_a_pick_and_return_to_the_default_still_saves_the_default() {
        let storage = SharedMemory::with_closed_reads().with_failing_reads();
        let (mut dom, theme) = start(&storage);
        settle(&mut dom);

        // Rendering between the edits lets the effect observe the first.
        let picked = ThemeSettings {
            accent: Accent::Red,
            ..ThemeSettings::default()
        };
        set_theme(&dom, theme, picked);
        settle(&mut dom);
        set_theme(&dom, theme, ThemeSettings::default());
        settle(&mut dom);
        assert_eq!(storage.stored("theme"), None);

        storage.open_reads();
        settle(&mut dom);

        assert_eq!(dom.in_runtime(|| *theme.peek()), ThemeSettings::default());
        assert_eq!(
            storage.stored("theme").as_deref(),
            Some(r#"{"flavor":"mocha","accent":"mauve"}"#)
        );
    }

    #[test]
    fn a_failed_read_with_no_user_edit_saves_nothing() {
        let storage = SharedMemory::default().with_failing_reads();
        let (mut dom, theme) = start(&storage);
        settle(&mut dom);

        assert_eq!(dom.in_runtime(|| *theme.peek()), ThemeSettings::default());
        assert_eq!(storage.stored("theme"), None);
    }

    #[test]
    fn a_failed_write_leaves_the_baseline_so_the_same_theme_is_written_again() {
        let storage = SharedMemory::default();
        let (mut dom, theme) = start(&storage);
        settle(&mut dom);

        storage.writes.set_mode(WriteMode::Fail);
        set_theme(&dom, theme, frappe());
        settle(&mut dom);
        assert_eq!(storage.stored("theme"), None, "the write did not take");
        assert_eq!(storage.writes.attempts(), 1);

        // The baseline would now be `frappe` if the failed write had counted,
        // and choosing it again would be skipped as unchanged.
        storage.writes.set_mode(WriteMode::Succeed);
        set_theme(&dom, theme, frappe());
        settle(&mut dom);
        assert_eq!(
            storage.stored("theme").as_deref(),
            Some(r#"{"flavor":"frappe","accent":"red"}"#)
        );
        assert_eq!(storage.writes.attempts(), 2);
    }

    #[test]
    fn a_failed_theme_write_is_not_retried_by_itself() {
        let storage = SharedMemory::default();
        let (mut dom, theme) = start(&storage);
        settle(&mut dom);
        storage.writes.set_mode(WriteMode::Fail);
        set_theme(&dom, theme, frappe());
        for _ in 0..4 {
            settle(&mut dom);
        }
        assert_eq!(storage.writes.attempts(), 1);
        assert_eq!(
            dom.in_runtime(|| *theme.peek()),
            frappe(),
            "the theme stays in effect"
        );
    }

    #[test]
    fn overlapping_theme_saves_are_coalesced_and_written_in_order() {
        let storage = SharedMemory::default();
        let (mut dom, theme) = start(&storage);
        settle(&mut dom);

        storage.writes.set_mode(WriteMode::Hold);
        set_theme(&dom, theme, frappe());
        settle(&mut dom);
        set_theme(&dom, theme, latte());
        settle(&mut dom);
        set_theme(&dom, theme, ThemeSettings::default());
        settle(&mut dom);
        assert_eq!(storage.writes.attempts(), 1, "later changes wait for it");

        storage.writes.set_mode(WriteMode::Succeed);
        settle(&mut dom);
        assert_eq!(
            storage.writes.applied(),
            [
                r#"{"flavor":"frappe","accent":"red"}"#,
                r#"{"flavor":"mocha","accent":"mauve"}"#,
            ],
            "the first write, then one holding the last choice"
        );
    }

    #[test]
    fn a_newer_theme_that_came_in_behind_a_refused_write_gets_one_attempt() {
        let storage = SharedMemory::default();
        let (mut dom, theme) = start(&storage);
        settle(&mut dom);

        storage.writes.set_mode(WriteMode::Hold);
        set_theme(&dom, theme, frappe());
        settle(&mut dom);
        set_theme(&dom, theme, latte());
        settle(&mut dom);
        assert_eq!(storage.writes.attempts(), 1);

        storage.writes.set_mode(WriteMode::Fail);
        settle(&mut dom);
        assert_eq!(
            storage.writes.attempted(),
            [
                r#"{"flavor":"frappe","accent":"red"}"#,
                r#"{"flavor":"latte","accent":"teal"}"#
            ],
            "the newer theme was attempted once, the failed one not again"
        );
        for _ in 0..3 {
            settle(&mut dom);
        }
        assert_eq!(
            storage.writes.attempts(),
            2,
            "no snapshot is retried by itself"
        );
    }

    #[test]
    fn a_newer_theme_that_the_store_accepts_is_saved_after_a_refused_one() {
        let storage = SharedMemory::default();
        let (mut dom, theme) = start(&storage);
        settle(&mut dom);
        storage.writes.set_mode(WriteMode::Hold);
        set_theme(&dom, theme, frappe());
        settle(&mut dom);
        set_theme(&dom, theme, latte());
        settle(&mut dom);

        storage.writes.fail_next(1);
        storage.writes.set_mode(WriteMode::Succeed);
        settle(&mut dom);
        assert_eq!(
            storage.stored("theme").as_deref(),
            Some(r#"{"flavor":"latte","accent":"teal"}"#)
        );
        assert_eq!(storage.writes.attempts(), 2);
    }

    /// The theme harness over `storage`, whose replies are timed by `timer`.
    fn start_with_timer(
        storage: &SharedMemory,
        timer: &'static crate::storage::testing::ManualTimer,
    ) -> (VirtualDom, Signal<ThemeSettings>) {
        let probe = ThemeProbe::default();
        let mut dom = VirtualDom::new(PersistenceHarness)
            .with_root_context(LocalStore::new(storage.clone()).with_reply_timer(timer))
            .with_root_context(probe.clone());
        dom.rebuild_in_place();
        let theme = probe.0.get().expect("the harness stores its theme signal");
        (dom, theme)
    }

    const DEFAULT_JSON: &str = r#"{"flavor":"mocha","accent":"mauve"}"#;
    const FRAPPE_JSON: &str = r#"{"flavor":"frappe","accent":"red"}"#;

    /// A theme write lands and its reply is lost, so the store holds the
    /// theme while the baseline does not.
    fn theme_landed_unanswered() -> (
        SharedMemory,
        &'static crate::storage::testing::ManualTimer,
        VirtualDom,
        Signal<ThemeSettings>,
    ) {
        let storage = SharedMemory::default();
        let timer = crate::storage::testing::ManualTimer::leaked();
        let (mut dom, theme) = start_with_timer(&storage, timer);
        settle(&mut dom);
        storage.writes.set_mode(WriteMode::LoseReply);
        set_theme(&dom, theme, frappe());
        settle(&mut dom);
        (storage, timer, dom, theme)
    }

    #[test]
    fn a_theme_that_landed_unanswered_is_written_back_when_the_user_reverts_after_the_timeout() {
        let (storage, timer, mut dom, theme) = theme_landed_unanswered();
        storage.writes.set_mode(WriteMode::Succeed);
        timer.fire();
        settle(&mut dom);
        assert_eq!(storage.stored("theme").as_deref(), Some(FRAPPE_JSON));

        set_theme(&dom, theme, ThemeSettings::default());
        settle(&mut dom);
        assert_eq!(
            storage.stored("theme").as_deref(),
            Some(DEFAULT_JSON),
            "the store no longer holds the landed write"
        );
    }

    #[test]
    fn a_theme_that_landed_unanswered_is_written_back_when_the_user_reverts_before_the_timeout() {
        let (storage, timer, mut dom, theme) = theme_landed_unanswered();
        set_theme(&dom, theme, ThemeSettings::default());
        settle(&mut dom);
        storage.writes.set_mode(WriteMode::Succeed);
        timer.fire();
        settle(&mut dom);
        assert_eq!(
            storage.stored("theme").as_deref(),
            Some(DEFAULT_JSON),
            "the store no longer holds the landed write"
        );
    }

    #[test]
    fn an_unanswered_theme_write_is_not_retried_by_itself() {
        let storage = SharedMemory::default();
        let timer = crate::storage::testing::ManualTimer::leaked();
        let (mut dom, theme) = start_with_timer(&storage, timer);
        settle(&mut dom);
        storage.writes.set_mode(WriteMode::LoseReply);
        set_theme(&dom, theme, frappe());
        settle(&mut dom);
        timer.fire();
        for _ in 0..4 {
            settle(&mut dom);
        }
        assert_eq!(storage.writes.attempts(), 1);
    }

    #[test]
    fn an_unanswered_write_makes_the_theme_baseline_uncertain() {
        let confirmed = ThemeRestore::Restored(Some(ThemeSettings::default()));
        let uncertain = after_unanswered_write(confirmed, frappe());
        assert_eq!(
            uncertain,
            ThemeRestore::Uncertain {
                confirmed: Some(ThemeSettings::default()),
                attempted: frappe()
            }
        );
        assert_eq!(
            should_save(uncertain, ThemeSettings::default()),
            ThemeSave::Save
        );
        assert_eq!(
            should_save_after_change(uncertain, frappe()),
            ThemeSave::Skip
        );
        assert_eq!(
            should_save_after_change(uncertain, ThemeSettings::default()),
            ThemeSave::Save
        );
        assert_eq!(
            after_unanswered_write(ThemeRestore::Restoring, frappe()),
            ThemeRestore::Restoring
        );
    }
}
