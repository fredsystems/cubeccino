// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Errors raised by notation, validation and scramble generation.

use cubeccino_core::{CoreError, Puzzle};
use thiserror::Error;

use crate::generator::ScrambleKind;
use crate::notation::{MAX_LAYERS, MIN_LAYERS};

/// The most characters of a rejected token that [`ScrambleError::InvalidMove`]
/// keeps, so an oversized imported token is not copied into the error.
const MAX_INVALID_TOKEN_CHARS: usize = 32;

/// Notation was malformed, a scramble does not fit its puzzle, or a kind of
/// scramble is not available.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ScrambleError {
    /// A token is not a move in WCA notation.
    #[error("invalid move {token:?}")]
    InvalidMove {
        /// The rejected token, truncated to its first 32 characters.
        token: String,
    },
    /// A move named a layer depth of zero; depth counts from 1 at the outer layer.
    #[error("move depth must be at least 1")]
    ZeroDepth,
    /// A layer count is outside the supported range of 2 to 7 layers.
    #[error("unsupported layer count {layers}: expected {MIN_LAYERS} to {MAX_LAYERS}")]
    LayersOutOfRange {
        /// The rejected layer count.
        layers: u8,
    },
    /// A move turns more layers than the puzzle can turn independently.
    #[error("move depth {depth} exceeds the maximum of {max} for a {layers}-layer cube")]
    DepthOutOfRange {
        /// The rejected depth.
        depth: u8,
        /// The layer count of the puzzle the move was checked against.
        layers: u8,
        /// The deepest move that puzzle accepts.
        max: u8,
    },
    /// A kind of scramble is not available for a puzzle.
    #[error("{} scrambles are not available for {}", .kind.name(), .puzzle.display_name())]
    Unsupported {
        /// The puzzle a scramble was requested for.
        puzzle: Puzzle,
        /// The kind of scramble that was requested.
        kind: ScrambleKind,
    },
    /// A scramble's text was rejected as a [`ScrambleText`](cubeccino_core::ScrambleText).
    #[error("scramble text is invalid: {0}")]
    Text(CoreError),
}

impl ScrambleError {
    /// An [`InvalidMove`](Self::InvalidMove) for `token`, keeping only its
    /// first 32 characters.
    pub(crate) fn invalid_move(token: &str) -> Self {
        Self::InvalidMove {
            token: token.chars().take(MAX_INVALID_TOKEN_CHARS).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_move_message_quotes_the_token() {
        let error = ScrambleError::InvalidMove {
            token: "R3".to_owned(),
        };
        assert_eq!(error.to_string(), "invalid move \"R3\"");
    }

    #[test]
    fn invalid_move_keeps_a_short_token_verbatim() {
        assert_eq!(
            ScrambleError::invalid_move("R3"),
            ScrambleError::InvalidMove {
                token: "R3".to_owned()
            }
        );
        let at_the_limit = "x".repeat(MAX_INVALID_TOKEN_CHARS);
        assert_eq!(
            ScrambleError::invalid_move(&at_the_limit),
            ScrambleError::InvalidMove {
                token: at_the_limit
            }
        );
    }

    #[test]
    fn invalid_move_truncates_a_long_token_to_its_first_32_characters() {
        let long = "x".repeat(10_000);
        assert_eq!(
            ScrambleError::invalid_move(&long),
            ScrambleError::InvalidMove {
                token: "x".repeat(32)
            }
        );
        // Truncation counts characters, never splitting a multi-byte one.
        let wide = "\u{FF32}".repeat(40);
        assert_eq!(
            ScrambleError::invalid_move(&wide),
            ScrambleError::InvalidMove {
                token: "\u{FF32}".repeat(32)
            }
        );
    }

    #[test]
    fn zero_depth_message_states_the_minimum() {
        assert_eq!(
            ScrambleError::ZeroDepth.to_string(),
            "move depth must be at least 1"
        );
    }

    #[test]
    fn layers_out_of_range_message_states_the_supported_range() {
        let error = ScrambleError::LayersOutOfRange { layers: 8 };
        assert_eq!(
            error.to_string(),
            "unsupported layer count 8: expected 2 to 7"
        );
    }

    #[test]
    fn unsupported_message_names_the_kind_and_the_puzzle() {
        let error = ScrambleError::Unsupported {
            puzzle: Puzzle::Cube3x3,
            kind: ScrambleKind::RandomState,
        };
        assert_eq!(
            error.to_string(),
            "random-state scrambles are not available for 3x3"
        );
    }

    #[test]
    fn text_message_wraps_the_underlying_error() {
        let error = ScrambleError::Text(CoreError::EmptyText);
        assert_eq!(
            error.to_string(),
            "scramble text is invalid: text is empty after trimming whitespace"
        );
    }

    #[test]
    fn depth_out_of_range_message_states_depth_layers_and_maximum() {
        let error = ScrambleError::DepthOutOfRange {
            depth: 3,
            layers: 5,
            max: 2,
        };
        assert_eq!(
            error.to_string(),
            "move depth 3 exceeds the maximum of 2 for a 5-layer cube"
        );
    }
}
