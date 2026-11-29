// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The puzzle-level entry points: choose a kind of scramble, generate it, and
//! preview the cube it leaves behind.

use cubeccino_core::Puzzle;
use rand::Rng;

use crate::cube::CubeState;
use crate::error::ScrambleError;
use crate::random_move::random_move_scramble;
use crate::scramble::Scramble;

/// How a scramble is produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrambleKind {
    /// A random sequence of moves, constrained so consecutive moves do not
    /// cancel or merge.
    RandomMove,
    /// A uniformly random reachable state, reached by a short solution. Not
    /// implemented yet: asking for it fails with
    /// [`ScrambleError::Unsupported`].
    RandomState,
}

impl ScrambleKind {
    /// Every kind of scramble.
    pub const ALL: [Self; 2] = [Self::RandomMove, Self::RandomState];

    /// A lowercase name for messages, such as `"random-move"`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::RandomMove => "random-move",
            Self::RandomState => "random-state",
        }
    }
}

/// Generates a scramble of the given kind for `puzzle`.
///
/// # Errors
///
/// Returns [`ScrambleError::Unsupported`] for a kind that is not implemented,
/// which is currently [`ScrambleKind::RandomState`] for every puzzle. No
/// randomness is drawn in that case.
pub fn generate<R: Rng + ?Sized>(
    puzzle: Puzzle,
    kind: ScrambleKind,
    rng: &mut R,
) -> Result<Scramble, ScrambleError> {
    match kind {
        ScrambleKind::RandomMove => Ok(random_move_scramble(puzzle, rng)),
        ScrambleKind::RandomState => Err(ScrambleError::Unsupported { puzzle, kind }),
    }
}

/// The cube a scramble leaves behind: a solved cube of the scramble's puzzle
/// with every move applied.
#[must_use]
pub fn preview(scramble: &Scramble) -> CubeState {
    let mut state = CubeState::for_puzzle(scramble.puzzle());
    state.apply_scramble(scramble);
    state
}

#[cfg(test)]
mod tests {
    use rand::{RngExt, SeedableRng};
    use rand_chacha::ChaCha8Rng;

    use super::*;
    use crate::cube::Color;
    use crate::notation::{Algorithm, Face};

    fn rng(seed: u64) -> ChaCha8Rng {
        ChaCha8Rng::seed_from_u64(seed)
    }

    fn alg(text: &str) -> Algorithm {
        text.parse()
            .expect("test algorithm should be valid notation")
    }

    fn scramble(puzzle: Puzzle, text: &str) -> Scramble {
        Scramble::new(puzzle, alg(text)).expect("test scramble should fit the puzzle")
    }

    /// Maps `W Y G B R O` to white, yellow, green, blue, red, orange.
    fn colours(rows: &[&str]) -> Vec<Color> {
        rows.iter()
            .flat_map(|row| row.chars())
            .map(|letter| match letter {
                'W' => Color::White,
                'Y' => Color::Yellow,
                'G' => Color::Green,
                'B' => Color::Blue,
                'R' => Color::Red,
                'O' => Color::Orange,
                other => panic!("unknown colour letter {other:?}"),
            })
            .collect()
    }

    #[test]
    fn scramble_kind_all_lists_every_kind() {
        assert_eq!(
            ScrambleKind::ALL,
            [ScrambleKind::RandomMove, ScrambleKind::RandomState]
        );
    }

    #[test]
    fn scramble_kind_names_are_lowercase_and_hyphenated() {
        assert_eq!(ScrambleKind::RandomMove.name(), "random-move");
        assert_eq!(ScrambleKind::RandomState.name(), "random-state");
    }

    #[test]
    fn generate_random_move_matches_the_random_move_generator() {
        for puzzle in Puzzle::ALL {
            assert_eq!(
                generate(puzzle, ScrambleKind::RandomMove, &mut rng(5)),
                Ok(random_move_scramble(puzzle, &mut rng(5))),
                "{puzzle:?}"
            );
        }
    }

    #[test]
    fn generate_random_state_is_unsupported_for_every_puzzle() {
        for puzzle in Puzzle::ALL {
            assert_eq!(
                generate(puzzle, ScrambleKind::RandomState, &mut rng(5)),
                Err(ScrambleError::Unsupported {
                    puzzle,
                    kind: ScrambleKind::RandomState,
                }),
                "{puzzle:?}"
            );
        }
    }

    #[test]
    fn generate_random_state_does_not_draw_from_the_rng() {
        for puzzle in Puzzle::ALL {
            let mut used = rng(9);
            assert!(generate(puzzle, ScrambleKind::RandomState, &mut used).is_err());
            let mut fresh = rng(9);
            assert_eq!(used.random::<u64>(), fresh.random::<u64>(), "{puzzle:?}");
            assert_eq!(
                random_move_scramble(puzzle, &mut used),
                random_move_scramble(puzzle, &mut fresh),
                "{puzzle:?}"
            );
        }
    }

    #[test]
    fn preview_of_r_f_on_a_3x3_shows_the_hand_derived_faces() {
        let state = preview(&scramble(Puzzle::Cube3x3, "R F"));
        assert_eq!(state.face(Face::U), colours(&["WWG", "WWG", "OOO"]));
        assert_eq!(state.face(Face::F), colours(&["GGG", "GGG", "YYY"]));
        assert_eq!(state.face(Face::R), colours(&["WRR", "WRR", "GRR"]));
        assert_eq!(state.face(Face::B), colours(&["WBB", "WBB", "WBB"]));
        assert_eq!(state.face(Face::D), colours(&["RRR", "YYB", "YYB"]));
        assert_eq!(state.face(Face::L), colours(&["OOY", "OOY", "OOB"]));
    }

    #[test]
    fn preview_of_b_uw_prime_rw_u_on_a_4x4_has_the_golden_u_face() {
        let state = preview(&scramble(Puzzle::Cube4x4, "B Uw' Rw U"));
        assert_eq!(
            state.face(Face::U),
            colours(&["RRRR", "WWWW", "GGOO", "GGOO"])
        );
    }

    #[test]
    fn preview_of_the_empty_scramble_is_the_solved_cube() {
        let empty = Scramble::new(Puzzle::Cube5x5, Algorithm::new(Vec::new()))
            .expect("the empty algorithm fits every puzzle");
        assert_eq!(preview(&empty), CubeState::for_puzzle(Puzzle::Cube5x5));
    }

    #[test]
    fn preview_of_a_generated_scramble_matches_solved_plus_apply_all() {
        for puzzle in Puzzle::ALL {
            let generated = generate(puzzle, ScrambleKind::RandomMove, &mut rng(21))
                .expect("random-move scrambles are supported");
            let mut expected = CubeState::solved(puzzle.layers()).expect("supported layer count");
            expected
                .apply_all(generated.algorithm())
                .expect("generated moves fit the puzzle");
            let shown = preview(&generated);
            assert_eq!(shown.layers(), puzzle.layers(), "{puzzle:?}");
            assert_eq!(shown, expected, "{puzzle:?}");
            assert!(!shown.is_solved(), "{puzzle:?}");
        }
    }

    #[test]
    fn applying_the_inverse_of_a_generated_scramble_to_its_preview_solves_the_cube() {
        for puzzle in Puzzle::ALL {
            let generated = generate(puzzle, ScrambleKind::RandomMove, &mut rng(22))
                .expect("random-move scrambles are supported");
            let mut shown = preview(&generated);
            shown
                .apply_all(&generated.algorithm().inverse())
                .expect("inverse moves fit the puzzle");
            assert_eq!(shown, CubeState::for_puzzle(puzzle), "{puzzle:?}");
        }
    }
}
