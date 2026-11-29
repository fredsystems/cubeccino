// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! A scramble: an algorithm known to fit a particular puzzle.

use cubeccino_core::{Puzzle, ScrambleText};

use crate::error::ScrambleError;
use crate::notation::Algorithm;

/// The moves that scramble a particular puzzle.
///
/// Every move is within the puzzle's depth limit, so the scramble can always
/// be applied to a cube of that puzzle's size.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Scramble {
    puzzle: Puzzle,
    algorithm: Algorithm,
}

impl Scramble {
    /// Pairs an algorithm with the puzzle it scrambles.
    ///
    /// # Errors
    ///
    /// Returns the error from [`Algorithm::validate_for`] if any move is too
    /// deep for the puzzle.
    pub fn new(puzzle: Puzzle, algorithm: Algorithm) -> Result<Self, ScrambleError> {
        algorithm.validate_for(puzzle.layers())?;
        Ok(Self { puzzle, algorithm })
    }

    /// Pairs an algorithm with a puzzle without checking it.
    ///
    /// The caller must already know that every move fits `puzzle`; the
    /// generator guarantees this by only drawing depths up to the puzzle's
    /// limit.
    pub(crate) const fn from_validated(puzzle: Puzzle, algorithm: Algorithm) -> Self {
        Self { puzzle, algorithm }
    }

    /// The puzzle this scrambles.
    #[must_use]
    pub const fn puzzle(&self) -> Puzzle {
        self.puzzle
    }

    /// The moves, in the order they are made.
    #[must_use]
    pub const fn algorithm(&self) -> &Algorithm {
        &self.algorithm
    }

    /// The scramble as validated text in WCA notation, ready to store with a
    /// solve.
    ///
    /// # Errors
    ///
    /// Returns [`ScrambleError::Text`] if the text is empty (a scramble with
    /// no moves) or longer than [`ScrambleText`] allows.
    pub fn to_text(&self) -> Result<ScrambleText, ScrambleError> {
        ScrambleText::new(&self.algorithm.to_string()).map_err(ScrambleError::Text)
    }
}

#[cfg(test)]
mod tests {
    use cubeccino_core::CoreError;

    use super::*;
    use crate::notation::{Amount, Face, Move};

    fn alg(text: &str) -> Algorithm {
        text.parse()
            .expect("test algorithm should be valid notation")
    }

    #[test]
    fn new_accepts_an_algorithm_that_fits_the_puzzle() {
        let scramble = Scramble::new(Puzzle::Cube4x4, alg("R Uw' F2")).expect("fits a 4x4");
        assert_eq!(scramble.puzzle(), Puzzle::Cube4x4);
        assert_eq!(scramble.algorithm(), &alg("R Uw' F2"));
    }

    #[test]
    fn new_rejects_a_move_deeper_than_the_puzzle_allows() {
        assert_eq!(
            Scramble::new(Puzzle::Cube3x3, alg("R Rw")),
            Err(ScrambleError::DepthOutOfRange {
                depth: 2,
                layers: 3,
                max: 1,
            })
        );
    }

    #[test]
    fn to_text_is_the_algorithm_in_notation() {
        let scramble = Scramble::new(Puzzle::Cube3x3, alg("R U2  F'\nD")).expect("fits a 3x3");
        let text = scramble.to_text().expect("non-empty and short");
        assert_eq!(text.as_str(), "R U2 F' D");
        assert_eq!(text.as_str(), scramble.algorithm().to_string());
    }

    #[test]
    fn to_text_of_the_empty_scramble_is_rejected_as_empty_text() {
        let scramble = Scramble::new(Puzzle::Cube3x3, Algorithm::new(Vec::new()))
            .expect("the empty algorithm fits every puzzle");
        assert_eq!(
            scramble.to_text(),
            Err(ScrambleError::Text(CoreError::EmptyText))
        );
    }

    #[test]
    fn to_text_fits_the_longest_scramble_a_generator_produces() {
        // 100 moves on a 7x7, each in the longest spelling, `3Rw'`.
        let widest = Move::new(Face::R, 3, Amount::CounterClockwise).expect("depth 3 is valid");
        let scramble = Scramble::new(Puzzle::Cube7x7, Algorithm::new(vec![widest; 100]))
            .expect("depth 3 fits a 7x7");
        let text = scramble.to_text().expect("500 characters fit");
        assert_eq!(text.as_str().chars().count(), 100 * 4 + 99);
    }
}
