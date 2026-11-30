// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The timer screen's building blocks.
//!
//! [`input`] adapts the webview's keyboard and touch events into timestamped
//! press, release and cancel edges. It decides nothing: the `cubeccino-timer`
//! state machine alone interprets an edge (see the `cubeccino-timer-input`
//! skill).

pub mod input;
