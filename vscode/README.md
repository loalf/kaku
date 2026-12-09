# kaku for VS Code

Write [`.kaku`](https://github.com/loalf/kaku/blob/master/docs/kaku.md)
drawings in VS Code. You get:

- **Syntax highlighting.** Keywords, layer names, options, colours,
  `{token}` references, gradients, strings and comments are highlighted, and
  folding follows indentation.
- **Live preview.** A `.kaku` file opens as its preview. The `<>` button
  in the preview's toolbar opens the code beside it, and so does *Go to
  line* in a layer's right-click menu. To open a file as code, use *Reopen Editor With… › Text Editor*;
  to make that the default, set `workbench.editorAssociations` to
  `{"*.kaku": "default"}`. From the code, *kaku: Open Preview to the Side*
  (<kbd>⌘K V</kbd>, or the preview button in the editor title bar) brings
  the preview back. The drawing re-renders as
  you type, even before you save. The toolbar has a page / board picker,
  the drawing's themes (as buttons when there are two or three, otherwise
  a menu), a problems badge that opens the Problems panel, a checkerboard
  for transparent areas and a button back to the source. The status bar
  shows the render time, the drawing's size and the canvas position under
  the pointer.
- **Canvas.** The preview is a canvas you move around like a design
  tool's: pinch or ⌘/Ctrl + scroll zooms around the pointer, scrolling (two
  fingers, or Shift + wheel for sideways) pans, and so does dragging with
  <kbd>Space</kbd> held, with the middle button, or from the empty canvas
  around the drawing. The zoom bar in the corner has *Fit*
  (<kbd>Shift+1</kbd>) and *1:1* (<kbd>Shift+0</kbd>), and once the
  drawing no longer fits, a minimap shows where the view is: click or drag
  in it to move. The view stays put while the drawing re-renders.
- **Click to source.** Hover over the preview to see which layer is under
  the pointer: it is outlined and tagged with its path and line. Click it
  to outline every layer of that line with its size (each copy of a
  component, say) and, when the code is open, select the line there (a
  click never opens it; *Go to line* does). The other way round,
  the layers of the line the cursor is on are outlined in amber with their
  size.
- **Sharp at any zoom.** kaku sends the preview the drawing as SVG, which
  VS Code draws at any zoom. With `kaku.preview.svg` off, kaku draws a PNG
  instead, exactly as its exports look: a large drawing is then rendered
  smaller than its true size (`kaku.preview.maxSize`), and zoomed in, the
  part on screen is rendered again at the zoom's own resolution and laid
  over it.
- **Right-click menu.** Right-click a layer to copy a
  reference to it for an agent (its path, kind, file, line and id in one
  line), its path or its id; to export it, or the whole page or board
  shown, as PNG, JPEG or SVG; to export the whole drawing for Penpot
  (`.penpot`) or Figma (`.figma.json`, for the kaku Figma plugin); or to go
  to its line. Right-click the empty canvas for the page and project
  exports alone. Exports are at 1×, in the theme shown, saved where
  you choose (next to the drawing by default), from the text in the editor
  even before you save.
- **Notes, flows and Play.** When the drawing has `note`, `on` and `when`
  lines, the toolbar's *Notes* button pins the layers that have them (point
  at a pin for its first line, click it for all of them, and a line to go
  to it; ×, Escape or a click elsewhere closes them), *Flows* draws an arc for each way from a screen to another,
  straight to the screen next to it, onward in a lane above the screens,
  back in one below them and to another row along the gaps and the margin,
  without crossing a screen or another arc's lane; a link a component gives
  three screens or more (a header's) is a tag on its board's name instead
  (point at a screen to bring its arcs forward, or at a tag for its
  links), and *Play* shows one screen at a time and follows the
  lines as you click, hover and press keys, onto other pages too. With
  several flows (`start=`) on the page, *Play* asks which one; a flow's chip
  over its first screen plays that flow, and *Play from here*, in a
  screen's right-click menu, starts anywhere. A click on
  nothing flashes what can be clicked; Escape stops.
- **Tokens.** When the drawing has design tokens, its own or imported, the
  toolbar's *Tokens* button opens a drawer over the right of the canvas
  with them by type, a long section in groups by name, their values in the
  theme shown (a split swatch where another theme differs; every theme's on
  hover), references as chips (`→ gray.500`) and formulas as written. The
  eye at the end of a row outlines the layers that use the token until
  it is shut. A click on a row opens a dialog beside the drawer: the set
  its value is written in and the themes a change reaches, a link to its
  line, and the editor its value calls for: a colour picker, or the list
  of tokens it can refer to; a corner to drag for a radius; a gap and the
  drawing's spacing scale; an opacity over a checker; a dial for a
  rotation; the text cases, each drawn as it looks; typography part by
  part, each part a token or a value of its own; for a font, the fonts
  kaku can find, each in its own face: the drawing's, its `fonts`
  folder's, Google Fonts' (by kind) and this computer's, with *Copy into
  fonts/* for a Google font and a warning for one only this computer has.
  A formula is drawn and edited as text, never dragged. A warning sign
  after a token's name says what is wrong: a text that fails its contrast
  in the theme shown, a font kaku can't find. The preview shows a value
  as you drag or type it, and when you let go it changes that one value
  on its line, as an edit of the document (⌘Z undoes it, or *Undo* in the
  toast). A typed value is written on Enter or when the field is left;
  Escape puts it back. A token imported from another file is changed,
  and saved, there; a value kaku doesn't take is marked with the reason
  and not written. Click a layer on the canvas to list the tokens it uses.
- **Hovers.** In the code, hover `go BOARD` or `open BOARD` to see that
  screen (its size, notes, what it leads to and what leads to it), a
  screen's name for the same, and a `use` line's component for the lines
  its copies have. They come from `kaku handoff`.
- **Errors.** When the drawing doesn't compile, a strip under the toolbar
  gives the file, line and message with a button to go there, and the last
  good image stays on screen, marked as stale.
- **Lint as you type.** Compile errors and `kaku lint` findings (clipped
  or hidden shapes, overflowing text, low contrast, uneven spacing and so
  on) appear as problems on their lines.
- **Colour swatches.** A swatch and a colour picker next to every `#hex`
  colour.

## Install

Search for *kaku* in the Extensions view, or install it from the
[VS Code Marketplace](https://marketplace.visualstudio.com/items?itemName=loalf.kaku-lang):

```sh
code --install-extension loalf.kaku-lang
```

Each [release](https://github.com/loalf/kaku/releases/latest) also has it
as `kaku-vscode.vsix`, to install with *Extensions › … › Install from
VSIX…*.

The extension runs the `kaku` command-line tool, so install that too, with
Homebrew or from the same release
([how](https://github.com/loalf/kaku#install)):

```sh
brew install loalf/tap/kaku
```

The extension and kaku are released together and share version numbers:
use a kaku at least as new as the extension.

## Settings

| Setting | Default | |
|---|---|---|
| `kaku.path` | `kaku` | The kaku executable |
| `kaku.preview.updateOn` | `change` | `change` re-renders as you type; `save` only when you save |
| `kaku.preview.delay` | `300` | How long to wait after the last change before re-rendering (ms) |
| `kaku.preview.svg` | `true` | Send the drawing as SVG for VS Code to draw; off, kaku draws a PNG |
| `kaku.preview.scale` | `2` | A PNG preview's render scale (2 stays sharp on high-density screens) |
| `kaku.preview.maxSize` | `4000` | Longest side of a PNG preview, in pixels |
| `kaku.lint.enable` | `true` | Show lint findings as problems |
| `kaku.lint.hints` | `true` | Include hints, not only errors and warnings |
| `kaku.fonts.download` | `true` | Let kaku download fonts it cannot find |

Fonts that kaku downloads, and any warnings about them, are logged in the
*kaku* output channel.

## Development

```sh
cd vscode
npm install
npm run compile          # or: npm run watch
npm run test:unit        # the CLI glue, without VS Code
npm run test:integration # in a downloaded VS Code, against ../target/release/kaku
npm run package          # kaku-lang-<version>.vsix
```

To try it out, open this folder in VS Code and press <kbd>F5</kbd>, or
install the `.vsix` with `code --install-extension kaku-lang-<version>.vsix`.
`KAKU_PATH` sets the kaku executable that the integration tests use.
