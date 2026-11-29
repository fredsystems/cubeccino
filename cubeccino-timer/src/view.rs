// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! What the timer shows: a snapshot of the state for display.

use cubeccino_core::{Penalty, SolveTime};

/// The phase the timer is in, for choosing what to display.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimerPhase {
    /// Waiting for the trigger. With inspection on, this also covers the
    /// trigger being down in idle, before the release that starts inspection.
    Idle,
    /// Counting down inspection time.
    Inspecting,
    /// The trigger is held but has not been held long enough to be ready.
    Holding,
    /// The trigger has been held long enough; releasing starts the solve.
    Ready,
    /// The solve is running.
    Running,
    /// The solve has stopped and the trigger has not yet been released.
    Stopped,
}

/// A snapshot of the timer for display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerView {
    /// The current phase.
    pub phase: TimerPhase,
    /// The time to show: the running time while running; once stopped, the
    /// raw time without any penalty (the penalty is in
    /// [`TimerEvent::SolveFinished`](crate::TimerEvent::SolveFinished)).
    /// `None` when there is no time to show, including a stopped solve that
    /// was too long to record.
    pub elapsed: Option<SolveTime>,
    /// The inspection countdown while inspection is running, including while
    /// holding or ready during inspection; `None` otherwise.
    pub inspection: Option<InspectionView>,
}

/// A snapshot of the inspection countdown (WCA Regulations, version April 1,
/// 2026, article A3 and Regulation A4d).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InspectionView {
    /// Milliseconds left of the 15 second allowance. The allowance is strictly
    /// less than 15 seconds (WCA Regulation A3a1), so this is zero at exactly
    /// 15 seconds and negative after. Inspection does not end by itself, so
    /// it keeps decreasing until the solve starts or is cancelled.
    pub remaining_ms: i64,
    /// Which warning point has been reached.
    pub warning: InspectionWarning,
    /// The penalty the solve would receive if it started now: a `+2` from 15
    /// seconds and a DNF from 17 seconds (WCA Regulations A4d1 and A4d2).
    pub pending_penalty: Penalty,
}

/// The inspection warning point that has been reached (WCA Regulations,
/// version April 1, 2026).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InspectionWarning {
    /// No warning point reached yet.
    None,
    /// Eight seconds of inspection have elapsed (WCA Regulation A3b3).
    EightSeconds,
    /// Twelve seconds of inspection have elapsed (WCA Regulation A3b4).
    TwelveSeconds,
}
