// The plugin's main thread: shows the import panel and builds the layers.

import { importDocument } from './importer'

figma.showUI(__html__, { width: 360, height: 380, themeColors: true })

figma.ui.onmessage = async (msg: { type: string; doc?: unknown }) => {
  if (msg.type === 'close') {
    figma.closePlugin()
    return
  }
  if (msg.type !== 'import') return
  try {
    const result = await importDocument(msg.doc)
    const parts = [`${result.layers} layers`]
    if (result.instances) parts.push(`${result.instances} copies`)
    if (result.variables) parts.push(`${result.variables} variables`)
    figma.notify(`Imported ${parts.join(', ')}`)
    figma.ui.postMessage({ type: 'done', result })
  } catch (e) {
    figma.ui.postMessage({ type: 'error', message: e instanceof Error ? e.message : String(e) })
  }
}
