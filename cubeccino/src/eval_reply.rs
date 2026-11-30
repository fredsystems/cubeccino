// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The reply of an eval script that can throw.
//!
//! Dioxus Desktop closes the query behind a `document::eval` only when the
//! script's promise resolves; when it rejects, the error is reported but the
//! query is kept in the renderer's registry for good
//! (`dioxus-desktop-0.7.10/src/query.rs`). A script whose operation can throw,
//! such as a `localStorage` write over quota or a refused clipboard write,
//! would therefore leak one query per failure. [`guarded`] wraps such a script
//! so that an exception becomes a reply instead, and the script always
//! resolves. [`Reply`] is that reply as Rust reads it.
//!
//! The wire format is `{"status": "ok", "value": ...}` or
//! `{"status": "refused", "kind": "<exception name>"}`. The status is a string
//! rather than a boolean so the reply decodes straight into a two-variant
//! enum, never into a flag.

use serde::Deserialize;

/// What a guarded script replied.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Reply<T> {
    /// The script ran to its end and returned `value`.
    Ok {
        /// What the script returned.
        value: T,
    },
    /// The script threw. Holds the exception's name, such as
    /// `QuotaExceededError`, or its text when it has no name.
    Refused {
        /// The exception's name.
        kind: String,
    },
}

/// Wraps the script `body` so an exception becomes a [`Reply::Refused`].
///
/// Every path of `body` must `return` a reply, normally through
/// [`ok_reply`]: the web evaluator treats a script that returns nothing as
/// failed.
#[must_use]
pub fn guarded(body: &str) -> String {
    format!(
        "try {{\n{body}\n}} catch (error) {{\n  \
           return {{ \"status\": \"refused\", \"kind\": String(error && error.name || error) }};\n\
         }}"
    )
}

/// The statement that returns `value`, a JavaScript expression, as a
/// [`Reply::Ok`].
#[must_use]
pub fn ok_reply(value: &str) -> String {
    format!("return {{ \"status\": \"ok\", \"value\": {value} }};")
}

/// Test support for the scripts that use [`guarded`].
#[cfg(test)]
pub mod testing {
    /// Asserts that `script` is a guarded script: the whole of it is inside a
    /// `try`, and its `catch` returns a refused reply.
    pub fn assert_guarded(script: &str) {
        assert!(script.starts_with("try {\n"), "{script}");
        assert!(script.ends_with("\n}"), "{script}");
        let (body, handler) = script
            .split_once("\n} catch (error) {\n")
            .unwrap_or_else(|| panic!("no catch in {script}"));
        assert!(
            handler.contains("return { \"status\": \"refused\", \"kind\": String(error && error.name || error) };"),
            "{script}"
        );
        assert!(
            body.contains("return { \"status\": \"ok\", \"value\": "),
            "the body returns an ok reply: {script}"
        );
        assert_eq!(
            script.matches("catch").count(),
            1,
            "a single handler covers the whole script: {script}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::testing::assert_guarded;
    use super::*;

    #[test]
    fn guarding_wraps_the_whole_body_and_the_handler_returns_a_refusal() {
        let script = guarded(&format!("doIt();\n{}", ok_reply("null")));
        assert_eq!(
            script,
            "try {\ndoIt();\nreturn { \"status\": \"ok\", \"value\": null };\n} catch (error) {\n  \
             return { \"status\": \"refused\", \"kind\": String(error && error.name || error) };\n}"
        );
        assert_guarded(&script);
    }

    #[test]
    fn an_ok_reply_decodes_with_its_value() {
        let reply: Reply<Option<String>> =
            serde_json::from_str(r#"{"status":"ok","value":"text"}"#).unwrap();
        assert_eq!(
            reply,
            Reply::Ok {
                value: Some("text".to_owned())
            }
        );
        let none: Reply<Option<String>> =
            serde_json::from_str(r#"{"status":"ok","value":null}"#).unwrap();
        assert_eq!(none, Reply::Ok { value: None });
        let unit: Reply<()> = serde_json::from_str(r#"{"status":"ok","value":null}"#).unwrap();
        assert_eq!(unit, Reply::Ok { value: () });
    }

    #[test]
    fn a_refused_reply_decodes_with_the_exception_name() {
        let reply: Reply<()> =
            serde_json::from_str(r#"{"status":"refused","kind":"QuotaExceededError"}"#).unwrap();
        assert_eq!(
            reply,
            Reply::Refused {
                kind: "QuotaExceededError".to_owned()
            }
        );
    }

    #[test]
    fn a_malformed_reply_does_not_decode() {
        for text in [
            r#""changed""#,
            "null",
            "{}",
            r#"{"status":"ok"}"#,
            r#"{"status":"refused"}"#,
            r#"{"status":"weird","value":null}"#,
            r#"{"status":"ok","value":5}"#,
            r#"{"ok":true,"value":"x"}"#,
        ] {
            assert!(
                serde_json::from_str::<Reply<String>>(text).is_err(),
                "{text} should be malformed"
            );
        }
    }
}
