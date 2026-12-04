/**
 * What to render: a drawing's source as it was (rendered from standard
 * input, `name` standing for its file so fonts and images next to it are
 * found), or a file as it is now. `args` select what to show: board, page,
 * theme, background, crop.
 */
export type Shot = {
  source?: string
  file?: string
  name?: string
  args: string[]
  title?: string
}

declare module 'claude-code' {
  interface PluginState {
    'kaku': {
      /** The picture under each tool call that drew, by tool_use_id. */
      cards: Shaped<Record<string, Shot>>
      /** What the pane shows: the drawing touched last. */
      latest: Shaped<Shot | null>
      /** Bumped when the pane's file changes on disk. */
      tick: number
      /** Which proposal a question shows large, by its id; absent, the first. */
      focus: Record<string, number>
      /** How a picture is shown, by its question's or card's id: 'full' is 100%. */
      zoom: Record<string, string>
      /** The proposals of the question open now, which the pane shows large. */
      asking: Shaped<{ labels: string[]; shots: Shot[] } | null>
      /** What the pane's pickers chose for the drawing it shows, by drawingKey. */
      picked: Shaped<{ key: string; target?: string; theme?: string } | null>
    }
  }
}
