# Future Plans

Ideas with no version yet. Each is promoted into a numbered plan when it is
scheduled; until then nothing here is decomposed.

## Bluetooth smart timers

GAN Smart Timer, QiYi and similar timers expose their state over Bluetooth
Low Energy. Web Bluetooth (Chromium browsers) and `btleplug` (desktop) can
read them, and they would be the natural timer input for the mobile apps,
where StackMat is not supported. Would be a fourth timer adapter emitting the
same timer events.

## Smart cubes

Bluetooth cubes (GAN, MoYu, Giiker) report every move: automatic solve start
and stop, move counts, TPS, and step splits (cross, F2L, OLL, PLL).

## More puzzles

twsearch already generates scrambles for megaminx, pyraminx, skewb,
square-1, clock and others, and for blindfolded and one-handed events. Each
needs a preview renderer and puzzle-specific notation.

## Big cubes

Random-move scrambles for 8x8 and larger, and a preview that stays readable.

## Multi-phase timing

Split a solve into phases (for example memo and execution for blindfolded)
with one key press per phase.

## Sharing

Share a session or a PB as a link or image; optional public profiles. Needs a
trust-boundary design (cross-user data).

## Algorithm trainer

OLL/PLL case trainer with recognition drills and per-case statistics.
