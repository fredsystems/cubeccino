// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The facelet model: every sticker of an `n`x`n`x`n` cube and the turns that
//! permute them.
//!
//! Turns are computed from sticker positions in space rather than from a
//! hand-written strip table per face. Each sticker has integer coordinates on
//! the surface of a cube spanning `0..=2n` on every axis (doubled so that cell
//! centres are odd integers). A layer turn rotates the stickers whose
//! coordinate along the turn axis lies in the turned layers, which is correct
//! for every layer count and depth without a case per size.

use std::iter;

use cubeccino_core::Puzzle;

use crate::error::ScrambleError;
use crate::notation::{Algorithm, Amount, Axis, Face, Move, max_depth};
use crate::scramble::Scramble;

/// The colour of a sticker, in the standard orientation: white on top, green
/// in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Color {
    /// The colour of the `U` face on a solved cube.
    White,
    /// The colour of the `D` face on a solved cube.
    Yellow,
    /// The colour of the `F` face on a solved cube.
    Green,
    /// The colour of the `B` face on a solved cube.
    Blue,
    /// The colour of the `R` face on a solved cube.
    Red,
    /// The colour of the `L` face on a solved cube.
    Orange,
}

impl Color {
    /// Every colour, in the order the variants are declared.
    pub const ALL: [Self; 6] = [
        Self::White,
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Red,
        Self::Orange,
    ];

    /// The colour a face has on a solved cube.
    const fn of_face(face: Face) -> Self {
        match face {
            Face::U => Self::White,
            Face::D => Self::Yellow,
            Face::F => Self::Green,
            Face::B => Self::Blue,
            Face::R => Self::Red,
            Face::L => Self::Orange,
        }
    }
}

/// The stickers of a cube with 2 to 7 layers.
///
/// Stickers are stored face by face in [`Face::ALL`] order, each face
/// row-major, so a cube with `n` layers holds `6 * n * n` stickers.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CubeState {
    layers: u8,
    facelets: Vec<Color>,
}

impl CubeState {
    /// A solved cube with the given number of layers.
    ///
    /// # Errors
    ///
    /// Returns [`ScrambleError::LayersOutOfRange`] if `layers` is not 2 to 7.
    pub fn solved(layers: u8) -> Result<Self, ScrambleError> {
        max_depth(layers)?;
        Ok(Self::solved_with_layers(layers))
    }

    /// A solved cube of the given puzzle's size.
    ///
    /// Every [`Puzzle`] has 2 to 7 layers, so unlike [`CubeState::solved`] this
    /// cannot fail.
    #[must_use]
    pub fn for_puzzle(puzzle: Puzzle) -> Self {
        Self::solved_with_layers(puzzle.layers())
    }

    /// Builds the solved cube for a layer count already known to be 2 to 7.
    fn solved_with_layers(layers: u8) -> Self {
        let cells = usize::from(layers) * usize::from(layers);
        let facelets = Face::ALL
            .iter()
            .flat_map(|&face| iter::repeat_n(Color::of_face(face), cells))
            .collect();
        Self { layers, facelets }
    }

    /// The number of layers along each edge.
    #[must_use]
    pub const fn layers(&self) -> u8 {
        self.layers
    }

    /// The stickers of one face, row-major: `layers` rows of `layers` cells,
    /// as seen looking at that face from outside the cube.
    ///
    /// Rows and columns are numbered from 0. The orientation of each face is
    /// that of the standard unfolded net:
    ///
    /// - `U`: row 0 is the edge touching `B`, column 0 touches `L` (`F` is
    ///   the bottom row).
    /// - `D`: row 0 touches `F`, column 0 touches `L`.
    /// - `F`: row 0 touches `U`, column 0 touches `L`.
    /// - `R`: row 0 touches `U`, column 0 touches `F`.
    /// - `B`: row 0 touches `U`, column 0 touches `R`.
    /// - `L`: row 0 touches `U`, column 0 touches `B`.
    #[must_use]
    pub fn face(&self, face: Face) -> &[Color] {
        let cells = usize::from(self.layers) * usize::from(self.layers);
        self.facelets
            .chunks_exact(cells)
            .nth(face_offset(face))
            .unwrap_or_default()
    }

    /// Whether every face is a single colour.
    ///
    /// The cube's orientation in space does not matter: turning the two
    /// outermost halves of an even cube in opposite directions rotates the
    /// whole cube, which is still solved.
    #[must_use]
    pub fn is_solved(&self) -> bool {
        let cells = usize::from(self.layers) * usize::from(self.layers);
        self.facelets
            .chunks_exact(cells)
            .all(|face| face.iter().all(|&sticker| Some(&sticker) == face.first()))
    }

    /// Makes one move.
    ///
    /// # Errors
    ///
    /// Returns the error from [`Move::validate_for`] if the move is too deep
    /// for this cube; the cube is left unchanged.
    pub fn apply(&mut self, mv: Move) -> Result<(), ScrambleError> {
        mv.validate_for(self.layers)?;
        self.turn(mv);
        Ok(())
    }

    /// Makes every move of an algorithm in order.
    ///
    /// # Errors
    ///
    /// Returns the error from [`Algorithm::validate_for`] if any move is too
    /// deep for this cube. The whole algorithm is validated first, so the cube
    /// is left unchanged on error.
    pub fn apply_all(&mut self, algorithm: &Algorithm) -> Result<(), ScrambleError> {
        algorithm.validate_for(self.layers)?;
        for &mv in algorithm {
            self.turn(mv);
        }
        Ok(())
    }

    /// The cube a scramble leaves behind: a solved cube of the scramble's
    /// puzzle with every move applied.
    ///
    /// A [`Scramble`] already guarantees that its moves fit its puzzle, so no
    /// depth needs checking here.
    pub(crate) fn scrambled(scramble: &Scramble) -> Self {
        let mut state = Self::for_puzzle(scramble.puzzle());
        for &mv in scramble.algorithm() {
            state.turn(mv);
        }
        state
    }

    /// Turns the layers of a move already checked against this cube.
    fn turn(&mut self, mv: Move) {
        let layers = usize::from(self.layers);
        let extent = 2 * layers;
        let face = mv.face();
        let axis = face.axis();
        let end = axis_end(face);
        // A layer is turned when its distance from the move's face is below
        // the depth, measured in doubled units.
        let turned_span = 2 * usize::from(mv.depth());
        let is_turned = |point: Point| {
            let along = point.along(axis);
            match end {
                AxisEnd::Positive => along + turned_span > extent,
                AxisEnd::Negative => along < turned_span,
            }
        };

        // Rotation is counted in quarter turns about the positive axis.
        // Clockwise seen from outside the face is a negative quarter turn
        // about the outward normal. On U, R and F the outward normal is the
        // positive axis, so that is three positive quarter turns; on D, L and
        // B it is the negative axis, so that is one positive quarter turn.
        let clockwise_quarters: u8 = match mv.amount() {
            Amount::Clockwise => 1,
            Amount::Double => 2,
            Amount::CounterClockwise => 3,
        };
        let forward = match end {
            AxisEnd::Positive => 3 * clockwise_quarters % 4,
            AxisEnd::Negative => clockwise_quarters,
        };
        // Each position takes the sticker that the opposite rotation would
        // bring to it, so gather from the source by turning backwards.
        let backward = (4 - forward) % 4;

        let next = sticker_points(layers)
            .zip(&self.facelets)
            .map(|(destination, &current)| {
                if !is_turned(destination) {
                    return current;
                }
                let source = (0..backward).fold(destination, |point, _| {
                    point.rotated_about_positive_axis(axis, extent)
                });
                // Every rotated point lands on the surface, so the lookup
                // cannot miss; keeping the current sticker keeps the function
                // total.
                facelet_index(source, layers)
                    .and_then(|index| self.facelets.get(index))
                    .copied()
                    .unwrap_or(current)
            })
            .collect();
        self.facelets = next;
    }
}

/// Which end of its axis a face lies on, in the coordinates used by
/// [`Point`]: `x` towards `R`, `y` towards `U`, `z` towards `F`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AxisEnd {
    /// The face is at the high end of its axis: `U`, `R` or `F`.
    Positive,
    /// The face is at the low end of its axis: `D`, `L` or `B`.
    Negative,
}

/// The end of its axis that a face lies on.
const fn axis_end(face: Face) -> AxisEnd {
    match face {
        Face::U | Face::R | Face::F => AxisEnd::Positive,
        Face::D | Face::L | Face::B => AxisEnd::Negative,
    }
}

/// Where a face's stickers start in the facelet list, following
/// [`Face::ALL`] order.
const fn face_offset(face: Face) -> usize {
    match face {
        Face::U => 0,
        Face::D => 1,
        Face::L => 2,
        Face::R => 3,
        Face::F => 4,
        Face::B => 5,
    }
}

/// A sticker position in doubled coordinates: each axis runs over `0..=2n`,
/// the sticker lies on a face plane (one coordinate is `0` or `2n`) and its
/// other two coordinates are odd.
#[derive(Debug, Clone, Copy)]
struct Point {
    /// Towards `R`.
    x: usize,
    /// Towards `U`.
    y: usize,
    /// Towards `F`.
    z: usize,
}

impl Point {
    /// The coordinate along an axis.
    const fn along(self, axis: Axis) -> usize {
        match axis {
            Axis::LR => self.x,
            Axis::UD => self.y,
            Axis::FB => self.z,
        }
    }

    /// This point turned a quarter turn about the positive half of `axis`
    /// (right-handed), around the cube centre at `extent / 2`.
    const fn rotated_about_positive_axis(self, axis: Axis, extent: usize) -> Self {
        match axis {
            Axis::LR => Self {
                x: self.x,
                y: extent.saturating_sub(self.z),
                z: self.y,
            },
            Axis::UD => Self {
                x: self.z,
                y: self.y,
                z: extent.saturating_sub(self.x),
            },
            Axis::FB => Self {
                x: extent.saturating_sub(self.y),
                y: self.x,
                z: self.z,
            },
        }
    }
}

/// The position of the sticker at `row`, `column` of `face`, following the
/// orientation documented on [`CubeState::face`].
const fn sticker_point(face: Face, layers: usize, row: usize, column: usize) -> Point {
    let extent = 2 * layers;
    let across = 2 * column + 1;
    let down = 2 * row + 1;
    // The same cells counted from the other side.
    let across_mirrored = extent.saturating_sub(across);
    let down_mirrored = extent.saturating_sub(down);
    match face {
        Face::U => Point {
            x: across,
            y: extent,
            z: down,
        },
        Face::D => Point {
            x: across,
            y: 0,
            z: down_mirrored,
        },
        Face::F => Point {
            x: across,
            y: down_mirrored,
            z: extent,
        },
        Face::R => Point {
            x: extent,
            y: down_mirrored,
            z: across_mirrored,
        },
        Face::B => Point {
            x: across_mirrored,
            y: down_mirrored,
            z: 0,
        },
        Face::L => Point {
            x: 0,
            y: down_mirrored,
            z: across,
        },
    }
}

/// Every sticker position, in facelet order.
fn sticker_points(layers: usize) -> impl Iterator<Item = Point> {
    Face::ALL.into_iter().flat_map(move |face| {
        (0..layers).flat_map(move |row| {
            (0..layers).map(move |column| sticker_point(face, layers, row, column))
        })
    })
}

/// The facelet index of a surface position, or `None` if the position is not
/// on a face plane.
fn facelet_index(point: Point, layers: usize) -> Option<usize> {
    let extent = 2 * layers;
    // Cell number counted from coordinate 0, and from the far side.
    let from_low = |value: usize| value / 2;
    let from_high = |value: usize| extent.saturating_sub(value) / 2;
    let (face, row, column) = if point.y == extent {
        (Face::U, from_low(point.z), from_low(point.x))
    } else if point.y == 0 {
        (Face::D, from_high(point.z), from_low(point.x))
    } else if point.z == extent {
        (Face::F, from_high(point.y), from_low(point.x))
    } else if point.z == 0 {
        (Face::B, from_high(point.y), from_high(point.x))
    } else if point.x == extent {
        (Face::R, from_high(point.y), from_high(point.z))
    } else if point.x == 0 {
        (Face::L, from_high(point.y), from_low(point.z))
    } else {
        return None;
    };
    Some(face_offset(face) * layers * layers + row * layers + column)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [u8; 6] = [2, 3, 4, 5, 6, 7];

    fn cube(layers: u8) -> CubeState {
        CubeState::solved(layers).expect("layer count is supported")
    }

    fn mv(text: &str) -> Move {
        text.parse().expect("test token should be valid notation")
    }

    fn alg(text: &str) -> Algorithm {
        text.parse()
            .expect("test algorithm should be valid notation")
    }

    fn run(layers: u8, text: &str) -> CubeState {
        let mut state = cube(layers);
        state
            .apply_all(&alg(text))
            .expect("test algorithm should fit the cube");
        state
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

    /// The solved colour of each face, written out independently of
    /// production code.
    fn solved_colour(face: Face) -> Color {
        match face {
            Face::U => Color::White,
            Face::D => Color::Yellow,
            Face::L => Color::Orange,
            Face::R => Color::Red,
            Face::F => Color::Green,
            Face::B => Color::Blue,
        }
    }

    #[test]
    fn color_all_lists_every_colour_in_declaration_order() {
        assert_eq!(
            Color::ALL,
            [
                Color::White,
                Color::Yellow,
                Color::Green,
                Color::Blue,
                Color::Red,
                Color::Orange
            ]
        );
    }

    #[test]
    fn solved_cube_has_one_uniform_colour_per_face_for_every_size() {
        for layers in SIZES {
            let state = cube(layers);
            let cells = usize::from(layers) * usize::from(layers);
            assert_eq!(state.layers(), layers);
            assert!(state.is_solved(), "layers {layers}");
            for face in Face::ALL {
                let stickers = state.face(face);
                assert_eq!(stickers.len(), cells, "layers {layers} face {face:?}");
                assert!(
                    stickers
                        .iter()
                        .all(|&sticker| sticker == solved_colour(face)),
                    "layers {layers} face {face:?}"
                );
            }
        }
    }

    #[test]
    fn solved_cube_stores_six_faces_of_layers_squared_stickers() {
        for layers in SIZES {
            let state = cube(layers);
            assert_eq!(
                state.facelets.len(),
                6 * usize::from(layers) * usize::from(layers)
            );
        }
    }

    #[test]
    fn for_puzzle_is_the_solved_cube_of_the_puzzles_size() {
        for puzzle in Puzzle::ALL {
            assert_eq!(
                CubeState::for_puzzle(puzzle),
                cube(puzzle.layers()),
                "{puzzle:?}"
            );
        }
    }

    #[test]
    fn solved_rejects_unsupported_layer_counts() {
        for layers in [0, 1, 8, u8::MAX] {
            assert_eq!(
                CubeState::solved(layers),
                Err(ScrambleError::LayersOutOfRange { layers })
            );
        }
    }

    #[test]
    fn axis_end_puts_u_r_and_f_at_the_positive_end() {
        for face in Face::ALL {
            let expected = if matches!(face, Face::U | Face::R | Face::F) {
                AxisEnd::Positive
            } else {
                AxisEnd::Negative
            };
            assert_eq!(axis_end(face), expected, "{face:?}");
        }
    }

    #[test]
    fn scrambled_matches_solved_plus_apply_all() {
        for puzzle in Puzzle::ALL {
            let scramble =
                Scramble::new(puzzle, alg("R U2 F' D B2 L'")).expect("fits every puzzle");
            let mut expected = cube(puzzle.layers());
            expected
                .apply_all(scramble.algorithm())
                .expect("moves fit the cube");
            assert_eq!(CubeState::scrambled(&scramble), expected, "{puzzle:?}");
        }
    }

    #[test]
    fn face_offsets_follow_face_all_order() {
        for (index, face) in Face::ALL.into_iter().enumerate() {
            assert_eq!(face_offset(face), index);
        }
    }

    #[test]
    fn every_valid_move_applied_four_times_is_the_identity() {
        for layers in SIZES {
            for face in Face::ALL {
                for amount in Amount::ALL {
                    for depth in 1..=layers / 2 {
                        let turn = Move::new(face, depth, amount).expect("depth is non-zero");
                        let mut state = cube(layers);
                        for _ in 0..4 {
                            state.apply(turn).expect("depth fits the cube");
                        }
                        assert_eq!(state, cube(layers), "layers {layers} move {turn}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_single_valid_move_leaves_the_cube_unsolved() {
        for layers in SIZES {
            for face in Face::ALL {
                for amount in Amount::ALL {
                    for depth in 1..=layers / 2 {
                        let turn = Move::new(face, depth, amount).expect("depth is non-zero");
                        let mut state = cube(layers);
                        state.apply(turn).expect("depth fits the cube");
                        assert!(!state.is_solved(), "layers {layers} move {turn}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_move_followed_by_its_inverse_is_the_identity() {
        for layers in SIZES {
            for face in Face::ALL {
                for amount in Amount::ALL {
                    for depth in 1..=layers / 2 {
                        let turn = Move::new(face, depth, amount).expect("depth is non-zero");
                        let mut state = cube(layers);
                        state.apply(turn).expect("depth fits the cube");
                        state.apply(turn.inverse()).expect("depth fits the cube");
                        assert_eq!(state, cube(layers), "layers {layers} move {turn}");
                    }
                }
            }
        }
    }

    #[test]
    fn r_u_r_prime_u_prime_has_order_six_on_cubes_from_3x3_to_7x7() {
        let commutator = alg("R U R' U'");
        for layers in 3..=7 {
            let mut state = cube(layers);
            for repeat in 1..=6 {
                state.apply_all(&commutator).expect("moves fit the cube");
                if repeat < 6 {
                    assert!(!state.is_solved(), "layers {layers} repeat {repeat}");
                }
            }
            assert_eq!(state, cube(layers), "layers {layers}");
        }
    }

    /// The smallest number of repeats after which `text` restores the cube.
    fn order_of(layers: u8, text: &str) -> Option<u32> {
        let steps = alg(text);
        let mut state = cube(layers);
        for repeats in 1..=1000 {
            state.apply_all(&steps).expect("moves fit the cube");
            if state == cube(layers) {
                return Some(repeats);
            }
        }
        None
    }

    #[test]
    fn r_u_has_order_105_on_a_3x3() {
        // Edges form a 7-cycle; corners a 5-cycle with a twist, order 15.
        assert_eq!(order_of(3, "R U"), Some(105));
    }

    #[test]
    fn r_u_has_order_15_on_a_2x2() {
        // Only the corners exist: a 5-cycle with a twist, order 15.
        assert_eq!(order_of(2, "R U"), Some(15));
    }

    /// A long scramble that only uses depths valid for `layers`.
    fn scramble_for(layers: u8) -> String {
        let base = "R U2 F' D B2 L' U R2 F2 D' B L U' R' F D2 L2 B' R";
        match layers {
            2 | 3 => base.to_owned(),
            4 | 5 => format!("{base} Rw U' Lw2 Fw Dw' Bw2 Uw Rw' Lw F2 Dw2 Bw'"),
            _ => format!("{base} 3Rw Uw' 3Lw2 Fw 3Dw' 3Bw2 3Uw 3Rw' Lw 3Fw2 Dw2 Bw'"),
        }
    }

    #[test]
    fn scramble_followed_by_its_inverse_is_solved_for_every_size() {
        for layers in SIZES {
            let scramble = alg(&scramble_for(layers));
            let mut state = cube(layers);
            state.apply_all(&scramble).expect("moves fit the cube");
            assert!(!state.is_solved(), "layers {layers}");
            state
                .apply_all(&scramble.inverse())
                .expect("moves fit the cube");
            assert_eq!(state, cube(layers), "layers {layers}");
        }
    }

    #[test]
    fn turning_both_outer_halves_in_opposite_directions_reorients_a_solved_cube() {
        for (layers, text) in [(2, "R L'"), (4, "Rw Lw'")] {
            let state = run(layers, text);
            assert!(state.is_solved(), "layers {layers}");
            assert_ne!(state, cube(layers), "layers {layers}");
        }
    }

    /// The side of a face that a turn's strip occupies.
    #[derive(Clone, Copy)]
    enum Side {
        Top,
        Bottom,
        Left,
        Right,
    }

    /// Paints the outer `depth` rows or columns on one side of a face.
    fn paint(state: &mut CubeState, face: Face, side: Side, depth: usize, colour: Color) {
        let layers = usize::from(state.layers);
        for row in 0..layers {
            for column in 0..layers {
                let inside = match side {
                    Side::Top => row < depth,
                    Side::Bottom => row >= layers - depth,
                    Side::Left => column < depth,
                    Side::Right => column >= layers - depth,
                };
                if inside {
                    state.facelets[face_offset(face) * layers * layers + row * layers + column] =
                        colour;
                }
            }
        }
    }

    /// For a clockwise turn of each face: the strips that receive stickers,
    /// as (receiving face, side, face the stickers came from). Each is one
    /// step of the cycle `A -> B` meaning "stickers on A move to B".
    ///
    /// - `U`: `F` top -> `L` top -> `B` top -> `R` top -> `F` top
    /// - `D`: `F` bottom -> `R` bottom -> `B` bottom -> `L` bottom -> `F` bottom
    /// - `R`: `F` right -> `U` right -> `B` left -> `D` right -> `F` right
    /// - `L`: `U` left -> `F` left -> `D` left -> `B` right -> `U` left
    /// - `F`: `U` bottom -> `R` left -> `D` top -> `L` right -> `U` bottom
    /// - `B`: `U` top -> `L` left -> `D` bottom -> `R` right -> `U` top
    const fn quarter_turn_receivers(face: Face) -> [(Face, Side, Face); 4] {
        match face {
            Face::U => [
                (Face::L, Side::Top, Face::F),
                (Face::B, Side::Top, Face::L),
                (Face::R, Side::Top, Face::B),
                (Face::F, Side::Top, Face::R),
            ],
            Face::D => [
                (Face::R, Side::Bottom, Face::F),
                (Face::B, Side::Bottom, Face::R),
                (Face::L, Side::Bottom, Face::B),
                (Face::F, Side::Bottom, Face::L),
            ],
            Face::R => [
                (Face::U, Side::Right, Face::F),
                (Face::B, Side::Left, Face::U),
                (Face::D, Side::Right, Face::B),
                (Face::F, Side::Right, Face::D),
            ],
            Face::L => [
                (Face::F, Side::Left, Face::U),
                (Face::D, Side::Left, Face::F),
                (Face::B, Side::Right, Face::D),
                (Face::U, Side::Left, Face::B),
            ],
            Face::F => [
                (Face::R, Side::Left, Face::U),
                (Face::D, Side::Top, Face::R),
                (Face::L, Side::Right, Face::D),
                (Face::U, Side::Bottom, Face::L),
            ],
            Face::B => [
                (Face::L, Side::Left, Face::U),
                (Face::D, Side::Bottom, Face::L),
                (Face::R, Side::Right, Face::D),
                (Face::U, Side::Top, Face::R),
            ],
        }
    }

    #[test]
    fn clockwise_turn_from_solved_moves_exactly_the_neighbouring_strips() {
        for layers in SIZES {
            for face in Face::ALL {
                for depth in 1..=layers / 2 {
                    let mut state = cube(layers);
                    state
                        .apply(Move::new(face, depth, Amount::Clockwise).expect("non-zero"))
                        .expect("depth fits the cube");

                    let mut expected = cube(layers);
                    for (receiver, side, source) in quarter_turn_receivers(face) {
                        paint(
                            &mut expected,
                            receiver,
                            side,
                            usize::from(depth),
                            solved_colour(source),
                        );
                    }
                    assert_eq!(
                        state, expected,
                        "layers {layers} face {face:?} depth {depth}"
                    );
                }
            }
        }
    }

    #[test]
    fn half_turn_from_solved_swaps_each_strip_with_the_one_opposite() {
        // R2 on a 3x3: the right columns of U, F, D and B exchange across the
        // cube, U with D and F with B.
        let state = run(3, "R2");
        let mut expected = cube(3);
        paint(&mut expected, Face::U, Side::Right, 1, Color::Yellow);
        paint(&mut expected, Face::D, Side::Right, 1, Color::White);
        paint(&mut expected, Face::F, Side::Right, 1, Color::Blue);
        paint(&mut expected, Face::B, Side::Left, 1, Color::Green);
        assert_eq!(state, expected);
    }

    #[test]
    fn counter_clockwise_turn_from_solved_runs_each_strip_cycle_backwards() {
        // R' on a 3x3 runs the R cycle backwards: F right <- U, U right <- B,
        // B left <- D, D right <- F.
        let state = run(3, "R'");
        let mut expected = cube(3);
        paint(&mut expected, Face::F, Side::Right, 1, Color::White);
        paint(&mut expected, Face::U, Side::Right, 1, Color::Blue);
        paint(&mut expected, Face::B, Side::Left, 1, Color::Yellow);
        paint(&mut expected, Face::D, Side::Right, 1, Color::Green);
        assert_eq!(state, expected);
    }

    // `R` then `F` on a 3x3, derived by hand. Faces are listed top row first.
    //
    // After `R` (F right col -> U right col -> B left col -> D right col -> F
    // right col; every source strip is a single colour, so order is moot):
    //   U = WWG/WWG/WWG   F = GGY/GGY/GGY   R = RRR/RRR/RRR
    //   B = WBB/WBB/WBB   D = YYB/YYB/YYB   L = OOO/OOO/OOO
    //
    // `F` turns the F face a quarter turn clockwise, so its right column
    // (Y, Y, Y) becomes its bottom row: GGG/GGG/YYY. The strips around it:
    //   U bottom row (W, W, G left to right) -> R left col top to bottom
    //     (the U-left sticker sits at the front-left-top corner and lands at
    //     the front-right-top corner, on R's top row);
    //   R left col (R, R, R) -> D top row;
    //   D top row (Y, Y, B left to right) -> L right col top to bottom;
    //   L right col (O, O, O) -> U bottom row.
    // so the order inside the strips that mix colours is W, W, G down R's
    // left column and Y, Y, B down L's right column.
    #[test]
    fn r_then_f_on_a_3x3_orders_each_mixed_strip_as_derived_by_hand() {
        let state = run(3, "R F");
        assert_eq!(state.face(Face::U), colours(&["WWG", "WWG", "OOO"]));
        assert_eq!(state.face(Face::F), colours(&["GGG", "GGG", "YYY"]));
        assert_eq!(state.face(Face::R), colours(&["WRR", "WRR", "GRR"]));
        assert_eq!(state.face(Face::B), colours(&["WBB", "WBB", "WBB"]));
        assert_eq!(state.face(Face::D), colours(&["RRR", "YYB", "YYB"]));
        assert_eq!(state.face(Face::L), colours(&["OOY", "OOY", "OOB"]));
    }

    #[test]
    fn apply_rejects_a_move_deeper_than_half_the_layers_and_leaves_the_cube_unchanged() {
        for (layers, text, max) in [(2, "Rw", 1), (3, "Rw", 1), (5, "3Rw", 2), (7, "4Rw", 3)] {
            let mut state = run(layers, "R U");
            let before = state.clone();
            assert_eq!(
                state.apply(mv(text)),
                Err(ScrambleError::DepthOutOfRange {
                    depth: mv(text).depth(),
                    layers,
                    max,
                }),
                "layers {layers}"
            );
            assert_eq!(state, before, "layers {layers}");
        }
    }

    #[test]
    fn apply_all_validates_the_whole_algorithm_before_turning_anything() {
        let mut state = run(3, "F D");
        let before = state.clone();
        assert_eq!(
            state.apply_all(&alg("R U Rw U'")),
            Err(ScrambleError::DepthOutOfRange {
                depth: 2,
                layers: 3,
                max: 1,
            })
        );
        assert_eq!(state, before);
    }

    #[test]
    fn apply_all_matches_applying_each_move_in_turn() {
        let text = "R U2 Fw' D 3Bw L'";
        let mut one_by_one = cube(7);
        for token in text.split_whitespace() {
            one_by_one.apply(mv(token)).expect("moves fit the cube");
        }
        assert_eq!(run(7, text), one_by_one);
    }

    #[test]
    fn apply_all_of_the_empty_algorithm_changes_nothing() {
        assert_eq!(run(4, ""), cube(4));
    }

    // The golden tests below all run `B <U-wide>' <R-wide> U`, where each wide
    // move has depth `d = layers / 2` (a plain turn on 2x2 and 3x3). Start with
    // every U sticker white, and track only what reaches the U face, using
    // these net orientations (see `CubeState::face`):
    //
    // 1. `B` (clockwise from behind): the U top row takes R's right column,
    //    which is red, and L's left column takes U's top row (white). U is now
    //    row 0 all red, the rest white.
    // 2. The U-wide move counter-clockwise: the U face rotates counter-clockwise
    //    so its top row becomes its left column: column 0 is all red. The top
    //    `d` rows of F take the same rows of L (L moves to F counter-
    //    clockwise): L's column 0 is white after step 1 and the rest orange, so
    //    each of F's top `d` rows is W, O, O, ... and the rest of F is green.
    // 3. The R-wide move clockwise: U's right `d` columns take F's right `d`
    //    columns, top to bottom, unchanged in order. F's columns 1 and up have
    //    orange in the top `d` rows and green below, so U's right `d` columns
    //    read O (d times) then G down each column. U's column 0 stays red; the
    //    columns between are still white.
    // 4. `U` clockwise: new(r, c) = old(n - 1 - c, r), so row 0 is old column 0
    //    read bottom to top: all red. Row r in the last `d` rows is old column
    //    r read bottom to top: G for the old rows at or below `d`, then O for the
    //    top `d` rows, that is G (n - d times) then O (d times). Every other row
    //    is old column r, all white.
    fn assert_golden(layers: u8, algorithm: &str, expected: &[&str]) {
        let state = run(layers, algorithm);
        assert_eq!(state.face(Face::U), colours(expected), "layers {layers}");
    }

    #[test]
    fn golden_u_face_of_a_2x2_after_b_u_prime_r_u() {
        // d = 1, n = 2. Step 3 leaves U = RO/RG; step 4 rotates it clockwise:
        // new row 0 = old column 0 bottom to top = R R, new row 1 = old
        // column 1 bottom to top = G O.
        assert_golden(2, "B U' R U", &["RR", "GO"]);
    }

    #[test]
    fn golden_u_face_of_a_3x3_after_b_u_prime_r_u() {
        // d = 1, n = 3. Step 3 leaves U columns (R, W, [O, G, G]); step 4 gives
        // row 0 R R R, row 1 W W W, row 2 = old column 2 bottom to top = G G O.
        assert_golden(3, "B U' R U", &["RRR", "WWW", "GGO"]);
    }

    #[test]
    fn golden_u_face_of_a_4x4_after_b_uw_prime_rw_u() {
        // d = 2, n = 4. Step 3 leaves U columns (R, W, [O, O, G, G], [O, O, G, G]);
        // step 4: rows 2 and 3 are old columns 2 and 3 bottom to top = G G O O.
        assert_golden(4, "B Uw' Rw U", &["RRRR", "WWWW", "GGOO", "GGOO"]);
    }

    #[test]
    fn golden_u_face_of_a_5x5_after_b_uw_prime_rw_u() {
        // d = 2, n = 5. Right columns 3 and 4 hold O, O, G, G, G; rows 3 and 4
        // of the result are those read bottom to top = G G G O O; the middle
        // columns 1 and 2 are white and become rows 1 and 2.
        assert_golden(
            5,
            "B Uw' Rw U",
            &["RRRRR", "WWWWW", "WWWWW", "GGGOO", "GGGOO"],
        );
    }

    #[test]
    fn golden_u_face_of_a_6x6_after_b_3uw_prime_3rw_u() {
        // d = 3, n = 6. Right columns 3, 4 and 5 hold O, O, O, G, G, G; rows 3 to
        // 5 of the result are those read bottom to top = G G G O O O; columns
        // 1 and 2 are white and become rows 1 and 2.
        assert_golden(
            6,
            "B 3Uw' 3Rw U",
            &["RRRRRR", "WWWWWW", "WWWWWW", "GGGOOO", "GGGOOO", "GGGOOO"],
        );
    }

    #[test]
    fn golden_u_face_of_a_7x7_after_b_3uw_prime_3rw_u() {
        // d = 3, n = 7. Right columns 4, 5 and 6 hold O, O, O, G, G, G, G; rows 4
        // to 6 of the result are those read bottom to top = G G G G O O O;
        // columns 1 to 3 are white and become rows 1 to 3.
        assert_golden(
            7,
            "B 3Uw' 3Rw U",
            &[
                "RRRRRRR", "WWWWWWW", "WWWWWWW", "WWWWWWW", "GGGGOOO", "GGGGOOO", "GGGGOOO",
            ],
        );
    }
}
