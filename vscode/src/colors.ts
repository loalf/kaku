import * as vscode from 'vscode';

const HEX = /(?<![\w#])#([0-9A-Fa-f]{8}|[0-9A-Fa-f]{6}|[0-9A-Fa-f]{3,4})(?![\w])/g;

/** Colour swatches and a colour picker for `#hex` colours. */
export class ColorProvider implements vscode.DocumentColorProvider {
  provideDocumentColors(doc: vscode.TextDocument): vscode.ColorInformation[] {
    const out: vscode.ColorInformation[] = [];
    for (let i = 0; i < doc.lineCount; i++) {
      const text = doc.lineAt(i).text;
      // `# comment` lines can't hold colours (a lone `#` starts the comment).
      if (/^\s*(#(\s|$)|\/\/)/.test(text)) {
        continue;
      }
      for (const m of text.matchAll(HEX)) {
        const color = parseHex(m[1]);
        const start = m.index ?? 0;
        out.push(new vscode.ColorInformation(new vscode.Range(i, start, i, start + m[0].length), color));
      }
    }
    return out;
  }

  provideColorPresentations(color: vscode.Color): vscode.ColorPresentation[] {
    return [new vscode.ColorPresentation(toHex(color))];
  }
}

export function parseHex(hex: string): vscode.Color {
  const full = hex.length <= 4 ? [...hex].map((c) => c + c).join('') : hex;
  const n = (i: number) => parseInt(full.slice(i, i + 2), 16) / 255;
  return new vscode.Color(n(0), n(2), n(4), full.length === 8 ? n(6) : 1);
}

export function toHex(c: vscode.Color): string {
  const h = (v: number) =>
    Math.round(Math.min(1, Math.max(0, v)) * 255)
      .toString(16)
      .padStart(2, '0')
      .toUpperCase();
  return `#${h(c.red)}${h(c.green)}${h(c.blue)}${c.alpha < 1 ? h(c.alpha) : ''}`;
}
