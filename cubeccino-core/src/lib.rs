// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Shared domain types for Cubeccino.
//!
//! This crate sits at the bottom of the dependency graph. It owns the
//! vocabulary every other crate speaks: puzzle kinds, solve durations,
//! penalties, solves, the user's physical cubes, sessions and the identifiers
//! that tie them together.
//!
//! Rules for this crate (see the `cubeccino-architecture` skill):
//!
//! - Pure data and invariants only. No I/O, no clocks, no randomness, no
//!   async, no UI and no database types.
//! - Compiles for every target the app ships on, including
//!   `wasm32-unknown-unknown`.
//! - Identifiers are client-generated UUIDv7 so records created offline (the
//!   desktop and mobile apps) can sync without server round-trips.

mod cube;
mod error;
mod id;
mod penalty;
mod puzzle;
mod session;
mod solve;
mod text;
mod time;
mod timestamp;

pub use cube::{Cube, CubeStatus};
pub use error::CoreError;
pub use id::{CubeId, SessionId, SolveId, UserId};
pub use penalty::Penalty;
pub use puzzle::Puzzle;
pub use session::Session;
pub use solve::{Solve, TimingSource};
pub use text::{BoundedText, Comment, CubeName, ScrambleText, SessionName};
pub use time::{SolveResult, SolveTime};
pub use timestamp::UtcMillis;
