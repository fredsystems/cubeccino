// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Shared domain types for Cubeccino.
//!
//! This crate sits at the bottom of the dependency graph. It owns the
//! vocabulary every other crate speaks: puzzle kinds, solve durations,
//! penalties, solves, the user's physical cubes, sessions and the identifiers
//! that tie them together, and how times are displayed.
//!
//! Rules for this crate (see the `cubeccino-architecture` skill):
//!
//! - Pure data and invariants only. No I/O, no clocks, no randomness (except
//!   behind the `id-generation` feature, which only the app enables), no
//!   async, no UI and no database types.
//! - Compiles for every target the app ships on, including
//!   `wasm32-unknown-unknown`.
//! - Identifiers are client-generated UUIDv7 so records created offline (the
//!   desktop and mobile apps) can sync without server round-trips.
//!
//! # Features
//!
//! - `id-generation` enables the `generate()` constructors on the identifier
//!   types (UUIDv7 via `Uuid::now_v7`). Library crates never enable it: they
//!   receive identifiers from the caller, which keeps them deterministic. The
//!   app enables it. The feature also enables `uuid/js`, which on
//!   `wasm32-unknown-unknown` sources randomness and the clock from the
//!   browser (`WebCrypto`, `Date.now`) and adds nothing on other targets, so no
//!   further configuration is needed on any target.
//!
//! # Stored records
//!
//! [`Cube`], [`Session`] and [`Solve`] are persisted as JSON. A field added
//! later must therefore be an `Option` or carry `#[serde(default)]`, so
//! records written by an earlier version still deserialise. Unknown fields are
//! ignored (there is no `deny_unknown_fields`), so records written by a later
//! version can still be read.

mod cube;
mod display;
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
pub use display::{Precision, format_average, format_result};
pub use error::CoreError;
pub use id::{CubeId, SessionId, SolveId, UserId};
pub use penalty::Penalty;
pub use puzzle::Puzzle;
pub use session::Session;
pub use solve::{Solve, TimingSource};
pub use text::{BoundedText, Comment, CubeName, ScrambleText, SessionName};
pub use time::{RawTime, SolveResult, SolveTime};
pub use timestamp::UtcMillis;
