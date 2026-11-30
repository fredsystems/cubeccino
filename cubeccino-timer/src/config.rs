// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Timer configuration: the hold threshold and whether inspection is used.
//!
//! The configuration is serialisable so the app can keep it in its settings.
//! Names are `snake_case`, like `cubeccino_core::Precision`, and a missing field
//! takes its default, so a value saved by an older version still loads.

use serde::{Deserialize, Serialize};

/// Whether a solve starts with an inspection countdown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionMode {
    /// No inspection: holding and releasing the trigger starts the solve
    /// directly.
    #[default]
    Off,
    /// WCA inspection before the solve.
    Wca,
}

/// Settings that change how the timer interprets its inputs.
///
/// Every field has a default, so deserialising `{}` gives
/// [`TimerConfig::default`] and a field left out keeps its default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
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
    fn inspection_modes_serialise_to_snake_case_names() {
        let cases = [
            (InspectionMode::Off, "\"off\""),
            (InspectionMode::Wca, "\"wca\""),
        ];
        for (mode, wire) in cases {
            assert_eq!(serde_json::to_string(&mode).unwrap(), wire);
            assert_eq!(serde_json::from_str::<InspectionMode>(wire).unwrap(), mode);
        }
    }

    #[test]
    fn an_unknown_inspection_mode_is_rejected() {
        assert!(serde_json::from_str::<InspectionMode>("\"WCA\"").is_err());
        assert!(serde_json::from_str::<InspectionMode>("\"always\"").is_err());
    }

    #[test]
    fn a_config_serialises_to_its_two_fields() {
        let config = TimerConfig {
            hold_threshold_ms: 450,
            inspection: InspectionMode::Wca,
        };
        assert_eq!(
            serde_json::to_string(&config).unwrap(),
            r#"{"hold_threshold_ms":450,"inspection":"wca"}"#
        );
    }

    #[test]
    fn a_config_round_trips_through_json() {
        for config in [
            TimerConfig::default(),
            TimerConfig {
                hold_threshold_ms: 0,
                inspection: InspectionMode::Wca,
            },
            TimerConfig {
                hold_threshold_ms: 1_000,
                inspection: InspectionMode::Off,
            },
        ] {
            let json = serde_json::to_string(&config).unwrap();
            assert_eq!(serde_json::from_str::<TimerConfig>(&json).unwrap(), config);
        }
    }

    #[test]
    fn missing_fields_take_their_defaults() {
        assert_eq!(
            serde_json::from_str::<TimerConfig>("{}").unwrap(),
            TimerConfig::default()
        );
        let only_inspection: TimerConfig = serde_json::from_str(r#"{"inspection":"wca"}"#).unwrap();
        assert_eq!(only_inspection.inspection, InspectionMode::Wca);
        assert_eq!(
            only_inspection.hold_threshold_ms,
            TimerConfig::DEFAULT_HOLD_THRESHOLD_MS
        );
        let only_threshold: TimerConfig =
            serde_json::from_str(r#"{"hold_threshold_ms":50}"#).unwrap();
        assert_eq!(only_threshold.hold_threshold_ms, 50);
        assert_eq!(only_threshold.inspection, InspectionMode::Off);
    }

    #[test]
    fn a_negative_or_text_threshold_is_rejected() {
        assert!(serde_json::from_str::<TimerConfig>(r#"{"hold_threshold_ms":-1}"#).is_err());
        assert!(serde_json::from_str::<TimerConfig>(r#"{"hold_threshold_ms":"300"}"#).is_err());
    }

    #[test]
    fn default_inspection_mode_is_off() {
        assert_eq!(InspectionMode::default(), InspectionMode::Off);
    }
}
