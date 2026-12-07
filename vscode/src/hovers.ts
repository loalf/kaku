import * as vscode from 'vscode';
import { Handoff, handoffArgs, hoverMarkdown, hoverSubject, parseHandoff } from './notes';
import { Cancelled, KakuNotFound, runKaku, stdinFileName, workingDir } from './runner';

/**
 * Hovers from the drawing's note, on and when lines: over `go BOARD` or
 * `open BOARD`, the board it leads to; over a screen's name, what the
 * lines say about it; over a `use` line's component, the lines its copies
 * have. They come from `kaku handoff`, run once per version of the text;
 * a version that doesn't compile uses the last one that did.
 */
export class NotesHovers implements vscode.HoverProvider {
  /** Per document: the handoff of a version of its text, coming or come. */
  private readonly runs = new Map<string, { version: number; handoff: Promise<Handoff | undefined> }>();
  private readonly lastGood = new Map<string, Handoff>();

  constructor(private readonly log: vscode.OutputChannel) {}

  async provideHover(
    doc: vscode.TextDocument,
    pos: vscode.Position,
    token: vscode.CancellationToken,
  ): Promise<vscode.Hover | undefined> {
    const subject = hoverSubject(doc.lineAt(pos.line).text, pos.character);
    if (!subject) {
      return undefined;
    }
    const h = await this.handoff(doc);
    if (!h || token.isCancellationRequested) {
      return undefined;
    }
    const link = (line: number, file?: string) =>
      file || doc.uri.scheme !== 'file' ? undefined : doc.uri.with({ fragment: `L${line}` }).toString();
    const text = hoverMarkdown(h, subject, pos.line + 1, link);
    if (!text) {
      return undefined;
    }
    const range = new vscode.Range(pos.line, subject.start, pos.line, subject.end);
    return new vscode.Hover(new vscode.MarkdownString(text), range);
  }

  private handoff(doc: vscode.TextDocument): Promise<Handoff | undefined> {
    const key = doc.uri.toString();
    const known = this.runs.get(key);
    if (known && known.version === doc.version) {
      return known.handoff;
    }
    const handoff = this.run(doc, key);
    this.runs.set(key, { version: doc.version, handoff });
    return handoff;
  }

  private async run(doc: vscode.TextDocument, key: string): Promise<Handoff | undefined> {
    try {
      const result = await runKaku(handoffArgs(stdinFileName(doc)), doc.getText(), workingDir(doc));
      const h = result.code === 0 ? parseHandoff(result.stdout.toString('utf8')) : undefined;
      if (h) {
        this.lastGood.set(key, h);
        return h;
      }
    } catch (e) {
      if (!(e instanceof Cancelled) && !(e instanceof KakuNotFound)) {
        this.log.appendLine(`kaku handoff: ${e}`);
      }
    }
    return this.lastGood.get(key);
  }

  /** Forget a closed document's handoffs. */
  forget(doc: vscode.TextDocument): void {
    this.runs.delete(doc.uri.toString());
    this.lastGood.delete(doc.uri.toString());
  }
}
