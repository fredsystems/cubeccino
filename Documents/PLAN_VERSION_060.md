# PLAN_VERSION_060.md — v0.6.0 "Desktop App"

> **STATUS: ENRICHED STUB.** Durable decisions are captured below; subtask
> decomposition happens at activation (`cubeccino-version-activation`).

## Goal

A native desktop app (Linux, macOS, Windows) that works fully offline,
uses the StackMat through native audio, and syncs with a Cubeccino server
when signed in.

## Task Summary

| #   | Task                                  | Scope  | Depends on |
| --- | ------------------------------------- | ------ | ---------- |
| 24  | Desktop packaging and settings        | Medium | v0.5.0     |
| 25  | Offline store and sync client         | Large  | 24         |

## Durable decisions

- **Same UI, `desktop` renderer.** No desktop-only screens beyond settings
  (server URL, sign-in with a bearer token, audio device).
- **Local store**: an on-device SQLite database (the same schema subset as
  the server, through `cubeccino-store`'s client-side mode or a small
  dedicated module -- decide at activation) replacing `localStorage`.
- **Sync** reuses the v0.3.0 push/pull protocol verbatim.
- **StackMat** uses the `native` (cpal) backend.
- **Packaging**: `dx bundle --platform desktop` for AppImage/deb/rpm, dmg and
  msi; a Nix package for NixOS with a desktop entry, following freminal's
  flake patterns.

## Open questions (decide at activation)

- Whether `cubeccino-store` grows a client mode or the desktop/mobile local
  store is a separate crate (an architecture decision).
- Auto-update mechanism, if any.
