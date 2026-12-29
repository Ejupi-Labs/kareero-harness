// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { validDraftSaveHistory } from './campaign-cv-draft';
import { fixtureId as id } from './campaign-cv-draft.test-fixture';
import { createCampaignPacket, validGoalReceipt, type CampaignPacketService } from './campaign-document-packet';
import { createNativeSavedPacketCvService } from './native-saved-campaign-packet-cv';
import { savedPacketCvDraftFixture, savedPacketCvFixture } from './saved-campaign-packet-cv.test-fixture';

const savedWords = 'Recorded the stock count at closing.';
const reader = 'read_saved_campaign_packet_cv';
const compare = 'compare_saved_campaign_packet_cv_text';
const disposals: Array<() => void> = [];
afterEach(() => {
  for (const dispose of disposals.splice(0)) dispose();
  document.body.replaceChildren();
});

function authoredFile() {
  const data = structuredClone(savedPacketCvDraftFixture());
  const { original, prior, current, matched, candidate } = data;
  const { review, reference } = original, { draft } = review;
  const revision = { operationId: id(242), reviewDigest: '4'.repeat(64) };
  review.operation = revision;
  draft.request.operationId = revision.operationId;
  const fact = draft.facts[0];
  const anchor = { factId: fact.id, factRevision: fact.revision, emittedOrdinal: 2 };
  draft.authoredWording = { version: '1', draftId: prior.binding.draftId, root: prior.root,
    edits: [{ anchor, text: savedWords, confirmedSourceDigest: 'd'.repeat(64), originalTextSha256: 'e'.repeat(64) }] };
  draft.paragraphs[2].text = matched.paragraphs[2].text = savedWords;
  const packet = reference.packet;
  Object.assign(packet.binding, { localPreparation: 'edited_cv' });
  const digest = '2'.repeat(64);
  current.previous = { ...prior.head, operation: revision, ordinal: 2, parent: prior.root, authoredWordingDigest: digest };
  current.head = { ...current.head, operation: { operationId: id(243), reviewDigest: '6'.repeat(64) },
    ordinal: 3, parent: revision, authoredWordingDigest: digest };
  current.review.operation = current.head.operation;
  current.review.draft.request.operationId = current.head.operation.operationId;
  current.review.draft.authoredWording = structuredClone(draft.authoredWording);
  current.review.draft.paragraphs.at(-1)!.text = savedWords;
  const call = vi.fn(async (command: string, _args?: Record<string, unknown>) => {
    switch (command) {
      case reader: return structuredClone(original);
      case compare: return structuredClone(matched);
      case 'manage_goal_packet_candidate': return structuredClone(candidate);
      case 'read_campaign_cv_draft': return structuredClone(current);
      default: throw new Error('Unexpected request');
    }
  });
  return { ...data, packet, fact, call, service: createNativeSavedPacketCvService(call) };
}

function reorderedExport() {
  const data = authoredFile();
  const { current, original, matched } = data;
  // The actual draft lookup returns the current and previous revisions plus
  // the retained order request. The earlier wording editor has its own history.
  const exported = structuredClone(current.head);
  original.review.operation = exported.operation;
  original.review.draft = structuredClone(current.review.draft);
  matched.paragraphs = original.review.draft.paragraphs.map(({ text, provenance }, index) => ({
    style: index === 0 ? 'title' : 'body', text, source: provenance, equivalent: false,
  }));
  current.requests.saves.push({
    request: { requestId: id(770), parent: exported.parent!, binding: current.binding, intent: { kind: 'reorder' }, order: exported.order },
    payloadDigest: 'a'.repeat(64), outcome: { state: 'committed', revision: exported },
  });
  const later = 'Recorded the stock count before the next shift.';
  current.previous = exported;
  current.head = { ...exported, ordinal: 4, parent: exported.operation, authoredWordingDigest: '4'.repeat(64),
    operation: { operationId: id(244), reviewDigest: '9'.repeat(64) } };
  current.review.operation = current.head.operation;
  current.review.draft.request.operationId = current.head.operation.operationId;
  current.review.draft.authoredWording!.edits[0].text = later;
  current.review.draft.paragraphs.at(-1)!.text = later;
  current.review.contentDigest = '9'.repeat(64);
  return { ...data, later, exported };
}

it('compares a saved reorder after another edit without guessing the order of the first revision', async () => {
  const { original, service, later } = reorderedExport();
  expect(await service.compareDraft!(original, () => true)).toMatchObject({
    state: 'ready', revision: 4, sections: { kind: 'compared', changes: [
      { earlier: { paragraphs: ['Checked stock.', savedWords] },
        current: { paragraphs: ['Checked stock.', later] }, wording: true, moved: false },
    ] },
  });
});

it.each(['known root', 'known parent', 'different root order'] as const)(
  'requires an actual change of order with a %s', async which => {
    const { current, original, service, exported, prior } = reorderedExport();
    const order = which === 'different root order' ? prior.head.order : exported.order;
    const revision = which === 'known parent'
      ? { ...prior.head, parent: current.root, ordinal: 2, operation: exported.parent!, authoredWordingDigest: exported.authoredWordingDigest, order }
      : { ...prior.head, order };
    current.requests.saves.push({
      request: { requestId: id(771), parent: revision.operation, binding: current.binding, intent: { kind: 'reorder' }, order },
      payloadDigest: 'c'.repeat(64), outcome: { state: 'unchanged', revision },
    });
    const result = await service.compareDraft!(original, () => true);
    expect(result.state).toBe(which === 'different root order' ? 'ready' : 'draft_unavailable');
  });

it('rejects a supposed committed move of a single known group even without the parent order', () => {
  const { current, exported } = reorderedExport();
  const only = exported.order.slice(0, 1);
  current.head.order = only;
  exported.order = only;
  current.requests.saves[0].request.order = only;
  expect(validDraftSaveHistory(current, current.requests.saves)).toBe(false);
});

describe('the saved edited CV in a local Campaign packet', () => {
  it('compares the actual edited occurrence with the file and then with a later reorder', async () => {
    const { original, matched, fact, service, call } = authoredFile();
    expect(await service.read(original.reference)).toEqual(original);
    expect(await service.compare(original)).toEqual(matched);
    expect(fact.contribution).toBe('Checked stock.\nRecorded the count.');
    expect(await service.compareDraft!(original, () => true)).toMatchObject({
      state: 'ready', revision: 3, sections: { kind: 'compared', changes: [
        { moved: true, wording: false, earlier: { paragraphs: ['Checked stock.', savedWords] } },
        { moved: true }, { moved: true },
      ] },
    });
    expect(call.mock.calls.map(([name]) => name)).toEqual([reader, compare, reader, 'manage_goal_packet_candidate',
      'read_campaign_cv_draft', compare, reader, 'read_campaign_cv_draft', 'manage_goal_packet_candidate']);
  });

  it('keeps an ordinary CV readable in a mixed local packet', async () => {
    const { confirmed } = savedPacketCvFixture();
    Object.assign(confirmed.reference.packet.binding, { localPreparation: 'edited_cv' });
    const service = createNativeSavedPacketCvService(async () => structuredClone(confirmed));
    expect(await service.read(confirmed.reference)).toEqual(confirmed);
  });

  it.each(['missing marker', 'extra field', 'wrong source', 'wrong occurrence', 'unapplied edit', 'membership', 'own root'] as const)(
    'refuses a crossed original with %s', async which => {
      const { packet, original, service } = authoredFile();
      const { draft } = original.review, overlay = draft.authoredWording!;
      if (which === 'missing marker') Reflect.deleteProperty(packet.binding, 'localPreparation');
      if (which === 'extra field') Object.assign(overlay, { selected: true });
      if (which === 'wrong source') overlay.edits[0].anchor.factRevision = id(999);
      if (which === 'wrong occurrence') overlay.edits[0].anchor.emittedOrdinal = 1;
      if (which === 'unapplied edit') draft.paragraphs[2].text = 'Recorded the count.';
      if (which === 'membership') Object.assign(draft, { sectionMembership: {} });
      if (which === 'own root') overlay.root = original.review.operation;
      expect((await service.read(original.reference)).state).toBe('unavailable');
    });

  it.each([null, 'mail', '', false, undefined])('will not normalize an invalid local scope %s', async marker => {
    const { original, packet, service, call } = authoredFile();
    Object.assign(packet.binding, { localPreparation: marker });
    expect(validGoalReceipt(packet, original.reference.entry.goalId)).toBe(false);
    expect((await service.read(original.reference)).state).toBe('unavailable');
    expect(call).not.toHaveBeenCalled();
  });

  it('only admits the scope for a Campaign with a CV', () => {
    const { original, packet } = authoredFile();
    const panta = structuredClone(packet);
    delete panta.binding.campaignId;
    panta.binding.pantaContextId = id(912);
    const goal = original.reference.entry.goalId;
    expect(validGoalReceipt(panta, goal)).toBe(false);
    packet.binding.members.shift();
    expect(validGoalReceipt(packet, goal)).toBe(false);
  });

  it.each(['email', 'channels', 'lost restriction'] as const)(
    'keeps the explicit local Save separate from %s', async route => {
      const { packet, context, original } = authoredFile();
      const reviewed = { ...packet, state: 'reviewed' as const };
      const saved = structuredClone(packet);
      if (route === 'lost restriction') Reflect.deleteProperty(saved.binding, 'localPreparation');
      const available = <T>(value: T) => ({ outcome: 'available' as const, value });
      const service: CampaignPacketService = {
        documents: vi.fn().mockResolvedValue(available({ documents: [original.review.document], nextBefore: null })),
        list: vi.fn().mockResolvedValueOnce(available({ packets: [reviewed], nextBefore: null }))
          .mockResolvedValue(available({ packets: [saved], nextBefore: null })),
        review: vi.fn(), present: vi.fn().mockResolvedValue(available(reviewed)),
        save: vi.fn().mockResolvedValue(available(saved)), check: vi.fn(),
      };
      const contact = vi.fn(), root = document.body.appendChild(document.createElement('main'));
      const controller = createCampaignPacket({ context, service, onBack: vi.fn(), onReviewEmail: contact,
        onReviewDelivery: route === 'email' ? undefined : contact });
      controller.mount(root); disposals.push(controller.dispose);
      async function activate(title: string) {
        const action = await vi.waitFor(() => {
          const button = Array.from(root.querySelectorAll('button')).find(b => b.textContent === title);
          expect(button).toBeTruthy();
          return button!;
        });
        action.focus(); action.click();
      }
      await activate('Open review');
      await vi.waitFor(() => expect(root.textContent).toContain('Local preparation only'));
      expect(service.save).not.toHaveBeenCalled();
      await activate('Save this packet');
      await vi.waitFor(() => expect(service.save).toHaveBeenCalledWith(packet.operation));
      await new Promise(resolve => setTimeout(resolve, 0));
      if (route === 'lost restriction') expect(root.textContent).not.toContain('Packet saved on this device');
      else {
        await vi.waitFor(() => expect(service.list).toHaveBeenCalledTimes(2));
        expect(root.textContent).toContain('Packet saved on this device');
        expect(root.textContent).toContain('Local preparation only');
        expect(root.textContent).not.toContain('Conflicting packet details');
        expect(root.textContent).not.toContain('This packet could not be verified');
      }
      expect(root.querySelector('[data-packet-focus="review-gmail"], [data-packet-focus="review-delivery"]')).toBeNull();
      expect(contact).not.toHaveBeenCalled();
    });
});
