// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Best average over a long history: the sliding-window pass behind personal
//! bests and rolling charts.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use cubeccino_core::{SolveResult, SolveTime};
use cubeccino_stats::{Window, best_average};

const RESULTS: usize = 10_000;

/// A fixed-seed xorshift generator, so every run measures the same input.
struct XorShift(u64);

impl XorShift {
    const fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// Times between 5.000 and 60.000 seconds, about 2% DNFs.
fn results() -> Vec<SolveResult> {
    let mut rng = XorShift(0x9E37_79B9_7F4A_7C15);
    (0..RESULTS)
        .map(|_| {
            let draw = rng.next();
            if draw % 100 < 2 {
                SolveResult::Dnf
            } else {
                let millis = 5_000 + u32::try_from((draw >> 8) % 55_001).unwrap_or_default();
                SolveTime::from_millis(millis).map_or(SolveResult::Dnf, SolveResult::Time)
            }
        })
        .collect()
}

fn bench_best_average(c: &mut Criterion) {
    let results = results();
    c.bench_function("best_average_10000_ao100", |b| {
        b.iter(|| best_average(black_box(&results), black_box(Window::AverageOf(100))));
    });
}

criterion_group!(benches, bench_best_average);
criterion_main!(benches);
