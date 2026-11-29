// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! What the timer is told: input events and the monotonic timestamps that
//! accompany them.

/// An input event an adapter (spacebar, touch, StackMat) feeds to the timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimerInput {
    /// The trigger went down.
    Press,
    /// The trigger came up.
    Release,
    /// The user cancelled (Escape).
    Cancel,
}

/// A monotonic clock reading in milliseconds, supplied by the caller.
///
/// The value is only meaningful relative to other readings from the same
/// clock, such as `performance.now()` taken inside the DOM event listener. It
/// is never wall-clock time: wall clocks can jump, which would corrupt a solve
/// duration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MonotonicMillis(u64);

impl MonotonicMillis {
    /// Wraps a monotonic reading in milliseconds.
    #[must_use]
    pub const fn new(millis: u64) -> Self {
        Self(millis)
    }

    /// The reading in milliseconds.
    #[must_use]
    pub const fn millis(self) -> u64 {
        self.0
    }

    /// Milliseconds elapsed from `earlier` to `self`, or 0 if `earlier` is
    /// later than `self`.
    ///
    /// Timestamps come from the caller and are not trusted to be ordered, so a
    /// backwards step yields no elapsed time instead of an underflow.
    #[must_use]
    pub const fn saturating_since(self, earlier: Self) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn millis_returns_the_wrapped_reading() {
        assert_eq!(MonotonicMillis::new(1_500).millis(), 1_500);
    }

    #[test]
    fn saturating_since_measures_forward_and_clamps_backward_to_zero() {
        let earlier = MonotonicMillis::new(1_000);
        let later = MonotonicMillis::new(1_500);
        assert_eq!(later.saturating_since(earlier), 500);
        assert_eq!(earlier.saturating_since(earlier), 0);
        assert_eq!(earlier.saturating_since(later), 0);
    }

    #[test]
    fn readings_are_ordered_by_their_value() {
        assert!(MonotonicMillis::new(1) < MonotonicMillis::new(2));
    }
}
