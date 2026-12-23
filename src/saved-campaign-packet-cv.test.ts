// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { createNativeCampaignPacket } from './native-campaign-document-packet';
import { createNativeSavedPacketCvService } from './native-saved-campaign-packet-cv';
import { draftContext, draftFixture, draftIdentity, fixtureId as id } from './campaign-cv-draft.test-fixture';
import type { PacketContext, PacketMember, PacketReceipt } from './campaign-document-packet';
import type { MaterialReview } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';

const read = 'read_saved_campaign_packet_cv';
const compare = 'compare_saved_campaign_packet_cv_text';
const flush = async () => { for (let i = 0; i < 15; i++) await Promise.resolve(); };
const mounted: Array<{ dispose(): void }> = [];
afterEach(() => {
  mounted.splice(0).forEach(view => view.dispose());
  document.getSelection()?.removeAllRanges(); document.body.replaceChildren(); vi.useRealTimers();
});
const action = (host: HTMLElement, label: string) => [...host.querySelectorAll<HTMLButtonElement>('button')].find(node => node.textContent === label);
function press(node: HTMLButtonElement | undefined) { expect(node).toBeTruthy(); node!.focus(); node!.click(); }
function deferred() { let settle!: (value: unknown) => void; return { response: new Promise<unknown>(resolve => { settle = resolve; }), deliver: (value: unknown) => settle(value) }; }

function fixture() {
  const active = structuredClone(draftContext);
  const earlier: PacketContext = { ...active, assessmentId: id(401), selection: { ...active.selection, revision: '2'.repeat(64), postingIndex: 7 } };
  const records = [1, 2].map(ordinal => {
    const review = structuredClone(draftFixture(earlier, draftIdentity, ordinal).review);
    const observation = { ...review.draft.eligibility.observationRevision, sourceUrl: 'https://example.test/position',
      apiUrl: 'https://example.test/observation', title: 'Warehouse role', observedAt: 123, organization: null, location: null };
    review.draft.eligibility.observationRevision = observation;
    Object.assign(review.draft.eligibility, { interpretationId: id(407) });
    review.draft.source.officialSource = { ...draftIdentity, verificationId: observation.verificationId,
      responseSha256: observation.responseSha256, contentSha256: observation.contentSha256, textSha256: observation.textSha256 };
    Object.assign(review.draft.source, { goalTitle: 'Earlier goal', listingId: earlier.selection.vacancyId, provider: 'official_campaign',
      postingIndex: earlier.selection.postingIndex, observedAt: '2026-12-01T09:00:00.000Z', lastCheckedAt: null,
      referenceState: 'observed', advertisedType: null });
    // Distinct fact occurrences deliberately use identical words, including a canonical spelling.
    const facts = review.draft.facts.slice(0, 2);
    facts[0].contribution = facts[1].contribution = 'Café stock.';
    facts[0].source = 'Earlier stock notes'; facts[1].source = 'Earlier stock count';
    review.draft.facts = facts;
    review.draft.request.facts = facts.map(f => ({ id: f.id, revision: f.revision, wording: f.contribution }));
    review.draft.request.narrative = { fileVersionId: id(408), contentDigest: '4'.repeat(64), excerpt: 'Original narrative.' };
    review.draft.paragraphs = [{ text: review.draft.source.listingTitle, provenance: { kind: 'opportunity' } },
      { text: 'Original narrative.', provenance: { kind: 'narrative', fileVersionId: id(408), contentDigest: '4'.repeat(64) } },
      ...facts.map(f => ({ text: f.contribution, provenance: { kind: 'fact' as const, id: f.id, revision: f.revision } }))];
    review.document = { fileVersionId: id(410 + ordinal), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
      contentDigest: review.contentDigest, byteLength: 3015, duplicateOf: ordinal === 2 ? id(411) : null, parentVersionId: null };
    review.state = 'saved';
    return review as MaterialReview & { document: SavedDocument };
  });
  const other: SavedDocument = { fileVersionId: id(413), filename: 'Cover letter.docx', format: 'docx', interpretation: 'document', contentDigest: '3'.repeat(64), byteLength: 101, duplicateOf: null, parentVersionId: null };
  const member = (file: SavedDocument, role: PacketMember['role']): PacketMember => ({ role, fileVersionId: file.fileVersionId, filename: file.filename, contentDigest: file.contentDigest });
  const packet: PacketReceipt = { operation: { packetVersionId: id(415), reviewDigest: '1'.repeat(64) }, state: 'saved',
    binding: { ...earlier, eligibility: records[0].draft.eligibility, source: records[0].draft.source,
      members: [member(records[0].document, 'cv'), member(other, 'cover_letter'), member(records[1].document, 'cv')] } };
  const reference = { packet, memberIndex: 2, entry: { goalId: active.selection.goalId, campaignId: active.campaignId!, vacancyId: active.selection.vacancyId } };
  const review = records[1];
  const confirmed = { state: 'confirmed' as const, reference, review };
  const paragraphs = review.draft.paragraphs.map(({ text, provenance }, index) => ({ style: index === 0 ? 'title' : 'body',
    text: index === 3 ? text.normalize('NFD') : text, source: provenance, equivalent: index === 3 }));
  const matched = { state: 'matches' as const, reference, review, paragraphs };
  return { active, earlier, records, other, packet, reference, review, confirmed, matched };
}

it('pins the full native packet reference and original material operation through both passive requests', async () => {
  const { reference, review, confirmed, matched } = fixture();
  const call = vi.fn(async (command: string) => command === read ? confirmed : matched);
  const service = createNativeSavedPacketCvService(call);
  const opened = await service.read(reference);
  expect(opened).toEqual(confirmed);
  if (opened.state !== 'confirmed') throw new Error('Unconfirmed original');
  expect(await service.compare(opened)).toEqual(matched);
  expect(call.mock.calls).toEqual([[read, { input: reference }], [compare, { input: { reference, material: { operation: review.operation, document: review.document } } }]]);
});

it('refuses crossed receipt fields, original versions, changed source, malformed review and noncanonical comparison', async () => {
  const { reference, confirmed, matched, records } = fixture();
  const crossed = [
    { ...confirmed, reference: { ...reference, memberIndex: 0 } },
    { ...confirmed, reference: { ...reference, entry: { ...reference.entry, campaignId: id(999) } } },
    { ...confirmed, reference: { ...reference, packet: { ...reference.packet, binding: { ...reference.packet.binding, members: [...reference.packet.binding.members].reverse() } } } },
    { ...confirmed, review: records[0] },
    { ...confirmed, review: { ...confirmed.review, extra: null } },
    { ...confirmed, review: { ...confirmed.review, document: { ...confirmed.review.document, parentVersionId: id(900) } } },
    { ...confirmed, review: { ...confirmed.review, draft: { ...confirmed.review.draft, eligibility: { ...confirmed.review.draft.eligibility, interpretationId: id(900) } } } },
    { ...confirmed, review: { ...confirmed.review, draft: { ...confirmed.review.draft, source: { ...confirmed.review.draft.source, listingTitle: 'Another listing' } } } },
  ];
  for (const response of crossed) {
    const service = createNativeSavedPacketCvService(vi.fn().mockResolvedValue(response));
    expect((await service.read(reference)).state).toBe('unavailable');
  }
  const invalidParagraphs = [
    { ...matched.paragraphs[3], text: 'A different sentence.', equivalent: true },
    { ...matched.paragraphs[3], text: matched.paragraphs[3].text, equivalent: false },
    { ...matched.paragraphs[3], source: matched.paragraphs[2].source },
    { ...matched.paragraphs[3], style: 'heading' },
    { ...matched.paragraphs[3], extra: 'unexpected' },
  ];
  for (const changed of invalidParagraphs) {
    const service = createNativeSavedPacketCvService(vi.fn().mockResolvedValue({ ...matched, paragraphs: [...matched.paragraphs.slice(0, 3), changed] }));
    expect((await service.compare(confirmed)).state).toBe('unavailable');
  }
  for (const [issue, paragraph] of [['changed', 2], ['missing', 4], ['unexpected', 5]]) {
    const reply = { state: 'different', reference, review: confirmed.review, issue, paragraph };
    const service = createNativeSavedPacketCvService(vi.fn().mockResolvedValue(reply));
    expect(await service.compare(confirmed)).toEqual(reply);
  }
  const outOfBounds = createNativeSavedPacketCvService(vi.fn().mockResolvedValue({ state: 'different', reference, review: confirmed.review, issue: 'unexpected', paragraph: 1 }));
  expect((await outOfBounds.compare(confirmed)).state).toBe('unavailable');
});

function mount(overrides?: (command: string, args: Record<string, unknown>) => unknown, variant: 'earlier' | 'reviewed' | 'panta' | 'active' = 'earlier') {
  const data = fixture();
  let context = data.active, packet = structuredClone(data.packet);
  if (variant === 'reviewed') packet.state = 'reviewed';
  if (variant === 'reviewed' || variant === 'active') context = data.earlier;
  if (variant === 'panta') {
    context = { assessmentId: data.earlier.assessmentId, selection: data.earlier.selection, pantaContextId: id(450) };
    delete packet.binding.campaignId; packet.binding.pantaContextId = context.pantaContextId;
  }
  const call = vi.fn(async (command: string, args: Record<string, unknown>) => {
    const overridden = overrides?.(command, args);
    if (overridden !== undefined) return overridden;
    if (command === 'list_career_documents') return { documents: [...data.records.map(item => item.document), data.other], nextBefore: null };
    if (command === 'list_campaign_document_packets') return { packets: [packet], nextBefore: null };
    if (command === 'present_campaign_document_packet') return packet;
    if (command === read) return data.confirmed;
    if (command === compare) return data.matched;
    throw Error('Unexpected command');
  });
  const host = document.body.appendChild(document.createElement('main')), announce = vi.fn(), channel = vi.fn();
  const controller = createNativeCampaignPacket({ context, onBack: vi.fn(), onReviewDelivery: channel, announce, call });
  mounted.push(controller); controller.mount(host);
  return { ...data, host, call, announce, channel, controller, context, packet };
}
function readers(host: HTMLElement) { return [...host.querySelectorAll<HTMLButtonElement>('button')].filter(node => node.textContent === 'Read saved CV'); }

it.each(['earlier', 'active'] as const)('opens the exact %s saved Campaign member, compares selectable paragraphs and returns to it without another packet decision', async variant => {
  const data = mount(undefined, variant); await flush();
  press(action(data.host, variant === 'earlier' ? 'View saved packet' : 'Open review')); await flush();
  expect(readers(data.host)).toHaveLength(2); expect(data.call.mock.calls.some(([name]) => name === read)).toBe(false);
  const otherChoice = data.host.querySelector<HTMLInputElement>(`[data-packet-focus="doc-${data.other.fileVersionId}"]`)!
  // The earlier saved packet remains an independently displayed record.
  expect(otherChoice.checked).toBe(false);
  const chosen = readers(data.host)[1]; expect(chosen.getAttribute('aria-label')).toContain(data.review.document.fileVersionId);
  expect(chosen.getAttribute('aria-label')).toContain('CV variant.docx');
  press(chosen); await flush();
  expect(data.call).toHaveBeenCalledWith(read, { input: data.reference });
  expect(data.host.textContent).toContain(data.packet.operation.packetVersionId);
  expect(data.host.textContent).toContain(data.review.document.contentDigest);
  expect(data.host.textContent).toContain(data.review.operation.operationId);
  press(action(data.host, 'Compare saved text')); await flush();
  expect(data.call).toHaveBeenCalledWith(compare, { input: { reference: data.reference, material: { operation: data.review.operation, document: data.review.document } } });
  const words = [...data.host.querySelectorAll<HTMLElement>('[data-saved-cv-paragraph]')];
  expect(words.map(node => node.textContent)).toEqual(data.matched.paragraphs.map(p => p.text));
  expect(data.host.textContent).not.toContain('does not show their contents');
  expect(data.host.textContent).toContain('Compare saved text');
  for (const paragraph of words) {
    expect(paragraph.nextElementSibling?.matches('p.saved-cv-attribution')).toBe(true);
    expect(paragraph.nextElementSibling?.textContent?.trim()).toBeTruthy();
  }
  expect(data.host.textContent).toContain('Earlier stock notes'); expect(data.host.textContent).toContain('Earlier stock count');
  expect(data.host.textContent).toContain(data.review.draft.facts[1].revision);
  expect(data.host.textContent).toContain(id(408)); expect(data.host.textContent).toContain('Page layout');
  const prior = data.call.mock.calls.length; press(action(data.host, 'Back to packet')); await flush();
  expect(document.activeElement).toBe(readers(data.host)[1]); expect(data.call.mock.calls).toHaveLength(prior);
  expect(data.channel).not.toHaveBeenCalled(); expect(otherChoice.checked).toBe(false);
});

it.each(['reviewed', 'panta'] as const)('does not expose the passive reader on %s packets', async variant => {
  const data = mount(undefined, variant); await flush(); press(action(data.host, 'Open review')); await flush();
  expect(readers(data.host)).toHaveLength(0); expect(data.call.mock.calls.some(([name]) => name === read)).toBe(false);
});

it.each(['read', 'compare'] as const)('ends the pending %s message on departure and allows a fresh deliberate read', async stage => {
  const wait = deferred(); let attempts = 0;
  const data = mount(command => command === (stage === 'read' ? read : compare) && ++attempts === 1 ? wait.response : undefined);
  await flush(); press(action(data.host, 'View saved packet')); await flush();
  const opener = readers(data.host)[1];
  press(opener); await flush();
  if (stage === 'compare') press(action(data.host, 'Compare saved text'));
  const currentStatus = () => data.host.querySelector('[data-saved-packet-cv-reader] .feedback')!.textContent;
  expect(currentStatus()).toMatch(/Checking|Comparing/);
  const back = action(data.host, 'Back to packet')!;
  back.focus();
  expect(currentStatus()).not.toMatch(/Checking|Comparing/);
  const canceled = currentStatus();
  expect(canceled).toContain(stage === 'read' ? 'Read saved CV' : 'Compare saved text');
  wait.deliver(stage === 'read' ? data.confirmed : data.matched); await flush();
  expect(document.activeElement).toBe(back);
  expect(currentStatus()).toBe(canceled);
  expect(data.host.querySelector('[data-saved-cv-paragraph]')).toBeNull();
  press(stage === 'read' ? opener : action(data.host, 'Compare saved text')); await flush();
  expect(attempts).toBe(2);
  expect(currentStatus()).toContain(stage === 'read' ? 'Original saved CV confirmed' : 'Text matches');
});

for (const stage of ['read', 'compare'] as const) {
  it.each(['pointer', 'Enter', 'NumpadEnter', 'Space'] as const)(
    'finishes the same pending ' + stage + ' after pressing its own button again with %s',
    async input => {
      const wait = deferred(), command = stage === 'read' ? read : compare;
      const data = mount(name => name === command ? wait.response : undefined);
      await flush(); press(action(data.host, 'View saved packet')); await flush();
      const opener = readers(data.host)[1];
      press(opener); await flush();
      const control = stage === 'read' ? opener : action(data.host, 'Compare saved text')!;
      if (stage === 'compare') press(control);
      const status = () => data.host.querySelector('[data-saved-packet-cv-reader] .feedback')!.textContent;
      expect(status()).toMatch(/Checking|Comparing/);
      if (input === 'pointer') {
        for (const type of ['pointerdown', 'pointerup']) {
          control.dispatchEvent(new PointerEvent(type, { bubbles: true, isPrimary: true, button: 0, pointerId: 7 }));
        }
        control.click();
      } else {
        const key = { bubbles: true, cancelable: true, code: input, key: input === 'Space' ? ' ' : 'Enter' };
        const down = control.dispatchEvent(new KeyboardEvent('keydown', key));
        if (down && input !== 'Space') control.click();
        control.dispatchEvent(new KeyboardEvent('keyup', key));
        if (down && input === 'Space') control.click();
      }
      expect(status()).toMatch(/Checking|Comparing/);
      wait.deliver(stage === 'read' ? data.confirmed : data.matched); await flush();
      expect(data.call.mock.calls.filter(([name]) => name === command)).toHaveLength(1);
      expect(status()).toContain(stage === 'read' ? 'Original saved CV confirmed' : 'Text matches');
      expect(data.channel).not.toHaveBeenCalled();
    },
  );
}

for (const stage of ['read', 'compare'] as const) {
  it.each(['mouse', 'touch'] as const)(
    'preserves a completed ' + stage + ' when the second %s press finishes after the reply',
    async pointerType => {
      const wait = deferred(), command = stage === 'read' ? read : compare;
      const data = mount(name => name === command ? wait.response : undefined);
      await flush(); press(action(data.host, 'View saved packet')); await flush();
      const opener = readers(data.host)[1];
      press(opener); await flush();
      const control = stage === 'read' ? opener : action(data.host, 'Compare saved text')!;
      if (stage === 'compare') press(control);
      const pointer = { pointerType, pointerId: 7, isPrimary: true, button: 0, bubbles: true, cancelable: true };
      const count = () => data.call.mock.calls.filter(([name]) => name === command).length;
      control.dispatchEvent(new PointerEvent('pointerdown', pointer));
      if (pointerType === 'touch') control.dispatchEvent(new Event('touchstart', { bubbles: true }));
      wait.deliver(stage === 'read' ? data.confirmed : data.matched); await flush();
      const outcome = data.host.querySelector<HTMLElement>('[data-saved-packet-cv-reader] .feedback')!;
      expect(outcome.textContent).toContain(stage === 'read' ? 'Original saved CV confirmed' : 'Text matches');
      control.dispatchEvent(new PointerEvent('pointerup', pointer));
      control.dispatchEvent(new PointerEvent('click', { ...pointer, detail: 1 }));
      await flush();
      expect(count()).toBe(1);
      expect(document.activeElement).toBe(outcome);
      if (stage === 'compare') expect(data.host.querySelector('[data-saved-cv-paragraph]')).toBeTruthy();
      control.focus();
      const next = { ...pointer, pointerId: 8 };
      control.dispatchEvent(new PointerEvent('pointerdown', next));
      control.dispatchEvent(new PointerEvent('pointerup', next));
      control.dispatchEvent(new PointerEvent('click', { ...next, detail: 1 }));
      await flush();
      expect(count()).toBe(2);
      expect(data.channel).not.toHaveBeenCalled();
    },
  );
}

it('keeps the affected saved member visible on an unavailable read and allows a deliberate retry', async () => {
  const first = deferred(); let attempts = 0;
  const data = mount(command => command === read && ++attempts === 1 ? first.response : undefined); await flush();
  press(action(data.host, 'View saved packet')); await flush(); const chosen = readers(data.host)[1];
  press(chosen); chosen.click(); expect(attempts).toBe(1);
  first.deliver({ state: 'unavailable', reason: 'file_unconfirmed' }); await flush();
  expect(data.host.textContent).toContain(data.review.document.fileVersionId);
  expect(data.host.textContent).toMatch(/could not (be )?confirm/i);
  expect(action(data.host, 'Compare saved text')).toBeUndefined();
  const retry = action(data.host, 'Read saved CV again') ?? chosen;
  press(retry); await flush(); expect(attempts).toBe(2);
  const previousCompare = action(data.host, 'Compare saved text')!; expect(previousCompare).toBeTruthy();
  press(chosen); expect(previousCompare.isConnected).toBe(false);
  previousCompare.click(); expect(data.call.mock.calls.some(([name]) => name === compare)).toBe(false);
  await flush(); expect(attempts).toBe(3); expect(action(data.host, 'Compare saved text')).not.toBe(previousCompare);
  expect(action(data.host, 'Compare saved text')).toBeTruthy();
});

it('a later Back or selection retires original and comparison replies without changing the later focus', async () => {
  const first = deferred(), second = deferred(); let attempts = 0;
  const data = mount(command => command === read && ++attempts === 1 ? first.response : command === compare ? second.response : undefined);
  await flush(); press(action(data.host, 'View saved packet')); await flush(); let chosen = readers(data.host)[1];
  press(chosen); press(action(data.host, 'Back to packet')); first.deliver(data.confirmed); await flush();
  expect(action(data.host, 'Compare saved text')).toBeUndefined(); expect(document.activeElement).toBe(readers(data.host)[1]);
  chosen = readers(data.host)[1]; press(chosen); await flush();
  press(action(data.host, 'Compare saved text')); const back = action(data.host, 'Back to packet')!; back.focus();
  const selected = document.createRange(); selected.selectNodeContents(back);
  const selection = document.getSelection()!; selection.removeAllRanges(); selection.addRange(selected);
  expect(selection.toString()).toBe('Back to packet');
  const endpoints = [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset];
  document.dispatchEvent(new Event('selectionchange'));
  second.deliver(data.matched); await flush();
  expect(data.host.querySelector('[data-saved-cv-paragraph]')).toBeNull();
  expect(document.activeElement).toBe(back); expect(selection.toString()).toBe('Back to packet');
  expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual(endpoints);
});
