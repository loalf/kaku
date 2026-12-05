We're starting a component library for our internal admin tools and I'd like the first three components designed properly before we build them in React. Light theme only for now. Brand purple is `#6D28D9`, danger red is `#B91C1C`, and the font is IBM Plex Sans.

1. `Button`, with a `Kind` property (Primary, Secondary, Ghost, Destructive) and a `State` property (Default, Hover, Pressed, Disabled). I need every kind in every state.
2. `Input`, a text field with a label above it and helper text below, with a `State` property: Default, Focus, Error, Disabled. In Error the helper text becomes the error message.
3. `Card`, with a title, a short description and an action button, and a `Media` property: Image (a picture area on top) or None.

Lay out the variants so we can review them side by side, and add a small example board that uses all three together, say a "Create project" form in a card.

Save the drawing as `admin-components.kaku`.
