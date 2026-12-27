// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountSavedPacketFixture } from './saved-packet-cv-mounted.test-fixture';

const disposals: Array<() => void> = [];
const packet = 'read_saved_campaign_packet_cv';
const history = 'list_campaign_materials';
const binding = 'read_saved_campaign_cv_binding';
const record = 'check_saved_campaign_cv_inspection';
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

function fixture() {
  const f = mountSavedPacketFixture(disposals);
  const original = f.call.getMockImplementation()!;
  const lookup = vi.fn(async (): Promise<unknown> => ({ reviews: [structuredClone(f.review)], nextBefore: null }));
  f.call.mockImplementation(async (command, args) => command === history ? lookup() : original(command, args));
  const view = () => f.root.querySelector<HTMLElement>('[data-packet-cv-receipt]');
  const choices = () => [...f.root.querySelectorAll<HTMLButtonElement>('button')]
    .filter(button => !button.closest('[hidden], [inert], [aria-hidden=true]'));
  const visible = (text: string) => choices().find(button => button.textContent === text);
  const choose = (text: string) => f.press(text, () => visible(text));
  async function eligible(path: 'Direct' | 'Agent') {
    await f.open(path);
    expect(visible(open)).toBeUndefined();
    const owner = await choose(check);
    await vi.waitFor(() => expect(f.root.textContent).toContain('Setup available'));
    expect(view()).toBeNull();
    expect(lookup).not.toHaveBeenCalled();
    expect(visible(open)).toBeDefined();
    return owner;
  }
  return { ...f, eligible, choose, visible, lookup, view };
}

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
    const title = view.querySelector('h3')!;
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
