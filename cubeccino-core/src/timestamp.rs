// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! A point in time as milliseconds since the Unix epoch.

use serde::{Deserialize, Serialize};

/// An instant in UTC, in milliseconds since the Unix epoch.
///
/// Negative values are before the epoch. Every `i64` is a valid instant, so
/// construction is infallible. This crate never reads a clock: callers supply
/// the value, which keeps everything built on it deterministic in tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UtcMillis(i64);

impl UtcMillis {
    /// Builds an instant from milliseconds since the Unix epoch.
    #[must_use]
    pub const fn from_millis(millis: i64) -> Self {
        Self(millis)
    }

    /// The instant as milliseconds since the Unix epoch.
    #[must_use]
    pub const fn millis(self) -> i64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn millis_round_trip_including_extremes_and_pre_epoch() {
        for millis in [0, 1, -1, 1_764_374_400_000, i64::MAX, i64::MIN] {
            assert_eq!(UtcMillis::from_millis(millis).millis(), millis);
        }
    }

    #[test]
    fn instants_order_chronologically() {
        let before_epoch = UtcMillis::from_millis(-5);
        let epoch = UtcMillis::from_millis(0);
        let later = UtcMillis::from_millis(5);
        assert!(before_epoch < epoch);
        assert!(epoch < later);
        assert!(UtcMillis::from_millis(i64::MIN) < UtcMillis::from_millis(i64::MAX));
    }

    #[test]
    fn serialises_as_a_bare_number_and_round_trips() {
        for millis in [0, -1, 1_764_374_400_000, i64::MAX, i64::MIN] {
            let instant = UtcMillis::from_millis(millis);
            let wire = millis.to_string();
            assert_eq!(serde_json::to_string(&instant).unwrap(), wire);
            assert_eq!(serde_json::from_str::<UtcMillis>(&wire).unwrap(), instant);
        }
    }
}
