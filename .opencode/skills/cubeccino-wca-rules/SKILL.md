---
name: cubeccino-wca-rules
description: Use ONLY in the cubeccino repository when implementing or reviewing anything that encodes competition rules -- inspection timing and its +2 / DNF penalties, penalty arithmetic, single/mean/average computation, DNF propagation through averages, trimming, rounding or display of times. Codifies that the WCA Regulations are the authority, that rules are cited not remembered, integer-millisecond storage, and the distinction between WCA rules and community conventions.
---

# Cubeccino: WCA rules are cited, not remembered

Cubers notice immediately when an app gets an average wrong. Every
rule-bearing behaviour is implemented from the current WCA Regulations
(<https://www.worldcubeassociation.org/regulations/>), with the regulation
number in a doc comment or test name, never from memory.

## What is a WCA rule (cite the regulation)

- **Inspection**: the inspection period, the 8 s and 12 s warnings, and the
  thresholds at which a +2 or a DNF is incurred for starting late.
- **Penalties**: +2 adds two seconds to the result; DNF is a result with no
  time. A solve carries at most one penalty state.
- **Averages and means**: which results are removed (best and worst) for an
  average of 5, how DNF counts as the worst result, when an average becomes
  DNF, and mean-of-3 rules.
- **Measurement and rounding**: truncation of single results and rounding of
  averages, as currently specified.

## What is a community convention (document it as such)

- Averages of 12, 50, 100 and above, and the size of the trimmed portion
  (csTimer and others trim a percentage from each end). Pick one convention,
  write it in `cubeccino-stats` docs with a name ("5% trim each side, rounded
  up"), and test it. Do not present it as a WCA rule.
- Rolling statistics, session means, standard deviation.

## Storage and arithmetic

- Raw times are integer **milliseconds** in a newtype; never `f32`/`f64`.
  A StackMat Gen 2/3 timer only resolves hundredths; keep the resolution the
  source provided (see `STACKMAT_PROTOCOL.md`).
- Penalties are stored separately from the raw time (`Penalty::None`,
  `Penalty::PlusTwo`, `Penalty::Dnf` -- a domain enum, never a pair of
  bools), so a penalty can be changed after the fact without losing data.
- Truncation and rounding happen once, at the boundary that the regulation
  names (result vs. average), in one function each, covered by tests at the
  exact boundary values (x.xx49, x.xx50, ...).

## Tests

Every rule gets boundary tests named for the behaviour and citing the
regulation in the doc comment: e.g. an average of 5 with exactly one DNF,
with two DNFs, inspection ending exactly at each penalty threshold.

## When to stop and ask

- The current regulations text and an existing test disagree.
- A regulation is ambiguous for a non-competition context (for example,
  what inspection means for a StackMat that the user starts by hand).
- A requested statistic has no clear WCA or documented-convention definition.
