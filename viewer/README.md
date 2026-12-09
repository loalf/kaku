# kaku-viewer

A Mac app that shows `.kaku` drawings and `.penpot` files and redraws them
whenever they are saved, whatever editor they are written in. It has the
VS Code extension's preview: pick the page or board and the theme, zoom
and pan, point at a layer to see its path, see lint's findings from
the problems badge, and look up and edit the design tokens (*Tokens*:
the file is written when you let go of a value, and *Undo* puts it back). Right-click a layer for its `.kaku` line, to copy a reference
to it for an agent, its path or its id, to export it as PNG, JPEG or SVG,
or to export the drawing for Penpot or Figma; exports ask where to save.

Open a drawing:

- with **File → Open…** (⌘O), or the button in the window shown when none
  is open;
- by dropping it on a kaku-viewer window or its Dock icon;
- from the Finder: double-click a `.kaku` file, or **Open With →
  kaku-viewer** for a `.penpot` file;
- from a terminal: `open -a kaku-viewer drawing.kaku`.

Each drawing gets a window. Opening one again brings its window forward.

## Installing

With [Homebrew](https://brew.sh):

```sh
brew install --cask loalf/tap/kaku-viewer
```

Or download `kaku-viewer-macos.zip` from the
[latest release](https://github.com/loalf/kaku/releases/latest), unzip it
and move `kaku-viewer.app` to Applications. It runs on Apple silicon and
Intel Macs.

kaku-viewer is not signed by Apple yet, so the first time it is opened,
macOS says it cannot check it for malicious software. To open it anyway:

1. Try to open it once, and close the message.
2. In **System Settings → Privacy & Security**, click **Open Anyway** next to
   the line about kaku-viewer, and confirm.

After that it opens like any other app.

## How it works

kaku-viewer is a [Tauri](https://tauri.app) app over the kaku library
(`..`). Each window shows the page of a `kaku::serve::Server`: the same
server and page as `kaku serve`, listening on 127.0.0.1 for its one
drawing. Closing the window stops it. The page's files are in
`../src/serve/web/`; `welcome/` is the window shown with no drawing open.
The page gets the drawing as SVG and draws it; started with
`KAKU_PNG_PREVIEW=1`, it gets a PNG kaku draws, as `kaku serve --png`.

## Building

Run it from source (from the repository root):

```sh
just viewer-run docs/examples/themes.kaku
```

Build the app with the [Tauri CLI](https://v2.tauri.app/reference/cli/)
(`cargo install tauri-cli --version "^2" --locked`):

```sh
just viewer-app    # viewer/target/release/bundle/macos/kaku-viewer.app
```

`just viewer` checks formatting and lints, and builds it. CI checks
formatting and lints; a release builds the app for Apple silicon and Intel
in one, and writes the Homebrew cask, `kaku-viewer.rb`, to
`loalf/homebrew-tap`.

The app icon is `icons/kaku-viewer.kaku`, the kaku icon on the macOS icon
grid. The comment at its top says how to regenerate the icon files.
