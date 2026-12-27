import { describe, expect, it, vi } from 'vitest';
import { RetainedSearchEntry } from './retained-search-entry';
import { createRetainedDestinationChecks } from './retained-destination-checks';

const id = (n: number) => `10000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const handle = id(1), goal = id(2), operation = id(3), consent = id(4), foreign = id(5);
const row = { operation, kind: 'saveMatch' };
const review = { operation, consent, status: 'saved' };

describe('independent destination Check boundary', () => {
  it('uses only scoped operation and one-use consent in the exact native shapes', async () => {
    const invoke = vi.fn(async (command: string) => {
      switch (command) {
        case 'list_retained_destination_checks': return [row];
        case 'check_retained_destination': return 'saved';
        case 'review_retained_destination_ack': return review;
        case 'ack_retained_destination_check': return null;
        default: throw new Error('unexpected command');
      }
    });
    const api = createRetainedDestinationChecks(new RetainedSearchEntry(invoke, goal, Promise.resolve(handle)), invoke);
    expect(invoke).not.toHaveBeenCalled();
    await expect(api.check(operation)).rejects.toThrow();
    expect(await api.list()).toEqual([row]);
    await expect(api.check(foreign)).rejects.toThrow();
    await expect(api.review(operation)).rejects.toThrow();
    expect(await api.check(operation)).toBe('saved');
    expect(await api.review(operation)).toEqual(review);
    await expect(api.ack(foreign, consent)).rejects.toThrow();
    await expect(api.ack(operation, consent)).resolves.toBeUndefined();
    await expect(api.ack(operation, consent)).rejects.toThrow();
    expect(invoke.mock.calls).toEqual([
      ['list_retained_destination_checks', { input: { entry: handle } }],
      ['check_retained_destination', { input: { entry: handle, operation } }],
      ['review_retained_destination_ack', { input: { entry: handle, operation } }],
      ['ack_retained_destination_check', { input: { entry: handle, operation, consent } }],
    ]);
  });

  it('refuses alien fields, duplicate operations, incompatible status and crossed or changed review', async () => {
    const invoke = vi.fn<(command: string) => Promise<unknown>>();
    const api = createRetainedDestinationChecks(new RetainedSearchEntry(invoke, goal, Promise.resolve(handle)), invoke);
    for (const bad of [[{ ...row, listingId: 'private' }], [row, row], [{ ...row, kind: 'unknown' }]]) {
      invoke.mockResolvedValueOnce(bad);
      await expect(api.list()).rejects.toThrow();
    }
    invoke.mockResolvedValueOnce([row]);
    await api.list();
    invoke.mockResolvedValueOnce('sourceKept');
    await expect(api.check(operation)).rejects.toThrow();
    invoke.mockResolvedValueOnce('saved').mockResolvedValueOnce({ ...review, operation: foreign });
    await api.check(operation);
    await expect(api.review(operation)).rejects.toThrow();
    invoke.mockResolvedValueOnce('saved').mockResolvedValueOnce({ ...review, status: 'missing' });
    await api.check(operation);
    await expect(api.review(operation)).rejects.toThrow();
    await expect(api.ack(operation, consent)).rejects.toThrow();
  });

  it('does not disclose a suspended entry result or let it issue a review', async () => {
    let finish!: (value: unknown) => void;
    const pending = new Promise(resolve => { finish = resolve; });
    const invoke = vi.fn(async (command: string) => command === 'check_retained_destination' ? pending : [row]);
    const entry = new RetainedSearchEntry(invoke, goal, Promise.resolve(handle));
    const api = createRetainedDestinationChecks(entry, invoke);
    await api.list();
    const check = api.check(operation);
    await Promise.resolve();
    entry.close();
    finish('saved');
    await expect(check).rejects.toThrow();
    await expect(api.review(operation)).rejects.toThrow();
  });
});
