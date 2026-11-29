---
name: cubeccino-trust-boundary
description: Use ONLY in the cubeccino repository when writing or reviewing server functions, authentication, sessions, tokens, password handling, account management, import of user files (csTimer exports and similar), or anything that accepts data from a client. Codifies authenticate-then-authorise in every server function, server-side user identity, input bounds, credential storage, and uniform auth failures.
---

# Cubeccino: the server trusts nothing from the client

Cubeccino is multi-user and can be exposed to the internet. Every value that
arrives from a browser, desktop app or mobile app is untrusted, including
values the Cubeccino client itself produced.

## Server functions

- Every server function that touches user data resolves the **current user
  from the session or token on the server** as its first step and fails
  closed if there is none. A user id in the request body or URL is never used
  to decide ownership.
- Authorisation is checked against that user for every record read or
  written (`cubeccino-database`: every query is scoped by `user_id`).
- Inputs are validated at the boundary into domain types before use: bounded
  string lengths (cube names, comments), bounded collection sizes (batch sync,
  imports), sane numeric ranges (a solve time is positive and below a fixed
  ceiling; a timestamp is not absurdly in the future).
- Errors returned to the client are uniform and leak nothing: "invalid
  credentials" for every login failure, "not found" for records that exist but
  belong to someone else.

## Credentials and sessions

- Passwords are hashed with Argon2id (the `argon2` crate defaults or
  stronger), never stored or logged in any reversible form.
- Browser sessions use `HttpOnly`, `Secure`, `SameSite=Lax` cookies.
  Desktop and mobile apps use revocable bearer tokens stored server-side as a
  hash.
- Login and registration are rate-limited.
- Secrets (session keys, database paths with credentials) come from the
  environment or files, never from the repository.

## Logging

Never log passwords, tokens, session ids, cookies or full request bodies.
Log user ids, not email addresses.

## Imports

User-uploaded files (exports from other timers) are parsed with size limits
first, then validated record by record; a malformed record is reported, not
allowed to abort the server or partially corrupt the user's data. Imports
are all-or-nothing per file.

## When to stop and ask

- A feature needs cross-user data (sharing, leaderboards, admin views).
- A new authentication method (passkeys, OAuth) or a change to session or
  token lifetime.
- A server function seems to need the client to tell it who the user is.
