// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! A user's physical cube.

use serde::{Deserialize, Serialize};

use crate::{Comment, CubeId, CubeName, Puzzle};

/// Whether a cube is still in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CubeStatus {
    /// In regular use and offered when recording a solve.
    Active,
    /// No longer used; its past solves are kept.
    Retired,
}

/// One of a user's physical cubes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cube {
    /// Unique identifier.
    pub id: CubeId,
    /// The puzzle this cube is.
    pub puzzle: Puzzle,
    /// The name the user gave the cube.
    pub name: CubeName,
    /// The manufacturer or model, absent rather than empty when unknown.
    pub brand: Option<CubeName>,
    /// Free-form notes, absent rather than empty when there are none.
    pub notes: Option<Comment>,
    /// Whether the cube is still in use.
    pub status: CubeStatus,
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    const ID: &str = "018f3b3e-7c1a-7d2b-9a4e-5b6c7d8e9f01";

    fn sample() -> Cube {
        Cube {
            id: CubeId::from_uuid(Uuid::parse_str(ID).unwrap()),
            puzzle: Puzzle::Cube3x3,
            name: CubeName::new("Main").unwrap(),
            brand: Some(CubeName::new("GAN 14").unwrap()),
            notes: Some(Comment::new("Lubed weekly").unwrap()),
            status: CubeStatus::Active,
        }
    }

    #[test]
    fn status_serialises_to_snake_case_names() {
        let cases = [
            (CubeStatus::Active, "\"active\""),
            (CubeStatus::Retired, "\"retired\""),
        ];
        for (status, wire) in cases {
            assert_eq!(serde_json::to_string(&status).unwrap(), wire);
            assert_eq!(serde_json::from_str::<CubeStatus>(wire).unwrap(), status);
        }
    }

    #[test]
    fn cube_serialises_to_the_expected_json_and_round_trips() {
        let cube = sample();
        let json = serde_json::to_string(&cube).unwrap();
        assert_eq!(
            json,
            format!(
                r#"{{"id":"{ID}","puzzle":"333","name":"Main","brand":"GAN 14","notes":"Lubed weekly","status":"active"}}"#
            )
        );
        assert_eq!(serde_json::from_str::<Cube>(&json).unwrap(), cube);
    }

    #[test]
    fn cube_without_brand_or_notes_round_trips() {
        let cube = Cube {
            brand: None,
            notes: None,
            status: CubeStatus::Retired,
            ..sample()
        };
        let json = serde_json::to_string(&cube).unwrap();
        assert!(json.contains(r#""brand":null"#));
        assert!(json.contains(r#""notes":null"#));
        assert_eq!(serde_json::from_str::<Cube>(&json).unwrap(), cube);
    }

    #[test]
    fn deserialising_a_cube_with_an_empty_name_fails() {
        let json = format!(
            r#"{{"id":"{ID}","puzzle":"333","name":"  ","brand":null,"notes":null,"status":"active"}}"#
        );
        assert!(serde_json::from_str::<Cube>(&json).is_err());
    }
}
