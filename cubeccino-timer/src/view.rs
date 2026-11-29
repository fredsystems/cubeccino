// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! What the timer shows: a snapshot of the state for display.

use cubeccino_core::{Penalty, SolveTime};

/// The phase the timer is in, for choosing what to display.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimerPhase {
    /// Waiting for the trigger.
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
    /// The time to show: the running time while running, the final time once
    /// stopped. `None` when there is no time to show, including a stopped
    /// solve that was too long to record.
    pub elapsed: Option<SolveTime>,
    /// The inspection countdown, while inspecting.
    pub inspection: Option<InspectionView>,
}

/// A snapshot of the inspection countdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InspectionView {
    /// Milliseconds of inspection left. Negative once the allowance is used.
    pub remaining_ms: i64,
    /// Which spoken warning point has been reached.
    pub warning: InspectionWarning,
    /// The penalty the solve would receive if it started now.
    pub pending_penalty: Penalty,
}

/// The inspection warning point that has been reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InspectionWarning {
    /// No warning point reached yet.
    None,
    /// Eight seconds of inspection have elapsed.
    EightSeconds,
    /// Twelve seconds of inspection have elapsed.
    TwelveSeconds,
}
