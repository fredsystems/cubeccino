// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Identifiers for the records Cubeccino stores.
//!
//! Each identifier is its own type, so a [`CubeId`] cannot be passed where a
//! [`SolveId`] is expected: the compiler rejects it.
//!
//! Identifiers are client-generated UUIDv7 so records created offline (the
//! desktop and mobile apps) can sync without server round-trips. The
//! `generate()` constructors exist only under the `id-generation` feature; the
//! crate itself never generates one.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::CoreError;

/// Defines an identifier newtype over [`Uuid`]. One macro keeps every
/// identifier's API and behaviour identical.
macro_rules! define_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            /// Wraps an existing UUID.
            #[must_use]
            pub const fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            /// The underlying UUID.
            #[must_use]
            pub const fn as_uuid(self) -> Uuid {
                self.0
            }

            /// Generates a new identifier from the current time.
            ///
            /// This is a UUIDv7, which is time-ordered: an identifier generated
            /// later in the same process sorts after one generated earlier.
            #[cfg(feature = "id-generation")]
            #[must_use]
            pub fn generate() -> Self {
                Self(Uuid::now_v7())
            }
        }

        impl fmt::Display for $name {
            /// Writes the lowercase hyphenated form.
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0.hyphenated(), f)
            }
        }

        /// Parses every textual form the `uuid` crate accepts: hyphenated,
        /// simple (no hyphens), braced and `urn:uuid:`, in any case.
        /// [`Display`](fmt::Display) always writes the lowercase hyphenated form,
        /// and serde deserialisation accepts the same forms as parsing.
        impl FromStr for $name {
            type Err = CoreError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Uuid::parse_str(s)
                    .map(Self)
                    .map_err(|_| CoreError::InvalidId {
                        kind: stringify!($name),
                        input: s.to_owned(),
                    })
            }
        }
    };
}

define_id! {
    /// Identifies one recorded solve.
    SolveId
}

define_id! {
    /// Identifies one of a user's physical cubes.
    CubeId
}

define_id! {
    /// Identifies a practice session.
    SessionId
}

define_id! {
    /// Identifies a user account.
    UserId
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXED: &str = "018f3b3e-7c1a-7d2b-9a4e-5b6c7d8e9f01";

    fn fixed_uuid() -> Uuid {
        Uuid::parse_str(FIXED).unwrap()
    }

    /// Generates the behaviour tests every identifier type must pass.
    macro_rules! id_tests {
        ($module:ident, $name:ident) => {
            mod $module {
                use super::*;

                #[test]
                fn display_is_the_lowercase_hyphenated_form() {
                    let id = $name::from_uuid(fixed_uuid());
                    assert_eq!(id.to_string(), FIXED);
                }

                #[test]
                fn from_str_round_trips_the_displayed_form() {
                    let id = $name::from_uuid(fixed_uuid());
                    assert_eq!(id.to_string().parse::<$name>(), Ok(id));
                }

                #[test]
                fn every_uuid_text_form_parses_to_the_same_id_and_redisplays_canonically() {
                    let expected = $name::from_uuid(fixed_uuid());
                    let forms = [
                        FIXED.to_uppercase(),
                        FIXED.replace('-', ""),
                        format!("{{{FIXED}}}"),
                        format!("urn:uuid:{FIXED}"),
                    ];
                    for form in forms {
                        let parsed = form.parse::<$name>().unwrap();
                        assert_eq!(parsed, expected, "form {form}");
                        assert_eq!(parsed.to_string(), FIXED, "form {form}");
                        let from_json = serde_json::from_str::<$name>(&format!("\"{form}\""));
                        assert_eq!(from_json.unwrap(), expected, "serde form {form}");
                    }
                }

                #[test]
                fn from_uuid_and_as_uuid_round_trip() {
                    assert_eq!($name::from_uuid(fixed_uuid()).as_uuid(), fixed_uuid());
                }

                #[test]
                fn garbage_is_rejected_naming_the_type() {
                    for input in ["not-a-uuid", ""] {
                        assert_eq!(
                            input.parse::<$name>(),
                            Err(CoreError::InvalidId {
                                kind: stringify!($name),
                                input: input.to_owned(),
                            })
                        );
                    }
                }

                #[test]
                fn serde_is_the_bare_hyphenated_string_and_round_trips() {
                    let id = $name::from_uuid(fixed_uuid());
                    let wire = format!("\"{FIXED}\"");
                    assert_eq!(serde_json::to_string(&id).unwrap(), wire);
                    assert_eq!(serde_json::from_str::<$name>(&wire).unwrap(), id);
                }

                #[test]
                fn serde_rejects_a_non_uuid_string() {
                    assert!(serde_json::from_str::<$name>("\"not-a-uuid\"").is_err());
                }

                #[cfg(feature = "id-generation")]
                #[test]
                fn generated_ids_are_version_7() {
                    assert_eq!($name::generate().as_uuid().get_version_num(), 7);
                }

                #[cfg(feature = "id-generation")]
                #[test]
                fn generated_ids_are_distinct_and_ordered_by_creation() {
                    let first = $name::generate();
                    let second = $name::generate();
                    assert_ne!(first, second);
                    assert!(first < second);
                }

                #[cfg(feature = "id-generation")]
                #[test]
                fn a_thousand_generated_ids_are_strictly_increasing() {
                    let ids: Vec<$name> = (0..1000).map(|_| $name::generate()).collect();
                    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
                }
            }
        };
    }

    id_tests!(solve_id, SolveId);
    id_tests!(cube_id, CubeId);
    id_tests!(session_id, SessionId);
    id_tests!(user_id, UserId);
}
