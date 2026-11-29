import { reconcileDelegations, reconcileRows, scopeSessionId } from './reconcile';
import type { ProvisionalRow } from './reconcile';
import { randomUUID } from 'node:crypto';
import { maxChatDraft } from '../../shared/protocol';
import type { AgentDelegation, ChatAttachmentRequest, ChatRow, ChatSendRequest, ChatView } from '../../shared/protocol';
import type { Provider } from '../adapters/types';
import { safeText } from '../privacy/projection';
import { key as opaqueKey } from '../sessions/evidence';
import { parseChatInput, slashCatalog } from './commands';
import { canCheckFast, isVerifiedClaudeChat, normalizeEffortChoice, normalizeModelChoice } from '../adapters/claude-code/chat-settings';
import { ApprovalLedger } from './approvals';
import type { ApprovalDecision } from './approvals';
import { ChatAttachments } from './attachments';
import type { AttachmentPolicy, AttachmentSelection } from './attachments';
import { chatWriterKey, ChatOwnership, sameChatIdentity } from './ownership';
import { ChatLaunchError, ChatPreflightError } from './types';
import { nextPermissionMode } from '../adapters/claude-code/chat';
import { supportsClaudeCodeVersion } from '../adapters/claude-code/version';
import type { ChatAdapter, ChatAttempt, ChatCapabilities, ChatConnection, ChatEvent, ChatIdentity, ChatLaunch, ChatScope,
  ChatSend, ChatSettings, CompactMeasurement } from './types';

import type { ProbeWindows } from '../limits/claude-probe';

export interface ChatSessionDeps {
  adapter(provider: Provider): ChatAdapter | undefined;
  attachmentPolicy?(scope: ChatScope): AttachmentPolicy | undefined;
  validate(launch: ChatLaunch, ownWorker?: boolean): Promise<string | undefined>;
  changed(key: string): void;
  persist(attempt: ChatAttempt, remove: boolean): Promise<void>;
  recoveries?: readonly ChatAttempt[];
  checkDelivery(attempt: ChatAttempt): Promise<'confirmed' | 'absent' | 'unknown'>;
  claim?(launch: ChatLaunch): Promise<(() => Promise<void>) | undefined>;
  /** Limit windows a verified owner's stream reported. The identity binds them to a profile and home. */
  limits?(identity: ChatIdentity, windows: ProbeWindows, at: number): void;
}

export interface ChatPresentation {
  title: string;
  project?: string;
  provider?: string;
  profile?: string;
  privateMode: boolean;
  reason?: string;
  history?: readonly ChatHistoryRow[];
  /** Set only while servicing an explicit earlier request for this editor. */
  loadEarlier?: boolean;
  /** Recorded session id the history came from. Live rows merge into it only when the conversation's verified scope derives it. */
  sessionId?: string;
}

export type ChatHistoryRow = ChatRow & {
  keys?: readonly string[];
  delegationCallKeys?: readonly string[];
  sourceRowId?: string;
  unresolvedDelegation?: boolean;
};

export type ChatRequest =
  | { type: 'chatDraft'; revision: number; text: string }
  | ChatSendRequest
  | { type: 'chatContinue' | 'chatInterrupt' | 'chatRetry' | 'chatCycleMode' }
  | { type: 'chatApproval'; id: string; decision: ApprovalDecision };

interface LiveRow extends ChatRow {
  truncated?: boolean;
  toolName?: string;
  projected?: string;
  local?: LocalChatRow;
  identity?: ProvisionalRow['identity'];
}

export interface LocalChatRow {
  name: string;
  argument: string;
  reason?: string;
  canSendAsText?: boolean;
  allProjects?: boolean;
  codexMode?: 'start' | 'follow';
  revision: number;
  scopeStamp?: string;
  fileKind?: 'all' | 'changed' | 'read' | 'mentioned';
  diffId?: string;
  resumeLimit?: number;
  resumeFolder?: { cwd: string; project: string; label: string };
  contextLane?: string;
  actionIssue?: string;
  terminalName?: string;
  result?: { state: 'pending' | 'completed' | 'failed'; message?: string; compact?: CompactMeasurement };
}

interface Turn {
  record: ChatAttempt;
  rowId: string;
  revision?: number;
  written: boolean;
  delivery: 'pending' | 'acknowledged' | 'uncertain';
  journal?: Promise<void>;
  command?: ChatSend['command'];
  effort?: string;
  textRows?: Set<string>;
  startedAt?: number;
  attachmentIds?: readonly string[];
  attachmentScope?: string;
}

interface Interrupt {
  requestId?: string;
  receipts: Map<string, boolean>;
}

interface Worker {
  launch: ChatLaunch;
  abort: AbortController;
  capabilities?: ChatCapabilities;
  claim?: Promise<(() => Promise<void>) | undefined>;
  opening?: Promise<ChatConnection>;
  connection?: ChatConnection;
  closing?: Promise<boolean>;
  exited: boolean;
  interrupt?: Interrupt;
}

interface Conversation {
  key: string;
  scope?: ChatScope;
  identity?: ChatIdentity;
  indexed?: string;
  draft: string;
  revision: number;
  submitted?: number;
  parkedDraft?: { text: string; revision: number };
  cleared?: boolean;
  armed: boolean;
  rows: Map<string, LiveRow>;
  retryRow?: string;
  history: readonly string[];
  frozenHistory?: ReadonlySet<string>;
  historyStart?: string;
  earlierHistory: Set<string>;
  privateMode?: boolean;
  worker?: Worker;
  turn?: Turn;
  checking: boolean;
  reason?: string;
  model?: string;
  /** Permission mode as the CLI last reported it. Never inferred from a request. */
  reportedMode?: string;
  resolvedModel?: string;
  settings?: ChatSettings;
  compact?: CompactMeasurement;
  observedCapabilities?: ChatCapabilities;
  conflict?: string;
  recoveryQueue: ChatAttempt[];
  attachments?: ChatAttachments;
}

const maxLiveRows = 400;
const maxBlock = 16_000;
const maxInterruptReceipts = 8;
const readOnly = 'Continue this conversation to send a message.';
const scopeRequired = 'Choose a trusted project and profile.';
const writerPresent = 'Another Agent Lens window owns this conversation.';
const identityConflict = 'The recorded project or profile conflicts with the current conversation.';
const deliveryUncertain = 'Delivery could not be confirmed. Check history before retrying.';
const launchFailed = 'Could not start the provider chat worker.';
const approvalsLater = 'Needs approval. In-chat approval is planned for a later update.';
const attachmentScopeChanged = 'The attachment scope changed. Review the attachments and send again.';
const attachmentListChanged = 'The attachments changed. Review them and send again.';

type AttachmentPick = () => Promise<{ path: string; selection?: AttachmentSelection } | { error: string } | undefined>;

function sameAttachmentIds(expected: readonly string[], actual: readonly string[]): boolean {
  return expected.length === actual.length && expected.every((id, index) => id === actual[index]);
}

function makeConversation(key: string, scope: ChatScope | undefined, armed: boolean): Conversation {
  return {
    key, scope, armed, draft: '', revision: 0, rows: new Map(), history: [], earlierHistory: new Set(), checking: false, recoveryQueue: [],
  };
}

const approvalRefusals: Record<string, string> = {
  unknown: 'This permission request is no longer pending.',
  duplicate: 'This permission request was already decided.',
  panel: 'This permission request belongs to another conversation.',
  owner: 'The chat connection changed. This request can no longer be answered.',
  turn: 'The turn changed. This request can no longer be answered.',
  closed: 'The chat connection has closed.',
  interrupted: 'The turn was interrupted. This request was denied.',
  expired: 'This request timed out and was denied.',
  write: 'The chat connection stopped accepting answers. This request was denied.',
};

function displayDelegation(value: AgentDelegation, privateMode: boolean): AgentDelegation {
  if (!privateMode) return value;
  const { id, ref, provider, status, tone, elapsedMs, reason, links } = value;
  const launch = links?.find(link => link.request?.type === 'goto')?.request;
  return {
    id, ref, status, tone, elapsedMs, label: provider === 'Codex' && value.label === 'Linked run' ? 'Linked run' : 'Agent',
    provider: provider === 'Codex' ? 'Codex' : 'Claude Code',
    reason: reason === 'Waiting for transcript' || reason === 'Transcript unavailable' ? reason
      : reason ? 'Launch unresolved' : undefined,
    links: launch ? [{ label: 'Launch evidence', request: launch }] : undefined,
  };
}

/** Host identity and paging markers are used only before this public projection. */
export function displayRecordedChatRow(row: ChatHistoryRow, privateMode: boolean): ChatRow {
  const { keys: _keys, delegationCallKeys: _calls, sourceRowId: _source, unresolvedDelegation: _unresolved, delegation, ...publicRow } = row;
  return delegation ? { ...publicRow, delegation: displayDelegation(delegation, privateMode) } : publicRow;
}

function displayRow(row: LiveRow, privateMode: boolean, delegation?: AgentDelegation): ChatRow {
  const hidden = privateMode && (row.role === 'user' || row.role === 'assistant');
  const text = privateMode && delegation ? 'Tool' : hidden ? 'Hidden in private mode.'
    : (row.projected ??= (safeText(row.text.replace(/[\uD800-\uDBFF]$/, ''), maxBlock) ?? '') + (row.truncated ? '…' : ''));
  const approval = row.approval && privateMode && row.approval.state === 'pending'
    ? { ...row.approval, preview: '', description: undefined, note: 'Hidden in private display mode. Leave private mode to decide, or the request is denied when it times out.' }
    : row.approval;
  const id = row.identity?.kind === 'call' ? opaqueKey('live-tool', row.id) : row.id;
  return { id, role: row.role, text, state: row.state,
    ...(approval ? { approval: privateMode && delegation ? { ...approval, toolName: 'Tool', preview: '', description: undefined } : approval } : {}),
    ...(delegation ? { delegation: displayDelegation(delegation, privateMode) } : {}) };
}

/** Owns conversations across editor lifetimes. Each worker gets a fresh owner token. */
export class ChatSessions {
  private readonly ownership = new ChatOwnership();
  private readonly approvals = new ApprovalLedger();
  private readonly conversations = new Map<string, Conversation>();
  private readonly canonical = new Map<string, Conversation>();
  private readonly saved: ChatAttempt[];
  private disposed = false;
  private shutdown?: Promise<void>;

  constructor(private readonly deps: ChatSessionDeps) {
    this.saved = [...(deps.recoveries ?? [])];
  }

  create(scope?: ChatScope): string {
    const conversation = makeConversation(randomUUID(), scope, true);
    this.conversations.set(conversation.key, conversation);
    return conversation.key;
  }

  observe(identity: ChatIdentity, keyHint: string): string {
    const writerKey = chatWriterKey(identity);
    const existing = this.canonical.get(writerKey);
    if (existing) {
      const expected = existing.identity ?? existing.worker?.launch.identity ?? existing.turn?.record.identity;
      if (expected && !sameChatIdentity(expected, identity)) {
        existing.conflict = identityConflict;
      } else {
        existing.identity = identity;
      }
      return existing.key;
    }
    const pending = this.conversations.get(keyHint);
    const conversation = pending && !pending.scope && !pending.armed ? pending
      : makeConversation(pending ? randomUUID() : keyHint, identity, false);
    conversation.scope = identity;
    conversation.identity = identity;
    this.conversations.set(conversation.key, conversation);
    this.index(conversation, identity);
    this.attachRecoveries(conversation, identity);
    return conversation.key;
  }

  keyFor(identity: ChatIdentity): string | undefined {
    return this.canonical.get(chatWriterKey(identity))?.key;
  }

  inspect(key: string): void {
    if (!this.conversations.has(key)) this.conversations.set(key, makeConversation(key, undefined, false));
  }

  localRows(key: string): readonly { id: string; command: LocalChatRow }[] {
    return [...(this.conversations.get(key)?.rows.values() ?? [])]
      .flatMap(row => row.local ? [{ id: row.id, command: row.local }] : []);
  }

  commandState(key: string) {
    const conversation = this.conversations.get(key);
    const activeCapabilities = conversation?.worker?.closing ? undefined : conversation?.worker?.capabilities;
    const last = conversation?.observedCapabilities;
    return {
      capabilities: activeCapabilities ?? (last ? { ...last, send: false, nativeCommands: false, literalText: false } : undefined),
      owner: conversation?.worker?.launch.owner,
      turn: conversation?.turn?.record.id,
      busy: conversation ? this.busy(conversation) : false,
      model: conversation?.model,
      resolvedModel: conversation?.resolvedModel,
      settings: conversation?.settings,
      compact: conversation?.compact,
      revision: conversation?.revision,
    };
  }

  async applySetting(key: string, row: string, kind: 'model' | 'effort' | 'fast', selection: string): Promise<void> {
    const conversation = this.conversations.get(key);
    if (!conversation || conversation.scope?.provider !== 'claude-code' || conversation.conflict || this.disposed) return;
    const worker = conversation.worker;
    const value = kind === 'model' ? normalizeModelChoice(selection) : kind === 'effort' ? normalizeEffortChoice(selection) : selection;
    const setResult = (state: 'pending' | 'completed' | 'failed', message?: string) =>
      this.updateLocal(key, row, { result: { state, message }, actionIssue: undefined });
    if (this.busy(conversation) || value === undefined || (kind === 'fast' && value !== '')) {
      setResult('failed', 'The setting needs a valid selection at an idle boundary.');
      return;
    }
    if (!worker && kind !== 'fast') {
      conversation.settings = { ...conversation.settings, [kind]: value === 'default' ? undefined : value };
      if (kind === 'model') conversation.resolvedModel = undefined;
      setResult('completed', 'Saved for the next chat start or exact resume.');
      return;
    }
    if (!worker?.connection || !isVerifiedClaudeChat(worker.capabilities) || value === 'default'
      || (kind === 'fast' && !canCheckFast(worker.capabilities))
      || (kind === 'effort' && !worker.capabilities?.effortActive)) {
      setResult('failed', 'This setting is unavailable on the current chat channel.');
      return;
    }
    if (kind === 'effort' || kind === 'fast') {
      setResult('pending');
      await this.send(conversation, { row, command: kind, text: kind === 'fast' ? '/fast' : '/effort ' + value,
        effort: kind === 'effort' ? value : undefined });
      return;
    }
    conversation.checking = true;
    setResult('pending', 'Waiting for the provider to acknowledge the requested model.');
    try {
      const reason = await this.check(worker.launch, true);
      if (reason || conversation.worker !== worker || worker.closing) {
        setResult('failed', reason ?? 'The chat owner changed.');
        return;
      }
      const resolved = await worker.connection.setModel?.(value);
      if (!resolved || conversation.worker !== worker || worker.closing) {
        setResult('failed', 'The provider did not confirm the model change.');
        return;
      }
      conversation.settings = { ...conversation.settings, model: value };
      conversation.resolvedModel = resolved;
      setResult('completed', 'The provider acknowledged the request. The next turn will report the effective model.');
    } catch {
      setResult('failed', 'The model change could not be confirmed.');
    } finally {
      conversation.checking = false;
      this.changed(conversation);
    }
  }

  async releaseForTerminal(key: string): Promise<string | undefined> {
    const conversation = this.conversations.get(key);
    if (!conversation?.identity || !conversation.worker || this.busy(conversation) || conversation.conflict) {
      return 'The current chat owner cannot be released while work is active or the session is uncertain.';
    }
    const close = this.close(conversation, conversation.worker);
    this.changed(conversation);
    if (!await close) return 'Could not verify that Agent Lens released this conversation.';
    conversation.armed = false;
    this.changed(conversation);
    return undefined;
  }

  async prepareTerminal(key: string, open: (launch: ChatLaunch) => Promise<string | undefined>): Promise<string | undefined> {
    const conversation = this.conversations.get(key);
    const identity = conversation?.identity;
    if (!conversation || !identity || conversation.worker || this.busy(conversation) || conversation.conflict || this.disposed) {
      return 'Release the idle chat owner before opening the official terminal.';
    }
    const launch = { identity, owner: randomUUID(), resume: true };
    if (!this.ownership.claim(launch)) return writerPresent;
    conversation.checking = true;
    this.changed(conversation);
    let release: (() => Promise<void>) | undefined;
    try {
      if (this.deps.claim && !(release = await this.deps.claim(launch))) return writerPresent;
      const reason = await this.check(launch);
      if (reason || this.disposed) return reason ?? 'The chat was closed.';
      const failure = await open(launch);
      if (!failure) conversation.armed = false;
      return failure;
    } finally {
      try { await release?.(); }
      finally {
        this.ownership.release(launch);
        conversation.checking = false;
        this.changed(conversation);
      }
    }
  }

  commandScopeStamp(key: string, sessionId?: string): string {
    const scope = this.scope(key);
    return scope ? JSON.stringify([scope.provider, scope.profile, scope.home, scope.cwd]) : sessionId ?? '';
  }

  parked(exclude: string): readonly { key: string; scope?: ChatScope }[] {
    return [...this.conversations.values()].flatMap(item =>
      item.key !== exclude && !item.identity && item.armed && (item.cleared || item.draft.trim() || item.worker)
        ? [{ key: item.key, scope: item.scope }] : []);
  }

  local(key: string, revision: number, text: string, command: Omit<LocalChatRow, 'revision'>, preserveDraft = false): boolean {
    const conversation = this.conversations.get(key);
    if (!conversation || this.disposed || !this.submitDraft(conversation, revision, text)) {
      if (conversation) this.changed(conversation);
      return false;
    }
    if (!command.reason && !preserveDraft) {
      conversation.draft = conversation.parkedDraft?.text ?? '';
      conversation.parkedDraft = undefined;
    }
    if (command.name === 'clear' && !command.reason) conversation.cleared = true;
    const id = randomUUID();
    this.addLocalRow(conversation, id, { ...command, revision });
    this.changed(conversation);
    return true;
  }

  updateLocal(key: string, id: string, change: Partial<LocalChatRow>): void {
    const conversation = this.conversations.get(key);
    const row = conversation?.rows.get(id);
    if (!conversation || !row?.local) return;
    row.local = { ...row.local, ...change };
    this.changed(conversation);
  }

  async sendAsText(key: string, revision: number): Promise<void> {
    const conversation = this.conversations.get(key);
    if (!conversation || revision !== conversation.revision || this.busy(conversation)) return;
    const escaped = conversation.draft.replace(/^(\s*)\//u, '$1\\/');
    if (escaped.length > maxChatDraft || parseChatInput(escaped, this.commandState(key).capabilities).kind !== 'literal') return;
    // The explicit action changes the draft in place, so the composer uses the same revision sequence.
    conversation.draft = escaped;
    await this.send(conversation);
  }

  scope(key: string): ChatScope | undefined {
    return this.conversations.get(key)?.scope;
  }

  identity(key: string): ChatIdentity | undefined {
    return this.conversations.get(key)?.identity;
  }

  recoveries(): readonly ChatAttempt[] {
    return this.saved;
  }

  recover(key: string): string | undefined {
    if (this.conversations.has(key)) return key;
    const saved = this.saved.find(attempt => attempt.conversation === key);
    if (!saved) return undefined;
    const existing = this.keyFor(saved.identity);
    if (existing) return existing;
    const conversation = makeConversation(key, saved.identity, false);
    this.conversations.set(key, conversation);
    this.index(conversation, saved.identity);
    this.attachRecoveries(conversation, saved.identity);
    return key;
  }

  setScope(key: string, scope: ChatScope): void {
    const conversation = this.conversations.get(key);
    if (!conversation?.armed || conversation.identity || this.busy(conversation) || conversation.worker) return;
    conversation.attachments?.clear();
    conversation.scope = scope;
    conversation.armed = true;
    conversation.reason = undefined;
    this.changed(conversation);
  }

  frozenHistoryStart(key: string): string | null | undefined {
    const conversation = this.conversations.get(key);
    return conversation?.frozenHistory ? conversation.historyStart ?? null : undefined;
  }

  clearEarlierHistory(): void {
    for (const conversation of this.conversations.values()) conversation.earlierHistory.clear();
  }

  clearAttachments(): void {
    for (const conversation of this.conversations.values()) conversation.attachments?.clear();
  }

  private attachmentPolicy(conversation: Conversation): AttachmentPolicy | undefined {
    const { scope, worker } = conversation;
    if (!scope || !conversation.armed || conversation.privateMode || conversation.conflict || this.disposed) return undefined;
    const policy = this.deps.attachmentPolicy?.(scope);
    if (!policy?.current()) return undefined;
    const content = policy.content && (worker?.connection
      ? worker.connection.attachmentCapability === 'native' : !(worker?.launch.resume ?? conversation.identity));
    const current = () => !this.disposed && !conversation.privateMode && !conversation.conflict
      && conversation.scope === scope && policy.current();
    return { ...policy, content, current };
  }

  async attachment(key: string, request: ChatAttachmentRequest, pick?: AttachmentPick, panelCurrent = () => true): Promise<void> {
    const conversation = this.conversations.get(key);
    if (!conversation) return;
    const { attachments } = conversation;
    const policy = this.attachmentPolicy(conversation);
    if (!attachments || attachments.scope !== request.scope || !policy) return;
    const current = () => attachments.scope === request.scope && policy.current() && panelCurrent();
    if (request.type !== 'chatAttachmentSearch'
      && (conversation.turn?.delivery === 'pending' || conversation.turn?.delivery === 'uncertain')) {
      attachments.reportResult(request.request, 'Wait for the current message delivery to finish.');
      this.changed(conversation);
      return;
    }
    try {
      switch (request.type) {
        case 'chatAttachmentSearch': await attachments.search(request.request, request.query, { ...policy, current }); break;
        case 'chatAttachmentAdd': await attachments.add(request.request, request.id, { ...policy, current }); break;
        case 'chatAttachmentRemove': attachments.remove(request.request, request.id); break;
        case 'chatAttachmentPaste': await attachments.paste(request.request, request.png, { ...policy, current }); break;
        case 'chatAttachmentPick': {
          const reference = request.source === 'fileReference' || request.source === 'selectionReference';
          if (!reference && !policy.content) {
            attachments.reportResult(request.request, 'Including content is unavailable for this conversation.');
            break;
          }
          const target = await pick?.();
          if (!current()) return;
          if (!target || 'error' in target) attachments.reportResult(request.request, target?.error);
          else await attachments.pick(request.request, reference ? 'reference' : 'included',
            target.path, { ...policy, current }, target.selection);
          break;
        }
      }
    } catch {
      if (current()) attachments.reportResult(request.request, 'The attachment could not be verified.');
    }
    if (current()) this.changed(conversation);
  }

  view(key: string, presentation: ChatPresentation): ChatView | undefined {
    const conversation = this.conversations.get(key);
    if (!conversation) return undefined;
    const { identity, scope, worker, turn } = conversation;
    const ready = worker?.capabilities?.send;
    const busy = this.busy(conversation);
    const blockingReason = conversation.conflict ?? presentation.reason;
    const reason = conversation.reason ?? blockingReason ?? (identity && !conversation.armed ? readOnly : undefined)
      ?? (!scope ? scopeRequired : undefined);
    const state = this.state(conversation, Boolean(blockingReason));
    const history = presentation.history ?? [];
    const frozen = conversation.frozenHistory;
    const verified = Boolean(identity && presentation.sessionId && presentation.sessionId === scopeSessionId(identity));
    const privacyChanged = conversation.privateMode !== undefined && conversation.privateMode !== presentation.privateMode;
    if (privacyChanged) conversation.earlierHistory.clear();
    if (presentation.privateMode && !conversation.privateMode) conversation.attachments?.clear();
    conversation.privateMode = presentation.privateMode;
    const attachmentPolicy = !blockingReason ? this.attachmentPolicy(conversation) : undefined;
    const attachments = attachmentPolicy ? (conversation.attachments ??= new ChatAttachments()).view(attachmentPolicy.content) : undefined;
    if (!frozen) {
      conversation.history = history.map(row => row.id);
      conversation.historyStart = history.find(row => row.sourceRowId !== undefined)?.sourceRowId;
    }
    const earlier = frozen && verified && conversation.historyStart !== undefined
      ? history.findIndex(row => row.sourceRowId === conversation.historyStart) : -1;
    if (presentation.loadEarlier && !privacyChanged && earlier > 0) {
      for (const row of history.slice(0, earlier)) if (row.sourceRowId) conversation.earlierHistory.add(row.id);
    }
    const recorded = frozen ? history.filter((row, index) => frozen.has(row.id)
      || (index < earlier && conversation.earlierHistory.has(row.id))) : history;
    const live = reconcileRows(recorded, [...conversation.rows.values()].filter(row => !presentation.privateMode || !row.local), verified).live;
    const displayed = new Set(recorded.map(row => row.id));
    const late = frozen && verified && !conversation.conflict ? history.flatMap(row => row.delegation && !displayed.has(row.id)
      ? [{ delegation: row.delegation, delegationCallKeys: row.delegationCallKeys }] : []) : [];
    const { attached, unresolved } = reconcileDelegations(late, live);
    const rows = recorded.map(row => displayRecordedChatRow(row, presentation.privateMode))
      .concat(live.map(row => displayRow(row, presentation.privateMode, attached.get(row.id))));
    const unresolvedScope = frozen && verified && history.some(row => row.unresolvedDelegation && !displayed.has(row.id));
    if (unresolved || unresolvedScope) rows.push({ id: opaqueKey('unresolved-chat-launch', key), role: 'notice',
      text: 'Launch unresolved. A recorded delegation could not be matched to its live tool row.' });
    return {
      key, title: presentation.title, project: presentation.project, provider: presentation.provider,
      profile: presentation.profile, state, reason, rows,
      draft: presentation.privateMode ? '' : conversation.draft, revision: conversation.revision,
      canSend: Boolean(!presentation.privateMode && scope && conversation.armed && !busy && !blockingReason && (!worker || ready)),
      canContinue: Boolean(!presentation.privateMode && identity && !conversation.armed && !busy && !blockingReason),
      canInterrupt: Boolean(turn?.written && worker?.capabilities?.interrupt && !worker.closing && !worker.interrupt),
      canRetry: Boolean(!presentation.privateMode && turn?.delivery === 'uncertain' && !conversation.checking && !worker),
      canCycleMode: this.canCycleMode(conversation, presentation.privateMode),
      canChooseScope: conversation.armed && !identity && !busy && !worker,
      privateMode: presentation.privateMode,
      commands: slashCatalog(this.commandState(key).capabilities, busy),
      commandScope: [presentation.project, presentation.provider, presentation.profile].filter(Boolean).join(' · '),
      literalText: !worker?.closing && worker?.capabilities?.literalText,
      attachments,
      live: presentation.privateMode ? undefined : {
        model: conversation.resolvedModel ?? (worker?.capabilities ? conversation.model : undefined),
        permissionMode: worker?.capabilities ? conversation.reportedMode ?? worker.capabilities.permissionMode : undefined,
        fastMode: worker?.capabilities?.fastMode,
        turnStartedAt: turn?.written ? turn.startedAt : undefined,
        pending: [...conversation.rows.values()].filter(row => row.state === 'pending').length,
      },
    };
  }

  async handle(key: string, request: ChatRequest): Promise<void> {
    const conversation = this.conversations.get(key);
    if (!conversation || this.disposed || (conversation.privateMode && request.type !== 'chatInterrupt')) return;
    switch (request.type) {
      case 'chatDraft':
        this.updateDraft(conversation, request.revision, request.text);
        break;
      case 'chatSend':
        if (this.submitDraft(conversation, request.revision, request.text)) {
          await this.send(conversation, undefined, request.attachments ?? []);
        }
        else this.changed(conversation);
        break;
      case 'chatContinue':
        await this.continue(conversation);
        break;
      case 'chatRetry':
        await this.recheck(conversation, true);
        break;
      case 'chatInterrupt':
        await this.interrupt(conversation);
        break;
      case 'chatApproval':
        this.decideApproval(conversation, request.id, request.decision);
        break;
      case 'chatCycleMode':
        await this.cycleMode(conversation);
        break;
    }
  }

  invalidate(reason = 'Chat eligibility changed. Check the current project and profile before sending.'): void {
    this.clearAttachments();
    for (const conversation of this.conversations.values()) {
      if (conversation.worker) void this.disconnect(conversation, conversation.worker, reason);
    }
  }

  dispose(): Promise<void> {
    if (this.shutdown) return this.shutdown;
    this.disposed = true;
    this.clearAttachments();
    this.shutdown = Promise.all([...this.conversations.values()].flatMap(conversation => {
      const { turn, worker } = conversation;
      const close = worker ? this.close(conversation, worker) : undefined;
      const journal = turn?.written ? turn.journal?.catch(() => undefined) : turn && this.removeRecovery(turn);
      return [close, journal];
    })).then(() => undefined);
    return this.shutdown;
  }

  private busy(conversation: Conversation): boolean {
    return Boolean(conversation.checking || conversation.turn || conversation.worker?.closing);
  }

  private state(conversation: Conversation, blocked: boolean): ChatView['state'] {
    const { worker, turn, checking } = conversation;
    if (worker?.closing || turn?.delivery === 'uncertain') return 'blocked';
    if (worker?.interrupt) return 'interrupting';
    if (turn) return turn.written && worker?.capabilities ? 'working' : 'starting';
    if (checking) return 'starting';
    if (blocked || conversation.reason) return 'blocked';
    if (!conversation.armed) return 'view-only';
    return conversation.identity ? 'idle' : 'draft';
  }

  private changed(conversation: Conversation): void {
    if (!this.disposed) this.deps.changed(conversation.key);
  }

  private index(conversation: Conversation, identity: ChatIdentity): void {
    this.unindex(conversation);
    const key = chatWriterKey(identity);
    conversation.indexed = key;
    this.canonical.set(key, conversation);
  }

  private unindex(conversation: Conversation): void {
    if (conversation.indexed && this.canonical.get(conversation.indexed) === conversation) {
      this.canonical.delete(conversation.indexed);
      conversation.indexed = undefined;
    }
  }

  private updateDraft(conversation: Conversation, revision: number, text: string): boolean {
    if (!Number.isSafeInteger(revision) || revision < conversation.revision || text.length > maxChatDraft) return false;
    if (revision === conversation.revision) return text === conversation.draft;
    const leadingSlash = text.trimStart().startsWith('/');
    if (leadingSlash && !conversation.draft.trimStart().startsWith('/') && conversation.draft.trim()) {
      conversation.parkedDraft = { text: conversation.draft, revision: conversation.revision };
    } else if (!leadingSlash) {
      conversation.parkedDraft = undefined;
    }
    conversation.revision = revision;
    conversation.draft = text;
    return true;
  }

  private submitDraft(conversation: Conversation, revision: number, text: string): boolean {
    if (conversation.submitted !== undefined && revision <= conversation.submitted) return false;
    if (!this.updateDraft(conversation, revision, text)) return false;
    conversation.submitted = revision;
    return true;
  }

  private async check(launch: ChatLaunch, ownWorker?: boolean): Promise<string | undefined> {
    try {
      return await this.deps.validate(launch, ownWorker);
    } catch {
      return 'Could not verify the current project, profile and writer.';
    }
  }

  private async continue(conversation: Conversation): Promise<void> {
    const identity = conversation.identity;
    if (!identity || conversation.armed || conversation.conflict || this.busy(conversation)) return;
    conversation.checking = true;
    conversation.reason = undefined;
    this.changed(conversation);
    const launch = { identity, owner: randomUUID(), resume: true };
    const reason = !this.deps.adapter(identity.provider) ? 'Chat is unavailable for this provider.'
      : !this.ownership.available(identity) ? writerPresent
      : await this.check(launch);
    conversation.checking = false;
    conversation.reason = reason;
    conversation.armed = !reason;
    this.changed(conversation);
  }

  private async send(conversation: Conversation, setting?: { row: string; command: 'effort' | 'fast'; text: string; effort?: string },
    requestedAttachments?: readonly string[]): Promise<void> {
    const { scope, identity } = conversation;
    if (!scope || !conversation.armed || conversation.conflict || this.busy(conversation) || this.disposed) {
      if (setting) this.updateLocal(conversation.key, setting.row, { result: { state: 'failed', message: 'The chat is unavailable.' } });
      this.changed(conversation);
      return;
    }
    const parsed = parseChatInput(conversation.draft, conversation.worker?.capabilities);
    const native = parsed.kind === 'native' && parsed.route === 'Native' && !parsed.reason ? parsed : undefined;
    const command: ChatSend['command'] = setting?.command ?? (native ? native.name === 'compact' ? 'compact' : 'native' : undefined);
    const text = setting?.text ?? (parsed.kind === 'text' || parsed.kind === 'literal' ? parsed.text : native?.text);
    const attachmentStore = setting ? undefined : conversation.attachments;
    const attachmentIds = requestedAttachments ?? attachmentStore?.ids ?? [];
    const attachmentScope = attachmentStore?.scope;
    const attachmentError = !sameAttachmentIds(attachmentIds, attachmentStore?.ids ?? []) ? attachmentListChanged
      : attachmentIds.length && (!attachmentScope || !this.attachmentPolicy(conversation)) ? attachmentScopeChanged
      : attachmentIds.length && (command || !text) ? 'Send attachments with a chat message.' : undefined;
    if (attachmentError) {
      attachmentStore?.setSendError(attachmentError);
      conversation.reason = attachmentError;
      this.changed(conversation);
      return;
    }
    const launch = conversation.worker?.launch ?? {
      identity: identity ?? { ...scope, nativeId: randomUUID() }, owner: randomUUID(), resume: !!identity,
      settings: conversation.settings,
    };
    const adapter = this.deps.adapter(scope.provider);
    if (!text?.trim() || !adapter) {
      conversation.reason = 'reason' in parsed && parsed.reason ? parsed.reason
        : !adapter ? 'Chat is unavailable for this provider.' : 'Enter a message.';
      this.changed(conversation);
      return;
    }
    const id = randomUUID();
    const rowId = setting?.row ?? (conversation.retryRow && conversation.rows.get(conversation.retryRow)?.text === text ? conversation.retryRow : id);
    const turn: Turn = {
      record: { identity: launch.identity, id, acknowledged: false, conversation: conversation.key },
      rowId, revision: setting ? undefined : conversation.revision, written: false, delivery: 'pending', command, effort: setting?.effort,
      attachmentIds: attachmentIds.length ? [...attachmentIds] : undefined,
      attachmentScope,
    };
    attachmentStore?.setSendError();
    conversation.retryRow = undefined;
    conversation.turn = turn;
    conversation.reason = undefined;
    if (command === 'compact') {
      this.addLocalRow(conversation, rowId, {
        name: 'compact', argument: '', revision: conversation.revision, scopeStamp: this.commandScopeStamp(conversation.key),
        result: { state: 'pending' },
      });
    } else if (!setting) this.addRow(conversation, { id: rowId, role: 'user', text, state: 'pending', identity: { kind: 'user', id } });
    this.changed(conversation);

    let worker = conversation.worker;
    if (worker) {
      if (!worker.capabilities?.send || !worker.connection) {
        this.fail(conversation, turn, 'The current worker cannot send chat messages.');
        return;
      }
      const reason = await this.check(launch, true);
      if (!this.current(conversation, worker, turn)) return;
      if (reason) {
        await this.disconnect(conversation, worker, reason);
        return;
      }
    } else {
      if (!this.ownership.claim(launch)) {
        this.fail(conversation, turn, writerPresent);
        return;
      }
      worker = { launch, abort: new AbortController(), exited: false };
      conversation.worker = worker;
      if (!identity) this.index(conversation, launch.identity);
      if (!await this.open(conversation, worker, turn, adapter)) return;
    }
    if (!this.current(conversation, worker, turn) || !worker.connection) return;
    turn.journal = Promise.resolve().then(() => this.deps.persist(turn.record, false));
    try {
      await turn.journal;
    } catch {
      await this.disconnect(conversation, worker, 'Could not save delivery recovery information. The draft is still here.');
      return;
    }
    if (!this.current(conversation, worker, turn)) return;
    const previousFrozen = conversation.frozenHistory;
    const previousHistory = conversation.history;
    const message: ChatSend = { id, text, command };
    if (attachmentIds.length && attachmentStore) {
      const policy = this.attachmentPolicy(conversation);
      const currentWorker = worker;
      const attachmentCurrent = () => Boolean(this.current(conversation, currentWorker, turn)
        && attachmentStore.scope === attachmentScope && policy?.current()
        && sameAttachmentIds(attachmentIds, attachmentStore.ids));
      const verified = policy && attachmentCurrent()
        ? await attachmentStore.validate(attachmentIds, { ...policy, current: attachmentCurrent })
        : { error: attachmentScopeChanged };
      if (!this.current(conversation, worker, turn)) return;
      if ('error' in verified || !attachmentCurrent()) {
        await this.failBeforeWrite(conversation, worker, turn, 'error' in verified ? verified.error : attachmentScopeChanged);
        return;
      }
      message.attachments = verified.attachments;
      message.attachmentCurrent = attachmentCurrent;
    }
    conversation.frozenHistory ??= new Set(conversation.history);
    conversation.history = [];
    turn.written = true;
    turn.startedAt = Date.now();
    try {
      await worker.connection.send(message);
    } catch (error) {
      if (this.current(conversation, worker, turn)) {
        if (error instanceof ChatPreflightError && turn.delivery === 'pending') {
          conversation.frozenHistory = previousFrozen;
          conversation.history = previousHistory;
          await this.failBeforeWrite(conversation, worker, turn, error.message);
        } else {
          await this.disconnect(conversation, worker, 'The chat connection stopped while submitting the message.');
        }
      }
    }
  }

  private async failBeforeWrite(conversation: Conversation, worker: Worker, turn: Turn, reason: string): Promise<void> {
    turn.written = false;
    if (turn.attachmentIds) conversation.attachments?.setSendError(reason);
    if (!worker.capabilities?.send) await this.disconnect(conversation, worker, reason);
    else this.fail(conversation, turn, reason);
  }

  private async open(conversation: Conversation, worker: Worker, turn: Turn, adapter: ChatAdapter): Promise<boolean> {
    const launch = worker.launch;
    try {
      if (this.deps.claim) {
        worker.claim = this.deps.claim(launch);
        const release = await worker.claim;
        if (!this.current(conversation, worker, turn)) return false;
        if (!release) {
          await this.disconnect(conversation, worker, writerPresent);
          return false;
        }
      }
      const reason = await this.check(launch);
      if (!this.current(conversation, worker, turn)) return false;
      if (reason) {
        await this.disconnect(conversation, worker, reason);
        return false;
      }
      // Stream initialization may follow the first input. Exact identity is required before accepting output.
      worker.opening = Promise.resolve().then(() =>
        adapter.open(launch, event => this.receive(conversation, worker, event), worker.abort.signal));
      worker.connection = await worker.opening;
      return this.current(conversation, worker, turn);
    } catch (error) {
      const reason = error instanceof ChatLaunchError ? safeText(error.message, 220) : undefined;
      await this.disconnect(conversation, worker, reason ?? launchFailed);
      return false;
    }
  }

  private current(conversation: Conversation, worker: Worker, turn: Turn): boolean {
    return !this.disposed && conversation.worker === worker && !worker.closing && conversation.turn === turn;
  }

  private receive(conversation: Conversation, worker: Worker, event: ChatEvent): void {
    if (event.owner !== worker.launch.owner || event.resume !== worker.launch.resume
      || !sameChatIdentity(event.identity, worker.launch.identity) || conversation.worker !== worker) return;
    if (event.kind === 'exit') {
      worker.exited = true;
      if (!this.disposed) void this.disconnect(conversation, worker, event.reason);
      return;
    }
    if (this.disposed || worker.closing) return;
    if (event.kind === 'ready') {
      if (event.nativeId !== worker.launch.identity.nativeId || !event.capabilities.send) {
        void this.disconnect(conversation, worker, 'The chat worker did not confirm the requested session and send capability.');
        return;
      }
      worker.capabilities = event.capabilities;
      conversation.observedCapabilities = event.capabilities;
      conversation.reportedMode = event.capabilities.permissionMode ?? conversation.reportedMode;
      conversation.model = event.model;
      conversation.identity = worker.launch.identity;
      this.changed(conversation);
      return;
    }
    if (event.kind === 'mode') {
      if (worker.capabilities) {
        conversation.reportedMode = event.mode;
        this.changed(conversation);
      }
      return;
    }
    if (event.kind === 'limits') {
      if (worker.capabilities) this.deps.limits?.(worker.launch.identity, event.windows, Date.now());
      return;
    }
    const turn = conversation.turn;
    if (!worker.capabilities || !turn?.written || event.turnId !== turn.record.id) return;
    switch (event.kind) {
      case 'model':
        conversation.model = event.model;
        this.changed(conversation);
        break;
      case 'ack':
        if (event.messageId === turn.record.id) this.acknowledge(conversation, turn);
        break;
      case 'text':
        this.text(conversation, event, turn);
        break;
      case 'tool':
      case 'toolResult':
        this.tool(conversation, event);
        break;
      case 'approval':
        this.approval(conversation, worker, event);
        break;
      case 'approvalEnd':
        this.endApproval(conversation, event.turnId, event.toolUseId, event.requestId, event.state, event.message);
        break;
      case 'interruptReceipt':
        this.receipt(conversation, worker, event.requestId, event.accepted);
        break;
      case 'result':
        worker.interrupt = undefined;
        if (turn.delivery !== 'acknowledged') {
          void this.disconnect(conversation, worker, 'The turn ended before message delivery was confirmed.');
          return;
        }
        if (turn.command === 'compact' || turn.command === 'effort' || turn.command === 'fast') {
          if (event.compact) conversation.compact = event.compact;
          if (turn.effort && event.effortAcknowledged) conversation.settings = { ...conversation.settings, effort: turn.effort };
          const completed = event.outcome === 'completed' && (turn.command !== 'effort' || event.effortAcknowledged);
          this.updateLocal(conversation.key, turn.rowId, { result: { state: completed ? 'completed' : 'failed',
            compact: event.compact, message: event.reason ?? event.commandText
              ?? (completed ? undefined : 'The provider did not confirm the command.') } });
        } else if (event.outcome !== 'completed') {
          if (event.errorKind === 'limit') for (const id of turn.textRows ?? []) conversation.rows.delete(id);
          const text = safeText(event.reason, 220)
            ?? (event.outcome === 'interrupted' ? 'Turn interrupted.' : 'The provider reported a failed turn.');
          this.addRow(conversation, { id: randomUUID(), role: event.errorKind === 'limit' ? 'error' : 'notice', text });
        }
        this.finish(conversation, turn);
        break;
    }
  }

  private toolRow(conversation: Conversation, turnId: string, callId: string, toolName: string): LiveRow {
    const id = JSON.stringify([turnId, callId, 'tool']);
    let row = conversation.rows.get(id);
    if (!row) {
      this.addRow(conversation, { id, role: 'tool', text: toolName, toolName, identity: { kind: 'call', id: callId } });
      row = conversation.rows.get(id)!;
    }
    return row;
  }

  private approval(conversation: Conversation, worker: Worker, event: Extract<ChatEvent, { kind: 'approval' }>): void {
    const entry = this.approvals.add({ requestId: event.requestId, toolUseId: event.toolUseId, key: conversation.key,
      owner: worker.launch.owner, turnId: event.turnId });
    const row = this.toolRow(conversation, event.turnId, event.toolUseId, event.toolName);
    row.approval = { id: entry.id, toolName: event.toolName, description: event.description, preview: event.preview, state: 'pending' };
    this.changed(conversation);
  }

  private endApproval(conversation: Conversation, turnId: string, toolUseId: string, requestId: string,
    state: 'allowed' | 'denied' | 'expired' | 'closed' | 'interrupted', message?: string): void {
    const entry = this.approvals.findByRequest(requestId);
    if (entry) this.approvals.settle(entry.id);
    const row = conversation.rows.get(JSON.stringify([turnId, toolUseId, 'tool']));
    if (row?.approval && row.approval.state === 'pending') {
      row.approval = { ...row.approval, state, ...(message && state !== 'allowed' && state !== 'denied' ? { note: safeText(message, 220) } : {}) };
      this.changed(conversation);
    }
  }

  /** Retire every card still waiting. Used when the turn or the channel ends. */
  private retireApprovals(conversation: Conversation, state: 'closed' | 'interrupted' = 'closed'): void {
    this.approvals.settleAll(conversation.key);
    let changed = false;
    for (const row of conversation.rows.values()) {
      if (row.approval?.state === 'pending') {
        row.approval = { ...row.approval, state, note: 'This request is no longer pending.' };
        changed = true;
      }
    }
    if (changed) this.changed(conversation);
  }

  /** A decision from this conversation's own panel. Every check is repeated here and again in the adapter. */
  private decideApproval(conversation: Conversation, id: string, decision: ApprovalDecision): void {
    const { worker, turn } = conversation;
    const claim = this.approvals.claim(id, { key: conversation.key, owner: worker && !worker.closing ? worker.launch.owner : undefined,
      turnId: turn?.written ? turn.record.id : undefined });
    const row = [...conversation.rows.values()].find(item => item.approval?.id === id);
    if ('refused' in claim) {
      // A refused decision leaves a live request pending unless it can never be answered again.
      if (row?.approval && row.approval.state === 'pending' && (claim.refused === 'owner' || claim.refused === 'turn')) {
        this.retireApprovals(conversation);
      } else if (row?.approval?.state === 'pending') {
        row.approval = { ...row.approval, note: approvalRefusals[claim.refused] };
        this.changed(conversation);
      }
      return;
    }
    const { entry } = claim;
    const result = worker?.connection?.decideApproval?.(entry.requestId, decision, { epoch: entry.owner, turnId: entry.turnId })
      ?? { ok: false as const, reason: 'closed' };
    if (!result.ok) {
      this.endApproval(conversation, entry.turnId, entry.toolUseId, entry.requestId, 'closed', approvalRefusals[result.reason] ?? approvalRefusals.closed);
    }
  }

  private acknowledge(conversation: Conversation, turn: Turn): void {
    if (turn.delivery === 'acknowledged') return;
    turn.delivery = 'acknowledged';
    turn.record = { ...turn.record, acknowledged: true };
    const previous = turn.journal;
    turn.journal = Promise.resolve(previous).catch(() => undefined).then(() => this.deps.persist(turn.record, false));
    void turn.journal.catch(() => undefined);
    const row = conversation.rows.get(turn.rowId);
    if (row) row.state = undefined;
    if (turn.attachmentIds && conversation.attachments?.scope === turn.attachmentScope) {
      conversation.attachments?.clearSent(turn.attachmentIds);
    }
    if (conversation.revision === turn.revision) {
      conversation.draft = conversation.parkedDraft?.revision !== turn.revision ? conversation.parkedDraft?.text ?? '' : '';
      conversation.parkedDraft = undefined;
    } else if (conversation.parkedDraft?.revision === turn.revision) {
      conversation.parkedDraft = undefined;
    }
    this.changed(conversation);
  }

  private text(conversation: Conversation, event: Extract<ChatEvent, { kind: 'text' }>, turn: Turn): void {
    const id = JSON.stringify([event.turnId, event.messageId, event.blockId]);
    const previous = conversation.rows.get(id);
    if (event.mode === 'append' && previous?.truncated) return;
    const base = event.mode === 'append' ? previous?.text ?? '' : '';
    const text = base + event.text.slice(0, maxBlock - base.length);
    this.addRow(conversation, { id, role: 'assistant', text, truncated: base.length + event.text.length > maxBlock,
      identity: { kind: 'response', id: event.messageId } });
    (turn.textRows ??= new Set()).add(id);
    this.changed(conversation);
  }

  private tool(conversation: Conversation, event: Extract<ChatEvent, { kind: 'tool' | 'toolResult' }>): void {
    const id = JSON.stringify([event.turnId, event.callId, 'tool']);
    const previous = conversation.rows.get(id);
    const toolName = event.kind === 'tool' ? safeText(event.name, 80) ?? 'Tool' : previous?.toolName ?? 'Tool';
    const text = event.kind === 'tool' ? toolName
      : toolName + ' · ' + (event.outcome === 'needs-approval' ? approvalsLater : event.outcome === 'completed' ? 'Completed' : 'Failed');
    this.addRow(conversation, { id, role: 'tool', text, toolName, identity: { kind: 'call', id: event.callId } });
    this.changed(conversation);
  }

  private addRow(conversation: Conversation, row: LiveRow): void {
    conversation.rows.set(row.id, row);
    if (conversation.rows.size <= maxLiveRows) return;
    for (const id of conversation.rows.keys()) {
      if (id !== conversation.turn?.rowId) {
        conversation.rows.delete(id);
        return;
      }
    }
  }

  private addLocalRow(conversation: Conversation, id: string, command: LocalChatRow): void {
    this.addRow(conversation, { id, role: 'notice', text: '', local: command });
    const rows = this.localRows(conversation.key);
    if (rows.length <= 12) return;
    const oldest = rows.find(row => row.id !== conversation.turn?.rowId);
    if (oldest) conversation.rows.delete(oldest.id);
  }

  private canCycleMode(conversation: Conversation, privateMode: boolean): boolean {
    const { worker, turn } = conversation;
    return Boolean(!privateMode && worker?.connection?.setPermissionMode && worker.capabilities?.nativeCommands
      && supportsClaudeCodeVersion(worker.capabilities.version) && !worker.closing && !turn && !conversation.checking);
  }

  /** Shift+Tab. The shown mode changes only when the CLI reports it. */
  private async cycleMode(conversation: Conversation): Promise<void> {
    const { worker } = conversation;
    if (!worker?.connection?.setPermissionMode || !this.canCycleMode(conversation, false)) return;
    conversation.checking = true;
    this.changed(conversation);
    try {
      const result = await worker.connection.setPermissionMode(nextPermissionMode(conversation.reportedMode));
      if (conversation.worker !== worker || worker.closing) return;
      if (result.mode) {
        conversation.reportedMode = result.mode;
        conversation.reason = undefined;
      } else {
        conversation.reason = result.error ?? 'The permission mode could not be changed.';
      }
    } catch {
      conversation.reason = 'The permission mode could not be changed.';
    } finally {
      conversation.checking = false;
      this.changed(conversation);
    }
  }

  private async interrupt(conversation: Conversation): Promise<void> {
    const { worker, turn } = conversation;
    if (!worker?.connection || !worker.capabilities?.interrupt || !turn?.written || worker.interrupt || worker.closing) return;
    const interrupt: Interrupt = { receipts: new Map() };
    worker.interrupt = interrupt;
    this.changed(conversation);
    try {
      interrupt.requestId = await worker.connection.interrupt();
      if (this.current(conversation, worker, turn) && worker.interrupt === interrupt) {
        const accepted = interrupt.receipts.get(interrupt.requestId);
        interrupt.receipts.clear();
        if (accepted !== undefined) this.receipt(conversation, worker, interrupt.requestId, accepted);
      }
    } catch {
      if (this.current(conversation, worker, turn) && worker.interrupt === interrupt) {
        worker.interrupt = undefined;
        conversation.reason = 'The interrupt could not be sent. The turn is still running.';
        this.changed(conversation);
      }
    }
  }

  private receipt(conversation: Conversation, worker: Worker, requestId: string, accepted: boolean): void {
    const interrupt = worker.interrupt;
    if (!interrupt) return;
    if (!interrupt.requestId) {
      if (interrupt.receipts.size < maxInterruptReceipts) interrupt.receipts.set(requestId, accepted);
      return;
    }
    if (interrupt.requestId !== requestId || accepted) return;
    worker.interrupt = undefined;
    conversation.reason = 'The provider did not accept the interrupt. The turn is still running.';
    this.changed(conversation);
  }

  private async disconnect(conversation: Conversation, worker: Worker, reason?: string): Promise<void> {
    if (worker.closing || conversation.worker !== worker) return;
    const closed = this.close(conversation, worker);
    this.retireApprovals(conversation);
    const turn = conversation.turn;
    conversation.reason = safeText(reason, 220);
    if (!turn) {
      this.changed(conversation);
    } else if (turn.delivery === 'acknowledged') {
      this.finish(conversation, turn, conversation.reason ?? 'The chat worker exited before the turn completed.');
    } else if (turn.written) {
      turn.delivery = 'uncertain';
      const row = conversation.rows.get(turn.rowId);
      if (row) row.state = 'uncertain';
      if (row?.local?.result?.state === 'pending') {
        this.updateLocal(conversation.key, turn.rowId, { result: { state: 'failed', message: deliveryUncertain } });
      }
      conversation.reason = conversation.reason ? conversation.reason + ' ' + deliveryUncertain : deliveryUncertain;
      this.changed(conversation);
    } else {
      this.fail(conversation, turn, conversation.reason ?? 'The chat worker stopped before sending.');
    }
    if (await closed) {
      if (!conversation.identity && !turn?.written) this.unindex(conversation);
      if (turn?.delivery === 'uncertain') await this.recheck(conversation, false);
      this.changed(conversation);
    } else {
      conversation.reason = 'The worker release could not be verified. New sends are paused.';
      this.changed(conversation);
    }
  }

  private close(conversation: Conversation, worker: Worker): Promise<boolean> {
    worker.closing ??= Promise.resolve().then(async () => {
      worker.abort.abort();
      const connection = worker.connection ?? await worker.opening?.catch(() => undefined);
      try {
        await connection?.close();
      } catch {
        if (!worker.exited) return false;
      }
      try {
        const release = await worker.claim?.catch(() => undefined);
        await release?.();
      } catch {
        return false;
      }
      this.ownership.release(worker.launch);
      if (conversation.worker === worker) conversation.worker = undefined;
      return true;
    });
    return worker.closing;
  }

  private finish(conversation: Conversation, turn: Turn, reason?: string): void {
    conversation.turn = undefined;
    this.retireApprovals(conversation);
    if (reason && conversation.rows.get(turn.rowId)?.local?.result?.state === 'pending') {
      this.updateLocal(conversation.key, turn.rowId, { result: { state: 'failed', message: reason } });
    }
    conversation.reason = reason;
    void this.removeRecovery(turn);
    if (!this.nextRecovery(conversation)) this.changed(conversation);
  }

  private fail(conversation: Conversation, turn: Turn, reason: string): void {
    const row = conversation.rows.get(turn.rowId);
    if (row) {
      row.state = 'failed';
      conversation.retryRow = row.id;
    }
    this.finish(conversation, turn, reason);
  }

  private async removeRecovery(turn: Turn): Promise<void> {
    if (!turn.journal) return;
    await turn.journal.catch(() => undefined);
    await this.deps.persist(turn.record, true).catch(() => undefined);
  }

  private attachRecoveries(conversation: Conversation, identity: ChatIdentity): void {
    const writerKey = chatWriterKey(identity);
    conversation.recoveryQueue = this.saved.filter(attempt => chatWriterKey(attempt.identity) === writerKey);
    for (let index = this.saved.length - 1; index >= 0; index--) {
      const attempt = this.saved[index];
      if (attempt && chatWriterKey(attempt.identity) === writerKey) this.saved.splice(index, 1);
    }
    this.nextRecovery(conversation);
  }

  private nextRecovery(conversation: Conversation): boolean {
    const record = conversation.recoveryQueue.shift();
    if (!record) return false;
    if (conversation.identity && !sameChatIdentity(conversation.identity, record.identity)) conversation.conflict = identityConflict;
    const turn: Turn = {
      record, rowId: record.id, written: true, delivery: record.acknowledged ? 'acknowledged' : 'uncertain',
      journal: Promise.resolve(),
    };
    if (record.acknowledged) {
      conversation.identity ??= record.identity;
      void this.removeRecovery(turn);
      return this.nextRecovery(conversation);
    }
    conversation.turn = turn;
    conversation.reason = deliveryUncertain;
    this.addRow(conversation, { id: turn.rowId, role: 'notice', text: 'A previous send lost its delivery confirmation.', state: 'uncertain' });
    this.changed(conversation);
    void this.recheck(conversation, false);
    return true;
  }

  private async recheck(conversation: Conversation, retry: boolean): Promise<void> {
    const turn = conversation.turn;
    if (turn?.delivery !== 'uncertain' || conversation.checking || conversation.worker || this.disposed) return;
    conversation.checking = true;
    this.changed(conversation);
    const evidence = await this.deps.checkDelivery(turn.record).catch(() => 'unknown' as const);
    conversation.checking = false;
    if (this.disposed || conversation.turn !== turn) return;
    if (evidence === 'unknown') {
      this.changed(conversation);
      return;
    }
    const row = conversation.rows.get(turn.rowId);
    if (evidence === 'confirmed') {
      conversation.identity ??= turn.record.identity;
      if (row?.role === 'notice') {
        this.addRow(conversation, { id: row.id, role: 'notice', text: 'Recorded history confirmed delivery of the previous message.' });
      }
      this.acknowledge(conversation, turn);
      this.finish(conversation, turn);
      return;
    }
    if (!conversation.identity) {
      this.unindex(conversation);
      conversation.armed = true;
    }
    if (row?.role === 'notice') this.addRow(conversation, { id: row.id, role: 'notice',
      text: 'Recorded history shows the previous message was not delivered. Re-enter it to send.' });
    this.fail(conversation, turn, 'The previous message was not delivered.');
    if (retry && row?.role === 'user' && row.text === conversation.draft) {
      if (turn.attachmentIds && conversation.attachments?.scope !== turn.attachmentScope) {
        conversation.reason = attachmentScopeChanged;
        this.changed(conversation);
        return;
      }
      await this.send(conversation, undefined, turn.attachmentIds ?? []);
    }
  }
}
