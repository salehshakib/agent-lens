import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { NotInstalled, codexParser, findAgy, findClaude, findCodex, parseClaude, parseClaudeAccount, parseCodex, parseGemini } from '../src/limits';

test('Claude usage report gives both windows, also across a year change', () => {
  assert.deepEqual(parseClaude(JSON.stringify({
    usage_report: { rate_limits: { limits: [
      { kind: 'session', percent: 16, resets_at: '2026-12-31T04:50:00+00:00' },
      { kind: 'weekly_all', percent: 61, resets_at: '2027-01-01T01:00:00+00:00' },
    ] } },
  })), [
    { label: '5-hour', usedPercent: 16, resetsAt: Date.UTC(2026, 11, 31, 4, 50) },
    { label: 'Weekly', usedPercent: 61, resetsAt: Date.UTC(2027, 0, 1, 1) },
  ]);
  assert.equal(parseClaude('{"type":"system"}'), undefined);
  assert.equal(parseClaude('not json'), undefined);
  assert.throws(() => parseClaude('{"usage_report":{"rate_limits":null}}'), /signed in/);
});

test('Codex windows are matched by length, not position', () => {
  const reply = (rateLimits: unknown) => JSON.stringify({ id: 2, result: { rateLimits } });
  const week = { usedPercent: 8, windowDurationMins: 10_080, resetsAt: 1_799_202_038 };
  assert.deepEqual(parseCodex(reply({ primary: { usedPercent: 4, windowDurationMins: 300, resetsAt: 1_798_709_067 }, secondary: week })), [
    { label: '5-hour', usedPercent: 4, resetsAt: 1_798_709_067_000 },
    { label: 'Weekly', usedPercent: 8, resetsAt: 1_799_202_038_000 },
  ]);
  assert.deepEqual(parseCodex(reply({ primary: week, secondary: null }))?.map(limit => limit.label), ['Weekly']);
  assert.equal(parseCodex('{"id":1,"result":{}}'), undefined);
  assert.throws(() => parseCodex('{"id":2,"error":{"message":"login required"}}'), /login required/);
});

test('Accounts show email and plan, and a missing one does not hide the limits', () => {
  assert.equal(parseClaudeAccount('{\n"loggedIn":true,"email":"a@example.com","subscriptionType":"team"}'), 'a@example.com · Team');
  assert.equal(parseClaudeAccount('{"loggedIn":false}'), undefined);
  assert.equal(parseClaudeAccount(''), undefined);

  const limits = '{"id":2,"result":{"rateLimits":{"primary":{"usedPercent":4,"windowDurationMins":300}}}}';
  const inOrder = codexParser();
  assert.equal(inOrder(limits), undefined);
  assert.equal(inOrder('{"id":3,"result":{"account":{"email":"b@example.com","planType":"plus"}}}')?.account, 'b@example.com · Plus');
  const reversed = codexParser();
  assert.equal(reversed('{"id":3,"error":{"message":"unknown method"}}'), undefined);
  assert.deepEqual(reversed(limits), { limits: [{ label: '5-hour', usedPercent: 4, resetsAt: undefined }], account: undefined });
});

test('Gemini reports what is left, shown as used', () => {
  const reply = (buckets: unknown) => JSON.stringify({ status: 'SUCCESS', command: { name: 'usage', data: { groups: [{ name: 'Gemini Models', buckets }] } } });
  assert.deepEqual(parseGemini(reply([{ id: 'gemini-weekly', window: 'weekly', remaining_fraction: 0.73, reset_time: '2027-01-07T05:33:57Z' }])), [
    { label: 'Weekly', usedPercent: 27, resetsAt: Date.UTC(2027, 0, 7, 5, 33, 57) },
  ]);
  assert.deepEqual(parseGemini(reply([{ id: 'gemini-weekly', remaining_fraction: 1, reset_time: '2027-01-07T05:33:57Z' }])), [
    { label: 'Weekly', usedPercent: 0, resetsAt: undefined },
  ]);
  assert.equal(parseGemini('not json'), undefined);
  assert.throws(() => parseGemini(reply([])), /signed in/);
  assert.throws(() => parseGemini('{"status":"ERROR"}'), /signed in/);
});

test('CLIs are found in each place they install to, and a missing one is reported as not installed', t => {
  const windows = process.platform === 'win32';
  const exe = windows ? '.exe' : '';
  const home = mkdtempSync(join(tmpdir(), 'agent-lens-test-'));
  const saved = { HOME: process.env.HOME, USERPROFILE: process.env.USERPROFILE, PATH: process.env.PATH };
  t.after(() => {
    for (const [name, value] of Object.entries(saved)) {
      if (value === undefined) delete process.env[name]; else process.env[name] = value;
    }
    rmSync(home, { recursive: true });
  });
  process.env.HOME = process.env.USERPROFILE = home;
  process.env.PATH = join(home, 'npm');
  const add = (path: string) => {
    const file = join(home, path);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, '');
    return file;
  };

  for (const find of [findClaude, findCodex, findAgy]) assert.throws(find, NotInstalled);

  const agy = add(`.gemini/bin/agy${exe}`);
  assert.equal(findAgy(), agy);

  // Each later install wins over the ones before it.
  const claude = [
    `.cursor/extensions/anthropic.claude-code-2.1.0/resources/native-binary/claude${exe}`,
    `.local/bin/claude${exe}`,
    windows ? 'npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe' : 'npm/claude',
  ];
  for (const path of claude) {
    const file = add(path);
    assert.equal(findClaude(), file);
  }
  const codex = [
    `.codex/packages/app/releases/1.0.0/bin/codex${exe}`,
    windows ? 'npm/node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe' : 'npm/codex',
    `.vscode-server/extensions/openai.chatgpt-1.0.0/bin/native/codex${exe}`,
  ];
  for (const path of codex) {
    const file = add(path);
    assert.equal(findCodex(), file);
  }
});
