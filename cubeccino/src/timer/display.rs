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

use super::controller::{LastSolve, TimerHandle};
use crate::settings::use_precision;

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
    pub label: Option<String>,
}

/// What the display shows for `view`, given the last finished solve.
///
/// - **Idle** shows the last result, or zero before the first solve, labelled
///   `+2` or `DNF` if the solve took that penalty. The result and its label
///   stay until the next attempt.
/// - **Holding and ready** show the inspection countdown when inspection is
///   running, and zero otherwise, with the "Hold" or "Ready" label. During
///   inspection the label also names the warning reached, as
///   `Ready · 12 seconds`, so holding does not hide it (WCA Regulations A3b3
///   and A3b4).
/// - **Inspecting** shows the countdown with a label that follows the
///   warnings.
/// - **Running** shows the elapsed time.
/// - **Stopped** shows the penalised result as Idle does, so a DNF reads `DNF`
///   and a `+2` shows the time with its two seconds, labelled `+2`.
#[must_use]
pub fn display_model(
    view: TimerView,
    last: Option<LastSolve>,
    precision: Precision,
) -> DisplayModel {
    let countdown_or_zero = || {
        view.inspection.map_or_else(
            || time_text(SolveTime::ZERO, precision),
            |inspection| inspection_digits(inspection, precision),
        )
    };
    let last_digits = || last.map(|last| format_result(last.result, precision));
    match view.phase {
        TimerPhase::Idle => DisplayModel {
            digits: last_digits().unwrap_or_else(|| time_text(SolveTime::ZERO, precision)),
            tone: TimerTone::Idle,
            label: penalty_label(last).map(str::to_owned),
        },
        TimerPhase::Holding => DisplayModel {
            digits: countdown_or_zero(),
            tone: TimerTone::Holding,
            label: Some(label_with_warning(HOLDING_LABEL, view.inspection)),
        },
        TimerPhase::Ready => DisplayModel {
            digits: countdown_or_zero(),
            tone: TimerTone::Ready,
            label: Some(label_with_warning(READY_LABEL, view.inspection)),
        },
        TimerPhase::Inspecting => DisplayModel {
            digits: countdown_or_zero(),
            tone: TimerTone::Inspecting,
            label: Some(
                view.inspection
                    .map_or(INSPECTION_LABEL, inspection_label)
                    .to_owned(),
            ),
        },
        TimerPhase::Running => DisplayModel {
            digits: time_text(view.elapsed.unwrap_or(SolveTime::ZERO), precision),
            tone: TimerTone::Running,
            label: None,
        },
        TimerPhase::Stopped => DisplayModel {
            digits: last_digits()
                .unwrap_or_else(|| time_text(view.elapsed.unwrap_or(SolveTime::ZERO), precision)),
            tone: TimerTone::Idle,
            label: penalty_label(last).map(str::to_owned),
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
        Penalty::None => time_text(SolveTime::ZERO, precision),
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

/// The warning reached, as label text, `None` before the first one.
const fn warning_text(inspection: InspectionView) -> Option<&'static str> {
    match inspection.warning {
        InspectionWarning::None => None,
        InspectionWarning::EightSeconds => Some(EIGHT_SECONDS_LABEL),
        InspectionWarning::TwelveSeconds => Some(TWELVE_SECONDS_LABEL),
    }
}

/// `state` alone, or followed by the warning reached when inspection is
/// running and has reached one: `Ready · 12 seconds`.
fn label_with_warning(state: &str, inspection: Option<InspectionView>) -> String {
    inspection.and_then(warning_text).map_or_else(
        || state.to_owned(),
        |warning| format!("{state} \u{b7} {warning}"),
    )
}

/// The label for a shown result: `DNF` or `+2` if the solve took that
/// penalty, which the controller keeps beside the result.
const fn penalty_label(last: Option<LastSolve>) -> Option<&'static str> {
    match last {
        Some(LastSolve {
            penalty: Penalty::PlusTwo,
            ..
        }) => Some(PLUS_TWO_LABEL),
        Some(LastSolve {
            penalty: Penalty::Dnf,
            ..
        }) => Some(DNF_LABEL),
        Some(LastSolve {
            penalty: Penalty::None,
            ..
        })
        | None => None,
    }
}

/// The most characters a time shown below one hour has: `59:59.999`, in
/// milliseconds.
const SHORT_DIGITS_MAX: usize = 9;

/// The size classes for digits of at most [`SHORT_DIGITS_MAX`] characters.
///
/// The width at each step is the string's longest, 9 characters of 0.6 em
/// (every glyph of the monospace face advances 600 of 1000 units), 5.4 em,
/// plus the 32 px of padding around the timer area: 48 px type in 320 px, 72 px
/// in 640 px (below `md` the sidebar floats over the page), 72 px in 448 px
/// (`md`: 768 px less the 320 px sidebar), 96 px in 704 px, 128 px in 960 px.
const SHORT_DIGITS_SIZE: &str = "text-5xl sm:text-7xl md:text-7xl lg:text-8xl xl:text-9xl";

/// The size classes for longer digits, up to `23:59:59.999` and the 24 hour
/// limit `24:00:00.000`, 12 characters, 7.2 em.
///
/// Each step is the largest that fits in the same widths as above: 36 px,
/// 60 px, 48 px at `md`, 72 px and 96 px.
const LONG_DIGITS_SIZE: &str = "text-4xl sm:text-6xl md:text-5xl lg:text-7xl xl:text-8xl";

/// The size classes for digits of `len` characters.
///
/// A time of an hour or more is longer than the digits fit at the size of the
/// shorter ones, so it is set smaller. Each class is written out in full so
/// Tailwind's source scanner emits it.
#[must_use]
pub const fn digit_size_class(len: usize) -> &'static str {
    if len <= SHORT_DIGITS_MAX {
        SHORT_DIGITS_SIZE
    } else {
        LONG_DIGITS_SIZE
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
    let precision = use_precision();
    let model = display_model(timer.view(), timer.last_solve(), precision);
    let tone = model.tone.class();
    let size = digit_size_class(model.digits.chars().count());
    let label = model.label.unwrap_or_default();
    rsx! {
        p { class: "font-mono tabular-nums {size} {tone}", "{model.digits}" }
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

    fn model(view: TimerView, last: Option<LastSolve>) -> DisplayModel {
        display_model(view, last, Precision::Hundredths)
    }

    /// A last solve with no penalty.
    fn timed(millis: u32) -> LastSolve {
        LastSolve {
            result: SolveResult::Time(time(millis)),
            penalty: Penalty::None,
        }
    }

    /// A last solve that took a `+2` on `raw_millis`.
    fn plus_two(raw_millis: u32) -> LastSolve {
        let raw = RawTime::from_millis(raw_millis).unwrap();
        LastSolve {
            result: SolveResult::from_raw(raw, Penalty::PlusTwo),
            penalty: Penalty::PlusTwo,
        }
    }

    /// A last solve that was a DNF.
    fn dnf() -> LastSolve {
        LastSolve {
            result: SolveResult::Dnf,
            penalty: Penalty::Dnf,
        }
    }

    fn inspecting(remaining_ms: i64) -> TimerView {
        TimerView {
            phase: TimerPhase::Inspecting,
            elapsed: None,
            inspection: Some(inspection_view(remaining_ms)),
        }
    }

    #[test]
    fn idle_without_a_last_result_shows_zero() {
        let shown = model(view(TimerPhase::Idle), None);
        assert_eq!(shown.digits, "0.00");
        assert_eq!(shown.tone, TimerTone::Idle);
        assert_eq!(shown.label.as_deref(), None);
    }

    #[test]
    fn idle_shows_the_last_result() {
        let shown = model(view(TimerPhase::Idle), Some(timed(12_345)));
        assert_eq!(shown.digits, "12.34");
        assert_eq!(model(view(TimerPhase::Idle), Some(dnf())).digits, "DNF");
    }

    /// The label of a `+2` outlives the stop: it is still shown once the
    /// trigger is released and the timer is idle.
    #[test]
    fn idle_after_a_plus_two_keeps_the_time_and_the_plus_two_label() {
        let shown = model(view(TimerPhase::Idle), Some(plus_two(10_000)));
        assert_eq!(shown.digits, "12.00");
        assert_eq!(shown.label.as_deref(), Some("+2"));
        assert_eq!(shown.tone, TimerTone::Idle);
    }

    #[test]
    fn idle_after_a_dnf_keeps_dnf_and_the_dnf_label() {
        let shown = model(view(TimerPhase::Idle), Some(dnf()));
        assert_eq!(shown.digits, "DNF");
        assert_eq!(shown.label.as_deref(), Some("DNF"));
    }

    #[test]
    fn idle_after_an_unpenalised_solve_has_no_label() {
        let shown = model(view(TimerPhase::Idle), Some(timed(12_345)));
        assert_eq!(shown.label.as_deref(), None);
    }

    #[test]
    fn holding_and_ready_carry_a_text_label_as_well_as_a_tone() {
        let holding = model(view(TimerPhase::Holding), None);
        assert_eq!(holding.tone, TimerTone::Holding);
        assert_eq!(holding.label.as_deref(), Some("Hold"));
        assert_eq!(holding.digits, "0.00");

        let ready = model(view(TimerPhase::Ready), None);
        assert_eq!(ready.tone, TimerTone::Ready);
        assert_eq!(ready.label.as_deref(), Some("Ready"));
        assert_eq!(ready.digits, "0.00");
    }

    #[test]
    fn holding_does_not_show_the_previous_result() {
        let shown = model(view(TimerPhase::Holding), Some(timed(9_000)));
        assert_eq!(shown.digits, "0.00");
    }

    #[test]
    fn running_shows_the_elapsed_time() {
        let running = TimerView {
            phase: TimerPhase::Running,
            elapsed: Some(time(7_891)),
            inspection: None,
        };
        let shown = model(running, Some(dnf()));
        assert_eq!(shown.digits, "7.89");
        assert_eq!(shown.tone, TimerTone::Running);
        assert_eq!(shown.label.as_deref(), None);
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
                model(inspecting(remaining_ms), None).label.as_deref(),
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
            assert_eq!(shown.label.as_deref(), Some(label));
        }
    }

    /// WCA Regulations A3b3 and A3b4: holding or ready during inspection
    /// keeps the warning that was reached in the label, as `Hold · 8 seconds`.
    #[test]
    fn holding_and_ready_during_inspection_name_the_warning_reached() {
        for (remaining_ms, warning) in [
            (15_000, None),
            (7_001, None),
            (7_000, Some("8 seconds")),
            (3_001, Some("8 seconds")),
            (3_000, Some("12 seconds")),
            (-5_000, Some("12 seconds")),
        ] {
            for (phase, state) in [(TimerPhase::Holding, "Hold"), (TimerPhase::Ready, "Ready")] {
                let view = TimerView {
                    phase,
                    elapsed: None,
                    inspection: Some(inspection_view(remaining_ms)),
                };
                let expected = warning.map_or_else(
                    || state.to_owned(),
                    |warning| format!("{state} \u{b7} {warning}"),
                );
                assert_eq!(
                    model(view, None).label,
                    Some(expected),
                    "{state} with {remaining_ms} ms remaining"
                );
            }
        }
    }

    #[test]
    fn holding_without_inspection_has_no_warning_in_its_label() {
        assert_eq!(
            model(view(TimerPhase::Holding), Some(timed(9_000)))
                .label
                .as_deref(),
            Some("Hold")
        );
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
        let shown = model(stopped(10_000), Some(timed(10_000)));
        assert_eq!(shown.digits, "10.00");
        assert_eq!(shown.tone, TimerTone::Idle);
        assert_eq!(shown.label.as_deref(), None);
    }

    #[test]
    fn a_stopped_plus_two_shows_the_time_with_its_two_seconds_and_a_label() {
        let shown = model(stopped(10_000), Some(plus_two(10_000)));
        assert_eq!(shown.digits, "12.00");
        assert_eq!(shown.label.as_deref(), Some("+2"));
    }

    #[test]
    fn a_stopped_dnf_shows_dnf_and_a_label() {
        let shown = model(stopped(10_000), Some(dnf()));
        assert_eq!(shown.digits, "DNF");
        assert_eq!(shown.label.as_deref(), Some("DNF"));
    }

    #[test]
    fn a_stopped_solve_too_long_to_record_shows_zero_and_no_label() {
        let shown = model(view(TimerPhase::Stopped), None);
        assert_eq!(shown.digits, "0.00");
        assert_eq!(shown.label.as_deref(), None);
    }

    #[test]
    fn thousandths_precision_reaches_the_digits() {
        let shown = display_model(
            view(TimerPhase::Idle),
            Some(timed(12_345)),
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
            use_context_provider(|| Signal::new(crate::settings::Settings::default()));
            let on_start = use_callback(|()| {});
            let on_finish = use_callback(|_| {});
            let _ = super::super::controller::use_timer_controller(on_start, on_finish);
            rsx! { TimerDisplay {} }
        }

        let mut dom = VirtualDom::new(Harness);
        let mutations = dom.rebuild_to_vec();
        let drawn = format!("{mutations:?}");
        assert!(drawn.contains("0.00"), "{drawn}");
        assert!(drawn.contains("text-timer-idle"), "{drawn}");
        assert!(
            drawn.contains(&format!(
                "font-mono tabular-nums {SHORT_DIGITS_SIZE} text-timer-idle"
            )),
            "the digits keep the monospace face, the size classes and the tone: {drawn}"
        );
    }

    /// The width of the timer area at the narrowest viewport of each
    /// breakpoint, in pixels, and its name in a class prefix (`""` for none).
    ///
    /// The area has 16 px of padding each side and nothing else around it
    /// (`main` is `p-4` and the digits are its child, with no margin). Below
    /// `md` the sidebar is a floating sheet, so the area is the viewport
    /// wide; from `md` the 320 px sidebar sits beside it. Tailwind's
    /// breakpoints are `sm` 640, `md` 768, `lg` 1024 and `xl` 1280 px.
    const MAIN_WIDTHS: [(&str, u32); 5] = [
        ("", 320),
        ("sm", 640),
        ("md", 768 - 320),
        ("lg", 1024 - 320),
        ("xl", 1280 - 320),
    ];

    /// Tailwind's text sizes in pixels, at its 16 px rem.
    fn size_in_pixels(class: &str) -> u32 {
        match class {
            "text-4xl" => 36,
            "text-5xl" => 48,
            "text-6xl" => 60,
            "text-7xl" => 72,
            "text-8xl" => 96,
            "text-9xl" => 128,
            other => panic!("no known size for {other}"),
        }
    }

    /// The size class that applies at the breakpoint `prefix`: the largest
    /// breakpoint at or below it that sets one.
    fn size_class_at(classes: &str, prefix: &str) -> &'static str {
        let order = ["", "sm", "md", "lg", "xl"];
        let reached = order.iter().position(|name| *name == prefix).unwrap();
        let mut found = None;
        for class in classes.split_whitespace() {
            let (class_prefix, size) = class.split_once(':').unwrap_or(("", class));
            let at = order.iter().position(|name| *name == class_prefix).unwrap();
            if at <= reached && found.is_none_or(|(best, _)| at >= best) {
                found = Some((at, size));
            }
        }
        match found.unwrap().1 {
            "text-4xl" => "text-4xl",
            "text-5xl" => "text-5xl",
            "text-6xl" => "text-6xl",
            "text-7xl" => "text-7xl",
            "text-8xl" => "text-8xl",
            "text-9xl" => "text-9xl",
            other => panic!("unexpected {other}"),
        }
    }

    /// Every glyph of the monospace face advances 0.6 em, so `chars`
    /// characters at `pixels` take `0.6 * chars * pixels`, with the area's
    /// 32 px of padding, and must fit its width. Integer arithmetic, rounded
    /// up: three fifths of `chars * pixels`.
    fn fits(chars: u32, pixels: u32, width: u32) -> bool {
        text_width(chars, pixels) + 32 <= width
    }

    /// The width of `chars` characters at `pixels`, rounded up to a pixel.
    fn text_width(chars: u32, pixels: u32) -> u32 {
        (chars * pixels * 3).div_ceil(5)
    }

    #[test]
    fn the_digits_of_each_length_fit_at_every_breakpoint() {
        // The longest string of each bucket, found from the formatter and not
        // assumed: just under an hour, and the 24 hour limit.
        let under_an_hour = format_result(
            SolveResult::Time(SolveTime::from_millis(3_599_999).unwrap()),
            Precision::Thousandths,
        );
        let at_the_limit = format_result(SolveResult::Time(SolveTime::MAX), Precision::Thousandths);
        assert_eq!(under_an_hour, "59:59.999");
        assert_eq!(at_the_limit, "24:00:00.000");
        let buckets = [
            (
                digit_size_class(under_an_hour.chars().count()),
                under_an_hour.len(),
            ),
            (
                digit_size_class(at_the_limit.chars().count()),
                at_the_limit.len(),
            ),
        ];
        assert_ne!(buckets[0].0, buckets[1].0, "they are different buckets");
        for (classes, longest) in buckets {
            for (prefix, width) in MAIN_WIDTHS {
                let pixels = size_in_pixels(size_class_at(classes, prefix));
                assert!(
                    fits(u32::try_from(longest).unwrap(), pixels, width),
                    "{longest} characters at {pixels} px do not fit {width} px at {prefix:?}"
                );
            }
        }
    }

    #[test]
    fn the_arithmetic_per_breakpoint_matches_the_classes() {
        // 0.6 * chars * px + 32 for the 9 and 12 character strings.
        let expected_short = [
            (48, 320, 292),
            (72, 640, 421),
            (72, 448, 421),
            (96, 704, 551),
            (128, 960, 724),
        ];
        let expected_long = [
            (36, 320, 292),
            (60, 640, 464),
            (48, 448, 378),
            (72, 704, 551),
            (96, 960, 724),
        ];
        for (classes, chars, expected) in [
            (SHORT_DIGITS_SIZE, 9_u32, expected_short),
            (LONG_DIGITS_SIZE, 12, expected_long),
        ] {
            for ((prefix, width), (pixels, expected_width, used)) in
                MAIN_WIDTHS.into_iter().zip(expected)
            {
                assert_eq!(size_in_pixels(size_class_at(classes, prefix)), pixels);
                assert_eq!(width, expected_width);
                assert_eq!(
                    text_width(chars, pixels) + 32,
                    used,
                    "{chars} chars at {prefix:?}"
                );
                assert!(used <= width);
            }
        }
    }

    #[test]
    fn digits_up_to_nine_characters_get_the_larger_classes_and_longer_ones_the_smaller() {
        assert_eq!(digit_size_class(0), SHORT_DIGITS_SIZE);
        assert_eq!(digit_size_class(3), SHORT_DIGITS_SIZE, "DNF");
        assert_eq!(digit_size_class(9), SHORT_DIGITS_SIZE);
        assert_eq!(digit_size_class(10), LONG_DIGITS_SIZE);
        assert_eq!(digit_size_class(12), LONG_DIGITS_SIZE);
        assert_eq!(
            digit_size_class(13),
            LONG_DIGITS_SIZE,
            "beyond the longest, the smallest"
        );
    }

    #[test]
    fn every_digit_string_the_formatter_can_make_gets_a_class_that_fits() {
        // Hundredths and thousandths, from nothing to the limit, across the
        // minute, ten-minute and hour boundaries where the layout changes.
        for precision in [Precision::Hundredths, Precision::Thousandths] {
            for millis in [
                0, 9, 999, 9_999, 59_999, 60_000, 599_999, 600_000, 3_599_999, 3_600_000,
                36_000_000, 86_399_999, 86_400_000,
            ] {
                let digits = format_result(
                    SolveResult::Time(SolveTime::from_millis(millis).unwrap()),
                    precision,
                );
                let classes = digit_size_class(digits.chars().count());
                for (prefix, width) in MAIN_WIDTHS {
                    let pixels = size_in_pixels(size_class_at(classes, prefix));
                    assert!(
                        fits(
                            u32::try_from(digits.chars().count()).unwrap(),
                            pixels,
                            width
                        ),
                        "{digits} at {pixels} px does not fit {width} px at {prefix:?}"
                    );
                }
            }
        }
    }
}
