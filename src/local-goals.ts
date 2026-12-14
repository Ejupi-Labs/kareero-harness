import { invoke } from '@tauri-apps/api/core';
import { trimUnicodeWhitespace } from './unicode-whitespace';

export interface GoalSummary {
  id: string;
  title: string;
  createdAt: string;
}

export interface Goal extends GoalSummary {
  aim: string | null;
}

export interface SavedGoalPage {
  goals: GoalSummary[];
  nextGoalId: string | null;
}

export interface GoalInput {
  id: string;
  title: string;
  aim: string | null;
}

export type Field = 'title' | 'aim' | 'id';
export type Validation =
  | { ok: true; title: string; aim: string | null }
  | { ok: false; field: 'title' | 'aim'; message: string };
export type ReadResult<T> =
  | { ok: true; value: T }
  | { ok: false; code: 'goal_not_found' | 'store_unavailable' };
export type SaveResult =
  | { ok: true; value: Goal }
  | { ok: false; code: 'validation'; field: Field }
  | { ok: false; code: 'save_not_written' | 'save_outcome_unknown' | 'request_conflict' };

export type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
const uuidV4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

function isScalarText(value: string): boolean {
  for (let i = 0; i < value.length; i++) {
    const unit = value.charCodeAt(i);
    if (unit >= 0xd800 && unit <= 0xdbff) {
      const next = value.charCodeAt(++i);
      if (!(next >= 0xdc00 && next <= 0xdfff)) return false;
    } else if (unit >= 0xdc00 && unit <= 0xdfff) return false;
  }
  return true;
}

type FieldValidation = { ok: true; value: string } | Extract<Validation, { ok: false }>;

export function validateGoalField(field: 'title' | 'aim', raw: string): FieldValidation {
  if (field === 'title') {
    const title = trimUnicodeWhitespace(raw);
    if (!isScalarText(title)) return { ok: false, field, message: 'Use valid text for the goal title.' };
    if (!title) return { ok: false, field, message: 'Enter a goal title.' };
    if ([...title].length > 200) return { ok: false, field, message: 'Use 200 characters or fewer for the goal title.' };
    if (/[\0\r\n\u0085\u2028\u2029]/u.test(title)) return { ok: false, field, message: 'Keep the goal title on one line without null characters.' };
    return { ok: true, value: title };
  }
  const aim = trimUnicodeWhitespace(raw.replace(/\r\n?/g, '\n'));
  if (!isScalarText(aim)) return { ok: false, field, message: 'Use valid text for the aim.' };
  if (aim.includes('\0')) return { ok: false, field, message: 'Remove null characters from the aim.' };
  if ([...aim].length > 2000) return { ok: false, field, message: 'Use 2,000 characters or fewer for the aim.' };
  return { ok: true, value: aim };
}

export function validateDraft(rawTitle: string, rawAim: string): Validation {
  const title = validateGoalField('title', rawTitle);
  if (!title.ok) return title;
  const aim = validateGoalField('aim', rawAim);
  if (!aim.ok) return aim;
  return { ok: true, title: title.value, aim: aim.value || null };
}

export function isGoalId(id: unknown): id is string {
  return typeof id === 'string' && uuidV4.test(id);
}

export function newGoalId(): string {
  const crypto = globalThis.crypto;
  if (!crypto || typeof crypto.getRandomValues !== 'function') throw new Error('Secure randomness unavailable');
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const h = [...bytes].map((n) => n.toString(16).padStart(2, '0')).join('');
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}

function object(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function safeError(value: unknown): value is Record<string, unknown> {
  if (!object(value) || typeof value.code !== 'string') return false;
  const keys = Object.keys(value);
  if (value.code === 'validation') {
    return keys.every((key) => key === 'code' || key === 'field') && (value.field === 'title' || value.field === 'aim' || value.field === 'id');
  }
  return keys.every((key) => key === 'code');
}

function validTimestamp(value: unknown): value is string {
  if (typeof value !== 'string' || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+Z$/.test(value)) return false;
  const date = new Date(value);
  return Number.isFinite(date.valueOf()) && date.toISOString().slice(0, 19) === value.slice(0, 19);
}

function summary(value: unknown): value is GoalSummary {
  if (!object(value) || !isGoalId(value.id) || typeof value.title !== 'string' || !validTimestamp(value.createdAt)) return false;
  const checked = validateDraft(value.title, '');
  return checked.ok && checked.title === value.title;
}

export function isGoal(value: unknown): value is Goal {
  if (!summary(value) || !object(value) || !(value.aim === null || typeof value.aim === 'string')) return false;
  const checked = validateDraft(value.title, value.aim ?? '');
  return checked.ok && checked.title === value.title && checked.aim === value.aim;
}

function readFailure(error: unknown): 'goal_not_found' | 'store_unavailable' {
  return safeError(error) && error.code === 'goal_not_found' ? 'goal_not_found' : 'store_unavailable';
}

export function waitForNativeResponse<T>(call: Promise<T>, timeoutMs: number): Promise<T> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('Native response timeout')), timeoutMs);
    call.then(
      (value) => { clearTimeout(timer); resolve(value); },
      (error: unknown) => { clearTimeout(timer); reject(error); },
    );
  });
}

export function createGoalAdapter(call: Invoke = invoke, timeoutMs = 10_000) {
  return {
    async today(): Promise<ReadResult<GoalSummary | null>> {
      try {
        const response = await waitForNativeResponse(call('get_today'), timeoutMs);
        if (!object(response) || !(response.recentGoal === null || summary(response.recentGoal))) {
          return { ok: false, code: 'store_unavailable' };
        }
        return { ok: true, value: response.recentGoal };
      } catch (error) {
        return { ok: false, code: readFailure(error) };
      }
    },
    async get(id: string): Promise<ReadResult<Goal>> {
      if (!isGoalId(id)) return { ok: false, code: 'goal_not_found' };
      try {
        const response = await waitForNativeResponse(call('get_goal', { input: { id } }), timeoutMs);
        return isGoal(response) && response.id === id
          ? { ok: true, value: response }
          : { ok: false, code: 'store_unavailable' };
      } catch (error) {
        return { ok: false, code: readFailure(error) };
      }
    },
    async listSavedGoals(afterGoalId?: string): Promise<ReadResult<SavedGoalPage>> {
      if (afterGoalId !== undefined && !isGoalId(afterGoalId)) return { ok: false, code: 'goal_not_found' };
      try {
        const input = afterGoalId === undefined ? {} : { afterGoalId };
        const response = await waitForNativeResponse(call('list_saved_goals', { input }), timeoutMs);
        if (!object(response) || !Array.isArray(response.goals) || response.goals.length > 20 || !response.goals.every(summary)) {
          return { ok: false, code: 'store_unavailable' };
        }
        const goals = response.goals.map(({ id, title, createdAt }) => ({ id, title, createdAt }));
        const ids = new Set(goals.map(({ id }) => id));
        const nextGoalId = response.nextGoalId;
        if (Object.keys(response).length !== 2 || ids.size !== goals.length || (afterGoalId && ids.has(afterGoalId))
            || (nextGoalId !== null && (!isGoalId(nextGoalId) || nextGoalId !== goals.at(-1)?.id))) {
          return { ok: false, code: 'store_unavailable' };
        }
        return { ok: true, value: { goals, nextGoalId } };
      } catch (error) {
        return { ok: false, code: readFailure(error) };
      }
    },
    async create(input: GoalInput): Promise<SaveResult> {
      try {
        const response = await waitForNativeResponse(call('create_goal', { input }), timeoutMs);
        if (isGoal(response) && response.id === input.id && response.title === input.title && response.aim === input.aim) {
          return { ok: true, value: response };
        }
      } catch (error) {
        if (safeError(error)) {
          if (error.code === 'validation' && (error.field === 'title' || error.field === 'aim' || error.field === 'id')) {
            return { ok: false, code: 'validation', field: error.field };
          }
          if (error.code === 'save_not_written' || error.code === 'request_conflict') {
            return { ok: false, code: error.code };
          }
        }
      }
      return { ok: false, code: 'save_outcome_unknown' };
    },
  };
}

export type GoalAdapter = ReturnType<typeof createGoalAdapter>;
