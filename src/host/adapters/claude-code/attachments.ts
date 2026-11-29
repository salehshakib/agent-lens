import { maxAttachmentBytes, maxAttachmentTotalBytes, maxChatAttachments } from '../../../shared/protocol';
import { ChatPreflightError } from '../../chat/types';
import type { ChatAttachmentCapability, ChatAttachmentContent, ChatSend } from '../../chat/types';
import { supportsClaudeCodeVersion } from './version';

export const claudeSelectionBlockPrefix = '[Agent Lens editor selection]\n';
/** Leave headroom below the stdout frame limit for provider replay metadata. */
export const maxClaudeAttachmentFrameBytes = 960 * 1024;

export type ClaudeAttachmentBlock =
  | { type: 'text'; text: string }
  | { type: 'image'; source: { type: 'base64'; media_type: 'image/png'; data: string } }
  | { type: 'document'; source:
    | { type: 'base64'; media_type: 'application/pdf'; data: string }
    | { type: 'text'; media_type: 'text/plain'; data: string } };

type Reference = Extract<ChatAttachmentContent, { kind: 'reference' }>;
type Included = Exclude<ChatAttachmentContent, Reference>;

const portablePath = /^(?:[A-Za-z0-9_][A-Za-z0-9._-]*\/)*[A-Za-z0-9_][A-Za-z0-9._-]*$/;
// Dotted-domain email addresses are ordinary prompt text. Any other nonempty @ token
// could be interpreted by the CLI, including quoted or absolute file references.
const email = /(?<![\w.@/%+-])[A-Za-z0-9_%+-]+(?:\.[A-Za-z0-9_%+-]+)*@[A-Za-z0-9]+(?:-[A-Za-z0-9]+)*(?:\.[A-Za-z0-9]+(?:-[A-Za-z0-9]+)*)*\.[A-Za-z]{2,}(?![\w@/-])/g;

export function claudeAttachmentCapability(version: unknown): ChatAttachmentCapability {
  return supportsClaudeCodeVersion(version) ? 'native' : 'reference';
}

export function validateClaudeChatPrompt(text: string): void {
  if (/@(?=\S)/u.test(text.replace(email, ''))) {
    throw new ChatPreflightError('Choose workspace file mentions from the @ picker before sending.');
  }
}

function relativePath(reference: Reference): string {
  return process.platform === 'win32' ? reference.path.replaceAll('\\', '/') : reference.path;
}

function referenceLabel(reference: Reference): string {
  const path = JSON.stringify(relativePath(reference)).replaceAll('@', '\\u0040');
  const lines = reference.lines;
  return lines ? `${path}, lines ${lines.start}–${lines.end}` : path;
}

function encodeIncluded(attachment: Included): ClaudeAttachmentBlock {
  switch (attachment.kind) {
    case 'selection': return { type: 'text', text: claudeSelectionBlockPrefix + attachment.text };
    case 'text': return { type: 'document', source: { type: 'text', media_type: 'text/plain', data: attachment.text } };
    case 'image': return { type: 'image', source: { type: 'base64', media_type: 'image/png', data: attachment.bytes.toString('base64') } };
    case 'document': return { type: 'document', source: { type: 'base64', media_type: 'application/pdf', data: attachment.bytes.toString('base64') } };
  }
}

/** Encode the host-validated attachments only. The caller bounds the final JSON envelope. */
export function encodeClaudeChatContent(message: ChatSend, capability: ChatAttachmentCapability): string | ClaudeAttachmentBlock[] {
  const attachments = message.attachments ?? [];
  if (message.command) {
    if (attachments.length) throw new ChatPreflightError('Remove the attachments before sending an agent command.');
    return message.text;
  }
  validateClaudeChatPrompt(message.text);
  if (!attachments.length) return message.text;
  if (attachments.length > maxChatAttachments) throw new ChatPreflightError('Too many attachments for one message.');

  const references = attachments.filter((attachment): attachment is Reference => attachment.kind === 'reference');
  const included = attachments.filter((attachment): attachment is Included => attachment.kind !== 'reference');
  if (included.length && capability !== 'native') {
    throw new ChatPreflightError('The current agent channel supports file references only.');
  }
  let total = 0;
  for (const attachment of included) {
    const size = 'text' in attachment ? Buffer.byteLength(attachment.text) : attachment.bytes.length;
    total += size;
    if (size > maxAttachmentBytes || total > maxAttachmentTotalBytes) {
      throw new ChatPreflightError('The attachments exceed the size limit for one message.');
    }
  }

  const first = references[0];
  if (capability === 'native' && !included.length && references.length === 1 && first?.native && !first.lines) {
    const path = relativePath(first);
    if (portablePath.test(path)) return `@${path} ${message.text}`;
  }
  const prompt = references.length
    ? `${message.text}\n\nWorkspace references (relative paths)\n${references.map(reference => `- ${referenceLabel(reference)}`).join('\n')}`
    : message.text;
  return included.length ? [{ type: 'text', text: prompt }, ...included.map(encodeIncluded)] : prompt;
}
