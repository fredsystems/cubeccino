// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Speedcubing statistics.
//!
//! Best and worst singles, means and WCA-style trimmed averages (ao5, ao12,
//! aoN).
//!
//! Rules for this crate (see the `cubeccino-wca-rules` skill):
//!
//! - Pure functions over `cubeccino-core` solves. No I/O and no clocks.
//! - DNF and +2 handling follows the WCA Regulations exactly; trimming for
//!   large averages follows the documented community convention.
//! - Durations stay in integer milliseconds; rounding happens only at the
//!   presentation boundary.
//!
//! # Inputs
//!
//! Functions take `&[SolveResult]`, so the crate does not depend on how solves
//! are stored. Chronological order (oldest first) is the convention for any
//! function where order matters; the functions here do not depend on it.
//!
//! # Exact averages
//!
//! A mean or average is an [`AverageResult`]: either a DNF or the exact sum
//! and count of the counted results. It is never pre-rounded. Averages
//! compare by exact value (cross-multiplication), and
//! [`AverageResult::format`] rounds the exact quotient once, through
//! `cubeccino_core::format_average`.
//!
//! # Trimming
//!
//! An average of 5 is the WCA average (Regulations 9f7 to 9f9): the best and
//! worst results are removed and a DNF counts as the worst. Larger averages
//! use a community convention, not a WCA rule: "5% trimmed from each end,
//! rounded up" ([`trim_count`]); sizes 6 to 11 trim one from each end like
//! the average of 5. Fewer than 5 results are a mean ([`mean_of`]), not an
//! average.

mod average;
mod basic;

pub use average::{AverageResult, average_of, mean_of, trim_count};
pub use basic::{best_single, worst_single};
