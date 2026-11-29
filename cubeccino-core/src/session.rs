// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! A practice session.

use serde::{Deserialize, Serialize};

use crate::{Puzzle, SessionId, SessionName, UtcMillis};

/// A named run of solves on one puzzle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Unique identifier.
    pub id: SessionId,
    /// The puzzle this session is for.
    pub puzzle: Puzzle,
    /// The name the user gave the session.
    pub name: SessionName,
    /// When the session was created.
    pub created_at: UtcMillis,
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    const ID: &str = "018f3b3e-7c1a-7d2b-9a4e-5b6c7d8e9f02";

    fn sample() -> Session {
        Session {
            id: SessionId::from_uuid(Uuid::parse_str(ID).unwrap()),
            puzzle: Puzzle::Cube4x4,
            name: SessionName::new("Evening practice").unwrap(),
            created_at: UtcMillis::from_millis(1_764_374_400_000),
        }
    }

    #[test]
    fn session_serialises_to_the_expected_json_and_round_trips() {
        let session = sample();
        let json = serde_json::to_string(&session).unwrap();
        assert_eq!(
            json,
            format!(
                r#"{{"id":"{ID}","puzzle":"444","name":"Evening practice","created_at":1764374400000}}"#
            )
        );
        assert_eq!(serde_json::from_str::<Session>(&json).unwrap(), session);
    }

    #[test]
    fn deserialising_a_session_with_an_over_length_name_fails() {
        let json = format!(
            r#"{{"id":"{ID}","puzzle":"444","name":"{}","created_at":0}}"#,
            "a".repeat(65)
        );
        assert!(serde_json::from_str::<Session>(&json).is_err());
    }
}
