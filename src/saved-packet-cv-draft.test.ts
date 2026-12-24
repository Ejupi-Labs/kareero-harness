import { expect, it, vi } from 'vitest';
import { draftContext, draftFixture, fixtureId as id } from './campaign-cv-draft.test-fixture';
import type { PacketReceipt } from './campaign-document-packet';
import { createNativeSavedPacketCvService, type ConfirmedPacketCv } from './native-saved-campaign-packet-cv';

const read = 'read_saved_campaign_packet_cv';
const candidateRead = 'manage_goal_packet_candidate';
const draftRead = 'read_campaign_cv_draft';
const word = 'compare_saved_campaign_packet_cv_text';
const sectionRoot = 'list_campaign_materials';

function fixture() {
  const prior = draftFixture();
  const context = { campaignId: draftContext.campaignId!, assessmentId: draftContext.assessmentId, selection: draftContext.selection };
  const publication = { ...prior.binding.scope.publication, sourceUrl: 'https://boards.greenhouse.io/sample/jobs/42',
    apiUrl: 'https://boards-api.greenhouse.io/v1/boards/sample/jobs/42', observedAt: 1796112000,
    title: 'Warehouse role', organization: 'Synthetic warehouse', location: null };
  prior.binding.scope.publication = publication;
  prior.review.draft.eligibility.observationRevision = publication;
  const document = { fileVersionId: id(310), filename: 'CV variant.docx', format: 'docx' as const, interpretation: 'document' as const,
    byteLength: 906, contentDigest: prior.review.contentDigest, duplicateOf: null, parentVersionId: null };
  const review = { ...prior.review, state: 'saved' as const, document };
  const packet: PacketReceipt = { operation: { packetVersionId: id(311), reviewDigest: 'c'.repeat(64) }, state: 'saved',
    binding: { ...context, eligibility: review.draft.eligibility, source: review.draft.source, members: [
      { role: 'cv', fileVersionId: document.fileVersionId, filename: document.filename, contentDigest: document.contentDigest },
      { role: 'cover_letter', fileVersionId: id(312), filename: 'Letter.docx', contentDigest: 'd'.repeat(64) },
    ] } };
  const reference = { packet, memberIndex: 0,
    entry: { goalId: context.selection.goalId, campaignId: context.campaignId, vacancyId: context.selection.vacancyId } };
  const original: ConfirmedPacketCv = { state: 'confirmed', reference, review };
  const matched = { state: 'matches', reference, review, paragraphs: review.draft.paragraphs.map(({ text, provenance }, index) => ({
    style: index === 0 ? 'title' : 'body', text, source: provenance, equivalent: false,
  })) };
  const current = draftFixture(context, publication.identity, 2, [...prior.head.order].reverse(), prior.head);
  current.binding.scope.publication = publication;
  current.review.draft.eligibility.observationRevision = publication;
  const candidate = { version: 1, status: 'candidate', goalId: context.selection.goalId, campaignId: context.campaignId,
    assessmentId: context.assessmentId, title: publication.title, organization: publication.organization,
    officialIdentity: publication.identity, candidateDigest: 'e'.repeat(64) };
  const candidateInput = { version: 1, action: 'get', goalId: context.selection.goalId, campaignId: context.campaignId,
    assessmentId: context.assessmentId, draftSource: { selection: context.selection, publication } };
  return { context, publication, original, matched, current, prior: { ...prior, review }, candidate, candidateInput };
}

function scenario(change?: (name: string, index: number, data: ReturnType<typeof fixture>) => unknown) {
  const data = fixture();
  const count = new Map<string, number>();
  const call = vi.fn(async (name: string, _args: Record<string, unknown>) => {
    const index = count.get(name) ?? 0;
    count.set(name, index + 1);
    const changed = change?.(name, index, data);
    if (changed !== undefined) return changed;
    if (name === read) return structuredClone(data.original);
    if (name === candidateRead) return structuredClone(data.candidate);
    if (name === draftRead) return structuredClone(data.current);
    if (name === word) return structuredClone(data.matched);
    throw new Error('Unexpected native call');
  });
  const compare = createNativeSavedPacketCvService(call).compareDraft!;
  return { ...data, call, compare };
}

it('holds before reading if a renamed file and its packet agree on a non-generated filename', async () => {
  const { call, compare, original } = scenario();
  original.reference.packet.binding.members[0].filename = 'Saved CV.docx';
  original.review.document.filename = 'Saved CV.docx';
  expect(await compare(original, () => true)).toEqual({ state: 'file_unconfirmed' });
  expect(call).not.toHaveBeenCalled();
});

it('pins the exact packet and original operation around two checked draft reads and a fresh Word read', async () => {
  const { call, compare, original, context, current, candidateInput } = scenario();
  const reply = await compare(original, () => true);
  expect(reply).toMatchObject({ state: 'ready', revision: 2, sections: { kind: 'compared', changes: [
    { earlier: { paragraphs: ['Checked stock.', 'Recorded the count.'] }, moved: true },
    { earlier: { paragraphs: ['Printed labels.'] }, moved: true },
    { earlier: { paragraphs: ['Loaded the van.'] }, moved: true },
  ] } });
  const candidate = [candidateRead, { input: candidateInput }];
  expect(call.mock.calls).toEqual([
    [read, { input: original.reference }],
    candidate,
    [draftRead, { input: { context, draftId: undefined, review: original.review.operation } }],
    [word, { input: { reference: original.reference, material: { operation: original.review.operation, document: original.review.document } } }],
    [read, { input: original.reference }],
    [draftRead, { input: { context, draftId: current.binding.draftId, review: original.review.operation } }],
    candidate,
  ]);
});

it('tells an unlinked file from the same original after its exact revision is taken over', async () => {
  let linked = false;
  const { call, compare, original } = scenario((name, _, { prior }) => name === draftRead ? linked ? prior : null : undefined);
  expect(await compare(original, () => true)).toEqual({ state: 'no_draft' });
  expect(call.mock.calls.map(([name]) => name)).toEqual([read, candidateRead, draftRead]);
  linked = true;
  expect(await compare(original, () => true)).toEqual({ state: 'ready', revision: 1, sections: { kind: 'compared', changes: [] } });
});

it.each([
  { name: read, index: 0, replace: (data: ReturnType<typeof fixture>) => ({ ...data.original, review: { ...data.original.review,
    operation: { ...data.original.review.operation, operationId: id(888) } } }), state: 'file_unconfirmed', calls: [read] },
  { name: candidateRead, index: 0, replace: (data: ReturnType<typeof fixture>) => ({ ...data.candidate,
    officialIdentity: { ...data.candidate.officialIdentity, postingId: '43' } }), state: 'draft_unavailable', calls: [read, candidateRead] },
  { name: draftRead, index: 0, replace: (data: ReturnType<typeof fixture>) => ({ ...data.current, review: { ...data.current.review,
    draft: { ...data.current.review.draft, paragraphs: [] } } }), state: 'draft_unavailable', calls: [read, candidateRead, draftRead] },
  { name: word, index: 0, replace: () => ({ state: 'unavailable', reason: 'unsupported_document' }),
    state: 'unsupported', calls: [read, candidateRead, draftRead, word] },
  { name: draftRead, index: 1, replace: () => null, state: 'draft_unavailable',
    calls: [read, candidateRead, draftRead, word, read, draftRead] },
  { name: draftRead, index: 1, replace: (data: ReturnType<typeof fixture>) => ({ ...data.current, head: { ...data.current.head,
    savedAt: '2026-12-01T10:00:00.000Z' } }), state: 'draft_unavailable', calls: [read, candidateRead, draftRead, word, read, draftRead] },
  { name: draftRead, index: 1, replace: (data: ReturnType<typeof fixture>) => ({ ...data.current, binding: { ...data.current.binding, draftId: id(998) } }),
    state: 'draft_unavailable', calls: [read, candidateRead, draftRead, word, read, draftRead] },
])('holds at a bad $name reply without another read', async ({ name, index, replace, state, calls }) => {
  const { call, compare, original } = scenario((command, count, data) => command === name && count === index ? replace(data) : undefined);
  expect(await compare(original, () => true)).toEqual({ state });
  expect(call.mock.calls.map(([command]) => command)).toEqual(calls);
});

it('retires before a nested membership lookup when the first draft reply arrives after departure', async () => {
  let current = true;
  const { call, compare, original } = scenario((name, _, data) => {
    if (name !== draftRead) return;
    current = false;
    return { ...data.current, review: { ...data.current.review, draft: { ...data.current.review.draft, sectionMembership: {} } } };
  });
  expect(await compare(original, () => current)).toEqual({ state: 'superseded' });
  expect(call.mock.calls.map(([command]) => command)).toEqual([read, candidateRead, draftRead]);
  expect(call.mock.calls.some(([command]) => command === sectionRoot)).toBe(false);
});

it('times out a pending Word comparison and does not continue after a late success', async () => {
  vi.useFakeTimers();
  try {
    let finish!: (value: unknown) => void;
    const pending = new Promise(resolve => { finish = resolve; });
    const { call, compare, original, matched } = scenario(name => name === word ? pending : undefined);
    const result = compare(original, () => true);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(await result).toEqual({ state: 'file_unconfirmed' });
    finish(matched);
    await vi.advanceTimersByTimeAsync(0);
    expect(call.mock.calls.map(([command]) => command)).toEqual([read, candidateRead, draftRead, word]);
  } finally { vi.useRealTimers(); }
});
