import { sameValue } from './campaign-cv-draft';
import type { LineSource, LineStyle } from './document-lines';
import type { TextComparison } from './saved-cv-receipt';

/** `contact` marks a run of contact details, which a page names as such. */
type Side = { position: number; paragraphs: string[]; contact?: true };
type Change = { earlier: Side | null; current: Side | null; wording: boolean; moved: boolean; equivalent: boolean };
export type SectionComparison =
  | { kind: 'unpaired'; earlier: string[]; current: string[]; earlierContact?: number; currentContact?: number }
  | { kind: 'unavailable' }
  | { kind: 'compared'; changes: Change[] };

/** A line without a style is a paragraph of a document without contact details. */
type Line = { text: string; provenance: LineSource; style?: LineStyle };
type Run = { source: LineSource; position: number; paragraphs: string[] };

function runs(rows: Line[]): Run[] | null {
  const result: Run[] = [];
  for (const [index, row] of rows.entries()) {
    if (!row || typeof row.text !== 'string' || !row.provenance ||
        !['opportunity', 'fact', 'narrative', 'contact_details'].includes(row.provenance.kind)) return null;
    const last = result[result.length - 1];
    if (last && sameValue(last.source, row.provenance)) last.paragraphs.push(row.text);
    else result.push({ source: row.provenance, position: index + 1, paragraphs: [row.text] });
  }
  return result;
}

function repeated(rows: Run[]): boolean {
  return rows.some((row, index) => rows.slice(0, index).some(previous => sameValue(previous.source, row.source)));
}

const named = (run: Run) => run.source.kind === 'contact_details' ? { contact: true as const } : {};
/** How many contact lines a CV starts with, said only where it has some. */
function contactCount<Key extends 'earlierContact' | 'currentContact'>(key: Key, rows: Line[]) {
  const count = rows.filter(row => row.provenance.kind === 'contact_details').length;
  return count ? { [key]: count } as Record<Key, number> : {};
}

/** All three hold a document's lines as `documentLines` lists them. */
export function compareSavedSections(
  approved: Line[],
  decoded: Extract<TextComparison, { state: 'matches' }>['paragraphs'],
  current: Line[],
): SectionComparison {
  if (!Array.isArray(approved) || !Array.isArray(decoded) || !Array.isArray(current) || decoded.length !== approved.length)
    return { kind: 'unavailable' };
  const earlierRuns = runs(approved), currentRuns = runs(current);
  if (!earlierRuns || !currentRuns) return { kind: 'unavailable' };
  for (const [index, item] of decoded.entries()) {
    const original = approved[index];
    if (!item || !original || !sameValue(item.source, original.provenance) ||
        item.style !== (original.style ?? (original.provenance.kind === 'opportunity' ? 'title' : 'body')) ||
        typeof item.text !== 'string' || typeof item.equivalent !== 'boolean' ||
        item.equivalent !== (item.text !== original.text)) return { kind: 'unavailable' };
  }
  if (repeated(earlierRuns) || repeated(currentRuns))
    return { kind: 'unpaired', earlier: decoded.map(item => item.text), current: current.map(item => item.text),
      ...contactCount('earlierContact', approved), ...contactCount('currentContact', current) };

  const matches = earlierRuns.map(row => currentRuns.findIndex(other => sameValue(row.source, other.source)));
  const changes: Change[] = [];
  for (const [index, row] of earlierRuns.entries()) {
    const match = matches[index];
    const earlier = { position: row.position, paragraphs: decoded.slice(row.position - 1, row.position - 1 + row.paragraphs.length).map(item => item.text), ...named(row) };
    if (match < 0) {
      changes.push({ earlier, current: null, wording: false, moved: false, equivalent: false });
      continue;
    }
    const next = currentRuns[match];
    const wording = !sameValue(row.paragraphs, next.paragraphs);
    const moved = matches.some((other, otherIndex) => other >= 0 && otherIndex !== index &&
      ((otherIndex < index && other > match) || (otherIndex > index && other < match)));
    const equivalent = decoded.slice(row.position - 1, row.position - 1 + row.paragraphs.length).some(item => item.equivalent);
    if (wording || moved || equivalent) changes.push({ earlier, current: { position: next.position, paragraphs: [...next.paragraphs], ...named(next) }, wording, moved, equivalent });
  }
  for (const [index, row] of currentRuns.entries()) {
    if (!matches.includes(index)) changes.push({ earlier: null, current: { position: row.position, paragraphs: [...row.paragraphs], ...named(row) }, wording: false, moved: false, equivalent: false });
  }
  return { kind: 'compared', changes };
}
