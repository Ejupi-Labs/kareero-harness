// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createNativeCampaignPacket } from './native-campaign-document-packet';
import type { PacketContext } from './campaign-document-packet';

const id = (n: number) => `123e4567-e89b-42d3-a456-${n.toString(16).padStart(12, '0')}`;
const context: PacketContext = { campaignId: id(1), assessmentId: id(2), selection: { goalId: id(3), vacancyId: id(4), postingIndex: null, revision: 'a'.repeat(64) } };
const doc = { fileVersionId: id(5), filename: 'original.pdf', format: 'pdf', interpretation: 'document', byteLength: 18, contentDigest: 'b'.repeat(64), parentVersionId: null };
const member = { role: 'cv', fileVersionId: doc.fileVersionId, filename: doc.filename, contentDigest: doc.contentDigest };
const identity = { authority: 'greenhouse', tenant: 'synthetic', postingId: '42' };
const version = { verificationId: id(9), responseSha256: 'd'.repeat(64), contentSha256: 'e'.repeat(64), textSha256: 'f'.repeat(64) };
const review = { operation: { packetVersionId: id(6), reviewDigest: 'c'.repeat(64) }, state: 'reviewed', binding: { campaignId: context.campaignId, assessmentId: context.assessmentId, selection: context.selection, members: [member], eligibility: { goalId: context.selection.goalId, assessmentId: context.assessmentId, vacancySourceIdentity: identity, observationRevision: { identity, ...version }, selectedFacts: [] }, source: { goalId: context.selection.goalId, vacancyId: context.selection.vacancyId, listingTitle: 'Synthetic opportunity', officialSource: { ...identity, ...version } } } };
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
afterEach(() => document.body.replaceChildren());

describe('native campaign packet adapter', () => {
  it('uses the exact scoped native envelopes and does not write on opening', async () => {
    const calls: string[] = [];
    const call = vi.fn(async (command: string, _args: Record<string, unknown>) => {
      calls.push(command);
      if (command === 'list_career_documents') return { documents: [doc], nextBefore: null };
      if (command === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
      if (command === 'review_campaign_document_packet') return review;
      if (command === 'save_campaign_document_packet') return { ...review, state: 'saved' };
      throw new Error('unexpected command');
    });
    const root = document.createElement('main'); document.body.append(root);
    const controller = createNativeCampaignPacket({ context, onBack: vi.fn(), call }); controller.mount(root); await flush();
    expect(calls).toEqual(['list_career_documents', 'list_campaign_document_packets']);
    root.querySelector<HTMLInputElement>('input[type="checkbox"]')!.click(); const role = root.querySelector<HTMLSelectElement>('select')!; role.value = 'cv'; role.dispatchEvent(new Event('change')); root.querySelector<HTMLButtonElement>('[data-packet-focus="start"]')!.click(); await flush();
    expect(call).toHaveBeenCalledWith('review_campaign_document_packet', { input: { ...context, members: [member] } });
    root.querySelector<HTMLButtonElement>('[data-packet-focus="save"]')!.click(); await flush();
    expect(call).toHaveBeenCalledWith('save_campaign_document_packet', { input: { operation: review.operation } });
    expect(root.textContent).toContain('Nothing has been shared'); controller.dispose();
  });
  it('shows unavailable without inventing a native result', async () => {
    const call = vi.fn(async () => { throw new Error('unavailable'); }); const root = document.createElement('main'); document.body.append(root);
    const controller = createNativeCampaignPacket({ context, onBack: vi.fn(), call }); controller.mount(root); await flush();
    expect(root.textContent).toContain('could not be loaded'); expect(root.textContent).not.toContain('No saved PDF or Word documents were found');
    expect(call).toHaveBeenCalledTimes(2); controller.dispose();
  });
});
