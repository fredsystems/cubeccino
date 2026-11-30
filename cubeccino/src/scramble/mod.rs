// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The current scramble: drawing it, keeping it, and showing it.
//!
//! [`draw_scramble`] makes a scramble together with its text and the cube it
//! leaves behind, once. [`use_scramble`] keeps the current one in a signal and
//! draws a new one on demand and whenever the active puzzle changes.
//! [`bar::ScrambleBar`] shows the text and [`preview::ScramblePreview`] draws
//! the cube.

pub mod bar;
pub mod preview;

use cubeccino_core::{Puzzle, ScrambleText};
use cubeccino_scramble::{CubeState, Scramble, ScrambleError, ScrambleKind, generate, preview};
use dioxus::logger::tracing::warn;
use dioxus::prelude::{ReadableExt, Signal, WritableExt, use_effect, use_signal};
use rand::Rng;

/// A scramble with everything shown about it, computed once when it is drawn.
///
/// The text and the preview cube are built here and stored with the scramble,
/// so a component that renders them only reads. Replaying the moves onto a
/// cube costs hundreds of microseconds on a 7x7, which is fine once per
/// scramble and far too slow on every render.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentScramble {
    scramble: Scramble,
    text: ScrambleText,
    preview: CubeState,
}

impl CurrentScramble {
    /// The scramble as validated text in WCA notation.
    #[must_use]
    pub const fn text(&self) -> &ScrambleText {
        &self.text
    }

    /// The cube the scramble leaves behind.
    #[must_use]
    pub const fn preview(&self) -> &CubeState {
        &self.preview
    }

    /// The puzzle the scramble is for.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "TODO(task-07): read when the finished solve is recorded with its puzzle"
        )
    )]
    #[must_use]
    pub const fn puzzle(&self) -> Puzzle {
        self.scramble.puzzle()
    }
}

/// Draws a scramble for `puzzle`, with its text and preview.
///
/// A random-state scramble is used when the puzzle has one, and a random-move
/// scramble otherwise. Only an unsupported kind falls back: any other failure
/// is returned, since the next kind would not cure it.
///
/// # Errors
///
/// Returns [`ScrambleError::Text`] if the scramble's text is rejected, and any
/// error [`generate`] returns other than [`ScrambleError::Unsupported`].
pub fn draw_scramble<R: Rng + ?Sized>(
    puzzle: Puzzle,
    rng: &mut R,
) -> Result<CurrentScramble, ScrambleError> {
    let scramble = match generate(puzzle, ScrambleKind::RandomState, rng) {
        Ok(scramble) => scramble,
        Err(ScrambleError::Unsupported { .. }) => generate(puzzle, ScrambleKind::RandomMove, rng)?,
        Err(other) => return Err(other),
    };
    let text = scramble.to_text()?;
    let preview = preview(&scramble);
    Ok(CurrentScramble {
        scramble,
        text,
        preview,
    })
}

/// The puzzle being timed, shared through context.
///
/// The header's puzzle selector will write it; until then it stays 3x3.
#[derive(Clone, Copy)]
pub struct ActivePuzzle(pub Signal<Puzzle>);

impl ActivePuzzle {
    /// The active puzzle. Subscribes the caller.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "TODO(task-07): read when the finished solve is recorded with its puzzle"
        )
    )]
    #[must_use]
    pub fn get(self) -> Puzzle {
        *self.0.read()
    }
}

/// The current scramble, shared through context.
#[derive(Clone, Copy)]
pub struct ScrambleHandle {
    puzzle: Signal<Puzzle>,
    current: Signal<Option<CurrentScramble>>,
}

impl ScrambleHandle {
    /// The current scramble, `None` until the first one is drawn. Subscribes
    /// the caller.
    ///
    /// Cloning copies the stored data; nothing is recomputed.
    #[must_use]
    pub fn current(self) -> Option<CurrentScramble> {
        self.current.read().clone()
    }

    /// Draws a new scramble for the active puzzle, replacing the current one.
    ///
    /// A failure is logged and the previous scramble stays.
    pub fn regenerate(self) {
        self.draw_for(*self.puzzle.peek());
    }

    /// Draws a scramble for `puzzle` with the OS-seeded generator.
    fn draw_for(mut self, puzzle: Puzzle) {
        match draw_scramble(puzzle, &mut rand::rng()) {
            Ok(drawn) => self.current.set(Some(drawn)),
            Err(error) => warn!("could not draw a scramble for {puzzle:?}: {error}"),
        }
    }
}

/// Keeps a current scramble for the puzzle in `puzzle`.
///
/// One is drawn at start and another whenever the puzzle changes. The effect
/// reads only the puzzle, so a new scramble from [`ScrambleHandle::regenerate`]
/// does not trigger another draw.
pub fn use_scramble(puzzle: Signal<Puzzle>) -> ScrambleHandle {
    let current = use_signal(|| None);
    let handle = ScrambleHandle { puzzle, current };
    use_effect(move || handle.draw_for(puzzle()));
    handle
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use cubeccino_scramble::ScrambleKind;
    use dioxus::prelude::*;
    use rand::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    use super::*;

    fn rng(seed: u64) -> ChaCha8Rng {
        ChaCha8Rng::seed_from_u64(seed)
    }

    #[test]
    fn random_state_is_unsupported_for_every_puzzle_so_drawing_falls_back_to_random_move() {
        for puzzle in Puzzle::ALL {
            let mut state_rng = rng(7);
            assert!(
                matches!(
                    generate(puzzle, ScrambleKind::RandomState, &mut state_rng),
                    Err(ScrambleError::Unsupported { .. })
                ),
                "{puzzle:?}"
            );

            let drawn = draw_scramble(puzzle, &mut rng(7)).unwrap();
            let expected = generate(puzzle, ScrambleKind::RandomMove, &mut rng(7)).unwrap();
            assert_eq!(drawn.scramble, expected, "{puzzle:?}");
        }
    }

    #[test]
    fn the_text_and_preview_belong_to_the_drawn_scramble() {
        for puzzle in Puzzle::ALL {
            let drawn = draw_scramble(puzzle, &mut rng(11)).unwrap();
            assert_eq!(drawn.puzzle(), puzzle);
            assert_eq!(
                drawn.text(),
                &drawn.scramble.to_text().unwrap(),
                "{puzzle:?}"
            );
            assert_eq!(drawn.preview(), &preview(&drawn.scramble), "{puzzle:?}");
            assert_eq!(
                drawn.preview().layers(),
                puzzle.layers(),
                "{puzzle:?} preview size"
            );
        }
    }

    #[test]
    fn the_same_seed_draws_the_same_scramble_and_another_seed_a_different_one() {
        let first = draw_scramble(Puzzle::Cube3x3, &mut rng(1)).unwrap();
        let again = draw_scramble(Puzzle::Cube3x3, &mut rng(1)).unwrap();
        let other = draw_scramble(Puzzle::Cube3x3, &mut rng(2)).unwrap();
        assert_eq!(first, again);
        assert_ne!(first.text(), other.text());
    }

    /// The puzzle signal and the scramble handle of a harness.
    type Signals = (Signal<Puzzle>, ScrambleHandle);

    /// Hands the harness's signals back to the test.
    #[derive(Clone, Default)]
    struct Probe(Rc<Cell<Option<Signals>>>);

    #[component]
    fn Harness() -> Element {
        let puzzle = use_signal(|| Puzzle::Cube3x3);
        let scramble = use_scramble(puzzle);
        use_context::<Probe>().0.set(Some((puzzle, scramble)));
        rsx! {}
    }

    fn settle(dom: &mut VirtualDom) {
        for _ in 0..8 {
            dom.render_immediate_to_vec();
        }
    }

    #[test]
    fn the_hook_draws_at_start_and_again_when_the_puzzle_changes() {
        let probe = Probe::default();
        let mut dom = VirtualDom::new(Harness).with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let (mut puzzle, handle) = probe.0.get().unwrap();

        let first = dom.in_runtime(|| handle.current()).expect("drawn at start");
        assert_eq!(first.puzzle(), Puzzle::Cube3x3);

        dom.in_runtime(|| puzzle.set(Puzzle::Cube2x2));
        settle(&mut dom);
        let second = dom.in_runtime(|| handle.current()).unwrap();
        assert_eq!(second.puzzle(), Puzzle::Cube2x2);
    }

    #[test]
    fn the_active_puzzle_reads_the_signal_it_wraps() {
        let probe = Probe::default();
        let mut dom = VirtualDom::new(Harness).with_root_context(probe.clone());
        dom.rebuild_in_place();
        let (mut puzzle, _) = probe.0.get().unwrap();
        let active = ActivePuzzle(puzzle);

        assert_eq!(dom.in_runtime(|| active.get()), Puzzle::Cube3x3);
        dom.in_runtime(|| puzzle.set(Puzzle::Cube5x5));
        assert_eq!(dom.in_runtime(|| active.get()), Puzzle::Cube5x5);
    }

    #[test]
    fn regenerating_keeps_the_active_puzzle() {
        let probe = Probe::default();
        let mut dom = VirtualDom::new(Harness).with_root_context(probe.clone());
        dom.rebuild_in_place();
        settle(&mut dom);
        let (_, handle) = probe.0.get().unwrap();

        dom.in_runtime(|| handle.regenerate());
        settle(&mut dom);
        let after = dom.in_runtime(|| handle.current()).unwrap();
        assert_eq!(after.puzzle(), Puzzle::Cube3x3);
    }
}
