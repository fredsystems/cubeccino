# Cubeccino

A modern speedcubing timer, written in Rust and themed with
[catppuccin](https://catppuccin.com).

- **Runs everywhere**: in the browser, as a desktop app, and (later) on
  Android and iOS, from one [Dioxus](https://dioxuslabs.com) codebase.
- **Times solves your way**: hold the spacebar (or a finger on mobile) until
  ready, release to start, press to stop. On the web and desktop, a
  SpeedStacks StackMat timer plugged into the microphone input works too.
- **Scrambles** for 2x2 through 7x7.
- **Remembers which cube you used**: keep a list of your cubes and see your
  times per cube.
- **Statistics that match the WCA rules**: single, mo3, ao5, ao12, ao50,
  ao100, personal bests and trends.
- **Self-hostable**, multi-user, with a NixOS module and a container image
  (planned).

> **Status:** early development. See
> [`Documents/MASTER_PLAN.md`](Documents/MASTER_PLAN.md) for the roadmap.

## Development

Cubeccino uses a Nix flake for its development environment:

```bash
direnv allow                 # or: nix develop
cargo xtask css --watch &    # compile the stylesheet on change
dx serve --package cubeccino --platform web
```

Run the full CI suite locally with `cargo xtask ci`.

The StackMat signal format is documented in
[`Documents/STACKMAT_PROTOCOL.md`](Documents/STACKMAT_PROTOCOL.md). Microphone
access in the browser needs HTTPS (or `localhost`).

## License

MIT. See [LICENSE](LICENSE).

The exception is `cubeccino/assets/fonts/`, which contains Inter and
JetBrains Mono under the SIL Open Font License 1.1 (see the licence files
there), not the repository's MIT licence.
