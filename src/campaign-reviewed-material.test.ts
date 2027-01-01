// @vitest-environment jsdom
import { personalLetterNotice } from './personal-letter-delivery';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createCampaignReviewedMaterial, type LetterRead, type MaterialRequest, type MaterialReview, type MaterialService } from './campaign-reviewed-material';
import type { CvDraftService, DraftView, Result } from './campaign-cv-draft';
import { draftContext, draftFixture } from './campaign-cv-draft.test-fixture';
import type { PacketContext } from './campaign-document-packet';
import { SavedCvReceipts } from './saved-cv-receipt';
import type { Fact } from './local-profile-facts';
import { createLetterFileService } from './campaign-letter-file';
import { mountCampaignLetterEditor } from './campaign-letter-editor';
import { validLocalLetterProjection } from './campaign-local-letter';
import { visibleButton, writingPreferenceFixture } from './writing-preference-parent.test-fixture';

const id = (n: number) => `00000000-0000-4000-8000-${n.toString().padStart(12, '0')}`;
const context: PacketContext = { campaignId: id(1), assessmentId: id(2), selection: { goalId: id(3), vacancyId: id(4), postingIndex: null, revision: 'a'.repeat(64) } };
const fact: Fact = { id: id(5), revision: id(6), kind: 'employment', contribution: 'Prepared bread for the team.', source: 'Synthetic notes', confirmedAt: '2026-12-01T09:00:00.000Z' };
const identity = { authority: 'synthetic', tenant: 'sample', postingId: '42' };
const version = { verificationId: id(7), responseSha256: 'b'.repeat(64), contentSha256: 'c'.repeat(64), textSha256: 'd'.repeat(64) };
const operation = { operationId: id(8), reviewDigest: 'e'.repeat(64) };
const saved = { fileVersionId: id(9), filename: 'Cover letter.docx', format: 'docx' as const, interpretation: 'document' as const, contentDigest: 'f'.repeat(64), byteLength: 300, parentVersionId: null };
const flush = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };
function value(input: MaterialRequest, sourceFacts: Fact[] = [fact]): MaterialReview {
  return { operation, contentDigest: saved.contentDigest, state: 'reviewed', document: null, draft: { request: structuredClone(input), facts: sourceFacts.filter(f => input.facts.some(item => item.id === f.id)), paragraphs: [{ text: 'Synthetic opportunity', provenance: { kind: 'opportunity' } }, ...(input.narrative ? input.narrative.excerpt.split('\n').filter(Boolean).map(line => ({ text: line, provenance: { kind: 'narrative' as const, fileVersionId: input.narrative!.fileVersionId, contentDigest: input.narrative!.contentDigest } })) : []), ...input.facts.flatMap(item => item.wording.split('\n').filter(Boolean).map(line => ({ text: line, provenance: { kind: 'fact' as const, id: item.id, revision: item.revision } })))], eligibility: { goalId: input.selection.goalId, assessmentId: input.assessmentId, vacancySourceIdentity: identity, observationRevision: { identity, ...version }, selectedFacts: [] }, source: { goalId: input.selection.goalId, vacancyId: input.selection.vacancyId, listingTitle: 'Synthetic opportunity', officialSource: { ...identity, ...version } } } };
}
function setup(scope: PacketContext = context, extra: Partial<Parameters<typeof createCampaignReviewedMaterial>[0]> = {}, firstFacts?: Promise<void>, sourceFacts = [fact]) {
  const service: MaterialService = {
    facts: vi.fn<MaterialService['facts']>(async () => {
      if (firstFacts) await firstFacts;
      return { outcome: 'available', value: sourceFacts };
    }),
    documents: vi.fn<MaterialService['documents']>(async () => ({ outcome: 'available', value: { documents: [], nextBefore: null } })),
    narrative: vi.fn<MaterialService['narrative']>(async () => ({ outcome: 'unavailable' })),
    list: vi.fn<MaterialService['list']>(async () => ({ outcome: 'available', value: { reviews: [], nextBefore: null } })),
    review: vi.fn<MaterialService['review']>(async input => ({ outcome: 'available', value: value(input, sourceFacts) })),
    present: vi.fn<MaterialService['present']>(async () => ({ outcome: 'unavailable' })),
    save: vi.fn<MaterialService['save']>(async () => ({ outcome: 'available', value: { operation, document: saved } })),
    check: vi.fn<MaterialService['check']>(async () => ({ outcome: 'not_observed', operation })),
  };
  const root = document.createElement('main'); document.body.append(root);
  const view = createCampaignReviewedMaterial({ context: scope, service, onBack: vi.fn(), makeId: () => operation.operationId, deadlineMs: 20, ...extra }); view.mount(root);
  const control = <T extends HTMLElement>(name: string) => root.querySelector<T>(`[data-material-focus="${name}"]`)!;
  return { root, service, view, control };
}
function draftService(read: CvDraftService['read']): CvDraftService {
  const unavailable = async () => ({ ok: false as const, reason: 'unavailable' });
  return { read, takeover: unavailable, stage: unavailable, save: unavailable, check: unavailable,
    history: unavailable, presentFile: unavailable, saveFile: unavailable, checkFile: unavailable };
}
function setLanguage(app: ReturnType<typeof setup>) { const input = app.control<HTMLInputElement>('language'); input.value = 'en'; input.dispatchEvent(new Event('input')); }
afterEach(() => { vi.useRealTimers(); document.body.replaceChildren(); });
describe('paired writing access in standalone document preparation', () => {
  it.each(['adapter', 'navigation'] as const)('keeps ordinary preparation available with only the writing %s supplied', async part => {
    const api = writingPreferenceFixture(); const navigate = vi.fn<(current: () => boolean) => void>();
    const app = setup(context, { writingPreferences: part === 'adapter' ? api.adapter : undefined,
      onWritingCareerProfile: part === 'navigation' ? navigate : undefined });
    try {
      await flush();
      expect(visibleButton(app.root, 'Writing preferences')).toBeUndefined();
      expect(api.open).not.toHaveBeenCalled(); expect(navigate).not.toHaveBeenCalled();
      setLanguage(app); app.control<HTMLInputElement>(`fact-${fact.id}`).click(); app.control('review').click(); await flush();
      expect(app.root.querySelector('[data-material-focus="review-heading"]')?.textContent).toBe('Review draft text');
      expect(app.service.review).toHaveBeenCalledTimes(1); expect(app.service.save).not.toHaveBeenCalled();
    } finally { app.view.dispose(); }
  });
});
describe('a record which only a newer version reads, in document preparation', () => {
  const words = 'A newer version of Kareero saved this, so update Kareero to open it.';
  const later = { outcome: 'unavailable' as const, later: true as const };
  const letter: MaterialReview = { ...value({ ...context, operationId: operation.operationId, kind: 'letter', language: 'en',
    narrative: null, facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }] }), state: 'saved', document: saved };

  it('is said when the saved drafts are listed', async () => {
    const app = setup();
    vi.mocked(app.service.list).mockResolvedValue(later);
    app.view.unmount(); app.view.mount(app.root); await flush();
    expect(app.root.textContent).toContain(words);
    app.view.dispose();
  });

  it('is said when the CV draft is opened', async () => {
    const app = setup(context, { cvDrafts: draftService(async () => ({ ok: false, reason: 'later_version' })) });
    await flush();
    app.control('read-cv-draft').click(); await flush();
    expect(app.root.textContent).toContain(words);
    app.view.dispose();
  });

  it('is said when a saved review is opened', async () => {
    const app = setup();
    vi.mocked(app.service.list).mockResolvedValue({ outcome: 'available', value: { reviews: [letter], nextBefore: null } });
    vi.mocked(app.service.present).mockResolvedValue(later);
    app.view.unmount(); app.view.mount(app.root); await flush();
    app.control(`open-${operation.operationId}`).click(); await flush();
    expect(app.root.textContent).toContain(words);
    app.view.dispose();
  });

  it('is said when the cover letter is opened for editing', async () => {
    const original: MaterialReview = { ...letter, letterFileCustody: { status: 'verified' } };
    const read = vi.fn<LetterRead>().mockResolvedValueOnce({ status: 'editable', original })
      .mockRejectedValue('later_version');
    const app = setup(context, { readLetter: read });
    vi.mocked(app.service.list).mockResolvedValue({ outcome: 'available', value: { reviews: [letter], nextBefore: null } });
    app.view.unmount(); app.view.mount(app.root); await flush();
    app.control(`open-${operation.operationId}`).click(); await flush();
    app.control('edit-letter').click(); await flush();
    expect(app.root.textContent).toContain(words);
    app.view.dispose();
  });
});

describe.each(['Campaign', 'Panta'])('%s document preparation arrival', route => {
  const page = document.documentElement;
  afterEach(() => {
    document.getSelection()?.removeAllRanges();
    page.scrollTop = page.scrollLeft = 0;
    vi.restoreAllMocks();
  });

  function tab(from: HTMLElement, reverse = false, extra: KeyboardEventInit = {}) {
    from.focus();
    const key = new KeyboardEvent('keydown', {
      key: 'Tab', code: 'Tab', shiftKey: reverse, bubbles: true, cancelable: true, ...extra,
    });
    from.dispatchEvent(key);
    return key;
  }

  describe.each(['facts', 'draft'])('Back when %s arrives first', first => {
    it.each(['empty', 'available', 'unavailable'])('exposes both arrivals around a %s draft without reclaiming a later position', async draft => {
      vi.useFakeTimers();
      vi.spyOn(document, 'hasFocus').mockReturnValue(true);
      vi.spyOn(page, 'clientHeight', 'get').mockReturnValue(480);
      const scope = route === 'Campaign' ? draftContext : {
        pantaContextId: id(99), assessmentId: draftContext.assessmentId, selection: draftContext.selection,
      };
      let facts!: () => void, finish!: () => void;
      const firstFacts = new Promise<void>(resolve => { facts = resolve; });
      const cvDrafts = draftService(() => new Promise(resolve => {
        finish = () => resolve(draft === 'unavailable' ? { ok: false, reason: 'unavailable' }
          : { ok: true, value: draft === 'available' ? draftFixture(scope) : null });
      }));
      const announce = vi.fn(), onBack = vi.fn();
      const app = setup(scope, { cvDrafts, announce, onBack }, firstFacts);
      const button = app.control('back'), title = app.control('heading');
      try {
        expect(button.textContent).toBe('Back to packet');
        const rect = vi.spyOn(button, 'getBoundingClientRect');
        page.scrollLeft = 32;
        for (const stage of [0, 1, 2]) {
          const loaded = stage === 2 || stage === 1 && first === 'draft';
          const hasSources = stage === 2 || stage === 1 && first === 'facts';
          const next = app.control(loaded && draft !== 'empty' ? draft === 'available' ? 'open-cv-draft' : 'read-cv-draft'
            : hasSources ? 'language' : 'review');
          expect(next.matches(':disabled')).toBe(false);
          for (const reverse of [false, true]) {
            page.scrollTop = 300;
            rect.mockImplementation(() => new DOMRect(10, (reverse ? 3.75 : 384.34) + 300 - page.scrollTop, 292, 96));
            const input = tab(reverse ? next : title, reverse, { key: reverse && stage === 1 ? 'Unidentified' : 'Tab' });
            button.focus();
            expect(input.defaultPrevented).toBe(false);
            expect(document.activeElement).toBe(button);
            expect(page.scrollLeft).toBe(32);
            expect.soft(page.scrollTop).toBe(reverse ? 297 : 307);
          }
          if (stage === 2) break;
          button.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
          page.scrollTop = 531; document.dispatchEvent(new Event('scroll'));
          page.scrollTop = 300; document.dispatchEvent(new Event('scroll'));
          if ((stage === 0) === (first === 'facts')) facts(); else finish();
          await flush();
          expect(app.control('back')).toBe(button);
          expect(document.activeElement).toBe(button);
          expect([page.scrollLeft, page.scrollTop]).toEqual([32, 300]);
        }
        expect(announce).not.toHaveBeenCalled();
        expect(onBack).not.toHaveBeenCalled();
        expect(app.service.facts).toHaveBeenCalledTimes(1);
        button.click(); expect(onBack).toHaveBeenCalledTimes(1);
      } finally { app.view.dispose(); }
    });
  });

  it.each(['visible', 'programmatic', 'canceled', 'during dispatch', 'shortcut', 'unknown', 'composing', 'key up', 'expired',
    'pointerdown', 'copy', 'selection', 'selection cleared', 'wheel', 'scroll return', 'touchstart',
    'window blur', 'hidden', 'another focus', 'wrong source', 'wrong direction'])(
    'does not move the page on %s', async mode => {
      vi.useFakeTimers();
      vi.spyOn(document, 'hasFocus').mockReturnValue(true);
      vi.spyOn(page, 'clientHeight', 'get').mockReturnValue(480);
      const app = setup(route === 'Campaign' ? context : { ...context, campaignId: undefined, pantaContextId: id(99) });
      try {
        await flush();
        const button = app.control('back'), title = app.control('heading');
        vi.spyOn(button, 'getBoundingClientRect').mockReturnValue(new DOMRect(12, mode === 'visible' ? 350 : 390, 288, 96));
        page.scrollTop = 316;
        if (mode === 'canceled') document.addEventListener('keydown', key => key.preventDefault(), { once: true });
        if (mode === 'during dispatch') document.addEventListener('keydown', key => {
          button.focus(); key.preventDefault();
        }, { once: true });
        if (mode !== 'programmatic') tab(mode === 'wrong source' ? app.control('kind') : title, mode === 'wrong direction', {
          ctrlKey: mode === 'shortcut', isComposing: mode === 'composing', key: mode === 'unknown' ? 'Unidentified' : 'Tab',
        });
        if (mode === 'key up') title.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', bubbles: true }));
        if (mode === 'expired') vi.advanceTimersByTime(1);
        if (mode === 'window blur') window.dispatchEvent(new Event('blur'));
        if (mode === 'hidden') document.dispatchEvent(new Event('visibilitychange'));
        if (mode === 'scroll return') {
          page.scrollTop = 317; document.dispatchEvent(new Event('scroll'));
          page.scrollTop = 316; document.dispatchEvent(new Event('scroll'));
        }
        if (mode === 'selection' || mode === 'selection cleared') {
          const selection = document.getSelection()!;
          selection.setBaseAndExtent(title.firstChild!, 7, title.firstChild!, 1);
          document.dispatchEvent(new Event('selectionchange'));
          if (mode === 'selection cleared') selection.removeAllRanges();
        }
        if (mode === 'another focus') app.control('language').focus();
        if (['pointerdown', 'copy', 'wheel', 'touchstart'].includes(mode)) title.dispatchEvent(new Event(mode, { bubbles: true }));
        button.focus(); vi.advanceTimersByTime(1);
        expect(document.activeElement).toBe(button);
        expect(page.scrollTop).toBe(316);
      } finally { app.view.dispose(); }
    },
  );

  it('keeps selected preparation text connected until the startup draft result can be shown', async () => {
    const scope = route === 'Campaign' ? context : { ...context, campaignId: undefined, pantaContextId: id(99) };
    let finish!: (value: Result<DraftView | null>) => void;
    const cvDrafts = draftService(() => new Promise(resolve => { finish = resolve; }));
    const announce = vi.fn();
    const app = setup(scope, { cvDrafts, announce });
    const selection = document.getSelection()!;
    try {
      await flush();
      const passage = app.control('sources-heading').firstChild!;
      const back = app.control('back');
      selection.setBaseAndExtent(passage, 10, passage, 2);
      finish({ ok: false, reason: 'unavailable' });
      await flush();
      expect(selection.anchorNode).toBe(passage);
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([10, 2]);
      expect(app.control('read-cv-draft')).toBeNull();

      selection.removeAllRanges();
      document.dispatchEvent(new Event('selectionchange'));
      await flush();
      expect(app.control('read-cv-draft')).toBeTruthy();
      expect(app.control('back')).toBe(back);
      expect(announce).not.toHaveBeenCalled();
    } finally { selection.removeAllRanges(); app.view.dispose(); }
  });

  it.each(['above', 'below', 'visible', 'Back', 'reading'])('retains the first title and later intent for %s', async mode => {
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    vi.spyOn(page, 'clientHeight', 'get').mockReturnValue(480);
    page.scrollTop = 500; page.scrollLeft = 19;
    const start = mode === 'below' ? 399 : mode === 'visible' ? 39 : 0;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      return this.dataset.materialFocus === 'heading' ? new DOMRect(14, start + 500 - page.scrollTop, 560, 82) : new DOMRect();
    });
    let finish!: () => void;
    const read = draftService(() => new Promise(resolve => { finish = () => resolve({ ok: true, value: null }); }));
    const scope = route === 'Campaign' ? context : { ...context, campaignId: undefined, pantaContextId: id(99) };
    const owners: string[] = [];
    const observe = (event: FocusEvent) => owners.push((event.target as HTMLElement).dataset.materialFocus ?? '');
    document.addEventListener('focusin', observe);
    const app = setup(scope, { cvDrafts: read });
    try {
      const title = app.control('heading'), back = app.control('back'), intro = title.nextElementSibling!.firstChild!;
      expect(title).toBe(app.root.querySelector('h1'));
      expect(title.textContent).toBe('Prepare a document');
      expect(document.activeElement).toBe(title);
      const selection = document.getSelection()!;
      if (mode === 'Back') back.focus();
      if (mode === 'reading') {
        selection.setBaseAndExtent(intro, 12, intro, 3);
        page.scrollTop = 871; document.dispatchEvent(new Event('scroll'));
      }
      await flush(); finish(); await flush();
      expect(owners).toEqual(mode === 'Back' ? ['heading', 'back'] : ['heading']);
      expect(app.control('heading')).toBe(title);
      expect(document.activeElement).toBe(mode === 'Back' ? back : title);
      expect(page.scrollLeft).toBe(19);
      if (mode === 'reading') {
        expect(page.scrollTop).toBe(871);
        expect(selection.anchorNode).toBe(intro);
        expect([selection.anchorOffset, selection.focusOffset]).toEqual([12, 3]);
      } else {
        expect(title.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
        expect(title.getBoundingClientRect().bottom).toBeLessThanOrEqual(474);
        if (mode === 'visible') expect(page.scrollTop).toBe(500);
      }
    } finally { document.removeEventListener('focusin', observe); app.view.dispose(); }
  });
});

describe('preparing the document language and facts', () => {
  const panta = { pantaContextId: id(51), assessmentId: context.assessmentId, selection: context.selection };

  describe.each([['Campaign', context], ['Panta', panta]] as const)('%s preparation ownership', (_, scope) => {
    it.each(['missing', 'unavailable', 'retry'].flatMap(result =>
      ['composition', 'selection', 'preedit'].map(edit => ({ result, edit }))))(
      'keeps one live field while a $result draft lookup finishes during $edit', async ({ result, edit }) => {
        let finish!: (value: Awaited<ReturnType<CvDraftService['read']>>) => void;
        const read = vi.fn<CvDraftService['read']>(() => new Promise(resolve => { finish = resolve; }));
        const app = setup(scope, { cvDrafts: draftService(read) });
        await flush();
        if (result === 'retry') {
          finish({ ok: false, reason: 'unavailable' }); await flush();
          app.control('read-cv-draft').click();
        }
        app.control(`fact-${fact.id}`).click();
        const field = app.control<HTMLInputElement>('language');
        field.focus();
        const arrived = vi.fn();
        app.root.addEventListener('focusin', arrived);
        field.value = 'en';
        field.dispatchEvent(new Event('input'));
        if (edit !== 'selection') field.dispatchEvent(new CompositionEvent('compositionstart'));
        if (edit !== 'preedit') {
          field.value = 'fr-CH';
          field.dispatchEvent(new InputEvent('input', { isComposing: edit === 'composition' }));
        }
        field.setSelectionRange(1, edit === 'preedit' ? 1 : 4, 'backward');
        const range = [field.selectionStart, field.selectionEnd, field.selectionDirection];
        finish(result === 'unavailable' ? { ok: false, reason: 'unavailable' } : { ok: true, value: null });
        await flush();
        expect(app.control('language')).toBe(field);
        expect(document.activeElement).toBe(field);
        expect(arrived).not.toHaveBeenCalled();
        expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual(range);
        expect(!!app.control('read-cv-draft')).toBe(result === 'unavailable');
        if (edit !== 'selection') {
          app.control('review').click();
          expect(app.service.review).not.toHaveBeenCalled();
          field.value = 'fr-FR';
          field.dispatchEvent(new CompositionEvent('compositionend'));
        }
        expect(app.control('review').hasAttribute('aria-disabled')).toBe(false);
        app.control('review').click(); await flush();
        expect(app.service.review).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
          language: edit === 'selection' ? 'fr-CH' : 'fr-FR',
        }));
        app.view.dispose();
      });

    it('retires changes and actions with their original form', async () => {
      const app = setup(scope); await flush();
      const choice = `fact-${fact.id}`;
      setLanguage(app); app.control(choice).click();
      const type = app.control<HTMLSelectElement>('kind'), factChoice = app.control<HTMLInputElement>(choice);
      const review = app.control('review');
      // Changing a selection keeps this form alive. A completed review
      // actually replaces it, so only then can its old inputs be stale.
      factChoice.click(); app.control(choice).click();
      expect(app.control(choice)).toBe(factChoice);
      expect(app.control('kind')).toBe(type);
      review.click(); await flush();
      expect(app.service.review).toHaveBeenCalledOnce();
      expect([type, factChoice, review].every(control => !control.isConnected)).toBe(true);
      const field = app.control<HTMLInputElement>('language');
      field.value = 'fr'; field.dispatchEvent(new Event('input'));
      type.value = 'cv'; type.dispatchEvent(new Event('change'));
      factChoice.checked = false; factChoice.dispatchEvent(new Event('change'));
      expect(app.control('language')).toBe(field);
      expect(app.control<HTMLSelectElement>('kind').value).toBe('letter');
      expect(app.control<HTMLInputElement>(choice).checked).toBe(true);
      review.click();
      expect(app.service.review).toHaveBeenCalledOnce();
      app.control('review').click(); await flush();
      expect(app.service.review).toHaveBeenCalledTimes(2);
      expect(app.service.review).toHaveBeenLastCalledWith(expect.objectContaining({
        kind: 'letter', language: 'fr', facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }],
      }));
      const save = app.control('save');
      expect(save.isConnected).toBe(true);
      app.view.dispose();
      save.click();
      expect(app.service.save).not.toHaveBeenCalled();
    });
  });

  it.each(['back', 'open-cv-draft', 'read-cv-draft', 'review'].flatMap(field =>
    ['bottom', 'top', 'fits', 'repeat', 'cancel', 'pointer'].map(edge => ({ field, edge }))))(
    'keeps the active $field button visible on $edge arrival with missing sources', async ({ field, edge }) => {
      const unavailable = field === 'read-cv-draft';
      const app = setup(draftContext, { cvDrafts: draftService(async () => unavailable
        ? { ok: false, reason: 'unavailable' } : { ok: true, value: draftFixture() }) });
      await flush();
      vi.mocked(app.service.documents).mockResolvedValue({ outcome: 'unavailable' });
      app.control('refresh').click(); await flush();
      const element = app.control<HTMLButtonElement>(field);
      expect(element).toBeTruthy();
      const reverse = edge === 'top' || edge === 'repeat';
      const origin = app.control(reverse ? field === 'back' ? 'open-cv-draft' : 'refresh' : 'heading');
      const scroll = document.scrollingElement ?? document.documentElement;
      const before = scroll.scrollTop;
      const top = edge === 'top' ? -23 : edge === 'fits' ? 100 : innerHeight - 55;
      vi.spyOn(element, 'getBoundingClientRect').mockImplementation(() =>
        new DOMRect(30, top + 300 - scroll.scrollTop, 268, 96));
      try {
        origin.focus(); scroll.scrollTop = 300;
        if (edge === 'pointer') origin.dispatchEvent(new Event('pointerdown', { bubbles: true }));
        else {
          const key = new KeyboardEvent('keydown', { bubbles: true, code: 'Tab', cancelable: true,
            key: edge === 'top' ? 'Unidentified' : 'Tab', shiftKey: reverse });
          origin.dispatchEvent(key);
          if (edge === 'cancel') key.preventDefault();
        }
        element.focus();
        if (['top', 'bottom', 'repeat'].includes(edge)) {
          expect(element.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
          expect(element.getBoundingClientRect().bottom).toBeLessThanOrEqual(innerHeight - 6);
        } else expect(scroll.scrollTop).toBe(300);
        scroll.scrollTop = 131;
        document.dispatchEvent(new Event('scroll'));
        await flush();
        expect(scroll.scrollTop).toBe(131);
        expect(document.activeElement).toBe(element);
        expect(app.service.review).not.toHaveBeenCalled();
      } finally { scroll.scrollTop = before; app.view.dispose(); }
    });

  it('associates the language, type and native fact with the right preparation', async () => {
    const direct = setup(), retained = setup(panta);
    await flush();
    for (const app of [direct, retained]) {
      const language = app.control<HTMLInputElement>('language'), type = app.control<HTMLSelectElement>('kind');
      const box = app.control<HTMLInputElement>(`fact-${fact.id}`);
      expect(box.type).toBe('checkbox');
      const fields = [language, type, box];
      expect([...app.root.querySelectorAll('input, select')].slice(0, 3)).toEqual(fields);
      for (const field of fields) {
        expect(field.labels).toHaveLength(1);
        const label = field.labels![0];
        expect(label.control).toBe(field);
        expect(label.htmlFor).toBeTruthy();
        expect(label.contains(field)).toBe(false);
        expect(document.getElementById(label.htmlFor)).toBe(field);
      }
      expect(language.labels![0].textContent).toMatch(/Document language.*code.*en or fr-CH/);
      expect(type.labels[0].textContent).toMatch(/Document type/);
      expect(box.labels![0].textContent).toContain(fact.contribution);
      expect(box.labels![0].textContent).toContain(fact.source);
      const activate = vi.fn();
      language.addEventListener('click', activate);
      language.labels![0].click();
      expect(activate).toHaveBeenCalledOnce();
      expect(app.service.review).not.toHaveBeenCalled();
    }
    retained.control<HTMLInputElement>(`fact-${fact.id}`).labels![0].click();
    expect(retained.control<HTMLInputElement>(`fact-${fact.id}`).checked).toBe(true);
    expect(direct.control<HTMLInputElement>(`fact-${fact.id}`).checked).toBe(false);
    direct.view.dispose(); retained.view.dispose();
  });

  it.each([['Campaign', context], ['Panta', panta]] as const)(
    'keeps one %s field through editing and invalidates only the dependent review', async (_, scope) => {
      const app = setup(scope);
      await flush();
      const choice = `fact-${fact.id}`;
      app.control<HTMLInputElement>(choice).click();
      const language = app.control<HTMLInputElement>('language');
      const arrived = vi.fn();
      language.addEventListener('focus', arrived);
      language.focus();
      const type = (value: string, composing = false) => {
        language.value = value;
        language.dispatchEvent(new InputEvent('input', { bubbles: true, isComposing: composing }));
        expect(app.control('language')).toBe(language);
        expect(document.activeElement).toBe(language);
      };
      type('e');
      expect(app.control('review').getAttribute('aria-disabled')).toBe('true');
      type('en');
      expect(app.control('review').hasAttribute('aria-disabled')).toBe(false);
      expect(arrived).toHaveBeenCalledOnce();
      app.control('review').click(); await flush();
      const save = app.control('save'), current = app.control<HTMLInputElement>('language');
      expect(save.isConnected).toBe(true);
      current.focus();
      expect(app.control('save')).toBe(save);
      current.dispatchEvent(new CompositionEvent('compositionstart'));
      current.value = 'fr-CH';
      current.setSelectionRange(1, 4, 'backward');
      current.dispatchEvent(new InputEvent('input', { bubbles: true, isComposing: true }));
      expect(app.control('save')).toBeNull();
      expect(app.control('review').getAttribute('aria-disabled')).toBe('true');
      save.click();
      app.control('review').click();
      expect(app.service.save).not.toHaveBeenCalled();
      expect(app.service.review).toHaveBeenCalledOnce();
      current.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }));
      expect(document.activeElement).toBe(current);
      expect([current.selectionStart, current.selectionEnd, current.selectionDirection]).toEqual([1, 4, 'backward']);
      current.value = 'fr-C';
      current.setSelectionRange(2, 2);
      current.dispatchEvent(new Event('input'));
      expect(document.activeElement).toBe(current);
      expect(current.selectionStart).toBe(2);
      expect(app.control<HTMLInputElement>(choice).checked).toBe(true);
      expect(app.control('review').hasAttribute('aria-disabled')).toBe(false);
      current.value = '';
      current.dispatchEvent(new Event('input'));
      app.control('review').click();
      expect(app.service.review).toHaveBeenCalledOnce();
      current.value = ' fr-CH ';
      current.dispatchEvent(new Event('input'));
      app.control('review').click(); await flush();
      expect(app.service.review).toHaveBeenLastCalledWith(expect.objectContaining({
        language: 'fr-CH', facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }],
      }));
      expect(app.service.save).not.toHaveBeenCalled();
      app.view.dispose();
    });

  it.each([['Campaign', context], ['Panta', panta]] as const)(
    'preserves the mounted %s selector, fact checkboxes and source order through keyboard edits', async (_, scope) => {
      const second = { ...fact, id: id(90), revision: id(91), contribution: 'Checked the station timetable.', source: 'Rail notes' };
      const app = setup(scope, {}, undefined, [fact, second]);
      await flush();
      const language = app.control<HTMLInputElement>('language'), type = app.control<HTMLSelectElement>('kind');
      const boxes = [fact, second].map(item => app.control<HTMLInputElement>(`fact-${item.id}`));
      const labels = boxes.map(box => box.labels![0]);
      const review = app.control('review');
      const scroll = document.scrollingElement ?? document.documentElement;
      const previous = scroll.scrollTop;
      function keyChange(control: HTMLElement, key: string, change: () => void) {
        control.focus();
        scroll.scrollTop = 137;
        control.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
        change();
        control.dispatchEvent(new KeyboardEvent('keyup', { key, bubbles: true }));
        expect(document.activeElement).toBe(control);
        expect(scroll.scrollTop).toBe(137);
        expect(app.control('language')).toBe(language);
        expect(app.control('kind')).toBe(type);
        expect(app.control('review')).toBe(review);
        expect(boxes.map((box, index) => box.labels![0] === labels[index] && box.isConnected)).toEqual([true, true]);
        expect(labels.map(label => label.textContent)).toEqual([
          fact.contribution + ' · Source: ' + fact.source,
          second.contribution + ' · Source: ' + second.source,
        ]);
      }
      function changeType(kind: string) {
        keyChange(type, 'End', () => {
          type.value = kind;
          type.dispatchEvent(new Event('change', { bubbles: true }));
        });
      }
      try {
        setLanguage(app);
        language.setSelectionRange(1, 2, 'backward');
        changeType('cv');
        expect(type.value).toBe('cv');
        for (const box of [boxes[0], boxes[1], boxes[0], boxes[0]]) {
          keyChange(box, ' ', () => box.click());
        }
        expect(boxes.map(box => box.checked)).toEqual([true, true]);
        expect(language.value).toBe('en');
        expect([language.selectionStart, language.selectionEnd, language.selectionDirection]).toEqual([1, 2, 'backward']);
        expect(app.service.review).not.toHaveBeenCalled();
        review.click();
        await flush();
        expect(app.service.review).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
          kind: 'cv', language: 'en', facts: [fact, second].map(({ id, revision, contribution }) => ({ id, revision, wording: contribution })),
        }));
        const oldAction = app.control('save'), currentType = app.control<HTMLSelectElement>('kind');
        expect(oldAction.isConnected).toBe(true);
        currentType.focus();
        currentType.value = 'letter';
        currentType.dispatchEvent(new Event('change', { bubbles: true }));
        expect(app.control('kind')).toBe(currentType);
        expect(document.activeElement).toBe(currentType);
        expect(app.control('review-heading')).toBeNull();
        expect(app.control('save')).toBeNull();
        expect(app.root.textContent).not.toContain('Review the text and sources before saving.');
        oldAction.click();
        expect(app.service.save).not.toHaveBeenCalled();
      } finally { scroll.scrollTop = previous; app.view.dispose(); }
    });

  it('keeps composition held when changing another choice and preserves an exact unresolved review check', async () => {
    const app = setup();
    await flush();
    vi.mocked(app.service.review).mockResolvedValue({ outcome: 'unavailable' });
    setLanguage(app);
    app.control<HTMLInputElement>(`fact-${fact.id}`).click();
    const field = app.control<HTMLInputElement>('language'), picker = app.control<HTMLSelectElement>('kind');
    field.dispatchEvent(new CompositionEvent('compositionstart'));
    picker.value = 'cv';
    picker.dispatchEvent(new Event('change', { bubbles: true }));
    app.control('review').click();
    expect(app.service.review).not.toHaveBeenCalled();
    field.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }));
    app.control('review').click();
    await flush();
    const check = app.control('check-review'), old = app.control<HTMLSelectElement>('kind');
    expect(check.isConnected).toBe(true);
    old.value = 'letter';
    old.dispatchEvent(new Event('change', { bubbles: true }));
    expect(app.control('check-review')).toBe(check);
    expect(app.root.textContent).toContain('The draft is not confirmed.');
    expect(app.control('review').getAttribute('aria-disabled')).toBe('true');
    check.click();
    await flush();
    expect(app.service.list).toHaveBeenLastCalledWith(context.selection.goalId, null, operation.operationId);
    expect(app.service.review).toHaveBeenCalledOnce();
    expect(app.service.save).not.toHaveBeenCalled();
    app.view.dispose();
  });

  it('refuses held or detached material controls without retiring the original save check', async () => {
    const app = setup();
    await flush();
    vi.mocked(app.service.save).mockResolvedValue({ outcome: 'unavailable' });
    setLanguage(app);
    const originalType = app.control<HTMLSelectElement>('kind');
    const originalFact = app.control<HTMLInputElement>(`fact-${fact.id}`);
    originalFact.click();
    app.control('review').click();
    await flush();
    const save = app.control('save');
    originalType.value = 'cv';
    originalType.dispatchEvent(new Event('change', { bubbles: true }));
    originalFact.checked = false;
    originalFact.dispatchEvent(new Event('change', { bubbles: true }));
    expect(app.control('save')).toBe(save);
    save.click();
    await flush();
    const check = app.control('check');
    const type = app.control<HTMLSelectElement>('kind'), box = app.control<HTMLInputElement>(`fact-${fact.id}`);
    expect(type.disabled).toBe(true);
    expect(box.disabled).toBe(true);
    type.dispatchEvent(new Event('change', { bubbles: true }));
    box.dispatchEvent(new Event('change', { bubbles: true }));
    expect(app.control('check')).toBe(check);
    expect(app.root.textContent).toContain('The save is not confirmed.');
    check.click();
    await flush();
    expect(app.service.save).toHaveBeenCalledExactlyOnceWith(operation);
    expect(app.service.check).toHaveBeenCalledExactlyOnceWith(operation);
    app.view.dispose();
  });

  it.each(['language', 'kind', `fact-${fact.id}`].flatMap(field =>
    ['bottom', 'top', 'reverse', 'fits', 'shortcut', 'expired', 'pointer'].map(edge => ({ field, edge }))))(
    'keeps the caption and $field in view on a current keyboard arrival at $edge', async ({ field, edge }) => {
      const app = setup(); await flush();
      const element = app.control<HTMLInputElement | HTMLSelectElement>(field), label = element.labels![0];
      const scroll = document.scrollingElement ?? document.documentElement;
      const before = scroll.scrollTop, top = edge === 'top' || edge === 'reverse' ? 18 : edge === 'fits' ? 156 : innerHeight - 47;
      const previous = app.control('back');
      const place = () => top + 300 - scroll.scrollTop;
      vi.spyOn(element, 'getBoundingClientRect').mockImplementation(() => new DOMRect(30, place(), 400, 86));
      vi.spyOn(label, 'getBoundingClientRect').mockImplementation(() => new DOMRect(30, place() - 112, 400, 98));
      try {
        previous.focus(); scroll.scrollTop = 300;
        if (edge === 'pointer') previous.dispatchEvent(new Event('pointerdown', { bubbles: true }));
        else {
          previous.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, code: 'Tab',
            key: edge === 'reverse' ? 'Unidentified' : 'Tab', shiftKey: edge === 'reverse', altKey: edge === 'shortcut' }));
          if (edge === 'expired') previous.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, key: 'Tab' }));
        }
        element.focus();
        const expected = edge === 'top' || edge === 'reverse' ? 206 : edge === 'bottom' ? 345 : 300;
        expect(scroll.scrollTop).toBe(expected);
        scroll.scrollTop = 231;
        document.dispatchEvent(new Event('scroll'));
        await flush();
        expect(scroll.scrollTop).toBe(231);
        expect(app.service.review).not.toHaveBeenCalled();
        expect(app.service.save).not.toHaveBeenCalled();
      } finally { scroll.scrollTop = before; app.view.dispose(); }
    });
});

describe('reviewed campaign material', () => {
  it('reviews selected facts and the actual opportunity before saving a version', async () => {
    const app = setup(); await flush(); expect(app.root.textContent).toContain('does not use a model'); setLanguage(app);
    app.control<HTMLInputElement>(`fact-${fact.id}`).click(); app.control<HTMLButtonElement>('review').click(); await flush();
    expect(app.service.review).toHaveBeenCalledWith({ ...context, operationId: operation.operationId, kind: 'letter', language: 'en', facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null });
    expect(app.root.textContent).toContain('Synthetic opportunity'); expect(app.root.textContent).toContain('synthetic / sample / 42'); expect(app.root.textContent).toContain(fact.contribution);
    expect(app.service.save).not.toHaveBeenCalled(); app.control<HTMLButtonElement>('save').click(); await flush();
    expect(app.service.save).toHaveBeenCalledWith(operation); expect(app.root.textContent).toContain(saved.fileVersionId); expect(app.root.textContent).toContain('Nothing was sent'); app.view.dispose();
  });
  it('only uses the confirmed wording and clears a stale fact selection after refresh', async () => {
    const app = setup(); await flush(); setLanguage(app); app.control<HTMLInputElement>(`fact-${fact.id}`).click();
    expect(app.root.querySelector(`[data-material-focus="wording-${fact.id}"]`)).toBeNull();
    const newer = { ...fact, revision: id(66), contribution: 'A new confirmed contribution.' };
    vi.mocked(app.service.facts).mockResolvedValue({ outcome: 'available', value: [newer] });
    app.control<HTMLButtonElement>('refresh').click(); await flush();
    expect(app.control<HTMLInputElement>(`fact-${fact.id}`).checked).toBe(false);
    app.control<HTMLButtonElement>('review').click(); expect(app.service.review).not.toHaveBeenCalled(); app.view.dispose();
  });
  it('closes the editable review when a refreshed fact changes and permits a new review', async () => {
    const app = setup(); await flush(); setLanguage(app);
    app.control<HTMLInputElement>(`fact-${fact.id}`).click(); app.control<HTMLButtonElement>('review').click(); await flush();
    expect(app.control('save')).not.toBeNull();
    const newer = { ...fact, revision: id(66), contribution: 'A newly confirmed contribution.' };
    vi.mocked(app.service.facts).mockResolvedValue({ outcome: 'available', value: [newer] });
    app.control<HTMLButtonElement>('refresh').click();
    app.control<HTMLButtonElement>('save').click();
    await flush();
    expect(app.service.save).not.toHaveBeenCalled();
    expect(app.control('save')).toBeNull();
    expect(app.control('check')).toBeNull();
    expect(app.control<HTMLInputElement>(`fact-${fact.id}`).checked).toBe(false);
    vi.mocked(app.service.review).mockImplementation(async input => ({ outcome: 'available', value: value(input, [newer]) }));
    app.control<HTMLInputElement>(`fact-${fact.id}`).click(); app.control<HTMLButtonElement>('review').click(); await flush();
    expect(app.service.review).toHaveBeenCalledTimes(2);
    expect(app.root.textContent).toContain(newer.contribution);
    expect(app.control('save')).not.toBeNull(); app.view.dispose();
  });

  it('retains the editable review for unrelated changes and keeps the saved version after a fact revision changes', async () => {
    const app = setup(); await flush(); setLanguage(app);
    app.control<HTMLInputElement>(`fact-${fact.id}`).click(); app.control<HTMLButtonElement>('review').click(); await flush();
    const another = { ...fact, id: id(65), revision: id(66) };
    vi.mocked(app.service.facts).mockResolvedValue({ outcome: 'available', value: [another, fact] });
    app.control<HTMLButtonElement>('refresh').click(); await flush();
    app.control<HTMLButtonElement>('save').click(); await flush();
    vi.mocked(app.service.facts).mockResolvedValue({ outcome: 'available', value: [another] });
    app.control<HTMLButtonElement>('refresh').click(); await flush();
    expect(app.root.textContent).toContain(saved.fileVersionId);
    expect(app.root.textContent).toContain(fact.contribution);
    expect(app.service.save).toHaveBeenCalledTimes(1); app.view.dispose();
  });

  it('keeps focus outside the panel when an asynchronous review completes', async () => {
    const app = setup(); await flush(); setLanguage(app); app.control<HTMLInputElement>(`fact-${fact.id}`).click();
    let complete!: (result: Awaited<ReturnType<MaterialService['review']>>) => void;
    vi.mocked(app.service.review).mockImplementation(input => new Promise(resolve => { complete = () => resolve({ outcome: 'available', value: value(input) }); }));
    app.control<HTMLButtonElement>('review').focus(); app.control<HTMLButtonElement>('review').click();
    const outside = document.createElement('button'); document.body.append(outside); outside.focus(); complete({ outcome: 'unavailable' }); await flush();
    expect(document.activeElement).toBe(outside); app.view.dispose();
  });
  it('keeps outside focus while a saved CV draft opens after an exact native read', async () => {
    const draft = draftFixture();
    let resolve!: (value: Awaited<ReturnType<CvDraftService['read']>>) => void;
    const read = vi.fn<CvDraftService['read']>().mockResolvedValueOnce({ ok: true, value: draft })
      .mockImplementationOnce(() => new Promise(complete => { resolve = complete; }));
    const app = setup(draftContext, { cvDrafts: draftService(read) });
    await flush();
    const open = app.control<HTMLButtonElement>('open-cv-draft');
    open.focus(); open.click();
    const outside = document.body.appendChild(document.createElement('button'));
    outside.focus();
    resolve({ ok: true, value: draft }); await flush();
    expect(app.root.querySelector('h1')?.textContent).toBe('Prepare a document');
    expect(document.activeElement).toBe(outside);
    read.mockResolvedValueOnce({ ok: true, value: draft });
    const reopen = app.control<HTMLButtonElement>('open-cv-draft');
    reopen.focus(); reopen.click(); await flush();
    expect(document.activeElement).toBe(app.root.querySelector('[data-cv-focus="heading"]'));
    expect(read).toHaveBeenLastCalledWith(draftContext, draft.binding.draftId);
    app.view.dispose();
  });

  it.each([
    ['open', 'blur before reply'], ['open', 'reply queued before blur'], ['open', 'active re-entry'],
    ['takeover', 'blur before reply'], ['takeover', 'reply queued before blur'], ['takeover', 'active re-entry'],
  ] as const)('settles exact CV %s with %s and only active action focus', async (entry, sequence) => {
    const draft = draftFixture();
    let resolve!: (result: Awaited<ReturnType<CvDraftService['read']>>) => void;
    const pending = new Promise<Awaited<ReturnType<CvDraftService['read']>>>(complete => { resolve = complete; });
    const read = vi.fn<CvDraftService['read']>().mockResolvedValue({ ok: true, value: entry === 'open' ? draft : null });
    if (entry === 'open') read.mockImplementation((_scope, draftId) =>
      draftId ? pending : Promise.resolve({ ok: true, value: draft }));
    const takeover = vi.fn<CvDraftService['takeover']>().mockImplementation(async () => {
      const result = await pending;
      if (!result.ok || !result.value) return { ok: false, reason: 'unavailable' };
      return { ok: true, value: result.value };
    });
    const app = setup(draftContext, { cvDrafts: { ...draftService(read), takeover } });
    vi.mocked(app.service.facts).mockResolvedValue({ outcome: 'available', value: draft.review.draft.facts });
    vi.mocked(app.service.list).mockResolvedValue({ outcome: 'available', value: { reviews: [draft.review], nextBefore: null } });
    vi.mocked(app.service.present).mockResolvedValue({ outcome: 'available', value: draft.review });
    app.view.unmount(); app.view.mount(app.root); await flush();
    if (entry === 'takeover') {
      app.control<HTMLButtonElement>(`open-${draft.root.operationId}`).click();
      await flush();
    }
    const key = entry === 'open' ? 'open-cv-draft' : 'take-over-cv';
    const action = app.control<HTMLButtonElement>(key);
    action.focus(); action.click();
    const focused = vi.spyOn(HTMLElement.prototype, 'focus');
    const active = vi.spyOn(document, 'hasFocus');
    if (sequence === 'blur before reply') active.mockReturnValue(false);
    if (sequence === 'active re-entry') {
      active.mockReturnValue(false);
      active.mockRestore();
    }
    resolve({ ok: true, value: draft });
    if (sequence === 'reply queued before blur') active.mockReturnValue(false);
    await flush();
    const heading = app.root.querySelector('h1');
    if (sequence === 'active re-entry') {
      expect(heading?.textContent).toBe('Campaign CV draft');
      expect(document.activeElement).toBe(heading);
    } else {
      expect(heading?.textContent).toBe('Prepare a document');
      expect(focused).not.toHaveBeenCalled();
      active.mockRestore(); focused.mockRestore();
      read.mockResolvedValueOnce({ ok: true, value: draft });
      const reopen = app.control<HTMLButtonElement>('open-cv-draft');
      reopen.focus(); reopen.click(); await flush();
      expect(document.activeElement).toBe(app.root.querySelector('[data-cv-focus="heading"]'));
      expect(read).toHaveBeenLastCalledWith(draftContext, draft.binding.draftId);
    }
    if (entry === 'takeover') expect(takeover).toHaveBeenCalledExactlyOnceWith(draftContext, draft.root);
    expect(app.service.save).not.toHaveBeenCalled();
    active.mockRestore(); focused.mockRestore(); app.view.dispose();
  });

  it.each(['open', 'takeover'] as const)('says when only a newer version reads the CV draft, when %s is refused', async entry => {
    const draft = draftFixture();
    const later = async () => ({ ok: false as const, reason: 'later_version' });
    const read = vi.fn<CvDraftService['read']>().mockResolvedValue({ ok: true, value: entry === 'open' ? draft : null });
    if (entry === 'open') read.mockImplementation((_scope, draftId) =>
      draftId ? later() : Promise.resolve({ ok: true, value: draft }));
    const takeover = vi.fn<CvDraftService['takeover']>().mockImplementation(later);
    const app = setup(draftContext, { cvDrafts: { ...draftService(read), takeover } });
    vi.mocked(app.service.facts).mockResolvedValue({ outcome: 'available', value: draft.review.draft.facts });
    vi.mocked(app.service.list).mockResolvedValue({ outcome: 'available', value: { reviews: [draft.review], nextBefore: null } });
    vi.mocked(app.service.present).mockResolvedValue({ outcome: 'available', value: draft.review });
    app.view.unmount(); app.view.mount(app.root); await flush();
    if (entry === 'takeover') {
      app.control<HTMLButtonElement>(`open-${draft.root.operationId}`).click();
      await flush();
    }
    const action = app.control<HTMLButtonElement>(entry === 'open' ? 'open-cv-draft' : 'take-over-cv');
    action.focus(); action.click(); await flush();
    expect(app.root.textContent).toContain('A newer version of Kareero saved this, so update Kareero to open it.');
    expect(app.root.textContent).not.toContain('The CV draft could not be opened.');
    app.view.dispose();
  });

  it.each([false, true])('retains the parent letter receipt across CV entry (letter first = %s)', async letterFirst => {
    vi.useFakeTimers();
    const draft = draftFixture(), announce = vi.fn();
    let openCv!: (result: Awaited<ReturnType<CvDraftService['read']>>) => void;
    let foundLetter!: (result: Awaited<ReturnType<MaterialService['check']>>) => void;
    const read = vi.fn<CvDraftService['read']>().mockResolvedValue({ ok: true, value: draft })
      .mockResolvedValueOnce({ ok: true, value: draft })
      .mockImplementationOnce(() => new Promise(resolve => { openCv = resolve; }));
    const app = setup(draftContext, { cvDrafts: draftService(read), announce });
    vi.mocked(app.service.save).mockResolvedValueOnce({ outcome: 'unavailable' });
    vi.mocked(app.service.check).mockImplementationOnce(() => new Promise(resolve => { foundLetter = resolve; }));
    await flush();
    setLanguage(app); app.control<HTMLInputElement>(`fact-${fact.id}`).click();
    app.control<HTMLButtonElement>('review').click(); await flush();
    app.control<HTMLButtonElement>('save').click(); await flush();
    app.control<HTMLButtonElement>('open-cv-draft').click();
    app.control<HTMLButtonElement>('check').click();
    const showCv = () => openCv({ ok: true, value: draft });
    const settleLetter = () => foundLetter({ outcome: 'saved', operation, document: saved });
    (letterFirst ? settleLetter : showCv)(); await flush();
    const before = announce.mock.calls.length;
    (letterFirst ? showCv : settleLetter)(); await flush();
    expect(app.root.querySelector('h1')?.textContent).toBe('Prepare a document');
    expect(announce.mock.calls.slice(before)).toEqual(letterFirst ? [] : [['Document saved on this device. Nothing was sent.']]);
    expect(app.root.textContent).toContain(saved.fileVersionId);
    const open = app.control<HTMLButtonElement>('open-cv-draft');
    open.focus(); open.click(); await flush();
    expect(app.root.querySelector('h1')?.textContent).toBe('Campaign CV draft');
    app.root.querySelector<HTMLButtonElement>('[data-cv-focus="back"]')!.click(); await flush();
    expect(app.root.textContent).toContain(saved.fileVersionId);
    expect(app.root.textContent).toContain('Document saved on this device. Nothing was sent.');
    expect(app.service.check).toHaveBeenCalledExactlyOnceWith(operation);
    expect(app.service.save).toHaveBeenCalledExactlyOnceWith(operation);
    app.view.dispose();
  });

  it.each([false, true])('keeps the newer exact review when an earlier Take over settles (newer reply first = %s)', async newerFirst => {
    const earlier = draftFixture();
    const newer = structuredClone(earlier.review);
    newer.operation = { operationId: id(870), reviewDigest: 'a'.repeat(64) };
    newer.draft.request.operationId = newer.operation.operationId;
    let finishTakeover!: () => void;
    let finishNewerReview!: () => void;
    const takeover = vi.fn<CvDraftService['takeover']>().mockImplementation(
      () => new Promise(resolve => { finishTakeover = () => resolve({ ok: true, value: earlier }); }),
    );
    const read = vi.fn<CvDraftService['read']>().mockResolvedValue({ ok: true, value: null });
    const app = setup(draftContext, { cvDrafts: { ...draftService(read), takeover } });
    vi.mocked(app.service.facts).mockResolvedValue({ outcome: 'available', value: earlier.review.draft.facts });
    vi.mocked(app.service.list).mockResolvedValue({ outcome: 'available', value: { reviews: [earlier.review, newer], nextBefore: null } });
    vi.mocked(app.service.present).mockImplementation(requested =>
      requested.operationId === newer.operation.operationId
        ? new Promise(resolve => { finishNewerReview = () => resolve({ outcome: 'available', value: newer }); })
        : Promise.resolve({ outcome: 'available', value: earlier.review }),
    );
    app.view.unmount(); app.view.mount(app.root); await flush();
    app.control<HTMLButtonElement>(`open-${earlier.root.operationId}`).click(); await flush();
    const firstTakeover = app.control<HTMLButtonElement>('take-over-cv');
    firstTakeover.focus(); firstTakeover.click();
    app.control<HTMLButtonElement>(`open-${newer.operation.operationId}`).click(); await flush();
    expect(app.service.present).toHaveBeenLastCalledWith(newer.operation);
    let laterControl: HTMLButtonElement | null = null;
    if (newerFirst) {
      finishNewerReview(); await flush();
      laterControl = app.control<HTMLButtonElement>('take-over-cv');
      expect(laterControl).not.toBe(firstTakeover);
      laterControl.focus();
      finishTakeover(); await flush();
      expect(document.activeElement).toBe(laterControl);
    } else {
      finishTakeover(); await flush();
      expect(app.root.querySelector('h1')?.textContent).toBe('Prepare a document');
      finishNewerReview(); await flush();
    }
    expect(takeover).toHaveBeenCalledExactlyOnceWith(draftContext, earlier.root);
    expect(app.root.querySelector('h1')?.textContent).toBe('Prepare a document');
    expect(app.root.textContent).toContain(newer.operation.operationId);
    expect(app.control<HTMLButtonElement>('open-cv-draft').getAttribute('aria-disabled')).not.toBe('true');
    app.view.dispose();
  });

  it.each(['open', 'takeover'] as const)('leaves a composing field and its caret intact while CV %s settles', async entry => {
    const draft = draftFixture();
    let finish!: () => void;
    const pending = new Promise<{ ok: true; value: typeof draft }>(resolve => {
      finish = () => resolve({ ok: true, value: draft });
    });
    const read = vi.fn<CvDraftService['read']>().mockImplementation((_scope, draftId) =>
      draftId ? pending : Promise.resolve({ ok: true, value: entry === 'open' ? draft : null }));
    const takeover = vi.fn<CvDraftService['takeover']>(() => pending);
    const app = setup(draftContext, { cvDrafts: { ...draftService(read), takeover } });
    vi.mocked(app.service.facts).mockResolvedValue({ outcome: 'available', value: draft.review.draft.facts });
    vi.mocked(app.service.list).mockResolvedValue({ outcome: 'available', value: { reviews: [draft.review], nextBefore: null } });
    vi.mocked(app.service.present).mockResolvedValue({ outcome: 'available', value: draft.review });
    app.view.unmount(); app.view.mount(app.root); await flush();
    if (entry === 'takeover') {
      app.control<HTMLButtonElement>(`open-${draft.root.operationId}`).click(); await flush();
    }
    const original = app.control<HTMLButtonElement>(entry === 'open' ? 'open-cv-draft' : 'take-over-cv');
    original.focus(); original.click();
    const field = app.control<HTMLInputElement>('language');
    field.focus();
    field.value = 'fr-CH';
    field.setSelectionRange(2, 4);
    field.dispatchEvent(new InputEvent('input', { isComposing: true }));
    finish(); await flush();
    expect(app.control<HTMLInputElement>('language')).toBe(field);
    expect(document.activeElement).toBe(field);
    expect([field.value, field.selectionStart, field.selectionEnd]).toEqual(['fr-CH', 2, 4]);
    expect(app.control<HTMLButtonElement>('open-cv-draft').getAttribute('aria-disabled')).not.toBe('true');
    expect(takeover).toHaveBeenCalledTimes(entry === 'takeover' ? 1 : 0);
    expect(app.service.save).not.toHaveBeenCalled();
    app.view.dispose();
  });

  it('refuses a response for another opportunity', async () => {
    const app = setup(); vi.mocked(app.service.review).mockImplementation(async input => { const changed = value(input); changed.draft.source.officialSource.postingId = 'other'; return { outcome: 'available', value: changed }; });
    await flush(); setLanguage(app); app.control<HTMLInputElement>(`fact-${fact.id}`).click(); app.control<HTMLButtonElement>('review').click(); await flush();
    expect(app.root.querySelector('[data-material-focus="save"]')).toBeNull(); expect(app.root.textContent).toContain('not confirmed'); app.view.dispose();
  });
  it('checks a lost save without repeating it and rejects a different file', async () => {
    vi.useFakeTimers(); const app = setup(); vi.mocked(app.service.save).mockImplementation(() => new Promise(() => {}));
    vi.mocked(app.service.check).mockResolvedValueOnce({ outcome: 'saved', operation: { ...operation, operationId: id(99) }, document: saved }).mockResolvedValueOnce({ outcome: 'saved', operation, document: saved });
    await flush(); setLanguage(app); app.control<HTMLInputElement>(`fact-${fact.id}`).click(); app.control<HTMLButtonElement>('review').click(); await flush(); app.control<HTMLButtonElement>('save').click(); await vi.advanceTimersByTimeAsync(20);
    app.control<HTMLButtonElement>('check').click(); await flush(); expect(app.root.textContent).toContain('not confirmed');
    app.control<HTMLButtonElement>('check').click(); await flush(); expect(app.root.textContent).toContain('Document saved'); expect(app.service.save).toHaveBeenCalledTimes(1); expect(app.service.check).toHaveBeenCalledTimes(2); app.view.dispose();
  });
  it('opens only the material prepared for the same Panta context after a restart', async () => {
    const panta = { pantaContextId: context.campaignId!, assessmentId: context.assessmentId, selection: context.selection };
    const app = setup(panta);
    const input: MaterialRequest = { ...panta, kind: 'letter', language: 'en', facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null };
    const correct: MaterialReview = { ...value(input), state: 'saved', document: saved };
    const wrong: MaterialReview = { ...correct, operation: { ...operation, operationId: id(90) }, draft: {
      ...correct.draft, request: { ...input, campaignId: panta.pantaContextId, pantaContextId: undefined },
    } };
    vi.mocked(app.service.list).mockResolvedValue({ outcome: 'available', value: { reviews: [wrong, correct], nextBefore: null } });
    vi.mocked(app.service.present).mockResolvedValue({ outcome: 'available', value: correct });
    app.view.unmount(); app.view.mount(app.root); await flush();
    expect(app.control(`open-${wrong.operation.operationId}`)).toBeNull();
    app.control<HTMLButtonElement>(`open-${operation.operationId}`).click(); await flush();
    expect(app.root.textContent).toContain(saved.fileVersionId);
    expect(app.service.save).not.toHaveBeenCalled(); app.view.dispose();
  });
  it('reopens a correlated saved review from the goal without saving again', async () => {
    const app = setup(); const input: MaterialRequest = { ...context, kind: 'letter', language: 'en', facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null };
    const previous: MaterialReview = { ...value(input), state: 'saved', document: saved };
    vi.mocked(app.service.list).mockResolvedValue({ outcome: 'available', value: { reviews: [previous], nextBefore: null } });
    vi.mocked(app.service.present).mockResolvedValue({ outcome: 'available', value: previous });
    app.view.unmount(); app.view.mount(app.root);
    await flush(); app.control<HTMLButtonElement>(`open-${operation.operationId}`).click(); await flush();
    expect(app.root.textContent).toContain(saved.fileVersionId); expect(app.service.save).not.toHaveBeenCalled(); app.view.dispose();
  });
  it('recovers the exact preparation after a lost reply when current sources are unavailable', async () => {
    const app = setup(); await flush(); setLanguage(app); app.control<HTMLInputElement>(`fact-${fact.id}`).click();
    let recorded!: MaterialReview;
    vi.mocked(app.service.review).mockImplementationOnce(async input => {
      recorded = value(input);
      throw new Error('reply lost');
    });
    const request = app.control<HTMLButtonElement>('review');
    request.focus(); request.click(); await flush();
    const firstCheck = app.control<HTMLButtonElement>('check-review');
    expect(document.activeElement).toBe(firstCheck);
    const firstStatus = document.getElementById(firstCheck.getAttribute('aria-describedby')!);
    expect(firstCheck.parentElement?.contains(firstStatus)).toBe(true);
    expect(firstStatus?.textContent).toContain('The draft is not confirmed');
    vi.mocked(app.service.facts).mockResolvedValue({ outcome: 'unavailable' });
    vi.mocked(app.service.documents).mockResolvedValue({ outcome: 'unavailable' });
    app.control<HTMLButtonElement>('refresh').click(); await flush();
    const wrong = { ...recorded, operation: { ...operation, operationId: id(90) } };
    vi.mocked(app.service.list)
      .mockResolvedValueOnce({ outcome: 'available', value: { reviews: [], nextBefore: null } })
      .mockResolvedValueOnce({ outcome: 'available', value: { reviews: [wrong], nextBefore: null } })
      .mockResolvedValueOnce({ outcome: 'available', value: { reviews: [recorded], nextBefore: null } });
    for (let attempt = 0; attempt < 2; attempt++) {
      const check = app.control<HTMLButtonElement>('check-review');
      check.focus(); check.click(); await flush();
      const recovery = app.control<HTMLButtonElement>('check-review');
      const status = document.getElementById(recovery.getAttribute('aria-describedby')!);
      expect(document.activeElement).toBe(recovery);
      expect(recovery.parentElement?.contains(status)).toBe(true);
      expect(status?.textContent).toContain('has not been confirmed');
    }
    app.control<HTMLButtonElement>('check-review').click(); await flush();
    expect(app.service.list).toHaveBeenLastCalledWith(context.selection.goalId, null, operation.operationId);
    expect(app.root.textContent).toContain(fact.contribution);
    expect(app.root.textContent).toContain(operation.operationId);
    expect(app.root.querySelector('[data-material-focus="save"]')).toBeNull();
    expect(app.service.review).toHaveBeenCalledTimes(1);
    expect(app.service.present).not.toHaveBeenCalled(); expect(app.service.save).not.toHaveBeenCalled();
    app.view.dispose();
  });
  it.each([
    ['unconfirmed', 'focus'],
    ['confirmed', 'focus'],
    ['confirmed', 'scroll'],
    ['confirmed', 'no later input'],
  ] as const)('settles a delayed %s review Check with %s', async (settlement, intent) => {
    const app = setup(); await flush(); setLanguage(app); app.control<HTMLInputElement>(`fact-${fact.id}`).click();
    let recorded!: MaterialReview;
    vi.mocked(app.service.review).mockImplementationOnce(async input => {
      recorded = value(input);
      return { outcome: 'unavailable' };
    });
    const review = app.control<HTMLButtonElement>('review');
    review.focus(); review.click(); await flush();
    let settle: () => void = () => { throw new Error('Pending check did not start'); };
    vi.mocked(app.service.list).mockImplementationOnce(async () => {
      await new Promise<void>(resolve => { settle = resolve; });
      return { outcome: 'available', value: { reviews: settlement === 'confirmed' ? [recorded] : [], nextBefore: null } };
    });
    const check = app.control<HTMLButtonElement>('check-review');
    check.focus(); check.click();
    expect(app.control<HTMLButtonElement>('check-review').getAttribute('aria-disabled')).toBe('true');
    const scroll = document.scrollingElement ?? document.documentElement;
    const previousTop = scroll.scrollTop;
    if (intent === 'focus') app.control<HTMLSelectElement>('kind').focus();
    if (intent === 'scroll') scroll.scrollTop = 90;
    const focusResult = vi.spyOn(HTMLElement.prototype, 'focus');
    try {
      settle(); await flush();
      const target = intent === 'focus' ? 'kind' : 'review-heading';
      expect(document.activeElement).toBe(app.control<HTMLElement>(target));
      expect(focusResult.mock.calls.at(-1)).toEqual(intent === 'no later input' ? [] : [{ preventScroll: true }]);
      expect(scroll.scrollTop).toBe(intent === 'scroll' ? 90 : previousTop);
      if (settlement === 'confirmed') {
        expect(app.root.textContent).toContain('Recovered the recorded review');
        expect(app.root.textContent).toContain(fact.contribution);
        expect(app.root.querySelector('[data-material-focus="check-review"]')).toBeNull();
      } else {
        expect(app.control<HTMLButtonElement>('check-review').parentElement?.textContent).toContain('has not been confirmed');
      }
      expect(vi.mocked(app.service.list).mock.calls.filter(([, , id]) => id === recorded.operation.operationId)).toHaveLength(1);
      expect(app.service.review).toHaveBeenCalledTimes(1);
      expect(app.service.present).not.toHaveBeenCalled();
      expect(app.service.save).not.toHaveBeenCalled();
    } finally {
      focusResult.mockRestore();
      scroll.scrollTop = previousTop;
      app.view.dispose();
    }
  });
  it('reopens a cold pending save as check-only and never issues a second save', async () => {
    const app = setup(); const input: MaterialRequest = { ...context, kind: 'letter', language: 'en', facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null };
    const pending: MaterialReview = { ...value(input), state: 'save_pending' };
    vi.mocked(app.service.list).mockResolvedValue({ outcome: 'available', value: { reviews: [pending], nextBefore: null } });
    vi.mocked(app.service.present).mockResolvedValue({ outcome: 'available', value: pending });
    app.view.unmount(); app.view.mount(app.root); await flush(); app.control<HTMLButtonElement>(`open-${operation.operationId}`).click(); await flush();
    expect(app.root.querySelector('[data-material-focus="save"]')).toBeNull();
    app.control<HTMLButtonElement>('check').click(); await flush(); expect(app.service.check).toHaveBeenCalledWith(operation); expect(app.service.save).not.toHaveBeenCalled(); app.view.dispose();
  });
  it('returns focus to surviving section headings after the last source and draft pages', async () => {
    const app = setup(); const documents = Array.from({length: 100}, (_, i) => ({ ...saved, fileVersionId: id(100 + i) }));
    const input: MaterialRequest = { ...context, kind: 'letter', language: 'en', facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null };
    const reviews = Array.from({length: 20}, (_, i) => ({ ...value(input), operation: { ...operation, operationId: id(300 + i) } }));
    vi.mocked(app.service.documents).mockImplementation(async before => ({ outcome: 'available', value: before ? { documents: [], nextBefore: null } : { documents, nextBefore: documents.at(-1)!.fileVersionId } }));
    vi.mocked(app.service.list).mockImplementation(async (_goal, before) => ({ outcome: 'available', value: before ? { reviews: [], nextBefore: null } : { reviews, nextBefore: reviews.at(-1)!.operation.operationId } }));
    app.view.unmount(); app.view.mount(app.root); await flush();
    app.control<HTMLButtonElement>('more').focus(); app.control<HTMLButtonElement>('more').click(); await flush();
    expect(document.activeElement).toBe(app.control('sources-heading'));
    app.control<HTMLButtonElement>('more-reviews').focus(); app.control<HTMLButtonElement>('more-reviews').click(); await flush();
    expect(document.activeElement).toBe(app.control('history-heading')); app.view.dispose();
  });
  it('keeps an old saved document readable when its source fact has a newer revision', async () => {
    const app = setup(); const input: MaterialRequest = { ...context, kind: 'letter', language: 'en', facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null };
    const previous: MaterialReview = { ...value(input), state: 'saved', document: saved };
    vi.mocked(app.service.facts).mockResolvedValue({ outcome: 'available', value: [{ ...fact, revision: id(66), contribution: 'A later fact.' }] });
    vi.mocked(app.service.list).mockResolvedValue({ outcome: 'available', value: { reviews: [previous], nextBefore: null } });
    vi.mocked(app.service.present).mockResolvedValue({ outcome: 'available', value: previous });
    app.view.unmount(); app.view.mount(app.root); await flush(); app.control<HTMLButtonElement>(`open-${operation.operationId}`).click(); await flush();
    expect(app.root.textContent).toContain(fact.contribution); expect(app.root.textContent).toContain(fact.source); expect(app.service.save).not.toHaveBeenCalled(); app.view.dispose();
  });
  it('gives an owned Refresh one polite result without replaying it on redraw', async () => {
    const app = setup();
    try {
      await flush();
      const active = () => [...app.root.querySelectorAll('[role="status"]')].map(node => node.textContent).filter(Boolean);
      const refresh = app.control<HTMLButtonElement>('refresh');
      refresh.focus(); refresh.click(); await flush();
      const visible = app.root.querySelector('[data-material-source-feedback]')?.textContent;
      expect(visible).toContain('Saved drafts');
      expect(active()).toEqual([visible]);
      setLanguage(app); await flush();
      expect(active()).toEqual([]);
    } finally { app.view.dispose(); }
  });
  it('uses a deliberately chosen narrative and a different synthetic occupation without a preset', async () => {
    const app = setup(); const warehouse: Fact = { ...fact, id: id(10), revision: id(11), contribution: 'Organised inventory for a team.', source: 'Other synthetic notes' };
    const story = { fileVersionId: id(12), filename: 'story.txt', format: 'text' as const, interpretation: 'narrative' as const, contentDigest: '1'.repeat(64), byteLength: 23, parentVersionId: null };
    vi.mocked(app.service.facts).mockResolvedValue({ outcome: 'available', value: [warehouse] });
    vi.mocked(app.service.documents).mockResolvedValue({ outcome: 'available', value: { documents: [story], nextBefore: null } });
    vi.mocked(app.service.narrative).mockResolvedValue({ outcome: 'available', value: { fileVersionId: story.fileVersionId, contentDigest: story.contentDigest, offset: 0, text: 'I value organised work.', nextOffset: null } });
    vi.mocked(app.service.review).mockImplementation(async input => ({ outcome: 'available', value: value(input, [warehouse]) }));
    app.view.unmount(); app.view.mount(app.root); await flush(); setLanguage(app);
    app.control<HTMLInputElement>(`fact-${warehouse.id}`).click(); app.control<HTMLButtonElement>(`narrative-${story.fileVersionId}`).click(); await flush();
    app.control<HTMLButtonElement>('review').click(); await flush();
    expect(app.root.textContent).toContain('I value organised work.'); expect(app.root.textContent).toContain(warehouse.contribution);
    expect(app.service.review).toHaveBeenCalledWith(expect.objectContaining({ narrative: { fileVersionId: story.fileVersionId, contentDigest: story.contentDigest, excerpt: 'I value organised work.' } }));
    app.view.dispose();
  });
});

describe('choosing a passage for the current preparation', () => {
  const story = { fileVersionId: id(37), filename: 'experience.md', format: 'text' as const,
    interpretation: 'narrative' as const, contentDigest: '4'.repeat(64), byteLength: 3000, parentVersionId: null };
  const page = '🧭 Café\nMaintained stock.\nCafé\nMaintained stock.\nLast detail.';
  async function loadStory() {
    const app = setup();
    vi.mocked(app.service.documents).mockResolvedValue({ outcome: 'available', value: { documents: [story], nextBefore: null } });
    vi.mocked(app.service.narrative).mockImplementation(async (fileVersionId, contentDigest, offset) =>
      ({ outcome: 'available', value: { fileVersionId, contentDigest, offset, text: offset ? page : 'a'.repeat(2400),
        nextOffset: offset ? null : 2400 } }));
    app.view.unmount(); app.view.mount(app.root); await flush();
    setLanguage(app);
    app.control<HTMLInputElement>(`fact-${fact.id}`).click();
    app.control<HTMLButtonElement>(`narrative-${story.fileVersionId}`).click(); await flush();
    app.control<HTMLButtonElement>('next-narrative').click(); await flush();
    const area = () => app.control<HTMLTextAreaElement>('excerpt');
    const press = (key: string) => {
      const button = app.control<HTMLButtonElement>(key);
      expect(button).toBeTruthy();
      button.focus(); button.click();
    };
    return { ...app, area, press };
  }

  it.each(['letter', 'cv'] as const)('uses the second occurrence in the %s without changing historical request fields', async kind => {
    const app = await loadStory();
    try {
      const type = app.control<HTMLSelectElement>('kind');
      type.value = kind; type.dispatchEvent(new Event('change'));
      const original = app.area();
      expect(original.value).toBe(page);
      const start = page.lastIndexOf('Café'), words = 'Café\nMaintained stock.';
      original.focus(); original.setSelectionRange(start, start + words.length, 'backward');
      original.dispatchEvent(new Event('select'));
      expect(app.area()).toBe(original);
      app.press('use-narrative-selection');
      expect(app.area().value).toBe(words);
      expect(document.activeElement).toBe(app.area());
      const first = 2401 + [...page.slice(0, start)].length;
      expect(app.root.textContent).toContain(`Characters ${first}–${first + [...words].length - 1}`);
      expect(app.service.review).not.toHaveBeenCalled();
      expect(app.service.save).not.toHaveBeenCalled();
      app.area().setSelectionRange(5, 15);
      app.press('use-narrative-selection');
      expect(app.area().value).toBe('Maintained');
      expect(app.root.textContent).toContain(`Characters ${first + 5}–${first + 14}`);
      expect(app.service.narrative).toHaveBeenCalledTimes(2);
      app.press('review'); await flush();
      const request = vi.mocked(app.service.review).mock.calls[0][0];
      expect(request).toMatchObject({ kind, language: 'en', facts: [{ id: fact.id, revision: fact.revision }] });
      expect(request.narrative).toStrictEqual({ fileVersionId: story.fileVersionId, contentDigest: story.contentDigest, excerpt: 'Maintained' });
      expect(app.service.save).not.toHaveBeenCalled();
    } finally { app.view.dispose(); }
  });

  it('keeps invalid boundaries out and lets the person explicitly restore the complete original part', async () => {
    const app = await loadStory();
    try {
      for (const [start, end] of [[0, 0], [1, 5], [2, 3]]) {
        const original = app.area();
        original.focus(); original.setSelectionRange(start, end);
        app.press('use-narrative-selection');
        expect(app.area()).toBe(original);
        expect(original.value).toBe(page);
        expect(app.root.textContent).toContain('Select');
      }
      const stale = app.control<HTMLButtonElement>('use-narrative-selection');
      app.area().setSelectionRange(0, 7); app.press('use-narrative-selection');
      expect(app.area().value).toBe('🧭 Café');
      app.press('restore-narrative-part');
      expect(app.area().value).toBe(page);
      expect(document.activeElement).toBe(app.area());
      expect(app.service.narrative).toHaveBeenCalledTimes(2);
      stale.click();
      expect(app.area().value).toBe(page);
      expect(app.service.review).not.toHaveBeenCalled();
    } finally { app.view.dispose(); }
  });

  it('does not recover an occurrence from retyped text or a superseded editor', async () => {
    const app = await loadStory();
    try {
      app.area().setSelectionRange(3, 7); app.press('use-narrative-selection');
      for (const words of ['Caf', 'Café']) {
        const area = app.area(); area.focus(); area.value = words; area.dispatchEvent(new Event('input'));
        expect(app.root.textContent).not.toMatch(/Characters \d+–/);
      }
      const restore = app.control<HTMLButtonElement>('restore-narrative-part');
      expect(restore).toBeTruthy();
      expect(app.control<HTMLButtonElement>('use-narrative-selection')?.getAttribute('aria-disabled') ?? 'true').toBe('true');
      app.press('restore-narrative-part');
      const area = app.area(); area.focus(); area.setSelectionRange(3, 7);
      area.dispatchEvent(new Event('compositionstart'));
      app.press('use-narrative-selection');
      expect(app.area().value).toBe(page);
      area.dispatchEvent(new Event('compositionend'));
      const retired = app.control<HTMLButtonElement>('use-narrative-selection');
      app.view.unmount(); retired.click(); restore.click();
      expect(app.service.review).not.toHaveBeenCalled();
      expect(app.service.save).not.toHaveBeenCalled();
    } finally { app.view.dispose(); }
  });

  it('clears the original location when typing or pasting the same words over a selected passage', async () => {
    const app = await loadStory();
    try {
      app.area().setSelectionRange(3, 7); app.press('use-narrative-selection');
      expect(app.root.textContent).toContain('Characters 2403–2406');
      const area = app.area();
      area.select();
      area.dispatchEvent(new InputEvent('input', { inputType: 'insertFromPaste', data: 'Café' }));
      expect(app.area().value).toBe('Café');
      expect(app.root.textContent).not.toContain('Characters 2403–2406');
      expect(app.control('use-narrative-selection')).toBeNull();
      app.press('restore-narrative-part');
      expect(app.area().value).toBe(page);
      expect(app.service.review).not.toHaveBeenCalled();
    } finally { app.view.dispose(); }
  });

  it('announces the choice once, then restores the selected range on the full part for adjustment', async () => {
    const app = await loadStory();
    try {
      const first = page.lastIndexOf('Café');
      app.area().focus(); app.area().setSelectionRange(first, first + 4);
      app.press('use-narrative-selection');
      const status = () => [...app.root.querySelectorAll('[role=status]')].map(node => node.textContent).filter(Boolean);
      expect(status()).toEqual(['Selected text included.']);
      app.press('restore-narrative-part');
      expect(status()).toEqual(['Full part restored.']);
      expect(app.area().selectionStart).toBe(first);
      expect(app.area().selectionEnd).toBe(first + 4);
      expect(app.area().value.slice(first, first + 4)).toBe('Café');
      expect(app.service.review).not.toHaveBeenCalled();
    } finally { app.view.dispose(); }
  });

  it('keeps the previous selection when a source read fails and blocks changes while it is outstanding', async () => {
    const app = await loadStory();
    try {
      app.area().setSelectionRange(3, 7); app.press('use-narrative-selection');
      type Part = Awaited<ReturnType<MaterialService['narrative']>>;
      let finish!: (value: Part) => void;
      vi.mocked(app.service.narrative).mockReturnValueOnce(new Promise<Part>(resolve => { finish = resolve; }));
      app.press('previous-narrative');
      app.control<HTMLButtonElement>('restore-narrative-part').click();
      expect(app.area().value).toBe('Café');
      finish({ outcome: 'unavailable' }); await flush();
      expect(app.area().value).toBe('Café');
      expect(app.root.textContent).toContain('Characters 2403–2406');
      expect(app.service.review).not.toHaveBeenCalled();
    } finally { app.view.dispose(); }
  });
});

describe('document review history from the goal detail', () => {
  it('reopens recorded facts without current sources or adoption and returns focus to the goal', async () => {
    const { mountApp } = await import('./main');
    const goal = { id: context.selection.goalId, title: 'Find work', aim: null, createdAt: fact.confirmedAt };
    const adapter: import('./local-goals').GoalAdapter = {
      today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
      create: vi.fn(), listSavedGoals: vi.fn(),
    };
    const input: MaterialRequest = { ...context, kind: 'letter', language: 'en', facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null };
    const historical = value(input);
    const call = vi.fn<import('./local-goals').Invoke>().mockImplementation(async (command, args) => {
      if (command !== 'list_campaign_materials') throw Error('current sources unavailable');
      const filter = args?.input as { goalId: string; before: string | null; originalLetter?: MaterialReview['operation'] };
      expect(filter.goalId).toBe(goal.id);
      if (filter.originalLetter) expect(filter.originalLetter).toEqual(operation);
      return { reviews: [historical], nextBefore: null };
    });
    for (let launch = 0; launch < 2; launch++) {
      const root = document.createElement('main'); document.body.append(root);
      const shell = mountApp(root, { adapter, careerDocumentsInvoke: call, entrance: false }); await flush();
      const action = (name: string) => root.querySelector<HTMLButtonElement>(`[data-action="${name}"]`)!;
      action('open-recent').click(); await flush();
      action('open-material-history').click(); await flush();
      const find = (label: string) => [...root.querySelectorAll<HTMLButtonElement>('button')].find(item => item.textContent?.includes(label))!;
      if (launch === 0) {
        const reference = `Review ID ${operation.operationId}`;
        const choices = [...root.querySelectorAll<HTMLButtonElement>('.document-history > ul > li > button')]
          .filter(button => button.parentElement!.textContent?.includes(reference));
        expect(choices).toHaveLength(1);
        choices[0].click();
      } else {
        const form = root.querySelector<HTMLFormElement>('section form')!;
        form.querySelector('input')!.value = operation.operationId;
        form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
      }
      await flush();
      expect(root.textContent).toContain(fact.contribution);
      expect(root.textContent).toContain(fact.source);
      expect(root.textContent).toContain(fact.revision);
      expect(root.textContent).not.toContain('Save this document');
      find('Back to goal').click(); await flush();
      expect(document.activeElement).toBe(action('open-material-history'));
      shell.dispose(); root.remove();
    }
    expect(call.mock.calls).toEqual(Array.from({ length: 2 }, () => [
      ['list_campaign_materials', { input: { goalId: goal.id, before: null, view: 'document_history' } }],
      ['list_campaign_materials', { input: { goalId: goal.id, before: null, originalLetter: operation } }],
    ]).flat());
  });
});

describe('delayed CV entry keeps later local interaction', () => {
  async function prepare(entry: 'open' | 'takeover', checkDraftEntry?: () => Promise<boolean>) {
    const draft = draftFixture();
    let complete!: (result?: Result<DraftView>) => void;
    const pending = new Promise<Result<DraftView>>(resolve => {
      complete = (result = { ok: true, value: draft }) => resolve(result);
    });
    const read = vi.fn<CvDraftService['read']>().mockImplementation((_scope, draftId) =>
      draftId ? pending : Promise.resolve({ ok: true, value: entry === 'open' ? draft : null }));
    const takeover = vi.fn<CvDraftService['takeover']>(() => pending);
    const app = setup(draftContext, { cvDrafts: { ...draftService(read), takeover }, checkDraftEntry });
    vi.mocked(app.service.facts).mockResolvedValue({ outcome: 'available', value: draft.review.draft.facts });
    vi.mocked(app.service.list).mockResolvedValue({ outcome: 'available', value: { reviews: [draft.review], nextBefore: null } });
    vi.mocked(app.service.present).mockResolvedValue({ outcome: 'available', value: draft.review });
    app.view.unmount(); app.view.mount(app.root); await flush();
    app.control<HTMLButtonElement>(`open-${draft.root.operationId}`).click(); await flush();
    return { app, draft, read, takeover, complete, initiator: app.control<HTMLButtonElement>(entry === 'open' ? 'open-cv-draft' : 'take-over-cv') };
  }

  it.each([
    ['open', 'available', 'still owned'], ['takeover', 'available', 'still owned'],
    ['open', 'unavailable', 'still owned'], ['takeover', 'unavailable', 'still owned'],
    ['open', 'stale Panta', 'still owned'], ['takeover', 'stale Panta', 'still owned'],
    ['open', 'available', 'later scroll'], ['takeover', 'available', 'later scroll'],
    ['open', 'unavailable', 'later scroll'], ['takeover', 'unavailable', 'later scroll'],
    ['open', 'stale Panta', 'later scroll'], ['takeover', 'stale Panta', 'later scroll'],
  ] as const)('settles delayed CV %s when %s and %s', async (entry, outcome, intent) => {
    const checkDraftEntry = vi.fn(async () => outcome !== 'stale Panta');
    const { app, draft, read, takeover, complete, initiator } = await prepare(entry, checkDraftEntry);
    const doc = app.root.ownerDocument, scroll = doc.scrollingElement ?? doc.documentElement;
    const initialTop = scroll.scrollTop;
    const refusal = outcome === 'stale Panta' ? 'This saved Panta vacancy has changed or cannot be checked.'
      : 'The CV draft could not be opened.';
    try {
      initiator.focus(); initiator.click();
      expect(initiator.getAttribute('aria-disabled')).toBe('true');
      if (intent === 'later scroll') scroll.scrollTop = initialTop + 211;
      if (outcome === 'unavailable') complete({ ok: false, reason: 'unavailable' });
      else complete();
      await flush();

      const heading = app.root.querySelector('h1');
      if (intent === 'later scroll') {
        expect(heading?.textContent).toBe('Prepare a document');
        expect(doc.activeElement).toBe(initiator);
        expect(scroll.scrollTop).toBe(initialTop + 211);
        const status = doc.getElementById(initiator.getAttribute('aria-describedby')!);
        expect(initiator.nextElementSibling).toBe(status);
        if (outcome === 'available') {
          expect(status?.textContent).toContain('The saved CV draft is ready');
          read.mockResolvedValueOnce({ ok: true, value: draft });
          const reopen = app.control<HTMLButtonElement>('open-cv-draft');
          expect(reopen.getAttribute('aria-disabled')).not.toBe('true');
          expect(reopen.getAttribute('aria-describedby')).toBe(status?.id);
          if (entry === 'takeover') expect(status?.nextElementSibling).toBe(reopen);
          reopen.focus(); reopen.click(); await flush();
          expect(doc.activeElement).toBe(app.root.querySelector('[data-cv-focus="heading"]'));
          expect(read).toHaveBeenLastCalledWith(draftContext, draft.binding.draftId);
        } else {
          expect(initiator.getAttribute('aria-disabled')).not.toBe('true');
          expect(status?.textContent).toContain(refusal);
        }
      } else if (outcome === 'available') {
        expect(heading?.textContent).toBe('Campaign CV draft');
        expect(doc.activeElement).toBe(heading);
      } else {
        expect(heading?.textContent).toBe('Prepare a document');
        expect(app.root.textContent).toContain(refusal);
      }
      if (entry === 'takeover') expect(takeover).toHaveBeenCalledExactlyOnceWith(draftContext, draft.root);
      if (outcome === 'stale Panta') expect(checkDraftEntry).toHaveBeenCalledOnce();
      expect(app.service.save).not.toHaveBeenCalled();
    } finally {
      scroll.scrollTop = initialTop;
      app.view.dispose();
    }
  });

  it('leaves superseded Panta entry feedback out of the later source form', async () => {
    const { app, complete, initiator } = await prepare('open', async () => false);
    try {
      initiator.focus(); initiator.click();
      const language = app.control<HTMLInputElement>('language');
      language.focus();
      language.value = 'fr-CH';
      language.dispatchEvent(new Event('input'));
      complete(); await flush();
      expect(document.activeElement).toBe(app.control<HTMLInputElement>('language'));
      expect(app.control<HTMLInputElement>('language').value).toBe('fr-CH');
      expect(app.root.textContent).not.toContain('This saved Panta vacancy has changed');
      expect(app.root.querySelector('#campaign-saved-cv-entry-feedback')).toBeNull();
    } finally { app.view.dispose(); }
  });

  it.each(['open', 'takeover'] as const)('keeps a later text range when the delayed %s settles', async entry => {
    const { app, draft, read, complete, initiator } = await prepare(entry);
    const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    try {
      initiator.click();
      const paragraph = [...app.root.querySelectorAll('p')].find(p => p.textContent?.includes('Check the wording and sources'))!;
      expect(paragraph.isConnected).toBe(true);
      paragraph.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
      const selected = document.createRange(); selected.selectNodeContents(paragraph);
      const range = document.getSelection()!;
      range.removeAllRanges(); range.addRange(selected);
      paragraph.dispatchEvent(new MouseEvent('pointerup', { bubbles: true }));
      const text = range.toString();
      expect(text).toContain('Check the wording');
      complete(); await flush();
      expect([app.root.querySelector('h1')?.textContent, paragraph.isConnected, range.toString()]).toEqual(['Prepare a document', true, text]);
      expect(app.root.querySelector('#campaign-saved-cv-entry-feedback')).toBeNull();
      const open = app.control<HTMLButtonElement>('open-cv-draft');
      open.focus(); open.click(); await flush();
      expect(document.activeElement).toBe(app.root.querySelector('[data-cv-focus="heading"]'));
      expect(read).toHaveBeenLastCalledWith(draftContext, draft.binding.draftId);
    } finally { hasFocus.mockRestore(); app.view.dispose(); }
  });

  it.each(['open', 'takeover'] as const)('keeps the active text anchor before a range forms during %s', async entry => {
    const { app, draft, read, complete, initiator } = await prepare(entry);
    const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const selection = document.getSelection()!;
    try {
      initiator.focus(); initiator.click();
      const paragraph = [...app.root.querySelectorAll('p')].find(p => p.textContent?.includes('Check the wording and sources'))!;
      paragraph.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 0, buttons: 1 }));
      const anchor = document.createRange();
      anchor.selectNodeContents(paragraph); anchor.collapse(true);
      selection.removeAllRanges(); selection.addRange(anchor);
      expect(selection.isCollapsed).toBe(true);
      expect(document.activeElement).toBe(initiator);
      complete(); await flush();
      expect(paragraph.isConnected).toBe(true);
      expect(selection.anchorNode).toBe(paragraph);
      anchor.selectNodeContents(paragraph);
      selection.removeAllRanges(); selection.addRange(anchor);
      paragraph.dispatchEvent(new MouseEvent('pointerup', { bubbles: true }));
      expect(selection.toString()).toContain('Check the wording');
      const open = app.control<HTMLButtonElement>('open-cv-draft');
      open.focus(); open.click(); await flush();
      expect(document.activeElement).toBe(app.root.querySelector('[data-cv-focus="heading"]'));
      expect(read).toHaveBeenLastCalledWith(draftContext, draft.binding.draftId);
    } finally { selection.removeAllRanges(); hasFocus.mockRestore(); app.view.dispose(); }
  });

  it.each((['open', 'takeover'] as const).flatMap(entry =>
    (['moves', 'stays still', 'moves then cancels', 'moves while another pointer releases'] as const)
      .map(gesture => ({ entry, gesture })),
  ))('resolves $entry when an already pressed pointer $gesture', async ({ entry, gesture }) => {
    const { app, draft, complete, initiator, read } = await prepare(entry);
    const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const selection = document.getSelection()!;
    const pointer = (target: EventTarget, name: string, id: number, buttons: number) => {
      const event = new MouseEvent(name, { bubbles: true, button: name === 'pointermove' ? -1 : 0, buttons });
      Object.defineProperty(event, 'pointerId', { value: id });
      target.dispatchEvent(event);
    };
    try {
      const paragraph = [...app.root.querySelectorAll('p')].find(p => p.textContent?.includes('Check the wording and sources'))!;
      initiator.focus();
      pointer(paragraph, 'pointerdown', 5, 1);
      const anchor = document.createRange();
      anchor.selectNodeContents(paragraph); anchor.collapse(true);
      selection.removeAllRanges(); selection.addRange(anchor);
      initiator.click();
      if (gesture !== 'stays still') pointer(paragraph, 'pointermove', 5, 1);
      if (gesture === 'moves then cancels') pointer(document, 'pointercancel', 5, 0);
      if (gesture === 'moves while another pointer releases') pointer(document, 'pointerup', 19, 0);
      expect(selection.isCollapsed).toBe(true);
      complete(); await flush();
      if (gesture === 'stays still' || gesture === 'moves then cancels') {
        expect(app.root.querySelector('h1')?.textContent).toBe('Campaign CV draft');
      } else {
        expect(paragraph.isConnected).toBe(true);
        expect(selection.anchorNode).toBe(paragraph);
        pointer(document, 'pointerup', 5, 0);
        const open = app.control<HTMLButtonElement>('open-cv-draft');
        open.focus(); open.click(); await flush();
        expect(read).toHaveBeenLastCalledWith(draftContext, draft.binding.draftId);
        expect(app.root.querySelector('h1')?.textContent).toBe('Campaign CV draft');
      }
    } finally { selection.removeAllRanges(); hasFocus.mockRestore(); app.view.dispose(); }
  });

  it.each(['open', 'takeover'] as const)('keeps the existing panel when a shell control gains focus during %s', async entry => {
    const { app, draft, read, complete, initiator } = await prepare(entry);
    const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    try {
      initiator.focus(); initiator.click();
      const shell = document.createElement('button'); shell.textContent = 'Shell Settings'; document.body.append(shell); shell.focus();
      expect(document.activeElement).toBe(shell);
      complete(); await flush();
      expect(document.activeElement).toBe(shell);
      expect(app.root.querySelector('h1')?.textContent).toBe('Prepare a document');
      const open = app.control<HTMLButtonElement>('open-cv-draft');
      open.focus(); open.click(); await flush();
      expect(document.activeElement).toBe(app.root.querySelector('[data-cv-focus="heading"]'));
      expect(read).toHaveBeenLastCalledWith(draftContext, draft.binding.draftId);
    } finally { hasFocus.mockRestore(); app.view.dispose(); }
  });

  it('holds the focused generic Save after its exact review becomes owned by the delayed CV takeover', async () => {
    const { app, draft, complete, initiator } = await prepare('takeover');
    const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    try {
      vi.mocked(app.service.save).mockResolvedValue({ outcome: 'draft_owned' });
      initiator.focus(); initiator.click();
      const oldSave = app.control<HTMLButtonElement>('save'); oldSave.focus();
      complete(); await flush();
      expect(app.control<HTMLButtonElement>('save')).toBe(oldSave);
      expect(document.activeElement).toBe(oldSave);
      expect(app.control<HTMLButtonElement>('open-cv-draft')?.getAttribute('aria-disabled')).not.toBe('true');
      expect(oldSave.getAttribute('aria-disabled')).toBe('true');
      oldSave.click(); await flush();
      oldSave.removeAttribute('aria-disabled');
      oldSave.click(); await flush();
      expect(app.service.save).not.toHaveBeenCalled();
      expect(app.root.textContent).toContain(draft.root.operationId);
    } finally { hasFocus.mockRestore(); app.view.dispose(); }
  });
});

describe('Locate a confirmed material in the current packet', () => {
  const documentFile = { ...saved, duplicateOf: null };
  type Locate = NonNullable<Parameters<typeof createCampaignReviewedMaterial>[0]['onLocateSavedFile']>;
  beforeEach(() => { vi.spyOn(document, 'hasFocus').mockReturnValue(true); });
  afterEach(() => {
    document.getSelection()?.removeAllRanges();
    vi.restoreAllMocks();
  });

  async function prepare(onLocateSavedFile: Locate, kind: 'letter' | 'cv' = 'letter') {
    const cvReceipts = new SavedCvReceipts(context.selection.goalId, vi.fn());
    const app = setup(context, { onLocateSavedFile, cvReceipts });
    await flush();
    if (kind === 'cv') {
      const field = app.control<HTMLSelectElement>('kind');
      field.value = kind;
      field.dispatchEvent(new Event('change'));
    }
    setLanguage(app);
    app.control(`fact-${fact.id}`).click();
    app.control('review').click();
    await flush();
    expect(app.control('locate-file')).toBeNull();
    return { ...app, cvReceipts };
  }

  it('passes the original CV only while its live receipt remains selectable', async () => {
    const locate = vi.fn<Locate>(async () => false);
    const app = await prepare(locate, 'cv');
    const file = { ...documentFile, filename: 'CV variant.docx' };
    vi.mocked(app.service.save).mockResolvedValueOnce({ outcome: 'available', value: { operation, document: file } });
    app.control('save').click(); await flush();
    const action = app.control('locate-file');
    expect(action.textContent).toBe('Find this file in my packet');
    action.focus(); action.click(); await flush();
    expect(locate).toHaveBeenCalledWith({ context, operation, kind: 'cv', document: file }, expect.any(Function));
    expect(document.activeElement).toBe(action);
    expect(app.root.textContent).toContain('Could not return to the packet');
    app.cvReceipts.hold(operation.operationId);
    action.click();
    expect(locate).toHaveBeenCalledOnce();
    app.view.dispose();
  });

  it('does not navigate from an unresolved CV inspection or a cancelled locate click', async () => {
    const locate = vi.fn<Locate>(async () => false);
    const app = await prepare(locate, 'cv');
    vi.mocked(app.service.save).mockResolvedValueOnce({ outcome: 'available',
      value: { operation, document: { ...documentFile, filename: 'CV variant.docx' } } });
    app.control('save').click(); await flush();
    const action = app.control('locate-file');
    action.focus();
    const click = new MouseEvent('click', { bubbles: true, cancelable: true });
    click.preventDefault();
    action.dispatchEvent(click);
    const inspect = app.control('inspect-file');
    inspect.focus(); inspect.click(); action.click();
    await flush();
    inspect.click(); action.click();
    expect(locate).not.toHaveBeenCalled();
    app.view.dispose();
  });

  it.each(['save', 'check'])('uses a matching letter %s without requiring a second custody field', async mode => {
    let owned = false;
    const locate = vi.fn<Locate>(async (_file, current) => {
      owned = current();
      throw new Error('private');
    });
    const app = await prepare(locate);
    vi.mocked(app.service.save).mockResolvedValueOnce(mode === 'save'
      ? { outcome: 'available', value: { operation, document: documentFile } } : { outcome: 'unavailable' });
    app.control('save').click(); await flush();
    if (mode === 'check') {
      expect(app.control('locate-file')).toBeNull();
      vi.mocked(app.service.check).mockResolvedValueOnce({ outcome: 'saved', operation, document: documentFile });
      app.control('check').click(); await flush();
    }
    const action = app.control('locate-file');
    action.focus(); action.click(); await flush();
    expect(locate).toHaveBeenCalledWith({ context, operation, kind: 'letter', document: documentFile }, expect.any(Function));
    expect(app.root.textContent).toContain('Could not return to the packet');
    expect(owned).toBe(true);
    expect(app.root.textContent).not.toContain('private');
    expect(app.service.save).toHaveBeenCalledOnce();
    app.view.dispose();
    action.click();
    expect(locate).toHaveBeenCalledOnce();
  });

  it.each(['verified', 'catalogue', 'held', 'changed'])('requires verified current original letter proof on reopen (%s)', async mode => {
    const row: MaterialReview = { ...value({ ...context, kind: 'letter', language: 'en', narrative: null,
      facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }] }), state: 'saved', document: documentFile };
    const original: MaterialReview = { ...row, ...(mode === 'catalogue' ? {} : { letterFileCustody: { status: 'verified' as const } }),
      document: mode === 'changed' ? { ...documentFile, fileVersionId: id(99) } : documentFile };
    const locate = vi.fn<Locate>(async () => false);
    const app = setup(context, { onLocateSavedFile: locate,
      readLetter: async () => ({ status: mode === 'held' ? 'held' : 'editable', original }) });
    vi.mocked(app.service.list).mockResolvedValue({ outcome: 'available', value: { reviews: [row], nextBefore: null } });
    app.view.unmount(); app.view.mount(app.root); await flush();
    app.control(`open-${operation.operationId}`).click(); await flush();
    const action = app.control('locate-file');
    if (mode === 'verified') {
      action.focus(); action.click(); await flush();
      expect(locate).toHaveBeenCalledWith({ context, operation, kind: 'letter', document: documentFile }, expect.any(Function));
    } else expect(action).toBeNull();
    app.view.dispose();
  });

  it.each(['focus', 'selection', 'wheel', 'copy', 'departure'])('retires a single pending return on later %s', async mode => {
    let finish!: () => void;
    const locate = vi.fn<Locate>(() => new Promise(resolve => { finish = () => resolve(false); }));
    const app = await prepare(locate);
    vi.mocked(app.service.save).mockResolvedValueOnce({ outcome: 'available', value: { operation, document: documentFile } });
    app.control('save').click(); await flush();
    const action = app.control('locate-file');
    action.focus(); action.click(); action.click();
    expect(locate).toHaveBeenCalledOnce();
    const current = locate.mock.calls[0][1];
    expect(current()).toBe(true);
    if (mode === 'focus') app.control('back').focus();
    if (mode === 'selection') document.getSelection()!.selectAllChildren(app.root.querySelector('[data-material-original-file]')!);
    if (mode === 'wheel' || mode === 'copy') action.dispatchEvent(new Event(mode, { bubbles: true }));
    if (mode === 'departure') app.view.unmount();
    expect(current()).toBe(false);
    finish(); await flush();
    expect(app.root.textContent).not.toContain('Could not return to the packet');
    if (mode === 'focus') expect(document.activeElement).toBe(app.control('back'));
    if (mode === 'selection') expect(document.getSelection()?.toString()).toContain(saved.fileVersionId);
    app.view.dispose();
  });
});

describe('deliberate local Campaign letter preparation', () => {
  const title = 'Synthetic opportunity';
  const intent = { version: 'v1', expected: 'a'.repeat(64) };
  const direction = { state: 'verified_empty' };
  const expected = { intent, direction };
  function localValue(input: MaterialRequest) {
    return { ...value(input), localLetter: { direction, letter: {
      version: 'v1', language: input.language, style: 'regular', applicability: 'verified_empty', role: title,
      passages: [{ slot: 'application', segments: [{ kind: 'generated', text: 'Vi sottopongo la mia candidatura.' }] },
        { slot: 'evidence', segments: [{ kind: 'generated', text: 'Vi propongo questo contributo:' },
          { kind: 'fact', id: fact.id, revision: fact.revision, factKind: fact.kind, source: fact.source, text: fact.contribution }] }],
    } } };
  }
  function finishedLocalValue(input: MaterialRequest, sourceFacts = [fact]) {
    const french = input.language === 'fr-CH';
    const greeting = french ? 'Madame, Monsieur,' : 'Gentili Signore e Signori,';
    const application = french ? 'Je présente ma candidature.' : 'Presento la mia candidatura.';
    const closing = french ? 'Veuillez agréer mes salutations distinguées.' : 'Porgo cordiali saluti.';
    const selected = value(input, sourceFacts);
    return { ...selected, localLetter: { direction, letter: {
      version: 'v2', language: input.language, style: 'regular', applicability: 'verified_empty', role: title,
      passages: [{ slot: 'application', segments: [{ kind: 'generated', text: greeting }, { kind: 'generated', text: application }] },
        { slot: 'evidence', segments: [...selected.draft.facts.flatMap((source, i) => [
          { kind: 'generated', text: `Evidence ${i + 1}` },
          { kind: 'fact', id: source.id, revision: source.revision, factKind: source.kind, source: source.source, text: source.contribution },
        ]), ...(input.narrative ? [{ kind: 'generated', text: 'Selected passage:' },
          { kind: 'narrative', fileVersionId: input.narrative.fileVersionId, contentDigest: input.narrative.contentDigest, text: input.narrative.excerpt }] : []),
        { kind: 'generated', text: closing }] }],
    } } };
  }
  async function localSetup(scope = context, writerVersion: 'v1' | 'v2' = 'v1') {
    const preferences = writingPreferenceFixture();
    const app = setup(scope, { writingPreferences: preferences.adapter, onWritingCareerProfile: vi.fn(), readLetter: vi.fn(async () => null) });
    const check = vi.fn(async (_input: MaterialRequest) => ({ outcome: 'available', value: { ...expected, intent: { ...intent, version: writerVersion } } }));
    const prepare = vi.fn(async (input: MaterialRequest, _intent: unknown) => ({ outcome: 'available', value: writerVersion === 'v1' ? localValue(input) : finishedLocalValue(input) }));
    const recover = vi.fn(async (input: MaterialRequest, _intent: unknown): Promise<unknown> => ({ status: 'found', review: writerVersion === 'v1' ? localValue(input) : finishedLocalValue(input) }));
    Object.assign(app.service, { checkLocalLetter: check, prepareLocalLetter: prepare, recoverLocalLetter: recover });
    await flush();
    const field = app.control<HTMLInputElement>('language'); field.value = 'it'; field.dispatchEvent(new Event('input'));
    app.control<HTMLInputElement>('fact-'+fact.id).click();
    await flush();
    return { ...app, check, prepare, recover };
  }
  it('checks one exact operation before composing, shows generated and literal evidence once and keeps source-only review separately', async () => {
    const app = await localSetup();
    try {
      expect(app.control('review').textContent).toBe('Review draft text');
      app.control('check-local-letter').click(); await flush();
      expect(app.prepare).not.toHaveBeenCalled(); expect(app.service.review).not.toHaveBeenCalled();
      const request = app.check.mock.calls[0][0];
      expect(request).toMatchObject({ ...context, operationId: operation.operationId, kind: 'letter', language: 'it',
        facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }] });
      expect(app.root.textContent).toContain('No saved writing direction');
      app.control('prepare-local-letter').click(); await flush();
      expect(app.prepare).toHaveBeenCalledTimes(1); expect(app.prepare).toHaveBeenCalledWith(request, intent);
      const review = app.root.querySelector('[data-material-focus="review-heading"]')?.parentElement;
      expect(review?.textContent).toContain('Vi sottopongo la mia candidatura.');
      expect(review?.textContent).toContain('Local composition');
      expect(review?.textContent?.split(fact.contribution)).toHaveLength(2);
      expect(app.control('save')).toBeTruthy();
      expect(app.control('edit-letter')).toBeTruthy();
      expect(app.service.save).not.toHaveBeenCalled(); expect(app.service.review).not.toHaveBeenCalled();
    } finally { app.view.dispose(); }
  });

  it.each(['check', 'prepare'] as const)('says at %s that a letter is too long with the contact details and keeps the choices', async step => {
    const app = await localSetup();
    try {
      app[step].mockResolvedValueOnce({ outcome: 'too_long' } as never);
      app.control('check-local-letter').click(); await flush();
      if (step === 'prepare') { app.control('prepare-local-letter').click(); await flush(); }
      expect(app.root.textContent).toContain('This letter is too long with your contact details, so nothing was prepared.');
      expect(app.control('prepare-local-letter')).toBeNull();
      expect(app.control('retry-local-letter')).toBeNull();
      expect(app.control('check-review')).toBeNull();
      expect(app.control<HTMLInputElement>('fact-' + fact.id).checked).toBe(true);
      expect(app.control<HTMLButtonElement>('check-local-letter').disabled).toBe(false);
      app.control('check-local-letter').click(); await flush();
      expect(app.control('prepare-local-letter')).toBeTruthy();
    } finally { app.view.dispose(); }
  });

  it('uses the exact native V2 choice and shows all of the original letter in Word order', async () => {
    const app = await localSetup(context, 'v2');
    try {
      app.control('check-local-letter').click(); await flush();
      app.control('prepare-local-letter').click(); await flush();
      expect(app.prepare).toHaveBeenCalledExactlyOnceWith(app.check.mock.calls[0][0], { ...intent, version: 'v2' });
      expect([...app.root.querySelectorAll('.local-letter-passage')].map(node => node.textContent)).toEqual([
        'Gentili Signore e Signori,', 'Presento la mia candidatura.', 'Evidence 1', fact.contribution, 'Porgo cordiali saluti.',
      ]);
      expect(app.control('save')).toBeTruthy();
      expect(app.service.review).not.toHaveBeenCalled();
    } finally { app.view.dispose(); }
  });

  it.each(['v1', 'v2'] as const)('rejects a valid other-version original for a reviewed %s intent', async writerVersion => {
    const app = await localSetup(context, writerVersion);
    try {
      app.prepare.mockImplementationOnce(async input => ({ outcome: 'available', value: writerVersion === 'v1' ? finishedLocalValue(input) : localValue(input) }));
      app.control('check-local-letter').click(); await flush();
      app.control('prepare-local-letter').click(); await flush();
      expect(app.control('review-heading')).toBeNull();
      expect(app.root.querySelector('.local-letter-passage')).toBeNull();
      expect(app.control('check-review')).toBeTruthy();
      expect(app.service.review).not.toHaveBeenCalled();
      expect(app.service.save).not.toHaveBeenCalled();
    } finally { app.view.dispose(); }
  });

  it('refuses unknown native writer versions and cannot revive an earlier V2 direction check after a language change', async () => {
    const app = await localSetup(context, 'v2');
    try {
      app.check.mockResolvedValueOnce({ outcome: 'available', value: { ...expected, intent: { ...intent, version: 'v3' } } } as never);
      app.control('check-local-letter').click(); await flush();
      expect(app.control('prepare-local-letter')).toBeNull();
      let finish!: (reply: Awaited<ReturnType<typeof app.check>>) => void;
      app.check.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
      app.control('check-local-letter').click(); await flush();
      const field = app.control<HTMLInputElement>('language'); field.value = 'fr-CH'; field.dispatchEvent(new Event('input'));
      finish({ outcome: 'available', value: { ...expected, intent: { ...intent, version: 'v2' } } }); await flush();
      expect(app.control('prepare-local-letter')).toBeNull();
      expect(app.prepare).not.toHaveBeenCalled();
      app.control('check-local-letter').click(); await flush();
      app.control('prepare-local-letter').click(); await flush();
      expect(app.prepare.mock.calls[0][0].language).toBe('fr-CH');
      expect(app.root.querySelector('.local-letter-passage')?.textContent).toBe('Madame, Monsieur,');
    } finally { app.view.dispose(); }
  });

  it.each(['it', 'fr-CH'])('validates the complete V2 %s structure and rejects crossed sources, counts and versions', language => {
    const facts: Fact[] = [fact, { ...fact, id: id(89), revision: id(90), contribution: 'Second contribution.\n\nAnother exact line.' },
      { ...fact, id: id(91), revision: id(92), kind: 'project', contribution: 'A project contribution.' }];
    const narrative = { excerpt: 'Original narrative.\n\nSecond exact line.', fileVersionId: id(93), contentDigest: 'a'.repeat(64) };
    const original = finishedLocalValue({ ...context, operationId: operation.operationId, kind: 'letter', language,
      facts: facts.map(({ id, revision, contribution }) => ({ id, revision, wording: contribution })), narrative }, facts);
    const valid = (review: typeof original) => validLocalLetterProjection(review.localLetter, review as MaterialReview);
    expect(valid(original)).toBe(true);
    const corruptions: Array<(review: typeof original) => void> = [
      review => { review.localLetter.letter.version = 'v1'; },
      review => { review.localLetter.letter.version = 'unknown'; },
      review => { review.localLetter.letter.passages[0].slot = 'evidence'; },
      review => { review.localLetter.letter.passages[0].segments.shift(); },
      review => { review.localLetter.letter.passages[0].segments.push({ kind: 'generated', text: 'Extra words' }); },
      review => { review.localLetter.letter.passages[1].segments.pop(); },
      review => { review.localLetter.letter.passages[1].segments.push({ kind: 'generated', text: 'Extra closing' }); },
      review => { review.localLetter.letter.passages[1].segments.unshift({ kind: 'generated', text: 'Extra intro' }); },
      review => { const segments = review.localLetter.letter.passages[1].segments; [segments[1], segments[3]] = [segments[3], segments[1]]; },
      review => { const segments = review.localLetter.letter.passages[1].segments; segments[7].text = 'Changed narrative'; },
      review => { const segments = review.localLetter.letter.passages[1].segments; segments[segments.length - 1].text = '\n'.repeat(64) + 'Closing'; },
      review => { Object.assign(review.localLetter.letter.passages[0].segments[0], { source: 'Applicant' }); },
    ];
    for (const corrupt of corruptions) {
      const changed = structuredClone(original); corrupt(changed);
      expect(valid(changed)).toBe(false);
    }
  });

  it.each(['prepare', 'save', 'check'] as const)(
    'holds a late local %s across remount until the applicant deliberately checks the same operation', async step => {
      const app = await localSetup();
      try {
        let resume!: () => void;
        const waiting = new Promise<void>(resolve => { resume = resolve; });
        await flush();
        app.control('check-local-letter').click(); await flush();
        if (step === 'prepare') app.prepare.mockImplementationOnce(async input => {
          await waiting;
          return { outcome: 'available', value: localValue(input) };
        });
        app.control('prepare-local-letter').click(); await flush();
        expect(app.prepare).toHaveBeenCalledOnce();
        const original = app.prepare.mock.calls[0];
        if (step !== 'prepare') {
          if (step === 'save') {
            vi.mocked(app.service.save).mockImplementationOnce(async () => {
              await waiting;
              return { outcome: 'available', value: { operation, document: saved } };
            });
          } else {
            vi.mocked(app.service.save).mockResolvedValueOnce({ outcome: 'unavailable' });
            vi.mocked(app.service.check).mockImplementationOnce(async () => {
              await waiting;
              return { outcome: 'saved', operation, document: saved };
            });
          }
          app.control('save').click(); await flush();
          expect(app.service.save).toHaveBeenCalledExactlyOnceWith(operation);
          if (step === 'check') {
            app.control('check').click(); await flush();
            expect(app.service.check).toHaveBeenCalledExactlyOnceWith(operation);
          }
        }
        app.view.unmount();
        app.view.mount(app.root);
        resume(); await flush();
        expect(app.root.querySelector('.local-letter-passage')).toBeNull();
        expect(app.root.textContent).not.toContain('Vi sottopongo la mia candidatura.');
        expect(app.root.textContent).not.toContain('Document saved on this device.');
        expect(app.prepare).toHaveBeenCalledOnce();
        expect(app.service.save).toHaveBeenCalledTimes(step === 'prepare' ? 0 : 1);
        expect(app.service.check).toHaveBeenCalledTimes(step === 'check' ? 1 : 0);
        const recover = app.control<HTMLButtonElement>(step === 'prepare' ? 'check-review' : 'check');
        expect(recover.disabled).toBe(false);
        expect(recover.getAttribute('aria-disabled')).not.toBe('true');
        vi.mocked(app.service.check).mockResolvedValueOnce({ outcome: 'saved', operation, document: saved });
        recover.click(); await flush();
        if (step === 'prepare') {
          expect(app.prepare).toHaveBeenCalledTimes(1);
          expect(app.recover).toHaveBeenCalledExactlyOnceWith(...original);
          expect(app.control('save')).toBeNull();
          expect(app.service.save).not.toHaveBeenCalled();
        } else {
          expect(app.service.check).toHaveBeenLastCalledWith(operation);
          expect(app.service.save).toHaveBeenCalledTimes(1);
          expect(app.root.textContent).toContain('Document saved on this device.');
        }
        expect(app.root.textContent).toContain('Vi sottopongo la mia candidatura.');
      } finally { app.view.dispose(); }
    });

  it('says that Kareero cannot send an untouched personal letter where saving it is offered', async () => {
    const app = await localSetup();
    try {
      await flush();
      expect(app.root.textContent).not.toContain(personalLetterNotice);
      app.control('check-local-letter').click(); await flush();
      app.control('prepare-local-letter').click(); await flush();
      expect(app.control('save').textContent).toBe('Save this document');
      const notice = [...app.root.querySelectorAll('p')].filter(line => line.textContent === personalLetterNotice);
      expect(notice).toHaveLength(1);
      expect(notice[0].compareDocumentPosition(app.control('save')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    } finally { app.view.dispose(); }
  });

  function retainedLocalLetter() {
    const original = localValue({ ...context, operationId: operation.operationId, kind: 'letter', language: 'it',
      facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null }) as MaterialReview;
    return { ...original, state: 'saved' as const, document: { ...saved, duplicateOf: null } };
  }
  async function localHistory(readLetter: LetterRead, original: MaterialReview = retainedLocalLetter()) {
    const app = setup(context, { readLetter, writingPreferences: writingPreferenceFixture().adapter });
    vi.mocked(app.service.list).mockResolvedValue({ outcome: 'available', value: { reviews: [original], nextBefore: null } });
    app.view.unmount(); app.view.mount(app.root); await flush();
    const open = () => app.control<HTMLButtonElement>(`open-${original.operation.operationId}`);
    expect(open()).toBeTruthy();
    return { ...app, original, open };
  }
  function expectLocalWithheld(app: Awaited<ReturnType<typeof localHistory>>) {
    expect(app.root.querySelector('.local-letter-passage')).toBeNull();
    expect(app.root.textContent).not.toContain('Vi sottopongo la mia candidatura.');
    expect(app.root.textContent).not.toContain(fact.contribution + ' · Fact');
    expect(app.control('edit-letter')).toBeNull();
    expect(app.open().getAttribute('aria-disabled')).not.toBe('true');
    const feedback = app.open().parentElement?.querySelector('[data-letter-open-feedback]');
    expect(feedback?.textContent).toContain('could not be verified');
    expect(feedback?.textContent).toContain('fresh authorization');
    expect(feedback?.textContent).toContain('Choose Open');
    expect(app.root.textContent).not.toContain('The recorded cover letter is readable.');
    expect(app.root.textContent).not.toContain('The original saved file could not be confirmed.');
    expect(app.open().getAttribute('aria-describedby')).toBe(feedback?.id);
  }
  it('takes a personal letter off screen and says when only a newer version reads it', async () => {
    const read = vi.fn<LetterRead>().mockRejectedValue('later_version');
    const app = await localHistory(read);
    try {
      app.open().click(); await flush();
      expect(app.root.querySelector('.local-letter-passage')).toBeNull();
      expect(app.control('edit-letter')).toBeNull();
      expect(app.root.textContent).toContain('A newer version of Kareero saved this, so update Kareero to open it.');
    } finally { app.view.dispose(); }
  });

  it('takes an open personal letter off screen when Edit letter finds that only a newer version reads it', async () => {
    const read = vi.fn<LetterRead>();
    const app = await localHistory(read);
    try {
      read.mockResolvedValueOnce({ status: 'editable', original: app.original });
      app.open().click(); await flush();
      expect(app.root.textContent).toContain('Vi sottopongo la mia candidatura.');
      read.mockRejectedValueOnce('later_version');
      const edit = app.control<HTMLButtonElement>('edit-letter')!;
      edit.focus(); edit.click(); await flush();
      expect(app.root.querySelector('.local-letter-passage')).toBeNull();
      expect(app.root.textContent).not.toContain('Vi sottopongo la mia candidatura.');
      expect(app.control('edit-letter')).toBeNull();
      expect(app.root.textContent).toContain('A newer version of Kareero saved this, so update Kareero to open it.');
      expect(document.activeElement).toBe(app.open());
      expect(read).toHaveBeenCalledTimes(2);
    } finally { app.view.dispose(); }
  });

  it.each(['missing', 'refused', 'crossed operation', 'crossed local projection', 'missing file without custody'] as const)(
    'withholds a cached local letter on a %s original read and permits exact authorized retry', async failure => {
      const read = vi.fn<LetterRead>();
      const app = await localHistory(read);
      try {
        const crossed = structuredClone(app.original);
        if (failure === 'crossed operation') {
          crossed.operation.operationId = id(94);
          crossed.draft.request.operationId = crossed.operation.operationId;
        } else if (failure === 'missing file without custody') {
          crossed.state = 'reviewed'; crossed.document = null;
        } else crossed.localLetter!.letter.passages[0].segments[0].text = 'Changed local text.';
        if (failure === 'missing') read.mockResolvedValueOnce(null);
        else if (failure === 'refused') read.mockRejectedValueOnce(new Error('Original applicant unavailable'));
        else read.mockResolvedValueOnce({ status: 'editable', original: crossed });
        app.open().focus(); app.open().click(); await flush();
        expectLocalWithheld(app);
        expect(document.activeElement).toBe(app.open());
        expect(read).toHaveBeenLastCalledWith(context, app.original.operation);
        expect(app.service.present).not.toHaveBeenCalled();
        // Current opportunity evidence can legitimately be held after the
        // original applicant's historical proof has been verified afresh.
        read.mockResolvedValueOnce({ status: 'held', original: app.original });
        app.open().click(); await flush();
        expect(app.root.querySelector('[data-material-focus="review-heading"]')?.textContent).toBe('Saved document');
        expect([...app.root.querySelectorAll('.local-letter-passage')].map(node => node.textContent)).toEqual([
          'Vi sottopongo la mia candidatura.', 'Vi propongo questo contributo:', fact.contribution,
        ]);
        expect(app.root.textContent).toContain('Editing is held.');
        expect(read).toHaveBeenCalledTimes(2);
        expect(app.service.save).not.toHaveBeenCalled();
      } finally { app.view.dispose(); }
    });

  it('withholds the denied local history result without moving a later field focus', async () => {
    let settle!: (result: null) => void;
    const read = vi.fn<LetterRead>().mockImplementationOnce(() => new Promise(resolve => { settle = resolve; }));
    const app = await localHistory(read);
    try {
      app.open().focus(); app.open().click(); await flush();
      const field = app.control<HTMLInputElement>('language'); field.focus();
      field.setSelectionRange(0, 0);
      settle(null); await flush();
      expectLocalWithheld(app);
      expect(document.activeElement).toBe(field);
      expect(app.control('language')).toBe(field);
      expect(read).toHaveBeenCalledTimes(1);
    } finally { app.view.dispose(); }
  });

  it('withdraws a previously displayed local preview when the fresh Edit read refuses', async () => {
    const read = vi.fn<LetterRead>();
    const app = await localHistory(read);
    try {
      read.mockResolvedValueOnce({ status: 'editable', original: app.original });
      app.open().click(); await flush();
      expect(app.root.querySelector('.local-letter-passage')).not.toBeNull();
      read.mockResolvedValueOnce(null);
      const edit = app.control<HTMLButtonElement>('edit-letter'); edit.focus(); edit.click(); await flush();
      expectLocalWithheld(app);
      expect(document.activeElement).toBe(app.open());
      expect(read).toHaveBeenCalledTimes(2);
    } finally { app.view.dispose(); }
  });

  it('does not repaint a previously authorized local review on remount before another exact read', async () => {
    const read = vi.fn<LetterRead>();
    const app = await localHistory(read);
    try {
      read.mockResolvedValueOnce({ status: 'editable', original: app.original });
      app.open().click(); await flush();
      expect(app.root.querySelector('.local-letter-passage')).not.toBeNull();
      app.view.unmount(); app.view.mount(app.root);
      expect(app.root.querySelector('.local-letter-passage')).toBeNull();
      await flush();
      expect(app.root.querySelector('.local-letter-passage')).toBeNull();
      read.mockResolvedValueOnce(null);
      app.open().focus(); app.open().click(); await flush();
      expectLocalWithheld(app);
      expect(read).toHaveBeenCalledTimes(2);
    } finally { app.view.dispose(); }
  });

  it('withdraws a pending local letter preview if its explicit retained save Check loses authorization', async () => {
    const pending: MaterialReview = { ...retainedLocalLetter(), state: 'save_pending', document: null };
    const read = vi.fn<LetterRead>();
    const app = await localHistory(read, pending);
    try {
      read.mockResolvedValueOnce({ status: 'held', original: { ...pending, letterFileCustody: { status: 'pending' } } });
      app.open().click(); await flush();
      expect(app.root.querySelector('.local-letter-passage')).not.toBeNull();
      read.mockRejectedValueOnce(new Error('Applicant unavailable'));
      const check = app.control<HTMLButtonElement>('check-retained-letter-save'); check.focus(); check.click(); await flush();
      expectLocalWithheld(app);
      expect(document.activeElement).toBe(app.open());
      expect(read).toHaveBeenCalledTimes(2);
    } finally { app.view.dispose(); }
  });

  it('keeps an exactly authorized historical local letter readable when its native file custody remains unconfirmed', async () => {
    const read = vi.fn<LetterRead>();
    const app = await localHistory(read);
    try {
      read.mockResolvedValueOnce({ status: 'held', original: { ...app.original, state: 'file_unconfirmed', document: null,
        letterFileCustody: { status: 'unconfirmed' } } });
      app.open().click(); await flush();
      expect(app.root.querySelector('.local-letter-passage')?.textContent).toBe('Vi sottopongo la mia candidatura.');
      expect(app.root.textContent).toContain('The original saved file could not be confirmed.');
      expect(app.root.textContent).toContain(app.original.document!.fileVersionId);
      expect(app.control('save')).toBeNull();
      expect(read).toHaveBeenCalledTimes(1);
    } finally { app.view.dispose(); }
  });

  it('reopens the retained V2 original only when the protected presentation matches its version and exact body', async () => {
    const request = retainedLocalLetter().draft.request;
    const original: MaterialReview = { ...finishedLocalValue(request) as MaterialReview,
      state: 'saved', document: { ...saved, duplicateOf: null } };
    const otherVersion: MaterialReview = { ...retainedLocalLetter(), document: original.document };
    const read = vi.fn<LetterRead>().mockResolvedValueOnce({ status: 'held', original: otherVersion })
      .mockResolvedValueOnce({ status: 'held', original });
    const app = await localHistory(read, original);
    try {
      app.open().click(); await flush();
      expect(app.root.querySelector('.local-letter-passage')).toBeNull();
      expect(app.open().parentElement?.textContent).toContain('could not be verified');
      app.open().click(); await flush();
      expect([...app.root.querySelectorAll('.local-letter-passage')].map(node => node.textContent)).toEqual([
        'Gentili Signore e Signori,', 'Presento la mia candidatura.', 'Evidence 1', fact.contribution, 'Porgo cordiali saluti.',
      ]);
      expect(app.control('save')).toBeNull();
      expect(app.service.present).not.toHaveBeenCalled();
    } finally { app.view.dispose(); }
  });

  it('requires the edited Word review to carry the exact original local body', async () => {
    const request = { ...context, operationId: operation.operationId, kind: 'letter' as const, language: 'it',
      facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null };
    const original = localValue(request) as MaterialReview;
    const revision: import('./campaign-letter-draft').LetterRevision = { id: id(90), ordinal: 1, original: original.operation, parent: null, author: 'local_person', savedAt: '2026-12-01T10:00:00Z', before: { opening: '', motivation: '', closing: '' }, wording: { opening: 'My opening', motivation: '', closing: '' }, changedSlots: ['opening'] };
    const anchor = { original: original.operation };
    const file = { input: { anchor, revisionId: revision.id }, contents: { title, revision,
      facts: request.facts, narrative: null, localLetter: original.localLetter }, filename: 'Cover letter.docx',
      byteLength: 200, contentDigest: 'a'.repeat(64), reviewDigest: 'b'.repeat(64) };
    const call = vi.fn(async (command: string) => command === 'review_campaign_letter_file'
      ? { status: 'current', canSave: true, presentation: id(92), file } : id(91));
    const service = createLetterFileService(call, anchor, original);
    expect(await service.review(revision)).toMatchObject({ status: 'current', canSave: true, file });
    const changed = structuredClone(file); changed.contents.localLetter!.letter.passages[0].segments[0].text = 'Changed words';
    call.mockImplementation(async command => command === 'review_campaign_letter_file'
      ? { status: 'current', canSave: true, presentation: id(92), file: changed } : id(91));
    expect(await service.review(revision)).toBeNull();
  });

  it('displays the effective V2 Word body with the personal replacements, exact whitespace and unchanged original', async () => {
    const narrative = { excerpt: 'Original narrative.\n\nSecond exact line.', fileVersionId: id(93), contentDigest: 'a'.repeat(64) };
    const request = { ...context, operationId: operation.operationId, kind: 'letter' as const, language: 'it',
      facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative };
    const original = finishedLocalValue(request) as MaterialReview;
    const local = original.localLetter!;
    const originalWords = local.letter.passages.flatMap(passage => passage.segments.map(segment => segment.text));
    const [greeting, application, intro, contribution, excerptIntro, excerpt, closing] = originalWords;
    const evidence = [intro, contribution, excerptIntro, excerpt];
    type Wording = import('./campaign-letter-draft').LetterWording;
    type Revision = import('./campaign-letter-draft').LetterRevision;
    const before: Wording = { opening: '', motivation: '', closing: '' };
    const wording: Wording = { opening: '  My opening.\nSecond line.', motivation: 'My reason & plans.\n\nA second paragraph.  ', closing: 'My farewell.' };
    let revision: Revision = { id: id(90), ordinal: 1, original: original.operation, parent: null,
      author: 'local_person', savedAt: '2026-12-01T10:00:00Z', before, wording, changedSlots: ['opening', 'motivation', 'closing'] };
    const anchor = { original: original.operation };
    let substitute = false;
    const call = vi.fn(async (command: string) => {
      if (command === 'read_campaign_letter_file_view') return id(91);
      if (command === 'retire_campaign_letter_file_review') return null;
      if (command === 'review_campaign_letter_file') return { status: 'current', canSave: true, presentation: id(92), file: {
        input: { anchor, revisionId: revision.id }, contents: { title, revision, facts: request.facts, narrative,
          localLetter: substitute ? localValue(request).localLetter : local }, filename: 'Cover letter.docx',
        byteLength: 200, contentDigest: 'a'.repeat(64), reviewDigest: 'b'.repeat(64),
      } };
      throw new Error('Unexpected edited-letter command ' + command);
    });
    const root = document.body.appendChild(document.createElement('main'));
    let sequence = 100;
    const editor = mountCampaignLetterEditor(root, { original, editable: true, revision,
      makeRequestId: () => id(++sequence), file: createLetterFileService(call, anchor, original), onBack() {}, save: async input => {
        expect(input.expectedParent).toBe(revision.id);
        revision = { ...revision, id: id(++sequence), ordinal: revision.ordinal + 1, parent: revision.id, before: revision.wording,
          wording: input.wording, changedSlots: (Object.keys(input.wording) as (keyof Wording)[]).filter(slot => input.wording[slot] !== revision.wording[slot]) };
        return { status: 'saved', revision };
      } });
    const button = (label: string) => [...root.querySelectorAll('button')].find(item => item.textContent === label)!;
    const read = button('Review letter file'), save = button('Save this document'), panel = read.parentElement!;
    const words = () => [...panel.querySelectorAll('p.profile-text, p.local-letter-passage')].map(node => node.textContent);
    const labels = () => [...panel.querySelectorAll('p.profile-text, p.local-letter-passage')].map(node =>
      (node.classList.contains('profile-text') ? node.previousElementSibling : node.nextElementSibling)?.textContent);
    const retained = root.querySelector('[aria-labelledby="campaign-letter-sources"]')!;
    const click = async (control: HTMLButtonElement) => { control.focus(); control.click(); await flush(); await flush(); };
    async function author(next: Wording) {
      const fields = [...root.querySelectorAll('textarea')];
      Object.values(next).forEach((value, index) => {
        fields[index].value = value;
        fields[index].dispatchEvent(new Event('input'));
      });
      await click(button('Save letter draft'));
      await click(read);
      expect(save.hidden).toBe(false);
      expect(fields.map(field => field.value)).toEqual(Object.values(next));
      expect([...retained.querySelectorAll('.local-letter-passage')].map(node => node.textContent)).toEqual(originalWords);
    }
    try {
      expect(root.textContent).toContain('Opening replaces the local greeting');
      expect(root.textContent).toContain('Closing replaces the local sign-off');
      await click(read);
      expect(words()).toEqual([wording.opening, application, wording.motivation, ...evidence, wording.closing]);
      expect(labels()).toEqual(['Opening · You', 'Local composition · Application', 'Motivation · You', 'Local composition',
        `Confirmed fact · ${fact.source} · Fact ${fact.id} · Revision ${fact.revision}`, 'Local composition',
        `Selected narrative · Version ${narrative.fileVersionId} · SHA-256 ${narrative.contentDigest}`, 'Closing · You']);
      expect(panel.textContent).not.toContain(greeting);
      expect(panel.textContent).not.toContain(closing);
      // Rust str::trim treats U+0085 as whitespace and preserves U+FEFF.
      await author({ opening: '\u0085\u2007\n', motivation: wording.motivation, closing: wording.closing });
      expect(words()).toEqual([greeting, application, wording.motivation, ...evidence, wording.closing]);
      await author({ opening: '', motivation: '\u0085', closing: ' \u205f\u3000\n' });
      expect(words()).toEqual([greeting, application, ...evidence, closing]);
      expect(labels()[0]).toBe('Local composition · Opening');
      expect(labels().at(-1)).toBe('Local composition · Closing');
      await author({ opening: '\uFEFF', motivation: ' \uFEFF ', closing: '\u200B' });
      expect(words()).toEqual(['\uFEFF', application, ' \uFEFF ', ...evidence, '\u200B']);
      substitute = true;
      await click(read);
      expect(save.hidden).toBe(true);
      expect(panel.textContent).toContain('review could not be confirmed');
      expect(words()).toEqual(['\uFEFF', application, ' \uFEFF ', ...evidence, '\u200B']);
    } finally { editor.dispose(); }
  });

  it('holds an edited V2 file reply beyond the Word paragraph budget while ignoring whitespace-only overrides', async () => {
    const request = { ...context, operationId: operation.operationId, kind: 'letter' as const, language: 'it',
      facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null };
    const original = finishedLocalValue(request) as MaterialReview;
    const anchor = { original: original.operation };
    const makeRevision = (opening: string): import('./campaign-letter-draft').LetterRevision => ({ id: id(90), ordinal: 1,
      original: original.operation, parent: null, author: 'local_person', savedAt: '2026-12-01T10:00:00Z',
      before: { opening: '', motivation: '', closing: '' }, wording: { opening, motivation: '', closing: '' }, changedSlots: ['opening'] });
    let revision = makeRevision('Line\n'.repeat(58) + 'Line');
    const call = vi.fn(async (command: string) => command === 'review_campaign_letter_file'
      ? { status: 'current', canSave: true, presentation: id(92), file: { input: { anchor, revisionId: revision.id },
          contents: { title, revision, facts: request.facts, narrative: null, localLetter: original.localLetter },
          filename: 'Cover letter.docx', byteLength: 200, contentDigest: 'a'.repeat(64), reviewDigest: 'b'.repeat(64) } } : id(91));
    const service = createLetterFileService(call, anchor, original);
    try {
      expect(await service.review(revision)).toMatchObject({ status: 'current', canSave: true });
      revision = makeRevision('Line\n'.repeat(59) + 'Line');
      expect(await service.review(revision)).toBeNull();
      revision = makeRevision('\u0085\n'.repeat(100));
      expect(await service.review(revision)).toMatchObject({ status: 'current', canSave: true });
    } finally { service.dispose(); }
  });

  it('renews an edited local Word review without losing its personal or original source words', async () => {
    const narrative = { excerpt: 'Original narrative.\n\nSecond exact line.', fileVersionId: id(93), contentDigest: 'a'.repeat(64) };
    const original = localValue({ ...context, operationId: operation.operationId, kind: 'letter', language: 'it',
      facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative }) as MaterialReview;
    const local = original.localLetter!;
    local.letter.passages[1].segments.push({ kind: 'generated', text: 'Una nota pertinente:' },
      { kind: 'narrative', text: narrative.excerpt, fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest });
    expect(validLocalLetterProjection(local, original)).toBe(true);
    const revision: import('./campaign-letter-draft').LetterRevision = { id: id(90), ordinal: 1, original: original.operation,
      parent: null, author: 'local_person', savedAt: '2026-12-01T10:00:00Z', before: { opening: '', motivation: '', closing: '' },
      wording: { opening: 'My opening.', motivation: 'My reason.\nSecond sentence.', closing: 'My farewell.' },
      changedSlots: ['opening', 'motivation', 'closing'] };
    const anchor = { original: original.operation };
    const file = { input: { anchor, revisionId: revision.id }, contents: { title, revision,
      facts: original.draft.request.facts, narrative, localLetter: local }, filename: 'Cover letter.docx',
      byteLength: 3411, contentDigest: 'b'.repeat(64), reviewDigest: 'c'.repeat(64) };
    const documentFile = { ...saved, filename: file.filename, byteLength: file.byteLength, contentDigest: file.contentDigest, duplicateOf: null };
    let generation: string | null = null, presentation: string | null = null, denyReview = false, expire = false;
    let retireDelay: Promise<void> | undefined;
    let sequence = 100;
    const call = vi.fn(async (command: string, args?: Record<string, unknown>) => {
      switch (command) {
        case 'read_campaign_letter_file_view': return generation;
        case 'retire_campaign_letter_file_review': {
          const wait = retireDelay; retireDelay = undefined;
          if (wait) await wait;
          return null;
        }
        case 'review_campaign_letter_file': {
          expect(args?.input).toEqual(file.input);
          const allowed = !!generation && args?.viewGeneration === generation && !denyReview;
          return { status: 'current', canSave: allowed, presentation: allowed ? presentation : null, file };
        }
        case 'save_campaign_letter_file': {
          expect(args?.presentation).toBe(presentation);
          const input = args?.input as { requestId: string };
          return { status: expire ? 'held' : 'pending', file, requestId: input.requestId };
        }
        case 'check_campaign_letter_file_save': {
          expect(args).not.toHaveProperty('presentation');
          const input = args?.input as { requestId: string };
          return { status: 'pending', file, requestId: input.requestId, canFinish: true };
        }
        case 'finish_campaign_letter_file_save': {
          expect(args).not.toHaveProperty('presentation');
          const input = args?.input as { requestId: string };
          return { status: 'saved', file, requestId: input.requestId, document: documentFile,
            origin: { operationId: input.requestId, reviewDigest: file.reviewDigest } };
        }
        default: throw new Error('Unexpected edited-letter command ' + command);
      }
    });
    const root = document.body.appendChild(document.createElement('main'));
    const saveDraft = vi.fn();
    const editor = mountCampaignLetterEditor(root, { original, editable: true, revision,
      makeRequestId: () => id(++sequence), file: createLetterFileService(call, anchor, original), onBack() {}, save: saveDraft });
    const button = (label: string) => [...root.querySelectorAll('button')].find(item => item.textContent === label)!;
    const read = button('Review letter file'), save = button('Save this document'), panel = read.parentElement!;
    const words = [revision.wording.opening, revision.wording.motivation,
      ...local.letter.passages.flatMap(passage => passage.segments.map(segment => segment.text)), revision.wording.closing];
    const exactWords = () => {
      expect([...panel.querySelectorAll('p.profile-text, p.local-letter-passage')].map(node => node.textContent)).toEqual(words);
      expect([...root.querySelectorAll('textarea')].map(node => node.value)).toEqual(Object.values(revision.wording));
    };
    const click = async (control: HTMLButtonElement) => { control.focus(); control.click(); await flush(); await flush(); };
    const reads = () => call.mock.calls.filter(([name]) => name === 'read_campaign_letter_file_view');
    const reviews = () => call.mock.calls.filter(([name]) => name === 'review_campaign_letter_file');
    try {
      await click(read);
      exactWords(); expect(save.hidden).toBe(true);
      generation = id(91); presentation = id(92);
      await click(read);
      expect(reads()).toHaveLength(2);
      expect(reviews()[1][1]?.viewGeneration).toBe(generation);
      expect(save.hidden).toBe(false); exactWords();
      const firstReview = reviews()[1][1]?.reviewId;

      generation = id(94); presentation = id(95); denyReview = true;
      let release!: () => void;
      retireDelay = new Promise<void>(resolve => { release = resolve; });
      const start = call.mock.calls.length;
      await click(read);
      expect(call.mock.calls.slice(start)).toEqual([['retire_campaign_letter_file_review', { reviewId: firstReview }]]);
      expect(save.hidden).toBe(true); exactWords();
      release(); await flush(); await flush();
      expect(reviews()[2][1]?.viewGeneration).toBe(generation);
      expect(save.hidden).toBe(true);
      expect(panel.textContent).toContain('Review letter file again');
      exactWords();

      generation = id(96); presentation = id(97); denyReview = false; expire = true;
      await click(read); expect(save.hidden).toBe(false);
      await click(save); expect(save.hidden).toBe(true);
      expect(panel.textContent).toContain('Review letter file again'); exactWords();
      generation = id(98); presentation = id(99); expire = false;
      await click(read); expect(save.hidden).toBe(false); exactWords();
      await click(save); await click(button('Check this file save')); await click(button('Finish this file save'));
      expect(panel.textContent).toContain('Letter file saved.'); exactWords();
      const claims = call.mock.calls.filter(([name]) => name === 'save_campaign_letter_file');
      expect(claims.map(([, args]) => args?.presentation)).toEqual([id(97), id(99)]);
      expect(call.mock.calls.filter(([name]) => name === 'read_campaign_letter_file_view')).toHaveLength(5);
      expect(saveDraft).not.toHaveBeenCalled();
    } finally { editor.dispose(); }
  });

  it('recovers a lost local result without another preparation and needs a fresh presentation before saving', async () => {
    const app = await localSetup();
    try {
      app.prepare.mockImplementationOnce(async () => ({ outcome: 'unavailable' } as never));
      app.control('check-local-letter').click(); await flush();
      app.control('prepare-local-letter').click(); await flush();
      expect(app.control('check-review').textContent).toBe('Check this local letter');
      app.control('check-review').click(); await flush();
      expect(app.prepare).toHaveBeenCalledTimes(1);
      expect(app.recover).toHaveBeenCalledExactlyOnceWith(...app.prepare.mock.calls[0]);
      expect(app.service.review).not.toHaveBeenCalled();
      expect(app.root.textContent).toContain('Vi sottopongo la mia candidatura.');
      expect(app.control('save')).toBeNull();
      expect(app.service.present).not.toHaveBeenCalled();
      const original = localValue(app.prepare.mock.calls[0][0]) as MaterialReview;
      vi.mocked(app.service.present).mockResolvedValueOnce({ outcome: 'available', value: original });
      app.control('present-local-letter').click(); await flush();
      expect(app.service.present).toHaveBeenCalledExactlyOnceWith(original.operation);
      expect(app.control('save')).toBeTruthy();
    } finally { app.view.dispose(); }
  });

  it.each(['v1', 'v2'] as const)('only offers a deliberate %s retry after a confirmed passive absence', async writerVersion => {
    const app = await localSetup(context, writerVersion);
    try {
      app.prepare.mockImplementationOnce(async () => ({ outcome: 'unavailable' } as never));
      app.control('check-local-letter').click(); await flush();
      app.control('prepare-local-letter').click(); await flush();
      expect(app.control('retry-local-letter')).toBeNull();
      app.recover.mockResolvedValueOnce({ status: 'absent' });
      app.control('check-review').click(); await flush();
      expect(app.prepare).toHaveBeenCalledTimes(1);
      expect(app.recover).toHaveBeenCalledExactlyOnceWith(...app.prepare.mock.calls[0]);
      expect(app.control('retry-local-letter').textContent).toBe('Retry this local preparation');
      app.control('retry-local-letter').click(); await flush();
      expect(app.prepare).toHaveBeenCalledTimes(2);
      expect(app.prepare.mock.calls[1]).toEqual(app.prepare.mock.calls[0]);
      expect(app.control('save')).toBeNull();
      expect(app.control('present-local-letter')).toBeTruthy();
      expect(app.service.save).not.toHaveBeenCalled();
      expect(app.service.review).not.toHaveBeenCalled();
    } finally { app.view.dispose(); }
  });

  it.each(['unavailable', 'mixed absence', 'mixed found', 'crossed version', 'crossed request', 'crossed direction'] as const)(
    'withdraws a retry offer on a %s recovery instead of replacing the original operation', async failure => {
      const app = await localSetup(context, 'v2');
      try {
        app.prepare.mockImplementationOnce(async () => ({ outcome: 'unavailable' } as never));
        app.control('check-local-letter').click(); await flush();
        app.control('prepare-local-letter').click(); await flush();
        app.recover.mockResolvedValueOnce({ status: 'absent' });
        app.control('check-review').click(); await flush();
        expect(app.control('retry-local-letter')).toBeTruthy();
        const request = app.prepare.mock.calls[0][0];
        const original = finishedLocalValue(request);
        const invalid = structuredClone(original);
        if (failure === 'crossed request') {
          invalid.draft.request.operationId = id(95); invalid.operation = { ...invalid.operation, operationId: id(95) };
        }
        if (failure === 'crossed direction') {
          Object.assign(invalid.localLetter.direction, { state: 'withdrawn', sourceReference: '30000000-0000-4000-8000-000000000001:1' });
          invalid.localLetter.letter.applicability = 'withdrawn';
        }
        const bad = failure === 'unavailable' ? { status: 'unavailable' } : failure === 'mixed absence' ? { status: 'absent', review: original }
          : failure === 'mixed found' ? { status: 'found', review: original, owner: 'other' }
            : { status: 'found', review: failure === 'crossed version' ? localValue(request) : invalid };
        app.recover.mockResolvedValueOnce(bad);
        app.control('check-review').click(); await flush();
        expect(app.control('retry-local-letter')).toBeNull();
        expect(app.control('check-review')).toBeTruthy();
        expect(app.root.textContent).toContain(request.operationId!);
        expect(app.root.querySelector('.local-letter-passage')).toBeNull();
        expect(app.prepare).toHaveBeenCalledTimes(1);
        expect(app.recover.mock.calls[1]).toEqual(app.recover.mock.calls[0]);
      } finally { app.view.dispose(); }
    });

  it('retires a late absence and the active retry offer across preparation visits', async () => {
    const app = await localSetup(context, 'v2');
    try {
      app.prepare.mockImplementationOnce(async () => ({ outcome: 'unavailable' } as never));
      app.control('check-local-letter').click(); await flush();
      app.control('prepare-local-letter').click(); await flush();
      let finish!: (value: unknown) => void;
      app.recover.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
      app.control('check-review').click(); await flush();
      app.view.unmount(); app.view.mount(app.root);
      finish({ status: 'absent' }); await flush();
      expect(app.control('retry-local-letter')).toBeNull();
      app.recover.mockResolvedValueOnce({ status: 'absent' });
      app.control('check-review').click(); await flush();
      expect(app.control('retry-local-letter')).toBeTruthy();
      app.view.unmount(); app.view.mount(app.root); await flush();
      expect(app.control('retry-local-letter')).toBeNull();
      expect(app.prepare).toHaveBeenCalledTimes(1);
    } finally { app.view.dispose(); }
  });

  it('keeps the operation checkable after an explicit retry gives an uncertain stale outcome', async () => {
    const app = await localSetup(context, 'v2');
    try {
      app.prepare.mockImplementationOnce(async () => ({ outcome: 'unavailable' } as never));
      app.control('check-local-letter').click(); await flush();
      app.control('prepare-local-letter').click(); await flush();
      app.recover.mockResolvedValueOnce({ status: 'absent' });
      app.control('check-review').click(); await flush();
      app.prepare.mockImplementationOnce(async () => ({ outcome: 'stale' } as never));
      app.control('retry-local-letter').click(); await flush();
      expect(app.control('retry-local-letter')).toBeNull();
      expect(app.control('check-review')).toBeTruthy();
      expect(app.root.textContent).toContain(app.prepare.mock.calls[0][0].operationId!);
      app.control('check-review').click(); await flush();
      expect(app.prepare).toHaveBeenCalledTimes(2);
      expect(app.recover.mock.calls[1]).toEqual(app.prepare.mock.calls[0]);
      expect(app.control('present-local-letter')).toBeTruthy();
      expect(app.control('save')).toBeNull();
    } finally { app.view.dispose(); }
  });

  it('does not expose local composition on the Panta route or for an unsupported language and rejects a substituted fact segment', async () => {
    const panta = await localSetup({ ...context, campaignId: undefined, pantaContextId: id(90) });
    try { expect(panta.control('check-local-letter')).toBeNull(); } finally { panta.view.dispose(); }
    const app = await localSetup();
    try {
      const field = app.control<HTMLInputElement>('language'); field.value = 'en'; field.dispatchEvent(new Event('input'));
      expect(app.control('check-local-letter')).toBeNull();
      field.value = 'it'; field.dispatchEvent(new Event('input'));
      app.prepare.mockImplementationOnce(async input => {
        const bad = localValue(input);
        bad.localLetter.letter.passages[1].segments[1].text = 'Unconfirmed training.';
        return { outcome: 'available', value: bad };
      });
      app.control('check-local-letter').click(); await flush();
      app.control('prepare-local-letter').click(); await flush();
      expect(app.root.querySelector('[data-material-focus="review-heading"]')).toBeNull();
      expect(app.control('check-review')).toBeTruthy();
      expect(app.service.review).not.toHaveBeenCalled();
      expect(app.service.save).not.toHaveBeenCalled();
    } finally { app.view.dispose(); }
  });
});
