---
name: cubeccino-numeric-conversions
description: Use ONLY in the cubeccino repository when writing or reviewing Rust code that converts between numeric types (usize, u32, i64, f32, f64, ...) -- especially sample-count and duration arithmetic in the StackMat decoder, millisecond durations in the timer and statistics, and chart scaling in the app. Codifies the "no raw `as` casts in production for numeric conversions" rule and mandates the `conv2` crate.
---

# Cubeccino: numeric conversions use `conv2`

Raw `as` casts are **forbidden for numeric conversions in production code**.
`as` silently truncates, wraps and changes sign. In this codebase that means
a wrong solve time, a corrupted average, or a decoder that miscounts samples
per bit -- all silent.

The workspace lints already deny `cast_possible_truncation`,
`cast_sign_loss` and `cast_possible_wrap`. Use `conv2` (add it to the
workspace dependencies in the first change that needs it):

- **`ValueFrom` / `ValueInto`** for conversions that are exact but may fail
  (`usize -> u32`, `i64 -> u64`). Handle the `Err` as a typed domain error.
- **`ApproxFrom` / `ApproxInto`** with an explicit rounding strategy for
  float conversions (`f64 -> u32` samples per bit, `u64 -> f64` for a chart
  axis).
- **`ConvUtil::value_as` / `approx_as`** when chaining reads better.

## Domain guidance

- Durations are integer milliseconds in a newtype from `cubeccino-core`. Do
  arithmetic in that type; convert to `f64` only for presentation (charts,
  standard deviation) and back only through `approx_as` with a named rounding
  mode.
- Averages divide integer totals; the rounding mode is a WCA-rule decision
  (see `cubeccino-wca-rules`), so it lives in one function, not at each call
  site.
- In the StackMat decoder, operate in the type the hot loop needs from the
  start (for example keep sample counters in `f32` or `u32` throughout)
  rather than converting per sample.

## When `as` is still OK

- Casts the type system guarantees lossless (`u8 -> u32`, `u16 -> u64`).
- Test, bench and `xtask` code.

## Example

```rust
use conv2::ValueInto;

// Wrong (production):
let index = sample_count as u32;

// Right (production):
let index: u32 = sample_count
    .value_into()
    .map_err(|_| DecodeError::SampleCountOverflow(sample_count))?;
```

## When to stop and ask

- A conversion's failure case is genuinely unreachable. Restructure so the
  type system expresses that (clamp at construction) instead of unwrapping.
- A benchmarked hot path is slower with `conv2` than with `as`. Do not bypass;
  report the numbers.
