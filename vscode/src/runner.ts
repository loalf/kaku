import { spawn } from 'node:child_process';
import * as vscode from 'vscode';

export interface RunResult {
  code: number | null;
  stdout: Buffer;
  stderr: string;
}

/** Raised when the kaku executable cannot be started. */
export class KakuNotFound extends Error {
  constructor(public readonly path: string) {
    super(
      `Cannot run kaku ("${path}"). Install it with \`brew install loalf/tap/kaku\`, ` +
        'or set "kaku.path" to the executable.',
    );
  }
}

/** Raised when a run is cancelled because a newer one replaced it. */
export class Cancelled extends Error {
  constructor() {
    super('cancelled');
  }
}

export function kakuPath(): string {
  return vscode.workspace.getConfiguration('kaku').get<string>('path') || 'kaku';
}

/**
 * Run kaku with `input` on standard input. Resolves with whatever it wrote,
 * whatever its exit status; rejects only if it could not run or was aborted.
 */
export function runKaku(
  args: string[],
  input: string,
  cwd: string | undefined,
  signal?: AbortSignal,
): Promise<RunResult> {
  const exe = kakuPath();
  return new Promise((resolve, reject) => {
    if (signal?.aborted) {
      reject(new Cancelled());
      return;
    }
    const child = spawn(exe, args, { cwd, signal, windowsHide: true });
    const out: Buffer[] = [];
    const err: Buffer[] = [];
    child.stdout.on('data', (d: Buffer) => out.push(d));
    child.stderr.on('data', (d: Buffer) => err.push(d));
    child.on('error', (e: NodeJS.ErrnoException) => {
      if (e.name === 'AbortError') {
        reject(new Cancelled());
      } else if (e.code === 'ENOENT' || e.code === 'EACCES') {
        reject(new KakuNotFound(exe));
      } else {
        reject(e);
      }
    });
    child.on('close', (code) => {
      if (signal?.aborted) {
        reject(new Cancelled());
        return;
      }
      resolve({
        code,
        stdout: Buffer.concat(out),
        stderr: Buffer.concat(err).toString('utf8'),
      });
    });
    // kaku reads all of stdin before it starts; a closed pipe (it failed
    // early) surfaces through 'close' with its error on stderr.
    child.stdin.on('error', () => undefined);
    child.stdin.end(input, 'utf8');
  });
}

/** Where kaku runs: next to the file, else the workspace folder. */
export function workingDir(doc: vscode.TextDocument): string | undefined {
  if (doc.uri.scheme === 'file') {
    return vscode.Uri.joinPath(doc.uri, '..').fsPath;
  }
  return vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
}

/**
 * The file name kaku is told the text stands for. Untitled drawings get a
 * name in the working directory, so relative image paths resolve there.
 */
export function stdinFileName(doc: vscode.TextDocument): string {
  if (doc.uri.scheme === 'file') {
    return doc.uri.fsPath;
  }
  const base = doc.uri.path.split('/').pop() || 'drawing';
  return base.endsWith('.kaku') ? base : `${base}.kaku`;
}

export function fontDownload(): boolean {
  return vscode.workspace.getConfiguration('kaku').get<boolean>('fonts.download', true);
}
