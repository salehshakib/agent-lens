import type { ChatAttachmentContent } from '../../src/host/chat/types';

export const fixturePng = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGMIrTjxHwAFUAKVi0/p2AAAAABJRU5ErkJggg==';
// Synthetic PDF signature fixture for transport and host format checks.
export const fixturePdf = '%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n';
const prompt = 'Return the code in the attachment.';
const textBlock = { type: 'text', text: prompt };

/** Scrubbed examples with the block kinds from the coordinator’s 2.1.332 probes. */
export const attachmentRoutes: { name: string; prompt: string; attachment: ChatAttachmentContent; content: unknown }[] = [
  { name: 'mention', prompt, attachment: { kind: 'reference', path: 'phase-g-probe.txt', native: true },
    content: '@phase-g-probe.txt ' + prompt },
  { name: 'PNG', prompt, attachment: { kind: 'image', mime: 'image/png', bytes: Buffer.from(fixturePng, 'base64') },
    content: [textBlock, { type: 'image', source: { type: 'base64', media_type: 'image/png', data: fixturePng } }] },
  { name: 'PDF', prompt, attachment: { kind: 'document', mime: 'application/pdf', bytes: Buffer.from(fixturePdf) },
    content: [textBlock, { type: 'document', source: { type: 'base64', media_type: 'application/pdf',
      data: Buffer.from(fixturePdf).toString('base64') } }] },
  { name: 'text document', prompt, attachment: { kind: 'text', text: 'TEXT-PROBE-9342' },
    content: [textBlock, { type: 'document', source: { type: 'text', media_type: 'text/plain', data: 'TEXT-PROBE-9342' } }] },
];
