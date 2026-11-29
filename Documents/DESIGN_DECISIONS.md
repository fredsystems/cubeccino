# Design Decisions

Durable decisions and the reasons behind them. Plans come and go; this
document keeps the "why" that cannot be recovered from reading the code.
Decisions marked **(proposed)** were made at scaffolding time and are
confirmed or revised when the version that implements them is activated.

---

## Platform and UI

### Dioxus 0.7 for every client

One Rust component tree is built for the browser (WebAssembly), a native
desktop app and native mobile apps. Alternatives considered:

- **Leptos + axum**: the most mature web-first Rust framework, but a desktop
  build would need Tauri or a separate app, and mobile is not a first-class
  target.
- **egui** (as used by freminal): compiles to wasm, but renders to a canvas,
  so it looks like an app in a box rather than a modern web page, with weaker
  text, accessibility and browser integration.

Dioxus gives web, desktop and mobile from one codebase, server functions over
axum for the hosted build, and a CLI (`dx`) with hot reload. The renderer is
chosen by mutually exclusive cargo features (`web`, `desktop`, `mobile`).

### Tailwind v4 with a catppuccin-only palette

Styling is Tailwind v4 compiled by the standalone CLI (`cargo xtask css`), so
no Node toolchain is needed. Tailwind's default palette is removed and
replaced by catppuccin variables, so an off-palette colour cannot be written
by accident. Flavour and accent are runtime choices (`data-flavor`,
`data-accent` on `<html>`); mocha + mauve is the default, matching the
maintainer's desktop.

### One interaction model on every platform

Hold the trigger until ready, release to start, press to stop. The trigger is
the spacebar on web and desktop and a finger on mobile; a StackMat timer is an
optional third input on web and desktop only. The timer state machine is
shared; inputs are thin adapters (`cubeccino-timer-input` skill).

### Mobile has no StackMat support

Phones mostly lack a headphone jack, and the adapters needed (USB-C audio
with a TRRS mic input, plus a TRS-to-TRRS adapter for the StackMat cable) are
fiddly. Leaving it out removes microphone permissions and all audio code
from the mobile build.

---

## Crates

### Workspace split

`cubeccino-core` (domain types), `cubeccino-timer` (state machine),
`cubeccino-scramble`, `cubeccino-stats`, `cubeccino-store` (persistence),
`cubeccino-stackmat` (audio decoding) and `cubeccino` (the app). Everything
that is not presentation lives in a pure, separately testable crate, so
correctness-critical code (WCA rules, the decoder) is tested without a
browser. See the `cubeccino-architecture` skill for the dependency rules.

### `cubeccino-stackmat` has no first-party dependencies

It is useful to anyone building a cubing tool in Rust, so it is kept
publishable on its own. The mapping from StackMat states to Cubeccino timer
events lives in the app.

### Pure decoder core with two capture backends

The decoder takes samples and returns packets, so it can be tested against
recorded WAV fixtures and synthetic signals. Capture is a thin backend:
cpal for the desktop app, Web Audio (`AudioWorklet`) in the browser. The
browser path needs echo cancellation, noise suppression and automatic gain
control disabled, and a secure context; see `STACKMAT_PROTOCOL.md`.

---

## Scrambles

### Random-move first, random-state where available (proposed)

Every NxN puzzle (2x2 to 7x7) gets a WCA-style random-move generator that
needs no tables and works offline on every platform. Random-state scrambles
(the WCA standard for 2x2 to 4x4) come from `twsearch`, the cubing.js
project's Rust search library (MPL-2.0), **if** it builds for wasm32 at an
acceptable size and speed; a spike task decides. Scrambles are generated on
the client because the desktop and mobile apps must work offline.

---

## Data

### Times are integer milliseconds; penalties are separate

A solve stores the raw time as integer milliseconds and the penalty as an
enum (`None`, `PlusTwo`, `Dnf`). The penalty can be changed afterwards
without losing the raw time, and no floating-point error reaches averages.
Rounding follows the WCA Regulations at the presentation boundary only.

### Client-generated UUIDv7 keys and soft deletes

The desktop and mobile apps record solves offline and sync later. Client
generated, time-ordered UUIDv7 keys avoid id conflicts without a server round
trip and keep inserts index-friendly; `updated_at` and `deleted_at` on every
user-owned table make sync a matter of "send everything changed since T".
These columns exist from the first migration because retrofitting them is
expensive.

### SQLite through sqlx (proposed)

A single-binary server with an embedded database is the easiest thing to host
on NixOS or in a container, and comfortably handles a family-and-friends
deployment. sqlx gives compile-time-checked queries (with a committed offline
cache) and embedded migrations. Postgres can be added later behind the same
repository functions if a larger deployment ever needs it.

### Statistics are derived, never stored

Averages, PBs and breakdowns are recomputed from solves by `cubeccino-stats`.
Storing them would create a second source of truth that goes stale whenever a
penalty is edited or a solve is deleted.

---

## Accounts (proposed)

Multi-user with email + password (Argon2id) first; passkeys are a later
addition. Browser sessions use secure cookies; the desktop and mobile apps
use revocable bearer tokens. Every server function resolves the user on the
server and scopes every query by user (`cubeccino-trust-boundary`).

---

## Tooling

### Mirrors freminal's conventions

Same lint policy (clippy pedantic + nursery + cargo denied, no `unwrap` /
`expect` in production, cast lints denied), same pre-commit base
(`fredsystems/pre-commit-checks`), xtask-driven CI, cargo-deny, nextest with
retries disabled, Renovate with monthly lock maintenance, and the same agent
roles (orchestrator, task-lead, implementer, reviewer).

### The dev shell owns the toolchain

`rust-toolchain.toml` (with the wasm32 target) is read by the flake, and the
shell puts that toolchain first on `PATH`; the pre-commit module's own
toolchain is used only by the hooks, through absolute store paths.
`wasm-bindgen` is exact-pinned to the dev shell's `wasm-bindgen-cli`, and the
`dioxus` crate tracks the dev shell's `dioxus-cli` minor line, because `dx`
otherwise downloads prebuilt binaries that do not run on NixOS.

### The app crate is never built with `--all-features`

Its renderer features are mutually exclusive. The xtask gates run every
`--all-features` pass over the library crates only, and lint the app once per
renderer (`cargo xtask check-app`).
