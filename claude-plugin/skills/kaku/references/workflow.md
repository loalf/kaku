# The design workflow

For every design job. The syntax is in `cheatsheet.md`, the domain
knowledge in the playbooks. In a `.kaku` file that already exists, start
with "Working in an existing file" below.

## 1. Brief

Work out what is being made, for whom, on which platform and at which sizes,
what files should come out, and what is fixed already (brand colours, fonts,
an existing token set or codebase). In a codebase, look there first: its CSS
variables, Tailwind config, Swift asset catalogs or theme files are the
brand. When the brief is thin, choose sensible defaults, say which, and go;
don't interrogate. For open-ended creative work (a new logo, a new look),
offer two or three distinct directions side by side on one page before
refining one.

kaku makes design artefacts, not app or site code, though its tokens and
specs feed straight into that work. A drawing of screens also says how
they behave: `note`, `on` and `when` lines (`kaku help notes`) record
where each button leads and what each screen is for, and `kaku handoff`
prints them for whoever builds it. The preview (VS Code, `kaku serve`)
draws the flows between the screens and plays them as a prototype.
What the format can't do (in layouts, variants, gradients, the Figma
export) `kaku.md` says next to each feature.

## 2. Plan before coordinates

Decide the frame sizes, the grid (columns, margins, gutters), the spacing
scale, the type scale and the colour roles before any coordinate, and write
them as comments at the top of the file.

Then decide what is a layout. Anything that lines up in rows, columns or a
grid (a product list, a card's photo, title and price, a nav bar, a form, a
stack of page sections, a row of metrics) is a board with `layout=row`,
`column` or `grid`: its shapes have no X,Y, and gaps and padding come from
the spacing scale (`gap={space.md}`). Gaps are then equal by construction,
and a longer text pushes what follows instead of overlapping it. A
component whose text varies (a card, a list row, a button) gets a layout
and `h=hug` (or `w=hug`), so each copy fits its overrides, and its copies go
in a board with a layout: `use Card w=fill` in a grid makes every card as
wide as its column. A frame's sections (header, body, footer; a post's
headline, details and logo) are children of a `layout=column` board too:
with `h=hug` the frame ends where the content does, and a frame of fixed
size (a post, a slide, a phone screen) spreads them with
`justify-content=space-between`, or gives the one that should grow
`h=fill`. Placed by hand, they leave the empty bands judges notice first.
Compute coordinates only for free compositions
(illustrations, logos, overlapping art, a hero image behind text), with the
arithmetic in comments (`6*160 + 5*16 = 1040 = 1168 - 2*64`).

## 3. Build in layers

Foundations first (tokens or palette, text styles), then components, then
the compositions that use them. In the file: tokens and styles at the top,
the boards to render next, the component definitions last on their own
`page Components` (a component may be used before it is defined, and a
plain render shows the first page with content, so the screens come out,
not the library). Anything that appears twice is a component; anything that
varies by theme is a token in a theme set. A thing that comes in versions (a
grid and a list view, a button's states, sizes) is one component with
`variant` lines, not several components. Give that page the theme's
background, `page Components bg={color.bg}` (a token set per theme), so
Dark variants show on dark: lint judges text with nothing behind it against
the page canvas. Place the sets with a gap of 48 or more between them and
none overlapping. Each variant shows content that fits it: an error state
has an error message about its own field, a disabled one a real label,
three states three different values, never `Button`, `Label` or
`#000000` left from the definition. Look at the sets with
`-n Components` (the page) or `-n ComponentName` (one set), and show each
variant in use on a board. Size a component exactly to what it shows, so
centring a copy centres the content. Later changes then take one line, and
the Penpot file stays linked like a real design system.

**More than one drawing**: when a product needs several (screens, flows,
a marketing page), keep its design system in one file (tokens, themes,
styles, components, with their foundations sheet) and start every other
drawing with `import "design-system.kaku"`. Each drawing then holds only
its own layout, and a fix to a token or a component reaches them all.
Never copy tokens or components from one drawing into another.

**Examples**: complete drawings in `examples/` that pass
`kaku check --strict` in every theme. When you start a new drawing of one
of these kinds, read the closest one, and only that one; for a small job or
an existing file, skip them.

- `design-system.kaku` (9 KB): token layers, Light/Dark, foundations
  sheet, a button with Kind and Size variants, an input with Default,
  Focus and Error states
- `ios-app-screen.kaku` (7 KB): iPhone screen, iOS chrome, list rows, a
  tab bar from one Tab component with Icon and State variants
- `landing-page.kaku` (5 KB): 12-column desktop page in sections, placed
  by coordinates
- `responsive-landing.kaku` (21 KB): one landing page on desktop and
  mobile, every section a component with Desktop and Mobile variants,
  built with layouts
- `product-list.kaku` (4 KB): a page in flex and grid layouts, a product
  list component with Grid and List variants
- `brand-sheet.kaku` (4 KB): logo components, palette, type, applications
- `sign-in.kaku` (2 KB): a screen that imports `design-system.kaku` and
  is only layout: its tokens, themes, styles and components come from there

## 4. Write, check, measure, look, fix

```sh
kaku lint F.kaku                                        # findings only, no image
kaku describe F.kaku -n Board/Section                   # measure: boxes, text, gaps, padding
kaku check F.kaku -e F.png --strict                     # lint; if clean, an 800 px preview
kaku check F.kaku --theme Dark -e F-dark.png --strict   # every theme
kaku check F.kaku -e F.png --strict --diff              # after a fix: only what changed
kaku F.kaku -n Components --theme Dark -e lib-dark.png  # the component page, as Penpot shows it
kaku check F.kaku -e F.png --strict --full-size -s 2    # details: full size, 2x or 3x for phones
kaku F.kaku --around Board/Group/Layer -s 4 -e zoom.png # a close look at one part
```

- Fix every error and warning. Read every hint: fix spacing and alignment
  hints unless the difference is deliberate, and then say why in a comment
  next to the shape (the examples do this). A warning kept on purpose
  (content under a modal sheet, a shadow offset behind its shape) gets the
  same comment; check without `--strict` then, and say so in the report.
- Measure with `describe` instead of guessing. Wrapping
  depends on real glyph widths, so never trust an estimate for a headline:
  write a section, read its description, then place what follows. A text
  shows its box and, as `text at`, where its lines really are (`2 lines`,
  their size). Every layer says what it sits on and its distances to that
  shape's edges (`in Card l24 t24 r24 b31`: the bottom padding is off), the
  gap to its nearest neighbours above and to the left (`16 below Title`,
  `24 right of Write`), `centred-x`/`centred-y`/`centred`, what it
  `overlaps`, and its text contrast. A board's `content` line gives the
  margins around everything on it, so empty space shows. `-n Board/Group`
  describes one part (`-n Components` or a page's name: a whole page),
  `--depth 1` only the top layers, `--map` adds a character map of each
  board.
- Lint and describe are cheap and exact; looking catches what they can't.
  Lint until clean and fix what describe shows (uneven gaps, padding that
  doesn't match, things meant to be centred that aren't), then look at the
  image for what numbers can't tell: hierarchy, balance, colour, whether it
  reads as intended. Look at every board at full size (`--full-size`), in
  every theme, at least once before the review below, and again after the
  last fix. Between those looks, check small fixes with describe or the
  `.diff.png` that `--diff` writes. `--diff` needs the same image size, so a fix that changes
  a hug board's height (a headline that now wraps) is checked with
  `describe -n`.
- `extends Npx past the top edge` on a display headline in a layout: its
  line height is too tight for the font; raise `lh=` to about 1.3.
- `lint` and `check` lint the whole file; `-n` only picks what to render.
  `check` without `-e` writes `F.png` in the current directory: `lint` is
  the pass with no image.
- `-n` and `--around` take a name, an id (`--list`) or the path lint
  prints.
- Edit with targeted edits rather than rewriting the file, and avoid
  `sed -i` (it differs between macOS and Linux).

## Working in an existing file

Don't read a large `.kaku` file whole to find names. Take an inventory,
then read only the lines you will edit:

```sh
kaku F.kaku --list                        # pages and boards, with ids
kaku stats F.kaku                         # token types, sets, themes; components, uses, variants; board sizes
kaku describe F.kaku -n Part --depth 1    # one board or component, with its lines
grep -n -E '^(component|board|page|tokens|theme|style) ' F.kaku
grep -n 'color.accent' F.kaku             # where a token, component or name is
```

Then Read with `offset` and `limit` at those lines. The file teaches its
own syntax: read its header comments (grid, scales, decisions) and reuse
its tokens, styles and components rather than inventing new ones. Its
`import` lines name the files they come from (`kaku stats` lists them
under `imports`): change a shared token or component there, not by
redefining it, which is an error. A finding that names an imported file
(`design-system.kaku:42: warning: ...`) is fixed in that file, and the fix
reaches every drawing that imports it: check them all after it.
For a new drawing in a project that already has a design-system `.kaku`
file, import it rather than starting over. When it
has many old findings, judge yours alone: `kaku lint F.kaku | grep -F
': Board/'`, or the counts before and after.

## 5. Review honestly

Go through this checklist on the rendered images, every theme. Earlier runs
called flawed work "polished": be strict, and name what is still wrong.

Look at every page this way, the component page too, in every theme: it
is what someone opening the file sees first.

- **Hierarchy**: one clear focal point per frame; the eye lands on the most
  important thing first; three or four text sizes at most in one view.
- **Spacing**: gaps follow the scale; tight within a group (label above
  value), larger between groups; padding equal on all sides of a container
  unless deliberately not; no empty band wider than the largest gap of
  the scale (a short column next to a long one, a post's content stopping
  halfway); the same gaps on every board of a series.
- **Alignment**: everything sits on the grid; rows start at the same x;
  centred things are really centred (check, don't assume).
- **Text**: nothing touches or crowds; headlines break in sensible places,
  never one word alone on a line; no paragraph ending on one word; nothing
  under 11 px, not even specs and footnotes; every text uses its intended
  font.
- **Colour**: lint checks contrast in the theme it renders, so lint every
  theme; accents sparing. White text on a mid-tone fill (a red or blue
  pill) is usually under 4.5:1: use a darker fill, or dark text on a tint.
  Chart series differ in hue and lightness, not in dash alone.
- **Completeness**: every icon drawn, real content in every variant and
  state, no placeholder left by accident, no
  leftover default grey shapes; the frame sized to the content, no stray
  empty space.

## 6. Deliver

| Deliverable | Command |
|---|---|
| Image of a page | `kaku F.kaku -e out.png -s 2` |
| One board or component | `kaku F.kaku -n "Board name" -e out.png` (`-b none`: transparent) |
| A theme | add `--theme Dark` |
| Vector, for print or handoff | `-e out.pdf` (fonts embedded) |
| SVG | `-e out.svg`: text stays live `<text>` naming the font, right only where it is installed; draw text that must survive as paths (a wordmark), or hand off PDF |
| Exact pixel sizes | `-s` = target px / frame size (1024 px from a 240 board: `-s 4.2667`) |
| Editable in Penpot | `kaku build F.kaku -o F.penpot` (components, library colours, typographies, tokens) |
| Editable in Figma | `kaku figma F.kaku` writes `F.figma.json`; the kaku import plugin (`figma/` in the kaku repository, a development plugin in the Figma desktop app) makes layers, components and instances, variables and text styles |

Export by name needs a name unique across the file: give copies inside
other shapes their own `name=` (see `examples/brand-sheet.kaku`), or use
the id from `--list`.

When the design will be built in code, translate the tokens one to one,
same names (`tokens.md`, "Handing tokens to code"), and the boards with
layouts into flexbox and grid (`screens.md`, "From mockup to code"). Keep
the `.kaku` file as the source, and say so.

## Report

Tell the user what you made (files, frames, themes), show or link the
rendered images, list the decisions you made for them (grid, type scale,
palette roles, font substitutions), and review honestly: any hint or
warning you kept and why, and any flaw you know remains.
