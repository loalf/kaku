---
name: kaku
description: Visual design with the kaku CLI, which renders .kaku text drawings to PNG, SVG and PDF, and exports them to Penpot and Figma. Use whenever someone wants something designed, drawn or mocked up as an image or a design file - brand identities, logos and style guides; design token systems with light and dark themes; UI for websites, landing pages, dashboards, iPhone, iPad and Android apps; component libraries; icons, illustrations, social posts, banners and other graphics - or asks to work with .kaku files (or .penpot files).
---

# Designing with kaku

`kaku` renders `.kaku` drawings (one line per shape, indentation for nesting,
design tokens, components) to PNG, JPEG, WebP, SVG or PDF, offline, and
exports them to Penpot and Figma for editing there. Its `lint` catches the mistakes that are hard
to see in an image: low contrast, clipped or overflowing text, shapes that
disappear in one theme, uneven spacing, near-miss alignment. Its `describe`
prints the drawing as text: every layer's box, how its text came out with
the real fonts, and the distances that make a layout (padding, gaps,
centring), so most "how did it come out" questions need no image.

You write the drawing as text, lint it, read its description, render it,
look at it, and fix it until it is right. The `.kaku` file is the source of truth and doubles as the design
spec: keep the grid, spacing and decisions in its comments.

## Setup

Run `kaku --version`. If it is missing, install it (ask first, it changes
the user's machine): `brew install loalf/tap/kaku` (macOS, Linux) or, with
Rust, `cargo install --git https://github.com/loalf/kaku`. Fonts are fetched
from Google Fonts on first use and cached, so the first render needs the
network. Brand fonts that aren't on Google Fonts go in a `fonts` folder next
to the drawing.

## Read before you draw

1. `references/kaku.md`, the format guide, every time before writing a
   drawing. When a rule is unclear (nesting, how styles merge, gradient
   geometry, override targets, token types) look it up in
   `references/spec.md`.
2. The playbook for the job, for its domain knowledge and recipes:

   | The job | Playbook |
   |---|---|
   | Brand identity, logo, palette, type pairing, brand sheet | `references/brand.md` |
   | Design tokens, themes, foundations, component library | `references/tokens.md` |
   | Screens: website, landing page, dashboard, iOS, Android | `references/screens.md` |
   | Icons, illustration, social posts, banners, any other graphic | `references/graphics.md` |

   Many jobs span two (an app needs tokens and screens; a brand needs a
   social post). Read each one that applies.
3. `examples/`: complete drawings that pass `kaku check --strict` in every
   theme. Start from the closest one rather than from nothing:
   `design-system.kaku` (token layers, Light/Dark, foundations sheet, a
   button with Kind and Size variants, an input with Default, Focus and
   Error states), `ios-app-screen.kaku` (iPhone screen, iOS chrome, list
   rows, a tab bar from one Tab component with Icon and State variants),
   `landing-page.kaku` (12-column desktop page in sections, placed by
   coordinates), `responsive-landing.kaku` (one landing page on desktop
   and mobile: every section a component with Desktop and Mobile
   variants, built with layouts), `product-list.kaku` (a page built with
   flex and grid layouts, and a product list component with Grid and
   List variants), `brand-sheet.kaku` (logo components, palette, type,
   applications).

## Workflow

### 1. Brief

Work out what is being made, for whom, on which platform and at which sizes,
what files should come out, and what is fixed already (brand colours, fonts,
an existing token set or codebase). If the user is in a codebase, look there
first: existing CSS variables, Tailwind config, Swift asset catalogs or theme
files are the brand. When the brief is thin, choose sensible defaults, say
which you chose, and go; don't interrogate. For open-ended creative work
(a new logo, a new look), offer two or three distinct directions side by side
on one page before refining one.

### 2. Plan before coordinates

Decide the frame sizes, the grid (columns, margins, gutters), the spacing
scale, the type scale and the colour roles before writing a single
coordinate, and write them as comments at the top of the file.

Then decide what is a layout. Anything that lines up in rows, columns or a
grid (a product list, a card's photo, title and price, a nav bar, a form, a
stack of page sections, a row of metrics) is a board with `layout=row`,
`column` or `grid`. Its shapes have no X,Y, and the gaps and padding come
from the spacing scale (`gap={space.md}`). That way gaps are equal by
construction, and a longer text pushes what follows instead of overlapping
it. Compute coordinates only for free compositions: illustrations, logos,
overlapping art, a hero image behind text. Do that arithmetic in the
comments (`6*160 + 5*16 = 1040 = 1168 - 2*64`).

### 3. Build in layers

Decide foundations first (tokens or palette, text styles), then components,
then the compositions that use them. In the file, put the tokens and styles
at the top, the boards to render next, and the component definitions last
on their own `page Components`: a component may be used before it is
defined, and a plain render shows the first page with content, so the
screens come out rather than the library. Anything that appears twice is
a component; anything that varies by theme is a token in a theme set.
When the same thing comes in versions (a grid and a list view, a button's
states, sizes), it is one component with `variant` lines, not several
components.
This keeps later changes to one line, and the Penpot file stays linked like
a real design system.

### 4. Write, check, measure, look, fix

```sh
kaku describe F.kaku -n Board/Section                   # measure: boxes, text, gaps, padding
kaku check F.kaku -e F.png --strict                     # lint; render only if clean
kaku check F.kaku --theme Dark -e F-dark.png --strict   # every theme
kaku check F.kaku -e F.png --strict --diff              # after a fix: only what changed
kaku check F.kaku -e F.png --strict --full-size -s 2    # phone frames: judge details at 2x
kaku F.kaku --around Board/Group/Layer -s 4 -e zoom.png # a close look at one part
```

- Fix every error and warning. Read every hint: fix spacing and alignment
  hints unless the difference is deliberate, and then say why in a comment
  next to the shape (the examples do this).
- `check` previews fit 800 px. Use `--full-size` (with `-s 2` or `-s 3` for
  small frames such as phone screens) when you need to judge details.
- Measure with `describe` instead of guessing. Write a section, then
  read its description before placing what comes after it: a text line
  shows the box it was given and, as `text at`, where its lines really
  are (`2 lines`, their width and height with the real font). Every layer
  says what it sits on and its distance to that shape's edges
  (`in Card l24 t24 r24 b31`: the bottom padding is off), the gap to its
  nearest neighbour above and to its left (`16 below Title`,
  `24 right of Write`), `centred-x`/`centred-y`/`centred` when it is,
  what it `overlaps`, and its text contrast. A board's `content` line gives
  the margins around everything on it, so empty space shows up.
  `-n Board/Group` describes one part (`-n Components`, a page's name,
  the whole page), `--depth 1` only the top layers, and `--map` adds a
  coarse character map of each board for the overall arrangement.
- Lint and describe are cheap and exact; looking is costly and approximate.
  Lint until clean and fix what describe shows (uneven gaps, padding that
  doesn't match, things meant to be centred that aren't), then look at the
  image with your image-reading tool for what numbers can't tell:
  hierarchy, balance, colour, whether it reads as intended. After small
  fixes, check them with describe or the `.diff.png` that `--diff` writes
  instead of looking at the whole image again.
- Edit the file with targeted edits rather than rewriting it, and avoid
  `sed -i` (it differs between macOS and Linux).

### 5. Review honestly

Go through the checklist below on the rendered images, every theme. Earlier
runs called flawed work "polished": be strict, and name what is still wrong
rather than hoping no one notices.

- **Hierarchy**: one clear focal point per frame; the eye lands on the most
  important thing first; no more than three or four text sizes in one view.
- **Spacing**: gaps follow the scale; tight within a group (label above
  value), larger between groups; padding equal on all sides of a container
  unless deliberately not.
- **Alignment**: everything sits on the grid; rows start at the same x;
  centred things are really centred (render and check, don't assume).
- **Text**: nothing touches or crowds; headlines break in sensible places
  (no single orphan word; use `\n` for display type); every text uses its
  intended font, none falls back to Source Sans Pro.
- **Colour**: text contrast 4.5:1 (3:1 at 24px+, or 18.66px+ bold); every
  shape visible against what it sits on, in every theme; accents used
  sparingly.
- **Completeness**: every icon drawn, no empty placeholders left by
  accident, no leftover default grey shapes; the frame is sized to the
  content with no stray empty space.

### 6. Deliver

| Deliverable | Command |
|---|---|
| Image of a page | `kaku F.kaku -e out.png -s 2` |
| One board or component | `kaku F.kaku -n "Board name" -e out.png` (`-b none` for transparency) |
| A theme | add `--theme Dark` |
| Vector, for print or handoff | `-e out.pdf` (fonts embedded) |
| SVG | `-e out.svg`; text stays live `<text>` naming the font, so it only renders right where the font is installed: draw logo wordmarks as paths, or hand off PDF |
| Exact pixel sizes | `-s` = target px / frame size (a 1024 px icon from a 240 board: `-s 4.2667`) |
| Editable in Penpot | `kaku build F.kaku -o F.penpot` (imports into Penpot with components, library colours, typographies and tokens) |
| Editable in Figma | `kaku figma F.kaku` writes `F.figma.json`; the kaku import plugin (`figma/` in the kaku repository, a development plugin in the Figma desktop app) turns it into layers, components and instances, variables and text styles |

Export by name needs a unique name across the file: give copies inside
other shapes their own `name=` (see `examples/brand-sheet.kaku`), or use the
id from `kaku F.kaku --list`.

When the design will be built in code, translate the tokens one to one, same
names, into the target: CSS custom properties, a Tailwind theme, Swift
`Color`/asset catalog entries, Android/Compose colours and type. Keep the
`.kaku` file as the source and say so.

## Rules learned the hard way

**Syntax**
- A text's wrap width is `w=312`, not a bare `312`; a fixed box is `WxH`.
- Tokens are always written in braces: `{color.brand}`, never `brand`.
- `repeat=N,DX,DY` makes N shapes in total, not N extra copies.
- `align=right` or `center` on an auto-width text does nothing useful: X is
  its left edge. Give it a box (`w=` or `WxH`) to align within.
- A token name can't also be a group: `color.text` and `color.text.muted`
  can't both exist. Use `color.fg.default` and `color.fg.muted`.

**Type**
- Every text needs a font: give every typography token `font=`, `size=`,
  `weight=` and `lh=`, and give every text a style with `typo=` (or `font=`).
  A style that only sets size and weight leaves the font unset.
- Only Google Fonts download. SF Pro, Segoe and brand fonts don't: use the
  user's font files with `--fonts-dir DIR` if they have them, otherwise the
  closest Google font (Inter for SF Pro, Roboto for Android), and say so.
- Wrapping depends on real glyph widths. Never trust an estimate for a
  headline: `describe` it (or render it), then place what comes below it.

**Colour and themes**
- Token sets: `Core` holds what every theme shares (brand colours, fonts,
  sizes, radii, typography); `Light` and `Dark` hold what changes
  (backgrounds, surfaces, text, lines, muted text). A shared colour must
  stand out against every theme's background; if it can't, give it a value
  per theme.
- Muted greys pass on white and fail on a tinted canvas: lint checks the
  real background, so trust it over your intuition.
- White on mid orange, red or green usually fails 4.5:1; use a deeper shade
  for the fill, or dark text.
- `{token}@0.5` and second fills drop the token link: define a token for the
  tint instead.
- Hardware and chrome that is black on black in Dark (a Dynamic Island) is
  "nearly invisible" to lint: leave it out of the mockup.

**Layout**
- A component whose text varies (a card, a list row, a button) gets
  `layout=column` or `row` and `h=hug` (or `w=hug`), so each copy fits its
  overrides. Put its copies in a board with `layout=`: `use Card w=fill` in
  a grid makes every card as wide as its column.
- `fill` needs space to fill: a `w=fill` shape in a `w=hug` row gets 0 width
  (lint warns). The board, or one of its shapes, needs a real size.
- Badges and decorations over a laid-out shape are `absolute`, with X,Y.
- Size a component exactly to what it shows, so centring a copy centres the
  content.
- Rows inside a rounded card: inset them by the card's padding instead of
  running them edge to edge, or a transparent row's corner pokes out past
  the card's rounded corner ("sticks out of 'Card'"). Lint reports this once
  per parent, so after fixing one copy, fix its siblings too.
- `circle` is placed by centre and radius, while lint compares box edges:
  to line a circle up with its neighbours, set its centre to the
  neighbour's top + r.
- A right-aligned amount in a row is a fixed box:
  `text Amount 260,0 88x64 "-$54.20" align=right valign=center`.
- Use overrides to vary component copies (`Title="..."`, `Icon=colour`);
  overrides set fills, not strokes, so build parts that must recolour from
  fills.

**Variants**
- One component, its versions as `variant` lines right under the component
  line: `variant View=Grid`, then `variant View=List layout=column
  Card.Shape=Row`. The first is the default; `use ProductList View=List`
  picks another.
- A variant line changes the component's options (`w=`, `layout=`, `gap=`,
  a fill) and its shapes (`Photo.w=96`, `Label="Delete"`, `hide=Icon`).
  A shape change reaches every shape with that name, so give the copies in
  a list one name (`use ProductCard name=Card`) and one line turns them all.
- Variants can't add shapes: write every shape and `hide=` the extras. A
  shape only one variant has (a phone's menu button, the "Popular" badge
  of the featured plan) is written `hidden` and shown there with
  `show=Menu`, so the other variants needn't list it.
- Shapes in a component with variants may share a name on purpose (every
  terminal line named `Line`, so `Line.style=small` restyles them all);
  lint doesn't flag those.
- Render or describe the sets with `-n Components` (the page) or
  `-n ComponentName` (one set) to see every variant side by side, and show
  each variant in use on a board.
- The small shapes in the guide (star, heart, check, placeholder) put their
  box's top-left at `M`: use the text's x so they line up.

## Limits to know

Layouts have no min/max sizes, margins, `stretch` (use `fill`) or grid
areas, and `kaku figma` turns them into fixed positions and variants into
separate components (no Figma component set). No gradient text
or strokes; gradient stops are evenly spaced. No interactions or
prototyping. kaku makes static design artefacts; it doesn't write app or
site code, though its tokens and specs feed straight into that work.

## Report

Tell the user what you made (files, frames, themes), show or link the
rendered images, list the decisions you made for them (grid, type scale,
palette roles, font substitutions), and give an honest review: any hint you
kept and why, and any flaw you know remains.
