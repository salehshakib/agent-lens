import assert from 'node:assert/strict';
import { link, mkdir, mkdtemp, rm, symlink, unlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, sep } from 'node:path';
import { test } from 'node:test';
import type { TestContext } from 'node:test';
import { claudeAttachmentCapability, claudeSelectionBlockPrefix, encodeClaudeChatContent } from '../src/host/adapters/claude-code/attachments';
import { claudeUserFrame } from '../src/host/adapters/claude-code/chat';
import { parseClaudeRecords } from '../src/host/adapters/claude-code/records';
import { ClaudeChatStream } from '../src/host/adapters/claude-code/stream';
import { minimumClaudeCodeVersion } from '../src/host/adapters/claude-code/version';
import type { Source } from '../src/host/adapters/types';
import { ChatAttachments } from '../src/host/chat/attachments';
import type { AttachmentPolicy } from '../src/host/chat/attachments';
import { ChatSessions } from '../src/host/chat/session';
import type { ChatAttempt, ChatEvent, ChatLaunch, ChatScope, ChatSend } from '../src/host/chat/types';
import { maxAttachmentBytes, maxChatAttachments } from '../src/shared/protocol';
import { attachmentRoutes, fixturePdf, fixturePng } from './fixtures/chat-attachment-routes';

const id = '81c41da2-0000-4000-8000-000000000033';
const turnId = '81c41da2-0000-4000-8000-000000000034';

async function workspace(t: TestContext) {
  const directory = await mkdtemp(join(tmpdir(), 'agent-lens-attachments-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const cwd = join(directory, 'workspace');
  const other = join(directory, 'other');
  const excluded = join(cwd, 'local-profile');
  await Promise.all([mkdir(cwd), mkdir(other)]);
  await mkdir(excluded);
  const policy: AttachmentPolicy = { workspaceRoot: cwd, cwd, content: true, excludedRoots: [excluded], current: () => true };
  return { cwd, other, excluded, policy };
}

test('scopes file offers to one canonical workspace and rejects excluded or linked paths', async t => {
  const { cwd, other, excluded, policy } = await workspace(t);
  const project = join(cwd, 'nested');
  const allowed = join(cwd, 'readme.txt');
  const outside = join(other, 'readme.txt');
  await mkdir(project);
  await Promise.all([allowed, outside, join(excluded, 'readme.txt'), join(cwd, '.env'), join(project, 'readme.txt')]
    .map(path => writeFile(path, 'synthetic content')));
  await mkdir(join(cwd, '.git'));
  await writeFile(join(cwd, '.git', 'readme.txt'), 'metadata');
  await symlink(other, join(cwd, 'redirect'), 'junction');
  await link(outside, join(cwd, 'hardlinked.txt'));
  const scoped: AttachmentPolicy = { ...policy, ownsPath: path => !path.startsWith(project) };
  const attachments = new ChatAttachments();
  for (const path of [outside, join(cwd, '.env'), join(cwd, '.git', 'readme.txt'), join(excluded, 'readme.txt'),
    join(project, 'readme.txt'), join(cwd, 'redirect', 'readme.txt'), join(cwd, 'hardlinked.txt'),
    `${cwd}${sep}nested${sep}..${sep}readme.txt`]) {
    await attachments.pick(0, 'reference', path, scoped);
    assert.match(attachments.view(true).result?.error ?? '', /eligible local file/);
  }
  await attachments.search(1, 'readme', scoped);
  const result = attachments.view(true).search!;
  assert.equal(result.request, 1);
  assert.deepEqual(result.offers.map(offer => offer.label), ['readme.txt']);
  const offer = result.offers[0]!;
  const foreign = new ChatAttachments();
  await foreign.add(2, offer.id, scoped);
  assert.match(foreign.view(true).result?.error ?? '', /current workspace search/);
  await attachments.add(3, offer.id, scoped);
  const chip = attachments.view(true).chips[0]!;
  assert.notEqual(chip.id, offer.id);
  assert.deepEqual(await attachments.validate([chip.id], scoped), {
    attachments: [{ kind: 'reference', path: 'readme.txt', lines: undefined, native: true }],
  });
  assert.equal(JSON.stringify(attachments.view(true)).includes(cwd), false);
  await attachments.search(4, 'no match', scoped);
  await attachments.add(5, offer.id, scoped);
  assert.match(attachments.view(true).result?.error ?? '', /current workspace search/);
  const stale = attachments.search(6, 'readme', scoped);
  await attachments.search(7, 'absent', scoped);
  await stale;
  assert.deepEqual(attachments.view(true).search, { request: 7, offers: [] });
});

test('checks attachment signatures, UTF-8, decoded size, totals and counts on the host', async t => {
  const { cwd, policy } = await workspace(t);
  const png = join(cwd, 'image.png');
  const pdf = join(cwd, 'report.pdf');
  const binary = join(cwd, 'binary.txt');
  const oversized = join(cwd, 'large.txt');
  const first = join(cwd, 'first.txt');
  const second = join(cwd, 'second.txt');
  await Promise.all([writeFile(png, 'wrong signature'), writeFile(pdf, '%PDF-1.7\nmissing trailer'),
    writeFile(binary, Buffer.from([0, 0xff])), writeFile(oversized, Buffer.alloc(maxAttachmentBytes + 1, 0x61)),
    writeFile(first, Buffer.alloc(420 * 1024, 0x61)), writeFile(second, Buffer.alloc(200 * 1024, 0x61))]);
  const attachments = new ChatAttachments();
  for (const path of [png, pdf, binary]) {
    await attachments.pick(1, 'included', path, policy);
    assert.match(attachments.view(true).result?.error ?? '', /valid PNG, PDF, or UTF-8/);
  }
  await attachments.pick(2, 'reference', oversized, policy);
  assert.match(attachments.view(true).result?.error ?? '', /512 KiB/);
  await attachments.pick(3, 'included', first, policy);
  await attachments.pick(4, 'reference', second, policy);
  assert.match(attachments.view(true).result?.error ?? '', /560 KiB total/);
  attachments.clear();
  const modified = Buffer.from(fixturePng, 'base64');
  modified[32] = modified[32]! ^ 1;
  await attachments.paste(5, modified.toString('base64'), policy);
  assert.match(attachments.view(true).result?.error ?? '', /valid PNG/);
  await attachments.paste(6, fixturePng, { ...policy, content: false });
  assert.match(attachments.view(false).result?.error ?? '', /unavailable/);
  await attachments.paste(7, fixturePng, policy);
  await writeFile(pdf, fixturePdf);
  await attachments.pick(8, 'included', pdf, policy);
  assert.equal(JSON.stringify(attachments.view(true)).includes(fixturePng), false);
  assert.deepEqual(await attachments.validate(attachments.ids, policy), { attachments: [
    { kind: 'image', bytes: Buffer.from(fixturePng, 'base64'), mime: 'image/png' },
    { kind: 'document', bytes: Buffer.from(fixturePdf), mime: 'application/pdf' },
  ] });
  for (let index = 2; index < maxChatAttachments; index++) await attachments.paste(9 + index, fixturePng, policy);
  await attachments.paste(100, fixturePng, policy);
  assert.equal(attachments.ids.length, maxChatAttachments);
  assert.match(attachments.view(true).result?.error ?? '', /up to 8/);
  const restricted = await attachments.validate(attachments.ids, { ...policy, current: () => false });
  assert.match('error' in restricted ? restricted.error : '', /workspace changed/);
});

test('reads the selected excerpt only after verifying the workspace and keeps it out of projections', async t => {
  const { cwd, other, policy } = await workspace(t);
  const path = join(cwd, 'selected.ts');
  const outside = join(other, 'selected.ts');
  await Promise.all([writeFile(path, 'on disk'), writeFile(outside, 'out of scope')]);
  const attachments = new ChatAttachments();
  let reads = 0;
  let current = true;
  const selection = { start: 2, end: 5, current: () => current, readText: () => { reads++; return 'UNSAVED EXCERPT'; } };
  await attachments.pick(1, 'included', outside, policy, selection);
  assert.equal(reads, 0);
  await attachments.pick(2, 'reference', path, { ...policy, content: false }, selection);
  assert.equal(reads, 0);
  assert.deepEqual(await attachments.validate(attachments.ids, policy), { attachments: [
    { kind: 'reference', path: 'selected.ts', lines: { start: 2, end: 5 }, native: false },
  ] });
  attachments.clear();
  await attachments.pick(3, 'included', path, policy, selection);
  assert.equal(reads, 1);
  assert.match(attachments.view(true).chips[0]?.label ?? '', /selected.ts:2.5/);
  assert.equal(JSON.stringify(attachments.view(true)).includes('UNSAVED EXCERPT'), false);
  assert.deepEqual(await attachments.validate(attachments.ids, policy), { attachments: [{ kind: 'selection', text: 'UNSAVED EXCERPT' }] });
  current = false;
  const stale = await attachments.validate(attachments.ids, policy);
  assert.match('error' in stale ? stale.error : '', /selected.ts.*changed/i);
});

test('replays all four verified Claude routes through the actual envelope and UUID acknowledgment parser', () => {
  const cwd = process.cwd();
  const launch: ChatLaunch = { owner: 'offline-fixture', resume: false, identity: { cwd, home: cwd, profile: 'fixture', provider: 'claude-code', nativeId: id } };
  assert.equal(claudeAttachmentCapability(minimumClaudeCodeVersion), 'native');
  assert.equal(claudeAttachmentCapability('2.1.332'), 'native');
  assert.equal(claudeAttachmentCapability('99.0.0'), 'native');
  assert.equal(claudeAttachmentCapability('2.1.329'), 'reference');
  for (const fixture of attachmentRoutes) {
    const input = { id: turnId, text: fixture.prompt, attachments: [fixture.attachment] };
    const envelope = JSON.parse(claudeUserFrame(input, '', 'native'));
    assert.deepEqual(envelope, { type: 'user', uuid: turnId, session_id: '', parent_tool_use_id: null,
      message: { role: 'user', content: fixture.content } }, fixture.name);
    const events: ChatEvent[] = [];
    const stream = new ClaudeChatStream(launch, event => events.push(event), assert.fail, '2.1.332');
    const read = (frame: object) => stream.read(JSON.stringify({ ...frame, session_id: id }));
    stream.begin(turnId);
    read({ type: 'system', subtype: 'init', cwd, model: 'haiku', claude_code_version: '2.1.332',
      terminal_slash_commands: [], capabilities: ['msg_lifecycle_v1'] });
    read({ ...envelope, isReplay: true, uuid: id });
    assert.equal(events.some(event => event.kind === 'ack'), false);
    read({ ...envelope, isReplay: true });
    read({ type: 'command_lifecycle', command_uuid: turnId, state: 'completed' });
    read({ type: 'result', subtype: 'success', is_error: false });
    assert.deepEqual(events.filter(event => event.kind === 'ack').map(event => event.messageId), [turnId]);
    assert.deepEqual(events.filter(event => event.kind === 'result').map(event => event.outcome), ['completed']);
    assert.equal(events.some(event => event.kind === 'tool' || event.kind === 'text'), false);
  }
});

test('encodes reference fallbacks and excludes content from Claude history projections', () => {
  const reference = { kind: 'reference', path: 'folder/a b.txt', native: true } as const;
  const message = { id: turnId, text: 'Review the code.', attachments: [reference] };
  const fallback = encodeClaudeChatContent(message, 'native');
  assert.equal(typeof fallback, 'string');
  assert.match(String(fallback), /Workspace references.*\n- "folder\/a b.txt"/);
  const selection = { kind: 'selection', text: 'PRIVATE-EXCERPT-3281' } as const;
  const content = encodeClaudeChatContent({ ...message, attachments: [reference, selection, attachmentRoutes[1]!.attachment,
    attachmentRoutes[2]!.attachment, attachmentRoutes[3]!.attachment] }, 'native');
  assert.ok(Array.isArray(content));
  assert.deepEqual(content[1], { type: 'text', text: claudeSelectionBlockPrefix + selection.text });
  const source: Source = { key: 'synthetic', provider: 'claude-code', home: 'synthetic', root: 'synthetic', path: 'synthetic',
    sessionId: id, laneId: id, kind: 'transcript', updatedAt: 0 };
  const projected = parseClaudeRecords({ type: 'user', uuid: turnId, sessionId: id,
    message: { role: 'user', content } }, source, 0);
  assert.deepEqual(projected.flatMap(event => event.kind === 'message' && event.role === 'attachment' ? [event.text] : []),
    ['Editor selection', 'Image', 'Document', 'Document']);
  for (const secret of [selection.text, fixturePng, 'TEXT-PROBE-9342']) assert.equal(JSON.stringify(projected).includes(secret), false);
  const flattened = 'Review the code.\n' + claudeSelectionBlockPrefix + selection.text;
  const lastPrompt = parseClaudeRecords({ type: 'last-prompt', lastPrompt: flattened }, source, 1);
  assert.equal(JSON.stringify(lastPrompt).includes(selection.text), false);
  assert.throws(() => encodeClaudeChatContent({ ...message, attachments: [selection] }, 'reference'), /file references only/);
  assert.throws(() => encodeClaudeChatContent({ id: turnId, text: 'Use @../private/file' }, 'native'), /@ picker/);
  assert.equal(encodeClaudeChatContent({ id: turnId, text: 'Email dev@example.com' }, 'native'), 'Email dev@example.com');
});

function conversationFixture(policy: AttachmentPolicy) {
  const scope: ChatScope = { provider: 'claude-code', profile: 'fixture', cwd: policy.cwd, home: policy.workspaceRoot };
  const writes: ChatSend[] = [];
  const recovery: ChatAttempt[] = [];
  let beforeDelivery: (() => Promise<void>) | undefined;
  let binding: { launch: ChatLaunch; emit: (event: ChatEvent) => void } | undefined;
  const chat = new ChatSessions({
    attachmentPolicy: () => policy,
    adapter: () => ({ async open(launch, emit) {
      binding = { launch, emit };
      return { attachmentCapability: 'native', async send(message) { writes.push(message); },
        async interrupt() { return id; }, async close() {} };
    } }),
    async validate() { return undefined; },
    changed() {},
    async persist(attempt, remove) {
      if (!remove) {
        recovery.push(attempt);
        await beforeDelivery?.();
      }
    },
    async checkDelivery() { return 'unknown'; },
  });
  const key = chat.create(scope);
  const view = (privateMode = false, conversation = key) => chat.view(conversation, { title: 'Fixture', privateMode })!;
  const intercept = (callback: () => Promise<void>) => { beforeDelivery = callback; };
  const ack = (message: ChatSend) => {
    const { launch, emit } = binding!;
    emit({ ...launch, kind: 'ready', nativeId: launch.identity.nativeId, capabilities: { send: true, interrupt: false, commands: [], skills: [] } });
    emit({ ...launch, kind: 'ack', turnId: message.id, messageId: message.id });
  };
  return { chat, key, view, writes, recovery, intercept, ack, scope };
}

test('rechecks changed and deleted attachments at Send after the journal step and preserves both drafts', async t => {
  const { cwd, policy } = await workspace(t);
  for (const kind of ['changed', 'deleted'] as const) {
    const fixture = conversationFixture(policy);
    const { chat, key, view, writes } = fixture;
    const path = join(cwd, `${kind}.txt`);
    await writeFile(path, 'original');
    await chat.attachment(key, { type: 'chatAttachmentPick', scope: view().attachments!.scope, request: 1, source: 'fileContent' },
      async () => ({ path }));
    const chips = view().attachments!.chips;
    assert.equal(chips.length, 1);
    fixture.intercept(() => kind === 'changed' ? writeFile(path, 'changed before write') : unlink(path));
    const draft = 'Keep this draft.';
    await chat.handle(key, { type: 'chatSend', revision: 1, text: draft, attachments: [chips[0]!.id] });
    assert.equal(writes.length, 0);
    assert.equal(view().draft, draft);
    assert.deepEqual(view().attachments?.chips, chips);
    assert.match(view().attachments?.sendError ?? '', new RegExp(`${kind}\\.txt.*${kind}`, 'i'));
    await chat.dispose();
  }
});

test('binds attachment IDs to the owning chat and clears bytes and grants on privacy changes', async t => {
  const { cwd, policy } = await workspace(t);
  const fixture = conversationFixture(policy);
  const { chat, key, view, writes, recovery, scope } = fixture;
  t.after(() => chat.dispose());
  const path = join(cwd, 'included.txt');
  await writeFile(path, 'CONVERSATION-ONLY-CONTENT');
  const other = chat.create(scope);
  const firstScope = view().attachments!.scope;
  const pick = { type: 'chatAttachmentPick', scope: firstScope, request: 1, source: 'fileContent' } as const;
  await chat.attachment(key, pick, async () => ({ path }));
  const [chip] = view().attachments!.chips;
  const send = { type: 'chatSend', revision: 1, text: 'Review the file.', attachments: [chip!.id] } as const;
  await chat.handle(other, send);
  assert.equal(writes.length, 0);
  assert.equal(view(false, other).draft, send.text);
  assert.notEqual(view(false, other).attachments?.scope, firstScope);
  assert.equal(view(true).attachments, undefined);
  let picked = false;
  await chat.attachment(key, pick, async () => { picked = true; return { path }; });
  await chat.handle(key, send);
  assert.equal(picked, false);
  assert.equal(writes.length, 0);
  assert.deepEqual(view().attachments?.chips, []);
  const newScope = view().attachments!.scope;
  assert.notEqual(newScope, firstScope);
  await chat.attachment(key, { ...pick, scope: newScope }, async () => ({ path }));
  await chat.attachment(key, { ...pick, scope: newScope, request: 2, source: 'selection' }, async () => ({ path,
    selection: { start: 1, end: 1, current: () => true, readText: () => 'EDITOR-SELECTION-ONLY' } }));
  await chat.attachment(key, { type: 'chatAttachmentPaste', scope: newScope, request: 3, png: fixturePng });
  await chat.attachment(key, { type: 'chatAttachmentSearch', scope: newScope, request: 4, query: 'included' });
  const offer = view().attachments!.search!.offers[0]!;
  await chat.attachment(key, { type: 'chatAttachmentAdd', scope: newScope, request: 5, id: offer.id });
  await chat.handle(key, { ...send, revision: 2, attachments: view().attachments!.chips.map(item => item.id) });
  assert.equal(writes.length, 1);
  assert.deepEqual(writes[0]?.attachments, [
    { kind: 'text', text: 'CONVERSATION-ONLY-CONTENT' },
    { kind: 'selection', text: 'EDITOR-SELECTION-ONLY' },
    { kind: 'image', mime: 'image/png', bytes: Buffer.from(fixturePng, 'base64') },
    { kind: 'reference', path: 'included.txt', lines: undefined, native: true },
  ]);
  for (const raw of ['CONVERSATION-ONLY-CONTENT', 'EDITOR-SELECTION-ONLY', fixturePng]) {
    assert.equal(JSON.stringify(recovery).includes(raw), false);
    assert.equal(JSON.stringify(view()).includes(raw), false);
  }
  fixture.ack(writes[0]!);
  assert.equal(view().draft, '');
  assert.deepEqual(view().attachments?.chips, []);
});
