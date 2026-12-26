// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fixtureId as id } from './campaign-cv-draft.test-fixture';
import { savedPacketCvDraftFixture } from './saved-campaign-packet-cv.test-fixture';
import { mountSavedPacketDraftFixture, mountSavedPacketFixture } from './saved-packet-cv-mounted.test-fixture';
import { bindInspectionNavigation } from './saved-cv-receipt';

const packetRead = 'read_saved_campaign_packet_cv';
const receiptRead = 'read_saved_campaign_cv_binding';
const checkRecord = 'check_saved_campaign_cv_inspection';
const compareText = 'compare_saved_campaign_packet_cv_text';
const label = 'Check inspection record';
const disposals: Array<() => void> = [];
afterEach(() => {
  for (const dispose of disposals.splice(0)) dispose();
  Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__');
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  vi.useRealTimers();
});

const fixture = (enabled = true) => mountSavedPacketFixture(disposals, { enabled });
const visible = (host: HTMLElement, value: string) => vi.waitFor(() => expect(host.textContent).toContain(value));
const tick = () => new Promise(resolve => setTimeout(resolve, 0));

const draftPacket = (override?: (command: string) => { value: unknown } | undefined) =>
  mountSavedPacketDraftFixture(disposals, override);

describe('checking a saved packet CV inspection record', () => {
  const reserved = 'Inspection reserved for this version. No saved pages were confirmed.';
  const recorded = 'Inspection request recorded for this version. No saved pages were confirmed.';
  const checking = 'Checking the inspection record…';

  describe.each(['Direct', 'Agent'] as const)('recorded inspection from %s', path => {
    it('replaces progress on the original control and waits for a deliberate later read', async () => {
      const f = fixture();
      await f.open(path);
      await f.press('Compare saved text');
      await visible(f.root, 'Text matches');
      const words = f.root.querySelector('[data-saved-cv-paragraph]')!;
      const commandStart = f.commands().length;
      let reply!: (result: unknown) => void;
      f.checks.mockImplementationOnce(() => new Promise(resolve => { reply = resolve; }));
      const check = await f.press(label);
      await vi.waitFor(() => expect(reply).toBeTypeOf('function'));
      expect(f.root.textContent).toContain(checking);
      const status = check.closest('[data-packet-cv-inspection]')!.querySelector('[role=status]')!;
      const identity = document.getElementById(check.getAttribute('aria-describedby')!);
      expect(identity?.textContent).toContain(f.review.document.filename);
      expect(identity?.textContent).toContain(f.review.document.fileVersionId);

      reply({ state: 'recorded', binding: f.binding });
      await vi.waitFor(() => expect(status.textContent).toBe(recorded));
      expect(f.root.textContent).not.toContain(checking);
      expect(f.root.querySelector('[data-packet-cv-inspection] [role=status]')).toBe(status);
      expect(f.root.querySelector('[data-saved-cv-paragraph]')).toBe(words);
      expect(document.activeElement).toBe(check);
      expect(f.button(label)).toBe(check);
      expect(check.getAttribute('aria-disabled')).not.toBe('true');
      const selection = document.getSelection()!;
      selection.selectAllChildren(status);
      expect(selection.toString()).toBe(recorded);
      selection.removeAllRanges();
      const passive = [
        [packetRead, { input: f.confirmed.reference }], [receiptRead, { input: f.reference }],
        [checkRecord, { input: f.reference }], [packetRead, { input: f.confirmed.reference }],
      ];
      expect(f.commands().slice(commandStart)).toEqual(passive);
      await tick();
      expect(f.checks).toHaveBeenCalledTimes(1);

      f.checks.mockResolvedValueOnce({ state: 'uninspected', binding: f.binding });
      expect(await f.press(label)).toBe(check);
      await visible(f.root, 'Uninspected');
      expect(status.textContent).not.toContain(recorded);
      expect(f.commands().slice(commandStart)).toEqual([...passive, ...passive]);
      f.prohibitWrites();
    });

    it.each(['wrong binding', 'extra claim', 'unknown state'] as const)('leaves %s unconfirmed', async fault => {
      const f = fixture();
      const binding = fault === 'wrong binding' ? { ...f.binding, fileVersionId: id(987) } : f.binding;
      f.checks.mockResolvedValueOnce({
        state: fault === 'unknown state' ? 'published' : 'recorded', binding,
        ...(fault === 'extra claim' ? { attemptId: id(975) } : {}),
      });
      await f.open(path);
      const check = await f.press(label);
      await visible(f.root, 'Unconfirmed');
      expect(f.root.textContent).not.toContain(recorded);
      expect(f.root.textContent).not.toContain(checking);
      expect(document.activeElement).toBe(check);
      expect(f.checks).toHaveBeenCalledTimes(1);
      expect(f.commands().map(([command]) => command)).toEqual([packetRead, packetRead, receiptRead, checkRecord, packetRead]);
      f.prohibitWrites();
    });
  });
  it.each([
    ['Direct', 'setup_available', 'Setup available'], ['Agent', 'uninspected', 'Uninspected'],
    ['Direct', 'reserved', reserved], ['Agent', 'reserved', reserved],
  ] as const)(
    'checks the exact packet from %s with result %s through only passive native commands', async (path, state, message) => {
      const f = fixture();
      f.checks.mockResolvedValueOnce({ state, binding: f.binding });
      await f.open(path);
      expect(f.commands()).toHaveLength(1);
      expect(f.commands()[0][0]).toBe(packetRead);
      await f.press('Compare saved text');
      await visible(f.root, 'Text matches');
      const originalText = f.root.querySelector('[data-saved-cv-paragraph]');
      expect(originalText).toBeTruthy();
      const check = await f.press(label);
      check.click();
      await visible(f.root, message);
      expect(f.root.querySelector('[data-saved-cv-paragraph]')).toBe(originalText);
      const frozen = f.confirmed.reference;
      expect(f.commands().slice(2)).toEqual([
        [packetRead, { input: frozen }], [receiptRead, { input: f.reference }],
        [checkRecord, { input: f.reference }], [packetRead, { input: frozen }],
      ]);
      expect(f.root.textContent).toContain(f.review.document.fileVersionId);
      expect(f.button('Set up inspection records')).toBeUndefined();
      expect(f.button('Compare with current draft')).toBeTruthy();
      f.prohibitWrites();
    });

  it('keeps an ordinary build free of inspection requests and controls', async () => {
    const f = fixture(false);
    await f.open();
    expect(f.button(label)).toBeUndefined();
    expect(f.files).not.toHaveBeenCalled();
    expect(f.checks).not.toHaveBeenCalled();
  });

  it.each(['generic original', 'failed Check', 'wrong binding', 'other reservation', 'extra claim'] as const)(
    'preserves the original text for %s and reports only unconfirmed inspection', async kind => {
      const f = fixture();
      if (kind === 'generic original') f.files.mockResolvedValue({ state: 'confirmed', binding: {
        ...f.binding, lineage: { kind: 'legacy', proof: 'generic_save_under_v2' },
      } });
      else if (kind === 'failed Check') f.checks.mockRejectedValue(new Error('Unavailable workspace'));
      else if (kind === 'extra claim') f.checks.mockResolvedValue({ state: 'reserved', binding: f.binding, operationId: id(975) });
      else f.checks.mockResolvedValue({
        state: kind === 'other reservation' ? 'reserved' : 'setup_available',
        binding: { ...f.binding, fileVersionId: id(987) },
      });
      await f.open();
      await f.press('Compare saved text');
      await visible(f.root, 'Text matches');
      const text = f.root.querySelector('[data-saved-cv-paragraph]');
      await f.press(label);
      await visible(f.root, 'Unconfirmed');
      expect(f.root.querySelector('[data-saved-cv-paragraph]')).toBe(text);
      expect(f.checks).toHaveBeenCalledTimes(kind === 'generic original' ? 0 : 1);
      expect(f.reads).toHaveBeenCalledTimes(3);
      f.prohibitWrites();
    });

  it.each(['equal bytes', 'wrong order'] as const)('retires the original actions for %s when the packet changes during Check', async change => {
    const f = fixture();
    await f.open();
    await f.press('Compare saved text');
    await visible(f.root, 'Text matches');
    f.reads.mockResolvedValueOnce(f.confirmed).mockImplementationOnce(async () => {
      const changed = structuredClone(f.confirmed);
      if (change === 'equal bytes') changed.review.document.fileVersionId = id(987);
      else changed.reference.packet.binding.members.reverse();
      return changed;
    });
    await f.press(label);
    await visible(f.root, 'Read saved CV again');
    expect(f.button(label)).toBeUndefined();
    expect(f.button('Compare saved text')).toBeUndefined();
    expect(f.button('Compare with current draft')).toBeUndefined();
    expect(f.root.textContent).not.toContain('Setup available');
    f.prohibitWrites();
  });

  it('keeps the later saved draft comparison open while checking the earlier Word inspection record', async () => {
    const { root, call, press, open } = draftPacket();
    await open();
    await press('Compare with current draft');
    await visible(root, '3 sections changed · Revision 2');
    const compared = root.querySelector('[data-draft-comparison]')!;
    const before = call.mock.calls.length;
    expect(call.mock.calls.every(([name]) => name !== checkRecord)).toBe(true);
    await press(label);
    await visible(root, 'Setup available');
    expect(root.querySelector('[data-draft-comparison]')).toBe(compared);
    expect(compared.textContent).toContain('Revision 2');
    expect(call.mock.calls.slice(before).map(([name]) => name)).toEqual([packetRead, receiptRead, checkRecord, packetRead]);
  });

  it.each([
    ['file_unconfirmed', 'Could not verify the original Word file again.'],
    ['unsupported_original', 'This Word format cannot be compared with the draft.'],
    ['draft_unavailable', 'Could not verify the current draft.'],
    ['no_draft', 'No saved draft is linked to this CV.'],
  ] as const)('keeps inspection status tied to the original-file proof when the draft comparison returns %s',
    async (result, message) => {
      let changed = false;
      const f = draftPacket(command => {
        if (!changed) return;
        if (command === packetRead && (result === 'file_unconfirmed' || result === 'unsupported_original')) {
          return { value: { state: 'unavailable', reason: result } };
        }
        if (command === 'read_campaign_cv_draft' && result === 'no_draft') return { value: null };
        if (command === 'read_campaign_cv_draft' && result === 'draft_unavailable') return { value: { unavailable: true } };
      });
      await f.open();
      await f.press('Compare saved text');
      await visible(f.root, 'Text matches');
      const words = f.root.querySelector('[data-saved-cv-paragraph]');
      await f.press(label);
      await visible(f.root, 'Setup available');
      const check = f.button(label);
      changed = true;
      await f.press('Compare with current draft');
      await visible(f.root, message);
      expect(f.root.querySelector('[data-saved-cv-paragraph]')).toBe(words);
      expect(f.call.mock.calls.filter(([name]) => name === checkRecord)).toHaveLength(1);
      if (result === 'file_unconfirmed' || result === 'unsupported_original') {
        expect(f.root.textContent).not.toContain('Setup available');
        expect(check?.isConnected).toBe(false);
        expect(f.button('Compare saved text')).toBeUndefined();
        expect(f.button('Compare with current draft')).toBeUndefined();
        await visible(f.root, 'The Word text below is from an earlier check.');
        await f.press('Close comparison');
        expect(document.activeElement).toBe(f.button('Read saved CV again'));
        changed = false;
        await f.press('Read saved CV again');
        await vi.waitFor(() => expect(f.button(label)).toBeTruthy());
        expect(f.root.textContent).not.toContain('Setup available');
      } else {
        expect(f.root.textContent).toContain('Setup available');
        expect(f.button(label)).toBe(check);
        expect(f.button('Read saved CV again')).toBeUndefined();
      }
    });

  it.each(['first file read', 'later draft read'] as const)(
    'ends a stalled %s at the same deadline and only retires stale file evidence', async stage => {
      let stalled = false, draftReads = 0;
      let release!: (value: unknown) => void;
      const response = new Promise(resolve => { release = resolve; });
      const f = draftPacket(command => {
        if (!stalled) return;
        if (stage === 'first file read' && command === packetRead) return { value: response };
        if (stage === 'later draft read' && command === 'read_campaign_cv_draft' && ++draftReads === 2) {
          return { value: response };
        }
      });
      await f.open();
      await f.press('Compare saved text');
      await visible(f.root, 'Text matches');
      const words = f.root.querySelector('[data-saved-cv-paragraph]');
      await f.press(label);
      await visible(f.root, 'Setup available');
      const comparison = f.button('Compare with current draft')!;
      stalled = true;
      const before = f.call.mock.calls.length;
      vi.useFakeTimers();
      comparison.focus();
      comparison.click();
      await vi.advanceTimersByTimeAsync(9_999);
      expect(f.root.textContent).toContain('Checking the latest saved draft…');
      expect(f.root.textContent).toContain('Setup available');
      const draftRead = 'read_campaign_cv_draft', candidate = 'manage_goal_packet_candidate';
      expect(f.call.mock.calls.slice(before).map(([name]) => name)).toEqual(stage === 'first file read' ? [packetRead]
        : [packetRead, candidate, draftRead, compareText, packetRead, draftRead]);

      await vi.advanceTimersByTimeAsync(1);
      const result = f.root.querySelector('[data-draft-comparison]')!;
      expect(result.textContent).toContain(stage === 'first file read' ? 'Could not verify the original Word file again.'
        : 'Could not verify the current draft.');
      expect(f.root.querySelector('[data-saved-cv-paragraph]')).toBe(words);
      expect(!!f.button(label)).toBe(stage === 'later draft read');
      expect(f.root.textContent!.includes('Setup available')).toBe(stage === 'later draft read');
      expect(!!f.button('Read saved CV again')).toBe(stage === 'first file read');

      const calls = f.call.mock.calls.length, focus = document.activeElement;
      const original = savedPacketCvDraftFixture();
      release(stage === 'first file read' ? original.original : original.current);
      await vi.advanceTimersByTimeAsync(1);
      expect(f.root.querySelector('[data-draft-comparison]')).toBe(result);
      expect(f.call.mock.calls).toHaveLength(calls);
      expect(document.activeElement).toBe(focus);
    });

  it.each(['before', 'after'] as const)('reports Unconfirmed when retained navigation is lost %s the native Check', async stage => {
    const f = fixture();
    let retained = stage === 'after';
    disposals.push(bindInspectionNavigation(window, async () => retained));
    f.checks.mockImplementationOnce(async () => {
      retained = false;
      return { state: 'setup_available', binding: f.binding };
    });
    await f.open();
    await f.press(label);
    await visible(f.root, 'Unconfirmed');
    expect(f.reads).toHaveBeenCalledTimes(3);
    expect(f.checks).toHaveBeenCalledTimes(stage === 'after' ? 1 : 0);
    expect(f.root.textContent).not.toContain('Setup available');
    expect(f.button('Compare saved text')).toBeTruthy();
    f.prohibitWrites();
  });

  it('keeps focus and selected Word text in place during deliberate and late inspection attempts', async () => {
    const f = fixture();
    await f.open();
    await f.press('Compare saved text');
    await visible(f.root, 'Text matches');
    const words = f.root.querySelector('[data-saved-cv-paragraph]')!;
    const selectWords = () => {
      const selection = document.getSelection()!;
      selection.removeAllRanges();
      const range = document.createRange();
      range.selectNodeContents(words);
      selection.addRange(range);
      document.dispatchEvent(new Event('selectionchange'));
      return selection;
    };
    const position = document.activeElement;
    const selection = selectWords();
    f.button(label)!.click();
    expect(document.activeElement).toBe(position);
    expect(selection.toString()).toBe(words.textContent);
    expect(f.reads).toHaveBeenCalledTimes(1);
    expect(f.checks).not.toHaveBeenCalled();
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));

    let reply!: (result: unknown) => void;
    f.checks.mockImplementationOnce(() => new Promise(resolve => { reply = resolve; }));
    const check = await f.press(label);
    await vi.waitFor(() => expect(reply).toBeTypeOf('function'));
    for (const code of ['Enter', 'NumpadEnter', 'Space']) {
      const event = { code, key: code === 'Space' ? ' ' : 'Enter', bubbles: true, cancelable: true };
      check.dispatchEvent(new KeyboardEvent('keydown', event));
      check.click();
      check.dispatchEvent(new KeyboardEvent('keyup', event));
    }
    const selected = selectWords();
    reply({ state: 'setup_available', binding: f.binding });
    await tick();
    expect(f.checks).toHaveBeenCalledTimes(1);
    expect(f.root.textContent).not.toContain('Setup available.');
    expect(selected.toString()).toBe(words.textContent);
    expect(f.root.querySelector('[data-saved-cv-paragraph]')).toBe(words);
    expect(document.activeElement).toBe(check);
    f.prohibitWrites();
  });

  it.each([
    ['setup_available', 'Setup available', 'reader'], ['reserved', reserved, 'reader'],
    ['recorded', recorded, 'Direct'], ['recorded', recorded, 'Agent'],
  ] as const)(
    'ignores a pending %s result (%s) after Back from %s', async (state, result, path) => {
    const f = fixture();
    let reply!: (result: unknown) => void;
    f.checks.mockImplementationOnce(() => new Promise(resolve => { reply = resolve; }));
    await f.open(path);
    await f.press(label);
    await vi.waitFor(() => expect(reply).toBeTypeOf('function'));
    await f.press('Back to packet');
    reply({ state, binding: f.binding });
    await tick();
    expect(f.root.textContent).not.toContain(result);
    expect(f.root.querySelector('[data-saved-packet-cv-reader]')).toBeNull();
    await f.readOriginal();
    await vi.waitFor(() => expect(f.button(label)).toBeTruthy());
    expect(f.checks).toHaveBeenCalledTimes(1);
    expect(f.root.textContent).not.toContain(result);
    f.prohibitWrites();
  });
});
