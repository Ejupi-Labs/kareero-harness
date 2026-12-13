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
  it('opens local fact-based preparation from the adopted packet and returns focus', async () => {
    const calls: string[] = [];
    const call = vi.fn(async (command: string, _args: Record<string, unknown>) => {
      calls.push(command);
      if (command === 'list_career_documents') return { documents: [doc], nextBefore: null };
      if (command === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
      if (command === 'list_profile_facts') return { facts: [] };
      if (command === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (command === 'read_campaign_cv_draft') return null;
      throw new Error('unexpected command');
    });
    const root = document.createElement('main'); document.body.append(root);
    const controller = createNativeCampaignPacket({ context, onBack: vi.fn(), call }); controller.mount(root); await flush();
    expect(calls).toEqual(['list_career_documents', 'list_campaign_document_packets']);
    const open = root.querySelector<HTMLButtonElement>('[data-packet-focus="prepare-material"]')!; open.focus(); open.click(); await flush();
    expect(root.textContent).toContain('does not use a model'); expect(calls).toContain('list_profile_facts');
    expect(calls.some(name => name === 'review_campaign_material' || name === 'save_campaign_material')).toBe(false);
    root.querySelector<HTMLButtonElement>('[data-material-focus="back"]')!.click(); await flush();
    expect((document.activeElement as HTMLElement).dataset.packetFocus).toBe('prepare-material'); controller.dispose();
  });
  it('returns a reviewed local document to the packet alongside an unchanged original', async () => {
    const fact = { id: id(10), revision: id(11), kind: 'employment', contribution: 'Organised inventory.', source: 'Synthetic note', confirmedAt: '2026-12-01T09:00:00.000Z' };
    let operation: { operationId: string; reviewDigest: string };
    const created = { fileVersionId: id(13), filename: 'Cover letter.docx', format: 'docx', interpretation: 'document', byteLength: 200, contentDigest: '2'.repeat(64), parentVersionId: null };
    let hasCreated = false;
    const call = vi.fn(async (command: string, args: Record<string, unknown>) => {
      if (command === 'list_career_documents') return { documents: hasCreated ? [doc, created] : [doc], nextBefore: null };
      if (command === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
      if (command === 'list_profile_facts') return { facts: [fact] };
      if (command === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (command === 'read_campaign_cv_draft') return null;
      if (command === 'review_campaign_material') { const input = args.input as { operationId: string }; operation = { operationId: input.operationId, reviewDigest: '1'.repeat(64) }; return { operation, contentDigest: created.contentDigest, state: 'reviewed', document: null, draft: { request: input, facts: [fact], paragraphs: [{ text: 'Synthetic opportunity', provenance: { kind: 'opportunity' } }, { text: fact.contribution, provenance: { kind: 'fact', id: fact.id, revision: fact.revision } }], eligibility: review.binding.eligibility, source: review.binding.source } }; }
      if (command === 'save_campaign_material') { expect(args.input).toEqual({ operation }); hasCreated = true; return { operation, document: created }; }
      if (command === 'review_campaign_document_packet') return { ...review, binding: { ...review.binding, members: (args.input as { members: unknown }).members } };
      throw new Error('unexpected command');
    });
    const root = document.createElement('main'); document.body.append(root);
    const controller = createNativeCampaignPacket({ context, onBack: vi.fn(), call }); controller.mount(root); await flush();
    root.querySelector<HTMLButtonElement>('[data-packet-focus="prepare-material"]')!.click(); await flush();
    const lang = root.querySelector<HTMLInputElement>('[data-material-focus="language"]')!; lang.value = 'en'; lang.dispatchEvent(new Event('input')); root.querySelector<HTMLInputElement>(`[data-material-focus="fact-${fact.id}"]`)!.click(); root.querySelector<HTMLButtonElement>('[data-material-focus="review"]')!.click(); await flush();
    root.querySelector<HTMLButtonElement>('[data-material-focus="save"]')!.click(); await flush();
    root.querySelector<HTMLButtonElement>('[data-material-focus="back"]')!.click(); await flush();
    root.querySelector<HTMLInputElement>(`[data-packet-focus="doc-${doc.fileVersionId}"]`)!.click();
    let role = root.querySelector<HTMLSelectElement>(`[data-packet-focus="role-${doc.fileVersionId}"]`)!; role.value = 'cv'; role.dispatchEvent(new Event('change'));
    root.querySelector<HTMLInputElement>(`[data-packet-focus="doc-${created.fileVersionId}"]`)!.click();
    role = root.querySelector<HTMLSelectElement>(`[data-packet-focus="role-${created.fileVersionId}"]`)!; role.value = 'cover_letter'; role.dispatchEvent(new Event('change'));
    root.querySelector<HTMLButtonElement>('[data-packet-focus="start"]')!.click(); await flush();
    expect(call).toHaveBeenCalledWith('review_campaign_document_packet', { input: { ...context, members: [member, { role: 'cover_letter', fileVersionId: created.fileVersionId, filename: created.filename, contentDigest: created.contentDigest }] } });
    expect(root.textContent).toContain(`Version ${doc.fileVersionId}`); expect(root.textContent).toContain(`Version ${created.fileVersionId}`); controller.dispose();
  });
});

it.each(['Campaign', 'Panta'])('keeps the exact %s file choice across a document preparation return', async entry => {
  const scope = entry === 'Campaign' ? context : {
    pantaContextId: id(15), assessmentId: context.assessmentId, selection: context.selection,
  };
  const cv = { ...doc, filename: 'CV variant.docx', format: 'docx' };
  const copy = { ...cv, fileVersionId: id(35), duplicateOf: cv.fileVersionId };
  let files = [cv, copy];
  const call = vi.fn(async (command: string, args: Record<string, unknown>) => {
    if (command === 'list_career_documents') return { documents: files, nextBefore: null };
    if (command === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
    if (command === 'list_profile_facts') return { facts: [] };
    if (command === 'list_campaign_materials') return { reviews: [], nextBefore: null };
    if (command === 'read_campaign_cv_draft') return null;
    if (command === 'review_campaign_document_packet') return {
      ...review, binding: { ...scope, members: (args.input as { members: unknown }).members,
        source: review.binding.source, eligibility: review.binding.eligibility },
    };
    throw new Error('Unexpected command ' + command);
  });
  const host = document.createElement('main'); document.body.append(host);
  const controller = createNativeCampaignPacket({ context: scope, onBack: vi.fn(), call });
  const control = (key: string) => host.querySelector<HTMLButtonElement>(`[data-packet-focus="${key}"]`)!;
  try {
    controller.mount(host); await flush();
    control('doc-' + copy.fileVersionId).click();
    const select = () => host.querySelector<HTMLSelectElement>(`[data-packet-focus="role-${copy.fileVersionId}"]`)!;
    select().value = 'other'; select().dispatchEvent(new Event('change'));
    control('prepare-material').click(); await flush();
    files = [copy, cv];
    host.querySelector<HTMLButtonElement>('[data-material-focus="back"]')!.click(); await flush();
    expect(document.activeElement).toBe(control('prepare-material'));
    expect(select().value).toBe('other');
    expect(host.textContent).toContain(copy.fileVersionId);
    expect(call.mock.calls.some(([name]) => name.startsWith('review_'))).toBe(false);
    control('start').click(); await flush();
    expect(call).toHaveBeenCalledWith('review_campaign_document_packet', { input: { ...scope,
      members: [{ fileVersionId: copy.fileVersionId, role: 'other', filename: copy.filename, contentDigest: copy.contentDigest }] } });
    expect(call.mock.calls.every(([name]) => !name.startsWith('save_'))).toBe(true);
  } finally { controller.dispose(); }
});
