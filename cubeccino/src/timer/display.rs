// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The big time display.
//!
//! [`display_model`] decides, as pure data, what the display shows for a
//! timer snapshot: the digits, the semantic colour and a text label. Every
//! time is formatted by `cubeccino_core::format_result`; nothing here formats
//! a time itself. [`TimerDisplay`] renders the model.
//!
//! Holding and ready always carry a text label as well as a colour, so the
//! state is not conveyed by colour alone.

use cubeccino_core::{Penalty, Precision, SolveResult, SolveTime, format_result};
use cubeccino_timer::{InspectionView, InspectionWarning, TimerPhase, TimerView};
use dioxus::prelude::*;

use super::controller::TimerHandle;

/// The precision times are shown in.
///
/// This is the WCA precision (hundredths below 10 minutes), the default.
// TODO(task-07): the settings subtask supplies the user's choice instead.
pub const DISPLAY_PRECISION: Precision = Precision::Hundredths;

/// Zero milliseconds, shown before the first solve and while holding.
///
/// `from_millis` only fails above [`SolveTime::MAX`], which zero never is, so
/// the fallback is not reached; it is a value rather than a panic so no path
/// in production code can panic. (A `const` would be cleaner, but a `Result`
/// holding a `CoreError` cannot be matched in a constant.)
fn zero_time() -> SolveTime {
    SolveTime::from_millis(0).unwrap_or(SolveTime::MAX)
}

/// Milliseconds in a second, for the inspection countdown.
const MILLIS_PER_SECOND: i64 = 1_000;

/// The label while the trigger is held but not yet long enough.
const HOLDING_LABEL: &str = "Hold";

/// The label once releasing would start the solve.
const READY_LABEL: &str = "Ready";

/// The label during inspection before a warning is reached.
const INSPECTION_LABEL: &str = "Inspection";

/// The label once 8 seconds of inspection have elapsed (WCA Regulation A3b3).
const EIGHT_SECONDS_LABEL: &str = "8 seconds";

/// The label once 12 seconds of inspection have elapsed (WCA Regulation
/// A3b4).
const TWELVE_SECONDS_LABEL: &str = "12 seconds";

/// The label of a stopped solve that took the `+2` penalty.
const PLUS_TWO_LABEL: &str = "+2";

/// The label, and the digits, of a DNF.
const DNF_LABEL: &str = "DNF";

/// Which semantic timer colour the digits take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerTone {
    /// At rest, or stopped.
    Idle,
    /// The trigger is held but not yet long enough.
    Holding,
    /// Releasing would start the solve.
    Ready,
    /// Inspection is counting down.
    Inspecting,
    /// The solve is running.
    Running,
}

impl TimerTone {
    /// The Tailwind text colour class for this tone.
    ///
    /// Each class is written out in full so Tailwind's source scanner emits
    /// it.
    #[must_use]
    pub const fn class(self) -> &'static str {
        match self {
            Self::Idle => "text-timer-idle",
            Self::Holding => "text-timer-holding",
            Self::Ready => "text-timer-ready",
            Self::Inspecting => "text-timer-inspecting",
            Self::Running => "text-timer-running",
        }
    }
}

/// What the display shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayModel {
    /// The big text: a time, the inspection countdown, or a penalty.
    pub digits: String,
    /// The colour of the digits.
    pub tone: TimerTone,
    /// The text beneath the digits, `None` when there is nothing to say.
    pub label: Option<&'static str>,
}

/// What the display shows for `view`, given the penalised result of the last
/// finished solve.
///
/// - **Idle** shows the last result, or zero before the first solve.
/// - **Holding and ready** show the inspection countdown when inspection is
///   running, and zero otherwise, with the "Hold" or "Ready" label.
/// - **Inspecting** shows the countdown with a label that follows the
///   warnings (WCA Regulations A3b3 and A3b4).
/// - **Running** shows the elapsed time.
/// - **Stopped** shows the penalised result, so a DNF reads `DNF` and a `+2`
///   shows the time with its two seconds, labelled `+2`.
#[must_use]
pub fn display_model(
    view: TimerView,
    last: Option<SolveResult>,
    precision: Precision,
) -> DisplayModel {
    let countdown_or_zero = || {
        view.inspection.map_or_else(
            || time_text(zero_time(), precision),
            |inspection| inspection_digits(inspection, precision),
        )
    };
    match view.phase {
        TimerPhase::Idle => DisplayModel {
            digits: last.map_or_else(
                || time_text(zero_time(), precision),
                |result| format_result(result, precision),
            ),
            tone: TimerTone::Idle,
            label: None,
        },
        TimerPhase::Holding => DisplayModel {
            digits: countdown_or_zero(),
            tone: TimerTone::Holding,
            label: Some(HOLDING_LABEL),
        },
        TimerPhase::Ready => DisplayModel {
            digits: countdown_or_zero(),
            tone: TimerTone::Ready,
            label: Some(READY_LABEL),
        },
        TimerPhase::Inspecting => DisplayModel {
            digits: countdown_or_zero(),
            tone: TimerTone::Inspecting,
            label: Some(view.inspection.map_or(INSPECTION_LABEL, inspection_label)),
        },
        TimerPhase::Running => DisplayModel {
            digits: time_text(view.elapsed.unwrap_or_else(zero_time), precision),
            tone: TimerTone::Running,
            label: None,
        },
        TimerPhase::Stopped => DisplayModel {
            digits: last.map_or_else(
                || time_text(view.elapsed.unwrap_or_else(zero_time), precision),
                |result| format_result(result, precision),
            ),
            tone: TimerTone::Idle,
            label: penalty_label(view.elapsed, last),
        },
    }
}

/// `time` as text.
fn time_text(time: SolveTime, precision: Precision) -> String {
    format_result(SolveResult::Time(time), precision)
}

/// The inspection countdown as text: whole seconds remaining, then the
/// penalty the solve would take if it started now.
///
/// Inspection ends strictly before 15 seconds (WCA Regulation A3a1), so the
/// remaining time is zero at 15 seconds and the penalty begins there (WCA
/// Regulation A4d1). While time remains the display rounds up to whole
/// seconds, so it reads 15 until a full second has gone and 1 until the
/// allowance is used.
fn inspection_digits(inspection: InspectionView, precision: Precision) -> String {
    if inspection.remaining_ms > 0 {
        let seconds = inspection
            .remaining_ms
            .saturating_add(MILLIS_PER_SECOND - 1)
            / MILLIS_PER_SECOND;
        return seconds.to_string();
    }
    match inspection.pending_penalty {
        Penalty::PlusTwo => PLUS_TWO_LABEL.to_owned(),
        Penalty::Dnf => DNF_LABEL.to_owned(),
        // The penalty begins exactly when the remaining time reaches zero, so
        // this arm is not reached; it reads as the zero it is.
        Penalty::None => time_text(zero_time(), precision),
    }
}

/// The label for an inspection that has reached `inspection.warning`.
const fn inspection_label(inspection: InspectionView) -> &'static str {
    match inspection.warning {
        InspectionWarning::None => INSPECTION_LABEL,
        InspectionWarning::EightSeconds => EIGHT_SECONDS_LABEL,
        InspectionWarning::TwelveSeconds => TWELVE_SECONDS_LABEL,
    }
}

/// The label for a stopped solve: `DNF`, or `+2` when the penalised result
/// exceeds the measured time.
///
/// The view carries the raw time and the controller the penalised result,
/// and a `+2` is the only penalty that turns a time into a longer time.
fn penalty_label(raw: Option<SolveTime>, last: Option<SolveResult>) -> Option<&'static str> {
    match (raw, last) {
        (_, Some(SolveResult::Dnf)) => Some(DNF_LABEL),
        (Some(raw), Some(SolveResult::Time(shown))) if shown > raw => Some(PLUS_TWO_LABEL),
        _ => None,
    }
}

/// The big time, with its state label beneath.
///
/// It reads the [`TimerHandle`] from context, so it redraws on every tick
/// while the timer is active. Only the label is a live region: the digits
/// change every frame and would flood a screen reader.
#[component]
pub fn TimerDisplay() -> Element {
    let timer = use_context::<TimerHandle>();
    let model = display_model(timer.view(), timer.last_result(), DISPLAY_PRECISION);
    let tone = model.tone.class();
    let label = model.label.unwrap_or_default();
    rsx! {
        p { class: "font-mono tabular-nums text-7xl md:text-9xl {tone}", "{model.digits}" }
        // The fixed height keeps the label from reflowing the digits.
        p {
            class: "h-6 text-subtext1 text-center",
            "aria-live": "polite",
            "{label}"
        }
    }
}

#[cfg(test)]
mod tests {
    use cubeccino_core::RawTime;

    use super::*;

    fn time(millis: u32) -> SolveTime {
        SolveTime::from_millis(millis).unwrap()
    }

    fn view(phase: TimerPhase) -> TimerView {
        TimerView {
            phase,
            elapsed: None,
            inspection: None,
        }
    }

    fn inspection_view(remaining_ms: i64) -> InspectionView {
        let elapsed = 15_000 - remaining_ms;
        InspectionView {
            remaining_ms,
            warning: if elapsed >= 12_000 {
                InspectionWarning::TwelveSeconds
            } else if elapsed >= 8_000 {
                InspectionWarning::EightSeconds
            } else {
                InspectionWarning::None
            },
            pending_penalty: if elapsed >= 17_000 {
                Penalty::Dnf
            } else if elapsed >= 15_000 {
                Penalty::PlusTwo
            } else {
                Penalty::None
            },
        }
    }

    fn model(view: TimerView, last: Option<SolveResult>) -> DisplayModel {
        display_model(view, last, Precision::Hundredths)
    }

    fn inspecting(remaining_ms: i64) -> TimerView {
        TimerView {
            phase: TimerPhase::Inspecting,
            elapsed: None,
            inspection: Some(inspection_view(remaining_ms)),
        }
    }

    #[test]
    fn zero_time_is_zero_milliseconds() {
        assert_eq!(zero_time().millis(), 0);
    }

    #[test]
    fn display_precision_is_the_default_precision() {
        assert_eq!(DISPLAY_PRECISION, Precision::default());
    }

    #[test]
    fn idle_without_a_last_result_shows_zero() {
        let shown = model(view(TimerPhase::Idle), None);
        assert_eq!(shown.digits, "0.00");
        assert_eq!(shown.tone, TimerTone::Idle);
        assert_eq!(shown.label, None);
    }

    #[test]
    fn idle_shows_the_last_result() {
        let shown = model(
            view(TimerPhase::Idle),
            Some(SolveResult::Time(time(12_345))),
        );
        assert_eq!(shown.digits, "12.34");
        assert_eq!(
            model(view(TimerPhase::Idle), Some(SolveResult::Dnf)).digits,
            "DNF"
        );
    }

    #[test]
    fn holding_and_ready_carry_a_text_label_as_well_as_a_tone() {
        let holding = model(view(TimerPhase::Holding), None);
        assert_eq!(holding.tone, TimerTone::Holding);
        assert_eq!(holding.label, Some("Hold"));
        assert_eq!(holding.digits, "0.00");

        let ready = model(view(TimerPhase::Ready), None);
        assert_eq!(ready.tone, TimerTone::Ready);
        assert_eq!(ready.label, Some("Ready"));
        assert_eq!(ready.digits, "0.00");
    }

    #[test]
    fn holding_does_not_show_the_previous_result() {
        let shown = model(
            view(TimerPhase::Holding),
            Some(SolveResult::Time(time(9_000))),
        );
        assert_eq!(shown.digits, "0.00");
    }

    #[test]
    fn running_shows_the_elapsed_time() {
        let running = TimerView {
            phase: TimerPhase::Running,
            elapsed: Some(time(7_891)),
            inspection: None,
        };
        let shown = model(running, Some(SolveResult::Dnf));
        assert_eq!(shown.digits, "7.89");
        assert_eq!(shown.tone, TimerTone::Running);
        assert_eq!(shown.label, None);
    }

    #[test]
    fn inspection_rounds_the_remaining_time_up_to_whole_seconds() {
        for (remaining_ms, digits) in [
            (15_000, "15"),
            (14_001, "15"),
            (14_000, "14"),
            (1_001, "2"),
            (1_000, "1"),
            (1, "1"),
        ] {
            let shown = model(inspecting(remaining_ms), None);
            assert_eq!(shown.digits, digits, "{remaining_ms} ms remaining");
            assert_eq!(shown.tone, TimerTone::Inspecting);
        }
    }

    /// WCA Regulations A4d1 and A4d2: from 15 seconds the pending penalty is
    /// a `+2`, and from 17 seconds a DNF.
    #[test]
    fn spent_inspection_shows_the_pending_penalty() {
        for (remaining_ms, digits) in [
            (0, "+2"),
            (-1, "+2"),
            (-1_999, "+2"),
            (-2_000, "DNF"),
            (-2_001, "DNF"),
        ] {
            let shown = model(inspecting(remaining_ms), None);
            assert_eq!(shown.digits, digits, "{remaining_ms} ms remaining");
        }
    }

    /// WCA Regulations A3b3 and A3b4: the warnings at 8 and 12 seconds.
    #[test]
    fn inspection_labels_follow_the_warnings() {
        for (remaining_ms, label) in [
            (15_000, "Inspection"),
            (7_001, "Inspection"),
            (7_000, "8 seconds"),
            (3_001, "8 seconds"),
            (3_000, "12 seconds"),
            (-5_000, "12 seconds"),
        ] {
            assert_eq!(
                model(inspecting(remaining_ms), None).label,
                Some(label),
                "{remaining_ms} ms remaining"
            );
        }
    }

    #[test]
    fn holding_and_ready_during_inspection_keep_the_countdown() {
        for (phase, tone, label) in [
            (TimerPhase::Holding, TimerTone::Holding, "Hold"),
            (TimerPhase::Ready, TimerTone::Ready, "Ready"),
        ] {
            let during_inspection = TimerView {
                phase,
                elapsed: None,
                inspection: Some(inspection_view(9_500)),
            };
            let shown = model(during_inspection, None);
            assert_eq!(shown.digits, "10");
            assert_eq!(shown.tone, tone);
            assert_eq!(shown.label, Some(label));
        }
    }

    fn stopped(raw: u32) -> TimerView {
        TimerView {
            phase: TimerPhase::Stopped,
            elapsed: Some(time(raw)),
            inspection: None,
        }
    }

    #[test]
    fn a_stopped_solve_without_a_penalty_shows_its_time_and_no_label() {
        let shown = model(stopped(10_000), Some(SolveResult::Time(time(10_000))));
        assert_eq!(shown.digits, "10.00");
        assert_eq!(shown.tone, TimerTone::Idle);
        assert_eq!(shown.label, None);
    }

    #[test]
    fn a_stopped_plus_two_shows_the_time_with_its_two_seconds_and_a_label() {
        let raw = RawTime::from_millis(10_000).unwrap();
        let penalised = SolveResult::from_raw(raw, Penalty::PlusTwo);
        let shown = model(stopped(10_000), Some(penalised));
        assert_eq!(shown.digits, "12.00");
        assert_eq!(shown.label, Some("+2"));
    }

    #[test]
    fn a_stopped_dnf_shows_dnf_and_a_label() {
        let shown = model(stopped(10_000), Some(SolveResult::Dnf));
        assert_eq!(shown.digits, "DNF");
        assert_eq!(shown.label, Some("DNF"));
    }

    #[test]
    fn a_stopped_solve_too_long_to_record_shows_zero_and_no_label() {
        let shown = model(view(TimerPhase::Stopped), None);
        assert_eq!(shown.digits, "0.00");
        assert_eq!(shown.label, None);
    }

    #[test]
    fn thousandths_precision_reaches_the_digits() {
        let shown = display_model(
            view(TimerPhase::Idle),
            Some(SolveResult::Time(time(12_345))),
            Precision::Thousandths,
        );
        assert_eq!(shown.digits, "12.345");
    }

    #[test]
    fn every_tone_names_its_own_timer_class() {
        let classes = [
            (TimerTone::Idle, "text-timer-idle"),
            (TimerTone::Holding, "text-timer-holding"),
            (TimerTone::Ready, "text-timer-ready"),
            (TimerTone::Inspecting, "text-timer-inspecting"),
            (TimerTone::Running, "text-timer-running"),
        ];
        for (tone, class) in classes {
            assert_eq!(tone.class(), class);
        }
    }

    #[test]
    fn the_display_component_renders_zero_in_the_idle_tone_without_a_document() {
        #[component]
        fn Harness() -> Element {
            let on_finish = use_callback(|_| {});
            let _ = super::super::controller::use_timer_controller(on_finish);
            rsx! { TimerDisplay {} }
        }

        let mut dom = VirtualDom::new(Harness);
        let mutations = dom.rebuild_to_vec();
        let drawn = format!("{mutations:?}");
        assert!(drawn.contains("0.00"), "{drawn}");
        assert!(drawn.contains("text-timer-idle"), "{drawn}");
    }
}
