import { invoke } from '@tauri-apps/api/core';
import { isGoalId, validateGoalField, waitForNativeResponse, type Invoke } from './local-goals';
import { attemptStates } from './local-online-discovery';
import { trimUnicodeWhitespace } from './unicode-whitespace';

export type ActivityCursor = { action: 'first' } | { action: 'before' | 'after'; campaignId: string };
export type ActivityRow = {
  goal: { id: string; title: string; createdAt: string };
  campaignId: string; revision: number; query: string; intervalMinutes: number;
  nextDue: number; expiresAt: number; used: number; maxRuns: number;
  backgroundEnabled: boolean; paused: boolean; revoked: boolean;
  unresolvedCurrent: boolean; unresolvedEarlier: boolean;
  last: { kind: 'none' | 'unavailable' } | { kind: 'attempt'; revision: number; startedAt: number; outcome: keyof typeof attemptStates };
};
export type ActivityPage = { status: 'page'; checkedAt: number; hasPrevious: boolean; hasNext: boolean; rows: ActivityRow[] };
type ActivitySelection = { status: 'selection'; checkedAt: number; row: ActivityRow };
type Failure = { status: 'stale' | 'unavailable' };
const unavailable: Failure = { status: 'unavailable' };
const fields = (value: unknown, ...expected: string[]): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value) &&
  Reflect.ownKeys(value).length === expected.length && expected.every(key => Object.hasOwn(value, key));
const integer = (value: unknown, min: number, max = Number.MAX_SAFE_INTEGER): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= min && value <= max;
const time = (value: unknown): value is number => integer(value, 0, 253402300799);
const uuid = (value: unknown): value is string => isGoalId(value) && value.length === 36 && value === value.toLowerCase();

function goal(value: unknown): value is ActivityRow['goal'] {
  if (!fields(value, 'id', 'title', 'createdAt') || !uuid(value.id) || typeof value.title !== 'string' ||
      typeof value.createdAt !== 'string' || !value.createdAt.endsWith('Z') ||
      !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,9})?Z$/u.test(value.createdAt)) return false;
  const date = new Date(value.createdAt), title = validateGoalField('title', value.title);
  return title.ok && title.value === value.title && Number.isFinite(date.valueOf()) &&
    date.valueOf() >= 0 && date.toISOString().slice(0, 19) === value.createdAt.slice(0, 19);
}

function row(value: unknown, checkedAt: number): value is ActivityRow {
  if (!fields(value, 'goal', 'campaignId', 'revision', 'query', 'intervalMinutes', 'nextDue', 'expiresAt', 'used', 'maxRuns',
    'backgroundEnabled', 'paused', 'revoked', 'unresolvedCurrent', 'unresolvedEarlier', 'last') ||
    !goal(value.goal) || !uuid(value.campaignId) || !integer(value.revision, 1) ||
    typeof value.query !== 'string' || !value.query || value.query !== trimUnicodeWhitespace(value.query) ||
    [...value.query].length > 300 || /[\p{Cc}\p{Cs}]/u.test(value.query) ||
    !integer(value.intervalMinutes, 1, 1440) || !time(value.nextDue) || !time(value.expiresAt) ||
    !integer(value.maxRuns, 1, 64) || !integer(value.used, 0, value.maxRuns) ||
    typeof value.backgroundEnabled !== 'boolean' || typeof value.paused !== 'boolean' || typeof value.revoked !== 'boolean' ||
    typeof value.unresolvedCurrent !== 'boolean' || typeof value.unresolvedEarlier !== 'boolean' ||
    (value.revision === 1 && value.unresolvedEarlier) || (value.used === 0 && value.unresolvedCurrent)) return false;
  const last = value.last;
  if (fields(last, 'kind')) {
    return last.kind === 'unavailable' || last.kind === 'none' && !value.unresolvedCurrent && !value.unresolvedEarlier && value.used === 0;
  }
  return fields(last, 'kind', 'revision', 'startedAt', 'outcome') && last.kind === 'attempt' &&
    integer(last.revision, 1, value.revision) && (last.revision < value.revision || value.used > 0) &&
    time(last.startedAt) && last.startedAt <= checkedAt &&
    typeof last.outcome === 'string' && Object.hasOwn(attemptStates, last.outcome) &&
    (last.outcome !== 'uncertain' || (last.revision === value.revision ? value.unresolvedCurrent : value.unresolvedEarlier));
}

export function sameActivityPlan(current: ActivityRow, original: ActivityRow) {
  return current.goal.id === original.goal.id && current.campaignId === original.campaignId &&
    current.revision === original.revision && current.query === original.query &&
    current.intervalMinutes === original.intervalMinutes && current.expiresAt === original.expiresAt &&
    current.maxRuns === original.maxRuns;
}

export function createLocalCampaignActivity(call: Invoke = invoke) {
  const request = async (input: object): Promise<unknown> => {
    try { return await waitForNativeResponse(call('read_campaign_activity', { input: { version: 1, ...input } }), 10_000); }
    catch { return null; }
  };
  const stale = (value: unknown) => fields(value, 'version', 'status') && value.version === 1 && value.status === 'stale';
  return {
    async page(cursor: ActivityCursor): Promise<ActivityPage | Failure> {
      if (cursor.action !== 'first' && !uuid(cursor.campaignId)) return unavailable;
      const value = await request(cursor);
      if (stale(value)) return { status: 'stale' };
      if (!fields(value, 'version', 'status', 'checkedAt', 'hasPrevious', 'hasNext', 'rows') ||
          value.version !== 1 || value.status !== 'page' || !time(value.checkedAt) ||
          typeof value.hasPrevious !== 'boolean' || typeof value.hasNext !== 'boolean' ||
          !Array.isArray(value.rows) || Object.keys(value.rows).length !== value.rows.length || value.rows.length > 20 ||
          (cursor.action === 'first' ? value.hasPrevious : !value.rows.length) ||
          (!value.rows.length && value.hasNext) || (cursor.action === 'after' && !value.hasPrevious) ||
          (cursor.action === 'before' && !value.hasNext)) return unavailable;
      const { checkedAt } = value;
      const rows: ActivityRow[] = [];
      for (const candidate of value.rows) {
        if (!row(candidate, checkedAt) || (rows.length > 0 && candidate.campaignId <= rows[rows.length - 1].campaignId) ||
            (cursor.action === 'after' && candidate.campaignId <= cursor.campaignId) ||
            (cursor.action === 'before' && candidate.campaignId >= cursor.campaignId)) return unavailable;
        rows.push(candidate);
      }
      return structuredClone({ status: 'page' as const, checkedAt, hasPrevious: value.hasPrevious, hasNext: value.hasNext, rows });
    },
    async select(original: ActivityRow): Promise<ActivitySelection | Failure> {
      const { goal: selected, campaignId, revision } = original;
      if (!uuid(selected.id) || !uuid(campaignId) || !integer(revision, 1)) return unavailable;
      const value = await request({ action: 'select', goalId: selected.id, campaignId, revision });
      if (stale(value)) return { status: 'stale' };
      if (!fields(value, 'version', 'status', 'checkedAt', 'row') || value.version !== 1 || value.status !== 'selection' ||
          !time(value.checkedAt) || !row(value.row, value.checkedAt) || !sameActivityPlan(value.row, original)) return unavailable;
      return structuredClone({ status: 'selection' as const, checkedAt: value.checkedAt, row: value.row });
    },
  };
}
