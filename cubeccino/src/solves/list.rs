// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The solve list: the active puzzle's solves, newest first, with each row's
//! averages, and the undo toast for a deleted solve.

use std::collections::HashSet;
use std::rc::Rc;

use cubeccino_core::{Penalty, Precision, Solve, SolveId, format_result};
use cubeccino_stats::{AverageResult, Window, rolling_averages};
use dioxus::prelude::*;

use super::detail::DetailState;
use super::{HighlightedSolves, SolveLogHandle, SolveLogPhase, recorded_results};
use crate::layout::FOCUS_RING;
use crate::save_notice::{ButtonFocus, focus_place, retry_aria_disabled, use_focus_return};
use crate::scramble::ActivePuzzle;
use crate::settings::use_settings;
use crate::storage::RETRY_SAVE_LABEL;

/// Classes for the list's container, which takes focus when the save notice
/// goes away while its button held it.
///
/// It shows the same inset ring as a row: the sidebar scrolls and clips
/// anything drawn outside the box, and a focus target with no visible focus
/// would leave a keyboard user not knowing where they are. The literal classes
/// are in [`ROW_FOCUS_RING`], which Tailwind's scanner reads.
pub(super) const LIST_TARGET_CLASS: &str = ROW_FOCUS_RING;

/// The averages each row shows: the average of 5 and of 12.
const SHORT_WINDOW: Window = Window::AverageOf(5);
const LONG_WINDOW: Window = Window::AverageOf(12);

/// The keyboard focus ring for a row, drawn inside it: the list scrolls, which
/// would clip the shared ring's outside offset.
pub(super) const ROW_FOCUS_RING: &str =
    "focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent";

#[cfg(test)]
thread_local! {
    /// How many times [`list_rows`] has run on this thread: a seam so a test
    /// can see how often the component recomputes its rows.
    static ROW_COMPUTATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times [`list_rows`] has run on this thread.
#[cfg(test)]
pub fn row_computations() -> usize {
    ROW_COMPUTATIONS.with(std::cell::Cell::get)
}

/// A mark beside a time that its penalty explains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowBadge {
    /// No mark: no penalty, or a DNF, whose time already reads `DNF`.
    None,
    /// The shown time includes a `+2` penalty.
    PlusTwo,
}

/// One row of the list, as plain data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRow {
    /// The solve this row shows.
    pub id: SolveId,
    /// The solve's 1-based place in the session, oldest first.
    pub number: usize,
    /// The result with its penalty applied, as text.
    pub time: String,
    /// The penalty mark.
    pub badge: RowBadge,
    /// The average of 5 ending at this solve, `None` until there are 5.
    pub ao5: Option<String>,
    /// The average of 12 ending at this solve, `None` until there are 12.
    pub ao12: Option<String>,
}

/// The rows for `solves`, which are in recording order, newest first.
///
/// Averages come from the results as `precision` records them
/// ([`recorded_results`]), and each is computed once for the whole list by the
/// statistics crate's rolling pass, not once per row.
#[must_use]
pub fn list_rows(solves: &[&Solve], precision: Precision) -> Vec<ListRow> {
    #[cfg(test)]
    ROW_COMPUTATIONS.with(|count| count.set(count.get() + 1));
    let recorded = recorded_results(solves, precision);
    let text = |average: Option<AverageResult>| average.map(|average| average.format(precision));
    let ao5 = rolling_averages(&recorded, SHORT_WINDOW);
    let ao12 = rolling_averages(&recorded, LONG_WINDOW);
    let mut rows: Vec<ListRow> = solves
        .iter()
        .zip(ao5.into_iter().zip(ao12))
        .enumerate()
        .map(|(index, (solve, (short, long)))| ListRow {
            id: solve.id,
            number: index + 1,
            time: format_result(solve.result(), precision),
            badge: match solve.penalty {
                Penalty::PlusTwo => RowBadge::PlusTwo,
                Penalty::None | Penalty::Dnf => RowBadge::None,
            },
            ao5: text(short),
            ao12: text(long),
        })
        .collect();
    rows.reverse();
    rows
}

/// The classes that give a row its left bar: a visible bar in the text colour
/// when the row is highlighted, and one in the page colour, so the row does
/// not shift, when it is not. The bar is a shape, so a highlight is not
/// conveyed by colour alone; screen readers get "highlighted" as text.
fn row_marker(highlighted: HighlightedSolves, id: SolveId) -> &'static str {
    if highlighted.contains(id) {
        "border-text"
    } else {
        "border-mantle"
    }
}

/// An average's text, or a dash with a screen-reader label when there is none.
fn average_cell(label: &str, value: Option<&str>) -> Element {
    rsx! {
        span { class: "text-right font-mono tabular-nums text-text",
            span { class: "sr-only", "{label} " }
            if let Some(value) = value {
                "{value}"
            } else {
                span { aria_hidden: "true", "—" }
                span { class: "sr-only", "no value" }
            }
        }
    }
}

/// The toast that offers to undo the last deletion.
///
/// The live region is always present so a screen reader announces the text
/// when it appears. The offer stays until it is dismissed, undone, or the next
/// solve is recorded; there is no timer.
#[component]
fn UndoToast() -> Element {
    let solves = use_context::<SolveLogHandle>();
    let detail = use_context::<DetailState>();
    rsx! {
        div { role: "status",
            // Keyed by the deleted solve, so the buttons mount afresh for every
            // deletion and a delete from the dialog can send focus to Undo.
            if let Some(deleted) = solves.undoable() {
                div {
                    key: "{deleted}",
                    class: "flex items-center gap-2 rounded bg-surface0 px-3 py-2 text-text",
                    span { class: "flex-1", "Solve deleted." }
                    button {
                        r#type: "button",
                        class: "rounded border border-overlay0 bg-base px-2 py-1 text-text hover:bg-crust {FOCUS_RING}",
                        "data-timer-yields-space": "true",
                        onmounted: move |event| detail.undo_button_mounted(event.data()),
                        onclick: move |_| solves.undo(),
                        "Undo"
                    }
                    button {
                        r#type: "button",
                        class: "rounded border border-overlay0 bg-base px-2 py-1 text-text hover:bg-crust {FOCUS_RING}",
                        onclick: move |_| solves.dismiss_undo(),
                        "Dismiss"
                    }
                }
            }
        }
    }
}

/// The notice that recent solves are not saved, with the button that tries
/// once more. It draws nothing while the solves are saved, being saved, or the
/// log is read-only (whose notice the list shows instead).
///
/// The solves are kept in memory, and storage still holds what it last
/// confirmed. Nothing retries by itself, so this is how a user whose storage
/// has since freed up gets the solves saved without recording another.
///
/// The button stays mounted while a retry runs, inactive and `aria-disabled`,
/// so a keyboard user who activated it is not dropped. If the retry takes
/// while the button holds focus, focus moves to `target`, the list's own
/// container: see [`use_focus_return`].
#[component]
fn SaveFailureNotice(target: Signal<Option<Rc<MountedData>>>) -> Element {
    let solves = use_context::<SolveLogHandle>();
    let mut held = use_signal(ButtonFocus::default);
    use_focus_return(
        move || solves.save_status(),
        held,
        target,
        "solve list",
        focus_place,
    );
    let status = solves.save_status();
    let read_only = matches!(solves.phase(), SolveLogPhase::ReadOnly(_));
    let Some(failure) = status.failure().filter(|_| !read_only) else {
        return rsx! {};
    };
    let notice = failure.notice("Recent solves");
    rsx! {
        div { role: "status", class: "mb-2 flex flex-wrap items-center gap-2 text-sm text-subtext1",
            p { "{notice}" }
            button {
                r#type: "button",
                class: "rounded border border-overlay0 bg-base px-2 py-1 text-sm text-text hover:bg-crust {FOCUS_RING}",
                "data-timer-yields-space": "true",
                aria_disabled: retry_aria_disabled(status),
                onfocus: move |_| held.set(ButtonFocus::Held),
                onclick: move |_| solves.retry_save(),
                "{RETRY_SAVE_LABEL}"
            }
        }
    }
}

/// The active puzzle's solves, newest first.
///
/// The rows, with their averages, are computed once per change of the log or
/// the puzzle, in a memo, not per row or per render.
///
/// It reads the [`SolveLogHandle`] and the [`ActivePuzzle`] that the app
/// provides.
#[component]
pub fn SolveList() -> Element {
    let solves = use_context::<SolveLogHandle>();
    let active = use_context::<ActivePuzzle>();
    let highlighted = use_context::<HighlightedSolves>();
    let settings = use_settings();
    // The memo reads the settings signal inside itself, so a change of
    // precision recomputes the rows.
    let rows = use_memo(move || {
        let puzzle = active.get();
        let precision = settings.read().precision;
        solves.with_log(|log| list_rows(&log.solves_for(puzzle), precision))
    });
    // Shared with the dialog, which the page layer draws: see [`Layout`].
    let detail = use_context::<DetailState>();
    // Where focus goes when the save notice goes while its button held it.
    let mut list_target = use_signal(|| None::<Rc<MountedData>>);
    // Prune the remembered row buttons to the rows on screen. It is an effect
    // because it writes: nothing may be written while rendering.
    use_effect(move || {
        let shown: HashSet<SolveId> = rows.read().iter().map(|row| row.id).collect();
        detail.retain_rows(&shown);
    });

    rsx! {
      div {
        tabindex: "-1",
        class: LIST_TARGET_CLASS,
        onmounted: move |event| list_target.set(Some(event.data())),
        if let SolveLogPhase::ReadOnly(reason) = solves.phase() {
            p { role: "status", class: "mb-2 text-sm text-subtext1", "{reason.notice()}" }
        }
        SaveFailureNotice { target: list_target }
        UndoToast {}
        if rows.read().is_empty() {
            p { class: "text-subtext1", "No solves yet." }
        } else {
            div { class: "grid grid-cols-[2.5rem_1fr_4.5rem_4.5rem] gap-2 px-2 text-sm text-subtext1",
                span { "#" }
                span { "Time" }
                span { class: "text-right", "ao5" }
                span { class: "text-right", "ao12" }
            }
            ul { class: "md:max-h-[50dvh] md:overflow-y-auto",
                for row in rows.read().iter() {
                    li { key: "{row.id}",
                        button {
                            r#type: "button",
                            aria_haspopup: "dialog",
                            class: "grid w-full grid-cols-[2.5rem_1fr_4.5rem_4.5rem] items-baseline gap-2 rounded border-l-4 {row_marker(highlighted, row.id)} px-2 py-1 text-left hover:bg-base {ROW_FOCUS_RING}",
                            onmounted: {
                                let id = row.id;
                                move |event| detail.register_row(id, event.data())
                            },
                            onclick: {
                                let id = row.id;
                                move |_| detail.open(id)
                            },
                            if highlighted.contains(row.id) {
                                span { class: "sr-only", "highlighted" }
                            }
                            span { class: "font-mono tabular-nums text-subtext1", "{row.number}" }
                            span { class: "font-mono tabular-nums text-text",
                                "{row.time}"
                                if row.badge == RowBadge::PlusTwo {
                                    span { class: "ml-1 rounded bg-surface0 px-1 text-xs text-text",
                                        span { aria_hidden: "true", "+2" }
                                        span { class: "sr-only", "plus two penalty" }
                                    }
                                }
                            }
                            {average_cell("average of 5", row.ao5.as_deref())}
                            {average_cell("average of 12", row.ao12.as_deref())}
                        }
                    }
                }
            }
        }
      }
    }
}

#[cfg(test)]
mod tests {
    use cubeccino_core::{Puzzle, RawTime, ScrambleText, SessionId, TimingSource, UtcMillis};

    use super::*;

    const H: Precision = Precision::Hundredths;
    const T: Precision = Precision::Thousandths;

    fn solve(millis: u32, penalty: Penalty) -> Solve {
        Solve {
            id: SolveId::generate(),
            session_id: SessionId::generate(),
            puzzle: Puzzle::Cube3x3,
            cube_id: None,
            scramble: ScrambleText::new("R U").unwrap(),
            raw_time: RawTime::from_millis(millis).unwrap(),
            penalty,
            timing_source: TimingSource::Keyboard,
            recorded_at: UtcMillis::from_millis(0),
            comment: None,
        }
    }

    fn rows_for(solves: &[Solve], precision: Precision) -> Vec<ListRow> {
        let refs: Vec<&Solve> = solves.iter().collect();
        list_rows(&refs, precision)
    }

    fn plain(times: &[u32]) -> Vec<Solve> {
        times.iter().map(|&t| solve(t, Penalty::None)).collect()
    }

    #[test]
    fn no_solves_make_no_rows() {
        assert_eq!(rows_for(&[], H), Vec::<ListRow>::new());
    }

    #[test]
    fn rows_are_newest_first_with_chronological_numbers() {
        let solves = plain(&[9_000, 8_000, 7_000]);
        let rows = rows_for(&solves, H);
        let numbers: Vec<usize> = rows.iter().map(|row| row.number).collect();
        assert_eq!(numbers, [3, 2, 1]);
        let times: Vec<&str> = rows.iter().map(|row| row.time.as_str()).collect();
        assert_eq!(times, ["7.00", "8.00", "9.00"]);
        assert_eq!(rows[0].id, solves[2].id);
        assert_eq!(rows[2].id, solves[0].id);
    }

    #[test]
    fn a_time_is_shown_with_its_penalty_applied_and_a_plus_two_badge() {
        let solves = [
            solve(10_000, Penalty::PlusTwo),
            solve(10_000, Penalty::Dnf),
            solve(10_000, Penalty::None),
        ];
        let rows = rows_for(&solves, H);
        // Newest first: the plain solve, the DNF, then the +2.
        assert_eq!(
            (rows[0].time.as_str(), rows[0].badge),
            ("10.00", RowBadge::None)
        );
        assert_eq!(
            (rows[1].time.as_str(), rows[1].badge),
            ("DNF", RowBadge::None)
        );
        assert_eq!(
            (rows[2].time.as_str(), rows[2].badge),
            ("12.00", RowBadge::PlusTwo)
        );
    }

    #[test]
    fn averages_appear_from_the_fifth_and_twelfth_solve() {
        let solves = plain(&[10_000; 12]);
        let rows = rows_for(&solves, H);
        // Index 0 is the newest (number 12).
        for row in &rows {
            assert_eq!(row.ao5.is_some(), row.number >= 5, "ao5 at {}", row.number);
            assert_eq!(
                row.ao12.is_some(),
                row.number >= 12,
                "ao12 at {}",
                row.number
            );
        }
        assert_eq!(rows[0].ao5.as_deref(), Some("10.00"));
        assert_eq!(rows[0].ao12.as_deref(), Some("10.00"));
    }

    #[test]
    fn each_row_has_the_average_ending_at_its_own_solve() {
        // 10, 11, 12, 13, 14, 20: the ao5 ending at solve 5 drops the best and
        // worst of 10..14 and averages 11, 12, 13; the one at solve 6 trims 11
        // and 20 and averages 12, 13, 14.
        let solves = plain(&[10_000, 11_000, 12_000, 13_000, 14_000, 20_000]);
        let rows = rows_for(&solves, H);
        let ao5_at = |number: usize| {
            rows.iter()
                .find(|row| row.number == number)
                .and_then(|row| row.ao5.clone())
        };
        assert_eq!(ao5_at(4), None);
        assert_eq!(ao5_at(5).as_deref(), Some("12.00"));
        assert_eq!(ao5_at(6).as_deref(), Some("13.00"));
    }

    /// WCA Regulation 9f9: an average of 5 with one DNF drops it as the worst
    /// result and is still a time; with two it is a DNF.
    #[test]
    fn a_dnf_average_shows_dnf_and_one_dnf_in_five_does_not() {
        let one = [
            solve(10_000, Penalty::None),
            solve(10_000, Penalty::None),
            solve(10_000, Penalty::Dnf),
            solve(10_000, Penalty::None),
            solve(10_000, Penalty::None),
        ];
        assert_eq!(rows_for(&one, H)[0].ao5.as_deref(), Some("10.00"));

        let two = [
            solve(10_000, Penalty::Dnf),
            solve(10_000, Penalty::Dnf),
            solve(10_000, Penalty::None),
            solve(10_000, Penalty::None),
            solve(10_000, Penalty::None),
        ];
        assert_eq!(rows_for(&two, H)[0].ao5.as_deref(), Some("DNF"));
    }

    /// Hundredths average the recorded (truncated) singles: five 10.009 s
    /// solves are 10.00; thousandths average the raw milliseconds.
    #[test]
    fn row_averages_use_recorded_singles_in_hundredths_and_raw_in_thousandths() {
        let solves = plain(&[10_009; 5]);
        assert_eq!(rows_for(&solves, H)[0].ao5.as_deref(), Some("10.00"));
        assert_eq!(rows_for(&solves, T)[0].ao5.as_deref(), Some("10.009"));
        assert_eq!(rows_for(&solves, T)[0].time, "10.009");
    }

    #[test]
    fn a_thousand_solves_make_a_thousand_rows_numbered_from_the_newest() {
        let solves = plain(&vec![9_876; 1_000]);
        let rows = rows_for(&solves, H);
        assert_eq!(rows.len(), 1_000);
        assert_eq!(rows[0].number, 1_000);
        assert_eq!(rows[999].number, 1);
    }
}
