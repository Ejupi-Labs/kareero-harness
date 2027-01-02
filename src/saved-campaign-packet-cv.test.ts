// @vitest-environment jsdom
import { documentLines } from './document-lines';
import { afterEach, expect, it, vi } from 'vitest';
import { createNativeCampaignPacket } from './native-campaign-document-packet';
import { createNativeSavedPacketCvService } from './native-saved-campaign-packet-cv';
import { draftFixture, draftIdentity, fixtureId as id } from './campaign-cv-draft.test-fixture';
import { savedPacketCvFixture as fixture } from './saved-campaign-packet-cv.test-fixture';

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

it('names the contact lines of the saved packet CV and gives them no document language', async () => {
  const fixtured = fixture();
  const review = structuredClone(fixtured.review);
  review.draft.contactDetails = { version: '1', name: 'נועה Example', email: 'noa@example.invalid', lines: [] };
  const paragraphs = documentLines(review.draft)
    .map(({ style, text, provenance }) => ({ style, text, source: provenance, equivalent: false }));
  const data = mount(command => command === read ? { ...fixtured.confirmed, review }
    : command === compare ? { ...fixtured.matched, review, paragraphs } : undefined);
  await flush(); press(action(data.host, 'View saved packet')); await flush();
  press(readers(data.host)[1]); await flush();
  press(action(data.host, 'Compare saved text')); await flush();
  const words = [...data.host.querySelectorAll<HTMLElement>('[data-saved-cv-paragraph]')];
  expect(words.map(node => node.textContent)).toEqual(paragraphs.map(row => row.text));
  expect(words.map(node => node.lang === '').slice(0, 3)).toEqual([true, true, false]);
  expect(words[0].nextElementSibling?.textContent).toBe('Your contact details');
});

it.each(['reviewed', 'panta'] as const)('does not expose the passive reader on %s packets', async variant => {
  const data = mount(undefined, variant); await flush(); press(action(data.host, 'Open review')); await flush();
  expect(readers(data.host)).toHaveLength(0); expect(data.call.mock.calls.some(([name]) => name === read)).toBe(false);
});

it.each(['reply', 'deadline', 'selected progress', 'second attempt'] as const)(
  'ends the superseded saved CV check before a delayed browser event on %s', async ending => {
    const wait = deferred(), retry = ending === 'second attempt';
    let reads = 0;
    const data = mount(name => {
      if (name !== read) return;
      reads++;
      if (retry && reads === 1) return { state: 'unavailable', reason: 'file_unconfirmed' };
      if (reads === (retry ? 2 : 1)) return wait.response;
    });
    await flush(); press(action(data.host, 'View saved packet')); await flush();
    const opener = readers(data.host)[1];
    if (retry) { press(opener); await flush(); }
    const chosen = retry ? action(data.host, 'Read saved CV again')! : opener;
    if (ending === 'deadline') vi.useFakeTimers();
    chosen.focus();
    chosen.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
    chosen.click();
    chosen.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
    await flush();
    const status = data.host.querySelector<HTMLElement>('[data-saved-packet-cv-reader] .feedback')!;
    const checking = 'Checking the original saved CV…';
    expect(status.textContent).toBe(checking);
    const scroller = document.scrollingElement ?? document.documentElement;
    const top = scroller.scrollTop, selection = document.getSelection()!;
    const count = data.call.mock.calls.length;
    try {
      // The DOM can already expose the new position or range when the read
      // ends, even before scroll or selectionchange has reached the listener.
      if (ending === 'selected progress') selection.selectAllChildren(status);
      else scroller.scrollTop = top + 81;
      if (ending === 'deadline') await vi.advanceTimersByTimeAsync(10_000);
      wait.deliver(data.confirmed); await flush();
      expect(data.call).toHaveBeenCalledTimes(count);
      expect(document.activeElement).toBe(chosen);
      expect(action(data.host, 'Compare saved text')).toBeUndefined();
      if (ending === 'selected progress') {
        expect(selection.toString()).toBe(checking);
        selection.removeAllRanges();
        document.dispatchEvent(new Event('selectionchange'));
      } else expect(scroller.scrollTop).toBe(top + 81);
      expect(status.textContent).toBe(retry ? 'Choose Read saved CV again.' : 'To retry, choose Read saved CV.');
      expect(document.activeElement).toBe(chosen);
      expect(data.call).toHaveBeenCalledTimes(count);
      press(chosen); await flush();
      expect(reads).toBe(retry ? 3 : 2);
      expect(status.textContent).toContain('Original saved CV confirmed.');
      expect(document.activeElement).toBe(status);
    } finally { selection.removeAllRanges(); scroller.scrollTop = top; }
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

const candidateCheck = 'manage_goal_packet_candidate';
const draftRead = 'read_campaign_cv_draft';
const draftAction = 'Compare with current draft';

async function openDraftReader(variant: 'earlier' | 'active' = 'earlier') {
  const { records, earlier, reference, matched } = fixture();
  const review = records[0], saved = { ...reference, memberIndex: 0 };
  const order = review.draft.request.facts.map(({ id, revision }) => ({ id, revision }));
  const first = draftFixture(earlier, draftIdentity, 1, order);
  first.review = structuredClone(review);
  first.binding.scope.publication = review.draft.eligibility.observationRevision;
  const edited = draftFixture(earlier, draftIdentity, 2, [...order].reverse(), first.head);
  edited.binding.scope.publication = first.binding.scope.publication;
  edited.review = structuredClone(records[1]);
  const draft = edited.review.draft;
  draft.facts.reverse(); draft.request.facts.reverse();
  draft.paragraphs = [...draft.paragraphs.slice(0, 2), ...draft.paragraphs.slice(2).reverse()];
  edited.review.state = 'reviewed'; edited.review.document = null;
  const candidate = { version: 1, status: 'candidate', goalId: earlier.selection.goalId,
    campaignId: earlier.campaignId, assessmentId: earlier.assessmentId, title: 'Warehouse role', organization: null,
    officialIdentity: draftIdentity, candidateDigest: 'f'.repeat(64) };
  const answers: { draft: unknown; listing: unknown; file?: unknown } = { draft: first, listing: candidate };
  const data = mount((name, args) => {
    if (name === read && (args.input as typeof reference).memberIndex === 0)
      return answers.file ?? { state: 'confirmed', reference: saved, review };
    if (name === compare) return { ...matched, reference: saved, review };
    if (name === candidateCheck) return answers.listing;
    if (name === draftRead) return answers.draft;
  }, variant);
  await flush();
  press(action(data.host, variant === 'earlier' ? 'View saved packet' : 'Open review')); await flush();
  const opener = readers(data.host)[0];
  press(opener); await flush();
  const panel = data.host.querySelector<HTMLElement>('[data-saved-packet-cv-reader]')!;
  const button = action(panel, draftAction);
  expect(button).toBeTruthy();
  const outcome = () => panel.querySelector<HTMLElement>('[data-draft-comparison]');
  const names = () => data.call.mock.calls.map(([name]) => name);
  return { ...data, panel, opener, button: button!, outcome, names, answers, first, edited, saved, review };
}

it.each(['earlier', 'active'] as const)('compares the %s packet with the exact current draft on request and rechecks after editing', async variant => {
  const { host, panel, opener, button, outcome, names, answers, first, edited, saved, review, call, channel, earlier } =
    await openDraftReader(variant);
  const choices = () => [...host.querySelectorAll<HTMLInputElement>('input')].map(node => [node.value, node.checked]);
  const before = choices();
  expect(names()).not.toContain(draftRead);
  expect(panel.querySelector('details')?.open).toBe(false);
  expect(panel.textContent).toContain(review.document.fileVersionId);
  press(action(panel, 'Compare saved text')); await flush();
  const paragraph = panel.querySelector<HTMLElement>('[data-saved-cv-paragraph]')!;
  expect(paragraph.textContent).toBe('Warehouse role');
  expect(names()).not.toContain(draftRead);
  const start = names().length;
  press(button);
  await vi.waitFor(() => expect(outcome()?.textContent).toContain('Same wording and order · Revision 1'));
  expect(names().slice(start)).toEqual([read, candidateCheck, draftRead, compare, read, draftRead, candidateCheck]);
  expect(call.mock.calls[start][1]).toEqual({ input: saved });
  expect(call.mock.calls[start + 5][1]).toEqual({ input: { context: earlier, draftId: first.binding.draftId, review: review.operation } });
  expect(outcome()?.textContent).toContain('Equivalent spelling in Word');
  expect(outcome()?.textContent).toContain('CV variant.docx · Version ' + review.document.fileVersionId);
  expect(outcome()?.textContent).toContain('Unsaved edits');
  expect(outcome()?.contains(document.activeElement)).toBe(true);
  expect(paragraph.isConnected).toBe(true);
  press(action(panel, 'Close comparison'));
  expect(outcome()).toBeNull(); expect(document.activeElement).toBe(button);
  expect(choices()).toEqual(before);
  answers.draft = edited;
  press(button);
  await vi.waitFor(() => expect(outcome()?.textContent).toContain('2 sections changed · Revision 2'));
  expect(outcome()?.querySelectorAll('[data-compared-section]')).toHaveLength(2);
  expect(outcome()?.textContent).toContain('Order changed');
  expect(outcome()?.textContent).toContain('Saved Word · Paragraph 3');
  expect(outcome()?.textContent).toContain('Current draft · Paragraph 4');
  const end = names().length;
  press(action(panel, 'Back to packet')); await flush();
  expect(document.activeElement).toBe(opener);
  expect(names()).toHaveLength(end); expect(choices()).toEqual(before);
  expect(channel).not.toHaveBeenCalled();
});

it('preserves the historical wording through an unlinked file, a stale draft and a deliberate fresh comparison', async () => {
  const { answers, panel, names, button, outcome, first } = await openDraftReader();
  press(action(panel, 'Compare saved text')); await flush();
  const words = panel.querySelector('.saved-cv-text')!;
  answers.draft = null;
  const start = names().length; press(button);
  await vi.waitFor(() => expect(outcome()?.textContent).toContain('No saved draft is linked'));
  expect(names().slice(start)).toEqual([read, candidateCheck, draftRead]);
  answers.draft = { ...first, root: { ...first.root, operationId: id(877) } };
  press(action(panel, 'Close comparison')); press(button);
  await vi.waitFor(() => expect(outcome()?.textContent).toContain('Could not verify the current draft'));
  expect(outcome()?.textContent).not.toContain('Same wording');
  expect(panel.querySelector('.saved-cv-text')).toBe(words);
  answers.draft = first;
  press(action(panel, 'Close comparison')); press(button);
  await vi.waitFor(() => expect(outcome()?.textContent).toContain('Same wording and order'));
});

it.each(['Back', 'scroll', 'selection', 'another member', 'deadline'] as const)(
  'stops the current draft check without a Word read after %s', async reason => {
    const { answers, first, panel, host, button, outcome, names } = await openDraftReader();
    const held = deferred(); answers.draft = held.response;
    vi.useFakeTimers();
    press(button); await vi.advanceTimersByTimeAsync(1);
    expect(names().at(-1)).toBe(draftRead);
    if (reason === 'Back') press(action(panel, 'Back to packet'));
    else if (reason === 'another member') press(readers(host)[1]);
    else if (reason === 'scroll') panel.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
    else if (reason === 'deadline') await vi.advanceTimersByTimeAsync(10_000);
    else {
      document.getSelection()!.selectAllChildren(panel.querySelector('h3')!);
      document.dispatchEvent(new Event('selectionchange'));
    }
    await flush();
    const focused = document.activeElement, count = names().length;
    held.deliver(first); await vi.advanceTimersByTimeAsync(10_001);
    expect(document.activeElement).toBe(focused);
    expect(names()).toHaveLength(count); expect(names()).not.toContain(compare);
    if (reason === 'deadline') expect(outcome()?.textContent).toContain('Could not verify the current draft');
    else expect(outcome()).toBeNull();
    if (reason === 'selection') expect(document.getSelection()?.toString()).toBe('Original saved CV');
  });

it('finishes one draft read through repeated activation and a held second press', async () => {
  const { answers, first, button, outcome, names } = await openDraftReader();
  const held = deferred(); answers.draft = held.response;
  press(button);
  await vi.waitFor(() => expect(names().at(-1)).toBe(draftRead));
  const key = new KeyboardEvent('keydown', { key: 'Enter', repeat: true, cancelable: true, bubbles: true });
  button.dispatchEvent(key); expect(key.defaultPrevented).toBe(true);
  const pointer = { pointerType: 'mouse', isPrimary: true, button: 0, pointerId: 31, bubbles: true, cancelable: true };
  button.dispatchEvent(new PointerEvent('pointerdown', pointer));
  held.deliver(first);
  await vi.waitFor(() => expect(outcome()?.textContent).toContain('Same wording and order'));
  const ready = outcome(), count = names().length;
  button.dispatchEvent(new PointerEvent('pointerup', pointer));
  button.dispatchEvent(new PointerEvent('click', { ...pointer, detail: 1 }));
  await flush();
  expect(outcome()).toBe(ready); expect(names()).toHaveLength(count);
  expect(names().filter(name => name === draftRead)).toHaveLength(2);
});

it('keeps the previous Word check in context after the latest file cannot be verified', async () => {
  const { panel, button, outcome, answers } = await openDraftReader();
  press(action(panel, 'Compare saved text')); await flush();
  const prior = panel.querySelector('.saved-cv-text')!;
  expect(prior.textContent).toContain('Original narrative.');
  answers.file = { state: 'unavailable', reason: 'file_unconfirmed' };
  press(button);
  await vi.waitFor(() => expect(outcome()?.textContent).toContain('Could not verify the original Word file again'));
  press(action(panel, 'Close comparison'));
  const retry = action(panel, 'Read saved CV again');
  expect(document.activeElement).toBe(retry);
  expect(panel.querySelector('.saved-cv-text')).toBe(prior);
  expect(panel.querySelector('.feedback')?.textContent).toContain('earlier check');
  expect(panel.querySelector('.feedback')?.textContent).not.toContain('Text matches');
  expect(button.isConnected).toBe(false);
  answers.file = undefined;
  press(retry);
  await vi.waitFor(() => expect(action(panel, 'Compare with current draft')).toBeTruthy());
  press(action(panel, 'Compare with current draft'));
  await vi.waitFor(() => expect(outcome()?.textContent).toContain('Same wording and order'));
  press(action(panel, 'Close comparison'));
  expect(panel.querySelector('.feedback')?.textContent).not.toContain('did not succeed');
});

it('retires selected progress after release without disturbing the selection or continuing the draft lookup', async () => {
  const { panel, answers, first, button, names, outcome } = await openDraftReader();
  const held = deferred(); answers.draft = held.response;
  press(button);
  await vi.waitFor(() => expect(names().at(-1)).toBe(draftRead));
  const progress = panel.querySelector<HTMLElement>('[role="status"]')!;
  const selection = document.getSelection()!;
  selection.selectAllChildren(progress);
  document.dispatchEvent(new Event('selectionchange'));
  held.deliver(first); await flush();
  expect(selection.toString()).toBe('Checking the latest saved draft…');
  expect(document.activeElement).toBe(button);
  selection.removeAllRanges();
  document.dispatchEvent(new Event('selectionchange'));
  expect(progress.textContent).toContain('choose Compare with current draft');
  expect(names().at(-1)).toBe(draftRead); expect(outcome()).toBeNull();
  answers.draft = first; press(button);
  await vi.waitFor(() => expect(outcome()?.textContent).toContain('Same wording and order'));
});
