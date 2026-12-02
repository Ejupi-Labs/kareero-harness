import { invoke } from '@tauri-apps/api/core';
import { waitForNativeResponse, isGoalId, validateDraft, type Invoke } from './local-goals';

export type DraftReceipt = {
  version: 1;
  status: 'pending' | 'confirmed' | 'declined';
  requestId: string;
  goalId: string;
  title: string;
  aim: string | null;
};
type Selection = Pick<DraftReceipt, 'requestId' | 'goalId'>;
type Review = Selection & Pick<DraftReceipt, 'title' | 'aim'>;

export interface DraftAdapter {
  pending(): Promise<DraftReceipt | null>;
  check(requestId: string): Promise<DraftReceipt | null>;
  confirm(input: Review): Promise<DraftReceipt>;
  decline(input: Selection): Promise<DraftReceipt>;
}

function receipt(value: unknown): DraftReceipt {
  if (typeof value !== 'object' || !value) throw new Error('unavailable');
  const data = value as Record<string, unknown>;
  if (
    data.version !== 1 ||
    !isGoalId(data.requestId) ||
    !isGoalId(data.goalId) ||
    data.requestId === data.goalId ||
    !['pending', 'confirmed', 'declined'].includes(String(data.status)) ||
    typeof data.title !== 'string' ||
    (data.aim !== null && typeof data.aim !== 'string')
  )
    throw new Error('unavailable');
  const checked = validateDraft(data.title, data.aim ?? '');
  if (!checked.ok || data.title !== checked.title || data.aim !== checked.aim) throw new Error('unavailable');
  return {
    version: 1,
    status: data.status as DraftReceipt['status'],
    requestId: data.requestId,
    goalId: data.goalId,
    title: data.title,
    aim: data.aim,
  };
}
export function createDraftAdapter(call: Invoke = invoke, timeoutMs = 10_000): DraftAdapter {
  const request = (command: string, args?: Record<string, unknown>) =>
    waitForNativeResponse(call(command, args), timeoutMs);
  async function read(command: string, args?: Record<string, unknown>) {
    const raw = await request(command, args);
    return raw === null ? null : receipt(raw);
  }
  return {
    pending: async () => {
      const row = await read('read_pending_goal_draft');
      if (row && row.status !== 'pending') throw new Error('unavailable');
      return row;
    },
    check: async (requestId) => {
      const row = await read('check_goal_draft', { requestId });
      if (row && row.requestId !== requestId) throw new Error('unavailable');
      return row;
    },
    confirm: async (input) => {
      const row = receipt(await request('confirm_goal_draft', { input }));
      if (
        row.status !== 'confirmed' ||
        row.requestId !== input.requestId ||
        row.goalId !== input.goalId ||
        row.title !== input.title ||
        row.aim !== input.aim
      )
        throw new Error('unavailable');
      return row;
    },
    decline: async (input) => {
      const row = receipt(await request('decline_goal_draft', { input }));
      if (row.status !== 'declined' || row.requestId !== input.requestId || row.goalId !== input.goalId)
        throw new Error('unavailable');
      return row;
    },
  };
}
