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

mod app;
mod focus;
mod layout;
mod scramble;
mod settings;
mod solves;
mod storage;
mod theme;
mod timer;

fn main() {
    dioxus::launch(app::App);
}
