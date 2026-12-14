import { describe, expect, it, vi } from 'vitest';
import { createGoalAdapter, isGoalId, newGoalId, validateDraft } from './local-goals';

const id = '123e4567-e89b-42d3-a456-426614174000';
const otherId = '123e4567-e89b-42d3-a456-426614174001';
const saved = { id, title: 'Research work', aim: 'First\nSecond', createdAt: '2026-11-29T13:40:00.123456Z' };

describe('native contract validation', () => {
  it('uses Unicode White_Space, normalizes aim line endings, and leaves other characters intact', () => {
    expect(validateDraft('\u0085\u00a0 Research work \u0085', '\u00a0 First\r\nSecond\rThird \u0085')).toEqual({ ok: true, title: 'Research work', aim: 'First\nSecond\nThird' });
    expect(validateDraft('\u0085\u00a0', '\r\n')).toMatchObject({ ok: false, field: 'title' });
    expect(validateDraft('\u200b', '\ufeff')).toEqual({ ok: true, title: '\u200b', aim: '\ufeff' });
    expect(validateDraft('\ufeff', '')).toEqual({ ok: true, title: '\ufeff', aim: null });
    expect(validateDraft('A\u0085B', '')).toMatchObject({ ok: false, field: 'title' });
    expect(validateDraft('A', 'X\u0085Y')).toEqual({ ok: true, title: 'A', aim: 'X\u0085Y' });
  });

  it('keeps content next to a byte order mark and trims Unicode spaces from either edge', () => {
    const title = '\uFEFF 🧪\u2003研究 \uFEFF';
    expect(validateDraft('\u0085' + title + '\u3000', '\r\n Cité\r\n🧪\r End \u0085')).toEqual({
      ok: true, title, aim: 'Cité\n🧪\n End',
    });
    expect(validateDraft(title, '\u0085\u3000')).toEqual({ ok: true, title, aim: null });
  });

  it('enforces scalar limits, forbidden characters and rejects unpaired surrogates', () => {
    expect(validateDraft('😀'.repeat(200), '')).toMatchObject({ ok: true });
    expect(validateDraft('😀'.repeat(201), '')).toMatchObject({ ok: false, field: 'title' });
    expect(validateDraft('A', '😀'.repeat(2000))).toMatchObject({ ok: true });
    expect(validateDraft('A', '😀'.repeat(2001))).toMatchObject({ ok: false, field: 'aim' });
    for (const char of ['\n', '\r', '\u2028', '\u2029', '\0']) expect(validateDraft(`A${char}B`, '')).toMatchObject({ ok: false, field: 'title' });
    expect(validateDraft('A', 'x\0y')).toMatchObject({ ok: false, field: 'aim' });
    expect(validateDraft('\ud800', '')).toMatchObject({ ok: false, field: 'title' });
    expect(validateDraft('A', '\udc00')).toMatchObject({ ok: false, field: 'aim' });
  });

  it('allocates canonical cryptographic v4 identifiers', () => {
    const ids = Array.from({ length: 32 }, newGoalId);
    expect(ids.every(isGoalId)).toBe(true);
    expect(new Set(ids).size).toBe(ids.length);
    expect(isGoalId(id.toUpperCase())).toBe(false);
  });
});

describe('typed native adapter', () => {
  it('distinguishes an empty successful read from malformed and failed reads', async () => {
    const call = vi.fn().mockResolvedValueOnce({ recentGoal: null }).mockResolvedValueOnce({}).mockRejectedValueOnce({ code: 'store_unavailable', detail: 'not exposed' });
    const adapter = createGoalAdapter(call);
    expect(await adapter.today()).toEqual({ ok: true, value: null });
    expect(await adapter.today()).toEqual({ ok: false, code: 'store_unavailable' });
    expect(await adapter.today()).toEqual({ ok: false, code: 'store_unavailable' });
    expect(call).toHaveBeenCalledWith('get_today');
  });

  it('checks identity and full record on reads and successful saves', async () => {
    const call = vi.fn().mockResolvedValueOnce({ ...saved, id: otherId }).mockResolvedValueOnce(saved).mockResolvedValueOnce({ ...saved, aim: 'different' }).mockResolvedValueOnce({ ...saved, createdAt: 'invalid' });
    const adapter = createGoalAdapter(call);
    expect(await adapter.get(id)).toEqual({ ok: false, code: 'store_unavailable' });
    expect(await adapter.get(id)).toEqual({ ok: true, value: saved });
    const request = { id, title: saved.title, aim: saved.aim };
    expect(await adapter.create(request)).toEqual({ ok: false, code: 'save_outcome_unknown' });
    expect(await adapter.create(request)).toEqual({ ok: false, code: 'save_outcome_unknown' });
    expect(call).toHaveBeenLastCalledWith('create_goal', { input: request });
  });

  it('reads an exact saved-goal page and continues at the last returned ID', async () => {
    const first = { id, title: saved.title, createdAt: saved.createdAt };
    const second = { ...first, id: otherId };
    const call = vi.fn().mockResolvedValueOnce({ goals: [first], nextGoalId: id })
      .mockResolvedValueOnce({ goals: [second], nextGoalId: null });
    const adapter = createGoalAdapter(call);
    expect(await adapter.listSavedGoals()).toEqual({ ok: true, value: { goals: [first], nextGoalId: id } });
    expect(await adapter.listSavedGoals(id)).toEqual({ ok: true, value: { goals: [second], nextGoalId: null } });
    expect(call.mock.calls).toEqual([
      ['list_saved_goals', { input: {} }],
      ['list_saved_goals', { input: { afterGoalId: id } }],
    ]);
  });

  it('withholds duplicate, stale and unbound saved-goal pages', async () => {
    const goal = { id, title: saved.title, createdAt: saved.createdAt };
    const call = vi.fn().mockResolvedValueOnce({ goals: [goal, goal], nextGoalId: null })
      .mockResolvedValueOnce({ goals: [goal], nextGoalId: otherId })
      .mockResolvedValueOnce({ goals: [goal], nextGoalId: id })
      .mockRejectedValueOnce({ code: 'goal_not_found' });
    const adapter = createGoalAdapter(call);
    expect(await adapter.listSavedGoals()).toEqual({ ok: false, code: 'store_unavailable' });
    expect(await adapter.listSavedGoals()).toEqual({ ok: false, code: 'store_unavailable' });
    expect(await adapter.listSavedGoals(id)).toEqual({ ok: false, code: 'store_unavailable' });
    expect(await adapter.listSavedGoals(id)).toEqual({ ok: false, code: 'goal_not_found' });
    expect(await adapter.listSavedGoals('invalid')).toEqual({ ok: false, code: 'goal_not_found' });
    expect(call).toHaveBeenCalledTimes(4);
  });

  it('accepts title-only confirmation, and treats transport or unrecognized errors as unknown', async () => {
    const plain = { ...saved, aim: null };
    const call = vi.fn().mockResolvedValueOnce(plain).mockRejectedValueOnce(new Error('transport')).mockRejectedValueOnce({ code: 'other' }).mockRejectedValueOnce({ code: 'save_not_written' }).mockRejectedValueOnce({ code: 'request_conflict' });
    const adapter = createGoalAdapter(call);
    const input = { id, title: plain.title, aim: null };
    expect(await adapter.create(input)).toEqual({ ok: true, value: plain });
    expect(await adapter.create(input)).toEqual({ ok: false, code: 'save_outcome_unknown' });
    expect(await adapter.create(input)).toEqual({ ok: false, code: 'save_outcome_unknown' });
    expect(await adapter.create(input)).toEqual({ ok: false, code: 'save_not_written' });
    expect(await adapter.create(input)).toEqual({ ok: false, code: 'request_conflict' });
  });

  it('does not promote a malformed no-write error into a definitive outcome', async () => {
    const call = vi.fn().mockRejectedValueOnce({ code: 'save_not_written', field: 'aim' }).mockRejectedValueOnce({ code: 'save_not_written', detail: 'unexpected' });
    const adapter = createGoalAdapter(call);
    const input = { id, title: 'Research work', aim: null };
    expect(await adapter.create(input)).toEqual({ ok: false, code: 'save_outcome_unknown' });
    expect(await adapter.create(input)).toEqual({ ok: false, code: 'save_outcome_unknown' });
  });

  it('treats a missing acknowledgment as unknown without inventing a no-write result', async () => {
    vi.useFakeTimers();
    try {
      let finish!: (value: unknown) => void;
      const call = vi.fn(() => new Promise<unknown>((resolve) => { finish = resolve; }));
      const adapter = createGoalAdapter(call, 40);
      const pending = adapter.create({ id, title: 'Research work', aim: null });
      await vi.advanceTimersByTimeAsync(40);
      expect(await pending).toEqual({ ok: false, code: 'save_outcome_unknown' });
      finish({ ...saved, aim: null });
      await Promise.resolve();
      expect(await pending).toEqual({ ok: false, code: 'save_outcome_unknown' });
    } finally { vi.useRealTimers(); }
  });
});

it('distinguishes an identical replay from a conflict without accepting another saved identity', async () => {
  const input = { id, title: saved.title, aim: null };
  const call = vi.fn()
    .mockRejectedValueOnce(new Error('reply unavailable'))
    .mockResolvedValueOnce({ ...input, createdAt: saved.createdAt })
    .mockRejectedValueOnce({ code: 'request_conflict' })
    .mockResolvedValueOnce({ ...saved, id: otherId });
  const api = createGoalAdapter(call);
  expect(await api.create(input)).toEqual({ ok: false, code: 'save_outcome_unknown' });
  expect(await api.create(input)).toMatchObject({ ok: true, value: input });
  expect(call.mock.calls[1]).toEqual(call.mock.calls[0]);
  expect(await api.create({ ...input, title: 'Another role' })).toEqual({ ok: false, code: 'request_conflict' });
  expect(await api.get(id)).toEqual({ ok: false, code: 'store_unavailable' });
  expect(call).toHaveBeenCalledTimes(4);
});
