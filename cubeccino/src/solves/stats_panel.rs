// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The statistics panel: the session summary, and a click on a statistic
//! highlights the solves it was computed from.
//!
//! [`panel_model`] is pure: it summarises the results as `precision` records
//! them (the singles are truncated first, WCA Regulations 9f1 and 9f2, see
//! [`recorded_results`]) and lists every row with the solves it highlights.
//! [`StatsPanel`] draws the rows and toggles the highlight.

use std::collections::HashSet;

use cubeccino_core::{Precision, Solve, SolveId, format_result};
use cubeccino_stats::{SUMMARY_WINDOWS, Window, summarize};
use dioxus::prelude::*;

use super::list::ROW_FOCUS_RING;
use super::{HighlightedSolves, SolveLogHandle, recorded_results};
use crate::scramble::ActivePuzzle;
use crate::settings::use_settings;

/// Which statistic a highlight belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatKey {
    /// The best single.
    BestSingle,
    /// The average or mean over the last `n` solves.
    Current(Window),
    /// The best average or mean over any `n` consecutive solves.
    Best(Window),
}

/// The solves a statistic was computed from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Highlight {
    /// The statistic.
    pub key: StatKey,
    /// Its solves.
    pub solves: HashSet<SolveId>,
}

/// Which line of the panel a row is, whatever its label says.
///
/// The session mean's label carries the counts and changes with the log, so
/// rows are told apart, and keyed in the page, by this and not by the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowId {
    /// The count of solves.
    Solves,
    /// The session mean.
    Mean,
    /// A statistic that can highlight its solves.
    Stat(StatKey),
}

/// One line of the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelRow {
    /// Which line this is; it never changes with the data.
    pub id: RowId,
    /// What the line is, such as `ao5 best`.
    pub label: String,
    /// The statistic as text, `None` when there is no value yet.
    pub value: Option<String>,
    /// The solves behind the statistic, `None` for a line that cannot be
    /// highlighted: a count, the session mean, or no value.
    pub highlight: Option<Highlight>,
}

/// Everything the panel shows, in display order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelModel {
    /// The lines.
    pub rows: Vec<PanelRow>,
}

/// The name of a window: `mo3`, `ao5`, `ao12`, ...
fn window_label(window: Window) -> String {
    match window {
        Window::MeanOf(n) => format!("mo{n}"),
        Window::AverageOf(n) => format!("ao{n}"),
    }
}

/// The panel for `solves`, a puzzle's solves in recording order.
///
/// Rows, in order: the count, the session mean, the best single, then for each
/// of [`SUMMARY_WINDOWS`] (mo3, ao5, ao12, ao50, ao100) a current and a best
/// value.
///
/// The session mean is the mean of the finished solves with DNFs left out,
/// labelled `mean (finished/all)`. That is a community convention, as csTimer
/// shows it, not a WCA rule; the mean of 3 is the WCA mean, where a DNF makes
/// it a DNF.
///
/// A current window highlights the last `n` solves and a best window the `n`
/// solves ending at the summary's end index; the best single highlights the
/// earliest solve with that result.
#[must_use]
pub fn panel_model(solves: &[&Solve], precision: Precision) -> PanelModel {
    let results = recorded_results(solves, precision);
    let summary = summarize(&results);
    let ids = |range: std::ops::Range<usize>| -> HashSet<SolveId> {
        solves
            .get(range)
            .map(|slice| slice.iter().map(|solve| solve.id).collect())
            .unwrap_or_default()
    };

    let mut rows = vec![
        PanelRow {
            id: RowId::Solves,
            label: "solves".to_owned(),
            value: Some(summary.count.to_string()),
            highlight: None,
        },
        PanelRow {
            id: RowId::Mean,
            label: format!(
                "mean ({}/{})",
                summary.count.saturating_sub(summary.dnf_count),
                summary.count
            ),
            value: summary.mean.map(|mean| mean.format(precision)),
            highlight: None,
        },
    ];

    let best_single_at = summary
        .best_single
        .and_then(|best| results.iter().position(|result| *result == best));
    rows.push(PanelRow {
        id: RowId::Stat(StatKey::BestSingle),
        label: "best single".to_owned(),
        value: summary
            .best_single
            .map(|best| format_result(best, precision)),
        highlight: best_single_at.map(|index| Highlight {
            key: StatKey::BestSingle,
            solves: ids(index..index + 1),
        }),
    });

    for ((window, current), best) in SUMMARY_WINDOWS
        .into_iter()
        .zip(summary.current)
        .zip(summary.best)
    {
        let label = window_label(window);
        let size = window.size();
        rows.push(PanelRow {
            id: RowId::Stat(StatKey::Current(window)),
            label: format!("{label} current"),
            value: current.map(|average| average.format(precision)),
            highlight: current.map(|_| Highlight {
                key: StatKey::Current(window),
                solves: ids(solves.len().saturating_sub(size)..solves.len()),
            }),
        });
        rows.push(PanelRow {
            id: RowId::Stat(StatKey::Best(window)),
            label: format!("{label} best"),
            value: best.map(|(average, _)| average.format(precision)),
            highlight: best.map(|(_, end)| Highlight {
                key: StatKey::Best(window),
                solves: ids((end + 1).saturating_sub(size)..end + 1),
            }),
        });
    }
    PanelModel { rows }
}

/// The statistics of the active puzzle's solves.
///
/// A statistic with solves behind it is a toggle button: it highlights those
/// solves in the list, and pressing it again clears the highlight. The model
/// is computed once per change of the log or the puzzle, in a memo.
///
/// It reads the [`SolveLogHandle`], the [`ActivePuzzle`] and the
/// [`HighlightedSolves`] that the app and the sidebar provide.
#[component]
pub fn StatsPanel() -> Element {
    let solves = use_context::<SolveLogHandle>();
    let active = use_context::<ActivePuzzle>();
    let highlight = use_context::<HighlightedSolves>();
    let settings = use_settings();
    // The memo reads the settings signal inside itself, so a change of
    // precision recomputes the panel.
    let model = use_memo(move || {
        let puzzle = active.get();
        let precision = settings.read().precision;
        solves.with_log(|log| panel_model(&log.solves_for(puzzle), precision))
    });

    rsx! {
        ul {
            for row in model.read().rows.iter() {
                li { key: "{row.id:?}",
                    if let Some(wanted) = row.highlight.clone() {
                        button {
                            r#type: "button",
                            aria_pressed: if highlight.is_pressed(wanted.key) { "true" } else { "false" },
                            class: "grid w-full grid-cols-2 gap-x-4 rounded border-l-4 border-mantle px-2 py-0.5 text-left hover:bg-base aria-pressed:border-text {ROW_FOCUS_RING}",
                            onclick: move |_| highlight.toggle(wanted.clone()),
                            span { class: "text-subtext1", "{row.label}" }
                            {value_cell(row.value.as_deref())}
                        }
                    } else {
                        div { class: "grid grid-cols-2 gap-x-4 border-l-4 border-mantle px-2 py-0.5",
                            span { class: "text-subtext1", "{row.label}" }
                            {value_cell(row.value.as_deref())}
                        }
                    }
                }
            }
        }
    }
}

/// A statistic's text, or a dash with a screen-reader label when there is
/// none.
fn value_cell(value: Option<&str>) -> Element {
    rsx! {
        span { class: "text-right font-mono tabular-nums text-text",
            if let Some(value) = value {
                "{value}"
            } else {
                span { aria_hidden: "true", "—" }
                span { class: "sr-only", "no value" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use cubeccino_core::{
        Penalty, Puzzle, RawTime, ScrambleText, SessionId, TimingSource, UtcMillis,
    };

    use super::*;

    const H: Precision = Precision::Hundredths;
    const T: Precision = Precision::Thousandths;

    fn solve(raw_millis: u32, penalty: Penalty) -> Solve {
        Solve {
            id: SolveId::generate(),
            session_id: SessionId::generate(),
            puzzle: Puzzle::Cube3x3,
            cube_id: None,
            scramble: ScrambleText::new("R U").unwrap(),
            raw_time: RawTime::from_millis(raw_millis).unwrap(),
            penalty,
            timing_source: TimingSource::Keyboard,
            recorded_at: UtcMillis::from_millis(0),
            comment: None,
        }
    }

    /// The hand-checked session: twelve solves, one `+2` (solve 3) and one DNF
    /// (solve 5), with raw times whose thousandths matter.
    ///
    /// ```text
    ///  #  raw ms   penalty  result ms   recorded (9f1: drop the thousandths)
    ///  1  12 345   none     12 345      12 340
    ///  2  11 999   none     11 999      11 990
    ///  3  13 001   +2       15 001      15 000
    ///  4  10 559   none     10 559      10 550
    ///  5   9 000   DNF      DNF         DNF
    ///  6  12 000   none     12 000      12 000
    ///  7   9 876   none      9 876       9 870
    ///  8  14 449   none     14 449      14 440
    ///  9  10 009   none     10 009      10 000
    /// 10  11 111   none     11 111      11 110
    /// 11  12 678   none     12 678      12 670
    /// 12  10 999   none     10 999      10 990
    /// ```
    fn session() -> Vec<Solve> {
        [
            (12_345, Penalty::None),
            (11_999, Penalty::None),
            (13_001, Penalty::PlusTwo),
            (10_559, Penalty::None),
            (9_000, Penalty::Dnf),
            (12_000, Penalty::None),
            (9_876, Penalty::None),
            (14_449, Penalty::None),
            (10_009, Penalty::None),
            (11_111, Penalty::None),
            (12_678, Penalty::None),
            (10_999, Penalty::None),
        ]
        .into_iter()
        .map(|(millis, penalty)| solve(millis, penalty))
        .collect()
    }

    fn model_of(solves: &[Solve], precision: Precision) -> PanelModel {
        let refs: Vec<&Solve> = solves.iter().collect();
        panel_model(&refs, precision)
    }

    fn row<'a>(model: &'a PanelModel, label: &str) -> &'a PanelRow {
        model
            .rows
            .iter()
            .find(|row| row.label == label)
            .unwrap_or_else(|| panic!("no row {label:?} in {:?}", model.rows))
    }

    fn value<'a>(model: &'a PanelModel, label: &str) -> Option<&'a str> {
        row(model, label).value.as_deref()
    }

    /// The ids of solves `numbers` (1-based) of `solves`.
    fn ids_of(solves: &[Solve], numbers: &[usize]) -> HashSet<SolveId> {
        numbers.iter().map(|number| solves[number - 1].id).collect()
    }

    fn highlighted(model: &PanelModel, label: &str) -> HashSet<SolveId> {
        row(model, label)
            .highlight
            .as_ref()
            .unwrap_or_else(|| panic!("{label} has no highlight"))
            .solves
            .clone()
    }

    #[test]
    fn the_rows_come_in_the_documented_order() {
        let model = model_of(&session(), H);
        let labels: Vec<&str> = model.rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "solves",
                "mean (11/12)",
                "best single",
                "mo3 current",
                "mo3 best",
                "ao5 current",
                "ao5 best",
                "ao12 current",
                "ao12 best",
                "ao50 current",
                "ao50 best",
                "ao100 current",
                "ao100 best",
            ]
        );
    }

    /// Count 12 with one DNF, so the session mean covers 11 of 12 solves. The
    /// recorded results of the finished solves sum to 130960 ms (12340,
    /// 11990, 15000, 10550, 12000, 9870, 14440, 10000, 11110, 12670 and
    /// 10990), and 130960 / 11 = 11905.45 ms, which rounds half up to the
    /// nearest hundredth as `format_average` does: 11.91 s. The session mean
    /// is a community convention (DNFs left out, as csTimer shows it), not a
    /// WCA rule.
    #[test]
    fn the_count_and_the_session_mean_leave_the_dnf_out() {
        let model = model_of(&session(), H);
        assert_eq!(value(&model, "solves"), Some("12"));
        assert_eq!(value(&model, "mean (11/12)"), Some("11.91"));
        assert_eq!(row(&model, "mean (11/12)").highlight, None);
        assert_eq!(row(&model, "solves").highlight, None);
    }

    /// The smallest recorded result is solve 7 at 9870 ms.
    #[test]
    fn the_best_single_is_the_recorded_minimum_and_highlights_its_solve() {
        let solves = session();
        let model = model_of(&solves, H);
        assert_eq!(value(&model, "best single"), Some("9.87"));
        assert_eq!(highlighted(&model, "best single"), ids_of(&solves, &[7]));
    }

    /// Mean of 3 windows ending at solves 3..=12 (a DNF makes it a DNF, WCA
    /// Regulation 9f11), in recorded milliseconds:
    ///
    /// ```text
    /// 3: (12340 + 11990 + 15000) / 3 = 13110.00
    /// 4: (11990 + 15000 + 10550) / 3 = 12513.33
    /// 5, 6, 7: contain the DNF       = DNF
    /// 8: (12000 + 9870 + 14440) / 3  = 12103.33
    /// 9: (9870 + 14440 + 10000) / 3  = 11436.67
    /// 10: (14440 + 10000 + 11110) / 3 = 11850.00
    /// 11: (10000 + 11110 + 12670) / 3 = 11260.00
    /// 12: (11110 + 12670 + 10990) / 3 = 11590.00
    /// ```
    ///
    /// Current is the one ending at 12, best the one ending at 11.
    #[test]
    fn the_mean_of_three_current_and_best_with_their_solves() {
        let solves = session();
        let model = model_of(&solves, H);
        assert_eq!(value(&model, "mo3 current"), Some("11.59"));
        assert_eq!(
            highlighted(&model, "mo3 current"),
            ids_of(&solves, &[10, 11, 12])
        );
        assert_eq!(value(&model, "mo3 best"), Some("11.26"));
        assert_eq!(
            highlighted(&model, "mo3 best"),
            ids_of(&solves, &[9, 10, 11])
        );
    }

    /// Average of 5 windows ending at solves 5..=12, dropping the best and the
    /// worst of five, a DNF counting as the worst (WCA Regulations 9f8, 9f9):
    ///
    /// ```text
    /// 5  (1-5):  drop 10550, DNF      (12340 + 11990 + 15000) / 3 = 13110.00
    /// 6  (2-6):  drop 10550, DNF      (11990 + 15000 + 12000) / 3 = 12996.67
    /// 7  (3-7):  drop 9870,  DNF      (15000 + 10550 + 12000) / 3 = 12516.67
    /// 8  (4-8):  drop 9870,  DNF      (10550 + 12000 + 14440) / 3 = 12333.33
    /// 9  (5-9):  drop 9870,  DNF      (12000 + 14440 + 10000) / 3 = 12146.67
    /// 10 (6-10): drop 9870,  14440    (12000 + 10000 + 11110) / 3 = 11036.67
    /// 11 (7-11): drop 9870,  14440    (10000 + 11110 + 12670) / 3 = 11260.00
    /// 12 (8-12): drop 10000, 14440    (11110 + 12670 + 10990) / 3 = 11590.00
    /// ```
    ///
    /// Current is the one ending at 12: 11.59. Best is the one ending at 10:
    /// 33110 / 3 = 11036.67 ms, which rounds to 11.04 s.
    #[test]
    fn the_average_of_five_current_and_best_with_their_solves() {
        let solves = session();
        let model = model_of(&solves, H);
        assert_eq!(value(&model, "ao5 current"), Some("11.59"));
        assert_eq!(
            highlighted(&model, "ao5 current"),
            ids_of(&solves, &[8, 9, 10, 11, 12])
        );
        assert_eq!(value(&model, "ao5 best"), Some("11.04"));
        assert_eq!(
            highlighted(&model, "ao5 best"),
            ids_of(&solves, &[6, 7, 8, 9, 10])
        );
    }

    /// The only average of 12 is the whole session. Five percent of 12 rounded
    /// up is one solve off each end, so the best (9870) and the DNF go, and
    /// the other ten average (130960 - 9870) / 10 = 12109 ms, which is 12.11 s.
    /// Current and best are the same window.
    #[test]
    fn the_average_of_twelve_current_and_best_are_the_same_window() {
        let solves = session();
        let model = model_of(&solves, H);
        assert_eq!(value(&model, "ao12 current"), Some("12.11"));
        assert_eq!(value(&model, "ao12 best"), Some("12.11"));
        let all: Vec<usize> = (1..=12).collect();
        assert_eq!(highlighted(&model, "ao12 current"), ids_of(&solves, &all));
        assert_eq!(highlighted(&model, "ao12 best"), ids_of(&solves, &all));
    }

    #[test]
    fn windows_longer_than_the_session_have_no_value_and_no_highlight() {
        let model = model_of(&session(), H);
        for label in ["ao50 current", "ao50 best", "ao100 current", "ao100 best"] {
            assert_eq!(value(&model, label), None, "{label}");
            assert_eq!(row(&model, label).highlight, None, "{label}");
        }
    }

    /// Thousandths average the raw milliseconds, and the singles are not
    /// truncated: the raw finished sum is 131026 ms, so the ao12 is
    /// (131026 - 9876) / 10 = 12115 ms, which is 12.115 s. In hundredths the
    /// average of the recorded singles is 12.11, not the 12.12 that rounding
    /// the raw 12.115 would give.
    #[test]
    fn thousandths_use_raw_milliseconds_where_hundredths_use_recorded_singles() {
        let model = model_of(&session(), T);
        assert_eq!(value(&model, "ao12 current"), Some("12.115"));
        assert_eq!(value(&model, "best single"), Some("9.876"));
        assert_eq!(value(&model, "mean (11/12)"), Some("11.911"));
        assert_ne!(value(&model, "ao12 current"), Some("12.12"));
        assert_eq!(
            value(&model_of(&session(), H), "ao12 current"),
            Some("12.11")
        );
    }

    #[test]
    fn an_empty_log_has_a_zero_count_and_no_values() {
        let model = model_of(&[], H);
        assert_eq!(value(&model, "solves"), Some("0"));
        assert_eq!(model.rows.len(), 13);
        for row in &model.rows[1..] {
            assert_eq!(row.value, None, "{}", row.label);
            assert_eq!(row.highlight, None, "{}", row.label);
        }
        assert_eq!(model.rows[1].label, "mean (0/0)");
    }

    #[test]
    fn a_session_of_only_dnfs_has_a_dnf_best_single_and_no_session_mean() {
        let solves = [solve(9_000, Penalty::Dnf), solve(8_000, Penalty::Dnf)];
        let model = model_of(&solves, H);
        assert_eq!(value(&model, "best single"), Some("DNF"));
        assert_eq!(highlighted(&model, "best single"), ids_of(&solves, &[1]));
        assert_eq!(value(&model, "mean (0/2)"), None);
    }

    #[test]
    fn the_best_single_highlights_the_earliest_of_equal_results() {
        let solves = [
            solve(10_000, Penalty::None),
            solve(9_990, Penalty::None),
            solve(9_990, Penalty::None),
        ];
        let model = model_of(&solves, H);
        assert_eq!(highlighted(&model, "best single"), ids_of(&solves, &[2]));
    }

    #[test]
    fn rows_have_distinct_ids_that_do_not_depend_on_the_data() {
        let full = model_of(&session(), H);
        let ids: HashSet<RowId> = full.rows.iter().map(|row| row.id).collect();
        assert_eq!(ids.len(), full.rows.len(), "every row has its own id");

        // The mean's label changes with the counts; its id does not.
        let fewer = model_of(&session()[..6], H);
        let empty = model_of(&[], H);
        for other in [&fewer, &empty] {
            let ids_of = |model: &PanelModel| -> Vec<RowId> {
                model.rows.iter().map(|row| row.id).collect()
            };
            assert_eq!(ids_of(other), ids_of(&full));
        }
        assert_ne!(
            full.rows[1].label, fewer.rows[1].label,
            "the labels differ while the ids match"
        );
    }

    /// The `key` of a list item is not in a mutation list, so the source is
    /// checked: rows are keyed by their id, not by their changing label.
    #[test]
    fn rows_are_keyed_by_their_id_and_not_by_their_label() {
        let production = include_str!("stats_panel.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        assert!(production.contains("key: \"{row.id:?}\""));
        assert!(!production.contains("key: \"{row.label}\""));
    }

    #[test]
    fn window_labels_name_means_and_averages_by_their_size() {
        assert_eq!(window_label(Window::MeanOf(3)), "mo3");
        assert_eq!(window_label(Window::AverageOf(100)), "ao100");
    }

    #[test]
    fn every_highlight_key_matches_its_row() {
        let model = model_of(&session(), H);
        for row in &model.rows {
            let Some(highlight) = &row.highlight else {
                continue;
            };
            let expected = match highlight.key {
                StatKey::BestSingle => "best single".to_owned(),
                StatKey::Current(window) => format!("{} current", window_label(window)),
                StatKey::Best(window) => format!("{} best", window_label(window)),
            };
            assert_eq!(row.label, expected);
        }
    }
}
