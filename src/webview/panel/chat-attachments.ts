import { maxAttachmentBytes, maxAttachmentTotalBytes, maxChatAttachments, maxSearch } from '../../shared/protocol';
import type { ChatAttachmentId, ChatAttachmentOffer, ChatAttachmentsView, PanelRequest } from '../../shared/protocol';
import { button, clean, el, preserve } from '../dom';

const mentionListId = 'chat-mention-list';
const attachActionsId = 'chat-attachment-actions';
const searchDelay = 120;

export interface MentionRange {
  start: number;
  end: number;
  query: string;
}

/** A standalone @ token at the caret. Quotes allow searches for paths containing spaces. */
export function mentionAt(value: string, start: number, end: number): MentionRange | undefined {
  if (start !== end || start < 1 || start > value.length || /^[!/]/.test(value.trimStart())) return undefined;
  const line = value.lastIndexOf('\n', start - 1) + 1;
  const match = /(?:^|[^\S\r\n])@(?:"([^"\r\n]*)(")?|([^\s@"]*))$/.exec(value.slice(line, start));
  const query = match?.[1] ?? match?.[3];
  if (!match || query === undefined || query.length > maxSearch || /[\x00-\x1f\x7f]/.test(query)) return undefined;
  const tail = value.slice(start);
  const ending = match[2] ? 0 : (match[1] === undefined ? /^[^\s@"]*/ : /^[^"\r\n]*"/).exec(tail)?.[0].length ?? 0;
  return { start: line + match.index + match[0].indexOf('@'), end: start + ending, query };
}

interface MentionEdit extends MentionRange {
  value: string;
  caret: number;
}

interface PendingAction {
  scope: string;
  request: number;
  mention?: MentionEdit;
}

type PickSource = 'fileReference' | 'fileContent' | 'selection' | 'selectionReference';

/** Composer attachment controls. Only host-projected chips and opaque offers are rendered. */
export class ChatAttachments {
  private readonly attach = button('Attach', () => this.toggleActions(), {
    attrs: { 'aria-expanded': 'false', 'aria-controls': attachActionsId },
  });
  private readonly reference = button('Choose file reference', () => this.pick('fileReference'));
  private readonly content = button('Include file content', () => this.pick('fileContent'));
  private readonly selection = button('Include editor selection', () => this.pick(this.view?.content ? 'selection' : 'selectionReference'));
  private readonly actions = el('div', {
    cls: 'chat-attachment-actions', attrs: { id: attachActionsId, hidden: true },
  }, this.reference, this.content, this.selection);
  private readonly controls = el('div', { cls: 'chat-attachment-controls' }, this.attach, this.actions);
  private readonly chips = el('ul', { cls: 'chat-attachment-chips', attrs: { 'aria-label': 'Attachments', hidden: true } });
  private readonly list = el('ul', {
    cls: 'chat-mention-list', attrs: { id: mentionListId, role: 'listbox', 'aria-label': 'Workspace files' },
  });
  private readonly empty = el('p', { cls: 'chat-mention-empty' });
  private readonly menu = el('div', { cls: 'chat-mention-menu', attrs: { hidden: true } },
    el('p', { cls: 'chat-mention-heading', text: 'Workspace files' }), this.list, this.empty);
  private readonly status = el('span', {
    cls: 'visually-hidden', attrs: { role: 'status', 'aria-atomic': 'true' },
  });
  private readonly error = el('p', { cls: 'chat-attachment-error', attrs: { role: 'status', 'aria-atomic': 'true', hidden: true } });
  readonly element = el('div', { cls: 'chat-attachments', attrs: { hidden: true } },
    this.menu, this.chips, this.controls, this.error, this.status);

  private view?: ChatAttachmentsView;
  private operation?: PendingAction;
  // A new document can reuse the same host conversation. Start beyond previous requests from that document.
  private serial = Date.now() * 1024;
  private timer?: ReturnType<typeof setTimeout>;
  private search?: { query: string; request: number };
  private dismissed?: MentionEdit;
  private offers: readonly ChatAttachmentOffer[] = [];
  private active = -1;
  private renderedChips = '';
  private renderedOffers = '';
  private actionError?: string;
  private composing = false;
  private previousControls: string | null = null;

  constructor(
    private readonly input: HTMLTextAreaElement,
    private readonly post: (request: PanelRequest) => void,
    private readonly onDraftChanged: () => void,
    private readonly onStateChanged: () => void,
  ) {
    for (const name of ['focus', 'click', 'select', 'keyup'] as const) {
      this.input.addEventListener(name, () => this.refreshSearch());
    }
    this.input.addEventListener('focus', () => this.showActions(false));
    this.input.addEventListener('blur', () => this.closeSearch());
    this.input.addEventListener('compositionstart', () => { this.composing = true; this.closeSearch(); });
    this.input.addEventListener('compositionend', () => { this.composing = false; this.refreshSearch(); });
    this.input.addEventListener('paste', event => { void this.paste(event); });
    this.controls.addEventListener('focusout', event => {
      if (!(event.relatedTarget instanceof Node) || !this.controls.contains(event.relatedTarget)) this.showActions(false);
    });
    this.controls.addEventListener('keydown', event => {
      if (event.key !== 'Escape' || this.actions.hidden) return;
      event.preventDefault();
      event.stopPropagation();
      this.showActions(false);
      this.attach.focus({ preventScroll: true });
    });
  }

  get ids(): readonly ChatAttachmentId[] {
    return this.view?.chips.map(chip => chip.id) ?? [];
  }

  get pending(): boolean {
    return this.operation !== undefined;
  }

  get open(): boolean {
    return !this.menu.hidden;
  }

  reset(): void {
    this.view = undefined;
    this.operation = undefined;
    this.dismissed = undefined;
    this.actionError = undefined;
    this.composing = false;
    this.showActions(false);
    this.closeSearch();
    this.renderControls();
  }

  update(view: ChatAttachmentsView | undefined): void {
    if (this.view?.scope !== view?.scope) this.reset();
    this.view = view;
    const operation = this.operation;
    if (operation && view?.result?.request === operation.request) this.finish(operation, view.result.error);
    this.renderControls();
    this.refreshSearch();
  }

  inputChanged(): void {
    this.refreshSearch();
  }

  dismiss(): void {
    this.dismissed = this.currentMention();
    this.closeSearch();
    this.showActions(false);
  }

  handleKey(event: KeyboardEvent): boolean {
    if (this.menu.hidden || event.defaultPrevented || event.isComposing || event.keyCode === 229
      || event.shiftKey || event.ctrlKey || event.altKey || event.metaKey) return false;
    switch (event.key) {
      case 'Escape':
        this.dismiss();
        break;
      case 'ArrowUp':
      case 'ArrowDown': {
        const delta = event.key === 'ArrowUp' ? -1 : 1;
        if (this.offers.length) this.setActive((this.active + delta + this.offers.length) % this.offers.length, true);
        break;
      }
      case 'Tab':
        if (!this.offers[this.active]) { this.dismiss(); return false; }
        if (!event.repeat) this.add(this.offers[this.active]!);
        break;
      case 'Enter':
        if (!event.repeat && this.offers[this.active]) this.add(this.offers[this.active]!);
        break;
      default:
        return false;
    }
    event.preventDefault();
    event.stopPropagation();
    return true;
  }

  private currentMention(): MentionEdit | undefined {
    const { value, selectionStart: caret, selectionEnd } = this.input;
    const range = mentionAt(value, caret, selectionEnd);
    return range && { ...range, value, caret };
  }

  private refreshSearch(): void {
    const view = this.view;
    const mention = this.currentMention();
    if (!view || !mention || this.pending || this.composing || this.input.disabled || document.activeElement !== this.input
      || view.chips.length >= maxChatAttachments) {
      this.closeSearch();
      return;
    }
    if (this.dismissed?.value === mention.value && this.dismissed.caret === mention.caret) return;
    this.dismissed = undefined;
    if (!this.search || this.search.query !== mention.query) {
      this.closeSearch();
      const search = { query: mention.query, request: ++this.serial };
      this.search = search;
      this.timer = setTimeout(() => {
        if (this.search !== search || this.view?.scope !== view.scope) return;
        this.post({ type: 'chatAttachmentSearch', scope: view.scope, ...search });
      }, searchDelay);
    }
    if (this.menu.hidden) {
      this.previousControls = this.input.getAttribute('aria-controls');
      this.menu.hidden = false;
      this.input.setAttribute('aria-controls', mentionListId);
    }
    const result = view.search?.request === this.search.request ? view.search : undefined;
    this.renderSearch(result?.offers ?? [], !result);
  }

  private renderSearch(offers: readonly ChatAttachmentOffer[], loading: boolean): void {
    const signature = JSON.stringify(offers);
    if (signature !== this.renderedOffers) {
      this.offers = offers;
      this.renderedOffers = signature;
      this.list.replaceChildren(...offers.map((offer, index) => el('li', {
        cls: 'chat-mention-option', text: offer.label,
        attrs: { id: `${mentionListId}-${index}`, role: 'option', 'aria-selected': 'false' },
        on: {
          pointerdown: event => { if (event.button === 0) event.preventDefault(); },
          click: () => this.add(offer),
        },
      })));
      this.active = offers.length ? 0 : -1;
    }
    this.setActive(this.active);
    this.list.hidden = offers.length === 0;
    this.empty.hidden = offers.length > 0;
    const status = loading ? 'Searching workspace…' : offers.length === 0 ? 'No matching workspace files.'
      : offers.length === 1 ? 'One matching workspace file.' : `${offers.length} matching workspace files.`;
    if (!this.empty.hidden && this.empty.textContent !== status) this.empty.textContent = status;
    if (this.status.textContent !== status) this.status.textContent = status;
  }

  private setActive(index: number, reveal = false): void {
    if (index !== this.active) this.list.children[this.active]?.setAttribute('aria-selected', 'false');
    this.active = index;
    const current = this.list.children[index];
    if (current) {
      if (current.getAttribute('aria-selected') !== 'true') current.setAttribute('aria-selected', 'true');
      if (this.input.getAttribute('aria-activedescendant') !== current.id) this.input.setAttribute('aria-activedescendant', current.id);
      if (reveal) current.scrollIntoView({ block: 'nearest' });
    } else if (this.input.getAttribute('aria-activedescendant')?.startsWith(`${mentionListId}-`)) {
      this.input.removeAttribute('aria-activedescendant');
    }
  }

  private closeSearch(): void {
    clearTimeout(this.timer);
    this.timer = undefined;
    this.search = undefined;
    this.setActive(-1);
    if (this.input.getAttribute('aria-controls') === mentionListId) {
      if (this.previousControls === null) this.input.removeAttribute('aria-controls');
      else this.input.setAttribute('aria-controls', this.previousControls);
    }
    this.previousControls = null;
    this.menu.hidden = true;
    if (this.status.textContent) this.status.textContent = '';
    if (this.list.childElementCount) this.list.replaceChildren();
    this.empty.textContent = '';
    this.offers = [];
    this.renderedOffers = '';
  }

  private toggleActions(): void {
    this.dismissed = this.currentMention();
    this.closeSearch();
    this.showActions(this.actions.hidden);
  }

  private showActions(open: boolean): void {
    this.actions.hidden = !open;
    this.attach.setAttribute('aria-expanded', String(open));
  }

  private renderControls(): void {
    const view = this.view;
    this.element.hidden = !view;
    const chips = view?.chips ?? [];
    const limit = chips.length >= maxChatAttachments;
    this.reference.disabled = this.pending || limit;
    this.content.hidden = !view?.content;
    this.selection.textContent = view?.content ? 'Include editor selection' : 'Attach editor selection as reference';
    this.content.disabled = this.selection.disabled = this.reference.disabled;
    this.attach.textContent = this.pending ? 'Attaching…' : 'Attach';
    const signature = JSON.stringify(chips);
    if (signature !== this.renderedChips) {
      this.renderedChips = signature;
      const focused = this.chips.contains(document.activeElement);
      preserve(this.chips, () => this.chips.replaceChildren(...chips.map(chip => el('li', { cls: 'chat-attachment-chip' },
        el('span', { text: chip.label }),
        el('span', { cls: 'chat-attachment-mode', text: chip.mode === 'reference' ? 'Reference only' : 'Included content' }),
        button('Remove', () => this.remove(chip.id), {
          attrs: { 'data-key': chip.id, 'aria-label': 'Remove attachment ' + clean(chip.label) },
        }),
      ))));
      if (focused && !this.chips.contains(document.activeElement) && view) this.attach.focus({ preventScroll: true });
    }
    this.chips.hidden = chips.length === 0;
    const message = clean(view?.sendError ?? this.actionError ?? (limit ? 'Attachment limit reached.' : ''));
    if (this.error.textContent !== message) this.error.textContent = message;
    this.error.hidden = !message;
  }

  private begin(mention?: MentionEdit): PendingAction | undefined {
    if (this.operation || !this.view) return undefined;
    const operation = { scope: this.view.scope, request: ++this.serial, mention };
    this.operation = operation;
    this.actionError = undefined;
    this.closeSearch();
    this.renderControls();
    this.onStateChanged();
    return operation;
  }

  private finish(operation: PendingAction, error?: string): void {
    if (this.operation !== operation) return;
    this.operation = undefined;
    this.actionError = error;
    const mention = operation.mention;
    if (mention && !error && this.input.value === mention.value && this.input.selectionStart === mention.caret
      && this.input.selectionEnd === mention.caret) {
      this.input.setRangeText('', mention.start, mention.end, 'end');
      this.onDraftChanged();
    } else if (mention && error) {
      this.dismissed = mention;
    }
    this.renderControls();
    this.onStateChanged();
  }

  private pick(source: PickSource): void {
    if (this.actions.hidden || this.reference.disabled || ((source === 'fileContent' || source === 'selection') && !this.view?.content)) return;
    this.showActions(false);
    this.attach.focus({ preventScroll: true });
    const operation = this.begin();
    if (operation) this.post({ type: 'chatAttachmentPick', scope: operation.scope, request: operation.request, source });
  }

  private add(offer: ChatAttachmentOffer): void {
    const mention = this.currentMention();
    if (this.menu.hidden || !mention || this.search?.query !== mention.query || !this.offers.some(item => item.id === offer.id)) return;
    const operation = this.begin(mention);
    if (operation) this.post({ type: 'chatAttachmentAdd', scope: operation.scope, request: operation.request, id: offer.id });
  }

  private remove(id: ChatAttachmentId): void {
    const operation = this.begin();
    if (operation) this.post({ type: 'chatAttachmentRemove', scope: operation.scope, request: operation.request, id });
  }

  private async paste(event: ClipboardEvent): Promise<void> {
    const clipboard = event.clipboardData;
    if (!clipboard || !this.view || this.input.disabled || event.defaultPrevented) return;
    const image = Array.from(clipboard.files).find(file => file.type.startsWith('image/'))
      ?? Array.from(clipboard.items).find(item => item.kind === 'file' && item.type.startsWith('image/'))?.getAsFile();
    if (!image) return;
    event.preventDefault();
    if (this.pending) return;
    const operation = this.begin();
    if (!operation) return;
    if (!this.view.content || image.type !== 'image/png') {
      this.finish(operation, this.view.content ? 'Paste a PNG image to attach it.' : 'Image attachments are unavailable for this conversation.');
      return;
    }
    if (!image.size) {
      this.finish(operation, 'The clipboard image is empty.');
      return;
    }
    const total = this.view.chips.reduce((sum, chip) => sum + chip.bytes, image.size);
    if (image.size > maxAttachmentBytes || total > maxAttachmentTotalBytes || this.view.chips.length >= maxChatAttachments) {
      this.finish(operation, 'Pasted image exceeds the attachment size or count limit.');
      return;
    }
    try {
      const bytes = new Uint8Array(await image.arrayBuffer());
      if (this.operation !== operation || this.view?.scope !== operation.scope) return;
      let binary = '';
      for (let offset = 0; offset < bytes.length; offset += 8192) binary += String.fromCharCode(...bytes.subarray(offset, offset + 8192));
      this.post({ type: 'chatAttachmentPaste', scope: operation.scope, request: operation.request, png: btoa(binary) });
    } catch {
      this.finish(operation, 'The clipboard image could not be read.');
    }
  }
}
