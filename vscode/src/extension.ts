import * as vscode from 'vscode';
import { ColorProvider } from './colors';
import { NotesHovers } from './hovers';
import { Linter } from './lint';
import { PreviewManager } from './preview';

/** What the extension exports, for tests. */
export interface KakuApi {
  previews: PreviewManager;
}

export function activate(context: vscode.ExtensionContext): KakuApi {
  const log = vscode.window.createOutputChannel('kaku');
  const previews = new PreviewManager(context.extensionUri, log);
  const linter = new Linter(log, (doc) => previews.themesFor(doc));
  const hovers = new NotesHovers(log);
  previews.onThemeChanged((uri) => {
    const doc = vscode.workspace.textDocuments.find((d) => d.uri.toString() === uri.toString());
    if (doc) {
      linter.schedule(doc, 0);
    }
  });

  const open = (column: (editor?: vscode.TextEditor) => vscode.ViewColumn) => (uri?: vscode.Uri) => {
    const editor = vscode.window.activeTextEditor;
    const target = uri instanceof vscode.Uri ? uri : editor?.document.uri;
    if (!target) {
      void vscode.window.showInformationMessage('Open a .kaku drawing to preview it.');
      return;
    }
    previews.show(target, column(editor));
  };

  context.subscriptions.push(
    log,
    previews,
    linter,
    vscode.languages.registerColorProvider({ language: 'kaku' }, new ColorProvider()),
    vscode.languages.registerHoverProvider({ language: 'kaku' }, hovers),
    vscode.workspace.onDidCloseTextDocument((d) => hovers.forget(d)),
    vscode.commands.registerCommand(
      'kaku.showPreview',
      open((editor) => editor?.viewColumn ?? vscode.ViewColumn.Active),
    ),
    vscode.commands.registerCommand(
      'kaku.showPreviewToSide',
      open(() => vscode.ViewColumn.Beside),
    ),
  );
  return { previews };
}

export function deactivate(): void {
  // Everything is disposed through context.subscriptions.
}
