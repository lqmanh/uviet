# Icons

UViet's mark is a handwritten **ư**, one of the most distinctly Vietnamese letter, with its horn as the accent. `uviet-mark.svg` is the only master. Everything else is generated from it.

## Source

The glyph is ư from [Charm](https://github.com/google/fonts/tree/main/ofl/charm) Bold by Cadson Demak (SIL Open Font License 1.1, which permits logo use). It's widened 10% by shifting the right side, so stroke weights stay intact, and the horn is split out as its own shape so it can take its own color.

## Rules

- The horn is drawn under the letter, so the stroke cuts off its root.
- Flat shapes only: Liquid Glass adds highlights and depth itself.
- The glyph is centered between its full bounds and the letter's bounds, because the horn alone would otherwise pull the letter off-center.
- Menu icons are template images (black on transparent, with `TISIconIsTemplate` set) so macOS can tint them. Their hairlines are thickened to hold up at 16 pt. Vietnamese is the app icon's tile with the glyph knocked out, and English is the letter without the horn in an outlined tile.

## Palette

| Use   | Background      | Letter        | Horn                |
| ----- | --------------- | ------------- | ------------------- |
| Light | cream `#f4f3ef` | ink `#1f2024` | vermilion `#e34234` |
| Dark  | ink             | cream         | vermilion           |

## Export

Edit only `uviet-mark.svg`, then run `cargo xtask icons` and commit the outputs, so builds don't need the export tools. `uviet.svg` and `uviet-dark.svg` are the tile without margin, for the app and docs. Only the bundle's `.icns` sits on Apple's icon grid, and it's an `.icns` because the layered format needs Xcode.
