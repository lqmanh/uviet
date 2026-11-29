# Icons

UViet's mark is a handwritten **ư**, the most distinctly Vietnamese letter, with its horn as the accent. `uviet.svg` is the app icon master, `uviet-mark.svg` the in-app and docs logo, and `menubar-*.svg` the input-source icons for each mode.

## Source

The glyph is ư from [Charm](https://github.com/google/fonts/tree/main/ofl/charm) Bold by Cadson Demak (SIL Open Font License 1.1, which permits logo use). It's widened 10% by shifting the right side, so stroke weights stay intact, and the horn is split out as its own shape so it can take its own color.

## Rules

- The horn is drawn under the letter, so the stroke cuts off its root.
- Flat shapes only: Liquid Glass adds highlights and depth itself.
- The glyph is centered between its full bounds and the letter's bounds, because the horn alone would otherwise pull the letter off-center.
- Menu icons are template images (black on transparent, with `TISIconIsTemplate` set) so macOS can tint them. Their hairlines are thickened to hold up at 16 pt. The English icon drops the horn.

## Palette

| Use | Background | Letter | Horn |
| --- | --- | --- | --- |
| Light | cream `#f4f3ef` | ink `#1f2024` | vermilion `#e8401f` |
| Dark | ink or darker | cream | vermilion `#ff5532` |

The two vermilions keep the horn above 3:1 contrast on each background.

## Export

Run `cargo xtask icons` after editing an SVG and commit the outputs, so builds don't need the export tools. The app icon is an `.icns` because the layered format needs Xcode.
