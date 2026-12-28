import { expect, it, vi } from 'vitest';
import type { ApprovedApplicationReview } from './approved-application-review';
import { createApplicationFollowupAdapter, type ApplicationSummary } from './local-application-followup';
import type { Invoke } from './local-goals';

const id = (n: number) => '50db9d63-18cf-46e6-9cf9-' + String(n).padStart(12, '0');
const selected = { attemptId: id(1), previewId: id(2) };
const immutable = {
  ...selected, goalId: id(3), vacancyId: 'original-warehouse-role', packetVersion: id(4),
  role: 'Warehouse assistant', source: 'Saved posting', observedAt: '2026-10-01T10:00:00Z',
  destination: 'https://127.0.0.1:18761/applications', destinationId: id(5), payloadSha256: 'a'.repeat(64),
};
const original: ApprovedApplicationReview = {
  ...immutable, goalTitle: 'Original goal', versionNumber: 1, requiresCheckpoint: true,
  form: { name: '', replyAddress: '', message: '<p>My original message.</p>\nSecond line.' },
  documents: [
    { filename: 'CV.docx', sha256: 'b'.repeat(64), paragraphs: ['Counted stock.', '', 'Prepared reports.'] },
    { filename: 'Cover letter.docx', sha256: 'c'.repeat(64), paragraphs: ['My earlier letter.'] },
  ],
};
const attempt: ApplicationSummary = {
  ...immutable, goalTitle: 'Renamed goal', approvedAt: '2026-10-01T10:30:00Z', state: 'unconfirmed', receipt: null,
};
const command = ['read_approved_application', { input: selected }];

function adapter(call: Invoke) {
  return createApplicationFollowupAdapter(call as Parameters<typeof createApplicationFollowupAdapter>[0]);
}

it('reads only the selected approval in all five delivery states without acting on the checkpoint', async () => {
  for (const state of ['approved', 'stopped', 'unconfirmed', 'retryAvailable', 'sent'] as const) {
    const receipt = state === 'sent' ? { receiptId: id(6), receivedAt: '2026-10-01T11:00:00Z' } : null;
    const value = structuredClone(original);
    const call = vi.fn<Invoke>().mockResolvedValue(value);
    const api = adapter(call);
    expect(call).not.toHaveBeenCalled();
    const result = await api.readOriginal({ ...attempt, state, receipt });
    value.form.message = 'Later draft';
    value.documents[0].paragraphs.reverse();
    expect(result).toEqual(original);
    expect(call.mock.calls).toEqual([command]);
  }
});

it('accepts earlier approvals without optional metadata and keeps explicitly empty text', async () => {
  const earlier = structuredClone(original);
  delete earlier.goalTitle;
  delete earlier.versionNumber;
  earlier.form.message = '';
  earlier.documents[1].paragraphs = [];
  for (const value of [earlier, { ...earlier, goalTitle: '', versionNumber: null }]) {
    const call = vi.fn<Invoke>().mockResolvedValue(value);
    expect(await adapter(call).readOriginal({ ...attempt, goalTitle: null })).toEqual(value);
    expect(call.mock.calls).toEqual([command]);
  }
});

it('requires every immutable field, even when two applications have the same title', async () => {
  const substitutions = {
    attemptId: id(10), previewId: id(11), goalId: id(12), vacancyId: 'other', packetVersion: id(13),
    role: 'Shift lead', source: 'Other posting', observedAt: '2026-10-01T11:00:00Z',
    destination: 'https://127.0.0.1:18762/applications', destinationId: id(14), payloadSha256: 'd'.repeat(64),
  };
  for (const [field, value] of Object.entries(substitutions)) {
    const call = vi.fn<Invoke>().mockResolvedValue({ ...original, [field]: value });
    await expect(adapter(call).readOriginal(attempt), field).rejects.toThrow('unavailable');
    expect(call.mock.calls).toEqual([command]);
  }
});

it('binds immutable evidence before awaiting the stored review', async () => {
  const current = { ...attempt };
  const call = vi.fn<Invoke>(async () => {
    current.packetVersion = id(80);
    return { ...original, packetVersion: current.packetVersion };
  });
  await expect(adapter(call).readOriginal(current)).rejects.toThrow('unavailable');
  expect(call.mock.calls).toEqual([command]);
});

it('rejects malformed or extended approvals, forms, document order, digests and paragraphs', async () => {
  const [cv, letter] = original.documents;
  const sparse = ['first', 'second'];
  Reflect.deleteProperty(sparse, 0);
  const documents = [cv, letter];
  Reflect.deleteProperty(documents, 1);
  const malformed = [
    null, {}, { ...original, state: 'sent' }, { ...original, goalTitle: null },
    ...[-1, 0, '1', 1.5, 2 ** 32].map(versionNumber => ({ ...original, versionNumber })),
    { ...original, requiresCheckpoint: 'false' }, { ...original, form: null },
    ...[{ name: 'a'.repeat(161) }, { replyAddress: 'b'.repeat(321) }, { name: 'First\nLast' },
      { replyAddress: 'address\t' }, { message: 'invalid\0text' }, { message: 'a'.repeat(4001) }]
      .map(change => ({ ...original, form: { ...original.form, ...change } })),
    ...['message', 'name', 'replyAddress', 'extra'].map(field => ({ ...original, form: { ...original.form, [field]: false } })),
    ...[[letter, cv], [cv], [cv, letter, letter], documents, [cv, cv], [null, letter],
      [{ ...cv, filename: 'Other.docx' }, letter], [cv, { ...letter, role: 'cv' }],
      [{ ...cv, sha256: 'x'.repeat(64) }, letter], [cv, { ...letter, paragraphs: [null] }],
      [{ ...cv, paragraphs: sparse }, letter]].map(documents => ({ ...original, documents })),
  ];
  for (const value of malformed) {
    const call = vi.fn<Invoke>().mockResolvedValue(value);
    await expect(adapter(call).readOriginal(attempt)).rejects.toThrow('unavailable');
    expect(call.mock.calls).toEqual([command]);
  }
});

it('rejects invalid IDs before reading and never retries a failed local read', async () => {
  const call = vi.fn<Invoke>().mockRejectedValue(new Error('private storage detail'));
  const api = adapter(call);
  for (const field of ['attemptId', 'previewId']) {
    await expect(api.readOriginal({ ...attempt, [field]: 'wrong' })).rejects.toThrow('unavailable');
  }
  expect(call).not.toHaveBeenCalled();
  await expect(api.readOriginal(attempt)).rejects.toThrow('unavailable');
  expect(call.mock.calls).toEqual([command]);
});

it('bounds the read to the existing four seconds and ignores late completion', async () => {
  vi.useFakeTimers();
  try {
    let finish!: (value: unknown) => void;
    const call = vi.fn<Invoke>(() => new Promise(resolve => { finish = resolve; }));
    const failed = vi.fn();
    const result = adapter(call).readOriginal(attempt).catch(failed);
    await vi.advanceTimersByTimeAsync(3999);
    expect(failed).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    await result;
    expect(failed).toHaveBeenCalledExactlyOnceWith(new Error('unavailable'));
    finish(original);
    await Promise.resolve();
    expect(call.mock.calls).toEqual([command]);
  } finally { vi.useRealTimers(); }
});
