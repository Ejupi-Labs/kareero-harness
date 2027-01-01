import { expect, it, vi } from 'vitest';
import { fixtureId as id } from './campaign-cv-draft.test-fixture';
import { documentLines } from './document-lines';
import { createNativeSavedPacketCvService } from './native-saved-campaign-packet-cv';
import { savedPacketCvDraftFixture as fixture } from './saved-campaign-packet-cv.test-fixture';

const read = 'read_saved_campaign_packet_cv';
const candidateRead = 'manage_goal_packet_candidate';
const draftRead = 'read_campaign_cv_draft';
const word = 'compare_saved_campaign_packet_cv_text';
const sectionRoot = 'list_campaign_materials';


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

it('compares the contact details of the packet file with those of the current draft', async () => {
  const { call: _, compare, original, current, matched } = scenario();
  original.review.draft.contactDetails = { version: '1', name: 'נועה Example', lines: [] };
  current.review.draft.contactDetails = { version: '1', name: 'Noa Example', lines: [] };
  matched.paragraphs = documentLines(original.review.draft)
    .map(({ style, text, provenance }) => ({ style, text, source: provenance, equivalent: false })) as typeof matched.paragraphs;
  expect(await compare(original, () => true)).toMatchObject({ state: 'ready', sections: { kind: 'compared', changes: expect.arrayContaining([
    expect.objectContaining({ wording: true, earlier: { position: 1, paragraphs: ['נועה Example'], contact: true },
      current: { position: 1, paragraphs: ['Noa Example'], contact: true } }),
  ]) } });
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
