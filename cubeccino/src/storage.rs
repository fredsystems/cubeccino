// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Local persistence over the webview's `localStorage`.
//!
//! [`LocalStore`] saves and loads serde values as JSON text under keys
//! namespaced by [`storage_key`]. The browser and the desktop webview both
//! expose `localStorage`, and `document::eval` reaches it on either, so one
//! implementation serves both renderers. The eval boundary sits behind
//! [`StorageBackend`] so the store's behaviour is tested against an in-memory
//! backend.

use dioxus::document;
use dioxus::logger::tracing::warn;
use dioxus::prelude::spawn;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The prefix of every key the app writes to `localStorage`.
///
/// The version segment lets a later, incompatible value layout live under a
/// new prefix instead of misreading old values.
const KEY_PREFIX: &str = "cubeccino.v1.";

/// The `localStorage` key under which the value called `name` is stored.
pub fn storage_key(name: &str) -> String {
    format!("{KEY_PREFIX}{name}")
}

/// Why a storage backend could not read a value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StorageError {
    /// The script that talks to `localStorage` failed to run or to return a
    /// value, for example because storage is disabled in the webview. Holds
    /// the evaluator's error message.
    #[error("local storage script failed: {0}")]
    Script(String),
}

/// A key-value text store: the boundary between [`LocalStore`] and the
/// platform's `localStorage`.
pub trait StorageBackend {
    /// Reads the raw text stored under `key`; `Ok(None)` when it is absent.
    async fn get(&self, key: &str) -> Result<Option<String>, StorageError>;

    /// Writes `value` under `key`, replacing any previous value.
    ///
    /// Writing is fire-and-forget: a failure is logged by the backend and the
    /// caller carries on, since losing a preference must not break the app.
    fn set(&self, key: &str, value: String);
}

/// Renders `text` as a double-quoted JavaScript string literal.
///
/// A JSON string is a valid JavaScript string literal, so quotes,
/// backslashes and control characters in `text` can never end the literal
/// early or inject script.
pub fn js_string(text: &str) -> String {
    serde_json::Value::String(text.to_owned()).to_string()
}

/// Builds the script that returns the value stored under `key`, or `null`.
fn get_script(key: &str) -> String {
    format!("return localStorage.getItem({});", js_string(key))
}

/// Builds the script that stores `value` under `key`.
///
/// It ends in `return null;` because the web evaluator treats a script that
/// returns nothing as a failed one.
fn set_script(key: &str, value: &str) -> String {
    format!(
        "localStorage.setItem({}, {});\nreturn null;",
        js_string(key),
        js_string(value),
    )
}

/// The production backend: `localStorage`, reached through `document::eval`.
///
/// An exception in the script, such as the quota being exceeded or storage
/// being disabled, comes back as an evaluator error rather than a panic.
#[derive(Debug, Clone, Copy, Default)]
pub struct EvalStorage;

impl StorageBackend for EvalStorage {
    #[expect(
        clippy::future_not_send,
        reason = "Dioxus runs futures on a single-threaded executor and `document::eval`'s \
                  future is not `Send` on wasm32"
    )]
    async fn get(&self, key: &str) -> Result<Option<String>, StorageError> {
        document::eval(&get_script(key))
            .join::<Option<String>>()
            .await
            .map_err(|error| StorageError::Script(error.to_string()))
    }

    fn set(&self, key: &str, value: String) {
        let eval = document::eval(&set_script(key, &value));
        let key = key.to_owned();
        spawn(async move {
            if let Err(error) = eval.join::<Option<String>>().await {
                warn!("could not save {key} to local storage: {error}");
            }
        });
    }
}

/// Decodes the stored text `raw` of the value under `key`.
///
/// Text that is not valid JSON, or is valid JSON of another shape, is logged
/// and gives `None`. [`LocalStore::load`] reports that as nothing saved, so a
/// hand-edited or outdated value does not stop the app starting;
/// [`LocalStore::load_checked`] reports it as [`LoadOutcome::Unreadable`], so a
/// caller that writes the value back can leave the stored text alone.
fn decode<T: DeserializeOwned>(key: &str, raw: &str) -> Option<T> {
    match serde_json::from_str(raw) {
        Ok(value) => Some(value),
        Err(error) => {
            warn!("ignoring unreadable local storage value {key}: {error}");
            None
        }
    }
}

/// What reading a stored value found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadOutcome<T> {
    /// Nothing is stored under the key.
    Absent,
    /// A value was stored and decoded.
    Loaded(T),
    /// Something is stored, or the store could not be read, but no value came
    /// out of it: a backend failure or text that does not decode.
    Unreadable,
}

/// Persists serde values under namespaced keys in a [`StorageBackend`].
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalStore<B: StorageBackend = EvalStorage> {
    /// Where the JSON text is actually kept.
    backend: B,
}

impl<B: StorageBackend> LocalStore<B> {
    /// Creates a store over `backend`.
    pub const fn new(backend: B) -> Self {
        Self { backend }
    }

    /// Loads the value saved under `name`.
    ///
    /// Returns `None` when nothing is saved, when the backend cannot be read,
    /// and when the saved text cannot be decoded as a `T`; the last two are
    /// logged. A caller that must not overwrite what it could not read uses
    /// [`LocalStore::load_checked`] instead.
    #[expect(
        clippy::future_not_send,
        reason = "Dioxus runs futures on a single-threaded executor and `document::eval`'s \
                  future is not `Send` on wasm32"
    )]
    pub async fn load<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        match self.load_checked(name).await {
            LoadOutcome::Loaded(value) => Some(value),
            LoadOutcome::Absent | LoadOutcome::Unreadable => None,
        }
    }

    /// Loads the value saved under `name`, telling an empty store apart from
    /// one that could not be read.
    ///
    /// [`LoadOutcome::Unreadable`] covers a backend failure and text that does
    /// not decode as a `T`, and is logged. The difference matters to a value
    /// the app keeps writing back, such as the solve log: saving over stored
    /// data that could not be read would destroy it, so such a caller stops
    /// saving instead of treating the failure as "nothing stored".
    #[expect(
        clippy::future_not_send,
        reason = "Dioxus runs futures on a single-threaded executor and `document::eval`'s \
                  future is not `Send` on wasm32"
    )]
    pub async fn load_checked<T: DeserializeOwned>(&self, name: &str) -> LoadOutcome<T> {
        let key = storage_key(name);
        match self.backend.get(&key).await {
            Ok(Some(raw)) => {
                decode(&key, &raw).map_or(LoadOutcome::Unreadable, LoadOutcome::Loaded)
            }
            Ok(None) => LoadOutcome::Absent,
            Err(error) => {
                warn!("could not read {key} from local storage: {error}");
                LoadOutcome::Unreadable
            }
        }
    }

    /// Saves `value` under `name` as JSON text, replacing any previous value.
    ///
    /// A value that cannot be serialised is logged and not saved.
    pub fn save<T: Serialize>(&self, name: &str, value: &T) {
        let key = storage_key(name);
        match serde_json::to_string(value) {
            Ok(json) => self.backend.set(&key, json),
            Err(error) => warn!("could not serialise {key} for local storage: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use super::*;
    use crate::theme::{Accent, Flavor, ThemeSettings};

    /// Whether a [`MemoryStorage`] reads succeed.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Failure {
        /// Reads return what was stored.
        Never,
        /// Every read fails, as with disabled storage.
        OnRead,
    }

    /// An in-memory backend whose futures are always ready.
    struct MemoryStorage {
        /// Raw text by full key.
        entries: RefCell<HashMap<String, String>>,
        /// Whether reads fail.
        failure: Failure,
    }

    impl MemoryStorage {
        fn new(failure: Failure) -> Self {
            Self {
                entries: RefCell::new(HashMap::new()),
                failure,
            }
        }

        fn with_entry(key: &str, raw: &str) -> Self {
            let storage = Self::new(Failure::Never);
            storage
                .entries
                .borrow_mut()
                .insert(key.to_owned(), raw.to_owned());
            storage
        }
    }

    impl StorageBackend for MemoryStorage {
        fn get(&self, key: &str) -> impl Future<Output = Result<Option<String>, StorageError>> {
            std::future::ready(match self.failure {
                Failure::OnRead => Err(StorageError::Script("storage disabled".to_owned())),
                Failure::Never => Ok(self.entries.borrow().get(key).cloned()),
            })
        }

        fn set(&self, key: &str, value: String) {
            self.entries.borrow_mut().insert(key.to_owned(), value);
        }
    }

    /// Runs a future that is expected to be ready on its first poll.
    fn ready<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let mut context = Context::from_waker(Waker::noop());
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => output,
            Poll::Pending => panic!("an in-memory storage future was pending"),
        }
    }

    fn sample_theme() -> ThemeSettings {
        ThemeSettings {
            flavor: Flavor::Latte,
            accent: Accent::Teal,
        }
    }

    #[test]
    fn storage_key_is_namespaced_under_the_versioned_prefix() {
        assert_eq!(storage_key("theme"), "cubeccino.v1.theme");
        assert_eq!(storage_key(""), "cubeccino.v1.");
    }

    #[test]
    fn save_writes_under_the_namespaced_key_not_the_bare_name() {
        let store = LocalStore::new(MemoryStorage::new(Failure::Never));
        store.save("theme", &sample_theme());

        let entries = store.backend.entries.borrow();
        assert!(entries.contains_key("cubeccino.v1.theme"));
        assert!(!entries.contains_key("theme"));
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn save_stores_the_value_as_json_text() {
        let store = LocalStore::new(MemoryStorage::new(Failure::Never));
        store.save("theme", &sample_theme());

        assert_eq!(
            store.backend.entries.borrow().get("cubeccino.v1.theme"),
            Some(&r#"{"flavor":"latte","accent":"teal"}"#.to_owned())
        );
    }

    #[test]
    fn save_then_load_round_trips_a_non_default_value() {
        let store = LocalStore::new(MemoryStorage::new(Failure::Never));
        store.save("theme", &sample_theme());

        assert_ne!(sample_theme(), ThemeSettings::default());
        assert_eq!(
            ready(store.load::<ThemeSettings>("theme")),
            Some(sample_theme())
        );
    }

    #[test]
    fn load_of_an_absent_key_is_none() {
        let store = LocalStore::new(MemoryStorage::new(Failure::Never));
        assert_eq!(ready(store.load::<ThemeSettings>("theme")), None);
    }

    #[test]
    fn load_of_corrupt_json_is_none() {
        let store = LocalStore::new(MemoryStorage::with_entry("cubeccino.v1.theme", "{not json"));
        assert_eq!(ready(store.load::<ThemeSettings>("theme")), None);
    }

    #[test]
    fn load_of_valid_json_of_the_wrong_shape_is_none() {
        for raw in [
            "42",
            r#"{"flavor":"neon"}"#,
            r#"{"flavor":"mocha"}"#,
            "null",
        ] {
            let store = LocalStore::new(MemoryStorage::with_entry("cubeccino.v1.theme", raw));
            assert_eq!(
                ready(store.load::<ThemeSettings>("theme")),
                None,
                "{raw} should not decode"
            );
        }
    }

    #[test]
    fn load_when_the_backend_read_fails_is_none() {
        let store = LocalStore::new(MemoryStorage::new(Failure::OnRead));
        assert_eq!(ready(store.load::<ThemeSettings>("theme")), None);
    }

    #[test]
    fn load_checked_reports_a_stored_value_as_loaded() {
        let store = LocalStore::new(MemoryStorage::new(Failure::Never));
        store.save("theme", &sample_theme());
        assert_eq!(
            ready(store.load_checked::<ThemeSettings>("theme")),
            LoadOutcome::Loaded(sample_theme())
        );
    }

    #[test]
    fn load_checked_reports_an_empty_store_as_absent() {
        let store = LocalStore::new(MemoryStorage::new(Failure::Never));
        assert_eq!(
            ready(store.load_checked::<ThemeSettings>("theme")),
            LoadOutcome::Absent
        );
    }

    #[test]
    fn load_checked_reports_undecodable_text_and_a_failed_read_as_unreadable() {
        for raw in ["{not json", "42", r#"{"flavor":"neon"}"#, ""] {
            let store = LocalStore::new(MemoryStorage::with_entry("cubeccino.v1.theme", raw));
            assert_eq!(
                ready(store.load_checked::<ThemeSettings>("theme")),
                LoadOutcome::Unreadable,
                "{raw:?}"
            );
        }
        let failing = LocalStore::new(MemoryStorage::new(Failure::OnRead));
        assert_eq!(
            ready(failing.load_checked::<ThemeSettings>("theme")),
            LoadOutcome::Unreadable
        );
    }

    #[test]
    fn decode_reads_a_well_formed_value_and_rejects_garbage() {
        assert_eq!(
            decode::<ThemeSettings>("k", r#"{"flavor":"latte","accent":"teal"}"#),
            Some(sample_theme())
        );
        assert_eq!(decode::<ThemeSettings>("k", ""), None);
    }

    #[test]
    fn scripts_embed_the_key_and_value_as_json_string_literals() {
        assert_eq!(
            get_script("cubeccino.v1.theme"),
            "return localStorage.getItem(\"cubeccino.v1.theme\");"
        );
        assert_eq!(
            set_script("cubeccino.v1.theme", "{}"),
            "localStorage.setItem(\"cubeccino.v1.theme\", \"{}\");\nreturn null;"
        );
    }

    #[test]
    fn scripts_escape_quotes_backslashes_and_newlines() {
        let key = "a\"b\\c\nd";
        let value = "x\"); alert(1); (\"\\\n";

        assert_eq!(
            get_script(key),
            "return localStorage.getItem(\"a\\\"b\\\\c\\nd\");"
        );
        assert_eq!(
            set_script(key, value),
            "localStorage.setItem(\"a\\\"b\\\\c\\nd\", \
             \"x\\\"); alert(1); (\\\"\\\\\\n\");\nreturn null;"
        );
    }
}
