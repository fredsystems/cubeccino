// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Speedcubing statistics.
//!
//! Single bests, means, WCA-style trimmed averages (ao5, ao12, aoN), rolling
//! series, personal-best progressions and per-cube / per-puzzle breakdowns.
//!
//! Rules for this crate (see the `cubeccino-wca-rules` skill):
//!
//! - Pure functions over `cubeccino-core` solves. No I/O and no clocks.
//! - DNF and +2 handling follows the WCA Regulations exactly; trimming for
//!   large averages follows the documented community convention.
//! - Durations stay in integer milliseconds; rounding happens only at the
//!   presentation boundary.
