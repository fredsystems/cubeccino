---
name: cubeccino-stackmat-protocol
description: Use ONLY in the cubeccino repository when working on cubeccino-stackmat (the decoder core, the cpal or Web Audio capture backends), StackMat test fixtures, or the app's StackMat device picker and signal display. Codifies that Documents/STACKMAT_PROTOCOL.md is the protocol authority, the clean-room rule for GPL implementations, fixture-driven testing from real captures, and the browser capture constraints (secure context, processing disabled, AudioWorklet).
---

# Cubeccino: StackMat protocol work

## The authority

`Documents/STACKMAT_PROTOCOL.md` is the single source of truth for the signal
format: line coding, framing, packet layout, status characters, checksum,
generation differences and the "timer off" condition. Implement from that
document. If the code needs a fact the document does not state, stop: find
it, add it to the document with its source, then implement.

## Clean room

The best-known implementations (csTimer, among others) are GPL-licensed.
Cubeccino is MIT. You may **read** them to learn protocol facts, and record
those facts in prose in `STACKMAT_PROTOCOL.md`. You may **not** copy, port
or translate their code, constants tables or structure. Write the decoder
from the protocol description.

## Layering

- **Decoder core** (`cubeccino-stackmat`, always compiled): `f32` samples at
  a known sample rate in, decoded packets and signal-quality metrics out.
  Pure, allocation-bounded, no I/O, no clock. Its state persists across
  calls, so samples may arrive in arbitrary chunk sizes; a test proves the
  output is identical however a capture is chunked.
- **Native backend** (`native` feature): cpal input stream to the decoder.
  The decoder runs off the audio callback thread; the callback only copies
  samples into a bounded channel and never blocks or allocates.
- **Web backend** (`web` feature): `getUserMedia` to an `AudioWorkletNode`
  that posts sample blocks to the decoder. `ScriptProcessorNode` is
  deprecated; do not use it.

## Browser capture constraints

- `getUserMedia` only works in a secure context (HTTPS or `localhost`).
  The UI must explain this when it fails, not show a generic error.
- Request audio with `echoCancellation`, `noiseSuppression` and
  `autoGainControl` all set to `false`. Browser speech processing destroys
  the square-wave signal.
- An `AudioContext` starts suspended until a user gesture; start capture from
  a click handler.
- The sample rate is whatever the context reports (usually 48 kHz). Never
  assume 44.1 kHz.

## Testing

- **Fixtures are real captures**: WAV files recorded from the maintainer's
  timer, kept in `cubeccino-stackmat/tests/fixtures/` with a `README.md`
  that lists each file's timer model, sample rate, recording device and the
  exact displayed time sequence it contains. A decoder test asserts the
  packet sequence decoded from each fixture.
- **Synthetic signals** generated in tests (a packet encoder used only from
  `#[cfg(test)]`) cover what captures cannot: polarity inversion, sample
  rate variation, noise, dropouts and malformed checksums.
- A fixture is never edited or trimmed after it is committed; add a new one
  instead.

## When to stop and ask

- A capture decodes differently from what the timer displayed.
- A timer model or generation not covered by `STACKMAT_PROTOCOL.md`.
- The decoder needs a heuristic threshold that no fixture exercises. Ask for
  a capture before tuning it.
