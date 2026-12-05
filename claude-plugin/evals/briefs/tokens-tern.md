We need a proper token foundation for Tern, our appointment-booking product for physiotherapy clinics, before the team designs any more screens. Engineering will turn the tokens into CSS variables, so the names matter.

Fixed already:
- Primary brand colour: teal `#0F766E`
- Accent: amber `#F59E0B` (used for highlights, never for body text)
- Headings in Manrope, everything else in Inter

What I'd like:
- Primitives: a neutral grey scale and the brand colours.
- Semantic roles on top of them: page background, surface, text, muted text, border, primary action (and its text), focus ring, success, warning and danger.
- A spacing scale on a 4 px base, a few corner radii, and a type scale with at least five steps (display down to caption).
- Two themes, named exactly `Light` and `Dark`.
- A foundations sheet on a board called `Foundations` that documents all of it: each colour role as a swatch with its token name and hex value, the type scale with the font names and sizes, the spacing scale and the radii. It has to work in both themes.
- On the same sheet, a primary button and a text field built only from the tokens, so we can see them in use.

Save the drawing as `tern-tokens.kaku`.
