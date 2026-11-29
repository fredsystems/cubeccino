# Security Policy

## Supported Versions

Cubeccino is in active pre-1.0 development. Security fixes are applied to the
**latest released version** only; older releases do not receive backported
fixes.

| Version        | Supported          |
| -------------- | ------------------ |
| Latest release | :white_check_mark: |
| Older releases | :x:                |

## Reporting a Vulnerability

Please report vulnerabilities privately through GitHub's private
vulnerability reporting (the repository's **Security** tab, then **Report a
vulnerability**).
This opens a private advisory that only the maintainers can see, so the issue
can be fixed before details circulate.

Please include:

- The affected version (or commit) and how Cubeccino was deployed.
- A description of the vulnerability and its impact.
- Steps to reproduce, ideally a minimal proof of concept.

## What to Expect

- **Acknowledgement** within **7 days**.
- An initial **assessment** within **14 days**.
- If accepted, a fix and coordinated disclosure, aiming for **90 days** from
  acknowledgement.

## Scope

In scope: the Cubeccino server (authentication, sessions, server functions,
persistence), the web, desktop and mobile apps, and the StackMat decoder.

Out of scope: vulnerabilities in third-party dependencies (report those
upstream; Cubeccino checks dependencies against the RustSec advisory database
on every pull request and daily on `main`), and issues that require an
attacker to already control the host running Cubeccino.
