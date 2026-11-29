import { createHash, randomBytes } from 'node:crypto';
import type { BigIntStats } from 'node:fs';
import { opendir } from 'node:fs/promises';
import { extname, join, relative, sep } from 'node:path';
import { TextDecoder } from 'node:util';
import { crc32 } from 'node:zlib';
import { maxAttachmentBytes, maxAttachmentTotalBytes, maxChatAttachments, maxSearch } from '../../shared/protocol';
import type { ChatAttachmentChip, ChatAttachmentOffer, ChatAttachmentsView } from '../../shared/protocol';
import { accessError, inspectLocal, localPath, openLocalFile, pathKey, sameFile, within } from '../discovery/local-path';
import { indexPath } from '../files/paths';
import { safePath } from '../privacy/projection';
import type { ChatAttachmentContent } from './types';

export interface AttachmentPolicy {
  cwd: string;
  workspaceRoot: string;
  excludedRoots?: readonly string[];
  content: boolean;
  current(): boolean;
  /** Verify the current workbench folder for the path, including nested workspace folders. */
  ownsPath?(path: string): boolean;
}

export interface AttachmentSelection {
  /** One-based inclusive line bounds for the selected editor range. */
  start: number;
  end: number;
  text?: string;
  /** Read editor text only after the file passes the host path checks. */
  readText?(): string;
  /** Recheck the exact editor snapshot, including unsaved edits. */
  current(): boolean;
}

type Mode = ChatAttachmentChip['mode'];

interface FileSnapshot {
  state: BigIntStats;
  digest: string;
}

interface FileAttachment {
  chip: ChatAttachmentChip;
  path: string;
  file: FileSnapshot;
  selection?: AttachmentSelection;
}

interface ImageAttachment {
  chip: ChatAttachmentChip;
  png: Buffer;
}

type Entry = FileAttachment | ImageAttachment;
type Delivery = { attachments: readonly ChatAttachmentContent[] } | { error: string };

const searchEntries = 4096;
const searchDepth = 12;
const searchOffers = 32;
const pngSignature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const textExtension = /^\.(?:c|cc|cfg|conf|cpp|cs|css|csv|go|h|hpp|htm|html|ini|java|js|json|jsonl|jsx|kt|log|lua|md|mdx|mjs|php|ps1|py|rb|rs|sh|sql|svelte|swift|text|toml|ts|tsv|tsx|txt|vue|xml|yaml|yml)$/i;
const restrictedSegment = /(?:^|[\\/])(?:\.credentials?|\.secrets?|sandbox-secrets?)(?=[\\/]|$)/i;
const traversalSegment = /(?:^|[\\/])\.{1,2}(?=[\\/]|$)/;
const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });

const scopeError = 'The trusted attachment workspace changed.';
const unsupported = 'Included attachments are unavailable for this provider connection.';
const unavailable = 'The attachment is no longer available in this draft.';
const changed = 'The attachment changed. Remove it and attach it again.';
const deleted = 'The attachment was deleted. Remove it or attach another file.';
const selectionChanged = 'The editor selection changed. Remove it and attach the current selection again.';
const excluded = 'Choose an eligible local file inside this conversation’s workspace.';
const readFailed = 'The attachment could not be read safely.';
const tooLarge = 'An attachment exceeds the 512 KiB size limit.';
const totalTooLarge = 'Attachments exceed the 560 KiB total limit.';
const formatError = 'Included files must be valid PNG, PDF, or UTF-8 text.';

class AttachmentError extends Error {}

function fail(message: string): never {
  throw new AttachmentError(message);
}

function safeError(error: unknown, label?: string): string {
  const access = accessError(error);
  const reason = error instanceof AttachmentError ? error.message
    : access === 'missing' ? deleted : access === 'rejected' ? excluded : readFailed;
  if (!label) return reason;
  if (reason === deleted) return `Attachment «${label}» was deleted. Remove it or attach another file.`;
  if (reason === changed) return `Attachment «${label}» changed. Remove it and attach it again.`;
  if (reason === selectionChanged) return `Editor selection «${label}» changed. Remove it and attach the current selection again.`;
  return reason;
}

function opaqueId(): string {
  return randomBytes(32).toString('hex');
}

function isCurrent(policy: Pick<AttachmentPolicy, 'current'>): boolean {
  try {
    return policy.current();
  } catch {
    return false;
  }
}

function ensureCurrent(policy: AttachmentPolicy): void {
  if (!isCurrent(policy)) fail(scopeError);
}

function eligiblePath(path: string, root: string, policy: AttachmentPolicy): boolean {
  return within(root, path) && pathKey(root) !== pathKey(path) && Boolean(indexPath(path, root))
    && !/[\r\n\t]/.test(path) && !restrictedSegment.test(path) && (policy.ownsPath?.(path) ?? true)
    && !policy.excludedRoots?.some(excludedRoot => within(excludedRoot, path));
}

async function checkedRoot(policy: AttachmentPolicy): Promise<string> {
  ensureCurrent(policy);
  if (traversalSegment.test(policy.cwd) || traversalSegment.test(policy.workspaceRoot)) fail(scopeError);
  const cwd = localPath(policy.cwd);
  const root = localPath(policy.workspaceRoot);
  if (!cwd || !root || !within(root, cwd) || !indexPath(cwd) || restrictedSegment.test(cwd)
    || policy.excludedRoots?.some(excludedRoot => within(excludedRoot, cwd)) || policy.ownsPath?.(cwd) === false) {
    fail(scopeError);
  }
  try {
    await inspectLocal(root, 'directory');
    if (pathKey(cwd) !== pathKey(root)) await inspectLocal(cwd, 'directory');
  } catch {
    fail(scopeError);
  }
  ensureCurrent(policy);
  return cwd;
}

function relativePath(cwd: string, path: string): string {
  return relative(cwd, path).split(sep).join('/');
}

function sameState(first: BigIntStats, last: BigIntStats): boolean {
  return sameFile(first, last) && last.nlink === 1n && first.size === last.size
    && first.mtimeNs === last.mtimeNs && first.ctimeNs === last.ctimeNs;
}

async function readFile(path: string, policy: AttachmentPolicy, previous?: FileSnapshot): Promise<{ bytes: Buffer; file: FileSnapshot }> {
  try {
    return await readCheckedFile(path, policy, previous);
  } catch (error) {
    if (previous && accessError(error) === 'rejected') fail(changed);
    throw error;
  }
}

async function readCheckedFile(path: string, policy: AttachmentPolicy, previous?: FileSnapshot): Promise<{ bytes: Buffer; file: FileSnapshot }> {
  const { handle, file } = await openLocalFile(path);
  try {
    ensureCurrent(policy);
    if (previous && !sameState(previous.state, file)) fail(changed);
    if (file.size > BigInt(maxAttachmentBytes)) fail(tooLarge);
    const bytes = Buffer.alloc(Number(file.size));
    let offset = 0;
    while (offset < bytes.length) {
      const { bytesRead } = await handle.read(bytes, offset, bytes.length - offset, offset);
      if (!bytesRead) fail(changed);
      offset += bytesRead;
    }
    const after = await handle.stat({ bigint: true });
    const current = await inspectLocal(path, 'file');
    ensureCurrent(policy);
    if (!sameState(file, after) || !sameState(after, current)) fail(changed);
    const digest = createHash('sha256').update(bytes).digest('hex');
    if (previous && previous.digest !== digest) fail(changed);
    return { bytes, file: { state: after, digest } };
  } finally {
    await handle.close();
  }
}

function isPng(bytes: Buffer): boolean {
  if (!bytes.subarray(0, pngSignature.length).equals(pngSignature)) return false;
  let imageData = false;
  let offset = pngSignature.length;
  while (offset + 12 <= bytes.length) {
    const size = bytes.readUInt32BE(offset);
    const data = offset + 8;
    const end = data + size;
    if (end + 4 > bytes.length) return false;
    const kind = bytes.toString('latin1', offset + 4, data);
    if (!/^[A-Za-z]{4}$/.test(kind) || crc32(bytes.subarray(offset + 4, end)) !== bytes.readUInt32BE(end)) return false;
    if (kind === 'IHDR') {
      if (offset !== pngSignature.length || size !== 13) return false;
      const width = bytes.readUInt32BE(data);
      const height = bytes.readUInt32BE(data + 4);
      if (!width || !height || width > 8192 || height > 8192 || width * height > 20_000_000) return false;
    } else if (offset === pngSignature.length) return false;
    if (kind === 'IDAT' && size > 0) imageData = true;
    if (kind === 'IEND') return imageData && size === 0 && end + 4 === bytes.length;
    offset = end + 4;
  }
  return false;
}

function plainText(path: string, bytes: Buffer): string | undefined {
  const extension = extname(path);
  if ((extension && !textExtension.test(extension)) || bytes.toString('latin1', 0, 5) === '%PDF-') return undefined;
  try {
    const text = decoder.decode(bytes);
    return text.trim() && !/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]/.test(text) ? text : undefined;
  } catch {
    return undefined;
  }
}

function includedFile(path: string, bytes: Buffer): ChatAttachmentContent {
  switch (extname(path).toLowerCase()) {
    case '.png':
      if (isPng(bytes)) return { kind: 'image', bytes, mime: 'image/png' };
      break;
    case '.pdf':
      if (/^%PDF-(?:1\.[0-7]|2\.0)[\r\n]/.test(bytes.toString('latin1', 0, 9))
        && /[\r\n]%%EOF[\x09\x0a\x0c\x0d\x20]*$/.test(bytes.toString('latin1', Math.max(0, bytes.length - 1024)))) {
        return { kind: 'document', bytes, mime: 'application/pdf' };
      }
      break;
    default: {
      const text = plainText(path, bytes);
      if (text !== undefined) return { kind: 'text', text };
    }
  }
  fail(formatError);
}

function checkedSelection(selection: AttachmentSelection, mode: Mode): string | undefined {
  if (!isCurrent(selection)) fail(selectionChanged);
  if (!Number.isSafeInteger(selection.start) || !Number.isSafeInteger(selection.end)
    || selection.start < 1 || selection.end < selection.start) {
    fail('Select a nonempty range in a local editor.');
  }
  if (mode === 'reference') return undefined;
  const text = selection.text;
  if (!text?.trim() || /[\uD800-\uDFFF]/u.test(text)) fail('Select a nonempty UTF-8 text range in a local editor.');
  const bytes = Buffer.byteLength(text, 'utf8');
  if (bytes > maxAttachmentBytes) fail(tooLarge);
  return text;
}

function decodePng(value: string): Buffer {
  if (value.length > 4 * Math.ceil(maxAttachmentBytes / 3)) fail(tooLarge);
  const bytes = Buffer.from(value, 'base64');
  if (bytes.length > maxAttachmentBytes) fail(tooLarge);
  if (bytes.toString('base64') !== value || !isPng(bytes)) fail('Paste a valid PNG screenshot.');
  return bytes;
}

/** Draft-only grants. Disk files are reopened at delivery and pasted bytes live only in this instance. */
export class ChatAttachments {
  private scopeId = opaqueId();
  private readonly entries = new Map<string, Entry>();
  private readonly offers = new Map<string, string>();
  private searchJob?: Promise<void>;
  private searchToken?: symbol;
  private actionToken?: symbol;
  private editVersion = 0;
  private searchResult?: ChatAttachmentsView['search'];
  private result?: ChatAttachmentsView['result'];
  private sendError?: string;

  get scope(): string {
    return this.scopeId;
  }

  get ids(): readonly string[] {
    return [...this.entries.keys()];
  }

  view(content: boolean): ChatAttachmentsView {
    return { scope: this.scope, chips: [...this.entries.values()].map(entry => entry.chip), content,
      search: this.searchResult, result: this.result, sendError: this.sendError };
  }

  reportResult(request: number, error?: string): void {
    this.result = { request, error };
  }

  setSendError(error?: string): void {
    this.sendError = error;
  }

  cancelSearch(): void {
    this.searchToken = undefined;
    this.searchResult = undefined;
    this.offers.clear();
  }

  clear(): void {
    this.scopeId = opaqueId();
    this.entries.clear();
    this.editVersion++;
    this.actionToken = undefined;
    this.cancelSearch();
    this.result = undefined;
    this.sendError = undefined;
  }

  search(request: number, query: string, policy: AttachmentPolicy): Promise<void> {
    this.cancelSearch();
    const token = Symbol();
    this.searchToken = token;
    const current = () => this.searchToken === token && isCurrent(policy);
    const job = (this.searchJob ?? Promise.resolve()).then(async () => {
      if (this.searchToken !== token) return;
      let offers: { offer: ChatAttachmentOffer; path: string }[] = [];
      try {
        if (query.length <= maxSearch && !/[\x00-\x1f\x7f]/.test(query)) {
          const cwd = await checkedRoot({ ...policy, current });
          offers = await this.scan(cwd, query.trim().replace(/\\/g, '/').toLowerCase(), policy, current);
        }
      } catch {
        // A missing or rejected root exposes no file names.
      }
      if (this.searchToken !== token) return;
      const visible = current() ? offers : [];
      for (const { offer, path } of visible) this.offers.set(offer.id, path);
      this.searchResult = { request, offers: visible.map(({ offer }) => offer) };
    });
    this.searchJob = job;
    return job.finally(() => { if (this.searchJob === job) this.searchJob = undefined; });
  }

  private async scan(cwd: string, query: string, policy: AttachmentPolicy, current: () => boolean) {
    const found: { offer: ChatAttachmentOffer; path: string }[] = [];
    // Bound both visited entries and queued directories. Recheck before traversing each directory.
    const pending = [{ folder: cwd, depth: 0 }];
    let visited = 0;
    directories: for (let index = 0; index < pending.length && current(); index++) {
      const { folder, depth } = pending[index]!;
      try {
        await inspectLocal(folder, 'directory');
        for await (const item of await opendir(folder)) {
          if (!current() || ++visited > searchEntries || found.length >= searchOffers) break directories;
          const candidate = localPath(join(folder, item.name));
          if (!candidate || !eligiblePath(candidate, cwd, policy)) continue;
          if (item.isDirectory() && depth < searchDepth) {
            pending.push({ folder: candidate, depth: depth + 1 });
            continue;
          }
          if (!item.isFile()) continue;
          const label = relativePath(cwd, candidate);
          if (!safePath(label) || !label.toLowerCase().includes(query)) continue;
          try {
            const file = await inspectLocal(candidate, 'file');
            if (file.size <= BigInt(maxAttachmentBytes)) found.push({ path: candidate, offer: { id: opaqueId(), label } });
          } catch {
            // Ignore a stale or linked search entry.
          }
        }
      } catch {
        // Unreadable directories do not contribute offers.
      }
    }
    return found.sort((left, right) => left.offer.label.localeCompare(right.offer.label));
  }

  async add(request: number, id: string, policy: AttachmentPolicy): Promise<void> {
    const path = this.offers.get(id);
    if (!path) {
      this.reportResult(request, 'Choose a file from the current workspace search.');
      return;
    }
    await this.pick(request, 'reference', path, policy);
  }

  async pick(request: number, mode: Mode, path: string, policy: AttachmentPolicy, selection?: AttachmentSelection): Promise<void> {
    const candidate = selection && { ...selection };
    await this.addEntry(request, policy, async () => {
      const cwd = await checkedRoot(policy);
      const canonical = localPath(path);
      if (!canonical || traversalSegment.test(path) || !eligiblePath(canonical, cwd, policy)) fail(excluded);
      if (mode === 'included' && !policy.content) fail(unsupported);
      const label = relativePath(cwd, canonical);
      if (!safePath(label)) fail(excluded);
      if (candidate) checkedSelection(candidate, 'reference');
      const { bytes, file } = await readFile(canonical, policy);
      ensureCurrent(policy);
      if (!eligiblePath(canonical, cwd, policy)) fail(excluded);
      let editor: AttachmentSelection | undefined;
      if (candidate) {
        checkedSelection(candidate, 'reference');
        editor = { start: candidate.start, end: candidate.end, current: candidate.current,
          text: mode === 'included' ? candidate.text ?? candidate.readText?.() : undefined };
        checkedSelection(editor, mode);
      } else if (mode === 'included') includedFile(canonical, bytes);
      const kind = editor ? 'selection' : 'file';
      const display = editor ? `${label}:${editor.start}–${editor.end}` : label;
      return { path: canonical, file, selection: editor, chip: { id: opaqueId(), kind, mode, label: display,
        bytes: editor?.text === undefined ? bytes.length : Buffer.byteLength(editor.text, 'utf8') } };
    });
  }

  async paste(request: number, png: string, policy: AttachmentPolicy): Promise<void> {
    await this.addEntry(request, policy, async () => {
      await checkedRoot(policy);
      if (!policy.content) fail(unsupported);
      const bytes = decodePng(png);
      return { png: bytes, chip: { id: opaqueId(), kind: 'image', mode: 'included', label: 'Screenshot', bytes: bytes.length } };
    });
  }

  private async addEntry(request: number, policy: AttachmentPolicy, create: () => Promise<Entry>): Promise<void> {
    if (this.actionToken) {
      this.reportResult(request, 'Another attachment is being checked. Try again when it finishes.');
      return;
    }
    const token = Symbol();
    this.actionToken = token;
    try {
      ensureCurrent(policy);
      if (this.entries.size >= maxChatAttachments) fail(`A draft can have up to ${maxChatAttachments} attachments.`);
      const entry = await create();
      if (this.actionToken !== token) return;
      ensureCurrent(policy);
      const total = [...this.entries.values()].reduce((sum, item) => sum + item.chip.bytes, entry.chip.bytes);
      if (total > maxAttachmentTotalBytes) fail(totalTooLarge);
      this.entries.set(entry.chip.id, entry);
      this.editVersion++;
      this.sendError = undefined;
      this.reportResult(request);
    } catch (error) {
      if (this.actionToken === token) this.reportResult(request, safeError(error));
    } finally {
      if (this.actionToken === token) this.actionToken = undefined;
    }
  }

  remove(request: number, id: string): void {
    if (!this.entries.delete(id)) {
      this.reportResult(request, unavailable);
      return;
    }
    this.editVersion++;
    this.sendError = undefined;
    this.reportResult(request);
  }

  clearSent(ids: readonly string[]): void {
    for (const id of ids) if (this.entries.delete(id)) this.editVersion++;
  }

  async validate(ids: readonly string[], policy: AttachmentPolicy): Promise<Delivery> {
    const version = this.editVersion;
    const current = () => version === this.editVersion && !this.actionToken && isCurrent(policy);
    const deliveryPolicy = { ...policy, current };
    let label: string | undefined;
    try {
      if (ids.length > maxChatAttachments || ids.length !== new Set(ids).size || this.actionToken) fail(unavailable);
      const requested = [...ids];
      const cwd = await checkedRoot(deliveryPolicy);
      const attachments: ChatAttachmentContent[] = [];
      const preparedFiles: FileAttachment[] = [];
      let total = 0;
      for (const id of requested) {
        const entry = this.entries.get(id);
        if (!entry) fail(unavailable);
        label = entry.chip.label;
        total += entry.chip.bytes;
        if (total > maxAttachmentTotalBytes) fail(totalTooLarge);
        if (entry.chip.mode === 'included' && !policy.content) fail(unsupported);
        if ('png' in entry) {
          if (!isPng(entry.png)) fail('The screenshot is no longer a valid PNG.');
          attachments.push({ kind: 'image', bytes: Buffer.from(entry.png), mime: 'image/png' });
          continue;
        }
        if (!eligiblePath(entry.path, cwd, policy)) fail(excluded);
        const { bytes } = await readFile(entry.path, deliveryPolicy, entry.file);
        preparedFiles.push(entry);
        const selection = entry.selection;
        const excerpt = selection && checkedSelection(selection, entry.chip.mode);
        if (entry.chip.mode === 'reference') {
          attachments.push({ kind: 'reference', path: relativePath(cwd, entry.path),
            lines: selection && { start: selection.start, end: selection.end }, native: !selection && plainText(entry.path, bytes) !== undefined });
        } else {
          attachments.push(excerpt === undefined ? includedFile(entry.path, bytes) : { kind: 'selection', text: excerpt });
        }
      }
      // Recheck the earliest files after reading the rest of the draft, without retaining extra payload bytes.
      label = undefined;
      await Promise.all(preparedFiles.map(async entry => {
        try {
          if (!eligiblePath(entry.path, cwd, policy)) fail(excluded);
          const state = await inspectLocal(entry.path, 'file');
          if (!sameState(entry.file.state, state)) fail(changed);
          if (entry.selection) checkedSelection(entry.selection, entry.chip.mode);
        } catch (error) {
          const reason = accessError(error) === 'rejected' ? new AttachmentError(changed) : error;
          fail(safeError(reason, entry.chip.label));
        }
      }));
      if (version !== this.editVersion || this.actionToken) fail(unavailable);
      ensureCurrent(policy);
      return { attachments };
    } catch (error) {
      return { error: version !== this.editVersion || this.actionToken ? unavailable
        : isCurrent(policy) ? safeError(error, label) : scopeError };
    }
  }
}
