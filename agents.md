# AGENTS.md -- Cubeccino Workspace

This document is the always-on orientation for AI coding agents working in
the Cubeccino workspace. **Operational procedures live in opencode skills**:
the shared ones are installed at `~/.config/opencode/skills/` from fred's
nixos config repo; cubeccino-specific ones live in this repo's
`.opencode/skills/`. This document gives you the map; the skills give you
the moves.

---

## Execution model

This repo uses the shared orchestration model. `autonomy-boundaries` governs
when to continue versus stop: the assigned scope is the boundary, not a step
count, and irreversible operations still need explicit approval.
`agent-orchestration-protocol` governs sub-agent scoping,
`plan-decomposition` governs turning plans into subtasks,
`plan-sequencing-discipline` governs the numbered plan set, and
`parallel-work-isolation` governs concurrent work.

**"Do task N" or "do version X" means all of it, front to back, and nothing
else.** Do not stop between subtasks to ask permission for work already in
the plan. Do stop the moment a hard trigger fires (`autonomy-boundaries`,
and "When to Stop" below). Subtasks marked **MAINTAINER** are always a stop:
they need the maintainer's hands (credentials, the physical StackMat, a
phone, a visual sign-off).

This declaration opts into the shared skills' **authority**: `agents.md` is
always-on core context and would otherwise outrank an on-demand skill in a
conflict.

For the older one-step-at-a-time cadence in a session, say so in the prompt
(`Step-by-step mode: ...`).

---

## Project Overview

Cubeccino is a modern speedcubing timer written in Rust (Edition 2024, MSRV
1.96.0), built with Dioxus 0.7 for the web, desktop and mobile from one
codebase, themed with catppuccin. It generates scrambles for 2x2–7x7, times
solves with the spacebar, a finger, or a SpeedStacks StackMat timer through
the audio input, keeps history per user and per physical cube, and computes
WCA-correct statistics.

### Workspace layout

```text
cubeccino (Dioxus app: web | desktop | mobile renderers, server feature)
  ├── cubeccino-timer      (timer state machine, inspection)
  ├── cubeccino-scramble   (scrambles, notation, facelet model)
  ├── cubeccino-stats      (averages, PBs, breakdowns)
  ├── cubeccino-store      (SQLite persistence; server feature only)
  ├── cubeccino-stackmat   (audio -> StackMat packets; web + desktop only)
  └── cubeccino-core       (domain types; every crate above depends on it
                            except cubeccino-stackmat)

xtask (build/CI orchestration -- not production code)
```

The full dependency rules are in the `cubeccino-architecture` skill. The
"why" behind the technology choices is in `Documents/DESIGN_DECISIONS.md`.

---

## Non-Negotiable Rules

- No unsafe code (`unsafe_code = "forbid"` workspace-wide).
- Prefer clarity over cleverness. Correctness > performance.
- No public APIs without tests. All observable behaviour must be testable.
- AGENTS.md and skills are authoritative -- agents must not reinterpret,
  weaken, or "improve" rules. If a rule seems inconsistent with the code,
  stop and ask.
- Respect the crate dependency graph (`cubeccino-architecture`). Logic does
  not live in Dioxus components.
- **Panic-free production code**: `unwrap()` / `expect()` forbidden outside
  `#[cfg(test)]` / `tests/`; enforced by the workspace lints.
- **Errors are explicit, typed and structured** (`thiserror`). No `anyhow`
  in library crates; `color-eyre` is fine in `xtask`.
- **No `#[allow(dead_code)]` in production modules**, except a temporary
  `TODO(<task>)` that is gone before the task merges.
- **No raw `as` numeric casts** in production (`cubeccino-numeric-conversions`).
- **State is a named domain enum, never a bare `bool` field or parameter**
  (`state-representation`).
- **Colours come only from catppuccin tokens** (`cubeccino-theming`).
- **Competition rules are cited, not remembered** (`cubeccino-wca-rules`).

---

## Skills you will need in this repo

| Skill                              | When it fires                                                                                                           |
| ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `cubeccino-architecture`           | Placing code, adding a crate or dependency edge, renderer features, server functions.                                   |
| `cubeccino-timer-input`            | Spacebar / touch / StackMat adapters, hold thresholds, key handling, shortcuts.                                         |
| `cubeccino-wca-rules`              | Inspection, penalties, averages, trimming, rounding, time display.                                                      |
| `cubeccino-stackmat-protocol`      | The StackMat decoder, capture backends, fixtures. Clean room for GPL decoders.                                          |
| `cubeccino-theming`                | Any colour, Tailwind class, CSS, chart or SVG styling.                                                                  |
| `cubeccino-database`               | Tables, migrations, queries, the sqlx offline cache, sync columns.                                                      |
| `cubeccino-trust-boundary`         | Server functions, auth, sessions, tokens, imports, any client-supplied data.                                            |
| `cubeccino-numeric-conversions`    | Converting between numeric types. `conv2`, no raw `as`.                                                                 |
| `cubeccino-source-comments`        | Writing any comment, doc comment, test name or log string. No plan/task/issue references in source.                     |
| `cubeccino-plan-status-lifecycle`  | Changing status in `MASTER_PLAN.md`. Three tables agree; merge is the `Complete` trigger.                               |
| `cubeccino-version-activation`     | Activating a stub version or decomposing tasks into subtasks.                                                           |
| `agent-orchestration-protocol`     | About to spawn sub-agents. Action classes, scope, prohibitions, stop conditions. Mandatory.                             |
| `autonomy-boundaries`              | Executing a multi-step plan. Scope is the boundary; irreversible operations need approval.                              |
| `plan-decomposition`               | Turning a version or task into implementable subtasks.                                                                  |
| `plan-sequencing-discipline`       | Ordering, cross-plan dependencies, status at merge, index drift.                                                        |
| `parallel-work-isolation`          | Running more than one implementation agent at once. Worktrees, foundation-first, merge-back.                            |
| `module-cohesion`                  | One concept per module; the path names the concept.                                                                     |
| `state-representation`             | About to add a `bool` field or parameter. Named domain enums instead.                                                   |
| `rust-best-practices`              | Any Rust edit. Panic-free production, clippy maxed, no bypass, dependency hygiene.                                      |
| `performance-benchmarks`           | Touching a benchmarked path (scramble generation, rolling statistics, the StackMat decoder).                            |
| `flake-dev-shell-discipline`       | Needing a system tool not in the dev shell. Add to `flake.nix`, stop, wait for `nix develop`.                           |
| `nix-best-practices`               | Editing `flake.nix` or any `.nix` file.                                                                                 |
| `precommit-fix-loop`               | A commit is rejected by pre-commit hooks.                                                                               |
| `commit-discipline`                | Before any commit / PR.                                                                                                 |
| `testing-mandate`                  | Before declaring any task done.                                                                                         |
| `no-summary-documents`             | Before creating any new markdown file.                                                                                  |
| `markdown-lint-discipline`         | Before writing or editing any `.md` file.                                                                               |
| `flaky-tests-are-bugs`             | A test fails sporadically. Root-cause it; no retries / `#[ignore]` / longer timeouts.                                   |
| `shebang-env-discipline`           | Creating or editing any script with a shebang line.                                                                     |

---

## Development Environment & Verification

### Build & test commands

| Command                                              | Purpose                                                                    |
| ---------------------------------------------------- | -------------------------------------------------------------------------- |
| `cargo xtask ci`                                     | Full CI: lint, app clippy, rustdoc, deny, machete, build, test, benches    |
| `cargo xtask test`                                   | nextest (libraries with all features, app with none) + doctests            |
| `cargo xtask lint-clippy`                            | Clippy, warnings denied: libraries (all features) + app per renderer       |
| `cargo xtask check-app`                              | Clippy on the app for `web` (wasm32), `desktop`, and no features           |
| `cargo xtask css [--watch] [--minify]`               | Compile Tailwind to `cubeccino/assets/main.css`                            |
| `dx serve --package cubeccino --platform web`        | Run the web app with hot reload                                            |
| `dx serve --package cubeccino --platform desktop`    | Run the desktop app with hot reload                                        |
| `cargo nextest run -p <crate>`                       | Quick test run while iterating (no doctests)                               |
| `cargo xtask coverage`                               | lcov coverage report                                                       |
| `cargo deny check` / `cargo machete`                 | Dependency policy / unused dependencies                                    |

**Never pass `--all-features` to the app crate**: its renderer features are
mutually exclusive. The xtask gates already handle this.

### Verification suite (mandatory before "done")

1. `cargo xtask test`
2. `cargo xtask lint-clippy`
3. `cargo machete`

`cargo xtask ci` runs all of these and more. If any step fails, fix it;
don't ship around it (`testing-mandate`).

### Tooling

- The Nix dev shell is the environment (`direnv allow` or `nix develop`). It
  provides the Rust toolchain with the wasm32 target, `dx`, the matching
  `wasm-bindgen-cli`, Tailwind, sqlx-cli, cpal's ALSA headers and the WebKitGTK
  stack for the desktop renderer.
- Missing tools indicate an incomplete environment, not broken code
  (`flake-dev-shell-discipline`): add to `flake.nix`, then stop and wait.
- `wasm-bindgen` is exact-pinned to the dev shell's `wasm-bindgen-cli`, and
  `dioxus` tracks the dev shell's `dioxus-cli` minor line. Bump them only
  together with `flake.nix`.

---

## Branch & Commit Workflow

- All work happens on feature branches, never directly on `main`.
- Branch naming: `task-NN/short-description` (e.g. `task-03/timer-state-machine`).
  One branch per plan task; parallel tasks use worktrees at
  `/home/fred/GitHub/cubeccino-NN`.
- Conventional commits; plan-subtask commits reference the subtask number:
  `feat: 3.2 -- WCA inspection penalties`. See `commit-discipline`.
- Each commit leaves `cargo xtask test` passing.
- `--no-verify` is forbidden. See `precommit-fix-loop` if a hook rejects.

---

## Multi-Step Task Protocol

1. Read the entire task section of the plan document before doing anything.
2. Reconcile the plan against git (current branch, pushed or not, ahead or
   behind `main`). Bookkeeping drift: git wins, fix the document in passing
   (`cubeccino-plan-status-lifecycle`). Substantive drift -- the plan's
   premise no longer matches the code -- is a hard stop.
3. Find the first incomplete subtask; execute it exactly as scoped.
4. Run the verification suite; it must pass.
5. Mark the subtask complete in the plan with a one-line note.
6. Continue to the next subtask. Finish the task, then report.

Pre-existing bugs found mid-task become numbered cleanup entries `NN.CM` in
the host task's plan section, each scheduled (`agent-orchestration-protocol`).

---

## Testing Philosophy (headlines)

Tests are first-class code: hermetic, order-independent, focused on
observable behaviour, named for the behaviour. Pure crates target full
coverage; rule-bearing code (inspection, averages, rounding, the decoder) has
boundary tests at every threshold. Full mandate in `testing-mandate`;
benchmarks in `performance-benchmarks`; flakes in `flaky-tests-are-bugs`.

---

## Documentation Rules

- Do NOT create new markdown files by default (`no-summary-documents`).
- Durable reference docs: `Documents/DESIGN_DECISIONS.md`,
  `Documents/STACKMAT_PROTOCOL.md`, `Documents/FUTURE_PLANS.md`, the plan
  documents, and `cubeccino-stackmat/tests/fixtures/README.md`.
- StackMat protocol facts go into `STACKMAT_PROTOCOL.md` with their source
  before code relies on them.

---

## AI-Specific Rules

- Do NOT invent APIs. Dioxus changed substantially between 0.5, 0.6 and 0.7;
  check the 0.7 documentation or the crate source in `~/.cargo/registry`
  before using a Dioxus API.
- Do NOT guess WCA rules or StackMat signal details. Cite or stop.
- Do NOT silently change behaviour. Do NOT refactor unrelated code.
- If intent is unclear, stop and ask.

---

## When to Stop

`autonomy-boundaries` carries the generic trigger list. Cubeccino additions:

- A **MAINTAINER** subtask is next.
- Requirements are ambiguous or under-specified.
- A change would weaken a stated invariant -- the crate graph, wasm32
  compatibility of the pure crates, user scoping of queries, catppuccin-only
  colours.
- A WCA rule or StackMat protocol fact is needed and not in the cited
  source.
- A sub-task requires modifying files outside its assigned scope.
- A test needs its tolerance loosened to pass.
- A merged migration would need editing.

Correctness > completeness > speed.
