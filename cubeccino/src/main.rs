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

use dioxus::prelude::*;

fn main() {
    dioxus::launch(App);
}

/// The compiled Tailwind stylesheet.
///
/// `cargo xtask css` generates this file from `cubeccino/styles/`; it is a
/// build artefact and is not committed. `asset!` fails the build when it is
/// missing, which is why every xtask path that builds the app compiles it
/// first.
#[expect(
    clippy::volatile_composites,
    reason = "Dioxus 0.7's `asset!` (manganis) expands to a `read_volatile` of its `&[u8]` \
              link-section data so the linker keeps the asset; the read is in third-party \
              macro code this crate cannot change"
)]
const MAIN_CSS: Asset = asset!("/assets/main.css");

/// The root component.
#[component]
fn App() -> Element {
    rsx! {
        document::Stylesheet { href: MAIN_CSS }
        main {
            h1 { "Cubeccino" }
            p { "Scaffold only; the timer arrives with v0.1.0." }
        }
    }
}
