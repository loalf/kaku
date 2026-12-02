# Playbook: brand identity

For logos, wordmarks, palettes, type pairings, brand sheets and style guides.
See `examples/brand-sheet.kaku` for a complete, lint-clean sheet.

## What a brand kit contains

Agree the scope first; a small business rarely needs all of it.

1. **Logo**: a mark (symbol), a wordmark, and the lockups that combine them
   (horizontal, stacked). Each in full colour, reversed (on the primary
   colour or on dark) and one colour (black, white).
2. **Clear space and minimum size**: the margin no other element may enter
   (usually a fraction of the mark, such as the height of the wordmark's
   x-height), and the smallest size at which the logo is still legible.
3. **Palette with roles**: primary, ground (background), accent, ink (text),
   one or two neutrals. Give each a role, not just a hex value, and show the
   text colours that may sit on each.
4. **Type**: a pairing of at most two families, with a specimen and the
   sizes and weights to use.
5. **Applications**: the brand in use, at real sizes. Social post, app icon,
   business card, packaging, a web header: whichever matter to the user.
6. **Misuse** (optional): stretched, recoloured, crowded, on a busy photo.

## Process

1. **Brief.** Name, what the business does, audience, three adjectives for
   the personality, competitors to stand apart from, and constraints (an
   existing colour, a required font).
2. **Directions.** Draw two to four distinct directions, each a board of the
   same size on one page: mark, wordmark, two colours and a one-line
   application. Make them truly different (geometric vs. hand-drawn, serif
   vs. grotesk, warm vs. cool), not variations of one idea. Let the user pick.
3. **Refine** the chosen direction: optical corrections, lockups, the full
   palette, the type scale.
4. **Sheet and applications**, then exports.

## Building the logo in kaku

- Build the mark from a few strong primitives (`circle`, `rect` with `r=`,
  `poly`, `path`). Keep stroke weights consistent, and keep curves smooth
  with `C`/`S` paths rather than many short segments.
- Make the mark and each lockup a **component** (`component Mark 96x96 0,0
  none`), so every placement on the sheet stays linked and the export is a
  single node. Size each component exactly to its visible content.
- Build every part that must change colour from **fills**, not strokes:
  `use` overrides set fills (`Disc=cream`), so a vein drawn as a thin `rect`
  can be recoloured in the reversed logo, while a stroked `path` cannot.
- Optical size: round shapes need to be slightly larger than square ones to
  look the same size (overshoot ~2-3%); a mark next to a wordmark usually
  looks right at about 1.5-2 times the cap height.
- Test small: export the mark at 16, 32 and 64 px (`-s` = px / mark size)
  and look. Details that vanish at 32 px don't belong in an app icon.
- **Wordmarks are text.** PNG and PDF exports embed the font, but SVG keeps
  live `<text>` that only renders where the font is installed. For a logo
  SVG to hand off, draw the final wordmark as `path`s, or deliver PDF and
  PNG and say why.

## Palette

- Start from one primary chosen for meaning and distinctiveness, then a
  ground (off-white or deep), an ink (near-black, rarely pure `#000`), and
  one accent that contrasts with the primary in hue.
- Check every text pairing you intend to allow: lint reports contrast on
  real text, so put sample text on each swatch while exploring. White on
  mid-tone orange, red or green usually fails 4.5:1.
- In a palette (`palette forest=#1F4D3A ...`) names become the Penpot
  file's library colours. Move to tokens (`references/tokens.md`) when the
  brand needs light and dark themes or feeds a product UI.

## Type

- Choose from Google Fonts unless the user supplies files (`--fonts-dir`).
  Classic pairings: a characterful serif or display face for headlines with
  a neutral sans for text (Fraunces + Figtree, Playfair Display + Inter), or
  one superfamily in two weights.
- Define the type as `style` lines with `font= size= weight= lh=`: they
  become the file's typographies.
- Show a specimen: "Aa" large, the family and role, and a real sentence.

## Exports for a brand kit

```sh
kaku brand.kaku -e brand-sheet.pdf                       # the sheet, vector
kaku brand.kaku -n Logo -b none -s 4 -e logo@4x.png      # transparent PNG
kaku brand.kaku -n Logo -b none -e logo.pdf              # vector, font embedded
kaku brand.kaku -n Mark -b none -s 10.6667 -e icon-1024.png   # 96 board -> 1024 px
kaku build brand.kaku -o brand.penpot                    # editable, with library
kaku figma brand.kaku                                    # editable in Figma
```

App icons: iOS wants a 1024 px square without transparency or rounded
corners (the system masks it), so export the icon board with its background
fill. Favicons: 16, 32, 180 (Apple touch) and 512 px PNGs, plus an SVG of
the mark (paths only).
