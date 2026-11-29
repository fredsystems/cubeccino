# MASTER_PLAN.md — Cubeccino Roadmap

## Overview

This document tracks all development work for Cubeccino. Agents executing any
task MUST read it first for context on dependencies and ordering. All tasks
are governed by `agents.md`.

**Tiered planning.** An activated version carries a full per-subtask
breakdown written against the current code. Every other version is an
**enriched stub**: goal, task summary and durable decisions, but no subtasks
-- those are written when the version is activated
(`cubeccino-version-activation`). Task numbers are global and are the
execution order (`plan-sequencing-discipline`).

**Retiring completed plans.** Once a version is complete and released, its
plan document is deleted after its durable decisions move to
`DESIGN_DECISIONS.md` and open items move to a later plan or
`FUTURE_PLANS.md`.

## Version Roadmap

| Version | Codename             | Plan Document         | Tasks | Status      |
| ------- | -------------------- | --------------------- | ----- | ----------- |
| v0.1.0  | First Solve          | `PLAN_VERSION_010.md` | 1–8   | In progress |
| v0.2.0  | StackMat             | `PLAN_VERSION_020.md` | 9–12  | Stub        |
| v0.3.0  | Accounts and History | `PLAN_VERSION_030.md` | 13–17 | Stub        |
| v0.4.0  | Insights             | `PLAN_VERSION_040.md` | 18–20 | Stub        |
| v0.5.0  | Deploy               | `PLAN_VERSION_050.md` | 21–23 | Stub        |
| v0.6.0  | Desktop App          | `PLAN_VERSION_060.md` | 24–25 | Stub        |
| v0.7.0  | Android              | `PLAN_VERSION_070.md` | 26–27 | Stub        |
| v0.8.0  | iOS                  | `PLAN_VERSION_080.md` | 28    | Stub        |

**Ordering rationale.** v0.1.0 delivers a complete local timer, so every later
version improves something already usable. StackMat comes second because the
maintainer owns the hardware and the decoder is independent of everything
else. Accounts precede insights so statistics are built against the final
data model. Deploy precedes the native apps so they have a server to sync
with. Android precedes iOS because it builds on the Linux dev shell.

## Task Summary

| #  | Task                                      | Version | Status        | Depends on |
| -- | ----------------------------------------- | ------- | ------------- | ---------- |
| 1  | Publish and CI bring-up (MAINTAINER)      | v0.1.0  | Complete      | —          |
| 2  | Core domain types                         | v0.1.0  | Complete      | 1          |
| 3  | Timer state machine                       | v0.1.0  | Complete      | 2          |
| 4  | Scramble generation and cube model        | v0.1.0  | Pending merge | 2          |
| 5  | Statistics engine                         | v0.1.0  | Complete      | 2          |
| 6  | App shell, theming and asset pipeline     | v0.1.0  | Complete      | 1          |
| 7  | Timer screen                              | v0.1.0  | Planned       | 3, 4, 5, 6 |
| 8  | Cube management                           | v0.1.0  | Planned       | 7          |
| 9  | Fixture capture and protocol verification | v0.2.0  | Stub          | 8          |
| 10 | Decoder core                              | v0.2.0  | Stub          | 9          |
| 11 | Capture backends (Web Audio, cpal)        | v0.2.0  | Stub          | 10         |
| 12 | App integration                           | v0.2.0  | Stub          | 11         |
| 13 | Server foundation (fullstack build)       | v0.3.0  | Stub          | 12         |
| 14 | Schema, migrations and repositories       | v0.3.0  | Stub          | 13         |
| 15 | Authentication and sessions               | v0.3.0  | Stub          | 14         |
| 16 | Sync and local-data import                | v0.3.0  | Stub          | 15         |
| 17 | History views                             | v0.3.0  | Stub          | 16         |
| 18 | Charts                                    | v0.4.0  | Stub          | 17         |
| 19 | Breakdowns and comparisons                | v0.4.0  | Stub          | 18         |
| 20 | Import and export                         | v0.4.0  | Stub          | 18         |
| 21 | Nix package                               | v0.5.0  | Stub          | 20         |
| 22 | NixOS module and container image          | v0.5.0  | Stub          | 21         |
| 23 | PWA and release workflow                  | v0.5.0  | Stub          | 21         |
| 24 | Desktop packaging and settings            | v0.6.0  | Stub          | 23         |
| 25 | Offline store and sync client             | v0.6.0  | Stub          | 24         |
| 26 | Android toolchain and build               | v0.7.0  | Stub          | 25         |
| 27 | Mobile polish, offline and release        | v0.7.0  | Stub          | 26         |
| 28 | iOS build and distribution                | v0.8.0  | Stub          | 27         |

## Completion Tracking

| # | Started    | Completed  | Notes                                                   |
| - | ---------- | ---------- | ------------------------------------------------------- |
| 1 | 2026-11-29 | 2026-11-29 | Repository created and pushed; ruleset mirrors freminal |
| 2 | 2026-11-29 | 2026-11-29 | PR #3; display follows WCA 9f1/9f2                      |
| 3 | 2026-11-29 | 2026-11-29 | PR #5; inspection per WCA A3a1, A4d1, A4d2              |
| 4 | 2026-11-29 | —          |                                                         |
| 5 | 2026-11-29 | 2026-11-29 | PR #6; averages kept as exact sum and count             |
| 6 | 2026-11-29 | 2026-11-29 | PR #4; 6.4 visual sign-off still with the maintainer    |
| 7 | —          | —          |                                                         |
| 8 | —          | —          |                                                         |
