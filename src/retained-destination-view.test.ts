// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { RetainedDestinationChecks, RetainedDestinationStatus } from './retained-destination-checks';
import { mountRetainedDestinationChecks } from './retained-destination-view';

const operation = '10000000-0000-4000-8000-000000000003';
const consent = '10000000-0000-4000-8000-000000000004';
const row = { operation, kind: 'keepSource' as const };
const tick = async () => { await Promise.resolve(); await Promise.resolve(); };
const button = (text: string) => Array.from(document.querySelectorAll('button')).find(node => node.textContent === text)!;

function fixture() {
  const area = document.createElement('div'), status = document.createElement('p'), outside = document.createElement('button');
  status.setAttribute('role', 'status');
  document.body.append(area, status, outside);
  const api = {
    list: vi.fn<RetainedDestinationChecks['list']>().mockResolvedValue([row]),
    check: vi.fn<RetainedDestinationChecks['check']>().mockResolvedValue('sourceRemoved'),
    review: vi.fn<RetainedDestinationChecks['review']>().mockResolvedValue({ operation, consent, status: 'sourceRemoved' }),
    ack: vi.fn<RetainedDestinationChecks['ack']>().mockResolvedValue(undefined),
    cancel: vi.fn<RetainedDestinationChecks['cancel']>().mockResolvedValue(undefined),
  };
  const mounted = mountRetainedDestinationChecks(area, { api, status, goalTitle: 'Water engineering', active: () => true });
  return { area, status, outside, api, mounted };
}

afterEach(() => document.body.replaceChildren());

describe('saved item checks', () => {
  it('loads only on deliberate expansion, then checks and separately removes one reference', async () => {
    const { api, status, area, mounted } = fixture();
    expect(api.list).not.toHaveBeenCalled();
    const expand = button('Check saved items');
    expect(expand.getAttribute('aria-expanded')).toBe('false');
    expand.click();
    await tick();
    expect(api.list).toHaveBeenCalledOnce();
    expect(api.check).not.toHaveBeenCalled();
    expect(area.textContent).toContain(operation);
    button('Check').click();
    await tick();
    expect(api.check).toHaveBeenCalledExactlyOnceWith(operation);
    expect(status.textContent).toContain('source was removed');
    button('Remove check reference').click();
    await tick();
    expect(api.review).toHaveBeenCalledExactlyOnceWith(operation);
    expect(api.ack).not.toHaveBeenCalled();
    button('Confirm removal of check reference').click();
    await tick();
    expect(api.ack).toHaveBeenCalledExactlyOnceWith(operation, consent);
    expect(area.textContent).not.toContain(operation);
    expect(status.textContent).toContain('Check reference removed');
    expect(document.querySelectorAll('[role=status]')).toHaveLength(1);
    mounted.dispose();
  });

  it('clears loading on immediate collapse and rejects the old list after reopening', async () => {
    const { api, status, area, mounted } = fixture();
    let finish!: (records: typeof row[]) => void;
    api.list.mockReturnValueOnce(new Promise(resolve => { finish = resolve; })).mockResolvedValueOnce([]);
    const expand = button('Check saved items');
    expand.click();
    expect(status.textContent).toBe('Checking saved item references…');
    expand.click();
    expect(expand.getAttribute('aria-expanded')).toBe('false');
    expect(status.textContent).toBe('');
    expand.click();
    await tick();
    expect(status.textContent).toBe('No saved item check references for this goal.');
    finish([row]);
    await tick();
    expect(area.textContent).not.toContain(operation);
    expect(status.textContent).toBe('No saved item check references for this goal.');
    expect(api.list).toHaveBeenCalledTimes(2);
    mounted.dispose();
  });

  it('shows a delayed result beside its own reference and disables competitors without stealing focus', async () => {
    const { api, status, area, mounted } = fixture();
    const other = '10000000-0000-4000-8000-000000000005';
    api.list.mockResolvedValueOnce([{ ...row, kind: 'saveMatch' }, { ...row, operation: other }]);
    let resolve!: (value: RetainedDestinationStatus) => void;
    api.check.mockReturnValueOnce(new Promise(done => { resolve = done; }));
    button('Check saved items').click();
    await tick();
    const [itemA, itemB] = [...area.querySelectorAll('li')];
    const checkA = itemA!.querySelector('button')!, checkB = itemB!.querySelector('button')!;
    checkA.focus();
    checkA.click();
    expect(checkB.getAttribute('aria-disabled')).toBe('true');
    expect(checkB.textContent).toContain('unavailable');
    checkB.focus();
    const enter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
    checkB.dispatchEvent(enter);
    expect(enter.defaultPrevented).toBe(true);
    checkB.click();
    expect(api.check.mock.calls).toEqual([[operation]]);
    resolve('saved');
    await tick();
    expect(document.activeElement).toBe(checkB);
    expect(checkB.hasAttribute('aria-disabled')).toBe(false);
    expect(checkB.textContent).toBe('Check');
    expect(itemA!.textContent).toContain('currently saved');
    expect(itemB!.textContent).not.toContain('currently saved');
    expect(status.textContent).toContain(operation);
    expect(status.textContent).not.toContain(other);
    expect(document.querySelectorAll('[role=status]')).toHaveLength(1);

    api.review.mockResolvedValueOnce({ operation, consent, status: 'saved' });
    button('Remove check reference').click();
    await tick();
    expect(checkA.getAttribute('aria-disabled')).toBe('true');
    expect(checkB.getAttribute('aria-disabled')).toBe('true');
    checkB.click();
    expect(api.check.mock.calls).toEqual([[operation]]);
    button('Keep check reference').click();
    await tick();
    expect(checkB.hasAttribute('aria-disabled')).toBe(false);
    expect(document.activeElement).toBe(checkB);
    checkB.click();
    await tick();
    expect(status.textContent).toContain(other);
    expect(itemB!.textContent).toContain('source was removed');
    expect(itemA!.textContent).toContain('currently saved');
    mounted.dispose();
  });

  it('distinguishes a checked missing item from unavailable and ignores a disposed reply', async () => {
    const { api, status, outside, mounted } = fixture();
    button('Check saved items').click();
    await tick();
    api.check.mockResolvedValueOnce('missing');
    button('Check').click();
    await tick();
    expect(status.textContent).toContain('No matching');
    api.check.mockRejectedValueOnce(new Error('private details'));
    button('Check').click();
    await tick();
    expect(status.textContent).toContain('unavailable');
    expect(status.textContent).not.toContain('private details');
    let reply!: (status: RetainedDestinationStatus) => void;
    api.check.mockReturnValueOnce(new Promise(resolve => { reply = resolve; }));
    button('Check').click();
    outside.focus();
    mounted.dispose();
    reply('sourceKept');
    await tick();
    expect(document.activeElement).toBe(outside);
    expect(status.textContent).not.toContain('still kept');
  });
});

it('keeps focus with later reading and cancels only the earned reference choice', async () => {
  const { api, outside, area, mounted } = fixture();
  button('Check saved items').click();
  await tick();
  button('Check').click();
  await tick();
  let resolve!: (value: Awaited<ReturnType<RetainedDestinationChecks['review']>>) => void;
  api.review.mockReturnValueOnce(new Promise(done => { resolve = done; }));
  const review = button('Remove check reference');
  review.focus();
  review.click();
  outside.focus();
  resolve({ operation, consent, status: 'sourceRemoved' });
  await tick();
  expect(document.activeElement).toBe(outside);
  expect(api.ack).not.toHaveBeenCalled();
  button('Keep check reference').click();
  await tick();
  expect(api.cancel).toHaveBeenCalledExactlyOnceWith(operation, consent);
  expect(area.textContent).toContain(operation);
  expect(button('Confirm removal of check reference')).toBeUndefined();
  mounted.dispose();
});

it.each(['close', 'dispose'])('cancels the exact late acknowledgement review after %s without restoring UI', async exit => {
  const { api, status, outside, mounted } = fixture();
  button('Check saved items').click();
  await tick();
  button('Check').click();
  await tick();
  let resolve!: (value: Awaited<ReturnType<RetainedDestinationChecks['review']>>) => void;
  api.review.mockReturnValueOnce(new Promise(done => { resolve = done; }));
  button('Remove check reference').click();
  if (exit === 'close') button('Check saved items').click();
  else mounted.dispose();
  outside.focus();
  const prior = status.textContent;
  resolve({ operation, consent, status: 'sourceRemoved' });
  await tick();
  expect(api.cancel).toHaveBeenCalledExactlyOnceWith(operation, consent);
  expect(api.ack).not.toHaveBeenCalled();
  expect(button('Confirm removal of check reference')).toBeUndefined();
  expect(status.textContent).toBe(prior);
  expect(document.activeElement).toBe(outside);
  mounted.dispose();
});
