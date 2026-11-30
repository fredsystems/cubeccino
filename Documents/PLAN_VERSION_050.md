# PLAN_VERSION_050.md — v0.5.0 "Deploy"

> **STATUS: ENRICHED STUB.** Durable decisions are captured below; subtask
> decomposition happens at activation (`cubeccino-version-activation`).

## Goal

Cubeccino is easy to host: a Nix package and NixOS module for the
maintainer's servers, a container image for everyone else, an installable
PWA, and tagged releases.

## Task Summary

| #   | Task                                 | Scope  | Depends on |
| --- | ------------------------------------ | ------ | ---------- |
| 21  | Nix package                          | Medium | v0.4.0     |
| 22  | NixOS module and container image     | Medium | 21         |
| 23  | PWA and release workflow             | Medium | 21         |

## Durable decisions

- **Nix package**: builds the server binary and the release web bundle
  (`dx bundle --platform web --release` with the fullstack server) inside the
  sandbox, with the pinned `wasm-bindgen-cli`, `binaryen` and Tailwind CLI from
  the flake; `cargo xtask css --minify` runs first. Exposed as
  `packages.<system>.cubeccino` plus an overlay.
- **NixOS module**: `services.cubeccino` with `enable`, `port`,
  `bindAddress`, `dataDir` (SQLite location), `environmentFile` (secrets),
  `openFirewall`, `registration`; systemd hardening (DynamicUser,
  StateDirectory, ProtectSystem=strict). Mic access needs HTTPS, so the module
  documents reverse-proxy (nginx/caddy) usage.
- **Container image**: built with `dockerTools` from the same package, so the
  image and the NixOS service run identical bits. Published to GHCR by the
  release workflow.
- **PWA**: web manifest (catppuccin icons in all flavours), service worker
  caching the app shell and wasm for offline use, installable on Android and
  desktop browsers.
- **Releases**: `cargo xtask bump-version` (workspace `Cargo.toml` + flake)
  and a tag-triggered workflow, following freminal's `deploy.yaml` pattern.

## Scheduled cleanup entries

All in `PLAN_VERSION_010.md`:

- **6.C15** (Task 21): a fresh local clone fails the clippy pre-commit hook
  until the stylesheet exists.
- **6.C9** (Task 23): a brief flash of the default theme on load.
- **7.C3** (Task 23): Tailwind compiles class names that appear only in tests.

## Open questions (decide at activation)

- Whether `dx bundle` can run in the Nix sandbox, or the web bundle is built
  by a fixed-output step.
- Backups: document `sqlite3 .backup` via a systemd timer in the module, or
  leave to the host.
