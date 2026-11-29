// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Move notation: faces, turn amounts, moves and algorithms.
//!
//! Text follows the WCA notation for `NxNxN` cubes (WCA Regulations, Article
//! 12a). Face moves `R`, `R'`, `R2` turn the outer layer (Regulation 12a1).
//! Outer block moves `nRw`, `nRw'`, `nRw2` turn the `n` outermost layers
//! (Regulation 12a2 and its clarification 12a2+), and `Rw` means `2Rw`; `1Rw`
//! is not valid notation. Rotations (`x`, `y`, `z`, Regulation 12a4) and any
//! other notation are deliberately not accepted, because scrambles do not use
//! them.
//!
//! The depth limit that [`Move::validate_for`] enforces, `layers / 2`, is a
//! scramble rule and is stricter than the notation: Regulation 12a2+ allows
//! `3Rw` on a 4x4.
//!
//! Parsing is exact and case-sensitive. [`Display`](fmt::Display) emits the
//! one canonical spelling (`Rw`, never `2Rw`), so `parse(display(m)) == m`
//! although `display(parse(s))` can differ from `s`.

use std::fmt;
use std::slice;
use std::str::FromStr;

use cubeccino_core::Puzzle;

use crate::error::ScrambleError;

/// The smallest layer count a depth can be checked against: the smallest
/// puzzle.
pub const MIN_LAYERS: u8 = Puzzle::Cube2x2.layers();
/// The largest layer count a depth can be checked against: the largest puzzle.
pub const MAX_LAYERS: u8 = Puzzle::Cube7x7.layers();

/// The smallest depth that may carry a numeric prefix: `2Rw` is valid for the
/// same move as `Rw`, while `1Rw` is not valid notation. Only depths of 3 and
/// more are written with a prefix by [`Display`](fmt::Display).
const MIN_PREFIXED_DEPTH: u8 = 2;

/// A face of the cube.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Face {
    /// The top face.
    U,
    /// The bottom face.
    D,
    /// The left face.
    L,
    /// The right face.
    R,
    /// The front face.
    F,
    /// The back face.
    B,
}

impl Face {
    /// Every face, in `U D L R F B` order.
    pub const ALL: [Self; 6] = [Self::U, Self::D, Self::L, Self::R, Self::F, Self::B];

    /// The axis this face turns about.
    #[must_use]
    pub const fn axis(self) -> Axis {
        match self {
            Self::U | Self::D => Axis::UD,
            Self::L | Self::R => Axis::LR,
            Self::F | Self::B => Axis::FB,
        }
    }

    const fn symbol(self) -> char {
        match self {
            Self::U => 'U',
            Self::D => 'D',
            Self::L => 'L',
            Self::R => 'R',
            Self::F => 'F',
            Self::B => 'B',
        }
    }

    const fn from_symbol(symbol: char) -> Option<Self> {
        match symbol {
            'U' => Some(Self::U),
            'D' => Some(Self::D),
            'L' => Some(Self::L),
            'R' => Some(Self::R),
            'F' => Some(Self::F),
            'B' => Some(Self::B),
            _ => None,
        }
    }
}

/// An axis of the cube; the two faces on it turn about the same line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Axis {
    /// The axis through the top and bottom faces.
    UD,
    /// The axis through the left and right faces.
    LR,
    /// The axis through the front and back faces.
    FB,
}

/// How far a move turns its layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Amount {
    /// A quarter turn clockwise, written with no suffix.
    Clockwise,
    /// A half turn, written with the suffix `2`.
    Double,
    /// A quarter turn counter-clockwise, written with the suffix `'`.
    CounterClockwise,
}

impl Amount {
    /// Every amount, clockwise first.
    pub const ALL: [Self; 3] = [Self::Clockwise, Self::Double, Self::CounterClockwise];

    /// The amount that undoes this one.
    #[must_use]
    pub const fn inverse(self) -> Self {
        match self {
            Self::Clockwise => Self::CounterClockwise,
            Self::Double => Self::Double,
            Self::CounterClockwise => Self::Clockwise,
        }
    }

    const fn suffix(self) -> &'static str {
        match self {
            Self::Clockwise => "",
            Self::Double => "2",
            Self::CounterClockwise => "'",
        }
    }
}

/// One turn of one face, possibly together with the layers beneath it.
///
/// The depth is the number of layers turned, counted from the face inwards:
/// 1 is the outer layer alone and 2 is the wide move `Rw`. It is never zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Move {
    face: Face,
    depth: u8,
    amount: Amount,
}

impl Move {
    /// Creates a move.
    ///
    /// # Errors
    ///
    /// Returns [`ScrambleError::ZeroDepth`] if `depth` is 0.
    pub const fn new(face: Face, depth: u8, amount: Amount) -> Result<Self, ScrambleError> {
        if depth == 0 {
            return Err(ScrambleError::ZeroDepth);
        }
        Ok(Self {
            face,
            depth,
            amount,
        })
    }

    /// The face being turned.
    #[must_use]
    pub const fn face(self) -> Face {
        self.face
    }

    /// The number of layers turned, from 1 (the outer layer) upwards.
    #[must_use]
    pub const fn depth(self) -> u8 {
        self.depth
    }

    /// How far the layers turn.
    #[must_use]
    pub const fn amount(self) -> Amount {
        self.amount
    }

    /// The move that undoes this one: same face and depth, opposite direction.
    #[must_use]
    pub const fn inverse(self) -> Self {
        Self {
            amount: self.amount.inverse(),
            ..self
        }
    }

    /// Checks that this move can be made on a cube with `layers` layers.
    ///
    /// # Errors
    ///
    /// Returns [`ScrambleError::LayersOutOfRange`] if `layers` is not 2 to 7,
    /// or [`ScrambleError::DepthOutOfRange`] if the depth is more than half
    /// the layer count: a deeper turn equals a shallower turn of the
    /// opposite face followed by a whole-cube rotation, so a scramble never
    /// needs one.
    pub fn validate_for(self, layers: u8) -> Result<(), ScrambleError> {
        let max = max_depth(layers)?;
        if self.depth > max {
            return Err(ScrambleError::DepthOutOfRange {
                depth: self.depth,
                layers,
                max,
            });
        }
        Ok(())
    }
}

/// The deepest move accepted on a cube with `layers` layers.
pub const fn max_depth(layers: u8) -> Result<u8, ScrambleError> {
    if layers < MIN_LAYERS || layers > MAX_LAYERS {
        return Err(ScrambleError::LayersOutOfRange { layers });
    }
    Ok(layers / 2)
}

impl fmt::Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let face = self.face.symbol();
        let suffix = self.amount.suffix();
        match self.depth {
            1 => write!(f, "{face}{suffix}"),
            2 => write!(f, "{face}w{suffix}"),
            depth => write!(f, "{depth}{face}w{suffix}"),
        }
    }
}

impl FromStr for Move {
    type Err = ScrambleError;

    fn from_str(token: &str) -> Result<Self, Self::Err> {
        parse_move(token).ok_or_else(|| ScrambleError::invalid_move(token))
    }
}

/// Parses one token, or returns `None` if it is not WCA notation for a face
/// move or an outer block move.
fn parse_move(token: &str) -> Option<Move> {
    let (body, amount) = token.strip_suffix('\'').map_or_else(
        || {
            token
                .strip_suffix('2')
                .map_or((token, Amount::Clockwise), |body| (body, Amount::Double))
        },
        |body| (body, Amount::CounterClockwise),
    );

    let (face, depth) = match body.strip_suffix('w') {
        None => (single_face(body)?, 1),
        Some(wide) => match single_face(wide) {
            Some(face) => (face, 2),
            None => parse_prefixed_wide(wide)?,
        },
    };
    Move::new(face, depth, amount).ok()
}

/// Parses a body that is exactly one face symbol.
fn single_face(text: &str) -> Option<Face> {
    let mut chars = text.chars();
    let symbol = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    Face::from_symbol(symbol)
}

/// Parses `<n><face>` where `<n>` is a decimal depth of at least 2 with no
/// leading zero.
fn parse_prefixed_wide(text: &str) -> Option<(Face, u8)> {
    let (face_start, symbol) = text.char_indices().next_back()?;
    let face = Face::from_symbol(symbol)?;
    let (digits, _) = text.split_at(face_start);
    if digits.starts_with('0') || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let depth: u8 = digits.parse().ok()?;
    (depth >= MIN_PREFIXED_DEPTH).then_some((face, depth))
}

/// A sequence of moves.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Algorithm(Vec<Move>);

impl Algorithm {
    /// Creates an algorithm from its moves.
    #[must_use]
    pub const fn new(moves: Vec<Move>) -> Self {
        Self(moves)
    }

    /// The moves, in the order they are made.
    #[must_use]
    pub fn moves(&self) -> &[Move] {
        &self.0
    }

    /// The number of moves.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the algorithm has no moves.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Iterates over the moves in the order they are made.
    pub fn iter(&self) -> slice::Iter<'_, Move> {
        self.0.iter()
    }

    /// The algorithm that undoes this one: the moves in reverse order, each
    /// inverted.
    #[must_use]
    pub fn inverse(&self) -> Self {
        Self(self.0.iter().rev().map(|mv| mv.inverse()).collect())
    }

    /// Checks that every move can be made on a cube with `layers` layers.
    ///
    /// # Errors
    ///
    /// Returns the error for the first move that fails
    /// [`Move::validate_for`]. An empty algorithm still rejects a layer count
    /// outside 2 to 7.
    pub fn validate_for(&self, layers: u8) -> Result<(), ScrambleError> {
        max_depth(layers)?;
        self.0.iter().try_for_each(|mv| mv.validate_for(layers))
    }
}

impl From<Vec<Move>> for Algorithm {
    fn from(moves: Vec<Move>) -> Self {
        Self(moves)
    }
}

impl<'a> IntoIterator for &'a Algorithm {
    type Item = &'a Move;
    type IntoIter = slice::Iter<'a, Move>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl fmt::Display for Algorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, mv) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{mv}")?;
        }
        Ok(())
    }
}

impl FromStr for Algorithm {
    type Err = ScrambleError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.split_whitespace()
            .map(str::parse)
            .collect::<Result<Vec<Move>, _>>()
            .map(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mv(text: &str) -> Move {
        text.parse().expect("test token should be valid notation")
    }

    fn alg(text: &str) -> Algorithm {
        text.parse()
            .expect("test algorithm should be valid notation")
    }

    fn invalid(token: &str) -> ScrambleError {
        ScrambleError::InvalidMove {
            token: token.to_owned(),
        }
    }

    #[test]
    fn face_all_lists_every_face_in_udlrfb_order() {
        assert_eq!(
            Face::ALL,
            [Face::U, Face::D, Face::L, Face::R, Face::F, Face::B]
        );
    }

    #[test]
    fn amount_all_lists_clockwise_double_counter_clockwise() {
        assert_eq!(
            Amount::ALL,
            [Amount::Clockwise, Amount::Double, Amount::CounterClockwise]
        );
    }

    #[test]
    fn face_axis_pairs_opposite_faces() {
        assert_eq!(Face::U.axis(), Axis::UD);
        assert_eq!(Face::D.axis(), Axis::UD);
        assert_eq!(Face::L.axis(), Axis::LR);
        assert_eq!(Face::R.axis(), Axis::LR);
        assert_eq!(Face::F.axis(), Axis::FB);
        assert_eq!(Face::B.axis(), Axis::FB);
    }

    #[test]
    fn move_new_rejects_zero_depth() {
        assert_eq!(
            Move::new(Face::R, 0, Amount::Clockwise),
            Err(ScrambleError::ZeroDepth)
        );
    }

    #[test]
    fn move_new_accessors_return_the_constructed_parts() {
        let built = Move::new(Face::F, 3, Amount::Double).expect("depth 3 is valid");
        assert_eq!(built.face(), Face::F);
        assert_eq!(built.depth(), 3);
        assert_eq!(built.amount(), Amount::Double);
    }

    #[test]
    fn parses_every_face_with_every_amount_at_the_outer_layer() {
        for face in Face::ALL {
            let symbol = face.symbol();
            assert_eq!(
                mv(&format!("{symbol}")),
                Move::new(face, 1, Amount::Clockwise).expect("depth 1")
            );
            assert_eq!(
                mv(&format!("{symbol}2")),
                Move::new(face, 1, Amount::Double).expect("depth 1")
            );
            assert_eq!(
                mv(&format!("{symbol}'")),
                Move::new(face, 1, Amount::CounterClockwise).expect("depth 1")
            );
        }
    }

    #[test]
    fn parses_wide_move_without_prefix_as_depth_two() {
        assert_eq!(mv("Rw").depth(), 2);
        assert_eq!(mv("Rw'").depth(), 2);
        assert_eq!(mv("Rw2").depth(), 2);
        assert_eq!(mv("Rw'").amount(), Amount::CounterClockwise);
        assert_eq!(mv("Rw2").amount(), Amount::Double);
    }

    #[test]
    fn parses_prefixed_wide_move_with_the_prefix_as_depth() {
        assert_eq!(mv("3Rw").depth(), 3);
        assert_eq!(mv("3Rw'").depth(), 3);
        assert_eq!(mv("3Rw2").depth(), 3);
        assert_eq!(mv("255Uw").depth(), 255);
        assert_eq!(mv("255Uw").face(), Face::U);
    }

    #[test]
    fn display_uses_canonical_spelling_for_each_depth_form() {
        assert_eq!(mv("R").to_string(), "R");
        assert_eq!(mv("R'").to_string(), "R'");
        assert_eq!(mv("R2").to_string(), "R2");
        assert_eq!(mv("Rw").to_string(), "Rw");
        assert_eq!(mv("Rw'").to_string(), "Rw'");
        assert_eq!(mv("Rw2").to_string(), "Rw2");
        assert_eq!(mv("3Rw").to_string(), "3Rw");
        assert_eq!(mv("3Rw'").to_string(), "3Rw'");
        assert_eq!(mv("3Rw2").to_string(), "3Rw2");
    }

    #[test]
    fn text_round_trips_for_every_face_amount_and_representative_depth() {
        for face in Face::ALL {
            let symbol = face.symbol();
            for suffix in ["", "'", "2"] {
                let forms = [
                    format!("{symbol}{suffix}"),
                    format!("{symbol}w{suffix}"),
                    format!("3{symbol}w{suffix}"),
                    format!("7{symbol}w{suffix}"),
                    format!("255{symbol}w{suffix}"),
                ];
                for text in forms {
                    assert_eq!(mv(&text).to_string(), text);
                }
            }
        }
    }

    #[test]
    fn move_round_trips_through_text_for_every_depth() {
        for face in Face::ALL {
            for amount in Amount::ALL {
                for depth in 1..=u8::MAX {
                    let original = Move::new(face, depth, amount).expect("depth is non-zero");
                    assert_eq!(original.to_string().parse::<Move>(), Ok(original));
                }
            }
        }
    }

    #[test]
    fn numeric_prefix_of_two_parses_as_depth_two_and_displays_as_rw() {
        for (token, canonical) in [
            ("2Rw", "Rw"),
            ("2Rw'", "Rw'"),
            ("2Rw2", "Rw2"),
            ("2Uw", "Uw"),
            ("2Bw'", "Bw'"),
        ] {
            let parsed = mv(token);
            assert_eq!(parsed.depth(), 2, "{token}");
            assert_eq!(parsed.to_string(), canonical, "{token}");
            assert_eq!(parsed, mv(canonical), "{token}");
        }
    }

    #[test]
    fn invalid_move_error_truncates_a_long_token() {
        let long = format!("{}Rw", "9".repeat(5_000));
        let Err(ScrambleError::InvalidMove { token }) = long.parse::<Move>() else {
            panic!("an oversized depth should be rejected");
        };
        assert_eq!(token, long.chars().take(32).collect::<String>());
        assert_eq!("R3".parse::<Move>(), Err(invalid("R3")));
    }

    #[test]
    fn move_rejects_malformed_tokens() {
        let tokens = [
            "",
            "R3",
            "R2'",
            "R'2",
            "Rw'2",
            "Rw2'",
            "R''",
            "R22",
            "3R",
            "3R'",
            "0Rw",
            "1Rw",
            "02Rw",
            "03Rw",
            "003Rw",
            "256Rw",
            "1000Rw",
            "+3Rw",
            "-3Rw",
            "3.0Rw",
            "r",
            "rw",
            "Rv",
            "RW",
            "x",
            "y",
            "z",
            "M",
            "E",
            "S",
            "R w",
            " R",
            "R ",
            "R\n",
            "Rww",
            "wR",
            "w",
            "'",
            "2",
            "Rw3",
            "R2w",
            "R'w",
            "33",
            "\u{FF32}",
            "R\u{301}",
            "3\u{FF32}w",
        ];
        for token in tokens {
            assert_eq!(
                token.parse::<Move>(),
                Err(invalid(token)),
                "token {token:?}"
            );
        }
    }

    #[test]
    fn move_inverse_swaps_quarter_turn_direction_and_keeps_double() {
        assert_eq!(mv("R").inverse(), mv("R'"));
        assert_eq!(mv("R'").inverse(), mv("R"));
        assert_eq!(mv("R2").inverse(), mv("R2"));
        assert_eq!(mv("3Uw").inverse(), mv("3Uw'"));
        assert_eq!(mv("Fw2").inverse(), mv("Fw2"));
    }

    #[test]
    fn move_inverse_of_inverse_is_identity() {
        for face in Face::ALL {
            for amount in Amount::ALL {
                for depth in [1, 2, 3, 255] {
                    let original = Move::new(face, depth, amount).expect("depth is non-zero");
                    assert_eq!(original.inverse().inverse(), original);
                }
            }
        }
    }

    #[test]
    fn algorithm_parses_moves_in_order() {
        let parsed = alg("R U R' U'");
        assert_eq!(parsed.moves(), [mv("R"), mv("U"), mv("R'"), mv("U'")]);
        assert_eq!(parsed.len(), 4);
        assert!(!parsed.is_empty());
    }

    #[test]
    fn algorithm_parse_of_empty_or_whitespace_input_is_the_empty_algorithm() {
        for text in ["", " ", "  \n\t "] {
            let parsed = alg(text);
            assert!(parsed.is_empty(), "text {text:?}");
            assert_eq!(parsed.len(), 0);
            assert_eq!(parsed, Algorithm::new(Vec::new()));
        }
    }

    #[test]
    fn empty_algorithm_displays_as_empty_string() {
        assert_eq!(Algorithm::new(Vec::new()).to_string(), "");
    }

    #[test]
    fn algorithm_display_joins_moves_with_single_spaces() {
        assert_eq!(alg("R U2 Rw' 3Fw").to_string(), "R U2 Rw' 3Fw");
    }

    #[test]
    fn algorithm_parse_normalises_multiple_whitespace_and_newlines() {
        let text = "  R   U2\nRw'\t\t3Fw \r\n";
        assert_eq!(alg(text).to_string(), "R U2 Rw' 3Fw");
    }

    #[test]
    fn algorithm_round_trips_through_text() {
        let text = "R U R' U' Fw2 3Bw' D2 L";
        let parsed = alg(text);
        assert_eq!(parsed.to_string(), text);
        assert_eq!(parsed.to_string().parse::<Algorithm>(), Ok(parsed));
    }

    #[test]
    fn algorithm_parse_fails_on_the_first_invalid_token() {
        assert_eq!("R U3 R4".parse::<Algorithm>(), Err(invalid("U3")));
        assert_eq!("R x".parse::<Algorithm>(), Err(invalid("x")));
        assert_eq!("R2' U".parse::<Algorithm>(), Err(invalid("R2'")));
    }

    #[test]
    fn algorithm_from_vec_matches_new() {
        let moves = vec![mv("R"), mv("U'")];
        assert_eq!(Algorithm::from(moves.clone()), Algorithm::new(moves));
    }

    #[test]
    fn algorithm_iterates_by_reference_in_order() {
        let parsed = alg("R U F");
        let collected: Vec<Move> = (&parsed).into_iter().copied().collect();
        assert_eq!(collected, parsed.moves());
        let mut count = 0;
        for item in &parsed {
            assert_eq!(*item, parsed.moves()[count]);
            count += 1;
        }
        assert_eq!(count, 3);
    }

    #[test]
    fn algorithm_inverse_reverses_order_and_inverts_each_move() {
        assert_eq!(alg("R U R' U'").inverse(), alg("U R U' R'"));
        assert_eq!(alg("R2 Fw 3Uw'").inverse(), alg("3Uw Fw' R2"));
        assert_eq!(alg("").inverse(), alg(""));
    }

    #[test]
    fn algorithm_inverse_of_inverse_is_identity() {
        for text in ["", "R", "R U R' U'", "Rw2 3Bw' D L2 Fw"] {
            let original = alg(text);
            assert_eq!(original.inverse().inverse(), original, "text {text:?}");
        }
    }

    #[test]
    fn validate_for_accepts_depth_up_to_half_the_layers_and_rejects_one_above() {
        let expected_max = [(2, 1), (3, 1), (4, 2), (5, 2), (6, 3), (7, 3)];
        for (layers, max) in expected_max {
            let deepest = Move::new(Face::R, max, Amount::Clockwise).expect("non-zero");
            let too_deep = Move::new(Face::R, max + 1, Amount::Clockwise).expect("non-zero");
            assert_eq!(deepest.validate_for(layers), Ok(()), "layers {layers}");
            assert_eq!(
                too_deep.validate_for(layers),
                Err(ScrambleError::DepthOutOfRange {
                    depth: max + 1,
                    layers,
                    max,
                }),
                "layers {layers}"
            );
            assert_eq!(Algorithm::new(vec![deepest]).validate_for(layers), Ok(()));
            assert_eq!(
                Algorithm::new(vec![deepest, too_deep]).validate_for(layers),
                Err(ScrambleError::DepthOutOfRange {
                    depth: max + 1,
                    layers,
                    max,
                }),
                "layers {layers}"
            );
        }
    }

    #[test]
    fn validate_for_rejects_unsupported_layer_counts() {
        let single = mv("R");
        let algorithm = alg("R U");
        for layers in [0, 1, 8, u8::MAX] {
            let expected = Err(ScrambleError::LayersOutOfRange { layers });
            assert_eq!(single.validate_for(layers), expected);
            assert_eq!(algorithm.validate_for(layers), expected);
            assert_eq!(Algorithm::new(Vec::new()).validate_for(layers), expected);
        }
    }

    #[test]
    fn algorithm_validate_for_reports_the_first_failing_move() {
        let algorithm = alg("R Rw 3Uw 4Fw");
        assert_eq!(
            algorithm.validate_for(5),
            Err(ScrambleError::DepthOutOfRange {
                depth: 3,
                layers: 5,
                max: 2,
            })
        );
        assert_eq!(
            algorithm.validate_for(7),
            Err(ScrambleError::DepthOutOfRange {
                depth: 4,
                layers: 7,
                max: 3,
            })
        );
    }

    #[test]
    fn algorithm_validate_for_accepts_the_empty_algorithm_on_a_supported_cube() {
        assert_eq!(Algorithm::new(Vec::new()).validate_for(3), Ok(()));
    }
}
