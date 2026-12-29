import { expect, it } from 'vitest';
import { createGoalAdapter, type Invoke } from './local-goals';
import { openPersonGoal } from './retained-search-entry';

const goal = '00000000-0000-4000-8000-000000000203';

it('rejects the original whole-second fixture in both production readers', async () => {
  const recentGoal = { id: goal, title: 'Review my application', createdAt: '2026-12-01T10:20:30Z' };
  const call: Invoke = async (command) => command === 'get_today'
    ? { recentGoal } : { goal: { ...recentGoal, aim: null }, entry: null };
  expect(await createGoalAdapter(call).today()).toEqual({ ok: false, code: 'store_unavailable' });
  await expect(openPersonGoal(goal, call).goal).rejects.toThrow('Unrecognized saved goal');
});
