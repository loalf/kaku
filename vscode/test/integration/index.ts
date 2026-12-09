// Integration tests, run inside VS Code by runIntegration.ts.
import * as assert from 'node:assert/strict';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import * as os from 'node:os';
import * as path from 'node:path';
import * as vscode from 'vscode';
import type { KakuApi } from '../../src/extension';
import type { ExportResult, RenderResult } from '../../src/preview';

const TIMEOUT = 30_000;

function fixture(name: string): vscode.Uri {
  return vscode.Uri.joinPath(vscode.workspace.workspaceFolders![0].uri, name);
}

/** Wait until `get` returns something, re-checking whenever `event` fires. */
function waitFor<T, E>(event: vscode.Event<E>, get: (e?: E) => T | undefined, what: string): Promise<T> {
  return new Promise((resolve, reject) => {
    const now = get();
    if (now !== undefined) {
      resolve(now);
      return;
    }
    const timer = setTimeout(() => {
      sub.dispose();
      reject(new Error(`timed out waiting for ${what}`));
    }, TIMEOUT);
    const sub = event((e) => {
      const v = get(e);
      if (v !== undefined) {
        clearTimeout(timer);
        sub.dispose();
        resolve(v);
      }
    });
  });
}

function diagnostics(uri: vscode.Uri, match: (d: vscode.Diagnostic) => boolean, what: string) {
  return waitFor(
    vscode.languages.onDidChangeDiagnostics,
    () => vscode.languages.getDiagnostics(uri).find(match),
    what,
  );
}

function nextRender(api: KakuApi, uri: vscode.Uri, what: string): Promise<RenderResult> {
  return waitFor(
    api.previews.onDidRender,
    (r) => (r && r.uri.toString() === uri.toString() ? r : undefined),
    `${what} of ${uri.path}`,
  );
}

const tests: [string, (api: KakuApi) => Promise<void>][] = [
  [
    'a drawing opens as its preview, and Go to line shows the code beside it',
    async (api) => {
      const uri = fixture('pot.kaku');
      const rendered = nextRender(api, uri, 'the render of the preview editor');
      await vscode.commands.executeCommand('vscode.open', uri);
      const r = await rendered;
      assert.ok(r.ok, r.error);
      const tab = vscode.window.tabGroups.activeTabGroup.activeTab;
      assert.ok(tab?.input instanceof vscode.TabInputCustom, 'a custom editor tab');
      assert.equal(tab.input.viewType, 'kaku.previewEditor');
      assert.equal(tab.input.uri.toString(), uri.toString());
      // The preview is the editor: there is no code editor yet.
      assert.equal(vscode.window.visibleTextEditors.length, 0);

      // A click on a layer leaves the code closed.
      api.previews.select(uri, 7);
      assert.equal(vscode.window.visibleTextEditors.length, 0, 'a click does not open the code');

      // Go to line opens the code beside it, on the layer's line.
      await api.previews.reveal(uri, 7, false);
      const code = vscode.window.visibleTextEditors.find((e) => e.document.uri.toString() === uri.toString());
      assert.ok(code, 'the code is shown');
      assert.notEqual(code.viewColumn, tab.group.viewColumn, 'beside the preview');
      assert.equal(code.selection.active.line, 6);
      const stays = vscode.window.tabGroups.all.some((g) =>
        g.tabs.some((t) => t.input instanceof vscode.TabInputCustom && t.input.uri.toString() === uri.toString()),
      );
      assert.ok(stays, 'the preview stays open');
      await vscode.commands.executeCommand('workbench.action.closeAllEditors');
    },
  ],
  [
    'lint findings become problems on their lines',
    async () => {
      const uri = fixture('contrast.kaku');
      const doc = await vscode.workspace.openTextDocument(uri);
      assert.equal(doc.languageId, 'kaku');
      await vscode.window.showTextDocument(doc);
      const d = await diagnostics(uri, (d) => d.message.includes('low contrast'), 'a contrast warning');
      assert.equal(d.severity, vscode.DiagnosticSeverity.Warning);
      assert.equal(d.range.start.line, 2);
      assert.equal(d.range.start.character, 2);
      assert.match(d.message, /^B\/Faint: /);
      assert.equal(d.source, 'kaku');
    },
  ],
  [
    'the preview renders the drawing, images included, and follows edits',
    async (api) => {
      const uri = fixture('pot.kaku');
      const doc = await vscode.workspace.openTextDocument(uri);
      const editor = await vscode.window.showTextDocument(doc);
      const first = nextRender(api, uri, 'the first render');
      await vscode.commands.executeCommand('kaku.showPreviewToSide');
      const ok = await first;
      assert.ok(ok.ok, ok.error);
      assert.ok((ok.bytes ?? 0) > 1000, `a picture of ${ok.bytes} bytes`);

      // The layer map that click-to-source uses comes with the image.
      const body = ok.layers?.layers.find((l) => l.path === 'Cooking pot/Pot/Body');
      assert.deepEqual(
        body && [body.line, body.x, body.y, body.width, body.height],
        [7, 90, 172, 220, 152],
      );
      // An SVG, by default: a unit of it per canvas unit.
      assert.equal(ok.layers?.scale, 1);

      // A click on it selects its line in the code, which is open.
      api.previews.select(uri, 7);
      assert.equal(editor.selection.active.line, 6);
      assert.equal(editor.selection.active.character, 4);

      // An unsaved mistake: the preview reports it and lint marks the line.
      const broken = nextRender(api, uri, 'the render of the broken drawing');
      await editor.edit((e) => e.insert(new vscode.Position(doc.lineCount, 0), 'blob X\n'));
      const bad = await broken;
      assert.equal(bad.ok, false);
      assert.match(bad.error ?? '', /unknown keyword 'blob'/);
      const d = await diagnostics(uri, (d) => d.message.includes("unknown keyword 'blob'"), 'a syntax error');
      assert.equal(d.severity, vscode.DiagnosticSeverity.Error);
      assert.equal(d.range.start.line, doc.lineCount - 2);

      // Fixed again: renders.
      const fixed = nextRender(api, uri, 'the render after undo');
      await vscode.commands.executeCommand('undo');
      const good = await fixed;
      assert.ok(good.ok, good.error);
      await vscode.commands.executeCommand('workbench.action.files.revert');
    },
  ],
  [
    'the menu exports a layer or the page as an image and the drawing for Penpot',
    async (api) => {
      const uri = fixture('pot.kaku');
      const rendered = nextRender(api, uri, 'the render of the preview editor');
      await vscode.commands.executeCommand('vscode.open', uri);
      const r = await rendered;
      assert.ok(r.ok, r.error);
      const body = r.layers?.layers.find((l) => l.path === 'Cooking pot/Pot/Body');
      assert.ok(body, 'the body is in the layer map');
      const dir = await mkdtemp(path.join(os.tmpdir(), 'kaku-export-'));
      try {
        const exported = (what: string) =>
          waitFor<ExportResult, ExportResult>(api.previews.onDidExport, (e) => e, what);
        const png = vscode.Uri.file(path.join(dir, 'Body.png'));
        const image = exported('the image export');
        await api.previews.exportAs(uri, 'png', body.id, png);
        const done = await image;
        assert.ok(done.ok, done.error);
        const bytes = await readFile(png.fsPath);
        assert.equal(bytes.subarray(1, 4).toString(), 'PNG');
        // 220x152 at 1x.
        assert.deepEqual([bytes.readUInt32BE(16), bytes.readUInt32BE(20)], [220, 152]);

        // With no layer, an image is of the whole page or board shown.
        const whole = vscode.Uri.file(path.join(dir, 'pot.png'));
        const page = exported('the page export');
        await api.previews.exportAs(uri, 'png', undefined, whole);
        const all = await page;
        assert.ok(all.ok, all.error);
        const pageBytes = await readFile(whole.fsPath);
        // The page holds both boards: the pot and, beside it, Second.
        assert.deepEqual([pageBytes.readUInt32BE(16), pageBytes.readUInt32BE(20)], [700, 400]);

        const penpot = vscode.Uri.file(path.join(dir, 'pot.penpot'));
        const project = exported('the Penpot export');
        await api.previews.exportAs(uri, 'penpot', undefined, penpot);
        const built = await project;
        assert.ok(built.ok, built.error);
        assert.equal((await readFile(penpot.fsPath)).subarray(0, 2).toString(), 'PK');
      } finally {
        await rm(dir, { recursive: true, force: true });
      }
    },
  ],
  [
    'a token written from the preview changes its line in the document',
    async (api) => {
      const uri = fixture('tokens.kaku');
      const rendered = nextRender(api, uri, 'the render of the preview editor');
      await vscode.commands.executeCommand('vscode.open', uri);
      const r = await rendered;
      assert.ok(r.ok, r.error);
      // The layer map names the tokens each layer uses.
      const button = r.layers?.layers.find((l) => l.path === 'Card/Button');
      assert.deepEqual(button?.tokens, ['color.brand']);
      const doc = await vscode.workspace.openTextDocument(uri);
      const redrawn = nextRender(api, uri, 'the render after the edit');
      assert.ok(await api.previews.setToken(uri, 'Base:color.brand=#0F766E'));
      // Only the value changed, the comment kept; the edit is the document's, not yet saved.
      assert.equal(doc.lineAt(2).text, '  color color brand=#0F766E # the brand');
      assert.ok(doc.isDirty);
      assert.ok((await redrawn).ok);
      // A token in two sets needs its set; a value that isn't a colour is refused.
      assert.equal(await api.previews.setToken(uri, 'color.bg=#000000'), false);
      assert.equal(await api.previews.setToken(uri, 'Dark:color.bg=navy'), false);
      assert.ok(await api.previews.setToken(uri, 'Dark:color.bg=#000000'));
      assert.equal(doc.lineAt(7).text, '  color color bg=#000000');
      await vscode.commands.executeCommand('workbench.action.files.revert');
    },
  ],
  [
    'hex colours get swatches',
    async () => {
      const uri = fixture('pot.kaku');
      const colors = await vscode.commands.executeCommand<vscode.ColorInformation[]>(
        'vscode.executeDocumentColorProvider',
        uri,
      );
      assert.equal(colors.length, 4);
      const pot = colors[1];
      assert.deepEqual(
        [pot.color.red, pot.color.green, pot.color.blue].map((c) => Math.round(c * 255)),
        [0xe4, 0x57, 0x2e],
      );
    },
  ],
  [
    'hovers show where on lines lead, what leads to a screen, and a copy’s component lines',
    async () => {
      const uri = fixture('flows.kaku');
      const doc = await vscode.workspace.openTextDocument(uri);
      const hover = async (line: number, word: string) => {
        const col = doc.lineAt(line - 1).text.indexOf(word) + 1;
        const hovers = await vscode.commands.executeCommand<vscode.Hover[]>(
          'vscode.executeHoverProvider',
          uri,
          new vscode.Position(line - 1, col),
        );
        return hovers
          .flatMap((h) => h.contents)
          .map((c) => (typeof c === 'string' ? c : c.value))
          .join('\n');
      };
      // `on Save click go Detail …`
      const detail = await hover(7, 'Detail');
      assert.match(detail, /\*\*Detail\*\* · screen on page App · 390×844/);
      assert.match(detail, /\*\*Reached from\*\*\n- \*\*Home\*\* · \*Save\* · click/);
      // `board Home …`
      assert.match(await hover(4, 'Home'), /▶ The flow \*\*Onboarding\*\* starts here/);
      // `use Button …`
      assert.match(await hover(8, 'Button'), /\*\*Button\*\* · its copies have these lines\n\n- hover → set State=Hover/);
      // Nothing over the rest of a line.
      assert.equal(await hover(7, 'Saves'), '');
    },
  ],
];

export async function run(): Promise<void> {
  await vscode.workspace
    .getConfiguration('kaku')
    .update('path', process.env.KAKU_PATH, vscode.ConfigurationTarget.Global);
  const ext = vscode.extensions.getExtension<KakuApi>('loalf.kaku-lang');
  assert.ok(ext, 'the extension is installed');
  const api = await ext.activate();
  let failed = 0;
  for (const [name, t] of tests) {
    try {
      await t(api);
      console.log(`  ✔ ${name}`);
    } catch (e) {
      failed++;
      console.log(`  ✖ ${name}\n    ${e instanceof Error ? e.stack : e}`);
    } finally {
      // Each test starts with no editors open: a preview left by an earlier
      // test would also render the drawing, and its renders could satisfy
      // the waits of the next test. Unsaved edits are reverted first, so
      // closing never asks to save.
      for (const doc of vscode.workspace.textDocuments.filter((d) => d.isDirty)) {
        await vscode.window.showTextDocument(doc);
        await vscode.commands.executeCommand('workbench.action.files.revert');
      }
      await vscode.commands.executeCommand('workbench.action.closeAllEditors');
    }
  }
  if (failed) {
    throw new Error(`${failed} of ${tests.length} integration tests failed`);
  }
}
