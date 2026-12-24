import { describe, expect, it } from 'vitest';
import { compareSavedSections } from './saved-cv-section-changes';
import type { Paragraph } from './campaign-reviewed-material';
import type { TextComparison } from './saved-cv-receipt';

const title: Paragraph = { text: 'Role', provenance: { kind: 'opportunity' } };
const fact = (id: string, text: string): Paragraph => ({ text, provenance: { kind: 'fact', id, revision: 'r' } });
const decoded = (rows: Paragraph[]): Extract<TextComparison, { state: 'matches' }>['paragraphs'] => rows.map(row => ({
  style: row.provenance.kind === 'opportunity' ? 'title' : 'body', text: row.text, source: row.provenance, equivalent: false,
}));

describe('compareSavedSections', () => {
  it('omits unchanged sections and does not treat an insertion as a move', () => {
    const old = [title, fact('a', 'A'), fact('b', 'B')];
    const result = compareSavedSections(old, decoded(old), [title, fact('x', 'X'), fact('a', 'A'), fact('b', 'B')]);
    expect(result).toEqual({ kind: 'compared', changes: [{ earlier: null, current: { position: 2, paragraphs: ['X'] }, wording: false, moved: false, equivalent: false }] });
  });
  it('marks both sides of an order inversion and preserves repeated edited paragraphs', () => {
    const old = [title, fact('a', 'same'), fact('a', 'same'), fact('b', 'B')];
    const result = compareSavedSections(old, decoded(old), [title, fact('b', 'B'), fact('a', 'same'), fact('a', 'changed')]);
    expect(result).toEqual({ kind: 'compared', changes: [
      { earlier: { position: 2, paragraphs: ['same', 'same'] }, current: { position: 3, paragraphs: ['same', 'changed'] }, wording: true, moved: true, equivalent: false },
      { earlier: { position: 4, paragraphs: ['B'] }, current: { position: 2, paragraphs: ['B'] }, wording: false, moved: true, equivalent: false },
    ] });
  });
  it('preserves verified equivalent spelling without calling it a draft edit', () => {
    const old = [title, fact('a', 'café')];
    const actual = decoded(old); actual[1] = { ...actual[1], text: 'cafe\u0301', equivalent: true };
    expect(compareSavedSections(old, actual, old)).toEqual({ kind: 'compared', changes: [{ earlier: { position: 2, paragraphs: ['cafe\u0301'] }, current: { position: 2, paragraphs: ['café'] }, wording: false, moved: false, equivalent: true }] });
  });
  it('does not pair separated occurrences of the same source', () => {
    const old = [title, fact('a', 'A'), fact('b', 'B'), fact('a', 'C')];
    expect(compareSavedSections(old, decoded(old), old)).toEqual({ kind: 'unpaired', earlier: ['Role', 'A', 'B', 'C'], current: ['Role', 'A', 'B', 'C'] });
  });
  it('withholds inconsistent decoded provenance, style or equivalence', () => {
    const old = [title, fact('a', 'A')];
    for (const bad of [decoded(old).slice(0, 1), decoded(old).map((x, i) => i ? { ...x, source: fact('b', 'A').provenance } : x), decoded(old).map((x, i) => i ? { ...x, equivalent: true } : x)]) {
      expect(compareSavedSections(old, bad, old)).toEqual({ kind: 'unavailable' });
    }
  });
  it('treats a new source revision as removal and addition', () => {
    const old = [title, fact('a', 'A')];
    const current: Paragraph[] = [title, { text: 'A', provenance: { kind: 'fact', id: 'a', revision: 'new' } }];
    expect(compareSavedSections(old, decoded(old), current)).toEqual({ kind: 'compared', changes: [
      { earlier: { position: 2, paragraphs: ['A'] }, current: null, wording: false, moved: false, equivalent: false },
      { earlier: null, current: { position: 2, paragraphs: ['A'] }, wording: false, moved: false, equivalent: false },
    ] });
  });
});
