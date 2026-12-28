// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { PacketReceipt } from './campaign-document-packet';
import type { SavedApplicationPackets } from './native-saved-application-packets';
import { mountSavedApplicationPackets } from './saved-application-packets';

const id = (n: number) => '123e4567-e89b-42d3-a456-' + String(n).padStart(12, '0');
const goalId = id(4);
function receipt(version: number, panta = false): PacketReceipt {
  const identity = { authority: 'greenhouse', tenant: 'sample', postingId: '44' };
  const revision = { verificationId: id(8), responseSha256: 'a'.repeat(64), contentSha256: 'b'.repeat(64), textSha256: 'c'.repeat(64) };
  return {
    operation: { packetVersionId: id(version), reviewDigest: 'a'.repeat(64) }, state: 'saved',
    binding: {
      ...(panta ? { pantaContextId: id(7) } : { campaignId: id(6) }), assessmentId: id(9),
      selection: { goalId, vacancyId: id(5), postingIndex: null, revision: 'd'.repeat(64) },
      source: { goalId, vacancyId: id(5), listingTitle: '<Data> analyst', officialSource: { ...identity, ...revision } },
      eligibility: { goalId, assessmentId: id(9), vacancySourceIdentity: identity,
        observationRevision: { identity, ...revision }, selectedFacts: [] },
      members: [
        { role: 'cover_letter', filename: 'same.docx', fileVersionId: id(11), contentDigest: 'e'.repeat(64) },
        { role: 'cv', filename: 'same.docx', fileVersionId: id(12), contentDigest: 'f'.repeat(64) },
      ],
    },
  };
}
const page = (...packets: PacketReceipt[]) => ({
  packets, versions: packets.map(p => p.operation.packetVersionId), nextBefore: null,
});
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}
const flush = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
let host: HTMLElement;
let visit: ReturnType<typeof mountSavedApplicationPackets>;
function buttons(label: string) {
  return [...host.querySelectorAll('button')].filter(node => node.textContent === label && !node.closest('[hidden]'));
}
function press(label: string, index = 0) {
  const node = buttons(label)[index];
  node.focus();
  node.click();
  return node;
}
function setup(list = vi.fn().mockResolvedValue(page(receipt(1))), check = vi.fn().mockImplementation(async p => p)) {
  const read = vi.fn().mockResolvedValue({ state: 'unavailable', reason: 'unsupported_original' });
  const compare = vi.fn(), back = vi.fn();
  const service: SavedApplicationPackets = { list, check, cv: { read, compare } };
  visit = mountSavedApplicationPackets(host, goalId, service, back);
  return { list, check, read, compare, back };
}
beforeEach(() => {
  host = document.createElement('div');
  document.body.append(host);
});
afterEach(() => {
  visit?.dispose();
  document.body.replaceChildren();
  document.getSelection()?.removeAllRanges();
  document.documentElement.scrollTop = 0;
  vi.useRealTimers();
});

describe('Saved application packets', () => {
  it('distinguishes sets for the same posting, checks the frozen row and returns to its exact position', async () => {
    const earlier = receipt(2);
    const { check, read, compare, back } = setup(vi.fn().mockResolvedValue(page(receipt(1, true), earlier)));
    expect(document.activeElement?.textContent).toBe('Saved application packets');
    await flush();
    const [panta, campaign] = buttons('View packet');
    for (const [node, source, version] of [[panta, 'Panta', 1], [campaign, 'Campaign', 2]] as const) {
      const description = document.getElementById(node.getAttribute('aria-describedby')!)!.textContent!;
      for (const text of ['<Data> analyst', source, 'greenhouse', 'sample', '44', id(version)]) expect(description).toContain(text);
    }
    expect(host.querySelector('data')).toBeNull();
    earlier.binding.members.reverse();
    document.documentElement.scrollTop = 400;
    press('View packet', 1);
    campaign.click();
    await flush();
    expect(check.mock.calls).toEqual([[receipt(2)]]);
    const detail = document.activeElement!.closest('section')!;
    const content = detail.textContent!;
    for (const text of [id(2), 'a'.repeat(64), id(11), id(12), 'e'.repeat(64), 'f'.repeat(64)]) expect(content).toContain(text);
    expect(content.indexOf(id(11))).toBeLessThan(content.indexOf(id(12)));
    expect(content.match(/same\.docx/g)).toHaveLength(2);
    expect(read).not.toHaveBeenCalled();
    press('Read saved CV');
    await flush();
    expect(read.mock.calls).toEqual([[{ packet: receipt(2), memberIndex: 1,
      entry: { goalId, campaignId: id(6), vacancyId: id(5) } }]]);
    expect(host.textContent).toContain('not a supported original');
    expect(compare).not.toHaveBeenCalled();
    press('Back to packet');
    document.documentElement.scrollTop = 10;
    press('Back to saved packets');
    expect(document.activeElement).toBe(campaign);
    expect(document.documentElement.scrollTop).toBe(400);
    press('View packet');
    await flush();
    expect(buttons('Read saved CV')).toHaveLength(0);
    expect(read).toHaveBeenCalledTimes(1);
    press('Back to saved packets');
    expect(document.activeElement).toBe(panta);
    press('Back to document review history').click();
    expect(back).toHaveBeenCalledOnce();
  });

  it('uses the entire review-only page and retries the same failed cursor without replacing rows', async () => {
    const versions = Array.from({ length: 50 }, (_, i) => id(100 + i));
    const list = vi.fn().mockResolvedValueOnce({ packets: [], versions, nextBefore: id(149) })
      .mockRejectedValueOnce(Error('private')).mockResolvedValueOnce(page(receipt(2)));
    setup(list);
    await flush();
    expect(host.textContent).toContain('review');
    expect(list.mock.calls).toEqual([[null, new Set()]]);
    press('Show older packets').click();
    await flush();
    expect(list).toHaveBeenCalledTimes(2);
    expect(host.textContent).not.toContain('private');
    press('Try again');
    await flush();
    expect(list.mock.calls.slice(1)).toEqual([[id(149), new Set(versions)], [id(149), new Set(versions)]]);
    expect(buttons('View packet')).toHaveLength(1);
    expect(buttons('Show older packets')).toHaveLength(0);
  });

  it.each(['unchanged', 'scroll', 'wheel', 'departure'])(
    'checks who still owns the older page after the loading message shortens it (%s)', async action => {
      const later = deferred<ReturnType<typeof page>>();
      const versions = Array.from({ length: 50 }, (_, i) => id(100 + i));
      const list = vi.fn().mockResolvedValueOnce({ packets: [], versions, nextBefore: id(149) })
        .mockReturnValueOnce(later.promise);
      const { back } = setup(list);
      await flush();
      const status = host.querySelector<HTMLElement>('[role=status]')!;
      expect(status.textContent).toBe('This page contains only reviews. No packets were saved on this page.');
      const scroller = document.scrollingElement ?? document.documentElement;
      scroller.scrollTop = 320;
      // jsdom has no layout. Model the clamp at the write, before the queued scroll event.
      const text = Object.getOwnPropertyDescriptor(Node.prototype, 'textContent')!;
      Object.defineProperty(status, 'textContent', {
        get: text.get,
        set(value: string) {
          text.set!.call(status, value);
          if (value === 'Loading older packets…') scroller.scrollTop = 240;
        },
      });
      const trigger = press('Show older packets');
      expect(scroller.scrollTop).toBe(240);
      expect(list.mock.calls[1]).toEqual([id(149), new Set(versions)]);
      await flush();
      document.dispatchEvent(new Event('scroll'));
      if (action === 'scroll') {
        scroller.scrollTop = 125;
        document.dispatchEvent(new Event('scroll'));
      } else if (action === 'wheel') {
        document.dispatchEvent(new WheelEvent('wheel'));
      } else if (action === 'departure') {
        press('Back to document review history');
        expect(back).toHaveBeenCalledOnce();
        host.tabIndex = -1;
        host.focus();
      }
      later.resolve(page(receipt(2), receipt(3, true)));
      await flush();
      expect(list).toHaveBeenCalledTimes(2);
      if (action === 'departure') {
        expect(host.childElementCount).toBe(0);
        expect(document.activeElement).toBe(host);
        return;
      }
      const rows = buttons('View packet');
      expect(rows).toHaveLength(2);
      expect(rows[0].getAttribute('aria-describedby')).toBe('packet-history-' + id(2));
      if (action === 'unchanged') {
        expect(document.activeElement).toBe(rows[0]);
        expect(trigger.hidden).toBe(true);
      } else {
        expect(document.activeElement).toBe(trigger);
        expect(trigger.getAttribute('aria-disabled')).toBe('true');
        expect(scroller.scrollTop).toBe(action === 'scroll' ? 125 : 240);
      }
    },
  );

  it('keeps already loaded rows on a refused page and ignores a late page after leaving', async () => {
    const later = deferred<ReturnType<typeof page>>();
    const versions = Array.from({ length: 50 }, (_, i) => id(200 + i));
    const list = vi.fn().mockResolvedValueOnce({ packets: [receipt(200)], versions, nextBefore: id(249) })
      .mockResolvedValueOnce(null).mockReturnValue(later.promise);
    setup(list);
    await flush();
    const [first] = buttons('View packet');
    press('Show older packets');
    await flush();
    expect(buttons('View packet')).toEqual([first]);
    press('Try again');
    press('Back to document review history');
    const before = host.textContent;
    later.resolve(page(receipt(1)));
    await flush();
    expect(host.textContent).toBe(before);
  });

  it('does not present a stale packet or expose a changed set and retires a timed out check', async () => {
    vi.useFakeTimers();
    const late = deferred<PacketReceipt>(), timed = deferred<PacketReceipt>();
    const check = vi.fn().mockReturnValueOnce(late.promise).mockReturnValueOnce(timed.promise)
      .mockResolvedValueOnce(receipt(1)).mockResolvedValueOnce(receipt(2));
    setup(vi.fn().mockResolvedValue(page(receipt(1), receipt(2))), check);
    await flush();
    press('View packet');
    press('Back to saved packets');
    press('View packet', 1);
    late.resolve(receipt(1));
    await flush();
    expect(host.textContent).not.toContain('same.docx');
    await vi.advanceTimersByTimeAsync(10_001);
    press('Try again');
    await flush();
    expect(host.textContent).not.toContain('same.docx');
    press('Try again');
    await flush();
    timed.resolve(receipt(2));
    await flush();
    expect(check).toHaveBeenCalledTimes(4);
    expect(buttons('Read saved CV')).toHaveLength(1);
  });

  it('preserves selected progress and does not steal focus on delayed arrival', async () => {
    const held = deferred<PacketReceipt>();
    setup(undefined, vi.fn().mockReturnValue(held.promise));
    await flush();
    press('View packet');
    const exit = buttons('Back to saved packets')[0];
    exit.focus();
    const progress = exit.closest('section')!.querySelector('[role=status]')!;
    const range = document.createRange();
    range.selectNodeContents(progress);
    document.getSelection()!.removeAllRanges();
    document.getSelection()!.addRange(range);
    const message = progress.textContent;
    held.resolve(receipt(1));
    await flush();
    expect(document.getSelection()?.toString()).toBe(message);
    expect(host.textContent).not.toContain('same.docx');
    document.getSelection()?.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    expect(document.activeElement).toBe(exit);
    expect(buttons('Read saved CV')).toHaveLength(1);
  });

  it('distinguishes an empty goal from a failed read without scanning more pages', async () => {
    const list = vi.fn().mockResolvedValueOnce(null).mockResolvedValueOnce(page());
    setup(list);
    await flush();
    expect(host.textContent).toContain('Could not confirm');
    press('Try again');
    await flush();
    expect(host.textContent).toContain('No saved packets for this goal.');
    expect(buttons('View packet')).toHaveLength(0);
    expect(list.mock.calls).toEqual([[null, new Set()], [null, new Set()]]);
  });

  it('does not publish a delayed reader result after returning to the list', async () => {
    const late = deferred<unknown>();
    const { read, check } = setup();
    read.mockReturnValue(late.promise);
    await flush();
    const view = press('View packet');
    await flush();
    const cv = press('Read saved CV');
    cv.click();
    expect(read).toHaveBeenCalledTimes(1);
    press('Back to saved packets');
    cv.click();
    late.resolve({ state: 'unavailable', reason: 'unsupported_original' });
    await flush();
    expect(read).toHaveBeenCalledTimes(1);
    expect(check).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(view);
    expect(host.textContent).not.toContain('not a supported original');
  });

  it('rejects a repeated version on a later page before inserting any of its rows', async () => {
    const versions = Array.from({ length: 50 }, (_, i) => id(300 + i));
    const list = vi.fn().mockResolvedValueOnce({ packets: [receipt(300)], versions, nextBefore: id(349) })
      .mockResolvedValueOnce(page(receipt(400), receipt(303))).mockResolvedValueOnce(page(receipt(400)));
    setup(list);
    await flush();
    const [first] = buttons('View packet');
    press('Show older packets');
    await flush();
    expect(buttons('View packet')).toEqual([first]);
    press('Try again');
    await flush();
    expect(buttons('View packet')).toHaveLength(2);
    expect(buttons('View packet')[0]).toBe(first);
    expect(list.mock.calls[2]).toEqual([id(349), new Set(versions)]);
  });
});
