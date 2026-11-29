/** View models and messages shared by the host and the webviews. Everything here is plain, sanitized data. */

export type StatusTone = 'live' | 'ok' | 'warn' | 'fail' | 'neutral';

export interface GaugeView {
  /** Provider display label, for example Claude Code. */
  provider: string;
  profile: string;
  label: string;
  /** Display state shown as text next to the bar. */
  state: 'Fresh' | 'Stale' | 'Reset' | 'No data';
  percent?: number;
  resetsAt?: number;
  observedAt?: number;
  source?: string;
  reason: string;
  bucket?: string;
}

export interface RelayView {
  state: 'not-installed' | 'installed' | 'declined' | 'unavailable';
  /** Profile id the action applies to. */
  profileId: string;
  profile: string;
  detail: string;
}

/** One signal shown as a label. The text label always accompanies the tone, never the color alone. */
export interface SignalView {
  kind: 'loop' | 'check' | 'context';
  state: 'live' | 'historical';
  label: string;
  detail?: string;
  tone: StatusTone;
}

/** A timeline row, possibly in another session of the same delegation tree. */
export interface RowTarget {
  sessionId: string;
  laneId: string;
  rowId: string;
}

export interface ParentChoice extends RowTarget {
  /** Session, lane and time text for the choice menu. */
  label: string;
  at?: number;
}

export interface ParentInfo {
  state: 'root' | 'unresolved' | 'resolved';
  /** Why the parent is unresolved. */
  reason?: string;
  /** Launch targets, newest first. Several appear when a Codex thread was resumed by more than one launch. */
  targets: ParentChoice[];
}

export interface Crumb {
  label: string;
  /** Present on every ancestor segment. The current segment has none. */
  target?: RowTarget;
}

export interface SessionRow {
  id: string;
  provider: string;
  title: string;
  status: string;
  tone: StatusTone;
  updatedAt?: number;
  /** Project label when the row sits outside its parent's project. */
  project?: string;
  /** Profile label when the session belongs to a saved profile. */
  profile?: string;
  agents: AgentRow[];
  children: SessionRow[];
  /** Short warning labels such as Possible loop, No checks after edits, Context High. */
  warnings: SignalView[];
  parent: { state: ParentInfo['state']; reason?: string };
  continueChat?: boolean;
}

export interface AgentRow {
  title: string;
  status: string;
  tone: StatusTone;
}

export interface GroupNode {
  key: 'live' | 'today' | 'earlier';
  label: string;
  rows: SessionRow[];
  /** Earlier rows not yet loaded. */
  more: number;
}

export interface ProjectNode {
  id: string;
  label: string;
  groups: GroupNode[];
}

export interface FilterOption {
  id: string;
  label: string;
}

/** A lane filter entry with its existing parent projection, for the Timeline lane header Open parent action. */
export interface LaneOption extends FilterOption {
  parent: ParentInfo;
}

export interface SourceView {
  label: string;
  state: string;
  transcripts: number;
  versions: string[];
}

export interface Filters {
  search: string;
  adapter: string;
  project: string;
  /** Show only sessions with a live loop, an unresolved done-without-checks outcome or a high context level. */
  warnings: boolean;
  /** Profile key from the profile options. Empty or absent means all profiles. */
  profile?: string;
}

export type AccountState = 'Signed in' | 'Signed out' | 'External configuration' | 'Unknown';

export interface AccountProfileView {
  /** Opaque key, provider and profile id, used to filter sessions and open the official status terminal. */
  key: string;
  provider: string;
  label: string;
  role: 'Default' | 'Saved';
  active: boolean;
  home: string;
  state: AccountState;
  reason: string;
  mode?: string;
  checkedAt?: number;
  sessions: number;
  live: number;
  tokens?: number;
}

export interface AccountsView {
  profiles: AccountProfileView[];
  /** Sessions read from observation-only roots, which carry no profile attribution. */
  unassigned: { provider: string; sessions: number }[];
}

export interface SidebarModel {
  gauges: GaugeView[];
  liveCount: number;
  backgroundCount: number;
  adapters: FilterOption[];
  projects: FilterOption[];
  tree: ProjectNode[];
  sources: SourceView[];
  profiles: FilterOption[];
  accounts: AccountsView;
  relays: RelayView[];
  refresh: { enabled: boolean; reason: string };
  filters: Filters;
  privateMode: boolean;
  total: number;
}

export interface RowView {
  id: string;
  laneId: string;
  lane: string;
  at?: number;
  kind: string;
  label: string;
  text?: string;
  textTruncated?: boolean;
  output?: string;
  outputTruncated?: boolean;
  status?: string;
  command?: string;
  exitCode?: number;
  durationMs?: number;
  file?: string;
  turnId?: string;
  /** Opaque exact-identity hashes used to match provisional stream rows. Never shown. */
  nativeKeys?: string[];
  /** Membership of a repeated-call streak. The first row of a streak carries the group head. */
  loop?: { id: string; tool: string; count: number; live: boolean };
  signals?: SignalView[];
  /** End-of-turn marker links to the last confirmed edit and the last check. */
  links?: { edit?: RowTarget; check?: RowTarget };
}

export interface ToolView {
  name: string;
  target?: string;
  line?: string;
}

export interface AgentNode {
  id: string;
  laneId: string;
  parent?: string;
  title: string;
  kind: 'main' | 'agent' | 'codex-run';
  status: string;
  tone: StatusTone;
  model?: string;
  effort?: string;
  elapsedMs?: number;
  tokens?: number;
  tokenLabel: string;
  contextPercent?: number;
  contextApproximate?: boolean;
  /** High or Critical only. Normal and unknown capacity have no level. */
  contextLevel?: 'High' | 'Critical';
  signals: SignalView[];
  parentInfo: ParentInfo;
  parentTitle?: string;
  transcript: boolean;
  /** Session that owns the transcript, which differs from the open session for a linked Codex run. */
  sessionId: string;
  tools: ToolView[];
  note?: string;
}

export interface FileItem {
  actionId: string;
  kind: string;
  status: string;
  laneTitle: string;
  hasDiff: boolean;
  note?: string;
}

export interface FileGroup {
  path: string;
  read: number;
  changed: number;
  mentioned: number;
  agents: string[];
  openId?: string;
  diffId?: string;
  diffNote?: string;
  items: FileItem[];
}

export interface TokenRow {
  label: string;
  input?: number;
  cacheRead?: number;
  cacheWrite?: number;
  output?: number;
  reasoning?: number;
  total?: number;
}

export interface UsageView {
  tokens: TokenRow[];
  scope: string;
  partial: boolean;
}

export interface TaskView {
  id: string;
  sessionId: string;
  title: string;
  status: string;
  tone: StatusTone;
  provider: string;
  project: string;
  lane: string;
  at?: number;
}

/** One model and effort pair observed in an agent's recorded turns. */
export interface ObservedModelRow {
  lane: string;
  model?: string;
  effort?: string;
  /** Turns that recorded this pair. Absent when only a lane-level record exists. */
  turns?: number;
  /** Evidence source label, or Not recorded. */
  source: string;
  /** The pair currently shown for the agent. */
  current: boolean;
}

export interface SessionDetail {
  id: string;
  title: string;
  provider: string;
  profile?: string;
  project: string;
  branch?: string;
  status: string;
  tone: StatusTone;
  model?: string;
  effort?: string;
  observed: ObservedModelRow[];
  elapsedMs?: number;
  agentCount: number;
  contextPercent?: number;
  contextApproximate?: boolean;
  contextLevel?: 'High' | 'Critical';
  contextText: string;
  usageText: string;
  /** Header summary: live streak count, latest turn outcome and context level. */
  signals: { liveLoops: number; outcome?: SignalView; context?: SignalView };
  parent: ParentInfo;
  breadcrumb: Crumb[];
  rows: RowView[];
  rowsOmitted: number;
  agents: AgentNode[];
  files: FileGroup[];
  usage: UsageView;
  tasks: TaskView[];
  lanes: LaneOption[];
  privateMode: boolean;
  partial: boolean;
  /** The recorded evidence stopped growing before the session was fully read. */
  note?: string;
}

export interface DayBar {
  day: string;
  claude: number;
  codex: number;
  total: number;
}

export interface ModelRow {
  provider: string;
  model: string;
  input?: number;
  cacheRead?: number;
  cacheWrite?: number;
  output?: number;
  total?: number;
}

export interface UsageFilters {
  range: '7' | '30' | 'all';
  project: string;
  adapter: string;
}

export interface UsageModel {
  gauges: GaugeView[];
  otherGauges: GaugeView[];
  filters: UsageFilters;
  projects: FilterOption[];
  adapters: FilterOption[];
  days: DayBar[];
  models: ModelRow[];
  summaries: { provider: string; tokens: number; context?: number }[];
  partial: boolean;
  relays: RelayView[];
  refresh: { enabled: boolean; reason: string };
}

export interface SlashOption {
  name: string;
  description: string;
  arguments?: string;
  route: 'Local' | 'Native' | 'Official terminal';
  reason?: string;
}

export interface ChatCardAction {
  id: string;
  label: string;
  input?: { label: string; value?: string; maxLength: number; multiline?: boolean };
}

/** A transcript link that reuses an existing panel route. Without a `request` or `tab` it is shown as an unavailable reason. */
export interface CardLink {
  label: string;
  request?: Extract<PanelRequest, { type: 'openDiff' | 'openTranscript' | 'goto' | 'openSessionView' }>;
  tab?: 'map' | 'files';
  reason?: string;
}

export interface ChatCardEntry {
  title: string;
  detail?: string;
  links?: readonly CardLink[];
  actions?: readonly ChatCardAction[];
}

export interface ChatCard {
  title: string;
  /** Render as a collapsed block with the title as its summary. Used for folded tool activity and agent groups. */
  folded?: boolean;
  scope: string;
  state: 'loading' | 'ready' | 'empty' | 'unavailable' | 'denied' | 'changed';
  message?: string;
  /** Announce completed or failed results without announcing each live update. */
  announcement?: string;
  entries?: readonly ChatCardEntry[];
  actions?: readonly ChatCardAction[];
  gauges?: readonly GaugeView[];
  usage?: UsageView;
  diff?: readonly { heading: string; lines: readonly { text: string; before?: number; after?: number }[] }[];
}

/** One live permission request shown inline at its tool row. The raw input never leaves the host. */
export interface ChatApproval {
  /** Opaque host-issued id. */
  id: string;
  toolName: string;
  description?: string;
  /** Bounded, redacted argument summary. */
  preview: string;
  state: 'pending' | 'allowed' | 'denied' | 'expired' | 'closed' | 'interrupted';
  /** Why the card was retired, or why a decision was refused. */
  note?: string;
}

export interface ChatRow {
  id: string;
  role: 'user' | 'assistant' | 'tool' | 'notice' | 'error';
  text: string;
  state?: 'pending' | 'failed' | 'uncertain';
  card?: ChatCard;
  approval?: ChatApproval;
  delegation?: AgentDelegation;
}

export interface AgentIdentity {
  label: string;
  provider: string;
  status: 'Running' | 'Completed' | 'Failed' | 'Stopped' | 'Outcome unknown';
  tone: StatusTone;
  elapsedMs?: number;
}

export interface AgentDelegation extends AgentIdentity {
  /** Stable opaque row identity for restoring focus, including when a transcript arrives late. */
  id: string;
  /** Opaque offer issued for this editor, parent scope and spawning row. */
  ref?: string;
  recent?: string;
  reason?: string;
  links?: readonly CardLink[];
}

export interface AgentToolActivity {
  input?: string;
  output?: string;
  stdout?: string;
  stderr?: string;
  outputRef?: string;
  outputTruncated?: boolean;
  durationMs?: number;
  exitCode?: number;
  status?: string;
  diff?: ChatCard['diff'];
}

export interface AgentActivityRow {
  id: string;
  /** An evidence summary outside the ordered activity feed. */
  synthetic?: boolean;
  kind: 'prompt' | 'delegatedPrompt' | 'commentary' | 'message' | 'tool' | 'result' | 'final' | 'parentResult' | 'notice';
  label: string;
  text?: string;
  tool?: AgentToolActivity;
  children?: readonly AgentDelegation[];
}

export interface AgentBreadcrumb {
  id: string;
  label: string;
  /** Opaque ancestor reference. The current location has no reference. */
  ref?: string;
}

export interface AgentActivity {
  state: 'ready' | 'loading' | 'waiting' | 'transcriptUnavailable' | 'sourceUnavailable' | 'emptyActive' | 'empty' | 'private';
  rows: readonly AgentActivityRow[];
  historyPartial?: boolean;
  earlier?: boolean;
  finalMissing?: boolean;
  links?: readonly CardLink[];
}

export interface AgentPopup extends AgentActivity {
  id: string;
  agent: AgentIdentity;
  breadcrumbs: readonly AgentBreadcrumb[];
}

/** Changes to selection, privacy or paging advance the revision. Live updates keep it. */
export interface AgentReader {
  revision: number;
  privateMode: boolean;
  popup?: AgentPopup;
  /** Delegation block to focus after stepping up or closing. */
  returnTo?: string;
  earlier?: boolean;
  /** Discard previously rendered and parked activity after an access change. */
  invalidate?: boolean;
}

/** Live, owner-bound facts a chat worker reported. Absent fields are unknown, never guessed. */
export interface ChatLive {
  model?: string;
  permissionMode?: string;
  fastMode?: string;
  /** Epoch milliseconds when the active turn was sent. */
  turnStartedAt?: number;
  /** Rows still waiting for delivery confirmation. */
  pending: number;
}

/** One status-line item. `known` is false when the value is not reported, and `value` then says why. */
export interface ChatStatusItem {
  id: 'state' | 'profile' | 'elapsed' | 'model' | 'mode' | 'context' | 'tokens' | 'limit' | 'pending';
  label: string;
  value: string;
  known: boolean;
  /** Provenance and freshness, shown as a tooltip. */
  detail?: string;
  /** For the elapsed item: epoch milliseconds the webview counts from. */
  since?: number;
}

export interface ChatStatus {
  items: readonly ChatStatusItem[];
  /** Whether the Esc hint applies to the current turn. */
  interruptHint: boolean;
}

/** Opaque, conversation-scoped identifier issued by the host. */
export type ChatAttachmentId = string;

export interface ChatAttachmentChip {
  id: ChatAttachmentId;
  kind: 'file' | 'selection' | 'image';
  mode: 'reference' | 'included';
  label: string;
  bytes: number;
}

export interface ChatAttachmentOffer {
  id: ChatAttachmentId;
  label: string;
}

export interface ChatAttachmentsView {
  scope: string;
  chips: readonly ChatAttachmentChip[];
  content: boolean;
  search?: { request: number; offers: readonly ChatAttachmentOffer[] };
  result?: { request: number; error?: string };
  sendError?: string;
}

export interface ChatView {
  key: string;
  title: string;
  project?: string;
  provider?: string;
  profile?: string;
  state: 'draft' | 'view-only' | 'starting' | 'idle' | 'working' | 'interrupting' | 'blocked';
  reason?: string;
  rows: readonly ChatRow[];
  draft: string;
  /** Latest edit received by the host. Preserves edits newer than a model update. */
  revision: number;
  canSend: boolean;
  canContinue: boolean;
  canInterrupt: boolean;
  canRetry: boolean;
  canChooseScope: boolean;
  /** Shift+Tab can send a verified permission-mode change now. */
  canCycleMode?: boolean;
  privateMode: boolean;
  commands?: readonly SlashOption[];
  commandScope?: string;
  literalText?: boolean;
  attachments?: ChatAttachmentsView;
  live?: ChatLive;
  status?: ChatStatus;
}

export type PanelModel =
  | { mode: 'chat'; chat: ChatView; id?: string; session?: SessionDetail }
  | { mode: 'session'; session: SessionDetail }
  | { mode: 'usage'; usage: UsageModel }
  | { mode: 'tasks'; tasks: TaskView[]; privateMode: boolean }
  | { mode: 'empty'; message: string };

export type RelayCommand = 'enable' | 'decline' | 'uninstall' | 'refresh';
export type PanelTab = 'chat' | 'timeline' | 'map' | 'files' | 'usage' | 'tasks';

export type HostMessage =
  | { type: 'sidebar'; model: SidebarModel }
  | { type: 'agentReader'; reader: AgentReader }
  /** `tab` is set only when the host opens the panel on a specific tab. `focus` is set when Open parent targets a row. */
  | { type: 'panel'; model: PanelModel; tab?: PanelTab; focus?: { lane: string; row: string }; back?: boolean;
    files?: { search: string; kind: 'all' | 'changed' | 'read' | 'mentioned' }; reader?: AgentReader };

export type SidebarRequest =
  | { type: 'ready' }
  | { type: 'newChat' }
  | { type: 'continueChat'; id: string }
  | { type: 'filter'; filters: Filters }
  | { type: 'loadOlder'; project: string }
  | { type: 'openSession'; id: string }
  | { type: 'openMap'; id: string }
  | { type: 'openParent'; id: string }
  | { type: 'openUsage' }
  | { type: 'openTasks' }
  | { type: 'accountStatus'; profile: string }
  | { type: 'relay'; command: RelayCommand; profile: string };

export type ChatAttachmentRequest = (
  | { type: 'chatAttachmentSearch'; query: string }
  | { type: 'chatAttachmentPick'; source: 'fileReference' | 'fileContent' | 'selection' | 'selectionReference' }
  | { type: 'chatAttachmentAdd'; id: ChatAttachmentId }
  | { type: 'chatAttachmentRemove'; id: ChatAttachmentId }
  | { type: 'chatAttachmentPaste'; png: string }
) & { scope: string; request: number };

export type ChatSendRequest = { type: 'chatSend'; revision: number; text: string; attachments?: readonly ChatAttachmentId[] };

export type PanelRequest =
  | { type: 'ready' }
  | { type: 'chatDraft'; revision: number; text: string }
  | ChatSendRequest
  | ChatAttachmentRequest
  | { type: 'chatCardAction'; id: string; input?: string }
  | { type: 'chatContinue' }
  | { type: 'chatInterrupt' }
  | { type: 'chatApproval'; id: string; decision: 'allow' | 'deny' }
  | { type: 'chatCycleMode' }
  | { type: 'chatRetry' }
  | { type: 'chatChooseScope' }
  | { type: 'panelBack' }
  | { type: 'openFile'; id: string }
  | { type: 'openDiff'; id: string }
  | { type: 'openTranscript'; session: string; lane: string }
  | { type: 'openSession'; id: string }
  | { type: 'openSessionView'; session: string; tab: 'map' | 'files' }
  | { type: 'agentEnter' | 'agentJump' | 'agentOutput'; revision: number; ref: string }
  | { type: 'agentBack' | 'agentClose' | 'agentEarlier'; revision: number }
  /** Open a session at a row. `lane` and `row` are empty to open the session without a target. */
  | { type: 'goto'; session: string; lane: string; row: string }
  /** Open the parent of the current session or lane. `lane` is empty for the main lane. */
  | { type: 'openParent'; session: string; lane: string }
  | { type: 'openSettings' }
  | { type: 'usageFilters'; filters: UsageFilters }
  | { type: 'relay'; command: RelayCommand; profile: string };

const sessionId = /^[a-f0-9]{32}$/;
const actionId = /^[a-f0-9]{64}$/;

function shape(value: unknown, keys: readonly string[]): value is Record<string, unknown> {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false;
  const present = Object.keys(value);
  return present.length === keys.length && keys.every(key => present.includes(key));
}

function text(value: unknown, max: number): value is string {
  return typeof value === 'string' && value.length <= max;
}

export const maxSearch = 200;
export const maxChatDraft = 32_000;
export const maxChatAttachments = 8;
export const maxAttachmentBytes = 512 * 1024;
export const maxAttachmentTotalBytes = 560 * 1024;
/** Provider id, a colon and a profile id of up to 160 characters. */
export const maxProfileKey = 180;

export function isFilters(value: unknown): value is Filters {
  const base = shape(value, ['search', 'adapter', 'project', 'warnings']) || shape(value, ['search', 'adapter', 'project', 'warnings', 'profile']);
  return base && text(value.search, maxSearch) && text(value.adapter, 40) && text(value.project, 64)
    && typeof value.warnings === 'boolean' && (!('profile' in value) || text(value.profile, maxProfileKey));
}

export function isUsageFilters(value: unknown): value is UsageFilters {
  return shape(value, ['range', 'project', 'adapter']) && (value.range === '7' || value.range === '30' || value.range === 'all')
    && text(value.project, 64) && text(value.adapter, 40);
}

function isRelayCommand(value: unknown): value is RelayCommand {
  return value === 'enable' || value === 'decline' || value === 'uninstall' || value === 'refresh';
}

/** Validate a message from the sidebar webview. Anything unknown is rejected. */
export function parseSidebarRequest(message: unknown): SidebarRequest | undefined {
  if (typeof message !== 'object' || message === null) return undefined;
  const type = (message as { type?: unknown }).type;
  if ((type === 'ready' || type === 'newChat') && shape(message, ['type'])) return { type };
  if (type === 'openUsage' && shape(message, ['type'])) return { type };
  if (type === 'openTasks' && shape(message, ['type'])) return { type };
  if (type === 'accountStatus' && shape(message, ['type', 'profile']) && text(message.profile, maxProfileKey)
    && message.profile) return { type, profile: message.profile };
  if (type === 'filter' && shape(message, ['type', 'filters']) && isFilters(message.filters)) return { type, filters: message.filters };
  if (type === 'loadOlder' && shape(message, ['type', 'project']) && text(message.project, 64)) return { type, project: message.project };
  if ((type === 'openSession' || type === 'openMap' || type === 'openParent' || type === 'continueChat') && shape(message, ['type', 'id'])
    && typeof message.id === 'string' && sessionId.test(message.id)) return { type, id: message.id };
  if (type === 'relay' && shape(message, ['type', 'command', 'profile']) && isRelayCommand(message.command)
    && text(message.profile, 64)) {
    return { type, command: message.command, profile: message.profile };
  }
  return undefined;
}

function optionalId(value: unknown): value is string {
  return typeof value === 'string' && (value === '' || sessionId.test(value));
}

function readerRevision(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

function attachmentId(value: unknown): value is ChatAttachmentId {
  return typeof value === 'string' && value.length === 64 && actionId.test(value);
}

function attachmentIds(value: unknown): value is readonly ChatAttachmentId[] {
  return Array.isArray(value) && value.length <= maxChatAttachments && Array.from(value).every(attachmentId)
    && new Set(value).size === value.length;
}

function pngPayload(value: unknown): value is string {
  if (!text(value, 4 * Math.ceil(maxAttachmentBytes / 3)) || value.length === 0 || value.length % 4 !== 0
    || /[^A-Za-z0-9+/=]/.test(value)) return false;
  const padding = value.endsWith('==') ? 2 : value.endsWith('=') ? 1 : 0;
  const firstPadding = value.indexOf('=');
  return (firstPadding === -1 || firstPadding === value.length - padding)
    && value.length / 4 * 3 - padding <= maxAttachmentBytes;
}

/** Validate a message from the session panel webview. */
export function parsePanelRequest(message: unknown): PanelRequest | undefined {
  if (typeof message !== 'object' || message === null) return undefined;
  const type = (message as { type?: unknown }).type;
  if (type === 'ready' && shape(message, ['type'])) return { type };
  if (type === 'panelBack' && shape(message, ['type'])) return { type };
  if ((type === 'agentEnter' || type === 'agentJump' || type === 'agentOutput')
    && shape(message, ['type', 'revision', 'ref']) && readerRevision(message.revision)
    && typeof message.ref === 'string' && actionId.test(message.ref)) return { type, revision: message.revision, ref: message.ref };
  if ((type === 'agentBack' || type === 'agentClose' || type === 'agentEarlier')
    && shape(message, ['type', 'revision']) && readerRevision(message.revision)) return { type, revision: message.revision };
  if ((type === 'chatContinue' || type === 'chatInterrupt' || type === 'chatRetry' || type === 'chatChooseScope' || type === 'chatCycleMode')
    && shape(message, ['type'])) return { type };
  if ((type === 'chatDraft' || type === 'chatSend') && shape(message, ['type', 'revision', 'text'])
    && readerRevision(message.revision) && text(message.text, maxChatDraft)) {
    return { type, revision: message.revision, text: message.text };
  }
  if (type === 'chatSend' && shape(message, ['type', 'revision', 'text', 'attachments'])
    && readerRevision(message.revision) && text(message.text, maxChatDraft) && attachmentIds(message.attachments)) {
    return { type, revision: message.revision, text: message.text, attachments: [...message.attachments] };
  }
  const attachmentFields = ['type', 'scope', 'request'];
  if ((type === 'chatAttachmentAdd' || type === 'chatAttachmentRemove')
    && shape(message, [...attachmentFields, 'id']) && attachmentId(message.scope)
    && readerRevision(message.request) && attachmentId(message.id)) {
    return { type, scope: message.scope, request: message.request, id: message.id };
  }
  if (type === 'chatAttachmentSearch' && shape(message, [...attachmentFields, 'query'])
    && attachmentId(message.scope) && readerRevision(message.request)
    && text(message.query, maxSearch) && !/[\x00-\x1f\x7f]/.test(message.query)) {
    return { type, scope: message.scope, request: message.request, query: message.query };
  }
  if (type === 'chatAttachmentPick' && shape(message, [...attachmentFields, 'source'])
    && attachmentId(message.scope) && readerRevision(message.request)
    && (message.source === 'fileReference' || message.source === 'fileContent' || message.source === 'selection'
      || message.source === 'selectionReference')) {
    return { type, scope: message.scope, request: message.request, source: message.source };
  }
  if (type === 'chatAttachmentPaste' && shape(message, [...attachmentFields, 'png'])
    && attachmentId(message.scope) && readerRevision(message.request) && pngPayload(message.png)) {
    return { type, scope: message.scope, request: message.request, png: message.png };
  }
  if (type === 'chatApproval' && shape(message, ['type', 'id', 'decision']) && typeof message.id === 'string'
    && actionId.test(message.id) && (message.decision === 'allow' || message.decision === 'deny')) {
    return { type, id: message.id, decision: message.decision };
  }
  if (type === 'chatCardAction' && (shape(message, ['type', 'id']) || shape(message, ['type', 'id', 'input']))
    && typeof message.id === 'string' && actionId.test(message.id)) {
    if (!('input' in message)) return { type, id: message.id };
    if (text(message.input, maxChatDraft)) return { type, id: message.id, input: message.input };
  }
  if ((type === 'openFile' || type === 'openDiff') && shape(message, ['type', 'id']) && typeof message.id === 'string'
    && actionId.test(message.id)) return { type, id: message.id };
  if (type === 'openTranscript' && shape(message, ['type', 'session', 'lane']) && typeof message.session === 'string'
    && typeof message.lane === 'string' && sessionId.test(message.session) && sessionId.test(message.lane)) {
    return { type, session: message.session, lane: message.lane };
  }
  if (type === 'openSession' && shape(message, ['type', 'id']) && typeof message.id === 'string'
    && sessionId.test(message.id)) return { type, id: message.id };
  if (type === 'openSessionView' && shape(message, ['type', 'session', 'tab']) && typeof message.session === 'string'
    && sessionId.test(message.session) && (message.tab === 'map' || message.tab === 'files')) {
    return { type, session: message.session, tab: message.tab };
  }
  if (type === 'openSettings' && shape(message, ['type'])) return { type };
  if (type === 'goto' && shape(message, ['type', 'session', 'lane', 'row']) && typeof message.session === 'string'
    && sessionId.test(message.session) && optionalId(message.lane) && optionalId(message.row)) {
    return { type, session: message.session, lane: message.lane, row: message.row };
  }
  if (type === 'openParent' && shape(message, ['type', 'session', 'lane']) && typeof message.session === 'string'
    && sessionId.test(message.session) && optionalId(message.lane)) {
    return { type, session: message.session, lane: message.lane };
  }
  if (type === 'usageFilters' && shape(message, ['type', 'filters']) && isUsageFilters(message.filters)) {
    return { type, filters: message.filters };
  }
  if (type === 'relay' && shape(message, ['type', 'command', 'profile']) && isRelayCommand(message.command)
    && text(message.profile, 64)) {
    return { type, command: message.command, profile: message.profile };
  }
  return undefined;
}

export function isHostMessage(value: unknown): value is HostMessage {
  if (typeof value !== 'object' || value === null) return false;
  const type = (value as { type?: unknown }).type;
  if (type === 'agentReader') {
    const reader = (value as { reader?: Partial<AgentReader> }).reader;
    return !!reader && readerRevision(reader.revision) && typeof reader.privateMode === 'boolean';
  }
  return (type === 'sidebar' || type === 'panel') && typeof (value as { model?: unknown }).model === 'object'
    && (value as { model?: unknown }).model !== null;
}
