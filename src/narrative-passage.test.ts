import { describe, expect, it } from 'vitest';
import { chooseNarrativePassage } from './narrative-passage';

describe('the precise occurrence chosen in a saved narrative', () => {
  const page = { fileVersionId: 'original', contentDigest: 'a'.repeat(64), offset: 2400, text: '🔎 e\u0301\n🔎 e\u0301\nfin' };

  it('counts source characters and preserves the exact accents, spaces and break', () => {
    const start = page.text.lastIndexOf('🔎');
    const words = '🔎 e\u0301\n';
    const chosen = chooseNarrativePassage(page, null, page.text, start, start + words.length);
    expect(chosen).toEqual({ fileVersionId: page.fileVersionId, contentDigest: page.contentDigest, pageOffset: 2400,
      start: 5, end: 10, selectedText: words });
    expect(chooseNarrativePassage(page, chosen, words, 2, words.length)).toMatchObject({
      start: 6, end: 10, selectedText: ' e\u0301\n',
    });
  });

  it('never rematches a different page, version, digest, typed copy or interrupted scalar', () => {
    const chosen = chooseNarrativePassage(page, null, page.text, 0, 5)!;
    for (const change of [{ fileVersionId: 'other' }, { contentDigest: 'b'.repeat(64) },
      { offset: 0 }, { text: 'word' + page.text }]) {
      expect(chooseNarrativePassage({ ...page, ...change }, chosen, chosen.selectedText, 0, 2)).toBeNull();
    }
    expect(chooseNarrativePassage(page, chosen, '🔎 é', 0, 2)).toBeNull();
    for (const [first, last] of [[0, 1], [1, 5], [2, 3], [3, 3], [-1, 3], [0, 99], [0, 1.5]]) {
      expect(chooseNarrativePassage(page, null, page.text, first, last)).toBeNull();
    }
  });
});
