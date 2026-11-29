# PLAN_VERSION_040.md — v0.4.0 "Insights"

> **STATUS: ENRICHED STUB.** Durable decisions are captured below; subtask
> decomposition happens at activation (`cubeccino-version-activation`).

## Goal

Statistics on everything Cubeccino tracks: times over time, per cube, per
puzzle, per session, distributions and personal-best history, plus moving
data in and out of other timers.

## Task Summary

| #   | Task                              | Scope  | Depends on |
| --- | --------------------------------- | ------ | ---------- |
| 18  | Charts                            | Medium | v0.3.0     |
| 19  | Breakdowns and comparisons        | Large  | 18         |
| 20  | Import and export                 | Medium | 18         |

## Durable decisions

- **Every number comes from `cubeccino-stats`.** Charts and tables render
  results computed there; no statistic is computed in a component.
- **Charts are themed from catppuccin variables** so they follow flavour
  switches (`cubeccino-theming`). Candidate libraries: `charming` (ECharts,
  wasm renderer) or hand-written SVG components; decide at activation by
  bundle size and theming fit.
- **Breakdowns**: time-series of singles with rolling ao5/ao12/ao100 lines;
  histogram of results; PB progression (single and each average); per-cube
  comparison (count, mean, best, ao100 trend side by side); per-puzzle
  overview; activity calendar; time-of-day and day-of-week performance.
- **Import**: csTimer JSON export first (the most common source), then
  Twisty Timer; all-or-nothing per file with a preview of what will be
  imported, mapping their puzzles/sessions to Cubeccino's
  (`cubeccino-trust-boundary` import rules).
- **Export**: CSV and Cubeccino JSON (a documented, versioned format).

## Scheduled cleanup entries

- **2.C7** (Task 20): import errors name the failing field and record; see
  `PLAN_VERSION_010.md`, entry 2.C7.

## Rescheduled work

- **Random-state scrambles** (from v0.1.0 subtask 4.6; findings in its 4.1
  spike): `ScrambleKind::RandomState` for 2x2 and 3x3 at least, generated off
  the UI thread (a Web Worker on web, a background task on desktop), with the
  twsearch stderr output silenced or the dependency replaced, and the wasm32
  getrandom backend configured in the build. 4x4 only if upstream generation
  time has become practical. Assign to a task at activation.

## Open questions (decide at activation)

- Chart library choice (above).
- Whether statistics for very large histories (tens of thousands of solves)
  are computed on the server, the client, or both.
