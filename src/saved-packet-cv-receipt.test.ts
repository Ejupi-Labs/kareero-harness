// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ApplicationDelivery } from './application-delivery';
import { fixtureId } from './campaign-cv-draft.test-fixture';
import { emptyLetterWording } from './campaign-letter-draft';
import { savedPacketCvFixture } from './saved-campaign-packet-cv.test-fixture';
import { mountSavedPacketFixture } from './saved-packet-cv-mounted.test-fixture';

const disposals: Array<() => void> = [];
const packet = 'read_saved_campaign_packet_cv';
const history = 'list_campaign_materials';
const binding = 'read_saved_campaign_cv_binding';
const record = 'check_saved_campaign_cv_inspection';
const setup = 'setup_saved_campaign_cv_inspection';
const check = 'Check inspection record';
const open = 'Open this saved CV receipt';
const back = 'Back to saved CV';
const tick = () => new Promise(resolve => setTimeout(resolve, 0));
afterEach(() => {
  for (const dispose of disposals.splice(0)) dispose();
  Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__');
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  vi.useRealTimers();
});

function fixture(data = savedPacketCvFixture()) {
  const delivery = vi.fn<ApplicationDelivery>(async context => ({ context, state: { kind: 'ready' } }));
  const f = mountSavedPacketFixture(disposals, { data, applicationDelivery: delivery });
  const original = f.call.getMockImplementation()!;
  const lookup = vi.fn(async (): Promise<unknown> => ({ reviews: [structuredClone(f.review)], nextBefore: null }));
  f.call.mockImplementation(async (command, args) => command === history ? lookup() : original(command, args));
  const view = () => f.root.querySelector<HTMLElement>('[data-packet-cv-receipt]');
  const choices = () => [...f.root.querySelectorAll<HTMLButtonElement>('button')]
    .filter(button => !button.closest('[hidden], [inert], [aria-hidden=true]'));
  const visible = (text: string) => choices().find(button => button.textContent === text);
  const choose = (text: string) => f.press(text, () => visible(text));
  async function eligible(path: 'Direct' | 'Agent', beforeReview?: () => Promise<void>) {
    await f.open(path, beforeReview);
    expect(visible(open)).toBeUndefined();
    const owner = await choose(check);
    await vi.waitFor(() => expect(f.root.textContent).toContain('Setup available'));
    expect(view()).toBeNull();
    expect(lookup).not.toHaveBeenCalled();
    expect(visible(open)).toBeDefined();
    return owner;
  }
  return { ...f, eligible, choose, visible, lookup, view, delivery };
}

const readLetters = 'read_saved_campaign_packet_letters';
const findLetters = 'Find saved letters';
const openLetter = 'Open letter';
const openingText = 'I recorded the warehouse deliveries before dispatch.';

function oneLetterWithOriginalCv() {
  const data = savedPacketCvFixture();
  data.packet.binding.members = data.packet.binding.members.slice(2);
  data.reference.memberIndex = 0;
  const originalPacket = structuredClone(data.packet);
  const reference = structuredClone(data.reference);
  const original = { operationId: fixtureId(710), reviewDigest: 'a'.repeat(64) };
  const anchor = { vacancy: { kind: 'campaign', campaignId: data.earlier.campaignId }, assessment: data.earlier.assessmentId,
    selection: data.earlier.selection, original };
  const before = emptyLetterWording();
  const revision = { id: fixtureId(721), original, parent: null, ordinal: 1, author: 'local_person',
    savedAt: '2026-12-10T12:30:45Z', before, wording: { ...before, opening: openingText }, changedSlots: ['opening'] };
  const file = { input: { anchor, revisionId: revision.id },
    contents: { title: data.packet.binding.source.listingTitle, revision, facts: data.review.draft.request.facts, narrative: null },
    filename: 'Cover letter.docx', byteLength: 3411, contentDigest: '1'.repeat(64), reviewDigest: '4'.repeat(64) };
  const pin = { original, revisionId: revision.id, ordinal: 1,
    origin: { operationId: fixtureId(731), reviewDigest: file.reviewDigest },
    document: { filename: file.filename, byteLength: file.byteLength, contentDigest: file.contentDigest,
      fileVersionId: fixtureId(741), format: 'docx', interpretation: 'document', parentVersionId: null, duplicateOf: null } };
  const listed = { state: 'listed', reference, incomplete: false, items: [{ status: 'saved', pin }] };
  const opened = { state: 'opened', reference, pin, file };
  const f = fixture(data);
  const originalCall = f.call.getMockImplementation()!;
  const lookup = vi.fn(async (_input: unknown): Promise<unknown> => { throw Error('Unexpected letter lookup'); });
  f.call.mockImplementation(async (command, args) => command === readLetters ? lookup(args?.input) : originalCall(command, args));
  const listInput = { action: 'list', reference };
  const openInput = { action: 'open', reference, pin };
  function pause() {
    let finish!: (value: unknown) => void;
    const pending = new Promise<unknown>(resolve => { finish = resolve; });
    lookup.mockReturnValueOnce(pending);
    return finish;
  }
  async function find() {
    lookup.mockResolvedValueOnce(listed);
    await f.choose(findLetters);
    await vi.waitFor(() => expect(f.visible(openLetter)).toBeTruthy());
    expect(lookup).toHaveBeenLastCalledWith(listInput);
  }
  function unchanged() {
    expect(data.packet).toEqual(originalPacket);
    expect(f.delivery).not.toHaveBeenCalled();
    f.prohibitWrites();
  }
  return { ...f, letterLookup: lookup, listed, opened, listInput, openInput, pause, find, unchanged };
}

describe.each(['Direct', 'Agent'] as const)('saved letters alongside a CV receipt from %s', path => {
  it.each([findLetters, openLetter].flatMap(action => ['hidden', 'returned', 'retry'].map(when => ({ action, when }))))(
    'retires $action when its result arrives during $when', async ({ action, when }) => {
      const f = oneLetterWithOriginalCv();
      const owner = await f.eligible(path);
      const opening = action === openLetter;
      if (opening) await f.find();
      const stale = f.pause();
      const button = await f.choose(action);
      const reply = opening ? f.opened : f.listed;
      const expected = opening ? f.openInput : f.listInput;
      await vi.waitFor(() => expect(f.letterLookup).toHaveBeenLastCalledWith(expected));
      await f.choose(open);
      await vi.waitFor(() => expect(f.view()).toBeTruthy());
      const receiptFocus = document.activeElement;
      const count = opening ? 2 : 1;
      expect(button.closest('[inert]')).toBeTruthy();
      if (when === 'hidden') {
        stale(reply);
        await tick();
        expect(document.activeElement).toBe(receiptFocus);
      }
      await f.choose(back);
      expect(document.activeElement).toBe(owner);
      if (when === 'returned') {
        stale(reply);
        await tick();
      }
      expect(document.activeElement).toBe(owner);
      expect(f.visible(action)).toBe(button);
      expect(f.root.textContent).toContain('Choose ' + action + ' again.');
      expect(f.root.textContent).not.toContain(openingText);
      if (!opening) expect(f.visible(openLetter)).toBeUndefined();
      expect(f.letterLookup).toHaveBeenCalledTimes(count);
      const retry = f.pause();
      await f.choose(action);
      await vi.waitFor(() => expect(f.letterLookup).toHaveBeenCalledTimes(count + 1));
      if (when === 'retry') {
        stale(reply);
        await tick();
        expect(document.activeElement).toBe(button);
        expect(f.root.textContent).not.toContain(openingText);
        if (!opening) expect(f.visible(openLetter)).toBeUndefined();
        button.click();
        await tick();
        expect(f.letterLookup).toHaveBeenCalledTimes(count + 1);
      }
      retry(reply);
      await vi.waitFor(() => {
        if (opening) expect(f.root.textContent).toContain(openingText);
        else expect(f.visible(openLetter)).toBeTruthy();
      });
      expect(f.letterLookup.mock.calls.slice(-2)).toEqual([[expected], [expected]]);
      expect(f.letterLookup).toHaveBeenCalledTimes(count + 1);
      f.unchanged();
    });

  it('keeps an already opened separate letter available across the original history receipt', async () => {
    const f = oneLetterWithOriginalCv();
    const owner = await f.eligible(path);
    await f.find();
    f.letterLookup.mockResolvedValueOnce(f.opened);
    await f.choose(openLetter);
    await vi.waitFor(() => expect(f.root.textContent).toContain(openingText));
    const earlier = f.visible('Back to saved letters');
    expect(earlier).toBeDefined();
    await f.choose(open);
    await vi.waitFor(() => expect(f.view()).toBeTruthy());
    await f.choose(back);
    expect(document.activeElement).toBe(owner);
    expect(f.visible('Back to saved letters')).toBe(earlier);
    expect(f.root.textContent).toContain(openingText);
    expect(f.letterLookup.mock.calls).toEqual([[f.listInput], [f.openInput]]);
    f.unchanged();
  });

  it('keeps Find active when the CV receipt lookup never opens the receipt', async () => {
    const f = oneLetterWithOriginalCv();
    await f.eligible(path);
    const finish = f.pause();
    await f.choose(findLetters);
    f.lookup.mockRejectedValueOnce(Error('No history reply'));
    await f.choose(open);
    await vi.waitFor(() => expect(f.lookup).toHaveBeenCalledOnce());
    await tick();
    expect(f.view()).toBeNull();
    finish(f.listed);
    await vi.waitFor(() => expect(f.visible(openLetter)).toBeTruthy());
    expect(f.letterLookup.mock.calls).toEqual([[f.listInput]]);
    f.unchanged();
  });
});

describe.each(['Direct', 'Agent'] as const)('saved CV receipt from %s', path => {
  it('moves to the original History receipt without starting setup and returns to a fresh check', async () => {
    const f = fixture();
    const owner = await f.eligible(path);
    const start = f.call.mock.calls.length;
    const action = await f.choose(open);
    const identity = document.getElementById(action.getAttribute('aria-describedby')!);
    expect(identity?.textContent).toContain(f.review.document.fileVersionId);
    await vi.waitFor(() => expect(f.view()).toBeTruthy());
    const view = f.view()!;
    const title = view.querySelector('h1')!;
    expect(title.textContent).toContain('Saved CV receipt');
    expect(document.activeElement).toBe(title);
    expect(view.textContent).toContain('Document review history');
    expect(view.textContent).toContain(f.review.document.filename);
    expect(view.textContent).toContain(f.review.document.fileVersionId);
    expect(f.visible('Back to packet')).toBeUndefined();
    expect(f.visible('Compare saved text')).toBeUndefined();
    expect(f.visible('Set up inspection records')).toBeUndefined();
    expect(f.visible('Confirm setup')).toBeUndefined();
    expect(f.visible(check)).toBeUndefined();
    expect(f.call.mock.calls.slice(start)).toEqual([
      [packet, { input: f.confirmed.reference }],
      [history, { input: { goalId: f.confirmed.reference.entry.goalId, before: null, operationId: f.review.operation.operationId } }],
      [packet, { input: f.confirmed.reference }],
    ]);
    action.click();
    expect(f.lookup).toHaveBeenCalledTimes(1);
    await f.choose('Inspect exported CV');
    await vi.waitFor(() => expect(f.visible(check)).toBeDefined());
    expect(f.visible(check)).not.toBe(owner);
    expect(f.call.mock.calls.at(-1)).toEqual([binding, { input: { ...f.reference, kind: 'history' } }]);
    expect(f.checks).toHaveBeenCalledTimes(1);
    expect(f.visible('Set up inspection records')).toBeUndefined();
    await f.choose(check);
    await vi.waitFor(() => expect(f.visible('Set up inspection records')).toBeDefined());
    expect(f.checks).toHaveBeenCalledTimes(2);
    expect(f.visible('Confirm setup')).toBeUndefined();
    const leaving = await f.choose(back);
    expect(f.view()).toBeNull();
    expect(f.visible(check)).toBe(owner);
    expect(document.activeElement).toBe(owner);
    expect(f.visible(open)).toBeUndefined();
    expect(f.root.textContent).not.toContain('Setup available');
    expect(f.root.textContent).toContain('Check inspection record');
    leaving.click();
    expect(f.call.mock.calls.slice(start).map(([command]) => command)).toEqual([packet, history, packet, binding, record]);
    f.checks.mockResolvedValueOnce({ state: 'uninspected', binding: f.binding });
    await f.choose(check);
    await vi.waitFor(() => expect(f.root.textContent).toContain('Uninspected'));
    expect(f.visible(open)).toBeUndefined();
    f.prohibitWrites();
  });

  it('suspends the whole original packet and guards retained controls until returning', async () => {
    const f = fixture();
    const file = f.other.fileVersionId;
    const packetControls = <T extends HTMLElement>(key: string) =>
      f.root.querySelector<T>(`[data-packet-focus="${key}"]`)!;
    const owner = await f.eligible(path, async () => {
      await vi.waitFor(() => expect(packetControls<HTMLInputElement>(`doc-${file}`)).toBeTruthy());
      packetControls<HTMLInputElement>(`doc-${file}`).click();
      packetControls<HTMLInputElement>(`role-${file}-cover_letter`).click();
    });
    const opener = f.visible(open)!;
    const packetSurface = owner.closest<HTMLElement>('.campaign-document-packet')!;
    const originalReader = packetControls<HTMLButtonElement>(`read-cv-${f.review.document.fileVersionId}`);
    const prior = packetControls<HTMLButtonElement>(`open-${f.packet.operation.packetVersionId}`);
    const fileChoice = packetControls<HTMLInputElement>(`doc-${file}`);
    const role = packetControls<HTMLInputElement>(`role-${file}-cover_letter`);
    const alternative = packetControls<HTMLInputElement>(`role-${file}-other`);
    const roleGroup = role.name;
    expect(roleGroup).not.toBe('');
    expect(alternative.name).toBe(roleGroup);
    const channel = packetControls<HTMLButtonElement>('review-delivery');
    const goBack = packetControls<HTMLButtonElement>('back');
    const workspace = f.root.querySelector<HTMLButtonElement>('.workspace-nav [data-action="today"]')!;
    expect([originalReader, prior, fileChoice, role, alternative, channel, goBack]
      .every(control => !!control && packetSurface.contains(control) && !control.disabled)).toBe(true);
    expect(channel.getAttribute('aria-disabled')).not.toBe('true');
    expect([originalReader.getAttribute('aria-expanded'), fileChoice.checked, role.checked]).toEqual(['true', true, true]);

    await f.choose(open);
    await vi.waitFor(() => expect(f.view()).toBeTruthy());
    const receipt = f.view()!;
    const receiptHeading = receipt.querySelector('h1');
    const calls = f.call.mock.calls.length;
    expect.soft(receipt.parentElement).toBe(packetSurface.parentElement);
    expect.soft(packetSurface.contains(receipt)).toBe(false);
    expect.soft(packetSurface.closest('[hidden]')).toBeTruthy();
    expect.soft(packetSurface.closest('[inert]')).toBeTruthy();
    expect.soft(receiptHeading?.textContent).toBe('Saved CV receipt');
    expect.soft(document.activeElement).toBe(receiptHeading);
    expect.soft(workspace.closest('[hidden], [inert], [aria-hidden=true]')).toBeNull();

    // Invoke retained DOM callbacks even though a real browser cannot target inert controls.
    fileChoice.click();
    expect(fileChoice.checked).toBe(true);
    for (const control of [opener, originalReader, prior, fileChoice.labels![0], alternative, channel, goBack]) {
      control.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
    }
    await tick();
    expect(f.delivery).not.toHaveBeenCalled();
    expect(f.call.mock.calls).toHaveLength(calls);
    expect(f.view()).toBe(receipt);
    expect(document.activeElement).toBe(receiptHeading);
    expect([fileChoice.checked, role.checked, alternative.checked]).toEqual([true, true, false]);

    const backControl = await f.choose(back);
    expect(receipt.isConnected).toBe(false);
    expect(packetSurface.closest('[hidden], [inert]')).toBeNull();
    expect(owner.closest('.campaign-document-packet')).toBe(packetSurface);
    expect([role.name, alternative.name]).toEqual([roleGroup, roleGroup]);
    expect(document.activeElement).toBe(owner);
    expect(f.visible(open)).toBeUndefined();
    expect([originalReader.getAttribute('aria-expanded'), fileChoice.checked, role.checked]).toEqual(['true', true, true]);
    backControl.click();
    opener.click();
    expect(f.lookup).toHaveBeenCalledTimes(1);
    expect(f.call.mock.calls).toHaveLength(calls);
    await f.choose('Review application channels');
    await vi.waitFor(() => expect(f.delivery).toHaveBeenCalledExactlyOnceWith({
      goalId: f.confirmed.reference.entry.goalId, campaignId: f.earlier.campaignId,
      assessmentId: f.earlier.assessmentId, packet: f.packet.operation,
    }, { action: 'status' }));
    f.prohibitWrites();
  });

  it.each(['Back', 'Today'] as const)('withdraws a late explicit setup preparation after %s', async exit => {
    const f = fixture();
    const owner = await f.eligible(path);
    await f.choose(open);
    await vi.waitFor(() => expect(f.view()).toBeTruthy());
    await f.choose('Inspect exported CV');
    await f.choose(check);
    await vi.waitFor(() => expect(f.visible('Set up inspection records')).toBeTruthy());

    const ordinary = f.call.getMockImplementation()!;
    const confirmationId = fixtureId(971);
    let deliver!: (value: unknown) => void;
    const pending = new Promise<unknown>(resolve => { deliver = resolve; });
    f.call.mockImplementation(async (command, args) => {
      if (command !== setup) return ordinary(command, args);
      const input = args?.input as { action?: string };
      if (input?.action === 'prepare') return pending;
      if (input?.action === 'cancel') return { state: 'cancelled', confirmationId };
      throw new Error('Unexpected setup operation');
    });
    const start = f.call.mock.calls.length;
    const prepare = await f.choose('Set up inspection records');
    const historyReference = { ...f.reference, kind: 'history' };
    await vi.waitFor(() => expect(f.call.mock.calls.slice(start)).toEqual([
      [setup, { input: { action: 'prepare', reference: historyReference } }],
    ]));

    if (exit === 'Back') {
      await f.choose(back);
      expect(document.activeElement).toBe(owner);
    } else await f.press('Today', () => f.root.querySelector('.workspace-nav [data-action="today"]'));
    expect(f.view()).toBeNull();
    const focus = document.activeElement;
    deliver({ state: 'prepared', confirmationId, binding: f.binding, workspace: '/synthetic/workspace/com.ejupilabs.kareero' });
    await vi.waitFor(() => expect(f.call.mock.calls.slice(start)).toEqual([
      [setup, { input: { action: 'prepare', reference: historyReference } }],
      [setup, { input: { action: 'cancel', reference: historyReference, confirmationId } }],
    ]));
    prepare.click();
    expect(f.visible('Confirm setup')).toBeUndefined();
    expect(f.view()).toBeNull();
    expect(document.activeElement).toBe(focus);
    expect(f.delivery).not.toHaveBeenCalled();
  });

  it('keeps the packet and original text when History only returns an equal-byte sibling', async () => {
    const f = fixture();
    await f.eligible(path);
    await f.choose('Compare saved text');
    await vi.waitFor(() => expect(f.root.textContent).toContain('Text matches'));
    const words = f.root.querySelector('[data-saved-cv-paragraph]')!;
    expect(f.records[0].document.contentDigest).toBe(f.review.document.contentDigest);
    f.lookup.mockResolvedValueOnce({ reviews: [structuredClone(f.records[0])], nextBefore: null });
    const opener = await f.choose(open);
    await vi.waitFor(() => expect(f.root.textContent).toContain('could not be confirmed in Document review history'));
    expect(f.view()).toBeNull();
    expect(document.activeElement).toBe(opener);
    expect(f.root.querySelector('[data-saved-cv-paragraph]')).toBe(words);
    expect(f.files).toHaveBeenCalledTimes(1);
    await f.choose(open);
    await vi.waitFor(() => expect(f.view()).toBeTruthy());
    await f.choose(back);
    expect(f.root.querySelector('[data-saved-cv-paragraph]')).toBe(words);
    expect(f.lookup).toHaveBeenCalledTimes(2);
    f.prohibitWrites();
  });
});

describe('retiring a receipt request in the original packet', () => {
  it.each(['focus', 'selection', 'leave', 'timeout'] as const)('does not open a late receipt after %s', async reason => {
    const f = fixture();
    const owner = await f.eligible('Direct');
    let reply!: (result: unknown) => void;
    f.lookup.mockImplementationOnce(() => new Promise(resolve => { reply = resolve; }));
    const opener = f.visible(open)!;
    if (reason === 'timeout') vi.useFakeTimers();
    opener.focus();
    opener.click();
    await vi.waitFor(() => expect(reply).toBeTypeOf('function'));
    if (reason === 'focus') owner.focus();
    if (reason === 'selection') {
      document.getSelection()?.selectAllChildren(owner);
      document.dispatchEvent(new Event('selectionchange'));
    }
    if (reason === 'leave') await f.choose('Back to packet');
    if (reason === 'timeout') {
      await vi.advanceTimersByTimeAsync(10_001);
      expect(f.root.textContent).toContain('could not be confirmed in Document review history');
      vi.useRealTimers();
    }
    const focus = document.activeElement;
    const count = f.call.mock.calls.length;
    reply({ reviews: [structuredClone(f.review)], nextBefore: null });
    await tick();
    expect(document.activeElement).toBe(focus);
    expect(f.view()).toBeNull();
    expect(f.call.mock.calls).toHaveLength(count);
    f.prohibitWrites();
  });

  it('keeps one transition when an activation repeats and requires a new check on return', async () => {
    const f = fixture();
    const owner = await f.eligible('Agent');
    let reply!: (result: unknown) => void;
    f.lookup.mockImplementationOnce(() => new Promise(resolve => { reply = resolve; }));
    const opener = await f.choose(open);
    await vi.waitFor(() => expect(reply).toBeTypeOf('function'));
    opener.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true, bubbles: true }));
    opener.click();
    expect(f.lookup).toHaveBeenCalledTimes(1);
    reply({ reviews: [structuredClone(f.review)], nextBefore: null });
    await vi.waitFor(() => expect(f.view()).toBeTruthy());
    await f.choose(back);
    opener.click();
    expect(f.visible(check)).toBe(owner);
    expect(f.lookup).toHaveBeenCalledTimes(1);
    expect(f.visible(open)).toBeUndefined();
    f.prohibitWrites();
  });
});
