import assert from 'node:assert/strict';
import { test } from 'node:test';
import { codexParser, parseClaude, parseClaudeAccount, parseCodex, parseGemini } from '../src/limits';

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
