// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The Cubeccino timer state machine.
//!
//! One state machine drives every timer input: the spacebar (web and
//! desktop), a held finger (mobile) and a StackMat timer (web and desktop).
//! The app translates raw input into [`TimerInput`] events; this crate only
//! decides what those events mean.
//!
//! Rules for this crate (see the `cubeccino-architecture` skill):
//!
//! - Pure and deterministic. The caller supplies every timestamp as a
//!   [`MonotonicMillis`] reading; this crate never reads a clock, so every
//!   transition is unit-testable and the same code runs on wasm32.
//! - WCA inspection behaviour (15 s +2 and 17 s DNF, 8 s / 12 s warnings)
//!   follows the WCA Regulations; see the `cubeccino-wca-rules` skill.
//! - No knowledge of audio, the DOM, or any UI framework.
//!
//! Drive a [`Timer`] with [`Timer::handle`] and read what to display from
//! [`Timer::view`].

mod config;
mod input;
mod inspection;
mod machine;
mod view;

pub use config::{InspectionMode, TimerConfig};
pub use input::{MonotonicMillis, TimerInput};
pub use machine::{Timer, TimerEvent};
pub use view::{InspectionView, InspectionWarning, TimerPhase, TimerView};
