// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fixtureId as id } from './campaign-cv-draft.test-fixture';
import { savedPacketCvFixture } from './saved-campaign-packet-cv.test-fixture';
import { mountSavedPacketDraftFixture, mountSavedPacketFixture } from './saved-packet-cv-mounted.test-fixture';

const disposals: Array<() => void> = [];
afterEach(() => {
  for (const dispose of disposals.splice(0)) dispose();
  Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__');
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  vi.useRealTimers();
});
const sourceName = 'مستودع ' + 'LongUnbrokenSourceReference'.repeat(5);
const narration = 'Earlier selected introduction.\n\nSecond selected line.';
const employment = 'Counted <tags> before closing.\n\nNoted the result on paper.';
const project = 'رسمت خريطة العمل.\nراجعتُ القائمة.';
const packetRead = 'read_saved_campaign_packet_cv';
const reviewLabel = 'Review sources';
const backLabel = 'Back to saved CV';
const tick = () => new Promise(resolve => setTimeout(resolve, 0));

function mount(inspection = true) {
  const data = savedPacketCvFixture();
  const draft = data.review.draft;
  draft.facts[0] = { ...draft.facts[0], kind: 'employment', contribution: employment, source: sourceName };
  draft.facts[1] = { ...draft.facts[1], kind: 'project', contribution: project, source: sourceName };
  draft.request.facts = draft.facts.map(({ id, revision, contribution }) => ({ id, revision, wording: contribution }));
  const narrative = { ...draft.request.narrative!, excerpt: narration };
  draft.request.narrative = narrative;
  draft.paragraphs = [{ text: draft.source.listingTitle, provenance: { kind: 'opportunity' } },
    ...narration.split('\n').filter(Boolean).map(text => ({ text, provenance: {
      kind: 'narrative' as const, fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest,
    } })),
    ...draft.facts.flatMap(({ id, revision, contribution }) => contribution.split('\n').filter(Boolean)
      .map(text => ({ text, provenance: { kind: 'fact' as const, id, revision } })))];
  data.matched.paragraphs = draft.paragraphs.map(({ text, provenance }, index) => ({
    style: index === 0 ? 'title' : 'body', text, source: provenance, equivalent: false,
  }));
  const view = mountSavedPacketFixture(disposals, { data, enabled: inspection });
  const sources = () => view.root.querySelector<HTMLElement>('[data-packet-cv-sources]');
  return { ...view, sources };
}

function pressNavigation(control: HTMLElement) {
  control.focus();
  control.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true }));
  control.click();
  control.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true }));
}

describe('reviewing the sources of the original packet CV', () => {
  it.each([['Direct', false], ['Agent', true]] as const)(
    'reads ordered original source occurrences from %s and returns to the same Word comparison', async (path, inspection) => {
      const f = mount(inspection);
      const chosen = () => f.root.querySelector<HTMLInputElement>(`[data-packet-focus="doc-${f.other.fileVersionId}"]`)!;
      const role = () => f.root.querySelector<HTMLSelectElement>(`[data-packet-focus="role-${f.other.fileVersionId}"]`)!;
      await f.open(path, async () => {
        await vi.waitFor(() => expect(chosen()?.disabled).toBe(false));
        chosen().click();
        role().value = 'cover_letter';
        role().dispatchEvent(new Event('change', { bubbles: true }));
      });
      const letter = chosen(), letterRole = role();
      expect(letter.checked).toBe(true);
      expect(letterRole.value).toBe('cover_letter');
      expect(f.commands().map(([name]) => name)).toEqual([packetRead]);
      if (inspection) {
        await f.press('Check inspection record');
        await vi.waitFor(() => expect(f.root.textContent).toContain('Setup available'));
      } else expect(f.button('Check inspection record')).toBeUndefined();
      await f.press('Compare saved text');
      const words = await vi.waitFor(() => {
        const node = f.root.querySelector('.saved-cv-text');
        expect(node).toBeTruthy();
        return node!;
      });
      const calls = f.call.mock.calls.length;
      const opener = f.button(reviewLabel)!;
      expect(opener, reviewLabel).toBeTruthy();
      pressNavigation(opener);
      await vi.waitFor(() => expect(f.sources()).toBeTruthy());
      const panel = f.sources()!;
      const heading = panel.querySelector('h4')!;
      expect(document.activeElement).toBe(heading);
      expect(panel.getAttribute('aria-labelledby')).toBe(heading.id);
      expect(panel.textContent).toContain(f.review.document.filename);
      expect(panel.textContent).toContain(f.review.document.fileVersionId);
      expect(panel.textContent).toContain(f.review.draft.source.listingTitle);
      expect(panel.textContent).toContain('2 confirmed experiences');
      expect(panel.textContent).toContain('1 selected narrative');
      expect([...panel.querySelectorAll('[data-packet-cv-source-text]')].map(node => node.textContent))
        .toEqual([narration, employment, project]);
      expect(panel.querySelector('tags')).toBeNull();
      for (const fact of f.review.draft.facts) {
        expect(panel.textContent).toContain(fact.revision);
        expect(panel.querySelector(`time[datetime="${fact.confirmedAt}"]`)).toBeTruthy();
      }
      expect(panel.textContent).toContain(f.review.draft.request.narrative!.fileVersionId);
      const links = [...panel.querySelectorAll<HTMLAnchorElement>('nav a')];
      expect(links.map(link => link.textContent)).toEqual([
        'Selected narrative', sourceName + ' · Experience 1', sourceName + ' · Experience 2',
      ]);
      for (const paragraph of panel.querySelectorAll<HTMLElement>('[data-packet-cv-source-text]')) {
        expect(paragraph.dir).toBe('auto');
        expect(paragraph.lang).toBe(f.review.draft.request.language);
      }
      pressNavigation(links[2]);
      expect(document.activeElement?.textContent).toBe(sourceName + ' · Experience 2');
      const back = f.button(backLabel)!;
      pressNavigation(back);
      expect(document.activeElement).toBe(opener);
      expect(f.sources()).toBeNull();
      expect(f.root.querySelector('.saved-cv-text')).toBe(words);
      expect(chosen()).toBe(letter);
      expect(role()).toBe(letterRole);
      expect(letter.checked).toBe(true);
      expect(letterRole.value).toBe('cover_letter');
      expect(f.root.textContent).toContain('Text matches');
      if (inspection) expect(f.root.textContent).toContain('Setup available');
      expect(f.call.mock.calls.slice(calls)).toEqual([[packetRead, { input: f.confirmed.reference }]]);
      f.prohibitWrites();
    });

  it('returns to the same later-draft comparison and restores the reading position', async () => {
    const f = mountSavedPacketDraftFixture(disposals);
    await f.open();
    await f.press('Compare with current draft');
    await vi.waitFor(() => expect(f.root.textContent).toContain('Revision 2'));
    const comparison = f.root.querySelector('[data-draft-comparison]');
    const words = comparison!.querySelector('[data-saved-cv-paragraph]')!;
    const opener = f.button(reviewLabel)!;
    opener.focus();
    const scroll = document.scrollingElement ?? document.documentElement;
    const before = scroll.scrollTop;
    try {
      scroll.scrollTop = 90;
      const selection = document.getSelection()!;
      selection.selectAllChildren(words);
      document.dispatchEvent(new Event('selectionchange'));
      const originalRange = [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset];
      let deliver!: (value: unknown) => void;
      const read = f.call.getMockImplementation()!;
      f.call.mockImplementationOnce(async (command, args) => {
        await new Promise(resolve => { deliver = resolve; });
        return read(command, args);
      });
      const calls = f.call.mock.calls.length;
      opener.click();
      await vi.waitFor(() => expect(deliver).toBeTypeOf('function'));
      // Focus can queue another selectionchange for the same retained endpoints.
      document.dispatchEvent(new Event('selectionchange'));
      deliver(null);
      await vi.waitFor(() => expect(f.button(backLabel)).toBeTruthy());
      expect(f.root.querySelector('[data-draft-comparison]')).toBe(comparison);
      scroll.scrollTop = 350;
      await f.press(backLabel);
      expect(scroll.scrollTop).toBe(90);
      expect(document.activeElement).toBe(opener);
      expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual(originalRange);
      expect(f.root.querySelector('[data-draft-comparison]')).toBe(comparison);
      expect(f.call.mock.calls.slice(calls).map(([name]) => name)).toEqual([packetRead]);
    } finally { scroll.scrollTop = before; }
  });

  it('reveals the requested heading and distant source while keeping a reversed selection in the comparison', async () => {
    const f = mount(false);
    await f.open();
    await f.press('Compare saved text');
    await vi.waitFor(() => expect(f.root.textContent).toContain('Text matches'));
    const words = f.root.querySelector('[data-saved-cv-paragraph]')!.firstChild!;
    const opener = f.button(reviewLabel)!;
    opener.focus();
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(words, 3, words, 0);
    document.dispatchEvent(new Event('selectionchange'));
    const scroll = document.scrollingElement ?? document.documentElement;
    const before = scroll.scrollTop;
    const top = (node: HTMLElement) => node.tagName === 'H4' ? 840 : 2380;
    const rect = HTMLElement.prototype.getBoundingClientRect;
    const geometry = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function(this: HTMLElement) {
      if (!this.matches('[data-packet-cv-sources] :is(h4,h5)')) return rect.call(this);
      const y = top(this) - scroll.scrollTop;
      return { top: y, bottom: y + 34, height: 34, left: 0, right: 200, width: 200 } as DOMRect;
    });
    const check = (node: HTMLElement) => {
      expect(document.activeElement).toBe(node);
      expect(node.getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
      expect(node.getBoundingClientRect().bottom).toBeLessThanOrEqual(window.innerHeight);
      expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([words, 3, words, 0]);
    };
    vi.stubGlobal('innerHeight', 340);
    try {
      scroll.scrollTop = 90;
      opener.click();
      await vi.waitFor(() => expect(f.sources()).toBeTruthy());
      const panel = f.sources()!;
      check(panel.querySelector('h4')!);
      const jump = Array.from(panel.querySelectorAll('nav a')).at(-1) as HTMLAnchorElement;
      jump.click();
      check(Array.from(panel.querySelectorAll('h5')).at(-1)!);
      await f.press(backLabel);
      expect(document.activeElement).toBe(opener);
      expect(scroll.scrollTop).toBe(90);
    } finally { geometry.mockRestore(); vi.unstubAllGlobals(); scroll.scrollTop = before; }
  });

  it.each([true, false])('retires a read when the retained range is cleared, event already delivered %s', async fired => {
    const f = mount(false);
    await f.open();
    await f.press('Compare saved text');
    await vi.waitFor(() => expect(f.root.textContent).toContain('Text matches'));
    const opener = f.button(reviewLabel)!;
    opener.focus();
    document.getSelection()!.selectAllChildren(f.root.querySelector('[data-saved-cv-paragraph]')!);
    document.dispatchEvent(new Event('selectionchange'));
    let deliver!: (value: unknown) => void;
    f.reads.mockImplementationOnce(() => new Promise(resolve => { deliver = resolve; }));
    opener.click();
    await vi.waitFor(() => expect(deliver).toBeTypeOf('function'));
    document.getSelection()!.removeAllRanges();
    if (fired) document.dispatchEvent(new Event('selectionchange'));
    deliver(f.confirmed);
    await vi.waitFor(() => expect(f.root.textContent).toContain('To try again, choose Review sources.'));
    expect(f.root.textContent).not.toContain('Checking the original CV sources');
    expect(f.sources()).toBeNull();
    expect(document.activeElement).toBe(opener);
    await f.press(reviewLabel);
    await vi.waitFor(() => expect(f.sources()).toBeTruthy());
  });

  it.each(['missing original', 'equal-byte sibling', 'changed revision'] as const)(
    'requires a fresh exact original after a %s response', async failure => {
      const f = mount(false);
      await f.open();
      const changed = structuredClone(f.confirmed);
      const draft = changed.review.draft;
      if (failure === 'equal-byte sibling') changed.review.document.fileVersionId = f.records[0].document.fileVersionId;
      if (failure === 'changed revision') {
        draft.facts[0].revision = id(594);
        draft.request.facts[0].revision = id(594);
        for (const paragraph of draft.paragraphs) {
          if (paragraph.provenance.kind === 'fact' && paragraph.provenance.id === draft.facts[0].id) paragraph.provenance.revision = id(594);
        }
      }
      f.reads.mockResolvedValueOnce(failure === 'missing original' ? { state: 'unavailable', reason: 'file_unconfirmed' } : changed);
      await f.press(reviewLabel);
      await vi.waitFor(() => expect(f.button('Read saved CV again')).toBeTruthy());
      expect(f.sources()).toBeNull();
      expect(f.button(reviewLabel)).toBeUndefined();
      expect(f.button('Compare saved text')).toBeUndefined();
      expect(f.commands().map(([name]) => name)).toEqual([packetRead, packetRead]);
      f.prohibitWrites();
    });

  it('preserves verified Word text on a temporary source read failure and retries only on a fresh opening', async () => {
    const f = mount(false);
    await f.open();
    await f.press('Compare saved text');
    await vi.waitFor(() => expect(f.root.textContent).toContain('Text matches'));
    const words = f.root.querySelector('.saved-cv-text');
    f.reads.mockRejectedValueOnce(new Error('Unavailable workspace'));
    await f.press(reviewLabel);
    await vi.waitFor(() => expect(f.root.textContent).toContain('Could not read the saved CV sources'));
    expect(f.sources()).toBeNull();
    expect(f.root.querySelector('.saved-cv-text')).toBe(words);
    expect(f.button('Read saved CV again')).toBeUndefined();
    await f.press(reviewLabel);
    await vi.waitFor(() => expect(f.sources()).toBeTruthy());
    expect(f.commands().map(([name]) => name)).toEqual([packetRead, 'compare_saved_campaign_packet_cv_text', packetRead, packetRead]);
  });

  it.each(['hidden owner', 'deadline'] as const)('rejects a late sources reply after a %s', async loss => {
    const f = mount(false);
    await f.open();
    let deliver!: (value: unknown) => void;
    f.reads.mockImplementationOnce(() => new Promise(resolve => { deliver = resolve; }));
    const reader = f.root.querySelector<HTMLElement>('[data-saved-packet-cv-reader]')!;
    const control = f.button(reviewLabel)!;
    vi.useFakeTimers();
    control.focus();
    control.click();
    await vi.advanceTimersByTimeAsync(0);
    expect(deliver).toBeTypeOf('function');
    if (loss === 'hidden owner') reader.hidden = true;
    else {
      await vi.advanceTimersByTimeAsync(10_000);
      expect(f.root.textContent).toContain('Could not read the saved CV sources');
    }
    deliver(f.confirmed);
    await vi.advanceTimersByTimeAsync(0);
    expect(f.sources()).toBeNull();
    expect(f.reads).toHaveBeenCalledTimes(2);
    reader.hidden = false;
    control.focus();
    control.click();
    await vi.advanceTimersByTimeAsync(0);
    expect(f.sources()).toBeTruthy();
    expect(f.reads).toHaveBeenCalledTimes(3);
  });

  it('cancels the pending disclosure on Back and admits a cold reopen only after a new deliberate read', async () => {
    const f = mount(false);
    await f.open();
    let deliver!: (value: unknown) => void;
    f.reads.mockImplementationOnce(() => new Promise(resolve => { deliver = resolve; }));
    const opening = await f.press(reviewLabel);
    await vi.waitFor(() => expect(deliver).toBeTypeOf('function'));
    for (const code of ['Enter', 'NumpadEnter', 'Space']) {
      const input = { code, key: code === 'Space' ? ' ' : 'Enter', bubbles: true, cancelable: true };
      opening.dispatchEvent(new KeyboardEvent('keydown', input));
      opening.click();
      opening.dispatchEvent(new KeyboardEvent('keyup', input));
    }
    await f.press('Back to packet');
    await f.readOriginal();
    await vi.waitFor(() => expect(f.button(reviewLabel)).toBeTruthy());
    deliver(f.confirmed); await tick();
    expect(f.sources()).toBeNull();
    expect(f.reads).toHaveBeenCalledTimes(3);
    await f.press(reviewLabel);
    await vi.waitFor(() => expect(f.sources()).toBeTruthy());
    expect(f.reads).toHaveBeenCalledTimes(4);
    f.prohibitWrites();
  });
});
