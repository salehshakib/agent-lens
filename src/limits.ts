import { execFile, spawn } from 'node:child_process';
import { globSync, statSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, join } from 'node:path';

export interface Limit {
  label: '5-hour' | 'Weekly';
  usedPercent: number;
  /** Epoch milliseconds. */
  resetsAt?: number;
}

export interface Usage {
  limits: Limit[];
  /** Signed-in email and plan. Undefined when the CLI does not report them. */
  account?: string;
}

const timeoutMs = 45_000;
const windows = process.platform === 'win32';
const exe = (name: string) => windows ? name + '.exe' : name;

// CLI output is external input, so every field is checked before use.
type Json = Record<string, unknown> | undefined;
const object = (value: unknown): Json =>
  typeof value === 'object' && value !== null ? value as Record<string, unknown> : undefined;

function limit(label: Limit['label'], percent: unknown, resetsAt: number): Limit | undefined {
  if (typeof percent !== 'number' || !Number.isFinite(percent)) return undefined;
  return {
    label,
    usedPercent: Math.min(100, Math.max(0, Math.round(percent))),
    resetsAt: Number.isFinite(resetsAt) && resetsAt > 0 ? resetsAt : undefined,
  };
}

function parseLine(line: string): Json {
  try {
    return object(JSON.parse(line));
  } catch {
    return undefined;
  }
}

/** One stream-json line of `claude -p /usage`. Undefined when the line is not the usage report. */
export function parseClaude(line: string): Limit[] | undefined {
  const report = object(parseLine(line)?.usage_report);
  if (!report) return undefined;
  const rows = object(report.rate_limits)?.limits;
  const find = (kind: string) => Array.isArray(rows) ? rows.map(object).find(row => row?.kind === kind) : undefined;
  const session = find('session');
  const week = find('weekly_all');
  const found = [
    limit('5-hour', session?.percent, Date.parse(String(session?.resets_at))),
    limit('Weekly', week?.percent, Date.parse(String(week?.resets_at))),
  ].filter(item => item !== undefined);
  if (!found.length) throw new Error('Claude Code returned no limits. Check that you are signed in.');
  return found;
}

/** One app-server line. Undefined when the line is not the reply to `account/rateLimits/read` (id 2). */
export function parseCodex(line: string): Limit[] | undefined {
  const message = parseLine(line);
  if (message?.id !== 2) return undefined;
  if (message.error) throw new Error(String(object(message.error)?.message ?? 'Codex could not read its limits.'));
  const limits = object(object(message.result)?.rateLimits);
  const rows = [object(limits?.primary), object(limits?.secondary)];
  const find = (minutes: number) => rows.find(row => row?.windowDurationMins === minutes);
  const session = find(300);
  const week = find(10_080);
  const found = [
    limit('5-hour', session?.usedPercent, Number(session?.resetsAt) * 1000),
    limit('Weekly', week?.usedPercent, Number(week?.resetsAt) * 1000),
  ].filter(item => item !== undefined);
  if (!found.length) throw new Error('Codex returned no limits. Check that you are signed in.');
  return found;
}

/** Output line of `agy usage --json`. Google reports what is left, and only a weekly window. */
export function parseGemini(line: string): Limit[] | undefined {
  const message = parseLine(line);
  if (!message) return undefined;
  const groups = object(object(message.command)?.data)?.groups;
  const bucket = (Array.isArray(groups) ? groups : [])
    .flatMap(group => object(group)?.buckets ?? [])
    .map(object)
    .find(row => row?.id === 'gemini-weekly');
  const left = bucket?.remaining_fraction;
  // An unused week has not started: its reset time is always seven days from now.
  const resetsAt = left === 1 ? NaN : Date.parse(String(bucket?.reset_time));
  const week = limit('Weekly', typeof left === 'number' ? (1 - left) * 100 : undefined, resetsAt);
  if (!week) throw new Error('Gemini returned no limits. Check that you are signed in to Antigravity.');
  return [week];
}

function accountText(email: unknown, plan: unknown): string | undefined {
  const parts = [email, typeof plan === 'string' ? plan.charAt(0).toUpperCase() + plan.slice(1) : undefined];
  return parts.filter(part => typeof part === 'string' && part).join(' · ') || undefined;
}

/** Output of `claude auth status --json`. */
export function parseClaudeAccount(output: string): string | undefined {
  const status = parseLine(output);
  return status?.loggedIn === true ? accountText(status.email, status.subscriptionType) : undefined;
}

/** Collects the limits (id 2) and account (id 3) replies, which can arrive in either order. */
export function codexParser(): (line: string) => Usage | undefined {
  let limits: Limit[] | undefined;
  let account: string | undefined;
  let accountDone = false;
  return line => {
    limits ??= parseCodex(line);
    const message = parseLine(line);
    if (message?.id === 3) {
      const row = object(object(message.result)?.account);
      account = accountText(row?.email, row?.planType);
      accountDone = true;
    }
    return limits && accountDone ? { limits, account } : undefined;
  };
}

const isFile = (path: string) => statSync(path, { throwIfNoEntry: false })?.isFile() ?? false;

// VS Code started from a shortcut often lacks ~/.local/bin on PATH.
function searchPath(): string[] {
  return [...(process.env.PATH ?? '').split(delimiter).filter(Boolean), join(homedir(), '.local', 'bin')];
}

/** Thrown when a CLI is not on this computer, which is normal for people who use only some of them. */
export class NotInstalled extends Error {}

/** Files matching a pattern, newest first. */
function matches(folder: string, pattern: string): string[] {
  return globSync(pattern, { cwd: folder })
    .map(path => join(folder, path))
    .filter(isFile)
    .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs);
}

// `.*` covers VS Code, Insiders, VSCodium, Cursor and the remote servers, which each use their own folder.
const inEditors = (pattern: string) => matches(homedir(), '.*/extensions/' + pattern);

export function findClaude(): string {
  // npm on Windows puts only a .cmd file on PATH, which cannot be started without a shell.
  const npm = join('node_modules', '@anthropic-ai', 'claude-code', 'bin', 'claude.exe');
  const found = searchPath().flatMap(folder =>
    windows ? [join(folder, 'claude.exe'), join(folder, npm)] : [join(folder, 'claude')]).find(isFile)
    ?? inEditors(`anthropic.claude-code-*/resources/native-binary/${exe('claude')}`)[0];
  if (!found) throw new NotInstalled('Claude Code is not installed.');
  return found;
}

/** Codex ships inside the ChatGPT extension and Codex's own package folder, and is often not on PATH. */
export function findCodex(): string {
  const npm = 'node_modules/@openai/codex/node_modules/@openai/codex-win32-*/vendor/*/bin/codex.exe';
  const found = inEditors(`openai.chatgpt-*/bin/*/${exe('codex')}`)[0]
    ?? searchPath().map(folder => join(folder, exe('codex'))).find(isFile)
    ?? (windows ? searchPath().flatMap(folder => matches(folder, npm))[0] : undefined)
    ?? matches(homedir(), `.codex/packages/*/releases/*/bin/${exe('codex')}`)[0];
  if (!found) throw new NotInstalled('Codex is not installed. It comes with the ChatGPT extension or the Codex CLI.');
  return found;
}

/** Antigravity's installer puts `agy` in ~/.gemini/bin without adding it to PATH. */
export function findAgy(): string {
  const found = [join(homedir(), '.gemini', 'bin'), ...searchPath()].map(folder => join(folder, exe('agy'))).find(isFile);
  if (!found) throw new NotInstalled('Gemini is not installed. It comes with the Antigravity CLI (agy).');
  return found;
}

/**
 * Run a CLI, send `input`, and stop it as soon as `parse` returns a value.
 * `cwd` must be private to this user: the CLIs load settings, including hooks, from the folder they start in.
 */
function read<T>(name: string, command: string, cwd: string, args: string[], input: string, parse: (line: string) => T | undefined): Promise<T> {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, { cwd, windowsHide: true, stdio: ['pipe', 'pipe', 'ignore'] });
    const finish = (settle: () => void) => {
      clearTimeout(timer);
      settle();
      child.kill();
    };
    const timer = setTimeout(() => finish(() => reject(new Error(name + ' did not answer in time.'))), timeoutMs);
    let buffer = '';
    child.stdout.setEncoding('utf8');
    child.stdout.on('data', (chunk: string) => {
      const lines = (buffer + chunk).split('\n');
      buffer = lines.pop() ?? '';
      try {
        for (const line of lines) {
          const value = parse(line);
          if (value) return finish(() => resolve(value));
        }
      } catch (error) {
        finish(() => reject(error as Error));
      }
    });
    child.on('error', () => finish(() => reject(new Error(name + ' could not be started.'))));
    child.on('close', () => finish(() => reject(new Error(name + ' did not return its limits. Check that you are signed in and that it is up to date.'))));
    child.stdin.on('error', () => undefined);
    child.stdin.write(input);
    // Codex app-server exits when stdin closes, so only Claude's is closed here.
    if (!input) child.stdin.end();
  });
}

/** The limits still show when the account cannot be read. */
function readClaudeAccount(command: string, cwd: string): Promise<string | undefined> {
  return new Promise(resolve => execFile(command, ['auth', 'status', '--json'],
    { cwd, windowsHide: true, timeout: timeoutMs }, (_error, stdout) => resolve(parseClaudeAccount(stdout))));
}

/** `/usage` is a local command: it makes no model call and uses no tokens. */
export async function readClaude(cwd: string): Promise<Usage> {
  const command = findClaude();
  const [limits, account] = await Promise.all([read('Claude Code', command, cwd, [
    '-p', '/usage', '--output-format', 'stream-json', '--verbose',
    '--tools', '', '--no-session-persistence', '--setting-sources', 'project', '--strict-mcp-config',
  ], '', parseClaude), readClaudeAccount(command, cwd)]);
  return { limits, account };
}

export async function readCodex(cwd: string): Promise<Usage> {
  const requests = [
    { id: 1, method: 'initialize', params: { clientInfo: { name: 'agent-lens', title: 'Agent Lens', version: '1' } } },
    { method: 'initialized' },
    { id: 2, method: 'account/rateLimits/read' },
    { id: 3, method: 'account/read', params: { refreshToken: false } },
  ];
  return read('Codex', findCodex(), cwd, ['app-server'],
    requests.map(request => JSON.stringify(request) + '\n').join(''), codexParser());
}

/** `usage` makes no model call. `--no-server` keeps it from leaving a background server running. */
export async function readGemini(cwd: string): Promise<Usage> {
  return { limits: await read('Gemini', findAgy(), cwd, ['--no-server', 'usage', '--json'], '', parseGemini) };
}
