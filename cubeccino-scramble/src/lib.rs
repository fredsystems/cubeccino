// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Scramble generation and cube-state simulation.
//!
//! Generates WCA-style scrambles for each supported puzzle, parses move
//! notation, applies moves to a facelet model and produces the data the UI
//! needs to draw a scramble preview.
//!
//! Rules for this crate (see the `cubeccino-architecture` skill):
//!
//! - Randomness is injected: every generator takes a seedable RNG, so tests
//!   are reproducible and golden scrambles can be pinned.
//! - Produces data, not markup: preview rendering lives in the app crate.

mod cube;
mod error;
mod generator;
mod notation;
mod random_move;
mod scramble;

pub use cube::{Color, CubeState};
pub use error::ScrambleError;
pub use generator::{ScrambleKind, generate, preview};
pub use notation::{Algorithm, Amount, Axis, Face, Move};
pub use random_move::random_move_scramble;
pub use scramble::Scramble;
