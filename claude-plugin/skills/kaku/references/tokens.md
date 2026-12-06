# Playbook: design tokens and design systems

For token sets, light and dark themes, foundations sheets and component
libraries. `examples/design-system.kaku` is a complete, lint-clean
system. The syntax is in `cheatsheet.md`; the full rules in `kaku.md`
("Design tokens") and `spec.md` (section 11).

## Three layers

1. **Primitives**: the raw scales, named by what they are.
   `color.blue.600`, `color.gray.50`, `font.size.md`, `radius.md`,
   `space.4`. They live in a shared set (`Core`) and are never used directly
   by components.
2. **Semantic roles**: named by what they are for, pointing at primitives.
   `color.bg.canvas`, `color.bg.surface`, `color.fg.default`,
   `color.fg.muted`, `color.border.default`, `color.action.bg`. Roles that
   change with the theme live in the theme sets (`Light`, `Dark`); roles that
   don't stay in `Core`.
3. **Components** use only semantic roles and typography tokens. Switching
   theme then restyles everything, and a rebrand touches only primitives.

Keep the role list short and complete rather than long and partial. A good
starting set: canvas, surface, raised surface; default, muted and inverse
text; default and strong border; action background and foreground; and
success, warning, danger and info, each with a background and a foreground.

## Naming

- Lower-case, dot-separated, general to specific: `color.fg.muted`,
  `type.heading`, `radius.lg`.
- Numeric scales for primitives (`gray.50 ... gray.950`, `space.1 ...
  space.16` on a 4 px base), t-shirt or role names for semantic tokens.
- Use the same names the code will use. If a codebase already has tokens or
  CSS variables, mirror them instead of inventing new ones.

## Scales that work

- **Spacing**: 4 px base: 4, 8, 12, 16, 24, 32, 48, 64, 96.
- **Type**: a ratio of about 1.2-1.25 for interfaces (12, 14, 16, 20, 24,
  32, 40), larger (1.333+) for editorial and marketing. Line height about
  1.5 for body text, 1.1-1.3 for headings; choose values that give whole
  pixels (`16 * 1.5 = 24`).
- **Radius**: three or four steps (6, 10, 16, full). Nested corners: inner
  radius = outer radius - padding.
- **Colour ramps**: 10-11 steps per hue with even perceived lightness;
  neutrals slightly tinted toward the brand hue look more refined than pure
  grey.

## Themes

```
tokens Core     # primitives, typography, shared roles
tokens Light    # roles that change: bg, fg, border
tokens Dark
theme Mode/Light sets=Core,Light
theme Mode/Dark sets=Core,Dark
```

- Dark is not inverted Light: use dark grey surfaces (not pure black, except
  on OLED-first iOS designs), raise elevation with lighter surfaces instead
  of shadows, desaturate and lighten brand colours that vibrate on dark.
- Check every theme (`--theme Dark`): a shared colour can vanish, or muted
  text fail contrast, on one theme's canvas only.
- More axes are more theme groups: `Brand/Acme`, `Brand/Globex` next to
  `Mode/Light`, `Mode/Dark`; `--theme` can be given once per group.

## The foundations sheet

Document the system visually, on a board per topic or one long board:
colour (primitives, then semantic roles with their token names, the roles
shown in each theme), type (each typography token rendered with its spec:
family, size/line height, weight), spacing and radius scales, elevation, and
the components in their states (default, hover, pressed, disabled, focus,
error). Each swatch: the colour, its human name, its token name in a mono
font. Put the token name on the sheet exactly as it is in code.

## Component library

- One `component` per component, with its kinds, sizes and states as
  `variant` lines: `variant Kind=Primary Size=Medium`, `variant
  Kind=Secondary Size=Medium {color.bg.surface} stroke=...`, `variant
  State=Error Field.stroke={color.fg.danger}/2 show=Message`. In Penpot it
  is a component set, and a copy picks its variant:
  `use Button Kind=Secondary Size=Small`. `Path/Name` still groups separate components in the assets panel
  (`Icons/Search`).
- Size components to their content box: buttons 40-52 px high on the web,
  44 pt minimum touch target on iOS, 48 dp on Android.
- Name the inner layers for what they are (`Label`, `Icon`, `Value`), since
  `use` overrides and variant lines target them: `use Button 24,128
  Label="Save"`, `Label.color={color.fg.default}`.
- Nest copies for composites (a card containing a button), and rename the
  nested copy (`name=Cta`) so it can be reached (`Cta/Label="Go"`).
- Lay the library out on its own page (`page Components bg={color.bg}`,
  so the canvas follows the theme) with explicit positions, so it's tidy
  when opened in Penpot; `workflow.md`, step 3, has the rest.

## One system, many files

A design system is worth having only if every drawing uses it. Keep it in
one file, `design-system.kaku` (tokens, themes, styles, components and
their foundations sheet), and start every screen, flow or page of the
product with `import "design-system.kaku"` (see
`examples/sign-in.kaku`). The screen then holds only layout, picks the
same themes (`--theme Mode/Dark`), and changes with the system.

- Split a large system by layer if it helps: `tokens.kaku` imported by
  `components.kaku`, imported by the screens. Each file is read once.
- Don't redefine an imported name to tweak it (it is an error): change it
  in the system, or add a variant to the component.
- After changing the system, lint every file that imports it, in every
  theme: `for f in screens/*.kaku; do kaku lint "$f" --strict; kaku lint
  "$f" --theme Mode/Dark --strict; done`, then look at the ones it
  changed.

## Handing tokens to code

kaku doesn't export tokens to code; translate the token blocks one to one,
keeping names and references:

- **CSS**: `--color-bg-canvas: var(--color-gray-50);` in `:root`, and the
  Dark set under `[data-theme="dark"]` or `@media (prefers-color-scheme:
  dark)`.
- **Tailwind**: the semantic roles as theme colours pointing at the CSS
  variables.
- **SwiftUI**: an asset catalog colour per semantic role with Any/Dark
  appearances, typography as `Font` extensions.
- **Compose**: `lightColorScheme`/`darkColorScheme` from the roles.

`kaku build F.kaku -o F.penpot` also carries the tokens into Penpot, where
designers can keep editing them, and `kaku figma F.kaku` into Figma, as
variables with a mode per theme and text styles. Figma's Starter plan
allows one mode per collection, so there a file gets only the active theme.
