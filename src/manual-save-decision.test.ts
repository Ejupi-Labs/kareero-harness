import { expect, it, vi } from 'vitest';
import { packetAdapter, type Operation } from './local-packets';

const id = (n: number) => '10000000-0000-4000-8000-' + String(n).padStart(12, '0');
const listing = {
  goalId: id(1), listingId: id(2), title: 'Lab assistant', url: 'https://work.example/jobs/lab',
  employer: null, excerpt: null, enteredAt: '2026-12-01T10:20:30.000Z',
};
const operation: Operation = {
  goalId: listing.goalId, vacancyId: 'manual:' + listing.listingId, operationId: id(3), digest: 'c'.repeat(64),
};

it('closes the precise manual save using only the original operation', async () => {
  const request = vi.fn(async () => ({ status: 'closed', operation }));
  const api = packetAdapter(request, { listing });
  expect(await api.closeUnfinished(operation)).toBeNull();
  expect(request.mock.calls).toEqual([['close_unfinished_packet_save', { input: operation }]]);
});

it('refuses another goal, listing or source before requesting a close', async () => {
  const request = vi.fn(async () => null);
  const api = packetAdapter(request, { listing });
  for (const change of [
    { goalId: id(4) }, { vacancyId: 'manual:' + id(5) }, { vacancyId: 'browser:' + id(2) },
    { vacancyId: 'panta:' + id(2) }, { vacancyId: 'manual:' }, { digest: 'z'.repeat(64) },
    { operationId: 'another operation' }, { title: listing.title },
  ]) {
    await expect(api.closeUnfinished({ ...operation, ...change })).rejects.toThrow('packet_response_unavailable');
  }
  for (const vacancyId of ['browser:' + id(2), 'panta:' + id(2), 'manual:broken']) {
    await expect(packetAdapter(request).closeUnfinished({ ...operation, vacancyId })).rejects.toThrow('packet_response_unavailable');
  }
  expect(request).not.toHaveBeenCalled();
});

it('treats a different receipt, ambiguous winner or absent reply as unconfirmed', async () => {
  for (const reply of [
    null, { status: 'closed', operation, version: null }, { status: 'saved', version: null },
    { status: 'closed', operation: { ...operation, digest: 'a'.repeat(64) } },
    { status: 'closed', operation: { ...operation, operationId: id(7) } },
    { status: 'closed', operation: { ...operation, vacancyId: 'browser:' + id(2) } },
    { status: 'closed', operation: { ...operation, goalId: id(8) } },
    { status: 'closed', operation: { ...operation, title: listing.title } },
  ]) {
    const api = packetAdapter(async () => reply, { listing });
    await expect(api.closeUnfinished(operation)).rejects.toThrow('packet_response_unavailable');
  }
});

it('does not follow a replacement operation while awaiting closure', async () => {
  const pending = { ...operation };
  const request = vi.fn(async () => {
    pending.operationId = id(9);
    return { status: 'closed', operation: { ...pending } };
  });
  await expect(packetAdapter(request, { listing }).closeUnfinished(pending)).rejects.toThrow('packet_response_unavailable');
  expect(request.mock.calls).toEqual([['close_unfinished_packet_save', { input: operation }]]);
});
