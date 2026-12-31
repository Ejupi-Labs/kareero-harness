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
  unresolvedCurrent: boolean; unresolvedEarlier: boolean; pausedAfterLostReplies?: true;
  last: { kind: 'none' | 'unavailable' } | { kind: 'attempt'; revision: number; startedAt: number; outcome: keyof typeof attemptStates };
};
export type ActivityPage = { status: 'page'; checkedAt: number; hasPrevious: boolean; hasNext: boolean; rows: ActivityRow[] };
export type ActivityRun = { operationId: string; revision: number; due: number; startedAt: number;
  outcome: keyof typeof attemptStates; candidateCount: number | null; recordKey: string | null };
export type RunGroup = 'unconfirmed' | 'all';
export type RunCursor = null | { direction: 'previous' | 'next'; operationId: string };
export type RunPage = { status: 'runs'; checkedAt: number; row: ActivityRow; group: RunGroup;
  hasPrevious: boolean; hasNext: boolean; runs: ActivityRun[] };
export type RunResults = { status: 'run_results'; checkedAt: number; row: ActivityRow; run: ActivityRun;
  candidates: { title: string; domain: string }[] };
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
  const lostPause = !!value && typeof value === 'object' && Object.hasOwn(value, 'pausedAfterLostReplies');
  if (!fields(value, 'goal', 'campaignId', 'revision', 'query', 'intervalMinutes', 'nextDue', 'expiresAt', 'used', 'maxRuns',
    'backgroundEnabled', 'paused', 'revoked', 'unresolvedCurrent', 'unresolvedEarlier', 'last',
    ...(lostPause ? ['pausedAfterLostReplies'] : [])) ||
    (lostPause && (value.pausedAfterLostReplies !== true || value.paused !== true)) ||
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
    integer(last.revision, 1, value.revision) &&
    (last.revision < value.revision || value.used > 0 || last.outcome === 'not_sent') &&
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

function bounded(value: unknown): boolean {
  try { return new TextEncoder().encode(JSON.stringify(value)).length <= 64 * 1024; }
  catch { return false; }
}
function dense(value: unknown): value is unknown[] {
  return Array.isArray(value) && Reflect.ownKeys(value).length === value.length + 1 &&
    Array.from({ length: value.length }, (_, index) => Object.hasOwn(value, index)).every(Boolean);
}
function validRun(value: unknown, checkedAt: number, revision: number): value is ActivityRun {
  if (!fields(value, 'operationId', 'revision', 'due', 'startedAt', 'outcome', 'candidateCount', 'recordKey') ||
    !uuid(value.operationId) || !integer(value.revision, 1, revision) || !time(value.due) ||
    !time(value.startedAt) || value.startedAt < value.due || value.startedAt > checkedAt ||
    typeof value.outcome !== 'string' ||
    !Object.hasOwn(attemptStates, value.outcome)) return false;
  if (value.candidateCount === null && value.recordKey === null) return true;
  return (value.outcome === 'completed' || value.outcome === 'partial') &&
    integer(value.candidateCount, 0, 20) && typeof value.recordKey === 'string' && /^[a-f0-9]{64}$/u.test(value.recordKey);
}
function validCursor(value: unknown): value is RunCursor {
  return value === null || fields(value, 'direction', 'operationId') &&
    (value.direction === 'previous' || value.direction === 'next') && uuid(value.operationId);
}
function publicDomain(value: unknown): value is string {
  if (typeof value !== 'string' || value.length > 253 || value !== value.toLowerCase() ||
    !/^[a-z0-9.-]+$/u.test(value) || !value.includes('.') || /\.(?:[0-9]+|0x[0-9a-f]*)$/u.test(value) ||
    value === 'home.arpa' || /\.(?:localhost|local|internal|invalid|onion|home\.arpa)$/u.test(value)) return false;
  return value.split('.').every(part => part.length > 0 && part.length <= 63 &&
    /^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$/u.test(part));
}
function candidate(value: unknown): value is RunResults['candidates'][number] {
  return fields(value, 'title', 'domain') && typeof value.title === 'string' &&
    !!trimUnicodeWhitespace(value.title) && new TextEncoder().encode(value.title).length <= 512 &&
    !/[\p{Cc}\p{Cs}]/u.test(value.title) && publicDomain(value.domain);
}
export function sameRun(a: ActivityRun, b: ActivityRun): boolean {
  return a.operationId === b.operationId && a.revision === b.revision && a.due === b.due &&
    a.startedAt === b.startedAt && a.outcome === b.outcome && a.candidateCount === b.candidateCount && a.recordKey === b.recordKey;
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
    async runs(original: ActivityRow, group: RunGroup, cursor: RunCursor): Promise<RunPage | Failure> {
      if (!row(original, 253402300799) || (group !== 'unconfirmed' && group !== 'all') || !validCursor(cursor)) return unavailable;
      const selected = structuredClone(original), anchor = structuredClone(cursor);
      const value = await request({ action: 'runs', goalId: selected.goal.id, campaignId: selected.campaignId,
        revision: selected.revision, group, cursor: anchor });
      if (stale(value)) return { status: 'stale' };
      if (!bounded(value) || !fields(value, 'version', 'status', 'checkedAt', 'row', 'group', 'hasPrevious', 'hasNext', 'runs') ||
        value.version !== 1 || value.status !== 'runs' || !time(value.checkedAt) || !row(value.row, value.checkedAt) ||
        !sameActivityPlan(value.row, selected) || value.group !== group || typeof value.hasPrevious !== 'boolean' ||
        typeof value.hasNext !== 'boolean' || !dense(value.runs) ||
        value.runs.length > 5 || (anchor === null && value.hasPrevious) || (!value.runs.length && (value.hasNext || anchor !== null)) ||
        (anchor?.direction === 'next' && !value.hasPrevious) || (anchor?.direction === 'previous' && !value.hasNext)) return unavailable;
      const checkedAt = value.checkedAt, current = value.row;
      const entries: ActivityRun[] = [];
      for (const item of value.runs) {
        if (!validRun(item, checkedAt, current.revision) || entries.some(prior => prior.operationId === item.operationId) ||
          (anchor !== null && item.operationId === anchor.operationId) || (group === 'unconfirmed' && item.outcome !== 'uncertain')) return unavailable;
        if (item.outcome === 'uncertain' &&
          !(item.revision === current.revision ? current.unresolvedCurrent : current.unresolvedEarlier)) return unavailable;
        const previous = entries.at(-1);
        if (group === 'all' && previous && (item.revision > previous.revision ||
          (item.revision === previous.revision && item.due >= previous.due))) return unavailable;
        entries.push(item);
      }
      if (group === 'unconfirmed' && anchor === null &&
        (entries.length > 0) !== (current.unresolvedCurrent || current.unresolvedEarlier)) return unavailable;
      return structuredClone({ status: 'runs' as const, checkedAt, row: current, group,
        hasPrevious: value.hasPrevious, hasNext: value.hasNext, runs: entries });
    },
    async runResults(original: ActivityRow, selected: ActivityRun): Promise<RunResults | Failure> {
      if (!row(original, 253402300799) || !validRun(selected, 253402300799, original.revision) ||
        selected.recordKey === null || selected.candidateCount === null) return unavailable;
      const owner = structuredClone(original), chosen = structuredClone(selected);
      const value = await request({ action: 'run_results', goalId: owner.goal.id, campaignId: owner.campaignId,
        revision: owner.revision, operationId: chosen.operationId, recordKey: chosen.recordKey });
      if (stale(value)) return { status: 'stale' };
      if (!bounded(value) || !fields(value, 'version', 'status', 'checkedAt', 'row', 'run', 'candidates') ||
        value.version !== 1 || value.status !== 'run_results' || !time(value.checkedAt) || !row(value.row, value.checkedAt) ||
        !sameActivityPlan(value.row, owner) || !validRun(value.run, value.checkedAt, value.row.revision) ||
        !sameRun(value.run, chosen) || !dense(value.candidates) || value.candidates.length !== chosen.candidateCount ||
        !value.candidates.every(candidate)) return unavailable;
      return structuredClone({ status: 'run_results' as const, checkedAt: value.checkedAt, row: value.row,
        run: value.run, candidates: value.candidates });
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
