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

use std::fmt::Debug;
use std::future::Future;
use std::pin::{Pin, pin};
use std::task::Poll;
use std::time::Duration;

use dioxus::document;
use dioxus::logger::tracing::warn;
use dioxus::prelude::{ReadableExt, Signal, WritableExt, spawn};
use futures_timer::Delay;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::eval_reply::{Reply, guarded, ok_reply};

/// The prefix of every key the app writes to `localStorage`.
///
/// The version segment lets a later, incompatible value layout live under a
/// new prefix instead of misreading old values.
const KEY_PREFIX: &str = "cubeccino.v1.";

/// How long a storage script's reply is waited for.
///
/// A webview that fails to dispatch a script (Dioxus Desktop logs the failure
/// and keeps waiting) would otherwise leave a save in flight for ever, and
/// every later change would queue behind it. Storage is local, so a reply takes
/// milliseconds; ten seconds is far past any slow one and short enough that
/// the user is told, and can retry, while it still matters. The timer is
/// Rust's own, not an eval's, so it fires even when no eval was dispatched.
const STORAGE_REPLY_TIMEOUT: Duration = Duration::from_secs(10);

/// The `localStorage` key under which the value called `name` is stored.
pub fn storage_key(name: &str) -> String {
    format!("{KEY_PREFIX}{name}")
}

/// Why a storage backend could not read or write a value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StorageError {
    /// The script that talks to `localStorage` failed to run or to return a
    /// value, for example because storage is disabled in the webview or its
    /// quota is exceeded. Holds the evaluator's error message.
    #[error("local storage script failed: {0}")]
    Script(String),
    /// The conditional-write script returned something other than one of its
    /// two replies. Holds what it returned.
    #[error("local storage script gave an unexpected reply: {0}")]
    Reply(String),
    /// The script ran and the browser refused the operation: it threw, for
    /// example `QuotaExceededError` when the store is full or `SecurityError`
    /// when storage is disabled. Holds the exception's name.
    #[error("local storage refused the operation: {kind}")]
    Refused {
        /// The exception's name.
        kind: String,
    },
    /// No reply arrived within [`STORAGE_REPLY_TIMEOUT`]. The script may never
    /// have been dispatched, or may have run and its reply been lost: the
    /// operation may or may not have taken effect.
    #[error("local storage gave no reply in time")]
    NoReply,
}

/// What a conditional write found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareAndSet {
    /// The stored text was what the caller expected, and the new text is now
    /// stored.
    Written,
    /// The stored text was not what the caller expected, so nothing was
    /// written: someone else changed it.
    Changed,
}

/// The text a conditional write expects to find, as the caller knows it.
///
/// Usually one text, or none for a key that is absent. After a write whose
/// outcome is unknown (see [`StorageError::NoReply`]) there are two: the last
/// text known to be stored, and the one that write tried to store, which may
/// or may not have landed. The write goes ahead over either.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Expected<'a> {
    /// The text last known to be stored; `None` for a key known to be absent.
    pub confirmed: Option<&'a str>,
    /// The text of a write that may have landed; `None` when there is none.
    /// Not "absent": an attempted write always had a text.
    pub attempted: Option<&'a str>,
}

impl<'a> From<Option<&'a str>> for Expected<'a> {
    fn from(confirmed: Option<&'a str>) -> Self {
        Self {
            confirmed,
            attempted: None,
        }
    }
}

/// A key-value text store: the boundary between [`LocalStore`] and the
/// platform's `localStorage`.
pub trait StorageBackend {
    /// Reads the raw text stored under `key`; `Ok(None)` when it is absent.
    async fn get(&self, key: &str) -> Result<Option<String>, StorageError>;

    /// Writes `value` under `key`, replacing any previous value.
    ///
    /// The result says whether the write took: a full or disabled store is an
    /// error here, so a caller never mistakes a lost write for a saved one.
    async fn set(&self, key: &str, value: String) -> Result<(), StorageError>;

    /// Writes `value` under `key` only if the text stored there is one of the
    /// `expected` texts (see [`Expected`]).
    ///
    /// `Written` does not prove that an expected text was found, or that this
    /// call wrote anything: it is also the answer when the key already holds
    /// `value` exactly, with no write made. That is what makes a retry of a
    /// write whose reply was lost succeed. A key holding anything else is
    /// `Changed`.
    ///
    /// The check and the write are one step within this tab. Across tabs they
    /// are not atomic: `localStorage` has no lock between tabs (the HTML
    /// specification dropped its storage mutex, and Chromium caches each
    /// renderer's storage area), so a write by another tab can still land
    /// between this tab's check and its write, or not have reached this tab's
    /// process yet. What the check does is narrow the window in which a stale
    /// copy overwrites another tab's write to the time a write takes to reach
    /// the other tab's process.
    ///
    /// Inside that window two tabs can both pass the check before either
    /// write reaches the other: each writes, the later write replaces the
    /// earlier tab's text in storage, and the earlier tab's changes survive
    /// only in its own memory. That tab learns of it from the `storage` event
    /// for the other tab's write, which makes it stop saving. Nothing here
    /// can see the loss sooner: reading the key back returns this tab's own
    /// renderer's copy, which still holds what it just wrote.
    async fn compare_and_set(
        &self,
        key: &str,
        expected: Expected<'_>,
        value: String,
    ) -> Result<CompareAndSet, StorageError>;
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
///
/// Reading can throw (`SecurityError` when storage is disabled), so the script
/// is [`guarded`].
fn get_script(key: &str) -> String {
    guarded(&ok_reply(&format!(
        "localStorage.getItem({})",
        js_string(key)
    )))
}

/// Builds the script that stores `value` under `key`.
///
/// `setItem` throws when the quota is exceeded or storage is disabled, so the
/// script is [`guarded`]: the exception comes back as a refusal and the script
/// still resolves.
fn set_script(key: &str, value: &str) -> String {
    guarded(&format!(
        "localStorage.setItem({}, {});\n{}",
        js_string(key),
        js_string(value),
        ok_reply("null"),
    ))
}

/// What the conditional-write script returns when it did not write.
const CHANGED_REPLY: &str = "changed";

/// What the conditional-write script returns when it wrote.
const WRITTEN_REPLY: &str = "written";

/// Builds the script that stores `value` under `key` only if `key` holds one
/// of the `expected` texts now, or already holds `value`.
///
/// The read, the comparison and the write are one synchronous script, so
/// nothing in this tab can fall between them. Another tab can: `localStorage`
/// is not atomic across tabs, and the check narrows the window for losing
/// that race to the time a write takes to reach the other tab's process (see
/// [`StorageBackend::compare_and_set`]). No stored value is `null` in
/// JavaScript, which is what an absent confirmed text is compared with.
///
/// With an attempted text too, both are compared in this one script, so the
/// choice between them cannot be overtaken either.
///
/// A key that already holds `value` is a write that has landed: the reply of an
/// earlier attempt may have been lost, or timed out after the write took
/// effect. Answering [`WRITTEN_REPLY`] there makes the call idempotent, so a
/// retry of the same value succeeds instead of reporting a conflict with
/// itself. That reply is therefore not proof that an expected text was found,
/// or that this call wrote. Its ok reply carries [`CHANGED_REPLY`] or
/// [`WRITTEN_REPLY`] and nothing else; an exception from `setItem` comes back
/// as a refusal, as for [`set_script`].
fn compare_and_set_script<'a>(key: &str, expected: impl Into<Expected<'a>>, value: &str) -> String {
    let expected = expected.into();
    let key = js_string(key);
    let confirmed = expected
        .confirmed
        .map_or_else(|| "null".to_owned(), js_string);
    let differs = expected.attempted.map_or_else(
        || format!("current !== {confirmed}"),
        |attempted| {
            format!(
                "current !== {confirmed} && current !== {}",
                js_string(attempted)
            )
        },
    );
    let value = js_string(value);
    let changed = ok_reply(&js_string(CHANGED_REPLY));
    let written = ok_reply(&js_string(WRITTEN_REPLY));
    guarded(&format!(
        "const current = localStorage.getItem({key});\n\
         if (current === {value}) {{\n  \
           {written}\n\
         }}\n\
         if ({differs}) {{\n  \
           {changed}\n\
         }}\n\
         localStorage.setItem({key}, {value});\n\
         {written}"
    ))
}

/// Reads the reply of [`compare_and_set_script`].
fn parse_compare_reply(reply: &str) -> Result<CompareAndSet, StorageError> {
    match reply {
        WRITTEN_REPLY => Ok(CompareAndSet::Written),
        CHANGED_REPLY => Ok(CompareAndSet::Changed),
        other => Err(StorageError::Reply(other.to_owned())),
    }
}

/// The result of a guarded storage script: its value, or the refusal as a
/// matchable [`StorageError::Refused`].
fn storage_result<T>(reply: Reply<T>) -> Result<T, StorageError> {
    match reply {
        Reply::Ok { value } => Ok(value),
        Reply::Refused { kind } => Err(StorageError::Refused { kind }),
    }
}

/// The production backend: `localStorage`, reached through `document::eval`.
///
/// An exception in a script, such as the quota being exceeded or storage
/// being disabled, is caught in the script and comes back as
/// [`StorageError::Refused`]. A failure of the evaluator itself comes back as
/// [`StorageError::Script`].
#[derive(Debug, Clone, Copy, Default)]
pub struct EvalStorage;

impl StorageBackend for EvalStorage {
    #[expect(
        clippy::future_not_send,
        reason = "Dioxus runs futures on a single-threaded executor and `document::eval`'s \
                  future is not `Send` on wasm32"
    )]
    async fn get(&self, key: &str) -> Result<Option<String>, StorageError> {
        let reply = document::eval(&get_script(key))
            .join::<Reply<Option<String>>>()
            .await
            .map_err(|error| StorageError::Script(error.to_string()))?;
        storage_result(reply)
    }

    #[expect(
        clippy::future_not_send,
        reason = "Dioxus runs futures on a single-threaded executor and `document::eval`'s \
                  future is not `Send` on wasm32"
    )]
    async fn set(&self, key: &str, value: String) -> Result<(), StorageError> {
        let reply = document::eval(&set_script(key, &value))
            .join::<Reply<()>>()
            .await
            .map_err(|error| StorageError::Script(error.to_string()))?;
        storage_result(reply)
    }

    #[expect(
        clippy::future_not_send,
        reason = "Dioxus runs futures on a single-threaded executor and `document::eval`'s \
                  future is not `Send` on wasm32"
    )]
    async fn compare_and_set(
        &self,
        key: &str,
        expected: Expected<'_>,
        value: String,
    ) -> Result<CompareAndSet, StorageError> {
        let reply = document::eval(&compare_and_set_script(key, expected, &value))
            .join::<Reply<String>>()
            .await
            .map_err(|error| StorageError::Script(error.to_string()))?;
        parse_compare_reply(&storage_result(reply)?)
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

/// What reading a stored value found, with the exact text it was read from.
///
/// The text is what a later [`LocalStore::compare_and_save`] expects to still
/// be stored, byte for byte, so it is kept as read and not re-encoded from the
/// value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedText<T> {
    /// What the text decoded to.
    pub outcome: LoadOutcome<T>,
    /// The stored text, or `None` when nothing is stored or the store could
    /// not be read.
    pub text: Option<String>,
}

/// Why a value could not be saved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SaveError {
    /// The value could not be encoded as JSON. Holds the encoder's message.
    #[error("could not encode {key} for local storage: {message}")]
    Encode {
        /// The full storage key.
        key: String,
        /// The encoder's error message.
        message: String,
    },
    /// The store refused the write ([`StorageError::Refused`]): the script
    /// caught an exception, and its only call that can write is the one that
    /// threw, so nothing was written. This is the only error that proves it.
    #[error(transparent)]
    Storage(StorageError),
    /// Whether the write took effect is unknown: no reply came in time, or the
    /// evaluator failed, or the reply could not be read, any of which can
    /// happen after the script ran and wrote. The write may have landed. Holds
    /// the text that was sent.
    #[error("the outcome of a write of {attempted:?} to local storage is unknown")]
    NoReply {
        /// The text the write tried to store.
        attempted: String,
    },
}

/// What a conditional save did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConditionalSave {
    /// The value was written. Holds the text now stored.
    Written(String),
    /// The stored text was not the expected one, so nothing was written.
    Changed,
}

/// Why a value that was meant to be saved is not: the part of a [`SaveError`]
/// the user is told about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveFailure {
    /// The store refused the write: full, disabled or unreachable.
    Storage,
    /// The value could not be encoded.
    Encoding,
}

impl SaveFailure {
    /// Why the save failed, as a phrase that ends a sentence.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Storage => "storage is full or unavailable",
            Self::Encoding => "the data could not be encoded",
        }
    }

    /// The notice for `subject`, such as `"Recent solves"`.
    #[must_use]
    pub fn notice(self, subject: &str) -> String {
        format!("{subject} are not saved: {}.", self.reason())
    }
}

impl From<&SaveError> for SaveFailure {
    fn from(error: &SaveError) -> Self {
        match error {
            SaveError::Encode { .. } => Self::Encoding,
            SaveError::Storage(_) | SaveError::NoReply { .. } => Self::Storage,
        }
    }
}

/// The label of the button that asks for one more attempt at a failed save.
pub const RETRY_SAVE_LABEL: &str = "Retry saving";

/// Where saving a value to storage stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveStatus {
    /// No write is in flight and none has failed: storage holds what the app
    /// last asked it to hold, or nothing needs saving. It is also what a log
    /// that stopped saving is left at, for a reason of its own: whatever
    /// governs from then on, such as a read-only phase, says why nothing more
    /// is written.
    Saved,
    /// A write is in flight. Changes made meanwhile are saved after it, in
    /// order.
    Saving,
    /// The last write did not take. The changes are kept in memory, and storage
    /// still holds the last text it confirmed. Nothing retries by itself: the
    /// next change makes one new attempt, and so does a retry by the user.
    Unsaved(SaveFailure),
    /// A write is in flight after a failed one, so the notice about the
    /// failure stays up, with its retry control mounted but inactive, until
    /// the write ends: in [`SaveStatus::Saved`] if it took, back in
    /// [`SaveStatus::Unsaved`] if it did not. Holds the failure being retried.
    Retrying(SaveFailure),
}

impl SaveStatus {
    /// The failure a notice should be showing: the last save's, or while it
    /// is being retried, the one being retried.
    #[must_use]
    pub const fn failure(self) -> Option<SaveFailure> {
        match self {
            Self::Unsaved(failure) | Self::Retrying(failure) => Some(failure),
            Self::Saved | Self::Saving => None,
        }
    }
}

/// What to do with a request to save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveRequest {
    /// Start a write now.
    Begin,
    /// A write is in flight; it will look again for changes when it ends, so
    /// this request needs nothing of its own.
    Coalesce,
}

/// What a request to save does when the status is `status`.
///
/// Writes never overlap: an overlap could land out of order, and a later
/// conditional write would compare against text that is not the last one
/// confirmed.
#[must_use]
pub const fn save_request(status: SaveStatus) -> SaveRequest {
    match status {
        SaveStatus::Saving | SaveStatus::Retrying(_) => SaveRequest::Coalesce,
        SaveStatus::Saved | SaveStatus::Unsaved(_) => SaveRequest::Begin,
    }
}

/// The status while a write that begins at `status` is in flight.
///
/// A write that follows a failure keeps its notice, as
/// [`SaveStatus::Retrying`], instead of dropping it for the moment the write
/// takes: a control the user is using must not vanish under them.
#[must_use]
pub const fn status_while_saving(status: SaveStatus) -> SaveStatus {
    match status {
        SaveStatus::Unsaved(failure) | SaveStatus::Retrying(failure) => {
            SaveStatus::Retrying(failure)
        }
        SaveStatus::Saved | SaveStatus::Saving => SaveStatus::Saving,
    }
}

/// The status when a look at what to save finds nothing to save.
///
/// A failure is cleared: the change that could not be written has since been
/// undone, so storage already holds what the app holds and a notice about it
/// would be stale. A write in flight is left alone, as its loop settles the
/// status itself.
#[must_use]
pub const fn status_when_nothing_to_save(status: SaveStatus) -> SaveStatus {
    match status {
        SaveStatus::Unsaved(_) => SaveStatus::Saved,
        SaveStatus::Saved | SaveStatus::Saving | SaveStatus::Retrying(_) => status,
    }
}

/// Applies [`status_when_nothing_to_save`] to `status`, writing only if it
/// differs.
///
/// The status is read with `peek`, so an effect that calls this does not
/// subscribe to it: a write to the status would otherwise rerun the effect.
pub fn clear_stale_failure(mut status: Signal<SaveStatus>) {
    let now = *status.peek();
    let next = status_when_nothing_to_save(now);
    if next != now {
        status.set(next);
    }
}

/// Applies [`save_request`] to `status`: marks it as saving (see
/// [`status_while_saving`]) if a write may begin.
pub fn begin_save(mut status: Signal<SaveStatus>) -> SaveRequest {
    let now = *status.peek();
    let request = save_request(now);
    if request == SaveRequest::Begin {
        status.set(status_while_saving(now));
    }
    request
}

/// What a save loop does after a refused write of `failed`, given what is
/// pending now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterFailure {
    /// Nothing is pending: the change was undone while the write was out, so
    /// storage already holds what the app holds.
    Settled,
    /// The same snapshot is still pending. It is not retried by the loop; the
    /// caller's retry, or its next change, makes the next attempt.
    GiveUp,
    /// A different snapshot is pending, which came in behind the one that
    /// failed and was never attempted. It gets one attempt of its own.
    AttemptNewer,
}

/// Decides what follows a refused write of `failed`, with `pending` read again
/// afterwards against the baseline storage last confirmed.
///
/// A snapshot is never attempted twice in a row by the loop, so the number of
/// attempts is bounded by the number of changes the user makes.
#[must_use]
pub fn after_failed_write<T: PartialEq>(failed: &T, pending: Option<&T>) -> AfterFailure {
    match pending {
        None => AfterFailure::Settled,
        Some(now) if now == failed => AfterFailure::GiveUp,
        Some(_) => AfterFailure::AttemptNewer,
    }
}

/// Saves a plain value, one write at a time, until nothing is left to save.
///
/// `pending` returns what storage should hold now, or `None` when it already
/// does. `saved` is told each value that storage confirmed, so the caller's
/// baseline moves only for a write that took. After a confirmed write the
/// loop asks `pending` again, which is where changes made during the write are
/// coalesced into the next one.
///
/// After a refused write the loop asks `pending` again too, against the
/// baseline storage last confirmed: if the change was undone meanwhile the
/// status is [`SaveStatus::Saved`]; if a different value has come in behind
/// the one that failed it gets one attempt; if the same value is still pending
/// the status is [`SaveStatus::Unsaved`] and the loop ends, without retrying
/// it. See [`after_failed_write`].
///
/// A write that got no reply (see [`SaveError::NoReply`]) is not a refusal: it
/// may have landed. `unconfirmed` is told the value that was sent, and the
/// caller must then treat storage as possibly holding it: its `pending` must
/// return the current value even when it equals the last confirmed one, so the
/// loop writes it back, and the status reaches [`SaveStatus::Saved`] only after
/// a write is confirmed.
#[expect(
    clippy::future_not_send,
    reason = "Dioxus runs futures on a single-threaded executor and `document::eval`'s \
              future is not `Send` on wasm32"
)]
async fn save_until_settled<B, T>(
    store: LocalStore<B>,
    name: &'static str,
    mut status: Signal<SaveStatus>,
    pending: impl Fn() -> Option<T>,
    saved: impl Fn(T),
    unconfirmed: impl Fn(&T),
) where
    B: StorageBackend + Clone,
    T: Serialize + PartialEq,
{
    let mut failed: Option<(T, SaveFailure)> = None;
    loop {
        let wanted = pending();
        if let Some((last, failure)) = &failed {
            match after_failed_write(last, wanted.as_ref()) {
                AfterFailure::Settled => {
                    status.set(SaveStatus::Saved);
                    return;
                }
                AfterFailure::GiveUp => {
                    status.set(SaveStatus::Unsaved(*failure));
                    return;
                }
                // The notice stays up while the newer value is tried, as it
                // would for a retry the user asked for.
                AfterFailure::AttemptNewer => status.set(SaveStatus::Retrying(*failure)),
            }
        }
        let Some(value) = wanted else {
            status.set(SaveStatus::Saved);
            return;
        };
        match store.save(name, &value).await {
            Ok(()) => {
                failed = None;
                saved(value);
            }
            Err(error) => {
                warn!("could not save {name} to local storage: {error}");
                if matches!(error, SaveError::NoReply { .. }) {
                    unconfirmed(&value);
                }
                failed = Some((value, SaveFailure::from(&error)));
            }
        }
    }
}

/// Requests a save of a plain value under `name` and runs it in the
/// background, unless a write is already in flight.
///
/// See [`save_until_settled`] for `pending` and `saved`. A request made while
/// a write is in flight needs nothing more: that write's loop picks the change
/// up.
pub fn save_in_background<B, T>(
    store: &LocalStore<B>,
    name: &'static str,
    status: Signal<SaveStatus>,
    pending: impl Fn() -> Option<T> + 'static,
    saved: impl Fn(T) + 'static,
    unconfirmed: impl Fn(&T) + 'static,
) where
    B: StorageBackend + Clone + 'static,
    T: Serialize + PartialEq + 'static,
{
    if begin_save(status) == SaveRequest::Begin {
        spawn(save_until_settled(
            store.clone(),
            name,
            status,
            pending,
            saved,
            unconfirmed,
        ));
    }
}

/// The save error for a storage error of a write of `sent`.
///
/// Only a refusal proves that nothing was written: the script catches the
/// exception, and the one call in it that writes is the call that threw. Every
/// other error can follow a write that ran, so each leaves the outcome unknown
/// and says what was sent:
///
/// - `NoReply`: the reply never came.
/// - `Script`: the evaluator failed to run the script or to bring its reply
///   back, including a lost connection (`EvalError::Communication`) or a reply
///   that could not be decoded (`EvalError::Serialization`), both after the
///   script ran. The message does not say which, so even a failure to start
///   the script, which wrote nothing, is treated as unknown: the cost is one
///   write-back, never a lost write.
/// - `Reply`: the script ran and answered something that is not one of its two
///   replies.
fn save_error_for(error: StorageError, sent: String) -> SaveError {
    match error {
        StorageError::Refused { .. } => SaveError::Storage(error),
        StorageError::NoReply | StorageError::Script(_) | StorageError::Reply(_) => {
            SaveError::NoReply { attempted: sent }
        }
    }
}

/// Encodes `value` as the JSON text stored under `key`.
fn encode<T: Serialize>(key: &str, value: &T) -> Result<String, SaveError> {
    serde_json::to_string(value).map_err(|error| SaveError::Encode {
        key: key.to_owned(),
        message: error.to_string(),
    })
}

/// Where the time of a reply timeout comes from.
///
/// The app's is a real timer; a test puts in one it fires itself, so no test
/// waits on the clock.
pub trait ReplyTimer: Debug {
    /// A future that completes once `limit` has passed.
    fn delay(&self, limit: Duration) -> Pin<Box<dyn Future<Output = ()>>>;
}

/// The app's timer: [`futures_timer::Delay`], a helper thread on desktop and
/// the browser's timer on wasm32.
#[derive(Debug)]
struct RealTimer;

impl ReplyTimer for RealTimer {
    fn delay(&self, limit: Duration) -> Pin<Box<dyn Future<Output = ()>>> {
        Box::pin(Delay::new(limit))
    }
}

/// The one real timer every store uses unless a test says otherwise.
static REAL_TIMER: RealTimer = RealTimer;

/// Waits for `reply`, but no longer than `limit` by `timer`, whichever comes
/// first.
///
/// The timer runs on Rust's side, so it fires whether or not the script behind
/// `reply` was ever dispatched. If it fires first the answer is
/// [`StorageError::NoReply`] and `reply` is dropped.
///
/// Dropping the reply does not cancel the script on the other side. On
/// desktop, the renderer keeps a registered slot for the reply of a script it
/// never answered, and for one it answers after the future is gone, until the
/// renderer drops it; a timed-out call leaves one such slot behind. The number
/// of them is bounded by the number of attempts, and attempts are made only
/// when the user changes something or presses Retry, never by themselves.
#[expect(
    clippy::future_not_send,
    reason = "Dioxus runs futures on a single-threaded executor and `document::eval`'s \
              future is not `Send` on wasm32"
)]
async fn within<T>(
    timer: &dyn ReplyTimer,
    limit: Duration,
    reply: impl Future<Output = Result<T, StorageError>>,
) -> Result<T, StorageError> {
    let mut reply = pin!(reply);
    let mut delay = timer.delay(limit);
    std::future::poll_fn(move |context| {
        if let Poll::Ready(result) = reply.as_mut().poll(context) {
            return Poll::Ready(result);
        }
        match delay.as_mut().poll(context) {
            Poll::Ready(()) => Poll::Ready(Err(StorageError::NoReply)),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

/// Persists serde values under namespaced keys in a [`StorageBackend`].
///
/// Every call to the backend is bounded by a reply timeout, so a backend that
/// never answers ends the call in [`StorageError::NoReply`] and not never.
#[derive(Debug, Clone, Copy)]
pub struct LocalStore<B: StorageBackend = EvalStorage> {
    /// Where the JSON text is actually kept.
    backend: B,
    /// What a reply is timed by.
    timer: &'static dyn ReplyTimer,
}

impl<B: StorageBackend + Default> Default for LocalStore<B> {
    fn default() -> Self {
        Self::new(B::default())
    }
}

impl<B: StorageBackend> LocalStore<B> {
    /// Creates a store over `backend`.
    pub const fn new(backend: B) -> Self {
        Self {
            backend,
            timer: &REAL_TIMER,
        }
    }

    /// The same store timing replies by `timer`, which a test fires itself.
    #[cfg(test)]
    #[must_use]
    pub const fn with_reply_timer(mut self, timer: &'static dyn ReplyTimer) -> Self {
        self.timer = timer;
        self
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
        self.load_with_text(name).await.outcome
    }

    /// Loads the value saved under `name` like [`LocalStore::load_checked`],
    /// and keeps the exact text it was read from.
    #[expect(
        clippy::future_not_send,
        reason = "Dioxus runs futures on a single-threaded executor and `document::eval`'s \
                  future is not `Send` on wasm32"
    )]
    pub async fn load_with_text<T: DeserializeOwned>(&self, name: &str) -> LoadedText<T> {
        let key = storage_key(name);
        match within(self.timer, STORAGE_REPLY_TIMEOUT, self.backend.get(&key)).await {
            Ok(Some(raw)) => LoadedText {
                outcome: decode(&key, &raw).map_or(LoadOutcome::Unreadable, LoadOutcome::Loaded),
                text: Some(raw),
            },
            Ok(None) => LoadedText {
                outcome: LoadOutcome::Absent,
                text: None,
            },
            Err(error) => {
                warn!("could not read {key} from local storage: {error}");
                LoadedText {
                    outcome: LoadOutcome::Unreadable,
                    text: None,
                }
            }
        }
    }

    /// Saves `value` under `name` as JSON text, replacing any previous value.
    ///
    /// # Errors
    ///
    /// [`SaveError::Encode`] if the value cannot be encoded, and
    /// [`SaveError::Storage`] if the store refused the write. Both guarantee
    /// that nothing was written: storage is as it was.
    ///
    /// [`SaveError::NoReply`] guarantees nothing. No reply came in time, or the
    /// evaluator failed, or the reply could not be read, so the write may have
    /// landed; the error carries the text that was sent, so the caller can
    /// treat storage as holding either the old text or that one until a write
    /// is confirmed.
    #[expect(
        clippy::future_not_send,
        reason = "Dioxus runs futures on a single-threaded executor and `document::eval`'s \
                  future is not `Send` on wasm32"
    )]
    pub async fn save<T: Serialize>(&self, name: &str, value: &T) -> Result<(), SaveError> {
        let key = storage_key(name);
        let json = encode(&key, value)?;
        let sent = json.clone();
        within(
            self.timer,
            STORAGE_REPLY_TIMEOUT,
            self.backend.set(&key, json),
        )
        .await
        .map_err(|error| save_error_for(error, sent))
    }

    /// Saves `value` under `name` only if the text stored there is still one
    /// of the `expected` texts (`None` for nothing stored), in one step.
    ///
    /// [`ConditionalSave::Written`] does not prove that an expected text was
    /// found, or that this call wrote anything: it is also what comes back when
    /// storage already holds the new text exactly, with no write made. A caller
    /// that sends the same value again after an unknown outcome therefore gets
    /// `Written`, not a conflict with itself. Storage holding anything else is
    /// [`ConditionalSave::Changed`], and nothing is written.
    ///
    /// # Errors
    ///
    /// The same as [`LocalStore::save`], with the same guarantees. A store that
    /// has changed is not an error: it is [`ConditionalSave::Changed`].
    #[expect(
        clippy::future_not_send,
        reason = "Dioxus runs futures on a single-threaded executor and `document::eval`'s \
                  future is not `Send` on wasm32"
    )]
    pub async fn compare_and_save<T: Serialize>(
        &self,
        name: &str,
        expected: impl Into<Expected<'_>>,
        value: &T,
    ) -> Result<ConditionalSave, SaveError> {
        let key = storage_key(name);
        let json = encode(&key, value)?;
        let outcome = within(
            self.timer,
            STORAGE_REPLY_TIMEOUT,
            self.backend
                .compare_and_set(&key, expected.into(), json.clone()),
        )
        .await
        .map_err(|error| save_error_for(error, json.clone()))?;
        Ok(match outcome {
            CompareAndSet::Written => ConditionalSave::Written(json),
            CompareAndSet::Changed => ConditionalSave::Changed,
        })
    }
}

/// Test support: how the writes of an in-memory backend behave.
#[cfg(test)]
pub mod testing {
    use std::collections::HashMap;
    use std::future::Future;
    use std::sync::{Arc, Mutex};
    use std::task::{Poll, Waker};

    use std::pin::Pin;
    use std::time::Duration;

    use super::{CompareAndSet, Expected, ReplyTimer, StorageError};

    /// What one delay of a [`ManualTimer`] is waiting for.
    #[derive(Default)]
    struct DelayState {
        elapsed: bool,
        waker: Option<Waker>,
    }

    /// A reply timer that a test fires itself: no delay it hands out ends until
    /// [`ManualTimer::fire`], so a test never waits on the clock.
    #[derive(Debug, Default)]
    pub struct ManualTimer {
        delays: Mutex<Vec<Arc<Mutex<DelayState>>>>,
        limits: Mutex<Vec<Duration>>,
    }

    impl std::fmt::Debug for DelayState {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter
                .debug_struct("DelayState")
                .field("elapsed", &self.elapsed)
                .finish_non_exhaustive()
        }
    }

    impl ManualTimer {
        /// A timer that lives for the rest of the process, as a store's timer
        /// must. A test makes one for itself.
        pub fn leaked() -> &'static Self {
            Box::leak(Box::default())
        }

        /// Ends every delay handed out so far, and wakes whoever waits on it.
        pub fn fire(&self) {
            for delay in self.delays.lock().unwrap().iter() {
                let mut delay = delay.lock().unwrap();
                delay.elapsed = true;
                if let Some(waker) = delay.waker.take() {
                    waker.wake();
                }
            }
        }

        /// The limit of every delay asked for, in order.
        pub fn limits(&self) -> Vec<Duration> {
            self.limits.lock().unwrap().clone()
        }
    }

    impl ReplyTimer for ManualTimer {
        fn delay(&self, limit: Duration) -> Pin<Box<dyn Future<Output = ()>>> {
            let state = Arc::new(Mutex::new(DelayState::default()));
            self.delays.lock().unwrap().push(Arc::clone(&state));
            self.limits.lock().unwrap().push(limit);
            Box::pin(std::future::poll_fn(move |context| {
                let mut state = state.lock().unwrap();
                if state.elapsed {
                    Poll::Ready(())
                } else {
                    state.waker = Some(context.waker().clone());
                    Poll::Pending
                }
            }))
        }
    }

    /// The entries of an in-memory backend, by full key.
    pub type Entries = Arc<Mutex<HashMap<String, String>>>;

    /// What a write does once it is polled.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum WriteMode {
        /// It takes effect and succeeds.
        Succeed,
        /// It changes nothing and fails, as with a full store.
        Fail,
        /// It stays pending until the mode changes.
        Hold,
        /// The next write to complete fails, and writes are held after it.
        FailThenHold,
        /// It takes effect, but its reply never arrives: the write lands and
        /// the caller waits.
        LoseReply,
        /// It takes effect, and the evaluator then fails to bring the reply
        /// back: the caller gets a script error.
        LandThenScriptError,
        /// It takes effect, and the reply is not one the script gives.
        LandThenReplyError,
    }

    /// The refusal of a full store.
    fn refused() -> StorageError {
        StorageError::Refused {
            kind: "QuotaExceededError".to_owned(),
        }
    }

    /// Uses up one of the failures promised by [`Writes::fail_next`], if any
    /// is left.
    fn take_failure(state: &Mutex<State>) -> bool {
        let mut state = state.lock().unwrap();
        let failing = state.failures_left > 0;
        state.failures_left = state.failures_left.saturating_sub(1);
        failing
    }

    /// What must hold for a write to take effect.
    enum Condition {
        /// Nothing: a plain write.
        Always,
        /// The key must hold exactly the confirmed text (`None` for no value),
        /// or the attempted one if there is one.
        StoredIs {
            confirmed: Option<String>,
            attempted: Option<String>,
        },
    }

    struct State {
        mode: WriteMode,
        waker: Option<Waker>,
        attempts: usize,
        /// The text of every write that took effect, in order.
        applied: Vec<String>,
        /// The text of every write that was started, in order, whether or not
        /// it took effect.
        attempted: Vec<String>,
        /// How many more writes fail before writes succeed again.
        failures_left: usize,
    }

    /// The write behaviour of an in-memory backend, shared by its clones.
    ///
    /// Counts every write that was started, so a test can tell a retry that
    /// should not happen from one that did. The state is `Arc<Mutex<..>>`
    /// only so the futures stay `Send` and `clippy::future_not_send` stays
    /// quiet without a suppression.
    #[derive(Clone)]
    pub struct Writes(Arc<Mutex<State>>);

    impl Default for Writes {
        fn default() -> Self {
            Self(Arc::new(Mutex::new(State {
                mode: WriteMode::Succeed,
                waker: None,
                attempts: 0,
                applied: Vec::new(),
                attempted: Vec::new(),
                failures_left: 0,
            })))
        }
    }

    impl Writes {
        /// Changes what writes do, waking a held one.
        pub fn set_mode(&self, mode: WriteMode) {
            let mut state = self.0.lock().unwrap();
            state.mode = mode;
            if let Some(waker) = state.waker.take() {
                waker.wake();
            }
        }

        /// Makes the next `count` writes that complete fail, then lets writes
        /// succeed again.
        pub fn fail_next(&self, count: usize) {
            self.0.lock().unwrap().failures_left = count;
        }

        /// The text of every write that was started, in order.
        pub fn attempted(&self) -> Vec<String> {
            self.0.lock().unwrap().attempted.clone()
        }

        /// How many writes were started, however they ended.
        pub fn attempts(&self) -> usize {
            self.0.lock().unwrap().attempts
        }

        /// The text of every write that took effect, in the order it did.
        pub fn applied(&self) -> Vec<String> {
            self.0.lock().unwrap().applied.clone()
        }

        /// A write of `value` under `key`.
        pub fn set(
            &self,
            entries: &Entries,
            key: &str,
            value: String,
        ) -> impl Future<Output = Result<(), StorageError>> + use<> {
            let write = self.write(entries, key, &Condition::Always, value);
            async move { write.await.map(|_| ()) }
        }

        /// A conditional write of `value` under `key`, expecting `expected`.
        pub fn compare_and_set(
            &self,
            entries: &Entries,
            key: &str,
            expected: Expected<'_>,
            value: String,
        ) -> impl Future<Output = Result<CompareAndSet, StorageError>> + use<> {
            self.write(
                entries,
                key,
                &Condition::StoredIs {
                    confirmed: expected.confirmed.map(str::to_owned),
                    attempted: expected.attempted.map(str::to_owned),
                },
                value,
            )
        }

        fn write(
            &self,
            entries: &Entries,
            key: &str,
            condition: &Condition,
            value: String,
        ) -> impl Future<Output = Result<CompareAndSet, StorageError>> + use<> {
            {
                let mut state = self.0.lock().unwrap();
                state.attempts += 1;
                state.attempted.push(value.clone());
            }
            let state = Arc::clone(&self.0);
            let entries = Arc::clone(entries);
            let key = key.to_owned();
            let expected = match condition {
                Condition::Always => None,
                Condition::StoredIs {
                    confirmed,
                    attempted,
                } => Some((confirmed.clone(), attempted.clone())),
            };
            // Set once a write has landed with its reply lost: such a future is
            // never ready, however often it is polled again.
            let mut landed = false;
            std::future::poll_fn(move |context| {
                if landed {
                    return Poll::Pending;
                }
                let mode = state.lock().unwrap().mode;
                if mode == WriteMode::Hold {
                    state.lock().unwrap().waker = Some(context.waker().clone());
                    return Poll::Pending;
                }
                match attempt(&state, &entries, &key, expected.as_ref(), &value, mode) {
                    Attempt::Replied(result) => Poll::Ready(result),
                    Attempt::Landed => {
                        landed = true;
                        Poll::Pending
                    }
                }
            })
        }
    }

    /// What one attempt at a write came to.
    enum Attempt {
        /// The caller gets this reply.
        Replied(Result<CompareAndSet, StorageError>),
        /// The write took effect and the reply is lost.
        Landed,
    }

    /// Makes the write of `value` under `key` happen, or not, in `mode`.
    ///
    /// As the script does: the comparison comes first, so a write that would
    /// not be attempted is never refused, and a key that already holds the
    /// value answers `written` with no write.
    fn attempt(
        state: &Mutex<State>,
        entries: &Entries,
        key: &str,
        expected: Option<&(Option<String>, Option<String>)>,
        value: &str,
        mode: WriteMode,
    ) -> Attempt {
        let stored = entries.lock().unwrap().get(key).cloned();
        if stored.as_deref() == Some(value) {
            return Attempt::Replied(Ok(CompareAndSet::Written));
        }
        if expected.is_some_and(|(confirmed, attempted)| {
            stored != *confirmed && (attempted.is_none() || stored != *attempted)
        }) {
            return Attempt::Replied(Ok(CompareAndSet::Changed));
        }
        let refused_now = match mode {
            WriteMode::Fail => true,
            WriteMode::FailThenHold => {
                state.lock().unwrap().mode = WriteMode::Hold;
                true
            }
            WriteMode::Succeed
            | WriteMode::LoseReply
            | WriteMode::LandThenScriptError
            | WriteMode::LandThenReplyError => take_failure(state),
            WriteMode::Hold => unreachable!("held writes never reach an attempt"),
        };
        if refused_now {
            return Attempt::Replied(Err(refused()));
        }
        state.lock().unwrap().applied.push(value.to_owned());
        entries
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_owned());
        match mode {
            WriteMode::LoseReply => Attempt::Landed,
            WriteMode::LandThenScriptError => Attempt::Replied(Err(StorageError::Script(
                "the connection to the page was lost".to_owned(),
            ))),
            WriteMode::LandThenReplyError => {
                Attempt::Replied(Err(StorageError::Reply("surprise".to_owned())))
            }
            WriteMode::Succeed | WriteMode::Fail | WriteMode::FailThenHold | WriteMode::Hold => {
                Attempt::Replied(Ok(CompareAndSet::Written))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use std::collections::HashMap;

    use super::testing::{Entries, ManualTimer, WriteMode, Writes};
    use super::*;
    use crate::eval_reply::testing::assert_guarded;
    use crate::theme::{Accent, Flavor, ThemeSettings};

    /// Whether a [`MemoryStorage`] reads succeed.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Failure {
        /// Reads return what was stored.
        Never,
        /// Every read fails, as with disabled storage.
        OnRead,
    }

    /// An in-memory backend whose reads are always ready.
    struct MemoryStorage {
        /// Raw text by full key.
        entries: Entries,
        /// Whether reads fail.
        failure: Failure,
        /// How writes behave, and how many were made.
        writes: Writes,
    }

    impl MemoryStorage {
        fn new(failure: Failure) -> Self {
            Self {
                entries: Entries::default(),
                failure,
                writes: Writes::default(),
            }
        }

        fn with_entry(key: &str, raw: &str) -> Self {
            let storage = Self::new(Failure::Never);
            storage
                .entries
                .lock()
                .unwrap()
                .insert(key.to_owned(), raw.to_owned());
            storage
        }

        fn stored(&self, key: &str) -> Option<String> {
            self.entries.lock().unwrap().get(key).cloned()
        }
    }

    impl StorageBackend for MemoryStorage {
        fn get(&self, key: &str) -> impl Future<Output = Result<Option<String>, StorageError>> {
            std::future::ready(match self.failure {
                Failure::OnRead => Err(StorageError::Script("storage disabled".to_owned())),
                Failure::Never => Ok(self.entries.lock().unwrap().get(key).cloned()),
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
        ready(store.save("theme", &sample_theme())).unwrap();

        let entries = store.backend.entries.lock().unwrap();
        assert!(entries.contains_key("cubeccino.v1.theme"));
        assert!(!entries.contains_key("theme"));
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn save_stores_the_value_as_json_text() {
        let store = LocalStore::new(MemoryStorage::new(Failure::Never));
        ready(store.save("theme", &sample_theme())).unwrap();

        assert_eq!(
            store.backend.stored("cubeccino.v1.theme").as_deref(),
            Some(r#"{"flavor":"latte","accent":"teal"}"#)
        );
    }

    #[test]
    fn save_then_load_round_trips_a_non_default_value() {
        let store = LocalStore::new(MemoryStorage::new(Failure::Never));
        ready(store.save("theme", &sample_theme())).unwrap();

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
        ready(store.save("theme", &sample_theme())).unwrap();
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
            guarded(
                "return { \"status\": \"ok\", \"value\": localStorage.getItem(\"cubeccino.v1.theme\") };"
            )
        );
        assert_eq!(
            set_script("cubeccino.v1.theme", "{}"),
            guarded(
                "localStorage.setItem(\"cubeccino.v1.theme\", \"{}\");\n\
                 return { \"status\": \"ok\", \"value\": null };"
            )
        );
    }

    #[test]
    fn scripts_escape_quotes_backslashes_and_newlines() {
        let key = "a\"b\\c\nd";
        let value = "x\"); alert(1); (\"\\\n";

        assert_eq!(
            get_script(key),
            guarded(
                "return { \"status\": \"ok\", \"value\": localStorage.getItem(\"a\\\"b\\\\c\\nd\") };"
            )
        );
        assert_eq!(
            set_script(key, value),
            guarded(
                "localStorage.setItem(\"a\\\"b\\\\c\\nd\", \
                 \"x\\\"); alert(1); (\\\"\\\\\\n\");\n\
                 return { \"status\": \"ok\", \"value\": null };"
            )
        );
    }

    const THEME_KEY: &str = "cubeccino.v1.theme";

    #[test]
    fn a_write_that_the_backend_refuses_is_an_error_and_stores_nothing() {
        let store = LocalStore::new(MemoryStorage::new(Failure::Never));
        store.backend.writes.set_mode(WriteMode::Fail);
        let result = ready(store.save("theme", &sample_theme()));
        assert_eq!(
            result,
            Err(SaveError::Storage(StorageError::Refused {
                kind: "QuotaExceededError".to_owned()
            }))
        );
        assert_eq!(store.backend.stored(THEME_KEY), None);
    }

    #[test]
    fn a_value_that_cannot_be_encoded_is_an_error_and_stores_nothing() {
        // JSON object keys must be strings, so a map keyed by a pair fails.
        let unencodable = HashMap::from([((1, 2), 3)]);
        let store = LocalStore::new(MemoryStorage::new(Failure::Never));
        let result = ready(store.save("theme", &unencodable));
        assert!(
            matches!(&result, Err(SaveError::Encode { key, .. }) if key == THEME_KEY),
            "{result:?}"
        );
        assert_eq!(
            store.backend.writes.attempts(),
            0,
            "nothing reached storage"
        );
        let conditional = ready(store.compare_and_save("theme", None, &unencodable));
        assert!(matches!(conditional, Err(SaveError::Encode { .. })));
        assert_eq!(store.backend.writes.attempts(), 0);
    }

    #[test]
    fn a_conditional_save_writes_when_the_stored_text_is_the_expected_one() {
        let old = r#"{"flavor":"mocha","accent":"mauve"}"#;
        let store = LocalStore::new(MemoryStorage::with_entry(THEME_KEY, old));
        let result = ready(store.compare_and_save("theme", Some(old), &sample_theme()));
        let expected = r#"{"flavor":"latte","accent":"teal"}"#;
        assert_eq!(result, Ok(ConditionalSave::Written(expected.to_owned())));
        assert_eq!(store.backend.stored(THEME_KEY).as_deref(), Some(expected));
    }

    #[test]
    fn a_conditional_save_over_nothing_writes_only_when_nothing_is_stored() {
        let store = LocalStore::new(MemoryStorage::new(Failure::Never));
        let first = ready(store.compare_and_save("theme", None, &sample_theme()));
        assert!(matches!(first, Ok(ConditionalSave::Written(_))));

        let again = ready(store.compare_and_save("theme", None, &ThemeSettings::default()));
        assert_eq!(
            again,
            Ok(ConditionalSave::Changed),
            "something is stored now"
        );
        assert_eq!(
            store.backend.stored(THEME_KEY).as_deref(),
            Some(r#"{"flavor":"latte","accent":"teal"}"#)
        );
    }

    #[test]
    fn a_conditional_save_that_finds_other_text_writes_nothing() {
        let other = r#"{"flavor":"frappe","accent":"red"}"#;
        let store = LocalStore::new(MemoryStorage::with_entry(THEME_KEY, other));
        for expected in [None, Some("stale"), Some("")] {
            let result = ready(store.compare_and_save("theme", expected, &sample_theme()));
            assert_eq!(result, Ok(ConditionalSave::Changed), "{expected:?}");
        }
        assert_eq!(store.backend.stored(THEME_KEY).as_deref(), Some(other));
    }

    #[test]
    fn a_conditional_save_is_byte_exact_about_the_expected_text() {
        // The same value, spelled differently, is a different text.
        let spaced = r#"{ "flavor": "latte", "accent": "teal" }"#;
        let store = LocalStore::new(MemoryStorage::with_entry(THEME_KEY, spaced));
        let compact = r#"{"flavor":"latte","accent":"teal"}"#;
        let result = ready(store.compare_and_save("theme", Some(compact), &sample_theme()));
        assert_eq!(result, Ok(ConditionalSave::Changed));
        let result = ready(store.compare_and_save("theme", Some(spaced), &sample_theme()));
        assert_eq!(result, Ok(ConditionalSave::Written(compact.to_owned())));
    }

    #[test]
    fn a_refused_conditional_write_is_an_error() {
        let store = LocalStore::new(MemoryStorage::new(Failure::Never));
        store.backend.writes.set_mode(WriteMode::Fail);
        let result = ready(store.compare_and_save("theme", None, &sample_theme()));
        assert!(matches!(result, Err(SaveError::Storage(_))), "{result:?}");
        assert_eq!(store.backend.stored(THEME_KEY), None);
    }

    #[test]
    fn load_with_text_keeps_the_exact_text_whatever_it_decodes_to() {
        let spaced = r#"{ "flavor": "latte", "accent": "teal" }"#;
        let store = LocalStore::new(MemoryStorage::with_entry(THEME_KEY, spaced));
        assert_eq!(
            ready(store.load_with_text::<ThemeSettings>("theme")),
            LoadedText {
                outcome: LoadOutcome::Loaded(sample_theme()),
                text: Some(spaced.to_owned()),
            }
        );

        let store = LocalStore::new(MemoryStorage::with_entry(THEME_KEY, "{not json"));
        let loaded = ready(store.load_with_text::<ThemeSettings>("theme"));
        assert_eq!(loaded.outcome, LoadOutcome::Unreadable);
        assert_eq!(loaded.text.as_deref(), Some("{not json"));

        let empty = LocalStore::new(MemoryStorage::new(Failure::Never));
        let loaded = ready(empty.load_with_text::<ThemeSettings>("theme"));
        assert_eq!(loaded.outcome, LoadOutcome::Absent);
        assert_eq!(loaded.text, None);

        let failing = LocalStore::new(MemoryStorage::new(Failure::OnRead));
        let loaded = ready(failing.load_with_text::<ThemeSettings>("theme"));
        assert_eq!(loaded.outcome, LoadOutcome::Unreadable);
        assert_eq!(loaded.text, None);
    }

    #[test]
    fn the_conditional_script_reads_compares_and_writes_in_one_script() {
        let script = compare_and_set_script("cubeccino.v1.solves", Some("[1]"), "[1,2]");
        assert_eq!(
            script,
            guarded(
                "const current = localStorage.getItem(\"cubeccino.v1.solves\");\n\
                 if (current === \"[1,2]\") {\n  \
                   return { \"status\": \"ok\", \"value\": \"written\" };\n\
                 }\n\
                 if (current !== \"[1]\") {\n  \
                   return { \"status\": \"ok\", \"value\": \"changed\" };\n\
                 }\n\
                 localStorage.setItem(\"cubeccino.v1.solves\", \"[1,2]\");\n\
                 return { \"status\": \"ok\", \"value\": \"written\" };"
            )
        );
        // One synchronous script: no awaiting between the read and the write.
        assert!(!script.contains("await"));
        assert!(!script.contains("then"));
        assert_eq!(script.matches("localStorage.getItem").count(), 1);
        assert_eq!(script.matches("localStorage.setItem").count(), 1);
        // The only values it can return: the ok replies and the refusal.
        let returns: Vec<&str> = script
            .lines()
            .filter(|line| line.contains("return"))
            .collect();
        assert_eq!(returns.len(), 4);
        assert!(returns[0].contains("\"value\": \"written\""));
        assert!(returns[1].contains("\"value\": \"changed\""));
        assert!(returns[2].contains("\"value\": \"written\""));
        assert!(returns[3].contains("\"status\": \"refused\""));
    }

    #[test]
    fn the_conditional_script_answers_written_for_a_key_that_already_holds_the_value() {
        // A write whose reply was lost may have landed: the same value sent
        // again is answered `written`, before the comparison with what was
        // expected can call it a conflict.
        let script = compare_and_set_script("k", Some("old"), "new");
        let holds = script
            .find("if (current === \"new\") {")
            .expect("the script checks for the new value");
        let compares = script
            .find("if (current !== \"old\") {")
            .expect("the script compares with the expected text");
        assert!(holds < compares, "{script}");
        let answer = &script[holds..compares];
        assert!(answer.contains("\"value\": \"written\""), "{answer}");
        assert!(!answer.contains("setItem"), "no second write: {answer}");
    }

    #[test]
    fn the_conditional_script_expects_null_for_no_stored_value() {
        let script = compare_and_set_script("k", None, "v");
        assert!(script.contains("if (current !== null) {"), "{script}");
    }

    #[test]
    fn the_conditional_script_embeds_every_string_with_js_string() {
        let key = "a\"b\\c\nd";
        let expected = "e\"); alert(1); (\"";
        let value = "x\"; localStorage.clear(); \"\n";
        let script = compare_and_set_script(key, Some(expected), value);
        for text in [key, expected, value] {
            assert!(script.contains(&js_string(text)), "{text:?} in {script}");
        }
        // Nothing else of the strings is in the script outside a literal: the
        // script is the template with the three literals in it.
        let template = compare_and_set_script("", Some(""), "");
        let rest = script
            .replace(&js_string(key), "\"\"")
            .replace(&js_string(expected), "\"\"")
            .replace(&js_string(value), "\"\"");
        assert_eq!(rest, template);
    }

    #[test]
    fn the_conditional_reply_is_read_strictly() {
        assert_eq!(parse_compare_reply("written"), Ok(CompareAndSet::Written));
        assert_eq!(parse_compare_reply("changed"), Ok(CompareAndSet::Changed));
        for other in ["", "Written", "ok", "written "] {
            assert_eq!(
                parse_compare_reply(other),
                Err(StorageError::Reply(other.to_owned())),
                "{other:?}"
            );
        }
    }

    #[test]
    fn writes_never_overlap_and_a_failed_one_can_be_tried_again() {
        assert_eq!(save_request(SaveStatus::Saved), SaveRequest::Begin);
        assert_eq!(save_request(SaveStatus::Saving), SaveRequest::Coalesce);
        for failure in [SaveFailure::Storage, SaveFailure::Encoding] {
            assert_eq!(
                save_request(SaveStatus::Unsaved(failure)),
                SaveRequest::Begin
            );
        }
    }

    #[test]
    fn a_failure_says_why_in_a_notice_for_its_subject() {
        let storage = SaveError::Storage(StorageError::Script("x".to_owned()));
        let encode = SaveError::Encode {
            key: "k".to_owned(),
            message: "m".to_owned(),
        };
        assert_eq!(SaveFailure::from(&storage), SaveFailure::Storage);
        assert_eq!(SaveFailure::from(&encode), SaveFailure::Encoding);
        assert_eq!(
            SaveFailure::Storage.notice("Recent solves"),
            "Recent solves are not saved: storage is full or unavailable."
        );
        assert_eq!(
            SaveFailure::Encoding.notice("Recent solves"),
            "Recent solves are not saved: the data could not be encoded."
        );
        assert_eq!(SaveStatus::Saved.failure(), None);
        assert_eq!(SaveStatus::Saving.failure(), None);
        assert_eq!(
            SaveStatus::Unsaved(SaveFailure::Storage).failure(),
            Some(SaveFailure::Storage)
        );
    }

    #[test]
    fn a_failure_is_cleared_when_there_is_nothing_left_to_save_and_nothing_else_is() {
        let failed = SaveStatus::Unsaved(SaveFailure::Storage);
        assert_eq!(status_when_nothing_to_save(failed), SaveStatus::Saved);
        assert_eq!(
            status_when_nothing_to_save(SaveStatus::Unsaved(SaveFailure::Encoding)),
            SaveStatus::Saved
        );
        assert_eq!(
            status_when_nothing_to_save(SaveStatus::Saving),
            SaveStatus::Saving,
            "a write in flight settles its own status"
        );
        assert_eq!(
            status_when_nothing_to_save(SaveStatus::Saved),
            SaveStatus::Saved
        );
    }

    #[test]
    fn every_storage_script_catches_an_exception_and_returns_a_reply() {
        // A script whose operation throws must still resolve, or the desktop
        // renderer keeps its query for good: the exception comes back as a
        // refusal instead.
        assert_guarded(&get_script("k"));
        assert_guarded(&set_script("k", "v"));
        assert_guarded(&compare_and_set_script("k", Some("e"), "v"));
        assert_guarded(&compare_and_set_script("k", None, "v"));
    }

    #[test]
    fn a_refusal_becomes_a_matchable_error_and_a_value_passes_through() {
        assert_eq!(
            storage_result(Reply::Refused {
                kind: "QuotaExceededError".to_owned()
            }),
            Err::<(), _>(StorageError::Refused {
                kind: "QuotaExceededError".to_owned()
            })
        );
        assert_eq!(
            storage_result(Reply::Ok {
                value: Some("x".to_owned())
            }),
            Ok(Some("x".to_owned()))
        );
        assert_eq!(storage_result(Reply::Ok { value: () }), Ok(()));
    }

    #[test]
    fn a_reply_off_the_wire_reaches_the_storage_result() {
        // The shapes the scripts reply with, decoded as `EvalStorage` does.
        let written: Reply<String> =
            serde_json::from_str(r#"{"status":"ok","value":"written"}"#).unwrap();
        assert_eq!(
            parse_compare_reply(&storage_result(written).unwrap()),
            Ok(CompareAndSet::Written)
        );
        let refused: Reply<String> =
            serde_json::from_str(r#"{"status":"refused","kind":"SecurityError"}"#).unwrap();
        assert_eq!(
            storage_result(refused),
            Err(StorageError::Refused {
                kind: "SecurityError".to_owned()
            })
        );
        let bad: Reply<String> = serde_json::from_str(r#"{"status":"ok","value":"x"}"#).unwrap();
        assert_eq!(
            parse_compare_reply(&storage_result(bad).unwrap()),
            Err(StorageError::Reply("x".to_owned()))
        );
        assert!(serde_json::from_str::<Reply<Option<String>>>(r#"{"value":"x"}"#).is_err());
    }

    #[test]
    fn after_a_refused_write_the_loop_settles_gives_up_or_attempts_the_newer_value() {
        assert_eq!(after_failed_write(&1, None), AfterFailure::Settled);
        assert_eq!(after_failed_write(&1, Some(&1)), AfterFailure::GiveUp);
        assert_eq!(after_failed_write(&1, Some(&2)), AfterFailure::AttemptNewer);
    }

    #[test]
    fn every_eval_storage_method_checks_the_reply_of_its_script() {
        let production = include_str!("storage.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .expect("the file has a production part");
        let backend = production
            .split("impl StorageBackend for EvalStorage {")
            .nth(1)
            .and_then(|rest| rest.split("/// Decodes the stored text").next())
            .expect("the evaluator backend");
        assert_eq!(backend.matches("storage_result(").count(), 3, "{backend}");
        assert_eq!(backend.matches("document::eval(").count(), 3);
        assert!(
            !backend.contains(".map(|_| ())"),
            "a reply is not thrown away: {backend}"
        );
    }

    #[test]
    fn a_write_after_a_failure_keeps_the_notice_up_and_does_not_overlap() {
        let failed = SaveStatus::Unsaved(SaveFailure::Storage);
        assert_eq!(
            status_while_saving(failed),
            SaveStatus::Retrying(SaveFailure::Storage)
        );
        assert_eq!(status_while_saving(SaveStatus::Saved), SaveStatus::Saving);
        assert_eq!(
            save_request(SaveStatus::Retrying(SaveFailure::Storage)),
            SaveRequest::Coalesce,
            "activating the control during a retry starts nothing"
        );
        assert_eq!(
            SaveStatus::Retrying(SaveFailure::Encoding).failure(),
            Some(SaveFailure::Encoding)
        );
        assert_eq!(
            status_when_nothing_to_save(SaveStatus::Retrying(SaveFailure::Storage)),
            SaveStatus::Retrying(SaveFailure::Storage),
            "a write in flight settles its own status"
        );
    }

    #[test]
    fn a_conditional_save_of_the_text_already_stored_is_written_and_writes_nothing_more() {
        let store = LocalStore::new(MemoryStorage::new(Failure::Never));
        let first = ready(store.compare_and_save("theme", None, &sample_theme()));
        let Ok(ConditionalSave::Written(text)) = first else {
            panic!("the first save takes: {first:?}");
        };
        assert_eq!(store.backend.writes.applied().len(), 1);

        // Sent again as a retry, with the baseline of before the first: the
        // write has landed, so it is not a conflict.
        let again = ready(store.compare_and_save("theme", None, &sample_theme()));
        assert_eq!(again, Ok(ConditionalSave::Written(text)));
        assert_eq!(
            store.backend.writes.applied().len(),
            1,
            "nothing is written twice"
        );
        // A different value over that stale baseline is still a conflict.
        let other = ready(store.compare_and_save("theme", None, &ThemeSettings::default()));
        assert_eq!(other, Ok(ConditionalSave::Changed));
    }

    #[test]
    fn an_injected_failure_is_kept_for_a_write_that_would_be_attempted() {
        let stored = r#"{"flavor":"frappe","accent":"red"}"#;
        let store = LocalStore::new(MemoryStorage::with_entry(THEME_KEY, stored));
        store.backend.writes.fail_next(1);

        // A stale expectation is a conflict, found before any write is tried,
        // so the failure waits.
        let stale = ready(store.compare_and_save("theme", Some("stale"), &sample_theme()));
        assert_eq!(stale, Ok(ConditionalSave::Changed));
        // A matching one is attempted, and gets the refusal; storage is as it
        // was.
        let matching = ready(store.compare_and_save("theme", Some(stored), &sample_theme()));
        assert!(
            matches!(
                matching,
                Err(SaveError::Storage(StorageError::Refused { .. }))
            ),
            "{matching:?}"
        );
        assert_eq!(store.backend.stored(THEME_KEY).as_deref(), Some(stored));
        // The failure is used up: the next matching write takes.
        let next = ready(store.compare_and_save("theme", Some(stored), &sample_theme()));
        assert!(matches!(next, Ok(ConditionalSave::Written(_))), "{next:?}");
    }

    #[test]
    fn an_injected_failure_is_used_by_the_matching_write_whichever_order_they_come_in() {
        let stored = r#"{"flavor":"frappe","accent":"red"}"#;
        let store = LocalStore::new(MemoryStorage::with_entry(THEME_KEY, stored));
        store.backend.writes.fail_next(1);
        // Matching first: refused, and the failure is spent.
        let matching = ready(store.compare_and_save("theme", Some(stored), &sample_theme()));
        assert!(
            matches!(matching, Err(SaveError::Storage(_))),
            "{matching:?}"
        );
        // Stale afterwards is a conflict as ever.
        let stale = ready(store.compare_and_save("theme", Some("stale"), &sample_theme()));
        assert_eq!(stale, Ok(ConditionalSave::Changed));
        // And nothing is left to refuse.
        let next = ready(store.compare_and_save("theme", Some(stored), &sample_theme()));
        assert!(matches!(next, Ok(ConditionalSave::Written(_))), "{next:?}");
    }

    // ---- bounded replies ----

    /// A backend whose scripts are never answered, as with a webview that
    /// failed to dispatch them.
    struct NeverReplies;

    impl StorageBackend for NeverReplies {
        fn get(&self, _key: &str) -> impl Future<Output = Result<Option<String>, StorageError>> {
            std::future::pending()
        }

        fn set(
            &self,
            _key: &str,
            _value: String,
        ) -> impl Future<Output = Result<(), StorageError>> {
            std::future::pending()
        }

        fn compare_and_set(
            &self,
            _key: &str,
            _expected: Expected<'_>,
            _value: String,
        ) -> impl Future<Output = Result<CompareAndSet, StorageError>> {
            std::future::pending()
        }
    }

    /// Polls `future`, which has no reply and so must be pending; fires `timer`;
    /// and polls again, when the call must be over.
    fn after_firing<F: Future>(timer: &ManualTimer, future: F) -> F::Output {
        let mut future = pin!(future);
        let mut context = Context::from_waker(Waker::noop());
        assert!(
            future.as_mut().poll(&mut context).is_pending(),
            "no reply and no timeout yet"
        );
        timer.fire();
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => output,
            Poll::Pending => panic!("the timeout did not end the call"),
        }
    }

    /// What the default theme is sent as.
    const DEFAULT_THEME_JSON: &str = r#"{"flavor":"mocha","accent":"mauve"}"#;

    /// What `sample_theme` is sent as.
    const SAMPLE_JSON: &str = r#"{"flavor":"latte","accent":"teal"}"#;

    #[test]
    fn a_reply_that_never_arrives_ends_every_call_in_no_reply_and_says_what_was_sent() {
        let timer = ManualTimer::leaked();
        let store = LocalStore::new(NeverReplies).with_reply_timer(timer);
        assert_eq!(
            after_firing(timer, store.save("theme", &sample_theme())),
            Err(SaveError::NoReply {
                attempted: SAMPLE_JSON.to_owned()
            })
        );
        assert_eq!(
            after_firing(
                timer,
                store.compare_and_save("theme", None, &sample_theme())
            ),
            Err(SaveError::NoReply {
                attempted: SAMPLE_JSON.to_owned()
            })
        );
        let loaded = after_firing(timer, store.load_with_text::<ThemeSettings>("theme"));
        assert_eq!(loaded.outcome, LoadOutcome::Unreadable);
        assert_eq!(
            timer.limits(),
            [STORAGE_REPLY_TIMEOUT; 3],
            "each call is bounded by the same limit"
        );
    }

    #[test]
    fn a_held_write_times_out_and_a_prompt_reply_is_not_cut_short() {
        let timer = ManualTimer::leaked();
        let store = LocalStore::new(MemoryStorage::new(Failure::Never)).with_reply_timer(timer);
        store.backend.writes.set_mode(WriteMode::Hold);
        assert_eq!(
            after_firing(timer, store.save("theme", &sample_theme())),
            Err(SaveError::NoReply {
                attempted: SAMPLE_JSON.to_owned()
            })
        );
        assert_eq!(store.backend.stored(THEME_KEY), None);

        // A reply that comes at once beats a timer that is never fired.
        store.backend.writes.set_mode(WriteMode::Succeed);
        assert_eq!(ready(store.save("theme", &sample_theme())), Ok(()));
        assert!(store.backend.stored(THEME_KEY).is_some());
    }

    #[test]
    fn the_reply_timeout_is_ten_seconds_and_a_no_reply_reads_as_a_storage_failure() {
        assert_eq!(STORAGE_REPLY_TIMEOUT, Duration::from_secs(10));
        assert_eq!(
            SaveFailure::from(&SaveError::NoReply {
                attempted: SAMPLE_JSON.to_owned()
            }),
            SaveFailure::Storage,
            "the same notice and Retry as any refused write"
        );
    }

    #[test]
    fn a_conditional_save_goes_ahead_over_either_the_confirmed_or_the_attempted_text() {
        let confirmed = r#"{"flavor":"mocha","accent":"mauve"}"#;
        let attempted = r#"{"flavor":"frappe","accent":"red"}"#;
        let expected = Expected {
            confirmed: Some(confirmed),
            attempted: Some(attempted),
        };
        for stored in [confirmed, attempted] {
            let store = LocalStore::new(MemoryStorage::with_entry(THEME_KEY, stored));
            let result = ready(store.compare_and_save("theme", expected, &sample_theme()));
            assert!(
                matches!(result, Ok(ConditionalSave::Written(_))),
                "stored {stored}: {result:?}"
            );
        }
        // Any other text is a conflict, and nothing is written.
        let foreign = r#"{"flavor":"macchiato","accent":"sky"}"#;
        let store = LocalStore::new(MemoryStorage::with_entry(THEME_KEY, foreign));
        let result = ready(store.compare_and_save("theme", expected, &sample_theme()));
        assert_eq!(result, Ok(ConditionalSave::Changed));
        assert_eq!(store.backend.stored(THEME_KEY).as_deref(), Some(foreign));
        // And an attempted text of its own is not the same as "absent".
        let empty = LocalStore::new(MemoryStorage::new(Failure::Never));
        let only_attempted = Expected {
            confirmed: Some(confirmed),
            attempted: Some(attempted),
        };
        let result = ready(empty.compare_and_save("theme", only_attempted, &sample_theme()));
        assert_eq!(
            result,
            Ok(ConditionalSave::Changed),
            "an absent key is neither"
        );
    }

    #[test]
    fn the_conditional_script_compares_both_expected_texts_in_the_one_script() {
        let script = compare_and_set_script(
            "k",
            Expected {
                confirmed: None,
                attempted: Some("sent"),
            },
            "new",
        );
        assert!(
            script.contains("if (current !== null && current !== \"sent\") {"),
            "{script}"
        );
        assert_eq!(
            script.matches("localStorage.getItem").count(),
            1,
            "{script}"
        );
        assert_eq!(
            script.matches("localStorage.setItem").count(),
            1,
            "{script}"
        );
        assert_guarded(&script);
        // Without an attempted text the script is the one-text script.
        let single = compare_and_set_script("k", Some("old"), "new");
        assert!(single.contains("if (current !== \"old\") {"), "{single}");
        assert!(!single.contains("\"old\" &&"), "{single}");
    }

    #[test]
    fn only_a_refusal_proves_nothing_was_written_and_every_other_storage_error_is_unknown() {
        let timer = ManualTimer::leaked();
        let store = LocalStore::new(MemoryStorage::new(Failure::Never)).with_reply_timer(timer);
        store.backend.writes.set_mode(WriteMode::Fail);
        assert!(matches!(
            ready(store.save("theme", &sample_theme())),
            Err(SaveError::Storage(StorageError::Refused { .. }))
        ));
        let sent = || "sent".to_owned();
        assert_eq!(
            save_error_for(
                StorageError::Refused {
                    kind: "QuotaExceededError".to_owned()
                },
                sent()
            ),
            SaveError::Storage(StorageError::Refused {
                kind: "QuotaExceededError".to_owned()
            })
        );
        for error in [
            StorageError::NoReply,
            StorageError::Script("the connection was lost".to_owned()),
            StorageError::Reply("surprise".to_owned()),
        ] {
            assert_eq!(
                save_error_for(error.clone(), sent()),
                SaveError::NoReply { attempted: sent() },
                "{error}"
            );
        }
    }

    #[test]
    fn a_script_error_or_an_unreadable_reply_after_a_write_leaves_the_outcome_unknown() {
        for (mode, name) in [
            (WriteMode::LandThenScriptError, "script error"),
            (WriteMode::LandThenReplyError, "reply error"),
        ] {
            let store = LocalStore::new(MemoryStorage::new(Failure::Never));
            store.backend.writes.set_mode(mode);
            let saved = ready(store.save("theme", &sample_theme()));
            assert_eq!(
                saved,
                Err(SaveError::NoReply {
                    attempted: SAMPLE_JSON.to_owned()
                }),
                "{name}"
            );
            // A conditional write over what is stored lands too, and says what
            // it sent.
            assert_eq!(
                ready(store.compare_and_save(
                    "theme",
                    Some(SAMPLE_JSON),
                    &ThemeSettings::default()
                )),
                Err(SaveError::NoReply {
                    attempted: DEFAULT_THEME_JSON.to_owned()
                }),
                "{name}"
            );
            assert_eq!(
                store.backend.stored(THEME_KEY).as_deref(),
                Some(DEFAULT_THEME_JSON),
                "both writes landed ({name})"
            );
        }
    }
}
