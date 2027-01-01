import { sameValue, type DraftView } from './campaign-cv-draft';
import { contactCaption, type DocumentLine } from './document-lines';
import type { SavedBinding } from './saved-cv-inspection-contract';
import type { SavedCvReceipts } from './saved-cv-receipt';
import { compareSavedSections, type SectionComparison } from './saved-cv-section-changes';

type Snapshot = { head: DraftView['head']; approved: DocumentLine[]; current: DocumentLine[] };
export type ReadDraftSnapshot = (binding: SavedBinding, current: () => boolean) => Promise<Snapshot | undefined>;
type Selection = NonNullable<ReturnType<SavedCvReceipts['select']>>;
type Result = { state: 'ready'; revision: number; sections: Exclude<SectionComparison, { kind: 'unavailable' }> }
  | { state: 'file_unconfirmed' | 'draft_unavailable' | 'unsupported' | 'superseded' };

export async function compareDraftWithFile(selection: Selection, read: ReadDraftSnapshot,
  owned: () => boolean, signal: AbortSignal): Promise<Result> {
  const active = () => !signal.aborted && owned();
  const ready = () => active() && selection.draftReady();
  const unavailable = (): Result => {
    if (!active()) return { state: 'superseded' };
    return { state: selection.canCompare() ? 'draft_unavailable' : 'file_unconfirmed' };
  };
  try {
    const original = await selection.recheckCurrentDraft(ready, signal);
    if (original.state !== 'confirmed' || !ready()) return unavailable();
    const before = await read(original.binding, ready);
    if (!before || !ready()) return unavailable();

    // The receipt owns the comparison lock during this call. Checking draftReady
    // inside it would cause the read to reject its own response.
    const decoded = await selection.compare(active, signal);
    if (!ready()) return unavailable();
    if (decoded.state === 'unavailable' && decoded.reason === 'unsupported_document') return { state: 'unsupported' };
    if (decoded.state !== 'matches') return { state: 'file_unconfirmed' };

    const verified = await selection.recheckCurrentDraft(ready, signal);
    if (verified.state !== 'confirmed' || !ready()) return unavailable();
    if (!sameValue(verified.binding, original.binding)) return { state: 'file_unconfirmed' };
    const after = await read(verified.binding, ready);
    if (!after || !ready() || !sameValue(before, after)) return unavailable();
    const sections = compareSavedSections(after.approved, decoded.paragraphs, after.current);
    if (sections.kind === 'unavailable') return { state: 'file_unconfirmed' };
    return { state: 'ready', revision: after.head.ordinal, sections };
  } catch { return unavailable(); }
}

export function presentDraftComparison(result: HTMLElement, summary: HTMLElement, file: string,
  comparison: Extract<Result, { state: 'ready' }>, language: string) {
  const doc = result.ownerDocument;
  const { revision, sections } = comparison;
  const line = (parent: HTMLElement, tag: string, value: string) => {
    const element = doc.createElement(tag);
    element.textContent = value; parent.append(element); return element;
  };
  const changed = sections.kind === 'compared' ? sections.changes.filter(change =>
    !change.current || !change.earlier || change.moved || change.wording).length : 0;
  const outcome = sections.kind === 'unpaired' ? 'Read both versions in order. Some sections share a source.'
    : !changed ? 'Same wording and order'
      : changed === 1 ? 'One section changed' : `${changed} sections changed`;
  summary.textContent = `${outcome} · Revision ${revision}`;
  line(result, 'p', `Saved Word · ${file}`).className = 'supporting';
  line(result, 'p', 'Only saved text and order are compared. Unsaved edits and page layout are excluded.').className = 'supporting';

  // The first `contactLines` are the person's contact details, which are not in the document's language.
  function side(pair: HTMLElement, name: string, data: { position: number; paragraphs: string[]; contact?: true } | null,
    contactLines = data?.contact ? data.paragraphs.length : 0) {
    const column = doc.createElement('div'); pair.append(column);
    line(column, 'strong', !data ? name : `${name} · Paragraph ${data.position}${data.contact ? ' · Your contact details' : ''}`);
    if (!data) { line(column, 'p', 'Not included'); return; }
    if (contactLines && !data.contact) column.append(contactCaption(doc));
    for (const [index, text] of data.paragraphs.entries()) {
      const row = line(column, 'p', text);
      if (index >= contactLines) row.lang = language;
      row.dir = 'auto';
      row.dataset.savedCvParagraph = 'body';
    }
  }

  function pair(label: string) {
    const block = doc.createElement('div');
    block.dataset.comparedSection = '';
    result.append(block);
    line(block, 'h4', label);
    const columns = doc.createElement('div'); columns.className = 'saved-cv-versions';
    block.append(columns); return columns;
  }

  if (sections.kind === 'unpaired') {
    const columns = pair('Complete text in reading order');
    side(columns, 'Saved Word', { position: 1, paragraphs: sections.earlier }, sections.earlierContact);
    side(columns, 'Current draft', { position: 1, paragraphs: sections.current }, sections.currentContact);
    return;
  }
  for (const change of sections.changes) {
    const label = !change.earlier ? 'Added to draft' : !change.current ? 'No longer included'
      : [change.wording && 'Wording changed', change.moved && 'Order changed',
        change.equivalent && 'Equivalent spelling in Word'].filter(Boolean).join(' · ');
    const columns = pair(label);
    side(columns, 'Saved Word', change.earlier);
    side(columns, 'Current draft', change.current);
  }
}
