# PLAN_VERSION_020.md — v0.2.0 "StackMat"

> **STATUS: ENRICHED STUB.** Durable decisions are captured below; subtask
> decomposition happens at activation, against the code as it then exists
> (`cubeccino-version-activation`). Do not invent subtasks early.

## Goal

Use a SpeedStacks StackMat timer plugged into the computer's microphone input
as a timer source, in the browser and in the desktop app. The StackMat's own
time is recorded; the app shows its live state (hands on, ready, running,
stopped), and solves flow into the same log as keyboard solves.

## Task Summary

| #   | Task                                      | Scope  | Depends on |
| --- | ----------------------------------------- | ------ | ---------- |
| 9   | Fixture capture and protocol verification | Small  | v0.1.0     |
| 10  | Decoder core                              | Large  | 9          |
| 11  | Capture backends (Web Audio, cpal)        | Medium | 10         |
| 12  | App integration                           | Medium | 11         |

## Durable decisions

- **Fixtures first (Task 9, MAINTAINER).** The maintainer records WAV
  captures of their own timer: off, idle, hands-on/ready/release, a full solve
  with stop and reset, and a long (> 1 minute) solve. Each is documented in
  `cubeccino-stackmat/tests/fixtures/README.md`. Every **(unverified)** item
  in `STACKMAT_PROTOCOL.md` is confirmed or corrected from them before any
  decoder code is written.
- **Decoder API** (`cubeccino-stackmat`): `Decoder::new(sample_rate_hz)`,
  `Decoder::push(&mut self, samples: &[f32]) -> impl Iterator<Item =
  DecoderEvent>`, with `DecoderEvent { Packet(Packet), SignalLost,
  SignalQuality(..) }`, `Packet { status: Status, time: StackmatTime,
  resolution: Resolution }`. Chunk-size independence is a tested property.
- **Signal pipeline**: adaptive normalisation (gain), edge detection with
  hysteresis, fractional bit-clock recovery, UART framing against the learned
  idle level, packet assembly and checksum. Each stage is its own module with
  its own tests.
- **Web backend**: `AudioWorklet` processor (a small JS asset) posting
  `Float32Array` blocks to Rust; constraints and secure-context handling per
  the `cubeccino-stackmat-protocol` skill. Device choice through
  `enumerateDevices`.
- **Native backend**: cpal input stream, mono downmix, bounded channel to a
  decoder task; device listing for the picker. Desktop feature only.
- **App adapter**: maps StackMat status transitions to `cubeccino-timer`
  inputs; the timer gains an external-time mode in which `SolveFinished`
  carries the StackMat's final time rather than a host-measured one. New
  `TimingSource::Stackmat` solves record the packet `Resolution`. This is
  cleanup entry 3.C4 in `PLAN_VERSION_010.md`, scheduled to Task 12.
- **Inspection with a StackMat**: the app's inspection countdown starts with
  a key press or tap and ends when the StackMat reports running; penalties as
  in v0.1.0.

## Open questions (decide at activation)

- Which timer generation(s) the maintainer owns (affects 9- vs 10-byte
  packets in fixtures).
- Whether to show a live oscilloscope/bit view in a diagnostics panel
  (useful for support, costs a canvas component).
- Whether the decoder runs inside the worklet (Rust compiled into the
  worklet scope) or on the main thread with blocks posted from a JS worklet.
