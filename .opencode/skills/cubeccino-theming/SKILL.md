---
name: cubeccino-theming
description: Use ONLY in the cubeccino repository when writing or reviewing any UI markup, Tailwind classes, CSS, charts or SVG that sets a colour, or when touching cubeccino/styles/. Codifies catppuccin-only colours through Tailwind tokens, semantic timer-state tokens, flavour and accent switching via data attributes, the generated palette file, and the contrast and motion accessibility rules.
---

# Cubeccino: catppuccin, and only catppuccin

## Where colours come from

- `cubeccino/styles/catppuccin.css` is **generated** from the official
  catppuccin palette (`palette.json`) and defines `--ctp-*` variables for all
  four flavours plus `--ctp-accent`. Never edit it by hand; regenerate it when
  the palette version changes.
- `cubeccino/styles/main.css` maps those variables to Tailwind colours in
  `@theme` and **removes Tailwind's default palette** (`--color-*: initial`),
  so `bg-slate-800` does not exist and cannot creep in.
- The flavour is `data-flavor="latte|frappe|macchiato|mocha"` and the accent
  `data-accent="<accent>"` on `<html>`. Mocha with mauve is the default,
  matching the maintainer's desktop.

## Rules

- Every colour in markup is a catppuccin token class (`bg-base`,
  `text-subtext0`, `border-surface1`, `text-accent`). No hex, `rgb()`, named
  CSS colours or inline `style` colours anywhere in `.rs` or `.css` files
  other than the generated palette.
- Use the semantic tokens for timer state (`text-timer-holding`,
  `text-timer-ready`, `text-timer-inspecting`, ...). Add a semantic token in
  `main.css` rather than reusing a raw palette colour for a new meaning.
- Follow catppuccin's style guide for roles: `base`/`mantle`/`crust` for
  backgrounds, `surface*` for raised elements, `overlay*` for borders and
  muted UI, `text`/`subtext*` for text, the accent for primary actions and
  focus rings.
- Charts and SVG previews take colours from the same variables
  (`var(--ctp-*)`), so they follow flavour switches without re-rendering.
- Scramble preview sticker colours are the standard cube colour scheme
  (white, yellow, green, blue, red, orange), mapped to the closest catppuccin
  colours (`text`/`rosewater`, `yellow`, `green`, `blue`, `red`, `peach`) and
  defined once as semantic tokens.

## Accessibility

- Text meets WCAG 2.2 AA contrast in all four flavours. Latte is the flavour
  that usually fails; check it.
- Every interactive element has a visible focus ring in the accent colour.
- Animations respect `prefers-reduced-motion`.
- Timer state is never conveyed by colour alone: the holding/ready states
  also change a label or icon for colour-blind users.

## When to stop and ask

- A design needs a colour catppuccin does not have.
- A third-party component ships its own colours and cannot be themed through
  CSS variables.
