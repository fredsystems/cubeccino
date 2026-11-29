# StackMat Signal Protocol

This is Cubeccino's reference for the signal a SpeedStacks StackMat timer
sends over its 2.5/3.5 mm data jack. `cubeccino-stackmat` is implemented from
this document. Facts here were established from public protocol write-ups and
by reading existing open-source decoders for behaviour only (several are GPL;
no code was copied -- see the `cubeccino-stackmat-protocol` skill). Every fact
not yet confirmed against a capture from the maintainer's own timer is marked
**(unverified)**; the fixture-capture task confirms or corrects each one.

## Physical layer

- The timer drives a two-level signal on the data cable. Plugged into a sound
  card's microphone or line input, it appears as a roughly square wave whose
  amplitude and DC offset depend on the input's gain and coupling.
- Through a microphone input the signal may be **inverted** and its edges
  rounded by the input's AC coupling and filtering. A decoder must not assume
  polarity; it learns the idle level instead (below).
- A powered-off timer produces no structured signal: the input shows only
  noise. This matches the maintainer's observation (noise when off, a
  distinct signal when on).

## Line coding

- Asynchronous serial, **1200 baud**: one bit lasts `sample_rate / 1200`
  samples (40 samples at 48 kHz, 36.75 at 44.1 kHz -- not an integer, so bit
  timing must be tracked fractionally).
- Framing is UART-style 8N1: one start bit, eight data bits **least
  significant bit first**, one stop bit. **(unverified for every timer
  generation)**
- Between bytes and between packets the line rests at the **idle level**. A
  run of the same level longer than about 10 bit periods is idle; the level of
  that run defines logical 1 (mark). A start bit is the transition away from
  idle. This makes the decoder polarity-independent.
- A level held for much longer (on the order of 100 bit periods or more)
  with no structured transitions means the timer is off or disconnected.

## Packet layout

Each packet is 9 or 10 ASCII bytes:

| Offset (9 / 10 byte) | Content                | Notes                         |
| -------------------- | ---------------------- | ----------------------------- |
| 0 / 0                | Status character       | See "Status characters"       |
| 1 / 1                | Minutes digit          | `0`-`9`                       |
| 2-3 / 2-3            | Seconds, two digits    | `00`-`59`                     |
| 4-5 / 4-5            | Hundredths, two digits | Gen 2/3 timers stop here      |
| - / 6                | Thousandths digit      | Gen 4 and later only          |
| 6 / 7                | Checksum               | See "Checksum"                |
| 7-8 / 8-9            | `\n` `\r`              | Line feed, carriage return    |

- **9-byte packets** carry five digits (hundredth resolution).
- **10-byte packets** carry six digits (thousandth resolution).
- A decoder accepts both and reports the resolution it received; it never
  invents a thousandths digit for a 9-byte packet.
- The displayed time is `minutes * 60_000 + seconds * 1000 + fraction` in
  milliseconds, where the fraction is the hundredths digits times 10 (9-byte)
  or the three fractional digits (10-byte).

## Checksum

The checksum byte equals `64 + sum of the digit values` (digits as numbers,
not ASCII codes). A packet whose checksum does not match, whose status is not
a known character, or whose digit positions hold non-digits is discarded.

## Status characters

| Char  | Meaning                                                      |
| ----- | ------------------------------------------------------------ |
| `I`   | Idle / reset (display shows 0.000)                           |
| `A`   | Both hands on the pads, ready (green light): release starts  |
| `L`   | Left hand on its pad only                                    |
| `R`   | Right hand on its pad only                                   |
| `C`   | Both hands on the pads, not yet ready (red light)            |
| space | Timer running                                                |
| `S`   | Timer stopped; the time field is the final time              |

- The exact `C` versus `A` behaviour (how long both hands must rest before
  `A`) is the timer's own hold logic. **(unverified)**
- Some timer models send a different status while running, or never send
  space. A robust "running" signal combines the status with "the time field
  is increasing between packets". **(unverified per model)**

## Timing

- Packets repeat continuously while the timer is on, several per second;
  a gap of more than about 200 ms between valid packets indicates signal
  trouble. **(unverified: exact rate)**
- Because the timer measures the solve itself, the decoded `S` packet's time
  is authoritative for a StackMat solve. Host-side timestamps are used only to
  drive the live display between packets.

## Other timers (not supported yet)

- Some "MoYu" timers use a different encoding at 8000 baud carrying 24 bits
  of BCD digits. Out of scope until someone has one to capture.
- Bluetooth "smart timers" (GAN and others) do not use the audio cable at
  all; see `FUTURE_PLANS.md`.

## Capturing a fixture

From the dev shell, with the timer plugged into the microphone input and
switched on:

```bash
arecord -l                                   # find the capture device
arecord -D <device> -f S16_LE -r 48000 -c 1 -d 20 captures/gen4-idle-start-stop.wav
sox captures/gen4-idle-start-stop.wav -n stat  # sanity-check the level
```

Record the exact sequence performed and every time the timer displayed, and
add both to `cubeccino-stackmat/tests/fixtures/README.md` alongside the file.
