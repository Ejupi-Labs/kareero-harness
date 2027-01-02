// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createNativeCampaignReviewedMaterial, createNativeCvDraftService } from './native-campaign-reviewed-material';
import type { MaterialRequest } from './campaign-reviewed-material';
import { draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { occurrence, wordingKey, type WordingRequest, type WordingReview } from './campaign-cv-wording';
import { createWritingPreferenceAdapter } from './native-writing-preference-command';

const id = (n: number) => `00000000-0000-4000-8000-${n.toString().padStart(12, '0')}`;
const context = { campaignId: id(1), assessmentId: id(2), selection: { goalId: id(3), vacancyId: id(4), postingIndex: null, revision: 'a'.repeat(64) } };
const fact = { id: id(5), revision: id(6), kind: 'employment', contribution: 'Organised a stock record.', source: 'Synthetic note', confirmedAt: '2026-12-01T09:00:00.000Z' };
const identity = { authority: 'synthetic', tenant: 'sample', postingId: '42' };
const version = { verificationId: id(7), responseSha256: 'b'.repeat(64), contentSha256: 'c'.repeat(64), textSha256: 'd'.repeat(64) };
const operation = { operationId: id(8), reviewDigest: 'e'.repeat(64) };
const doc = { fileVersionId: id(9), filename: 'Cover letter.docx', format: 'docx', interpretation: 'document', contentDigest: 'f'.repeat(64), byteLength: 100, parentVersionId: null };
const flush = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };
afterEach(() => document.body.replaceChildren());

describe('native reviewed campaign material adapter', () => {
  it('uses the single scoped wording command for review, admission, exact Check and deliberate settlement', async () => {
    const view = draftFixture(), target = { factId: fixtureId(220), factRevision: fixtureId(230), emittedOrdinal: 2 };
    const fact = occurrence(view, target)!;
    const request: WordingRequest = { binding: view.binding, requestId: fixtureId(294), parent: view.head.operation,
      target, proposed: 'Recorded the spring count.' };
    const review: WordingReview = { reviewDigest: 'a'.repeat(64), wording: {
      request, root: view.root, actor: 'Local editor', candidate: { operationId: request.requestId, reviewDigest: 'b'.repeat(64) },
      contentDigest: 'c'.repeat(64), source: { fact: fact.fact, originalText: fact.original.text,
        originalSourceLine: fact.original.sourceLine, effectiveText: fact.effective },
    } };
    const call = vi.fn(async (_command: string, args?: Record<string, unknown>) => {
      const input = args?.input as { action: string };
      if (input.action === 'latest' || input.action === 'check') return null;
      return review;
    });
    const adapter = createNativeCvDraftService(call).wording!;
    const key = wordingKey(review);
    expect(await adapter.review(request)).toEqual({ ok: true, value: review });
    expect(await adapter.latest(view.binding)).toEqual({ ok: true, value: null });
    expect(await adapter.check(key)).toEqual({ ok: true, value: null });
    await adapter.stage(review);
    await adapter.commit(key);
    expect(call.mock.calls).toEqual([
      ['campaign_cv_wording', { input: { action: 'review', request } }],
      ['campaign_cv_wording', { input: { action: 'latest', binding: view.binding } }],
      ['campaign_cv_wording', { input: { action: 'check', request: key } }],
      ['campaign_cv_wording', { input: { action: 'stage', request: { request, reviewDigest: review.reviewDigest, accuracyConfirmed: true } } }],
      ['campaign_cv_wording', { input: { action: 'commit', request: key } }],
    ]);
  });

  it('keeps a Panta letter source-only in the default native factory even with the writing adapter', async () => {
    const root = document.body.appendChild(document.createElement('main'));
    const pantaContext = { ...context, campaignId: undefined, pantaContextId: id(15) };
    const writing = vi.fn(async () => { throw new Error('Unexpected protected writing command'); });
    const call = vi.fn<(name: string, args?: Record<string, unknown>) => Promise<unknown>>(async (name, args) => {
      if (name === 'list_profile_facts') return { facts: [fact] };
      if (name === 'list_career_documents') return { documents: [], nextBefore: null };
      if (name === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (name === 'read_campaign_cv_draft') return null;
      if (name === 'review_campaign_material') {
        const input = args!.input as MaterialRequest;
        return { operation, contentDigest: doc.contentDigest, state: 'reviewed', document: null,
          draft: { request: input, facts: [fact], paragraphs: [{ text: 'Synthetic opportunity', provenance: { kind: 'opportunity' } },
            { text: fact.contribution, provenance: { kind: 'fact', id: fact.id, revision: fact.revision } }],
            eligibility: { goalId: context.selection.goalId, assessmentId: context.assessmentId, vacancySourceIdentity: identity,
              observationRevision: { identity, ...version }, selectedFacts: [] }, source: { goalId: context.selection.goalId,
              vacancyId: context.selection.vacancyId, listingTitle: 'Synthetic opportunity', officialSource: { ...identity, ...version } } } };
      }
      throw new Error('Unexpected command ' + name);
    });
    const view = createNativeCampaignReviewedMaterial({ context: pantaContext, onBack: vi.fn(), call,
      writingPreferences: createWritingPreferenceAdapter(writing, () => id(16)), makeId: () => operation.operationId });
    try {
      view.mount(root); await flush();
      const lang = root.querySelector<HTMLInputElement>('[data-material-focus="language"]')!;
      lang.value = 'fr-CH'; lang.dispatchEvent(new Event('input'));
      root.querySelector<HTMLInputElement>(`[data-material-focus="fact-${fact.id}"]`)!.click(); await flush();
      expect(root.querySelector('[data-material-focus="check-local-letter"]')).toBeNull();
      expect(root.querySelector('[data-material-focus="prepare-local-letter"]')).toBeNull();
      root.querySelector<HTMLButtonElement>('[data-material-focus="review"]')!.click(); await flush();
      const reviews = call.mock.calls.filter(([name]) => name === 'review_campaign_material');
      expect(reviews).toEqual([['review_campaign_material', { input: { ...pantaContext, operationId: operation.operationId,
        kind: 'letter', language: 'fr-CH', facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null } }]]);
      expect(root.querySelector('[data-material-focus="review-heading"]')?.textContent).toBe('Review draft text');
      expect(root.querySelector('.local-letter-passage')).toBeNull();
      expect(writing).not.toHaveBeenCalled();
    } finally { view.dispose(); }
  });

  it.each(['check_local_letter', 'prepare_local_letter'])('reads a too long letter from the refusal of %s', async refused => {
    const root = document.body.appendChild(document.createElement('main'));
    const writing = vi.fn(async () => { throw new Error('Unexpected protected writing command'); });
    const call = vi.fn<(name: string, args?: Record<string, unknown>) => Promise<unknown>>(async (name, args) => {
      if (name === 'list_profile_facts') return { facts: [fact] };
      if (name === 'list_career_documents') return { documents: [], nextBefore: null };
      if (name === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (name === 'read_campaign_cv_draft') return null;
      if (name === 'review_campaign_material') {
        const input = args!.input as { action: string };
        if (input.action === refused) throw 'too_long_with_contact_details';
        return { intent: { version: 'v2', expected: 'a'.repeat(64) }, direction: { state: 'verified_empty' } };
      }
      throw new Error('Unexpected command ' + name);
    });
    const view = createNativeCampaignReviewedMaterial({ context, onBack: vi.fn(), call,
      writingPreferences: createWritingPreferenceAdapter(writing, () => id(16)), makeId: () => operation.operationId });
    const control = (key: string) => root.querySelector<HTMLButtonElement>(`[data-material-focus="${key}"]`);
    try {
      view.mount(root); await flush();
      const lang = root.querySelector<HTMLInputElement>('[data-material-focus="language"]')!;
      lang.value = 'it'; lang.dispatchEvent(new Event('input'));
      control('fact-' + fact.id)!.click(); await flush();
      control('check-local-letter')!.click(); await flush();
      if (refused === 'prepare_local_letter') { control('prepare-local-letter')!.click(); await flush(); }
      expect(root.textContent).toContain('This letter is too long with your contact details');
      expect(control('check-review')).toBeNull();
    } finally { view.dispose(); }
  });

  it('says that nothing was prepared when the desktop refuses unreadable contact details', async () => {
    const root = document.body.appendChild(document.createElement('main'));
    const call = vi.fn<(name: string, args?: Record<string, unknown>) => Promise<unknown>>(async name => {
      if (name === 'list_profile_facts') return { facts: [fact] };
      if (name === 'list_career_documents') return { documents: [], nextBefore: null };
      if (name === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (name === 'read_campaign_cv_draft') return null;
      if (name === 'review_campaign_material') throw 'contact_details_unreadable';
      throw new Error('Unexpected command ' + name);
    });
    const view = createNativeCampaignReviewedMaterial({ context, onBack: vi.fn(), call, makeId: () => operation.operationId });
    const control = (key: string) => root.querySelector<HTMLButtonElement>(`[data-material-focus="${key}"]`);
    try {
      view.mount(root); await flush();
      const lang = root.querySelector<HTMLInputElement>('[data-material-focus="language"]')!;
      lang.value = 'it'; lang.dispatchEvent(new Event('input'));
      control('fact-' + fact.id)!.click(); await flush();
      control('review')!.click(); await flush();
      expect(root.textContent).toContain('Kareero could not read your contact details, so nothing was prepared.');
      expect(control('check-review')).toBeNull();
    } finally { view.dispose(); }
  });

  it.each(['confirmed Save', 'explicit Check after uncertain Save'] as const)('uses the intentional generic Materials path for %s', async path => {
    const root = document.createElement('main'); document.body.append(root);
    const call = vi.fn<(name: string, args?: Record<string, unknown>) => Promise<unknown>>(async (name, args) => {
      if (name === 'list_profile_facts') return { facts: [fact] };
      if (name === 'list_career_documents') return { documents: [], nextBefore: null };
      if (name === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (name === 'read_campaign_cv_draft') return null;
      if (name === 'review_campaign_material') { const input = args!.input as MaterialRequest; return { operation, contentDigest: doc.contentDigest, state: 'reviewed', document: null, draft: { request: input, facts: [fact], paragraphs: [{ text: 'Synthetic opportunity', provenance: { kind: 'opportunity' } }, { text: fact.contribution, provenance: { kind: 'fact', id: fact.id, revision: fact.revision } }], eligibility: { goalId: context.selection.goalId, assessmentId: context.assessmentId, vacancySourceIdentity: identity, observationRevision: { identity, ...version }, selectedFacts: [] }, source: { goalId: context.selection.goalId, vacancyId: context.selection.vacancyId, listingTitle: 'Synthetic opportunity', officialSource: { ...identity, ...version } } } }; }
      if (name === 'save_campaign_material') {
        if (path === 'explicit Check after uncertain Save') throw Error('reply unavailable');
        return { operation, document: doc };
      }
      if (name === 'check_campaign_material') return { outcome: 'saved', operation, document: doc };
      throw new Error('unexpected command');
    });
    const view = createNativeCampaignReviewedMaterial({ context, onBack: vi.fn(), call, makeId: () => operation.operationId }); view.mount(root); await flush();
    expect(call.mock.calls.map(([name]) => name)).toEqual(['list_profile_facts', 'list_career_documents', 'list_campaign_materials', 'read_campaign_cv_draft']);
    expect(call).toHaveBeenCalledWith('read_campaign_cv_draft', { input: { context, draftId: undefined } });
    const lang = root.querySelector<HTMLInputElement>('[data-material-focus="language"]')!; lang.value = 'en'; lang.dispatchEvent(new Event('input')); root.querySelector<HTMLInputElement>(`[data-material-focus="fact-${fact.id}"]`)!.click(); root.querySelector<HTMLButtonElement>('[data-material-focus="review"]')!.click(); await flush();
    expect(call).toHaveBeenCalledWith('review_campaign_material', { input: { ...context, operationId: operation.operationId, kind: 'letter', language: 'en', facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null } });
    expect(call.mock.calls.some(([name]) => name === 'save_campaign_material')).toBe(false);
    const before = call.mock.calls.length;
    root.querySelector<HTMLButtonElement>('[data-material-focus="save"]')!.click(); await flush();
    const save = ['save_campaign_material', { input: { operation } }];
    expect(call.mock.calls.slice(before)).toEqual([save]);
    if (path === 'explicit Check after uncertain Save') {
      expect(root.textContent).toContain('The save is not confirmed.');
      expect(root.querySelector('[data-material-focus="check-retained-letter-save"]')).toBeNull();
      root.querySelector<HTMLButtonElement>('[data-material-focus="check"]')!.click(); await flush();
      expect(call.mock.calls.slice(before)).toEqual([save, ['check_campaign_material', { input: { operation } }]]);
    }
    expect(root.textContent).toContain(doc.fileVersionId);
    expect(call.mock.calls.some(([name]) => /model|send|submit/i.test(name))).toBe(false); view.dispose();
  });
});
