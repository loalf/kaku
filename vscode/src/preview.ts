import { readFileSync } from 'node:fs';
import { readFile, unlink } from 'node:fs/promises';
import * as os from 'node:os';
import * as path from 'node:path';
import * as vscode from 'vscode';
import {
  activeTheme,
  errorPlace,
  errorText,
  EXPORTS,
  exportArgs,
  exportName,
  ExportFormat,
  isExportFormat,
  LayerMap,
  listArgs,
  parseLayers,
  parseList,
  parseThemes,
  fontCopyArgs,
  fontListArgs,
  fontSampleArgs,
  parseTokenEdit,
  renderArgs,
  Target,
  tokenEditArgs,
  tokenListArgs,
} from './cli';
import { showMissing } from './lint';
import { Cancelled, KakuNotFound, fontDownload, runKaku, stdinFileName, workingDir } from './runner';

/** A preview opened beside the code, with Open Preview. */
export const VIEW_TYPE = 'kaku.preview';
/** The preview a drawing opens in by default, in place of the code. */
export const EDITOR_VIEW_TYPE = 'kaku.previewEditor';

/** What a preview remembers across reloads (kept by the webview). */
interface SavedState {
  uri: string;
  target?: string;
  theme?: string;
}

/** Messages from the webview. */
type FromView =
  | { type: 'ready'; saved?: { target?: string; theme?: string } }
  | { type: 'target'; id: string }
  | { type: 'theme'; name: string }
  | { type: 'openSource' }
  | { type: 'showProblems' }
  | { type: 'reveal'; line: number; focus: boolean; source?: string }
  | { type: 'select'; line: number }
  | { type: 'copy'; text: string; done: string }
  | { type: 'export'; format: ExportFormat; node?: string; name: string }
  | { type: 'revealFile'; path: string }
  | { type: 'detail'; id: number; gen: number; x: number; y: number; w: number; h: number; scale: number }
  | { type: 'tokensOpen'; open: boolean }
  | { type: 'tryTokens'; tokens: string[] }
  | { type: 'setToken'; token: string; undo?: string; label: string; isUndo?: boolean }
  | { type: 'fonts' }
  | { type: 'fontSample'; family: string }
  | { type: 'copyFont'; family: string }
  | { type: 'openFonts' };

/** What the preview's host can do, for its menu to offer. */
const CAPABILITIES = { goToLine: true, revealFile: true, penpot: true, detail: true, editTokens: true, fonts: true };

/** The outcome of an export from the preview's menu, as tests see it. */
export interface ExportResult {
  uri: vscode.Uri;
  ok: boolean;
  /** The file written. */
  path?: string;
  error?: string;
}

/** The outcome of a render, as tests and the API see it. */
export interface RenderResult {
  uri: vscode.Uri;
  ok: boolean;
  /** PNG size in bytes when it rendered; the error otherwise. */
  bytes?: number;
  error?: string;
  /** The layer map that came with the image. */
  layers?: LayerMap;
}

let renderCount = 0;

/** A fresh temporary file for one render's layer map. */
function layersFile(): string {
  return path.join(os.tmpdir(), `kaku-layers-${process.pid}-${++renderCount}.json`);
}

/** One preview panel, showing one drawing. */
class Preview implements vscode.Disposable {
  private target: string | undefined;
  private theme: string | undefined;
  private timer: NodeJS.Timeout | undefined;
  private rendering: AbortController | undefined;
  /** The closer look being rendered, if any. */
  private detailing: AbortController | undefined;
  private listing: AbortController | undefined;
  /** Whether the last list had the drawing's pages and boards: not when it didn't compile. */
  private listed = false;
  /** Token values the Tokens drawer is trying, not yet written (`SET:NAME=VALUE`). */
  private trying: string[] = [];
  /** A drawing of tried values running, and whether newer ones wait for it. */
  private tryRunning = false;
  private tryAgain = false;
  /** Whether the Tokens drawer is open: its list then follows every change. */
  private tokensOpen = false;
  private tokening: AbortController | undefined;
  /** The drawing's fonts folder, from the last font list. */
  private fontsDir: string | undefined;
  /** The files this preview exported, which its toasts may show. */
  private readonly exported = new Set<string>();
  private ready = false;
  private readonly disposables: vscode.Disposable[] = [];

  constructor(
    private readonly manager: PreviewManager,
    readonly panel: vscode.WebviewPanel,
    readonly uri: vscode.Uri,
    state?: SavedState,
    /** Whether it is the drawing's editor (its tab is the file's) or a panel beside one. */
    readonly isEditor = false,
  ) {
    this.target = state?.target;
    this.theme = state?.theme;
    if (!isEditor) {
      panel.title = `Preview ${basename(uri)}`;
    }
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
        if (m.saved && this.target === undefined && this.theme === undefined) {
          // A preview editor reopened after a reload: the webview kept what
          // was shown.
          this.target = m.saved.target;
          this.theme = m.saved.theme;
        }
        this.post({ type: 'init', state: this.state(), capabilities: CAPABILITIES });
        this.problems();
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
      case 'reveal':
        if (m.source) {
          await this.revealIn(vscode.Uri.file(m.source), m.line);
        } else {
          await this.reveal(m.line, m.focus);
        }
        break;
      case 'select':
        this.select(m.line);
        break;
      case 'showProblems':
        await vscode.commands.executeCommand('workbench.actions.view.problems');
        break;
      case 'openSource':
        await vscode.window.showTextDocument(await this.document(), {
          viewColumn: this.codeColumn(),
          preserveFocus: false,
        });
        break;
      case 'copy':
        await vscode.env.clipboard.writeText(String(m.text));
        this.post({ type: 'toast', kind: 'ok', text: String(m.done) });
        break;
      case 'export':
        if (isExportFormat(m.format)) {
          await this.exportAs(m.format, m.node, String(m.name));
        }
        break;
      case 'detail':
        await this.detail(m);
        break;
      case 'tokensOpen':
        this.tokensOpen = !!m.open;
        if (this.tokensOpen) {
          void this.tokens();
        }
        break;
      case 'tryTokens':
        this.trying = Array.isArray(m.tokens) ? m.tokens.map(String) : [];
        await this.tryNow();
        break;
      case 'setToken':
        await this.setToken(m);
        break;
      case 'fonts':
        await this.fonts();
        break;
      case 'fontSample':
        await this.fontSample(String(m.family));
        break;
      case 'copyFont':
        await this.copyFont(String(m.family));
        break;
      case 'openFonts':
        await this.openFonts();
        break;
      case 'revealFile':
        if (this.exported.has(m.path)) {
          await vscode.commands.executeCommand('revealFileInOS', vscode.Uri.file(m.path));
        }
        break;
    }
  }

  /**
   * Ask where to save, then export layer `node` as an image, or the whole
   * drawing for Penpot or Figma, from the text in the editor and in the
   * theme shown. `name` is the file's name without its extension.
   */
  async exportAs(format: ExportFormat, node: string | undefined, name: string, output?: vscode.Uri): Promise<void> {
    const { ext, label } = EXPORTS[format];
    const image = format === 'png' || format === 'jpeg' || format === 'svg';
    // An image of no layer is of what the preview shows: its page or board.
    node ??= image ? this.target : undefined;
    const doc = await this.document();
    if (!output) {
      output = await vscode.window.showSaveDialog({
        defaultUri: vscode.Uri.joinPath(this.folder(), exportName(name, ext)),
        filters: { [label]: [ext.split('.').pop() ?? ext] },
        saveLabel: 'Export',
        title: image ? `Export ${name} as ${format.toUpperCase()}` : `Export ${basename(this.uri)} for ${format === 'penpot' ? 'Penpot' : 'Figma'}`,
      });
    }
    if (!output) {
      return;
    }
    const file = basename(output);
    this.post({ type: 'toast', kind: 'busy', text: `Exporting ${file}…` });
    const args = exportArgs({
      fileName: stdinFileName(doc),
      themes: this.themes(),
      fontDownload: fontDownload(),
      format,
      node,
      output: output.fsPath,
    });
    let error: string | undefined;
    try {
      const result = await runKaku(args, doc.getText(), workingDir(doc));
      if (result.code !== 0) {
        error = errorText(result.stderr) || `kaku could not export ${file}`;
      }
    } catch (e) {
      error = e instanceof KakuNotFound ? e.message : String(e);
    }
    if (error) {
      this.manager.log.appendLine(`export ${file}: ${error}`);
      const first = error.split('\n')[0];
      this.post({ type: 'toast', kind: 'error', text: `Could not export ${file}: ${first}` });
      this.manager.exported({ uri: this.uri, ok: false, error });
      return;
    }
    this.exported.add(output.fsPath);
    this.post({ type: 'toast', kind: 'ok', text: `Exported ${file}`, path: output.fsPath });
    this.manager.exported({ uri: this.uri, ok: true, path: output.fsPath });
  }

  /** Where exports are saved by default: the drawing's folder. */
  private folder(): vscode.Uri {
    if (this.uri.scheme === 'file') {
      return vscode.Uri.joinPath(this.uri, '..');
    }
    return vscode.workspace.workspaceFolders?.[0]?.uri ?? vscode.Uri.file(os.homedir());
  }

  /** Select line `line` (1-based) in the drawing's editor and scroll to it. */
  async reveal(line: number, focus: boolean): Promise<void> {
    const doc = await this.document();
    const text = doc.lineAt(Math.min(Math.max(line - 1, 0), doc.lineCount - 1));
    const at = new vscode.Position(text.lineNumber, text.firstNonWhitespaceCharacterIndex);
    const editor = await vscode.window.showTextDocument(doc, {
      viewColumn: this.codeColumn(),
      preserveFocus: !focus,
      selection: new vscode.Range(at, at),
    });
    editor.revealRange(text.range, vscode.TextEditorRevealType.InCenterIfOutsideViewport);
  }

  /** Select line `line` (1-based) in the drawing's code if it is on screen, without opening it. */
  select(line: number): void {
    const editor = vscode.window.visibleTextEditors.find((e) => e.document.uri.toString() === this.uri.toString());
    if (!editor) {
      return;
    }
    const doc = editor.document;
    const text = doc.lineAt(Math.min(Math.max(line - 1, 0), doc.lineCount - 1));
    const at = new vscode.Position(text.lineNumber, text.firstNonWhitespaceCharacterIndex);
    editor.selection = new vscode.Selection(at, at);
    editor.revealRange(text.range, vscode.TextEditorRevealType.InCenterIfOutsideViewport);
  }

  /** Show `line` of another file, such as one the drawing imports. */
  private async revealIn(uri: vscode.Uri, line: number): Promise<void> {
    const doc = await vscode.workspace.openTextDocument(uri);
    const text = doc.lineAt(Math.min(Math.max(line - 1, 0), doc.lineCount - 1));
    const at = new vscode.Position(text.lineNumber, text.firstNonWhitespaceCharacterIndex);
    await vscode.window.showTextDocument(doc, { viewColumn: this.codeColumn(), selection: new vscode.Range(at, at) });
  }

  /**
   * Where the drawing's code goes: the editor it is already in, else beside
   * the preview, so the two are seen together.
   */
  private codeColumn(): vscode.ViewColumn {
    const visible = vscode.window.visibleTextEditors.find((e) => e.document.uri.toString() === this.uri.toString());
    if (visible?.viewColumn) {
      return visible.viewColumn;
    }
    if (this.isEditor) {
      return vscode.ViewColumn.Beside;
    }
    return this.panel.viewColumn === vscode.ViewColumn.One ? vscode.ViewColumn.Beside : vscode.ViewColumn.One;
  }

  /** Tell the toolbar how many problems lint found in the drawing. */
  problems(): void {
    const enabled = vscode.workspace.getConfiguration('kaku').get<boolean>('lint.enable', true);
    const counts = { errors: 0, warnings: 0, hints: 0 };
    for (const d of vscode.languages.getDiagnostics(this.uri)) {
      if (d.severity === vscode.DiagnosticSeverity.Error) {
        counts.errors++;
      } else if (d.severity === vscode.DiagnosticSeverity.Warning) {
        counts.warnings++;
      } else {
        counts.hints++;
      }
    }
    this.post({ type: 'problems', enabled, ...counts });
  }

  /** Outline the layers that came from line `line` (1-based), or none. */
  highlight(line: number | undefined): void {
    this.post({ type: 'highlight', line });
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

  /** Reload the page, board and theme lists and the tokens, then render. */
  async refresh(): Promise<void> {
    await Promise.all([this.list(), this.render(), this.tokens()]);
  }

  /** The drawing's tokens, for the Tokens drawer: a drawing that doesn't parse keeps its last list. */
  private async tokens(): Promise<void> {
    this.tokening?.abort();
    const abort = (this.tokening = new AbortController());
    const doc = await this.document();
    try {
      const result = await runKaku(
        tokenListArgs({ fileName: stdinFileName(doc), themes: this.themes(), fontDownload: false, tokens: this.trying }),
        doc.getText(),
        workingDir(doc),
        abort.signal,
      );
      if (result.code !== 0 || abort.signal.aborted) {
        return;
      }
      const list = JSON.parse(result.stdout.toString('utf8'));
      this.post({ type: 'tokens', list, file: basename(this.uri) });
    } catch (e) {
      if (!(e instanceof Cancelled) && !(e instanceof KakuNotFound)) {
        this.manager.log.appendLine(`kaku token: ${e}`);
      }
    } finally {
      if (this.tokening === abort) {
        this.tokening = undefined;
      }
    }
  }

  /**
   * Give a token the value the drawer asks for: kaku checks it in every
   * theme and says which range of which line to change, and the change is
   * made as an edit of the document, so the editor shows it and Undo
   * takes it back. A token from an imported file is changed there, and
   * that file saved, since the drawing reads it from disk.
   */
  async setToken(m: Extract<FromView, { type: 'setToken' }>): Promise<boolean> {
    const doc = await this.document();
    const reply = (ok: boolean, text: string) =>
      this.post({ type: 'tokenSet', ok, text, token: m.token, undo: m.isUndo ? undefined : m.undo, label: m.label });
    let result;
    try {
      result = await runKaku(tokenEditArgs({ fileName: stdinFileName(doc), token: String(m.token) }), doc.getText(), workingDir(doc));
    } catch (e) {
      reply(false, e instanceof Error ? e.message : String(e));
      return false;
    }
    const edit = result.code === 0 ? parseTokenEdit(result.stdout.toString('utf8')) : undefined;
    if (!edit) {
      reply(false, errorText(result.stderr).replace(/^error: /, '') || 'kaku could not change this token');
      return false;
    }
    const uri = edit.file ? vscode.Uri.file(edit.file) : this.uri;
    const change = new vscode.WorkspaceEdit();
    change.replace(uri, new vscode.Range(edit.line - 1, edit.start, edit.line - 1, edit.end), edit.text);
    if (!(await vscode.workspace.applyEdit(change))) {
      reply(false, `Could not change ${basename(uri)}`);
      return false;
    }
    // Written: nothing left to try for it.
    const key = String(m.token).split('=')[0];
    this.trying = this.trying.filter((t) => t.split('=')[0] !== key);
    if (edit.file) {
      await (await vscode.workspace.openTextDocument(uri)).save();
    }
    reply(true, `${m.isUndo ? 'Put back' : 'Changed'} ${m.label}${edit.file ? ` in ${basename(uri)}` : ''}`);
    return true;
  }

  /** The fonts kaku can find for the drawing, for the Tokens drawer's font picker. */
  private async fonts(): Promise<void> {
    const doc = await this.document();
    try {
      const result = await runKaku(fontListArgs({ fileName: stdinFileName(doc), fontDownload: fontDownload() }), doc.getText(), workingDir(doc));
      if (result.code !== 0) {
        this.manager.log.appendLine(`kaku fonts: ${errorText(result.stderr)}`);
        return;
      }
      const list = JSON.parse(result.stdout.toString('utf8'));
      this.fontsDir = typeof list.fontsDir === 'string' ? list.fontsDir : undefined;
      this.post({ type: 'fontList', list });
    } catch (e) {
      if (!(e instanceof KakuNotFound)) {
        this.manager.log.appendLine(`kaku fonts: ${e}`);
      }
    }
  }

  /** A font file to show `family`'s name in its own face. */
  private async fontSample(family: string): Promise<void> {
    const doc = await this.document();
    let data: string | undefined;
    try {
      const result = await runKaku(
        fontSampleArgs({ fileName: stdinFileName(doc), fontDownload: fontDownload(), family }),
        doc.getText(),
        workingDir(doc),
      );
      data = result.code === 0 && result.stdout.length > 0 ? result.stdout.toString('base64') : undefined;
    } catch {
      data = undefined;
    }
    this.post({ type: 'fontFace', family, ok: data !== undefined, data });
  }

  /** Copy a Google family into the drawing's fonts folder, so the drawing keeps it. */
  private async copyFont(family: string): Promise<void> {
    const doc = await this.document();
    this.post({ type: 'toast', kind: 'busy', text: `Copying ${family} into fonts/…` });
    try {
      const result = await runKaku(
        fontCopyArgs({ fileName: stdinFileName(doc), fontDownload: fontDownload(), family }),
        doc.getText(),
        workingDir(doc),
      );
      if (result.code !== 0) {
        this.post({ type: 'toast', kind: 'error', text: `Could not copy ${family}: ${errorText(result.stderr).replace(/^error: /, '')}` });
        return;
      }
      const files = Number(/^(\d+)/.exec(result.stdout.toString('utf8'))?.[1] ?? 0);
      this.post({ type: 'toast', kind: 'ok', text: `Copied ${family} into fonts/: ${files} file${files === 1 ? '' : 's'}` });
      await this.fonts();
    } catch (e) {
      this.post({ type: 'toast', kind: 'error', text: `Could not copy ${family}: ${e instanceof Error ? e.message : e}` });
    }
  }

  /** Show the drawing's fonts folder (made if missing) in the file manager. */
  private async openFonts(): Promise<void> {
    if (!this.fontsDir) {
      await this.fonts();
    }
    const dir = this.fontsDir ?? path.join(path.dirname(this.uri.fsPath), 'fonts');
    const uri = vscode.Uri.file(dir);
    try {
      await vscode.workspace.fs.createDirectory(uri);
      await vscode.commands.executeCommand('revealFileInOS', uri);
    } catch (e) {
      this.post({ type: 'toast', kind: 'error', text: `Could not open ${dir}: ${e instanceof Error ? e.message : e}` });
    }
  }

  private async document(): Promise<vscode.TextDocument> {
    return vscode.workspace.openTextDocument(this.uri);
  }

  private async list(): Promise<void> {
    this.listing?.abort();
    const abort = (this.listing = new AbortController());
    const doc = await this.document();
    let themes = parseThemes(doc.getText());
    let active = activeTheme(doc.getText());
    try {
      const result = await runKaku(
        listArgs({ fileName: stdinFileName(doc), themes: this.themes(), fontDownload: false }),
        doc.getText(),
        workingDir(doc),
        abort.signal,
      );
      // A drawing that doesn't compile keeps its last lists.
      const listed = result.code === 0 ? result.stdout.toString('utf8') : undefined;
      const targets: Target[] | undefined = listed === undefined ? undefined : parseList(listed);
      this.listed = targets !== undefined;
      // The list has the themes of the files the drawing imports too.
      if (listed !== undefined && parseThemes(listed).length > 0) {
        themes = parseThemes(listed);
        active = activeTheme(listed);
      }
      if (this.theme && !themes.includes(this.theme)) {
        this.theme = undefined;
      }
      if (targets && this.target && !targets.some((t) => t.id === this.target)) {
        this.target = undefined;
        void this.render();
      }
      this.post({ type: 'lists', targets, themes, active, state: this.state() });
    } catch (e) {
      if (!(e instanceof Cancelled) && !(e instanceof KakuNotFound)) {
        this.manager.log.appendLine(`kaku --list: ${e}`);
      }
    }
  }

  themes(): string[] {
    return this.theme ? [this.theme] : [];
  }

  /**
   * Draw the values the drawer tries: one drawing at a time, each finished,
   * then the latest values. Cancelling each for the next would show nothing
   * while a drag over a slow drawing goes on. (render() asks for the token
   * list too.)
   */
  async tryNow(): Promise<void> {
    if (this.tryRunning) {
      this.tryAgain = true;
      return;
    }
    this.tryRunning = true;
    try {
      await this.render();
    } finally {
      this.tryRunning = false;
      if (this.tryAgain) {
        this.tryAgain = false;
        void this.tryNow();
      }
    }
  }

  async render(): Promise<void> {
    this.rendering?.abort();
    const abort = (this.rendering = new AbortController());
    const doc = await this.document();
    const config = vscode.workspace.getConfiguration('kaku');
    const scale = config.get<number>('preview.scale', 2);
    const svg = config.get<boolean>('preview.svg', true);
    const mapFile = layersFile();
    if (this.tokensOpen) {
      void this.tokens();
    }
    const args = renderArgs({
      layersFile: mapFile,
      fileName: stdinFileName(doc),
      themes: this.themes(),
      fontDownload: fontDownload(),
      tokens: this.trying,
      scale,
      maxSize: config.get<number>('preview.maxSize', 4000),
      target: this.target,
      svg,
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
        const layers = parseLayers(await readFile(mapFile, 'utf8').catch(() => ''));
        if (abort.signal.aborted) {
          return;
        }
        this.post({
          type: 'image',
          format: svg ? 'svg' : 'png',
          data: result.stdout.toString('base64'),
          scale,
          layers,
          ms: Date.now() - started,
        });
        this.manager.rendered({ uri: this.uri, ok: true, bytes: result.stdout.length, layers });
        if (!this.listed) {
          // Lists are reloaded on save; a drawing fixed since the last one
          // (or opened broken) needs its pages and boards now.
          void this.list();
        }
      } else {
        const text = errorText(result.stderr) || 'kaku could not render this drawing';
        const place = errorPlace(text);
        // An error in a file the drawing imports: going to it opens that file.
        const dir = workingDir(doc);
        if (place && dir && doc.uri.scheme === 'file') {
          const full = path.resolve(dir, place.path);
          if (full !== doc.uri.fsPath) {
            place.source = full;
          }
        }
        this.post({ type: 'error', text, place });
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
      unlink(mapFile).catch(() => undefined);
    }
  }

  /**
   * Render the area the preview is zoomed in on at the zoom's own
   * resolution, as the picture it lays over the (smaller) whole one.
   */
  private async detail(m: Extract<FromView, { type: 'detail' }>): Promise<void> {
    const nums = [m.x, m.y, m.w, m.h, m.scale];
    if (!nums.every((n) => typeof n === 'number' && Number.isFinite(n)) || m.w <= 0 || m.h <= 0 || m.scale <= 0) {
      return;
    }
    this.detailing?.abort();
    const abort = (this.detailing = new AbortController());
    const doc = await this.document();
    const mapFile = layersFile();
    const args = renderArgs({
      layersFile: mapFile,
      fileName: stdinFileName(doc),
      themes: this.themes(),
      fontDownload: fontDownload(),
      tokens: this.trying,
      scale: Math.min(m.scale, 32),
      maxSize: vscode.workspace.getConfiguration('kaku').get<number>('preview.maxSize', 4000),
      target: this.target,
      crop: `${m.x.toFixed(3)},${m.y.toFixed(3)},${m.w.toFixed(3)}x${m.h.toFixed(3)}`,
    });
    try {
      const result = await runKaku(args, doc.getText(), workingDir(doc), abort.signal);
      const area = parseLayers(await readFile(mapFile, 'utf8').catch(() => ''));
      if (!abort.signal.aborted && result.code === 0 && result.stdout.length > 0 && area) {
        this.post({
          type: 'detail',
          id: m.id,
          gen: m.gen,
          data: result.stdout.toString('base64'),
          area: { x: area.x, y: area.y, width: area.width, height: area.height, scale: area.scale },
        });
      }
    } catch {
      // The whole picture is still there: a closer look is only a bonus.
    } finally {
      if (this.detailing === abort) {
        this.detailing = undefined;
      }
      unlink(mapFile).catch(() => undefined);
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
<title>kaku preview</title>
</head>
<body>
${this.manager.body}
<script nonce="${nonce}" src="${media('layers.js')}"></script>
<script nonce="${nonce}" src="${media('viewport.js')}"></script>
<script nonce="${nonce}" src="${media('tokens.js')}"></script>
<script nonce="${nonce}" src="${media('preview.js')}"></script>
</body>
</html>`;
  }

  dispose(): void {
    clearTimeout(this.timer);
    this.rendering?.abort();
    this.detailing?.abort();
    this.listing?.abort();
    this.tokening?.abort();
    this.manager.forget(this);
    for (const d of this.disposables) {
      d.dispose();
    }
  }
}

/**
 * Opens previews, keeps them in step with their drawings, restores them. A
 * drawing opens as a preview editor by default; Open Preview adds a panel
 * beside its code. One drawing can have several.
 */
export class PreviewManager
  implements vscode.WebviewPanelSerializer, vscode.CustomTextEditorProvider, vscode.Disposable
{
  private readonly previews = new Map<string, Preview[]>();
  private readonly renders = new vscode.EventEmitter<RenderResult>();
  private readonly exports = new vscode.EventEmitter<ExportResult>();
  private readonly disposables: vscode.Disposable[] = [this.renders, this.exports];
  private onTheme: ((uri: vscode.Uri) => void) | undefined;

  /** Fires after every render of every preview. */
  readonly onDidRender = this.renders.event;
  /** Fires after every export from a preview's menu. */
  readonly onDidExport = this.exports.event;

  private page: string | undefined;

  /** The preview page's markup, shared with `kaku serve` (media/preview.html). */
  get body(): string {
    this.page ??= readFileSync(vscode.Uri.joinPath(this.extensionUri, 'media', 'preview.html').fsPath, 'utf8');
    return this.page;
  }

  constructor(
    readonly extensionUri: vscode.Uri,
    readonly log: vscode.OutputChannel,
  ) {
    this.disposables.push(
      vscode.window.registerWebviewPanelSerializer(VIEW_TYPE, this),
      vscode.window.registerCustomEditorProvider(EDITOR_VIEW_TYPE, this, {
        webviewOptions: { retainContextWhenHidden: true },
        supportsMultipleEditorsPerDocument: true,
      }),
      vscode.workspace.onDidChangeTextDocument((e) => {
        if (e.contentChanges.length > 0 && updateOn() === 'change') {
          this.each(e.document.uri, (p) => p.schedule(delay()));
        }
      }),
      vscode.window.onDidChangeTextEditorSelection((e) => {
        this.each(e.textEditor.document.uri, (p) => p.highlight(e.selections[0]?.active.line + 1));
      }),
      // A saved drawing may be imported by the others: redraw them all.
      vscode.workspace.onDidSaveTextDocument((d) => {
        if (d.languageId !== 'kaku') {
          return;
        }
        for (const list of this.previews.values()) {
          for (const p of list) {
            void p.refresh();
          }
        }
      }),
      vscode.workspace.onDidChangeConfiguration((e) => {
        if (e.affectsConfiguration('kaku')) {
          for (const list of this.previews.values()) {
            for (const p of list) {
              p.problems();
              void p.render();
            }
          }
        }
      }),
      vscode.languages.onDidChangeDiagnostics((e) => {
        for (const uri of e.uris) {
          this.each(uri, (p) => p.problems());
        }
      }),
    );
  }

  private list(uri: vscode.Uri): Preview[] {
    return this.previews.get(uri.toString()) ?? [];
  }

  private each(uri: vscode.Uri, f: (p: Preview) => void): void {
    for (const p of this.list(uri)) {
      f(p);
    }
  }

  /** Called when a preview's theme changes (the linter follows it). */
  onThemeChanged(f: (uri: vscode.Uri) => void): void {
    this.onTheme = f;
  }

  rendered(r: RenderResult): void {
    this.renders.fire(r);
  }

  exported(r: ExportResult): void {
    this.exports.fire(r);
  }

  /** Export from the first preview of `uri`, as its menu does, to `output` (no dialog). */
  async exportAs(uri: vscode.Uri, format: ExportFormat, node: string | undefined, output: vscode.Uri): Promise<void> {
    await this.list(uri)[0]?.exportAs(format, node, basename(output), output);
  }

  /** Give a token a value from the preview of `uri`, as its Tokens drawer does. */
  async setToken(uri: vscode.Uri, token: string): Promise<boolean> {
    const p = this.list(uri)[0];
    return p ? p.setToken({ type: 'setToken', token, label: token.split('=')[0] }) : false;
  }

  themeChanged(uri: vscode.Uri): void {
    this.onTheme?.(uri);
  }

  /** Do what a click on a layer of line `line` in the preview of `uri` does. */
  async reveal(uri: vscode.Uri, line: number, focus: boolean): Promise<void> {
    await this.list(uri)[0]?.reveal(line, focus);
  }

  /** What a click on a layer does: select its line in the code, if it is open. */
  select(uri: vscode.Uri, line: number): void {
    this.list(uri)[0]?.select(line);
  }

  /** The themes the preview of `doc` applies, for the linter to use too. */
  themesFor(doc: vscode.TextDocument): string[] {
    return this.list(doc.uri)[0]?.themes() ?? [];
  }

  /**
   * Show the preview of `uri` in `column`. Beside the code, one already in
   * another group (the drawing's preview editor, say) is brought forward
   * where it is.
   */
  show(uri: vscode.Uri, column: vscode.ViewColumn): void {
    const list = this.list(uri);
    if (column === vscode.ViewColumn.Beside) {
      const here = vscode.window.activeTextEditor?.viewColumn;
      const other = list.find((p) => p.panel.viewColumn !== here);
      if (other) {
        other.panel.reveal(other.panel.viewColumn, true);
        return;
      }
    } else {
      const panel = list.find((p) => !p.isEditor)?.panel;
      if (panel) {
        panel.reveal(column, true);
        return;
      }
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

  /** A drawing opened in its preview editor. */
  resolveCustomTextEditor(document: vscode.TextDocument, panel: vscode.WebviewPanel): void {
    this.add(new Preview(this, panel, document.uri, undefined, true));
  }

  private add(p: Preview): void {
    const key = p.uri.toString();
    this.previews.set(key, [...this.list(p.uri), p]);
  }

  forget(p: Preview): void {
    const key = p.uri.toString();
    const rest = this.list(p.uri).filter((q) => q !== p);
    if (rest.length > 0) {
      this.previews.set(key, rest);
    } else {
      this.previews.delete(key);
    }
  }

  dispose(): void {
    for (const list of [...this.previews.values()]) {
      for (const p of list) {
        p.panel.dispose();
      }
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
