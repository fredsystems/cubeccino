// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Decode SpeedStacks StackMat timer signals from an audio input.
//!
//! A StackMat timer streams its state over the audio cable as a slow serial
//! signal. This crate turns raw audio samples into decoded timer packets.
//!
//! Layout (see the `cubeccino-stackmat-protocol` skill and
//! `Documents/STACKMAT_PROTOCOL.md`):
//!
//! - A pure decoder core (samples in, packets out) with no I/O, usable on
//!   every target and testable against recorded fixtures.
//! - A `native` feature: capture through cpal (desktop app).
//! - A `web` feature: capture through the Web Audio API (browser).
//!
//! This crate has no first-party dependencies, so it can be published and
//! used independently of Cubeccino.
