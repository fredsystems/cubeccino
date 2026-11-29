# PLAN_VERSION_070.md — v0.7.0 "Android"

> **STATUS: ENRICHED STUB.** Durable decisions are captured below; subtask
> decomposition happens at activation (`cubeccino-version-activation`).

## Goal

A native Android app with the touch timer (hold, release to start, tap to
stop), offline storage and sync. No StackMat support on mobile.

## Task Summary

| #   | Task                                  | Scope  | Depends on |
| --- | ------------------------------------- | ------ | ---------- |
| 26  | Android toolchain and build           | Medium | v0.6.0     |
| 27  | Mobile polish, offline and release    | Large  | 26         |

## Durable decisions

- **`mobile` renderer** of the same app; the StackMat crate is not a
  dependency of the mobile build at all.
- **Toolchain in the flake**: Android SDK/NDK through nixpkgs `androidenv`
  in a separate `android` dev shell (it is large and needs licence
  acceptance), plus the Android Rust targets. Builds with
  `dx build --platform android`. The `default` and `ci` shells stay lean.
- **Touch-first UI** was a design requirement from v0.1.0, so this version
  is polish (safe areas, haptics on ready, wake lock while timing), not a
  redesign.
- **Offline store and sync** reuse the desktop implementation.
- **Distribution**: signed APK attached to releases; Play Store and F-Droid
  are decisions for later.

## Open questions (decide at activation)

- Play Store listing or sideload/F-Droid only.
- Minimum Android version.
