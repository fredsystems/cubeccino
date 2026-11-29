---
name: cubeccino-version-activation
description: Use ONLY in the cubeccino repository when activating a version from Documents/MASTER_PLAN.md whose plan document is an enriched stub, or when decomposing any version's tasks into implementable subtasks. Names the cubeccino reading list for activation recon, the decomposition seams peculiar to this codebase (core types first, pure crate before app wiring, migration subtasks, fixture capture as a maintainer step, per-renderer verification), and which skill owns each downstream step. The generic policy lives in plan-decomposition.
---

# Cubeccino: version activation specifics

Read `plan-decomposition` first: two-tier plans, just-in-time decomposition,
the five-part subtask contract and its template. This skill only adds what is
specific to cubeccino.

## Activation recon

Before decomposing, read:

- `Documents/MASTER_PLAN.md` (the version's row, dependencies and open
  questions) and the version's stub.
- `Documents/DESIGN_DECISIONS.md`, for decisions already made.
- `cubeccino-architecture`, for the crate graph the version must respect.
- The **current code** of every crate the version touches.
- For StackMat work: `Documents/STACKMAT_PROTOCOL.md` and the fixtures.
- For rule-bearing work: the current WCA Regulations text.
- For a Dioxus feature: the Dioxus 0.7 documentation for the APIs involved.
  Do not decompose against remembered Dioxus APIs; they changed a lot
  between 0.5, 0.6 and 0.7.

## Decomposition seams

- **Core types first.** A new concept that crosses crates (a field on a solve,
  a new penalty, a new puzzle) starts with a `cubeccino-core` subtask. That is
  also the foundation-first subtask when work runs in parallel
  (`parallel-work-isolation`).
- **Pure crate before app wiring.** Logic lands in its library crate with
  tests, then a separate subtask wires it into a component. A component subtask
  never introduces logic.
- **Schema changes are their own subtask**: migration plus repository
  function plus isolation test, then `cargo sqlx prepare` (`cubeccino-database`).
- **Server functions get a trust-boundary subtask or checklist**
  (`cubeccino-trust-boundary`), never bolted on.
- **Maintainer-in-the-loop steps are explicit subtasks**: capturing StackMat
  fixtures from the physical timer, confirming a visual design, testing on a
  real phone. Mark them `MAINTAINER` so an orchestrator stops there instead of
  inventing data.
- **Audit before implement** when a Dioxus or dependency capability is
  uncertain (wasm support, platform support): a READ-ONLY spike subtask whose
  findings decide the implementation subtasks.

## Verification in every subtask

```bash
cargo xtask test
cargo xtask lint-clippy
```

`lint-clippy` covers the library crates with all features and the app once
per renderer (`web` on wasm32, `desktop`, no features). Add `dx build
--package cubeccino --platform web` (and `--platform desktop`) for subtasks
that change the app's asset pipeline or Dioxus configuration.

## Status once activated

Set the version to `In progress` and its tasks to `Planned` when writing the
breakdown; every later transition follows `cubeccino-plan-status-lifecycle`.

## When to stop and ask

- The stub's "decide at activation" questions are unanswered.
- Decomposition needs a new crate or a new edge in the crate graph.
- An external dependency the version relies on does not do what the stub
  assumed (for example twsearch does not build for wasm32).
