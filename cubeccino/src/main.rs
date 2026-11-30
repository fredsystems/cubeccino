// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Cubeccino: a modern speedcubing timer.
//!
//! This crate is the Dioxus application. The same component tree is built
//! for the browser (`web`), the native desktop app (`desktop`) and the
//! mobile apps (`mobile`); the `server` feature, added with accounts, hosts
//! the web bundle and the server functions.
//!
//! The app owns presentation and input wiring only. Timer semantics live in
//! `cubeccino-timer`, scrambles in `cubeccino-scramble`, statistics in
//! `cubeccino-stats` and persistence in `cubeccino-store` (see the
//! `cubeccino-architecture` skill).

// Crate-wide, for the app crate only; the library crates keep the lint denied
// by the workspace lint table.
#![allow(
    clippy::empty_enums,
    reason = "Dioxus 0.7.10's `Props` derive, which `#[component]` expands to for any component \
              with a prop, emits `pub enum ...Error {}` items (the repeated-field and \
              missing-field compile errors, `dioxus-core-macro-0.7.10/src/props/mod.rs` lines \
              1221 and 1329) whose own `#[allow(...)]` list omits `clippy::empty_enums`, and \
              the lint cannot be satisfied from the call site"
)]

mod app;
mod eval_reply;
mod focus;
mod layout;
mod save_notice;
mod scramble;
mod settings;
mod solves;
mod storage;
mod theme;
mod timer;

fn main() {
    dioxus::launch(app::App);
}
