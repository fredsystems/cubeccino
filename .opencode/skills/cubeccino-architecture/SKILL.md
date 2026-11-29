---
name: cubeccino-architecture
description: Use ONLY in the cubeccino repository when adding a crate, a cross-crate dependency, a new module that may belong in a different crate, a Dioxus renderer feature, a server function, or any code whose placement is not obvious. Codifies the crate dependency graph, what each crate may and may not contain, the renderer-feature rules for the app crate, the wasm32-compatibility rule for pure crates, and the "inputs are adapters, the timer decides" rule.
---

# Cubeccino: architecture invariants

## The crate graph

```text
cubeccino (Dioxus app: web | desktop | mobile renderers, server feature)
  ├── cubeccino-timer      (timer state machine, inspection)
  │   └── cubeccino-core
  ├── cubeccino-scramble   (scramble generation, notation, facelet model)
  │   └── cubeccino-core
  ├── cubeccino-stats      (averages, PBs, breakdowns)
  │   └── cubeccino-core
  ├── cubeccino-store      (SQLite persistence)   -- `server` feature only
  │   └── cubeccino-core
  ├── cubeccino-stackmat   (audio -> StackMat packets) -- web + desktop only
  └── cubeccino-core       (domain types)

xtask (build/CI orchestration -- not production code)
```

Dependencies point one way: down. The rules that keep it that way:

- **`cubeccino-core`** depends on no first-party crate. Pure data and
  invariants: no I/O, clocks, randomness, async, UI or database types.
- **`cubeccino-timer`, `cubeccino-scramble`, `cubeccino-stats`** depend only
  on `cubeccino-core` (and external crates). They never depend on each
  other; the app composes them. They are deterministic: clocks and RNGs are
  injected by the caller.
- **`cubeccino-stackmat`** depends on **no** first-party crate, so it can be
  published standalone. Its pure decoder core has no I/O; capture backends sit
  behind the `native` (cpal) and `web` (Web Audio) features. The mapping from
  StackMat packets to timer events lives in the app, not here.
- **`cubeccino-store`** is reachable only through the app's `server` feature.
  It must never be compiled into the web, desktop or mobile client bundles.
- **`cubeccino`** (the app) owns presentation, input wiring, server functions
  and composition. It holds no timer, statistics or scramble logic of its
  own: a computation the UI needs that is not presentation belongs in a
  library crate, with tests there.

Adding a crate, or an edge to this graph, is an architecture decision: stop
and ask.

## wasm32 compatibility

Every crate except `cubeccino-store` and `xtask` must build for
`wasm32-unknown-unknown`. In practice:

- No `std::time::Instant` / `SystemTime::now()` in library crates; take a
  timestamp parameter instead.
- No threads, no blocking I/O, no filesystem.
- A dependency that pulls `getrandom` must enable its wasm backend in the
  app's wasm target section, not in a library crate.

`cargo xtask check-app` first runs a featureless
`cargo check --target wasm32-unknown-unknown` over every library crate
except `cubeccino-store`, then lints the app on wasm32, so a library crate
that stops building there fails CI even before the app depends on it.

## Renderer features (app crate)

- `web`, `desktop` and `mobile` each select one Dioxus renderer and are
  mutually exclusive. `--all-features` is never used on the app crate; the
  xtask gates exclude it from all-features runs and lint each renderer
  separately (`cargo xtask check-app`).
- `server` (added with accounts) is combined with `web` by `dx` for the
  fullstack build. Server-only code is gated with `#[cfg(feature = "server")]`
  inside server functions, never by target OS.
- Platform-specific code (StackMat capture, file paths, notifications) is
  gated on the renderer feature, not on `target_os`, so the mobile build stays
  free of desktop-only dependencies.

## Inputs are adapters; the timer decides

Spacebar, touch and StackMat are three adapters that emit
`cubeccino-timer` input events. The timer state machine alone decides what a
press, release or StackMat state change means. A component never starts,
stops or penalises a solve directly. See `cubeccino-timer-input`.

## Data flow for a solve

1. The timer state machine finishes a solve and yields the elapsed time and
   any inspection penalty.
2. The app pairs it with the current scramble, puzzle, cube and session to
   build a `cubeccino-core` solve record (client-generated UUIDv7).
3. The record is persisted: in-memory/local in v0.1, through a server
   function into `cubeccino-store` from accounts onward.
4. Statistics are recomputed by `cubeccino-stats` from records; they are
   never stored as the source of truth.

## When to stop and ask

- A change needs a new crate, a new edge in the graph, or an upward
  dependency.
- A library crate needs a clock, RNG, thread or I/O that cannot be injected.
- Logic is being added to a Dioxus component that is not presentation.
- A dependency would put `cubeccino-store` (or sqlx) in a client bundle.
