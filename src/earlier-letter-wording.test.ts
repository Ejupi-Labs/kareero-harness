import { expect, it, vi } from 'vitest';
import { createEarlierLetterReader } from './earlier-letter-wording';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import { validHistoricalMaterial, type HistoryPage, type MaterialReview } from './campaign-reviewed-material';
import { createLetterRecovery } from './campaign-letter-recovery';
import { emptyLetterWording, type LetterRevision } from './campaign-letter-draft';

const goal = draftContext.selection.goalId;
function letter(id: number, vacancy = String(id), posting = String(id)): MaterialReview {
  const review = draftFixture({ ...draftContext, selection: { ...draftContext.selection, vacancyId: vacancy } },
    { ...draftIdentity, postingId: posting }, id).review;
  review.draft.request.kind = 'letter';
  return review;
}

function fixture() {
  const target = letter(1), source = letter(2), samePosting = letter(3, '3', '1'), sameVacancy = letter(4, '1', '4');
  const input = { requestId: fixtureId(500), expectedParent: null, wording: { opening: 'Earlier opening\nSecond line', motivation: '', closing: 'Thank you.' } };
  const revision: LetterRevision = { id: fixtureId(501), original: source.operation, author: 'local_person',
    savedAt: '2026-12-01T10:00:00Z', parent: null, ordinal: 1, before: emptyLetterWording(),
    wording: input.wording, changedSlots: ['opening', 'closing'] };
  const row = { requestId: input.requestId, expectedParent: null, original: source.operation,
    intended: input.wording, outcome: { status: 'saved', revision } };
  const catalogue = vi.fn(async (_before: string | null): Promise<HistoryPage> => ({
    outcome: 'available', value: { items: [sameVacancy, samePosting, source, target].map(review => ({ review })), nextBefore: null },
  }));
  const original = vi.fn(async (_operation: MaterialReview['operation']) => ({
    outcome: 'available' as const, value: { reviews: [structuredClone(source)], nextBefore: null },
  }));
  const call = vi.fn(async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
    expect(args?.input).toMatchObject({ goal, original: source.operation });
    if (command === 'read_campaign_letter_draft_saves') return { goal, original: source.operation, saves: [row], nextBefore: null };
    if (command === 'check_campaign_letter_draft_save') return { input: { ...input, goal, original: source.operation },
      result: { status: 'recorded', save: row, canContinue: false } };
    throw new Error('Unexpected command');
  });
  const reader = createEarlierLetterReader(goal, target, { catalogue, original,
    recovery: operation => createLetterRecovery(call, { goal, original: operation }),
    valid: review => validHistoricalMaterial(review, goal, true) });
  return { reader, target, source, input, revision, row, call, catalogue, original, samePosting, sameVacancy };
}

it('reads distinct vacancies and official postings, then confirms exactly the recorded saved request', async () => {
  const { reader, source, revision, input, call, samePosting, sameVacancy } = fixture();
  expect(await reader.list(null)).toEqual({ letters: [source], nextBefore: null });
  expect(await reader.revisions(samePosting, null)).toBeNull();
  expect(await reader.revisions(sameVacancy, null)).toBeNull();
  const choice = { source, revision, input };
  expect(await reader.revisions(source, null)).toEqual({ choices: [choice], nextBefore: null });
  expect(await reader.recheck(choice)).toBe(true);
  expect(call.mock.calls.map(([command]) => command)).toEqual(['read_campaign_letter_draft_saves', 'check_campaign_letter_draft_save']);
});

it('rejects changed source attribution and modified caller records without accepting substitutions', async () => {
  const { reader, source, original } = fixture();
  const listing = await reader.list(null);
  const returned = listing!.letters[0];
  const choices = await reader.revisions(returned, null);
  const chosen = choices!.choices[0];
  chosen.input.wording.opening = 'Replacement';
  expect(await reader.recheck(chosen)).toBe(false);
  const fresh = (await reader.revisions(source, null))!.choices[0];
  const changed = structuredClone(source);
  changed.draft.request.language = 'de';
  original.mockResolvedValueOnce({ outcome: 'available', value: { reviews: [changed], nextBefore: null } });
  expect(await reader.recheck(fresh)).toBe(false);
});

it('does not import a current winner from a conflict or allow a stale earlier choice after a fresh catalogue', async () => {
  const { reader, source, call, revision } = fixture();
  await reader.list(null);
  const choice = (await reader.revisions(source, null))!.choices[0];
  expect(await reader.list(null)).not.toBeNull();
  expect(await reader.recheck(choice)).toBe(false);
  call.mockResolvedValueOnce({ goal, original: source.operation, nextBefore: null,
    saves: [{ requestId: fixtureId(509), original: source.operation, expectedParent: null,
      intended: { ...revision.wording }, outcome: { status: 'conflict', current: revision } }] });
  expect(await reader.revisions(source, null)).toEqual({ choices: [], nextBefore: null });
});

it('does not consume another catalogue page or revision cursor after the reader leaves that step', async () => {
  const { reader, source, catalogue, call, row } = fixture();
  const rows = Array.from({ length: 20 }, (_, i) => ({ review: letter(21 - i) }));
  const cursor = source.operation.operationId;
  catalogue.mockResolvedValueOnce({ outcome: 'available', value: { items: rows, nextBefore: cursor } });
  expect((await reader.list(null))?.nextBefore).toBe(cursor);
  const empty = { outcome: 'available' as const, value: { items: [], nextBefore: null } };
  catalogue.mockResolvedValueOnce(empty).mockResolvedValueOnce(empty);
  const more = reader.list(cursor);
  reader.cancelPending();
  expect(await more).toBeNull();
  expect((await reader.list(cursor))?.letters).toEqual([]);

  const saves = [row, ...Array.from({ length: 9 }, (_, i) => ({
    ...row, requestId: fixtureId(600 + i), outcome: { status: 'retired' },
  }))];
  call.mockResolvedValueOnce({ goal, original: source.operation, saves, nextBefore: '32' });
  expect((await reader.revisions(source, null))?.nextBefore).toBe('32');
  const next = reader.revisions(source, '32');
  reader.cancelPending();
  expect(await next).toBeNull();
  call.mockResolvedValueOnce({ goal, original: source.operation, saves: [], nextBefore: null });
  expect((await reader.revisions(source, '32'))?.choices).toEqual([]);
});

it('rejects unsolicited or nonadvancing catalogue and history cursors', async () => {
  const { reader, source, catalogue, call } = fixture();
  expect(await reader.list(fixtureId(99))).toBeNull();
  catalogue.mockResolvedValueOnce({ outcome: 'available', value: { items: [{ review: source }], nextBefore: source.operation.operationId } });
  expect(await reader.list(null)).toBeNull();
  await reader.list(null);
  expect(await reader.revisions(source, '10')).toBeNull();
  call.mockResolvedValueOnce({ goal, original: source.operation, saves: [], nextBefore: '10' });
  expect(await reader.revisions(source, null)).toBeNull();
});

it('says that only a newer version reads a record, whichever read met it, until a good read', async () => {
  const { reader, source, catalogue, original, call } = fixture();
  const later = () => reader.needsLaterVersion!();
  const held = { outcome: 'unavailable' as const, later: true as const };
  const listed = async () => {
    expect(await reader.list(null)).not.toBeNull();
    expect(later()).toBe(false);
    return (await reader.revisions(source, null))!.choices[0];
  };

  catalogue.mockResolvedValueOnce(held);
  expect(await reader.list(null)).toBeNull();
  expect(later()).toBe(true);
  catalogue.mockRejectedValueOnce('later_version');
  expect(await reader.list(null)).toBeNull();
  expect(later()).toBe(true);

  let choice = await listed();
  original.mockResolvedValueOnce(held as never);
  expect(await reader.revisions(source, null)).toBeNull();
  expect(later()).toBe(true);

  choice = await listed();
  call.mockRejectedValueOnce('later_version');
  expect(await reader.revisions(source, null)).toBeNull();
  expect(later()).toBe(true);

  choice = await listed();
  original.mockResolvedValueOnce(held as never);
  expect(await reader.recheck(choice)).toBe(false);
  expect(later()).toBe(true);

  choice = await listed();
  call.mockRejectedValueOnce('later_version');
  expect(await reader.recheck(choice)).toBe(false);
  expect(later()).toBe(true);
  expect(await reader.recheck(choice)).toBe(true);
  expect(later()).toBe(false);
});
