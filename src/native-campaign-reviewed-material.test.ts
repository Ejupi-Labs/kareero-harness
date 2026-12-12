// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createNativeCampaignReviewedMaterial } from './native-campaign-reviewed-material';
import type { MaterialRequest } from './campaign-reviewed-material';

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
  it('uses the exact local commands and saves only after text review', async () => {
    const root = document.createElement('main'); document.body.append(root);
    const call = vi.fn<(name: string, args?: Record<string, unknown>) => Promise<unknown>>(async (name, args) => {
      if (name === 'list_profile_facts') return { facts: [fact] };
      if (name === 'list_career_documents') return { documents: [], nextBefore: null };
      if (name === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (name === 'read_campaign_cv_draft') return null;
      if (name === 'review_campaign_material') { const input = args!.input as MaterialRequest; return { operation, contentDigest: doc.contentDigest, state: 'reviewed', document: null, draft: { request: input, facts: [fact], paragraphs: [{ text: 'Synthetic opportunity', provenance: { kind: 'opportunity' } }, { text: fact.contribution, provenance: { kind: 'fact', id: fact.id, revision: fact.revision } }], eligibility: { goalId: context.selection.goalId, assessmentId: context.assessmentId, vacancySourceIdentity: identity, observationRevision: { identity, ...version }, selectedFacts: [] }, source: { goalId: context.selection.goalId, vacancyId: context.selection.vacancyId, listingTitle: 'Synthetic opportunity', officialSource: { ...identity, ...version } } } }; }
      if (name === 'save_campaign_material') return { operation, document: doc };
      throw new Error('unexpected command');
    });
    const view = createNativeCampaignReviewedMaterial({ context, onBack: vi.fn(), call, makeId: () => operation.operationId }); view.mount(root); await flush();
    expect(call.mock.calls.map(([name]) => name)).toEqual(['list_profile_facts', 'list_career_documents', 'list_campaign_materials', 'read_campaign_cv_draft']);
    expect(call).toHaveBeenCalledWith('read_campaign_cv_draft', { input: { context, draftId: undefined } });
    const lang = root.querySelector<HTMLInputElement>('[data-material-focus="language"]')!; lang.value = 'en'; lang.dispatchEvent(new Event('input')); root.querySelector<HTMLInputElement>(`[data-material-focus="fact-${fact.id}"]`)!.click(); root.querySelector<HTMLButtonElement>('[data-material-focus="review"]')!.click(); await flush();
    expect(call).toHaveBeenCalledWith('review_campaign_material', { input: { ...context, operationId: operation.operationId, kind: 'letter', language: 'en', facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null } });
    expect(call.mock.calls.some(([name]) => name === 'save_campaign_material')).toBe(false);
    root.querySelector<HTMLButtonElement>('[data-material-focus="save"]')!.click(); await flush();
    expect(call).toHaveBeenCalledWith('save_campaign_material', { input: { operation } }); expect(root.textContent).toContain(doc.fileVersionId);
    expect(call.mock.calls.some(([name]) => /model|send|submit/i.test(name))).toBe(false); view.dispose();
  });
});
