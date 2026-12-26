// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { fixtureId as id } from './campaign-cv-draft.test-fixture';
import { sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import { createNativeSavedPacketCvService } from './native-saved-campaign-packet-cv';
import { savedPacketCvDraftFixture, savedPacketCvFixture } from './saved-campaign-packet-cv.test-fixture';
import { mountSavedPacketFixture } from './saved-packet-cv-mounted.test-fixture';

const disposals: Array<() => void> = [];
afterEach(() => {
  for (const dispose of disposals.splice(0)) dispose();
  Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__');
  document.body.replaceChildren();
});

const editedProject = 'Printed labels for this vacancy.';
const read = 'read_saved_campaign_packet_cv', compare = 'compare_saved_campaign_packet_cv_text';

function packetAfterSectionChange(saved: 'before' | 'after', now: 'before' | 'after') {
  const { context, publication, candidate, original, matched } = savedPacketCvDraftFixture();
  const views = sectionRestoreFixture(context);
  const { root, before, after } = views;
  for (const view of [before, after]) view.binding.scope.publication = publication;
  for (const review of [root, before.review, after.review]) review.draft.eligibility.observationRevision = publication;
  const prior = views[saved], current = views[now];
  const { reference, review } = original;
  reference.packet.binding.localPreparation = 'edited_cv';
  prior.review.state = 'saved';
  prior.review.document = structuredClone(review.document);
  Object.assign(review, structuredClone(prior.review));
  const { draft } = review;
  const packetSections = { draftId: prior.binding.draftId, root: structuredClone(prior.root) };
  delete draft.sectionMembership;
  if (saved === 'before') delete draft.authoredWording;
  Object.assign(draft, { packetSections });
  matched.paragraphs = draft.paragraphs.map(({ text, provenance }, index) => ({
    style: index === 0 ? 'title' : 'body', text, source: provenance, equivalent: false,
  }));
  const call = vi.fn(async (command: string, _args?: Record<string, unknown>) => {
    switch (command) {
      case read: return structuredClone(original);
      case compare: return structuredClone(matched);
      case 'manage_goal_packet_candidate': return structuredClone(candidate);
      case 'read_campaign_cv_draft': return structuredClone(current);
      case 'list_campaign_materials': return { reviews: [structuredClone(root)], nextBefore: null };
      default: throw new Error('Unexpected request');
    }
  });
  return { original, matched, packetSections, call, current, service: createNativeSavedPacketCvService(call) };
}

it.each(['before', 'after'] as const)('compares the same saved revision %s restoration without exposing the editor record', async when => {
  const { original, matched, call, current, service } = packetAfterSectionChange(when, when);
  expect(await service.read(original.reference)).toEqual(original);
  expect(await service.compare(original)).toEqual(matched);
  expect(call.mock.calls.map(([command]) => command)).toEqual([read, compare]);
  expect(JSON.stringify(matched)).not.toContain('sectionMembership');
  expect(JSON.stringify(matched).includes(editedProject)).toBe(when === 'after');
  expect(await service.compareDraft!(original, () => true)).toMatchObject({
    state: 'ready', revision: current.head.ordinal, sections: { kind: 'compared', changes: [] },
  });
});

it('refuses the sole local CV if its included facts lost all traces of the excluded edit', async () => {
  const { original, service, call } = packetAfterSectionChange('before', 'before');
  expect(original.review.draft.authoredWording).toBeUndefined();
  expect(Reflect.deleteProperty(original.review.draft, 'packetSections')).toBe(true);
  expect(await service.read(original.reference)).toEqual({ state: 'unavailable', reason: 'review_unconfirmed' });
  expect((await service.compare(original)).state).toBe('unavailable');
  expect(call.mock.calls.map(([command]) => command)).toEqual([read]);
});

it('does not use a different uploaded CV as proof of the local edit', async () => {
  const { confirmed } = savedPacketCvFixture();
  const { binding } = confirmed.reference.packet;
  binding.localPreparation = 'edited_cv';
  binding.members[0].filename = 'Other resume.pdf';
  const service = createNativeSavedPacketCvService(async () => structuredClone(confirmed));
  expect(await service.read(confirmed.reference)).toEqual({ state: 'unavailable', reason: 'review_unconfirmed' });
});

it('shows a restored contribution only on the current side after choosing to compare', async () => {
  const { original, matched, service } = packetAfterSectionChange('before', 'after');
  expect(await service.compareDraft!(original, () => true)).toMatchObject({
    state: 'ready', revision: 4, sections: { kind: 'compared', changes: [
      { earlier: null, current: { paragraphs: [editedProject] } },
    ] },
  });
  expect(JSON.stringify(await service.read(original.reference))).not.toContain(editedProject);
  expect(await service.compare(original)).toEqual(matched);
  expect(JSON.stringify(matched)).not.toContain(editedProject);
});

it.each(['other draft', 'other root', 'substitution'] as const)(
  'holds the current comparison when it cannot identify the original selected sections because of %s', async which => {
    const { original, service, packetSections } = packetAfterSectionChange('before', 'before');
    if (which === 'other draft') packetSections.draftId = id(922);
    if (which === 'other root') packetSections.root.reviewDigest = '9'.repeat(64);
    if (which === 'substitution') original.review.draft.facts[0].source = 'Different synthetic notes';
    expect((await service.read(original.reference)).state).toBe('confirmed');
    expect((await service.compareDraft!(original, () => true)).state).toBe('draft_unavailable');
  });

it.each(['scope', 'operation', 'extra field', 'root', 'draft', 'overlay', 'hidden edit', 'editor'] as const)(
  'rejects a malformed selection before displaying the packet because of %s', async kind => {
    const { original, packetSections, service } = packetAfterSectionChange('after', 'after');
    const { draft } = original.review;
    if (kind === 'scope') delete original.reference.packet.binding.localPreparation;
    if (kind === 'operation') delete draft.request.operationId;
    if (kind === 'extra field') Object.assign(packetSections, { omitted: ['Private draft note'] });
    if (kind === 'root') packetSections.root = original.review.operation;
    if (kind === 'draft') packetSections.draftId = 'invalid';
    if (kind === 'overlay') packetSections.draftId = id(981);
    if (kind === 'hidden edit') draft.authoredWording!.edits[0].anchor.factRevision = id(982);
    if (kind === 'editor') Object.assign(draft, { sectionMembership: {} });
    expect((await service.read(original.reference)).state).toBe('unavailable');
  });

function selectedPacket(keep: 'both' | 'second' | 'narrative') {
  const data = savedPacketCvFixture();
  const { packet, review, matched, records } = data;
  const { draft } = review;
  packet.binding.localPreparation = 'edited_cv';
  const packetSections = { draftId: id(501), root: records[0].operation };
  Object.assign(draft, { packetSections });
  draft.facts[0].source = 'Earlier stock notes';
  if (keep !== 'both') {
    const removed = keep === 'second' ? 1 : 2;
    draft.facts.splice(0, removed);
    draft.request.facts.splice(0, removed);
    draft.paragraphs.splice(2, removed);
    matched.paragraphs.splice(2, removed);
  }
  return { data, packetSections };
}

it.each([['Direct', 'second'], ['Agent', 'second'], ['Direct', 'narrative'], ['Agent', 'both']] as const)(
  'reads only the saved choices from %s with %s included and preserves the letter', async (entry, keep) => {
    const { data } = selectedPacket(keep);
    const original = structuredClone(data.packet);
    const f = mountSavedPacketFixture(disposals, { data });
    await f.open(entry);
    expect(f.root.textContent).toContain('Local preparation only');
    expect(f.root.textContent).not.toContain('with edited wording.');
    expect(f.button('Review application channels')).toBeUndefined();
    expect(f.button('Use packet for Gmail review')).toBeUndefined();
    await f.press('Compare saved text');
    await vi.waitFor(() => expect(f.root.textContent).toContain('Text matches'));
    const action = await f.press('Review sources');
    const sources = await vi.waitFor(() => {
      const panel = f.root.querySelector('[data-packet-cv-sources]');
      expect(panel).toBeTruthy();
      return panel!;
    });
    expect(sources.querySelectorAll('section')).toHaveLength(1 + data.review.draft.facts.length);
    expect(sources.textContent).toContain('Original narrative.');
    expect(sources.textContent!.includes('Earlier stock notes')).toBe(keep === 'both');
    expect(sources.textContent!.includes('Earlier stock count')).toBe(keep !== 'narrative');
    await f.press('Back to saved CV');
    expect(document.activeElement).toBe(action);
    expect(data.packet).toEqual(original);
    expect(f.commands().map(([command]) => command)).toEqual([read, compare, read]);
    f.prohibitWrites();
  });

it.each(['same', 'other draft', 'other root'] as const)(
  'keeps a passive inspection on the selected section lineage with %s', async which => {
    const { data, packetSections } = selectedPacket('second');
    if (which === 'other draft') packetSections.draftId = id(811);
    if (which === 'other root') packetSections.root = { ...packetSections.root, reviewDigest: '4'.repeat(64) };
    const f = mountSavedPacketFixture(disposals, { data });
    f.checks.mockResolvedValue({ state: 'reserved', binding: f.binding });
    await f.open('Direct');
    await f.press('Check inspection record');
    await vi.waitFor(() => expect(f.root.textContent).toContain(which === 'same' ? 'Inspection reserved for this version' : 'Unconfirmed'));
    expect(f.checks).toHaveBeenCalledTimes(which === 'same' ? 1 : 0);
    expect(f.files).toHaveBeenCalledTimes(1);
    f.prohibitWrites();
  });
