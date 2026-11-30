# PLAN_VERSION_010.md — v0.1.0 "First Solve"

> **STATUS: ACTIVATED.** Tasks 1–8 carry full subtask breakdowns written
> against the scaffold. Re-read the code before each task: if a seam named
> here has moved, reconcile the plan first (`agents.md`, "Multi-Step Task
> Protocol").

## Goal

A usable, good-looking timer in the browser and the desktop app, with no
server yet: generate a scramble for 2x2–7x7, time a solve with the spacebar
(or a finger), see it in a solve list with penalties, see live statistics
(single, mo3, ao5, ao12, ao50, ao100), choose which of your cubes you are
using, and switch catppuccin flavour and accent. Data persists locally in the
webview's `localStorage`; accounts and server storage arrive in v0.3.0.

## Tasks

| #   | Task                                  | Scope  | Depends on |
| --- | ------------------------------------- | ------ | ---------- |
| 1   | Publish and CI bring-up (MAINTAINER)  | Small  | none       |
| 2   | Core domain types                     | Medium | 1          |
| 3   | Timer state machine                   | Medium | 2          |
| 4   | Scramble generation and cube model    | Large  | 2          |
| 5   | Statistics engine                     | Medium | 2          |
| 6   | App shell, theming and asset pipeline | Medium | 1          |
| 7   | Timer screen                          | Large  | 3, 4, 5, 6 |
| 8   | Cube management                       | Medium | 7          |

## Execution model

- Task 1 is done by the maintainer (it needs GitHub credentials).
- Task 2 is the foundation: it lands alone, first, because Tasks 3–5 all
  consume its types.
- Tasks 3, 4, 5 and 6 are **parallel-safe**: each owns a disjoint crate
  (`cubeccino-timer`, `cubeccino-scramble`, `cubeccino-stats`, and the app's
  shell files). The only shared files are the workspace `Cargo.toml` and
  `Cargo.lock` when a task adds a dependency; the orchestrator resolves
  those trivially at merge (`parallel-work-isolation`).
- Task 7 starts when 3–6 have merged. Task 8 follows 7.

## Branches

One branch per task, `task-NN/short-name`, each merged to `main` through a
PR. Parallel tasks use worktrees at `/home/fred/GitHub/cubeccino-NN`.

## Verification (every implementation subtask)

```bash
cargo xtask test
cargo xtask lint-clippy
```

plus any subtask-specific command. Every subtask's prohibitions include: do
not touch files outside scope, do not commit, do not update plan documents,
do not proceed to the next subtask. Every subtask stops by reporting files
changed and verification results.

---

## Task 1 — Publish and CI bring-up (MAINTAINER)

**Goal.** The scaffold lives at `github.com/fredsystems/cubeccino` with CI
green and the repository settings freminal uses.

### Subtasks (Task 1)

#### 1.1 — Create the repository and push (MAINTAINER)

`gh repo create fredsystems/cubeccino --private --source . --push` (or
public). Enable the merge queue and branch protection on `main` requiring
the `CI Success` check.

**Done (2026-11-29).** Public repository `fredsystems/cubeccino`; ruleset "Main" mirrors
freminal (merge queue, `CI Success` required, deletion blocked, admin bypass); private
vulnerability reporting and Dependabot alerts enabled.

#### 1.2 — Secrets and apps (MAINTAINER)

Add `CODECOV_TOKEN`, `GH_ACCESS_TOKEN` (merge-queue skipper) and `PAT`
(flake updates) as repository secrets. Install the Renovate and Codecov apps
for the repository.

**Done (2026-11-29).** `PAT` and `CODECOV_TOKEN` added and the Renovate and
Codecov apps installed by the maintainer; `GH_ACCESS_TOKEN` is supplied by the
organisation.

#### 1.3 — First CI run

Open a trivial PR (for example the README badge row) and confirm every job
in `.github/workflows/ci.yml` passes. Any failure is fixed in this task
before Task 2 starts. In particular confirm the `build-and-check` job's
`nix develop .#ci` shell builds WebKitGTK from the binary cache rather than
from source.

**Done (2026-11-29).** PR #2 passed every job after tracking
`.cargo/config.toml`; WebKitGTK is copied from `cache.nixos.org`, not built.

---

## Task 2 — Core domain types

**Goal.** `cubeccino-core` defines every type v0.1.0 needs, with invariants
enforced at construction and serde support.

**Design (decided).**

- Module per concept: `time.rs`, `penalty.rs`, `puzzle.rs`, `id.rs`,
  `timestamp.rs`, `cube.rs`, `session.rs`, `solve.rs`, `text.rs`,
  `display.rs`. `lib.rs` re-exports the public types.
- Dependencies: `serde` (derive), `thiserror`, `uuid` (with `serde`).
  The `id-generation` feature enables `uuid/v7` and the `generate()`
  constructors; library crates never enable it, the app does. The feature
  also enables `uuid/js`, so wasm32 builds get randomness without further
  configuration (2.C4).
- Errors: one `CoreError` enum in `error.rs` with a variant per invariant.

### Subtasks (Task 2)

#### 2.1 — Solve time and penalty

Scope: `cubeccino-core/Cargo.toml`, `cubeccino-core/src/lib.rs`,
`cubeccino-core/src/time.rs`, `cubeccino-core/src/penalty.rs`,
`cubeccino-core/src/error.rs`, workspace `Cargo.toml` (adding `serde`,
`thiserror`, `uuid`).

What:

- `SolveTime` -- `#[serde(transparent)]` newtype over `u32` milliseconds.
  `SolveTime::from_millis(u32) -> Result<Self, CoreError>` rejects values
  above `SolveTime::MAX` (24 hours); `millis(self) -> u32`;
  `checked_add(self, other) -> Option<Self>`. `Ord`, `Copy`, `Debug`.
- `Penalty` -- `enum { None, PlusTwo, Dnf }`, default `None`, serde
  `rename_all = "snake_case"`.
- `SolveResult` -- `enum { Time(SolveTime), Dnf }`. `Ord` is implemented by
  hand so that `Dnf` is greater than every `Time` (the worst result).
- `SolveResult::from_raw(raw: SolveTime, penalty: Penalty) -> Result<Self,
  CoreError>`: `PlusTwo` adds 2000 ms (overflow is `CoreError`), `Dnf` yields
  `Dnf`.

Deliverable: the types plus unit tests: ordering puts `Dnf` last; `+2`
adds exactly 2000 ms; `MAX` boundary accepted and `MAX + 1` rejected; serde
round-trip of each variant.

Prohibitions: no floats anywhere; no `Display` yet (2.5).

**Done.** `SolveTime` keeps the bare-number wire format but uses serde
`try_from`/`into` so deserialisation re-checks `MAX`; `uuid` is added in 2.3,
where it is first used; `serde_json` is a dev-dependency for the round-trip tests.
Superseded by 2.C1: `from_raw` takes a `RawTime` and is infallible, and
`PenaltyOverflow` is gone.

#### 2.2 — Puzzle

Scope: `cubeccino-core/src/puzzle.rs`, `cubeccino-core/src/lib.rs`.

What: `Puzzle` -- `enum { Cube2x2, Cube3x3, Cube4x4, Cube5x5, Cube6x6,
Cube7x7 }`. `Puzzle::ALL: [Puzzle; 6]`; `layers(self) -> u8` (2..=7);
`wca_event_id(self) -> &'static str` (`"222"` … `"777"`); serde uses the
WCA event id as the string form; `FromStr` accepts the same ids;
`display_name(self) -> &'static str` (`"3x3"`).

Deliverable: tests for the id round-trip of every variant, `layers`, and an
unknown id rejected with `CoreError::UnknownPuzzle`.

**Done.** Serde names are per-variant renames, with a test pinning them to
`wca_event_id`; `error.rs` also gained the `UnknownPuzzle` variant.

#### 2.3 — Identifiers and timestamps

Scope: `cubeccino-core/Cargo.toml`, `cubeccino-core/src/id.rs`,
`cubeccino-core/src/timestamp.rs`, `cubeccino-core/src/lib.rs`.

What:

- `SolveId`, `CubeId`, `SessionId`, `UserId`: `#[serde(transparent)]`
  newtypes over `uuid::Uuid`, generated by one private macro so they cannot
  drift. Each has `from_uuid`, `as_uuid`, `Display` (hyphenated), `FromStr`.
  Under the `id-generation` feature each also has `generate() -> Self` using
  `Uuid::now_v7()`.
- `UtcMillis` -- `#[serde(transparent)]` newtype over `i64` milliseconds
  since the Unix epoch. `from_millis`, `millis`. No clock access: callers
  supply the value.

Deliverable: tests for Display/FromStr round-trip, a distinct type per id
(a compile-fail is not needed; a doc comment states it), and under
`--features id-generation` that two generated ids are distinct and ordered
by creation.

**Done.** `uuid` added here (first use); `error.rs` gained `InvalidId`; the
generation tests run in `cargo xtask test` because libraries are tested with
all features.

#### 2.4 — Validated text, cube, session and solve

Scope: `cubeccino-core/src/text.rs`, `cubeccino-core/src/cube.rs`,
`cubeccino-core/src/session.rs`, `cubeccino-core/src/solve.rs`,
`cubeccino-core/src/lib.rs`, `cubeccino-core/src/error.rs`.

What:

- `text.rs`: `BoundedText<const MAX: usize>` -- trimmed, non-empty, at most
  `MAX` characters (`chars().count()`), with `new(&str) -> Result<Self,
  CoreError>` and `as_str`. Aliases: `CubeName = BoundedText<64>`,
  `SessionName = BoundedText<64>`, `Comment = BoundedText<500>`,
  `ScrambleText = BoundedText<2000>`.
- `cube.rs`: `Cube { id: CubeId, puzzle: Puzzle, name: CubeName, brand:
  Option<CubeName>, notes: Option<Comment>, status: CubeStatus }` with
  `CubeStatus { Active, Retired }`.
- `session.rs`: `Session { id: SessionId, puzzle: Puzzle, name:
  SessionName, created_at: UtcMillis }`.
- `solve.rs`: `TimingSource { Keyboard, Touch, Stackmat }`;
  `Solve { id, session_id, puzzle, cube_id: Option<CubeId>, scramble:
  ScrambleText, raw_time: SolveTime, penalty: Penalty, timing_source,
  recorded_at: UtcMillis, comment: Option<Comment> }` with
  `result(&self) -> Result<SolveResult, CoreError>`.

All derive `Clone`, `Debug`, `PartialEq`, `Serialize`, `Deserialize`.
Deserialising a `BoundedText` re-validates (serde `try_from = "String"`).

Deliverable: tests for trimming, empty and over-length rejection (including
a multi-byte character count), deserialisation rejecting invalid text, and
`Solve::result` with each penalty.

**Done.** Struct fields are public (invariants live in the field types);
`BoundedText` exposes `MAX_CHARS`; `error.rs` gained `EmptyText` and `TextTooLong`.
Since 2.C1, `raw_time` is a `RawTime` and `result()` is infallible. See also
2.C3, 2.C5 and 2.C7.

#### 2.5 — Time display

Scope: `cubeccino-core/src/display.rs`, `cubeccino-core/src/lib.rs`.

What (rewritten 2026-11-29 with the maintainer's decisions; WCA Regulations
version April 1, 2026):

- `Precision { Hundredths, Thousandths }`.
- `format_result(result: SolveResult, precision: Precision) -> String` for
  single results. `SolveResult::Dnf` is `"DNF"`.
- `format_average(sum_millis: u64, count: NonZeroU32, precision: Precision)
  -> String` for averages and means. It rounds the exact rational
  `sum_millis / count` **once**, with integer arithmetic only (no floats;
  widen to `u128` so no input can overflow). A DNF average is displayed by
  the caller as `format_result(SolveResult::Dnf, _)`.
- `Hundredths` follows the WCA exactly, with one 10-minute threshold:
  - Singles under 10 minutes are truncated to hundredths (Regulation 9f1).
  - Singles of 10 minutes or more are truncated to whole seconds
    (Regulation 9f2).
  - Averages and means under 10 minutes are rounded to the nearest
    hundredth, half up (Regulation 9f1).
  - Averages and means of 10 minutes or more are rounded to the nearest
    second, half up (Regulation 9f2: X.49 becomes X, X.50 becomes X+1).
  - An average of exactly 10:00.000 uses 9f2. 9f1 says "under 10 minutes"
    and 9f2 says "over 10 minutes" for averages, which leaves exactly 10
    minutes uncovered. Our reading is one threshold, "10 minutes or more",
    for singles and averages alike. The doc comment states this reading.
  - The threshold is applied to the exact value, before truncating or
    rounding. The layout is chosen from the truncated or rounded value. For
    example, an average of 9:59.995 rounds to `10:00.00`, and an average of
    59.996 s is shown as `1:00.00`.
- `Thousandths` is an explicit **non-WCA** mode, documented as such. Singles
  show the exact stored milliseconds at every length, with no 10-minute
  rule. Averages are rounded half up to the nearest millisecond from the sum
  and count.
- Layout: below one minute `S.ss` (`0.50`, `59.99`); 1 to 59 minutes
  `M:SS.ss`; one hour or more `H:MM:SS.ss`. Each form has `.sss` in
  `Thousandths`, and no fraction where 9f2 applies (whole seconds): `10:00`,
  `1:02:03`. In `Thousandths`, `1:02:03.456`.

Load `cubeccino-wca-rules`.

Deliverable:

- Boundary tests: 59.999 s (`59.99`); 60.000 s (`1:00.00`); 9:59.99 and
  9:59.999 (`9:59.99`); 10:00.000 and 10:00.999 (`10:00`); 59:59.99
  (`59:59`) and 1:00:00 (`1:00:00`) in `Hundredths`, with the same values
  in `Thousandths`; truncation of x.xx9; `DNF`.
- Average rounding: at .xx5 (half up) and .xx4; at the 9f2 half second
  (X.499 and X.500); an exact 10:00.000 average; 9:59.995 rounding up to
  `10:00.00`.
- Regression: the mean of 12.344, 12.345 and 12.345 (sum 37 034 ms, count 3)
  is `12.34`.
- `Thousandths` average rounding half up (sum 3, count 2 is `0.002`), and a
  `u64::MAX` sum does not panic.

**Decided (2026-11-29).** The maintainer settled the five open questions
recorded here earlier, and the contract above states the decisions. Task 5's
design carries the matching requirement that averages keep their sum and
count.

**Done.** `display.rs`: one truncation function, one rounding function and
one renderer, all integer arithmetic in `u128`. The lib.rs crate doc now
mentions display. `Precision` also derives `Default` (`Hundredths`) and
snake_case serde, because Task 7 persists the user's choice.

#### Cleanup entries (Task 2)

##### 2.C1 — `+2` overflow makes every `Solve::result` fallible

- Surface point: final review of 2.1–2.4 (commit 2833732).
- Impact: `raw_time` may be as large as `SolveTime::MAX`, so `MAX` with
  `PlusTwo` is representable (the fields are public and deserialisable).
  `SolveResult::from_raw` and `Solve::result` therefore return `Result` for
  every solve. Every consumer (the timer in Task 3, statistics in Task 5, the
  solve list in Task 7) must decide what `PenaltyOverflow` means, so that
  rule ends up scattered across the consumers.
- Scope of fix: `cubeccino-core/src/time.rs`, `solve.rs`, `error.rs`,
  `lib.rs`.
- Decision (maintainer, 2026-11-29): cap the raw time at
  `SolveTime::MAX - 2 s`. Every construction path rejects a raw time above
  the cap, deserialisation included. `SolveResult::from_raw` and
  `Solve::result` become infallible.
- Approach: a `RawTime` newtype in `time.rs`, capped at
  `RawTime::MAX = SolveTime::MAX - 2 s`, validated in `from_millis` and in
  serde (`try_from = "u32"`), with `CoreError::RawTimeOutOfRange`.
  `Solve::raw_time` becomes a `RawTime`, so the fields stay public and the
  invariant lives in the field type. `from_raw(RawTime, Penalty) ->
  SolveResult` is infallible, and `CoreError::PenaltyOverflow` is removed.
  Consumer impact: Task 3's `TimerEvent::SolveFinished.raw_time` is a
  `RawTime` (see 2.C6).
- Verification: boundary tests at the cap (accepted, and `+2` reaches
  exactly `SolveTime::MAX`) and at cap + 1 ms (rejected, by the constructor
  and by deserialisation); `cargo xtask test`.
- Scheduling: Task 2, before 2.5.
- **Done.** `RawTime` in `time.rs`; `from_raw` and `Solve::result` are
  infallible `const fn`s, and a compile-time assertion ties the cap to
  `SolveTime::MAX`.

##### 2.C2 — No CI gate builds the pure library crates for wasm32

- Surface point: final review of 2.1–2.4.
- Impact: `cargo xtask check-app` is the only wasm32 build, and the app does
  not yet depend on `cubeccino-core`, `-timer`, `-scramble` or `-stats`. A
  change that breaks wasm32 in those crates would pass CI until Task 7 wires
  them into the app.
- Scope of fix: `xtask/src/main.rs`.
- Approach: add `cargo check --target wasm32-unknown-unknown` (no features)
  for `cubeccino-core`, `cubeccino-timer`, `cubeccino-scramble` and
  `cubeccino-stats` to `check-app`, or to a new step that `ci` runs.
- Verification: the step runs in `cargo xtask ci` and fails on a deliberate
  wasm32-only compile error in a library crate, for example
  `#[cfg(target_arch = "wasm32")] compile_error!("probe");` (checked locally,
  then reverted). A compile check cannot catch code that compiles for wasm32
  but panics at run time, such as `std::time::Instant::now()`; that stays the
  job of the crates' "no clocks" rule and review.
- Scheduling: Task 6, alongside 6.1, which already edits `xtask/src/main.rs`.
- **Done.** In `cargo xtask check-app` (which CI's `build-and-check` job and
  `cargo xtask ci` both run): one featureless `cargo check --target
  wasm32-unknown-unknown`, before the renderer clippy passes, over the four
  crates plus `cubeccino-stackmat` (whose decoder core must build for wasm32
  too); a test keeps every `cubeccino-*` crate either checked or explicitly
  excluded (`cubeccino-store`). A wasm32-only `compile_error!` probe in
  `cubeccino-stats` failed the step and was reverted. See 6.C14.

##### 2.C3 — `BoundedText` accepts control and invisible characters

- Surface point: final review of 2.1–2.4.
- Impact: `str::trim` strips only Unicode white space, so a name made of
  `U+200B` or `U+0000` is accepted although nothing is visible. Single-line
  names (`CubeName`, `SessionName`) can contain line breaks.
- Scope of fix: `cubeccino-core/src/text.rs`, `error.rs`.
- Approach: reject `char::is_control` characters, with line breaks allowed
  only in multi-line fields (`Comment`), and reject text made only of
  invisible format characters. Add a single-line / multi-line marker to the
  type if needed.
- Verification: tests for NUL, zero-width-only, and a newline in a name
  (rejected) versus a newline in a comment (accepted).
- Scheduling: Task 8. Cube management is the first UI that takes typed names
  and notes, so the rule must be in core before then.

##### 2.C4 — `id-generation` enables `uuid/js` itself

- Surface point: final review of 2.1–2.4.
- Impact: without the change, every crate that enables `id-generation` for
  wasm32 must also remember `uuid/js`.
- Scope of fix: `cubeccino-core/Cargo.toml`, the crate docs, and this
  plan's Task 2 design note.
- Decision (maintainer, 2026-11-29): approved on two conditions, both
  verified by the task lead against uuid 1.29.3:
  - `js` adds no dependencies or behaviour off wasm32. `wasm-bindgen` is
    under
    `cfg(all(target_family = "wasm", any(target_os = "unknown", target_os = "none")))`,
    and `js-sys` is under the same cfg narrowed further to
    `target_feature = "atomics"`. Every `feature = "js"` code path in `src/rng.rs` and
    `src/timestamp.rs` sits under the same cfg. The native `cargo tree` is
    unchanged.
  - A wasm32 build of `cubeccino-core` with `id-generation` plus `uuid/js`
    compiles with no extra RUSTFLAGS. On wasm, uuid uses its vendored
    WebCrypto source through `wasm-bindgen` (resolved to the pinned 0.2.130).
    `getrandom` is a uuid dependency only off wasm, so getrandom's
    `getrandom_backend` cfg is not needed.
- Approach: `id-generation = ["uuid/v7", "uuid/js"]`. Update the Cargo.toml
  comment, the crate `# Features` docs, and the design note above.
- Verification: `cargo check -p cubeccino-core --target
  wasm32-unknown-unknown --features id-generation` succeeds;
  `cargo xtask test`.
- Scheduling: Task 2, with 2.C1.
- **Done.** The feature enables `uuid/js`; `Cargo.lock` is unchanged; the
  wasm32 check with `id-generation` passes.

##### 2.C5 — `Cube` has no creation timestamp

- Surface point: final review of 2.1–2.4.
- Impact: `Session` has `created_at`, but `Cube` has no timestamp.
- Scope of fix: `cubeccino-core/src/cube.rs` and the cube table.
- Approach: add the field together with the sync-ready columns
  (`cubeccino-database`). Follow the stored-records rule in the crate docs:
  the new field is `Option` or `#[serde(default)]`.
- Verification: v0.1 cube JSON without the field still deserialises.
- Scheduling: Task 14, where the sync columns are decided for every synced
  table.
  `PLAN_VERSION_030.md` points back to this entry.

##### 2.C6 — Converting the timer's elapsed time into `RawTime`

- Surface point: final review of 2.1–2.4.
- Impact: Task 3 computes the raw time as a `u64` difference of
  `MonotonicMillis` and must turn it into a `RawTime` (2.C1), including a
  solve longer than `RawTime::MAX`. Task 3's design names `raw_time:
  SolveTime` in `TimerEvent::SolveFinished`; that field is a `RawTime`.
- Scope of fix: `cubeccino-timer`.
- Approach: `u32::try_from` followed by `RawTime::from_millis` inside the
  timer. Task 3 decides how it handles an over-long solve. A new core
  constructor is requested from the orchestrator only if call sites repeat.
- Verification: a timer test for a solve longer than 24 h.
- Scheduling: Task 3 (3.1).
- **Done.** Fixed in 3.1. The timer uses `u32::try_from`, then
  `RawTime::from_millis`. A stop past the cap emits `TimerEvent::Discarded`
  and invents no time. Tests cover the cap exactly, the cap + 1 ms,
  90 000 000 ms and more than `u32::MAX` ms. No new core constructor was
  needed.

##### 2.C7 — Text errors do not name the field

- Surface point: final review of 2.1–2.4.
- Impact: `EmptyText` and `TextTooLong` carry no field name. A failed
  deserialisation of a whole `Solve` reports only serde's position.
- Scope of fix: `cubeccino-core/src/error.rs` or the import layer.
- Approach: the importer attaches the field name and record index when it
  reports errors, and core stays field-agnostic unless that proves
  insufficient.
- Verification: an import test with a bad name reports the field and the
  record.
- Scheduling: Task 20 (import and export), the first place where a user
  needs per-field error reports.
  `PLAN_VERSION_040.md` points back to this entry.

---

## Task 3 — Timer state machine

**Goal.** `cubeccino-timer` implements the hold/release/tap model with
optional WCA inspection, deterministic and fully unit-tested. Load
`cubeccino-timer-input` and `cubeccino-wca-rules`.

**Design (decided).**

- `Instant`-free: inputs carry `MonotonicMillis(u64)`, a newtype defined in
  this crate.
- `TimerConfig { hold_threshold_ms: u32 (default 300), inspection:
  InspectionMode }` with `InspectionMode { Off, Wca }`.
- `TimerInput { Press, Release, Cancel }` -- `Cancel` is Escape.
- `TimerPhase` (public, for display): `Idle`, `Inspecting`, `Holding`,
  `Ready`, `Running`, `Stopped`.
- `Timer::new(config)`, `Timer::handle(&mut self, input: TimerInput, at:
  MonotonicMillis) -> Option<TimerEvent>`, `Timer::view(&self, now:
  MonotonicMillis) -> TimerView`.
- `TimerEvent { InspectionStarted, SolveStarted, SolveFinished { raw_time:
  RawTime, penalty: Penalty }, Discarded }`. `raw_time` is a `RawTime`,
  capped two seconds below `SolveTime::MAX` (see 2.C1 and 2.C6).
- `TimerView { phase: TimerPhase, elapsed: Option<SolveTime>,
  inspection: Option<InspectionView> }`,
  `InspectionView { remaining_ms: i64, warning: InspectionWarning,
  pending_penalty: Penalty }`,
  `InspectionWarning { None, EightSeconds, TwelveSeconds }`.

### Subtasks (Task 3)

#### 3.1 — Types and the no-inspection flow

Scope: `cubeccino-timer/Cargo.toml`, `cubeccino-timer/src/lib.rs`,
`cubeccino-timer/src/config.rs`, `cubeccino-timer/src/input.rs`,
`cubeccino-timer/src/machine.rs`, `cubeccino-timer/src/view.rs`.

What: all types above; the `InspectionMode::Off` flow: Press in `Idle` ->
`Holding`; Release before the threshold -> `Idle` (no event); `view` reports
`Ready` once `now - press >= threshold` while held; Release when ready ->
`Running` + `SolveStarted`; Press while running -> `Stopped` +
`SolveFinished` (raw time = press time - start time); Release in `Stopped`
-> `Idle`; Cancel while running -> `Idle` + `Discarded`.

Deliverable: unit tests for every transition, including release at exactly
the threshold (ready), 1 ms before (idle), and that the stop is measured at
press, not release.

Carries cleanup entry 2.C6: converting the measured duration into a
`RawTime`, including a solve longer than `RawTime::MAX`.

**Done.** `MonotonicMillis` has `new`, `millis` and `saturating_since`, and
backwards timestamps measure as 0 ms. Ignored inputs leave the state alone.
Cancel while holding or stopped returns to `Idle` without an event. A solve
longer than `RawTime::MAX` stops as `Discarded` (`Stopped`, no time), and the
running display saturates at the cap. `cubeccino-core` is a crate-local path
dependency.

#### 3.2 — WCA inspection

Scope: `cubeccino-timer/src/machine.rs`, `cubeccino-timer/src/inspection.rs`,
`cubeccino-timer/src/view.rs`.

What: with `InspectionMode::Wca`, Press+Release in `Idle` ->
`Inspecting` + `InspectionStarted`; the hold/ready/release sequence happens
during inspection; the penalty is decided at solve start from the time
since inspection started: none up to the +2 threshold, `PlusTwo` up to the
DNF threshold, `Dnf` beyond. The thresholds (15 s and 17 s) and warnings (8 s,
12 s) are cited from the current WCA Regulations in doc comments.
`SolveFinished.penalty` carries the inspection penalty; a DNF inspection still
records the raw time.

Deliverable: boundary tests at 8 000, 12 000, 15 000, 15 001, 17 000 and
17 001 ms (exact boundary semantics per the regulation text), and a test
that `Cancel` during inspection returns to `Idle`.

**Done.** The thresholds come from the Regulations of 2026-04-01: A3a1,
A3b3/A3b4, A4d1/A4d1+ and A4d2/A4d2+. Exactly 15 000 ms is a `+2`, exactly
17 000 ms is a DNF, and the warnings start at exactly 8 000 and 12 000 ms.
Inspection is timed from the release that starts it. Its penalty is decided
when the release starts the solve. An early release during inspection returns
to `Inspecting` without resetting the countdown. A `Cancel` during inspection
emits `Discarded`. Inspection never ends by itself. `lib.rs` gained the
`mod inspection;` line, which the scope had not listed.

#### 3.3 — Property tests

Scope: `cubeccino-timer/Cargo.toml`, `cubeccino-timer/tests/properties.rs`,
workspace `Cargo.toml` (adding `proptest`).

What: proptest over random input sequences with non-decreasing timestamps:
the machine never panics; `SolveFinished` is emitted only after
`SolveStarted`; every `raw_time` equals the stop press minus the start
release.

**Done.** There are four properties over random configs (hold threshold
0–1000 ms, either inspection mode) and up to 200 steps. The fourth checks that
with inspection off there is no inspection event and no penalty. `view` is read
after every input. `cargo deny check` passes with `proptest = "1.12.0"`.

#### Cleanup entries (Task 3)

##### 3.C1 — Final-review fixes in `cubeccino-timer`

- Surface point: final review of 3.1–3.3 (commit 4e88227).
- Impact:
  - Fallible integer conversions use std `TryFrom`, but
    `cubeccino-numeric-conversions` mandates `conv2`.
  - The properties never reach the over-long path, large timestamps, or WCA
    penalties.
  - Several public docs are imprecise: `TimerView.inspection` during a hold,
    `remaining_ms` at exactly 15 s, the stopped time being raw, `IdlePressed`
    shown as `Idle`, and the crate doc missing 17 s.
  - A catch-all match arm would hide new variants.
  - `Timer::handle` is not `#[must_use]`.
  - Two unit-test gaps: Release/Cancel in `Idle` with inspection on, and a
    start release timestamped before inspection.
- Scope of fix: `cubeccino-timer/` (all files), the workspace `Cargo.toml`
  (adding `conv2 = "0.4.2"`), `Cargo.lock`.
- Approach:
  - Use `conv2::ValueFrom`/`ValueInto` for `u64 -> u32` and `u64 -> i64`.
  - Add rare huge gaps and start times plus a WCA-penalty property to
    `tests/properties.rs`.
  - Fix the docs and list the ignored `(state, input)` pairs explicitly.
  - Add `#[must_use]` on `handle`, and add the missing unit tests.
- Verification: `cargo xtask test`, `cargo xtask lint-clippy`, the wasm32
  check, `cargo machete`, `cargo deny check`.
- Scheduling: Task 3, before the final report.
- **Done.** Conversions use `conv2` 0.4.2. There are six properties; a
  probe confirmed that over-long discards, more than `u32::MAX` ms, and WCA
  `+2`/DNF are all reached. The ignored pairs are explicit,
  `handle` is `#[must_use]`, and the docs are fixed. Two unit tests were added.

##### 3.C2 — `cubeccino-core` path dependency is crate-local

- Surface point: final review of 3.1–3.3.
- Impact: `cubeccino-timer` declares
  `cubeccino-core = { path, version = "0.1.0-alpha.0" }` itself, chosen to
  avoid a shared-file edit while Tasks 3–5 run in parallel. Each further
  consumer adds a copy of the version that must be bumped in step.
- Scope of fix: the workspace `Cargo.toml` and the member `Cargo.toml` files
  that depend on `cubeccino-core`.
- Approach: add `cubeccino-core` to `[workspace.dependencies]` and switch
  every member to `{ workspace = true }`.
- Verification: `cargo xtask ci`; `Cargo.lock` unchanged apart from ordering.
- Scheduling: Task 7, whose first subtask adds the app's dependency edges
  after Tasks 3–5 have merged.
- **Done** with 5.C2: every member names `cubeccino-core` as
  `{ workspace = true }`; `Cargo.lock` is unchanged. The other first-party
  crates get a workspace entry when their first consumer, the app, adds them
  in 7.1–7.3.

##### 3.C3 — `TimerConfig` has no serde support

- Surface point: final review of 3.1–3.3.
- Impact: 7.6 persists the inspection mode and hold threshold. Neither
  `TimerConfig` nor `InspectionMode` derives `Serialize`/`Deserialize`.
- Scope of fix: `cubeccino-timer/src/config.rs` and `Cargo.toml`, or the
  app's `settings.rs`.
- Approach: decide in 7.6 between serde derives in `cubeccino-timer`
  (snake_case, like `Precision`) and an app-side settings type that maps
  onto `TimerConfig`.
- Verification: a settings round-trip test in 7.6.
- Scheduling: Task 7 (7.6).
- **Done** in 7.6 (orchestrator decision: derives in `cubeccino-timer`).
  `InspectionMode` serialises as `"off"` / `"wca"`, and `TimerConfig` has
  struct-level `#[serde(default)]`. The round trip is tested in the timer
  crate and through `Settings`.

##### 3.C4 — The timer cannot take a StackMat's own time

- Surface point: final review of 3.1–3.3.
- Impact: `cubeccino-timer-input` says the StackMat's own time is
  authoritative for the solve duration. `SolveFinished.raw_time` is always
  computed from monotonic timestamps, and no input carries an external
  duration.
- Scope of fix: `cubeccino-timer` (an input or a finish path that carries a
  measured `RawTime`).
- Approach: design it together with the StackMat adapter's event mapping.
- Verification: a timer test where the reported raw time is the supplied
  time, not the timestamp difference.
- Scheduling: Task 12 (StackMat app integration), the first consumer.

---

## Task 4 — Scramble generation and cube model

**Goal.** `cubeccino-scramble` generates scrambles for 2x2–7x7 and simulates
the cube so the UI can draw the scrambled state.

**Design (decided).**

- `notation.rs`: `Face { U, D, L, R, F, B }`, `Amount { Clockwise, Double,
  CounterClockwise }`, `Move { face: Face, depth: u8 /* 1 = outer layer */,
  amount: Amount }`, `Algorithm(Vec<Move>)`. Parsing and `Display` use WCA
  notation: `R`, `R'`, `R2`, `Rw` (depth 2), `3Rw` (depth 3).
- `cube.rs`: `CubeState { layers: u8, facelets: Vec<Color> }` with
  `Color { White, Yellow, Green, Blue, Red, Orange }` in standard orientation
  (white U, green F). `CubeState::solved(layers)`, `apply(&mut self, &Move)`,
  `apply_all`, `is_solved`, `face(Face) -> &[Color]` row-major as seen from
  outside.
- `random_move.rs`: random-move generator taking `&mut impl rand::Rng`.
- Generated scrambles are returned as `Scramble { puzzle: Puzzle,
  algorithm: Algorithm }` with `to_text() -> ScrambleText`.

### Subtasks (Task 4)

#### 4.1 — Spike: twsearch on wasm32 (READ-ONLY)

Scope: a throwaway crate under `/tmp/opencode/` (nothing in the repository).

Deliverable, a report answering: does `twsearch` 0.10 compile for
`wasm32-unknown-unknown` (and with which features); the release wasm size
added by `random_scramble_for_event` for 2x2, 3x3 and 4x4; first-call and
steady-state generation time for each in a browser and natively; whether it
exposes seeded generation (`derive_scramble_for_event_seeded`) usable for
golden tests. The orchestrator decides from this report whether 4.6 goes
ahead and records the decision here.

**Done (2026-11-29).** Findings (twsearch 0.10.0, native release build on the
dev shell's stable toolchain):

- Builds for wasm32 only with `default-features = false` (the default `simd`
  feature needs nightly on every target) and with getrandom's `wasm_js`
  backend forced through `--cfg getrandom_backend="wasm_js"`, which `dx` does
  not pass by default.
- Size: about +250 KiB of wasm after `wasm-opt -Oz` (+95 KiB gzipped) for
  2x2, 3x3 and 4x4.
- Speed: 2x2 well under 1 ms. 3x3 median 20 ms, but one call in 20 took 2 s.
  4x4 first call 52 s, later calls 4.6–21 s, one still running after 100 s.
  No browser numbers were measured.
- `derive_scramble_for_event_seeded` is public and deterministic (seed byte 0
  is `0x67`, byte 1 the derivation level 8), usable for golden tests.
- Licences: twsearch and cubing are MPL-2.0; every transitive licence is in
  `deny.toml`'s allow list. `instant` carries the unmaintained advisory
  RUSTSEC-2024-0384.
- The library prints search progress to stderr on every 3x3 and 4x4 call,
  plus an unconditional `dbg!`, with no API to silence it; `clap`,
  `indicatif` and `console` are non-optional dependencies.

Decision: 4.6 does not go ahead in v0.1.0 (see 4.6).

#### 4.2 — Notation

Scope: `cubeccino-scramble/Cargo.toml`, `cubeccino-scramble/src/lib.rs`,
`cubeccino-scramble/src/notation.rs`, `cubeccino-scramble/src/error.rs`.

What: the notation types; `FromStr` for `Move` and `Algorithm`
(whitespace-separated); `Display`; `Move::inverse`; `Algorithm::inverse`.
Depth above the puzzle's half-size is rejected by a separate
`Algorithm::validate_for(layers: u8)`.

Deliverable: round-trip tests for every face, amount and depth form;
rejection tests (`R3`, `Rw'2`, empty tokens); inverse-of-inverse identity.

**Done (baadaf5).** `Move` fields are private behind `Move::new`, which
rejects depth 0 (`ScrambleError::ZeroDepth`). The final review (c108ee3)
made `2Rw` parse as `Rw` per WCA Regulation 12a2+; `1Rw`, `03Rw` and
rotations are rejected, and `Display` is canonical (`Rw`), so
`parse(display(m)) == m`. `InvalidMove` keeps at most 32 characters. Adds
`Face::axis` and `Axis` for the generator. Maximum depth is `layers / 2`.

#### 4.3 — Facelet model

Scope: `cubeccino-scramble/src/cube.rs`, `cubeccino-scramble/src/lib.rs`.

What: `CubeState` as designed; layer turns implemented generically for any
`layers` in 2..=7 (outer-face rotation plus the strip cycle for each turned
layer).

Deliverable: for every size, every move applied four times is the identity;
`(R U R' U')` six times is the identity on 3x3–7x7; a scramble followed by
its inverse is solved; one golden test per size comparing the U face after a
fixed algorithm to hand-verified colours.

**Done (84852a7).** Turns rotate 3D sticker coordinates instead of per-face
strip tables, which is generic in size and depth. `solved` and `apply` return
`Result` (layer range and over-deep moves are rejected, state untouched);
`apply` takes `Move` by value since it is `Copy`. Cross-checked with
hand-written strip tables for every face and depth, a hand-derived `R F`, and
the known orders of `R U` (105 on 3x3, 15 on 2x2). Golden U faces after
`B U' R U` (wide variants on 4x4+) were re-derived by the task lead.

#### 4.4 — Random-move generator

Scope: `cubeccino-scramble/Cargo.toml`, `cubeccino-scramble/src/random_move.rs`,
`cubeccino-scramble/src/lib.rs`, workspace `Cargo.toml` (adding `rand` with
`default-features = false` and `rand_chacha` as a dev-dependency).

What: `random_move_scramble(puzzle, rng) -> Scramble`. Lengths: 2x2 11,
3x3 25, 4x4 40, 5x5 60, 6x6 80, 7x7 100. Allowed depths: 1 on 2x2/3x3,
1–2 on 4x4/5x5, 1–3 on 6x6/7x7; on even cubes the half-depth move
(depth `layers / 2`) is drawn only on U, R and F, so 2x2 uses U, R, F only
(decided in 4.C1). Constraint: within a run of consecutive
moves on the same axis, no (face, depth) pair repeats -- this removes
cancellations and redundant commuting sequences. Amounts uniform.

Deliverable: tests with a seeded `ChaCha8Rng`: exact length per puzzle;
no axis-run repeats over 10 000 generated scrambles; every move passes
`validate_for`; a golden scramble per puzzle for a fixed seed.

**Done (4d51f25).** `Scramble` lives in its own `scramble.rs` with private
fields, a validating `Scramble::new`, and `to_text` returning `Result`
(`ScrambleError::Text` wraps `CoreError`, since `ScrambleText::new` is
fallible). Each move is drawn uniformly from the allowed (face, depth) pairs
minus those used in the current same-axis run, then the amount uniformly. The
library pulls no `getrandom`. The task lead hand-checked every golden string
against the length, depth and axis-run rules. See 4.C1.

#### 4.5 — Puzzle-level API

Scope: `cubeccino-scramble/src/lib.rs`, `cubeccino-scramble/src/generator.rs`.

What: `ScrambleKind { RandomMove, RandomState }`;
`generate(puzzle, kind, rng) -> Result<Scramble, ScrambleError>` where
`RandomState` returns `ScrambleError::Unsupported` until 4.6 lands;
`preview(&Scramble) -> CubeState` (solved state with the scramble applied).

Deliverable: tests for dispatch and `preview` of a known scramble.

**Done (9521765).** `RandomState` returns `ScrambleError::Unsupported {
puzzle, kind }` without drawing from the rng. `preview` keeps its infallible
signature through the new `CubeState::for_puzzle` and a crate-internal
`CubeState::scrambled` (a `Scramble`'s moves already fit its puzzle); this touched
`error.rs` and `cube.rs` beyond the listed scope.

#### 4.6 — Random-state 2x2/3x3/4x4 via twsearch (conditional on 4.1)

**Rescheduled to v0.4.0 (2026-11-29).** Reasons, from the 4.1 findings: a
3x3 call can take seconds, so random-state needs generation off the UI thread
(a Web Worker on web), which v0.1.0 does not design; 4x4 is unusable at
seconds to minutes per scramble; the library writes to stderr on every call
with no way to turn it off; and the wasm32 build needs a getrandom cfg flag
threaded through the `dx` build. v0.1.0 uses random-move scrambles for every
puzzle, and 4.5's `ScrambleKind::RandomState` returns
`ScrambleError::Unsupported`. `PLAN_VERSION_040.md` carries the follow-up.

#### 4.7 — Benchmark

Scope: `cubeccino-scramble/Cargo.toml`, `cubeccino-scramble/benches/generate.rs`,
workspace `Cargo.toml` (adding `criterion`).

What: Criterion benchmarks for `generate` per puzzle and kind, and `preview`
for 7x7. Record the baseline numbers in this plan section (the
`performance-benchmarks` procedure).

**Done (0f5726a).** `cargo bench -p cubeccino-scramble --bench generate`.
The random-state rows measure the `Unsupported` error path until random-state
generation exists. Baseline (Criterion mean estimate, 2026-11-29, dev shell,
32-core host at load about 2.7); a no-change rerun moved every row by at most
2.5%:

| Benchmark                   | Baseline  |
| --------------------------- | --------- |
| generate/random_move/2x2    | 427.66 ns |
| generate/random_move/3x3    | 962.07 ns |
| generate/random_move/4x4    | 2.9860 µs |
| generate/random_move/5x5    | 4.4971 µs |
| generate/random_move/6x6    | 8.0779 µs |
| generate/random_move/7x7    | 10.093 µs |
| generate/random_state/(all) | 3.71 ns   |
| preview/7x7                 | 229.88 µs |

#### Cleanup entries (Task 4)

##### 4.C1 — Rotation-equivalent half-depth moves on even cubes

- Surface point: review of 4.4 (commit 4d51f25).
- Impact: on an even cube the deepest allowed moves on opposite faces (`R`
  and `L` on 2x2, `Rw` and `Lw` on 4x4, `3Rw` and `3Lw` on 6x6) together
  turn the whole cube, so one equals the other plus a rotation. A run such
  as `Lw2 Rw'` (4x4 golden) is therefore one effective move, which the axis-run
  constraint was meant to prevent. Scrambles stay valid; they are slightly
  weaker than their length suggests. Odd cubes are unaffected.
- Scope of fix: `cubeccino-scramble/src/random_move.rs` and its golden tests.
- Decision (orchestrator, 2026-11-29): on even cubes, draw depth
  `layers / 2` only on `U`, `R` and `F` (on 2x2 that means only `U`, `R`,
  `F`); odd cubes unchanged. This is the rule of TNoodle, the WCA's official
  scrambler (`CubePuzzle.CubeState.getScrambleSuccessors` in
  `thewca/tnoodle-lib`, which skips L, D and B for the half-depth move of an
  even cube); it is a reference implementation, not a WCA regulation.
- Verification: a test that no generated even-cube scramble contains a
  half-depth move on `D`, `L` or `B`; regenerated and re-checked goldens.
- Scheduling: Task 4, before merge.
- **Done (d9332f5).** The allowed pairs are built once per scramble. Only the
  2x2, 4x4 and 6x6 goldens changed; the task lead hand-checked them. Against
  the 4.7 baseline, `generate/random_move/*` is 20–54% faster in the same
  session where the untouched `generate/random_state/*` moved about 2%. An
  earlier per-draw filter cost odd cubes 12–14% and was reworked before
  commit.

##### 4.C2 — Each turn rebuilds every sticker

- Surface point: final review of Task 4.
- Impact: `CubeState::turn` recomputes all `6n²` sticker positions and
  allocates a new vector per move, so `preview/7x7` costs about 230 µs. That
  is fine once per scramble, but too slow if the preview were recomputed on
  every render.
- Scope of fix: Task 7's scramble preview component; `cubeccino-scramble`
  only if a per-render call is unavoidable.
- Approach: compute `preview` once per new scramble (memoised with the
  scramble), never per frame. If profiling still shows it, touch only the
  turned layers in `turn` and compare against the `preview/7x7` baseline.
- Verification: the 7.3 review confirms `preview` runs once per scramble.
- Scheduling: Task 7 (7.3, scramble bar and preview).
- **Done** in 7.3. `draw_scramble` calls `preview` once and stores the
  result in `CurrentScramble`. A source test checks that the bar and preview
  components never compute a preview. `cubeccino-scramble` is unchanged
  (`preview/7x7` 225.76 µs).

---

## Task 5 — Statistics engine

**Goal.** `cubeccino-stats` computes every statistic the timer screen shows,
exactly. Load `cubeccino-wca-rules`.

**Design (decided).**

- Functions take `&[SolveResult]` in chronological order (oldest first), so
  the crate does not depend on how solves are stored.
- `Average` results are an `AverageResult` that is either a DNF or the
  exact sum and count of the counted results, displayed through
  `cubeccino-core::format_average` (see the requirement below). Comparisons
  between averages, such as finding the best average, should be exact, for
  example by cross-multiplying (`sum_a * count_b` against `sum_b * count_a`
  in `u128`), and never compare rounded values.
- **Requirement (maintainer decision, recorded with Task 2):**
  `AverageResult` carries the exact sum and count of the counted results,
  for example `Mean { sum_millis: u64, count: NonZeroU32 }`, never
  pre-rounded milliseconds. `cubeccino-core::format_average(sum_millis,
  count, precision)` rounds the exact rational once. Rounding to milliseconds
  first would round twice and can display the wrong hundredth. Task 5 picks
  the exact type; this requirement is fixed.
- Trimming: `trim_count(n) = ceil(n * 5 / 100)` per side for `n >= 12`; for
  `n = 5` it is 1; `n < 5` is not an average (means only). Documented as the
  community convention, not a WCA rule, except ao5 (cite the regulation).

### Subtasks (Task 5)

#### 5.1 — Single, mean and average

Scope: `cubeccino-stats/Cargo.toml`, `cubeccino-stats/src/lib.rs`,
`cubeccino-stats/src/basic.rs`, `cubeccino-stats/src/average.rs`.

What: `best_single`, `worst_single`, `mean_of(results)` (any DNF -> DNF),
`average_of(results)` with trimming and DNF rules (DNFs beyond the trimmed
worst count make the average DNF), `trim_count(n)`.

Deliverable: tests: ao5 with zero, one and two DNFs; ao12 with one and two
DNFs; mo3 with a DNF; trim counts for 5, 12, 50, 100, 1000; ties.

**Done.** `AverageResult` is `Mean { sum_millis: u64, count: NonZeroU32 } |
Dnf`, with hand-written `Eq`/`Ord` by exact value (`u128` cross-multiplication,
DNF last) and no `Hash`; `format(precision)` goes through `format_average`.
`trim_count` uses the 5% formula for every `n >= 5` (6–11 trim one, like ao5).
More than `u32::MAX` counted results give `None`: all results for
`mean_of`, the results left after trimming for `average_of`. `conv2 =
"0.4.2"` added to the workspace.

#### 5.2 — Rolling statistics

Scope: `cubeccino-stats/src/rolling.rs`, `cubeccino-stats/src/lib.rs`.

What: `current_average(results, n)` (the last `n`), `best_average(results,
n)` (minimum over every window, returning the window's end index), and
`rolling_averages(results, n) -> Vec<Option<AverageResult>>` for charts.
Best-average uses a sliding window with an order-statistics structure, not a
re-sort per window.

Deliverable: tests against a brute-force reference implementation in the
test module (proptest over random result lists), and a Criterion benchmark
for `best_average(10_000 results, 100)` with the baseline recorded here.

**Done.** The window is a `Window { MeanOf(n), AverageOf(n) }` enum (the plan's
`n`), because the summary needs a mean of 3 and "average of 3" is undefined;
`MeanOf(0)` and `AverageOf(n < 5)` yield `None`. `best_average` returns the
inclusive end index, and the earliest window wins ties. The order-statistics
structure is a Fenwick tree over coordinate-compressed times in its own
module, `order_statistics.rs`. The proptests compare against a brute-force
`mean_of` / `average_of` per window. Workspace gained `criterion = "0.8.2"` and
`proptest = "1.12.0"`.

Criterion baseline (2026-11-29, maintainer workstation, two runs within 1%):

| Benchmark                  | Baseline                      |
| -------------------------- | ----------------------------- |
| `best_average_10000_ao100` | 1.12 ms (1.118 ms – 1.122 ms) |

#### 5.3 — Session summary

Scope: `cubeccino-stats/src/summary.rs`, `cubeccino-stats/src/lib.rs`.

What: `SessionSummary { count, dnf_count, best_single, mean, current:
[Option<AverageResult>; 5], best: [Option<(AverageResult, usize)>; 5] }`
for window sizes `[3 (mean), 5, 12, 50, 100]`, computed by
`summarize(results)`. Window sizes are a `const SUMMARY_WINDOWS`.

Decided (orchestrator, 2026-11-29, for v0.1.0; may be revisited): `mean` is
the mean of the non-DNF results (csTimer's "mean (n/m)"), and `None` when
there are none. It is documented as a community convention, not a WCA rule,
in contrast to mo3 (Regulations 9f10 and 9f11), where any DNF makes the mean
a DNF. The UI should label it with the counted solves, for example
"mean (118/120)", built from `count` and `dnf_count`.

Deliverable: a test on a fixed 120-result fixture comparing every field to
hand-computed values.

**Done.** `summarize` maps `SUMMARY_WINDOWS` (a `[Window; 5]`) through
`current_average` and `best_average`. `mean` follows the decision above.
The fixture test compares the whole struct and, separately, every exact sum
and count, so a wrong count with an equal value fails.

#### Cleanup entries (Task 5)

##### 5.C1 — Averages use millisecond singles, not 9f1-truncated singles

- Surface point: final review of 5.1–5.3 (commit 3f9d861).
- Impact: WCA Regulation 9f1 truncates each single under 10 minutes to
  hundredths, and an average is then the mean of the recorded singles,
  rounded. `cubeccino-stats` sums the stored milliseconds. With a
  millisecond source shown in `Precision::Hundredths` the screen can
  disagree with itself: five singles of 10.009 s each show as `10.00`, but
  their ao5 (30 027 / 3 ms) shows as `10.01`, where a WCA scorecard gives
  `10.00`. A StackMat (hundredths only) is unaffected.
- Decision (orchestrator, 2026-11-29, while the maintainer is away; may be
  revisited): option (a), implemented at the caller. `cubeccino-stats` stays
  precision-agnostic and averages whatever results it is given (its docs say
  so). When the display precision is `Hundredths`, the app first maps each
  single to its WCA-recorded value: truncated to hundredths under 10
  minutes (Regulation 9f1) and to whole seconds from 10 minutes (Regulation
  9f2). It then passes those to the statistics functions, so the singles
  shown and the averages agree, as on a WCA scorecard. `Thousandths` passes
  the raw milliseconds.
- Scope of fix: `cubeccino-core/src/display.rs` (the truncation helper) and
  the app's statistics wiring. `cubeccino-stats` is unchanged.
- Approach: a `SolveResult::recorded(precision) -> SolveResult` (or an
  equivalent free function) next to `format_result`, sharing its truncation
  rule so the two cannot drift; the app maps the session's results through it
  before calling `summarize` and the rolling functions.
- Verification: a test where truncation changes the rounded hundredth: five
  10.009 s singles give an ao5 of `10.00` in `Hundredths` (recorded singles)
  and `10.009` in `Thousandths` (raw milliseconds).
- Scheduling: Task 7, which owns both the core helper and the app wiring,
  before the statistics panel displays averages.
- **Done** in 7.4, where the list's per-row averages are the first averages
  shown. `SolveResult::recorded` uses `format_result`'s truncation function,
  with boundary tests. The app's `recorded_results` feeds every statistic.
  Five 10.009 s singles give an ao5 of `10.00` in `Hundredths` and `10.009`
  in `Thousandths`.

##### 5.C2 — First-party path dependency without a version or workspace entry

- Surface point: final review of 5.1–5.3 (`cubeccino-stats/Cargo.toml`).
- Impact: `cubeccino-core = { path = "../cubeccino-core" }` is the first
  internal dependency edge. Tasks 3 and 4 add the same edge in parallel, so
  the pattern should be one decision, not three.
- Scope of fix: workspace `Cargo.toml` and every member `Cargo.toml` with a
  first-party dependency.
- Approach: declare first-party crates once in `[workspace.dependencies]`
  (path plus `version`) and use `{ workspace = true }` in members.
- Verification: `cargo xtask ci`; `cargo machete`.
- Scheduling: Task 7, which merges after Tasks 3–6 and adds the app's edges
  to every library crate.
- **Done** with 3.C2: one pattern, a `[workspace.dependencies]` entry with
  `path` and `version`, and `{ workspace = true }` in members. `cargo
  machete` is clean.

##### 5.C3 — Final review fixes

- Surface point: final review of 5.1–5.3.
- Impact and approach: 9f7 cited for average rules it does not state
  (now 9f8, 9f9, 9f11, 9f13); proptests never reached trims of 3 to 5 (now
  `AverageOf(41, 50, 60, 100)` and DNF count at the trim boundary); a
  failure comment in the sliding pass overstated recovery; `RankedMultiset`
  could be left inconsistent by a failed update; one misnamed test; no
  `size_hint` on the sliding iterator; an `as` in a test.
- Scope of fix: `cubeccino-stats/src/`.
- Verification: `cargo xtask test`, `cargo xtask lint-clippy`, benchmark
  within 15% of the 5.2 baseline.
- Scheduling: Task 5, before the final report.
- **Done.** `best_average_10000_ao100` after the fixes: 1.113 ms (−1.5%).

##### 5.C4 — PR review fixes

- Surface point: automated review of the Task 5 pull request.
- Impact and approach: docs called the ao5 "the WCA average" although the
  inputs are stored milliseconds, not 9f1-recorded results (now qualified, and
  the crate docs say it is precision-agnostic; see 5.C1); the `average_of`
  `u32::MAX` limit applies to the counted results after trimming, not the
  input length (doc and the 5.1 note corrected); tests that promised to check
  the exact sum and count compared by value, which would accept `{14, 1}` for
  `{42, 3}` (now destructured in `average.rs` and the `rolling.rs` unit
  tests). The 5.C1 decision was recorded in the same change.
- Scope of fix: `cubeccino-stats/src/`, this section.
- Verification: `cargo xtask test`, `cargo xtask lint-clippy`; a mutation to
  an equal-value pair (33 345 / 3 as 11 115 / 1, and 36 000 / 3 as
  12 000 / 1) fails the converted tests.
- Scheduling: Task 5, before merge.
- **Done** in 9eeb7e1.

---

## Task 6 — App shell, theming and asset pipeline

**Goal.** The app has its final layout skeleton, compiled Tailwind, and a
working flavour/accent switcher on web and desktop. Load
`cubeccino-theming`.

**Design (decided).**

- Module layout under `cubeccino/src/`: `main.rs` (launch only), `app.rs`
  (root component, context providers), `theme/` (`mod.rs`: `Flavor`,
  `Accent`, `ThemeSettings`; `apply.rs`: writes `data-flavor` /
  `data-accent` through `document::eval`), `layout/` (`mod.rs`, `header.rs`,
  `sidebar.rs`), `storage.rs` (local persistence, 6.3).
- `Flavor { Latte, Frappe, Macchiato, Mocha }`, `Accent` with the 14
  catppuccin accents; default `Mocha` / `Mauve`.

### Subtasks (Task 6)

#### 6.1 — Stylesheet in the build

Scope: `xtask/src/main.rs`, `cubeccino/src/main.rs`, `cubeccino/assets/`
(new directory, `.gitkeep` only), `.gitignore`.

Carries cleanup entry 2.C2: a wasm32 `cargo check` gate for the pure library
crates, in `xtask/src/main.rs`.

What: the app loads the compiled stylesheet with
`const MAIN_CSS: Asset = asset!("/assets/main.css")` and
`document::Stylesheet { href: MAIN_CSS }`. Because `asset!` fails to compile
when the file is missing, every xtask path that builds or lints the app
(`check_app`, the app pass of `test_libs` and `test_docs`, and a new
`serve` subcommand that runs `css --watch` alongside `dx serve`) first runs
`css(CssMode::Once, CssOutput::Readable)` when `cubeccino/assets/main.css`
does not exist. Add a unit test for the "needs CSS" predicate.

Deliverable: `cargo xtask check-app` passes from a clean checkout; `dx
serve --package cubeccino --platform web` shows the page styled in mocha.

**Done (2026-11-29).** `ensure_css` runs before `check_app`, `coverage` and the app
passes of `test_libs` / `test_docs`; `cargo xtask serve [--platform web|desktop]`
added. `MAIN_CSS` carries a reasoned `#[expect(clippy::volatile_composites)]` for
manganis's `read_volatile`. Visual mocha check is the maintainer's; see 6.C1.

#### 6.2 — Theme types and switching

Scope: `cubeccino/Cargo.toml`, `cubeccino/src/main.rs`, `cubeccino/src/app.rs`,
`cubeccino/src/theme/mod.rs`, `cubeccino/src/theme/apply.rs`.

What: the theme types with `serde` (lower-case names matching the
`data-*` values) and `ALL` constants; a `ThemeSettings` signal in context;
`apply_theme(settings)` sets both attributes on `document.documentElement`.

Deliverable: unit tests that every `Flavor`/`Accent` serialises to exactly
the attribute value present in `styles/catppuccin.css` (the test reads the
CSS file and checks each selector exists).

**Done (2026-11-29).** `Flavor` / `Accent` / `ThemeSettings` with `ALL`, attribute values,
labels and serde; context signal plus `apply_theme` via `document::eval`. A provisional
`ThemePicker` in `app.rs` made switching usable until the header's theme menu
(replaced in 6.4).

#### 6.3 — Local persistence

Scope: `cubeccino/src/storage.rs`, `cubeccino/src/app.rs`, `cubeccino/Cargo.toml`.

What: `LocalStore` with `load<T: DeserializeOwned>(key) -> Option<T>` and
`save<T: Serialize>(key, &T)`, implemented over `localStorage` through
`document::eval` (works in the browser and in the desktop webview). Keys are
namespaced `cubeccino.v1.<name>`. Corrupt or unparsable values are logged
and treated as absent, never a panic. Theme settings persist through it.

Deliverable: unit tests for key namespacing and the corrupt-value path (the
eval boundary is wrapped behind a small trait so tests use an in-memory
implementation).

**Done (2026-11-29).** `LocalStore` over a `StorageBackend` trait (`EvalStorage` in
production); `load` is `async` because `document::eval` is. The theme is restored once
(`ThemeRestore`) before changes are saved under `cubeccino.v1.theme`. See 6.C2.

#### 6.4 — Layout skeleton

Scope: `cubeccino/src/app.rs`, `cubeccino/src/layout/mod.rs`,
`cubeccino/src/layout/header.rs`, `cubeccino/src/layout/sidebar.rs`.

What: a responsive layout: header (app name, puzzle selector placeholder,
theme menu with flavour and accent pickers), main timer area, and a sidebar
(solve list and statistics placeholders) that becomes a bottom sheet under
the `md` breakpoint. Only catppuccin tokens.

Deliverable: `dx serve` renders the layout at desktop and phone widths;
screenshots attached to the PR for maintainer review (MAINTAINER sign-off on
the look before Task 7).

**Done (2026-11-29).** Header with theme menu (flavour buttons, accent swatches,
Escape and outside-click close), timer placeholder, sidebar that is a bottom sheet
below `md`. Look signed off by the maintainer on 2026-11-29. See 6.C3.

#### 6.C1 — CI pre-commit clippy on a clean checkout

Surface point: 6.1. `asset!("/assets/main.css")` fails to compile when the
gitignored stylesheet is absent. The shared `clippy` pre-commit hook runs
`cargo clippy --workspace --all-targets` (the app included) and, in
`.github/workflows/ci.yml`, `pre-commit run --all-files` runs before any
`cargo xtask` command, so on a fresh CI checkout the hook fails with "Asset at
/assets/main.css doesn't exist" (reproduced locally by removing the file).

Impact: the `build-and-check` CI job fails on the Task 6 PR; a fresh local clone
fails the clippy hook until any xtask app path has run.

Scope of fix: `.github/workflows/ci.yml` (outside every Task 6 subtask's scope).

Approach: run `cargo xtask css` before `pre-commit run --all-files` in the
`build-and-check` step. An alternative (a `build.rs` in the app generating the
stylesheet) is a design decision for the orchestrator.

Verification: CI `build-and-check` passes on the Task 6 PR from a clean checkout.

Scheduling: Task 6, before merge; needs the orchestrator to grant the
`ci.yml` scope or choose the alternative.

**Implemented (2026-11-29); CI confirmation pending on the PR.** Orchestrator chose the
CI step: `build-and-check` runs `cargo xtask css` before `pre-commit run --all-files`
(`tailwindcss` is in the `ci` shell); a clean-checkout simulation passes the clippy hook.
The local fresh-clone half of the impact remains; see 6.C15.

#### 6.C2 — Spurious theme warning on the web renderer

Surface point: 6.2, found during 6.3. The web evaluator in `dioxus-web` 0.7.10
(`document.rs`) reports a script whose result stringifies to `undefined` as
`EvalError::Communication`. `theme_script` returns nothing, so `apply_theme`
logs "could not apply the theme" on every change in the browser although the
attributes are set.

Impact: a misleading warning in the browser console on every theme change.

Scope of fix: `cubeccino/src/theme/apply.rs`.

Approach: end `theme_script` with `return null;` (as `set_script` in
`storage.rs` already does) and assert it in the script test.

Verification: the updated unit test; `cargo xtask test`, `lint-clippy`.

Scheduling: Task 6, immediately after 6.3 (before 6.4).

**Done (2026-11-29).** `theme_script` ends in `return null;`, with a test.

#### 6.C3 — Unused attribute-value lookups after the theme menu

Surface point: 6.4. The header's button pickers replaced the provisional
`select` pickers, leaving `Flavor::from_attribute_value` and
`Accent::from_attribute_value` (added in 6.2) without callers; clippy denies
the dead code.

Impact: `cargo xtask lint-clippy` fails.

Scope of fix: `cubeccino/src/theme/mod.rs` (the two functions and their tests).

Approach: delete them; a later feature that parses attribute values can
reintroduce a lookup with its caller.

Verification: `cargo xtask lint-clippy`, `cargo xtask test`.

Scheduling: Task 6, in the 6.4 commit (needed for that commit to be green).

**Done (2026-11-29).** Removed in the 6.4 commit.

#### 6.C4 — Layout contrast, colour-only state and theming gaps

Surface point: final Task 6 review of 6.4. In Latte, `text-subtext0` on
`bg-base` / `bg-mantle`, `text-subtext1` on `bg-surface0`, `text-text` on
`bg-surface1` / `bg-surface2`, the `text-accent` heading and `text-base` on
`bg-accent` fall below WCAG 2.2 AA 4.5:1; the selected flavour is shown by
colour alone; bare `shadow` emits Tailwind's black shadow colour; the panel
class carries `flex` alongside `hidden`; the pickers use `aria-pressed`
instead of the radio-group pattern; the puzzle `select` lacks the focus
ring; the `-` placeholders read as "dash"; `FlavourPicker` mixes spellings;
the colour-scan test misses arbitrary values; two tests restate constants.

Impact: theming-skill accessibility rules not met in Latte.

Scope of fix: `cubeccino/src/layout/{mod,header,sidebar}.rs`,
`cubeccino/src/theme/mod.rs` (label test only).

Approach: AA-passing token pairs, a non-colour selected marker, `shadow-crust`,
radio-group ARIA, a contrast test that parses all four flavours of
`styles/catppuccin.css` for every text/background pair the layout uses.

Verification: the contrast test; `cargo xtask test`, `lint-clippy`.

Scheduling: Task 6, after the final review, before the report.

**Done (2026-11-29).** AA-passing pairs guarded by a four-flavour contrast test; native
radio inputs with a check glyph; no shadow; puzzle select focus ring; spoken "no value".

#### 6.C5 — xtask paths relative to the current directory

Surface point: final Task 6 review of 6.1. `ensure_css`, `css` and `serve`
resolve `cubeccino/...` against the current directory, so `cargo xtask
check-app` from a subdirectory fails; `Serve` lacks a `visible_alias`.

Impact: xtask app paths only work from the workspace root.

Scope of fix: `xtask/src/main.rs`.

Approach: resolve the workspace root from `CARGO_MANIFEST_DIR` and run
`tailwindcss` / `dx` there; add an alias and group `Serve` with `Css`.

Verification: a unit test for the root resolution; `cargo xtask check-app`
from `cubeccino/`.

Scheduling: Task 6, after 6.C4.

**Done (2026-11-29).** `workspace_root()` anchors CSS, `serve`, markdownlint, typos and the
lib-target probe; `serve` aliased `s` and grouped with `css`.

#### 6.C6 — Storage error type and untested theme-persistence wiring

Surface point: final Task 6 review of 6.3. `StorageError` hand-implements
`Display` / `Error` (repo rule: `thiserror`); the "no save before restore"
rule in `app.rs` has no test; a theme picked while the restore is pending is
overwritten, and the restored (or default) value is written straight back;
the `LocalStore` context is provided but unused.

Impact: a regression could silently overwrite a stored theme.

Scope of fix: `cubeccino/src/storage.rs`, `cubeccino/src/app.rs`,
`cubeccino/Cargo.toml`, workspace `Cargo.toml`, `Cargo.lock`.

Approach: `thiserror`; the restore/save decisions as pure functions with
tests; the hook reads the store from context; a headless `VirtualDom` test
with the in-memory backend where Dioxus supports it.

Verification: the new tests; `cargo xtask test`, `lint-clippy`, `cargo machete`.

Scheduling: Task 6, after 6.C5.

**Done (2026-11-29).** `thiserror`; `restored_theme` / `should_save` with a moving baseline;
the hook reads `LocalStore` from context; headless `VirtualDom` tests cover the wiring.

#### 6.C7 — Theme menu stays open when focus tabs out

Surface point: final Task 6 review of 6.4. Escape only closes the panel while
focus is inside it; tabbing out leaves it open (permitted for a non-modal
disclosure, but inconsistent with outside-click dismissal).

Impact: minor keyboard-UX inconsistency.

Scope of fix: `cubeccino/src/layout/header.rs`.

Approach: close on focus leaving the menu wrapper, sharing the approach with
the settings dialog's focus handling.

Verification: manual keyboard check recorded in the PR.

Scheduling: Task 7, subtask 7.6 (the settings dialog adds the second popover
and needs the same focus-dismiss behaviour).

**Done (2026-11-29)** in 7.6. Dioxus 0.7.10's `FocusData` has no
`relatedTarget`, so on `focusout` a shared helper waits a task and asks, via
`document::eval`, whether the menu wrapper still holds focus. If it does not,
the menu closes. Manual keyboard checks for the maintainer:

- Tabbing out of either menu closes it; tabbing inside does not.
- Escape closes the menu and returns focus to its button.
- Clicking the other menu's button swaps menus.
- Clicking panel padding keeps the menu open, and clicking outside closes it.

#### 6.C8 — Desktop `localStorage` persistence across restarts

Surface point: final Task 6 review of 6.3. `dioxus-desktop` 0.7.10 creates
its WebKitGTK context with no data directory on Linux; whether
`localStorage` survives an app restart is unverified.

Impact: desktop users could lose the theme (and later the solves) on restart.

Scope of fix: `cubeccino/src/main.rs` (desktop launch config) if it fails.

Approach: maintainer check during the 6.4 sign-off (pick Latte, restart
`dx serve --platform desktop`); if lost, launch with a persistent data
directory.

Verification: the maintainer check.

Scheduling: Task 6, with the 6.4 MAINTAINER sign-off.

#### 6.C9 — Flash of the default theme before restore

Surface point: final Task 6 review of 6.3. Mocha paints until the async
restore finishes for users with another saved theme.

Impact: a brief flash on load.

Scope of fix: the web HTML shell.

Approach: an inline head script that applies `cubeccino.v1.theme` before the
wasm bundle loads.

Verification: manual reload check in Latte.

Scheduling: Task 23 (PWA and release workflow owns the web HTML shell).

#### 6.C10 — Accent focus ring contrast with light accents in Latte

Surface point: final Task 6 review of 6.4. The theming skill mandates an
accent-coloured focus ring; light accents (yellow, rosewater, ...) on Latte
backgrounds may fall below WCAG 1.4.11's 3:1 for UI components.

Impact: weak focus visibility for some flavour/accent combinations.

Scope of fix: `cubeccino/src/layout/mod.rs` (`FOCUS_RING`) or the skill.

Approach: maintainer decision at the 6.4 sign-off: keep the accent ring,
add a contrasting double ring (`outline-text` inner plus accent), or amend
the skill.

Verification: the 6.4 visual sign-off.

Scheduling: Task 6, with the 6.4 MAINTAINER sign-off.

**Done (2026-11-29).** Accent ring kept as is: accepted with the 6.4 sign-off.

#### 6.C11 — Tailwind scans the whole repository

Surface point: Task 6 follow-up review. `@import "tailwindcss"` in
`cubeccino/styles/main.css` adds automatic source detection on top of
`@source "../src"`, so class names mentioned in documents (for example
`shadow`, which carries Tailwind's black shadow colour) are compiled in.

Impact: unused, non-catppuccin utilities in `main.css`; the catppuccin-only
guarantee holds only because nothing applies them.

Scope of fix: `cubeccino/styles/main.css` (no Task 6 subtask owns it).

Approach: `@import "tailwindcss" source(none);`, keeping `@source "../src";`.

Verification: `cargo xtask css`; the compiled file has no `.shadow` rule.

Scheduling: Task 7, subtask 7.3 (the first subtask whose scope includes
`styles/main.css`), unless the orchestrator grants the scope to Task 6.

**Done (2026-11-29)** in 7.3. `@import "tailwindcss" source(none);`. A
layout test still mentioned the shadow utility by name, so it now builds the
word at run time; the compiled CSS has no `.shadow` rule. See also 7.C3.

#### 6.C12 — Theme picker focus and persistence test follow-ups

Surface point: Task 6 follow-up review of 6.C4 / 6.C6. The focus outline
merges with the selected ring on the checked flavour and swatch; the
pending-window wiring test does not assert it ran in the pending window;
`settle`'s comment overstates it; the `Restored` doc is inaccurate after a
failed read; an explicit default pick during the pending window is
overridden (undocumented); the contrast pair list is not guarded against new
tokens; the `shadow` needle rejects ordinary words.

Impact: weaker focus visibility; tests that could pass vacuously.

Scope of fix: `cubeccino/src/layout/{header,mod}.rs`, `cubeccino/src/app.rs`.

Approach: drop the flavour selected ring (border plus check remain), offset
the swatch outline outside its ring; pre-condition asserts in the test;
reworded docs; a token-coverage test for the pair list; class-token needles.

Verification: `cargo xtask test`, `lint-clippy`.

Scheduling: Task 6, before the report.

**Done (2026-11-29).** Distinct focus outlines; pending-window pre-condition asserts;
corrected docs; token-coverage guard for the contrast pairs; class-token shadow check.

#### 6.C13 — Remaining xtask working-directory dependence

Surface point: Task 6 follow-up review of 6.C5. `coverage`, `machete` and
`deny` still run in the caller's directory; `workspace_root` uses the
compile-time `CARGO_MANIFEST_DIR`, which can point at another worktree when
a build directory is shared.

Impact: wrong scope or output location when run from a subdirectory or a
shared target.

Scope of fix: `xtask/src/main.rs`.

Approach: run those commands in the workspace root; read
`CARGO_MANIFEST_DIR` at run time (set by `cargo run`), falling back to the
compile-time value.

Verification: unit test; `cargo xtask machete` from `cubeccino/`.

Scheduling: Task 6, before the report.

**Done (2026-11-29).** Run-time `CARGO_MANIFEST_DIR`; every cargo invocation, machete and
rustdoc run in the workspace root.

#### 6.C14 — Architecture skill omits the direct wasm32 library check

Surface point: review of the 2.C2 fix. The `cubeccino-architecture` skill's
"wasm32 compatibility" section says `cargo xtask check-app` catches a library
crate that stopped building for wasm32 by linting the app; it now also
checks the library crates directly.

Impact: the skill understates the gate; no behavioural effect.

Scope of fix: `.opencode/skills/cubeccino-architecture/SKILL.md` (outside
the task-lead's scope).

Approach: one sentence naming the featureless wasm32 check of every library
crate except `cubeccino-store`.

Verification: markdownlint.

Scheduling: Task 6, at the orchestrator's merge review.

**Done.** The skill's "wasm32 compatibility" section names the direct check.

#### 6.C15 — Fresh local clone fails the clippy hook until the CSS exists

Surface point: review of the 6.C1 fix. The CI step covers CI only; on a
fresh local clone the shared `clippy` pre-commit hook fails until any xtask
path (or `cargo xtask css`) has generated the stylesheet.

Impact: one confusing first-commit failure for a new contributor.

Scope of fix: `flake.nix` (dev-shell `shellHook`) or `README.md`.

Approach: generate the stylesheet in the dev shell's `shellHook` when it is
missing, or document `cargo xtask css` as the first step.

Verification: a fresh clone commits cleanly after entering the dev shell.

Scheduling: Task 21 (Nix package), which edits `flake.nix`.

#### 6.C16 — A theme edit back to the default during restore is overwritten

Surface point: PR review (CodeRabbit) of 6.C6. `restored_theme` treated
"current equals the default" as "no user edit": with Latte/Teal stored,
picking accent Red and then Mauve while the read is pending returns the
theme to Mocha/Mauve, which the restore then replaced with Latte/Teal, and
the save effect skipped. Verified against the code.

Impact: an explicit user choice is silently discarded on a slow first load.

Scope of fix: `cubeccino/src/app.rs`.

Approach: named restore phases `Restoring` / `UserEdited` / `Restored`; the
save effect records a user edit while restoring; the stored theme applies
only when no edit happened. Supersedes the "indistinguishable" note in 6.C12.

Verification: pure tests for the phase transitions and a headless
`VirtualDom` test of the Red-then-Mauve scenario.

Scheduling: Task 6, before merge.

**Done (2026-11-29).** `ThemeRestore { Restoring, UserEdited, Restored }` with
`phase_after_change`; the restore task also folds in an edit the effect has not seen yet.
A gated in-memory read reproduces the scenario; reverting the phase check fails it.
Follow-up from review: `Restored(None)` after a failed or empty read following a user edit
forces one save (`baseline_after_read`); the effect-per-turn assumption is documented.

#### 6.C17 — Sheet handle focus ring clipped

Surface point: PR review (CodeRabbit) of 6.4. Below `md` the sheet is
`max-h-12 overflow-hidden` (`overflow-y-auto` when expanded) and the handle
fills it, so `FOCUS_RING`'s outline, drawn outside the handle with a
positive offset, is clipped. Verified against the classes.

Impact: no visible keyboard focus on the sheet handle.

Scope of fix: `cubeccino/src/layout/sidebar.rs`.

Approach: an inset accent outline on the handle (negative offset).

Verification: the compiled CSS contains the inset class; manual keyboard
check at phone width.

Scheduling: Task 6, before merge.

**Done (2026-11-29).** `HANDLE_FOCUS_RING` draws the accent outline at
`-outline-offset-2`, inside the handle; unit test plus compiled-CSS check. Manual check
at phone width is part of the 6.4 sign-off.
Follow-up from review: a source-scan test fails if the handle stops using the inset ring.

#### 6.C18 — `cargo xtask serve` loses its Tailwind watcher without stdin

Surface point: PR review (CodeRabbit) of 6.1. Tailwind 4.3.5 with bare
`--watch` exits when stdin closes (confirmed with `</dev/null`: exit 0
immediately, while `--watch=always` keeps running); `tailwindcss --help`
documents `--watch[=always]`.

Impact: `cargo xtask serve </dev/null` (or from a non-interactive launcher)
serves without recompiling the stylesheet.

Scope of fix: `xtask/src/main.rs`.

Approach: `--watch=always` for the watcher `serve` manages and kills itself;
`cargo xtask css --watch` keeps bare `--watch`, because it is run directly
by a person and Tailwind's exit-on-EOF stops an orphaned watcher when its
parent goes away.

Verification: unit test of the watcher arguments.

Scheduling: Task 6, before merge.

**Done (2026-11-29).** Revised after review: `--watch=always` let the watcher outlive an
xtask killed on its own, so `serve` instead spawns Tailwind (bare `--watch`) with a stdin
pipe xtask owns: it survives `</dev/null` and exits on EOF when xtask dies. `cargo xtask
css --watch` is unchanged. Pipe behaviour checked in the dev shell (exits on close,
keeps running while open).

#### 6.C19 — Fonts are not bundled

Surface point: maintainer review after the 6.4 sign-off. `--font-sans` and
`--font-mono` name Inter and JetBrains Mono, but no font files ship with the
app; they render only where the system has them installed, and the timer
digits fall back to the platform's monospace elsewhere.

Impact: the look, and the width of the timer digits, differ by platform.

Scope of fix: `cubeccino/assets/fonts/` (new), `cubeccino/styles/main.css`,
`cubeccino/src/app.rs` or `cubeccino/src/main.rs` (asset declarations), the
repository `README.md` (licence note), and `.gitattributes` if binary handling
needs it.

Approach (maintainer-approved):

- Both fonts are SIL Open Font License 1.1, verified at source on 2026-11-29:
  `rsms/inter` `LICENSE.txt` ("Copyright (c) 2016 The Inter Project Authors")
  and `JetBrains/JetBrainsMono` `OFL.txt` ("Copyright 2020 The JetBrains Mono
  Project Authors"). Neither declares a Reserved Font Name. OFL clause 2
  permits bundling with software provided each copy carries the copyright
  notice and the licence.
- Ship the **unmodified** upstream variable `woff2` files from each project's
  latest tagged GitHub release (no subsetting, no renaming, so no Modified
  Version arises). Record each file's source URL, release tag and SHA-256 in
  `cubeccino/assets/fonts/README.md`.
- Commit each project's licence file verbatim beside the fonts, and declare
  it as an asset so it ships in every bundle (OFL clause 2).
- State in the repository `README.md` licence section that
  `cubeccino/assets/fonts/` is under the OFL-1.1, not the repository's MIT
  licence (OFL clause 5).
- Before committing, confirm the copyright and licence strings embedded in
  each font's `name` table match the licence files; any mismatch is a stop.
- Load with `@font-face` (`font-display: swap`) through `asset!` URLs so web,
  desktop and mobile resolve them offline; keep the existing fallback stacks.
  Upright faces only unless an italic is used.

Revision (maintainer, 2026-11-29): JetBrains Mono `v2.304`, the latest tag,
publishes its variable font only as TTF (`fonts/variable/JetBrainsMono[wght].ttf`);
its `woff2` files are static single weights. Converting the TTF to `woff2` would
make it a Modified Version, so the unmodified variable TTF ships with
`format("truetype")`. Inter ships `web/InterVariable.woff2` from `v4.1`.
Upright faces only. The orchestrator checked the `name` tables with fontTools:
both fonts are variable, and their copyright (ID 0) and licence (IDs 13 and 14)
strings match the licence files.

Verification: the app renders Inter and JetBrains Mono with the system fonts
absent (for example a browser profile with `font.system.whitelist` or a
container without them; or `fc-match` evidence plus a devtools check that the
bundled face is used); `cargo xtask ci` green.

Scheduling: Task 7, first, before 7.2 (the timer display depends on the
monospace digits).

**Done (2026-11-29).**

- Files: `InterVariable.woff2` (`v4.1`) and `JetBrainsMono[wght].ttf`
  (`v2.304`), unmodified, with `LICENSE.txt` and `OFL.txt` byte-identical to
  their tags. URLs, archive and file SHA-256s, and the fontTools name-table
  strings are in `cubeccino/assets/fonts/README.md`.
- Loading: `@font-face` rules (weights 100–900 and 100–800, no `font-style`,
  so upright) are emitted from `app.rs` through `document::Style` with
  `asset!` URLs, because the bundler hashes asset names and a relative
  `url()` in `main.css` would not follow them. The licences ship as
  `<link rel="license">` assets. All four files appear in the web and desktop
  `dx build` bundles.
- Deviation: `flake.nix` excludes the font files and the two licence files
  from the pre-commit hooks. `trailing-whitespace` runs on every file type
  and rewrote the font binaries on the first commit attempt, and `OFL.txt`
  has upstream trailing white space. The committed blobs match the upstream
  SHA-256s.
- Manual checks for the maintainer: with neither family installed
  (`fc-match` falls back on this host), the UI shows Inter and the digits
  JetBrains Mono on web and desktop, per devtools' rendered-font panel. On
  desktop, also confirm that the bracketed `JetBrainsMono[wght]` URL loads;
  the desktop asset handler does not percent-decode paths.

---

## Task 7 — Timer screen

**Goal.** The full solve loop: scramble, time, record, list, statistics.

**Design (decided).**

- `cubeccino/src/timer/`: `input.rs` (JS listener shim and the
  `use_timer_input` hook), `display.rs` (big time display), `controller.rs`
  (owns the `cubeccino_timer::Timer`, maps events to solves).
- `cubeccino/src/scramble/`: `bar.rs` (scramble text, next/regenerate),
  `preview.rs` (SVG net from `CubeState`).
- `cubeccino/src/solves/`: `store.rs` (`SolveLog` signal: sessions and
  solves, persisted through `LocalStore`), `list.rs`, `detail.rs`
  (penalty toggle, comment, delete), `stats_panel.rs`.
- One JS module `cubeccino/assets/timer_input.js` installs `keydown`/`keyup`
  (Space, Escape) and `pointerdown`/`pointerup` on `[data-timer-surface]`
  listeners, stamps `performance.now()` inside each listener, filters
  `repeat` and focused form fields, and forwards
  `{kind, source, t}` through `dioxus.send`.

### Subtasks (Task 7)

#### 7.1 — Input shim and hook

Scope: `cubeccino/assets/timer_input.js`, `cubeccino/src/timer/mod.rs`,
`cubeccino/src/timer/input.rs`.

What: the shim and `use_timer_input() -> ReadSignal<Option<RawTimerInput>>`
with `RawTimerInput { kind: TimerInput, source: TimingSource, at:
MonotonicMillis }`. Rules from `cubeccino-timer-input`.

Deliverable: unit tests for the Rust-side message parsing (unknown kinds
rejected); a manual test checklist in the PR (spacebar in a text field does
nothing; key repeat ignored; touch works in the browser's device emulation).

**Done (2026-11-29).**

- `parse_message` rejects unknown kinds and sources (`stackmat` included)
  and malformed, negative or fractional timestamps. A headless test confirms
  the hook does nothing without a document.
- The shim's rules:
  - Space press and release, ignored with a modifier, in a form field, or
    while any dialog is open.
  - Repeat keydowns are prevented but not forwarded. A release is forwarded
    only after a forwarded press.
  - Escape forwards `cancel`.
  - A pointer anywhere on `[data-timer-surface]` (not on a control) is a
    `touch` press. Multi-touch is one press, and `pointercancel` of the last
    pointer forwards `cancel`.
  - Listeners are removed when the hook unmounts.
- Deviations (orchestrator-approved):
  - `use_timer_input(on_input: Callback<RawTimerInput>)` replaces the
    returned signal, because a signal would merge back-to-back messages and
    lose a tap's stop press.
  - `RawTimerInput` carries `wall_clock: UtcMillis` from `Date.now()`.
  - Also touched: the app and workspace `Cargo.toml` (`cubeccino-core` with
    `id-generation`, and `cubeccino-timer`) and `main.rs`.
  - A temporary `TODO(task-07)` dead-code expectation remains until 7.2.
  - Mouse presses on the surface are reported as `touch`.
- Manual checks for the maintainer:
  - Space in a text field types a space and does not start the timer.
  - A held Space does not repeat inputs or scroll the page.
  - Space never clicks the focused button.
  - Touch works in device emulation, and two fingers make one press.
  - A long press opens no context menu.

#### 7.2 — Timer controller and display

Scope: `cubeccino/src/timer/controller.rs`, `cubeccino/src/timer/display.rs`,
`cubeccino/src/app.rs`.

What: the controller feeds raw inputs to `Timer::handle`, drives
`Timer::view` from a `requestAnimationFrame`-paced tick while running or
inspecting, and on `SolveFinished` builds a `Solve` (generated `SolveId`,
current scramble, puzzle, session, selected cube, `UtcMillis` from
`Date.now()`) and hands it to the solve log. The display uses the semantic
timer colours and shows a text label for holding/ready (not colour alone).

Deliverable: unit tests for the event-to-solve mapping with a fake clock.

**Done (2026-11-29).**

- `TimerController` (plain Rust) and the event-to-solve mapping:
  - the solve's source is the adapter whose release started it;
  - `recorded_at` is the stop press's `Date.now()`;
  - a discard clears the shown result.
- `build_solve` takes the id, so the tests are deterministic.
- `use_timer_controller` provides a `TimerHandle` through context. A
  `use_resource` keyed on a `Ticking` memo runs one `requestAnimationFrame`
  loop while the timer is inspecting, holding, ready or running. The loop
  ends at rest, and ends without a document.
- `display_model` formats every time through `format_result`. Holding and
  ready have "Hold" / "Ready" labels, inspection shows whole seconds left
  with 8 s / 12 s warning labels, and a stopped `+2` or DNF is labelled.
- Deviations (approved):
  - `layout/mod.rs`: `main` is the `data-timer-surface` (`touch-none
    select-none`); the header and sidebar sit in `display: contents`
    wrappers that carry `inert` while a solve is in progress. Dioxus writes
    `inert="false"` for `false`, so the attribute is omitted instead.
  - `timer/input.rs`: the temporary dead-code expectation is removed.
  - Temporary `TODO(task-07)` hand-off of the finished solve in `app.rs`,
    with dead-code expectations on `SolveContext` and `build_solve`,
    removed by 7.4.
  - Precision is `Precision::default()` through one const until 7.6.
- Manual checks for the maintainer:
  - Space: hold turns red with "Hold", then the ready colour with "Ready";
    release starts the timer, and a press stops it at the press.
  - Holding beyond the hold threshold needs no key event to turn ready.
  - Escape while running discards the solve and shows `0.00`.
  - While running, Tab cannot reach the header or sidebar, and clicks on
    them do nothing.
  - Touch the timer area in device emulation for the same sequence.

#### 7.3 — Scramble bar and preview

Scope: `cubeccino/src/scramble/mod.rs`, `cubeccino/src/scramble/bar.rs`,
`cubeccino/src/scramble/preview.rs`, `cubeccino/styles/main.css` (sticker
tokens only).

What: the bar shows the current scramble for the selected puzzle (monospace,
wrapped), regenerates after each solve and on demand; the preview draws the
unfolded net as SVG with sticker colours from new semantic tokens
(`--color-sticker-*`). Random-state is used when available for the puzzle,
random-move otherwise.

Deliverable: a unit test that the SVG for a solved 3x3 contains 54 stickers
with the six expected token classes.

**Done (2026-11-29).**

- `draw_scramble` tries random-state and falls back to random-move only on
  `Unsupported`. It computes the text and the preview once and stores them in
  `CurrentScramble`; the components only read them (4.C2).
- `ActivePuzzle` (3x3 until 7.5) and `ScrambleHandle` are context. A new
  scramble is drawn at start, when the puzzle changes, after each solve, and
  on "New scramble".
- The net is drawn from `net_stickers` in rsx, with one class per colour
  (`fill-sticker-*`) and a `stroke-sticker-edge` outline. A headless render
  of a solved 3x3 has 54 stickers, nine of each class. An `R` turn lands on
  the right net columns for 2x2 to 7x7.
- Sticker tokens (maintainer decision): white `text` (Latte `base`), yellow,
  green, blue, red, and orange as `peach`; no rosewater. The edge is `crust`
  (Latte `text`). In the dark flavours every sticker reaches at least 5.67:1
  against the edge. For Latte see 7.C2.
- Deviations (approved):
  - `rand` with `thread_rng`, and `getrandom` 0.4.3 `wasm_js` in the wasm32
    target section with a machete ignore. No `--cfg` flag is needed.
  - Also touched: `app.rs` and `layout/mod.rs` (the bar and the preview
    replace the placeholder; scan and contrast tests).
  - Temporary `TODO(task-07)` dead-code expectations on
    `CurrentScramble::puzzle` and `ActivePuzzle::get`.
- Manual checks for the maintainer:
  - A scramble shows at start and changes after each solve and on "New
    scramble".
  - The net matches a real cube scrambled with that text.
  - White stickers look white and stay outlined in all four flavours.

#### 7.4 — Solve log, list and detail

Scope: `cubeccino/src/solves/mod.rs`, `cubeccino/src/solves/store.rs`,
`cubeccino/src/solves/list.rs`, `cubeccino/src/solves/detail.rs`.

What: `SolveLog` holds sessions (one default session per puzzle, created on
demand) and their solves, persisted under `cubeccino.v1.solves`; newest-first
list with index, time (penalty applied, `+2` / `DNF` badges) and per-row
ao5/ao12; a detail dialog to set the penalty, edit the comment, copy the
scramble, and delete (with undo toast).

Deliverable: unit tests for `SolveLog` mutations and persistence round-trip.

**Done (2026-11-29).**

- `SolveLog` (plain Rust): one default session per puzzle, created on demand,
  plus record, penalty and comment edits, delete and restore at the original
  index, and `merge_loaded`. Stored text is re-validated on decode.
- Persistence:
  - `LocalStore::load_checked` separates `Absent` from `Unreadable`.
  - Unreadable stored solves put the log in `ReadOnly`: solves work in
    memory, are never saved over the old data, and the list shows a notice.
  - A solve recorded while the read is pending is merged, not lost.
- Recording: `app.rs` records against the scramble that was solved, with its
  puzzle, before drawing the next one. The `TODO(task-07)` hand-off and the
  dead-code expectations from 7.2 and 7.3 are gone.
- The list shows solves newest first, with the chronological number, the
  penalised time, a `+2` badge, and per-row ao5/ao12. The rolling averages
  are computed once per log change from recorded results (5.C1).
- The detail dialog (`role="dialog"`, `aria-modal`):
  - sets the penalty, saves a validated comment, copies the scramble and
    deletes;
  - Escape closes it, and focus returns to the row;
  - the undo toast stays until it is dismissed, undone, or the next solve is
    recorded.
- Deviations:
  - `session_for` returns a `Result` (`SessionName::new` is fallible).
  - The dialog and rows are components without props; see 7.C5.
  - `storage.rs` gained `load_checked`.
  - Also touched: `sidebar.rs` (the list replaces the placeholder),
    `layout/mod.rs` (scan and contrast pairs), and `timer/display.rs` (the one
    shared precision const, still `TODO(task-07)` until 7.6).
- Save cost at 10 000 solves (release): compare 35–99 µs, clone 0.48 ms,
  serialise 1.9 ms, about 3 MB of JSON. See 7.C4.
- Manual checks for the maintainer:
  - Solves persist across a reload on web and desktop.
  - Penalty changes, comment edits and deletes persist, and Undo restores the
    solve in its place.
  - "Copy scramble" puts the text on the clipboard.
  - Space does nothing while the dialog is open, and Escape closes it.

#### 7.5 — Statistics panel and puzzle selector

Scope: `cubeccino/src/solves/stats_panel.rs`, `cubeccino/src/layout/header.rs`.

What: the panel shows `SessionSummary` (current and best for each window,
count, mean); clicking a statistic highlights its solves in the list. The
header's puzzle selector switches the active puzzle (and therefore session,
scramble and stats).

Deliverable: the panel matches a hand-checked session in a manual test
recorded in the PR.

**Done (2026-11-29).**

- `panel_model` runs `summarize` over recorded singles (5.C1). It shows the
  count, "mean (n/m)" (the community session mean), the best single, and
  current and best for mo3/ao5/ao12/ao50/ao100.
- Highlighting: each statistic with solves behind it is an `aria-pressed`
  toggle that highlights exactly those solves. The list marks them with a
  left bar and sr-only text. The highlight clears on a puzzle switch or any
  log change.
- The header's selector lists every puzzle and writes `ActivePuzzle`. The
  scramble, list and statistics follow, and a solve recorded after a switch
  joins the new puzzle's session.
- A 12-solve fixture (one `+2`, one DNF, values that truncate) is checked by
  hand in the test. The task lead re-computed it: mean (11/12) `11.91`, best
  ao5 `11.04` (solves 6–10), ao12 `12.11` in `Hundredths` and `12.115` in
  `Thousandths`.
- Deviations: `solves/mod.rs` (highlight context), `list.rs` (row marker),
  `sidebar.rs` (the panel replaces the placeholder), and `layout/mod.rs`
  (scan and contrast pairs).
- Manual checks for the maintainer:
  - Enter the 12 times of the `stats_panel` test fixture (two need a
    penalty set in the dialog), then compare the panel with the values
    above.
  - Clicking a statistic highlights its solves, and clicking it again clears
    the highlight.
  - Switching the puzzle changes the scramble, the list and the statistics.

#### 7.6 — Settings: inspection and hold threshold

Scope: `cubeccino/src/settings.rs`, `cubeccino/src/layout/header.rs`,
`cubeccino/src/timer/controller.rs`.

What: a settings dialog for inspection (off / WCA), hold threshold
(0–1000 ms, step 50) and time precision; persisted through `LocalStore` and
applied to the controller's `TimerConfig`. Time precision is
`cubeccino_core::Precision`, and all time text goes through
`cubeccino_core::format_result` and `format_average`. The app does not
format times itself.

**Done (2026-11-29).**

- `Settings { timer: TimerConfig, precision: Precision }` is persisted under
  `cubeccino.v1.settings`, restored with the theme's guarantees:
  - nothing is saved before the read;
  - an edit made while the read is pending wins;
  - an untouched default or a restored value is never written back;
  - unreadable stored settings are kept until the user changes something.
- The hold threshold is clamped to 0–1000 and rounded to a multiple of
  50 on load and on input.
- `TimerController::set_config` applies at rest and otherwise waits for
  the solve to end. An `app.rs` effect pushes the settings into it.
- The user's precision replaces the temporary constant everywhere. Every
  time still goes through `format_result` / `format_average`.
- The header's Settings menu holds an inspection radio group, a 0–1000 ms
  range in steps of 50, and a precision radio group. Only one menu is open at
  a time. Both menus close when focus leaves them (6.C7).
- Deviations: `serde_json` is a dev-dependency of `cubeccino-timer` for the
  3.C3 tests. Also touched, for the precision reads only:
  `timer/display.rs`, `solves/{list,detail,stats_panel,mod}.rs`, `app.rs`
  and `main.rs`. No `TODO(task-07)` remains in source.
- Manual checks for the maintainer:
  - Settings persist across a reload.
  - With WCA inspection, a tap starts the 15 s countdown.
  - Raising the hold threshold makes "Ready" come later.
  - Switching precision changes the display, the list and the statistics.

#### Cleanup entries (Task 7)

##### 7.C1 — Timer-state colours fail contrast in Latte

- Surface point: Task 7 planning, before 7.2 (the first use of the
  `text-timer-*` tokens).
- Impact: `timer-ready` (green) and `timer-inspecting` (yellow) fall below
  even the 3:1 large-text threshold on `base` in Latte, against the theming
  skill's contrast rule. Contrast on `base`:

  | Token                       | Latte | Frappé | Macchiato | Mocha |
  | --------------------------- | ----- | ------ | --------- | ----- |
  | `timer-holding` (red)       | 4.80  | 4.65   | 5.96      | 7.08  |
  | `timer-ready` (green)       | 2.96  | 7.10   | 9.17      | 11.03 |
  | `timer-inspecting` (yellow) | 2.31  | 7.62   | 10.20     | 12.91 |
  | Latte `teal`                | 3.31  | —      | —         | —     |
  | Latte `maroon`              | 3.48  | —      | —         | —     |

- Decision (maintainer, 2026-11-29): the timer digits are large text (3:1,
  WCAG 2.2 success criterion 1.4.3). In Latte only, `timer-ready` maps to
  `teal` and `timer-inspecting` to `maroon`; the other flavours are
  unchanged. Every state also carries a text label, so the state is not
  conveyed by colour alone.
- Scope of fix: `cubeccino/styles/main.css` (a Latte override of the two
  semantic tokens), the contrast test in `cubeccino/src/layout/mod.rs`.
- Verification: a large-text contrast check of every timer-state token on
  `base` in all four flavours, resolving the Latte overrides; `cargo xtask
  test`.
- Scheduling: Task 7, with 7.2 (the timer display).
- **Done** in 7.2. An unlayered `[data-flavor="latte"]` block in
  `main.css` overrides the two tokens. The layout test parses `main.css`
  and the palette to check every timer state at 3:1 on `base` in every
  flavour, and accepts `text-timer-*` classes only for those states.
  Reverting the Latte ready override fails the test.

##### 7.C2 — Latte sticker colours below 3:1 against both edge and page

- Surface point: 7.3 (the scramble preview).
- Impact: WCAG 2.2 SC 1.4.11 asks 3:1 for graphical objects. In Latte no
  neutral token reaches 3:1 against all six stickers. With the edge as
  `text`, green and orange miss 3:1 against both the edge and the page
  (`base`):

  | Latte sticker    | Against edge (`text`) | Against page (`base`) |
  | ---------------- | --------------------- | --------------------- |
  | white (`base`)   | 7.06                  | 1.00                  |
  | yellow           | 3.05                  | 2.31                  |
  | green            | 2.39                  | 2.96                  |
  | blue             | 1.63                  | 4.34                  |
  | red              | 1.47                  | 4.80                  |
  | orange (`peach`) | 2.68                  | 2.64                  |

  The other flavours pass against `crust` (at least 5.67:1).
- Scope of fix: `cubeccino/styles/main.css` (sticker tokens), the contrast
  test in `cubeccino/src/layout/mod.rs`.
- Approach: a maintainer decision. Options are to accept it (the preview
  only supplements the scramble text), to draw the net on a darker panel in
  Latte, or to remap the Latte green or orange stickers.
- Verification: the sticker contrast test asserts whatever is decided for
  Latte.
- Scheduling: Task 7, at the maintainer's review of the Task 7 pull request,
  with the 7.3 visual check.
- **Done (maintainer decision, 2026-11-29): accepted in Latte.** The
  preview only supplements the scramble text, and no neutral token reaches
  3:1 against all six Latte stickers.
  `LATTE_ACCEPTED_LOW_CONTRAST` (green, blue, red, orange) in the layout
  tests documents the decision. A test requires the Latte stickers below
  3:1 against the edge to be exactly that set, so a new regression or a
  stale entry fails. White still has its own 3:1 check.

##### 7.C3 — Tailwind compiles class names that appear only in tests

- Surface point: 7.2 and 7.3. `@source "../src"` scans whole files, so class
  strings in test modules (`bg-timer-ready`, `bg-sticker-blue`) become
  unused utilities in `main.css`.
- Impact: a few hundred bytes of unused catppuccin-token CSS. No colour
  outside the palette is possible, because the default palette is removed.
- Scope of fix: `cubeccino/styles/main.css` or the test modules.
- Approach: when the release build's CSS size is reviewed, either build the
  test-only class names at run time or move such tests into files excluded
  with `@source not`.
- Verification: the compiled `main.css` contains no utility that only tests
  mention.
- Scheduling: Task 23 (PWA and release workflow), which owns the production
  web bundle. Deferred because the cost is a few hundred bytes of
  token-only CSS.

##### 7.C4 — A full `localStorage` loses new solves silently

- Surface point: 7.4 review. Each change rewrites the whole log, at about
  300 bytes per solve, so the usual 5 MB quota is reached near 17 000 solves.
  `StorageBackend::set` is fire-and-forget: a quota error is only logged, and
  the user is not told.
- Impact: beyond the quota, new solves live only in memory and are lost on
  reload, with no visible warning.
- Scope of fix: `cubeccino/src/storage.rs` (report write failures),
  `cubeccino/src/solves/` (show a notice and stop claiming the log is saved).
- Approach: have `set` return its outcome asynchronously, and set a
  "not saved" state shown in the list, as `ReadOnly` is.
- Verification: a headless test with a backend whose writes fail shows the
  notice.
- Scheduling: Task 16 (sync and local-data import), which reads this store
  and moves solves to the server, removing the quota as the limit. No
  realistic v0.1 user reaches 17 000 solves before then.
- Partly fixed in Task 7 (7.C10): a failed write is reported, the solves
  stay unsaved in memory with a visible notice and a one-shot "Retry
  saving", and the baseline does not advance. Still open for Task 16:
  - the quota itself, since the whole log is rewritten on every change;
  - P2: the compare-and-write embeds the whole stored text next to the new
    text, so each save sends the log through `eval` twice. Measured at
    10 001 solves: a 2.98 MB log gives a 6.6 MB script, and about 9.8 ms to
    build it in release. A revision key beside the log would compare a short
    token instead;
  - P8: a write whose eval never settles left the status at `Saving`.
    Fixed in Task 7 (7.C14) with a 10 s reply timeout. Since 7.C16, a
    timed-out write that lands late is no longer taken for a conflict: the
    next write also accepts the attempted text. Left here: two timed-out
    writes of different snapshots in a row, where only the first lands,
    are still read as a conflict. The revision key would cover that too.
  - U4 (7.C14 review): a first read that times out is treated as
    unreadable, so the log is read-only for the session with the "could not
    be read" notice. It errs on the safe side, but a timeout deserves its
    own message, and perhaps a longer read limit.

##### 7.C5 — Components with props trip `clippy::empty_enums`

- Surface point: 7.4. `#[component]` with any prop derives `Props`, and
  `dioxus-core-macro` 0.7.10 (`src/props/mod.rs`, lines 1221 and 1329)
  emits empty enums for compile-time field checks. The workspace denies
  `clippy::nursery`, which includes `empty_enums`, and the macro's own
  `#[allow]` list omits it.
- Impact: no app component can take props. 7.4 shares state through context
  instead (`DetailState`), which is workable but awkward for reusable
  components.
- Scope of fix: the workspace `Cargo.toml` lints, or the app crate's lint
  table.
- Approach: an orchestrator or maintainer decision. Options are to allow
  `empty_enums` in the app crate with the reason, or to keep components
  without props. Also report upstream to `DioxusLabs/dioxus` that the
  derive's allow list should include `clippy::empty_enums`.
- Verification: a component with a prop passes `cargo xtask lint-clippy`.
- Scheduling: Task 8, before 8.2, whose cube picker and page are the next
  components that would take props.
- **Done (maintainer decision, 2026-11-29), in Task 7.** One crate-level
  `#![allow(clippy::empty_enums, reason = ...)]` in `cubeccino/src/main.rs`
  names the `Props` derive and the macro lines. The library crates still
  deny the lint through the workspace table. A throwaway component with a
  prop passed `cargo xtask lint-clippy` and `check-app`, failed without the
  allow, and was removed. The existing context-based components are
  unchanged. Still open: the orchestrator files the upstream report with
  `DioxusLabs/dioxus` (add `clippy::empty_enums` to the derive's allow list).

##### 7.C6 — Final review fixes

- Surface point: final review of `2564af3..570f283` (reviewer findings R1–R22).
- Impact and approach:
  - Batch A (correctness):
    - R1 (blocking): the scramble button stayed live during a solve, and the
      solve recorded whatever scramble was current at the stop. Now the
      button is disabled while the timer is active, the attempt's scramble
      is captured at its start and recorded, and only the button is
      `data-timer-ignore`.
    - R2: the `+2` / DNF label is kept at rest.
    - R3: the shim cancels a held trigger on `blur` / hidden.
    - R4: the detail dialog traps focus.
    - R5: tests for the layout's `inert` and timer surface, the
      settings→controller effect, and the recording function.
    - R7: the highlight clears on a precision change.
    - R9: the stored log is validated across records (unique ids, known
      session, matching puzzle); a rejection is `Unreadable`.
    - R10: the layout reads an activity memo, not every frame.
    - R11: an unchanged config is a no-op, and no config applies while the
      inspection-start press is held.
    - R12: undo restores after the preceding solve.
    - R13: the frame loop tolerates transient eval errors.
    - R14: inspection warnings stay visible while holding.
  - Batch B (hygiene):
    - R6: rendered-output assertions replace source-text checks where a
      headless render exists. The shim's behaviour goes to 7.C7.
    - R15: stale comments.
    - R16: one shared `focus_element`.
    - R17: weak tests tightened.
    - R18: stable stats-row keys.
    - R19: the session-mean test no longer cites 9f1.
    - R20: `SolveTime::ZERO` in core.
    - R21: menus close when a solve starts, and the puzzle selector gives
      focus back so Space works; persisting the active puzzle is 7.C9.
    - R22: licence files are `-text` in `.gitattributes`.
  - Scheduled elsewhere: R8 (two tabs) is 7.C8.
- Scope of fix: `cubeccino/src/`, `cubeccino/assets/timer_input.js`,
  `cubeccino-core/src/time.rs`, `.gitattributes`.
- Verification: a test per behaviour fix, shown to fail without it;
  `cargo xtask ci`.
- Scheduling: Task 7, before the final report.
- **Done.** Batch A is in 9525cdf. It also fixed a defect found while
  testing R12: `restore` could bring back a solve owning a session that a
  merge had folded away, which R9 would then refuse on the next load. Such a
  solve now joins the puzzle's default session. Batch B followed in a
  separate commit.
  Static attributes (`role`, `data-timer-surface`, a literal `min`) are not
  visible to headless renders, so those checks stay source assertions, each
  with a comment saying why.
- Follow-up review of the fixes, batch C:
  - F1: the puzzle select gives up focus only after a pointer change, so
    arrow keys still work.
  - F2: the "New scramble" button is not rendered during an attempt (a
    same-size stand-in keeps the layout), so a tap there stops the timer.
  - F3: undo restores after the predecessor, else before the successor,
    else at the clamped index.
  - F5: the `Trigger` doc is clarified. F7: a test no longer depends on
    the redraw count. F8: import order fixed.
  - The 7.C8 stopgap.
  - F4 and F6 join 7.C7.

##### 7.C10 — PR review fixes

- Surface point: CodeRabbit's review of PR #8 (15 inline comments, each
  verified against the code before it was fixed).
- Quick wins:
  - 4734571849: Shift+Space no longer starts a press. A release of a press
    already forwarded is still sent.
  - 4734571853: both menu toggles stack at `z-25`, above the dismiss layer
    (`z-20`) and below the panels (`z-30`).
  - 4734571856: the selector test asserts exactly which option is
    selected.
  - 4734571862: after a delete, focus moves to the toast's Undo button.
  - 4734571865: the dialog reads the solve's number live, by id.
  - 4734571868: the changed-elsewhere notice warns that reloading discards
    this tab's unsaved solves.
  - 4734571878: only a precision change clears the highlight (it reads a
    precision memo).
  - 4734571897: an undo pending when the stored history arrives is shifted
    past the history.
  - 4734571902: transient frame-read failures retry every 250 ms while the
    timer is active. No evaluator (`Unsupported` or `Finished`, which is
    what `NoOpDocument` yields) still ends the loop. A last-resort limit of
    10 000 instant failures remains.
  - 4734571906: the digit size depends on the string's length. Every glyph
    is 0.6 em (`hmtx`: 600 of 1000 units), and `main` has 16 px padding each
    side:
    - at 320 px, `59:59.999` at 48 px is 5.4 × 48 = 259.2 + 32 = 291.2 px;
    - at 320 px, `24:00:00.000` at 36 px is 7.2 × 36 = 259.2 + 32 = 291.2 px;
    - at `md` (448 px beside the sidebar), 72 px and 48 px give 420.8 and
      377.6 px;
    - `lg` and `xl` fit likewise. A test encodes the arithmetic.
  - 4734571909: a positional JSON array is rejected before deserialisation.
- Persistence (orchestrator design):
  - 4734571860 and 4734571892: `StorageBackend::set` and `LocalStore::save`
    confirm writes. The solve-log, settings and theme baselines advance only
    after a confirmed write. A failure leaves the edits in memory and sets
    `SaveStatus::Unsaved`. The list and the Settings panel show a notice with
    "Retry saving", which makes exactly one attempt; nothing retries by
    itself. Saves never overlap: later changes are coalesced behind the one
    in flight.
  - 4734571887: the solve log saves with `compare_and_set` in one
    synchronous script (read, compare with this tab's exact baseline text,
    then write or report "changed"). That step is atomic within this tab.
    Across tabs `localStorage` has no lock, so it narrows the overwrite
    window to the time a write takes to reach the other tab's process, and
    the `storage` event covers the rest. A changed store switches the tab to
    `ReadOnly(ChangedElsewhere)` and keeps its solves in memory. Two headless
    tabs over one backend show the stale tab cannot overwrite the other's
    save.
  - 4734571874: a `storage` event during the first read marks it stale. It
    is discarded and read again before saves are enabled, and the pending
    in-memory solves are kept. A stale read never becomes a write: an event
    that reaches Rust only after the read's reply makes the log read-only,
    and the compare-and-write refuses the stale baseline anyway. Three stale reads in a row end in
    `ReadOnly(ChangedElsewhere)`.
- Review of these fixes (P1–P8):
  - P1 and P6: the docs state the real guarantees (atomic within a tab; a
    stale read never becomes a write), and a test covers an event that
    arrives after the read.
  - P3: only `Communication` eval errors retry. `InvalidJs`,
    `Serialization` and future variants give up at once.
  - P4: an `Unsaved` notice clears when nothing is left to save.
  - P5: the `Saved` doc covers a tab that has gone read-only.
  - P2 and P8 go to 7.C4 (Task 16), and P7 to 7.C7 (Task 12).
- Scope of fix: `cubeccino/src/`, `cubeccino/assets/timer_input.js`.
- Verification: each fix has a test shown to fail without it (the JS rules
  by source assertion until 7.C7); `cargo xtask ci`.
- Scheduling: Task 7, before merge.
- **Done** in 27b178b, efd2179 and the following commit.

##### 7.C7 — The input shim's rules have no behavioural tests

- Surface point: final review (R6). The shim's decisions (repeat, form-field
  and dialog suppression, modifiers, multi-touch, `pointercancel`, `blur`,
  release only after a forwarded press) are checked only by the manual list
  in 7.1 and by source-text assertions.
- Impact: the most timing-critical adapter can regress silently.
- Scope of fix: `cubeccino/assets/timer_input.js` (factor its decisions into
  pure functions), a JS test harness, and `flake.nix` if a JS runtime must
  join the dev shell (a `flake-dev-shell-discipline` stop).
- Approach: test the pure decision functions with fixture events, under a
  runtime from the dev shell, run by `cargo xtask test`.
- Verification: each rule above has a failing-without-it test.
- Also carries, from the follow-up review:
  - F4: a window blur while holding during inspection cancels the whole
    attempt (`Holding` with inspection plus `Cancel` is `Discarded`). An
    abandoned hold should return to inspecting, which needs a distinct
    input in `cubeccino-timer`; design it with 3.C4's StackMat input.
  - F6: checks of static attributes and `key`s that remain source
    assertions could move to rendered HTML (for example through
    `dioxus-ssr`).
  - P7 (PR fix review): the modifier filter also blocked a Space press that
    should stop a running solve. **Fixed in 7.C11**: the shim forwards
    modified presses flagged, and the controller feeds them to the timer
    only while it is running. Only the behavioural JS test is left here.
  - S5 (round-2 fix review): a modified Space press that stops a solve is
    not `preventDefault`ed, because the shim cannot know whether the timer
    consumed it. Shift+Space therefore still scrolls, and Alt+Space can
    open the window menu. The stop itself is recorded. To fix it, the app
    must tell the shim when the timer is active (for example a document
    attribute) without the adapter taking timing decisions. Design that
    with the StackMat adapter.
  - S8 and U7: the remaining source-shape tests move to rendered HTML with
    the harness. They cover the dialog's placement outside the sidebar, the
    settings focus target (now the Settings toggle), and `panel_span`.
- Scheduling: Task 12 (StackMat app integration), which adds the third input
  adapter and reworks the adapter layer next to this shim.

##### 7.C8 — Two tabs overwrite each other's solves

- Surface point: final review (R8). Each tab saves its whole in-memory log
  and nothing listens for the `storage` event, so the last writer wins.
- Impact: solves recorded in one of two open tabs can be lost.
- Scope of fix: `cubeccino/src/solves/`, `cubeccino/src/storage.rs`.
- Approach: decide merge semantics (deletes included) together with server
  sync. Either merge on the `storage` event or claim a single writer per
  browser.
- Verification: a headless test with two logs over one backend loses no
  solve.
- Scheduling: Task 16 (sync and local-data import), which designs the merge
  rules for solves edited in more than one place.
- Stopgap in Task 7 (7.C6, batch C): a `storage` event on
  `cubeccino.v1.solves` from another tab puts the log in read-only mode with
  "Solves were changed in another tab; reload to continue", so nothing is
  overwritten silently. Merging stays with Task 16.
- Made safe in Task 7 (7.C10):
  - Saves are a compare-and-write against the exact stored text. A tab
    whose baseline is stale goes read-only when its `storage` event arrives,
    instead of overwriting. The check does not serialise writes across
    tabs: two tabs can both pass it before either write reaches the other,
    and the later write then replaces the earlier tab's solves in storage.
    Those solves survive only in the earlier tab's memory, which goes
    read-only when the event arrives.
  - A `storage` event during the first read forces a re-read before saves
    are enabled.
  - What remains for Task 16 is real merging: today the second tab stops
    saving and asks for a reload.

##### 7.C9 — The active puzzle is not persisted

- Surface point: final review (R21). After a reload the app is back on 3x3.
- Impact: a minor annoyance for users of other puzzles.
- Scope of fix: `cubeccino/src/settings.rs` or the cube store.
- Approach: persist the active puzzle alongside the selected cube per
  puzzle.
- Verification: a headless test restores the stored puzzle.
- Scheduling: Task 8 (8.1, the cube store persists "selected cube per
  puzzle").

##### 7.C11 — Second PR review round

- Surface point: CodeRabbit's re-review of PR #8 (12 comments, each
  verified against the code).
- Storage and input (first commit):
  - 4734862293: on desktop, a throwing eval script left its query
    registered forever (`dioxus-desktop` 0.7.10 `query.rs` closes only on
    success). Every script that can throw (the three storage scripts, copy
    scramble) is wrapped by `eval_reply::guarded`. A refusal comes back as
    a reply and maps to `StorageError::Refused { kind }`, and every
    `EvalStorage` method checks its reply.
  - 4734862288 and 4734862298: after a refused write, the worker re-checks
    what is pending. If the user has reverted to what storage holds, the
    status is `Saved`.
  - 4734862259: after a refused write, a newer, distinct snapshot that was
    coalesced behind it gets one attempt. The failed snapshot itself is
    never retried by itself. This applies to theme, settings and the solve
    log.
  - 4734862274: rejected for now, pending a maintainer decision. The
    `cubeccino-timer-input` skill, which is authoritative, says the timer
    takes Space on buttons and exempts only text fields, textareas, selects
    and open dialogs. Retry saving and Undo are activated with Enter.
    Two exceptions were tried and reverted after review:
    - a general `:focus-visible` rule, under which Space reopened the
      dialog or a menu after Escape returned focus to it;
    - an opt-in attribute for Retry and Undo. Space on a keyboard-focused
      Undo would bring back the solve just deleted, and any exception needs
      a skill amendment first.
    A release already owed is still forwarded.
  - 4734862301: a modified Space press is forwarded flagged, without
    `preventDefault`. The controller feeds it to the timer only while it is
    running, so it stops a solve and never starts one.
  - 4734862283: no cheap detection exists. A tab's re-read sees its own
    process's cache, and both tabs in the race already receive a `storage`
    event that makes them read-only. The window is now documented
    precisely in the code and in 7.C8, which keeps it for Task 16. A test
    shows both tabs stop saving and the earlier one keeps its solves.
  - 4734862306: the 7.C8 text now states the cross-tab limit.
- UI (second commit):
  - 4734862263: the Settings panel could start at x ≤ −18 px at 320 px.
    Below `sm`, both panels now span the `relative` header between 8 px
    margins (`absolute inset-x-2 top-full`); from `sm`, each stays
    right-aligned to its toggle (`w-72`). A test checks both edges at
    widths from 320 to 1920 px. Found along the way: the header's items
    (about 349 px) overflowed its 288 px content box at 320 px, so it now
    wraps, with the two toggles kept together on the right.
  - 4734862268: below `md` the sidebar's `z-10` stacking context trapped the
    solve dialog under the header toggles. `Layout` now draws the dialog at
    the page layer, last in the root, with `DetailState` provided by `App`.
    While the dialog is open the header and the timer area are `inert`; the
    sidebar is not, because focus returns to its row or its Undo button.
  - 4734862272 and 4734862278: a retry no longer unmounts the focused
    button. `SaveStatus::Retrying` keeps the notice up, and the button is
    `aria-disabled` and ignores activation while the retry is in flight.
    If the notice goes while the button held focus, focus moves to a stable
    target (the list container, or the first inspection radio). A retry
    that fails again leaves focus on the button.
- Review of these commits:
  - S1 (blocking): the Space rule, as above. A second review (T1–T6)
    led to the full revert of the exception (T2, T3) and two further fixes.
    T1: only the release of a dropped modified press is dropped; a cancel
    still reaches the timer. T4: a licence header was restored. T5 and T6
    are documented in `use_focus_return`.
  - S2: the focus return asks the document whether focus fell to the body
    instead of trusting a blur event.
  - S3: the list's focus target shows the inset focus ring.
  - S4: the release of a dropped modified press is dropped too, per
    adapter.
  - S7: the notice stays up while a newer snapshot is tried.
  - S6: rejected. P5 already widened `Saved` to cover a tab that stopped
    saving, and the read-only notice takes precedence in the list.
  - S5 and S8 join 7.C7.
- 7.1 manual checks, revised:
  - Space in a text field, a select, or with a dialog open does nothing for
    the timer.
  - Click a solve row, press Escape, then Space: the timer starts and the
    dialog does not reopen.
  - Open Settings, press Escape, then Space: the timer starts and the menu
    does not reopen.
  - Tab to Retry saving or Undo: Enter activates the button, and Space
    goes to the timer.
  - Click "New scramble" or a menu toggle with the mouse, then press Space:
    the timer starts as usual.
  - A Space press with Shift, Ctrl, Alt or Meta stops a running solve, and
    does nothing at rest.
- Scope of fix: `cubeccino/src/`, `cubeccino/assets/timer_input.js`.
- Verification: each fix has a test shown to fail without it; `cargo xtask
  ci`.
- Scheduling: Task 7, before merge.
- **Done** in a115e1c, d722472 and the following commit.

##### 7.C14 — Third PR review round

- Surface point: CodeRabbit's third review of PR #8 (6 comments, each
  verified against the code).
- Dispositions:
  - 4741297159: a blur after an ignored Shift+Space no longer discards a
    touch solve. Blur and a hidden page now send `abandon` per held trigger
    (`cancel` stays for Escape and `pointercancel`). The controller turns an
    abandon into a cancel only if its adapter owns the accepted, still-down
    press (`Trigger::Down(TimingSource)`).
  - 4741297177: the Settings focus-return target is the Settings toggle,
    not the "Off" radio, which would take Space.
  - 4741297191 (Major): every `LocalStore` backend call races a Rust-side
    `futures-timer` delay (`STORAGE_REPLY_TIMEOUT`, 10 s). A missing reply
    becomes `StorageError::NoReply`, the usual "not saved" notice with Retry,
    and an unchanged baseline. A later change is attempted, not stuck. The
    compare-and-write treats "storage already holds the new value" as
    written, so a retry after a write that landed late succeeds.
  - 4741297211: the test backend compares before using an injected write
    failure, as the script does.
  - 4741297229: Escape reaches the timer but keeps the dropped Space press's
    owed release, so that release cannot start a later touch hold.
  - 4741297239: the source test requires the modified branch to return
    right after its flagged send.
- Scope of fix: `cubeccino/src/`, `cubeccino/assets/timer_input.js`, the app
  and workspace manifests and `Cargo.lock` (`futures-timer` 3.0.4, with
  `wasm-bindgen` on wasm32).
- Verification: each fix has a test shown to fail without it; `cargo xtask
  ci`, `cargo deny check`, both `dx build`s.
- Scheduling: Task 7, before merge.
- **Done** in the commit that records this entry. Known limit, added to 7.C4
  (Task 16): if a timed-out write lands late and the user then changes the
  log, the next write sees a stale baseline and the tab goes read-only.
- Review of the fix (U1–U7):
  - U1: the timeout tests no longer sleep on the real clock; the delay is
    injected and fired by the test.
  - U2: an adapter owns the trigger only when the timer took its press.
    The controller's `takes_press` mirrors the timer's rules for ignoring
    a press, because `Timer::view` shows the inspection-start press as
    `Idle`. That copy is recorded as 7.C15.
  - U3: the abandon test sends both abandons, as the shim does after a
    blur.
  - U5: the timeout's leftover desktop reply slot is documented.
  - U4 goes to 7.C4. U7 goes to 7.C7.
  - U6, accepted: `futures-timer` 3.0.4 brings `gloo-timers` 0.4.1 next to
    Dioxus's 0.3.0. `deny.toml` warns on duplicates and does not fail. The
    alternative, calling `gloo-timers` 0.3 directly on wasm32, would need a
    second timer path for native.

##### 7.C16 — Fourth PR review round

- Surface point: CodeRabbit's fourth review of PR #8 (4 comments, each
  verified against the code).
- Dispositions:
  - 4741727319 (Major): after a `NoReply` the solve log remembers the text
    it attempted (`StoredLog::unconfirmed`). The next compare-and-write
    accepts the confirmed or the attempted text as unchanged, atomically in
    the one script (`Expected { confirmed, attempted }`), so the tab's own
    late write is not a conflict. Anything else stored is still `Changed`,
    and a confirmed refusal is never remembered as possibly stored. A log
    reverted to the confirmed one is written back while a write is
    unconfirmed.
  - 4741727290: in the shared worker (settings and theme), a `NoReply` makes
    the baseline `Uncertain { confirmed, attempted }`. A value equal to the
    confirmed one is then written back, and `Saved` is reached only after a
    confirmed write. The notice is not cleared while the baseline is
    uncertain, and nothing retries by itself.
  - 4741727347: `LocalStore::save` documents that `SaveError::NoReply`
    leaves the outcome unknown, while encoding errors and refusals
    guarantee no write.
  - 4741727361: `compare_and_save` and `compare_and_set` document that
    `Written` also covers storage already holding the new text, so it does
    not prove the expected text matched.
- Scope of fix: `cubeccino/src/`.
- Verification: each fix has a test shown to fail without it;
  `cargo nextest run -p cubeccino` three times; `cargo xtask ci`.
- Scheduling: Task 7, before merge.
- **Done** in the commit that records this entry. 7.C4 keeps the remaining
  two-timeouts-in-a-row case.
- Review of the fix (V1–V4):
  - V1: every evaluator error that can follow a write that ran (`Script`,
    `Reply`) is now an unknown outcome, like `NoReply`. Only a refusal
    counts as "nothing was written".
  - V3: the error mapper is renamed so a closure parameter no longer
    shadows it.
  - V4: a test's `bool` loop is now two named tests.
  - V2 (remember every unanswered attempt, not just the last) stays on
    7.C4. Each remembered text is the whole log, so the script would grow
    with every attempt; the revision key covers the case without that
    cost.

##### 7.C15 — The controller copies the timer's rule for ignored presses

- Surface point: review of 7.C14 (U2). To give trigger ownership only to a
  press the timer took, `TimerController::takes_press` restates which
  phases ignore a press. `cubeccino-timer` does not say whether an input
  was taken: `Timer::handle` returns an event only for some transitions,
  and its view hides the inspection-start state.
- Impact: if the timer's rules change, the copy can drift silently. The
  architecture rule is that the timer decides.
- Scope of fix: `cubeccino-timer` (report whether an input was taken, for
  example an outcome from `handle`), `cubeccino/src/timer/controller.rs`.
- Approach: `Timer::handle` reports `Taken` or `Ignored` alongside the
  optional event; the controller uses it and drops `takes_press`.
- Verification: timer unit tests for every ignored (state, input) pair; the
  controller's ownership tests unchanged.
- Scheduling: Task 12 (StackMat app integration), which already changes
  the timer's input surface for the StackMat's own time (3.C4).

##### 7.C12 — A deleted first solve leaves an empty session counted as unsaved

- Surface point: review of 7.C10 (P4). If the very first solve on an empty
  store fails to save and is then deleted, the log still holds the default
  session that solve created. The log therefore differs from the (empty)
  baseline, and the "not saved" notice stays until a retry succeeds.
- Impact: a misleading notice in a rare sequence. No data is at risk.
- Scope of fix: `cubeccino/src/solves/store.rs` (and the save decision in
  `cubeccino/src/solves/mod.rs`).
- Approach: prune a default session that has no solves and was never
  stored, or do not count an empty session as unsaved data.
- Verification: a headless test with an empty store: a failed write, then a
  delete, clears the notice.
- Scheduling: Task 8 (8.1), whose cube store also reworks what the local
  log persists.

##### 7.C13 — Should Space activate a keyboard-focused Retry saving button?

- Surface point: PR #8 comment 4734862274 (see 7.C11).
- Impact: a keyboard user on Retry saving must press Enter. Space goes to
  the timer, as `cubeccino-timer-input` requires for every button.
- Scope of fix: `.opencode/skills/cubeccino-timer-input/SKILL.md` (an
  amendment), `cubeccino/assets/timer_input.js`, the Retry buttons.
- Approach: a maintainer decision.
  - Option 1: keep the skill as it is; Enter only.
  - Option 2: amend the skill so that a control marked
    `data-timer-yields-space` takes Space while it shows keyboard focus,
    limited to Retry saving (Undo must not yield, or Space would bring back
    a deleted solve), then restore the reverted attribute rule.
- Verification: the 7.1 manual checks for the chosen option.
- Scheduling: Task 7, at the maintainer's review of PR #8.
- **Done (2026-11-30).** Maintainer chose option 1: the skill stays as it
  is, Space always drives the timer and Enter activates Retry saving and
  Undo.

---

## Task 8 — Cube management

**Goal.** Users record which physical cube they are using; every solve
carries its cube.

Carries cleanup entry 2.C3: rejecting control and invisible characters in
`BoundedText`, before the cube forms accept typed names.

### Subtasks (Task 8)

#### 8.1 — Cube store

Scope: `cubeccino/src/cubes/mod.rs`, `cubeccino/src/cubes/store.rs`.

What: `CubeStore` signal persisted under `cubeccino.v1.cubes`, with add,
edit, retire/reactivate, and "selected cube per puzzle".

Deliverable: unit tests for mutations, per-puzzle selection, and that
retiring the selected cube clears the selection.

#### 8.2 — Cube management page and picker

Scope: `cubeccino/src/cubes/page.rs`, `cubeccino/src/cubes/picker.rs`,
`cubeccino/src/app.rs` (route), `cubeccino/src/layout/header.rs`.

What: a `/cubes` route listing cubes grouped by puzzle, with a form (name,
brand, notes); a cube picker next to the puzzle selector on the timer screen;
the controller stamps the selected cube onto each new solve; the solve
detail dialog can change a solve's cube.

Deliverable: manual test checklist in the PR.

#### 8.3 — Per-cube statistics in the panel

Scope: `cubeccino/src/solves/stats_panel.rs`.

What: a filter in the statistics panel: all cubes, or one cube; the summary
is computed over the filtered results.

Deliverable: unit test for the filtering function.
