# Bundled fonts

Cubeccino bundles two typefaces so the interface and the timer digits look the
same on every platform. Both are licensed under the SIL Open Font License,
Version 1.1 (OFL-1.1), **not** the repository's MIT licence. Each is committed
exactly as upstream published it: no subsetting, renaming, re-compression or
format conversion, so neither is a Modified Version under the licence. The
licence file for each font sits beside it and is shipped in every bundle,
as OFL clause 2 requires.

The names Inter and JetBrains Mono are trademarks of their owners. They are
used only to identify the fonts and are not used to promote the app (OFL
clause 4).

## Files

| File                      | Contents                                                                |
| ------------------------- | ----------------------------------------------------------------------- |
| `InterVariable.woff2`     | Inter, upright variable font, `wght` 100-900                            |
| `LICENSE.txt`             | Inter's licence: OFL-1.1, "The Inter Project Authors"                   |
| `JetBrainsMono[wght].ttf` | JetBrains Mono, upright variable font, `wght` 100-800                   |
| `OFL.txt`                 | JetBrains Mono's licence: OFL-1.1, "The JetBrains Mono Project Authors" |

JetBrains Mono ships as TTF because upstream publishes no variable woff2 (its
release archive has the variable font as TTF only, and its woff2 files are
static single-weight instances). Converting the format would create a
Modified Version under the OFL.

The `wght` ranges were read from `fc-scan` (fontconfig weights 0 to 210 for
Inter and 0 to 205 for JetBrains Mono, which are CSS 100 to 900 and 100 to
800 respectively).

## Provenance

### Inter

- Release tag: `v4.1`
- Archive: <https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip>
- Archive SHA-256: `9883fdd4a49d4fb66bd8177ba6625ef9a64aa45899767dde3d36aa425756b11e`

| File                  | Path inside the archive   | SHA-256                                                            |
| --------------------- | ------------------------- | ------------------------------------------------------------------ |
| `InterVariable.woff2` | `web/InterVariable.woff2` | `693b77d4f32ee9b8bfc995589b5fad5e99adf2832738661f5402f9978429a8e3` |
| `LICENSE.txt`         | `LICENSE.txt`             | `262481e844521b326f5ecd053e59b98c8b2da78c8ee1bdbb6e8174305e54935a` |

`LICENSE.txt` is byte-identical to the file at tag `v4.1` in
<https://github.com/rsms/inter>.

Name table of `InterVariable.woff2`, read with fontTools (it has an `fvar`
table, so it is variable):

- ID 0 (copyright): "Copyright 2016 The Inter Project Authors"
- ID 7 (trademark): "Inter UI and Inter is a trademark of rsms."
- ID 13 (licence description): "This Font Software is licensed under the SIL
  Open Font License, Version 1.1. ..."
- ID 14 (licence URL): `http://scripts.sil.org/OFL`

### JetBrains Mono

- Release tag: `v2.304`
- Archive: <https://github.com/JetBrains/JetBrainsMono/releases/download/v2.304/JetBrainsMono-2.304.zip>
- Archive SHA-256: `6f6376c6ed2960ea8a963cd7387ec9d76e3f629125bc33d1fdcd7eb7012f7bbf`

| File                      | Path inside the archive                  | SHA-256                                                            |
| ------------------------- | ---------------------------------------- | ------------------------------------------------------------------ |
| `JetBrainsMono[wght].ttf` | `fonts/variable/JetBrainsMono[wght].ttf` | `662a196d58f1183bf2d77428b6d5283fe3f45161ab021bea4036bc98e5cac016` |
| `OFL.txt`                 | `OFL.txt`                                | `30f0c136e3c88e422d0791acd97238870f9054a9729bc34cf2ff0d4ed8cac4ad` |

`OFL.txt` is byte-identical to the file at tag `v2.304` in
<https://github.com/JetBrains/JetBrainsMono>.

Name table of `JetBrainsMono[wght].ttf`, read with fontTools (variable):

- ID 0 (copyright): "Copyright 2020 The JetBrains Mono Project Authors
  (<https://github.com/JetBrains/JetBrainsMono>)"
- ID 7 (trademark): "JetBrains Mono is a trademark of JetBrains s.r.o."
- ID 13 (licence description): "This Font Software is licensed under the SIL
  Open Font License, Version 1.1. ..."
- ID 14 (licence URL): `https://scripts.sil.org/OFL`

Both fonts' copyright strings match the copyright lines of their licence
files, and neither declares a Reserved Font Name.

## Updating

Replace a font only with the unmodified file from a newer upstream release,
and update its tag, URLs and SHA-256 values above together with the file.
