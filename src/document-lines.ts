/**
 * The lines of a CV or letter as the desktop writes them into its Word file.
 * Every page which shows, counts or compares a document's lines takes them from here.
 */
import { refusedField } from './contact-details';
import type { Paragraph } from './campaign-reviewed-material';
import { trimUnicodeWhitespace } from './unicode-whitespace';

/** The name and contact details of one document. It is not one of its paragraphs. */
export type DocumentContactDetails = {
  version: '1'; name?: string; email?: string; phone?: string; place?: string; lines: string[];
};
export type LineSource = Paragraph['provenance'] | { kind: 'contact_details' };
export type LineStyle = 'title' | 'heading' | 'body';
export type DocumentLine = { text: string; provenance: LineSource; style: LineStyle };
type Draft = { request: { kind: 'letter' | 'cv' }; paragraphs: Paragraph[]; contactDetails?: DocumentContactDetails };

export const laterVersionWords = 'A newer version of Kareero saved this, so update Kareero to open it.';
export const isLaterVersion = (reason: unknown) => reason === 'later_version';

/** The name and the ways to reach the person can add this many lines to a document. */
export const contactLineLimit = 7;

const contactFields = ['name', 'email', 'phone', 'place'] as const;
const written = (value: unknown): value is string => typeof value === 'string' && value !== '' &&
  value === trimUnicodeWhitespace(value) && !/\p{Cs}/u.test(value);

/** Accepts only a block which a save of the details could have written. */
export function validContactDetails(value: unknown): value is DocumentContactDetails {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  const block = value as Record<string, unknown>;
  if (block.version !== '1' || !Array.isArray(block.lines) || block.lines.length > 3 ||
      !Object.keys(block).every(key => key === 'version' || key === 'lines' || contactFields.some(field => field === key)) ||
      !block.lines.every(written) ||
      !contactFields.every(field => !Object.hasOwn(block, field) || written(block[field]))) return false;
  const details = block as unknown as DocumentContactDetails;
  if (!contactFields.some(field => details[field] !== undefined) && !details.lines.length) return false;
  return refusedField({ name: details.name ?? '', email: details.email ?? '', phone: details.phone ?? '',
    place: details.place ?? '', lines: details.lines }) === null;
}

/** Whether a draft either holds no block or holds an acceptable one. */
export const validDraftContactDetails = (draft: object) =>
  !Object.hasOwn(draft, 'contactDetails') || validContactDetails((draft as { contactDetails?: unknown }).contactDetails);

function reach(block: DocumentContactDetails): string[] {
  return [block.email, block.phone, block.place, ...block.lines].filter((line): line is string => line !== undefined);
}

/** What ends a letter: the name, then the ways to reach the person, one line each. */
export function signatureLines(block: DocumentContactDetails): string[] {
  return [...block.name === undefined ? [] : [block.name], ...reach(block)];
}

/** A CV starts with the name and details; its job title becomes the smaller heading. A letter ends with them. */
export function documentLines(draft: Draft): DocumentLine[] {
  const text: DocumentLine[] = draft.paragraphs.map(({ text, provenance }) => ({ text, provenance,
    style: provenance.kind === 'opportunity' ? 'title' : 'body' }));
  const block = draft.contactDetails;
  if (!block) return text;
  const contact = (line: string, style: LineStyle): DocumentLine => ({ text: line, provenance: { kind: 'contact_details' }, style });
  if (draft.request.kind === 'letter') return [...text, ...signatureLines(block).map(line => contact(line, 'body'))];
  return [
    ...block.name === undefined ? [] : [contact(block.name, 'title')],
    ...reach(block).map(line => contact(line, 'body')),
    ...text.map(line => line.style === 'title' ? { ...line, style: 'heading' as const } : line),
  ];
}

/** The name and details where a letter is put together from its parts, after its closing. */
export function appendSignature(parent: HTMLElement, block: DocumentContactDetails | undefined): void {
  if (!block) return;
  const doc = parent.ownerDocument, signature = doc.createElement('div');
  signature.dataset.contactDetails = '';
  const caption = doc.createElement('small');
  caption.textContent = 'Your contact details';
  signature.append(caption);
  for (const line of signatureLines(block)) {
    const words = doc.createElement('p');
    words.textContent = line;
    words.dir = 'auto';
    words.style.overflowWrap = 'anywhere';
    signature.append(words);
  }
  parent.append(signature);
}
