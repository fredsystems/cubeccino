// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Errors raised by notation, validation and scramble generation.

use cubeccino_core::{CoreError, Puzzle};
use thiserror::Error;

use crate::generator::ScrambleKind;

/// Notation was malformed, a scramble does not fit its puzzle, or a kind of
/// scramble is not available.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ScrambleError {
    /// A token is not a move in WCA notation.
    #[error("invalid move {token:?}")]
    InvalidMove {
        /// The rejected token, verbatim.
        token: String,
    },
    /// A move named a layer depth of zero; depth counts from 1 at the outer layer.
    #[error("move depth must be at least 1")]
    ZeroDepth,
    /// A layer count is outside the supported range of 2 to 7.
    #[error("unsupported layer count {layers}: expected 2 to 7")]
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
    Text(#[from] CoreError),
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
        let error = ScrambleError::from(CoreError::EmptyText);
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
