import * as vscode from 'vscode';
import { errorText, Finding, lintArgs, parseLint } from './cli';
import { Cancelled, KakuNotFound, fontDownload, runKaku, stdinFileName, workingDir } from './runner';

const LINT_DELAY_MS = 400;

/** Runs `kaku lint` on .kaku documents and shows the findings as problems. */
export class Linter implements vscode.Disposable {
  private readonly collection = vscode.languages.createDiagnosticCollection('kaku');
  private readonly timers = new Map<string, NodeJS.Timeout>();
  private readonly running = new Map<string, AbortController>();
  private readonly disposables: vscode.Disposable[] = [];
  private warnedMissing = false;

  constructor(
    private readonly log: vscode.OutputChannel,
    private readonly themes: (doc: vscode.TextDocument) => string[],
  ) {
    this.disposables.push(
      this.collection,
      vscode.workspace.onDidOpenTextDocument((d) => this.schedule(d, 0)),
      vscode.workspace.onDidChangeTextDocument((e) => this.schedule(e.document, LINT_DELAY_MS)),
      vscode.workspace.onDidCloseTextDocument((d) => this.forget(d)),
      // A saved drawing may be imported by the others: their findings can change.
      vscode.workspace.onDidSaveTextDocument((d) => {
        if (d.languageId === 'kaku') {
          this.lintAll();
        }
      }),
      vscode.workspace.onDidChangeConfiguration((e) => {
        if (e.affectsConfiguration('kaku')) {
          this.warnedMissing = false;
          this.lintAll();
        }
      }),
    );
    this.lintAll();
  }

  lintAll(): void {
    for (const d of vscode.workspace.textDocuments) {
      this.schedule(d, 0);
    }
  }

  schedule(doc: vscode.TextDocument, delay: number): void {
    if (doc.languageId !== 'kaku') {
      return;
    }
    const key = doc.uri.toString();
    clearTimeout(this.timers.get(key));
    if (!vscode.workspace.getConfiguration('kaku').get<boolean>('lint.enable', true)) {
      this.collection.delete(doc.uri);
      return;
    }
    this.timers.set(
      key,
      setTimeout(() => {
        this.timers.delete(key);
        void this.lint(doc);
      }, delay),
    );
  }

  private forget(doc: vscode.TextDocument): void {
    const key = doc.uri.toString();
    clearTimeout(this.timers.get(key));
    this.timers.delete(key);
    this.running.get(key)?.abort();
    this.running.delete(key);
    this.collection.delete(doc.uri);
  }

  private async lint(doc: vscode.TextDocument): Promise<void> {
    const key = doc.uri.toString();
    this.running.get(key)?.abort();
    const abort = new AbortController();
    this.running.set(key, abort);
    const version = doc.version;
    const config = vscode.workspace.getConfiguration('kaku');
    const args = lintArgs({
      fileName: stdinFileName(doc),
      themes: this.themes(doc),
      fontDownload: fontDownload(),
      hints: config.get<boolean>('lint.hints', true),
    });
    try {
      const result = await runKaku(args, doc.getText(), workingDir(doc), abort.signal);
      if (doc.isClosed || doc.version !== version) {
        return; // A newer lint is on its way.
      }
      const report = parseLint(result.stdout.toString('utf8'));
      if (!report) {
        this.log.appendLine(`kaku lint failed for ${doc.uri.fsPath}:\n${result.stderr}`);
        const msg = errorText(result.stderr) || 'kaku lint failed';
        this.collection.set(doc.uri, [
          new vscode.Diagnostic(new vscode.Range(0, 0, 0, 0), msg, vscode.DiagnosticSeverity.Error),
        ]);
        return;
      }
      if (result.stderr.trim()) {
        this.log.appendLine(result.stderr.trim());
      }
      this.collection.set(
        doc.uri,
        report.findings.map((f) => toDiagnostic(doc, f)),
      );
    } catch (e) {
      if (e instanceof Cancelled) {
        return;
      }
      if (e instanceof KakuNotFound) {
        this.collection.delete(doc.uri);
        if (!this.warnedMissing) {
          this.warnedMissing = true;
          void showMissing(e);
        }
        return;
      }
      this.log.appendLine(`kaku lint: ${e}`);
    } finally {
      if (this.running.get(key) === abort) {
        this.running.delete(key);
      }
    }
  }

  dispose(): void {
    for (const t of this.timers.values()) {
      clearTimeout(t);
    }
    for (const a of this.running.values()) {
      a.abort();
    }
    for (const d of this.disposables) {
      d.dispose();
    }
  }
}

const SEVERITY: Record<Finding['level'], vscode.DiagnosticSeverity> = {
  error: vscode.DiagnosticSeverity.Error,
  warning: vscode.DiagnosticSeverity.Warning,
  hint: vscode.DiagnosticSeverity.Information,
};

export function toDiagnostic(doc: vscode.TextDocument, f: Finding): vscode.Diagnostic {
  const line = Math.min(Math.max((f.line ?? 1) - 1, 0), Math.max(doc.lineCount - 1, 0));
  const text = doc.lineAt(line);
  // From the first character of the statement to the end of the line.
  const range = new vscode.Range(
    line,
    text.firstNonWhitespaceCharacterIndex,
    line,
    text.range.end.character,
  );
  const own = f.layer ? `${f.layer}: ${f.message}` : f.message;
  // A finding in an imported file shows on the import line, saying where.
  const message = f.imported ? `${f.imported.file}:${f.imported.line}: ${own}` : own;
  const d = new vscode.Diagnostic(range, message, SEVERITY[f.level] ?? vscode.DiagnosticSeverity.Warning);
  d.source = 'kaku';
  return d;
}

export async function showMissing(e: KakuNotFound): Promise<void> {
  const choice = await vscode.window.showWarningMessage(e.message, 'Open Settings', 'Install Instructions');
  if (choice === 'Open Settings') {
    await vscode.commands.executeCommand('workbench.action.openSettings', 'kaku.path');
  } else if (choice === 'Install Instructions') {
    await vscode.env.openExternal(vscode.Uri.parse('https://github.com/loalf/kaku#install'));
  }
}
