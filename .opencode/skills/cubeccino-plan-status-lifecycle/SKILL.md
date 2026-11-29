---
name: cubeccino-plan-status-lifecycle
description: Use ONLY in the cubeccino repository when changing task or version status in Documents/MASTER_PLAN.md -- when starting a task branch, when a task's PR opens, when it merges, or on any edit to MASTER_PLAN.md. Codifies the one-directional status vocabulary (Stub / Planned -> In progress -> Pending merge -> Complete), the merge-time transition, and the rule that the Version Roadmap, Task Summary and Completion Tracking tables always agree.
---

# Cubeccino: MASTER_PLAN status lifecycle

The generic rules -- merge is the completion trigger, numbering is execution
order, no forward dependencies, a number freezes once work starts, the merge
barrier -- live in `plan-sequencing-discipline`. This skill is cubeccino's
concrete instance: the tables and the vocabulary.

`Documents/MASTER_PLAN.md` tracks status in three places that must agree:

1. The **Version Roadmap** table (one row per version).
2. The **Task Summary** table (one row per task).
3. The **Completion Tracking** table (`Started` / `Completed` / `Notes`).

## Status values

Status moves one way only:

`Stub` / `Planned` -> `In progress` -> `Pending merge` -> `Complete`

- **`Stub`** -- version not activated; its plan document is an enriched stub
  with no subtask breakdown.
- **`Planned`** -- activated (subtasks written) but not started.
- **`In progress`** -- the task branch exists. Set when the branch is created,
  and fill in `Started`.
- **`Pending merge`** -- every subtask done, `cargo xtask ci` green, PR open.
- **`Complete`** -- the PR **merged**. Not the last commit, not the PR opening.

## The merge-time rule

In the same change that records a merge:

1. Flip the task to `Complete` in the Task Summary.
2. Fill in `Completed` and `Notes` in Completion Tracking.
3. Flip the version to `Complete` in the Version Roadmap iff every one of its
   tasks is now `Complete`.

## Consistency check (every MASTER_PLAN edit)

- Every task with a `Completed` date reads `Complete`, and vice versa.
- No `Pending merge` survives for a merged branch
  (`git branch --merged main` to confirm).
- A version is `Complete` only when all its tasks are.
- The completed set is a contiguous prefix of the numbering.

## When to stop and ask

- A task's history is ambiguous (reverted, partially landed, merged to an
  unexpected branch).
- A status would need to move backwards.
