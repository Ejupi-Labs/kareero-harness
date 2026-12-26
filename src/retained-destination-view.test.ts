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
