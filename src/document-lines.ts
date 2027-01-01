/**
 * The lines of a CV or letter as the desktop writes them into its Word file.
 * Every page which shows, counts or compares a document's lines takes them from here.
 */
import { refusedField, visibleValue } from './contact-details';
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
/** Why a two-column CV which reads from right to left offers equal columns only. */
export const equalColumnsWords = 'This CV reads from right to left, so with your contact details Kareero offers equal columns only.';
export const isLaterVersion = (reason: unknown) => reason === 'later_version';

/** The name and the ways to reach the person can add this many lines to a document. */
export const contactLineLimit = 7;

const contactFields = ['name', 'email', 'phone', 'place'] as const;
const written = (value: unknown): value is string => typeof value === 'string' && visibleValue(value) &&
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

/** Whether two records hold the same block, or neither holds one. */
export function sameContactDetails(value: { contactDetails?: unknown }, expected: { contactDetails?: DocumentContactDetails }): boolean {
  const block = value.contactDetails, wanted = expected.contactDetails;
  if (Object.hasOwn(value, 'contactDetails') !== (wanted !== undefined)) return false;
  if (!wanted) return true;
  return validContactDetails(block) && block.lines.length === wanted.lines.length &&
    contactFields.every(field => block[field] === wanted[field]) && block.lines.every((line, index) => line === wanted.lines[index]);
}

/** The lines of a two-column CV. Its full-width header starts with the name and details. */
export function twoColumnLines({ paragraphs, contactDetails }: { paragraphs: Paragraph[]; contactDetails?: DocumentContactDetails }): DocumentLine[] {
  return documentLines({ request: { kind: 'cv' }, paragraphs, contactDetails });
}

/** Scripts whose letters read from right to left. */
const rightToLeftLetter = /[\p{Script=Adlam}\p{Script=Arabic}\p{Script=Hanifi_Rohingya}\p{Script=Hebrew}\p{Script=Mandaic}\p{Script=Nko}\p{Script=Samaritan}\p{Script=Syriac}\p{Script=Thaana}]/u;

/**
 * Whether more than half of the letters of a line read from right to left. The
 * Word file marks such a line so even when it begins with a Latin name, where
 * `dir="auto"` looks at that first letter alone.
 */
export function mostlyRightToLeft(text: string): boolean {
  let balance = 0;
  for (const letter of text.match(/\p{L}/gu) ?? []) balance += rightToLeftLetter.test(letter) ? 1 : -1;
  return balance > 0;
}

/** Says above a list of lines that its first ones are the person's contact details. */
export function contactCaption(doc: Document): HTMLElement {
  const caption = doc.createElement('p');
  caption.className = 'hint';
  caption.dataset.contactCaption = '';
  caption.textContent = 'Your contact details come first.';
  return caption;
}

/** Contact lines read in their own direction. */
export function markContactLine(node: HTMLElement, line: DocumentLine): void {
  if (line.provenance.kind !== 'contact_details') return;
  node.dir = 'auto';
  node.style.overflowWrap = 'anywhere';
  node.dataset.contactDetails = '';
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
