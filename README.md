<img src="docs/logo/kaku-icon.svg" width="96" height="96" alt="kaku logo: a shell prompt whose cursor is a brush stroke">

# kaku

*Kaku* (描く, "to draw"; 画, the stroke of a written character) is a text
format for drawings, and the command-line tool that draws them. A `.kaku`
file has one line per shape, indentation for nesting and palette names for
colours, so people and language models can write it by hand; components,
flex and grid layouts, variants and design tokens make it fit for real
design work (see [Drawing with .kaku](#drawing-with-kaku)).

[![Watch the film, 2:33: a coding agent draws a new app screen with kaku, then builds it](site/film/poster.jpg)](https://trykaku.xyz/#film)

The `kaku` tool renders drawings to PNG, JPEG, WebP, PDF or SVG on your
machine, checks them for likely mistakes, and describes them as text for a
language model to read. Drawings also go to the design tools people edit
in: `kaku build` makes a [Penpot](https://penpot.app) file, and a plugin
opens them in Figma (see [Penpot and Figma](#penpot-and-figma)). kaku
renders existing `.penpot` files too, with no Penpot instance, browser or
account.

Its only use of the network is to download fonts a drawing uses that you
don't have, which `--no-font-download` turns off (see [Fonts](#fonts)). Its
export flags mirror the `--export*` options of the
[pen CLI](https://docs.pen.dev/for-developers/pen-cli).

## Examples

Each drawing below is in [docs/examples/](docs/examples/), and the image
beside it is what kaku renders from it.

**An illustration.** One line per shape, colours from a palette,
`mirror=` for the second handle and `repeat=` for the steam.
`kaku cooking-pot.kaku`:

<table>
<tr>
<td>

```
palette cream=#FFF3E2 pot=#E4572E dark=#C2411D
palette lid=#EE6B43 metal=#3B3B45 steam=#C9BFB3
style steam stroke=steam/6 cap=round repeat=3,44,0

board "Cooking pot" 400x400 cream
  ellipse Shadow 92,318 216x22 black@0.1
  group Pot
    rect Handle 52,196 50x20 metal r=10 mirror=center
    rect Body 90,172 220x152 pot r=0,0,44,44
    rect Band 90,258 220x14 dark@0.35
    rect Shine 110,194 14x50 white@0.28 r=7
    rect Rim 76,158 248x24 dark r=12
  group Lid
    path Dome "M96,160 C96,98 304,98 304,160 Z" lid
    rect Knob 184,100 32x18 metal r=9,9,4,4
  path Steam "M156,84 c-14,-12 14,-24 0,-36 s14,-20 0,-30" style=steam
```

</td>
<td width="280">
<img src="docs/examples/cooking-pot.png" width="260" alt="A flat orange cooking pot with a lid and three wisps of steam, on a cream background">
</td>
</tr>
</table>

**A component with a layout.** `Plan` lays out its contents like a flexbox
row and sizes itself to them. The board stacks three copies, each with its
own texts, and colours one price with the brand colour.
`kaku pricing.kaku -n Plans -s 2`:

<table>
<tr>
<td>

```
palette ink=#1B1F24 muted=#6B7280 line=#E5E7EB
palette brand=#4F46E5 tint=#EEF2FF
style row layout=row justify-content=space-between
style card white r=12 stroke=line align-items=center padding=16
style stack layout=column gap=12 padding=20
style head size=18 weight=700 ink font=Inter
style tier size=15 weight=600 ink font=Inter
style perk size=13 muted font=Inter
style price size=22 weight=700 ink font=Inter

component Plan w=280 h=hug style=row,card
  board Info w=hug h=hug none layout=column gap=2
    text Tier "Starter" style=tier
    text Perk "For trying it out" style=perk
  text Price "$0" style=price

board Plans w=hug h=hug tint style=stack
  text Heading "Choose a plan" style=head
  use Plan
  use Plan Tier="Pro" Perk="For teams" Price="$12" Price.color=brand
  use Plan Tier="Business" Perk="For companies" Price="$49"
```

</td>
<td width="280">
<img src="docs/examples/pricing.png" width="260" alt="A plan picker titled Choose a plan, with three white cards: Starter $0, Pro $12 in indigo, Business $49">
</td>
</tr>
</table>

**Design tokens and themes.** The colours and the corner radius are tokens,
and each theme gives them other values. `kaku themes.kaku -s 2` renders the
first theme; `--theme Dark` renders the other:

<table>
<tr>
<td>

```
tokens Base
  color color brand=#16A34A
  radius radius md=14
tokens Light
  color color bg=#F3F4F6 card=#FFFFFF
  color color text=#111827 muted=#6B7280
tokens Dark
  color color bg=#0B0F14 card=#1A1F27
  color color text=#F3F4F6 muted=#9CA3AF
theme Light sets=Base,Light
theme Dark sets=Base,Dark

style title size=16 weight=600 {color.text} font=Inter
style body size=13 {color.muted} font=Inter lh=1.4

board Toast 300x118 {color.bg}
  rect Card 20,20 260x78 {color.card} r={radius.md}
  circle Dot 50,59 12 {color.brand}
  path Tick "M44,59 l4,4 l8,-9" stroke=white/2 cap=round
  text Title 74,38 "Build passed" style=title
  text Body 74,62 w=190 "214 tests in 38 s" style=body
```

</td>
<td width="280">
<img src="docs/examples/themes-light.png" width="260" alt="A light notification card: a green tick, Build passed, 214 tests in 38 s">
<br>
<img src="docs/examples/themes-dark.png" width="260" alt="The same notification card in the dark theme">
</td>
</tr>
</table>

More, from brand sheets to whole landing pages, are in the Claude Code
skill's [examples](claude-plugin/skills/kaku/examples/).

## Install

With [Homebrew](https://brew.sh) (macOS and Linux):

```sh
brew install loalf/tap/kaku
```

This installs the release's binary for your platform, so it takes seconds
and needs no Rust. `brew install --HEAD loalf/tap/kaku` builds the latest
`master` instead.

Or download it from the
[latest release](https://github.com/loalf/kaku/releases/latest), built for
Linux (x86_64 and arm64, static), macOS (Apple silicon and Intel) and
Windows (x86_64). Unpack it and put `kaku` on your `PATH`:

```sh
curl -L https://github.com/loalf/kaku/releases/latest/download/kaku-aarch64-apple-darwin.tar.gz | tar xz
sudo mv kaku-aarch64-apple-darwin/kaku /usr/local/bin/
```

The binaries are not signed: if macOS refuses to open one you downloaded
with a browser, run `xattr -d com.apple.quarantine kaku`.

Or build it from source, with Rust 1.89 or later:

```sh
cargo install --git https://github.com/loalf/kaku   # or, in a clone: cargo install --path .
```

## Usage

```sh
# First page with content, as PNG next to you (drawing.png)
kaku drawing.kaku

# Explicit output; the format follows the extension
kaku --in drawing.kaku --export hero.png --export-scale 2

# See what's inside: pages and their top-level boards, with ids
kaku drawing.kaku --list

# A quick look: fit within 800px (or --preview=PX)
kaku drawing.kaku --preview -e quick.png

# One board (by exact name or id) or one page
kaku drawing.kaku --export-node "Login screen" --export login.pdf
kaku drawing.kaku --page "Cover" -e cover.jpg
```

Everything here works the same on `.penpot` files (see
[Penpot](#penpot)).

| Option | Description |
| --- | --- |
| `INPUT`, `-i, --in <PATH>` | Input `.penpot` file or `.kaku` drawing; `-` reads standard input |
| `--stdin-filename <PATH>` | With input `-`: the file it stands for. Images are found next to it, findings are labelled with it, and its extension says whether it is a `.kaku` drawing (without it, the content decides) |
| `-e, --export <PATH>` | Output file (alias `-o, --out`), or `-` for standard output (pass `-t` then, PNG otherwise). Default: `<input name>.<ext>` in the current directory |
| `-t, --export-type <TYPE>` | `png`, `jpeg`, `webp`, `pdf` or `svg`. Default: from the output extension, else `png` |
| `-s, --export-scale <N>` | Scale factor, default `1` |
| `-n, --export-node <ID\|NAME\|PATH>` | Shape (usually a board) or page to export, or a layer by its path as lint prints it (`Board/Group/Layer`). Default: first page with content |
| `-p, --page <ID\|NAME>` | Export this page, or restrict `--export-node` name lookups to it |
| `-b, --background <COLOR\|none>` | Page exports default to the page's canvas color; node exports to transparent |
| `--crop <X,Y,WxH>` | Render only this area, in canvas coordinates (as in `.kaku` files and lint output), with the design around it in place |
| `--around <LAYER>` | Render only the area around a layer: its id, its path as lint prints it (`Board/Group/Layer`) or a unique name. `--pad <N>` sets the margin (default 24) |
| `--diff[=OLD]` | Compare with an earlier image of the same view (default: the output file, read before it is overwritten). Prints each changed area as `--crop` values with the layers there (and their `.kaku` lines), and writes the areas, before and after, to `<output>.diff.png`. PNG, JPEG and WebP only |
| `--layers <PATH>` | Also write a JSON map of the image: the view (`x`, `y`, `width`, `height` in canvas coordinates, and `scale`) and every visible layer in paint order, topmost last, with its `id`, `path`, `kind`, `.kaku` `line` and box. Canvas point (cx, cy) is at image pixel ((cx − x) × scale, (cy − y) × scale). `-` writes it to standard output |
| `--preview[=PX]` | Fit PNG, JPEG or WebP output within `PX` pixels on its longest side (default 800; it only ever shrinks) and write PNGs with fast compression. For a quick look; PDF and SVG are unaffected |
| `--outline-text` | SVG output: draw text as outlines, so the SVG looks the same where its fonts are not installed. The text can then no longer be selected, and the file is larger |
| `-l, --list` | List pages and top-level boards with their ids, then the themes (imported ones included; the default marked `active`), then exit |
| `--theme <NAME>` | `.kaku` with design tokens: use this theme instead of the active one (repeatable) |
| `--token <[SET:]NAME[/PART]=VALUE>` | `.kaku` with design tokens: give a token this value for this run only (`--token color.brand=#0F766E`, `--token Dark:color.bg=#000000`, `--token type.h/size=48`). Repeatable |
| `--fonts-dir <DIR>` | Extra font directory, searched first, besides the drawing's `fonts` folder (repeatable) |
| `--no-font-download` | Use only the font folders, the font cache and system fonts |
| `-v, --verbose` | Progress information |

The exit status is non-zero whenever nothing was written. Warnings, such as a
font that could not be found, go to stderr.

### What gets exported

- **A page**: every top-level shape, over the page's canvas color.
- **A node**: its bounds include shadows, blur and strokes, and the
  background is transparent unless the shape has a fill.

Both match what Penpot's own export produces.

## Drawing with .kaku

```sh
kaku lint drawing.kaku                    # check for mistakes
kaku check drawing.kaku -e drawing.png    # lint, then an 800px preview if no errors
kaku drawing.kaku -e drawing.png          # render directly
kaku describe drawing.kaku                # the drawing as text: boxes, gaps, contrast
kaku stats drawing.kaku                   # how it is built: tokens, components, layouts
kaku token drawing.kaku                   # its design tokens, their values and lines
kaku token drawing.kaku --set color.brand=#0F766E --write  # change one where it is written
kaku fonts drawing.kaku                   # the fonts it could use, and where kaku finds each
kaku handoff drawing.kaku                 # its notes and interactions, screen by screen
kaku lint drawing.kaku --format json      # findings as JSON, for editors and scripts
kaku build drawing.kaku -o drawing.penpot # a Penpot file
kaku figma drawing.kaku                   # for the Figma plugin
kaku help variants                        # one part of the format docs
```

Every command also reads standard input and writes standard output, for
editors that render a drawing before it is saved:

```sh
kaku - --stdin-filename art/drawing.kaku -e - < draft.kaku > draft.png
kaku lint - --stdin-filename art/drawing.kaku --format json < draft.kaku
```

`--format json` prints one object: `file`, `compiled` (false when compile
errors stopped the lint), the `findings` (each with `line`, `level`, `layer`
and `message`; `line` and `layer` may be null; a finding in an imported file
also has `imported`, its `file` and `line` there, and its `line` is the
drawing's `import` line) and the `errors`, `warnings` and `hints` counts.

A `.kaku` file has one line per shape, indentation for nesting and palette
names for colours, as in the [examples](#examples) above. Everything else a
design file stores (ids, selection boxes, corner points, transforms, group
bounds, text box sizes, embedded image entries) is derived by the compiler,
so a drawing is about 30 times smaller than the same drawing as a Penpot
file.

Beyond shapes, `.kaku` has:

- **Components**: `component` and `use`, with overrides of texts, colours
  and hidden layers.
- **Layouts**: boards and components lay out their contents like CSS
  flexbox and grid (`layout=row|column|grid`, with `gap=`, `padding=` and
  `w=fill`).
- **Variants**: a component can have versions
  (`variant View=List layout=column ...`): one product list shown as a grid
  or a list, a button in its kinds and sizes, a page section on desktop and
  on mobile.
- **Design tokens**: `tokens` sets, `theme`s, `{color.red}` references and
  maths such as `"{font.size.base} * 1.5"`. Shapes get the resolved values,
  and `--theme Dark` renders, lints or builds another theme.
- **Imports**: `import "design-system.kaku"` brings another file's tokens,
  themes, palette, styles and components into a drawing, so every screen
  of a product shares one design system. A change to it shows in every
  drawing that imports it, and findings in it point at it
  (`design-system.kaku:42: warning: ...`). `kaku serve` and the VS Code
  preview redraw when an imported file is saved.
- **Notes and interactions**: `note`, `on` and `when` lines say what a
  screen or a part is for and where each click, hover, key or timer leads
  (`on Continue click go "Verify"`), and `start=` marks where a flow
  begins. `kaku handoff` gathers them screen by screen for whoever builds
  the design, and the preview pins them, draws the flows between the
  screens and plays them, one screen at a time
  ([docs/examples/habits](docs/examples/habits/habits.kaku)).

The format is taught by example in [docs/kaku.md](docs/kaku.md) and defined
precisely in [docs/spec.md](docs/spec.md).

Both are built into `kaku`, to read one part at a time instead of a whole
file. `kaku help` lists the topics, each with what it covers and its size;
`kaku help variants` prints the guide's section on variants, and
`kaku help variants --spec` the specification's. A topic can also be asked
for by an alias (`kaku help typography`, `kaku help dark mode`), by the
words of any heading (`kaku help board options`) or by a section number of
the specification (`kaku help 10.3`; `kaku help --spec` lists them). A
word that is no topic gets the closest ones, and the sections that mention
it. `kaku help lint` and the other commands still print the command's help
(`kaku lint --help`), with a pointer to the topic about it.

### Checking a drawing

`lint` reports findings as `file:line: level: layer: message`: syntax and
design token mistakes, shapes sticking out of the shape they sit on, shapes
clipped by their board or hidden behind others, overflowing text, low text
contrast, shapes drawn across text, text running into or crowding other
text, invisible shapes and shapes nearly the colour of what they sit on,
uneven spacing in cards, and 1px alignment slips. With design tokens, every
theme is checked. `check` runs the same lint and, only when it finds no
errors (no warnings either, with `--strict`), renders a preview in the same
run; it takes the render options above, and `--full-size` skips the preview
sizing.

`describe` prints the drawing as text, for whoever would rather not render
it to see how it came out, a language model above all: every layer's box in
the coordinates its `.kaku` line uses, its text as laid out with the real
fonts (lines, width, where the lines sit in a fixed box), colours and text
contrast, what it sits on and its distances to that shape's edges, the gap
to its nearest neighbours above and to the left, whether it is centred, and
what it overlaps. `-n Board/Group` describes one part (or `-n Page` one
page), `--depth N` limits how deep it goes, and `--map[=COLS]` adds a
character map of each board:

```
$ kaku describe card.kaku --no-legend
Home board 400x300 at 0,0  #FFFFFF  content l40 t40 r40 b60  (line 1)
  Card rect 40,40 320x200  #EEEEEE  in Home l40 t40 r40 b60 centred-x  (line 2)
  Title text 56,56 50x24  "Hello"  Inter 20/700 #111111  contrast 16.3:1 on Card  in Card l16 t16 r254 b160  (line 3)
  Button rect 140,180 120x40  #0055CC  in Card l100 t140 r100 b20 centred-x  (line 4)
  Label text 140,180 120x40  "Go"  Inter 16/600 #FFFFFF  contrast 6.6:1 on Button  text at 189.1,190.3 21.7x19.4  in Button l49.1 t10.3 r49.1 b10.3 centred  (line 5)
```

`stats` counts how a drawing is built, the things that make it easy to
change: its shapes by kind; the fills, strokes and text colours that come
from tokens, from the palette or are written out (and which those are);
its tokens by type, token sets and themes; its components, how often each
is used and its variants' properties and values; the boards and components
with and without `layout=`, and the shapes placed by a layout or by their
coordinates; the texts that take a style or typography and those with font
options of their own; and the pages, with the size of each board on them.
The counts are of the source as written: a style counts once, where it is
defined. `--format json` prints them as one object, for scripts:

```
$ kaku stats pricing.kaku
shapes      10 lines (2 board, 1 component, 4 text, 3 use); 22 layers when built
colours     8 (fills, strokes, text): 0 token (0%), 7 palette, 1 literal (#FFFFFF)
palette     5 colours; 7 styles
tokens      none
components  1 defined, 3 uses (3 copies)
  Plan  3 uses, 3 copies
layout      3 of 3 boards and components have layout=; 8 shapes in a layout, 0 absolute, 0 placed by X,Y
texts       4: 4 styled, 0 styled with own font options, 0 own font options only, 0 default
page Page 1
  Plan component 280x67.6
  Plans board 320x300.4
```

To look more closely or at less, `--around Board/Group/Layer -s 4` renders just
the area around a layer, and `--diff` reports what changed since the last
image, so only the changed parts need a look. After moving a star and
recolouring the door of a lighthouse drawing:

```
$ kaku check lighthouse.kaku --diff --no-hints
no issues found
wrote lighthouse.png (480x360 px)
diff: 2 changed areas from lighthouse.png (0.2% of the pixels); as --crop values:
  407,24,15x11  Lighthouse/Stars/Star5 (line 13)
  133,228,14x22  Lighthouse/Tower/Door (line 35)
wrote lighthouse.diff.png (before | after, one row per area, 70x73 px)
```

## Penpot and Figma

A drawing is its own source of truth, and kaku needs no design tool to
render or check it. When a design has to be edited by hand, or handed to
people who work in a design tool, kaku takes it to Penpot or Figma.

### Penpot

```sh
kaku build drawing.kaku -o drawing.penpot
```

writes a `.penpot` file that follows the structure of a Penpot 2.18 export
and imports into Penpot with everything linked: components and their copies,
variants as component sets, layouts that Penpot goes on applying, the
palette and text styles as library colours and typographies, and design
tokens with their themes, the shapes staying linked to them.

kaku reads `.penpot` files as well. Rendering, `--list`, `lint`, `describe`
and `kaku figma` all take one in place of a drawing:

```sh
kaku design.penpot -e design.png
kaku design.penpot --export-node 813f5a49-092a-80c8-8005-a64ccf49b25a -e board.webp
kaku lint design.penpot
```

The renders match Penpot's own (see [How it works](#how-it-works)).

### Figma

```sh
kaku figma drawing.kaku    # writes drawing.figma.json
```

The Figma plugin in [figma/](figma/) turns that file into editable Figma
layers: frames, shapes, vectors, styled text, images, effects, components
with their instances and overrides, and design tokens as variables (a mode
per theme) and text styles. Each release has it, built, as
`kaku-figma.zip`: unzip it and, in the Figma desktop app, import its
`manifest.json` from *Plugins › Development › Import plugin from
manifest…*. Use the plugin from the same release as your `kaku`. Its README
says what carries over.

## Editors and tools

### VS Code

The [kaku extension](https://marketplace.visualstudio.com/items?itemName=loalf.kaku-lang)
opens `.kaku` files as a live preview that follows unsaved edits, where a
click on a layer selects its line, and adds highlighting and lint findings
as problems. When a drawing has `note`, `on` and `when` lines, *Notes*
pins them on the layers, *Flows* draws the ways between its screens and
*Play* shows one screen at a time, following them as you click. Install
it from the Marketplace (or from the
`kaku-vscode.vsix` in each release), along with the `kaku` command it runs:

```sh
code --install-extension loalf.kaku-lang
```

Its source and full description are in [vscode/](vscode/).

### Any editor: `kaku serve`

`kaku serve` shows a drawing in the browser with the VS Code extension's
preview, and redraws it whenever its file is saved, from any editor or
from Claude Code in a terminal:

```sh
kaku serve drawing.kaku              # opens http://127.0.0.1:<port>/
kaku serve drawing.kaku --port 4000 --no-open --theme Dark
kaku serve drawing.kaku --png        # kaku draws a PNG, as exports look
```

The page gets the drawing as SVG, which the browser draws at any zoom;
with `--png`, kaku draws it, and draws the part on screen again as you
zoom in.

Pick the page or board and the theme, zoom and pan, and point at a layer to
see its path. The problems badge lists lint's findings. Right-click a layer
for its `.kaku` line, to copy a reference to it (for an agent), its path or
its id, or to download it as PNG, JPEG or SVG, or the drawing for Penpot
or Figma. *Tokens* lists the design tokens and edits their values, with
an editor for each kind, the canvas following as you drag; a value is
written to the drawing, or the file it imports the token from, when you
let go, and *Undo* puts it back. It answers on 127.0.0.1 only, and only for this drawing. `--port` picks the
port (any free one by default), `--no-open` doesn't open a browser, and
`--theme` chooses the theme shown first. The font options work as they do
for rendering. Press Ctrl+C to stop it.

### kaku-viewer (macOS)

[kaku-viewer](viewer/) is a Mac app with the same preview: a window for each
`.kaku` drawing or `.penpot` file, redrawn whenever it is saved. Open
drawings from its File menu, by dropping them on it, or from the Finder.
It doesn't need the `kaku` command. Install it with Homebrew:

```sh
brew install --cask loalf/tap/kaku-viewer
```

It isn't signed by Apple yet: see [viewer/README.md](viewer/README.md) for
how to open it the first time.

### Claude Code

For [Claude Code](https://claude.com/claude-code), the `kaku` skill in
[claude-plugin/](claude-plugin/skills/kaku/SKILL.md) teaches Claude to design
with kaku: brand identities, design token systems, web and app screens, icons
and graphics, checked with `lint` in every theme and reviewed from the
renders. Install it from this repository:

```
/plugin marketplace add loalf/kaku
/plugin install kaku@kaku
```

or copy `claude-plugin/skills/kaku` into `~/.claude/skills/`. The skill
carries its own copy of the format docs.

The plugin also shows drawings as pictures in the chat, in the terminal
(kitty, Ghostty, iTerm2), VS Code, the desktop app and the mobile apps:

- **`kaku_draw`**: a tool Claude uses instead of ASCII art for diagrams,
  sketches, wireframes and pixel art. It lints and renders the drawing,
  shows it under the call, and hands Claude the image to check.
- **Renders**: a `kaku d.kaku -e d.png` or `kaku check d.kaku` command shows
  its drawing under the command.
- **Proposals**: when Claude asks you to choose between options whose
  descriptions name `.kaku` files (`header-a.kaku`, `header.kaku#Compact`),
  one is drawn large above the choices and the others as tabs under it.
- **`/kaku-pane`** opens a pane with the drawing written, edited or rendered
  last, redrawn when its file changes. Pickers above it choose the page or
  board shown and the theme, as in VS Code's preview; the choice stays while
  the drawing is edited. **`/kaku-show <file.kaku> [board] [--theme NAME]`**
  shows a drawing in the chat and opens the pane on it. A file picked with
  `@` works too.

A picture that fitting shrinks offers **100%**, which shows it at its own
size, and **Open ↗** opens it large in a VS Code tab or the system's image
viewer (not on a phone or over SSH). In VS Code, after clicking one of a
picture's buttons, click the question before Esc cancels it. The terminal
gives a question only 12 rows, so it shows thumbnails there and `/kaku-pane`
shows them large. Set the plugin's `kakuPath` option to render with another
`kaku`. With kaku 0.1.7 or later, VS Code, the desktop app and the phones get
vector pictures with outlined text.

## Fonts

Drawings and `.penpot` files name fonts by family but don't include the
font files. They are looked up in this order:

1. the font folders: a `fonts` folder next to the drawing (or in a folder
   above it, up to the root of its repository), and directories passed with
   `--fonts-dir`
2. the cache (`~/Library/Caches/kaku/fonts` on macOS,
   `~/.cache/kaku/fonts` on Linux)
3. downloads: Penpot's built-in Source Sans Pro from the Penpot repository, any
   other family from Google Fonts
4. fonts installed on the system

Brand fonts, and fonts uploaded to a Penpot team, go in the `fonts` folder:
kaku finds them there, in the terminal and in the VS Code preview alike.

`kaku fonts drawing.kaku` lists the families kaku can find for a drawing:
its font folders, the Google Fonts catalogue (kept in the cache for a day),
the families already downloaded and those installed on the system
(`--format json` for scripts). `--copy FAMILY` copies a Google family's
files into the drawing's `fonts` folder, so the drawing keeps them and
renders the same offline. The preview's font picker, in the *Tokens*
drawer, is built on it.

kaku asks Google Fonts once which weights and styles a family comes in, and
keeps the answer in the cache. A text in a weight the family lacks is drawn
in the nearest one, as a browser would (600 in Lato, which has 400 and 700,
is drawn in 700), with a warning. A family Google Fonts doesn't have is
remembered for a week, so it costs no request on every run. If no source has
the family, Source Sans Pro is used and a warning is printed.

kaku downloads a family's whole font, every script it covers: a Japanese
font with its kana and kanji, Inter with Greek and Cyrillic. Characters a
text's font lacks are drawn from a fallback font chosen by script (Noto Sans
JP, Noto Sans Symbols 2, Noto Color Emoji...), and only those characters.

## How it works

A `.kaku` drawing compiles to shapes in Penpot's shape model, the same shapes
a `.penpot` file holds, so drawings and Penpot files go through one renderer.
That renderer produces the same SVG as Penpot's own. Each
shape renderer under `frontend/src/app/main/ui/shapes` in the Penpot source has
a counterpart here: fills (including multiple fills, gradients and image fills),
inner, outer and center strokes with caps and markers, shadows and layer blur
as SVG filters, masks, board clipping, blend modes, imported SVG content and
text. The SVG is then rasterized with [resvg](https://github.com/linebender/resvg),
or converted with [svg2pdf](https://github.com/typst/svg2pdf) for PDF.

- **Text** uses the line layout Penpot stores in the file (`positionData`), so
  line breaks match the editor exactly. Files without it, typically imports
  from Figma, are laid out by a built-in engine that follows the browser's
  rules: HarfBuzz shaping, greedy wrapping, CSS line boxes, alignment and
  vertical alignment.
- **Boolean shapes** use their stored result path. When the file doesn't store
  one, it is computed from the operands the way Penpot does on load.

## Limitations

- Only the current archive format (v3, a ZIP file) is read. Legacy binary
  `.penpot` files (v1) must be re-exported from a recent Penpot.
- Text without a stored layout can wrap differently from Penpot in edge cases.
- Characters the text's font doesn't have (for example Cherokee or Amharic
  in a Latin font) can come out as boxes, even when a system font has them.
- In `.penpot` files, Penpot's prototype interactions and the shapes' own
  export presets are ignored.

## Development

[CONTRIBUTING.md](CONTRIBUTING.md) describes the repository, how to check a
change and how to release; [CHANGELOG.md](CHANGELOG.md) lists what changed
in each release.

```sh
just check   # everything CI runs; `just rust` (or `cargo test`) for the CLI alone
# Check the built-in text layout against Penpot's stored layouts:
KAKU_RELAYOUT=1 kaku file.penpot -e out.png
```

## License

MIT, see [LICENSE](LICENSE).
