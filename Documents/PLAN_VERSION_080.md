# PLAN_VERSION_080.md — v0.8.0 "iOS"

> **STATUS: ENRICHED STUB.** Durable decisions are captured below; subtask
> decomposition happens at activation (`cubeccino-version-activation`).

## Goal

The Android app's feature set on iPhone and iPad.

## Task Summary

| #   | Task                         | Scope  | Depends on |
| --- | ---------------------------- | ------ | ---------- |
| 28  | iOS build and distribution   | Medium | v0.7.0     |

## Durable decisions

- iOS builds require macOS and Xcode. They run on one of the maintainer's
  nix-darwin hosts or a macOS CI runner, never on the Linux dev shell.
- No code differences from Android beyond platform glue; anything more is a
  sign the mobile abstraction leaked and is fixed in shared code.

## Open questions (decide at activation)

- App Store (needs an Apple developer account) or TestFlight/ad-hoc only.
