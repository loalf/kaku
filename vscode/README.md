# Kaku for VS Code

Write [`.kaku`](https://github.com/loalf/kaku/blob/master/docs/kaku.md)
drawings in VS Code. You get:

- **Syntax highlighting.** Keywords, layer names, options, colours,
  `{token}` references, gradients, strings and comments are highlighted, and
  folding follows indentation.
- **Live preview.** Run *Kaku: Open Preview to the Side* (<kbd>⌘K V</kbd>,
  or the preview button in the editor title bar). The drawing re-renders as
  you type, even before you save. You can pick a page or board, switch
  themes when the drawing defines `theme`s, zoom (Fit, 1:1, or ⌘/Ctrl +
  wheel), and show a checkerboard behind transparent areas. When the
  drawing has an error, the last good image stays on screen, dimmed, with
  the error below it.
- **Click to source.** Hover over the preview to see which layer is under
  the pointer. Click to select its line in the editor, or double-click to
  jump there and start typing. The other way round, the layers of the line
  the cursor is on are outlined in the preview.
- **Lint as you type.** Compile errors and `kaku lint` findings (clipped
  or hidden shapes, overflowing text, low contrast, uneven spacing and so
  on) appear as problems on their lines.
- **Colour swatches.** A swatch and a colour picker next to every `#hex`
  colour.

The extension runs the `kaku` command-line tool, so install that first:

```sh
brew install loalf/tap/kaku
```

It needs a kaku newer than 0.1.1, which reads drawings from standard input
(`--stdin-filename`), prints lint findings as JSON (`lint --format json`)
and maps layers to source lines (`--layers`).

## Settings

| Setting | Default | |
|---|---|---|
| `kaku.path` | `kaku` | The kaku executable |
| `kaku.preview.updateOn` | `change` | `change` re-renders as you type; `save` only when you save |
| `kaku.preview.delay` | `300` | How long to wait after the last change before re-rendering (ms) |
| `kaku.preview.scale` | `2` | Render scale (2 stays sharp on high-density screens) |
| `kaku.preview.maxSize` | `4000` | Longest side of the preview image, in pixels |
| `kaku.lint.enable` | `true` | Show lint findings as problems |
| `kaku.lint.hints` | `true` | Include hints, not only errors and warnings |
| `kaku.fonts.download` | `true` | Let kaku download fonts it cannot find |

Fonts that kaku downloads, and any warnings about them, are logged in the
*Kaku* output channel.

## Development

```sh
cd vscode
npm install
npm run compile          # or: npm run watch
npm run test:unit        # the CLI glue, without VS Code
npm run test:integration # in a downloaded VS Code, against ../target/release/kaku
npm run package          # kaku-<version>.vsix
```

To try it out, open this folder in VS Code and press <kbd>F5</kbd>, or
install the `.vsix` with `code --install-extension kaku-0.1.0.vsix`.
`KAKU_PATH` sets the kaku executable that the integration tests use.
