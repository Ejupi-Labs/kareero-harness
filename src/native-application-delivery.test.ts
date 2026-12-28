import { expect, it, vi } from 'vitest';
import type { DeliveryContext } from './application-delivery';
import type { Invoke } from './local-goals';
import { createNativeApplicationDelivery, createNativeApplicationReadiness } from './native-application-delivery';

const id = (n: number) => '123e4567-e89b-42d3-a456-' + n.toString(16).padStart(12, '0');
const context: DeliveryContext = { goalId: id(1), campaignId: id(2), assessmentId: id(3),
  packet: { packetVersionId: id(4), reviewDigest: 'a'.repeat(64) } };
const reference = { goalId: context.goalId, campaignId: context.campaignId, operationId: id(5), verificationId: id(6) };
const origin = 'https://portal.example.invalid';
const channel = { version: 1, status: 'channel_review', reference, assessmentId: context.assessmentId,
  authorizesSend: false, reason: 'form_observation_required', destination: origin + '/today', reviewDigest: 'b'.repeat(64) };
const empty = { reference: null, channelReview: null, inspectionId: null, revision: 0, attempt: null };
const unsupported = { ...empty, reference, channelReview: { ...channel, reason: 'no_safe_official_application_link',
  destination: null, reviewDigest: null } };
const file = { controlId: 'cv', role: 'cv', fileVersionId: id(7), filename: 'original.pdf', contentDigest: 'c'.repeat(64) };
const attempt = { attemptId: id(8), reviewDigest: 'd'.repeat(64), documents: [file], state: 'uncertain', providerReference: null };
const confirmed = { ...attempt, state: 'confirmed', providerReference: 'portal-123' };
const packet = { ...empty, revision: 7, attempt };
const status = { action: 'status' } as const;
const lookup = 'get_companion_application_context';
const read = 'get_companion_application_status';

function cold(first: unknown, second?: unknown) {
  const call = vi.fn<Invoke>().mockResolvedValueOnce(first).mockResolvedValueOnce(second);
  const deliver = createNativeApplicationDelivery(createNativeApplicationReadiness(call), call);
  return { call, result: deliver(context, status) };
}

it('reads the packet then only its attempt, keeping submission evidence separate from the current channel', async () => {
  const { call, result } = cold({ ...packet, reference, channelReview: channel }, { revision: 8, attempt: confirmed });
  expect(await result).toEqual({ context, state: { kind: 'confirmed', phase: 'confirmed', id: attempt.attemptId,
    providerReceipt: confirmed.providerReference, origin: null, requestId: null, revision: 8,
    browserDigest: attempt.reviewDigest, documents: [file] } });
  expect(call.mock.calls).toEqual([[lookup, { input: context }],
    [read, { input: { goalId: context.goalId, attemptId: attempt.attemptId } }]]);
});

it('allows a fileless archived attempt and the matching terminal stops before submission', async () => {
  for (const [from, to] of [['placement_uncertain', 'placement_stopped'], ['placed', 'stopped'],
    ['approved', 'stopped'], ['uncertain', 'uncertain'], ['placement_uncertain', 'placed']]) {
    const row = { attemptId: attempt.attemptId, reviewDigest: attempt.reviewDigest, providerReference: null };
    const { result } = cold({ ...packet, attempt: { ...row, state: from } }, { revision: 9, attempt: { ...row, state: to } });
    expect((await result).state).toMatchObject({ kind: to.endsWith('stopped') ? 'stopped' : 'uncertain',
      phase: to, id: attempt.attemptId, origin: null, revision: 9 });
  }
});

it('accepts both native no-form responses but never treats incomplete context as unavailable', async () => {
  for (const value of [empty, unsupported]) {
    const { result, call } = cold(value);
    expect((await result).state).toEqual({ kind: 'not_available' });
    expect(call.mock.calls).toEqual([[lookup, { input: context }]]);
  }
  for (const value of [{ ...empty, revision: -1 }, { ...empty, reference }, { ...empty, channelReview: channel },
    { ...unsupported, inspectionId: id(9) }, { ...unsupported, reference: { ...reference, goalId: id(11) } },
    { ...unsupported, channelReview: { ...channel, destination: null } },
    { ...unsupported, channelReview: { ...unsupported.channelReview, authorizesSend: true } },
    { ...unsupported, channelReview: { ...unsupported.channelReview, reason: 'unknown' } },
    { ...packet, revision: 0 }, { ...packet, attempt: { attemptId: attempt.attemptId } },
    { ...packet, attempt: { ...attempt, documents: [file, { ...file, controlId: 'other' }] } },
    { ...packet, attempt: { ...attempt, documents: [{ ...file, filename: ' ' }] } },
    { ...packet, attempt: { ...confirmed, providerReference: '\t' } }]) {
    const { result, call } = cold(value);
    await expect(result).rejects.toThrow();
    expect(call.mock.calls).toEqual([[lookup, { input: context }]]);
  }
});

it('rejects switched, missing, reordered or contradictory evidence across the two reads', async () => {
  const other = { ...file, role: 'other', fileVersionId: id(22), controlId: 'second' };
  const changed = (row: unknown, revision = 8) => ({ revision, attempt: row });
  for (const value of [changed(null), changed(attempt, 6), changed(confirmed, 7),
    changed({ ...attempt, attemptId: id(12) }), changed({ ...attempt, reviewDigest: context.packet.reviewDigest }),
    changed({ ...attempt, providerReference: 'unexpected' }), changed({ ...attempt, documents: [] }),
    changed({ ...attempt, documents: [{ ...file, contentDigest: 'f'.repeat(64) }] }),
    changed({ ...attempt, documents: [{ ...file, fileVersionId: id(10) }] }),
    changed({ ...attempt, state: 'stopped' }), changed({ ...attempt, state: 'approved' }),
    changed({ ...attempt, state: 'placement_stopped' }), changed({ ...attempt, state: 'confirmed' })]) {
    const { result, call } = cold(packet, value);
    await expect(result).rejects.toThrow();
    expect(call.mock.calls.map(([name]) => name)).toEqual([lookup, read]);
  }
  await expect(cold({ ...packet, attempt: { ...attempt, documents: [file, other] } },
    changed({ ...attempt, documents: [other, file] })).result).rejects.toThrow();
  for (const row of [attempt, { ...confirmed, providerReference: 'different' }]) {
    await expect(cold({ ...packet, attempt: confirmed }, changed(row)).result).rejects.toThrow();
  }
});

it('retires an older packet lookup when another packet takes ownership', async () => {
  let release!: (value: unknown) => void;
  const call = vi.fn<Invoke>().mockReturnValueOnce(new Promise(resolve => { release = resolve; })).mockResolvedValueOnce(empty);
  const deliver = createNativeApplicationDelivery(createNativeApplicationReadiness(call), call);
  const late = deliver(context, status);
  const other = { ...context, packet: { ...context.packet, packetVersionId: id(10) } };
  expect(await deliver(other, status)).toEqual({ context: other, state: { kind: 'not_available' } });
  release(packet);
  await expect(late).rejects.toThrow();
  expect(call.mock.calls).toEqual([[lookup, { input: context }], [lookup, { input: other }]]);
});

const sessionId = id(15);
const place = { action: 'place', sessionId, requestId: id(16), revision: 5, reviewDigest: attempt.reviewDigest } as const;
const submit = { ...place, action: 'submit', requestId: id(17), revision: 7 } as const;

async function reviewed(expectedRevision = 5) {
  const call = vi.fn<Invoke>()
    .mockResolvedValueOnce({ ...empty, revision: expectedRevision, reference, channelReview: channel, inspectionId: id(18) })
    .mockResolvedValueOnce({ status: 'paired', extensionId: 'ecmebohahpppjkdmbelpjhgjajogncjk' })
    .mockResolvedValueOnce({
    sessionId, destination: origin + '/apply', expiresAt: Math.floor(Date.now() / 1000) + 60,
    controls: [
      { id: file.controlId, label: 'Résumé', kind: 'file', required: true, acceptedMediaTypes: ['application/pdf'] },
      { id: 'apply', label: 'Apply', kind: 'activate', required: false, acceptedMediaTypes: [] },
    ],
  }).mockResolvedValueOnce({
    attemptId: attempt.attemptId, reviewDigest: attempt.reviewDigest, destination: origin + '/apply', expectedRevision,
    disclosures: [{ kind: 'document', controlId: file.controlId, role: file.role, label: 'Résumé',
      fileVersionId: file.fileVersionId, filename: file.filename, mediaType: 'application/pdf', size: 12, sha256: file.contentDigest }],
  });
  const deliver = createNativeApplicationDelivery(createNativeApplicationReadiness(call), call);
  await deliver(context, { action: 'open', requestId: id(19) });
  const review = await deliver(context, { action: 'review', requestId: id(20), sessionId, revision: 1,
    answers: [{ controlId: file.controlId, fileVersionId: file.fileVersionId }] });
  expect(review.state).toMatchObject({ kind: 'review', attemptId: attempt.attemptId, digest: attempt.reviewDigest, revision: expectedRevision });
  call.mockClear();
  return { call, deliver };
}

it('keeps placement and submission separate and checks the live attempt without repeating either', async () => {
  const { call, deliver } = await reviewed();
  call.mockResolvedValueOnce({ revision: 7, attempt: { ...attempt, state: 'placed' } })
    .mockResolvedValueOnce({ revision: 9, attempt }).mockResolvedValueOnce({ revision: 10, attempt: confirmed })
    .mockResolvedValueOnce({ revision: 11, attempt });
  expect((await deliver(context, place)).state).toMatchObject({ kind: 'placed', attemptId: attempt.attemptId, revision: 7 });
  expect(call).toHaveBeenCalledTimes(1);
  expect((await deliver(context, submit)).state).toMatchObject({ kind: 'uncertain', phase: 'uncertain',
    requestId: submit.requestId, origin, documents: [file] });
  expect((await deliver(context, status)).state).toMatchObject({ kind: 'confirmed', providerReceipt: confirmed.providerReference,
    requestId: submit.requestId, origin, revision: 10, documents: [file] });
  await expect(deliver(context, status)).rejects.toThrow();
  await expect(deliver(context, submit)).rejects.toThrow();
  expect(call.mock.calls.map(([name]) => name)).toEqual(['manage_companion_application', 'manage_companion_application', read, read]);
});

it('holds a lost placement reply against the original review until a matching read', async () => {
  const { call, deliver } = await reviewed();
  const stopped = { ...attempt, state: 'placement_stopped' };
  call.mockRejectedValueOnce(new Error());
  await expect(deliver(context, place)).rejects.toThrow();
  for (const row of [{ ...stopped, documents: [] }, { ...stopped, attemptId: id(21) },
    { ...stopped, reviewDigest: context.packet.reviewDigest }, { ...stopped, documents: [{ ...file, filename: 'other.pdf' }] }]) {
    call.mockResolvedValueOnce({ revision: 7, attempt: row });
    await expect(deliver(context, status)).rejects.toThrow();
  }
  call.mockResolvedValueOnce({ revision: 7, attempt: stopped }).mockResolvedValueOnce({ ...packet, attempt: stopped });
  expect((await deliver(context, status)).state).toMatchObject({ kind: 'stopped', phase: 'placement_stopped',
    id: attempt.attemptId, requestId: place.requestId, origin, documents: [file] });
  expect(call.mock.calls.map(([name]) => name)).toEqual(['manage_companion_application', read, read, read, read, read, lookup]);
});

it('allows a first review at revision zero before separate placement and submission', async () => {
  const { call, deliver } = await reviewed(0);
  call.mockResolvedValueOnce({ revision: 2, attempt: { ...attempt, state: 'placed' } })
    .mockResolvedValueOnce({ revision: 5, attempt: confirmed });
  expect((await deliver(context, { ...place, revision: 0 })).state).toMatchObject({ kind: 'placed', revision: 2 });
  expect(call).toHaveBeenCalledTimes(1);
  expect(call.mock.calls[0][1]).toMatchObject({ input: { action: 'place', approval: { expectedRevision: 0 } } });
  expect((await deliver(context, { ...submit, revision: 2 })).state).toMatchObject({ kind: 'confirmed', revision: 5 });
  expect(call.mock.calls[1][1]).toMatchObject({ input: { action: 'submit', approval: { expectedRevision: 2 } } });
});

it('refuses a live stop when the packet now selects another submission, then reads that submission', async () => {
  const { call, deliver } = await reviewed();
  const newer = { ...packet, revision: 11, attempt: { ...attempt, attemptId: id(26) } };
  call.mockResolvedValueOnce({ revision: 7, attempt: { ...attempt, state: 'placement_stopped' } })
    .mockResolvedValueOnce(newer).mockResolvedValueOnce(newer).mockResolvedValueOnce(newer);
  await expect(deliver(context, place)).rejects.toThrow();
  expect((await deliver(context, status)).state).toMatchObject({ kind: 'uncertain', phase: 'uncertain',
    id: id(26), origin: null, requestId: null });
  expect(call.mock.calls.map(([name]) => name)).toEqual(['manage_companion_application', lookup, lookup, read]);
  expect(call.mock.calls[3][1]).toEqual({ input: { goalId: context.goalId, attemptId: id(26) } });
});

it('rechecks a stopped live attempt against its packet without transferring its origin to a newer attempt', async () => {
  const { call, deliver } = await reviewed();
  const stop = { ...packet, revision: 9, attempt: { ...attempt, state: 'stopped' } };
  const newer = { ...packet, revision: 14, attempt: { ...confirmed, attemptId: id(27) } };
  call.mockResolvedValueOnce({ revision: 7, attempt: { ...attempt, state: 'placed' } })
    .mockResolvedValueOnce(stop).mockResolvedValueOnce(stop)
    .mockResolvedValueOnce({ ...empty, revision: 10 }).mockResolvedValueOnce({ ...stop, revision: 8 })
    .mockResolvedValueOnce(stop).mockResolvedValueOnce(stop).mockResolvedValueOnce(newer).mockResolvedValueOnce(newer);
  await deliver(context, place);
  const expected = { kind: 'stopped', phase: 'stopped', id: attempt.attemptId, origin, requestId: submit.requestId };
  expect((await deliver(context, submit)).state).toMatchObject(expected);
  await expect(deliver(context, status)).rejects.toThrow();
  await expect(deliver(context, status)).rejects.toThrow();
  expect((await deliver(context, status)).state).toMatchObject(expected);
  expect((await deliver(context, status)).state).toMatchObject({ kind: 'confirmed', id: id(27), origin: null, requestId: null });
  expect(call.mock.calls.slice(2).map(([name]) => name)).toEqual([lookup, lookup, lookup, lookup, read, lookup, read]);
});
