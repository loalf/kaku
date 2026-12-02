import * as vscode from 'vscode';
import { errorText, listArgs, parseList, parseThemes, renderArgs, Target } from './cli';
import { showMissing } from './lint';
import { Cancelled, KakuNotFound, fontDownload, runKaku, stdinFileName, workingDir } from './runner';

export const VIEW_TYPE = 'kaku.preview';

/** What a preview remembers across reloads (kept by the webview). */
interface SavedState {
  uri: string;
  target?: string;
  theme?: string;
}

/** Messages from the webview. */
type FromView =
  | { type: 'ready' }
  | { type: 'target'; id: string }
  | { type: 'theme'; name: string }
  | { type: 'openSource' };

/** The outcome of a render, as tests and the API see it. */
export interface RenderResult {
  uri: vscode.Uri;
  ok: boolean;
  /** PNG size in bytes when it rendered; the error otherwise. */
  bytes?: number;
  error?: string;
}

/** One preview panel, showing one drawing. */
class Preview implements vscode.Disposable {
  private target: string | undefined;
  private theme: string | undefined;
  private timer: NodeJS.Timeout | undefined;
  private rendering: AbortController | undefined;
  private listing: AbortController | undefined;
  private ready = false;
  private readonly disposables: vscode.Disposable[] = [];

  constructor(
    private readonly manager: PreviewManager,
    readonly panel: vscode.WebviewPanel,
    readonly uri: vscode.Uri,
    state?: SavedState,
  ) {
    this.target = state?.target;
    this.theme = state?.theme;
    panel.title = `Preview ${basename(uri)}`;
    panel.webview.options = {
      enableScripts: true,
      localResourceRoots: [vscode.Uri.joinPath(manager.extensionUri, 'media')],
    };
    panel.webview.html = this.html();
    this.disposables.push(
      panel.webview.onDidReceiveMessage((m: FromView) => this.onMessage(m)),
      panel.onDidDispose(() => this.dispose()),
    );
  }

  private async onMessage(m: FromView): Promise<void> {
    switch (m.type) {
      case 'ready':
        this.ready = true;
        this.post({ type: 'init', state: this.state() });
        await this.refresh();
        break;
      case 'target':
        this.target = m.id || undefined;
        this.post({ type: 'state', state: this.state() });
        await this.render();
        break;
      case 'theme':
        this.theme = m.name || undefined;
        this.post({ type: 'state', state: this.state() });
        this.manager.themeChanged(this.uri);
        await this.render();
        break;
      case 'openSource':
        await vscode.window.showTextDocument(this.uri, {
          viewColumn: vscode.ViewColumn.One,
          preserveFocus: false,
        });
        break;
    }
  }

  private state(): SavedState {
    return { uri: this.uri.toString(), target: this.target, theme: this.theme };
  }

  private post(message: unknown): void {
    if (this.ready) {
      void this.panel.webview.postMessage(message);
    }
  }

  /** Re-render after the configured pause (or now). */
  schedule(delay: number): void {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = undefined;
      void this.render();
    }, delay);
  }

  /** Reload the page, board and theme lists, then render. */
  async refresh(): Promise<void> {
    await Promise.all([this.list(), this.render()]);
  }

  private async document(): Promise<vscode.TextDocument> {
    return vscode.workspace.openTextDocument(this.uri);
  }

  private async list(): Promise<void> {
    this.listing?.abort();
    const abort = (this.listing = new AbortController());
    const doc = await this.document();
    const themes = parseThemes(doc.getText());
    if (this.theme && !themes.includes(this.theme)) {
      this.theme = undefined;
    }
    try {
      const result = await runKaku(
        listArgs({ fileName: stdinFileName(doc), themes: this.themes(), fontDownload: false }),
        doc.getText(),
        workingDir(doc),
        abort.signal,
      );
      // A drawing that doesn't compile keeps its last lists.
      const targets: Target[] | undefined =
        result.code === 0 ? parseList(result.stdout.toString('utf8')) : undefined;
      if (targets && this.target && !targets.some((t) => t.id === this.target)) {
        this.target = undefined;
        void this.render();
      }
      this.post({ type: 'lists', targets, themes, state: this.state() });
    } catch (e) {
      if (!(e instanceof Cancelled) && !(e instanceof KakuNotFound)) {
        this.manager.log.appendLine(`kaku --list: ${e}`);
      }
    }
  }

  themes(): string[] {
    return this.theme ? [this.theme] : [];
  }

  async render(): Promise<void> {
    this.rendering?.abort();
    const abort = (this.rendering = new AbortController());
    const doc = await this.document();
    const config = vscode.workspace.getConfiguration('kaku');
    const scale = config.get<number>('preview.scale', 2);
    const args = renderArgs({
      fileName: stdinFileName(doc),
      themes: this.themes(),
      fontDownload: fontDownload(),
      scale,
      maxSize: config.get<number>('preview.maxSize', 4000),
      target: this.target,
    });
    this.post({ type: 'busy' });
    const started = Date.now();
    try {
      const result = await runKaku(args, doc.getText(), workingDir(doc), abort.signal);
      const warnings = result.stderr.trim();
      if (warnings) {
        this.manager.log.appendLine(warnings);
      }
      if (result.code === 0 && result.stdout.length > 0) {
        this.post({
          type: 'image',
          data: result.stdout.toString('base64'),
          scale,
          ms: Date.now() - started,
        });
        this.manager.rendered({ uri: this.uri, ok: true, bytes: result.stdout.length });
      } else {
        const text = errorText(result.stderr) || 'kaku could not render this drawing';
        this.post({ type: 'error', text });
        this.manager.rendered({ uri: this.uri, ok: false, error: text });
      }
    } catch (e) {
      if (e instanceof Cancelled) {
        return;
      }
      if (e instanceof KakuNotFound) {
        this.post({ type: 'error', text: e.message });
        this.manager.rendered({ uri: this.uri, ok: false, error: e.message });
        void showMissing(e);
        return;
      }
      this.post({ type: 'error', text: String(e) });
      this.manager.rendered({ uri: this.uri, ok: false, error: String(e) });
    } finally {
      if (this.rendering === abort) {
        this.rendering = undefined;
      }
    }
  }

  private html(): string {
    const webview = this.panel.webview;
    const media = (f: string) => webview.asWebviewUri(vscode.Uri.joinPath(this.manager.extensionUri, 'media', f));
    const nonce = makeNonce();
    return `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src ${webview.cspSource}; script-src 'nonce-${nonce}';">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<link rel="stylesheet" href="${media('preview.css')}">
<title>Kaku preview</title>
</head>
<body>
<header class="toolbar">
  <select id="target" title="Page or board to show"><option value="">First page</option></select>
  <select id="theme" title="Theme" hidden><option value="">Active theme</option></select>
  <span class="spacer"></span>
  <span id="status" class="status"></span>
  <button id="zoom-out" title="Zoom out">−</button>
  <button id="zoom-fit" title="Fit to window">Fit</button>
  <button id="zoom-1" title="Actual size">1:1</button>
  <button id="zoom-in" title="Zoom in">+</button>
  <button id="background" title="Checkerboard behind transparent areas">▦</button>
  <button id="source" title="Show the source">Source</button>
</header>
<main id="stage" class="stage fit">
  <img id="image" alt="" hidden>
  <div id="empty" class="empty">Rendering…</div>
</main>
<pre id="error" class="error" hidden></pre>
<script nonce="${nonce}" src="${media('preview.js')}"></script>
</body>
</html>`;
  }

  dispose(): void {
    clearTimeout(this.timer);
    this.rendering?.abort();
    this.listing?.abort();
    this.manager.forget(this);
    for (const d of this.disposables) {
      d.dispose();
    }
  }
}

/** Opens previews, keeps them in step with their drawings, restores them. */
export class PreviewManager implements vscode.WebviewPanelSerializer, vscode.Disposable {
  private readonly previews = new Map<string, Preview>();
  private readonly renders = new vscode.EventEmitter<RenderResult>();
  private readonly disposables: vscode.Disposable[] = [this.renders];
  private onTheme: ((uri: vscode.Uri) => void) | undefined;

  /** Fires after every render of every preview. */
  readonly onDidRender = this.renders.event;

  constructor(
    readonly extensionUri: vscode.Uri,
    readonly log: vscode.OutputChannel,
  ) {
    this.disposables.push(
      vscode.window.registerWebviewPanelSerializer(VIEW_TYPE, this),
      vscode.workspace.onDidChangeTextDocument((e) => {
        const p = this.previews.get(e.document.uri.toString());
        if (p && e.contentChanges.length > 0 && updateOn() === 'change') {
          p.schedule(delay());
        }
      }),
      vscode.workspace.onDidSaveTextDocument((d) => {
        const p = this.previews.get(d.uri.toString());
        if (p) {
          void p.refresh();
        }
      }),
      vscode.workspace.onDidChangeConfiguration((e) => {
        if (e.affectsConfiguration('kaku')) {
          for (const p of this.previews.values()) {
            void p.render();
          }
        }
      }),
    );
  }

  /** Called when a preview's theme changes (the linter follows it). */
  onThemeChanged(f: (uri: vscode.Uri) => void): void {
    this.onTheme = f;
  }

  rendered(r: RenderResult): void {
    this.renders.fire(r);
  }

  themeChanged(uri: vscode.Uri): void {
    this.onTheme?.(uri);
  }

  /** The themes the preview of `doc` applies, for the linter to use too. */
  themesFor(doc: vscode.TextDocument): string[] {
    return this.previews.get(doc.uri.toString())?.themes() ?? [];
  }

  show(uri: vscode.Uri, column: vscode.ViewColumn): void {
    const existing = this.previews.get(uri.toString());
    if (existing) {
      existing.panel.reveal(column, true);
      return;
    }
    const panel = vscode.window.createWebviewPanel(
      VIEW_TYPE,
      `Preview ${basename(uri)}`,
      { viewColumn: column, preserveFocus: true },
      { enableScripts: true, retainContextWhenHidden: true },
    );
    this.add(new Preview(this, panel, uri));
  }

  async deserializeWebviewPanel(panel: vscode.WebviewPanel, state: unknown): Promise<void> {
    const saved = state as SavedState | undefined;
    if (!saved?.uri) {
      panel.dispose();
      return;
    }
    this.add(new Preview(this, panel, vscode.Uri.parse(saved.uri), saved));
  }

  private add(p: Preview): void {
    this.previews.get(p.uri.toString())?.panel.dispose();
    this.previews.set(p.uri.toString(), p);
  }

  forget(p: Preview): void {
    if (this.previews.get(p.uri.toString()) === p) {
      this.previews.delete(p.uri.toString());
    }
  }

  dispose(): void {
    for (const p of [...this.previews.values()]) {
      p.panel.dispose();
    }
    for (const d of this.disposables) {
      d.dispose();
    }
  }
}

function updateOn(): string {
  return vscode.workspace.getConfiguration('kaku').get<string>('preview.updateOn', 'change');
}

function delay(): number {
  return vscode.workspace.getConfiguration('kaku').get<number>('preview.delay', 300);
}

function basename(uri: vscode.Uri): string {
  return uri.path.split('/').pop() ?? uri.path;
}

function makeNonce(): string {
  const chars = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789';
  let s = '';
  for (let i = 0; i < 32; i++) {
    s += chars.charAt(Math.floor(Math.random() * chars.length));
  }
  return s;
}
