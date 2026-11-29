// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Random-move scramble generation.
//!
//! Each move is drawn uniformly from the faces and depths the puzzle allows,
//! with two restrictions that keep scrambles from being shorter than they
//! look:
//!
//! - Within a run of consecutive moves on the same axis, no (face, depth)
//!   pair repeats. A repeat would either cancel or merge with the earlier
//!   move, or be a reordering of commuting moves.
//! - On an even cube a half-depth move (depth `layers / 2`) is drawn only on
//!   `U`, `R` and `F`. Half-depth moves on opposite faces together turn the
//!   whole cube, so the move on `D`, `L` or `B` is the move on the opposite
//!   face plus a whole-cube rotation, and drawing both would be redundant
//!   (`Lw2 Rw'` is such a pair on a 4x4). TNoodle, the WCA's official
//!   scrambler, makes the same choice ("Skip turning the other halves of even
//!   sized cubes" in `CubePuzzle.CubeState.getScrambleSuccessors`,
//!   <https://github.com/thewca/tnoodle-lib>). It is a reference
//!   implementation, not a WCA regulation.

use cubeccino_core::Puzzle;
use rand::{Rng, RngExt};

use crate::notation::{Algorithm, Amount, Axis, Face, Move};
use crate::scramble::Scramble;

/// The number of moves in a scramble for `puzzle`.
const fn scramble_length(puzzle: Puzzle) -> usize {
    match puzzle {
        Puzzle::Cube2x2 => 11,
        Puzzle::Cube3x3 => 25,
        Puzzle::Cube4x4 => 40,
        Puzzle::Cube5x5 => 60,
        Puzzle::Cube6x6 => 80,
        Puzzle::Cube7x7 => 100,
    }
}

/// The deepest move drawn for `puzzle`: half the layers, since a deeper move
/// equals a shallower turn of the opposite face plus a whole-cube rotation.
const fn max_move_depth(puzzle: Puzzle) -> u8 {
    match puzzle {
        Puzzle::Cube2x2 | Puzzle::Cube3x3 => 1,
        Puzzle::Cube4x4 | Puzzle::Cube5x5 => 2,
        Puzzle::Cube6x6 | Puzzle::Cube7x7 => 3,
    }
}

/// Whether a candidate is a half-depth move on `D`, `L` or `B` of an even
/// cube, which the generator skips because it duplicates the opposite face's
/// half-depth move up to a whole-cube rotation.
const fn is_redundant_half_turn(puzzle: Puzzle, face: Face, depth: u8) -> bool {
    let even = puzzle.layers().is_multiple_of(2);
    even && depth == max_move_depth(puzzle) && matches!(face, Face::D | Face::L | Face::B)
}

/// Generates a random-move scramble for `puzzle`.
///
/// The length and the depths used depend on the puzzle: 11 moves of depth 1
/// on a 2x2, up to 100 moves of depths 1 to 3 on a 7x7. Within a run of
/// moves on one axis no (face, depth) pair repeats, and on even cubes the
/// half-depth moves are drawn only on `U`, `R` and `F` (so every move of a 2x2
/// scramble is on one of those faces), as TNoodle, the WCA's official
/// scrambler, does. All randomness comes from `rng`, so a seeded generator
/// gives a reproducible scramble.
#[must_use]
pub fn random_move_scramble<R: Rng + ?Sized>(puzzle: Puzzle, rng: &mut R) -> Scramble {
    let length = scramble_length(puzzle);
    let allowed = allowed_pairs(puzzle);
    let mut moves = Vec::with_capacity(length);
    // The axis of the current run of same-axis moves and the (face, depth)
    // pairs already used in it.
    let mut run_axis: Option<Axis> = None;
    let mut run: Vec<(Face, u8)> = Vec::new();

    for _ in 0..length {
        let candidates = candidates(&allowed, run_axis, &run);
        // The candidates always include every allowed pair on the other two
        // axes (at least one face each, even on a 2x2), so a draw only fails
        // if that invariant is broken; stopping early then gives a short
        // scramble rather than a panic.
        let Some(mv) = draw_move(&candidates, rng) else {
            break;
        };
        let axis = mv.face().axis();
        if run_axis != Some(axis) {
            run_axis = Some(axis);
            run.clear();
        }
        run.push((mv.face(), mv.depth()));
        moves.push(mv);
    }

    Scramble::from_validated(puzzle, Algorithm::new(moves))
}

/// Every (face, depth) pair `puzzle` allows, in `U D L R F B` order with depth
/// ascending within a face, leaving out the redundant half-depth moves of even
/// cubes.
fn allowed_pairs(puzzle: Puzzle) -> Vec<(Face, u8)> {
    Face::ALL
        .into_iter()
        .flat_map(|face| (1..=max_move_depth(puzzle)).map(move |depth| (face, depth)))
        .filter(|&(face, depth)| !is_redundant_half_turn(puzzle, face, depth))
        .collect()
}

/// The pairs from `allowed` that may come next, in the same order, leaving out
/// the pairs already used in the current same-axis run.
fn candidates(
    allowed: &[(Face, u8)],
    run_axis: Option<Axis>,
    run: &[(Face, u8)],
) -> Vec<(Face, u8)> {
    allowed
        .iter()
        .copied()
        .filter(|&(face, depth)| run_axis != Some(face.axis()) || !run.contains(&(face, depth)))
        .collect()
}

/// Picks one candidate uniformly, then an amount uniformly.
fn draw_move<R: Rng + ?Sized>(candidates: &[(Face, u8)], rng: &mut R) -> Option<Move> {
    if candidates.is_empty() {
        return None;
    }
    let &(face, depth) = candidates.get(rng.random_range(0..candidates.len()))?;
    let amount = *Amount::ALL.get(rng.random_range(0..Amount::ALL.len()))?;
    Move::new(face, depth, amount).ok()
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use rand::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    use super::*;

    const SAMPLE: usize = 10_000;
    const GOLDEN_SEED: u64 = 20_261_129;

    fn rng(seed: u64) -> ChaCha8Rng {
        ChaCha8Rng::seed_from_u64(seed)
    }

    /// A count as a float, for the frequency checks.
    fn as_f64(count: usize) -> f64 {
        f64::from(u32::try_from(count).expect("test counts fit in u32"))
    }

    /// The candidates for a puzzle after a run, built from its allowed pairs.
    fn candidates_for(
        puzzle: Puzzle,
        run_axis: Option<Axis>,
        run: &[(Face, u8)],
    ) -> Vec<(Face, u8)> {
        candidates(&allowed_pairs(puzzle), run_axis, run)
    }

    fn expected_length(puzzle: Puzzle) -> usize {
        match puzzle {
            Puzzle::Cube2x2 => 11,
            Puzzle::Cube3x3 => 25,
            Puzzle::Cube4x4 => 40,
            Puzzle::Cube5x5 => 60,
            Puzzle::Cube6x6 => 80,
            Puzzle::Cube7x7 => 100,
        }
    }

    #[test]
    fn scramble_lengths_follow_the_specified_table() {
        for puzzle in Puzzle::ALL {
            assert_eq!(scramble_length(puzzle), expected_length(puzzle));
        }
    }

    #[test]
    fn max_move_depth_is_half_the_layers() {
        for puzzle in Puzzle::ALL {
            assert_eq!(max_move_depth(puzzle), puzzle.layers() / 2, "{puzzle:?}");
        }
    }

    #[test]
    fn generated_scramble_has_the_exact_length_for_every_puzzle() {
        for puzzle in Puzzle::ALL {
            let scramble = random_move_scramble(puzzle, &mut rng(1));
            assert_eq!(scramble.puzzle(), puzzle);
            assert_eq!(
                scramble.algorithm().len(),
                expected_length(puzzle),
                "{puzzle:?}"
            );
        }
    }

    #[test]
    fn candidates_without_a_run_count_every_allowed_pair() {
        // Odd cubes offer 6 faces per depth; even cubes leave out the
        // half-depth moves on D, L and B.
        for (puzzle, count) in [
            (Puzzle::Cube2x2, 3),
            (Puzzle::Cube3x3, 6),
            (Puzzle::Cube4x4, 9),
            (Puzzle::Cube5x5, 12),
            (Puzzle::Cube6x6, 15),
            (Puzzle::Cube7x7, 18),
        ] {
            assert_eq!(candidates_for(puzzle, None, &[]).len(), count, "{puzzle:?}");
        }
    }

    #[test]
    fn candidates_exclude_only_pairs_already_used_on_the_same_axis() {
        // After U (depth 1) on a 4x4: U/1 is gone, D/1 is still allowed (D is
        // on the same axis but a different pair), and U/2 is still allowed.
        let run = [(Face::U, 1)];
        let list = candidates_for(Puzzle::Cube4x4, Some(Axis::UD), &run);
        assert!(!list.contains(&(Face::U, 1)));
        assert!(list.contains(&(Face::U, 2)));
        assert!(list.contains(&(Face::D, 1)));
        assert_eq!(list.len(), 8);
        // A run on another axis excludes nothing here.
        assert_eq!(
            candidates_for(Puzzle::Cube4x4, Some(Axis::LR), &run).len(),
            9
        );
        // The same run on a 5x5, where nothing is skipped for being half-depth.
        assert_eq!(
            candidates_for(Puzzle::Cube5x5, Some(Axis::UD), &run).len(),
            11
        );
    }

    #[test]
    fn candidates_for_a_2x2_are_only_u_r_and_f() {
        assert_eq!(
            candidates_for(Puzzle::Cube2x2, None, &[]),
            [(Face::U, 1), (Face::R, 1), (Face::F, 1)]
        );
    }

    #[test]
    fn candidates_for_a_4x4_skip_only_half_depth_moves_on_d_l_and_b() {
        assert_eq!(
            candidates_for(Puzzle::Cube4x4, None, &[]),
            [
                (Face::U, 1),
                (Face::U, 2),
                (Face::D, 1),
                (Face::L, 1),
                (Face::R, 1),
                (Face::R, 2),
                (Face::F, 1),
                (Face::F, 2),
                (Face::B, 1),
            ]
        );
    }

    #[test]
    fn candidates_for_odd_cubes_keep_every_face_at_every_depth() {
        for puzzle in [Puzzle::Cube3x3, Puzzle::Cube5x5, Puzzle::Cube7x7] {
            let list = candidates_for(puzzle, None, &[]);
            let depths = puzzle.layers() / 2;
            for face in Face::ALL {
                for depth in 1..=depths {
                    assert!(list.contains(&(face, depth)), "{puzzle:?} {face:?}{depth}");
                }
            }
        }
    }

    #[test]
    fn candidates_follow_face_order_then_depth() {
        assert_eq!(
            candidates_for(Puzzle::Cube5x5, None, &[])
                .into_iter()
                .take(5)
                .collect::<Vec<_>>(),
            [
                (Face::U, 1),
                (Face::U, 2),
                (Face::D, 1),
                (Face::D, 2),
                (Face::L, 1)
            ]
        );
    }

    #[test]
    fn draw_move_with_no_candidates_returns_none() {
        assert_eq!(draw_move(&[], &mut rng(1)), None);
    }

    /// Whether any (face, depth) pair repeats inside a maximal same-axis run.
    /// Written separately from the generator's own bookkeeping.
    fn has_repeat_within_an_axis_run(moves: &[Move]) -> bool {
        moves
            .chunk_by(|a, b| a.face().axis() == b.face().axis())
            .any(|run| {
                let distinct: HashSet<(Face, u8)> =
                    run.iter().map(|mv| (mv.face(), mv.depth())).collect();
                distinct.len() != run.len()
            })
    }

    #[test]
    fn repeat_checker_flags_a_pair_repeated_across_a_commuting_move() {
        let moves: Vec<Move> = ["U", "D", "U'"]
            .iter()
            .map(|token| token.parse().expect("valid token"))
            .collect();
        assert!(has_repeat_within_an_axis_run(&moves));
        let fine: Vec<Move> = ["U", "R", "U'"]
            .iter()
            .map(|token| token.parse().expect("valid token"))
            .collect();
        assert!(!has_repeat_within_an_axis_run(&fine));
    }

    #[test]
    fn ten_thousand_scrambles_per_puzzle_obey_every_rule() {
        for (stream, puzzle) in Puzzle::ALL.into_iter().enumerate() {
            let mut generator = rng(100 + u64::try_from(stream).expect("six puzzles"));
            let max_depth = puzzle.layers() / 2;
            let even = puzzle.layers() % 2 == 0;
            // Independent of the generator's own candidate list: every face and
            // depth, except half-depth moves on D, L and B of an even cube.
            let allowed_pairs: Vec<(Face, u8)> = Face::ALL
                .into_iter()
                .flat_map(|face| (1..=max_depth).map(move |depth| (face, depth)))
                .filter(|&(face, depth)| {
                    !(even && depth == max_depth && matches!(face, Face::D | Face::L | Face::B))
                })
                .collect();
            let mut faces_seen = HashSet::new();
            let mut depths_seen = HashSet::new();
            let mut amount_counts = [0_usize; 3];
            let mut total_moves = 0_usize;
            // The first move of a scramble has no same-axis run before it, so
            // its (face, depth) pair must be uniform over every pair.
            let mut first_move_counts: HashMap<(Face, u8), usize> = HashMap::new();

            for _ in 0..SAMPLE {
                let scramble = random_move_scramble(puzzle, &mut generator);
                let moves = scramble.algorithm().moves();

                assert_eq!(moves.len(), expected_length(puzzle), "{puzzle:?}");
                assert!(
                    !has_repeat_within_an_axis_run(moves),
                    "{puzzle:?}: {}",
                    scramble.algorithm()
                );
                assert!(
                    moves
                        .windows(2)
                        .all(|pair| (pair[0].face(), pair[0].depth())
                            != (pair[1].face(), pair[1].depth())),
                    "{puzzle:?}: {}",
                    scramble.algorithm()
                );
                assert_eq!(scramble.algorithm().validate_for(puzzle.layers()), Ok(()));
                assert_eq!(
                    Scramble::new(puzzle, scramble.algorithm().clone()),
                    Ok(scramble.clone())
                );
                assert!(moves.iter().all(|mv| mv.depth() <= max_depth));
                assert!(
                    moves
                        .iter()
                        .all(|mv| allowed_pairs.contains(&(mv.face(), mv.depth()))),
                    "{puzzle:?}: {}",
                    scramble.algorithm()
                );
                if let Some(first) = moves.first() {
                    *first_move_counts
                        .entry((first.face(), first.depth()))
                        .or_default() += 1;
                }

                for mv in moves {
                    faces_seen.insert(mv.face());
                    depths_seen.insert(mv.depth());
                    let slot = Amount::ALL
                        .iter()
                        .position(|&amount| amount == mv.amount())
                        .expect("every amount is listed");
                    amount_counts[slot] += 1;
                    total_moves += 1;
                }
            }

            // On a 2x2 every move is half-depth, so only U, R and F appear.
            let expected_faces: HashSet<Face> = if puzzle == Puzzle::Cube2x2 {
                HashSet::from([Face::U, Face::R, Face::F])
            } else {
                Face::ALL.into_iter().collect()
            };
            assert_eq!(faces_seen, expected_faces, "{puzzle:?}");
            assert_eq!(
                depths_seen,
                (1..=max_depth).collect::<HashSet<_>>(),
                "{puzzle:?}"
            );
            // Each amount's share must be within 0.5 percentage points of
            // 1/3: |count / total - 1/3| <= 0.005, that is
            // 1000 * |3 * count - total| <= 15 * total.
            for count in amount_counts {
                assert!(
                    1000 * (3 * count).abs_diff(total_moves) <= 15 * total_moves,
                    "{puzzle:?}: amount counts {amount_counts:?} of {total_moves}"
                );
            }

            assert_first_moves_uniform(puzzle, &allowed_pairs, &first_move_counts);
        }
    }

    /// Checks the first moves of a puzzle's scrambles against the allowed
    /// pairs.
    fn assert_first_moves_uniform(
        puzzle: Puzzle,
        allowed_pairs: &[(Face, u8)],
        first_move_counts: &HashMap<(Face, u8), usize>,
    ) {
        // Each allowed (face, depth) pair opens a scramble with
        // probability p = 1 / (number of allowed pairs); a pair that is
        // not allowed never does. Over N scrambles the observed share has
        // standard deviation sqrt(p (1 - p) / N); allow 5 of them, which a
        // uniform generator passes by a wide margin but a generator that
        // never draws one candidate (share 0, at least 24 deviations
        // away on every puzzle) does not.
        assert_eq!(
            allowed_pairs,
            candidates_for(puzzle, None, &[]),
            "{puzzle:?}"
        );
        assert!(
            first_move_counts
                .keys()
                .all(|pair| allowed_pairs.contains(pair)),
            "{puzzle:?}: a disallowed pair opened a scramble"
        );
        let pairs = as_f64(allowed_pairs.len());
        let sample = as_f64(SAMPLE);
        let expected_share = 1.0 / pairs;
        let allowed = 5.0 * (expected_share * (1.0 - expected_share) / sample).sqrt();
        for &(face, depth) in allowed_pairs {
            let count = first_move_counts.get(&(face, depth)).copied().unwrap_or(0);
            let share = as_f64(count) / sample;
            assert!(
                (share - expected_share).abs() <= allowed,
                "{puzzle:?} {face:?}{depth}: first-move share {share} vs {expected_share} (allowed {allowed})"
            );
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_scramble() {
        for puzzle in Puzzle::ALL {
            assert_eq!(
                random_move_scramble(puzzle, &mut rng(7)),
                random_move_scramble(puzzle, &mut rng(7)),
                "{puzzle:?}"
            );
        }
    }

    #[test]
    fn different_seeds_give_different_scrambles() {
        for puzzle in Puzzle::ALL {
            assert_ne!(
                random_move_scramble(puzzle, &mut rng(7)),
                random_move_scramble(puzzle, &mut rng(8)),
                "{puzzle:?}"
            );
        }
    }

    #[test]
    fn a_generated_scramble_converts_to_text_matching_its_algorithm() {
        for puzzle in Puzzle::ALL {
            let scramble = random_move_scramble(puzzle, &mut rng(3));
            let text = scramble.to_text().expect("generated scrambles fit");
            assert_eq!(text.as_str(), scramble.algorithm().to_string());
        }
    }

    // These strings pin the `rand` 0.10 sampling algorithm for
    // `random_range` and the generator's candidate order and draw order (face
    // and depth first, then amount). Changing either on purpose means
    // regenerating them.
    fn golden(puzzle: Puzzle) -> String {
        random_move_scramble(puzzle, &mut rng(GOLDEN_SEED))
            .to_text()
            .expect("generated scrambles fit")
            .as_str()
            .to_owned()
    }

    #[test]
    fn golden_scramble_for_2x2() {
        assert_eq!(golden(Puzzle::Cube2x2), "F2 R2 F' U2 F' U2 F2 R U' R F'");
    }

    #[test]
    fn golden_scramble_for_3x3() {
        assert_eq!(
            golden(Puzzle::Cube3x3),
            "B2 L2 F' U2 B' U2 B2 R U' D F' D2 B U2 F B' R L' F' B L R2 B R' \
            D"
        );
    }

    #[test]
    fn golden_scramble_for_4x4() {
        assert_eq!(
            golden(Puzzle::Cube4x4),
            "B2 R2 Rw' Uw2 B' U2 B2 Rw U' Uw Rw' D2 B Uw2 F Fw' B D' Rw' B R \
            L2 B Rw' D R2 B' D' Rw2 F' L2 D2 B2 U L B F Rw2 B' Uw2"
        );
    }

    #[test]
    fn golden_scramble_for_5x5() {
        assert_eq!(
            golden(Puzzle::Cube5x5),
            "B2 Lw2 Rw' Uw2 Bw' U2 Bw2 Rw U' Uw Rw' Dw2 Bw Uw2 Fw B' Bw Dw' \
            R' B R L2 B Rw' Dw Lw2 Bw' Dw' R2 Rw' Dw2 L2 Bw2 Uw L B Fw Rw2 \
            Bw' D2 Uw2 U2 B' L' F Dw2 Uw D' F D2 Uw2 R2 F Lw2 Fw2 Dw' Bw2 B' \
            L' Bw"
        );
    }

    #[test]
    fn golden_scramble_for_6x6() {
        assert_eq!(
            golden(Puzzle::Cube6x6),
            "B2 R2 3Rw' 3Uw2 Bw' U2 B2 3Rw U' Uw 3Rw' Dw2 Bw 3Uw2 Fw 3Fw' B \
            L' Rw' B Rw Lw2 B 3Rw' Dw Lw2 Bw' Dw' Rw2 3Rw' L2 D2 Bw2 Uw L B \
            Fw 3Rw2 B' 3Uw2 D2 U2 B' Lw' F Dw2 Uw D' F 3Uw2 D2 Rw2 F R2 3Fw2 \
            Dw' Bw2 B' L' Bw Dw 3Rw2 3Uw2 D' U2 3Rw2 Rw' D' Bw Dw2 3Rw2 Lw' \
            L2 3Uw' Bw' Dw2 Bw2 3Rw Lw2 L'"
        );
    }

    #[test]
    fn golden_scramble_for_7x7() {
        assert_eq!(
            golden(Puzzle::Cube7x7),
            "Bw2 3Lw2 3Rw' 3Uw2 3Bw' U2 Bw2 3Rw U' Uw Rw' L2 3Bw D2 Fw B' Bw \
            L' R' Bw Rw Lw2 Bw 3Rw' Dw Lw2 3Bw' 3Dw' R2 3Rw' L2 Dw2 3Bw2 3Uw \
            L Bw 3Fw 3Rw2 Bw' D2 3Uw2 U2 B' Lw' F 3Dw2 3Uw D' F D2 3Uw2 R2 \
            Fw 3Lw2 3Fw2 Dw' Bw2 3Bw' L' Bw 3Dw Rw2 D2 3Uw' Uw2 3Rw2 Rw' Dw' \
            3Bw 3Dw2 Rw2 3Lw' Lw2 D' 3Bw' 3Dw2 Bw2 3Rw 3Lw2 L' F2 Bw' 3Bw' \
            Lw2 R2 D U' Rw2 3Bw2 R' 3Rw' Uw D2 L B 3Fw' F Dw2 D 3Uw"
        );
    }
}
