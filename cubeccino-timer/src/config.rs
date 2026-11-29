// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Timer configuration: the hold threshold and whether inspection is used.

/// Whether a solve starts with an inspection countdown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InspectionMode {
    /// No inspection: holding and releasing the trigger starts the solve
    /// directly.
    #[default]
    Off,
    /// WCA inspection before the solve.
    Wca,
}

/// Settings that change how the timer interprets its inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerConfig {
    /// How long the trigger must be held, in milliseconds, before the timer is
    /// ready and a release starts the solve.
    pub hold_threshold_ms: u32,
    /// Whether inspection precedes the solve.
    pub inspection: InspectionMode,
}

impl TimerConfig {
    /// The default hold threshold in milliseconds.
    pub const DEFAULT_HOLD_THRESHOLD_MS: u32 = 300;
}

impl Default for TimerConfig {
    fn default() -> Self {
        Self {
            hold_threshold_ms: Self::DEFAULT_HOLD_THRESHOLD_MS,
            inspection: InspectionMode::Off,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_holds_for_300_ms_with_inspection_off() {
        let config = TimerConfig::default();
        assert_eq!(config.hold_threshold_ms, 300);
        assert_eq!(
            config.hold_threshold_ms,
            TimerConfig::DEFAULT_HOLD_THRESHOLD_MS
        );
        assert_eq!(config.inspection, InspectionMode::Off);
    }

    #[test]
    fn default_inspection_mode_is_off() {
        assert_eq!(InspectionMode::default(), InspectionMode::Off);
    }
}
