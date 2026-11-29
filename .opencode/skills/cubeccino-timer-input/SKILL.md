---
name: cubeccino-timer-input
description: Use ONLY in the cubeccino repository when wiring or changing how the timer is started and stopped -- spacebar handling, touch handling, StackMat adapter, hold-to-arm thresholds, inspection start, focus and key-repeat handling, or any keyboard shortcut. Codifies the single hold/release/tap interaction model, the adapter-emits-events rule, and the input-suppression rules that keep the timer from firing while typing.
---

# Cubeccino: one interaction model, three adapters

## The model

Every platform uses the same gesture, only the trigger differs:

| Platform     | Trigger                  |
| ------------ | ------------------------ |
| Web, desktop | Spacebar                 |
| Mobile       | Finger on the timer area |
| Web, desktop | StackMat timer (opt-in)  |

1. **Idle.** Press and hold the trigger.
2. **Holding.** The time display turns the "holding" colour. If released
   before the hold threshold, return to idle (no solve).
3. **Ready.** After the hold threshold the display turns the "ready" colour.
4. **Running.** Releasing the trigger starts the timer.
5. **Stopped.** Any press of the trigger (spacebar down, a tap anywhere on
   the timer area) stops the timer immediately on press, not on release.

With inspection enabled, the first press-release from idle starts the
inspection countdown, and the hold/ready/release sequence happens during
inspection. Thresholds and inspection behaviour are timer state machine
configuration, not UI constants.

A StackMat timer already implements its own hands-on/ready/running/stopped
cycle; its adapter maps the decoded status to the same timer events, and the
StackMat's own time is authoritative for the solve duration.

## Rules

- Adapters translate raw input into `cubeccino-timer` input events with a
  monotonic timestamp. They contain no timing logic and make no decisions;
  the state machine decides.
- Keyboard and touch timestamps come from `performance.now()` taken inside
  the DOM event listener, on every platform: Dioxus desktop and mobile render
  in a webview, so one monotonic source serves all three, and taking it in the
  listener keeps event-dispatch latency out of the solve time. Never use
  wall-clock time for durations.
- Stop on **keydown/touchstart**, start on **keyup/touchend**. Reacting to
  the wrong edge adds the user's release time to every solve.
- Ignore key auto-repeat (`KeyboardEvent.repeat`) for the trigger.
- The spacebar is ignored while focus is in a text input, textarea, select,
  or an open dialog; the browser's default space action (scrolling, button
  activation) is prevented only when the timer consumes the key.
- While the timer is running, every other key and pointer action is
  suppressed except the stop trigger and Escape (which stops and discards
  according to the configured behaviour).
- Touch: the whole timer area is the target, `touch-action: none` on it, and
  multi-touch counts as one press.

## Tests

The state machine is unit-tested in `cubeccino-timer` with synthetic event
sequences, including releases just before and after the hold threshold,
key repeat, and stop-on-press timing. Adapter tests assert the mapping from
raw events to timer events only.

## When to stop and ask

- A requested behaviour needs a second interaction model (for example
  "start on press"). That is a timer configuration option to design, not an
  adapter tweak.
- An adapter needs to know the timer's state to decide what to emit.
