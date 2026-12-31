import { mkdirSync } from 'node:fs';
import * as vscode from 'vscode';
import { NotInstalled, readClaude, readCodex, readGemini, type Usage } from './limits';

const refreshMs = 60_000;

interface Source {
  name: string;
  read: (cwd: string) => Promise<Usage>;
  usage?: Usage;
  /** When `usage` was read. */
  at?: number;
  /** Set when the last read failed. Older `usage` stays on screen with its time. */
  error?: string;
  /** The CLI is not on this computer, so `error` is only a note. */
  missing?: boolean;
}

export function activate(context: vscode.ExtensionContext): void {
  const sources: Source[] = [
    { name: 'Claude', read: readClaude },
    { name: 'Codex', read: readCodex },
    { name: 'Gemini', read: readGemini },
  ];
  // Not the temp folder: on Linux it is shared, so another user could plant CLI settings there.
  const cwd = context.globalStorageUri.fsPath;
  mkdirSync(cwd, { recursive: true });
  let view: vscode.WebviewView | undefined;
  let running: Promise<unknown> | undefined;

  const post = () => void view?.webview.postMessage(
    sources.map(({ name, usage, at, error, missing }) => ({ name, ...usage, at, error, missing })));

  const refresh = () => running ??= Promise.all(sources.map(async source => {
    try {
      source.usage = await source.read(cwd);
      source.at = Date.now();
      source.error = undefined;
      source.missing = false;
    } catch (error) {
      source.error = error instanceof Error ? error.message : String(error);
      source.missing = error instanceof NotInstalled;
    }
    post();
  })).finally(() => { running = undefined; });

  const refreshIfVisible = () => { if (view?.visible) void refresh(); };
  const timer = setInterval(refreshIfVisible, refreshMs);
  // Read once at startup so the view has numbers the first time it opens.
  void refresh();

  context.subscriptions.push(
    { dispose: () => clearInterval(timer) },
    vscode.window.onDidChangeWindowState(state => { if (state.focused) refreshIfVisible(); }),
    vscode.commands.registerCommand('agentLens.refresh', () =>
      vscode.window.withProgress({ location: { viewId: 'agentLens.usage' } }, async () => { await refresh(); })),
    vscode.window.registerWebviewViewProvider('agentLens.usage', {
      resolveWebviewView(created) {
        view = created;
        const media = vscode.Uri.joinPath(context.extensionUri, 'media');
        const uri = (file: string) => created.webview.asWebviewUri(vscode.Uri.joinPath(media, file));
        created.webview.options = { enableScripts: true, localResourceRoots: [media] };
        // The page asks for its data once loaded, and again each time VS Code recreates it.
        created.webview.onDidReceiveMessage(() => { post(); refreshIfVisible(); });
        created.onDidDispose(() => { view = undefined; });
        created.webview.html = `<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src ${created.webview.cspSource}; style-src ${created.webview.cspSource};">
<link rel="stylesheet" href="${uri('usage.css')}"><title>Usage</title></head>
<body><main></main><script src="${uri('usage.js')}"></script></body></html>`;
      },
    }),
  );
}
