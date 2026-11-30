// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The scramble preview: the cube as an unfolded net, drawn as SVG.
//!
//! [`net_stickers`] places every sticker on the net as plain data, and
//! [`ScramblePreview`] draws them. The stickers' colours are semantic tokens
//! (`--color-sticker-*` in `styles/main.css`), so they follow the flavour.

use cubeccino_scramble::{Color, CubeState, Face};
use dioxus::prelude::*;

use super::ScrambleHandle;

/// Where each face sits on the net, in whole faces from the top left.
///
/// The standard net: `U` above `F`; the row `L F R B`; `D` below `F`. The
/// orientation of each face's stickers is the one documented on
/// [`CubeState::face`], which is the orientation of this net.
const NET_LAYOUT: [(Face, u16, u16); 6] = [
    (Face::U, 1, 0),
    (Face::L, 0, 1),
    (Face::F, 1, 1),
    (Face::R, 2, 1),
    (Face::B, 3, 1),
    (Face::D, 1, 2),
];

/// The width of the net in faces.
const NET_FACES_WIDE: u16 = 4;

/// The height of the net in faces.
const NET_FACES_HIGH: u16 = 3;

/// The gap, in sticker units, between a sticker's edge and its neighbour's,
/// so the edge stroke has room and the stickers read as separate.
const STICKER_GAP: &str = "0.08";

/// One sticker on the net.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetSticker {
    /// The column, in stickers from the left of the net.
    pub x: u16,
    /// The row, in stickers from the top of the net.
    pub y: u16,
    /// The sticker's colour.
    pub color: Color,
}

/// The width and height of the net of `state`, in stickers: four faces by
/// three.
#[must_use]
pub fn net_size(state: &CubeState) -> (u16, u16) {
    let layers = u16::from(state.layers());
    (NET_FACES_WIDE * layers, NET_FACES_HIGH * layers)
}

/// Every sticker of `state` with its place on the net.
#[must_use]
pub fn net_stickers(state: &CubeState) -> Vec<NetSticker> {
    let layers = u16::from(state.layers());
    let mut stickers = Vec::with_capacity(usize::from(layers * layers) * NET_LAYOUT.len());
    for (face, face_x, face_y) in NET_LAYOUT {
        let rows = state.face(face).chunks(usize::from(layers));
        for (row, cells) in (0..layers).zip(rows) {
            for (column, &color) in (0..layers).zip(cells) {
                stickers.push(NetSticker {
                    x: face_x * layers + column,
                    y: face_y * layers + row,
                    color,
                });
            }
        }
    }
    stickers
}

/// The Tailwind fill class for a sticker colour.
///
/// Each class is written out in full so Tailwind's source scanner emits it.
#[must_use]
pub const fn sticker_class(color: Color) -> &'static str {
    match color {
        Color::White => "fill-sticker-white",
        Color::Yellow => "fill-sticker-yellow",
        Color::Green => "fill-sticker-green",
        Color::Blue => "fill-sticker-blue",
        Color::Red => "fill-sticker-red",
        Color::Orange => "fill-sticker-orange",
    }
}

/// The unfolded net of the current scramble's cube.
///
/// It only reads the preview cube stored with the scramble: nothing is
/// recomputed per render. Before the first scramble it draws nothing.
///
/// It reads the [`ScrambleHandle`] that the app provides.
#[component]
pub fn ScramblePreview() -> Element {
    let scramble = use_context::<ScrambleHandle>();
    let Some(current) = scramble.current() else {
        return rsx! {};
    };
    let state = current.preview();
    let (width, height) = net_size(state);
    let stickers = net_stickers(state);
    rsx! {
        svg {
            class: "w-full max-w-sm",
            view_box: "0 0 {width} {height}",
            role: "img",
            "aria-label": "Scramble preview",
            for sticker in stickers {
                rect {
                    key: "{sticker.x}-{sticker.y}",
                    class: "{sticker_class(sticker.color)} stroke-sticker-edge",
                    x: "{sticker.x}",
                    y: "{sticker.y}",
                    width: "1",
                    height: "1",
                    rx: STICKER_GAP,
                    stroke_width: STICKER_GAP,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use cubeccino_core::Puzzle;
    use cubeccino_scramble::{Algorithm, Scramble};

    use super::*;
    use crate::scramble::{CurrentScramble, draw_scramble};

    fn algorithm(text: &str) -> Algorithm {
        text.parse().unwrap()
    }

    /// A solved cube of `puzzle` with `moves` applied.
    fn cube_after(puzzle: Puzzle, moves: &str) -> CubeState {
        let mut cube = CubeState::for_puzzle(puzzle);
        cube.apply_all(&algorithm(moves)).unwrap();
        cube
    }

    fn colours_in(
        stickers: &[NetSticker],
        columns: std::ops::Range<u16>,
        rows: std::ops::Range<u16>,
    ) -> Vec<Color> {
        stickers
            .iter()
            .filter(|sticker| columns.contains(&sticker.x) && rows.contains(&sticker.y))
            .map(|sticker| sticker.color)
            .collect()
    }

    #[test]
    fn the_net_is_four_faces_wide_and_three_high_for_every_size() {
        for puzzle in Puzzle::ALL {
            let layers = u16::from(puzzle.layers());
            let cube = CubeState::for_puzzle(puzzle);
            assert_eq!(net_size(&cube), (4 * layers, 3 * layers), "{puzzle:?}");
            let stickers = net_stickers(&cube);
            assert_eq!(
                stickers.len(),
                usize::from(6 * layers * layers),
                "{puzzle:?}"
            );
            let (width, height) = net_size(&cube);
            assert!(
                stickers
                    .iter()
                    .all(|sticker| sticker.x < width && sticker.y < height),
                "{puzzle:?} stickers stay inside the net"
            );
        }
    }

    #[test]
    fn no_two_stickers_share_a_place_on_the_net() {
        for puzzle in Puzzle::ALL {
            let stickers = net_stickers(&CubeState::for_puzzle(puzzle));
            let mut places: Vec<(u16, u16)> = stickers
                .iter()
                .map(|sticker| (sticker.x, sticker.y))
                .collect();
            places.sort_unstable();
            places.dedup();
            assert_eq!(places.len(), stickers.len(), "{puzzle:?}");
        }
    }

    #[test]
    fn a_solved_net_has_each_colour_in_its_standard_place() {
        let cube = CubeState::for_puzzle(Puzzle::Cube3x3);
        let stickers = net_stickers(&cube);
        let expected = [
            (3..6, 0..3, Color::White),
            (0..3, 3..6, Color::Orange),
            (3..6, 3..6, Color::Green),
            (6..9, 3..6, Color::Red),
            (9..12, 3..6, Color::Blue),
            (3..6, 6..9, Color::Yellow),
        ];
        for (columns, rows, colour) in expected {
            let placed = colours_in(&stickers, columns.clone(), rows.clone());
            assert_eq!(placed.len(), 9);
            assert!(
                placed.iter().all(|&placed| placed == colour),
                "{columns:?} x {rows:?} should be {colour:?}"
            );
        }
    }

    /// After `R`, the right column of each face on the net holds the colour
    /// that the turn carried there: `F` to `U`, `D` to `F`, `U` to `B` (its
    /// left column, since `B` is seen from behind) and `B` to `D`.
    #[test]
    fn an_r_turn_lands_on_the_right_columns_of_the_net_for_every_size() {
        for puzzle in Puzzle::ALL {
            let layers = u16::from(puzzle.layers());
            let n = layers;
            let stickers = net_stickers(&cube_after(puzzle, "R"));
            let column = |x: u16, rows: std::ops::Range<u16>| colours_in(&stickers, x..x + 1, rows);
            let all = |colours: Vec<Color>, colour: Color| {
                colours.len() == usize::from(n) && colours.iter().all(|&c| c == colour)
            };
            assert!(
                all(column(2 * n - 1, 0..n), Color::Green),
                "{puzzle:?}: right column of U"
            );
            assert!(
                all(column(2 * n - 1, n..2 * n), Color::Yellow),
                "{puzzle:?}: right column of F"
            );
            assert!(
                all(column(3 * n, n..2 * n), Color::White),
                "{puzzle:?}: left column of B"
            );
            assert!(
                all(column(2 * n - 1, 2 * n..3 * n), Color::Blue),
                "{puzzle:?}: right column of D"
            );
            // The turned face itself keeps its colour.
            assert!(
                colours_in(&stickers, 2 * n..3 * n, n..2 * n)
                    .iter()
                    .all(|&c| c == Color::Red),
                "{puzzle:?}: R face"
            );
        }
    }

    #[test]
    fn every_colour_has_its_own_fill_class() {
        let classes = [
            (Color::White, "fill-sticker-white"),
            (Color::Yellow, "fill-sticker-yellow"),
            (Color::Green, "fill-sticker-green"),
            (Color::Blue, "fill-sticker-blue"),
            (Color::Red, "fill-sticker-red"),
            (Color::Orange, "fill-sticker-orange"),
        ];
        assert_eq!(classes.len(), Color::ALL.len());
        for (colour, class) in classes {
            assert_eq!(sticker_class(colour), class);
        }
    }

    fn render_preview(current: Option<CurrentScramble>) -> String {
        #[component]
        fn Harness() -> Element {
            let puzzle = use_signal(|| Puzzle::Cube3x3);
            let initial = use_context::<Option<CurrentScramble>>();
            let current = use_signal(move || initial);
            use_context_provider(|| ScrambleHandle { puzzle, current });
            rsx! { ScramblePreview {} }
        }
        let mut dom = VirtualDom::new(Harness).with_root_context(current);
        format!("{:?}", dom.rebuild_to_vec())
    }

    /// A scramble whose preview is a solved cube, so the render shows the
    /// solved colours.
    fn solved_3x3() -> CurrentScramble {
        let scramble = Scramble::new(Puzzle::Cube3x3, algorithm("R R'")).unwrap();
        let text = scramble.to_text().unwrap();
        CurrentScramble {
            scramble,
            text,
            preview: CubeState::for_puzzle(Puzzle::Cube3x3),
        }
    }

    #[test]
    fn the_rendered_preview_of_a_solved_3x3_has_54_stickers_nine_in_each_of_six_colours() {
        let drawn = render_preview(Some(solved_3x3()));
        for colour in Color::ALL {
            let class = sticker_class(colour);
            assert_eq!(
                drawn.matches(class).count(),
                9,
                "nine {colour:?} stickers carry {class}"
            );
        }
        assert_eq!(
            drawn.matches("stroke-sticker-edge").count(),
            54,
            "every sticker is outlined with the edge token"
        );
        assert_eq!(drawn.matches("fill-sticker-").count(), 54);
    }

    #[test]
    fn the_rendered_preview_has_a_viewbox_of_the_net() {
        let drawn = render_preview(Some(solved_3x3()));
        assert!(drawn.contains("0 0 12 9"));
    }

    /// Static attributes sit in the element's template, which a mutation list
    /// does not print, so the text alternative is checked in the source.
    #[test]
    fn the_preview_is_an_image_with_a_text_alternative() {
        let production = include_str!("preview.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        assert!(production.contains("role: \"img\""));
        assert!(production.contains("\"aria-label\": \"Scramble preview\""));
    }

    #[test]
    fn nothing_is_drawn_before_the_first_scramble() {
        let drawn = render_preview(None);
        assert!(!drawn.contains("fill-sticker-"));
    }

    #[test]
    fn a_drawn_scramble_renders_a_sticker_for_every_facelet() {
        for puzzle in [Puzzle::Cube2x2, Puzzle::Cube7x7] {
            let mut rng = rand::make_rng::<rand_chacha::ChaCha8Rng>();
            let drawn = render_preview(Some(draw_scramble(puzzle, &mut rng).unwrap()));
            let layers = usize::from(puzzle.layers());
            assert_eq!(
                drawn.matches("fill-sticker-").count(),
                6 * layers * layers,
                "{puzzle:?}"
            );
        }
    }

    /// The preview cube is computed when a scramble is drawn and only read by
    /// the components, so rendering never replays a scramble's moves.
    ///
    /// This is a check of the source: the function that would replay the moves
    /// is in another crate, so a test cannot count its calls without a seam
    /// there, and the guard is that the components never mention it.
    #[test]
    fn the_components_read_the_stored_preview_and_never_compute_one() {
        let sources = [
            ("preview.rs", include_str!("preview.rs")),
            ("bar.rs", include_str!("bar.rs")),
        ];
        for (name, source) in sources {
            let production = source.split("#[cfg(test)]").next().unwrap_or(source);
            assert!(
                !production.replace(".preview()", "").contains("preview("),
                "{name} calls a function named preview"
            );
            assert!(
                !production.contains("CubeState::scrambled")
                    && !production.contains("apply_all")
                    && !production.contains("cubeccino_scramble::preview"),
                "{name} replays a scramble"
            );
        }
    }
}
