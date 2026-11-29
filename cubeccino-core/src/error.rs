// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Errors raised when a domain invariant would be violated.

use thiserror::Error;

/// A domain invariant of `cubeccino-core` was violated.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CoreError {
    /// A solve time exceeded [`SolveTime::MAX`](crate::SolveTime::MAX).
    #[error("solve time of {millis} ms exceeds the maximum of {max} ms")]
    SolveTimeOutOfRange {
        /// The rejected duration in milliseconds.
        millis: u32,
        /// The largest accepted duration in milliseconds.
        max: u32,
    },
    /// A raw time exceeded the cap that leaves room for a `+2` penalty.
    #[error(
        "raw time of {millis} ms exceeds the maximum of {max} ms, which leaves room for a +2 penalty"
    )]
    RawTimeOutOfRange {
        /// The rejected duration in milliseconds.
        millis: u32,
        /// The largest accepted raw time in milliseconds.
        max: u32,
    },
    /// A string is not the WCA event id of a supported puzzle.
    #[error("unknown puzzle id {id:?}")]
    UnknownPuzzle {
        /// The rejected input, verbatim.
        id: String,
    },
    /// A string is not a valid UUID for the named identifier type.
    #[error("invalid {kind} {input:?}: expected a UUID")]
    InvalidId {
        /// The identifier type that was being parsed, such as `SolveId`.
        kind: &'static str,
        /// The rejected input, verbatim.
        input: String,
    },
    /// Text was empty once surrounding whitespace was trimmed.
    #[error("text is empty after trimming whitespace")]
    EmptyText,
    /// Text was longer than the field allows.
    #[error("text is {actual} characters long, exceeding the maximum of {max}")]
    TextTooLong {
        /// The largest accepted length in characters.
        max: usize,
        /// The length of the rejected text in characters, after trimming.
        actual: usize,
    },
}
