# PLAN_VERSION_030.md — v0.3.0 "Accounts and History"

> **STATUS: ENRICHED STUB.** Durable decisions are captured below; subtask
> decomposition happens at activation (`cubeccino-version-activation`).

## Goal

Cubeccino becomes a hosted, multi-user web app: users register and sign in,
and their cubes, sessions and solves live on the server. The browser keeps
working when the server is briefly unreachable, and data recorded locally in
v0.1.0/v0.2.0 is imported into the account on first sign-in.

## Task Summary

| #   | Task                                   | Scope  | Depends on |
| --- | -------------------------------------- | ------ | ---------- |
| 13  | Server foundation (fullstack build)    | Medium | v0.2.0     |
| 14  | Schema, migrations and repositories    | Large  | 13         |
| 15  | Authentication and sessions            | Large  | 14         |
| 16  | Sync and local-data import             | Large  | 15         |
| 17  | History views                          | Medium | 16         |

## Durable decisions

- **Fullstack Dioxus**: the app gains a `server` feature combined with `web`
  by `dx`; server functions for every data operation; axum underneath for
  health checks and static assets. Configuration from environment variables
  (`CUBECCINO_DATABASE_URL`, `CUBECCINO_BIND`, `CUBECCINO_SESSION_KEY_FILE`).
- **Schema** (`cubeccino-store`, SQLite, sqlx): `users`, `auth_tokens`,
  `cubes`, `sessions`, `solves`. Every user-owned table carries the sync
  columns from its first migration (`cubeccino-database`). Puzzles are stored
  by WCA event id.
- **Authentication**: email + password (Argon2id), cookie sessions for the
  browser, hashed revocable bearer tokens for the future desktop and mobile
  apps; rate-limited login (`cubeccino-trust-boundary`). Registration can be
  disabled by configuration (invite-only family deployments).
- **Sync protocol**: the client keeps an outbox of changed records and a
  `last_synced` cursor; `push(changes)` and `pull(since) -> changes` server
  functions; last-writer-wins on `updated_at` per record; deletions sync as
  tombstones. The same protocol is reused by the desktop and mobile apps.
- **Local import**: on first sign-in the client offers to upload the
  `localStorage` log; ids are already UUIDv7 so the import is a plain push.

## Scheduled cleanup entries

- **2.C5** (Task 14): `Cube` gains a creation timestamp together with the
  sync columns; see `PLAN_VERSION_010.md`, entry 2.C5.
- **7.C4** (Task 16): a full `localStorage` loses new solves silently; see
  `PLAN_VERSION_010.md`, entry 7.C4.
- **7.C8** (Task 16): two tabs overwrite each other's solves (v0.1.0 has a
  read-only stopgap); merge rules for solves edited in more than one place.
  See `PLAN_VERSION_010.md`, entry 7.C8.

## Open questions (decide at activation)

- Passkeys in this version or later.
- Email verification and password reset (needs an SMTP configuration) or
  admin-reset only for self-hosted deployments.
- Whether the browser keeps a full local replica (IndexedDB) or only an
  outbox plus a cache of recent sessions.
