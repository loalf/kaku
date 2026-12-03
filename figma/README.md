# kaku import for Figma

A Figma plugin that turns `.kaku` drawings (and `.penpot` files) into
editable Figma layers.

Figma's `.fig` format is private and changes without notice, so kaku doesn't
write it. `kaku figma` writes a JSON document instead, and this plugin uses
Figma's plugin API to build the layers from it.

```sh
kaku figma drawing.kaku                 # writes drawing.figma.json
kaku figma design.penpot -o design.json # .penpot files work too
```

## Install

The plugin isn't published in the Figma Community yet, so it runs as a
development plugin in the Figma desktop app. Download `kaku-figma.zip` from
the [latest release](https://github.com/loalf/kaku/releases/latest) and unzip
it, or build it from this repository:

```sh
cd figma
npm install
npm run build
```

Then, in Figma: **Plugins → Development → Import plugin from manifest…** and
pick `manifest.json` (in the unzipped `kaku-figma` folder, or `figma/`). Run
it from **Plugins → Development → kaku import**, and drop a `.figma.json`
file on its panel. Use the plugin of the same release as your `kaku`: it
reads the JSON that version writes.

The first page goes on the current page if it is empty; every other page gets
a new Figma page. If the Figma plan allows no more pages, they go on the
current page.

## What carries over

| kaku / Penpot | Figma |
| --- | --- |
| board | frame (with clipping, corner radii) |
| component | component |
| `use` (a copy) | instance, with its overrides: texts, colours, fills, hidden layers |
| group | group (a masked group keeps its mask) |
| rect, image | rectangle (an image is an image fill: `fit=cover` is Fill, `fit=stretch` is Crop) |
| ellipse, circle | ellipse |
| path, poly, line | vector, with line ends |
| text | text, with each run's font, size, weight, line height, letter spacing, case and decoration |
| fills | solid, linear and radial gradient, and image paints |
| strokes | strokes, with width, position and dashes |
| shadow, inner-shadow, blur | drop shadow, inner shadow, layer blur |
| opacity, blend, rotate, hidden | the same |
| page `bg=` | page background |
| design tokens | variables (see below) |
| typography tokens | text styles |
| imported SVG (`.penpot` only) | drawn as SVG by kaku |

Fonts must be available in Figma (Google Fonts are). A family Figma doesn't
have is replaced by Inter, and a missing weight by the nearest one; the panel
lists every substitution and anything else that didn't carry over exactly.
Figma measures auto-sized texts again with its own fonts, so they can end up
a pixel or so off.

### Design tokens

Tokens become variables, and layers stay linked to them:

- A token set that every theme uses (or any set, in a drawing without
  themes) becomes a collection named after the set, with one mode.
- The sets that differ between the themes of a group become one collection
  named after the group, with a mode per theme: `theme Mode/Light` and
  `theme Mode/Dark` make collection `Mode` with modes `Light` and `Dark`.
- A token whose value is just `{another.token}` becomes an alias of that
  token's variable, so roles keep pointing at primitives.
- `color.bg.surface` becomes `color/bg/surface` (Figma groups by `/`).
- Typography tokens become text styles, linked to the variables of the size,
  family, weight and letter spacing tokens they refer to.
- Fills, strokes, stroke widths, corner radii and opacity are linked to the
  variables of their tokens, and texts to their text style (the runs that
  differ from it, such as `**bold**` words, keep their own values).
- When the active theme isn't the first, the imported pages are set to its
  mode. `kaku figma --theme Dark` picks the theme.

Importing again updates the collections, variables and text styles of the
same names instead of adding new ones.

Figma's Starter plan allows one mode per collection, so a file in a team on
that plan gets only one theme: the active one (`--theme` picks it), and the
panel says which were left out. A file in a team on a paid plan gets them all.

Figma can't link rotation or line height (as a multiple of the size) to a
variable, so those layers keep the values. Opacity tokens become variables
in percent (0.5 becomes 50), as Figma's opacity variables are.

Not yet carried over:

- palette colours (they would become colour styles): layers get the values
- flex and grid layouts (`layout=` in `.kaku`, or from `.penpot` files): their
  children keep their positions, but the frame is not an auto layout, and
  gap and padding tokens are not linked
- component variants (`variant` lines in `.kaku`, or Penpot's variants): each
  variant becomes its own component inside the frame that held the set, not
  a Figma component set, so instances can't switch variant
- several strokes with different widths or positions on one layer (Figma has
  one width and position per layer: the first stroke's is used)
- image crops, and the square line end (a square cap is used)

## The document

`kaku figma` writes one JSON object, described in `src/format.ts` and
`src/figma/` in the kaku repository. Its properties are already in Figma's
terms (transforms relative to the containing frame, paints, effects, vector
paths in the node's own coordinates), so the plugin only creates the layers.
The `version` changes when the format does; the plugin refuses versions it
doesn't know.

## Development

```sh
npm run build      # dist/code.js (npm run watch to rebuild on changes)
npm run typecheck
npm test           # imports the example drawings into a stand-in for the Figma API
```

`npm test` builds kaku with cargo; set `KAKU` to use a binary you already
have, such as `KAKU=../target/release/kaku npm test`. The stand-in
(`test/fake-figma.ts`) makes the checks Figma makes that the importer is most
likely to trip, but it is not Figma: after a change, also try the plugin in
Figma on `test/fixtures/features.kaku`, which uses every feature above.
