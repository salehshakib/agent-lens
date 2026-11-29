import type { ChatAttachmentsView, ChatView, PanelRequest } from '../../src/shared/protocol';

function check(condition: unknown, message: string): asserts condition {
  if (!condition) throw new Error(message);
}

async function replay(): Promise<void> {
  const posts: PanelRequest[] = [];
  Object.assign(window, { acquireVsCodeApi: () => ({ postMessage: () => {}, getState: () => undefined, setState: () => undefined }) });
  const { Composer } = await import('../../src/webview/panel/composer.js');
  const composer = new Composer(request => posts.push(request));
  document.getElementById('root')!.append(composer.element);
  const input = composer.element.querySelector('textarea')!;
  const menu = composer.element.querySelector<HTMLElement>('.chat-mention-menu')!;
  const scope = 'a'.repeat(64);
  const first = { id: 'b'.repeat(64), label: 'src/first.ts' };
  const second = { id: 'c'.repeat(64), label: 'src/<second>.ts' };
  const chip = { ...second, kind: 'file' as const, mode: 'reference' as const, bytes: 30 };
  const initial: ChatAttachmentsView = { scope, content: true, chips: [] };
  const render = (attachments: ChatAttachmentsView | undefined, model: Partial<ChatView> = {}, first = false) => {
    composer.update({ key: 'fixture', title: 'Fixture', state: 'idle', rows: [],
      draft: '', revision: 0, canSend: true, canContinue: false, canInterrupt: true,
      privateMode: false, canRetry: false, canChooseScope: false, attachments, ...model }, first);
  };
  const type = (value: string) => {
    input.focus();
    input.value = value;
    input.setSelectionRange(value.length, value.length);
    input.dispatchEvent(new InputEvent('input', { inputType: 'insertText' }));
  };
  const key = (name: string) => {
    const event = new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true });
    input.dispatchEvent(event);
    return event.defaultPrevented;
  };
  async function waitForSearch(query: string) {
    for (let retry = 0; retry < 40; retry++) {
      const request = posts.find(item => item.type === 'chatAttachmentSearch' && item.query === query);
      if (request?.type === 'chatAttachmentSearch') return request;
      await new Promise(resolve => setTimeout(resolve, 20));
    }
    throw new Error(`Missing search for ${query}`);
  }
  render(initial, {}, true);
  type('Review @sr');
  const old = await waitForSearch('sr');
  type('Review @src/');
  const search = await waitForSearch('src/');
  check(search.scope === scope && search.request > old.request, 'Search stayed in the issued scope');
  render({ ...initial, search: { request: old.request, offers: [first] } });
  check(!menu.querySelector('[role=option]'), 'Stale search response rendered an option');
  render({ ...initial, search: { request: search.request, offers: [first, second] } });
  check(!menu.hidden && input.getAttribute('aria-controls') === 'chat-mention-list', 'Mention list did not open');
  check(key('ArrowDown'), 'Picker did not consume the arrow key');
  check(document.getElementById(input.getAttribute('aria-activedescendant') ?? '')?.textContent === second.label,
    'Active descendant did not move to the second file');
  check(key('Enter'), 'Picker did not consume Enter');
  const add = posts.find(item => item.type === 'chatAttachmentAdd');
  check(add?.id === second.id && add.scope === scope, 'Picker did not send the offered ID');
  check(input.value === 'Review @src/' && !posts.some(item => item.type === 'chatSend'), 'Mention changed before host acceptance');
  render({ ...initial, chips: [chip], result: { request: add.request } });
  check(String(input.value) === 'Review ', 'Accepted mention was not replaced by a chip');
  const chips = composer.element.querySelector('.chat-attachment-chips')!;
  check(chips.textContent?.includes(second.label) && chips.textContent.includes('Reference only') && !chips.querySelector('second'),
    'Chip label did not render as text');

  type('Review @keep');
  check(key('Escape') && menu.hidden, 'Escape did not dismiss the mention list');
  check(String(input.value) === 'Review @keep' && !posts.some(item => item.type === 'chatInterrupt'), 'Escape modified the draft or interrupted a turn');
  type('Review the file');
  check(key('Enter'), 'Enter did not send the draft');
  const send = posts.find(item => item.type === 'chatSend');
  check(send?.attachments?.[0] === chip.id && send.text === 'Review the file', 'Send did not include the visible opaque ID');
  const sendError = 'Attachment changed. Remove it and attach it again.';
  render({ ...initial, chips: [chip], sendError }, { revision: send.revision, draft: send.text, reason: sendError });
  check(String(input.value) === send.text && composer.element.querySelector('.chat-attachment-error')?.textContent === sendError,
    'Delivery failure did not preserve the draft and show the error');

  type('Search @pending');
  const pending = await waitForSearch('pending');
  render(undefined, { privateMode: true, canSend: false });
  check(input.disabled && !input.value && !chips.textContent && menu.hidden, 'Private display retained draft or attachment content');
  render({ ...initial, scope: 'd'.repeat(64), search: { request: pending.request, offers: [second] } });
  check(!chips.textContent && !menu.querySelector('[role=option]'), 'Old search data survived a new scope');
}

void replay().then(() => 'passed', error => String(error)).then(result => {
  const marker = document.createElement('p');
  marker.id = 'replay-result';
  marker.textContent = result;
  document.body.append(marker);
});
