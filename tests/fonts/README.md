# Fonts for the snapshot tests

The snapshot tests (`tests/snapshots.rs`) put these fonts in an empty font
cache and render with downloads off, so their images and measurements are
the same on every machine, whatever fonts it has installed or cached.

They are the files kaku itself downloads for the drawings in the repository:
Source Sans Pro from the Penpot repository, the others from Google Fonts. All
of them are under the [SIL Open Font License 1.1](https://openfontlicense.org),
which allows redistributing them:

| Files | Family | Source |
| --- | --- | --- |
| `source-sans-pro-*.ttf` | Source Sans Pro | Adobe, via Penpot |
| `dm-mono-*.ttf`, `dm-sans-*.ttf` | DM Mono, DM Sans | Colophon Foundry, Google Fonts |
| `figtree-*.ttf` | Figtree | Erik Kennedy, Google Fonts |
| `fraunces-*.ttf` | Fraunces | Undercase Type, Google Fonts |
| `inter-*.ttf` | Inter | Rasmus Andersson, Google Fonts |
| `jetbrains-mono-*.ttf` | JetBrains Mono | JetBrains, Google Fonts |
| `noto-sans-symbols-2-*.ttf` | Noto Sans Symbols 2 | Google |
| `plus-jakarta-sans-*.ttf` | Plus Jakarta Sans | Tokotype, Google Fonts |

Most were downloaded before kaku asked Google Fonts for every character
set (`subset=all`), so they hold only Latin characters; that is all the
drawings use them for. Noto Sans Symbols 2 is the whole font, for its
symbols.

A drawing added to the repository that needs another font fails the snapshot
test until that font is added here: render it once with kaku, which downloads
the font into its cache (`~/Library/Caches/kaku/fonts` on macOS,
`~/.cache/kaku/fonts` on Linux), and copy the file from there.
