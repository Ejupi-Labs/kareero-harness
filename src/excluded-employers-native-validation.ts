import { isStoppedState } from './stopped-first-save';
import type {
  EarlierApplication, ExcludedEmployersPort, ExclusionDecision, ExclusionOutcome, ExclusionOwner, ExclusionRow,
  ExclusionScope, ExclusionSelector, OriginalExclusionOperation, SavedEmployerExclusionPort, VerifiedEmployer,
} from './excluded-employers-port';
import { validateGoalField } from './local-goals';
import type { NoteResult } from './private-experience';

export type SavedEmployerIdentity = Awaited<ReturnType<SavedEmployerExclusionPort['identifySavedEmployer']>>;
export type SavedEmployerReview = Awaited<ReturnType<SavedEmployerExclusionPort['reviewSavedEmployer']>>;
export type ReinstatementReview = Awaited<ReturnType<ExcludedEmployersPort['reviewReinstatement']>>;
export type EmployerShelf = Awaited<ReturnType<ExcludedEmployersPort['readShelf']>>;

const uuid = /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/;
const domain = /^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)*[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/;
const utcDate = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?Z$/;
const utf8 = new TextEncoder();
const factsKeys = ['state', 'employer', 'scope', 'committedAt'] as const;
const pageSize = 32;

export function isSelector<Kind extends string>(value: unknown): value is ExclusionSelector<Kind> {
  return typeof value === 'string' && value.length === 36 && uuid.test(value);
}

export function isScope(value: unknown): value is ExclusionScope {
  return value === 'this-goal' || value === 'all-goals';
}

export function object(value: unknown): value is Record<string, unknown> {
  if (!value || typeof value !== 'object') return false;
  const prototype = Object.getPrototypeOf(value);
  return prototype === Object.prototype || prototype === null;
}

export function exact(value: Record<string, unknown>, keys: readonly string[]): boolean {
  return Reflect.ownKeys(value).length === keys.length
    && keys.every(key => {
      const descriptor = Object.getOwnPropertyDescriptor(value, key);
      return descriptor?.enumerable === true && 'value' in descriptor;
    });
}

function label(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0 && value.trim() === value
    && !/[\p{Cc}\p{Cs}]/u.test(value) && utf8.encode(value).length <= 256;
}

function isDate(value: unknown): value is string {
  if (typeof value !== 'string' || !value.endsWith('Z') || !utcDate.test(value)) return false;
  // Date accepts some impossible calendar dates by rolling them into the next month.
  const second = value.slice(0, 19);
  const instant = new Date(`${second}Z`);
  return Number.isFinite(instant.getTime()) && instant.toISOString().slice(0, 19) === second;
}

function employer(value: unknown): value is VerifiedEmployer {
  return object(value) && exact(value, ['name', 'officialDomain', 'officialCue'])
    && label(value.name) && label(value.officialCue)
    && typeof value.officialDomain === 'string'
    && value.officialDomain.length <= 253 && value.officialDomain.trim() === value.officialDomain
    && domain.test(value.officialDomain);
}

function owner(value: unknown): value is ExclusionOwner {
  if (!object(value) || !exact(value, ['account', 'applicant', 'goal'])
    || !label(value.account) || !label(value.applicant) || typeof value.goal !== 'string') return false;
  const goal = validateGoalField('title', value.goal);
  return goal.ok && goal.value === value.goal;
}

function scopes(value: unknown): value is ExclusionScope[] {
  return Array.isArray(value) && value.length <= 2 && [...value].every(isScope)
    && new Set(value).size === value.length;
}

export function isSavedReviewCoverage(value: unknown): value is readonly ExclusionScope[] {
  if (!Array.isArray(value) || Object.getPrototypeOf(value) !== Array.prototype
    || value.length > 2 || Reflect.ownKeys(value).length !== value.length + 1) return false;
  const entries = Array.from({ length: value.length }, (_, index) => Object.getOwnPropertyDescriptor(value, index));
  if (!entries.every(entry => entry?.enumerable === true && 'value' in entry && isScope(entry.value))) return false;
  return entries.length < 2 || entries[0]?.value === 'this-goal' && entries[1]?.value === 'all-goals';
}

function facts(value: Record<string, unknown>): boolean {
  return employer(value.employer) && isScope(value.scope) && isDate(value.committedAt);
}

function decision(value: unknown): value is ExclusionDecision {
  return object(value) && (value.state === 'active' && exact(value, factsKeys)
    || value.state === 'closed' && exact(value, [...factsKeys, 'closedAt']) && isDate(value.closedAt))
    && facts(value);
}

function row(value: unknown): value is ExclusionRow {
  if (!object(value)) return false;
  const keys = [...factsKeys, 'applicableCoverage'];
  if (Object.hasOwn(value, 'note')) keys.push('note');
  if (Object.hasOwn(value, 'history')) keys.push('history');
  const active = exact(value, [...keys, 'selector']) && value.state === 'active';
  const closed = exact(value, [...keys, 'closedAt']) && value.state === 'closed';
  if ((!active && !closed) || !facts(value) || !scopes(value.applicableCoverage)
    || keys.includes('note') && !isSelector(value.note)
    || keys.includes('history') && !isSelector(value.history)) return false;
  return active
    && isSelector(value.selector) && isScope(value.scope) && value.applicableCoverage.includes(value.scope)
    || closed && isDate(value.closedAt);
}

function original(value: unknown): value is OriginalExclusionOperation {
  return object(value) && exact(value, ['kind', 'employer', 'scope', 'selector'])
    && (value.kind === 'exclusion' || value.kind === 'reinstatement')
    && employer(value.employer) && isScope(value.scope) && isSelector(value.selector);
}

function unavailable(value: Record<string, unknown>): boolean {
  return value.status === 'unavailable' && exact(value, ['status']);
}

function reviewHandles(value: Record<string, unknown>): boolean {
  return isSelector(value.review) && isSelector(value.original) && value.review !== value.original;
}

export function isIdentity(value: unknown): value is SavedEmployerIdentity {
  return object(value) && (unavailable(value)
    || value.status === 'verified' && exact(value, ['status', 'employer']) && employer(value.employer));
}

export function isSavedReview(value: unknown): value is SavedEmployerReview {
  return object(value) && (unavailable(value)
    || value.status === 'ready' && exact(value, ['status', 'owner', 'employer', 'review', 'original', 'applicableCoverage'])
      && owner(value.owner) && employer(value.employer) && reviewHandles(value)
      && isSavedReviewCoverage(value.applicableCoverage));
}

export function isReinstatementReview(value: unknown): value is ReinstatementReview {
  return object(value) && (unavailable(value)
    || value.status === 'ready' && exact(value, ['status', 'owner', 'decision', 'remaining', 'review', 'original'])
      && owner(value.owner) && decision(value.decision) && value.decision.state === 'active'
      && scopes(value.remaining) && !value.remaining.includes(value.decision.scope) && reviewHandles(value));
}

function list<T>(value: unknown, entry: (value: unknown) => value is T): value is T[] {
  return Array.isArray(value) && value.length <= pageSize && [...value].every(entry);
}

export function shelfSelectors(value: Exclude<EmployerShelf, { status: 'unavailable' }>): string[] {
  const selectors: string[] = value.originals.map(item => item.selector);
  if (value.status === 'available') {
    for (const item of value.decisions) {
      if (item.state === 'active') selectors.push(item.selector);
      if (item.note !== undefined) selectors.push(item.note);
      if (item.history !== undefined) selectors.push(item.history);
    }
  }
  if (value.next !== null) selectors.push(value.next);
  return selectors;
}

export function isShelf(value: unknown): value is EmployerShelf {
  if (!object(value)) return false;
  if (unavailable(value)) return true;
  const keys = ['status', 'owner', 'originals', 'next'];
  if (value.status !== 'available' && value.status !== 'unresolved') return false;
  if (!exact(value, value.status === 'available' ? [...keys, 'decisions'] : keys)
    || !owner(value.owner) || !list(value.originals, original)
    || !(value.next === null || isSelector(value.next))) return false;
  if (value.status === 'available' && !list(value.decisions, row)) return false;
  const selectors = shelfSelectors(value as Exclude<EmployerShelf, { status: 'unavailable' }>);
  return new Set(selectors).size === selectors.length;
}

// Compare validated UTC instants at native precision. Date.parse would round a later reply into the same millisecond.
function instant(value: string) {
  return value.slice(0, 19) + value.slice(20, -1).padEnd(9, '0');
}

export function isEarlierAcceptance(value: unknown, history: ExclusionSelector<'application-history'>,
  committedAt: string): value is Extract<EarlierApplication, { status: 'accepted' }> {
  return object(value) && exact(value, ['status', 'history', 'title', 'acceptedAt'])
    && value.status === 'accepted' && value.history === history && isSelector(history)
    && typeof value.title === 'string' && value.title.length <= 800 && !!value.title.trim()
    && value.title === value.title.trim() && [...value.title].length <= 400 && !/[\p{Cc}\p{Cs}]/u.test(value.title)
    && isDate(value.acceptedAt) && isDate(committedAt) && instant(value.acceptedAt) < instant(committedAt);
}

export function isPrivateNoteText(value: unknown): value is string {
  return typeof value === 'string' && value.length <= 4096 && !!value.trim()
    && !/[\x00-\x08\x0b-\x1f\x7f-\x9f\p{Cs}]/u.test(value) && utf8.encode(value).length <= 4096;
}

export function isPrivateNoteResult(value: unknown): value is NoteResult {
  if (!object(value)) return false;
  if (exact(value, ['status', 'editor', 'text'])) {
    return value.status === 'ready' && isSelector(value.editor)
      && (value.text === null || isPrivateNoteText(value.text));
  }
  return exact(value, ['status']) && (value.status === 'unavailable' || value.status === 'invalid'
    || value.status === 'conflict' || value.status === 'expired' || value.status === 'not-confirmed'
    || isStoppedState(value.status) && value.status !== 'finish-first-company');
}

export function isOutcome(value: unknown): value is ExclusionOutcome {
  if (!object(value)) return false;
  if (value.status === 'not-confirmed' || value.status === 'not-applied' || value.status === 'refused') {
    return exact(value, ['status']);
  }
  if (!exact(value, ['status', 'decision', 'applicableCoverage'])
    || !decision(value.decision) || !scopes(value.applicableCoverage)) return false;
  if (value.status === 'reinstated') return value.decision.state === 'closed';
  return (value.status === 'excluded' || value.status === 'already-excluded')
    && (value.decision.state === 'closed' || value.applicableCoverage.includes(value.decision.scope));
}
