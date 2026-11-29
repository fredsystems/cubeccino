// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Benchmarks for scramble generation and the scramble preview.
//!
//! Each benchmark owns one seeded generator, created outside the measured
//! loop: every iteration draws fresh randomness, and a run is reproducible.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use cubeccino_core::Puzzle;
use cubeccino_scramble::{ScrambleKind, generate, preview, random_move_scramble};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

const SEED: u64 = 20_261_129;

/// `generate` for every puzzle and kind.
///
/// The random-state kind is not implemented yet, so its benchmarks measure
/// the error path. They exist so the full matrix has a baseline once it is.
fn bench_generate(c: &mut Criterion) {
    let mut group = c.benchmark_group("generate");
    for (name, kind) in [
        ("random_move", ScrambleKind::RandomMove),
        ("random_state", ScrambleKind::RandomState),
    ] {
        for puzzle in Puzzle::ALL {
            group.bench_with_input(
                BenchmarkId::new(name, puzzle.display_name()),
                &puzzle,
                |b, &puzzle| {
                    let mut rng = ChaCha8Rng::seed_from_u64(SEED);
                    b.iter(|| black_box(generate(puzzle, kind, &mut rng)));
                },
            );
        }
    }
    group.finish();
}

/// `preview` of a fixed 7x7 scramble, the largest cube and longest scramble.
fn bench_preview(c: &mut Criterion) {
    let mut rng = ChaCha8Rng::seed_from_u64(SEED);
    let scramble = random_move_scramble(Puzzle::Cube7x7, &mut rng);
    c.bench_function("preview/7x7", |b| {
        b.iter(|| black_box(preview(black_box(&scramble))));
    });
}

criterion_group!(benches, bench_generate, bench_preview);
criterion_main!(benches);
