// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Server-side persistence for Cubeccino.
//!
//! Owns the SQLite schema, its migrations and the repository functions the
//! server uses to read and write users, cubes, sessions and solves.
//!
//! Rules for this crate (see the `cubeccino-database` skill):
//!
//! - Only the app's `server` feature depends on this crate; it never ships
//!   to the browser, the desktop app or the mobile app.
//! - Every synced table carries client-generated UUIDv7 keys, `updated_at`
//!   and soft deletion, so offline clients can sync.
//! - Schema changes are forward-only migrations; a merged migration is never
//!   edited.
