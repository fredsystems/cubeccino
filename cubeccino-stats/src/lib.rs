// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Speedcubing statistics.
//!
//! Best and worst singles, means and WCA-style trimmed averages (ao5, ao12,
//! aoN), and their rolling series over a chronological list of results.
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
//! function where order matters: the rolling functions ([`current_average`],
//! [`best_average`], [`rolling_averages`]) slide a window over consecutive
//! results, while the singles, [`mean_of`] and [`average_of`] do not depend on
//! order.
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
//! For an average of 5 the WCA trimming and DNF rules (Regulations 9f8 and
//! 9f9) are applied to the results as given: the best and worst results are
//! removed and a DNF counts as the worst. Larger averages use a community
//! convention, not a WCA rule: "5% trimmed from each end, rounded up"
//! ([`trim_count`]); sizes 6 to 11 trim one from each end like the average of
//! 5. Fewer than 5 results are a mean ([`mean_of`]), not an average.
//!
//! The crate is precision-agnostic: it averages the results it is given and
//! does not truncate singles. A caller that wants averages to match
//! WCA-recorded singles (Regulation 9f1 truncates to hundredths under 10
//! minutes, and 9f2 records whole seconds from 10 minutes) maps each single to
//! its recorded value before calling.
//!
//! # Rolling statistics
//!
//! A [`Window`] says what is computed over each run of consecutive results:
//! [`Window::MeanOf`] (mo3, nothing trimmed) or [`Window::AverageOf`] (ao5,
//! ao12, ..., trimmed by [`trim_count`]). Every window evaluates to exactly
//! what [`mean_of`] or [`average_of`] gives for the same slice. A window that
//! is not valid (`MeanOf(0)`, `AverageOf` below 5) never yields a value.
//!
//! [`best_average`] returns the best window with the index of its last
//! result; when several windows are equally good the earliest wins, so a later
//! equal average does not replace a personal best. [`best_average`] and
//! [`rolling_averages`] share one sliding pass over an order-statistics
//! structure, so a series of `N` results costs `O(N log N)`.
//!
//! # Session summary
//!
//! [`summarize`] computes a [`SessionSummary`]: the result and DNF counts, the
//! best single, the current and best average for each window in
//! [`SUMMARY_WINDOWS`] (mo3, ao5, ao12, ao50, ao100), and the session mean.
//! The session mean is the mean of the finished solves, DNFs excluded (what
//! csTimer shows as "mean (n/m)"). That is a community convention, not a WCA
//! rule: for the mean of 3 the WCA rule (Regulations 9f10 and 9f11) makes it a
//! DNF when any solve is a DNF.

mod average;
mod basic;
mod order_statistics;
mod rolling;
mod summary;

pub use average::{AverageResult, average_of, mean_of, trim_count};
pub use basic::{best_single, worst_single};
pub use rolling::{Window, best_average, current_average, rolling_averages};
pub use summary::{SUMMARY_WINDOWS, SessionSummary, summarize};
