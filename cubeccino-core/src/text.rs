// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Trimmed, non-empty, length-bounded text for names, comments and scrambles.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::CoreError;

/// Text that is trimmed, non-empty and at most `MAX` characters long.
///
/// The bound counts Unicode scalar values (`char`s), not bytes and not
/// grapheme clusters, so a multi-byte character counts once. Surrounding
/// whitespace is removed before the checks and is not stored, so the bound
/// applies to the text the user actually sees.
///
/// Deserialising re-validates, so a value read from storage or the wire
/// cannot bypass [`BoundedText::new`]. The wire format is a bare string.
///
/// `MAX` must be positive: with `MAX == 0` no text could ever be valid, and
/// [`BoundedText::new`] refuses to compile for it.
///
/// # Examples
///
/// ```
/// use cubeccino_core::{BoundedText, CoreError};
///
/// let name = BoundedText::<8>::new("  GAN 14  ").unwrap();
/// assert_eq!(name.as_str(), "GAN 14");
/// assert_eq!(BoundedText::<8>::new("   "), Err(CoreError::EmptyText));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BoundedText<const MAX: usize>(String);

/// The name of a physical cube.
///
/// This is the same type as [`SessionName`] (both are `BoundedText<64>`), so
/// the compiler does not stop one being used for the other; only the length
/// bound is enforced.
pub type CubeName = BoundedText<64>;
/// The name of a session.
///
/// This is the same type as [`CubeName`] (both are `BoundedText<64>`), so the
/// compiler does not stop one being used for the other; only the length bound
/// is enforced.
pub type SessionName = BoundedText<64>;
/// A free-form comment or note.
pub type Comment = BoundedText<500>;
/// The text of a scramble sequence.
pub type ScrambleText = BoundedText<2000>;

impl<const MAX: usize> BoundedText<MAX> {
    /// The longest accepted text, in characters.
    pub const MAX_CHARS: usize = MAX;

    /// Trims `text` and validates it.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::EmptyText`] if nothing remains after trimming, or
    /// [`CoreError::TextTooLong`] if the trimmed text has more than `MAX`
    /// characters.
    pub fn new(text: &str) -> Result<Self, CoreError> {
        const { assert!(MAX > 0, "BoundedText needs a positive maximum length") };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(CoreError::EmptyText);
        }
        let actual = trimmed.chars().count();
        if actual > MAX {
            return Err(CoreError::TextTooLong { max: MAX, actual });
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// The validated, trimmed text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<const MAX: usize> AsRef<str> for BoundedText<MAX> {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl<const MAX: usize> fmt::Display for BoundedText<MAX> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl<const MAX: usize> TryFrom<String> for BoundedText<MAX> {
    type Error = CoreError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::new(&text)
    }
}

impl<const MAX: usize> From<BoundedText<MAX>> for String {
    fn from(text: BoundedText<MAX>) -> Self {
        text.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Short = BoundedText<5>;

    #[test]
    fn surrounding_whitespace_is_trimmed_and_not_stored() {
        let text = Short::new(" \t\nab\r\n ").unwrap();
        assert_eq!(text.as_str(), "ab");
    }

    #[test]
    fn interior_whitespace_is_kept() {
        assert_eq!(Short::new("a b").unwrap().as_str(), "a b");
    }

    #[test]
    fn empty_text_is_rejected() {
        assert_eq!(Short::new(""), Err(CoreError::EmptyText));
    }

    #[test]
    fn whitespace_only_text_is_rejected() {
        assert_eq!(Short::new(" \t\n "), Err(CoreError::EmptyText));
    }

    #[test]
    fn exactly_max_characters_is_accepted() {
        assert_eq!(Short::new("abcde").unwrap().as_str(), "abcde");
    }

    #[test]
    fn one_character_over_max_is_rejected_with_the_counts() {
        assert_eq!(
            Short::new("abcdef"),
            Err(CoreError::TextTooLong { max: 5, actual: 6 })
        );
    }

    #[test]
    fn length_is_counted_after_trimming() {
        assert_eq!(Short::new("   abcde   ").unwrap().as_str(), "abcde");
    }

    #[test]
    fn multi_byte_characters_count_once_each() {
        let accepted = "🧊".repeat(5);
        assert!(accepted.len() > 5);
        assert_eq!(Short::new(&accepted).unwrap().as_str(), accepted);
        assert_eq!(
            Short::new(&"é".repeat(6)),
            Err(CoreError::TextTooLong { max: 5, actual: 6 })
        );
    }

    #[test]
    fn length_counts_chars_not_grapheme_clusters() {
        // "e" followed by a combining acute accent is one grapheme, two chars.
        assert_eq!(
            BoundedText::<1>::new("e\u{301}"),
            Err(CoreError::TextTooLong { max: 1, actual: 2 })
        );
    }

    #[test]
    fn display_and_as_ref_expose_the_trimmed_text() {
        let text = Short::new("  ab  ").unwrap();
        assert_eq!(text.to_string(), "ab");
        assert_eq!(text.as_ref(), "ab");
    }

    #[test]
    fn texts_order_like_their_strings() {
        let a = Short::new("a").unwrap();
        let b = Short::new("b").unwrap();
        assert!(a < b);
        assert_eq!(a.cmp(&a), std::cmp::Ordering::Equal);
    }

    #[test]
    fn cube_name_accepts_64_and_rejects_65_characters() {
        assert!(CubeName::new(&"a".repeat(64)).is_ok());
        assert_eq!(
            CubeName::new(&"a".repeat(65)),
            Err(CoreError::TextTooLong {
                max: 64,
                actual: 65
            })
        );
    }

    #[test]
    fn alias_bounds_match_their_documented_sizes() {
        assert_eq!(CubeName::MAX_CHARS, 64);
        assert_eq!(SessionName::MAX_CHARS, 64);
        assert_eq!(Comment::MAX_CHARS, 500);
        assert_eq!(ScrambleText::MAX_CHARS, 2000);
    }

    #[test]
    fn serialises_as_a_bare_trimmed_string() {
        let text = Short::new("  ok  ").unwrap();
        assert_eq!(serde_json::to_string(&text).unwrap(), "\"ok\"");
    }

    #[test]
    fn deserialising_trims_the_input() {
        let text: Short = serde_json::from_str("\"  ok  \"").unwrap();
        assert_eq!(text.as_str(), "ok");
    }

    #[test]
    fn deserialising_empty_or_whitespace_only_text_fails() {
        assert!(serde_json::from_str::<Short>("\"\"").is_err());
        assert!(serde_json::from_str::<Short>("\"   \"").is_err());
    }

    #[test]
    fn deserialising_over_length_text_fails() {
        assert!(serde_json::from_str::<Short>("\"abcdef\"").is_err());
    }

    #[test]
    fn error_messages_describe_the_problem() {
        assert_eq!(
            CoreError::EmptyText.to_string(),
            "text is empty after trimming whitespace"
        );
        assert_eq!(
            CoreError::TextTooLong { max: 5, actual: 6 }.to_string(),
            "text is 6 characters long, exceeding the maximum of 5"
        );
    }
}
