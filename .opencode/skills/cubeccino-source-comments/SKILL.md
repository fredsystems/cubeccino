---
name: cubeccino-source-comments
description: Use ONLY in the cubeccino repository when writing or editing any comment, doc comment, test name, log message or error string in a source or build file (.rs, Cargo.toml, .nix, .css, shell, xtask, CI workflow YAML, SQL migrations), or reviewing a diff that does. Codifies that source never references plan documents, task / subtask / cleanup-entry numbers, or cubeccino's own GitHub issues and PRs; the reason is stated inline, or a regulation, spec or durable reference document is cited instead.
---

# Cubeccino: source comments explain, they do not cite the plan

A comment that says "see Task 7.3" tells the reader nothing and rots when
the plan is retired. The reason belongs in the comment; task numbers belong
in commit messages and plan documents.

## The rule

Nowhere in source or build files -- comments, doc comments, test names, log
and error strings, `Cargo.toml`, `.nix`, CSS, SQL migrations, xtask, CI
workflows -- may you reference:

- a plan document (`PLAN_VERSION_*.md`, `MASTER_PLAN.md`, `FUTURE_PLANS.md`);
- a task, subtask or cleanup-entry number (`Task 7`, `7.3`, `7.C1`);
- a cubeccino GitHub issue or pull request (`#42`).

Instead:

- **State the reason inline**: what would break, which invariant holds,
  which alternative was rejected and why.
- **Cite the authority**: a WCA Regulation number, a W3C spec section (Web
  Audio, Media Capture), an RFC, the catppuccin style guide.
- **Point at a durable reference document**: `Documents/DESIGN_DECISIONS.md`
  (by section title), `Documents/STACKMAT_PROTOCOL.md`.
- **Name tests by behaviour**: `average_of_five_with_two_dnfs_is_dnf`, not
  `task_5_regression`.

## Allowed

- Upstream third-party trackers that explain a workaround and when it can go
  (`dioxus#4123`, `sqlx#3456`), with the repository name.
- RUSTSEC and CVE ids.
- A temporary `TODO(<task>)` on code that intentionally deviates while that
  task is in progress. It says what is temporary and is gone before the task
  merges.
- A plain `TODO` describing unscheduled work, without a plan pointer.

## Checklist

- [ ] `rg -nP '\bTask\s+\d+|\b\d{1,3}\.(C\d+|\d+[a-z]?)\b|PLAN_|(?<![\w/])#\d{2,}\b'`
      over the touched files finds only allowed references.
- [ ] Every removed citation was replaced by the actual reason.
- [ ] No `TODO(<task>)` remains for a task that is merging.
