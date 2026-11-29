// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Best and worst single results.

use cubeccino_core::SolveResult;

/// The best (smallest) result, or `None` if there are no results.
///
/// A DNF is the worst possible result (WCA Regulation 9f7), so it is the best
/// result only when every result is a DNF.
///
/// # Examples
///
/// ```
/// use cubeccino_core::{SolveResult, SolveTime};
/// use cubeccino_stats::best_single;
///
/// # fn main() -> Result<(), cubeccino_core::CoreError> {
/// let results = [
///     SolveResult::Time(SolveTime::from_millis(12_000)?),
///     SolveResult::Dnf,
///     SolveResult::Time(SolveTime::from_millis(9_500)?),
/// ];
/// assert_eq!(
///     best_single(&results),
///     Some(SolveResult::Time(SolveTime::from_millis(9_500)?))
/// );
/// assert_eq!(best_single(&[]), None);
/// # Ok(())
/// # }
/// ```
#[must_use]
pub fn best_single(results: &[SolveResult]) -> Option<SolveResult> {
    results.iter().copied().min()
}

/// The worst (largest) result, or `None` if there are no results.
///
/// A DNF is the worst possible result (WCA Regulation 9f7), so any DNF makes
/// the worst result a DNF.
///
/// # Examples
///
/// ```
/// use cubeccino_core::{SolveResult, SolveTime};
/// use cubeccino_stats::worst_single;
///
/// # fn main() -> Result<(), cubeccino_core::CoreError> {
/// let results = [
///     SolveResult::Time(SolveTime::from_millis(12_000)?),
///     SolveResult::Dnf,
///     SolveResult::Time(SolveTime::from_millis(9_500)?),
/// ];
/// assert_eq!(worst_single(&results), Some(SolveResult::Dnf));
/// assert_eq!(worst_single(&[]), None);
/// # Ok(())
/// # }
/// ```
#[must_use]
pub fn worst_single(results: &[SolveResult]) -> Option<SolveResult> {
    results.iter().copied().max()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubeccino_core::SolveTime;

    fn t(millis: u32) -> SolveResult {
        SolveResult::Time(SolveTime::from_millis(millis).unwrap())
    }

    #[test]
    fn best_single_of_nothing_is_none() {
        assert_eq!(best_single(&[]), None);
    }

    #[test]
    fn worst_single_of_nothing_is_none() {
        assert_eq!(worst_single(&[]), None);
    }

    #[test]
    fn best_single_is_the_smallest_time() {
        let results = [t(12_000), t(9_500), t(11_000)];
        assert_eq!(best_single(&results), Some(t(9_500)));
    }

    #[test]
    fn worst_single_is_the_largest_time() {
        let results = [t(12_000), t(9_500), t(11_000)];
        assert_eq!(worst_single(&results), Some(t(12_000)));
    }

    #[test]
    fn best_single_ignores_a_dnf_when_a_time_exists() {
        let results = [SolveResult::Dnf, t(30_000), SolveResult::Dnf];
        assert_eq!(best_single(&results), Some(t(30_000)));
    }

    #[test]
    fn best_single_of_only_dnfs_is_dnf() {
        let results = [SolveResult::Dnf, SolveResult::Dnf];
        assert_eq!(best_single(&results), Some(SolveResult::Dnf));
    }

    #[test]
    fn worst_single_is_dnf_when_any_result_is_dnf() {
        let results = [t(9_500), SolveResult::Dnf, t(86_400_000)];
        assert_eq!(worst_single(&results), Some(SolveResult::Dnf));
    }

    #[test]
    fn best_and_worst_single_of_one_result_are_that_result() {
        assert_eq!(best_single(&[t(10_000)]), Some(t(10_000)));
        assert_eq!(worst_single(&[t(10_000)]), Some(t(10_000)));
        assert_eq!(best_single(&[SolveResult::Dnf]), Some(SolveResult::Dnf));
        assert_eq!(worst_single(&[SolveResult::Dnf]), Some(SolveResult::Dnf));
    }

    #[test]
    fn tied_best_and_worst_singles_return_the_shared_value() {
        let results = [t(9_000), t(15_000), t(9_000), t(15_000)];
        assert_eq!(best_single(&results), Some(t(9_000)));
        assert_eq!(worst_single(&results), Some(t(15_000)));
    }

    #[test]
    fn tied_best_and_worst_singles_work_with_dnfs() {
        let results = [SolveResult::Dnf, t(9_000), SolveResult::Dnf, t(9_000)];
        assert_eq!(best_single(&results), Some(t(9_000)));
        assert_eq!(worst_single(&results), Some(SolveResult::Dnf));
    }
}
