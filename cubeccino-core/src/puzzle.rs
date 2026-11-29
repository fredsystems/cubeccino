// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The speedsolving puzzles Cubeccino supports.

use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::CoreError;

/// A supported `NxNxN` cube.
///
/// Each variant is identified on the wire, in storage and by [`FromStr`] with
/// its WCA event identifier (`"222"` through `"777"`), the same identifiers
/// the WCA uses for its events. Using them keeps stored data and exports
/// interchangeable with WCA tooling.
///
/// Puzzles are ordered smallest to largest, matching [`Puzzle::ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Puzzle {
    /// The 2x2x2 cube.
    #[serde(rename = "222")]
    Cube2x2,
    /// The 3x3x3 cube.
    #[serde(rename = "333")]
    Cube3x3,
    /// The 4x4x4 cube.
    #[serde(rename = "444")]
    Cube4x4,
    /// The 5x5x5 cube.
    #[serde(rename = "555")]
    Cube5x5,
    /// The 6x6x6 cube.
    #[serde(rename = "666")]
    Cube6x6,
    /// The 7x7x7 cube.
    #[serde(rename = "777")]
    Cube7x7,
}

impl Puzzle {
    /// Every supported puzzle, smallest first.
    pub const ALL: [Self; 6] = [
        Self::Cube2x2,
        Self::Cube3x3,
        Self::Cube4x4,
        Self::Cube5x5,
        Self::Cube6x6,
        Self::Cube7x7,
    ];

    /// The number of layers along one edge of the cube (2 to 7).
    #[must_use]
    pub const fn layers(self) -> u8 {
        match self {
            Self::Cube2x2 => 2,
            Self::Cube3x3 => 3,
            Self::Cube4x4 => 4,
            Self::Cube5x5 => 5,
            Self::Cube6x6 => 6,
            Self::Cube7x7 => 7,
        }
    }

    /// The WCA event identifier, such as `"333"`.
    #[must_use]
    pub const fn wca_event_id(self) -> &'static str {
        match self {
            Self::Cube2x2 => "222",
            Self::Cube3x3 => "333",
            Self::Cube4x4 => "444",
            Self::Cube5x5 => "555",
            Self::Cube6x6 => "666",
            Self::Cube7x7 => "777",
        }
    }

    /// The name shown to users, such as `"3x3"`.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Cube2x2 => "2x2",
            Self::Cube3x3 => "3x3",
            Self::Cube4x4 => "4x4",
            Self::Cube5x5 => "5x5",
            Self::Cube6x6 => "6x6",
            Self::Cube7x7 => "7x7",
        }
    }
}

impl FromStr for Puzzle {
    type Err = CoreError;

    /// Parses a WCA event identifier. Matching is exact: no trimming and
    /// case-sensitive.
    fn from_str(id: &str) -> Result<Self, Self::Err> {
        match id {
            "222" => Ok(Self::Cube2x2),
            "333" => Ok(Self::Cube3x3),
            "444" => Ok(Self::Cube4x4),
            "555" => Ok(Self::Cube5x5),
            "666" => Ok(Self::Cube6x6),
            "777" => Ok(Self::Cube7x7),
            _ => Err(CoreError::UnknownPuzzle { id: id.to_owned() }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_lists_every_puzzle_smallest_first() {
        assert_eq!(
            Puzzle::ALL,
            [
                Puzzle::Cube2x2,
                Puzzle::Cube3x3,
                Puzzle::Cube4x4,
                Puzzle::Cube5x5,
                Puzzle::Cube6x6,
                Puzzle::Cube7x7,
            ]
        );
    }

    #[test]
    fn puzzles_order_smallest_to_largest_matching_all() {
        assert!(Puzzle::ALL.windows(2).all(|pair| pair[0] < pair[1]));
        let mut sorted = Puzzle::ALL;
        sorted.reverse();
        sorted.sort();
        assert_eq!(sorted, Puzzle::ALL);
    }

    #[test]
    fn layers_map_to_two_through_seven() {
        let layers: Vec<u8> = Puzzle::ALL.iter().map(|p| p.layers()).collect();
        assert_eq!(layers, vec![2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn wca_event_ids_are_the_layer_count_repeated_three_times() {
        let ids: Vec<&str> = Puzzle::ALL.iter().map(|p| p.wca_event_id()).collect();
        assert_eq!(ids, vec!["222", "333", "444", "555", "666", "777"]);
    }

    #[test]
    fn display_names_use_the_nxn_form() {
        let names: Vec<&str> = Puzzle::ALL.iter().map(|p| p.display_name()).collect();
        assert_eq!(names, vec!["2x2", "3x3", "4x4", "5x5", "6x6", "7x7"]);
    }

    #[test]
    fn from_str_round_trips_every_event_id() {
        for puzzle in Puzzle::ALL {
            assert_eq!(puzzle.wca_event_id().parse::<Puzzle>(), Ok(puzzle));
        }
    }

    #[test]
    fn serde_wire_string_equals_the_wca_event_id() {
        for puzzle in Puzzle::ALL {
            let wire = format!("\"{}\"", puzzle.wca_event_id());
            assert_eq!(serde_json::to_string(&puzzle).unwrap(), wire);
            assert_eq!(serde_json::from_str::<Puzzle>(&wire).unwrap(), puzzle);
        }
    }

    #[test]
    fn unknown_ids_are_rejected_carrying_the_input() {
        for input in ["333oh", "", " 333", "3x3", "0333"] {
            assert_eq!(
                input.parse::<Puzzle>(),
                Err(CoreError::UnknownPuzzle {
                    id: input.to_owned()
                })
            );
        }
    }

    #[test]
    fn unknown_wire_string_fails_to_deserialise() {
        assert!(serde_json::from_str::<Puzzle>("\"333oh\"").is_err());
        assert!(serde_json::from_str::<Puzzle>("\"Cube3x3\"").is_err());
    }

    #[test]
    fn unknown_puzzle_error_message_quotes_the_id() {
        let err = "bogus".parse::<Puzzle>().unwrap_err();
        assert_eq!(err.to_string(), "unknown puzzle id \"bogus\"");
    }
}
