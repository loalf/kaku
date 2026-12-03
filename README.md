<img src="docs/logo/kaku-icon.svg" width="96" height="96" alt="kaku logo: a shell prompt whose cursor is a brush stroke">

# kaku

*Kaku* (描く, "to draw"; 画, the stroke of a written character) is a
command-line tool for drawings. It renders [Penpot](https://penpot.app)
`.penpot` files to PNG, JPEG, WebP, PDF or SVG on your machine: no Penpot
instance, browser or account needed. Its only use of the network is to
download fonts a drawing uses that you don't have, which `--no-font-download`
turns off (see [Fonts](#fonts)).

It can also create `.penpot` files from `.kaku`, a compact text format for
drawings meant to be written by people or language models, and check
drawings for likely mistakes (see [Drawing with .kaku](#drawing-with-kaku)).
Drawings and `.penpot` files also open in Figma, through a plugin (see
[Opening drawings in Figma](#opening-drawings-in-figma)).

Its export flags mirror the `--export*` options of the
[pen CLI](https://docs.pen.dev/for-developers/pen-cli).

## Install

With [Homebrew](https://brew.sh) (macOS and Linux):

```sh
brew install loalf/tap/kaku
```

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

Or from source, with a Rust toolchain:

```sh
cargo install --path .
```

## Usage

```sh
# First page with content, as PNG next to you (design.png)
kaku design.penpot

# Explicit output; the format follows the extension
kaku --in design.penpot --export hero.png --export-scale 2

# See what's inside: pages and their top-level boards, with ids
kaku design.penpot --list

# A quick look: fit within 800px (or --preview=PX)
kaku design.penpot --preview -e quick.png

# One board (by id or exact name) or one page
kaku design.penpot --export-node "Login screen" --export login.pdf
kaku design.penpot --export-node 813f5a49-092a-80c8-8005-a64ccf49b25a -e board.webp
kaku design.penpot --page "Cover" -e cover.jpg
```

| Option | Description |
| --- | --- |
| `INPUT`, `-i, --in <PATH>` | Input `.penpot` file or `.kaku` drawing; `-` reads standard input |
| `--stdin-filename <PATH>` | With input `-`: the file it stands for. Images are found next to it, findings are labelled with it, and its extension says whether it is a `.kaku` drawing (without it, the content decides) |
| `-e, --export <PATH>` | Output file (alias `-o, --out`), or `-` for standard output (pass `-t` then, PNG otherwise). Default: `<input name>.<ext>` in the current directory |
| `-t, --export-type <TYPE>` | `png`, `jpeg`, `webp`, `pdf` or `svg`. Default: from the output extension, else `png` |
| `-s, --export-scale <N>` | Scale factor, default `1` |
| `-n, --export-node <ID\|NAME>` | Shape (usually a board) or page to export. Default: first page with content |
| `-p, --page <ID\|NAME>` | Export this page, or restrict `--export-node` name lookups to it |
| `-b, --background <COLOR\|none>` | Page exports default to the page's canvas color; node exports to transparent |
| `--crop <X,Y,WxH>` | Render only this area, in canvas coordinates (as in `.kaku` files and lint output), with the design around it in place |
| `--around <LAYER>` | Render only the area around a layer: its id, its path as lint prints it (`Board/Group/Layer`) or a unique name. `--pad <N>` sets the margin (default 24) |
| `--diff[=OLD]` | Compare with an earlier image of the same view (default: the output file, read before it is overwritten). Prints each changed area as `--crop` values with the layers there (and their `.kaku` lines), and writes the areas, before and after, to `<output>.diff.png`. PNG, JPEG and WebP only |
| `--layers <PATH>` | Also write a JSON map of the image: the view (`x`, `y`, `width`, `height` in canvas coordinates, and `scale`) and every visible layer in paint order, topmost last, with its `id`, `path`, `kind`, `.kaku` `line` and box. Canvas point (cx, cy) is at image pixel ((cx − x) × scale, (cy − y) × scale). `-` writes it to standard output |
| `--preview[=PX]` | Fit PNG, JPEG or WebP output within `PX` pixels on its longest side (default 800; it only ever shrinks) and write PNGs with fast compression. For a quick look; PDF and SVG are unaffected |
| `-l, --list` | List pages and top-level boards with their ids, then exit |
| `--theme <NAME>` | `.kaku` with design tokens: use this theme instead of the active one (repeatable) |
| `--fonts-dir <DIR>` | Extra font directory, searched first (repeatable) |
| `--no-font-download` | Use only `--fonts-dir`, the font cache and system fonts |
| `-v, --verbose` | Progress information |

The exit status is non-zero whenever nothing was written. Warnings, such as a
font that could not be found, go to stderr.

### What gets exported

- **A page** is rendered like Penpot's page export: every top-level shape, over
  the page's canvas color.
- **A node** is rendered like Penpot's *Export* of that shape: its bounds
  include shadows, blur and strokes, and the background is transparent unless
  the shape has a fill.

## Drawing with .kaku

```sh
kaku lint drawing.kaku                    # check for mistakes
kaku check drawing.kaku -e drawing.png    # lint, then an 800px preview if no errors
kaku drawing.kaku -e drawing.png          # render directly
kaku build drawing.kaku -o drawing.penpot # create a .penpot file
kaku describe drawing.kaku                # the drawing as text: boxes, gaps, contrast
kaku lint design.penpot                   # lint works on .penpot files too
kaku lint drawing.kaku --format json      # findings as JSON, for editors and scripts
```

Every command also reads standard input and writes standard output, for
editors that render a drawing before it is saved:

```sh
kaku - --stdin-filename art/drawing.kaku -e - < draft.kaku > draft.png
kaku lint - --stdin-filename art/drawing.kaku --format json < draft.kaku
```

`--format json` prints one object: `file`, `compiled` (false when compile
errors stopped the lint), the `findings` (each with `line`, `level`, `layer`
and `message`; `line` and `layer` may be null) and the `errors`, `warnings`
and `hints` counts.

A `.kaku` file has one line per shape, indentation for nesting and palette
names for colours:

```
palette cream=#FFF3E2 pot=#E4572E dark=#C2411D metal=#3B3B45
board "Cooking pot" 400x400 cream
  group Pot
    rect Handle 52,196 50x20 metal r=10 mirror=center
    rect Body 90,172 220x152 pot r=0,0,44,44
    rect Rim 76,158 248x24 dark r=12
```

The compiler derives everything Penpot stores redundantly (ids, selection
boxes, corner points, transforms, group bounds, text box sizes, embedded image
entries), so a drawing is about 30 times smaller than the JSON it
produces. `lint` reports findings as `file:line: level: layer: message`: shapes
sticking out of the shape they sit on, shapes clipped by their board or hidden
behind others, overflowing text, low text contrast, shapes drawn across text,
text running into or crowding other text, invisible shapes, uneven
spacing in cards, and 1px alignment slips.
`check` runs the same lint and, only when it finds no errors (no warnings
either, with `--strict`), renders a preview in the same run; it takes the
render options above, and `--full-size` skips the preview sizing.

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

The format is taught by example in [docs/kaku.md](docs/kaku.md) and defined
precisely in [docs/spec.md](docs/spec.md).

For VS Code, the extension in [vscode/](vscode/) adds highlighting, a live
preview that follows unsaved edits, and lint findings as problems.

## Opening drawings in Figma

```sh
kaku figma drawing.kaku    # writes drawing.figma.json (.penpot files work too)
```

The Figma plugin in [figma/](figma/) turns that file into editable Figma
layers: frames, shapes, vectors, styled text, images, effects, components
with their instances and overrides, and design tokens as variables (a mode
per theme) and text styles. See its README for how to install it and
what carries over.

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
carries its own copy of the format docs; `scripts/sync-docs.sh` updates it,
and `cargo test` checks that it matches `docs/`.

Built files follow the structure of a Penpot 2.18 export and import into
Penpot.

`.kaku` also has components (`component` / `use` with overrides), and the
palette and text styles become the file's library colours and typographies.
It also has design tokens (`tokens` sets, `theme`s, `{color.red}`
references, maths such as `"{font.size.base} * 1.5"`): shapes get the
resolved values and stay linked to the tokens in Penpot, and `--theme Dark`
builds, renders or lints another theme. Boards and components can lay out
their contents like CSS flexbox and grid (`layout=row|column|grid`, with
`gap=`, `padding=` and `w=fill`), and a component can have variants
(`variant View=List layout=column ...`), which become a Penpot component
set: one product list shown as a grid or a list, a button in its kinds and
sizes, a page section on desktop and on mobile.

## Fonts

`.penpot` files reference fonts by family name but don't include the font
files. They are looked up in this order:

1. directories passed with `--fonts-dir`
2. the cache (`~/Library/Caches/kaku/fonts` on macOS,
   `~/.cache/kaku/fonts` on Linux)
3. downloads: Penpot's built-in Source Sans Pro from the Penpot repository, any
   other family from Google Fonts
4. fonts installed on the system

If none of those has the family, Source Sans Pro is used and a warning is
printed. Fonts that were uploaded to a Penpot team can be supplied with
`--fonts-dir`.

## How it works

The tool produces the same SVG that Penpot's own renderer produces. Each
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
- Prototyping, interactions and the shapes' own export presets are ignored.

## Development

```sh
cargo test
# Check the built-in text layout against Penpot's stored layouts:
KAKU_RELAYOUT=1 kaku file.penpot -e out.png
```

## License

MIT, see [LICENSE](LICENSE).
