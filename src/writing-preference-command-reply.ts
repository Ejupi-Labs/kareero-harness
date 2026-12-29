import { trimUnicodeWhitespace } from './unicode-whitespace';
import type {
  DirectionChange, DirectionReference, DirectionRevision, DirectionSnapshot, WritingLanguage,
} from './writing-preference-view-contract';

export type WritingAttempt = { id: string; sequence: string };
export type WritingCommandTarget =
  | { action: 'document' }
  | { action: 'open' | 'set_up' | 'finish_save' | 'retire_attempt'; document: string; attempt: WritingAttempt }
  | { action: 'current' | 'retire_visit'; document: string; visit: string }
  | { action: 'source'; document: string; visit: string; revision: string }
  | { action: 'commit' | 'check'; document: string; visit: string; change: DirectionChange };
export type WritingCommandRequest = { version: 1; requestId: string; target: WritingCommandTarget };
export type NativeDirectionSnapshot = DirectionSnapshot & { recentChange: DirectionChange | null };
export type WritingReceipt = { change: DirectionChange; revision: DirectionRevision };

type WritingAction = WritingCommandTarget['action'];
export type WritingCommandReply =
  | { action: WritingAction; kind: 'unavailable' | 'busy' }
  | { action: 'document'; kind: 'available'; document: string }
  | { action: 'open' | 'set_up' | 'finish_save'; kind: 'available'; visit: string; applicantLabel: string; snapshot: NativeDirectionSnapshot }
  | { action: 'open'; kind: 'not_set_up' | 'interrupted' }
  | { action: 'open' | 'set_up' | 'finish_save'; kind: 'refused' }
  | { action: 'current'; kind: 'available'; snapshot: NativeDirectionSnapshot }
  | { action: 'source'; kind: 'available'; revision: DirectionRevision }
  | { action: 'commit' | 'check'; kind: 'settled'; receipt: WritingReceipt; snapshot: NativeDirectionSnapshot }
  | { action: 'commit' | 'check'; kind: 'unconfirmed' | 'not_found' | 'conflict'; change: DirectionChange }
  | { action: 'retire_attempt' | 'retire_visit'; kind: 'retired' };

const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const nilUuid = '00000000-0000-0000-0000-000000000000';
export function isWritingId(value: unknown): value is string {
  return typeof value === 'string' && uuid.test(value) && value !== nilUuid;
}
const maxU64 = (1n << 64n) - 1n;
export function writingOrdinal(value: unknown): bigint | null {
  if (typeof value !== 'string' || value.length > 20 || !/^[1-9][0-9]*$/.test(value)) return null;
  const ordinal = BigInt(value);
  return ordinal <= maxU64 ? ordinal : null;
}
export function writingRevisionIdentity(value: unknown): { direction: string; ordinal: bigint } | null {
  if (typeof value !== 'string' || value.length > 57) return null;
  const parts = value.split(':');
  if (parts.length !== 2 || !isWritingId(parts[0])) return null;
  const ordinal = writingOrdinal(parts[1]);
  return ordinal === null ? null : { direction: parts[0], ordinal };
}

function exact(value: unknown, keys: readonly string[]): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value) &&
    Reflect.ownKeys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}
function validText(value: unknown): value is string {
  return typeof value === 'string' && value.length <= 4000 && trimUnicodeWhitespace(value).length > 0 && [...value].length <= 2000 &&
    !/[\u0000-\u0009\u000b-\u001f\u007f-\u009f\uD800-\uDFFF]/u.test(value);
}
function validApplicantLabel(value: unknown): value is string {
  return typeof value === 'string' && value.length <= 200 && value === trimUnicodeWhitespace(value) && [...value].length <= 100 &&
    new TextEncoder().encode(value).length <= 400 &&
    !/[\u0000-\u001f\u007f-\u009f\u2028\u2029\u202a-\u202e\u2066-\u2069\uD800-\uDFFF]/u.test(value) &&
    /[\p{L}\p{N}]/u.test(value.replace(/[\u115f\u1160\u3164\uffa0]/gu, ''));
}
function validInstant(value: unknown): value is string {
  if (typeof value !== 'string') return false;
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(?:\.(\d{1,9}))?Z$/.exec(value);
  if (!match) return false;
  const [year, month, day, hour, minute, second] = match.slice(1, 7).map(Number);
  const leap = year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0);
  const days = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
  return year >= 1970 && month >= 1 && month <= 12 && day >= 1 && day <= days[month - 1] &&
    hour < 24 && minute < 60 && second < 60 &&
    (year > 1970 || month > 1 || day > 1 || hour > 0 || minute > 0 || second > 0 || /[1-9]/.test(match[7] ?? ''));
}
function readLanguages(value: unknown): readonly WritingLanguage[] | null {
  if (!Array.isArray(value)) return null;
  if (value.length === 1 && (value[0] === 'it' || value[0] === 'fr-CH')) return Object.freeze([value[0] as WritingLanguage]);
  if (value.length === 2 && value[0] === 'it' && value[1] === 'fr-CH') return Object.freeze(['it', 'fr-CH'] as const);
  return null;
}
export function sameWritingLanguages(a: readonly WritingLanguage[], b: readonly WritingLanguage[]): boolean {
  return a.length === b.length && a.every((language, index) => language === b[index]);
}
export function sameWritingChange(a: DirectionChange, b: DirectionChange): boolean {
  return a.operation === b.operation && a.action === b.action && a.base === b.base && a.text === b.text &&
    sameWritingLanguages(a.languages, b.languages);
}
export function sameWritingReference(a: DirectionReference, b: DirectionReference): boolean {
  return a.id === b.id && a.state === b.state && a.confirmedAt === b.confirmedAt &&
    sameWritingLanguages(a.languages, b.languages);
}
export function sameWritingRevision(a: DirectionRevision, b: DirectionRevision): boolean {
  return sameWritingReference(a, b) && a.text === b.text;
}

export function readWritingChange(value: unknown): DirectionChange | null {
  if (!exact(value, ['operation', 'action', 'base', 'text', 'languages']) || !isWritingId(value.operation) || !validText(value.text)) return null;
  const action = value.action;
  if (action !== 'create' && action !== 'revise' && action !== 'withdraw') return null;
  const base = value.base;
  if (action === 'create' ? base !== null : typeof base !== 'string' || !writingRevisionIdentity(base)) return null;
  const languages = readLanguages(value.languages);
  if (!languages) return null;
  return Object.freeze({ operation: value.operation, action, base: base as string | null, text: value.text, languages });
}

const referenceKeys = ['id', 'state', 'languages', 'confirmedAt'];
function readReferenceFields(value: Record<string, unknown>): DirectionReference | null {
  if (typeof value.id !== 'string' || !writingRevisionIdentity(value.id) ||
    (value.state !== 'current' && value.state !== 'withdrawn') || !validInstant(value.confirmedAt)) return null;
  const languages = readLanguages(value.languages);
  if (!languages) return null;
  return { id: value.id, state: value.state, languages, confirmedAt: value.confirmedAt };
}
function readReference(value: unknown): DirectionReference | null {
  if (!exact(value, referenceKeys)) return null;
  const reference = readReferenceFields(value);
  return reference && Object.freeze(reference);
}
function readRevision(value: unknown): DirectionRevision | null {
  if (!exact(value, [...referenceKeys, 'text']) || !validText(value.text)) return null;
  const reference = readReferenceFields(value);
  return reference && Object.freeze({ ...reference, text: value.text });
}

export function snapshotReferences(snapshot: NativeDirectionSnapshot): readonly DirectionReference[] {
  return snapshot.current ? [snapshot.current, ...snapshot.previous] : snapshot.previous;
}
/** A withdrawn revision carries the wording of its exact confirmed predecessor.
 * A different subsequent revision may be the result of a competing edit. */
export function withdrawalSuccessorId(base: string): string | null {
  const identity = writingRevisionIdentity(base);
  return identity && identity.ordinal < maxU64 ? `${identity.direction}:${identity.ordinal + 1n}` : null;
}
export function withdrawalMatchesSource(change: DirectionChange, source: DirectionRevision | null | undefined): boolean {
  if (change.action !== 'withdraw' || change.base === null || !source) return true;
  if (source.id === change.base) {
    if (source.state !== 'current') return false;
  } else if (source.state !== 'withdrawn' || source.id !== withdrawalSuccessorId(change.base)) {
    return true;
  }
  return source.text === change.text && sameWritingLanguages(source.languages, change.languages);
}
export function withdrawalMatchesPredecessor(withdrawn: DirectionRevision | null | undefined, predecessor: DirectionRevision | null | undefined): boolean {
  if (!withdrawn || withdrawn.state !== 'withdrawn' || !predecessor ||
    withdrawalSuccessorId(predecessor.id) !== withdrawn.id) return true;
  return predecessor.state === 'current' && predecessor.text === withdrawn.text &&
    sameWritingLanguages(predecessor.languages, withdrawn.languages);
}
export function writingChangeMatchesBase(change: DirectionChange, base: DirectionReference | undefined, ...sources: (DirectionRevision | null | undefined)[]): boolean {
  if (change.base === null) return change.action === 'create';
  if (!base || base.id !== change.base || change.action === 'create') return false;
  if (change.action === 'revise') return true; // An exact withdrawn base starts a new native direction.
  return base.state === 'current' && sameWritingLanguages(base.languages, change.languages) &&
    sources.every(source => (!source || source.id !== base.id || sameWritingReference(base, source)) && withdrawalMatchesSource(change, source));
}
function snapshotChangeMatchesBase(snapshot: NativeDirectionSnapshot, change: DirectionChange, historicalSource?: DirectionRevision): boolean {
  const base = snapshotReferences(snapshot).find(reference => reference.id === change.base);
  return writingChangeMatchesBase(change, base, snapshot.current, historicalSource);
}

function readSnapshot(value: unknown): NativeDirectionSnapshot | null {
  if (!exact(value, ['current', 'previous', 'pending', 'recentChange']) || !Array.isArray(value.previous)) return null;
  const current = value.current === null ? null : readRevision(value.current);
  const pending = value.pending === null ? null : readWritingChange(value.pending);
  const recentChange = value.recentChange === null ? null : readWritingChange(value.recentChange);
  if ((value.current !== null && !current) || (value.pending !== null && !pending) ||
    (value.recentChange !== null && !recentChange) || (pending && recentChange) ||
    (!current && (value.previous.length > 0 || recentChange !== null))) return null;
  const previous: DirectionReference[] = [];
  let preceding = current ? writingRevisionIdentity(current.id)! : null;
  let precedingRef: DirectionReference | null = current;
  const directions = new Set<string>(preceding ? [preceding.direction] : []);
  for (const raw of value.previous) {
    const reference = readReference(raw);
    if (!reference || !preceding) return null;
    const identity = writingRevisionIdentity(reference.id)!;
    if (identity.ordinal >= preceding.ordinal) return null;
    if (identity.direction !== preceding.direction) {
      if (directions.has(identity.direction)) return null;
      directions.add(identity.direction);
    }
    if (identity.ordinal + 1n === preceding.ordinal && precedingRef) {
      if (precedingRef.state === 'withdrawn') {
        if (reference.state !== 'current' || identity.direction !== preceding.direction ||
          !sameWritingLanguages(precedingRef.languages, reference.languages)) return null;
      } else if (reference.state === 'withdrawn' ? identity.direction === preceding.direction : identity.direction !== preceding.direction) return null;
    }
    previous.push(reference);
    preceding = identity;
    precedingRef = reference;
  }
  const snapshot = Object.freeze({ current, previous: Object.freeze(previous), pending, recentChange });
  const references = new Map(snapshotReferences(snapshot).map(reference => [reference.id, reference]));
  for (const reference of references.values()) {
    if (reference.state !== 'withdrawn') continue;
    const identity = writingRevisionIdentity(reference.id)!;
    const predecessor = references.get(`${identity.direction}:${identity.ordinal - 1n}`);
    if (!predecessor || predecessor.state !== 'current' || !sameWritingLanguages(predecessor.languages, reference.languages)) return null;
  }
  if ((pending && !snapshotChangeMatchesBase(snapshot, pending)) ||
    (recentChange && !snapshotChangeMatchesBase(snapshot, recentChange))) return null;
  return snapshot;
}

function readReceipt(value: unknown, requested: DirectionChange, snapshot: NativeDirectionSnapshot): WritingReceipt | null {
  if (!exact(value, ['change', 'revision'])) return null;
  const change = readWritingChange(value.change), revision = readRevision(value.revision);
  if (!change || !revision || !sameWritingChange(change, requested) || revision.text !== change.text ||
    !sameWritingLanguages(revision.languages, change.languages) ||
    revision.state !== (change.action === 'withdraw' ? 'withdrawn' : 'current') ||
    snapshot.pending?.operation === change.operation) return null;
  const identity = writingRevisionIdentity(revision.id)!;
  const base = change.base === null ? null : writingRevisionIdentity(change.base)!;
  const references = snapshotReferences(snapshot);
  const predecessor = references.find(reference => reference.id === change.base);
  const recorded = references.find(reference => reference.id === revision.id);
  if (!recorded || !sameWritingReference(recorded, revision) ||
    (snapshot.current?.id === revision.id && !sameWritingRevision(snapshot.current, revision)) ||
    identity.ordinal !== (base?.ordinal ?? 0n) + 1n) return null;
  if (base) {
    const newDirection = change.action === 'revise' && predecessor?.state === 'withdrawn';
    if (newDirection ? identity.direction === base.direction : identity.direction !== base.direction) return null;
  }
  if (snapshot.recentChange?.operation === change.operation && !sameWritingChange(snapshot.recentChange, change)) return null;
  // The checked historical revision may supply the exact predecessor or
  // withdrawn successor whose reference in the snapshot had no wording.
  if (!withdrawalMatchesPredecessor(snapshot.current, revision) || !withdrawalMatchesPredecessor(revision, snapshot.current) ||
    !snapshotChangeMatchesBase(snapshot, change, revision) ||
    (snapshot.pending && !snapshotChangeMatchesBase(snapshot, snapshot.pending, revision)) ||
    (snapshot.recentChange && !snapshotChangeMatchesBase(snapshot, snapshot.recentChange, revision))) return null;
  return Object.freeze({ change, revision });
}

const envelopeKeys = ['version', 'requestId', 'action', 'kind'];
function sameAttempt(value: unknown, requested: WritingAttempt): boolean {
  return exact(value, ['id', 'sequence']) && value.id === requested.id && value.sequence === requested.sequence &&
    isWritingId(value.id) && writingOrdinal(value.sequence) !== null;
}

function correlatedReply(request: WritingCommandRequest, value: unknown): { reply: Record<string, unknown>; common: string[] } | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const reply = value as Record<string, unknown>;
  const target = request.target;
  if (reply.version !== 1 || reply.requestId !== request.requestId || reply.action !== target.action) return null;
  const common = [...envelopeKeys];
  if ('document' in target) {
    if (reply.document !== target.document) return null;
    common.push('document');
  }
  if ('attempt' in target) {
    if (!sameAttempt(reply.attempt, target.attempt)) return null;
    common.push('attempt');
  }
  if ('visit' in target) {
    if (reply.visit !== target.visit) return null;
    common.push('visit');
  }
  return common.every(key => Object.hasOwn(reply, key)) ? { reply, common } : null;
}

/** A denial of this exact visit and exchange can only revoke access. An
 * inconsistent payload is still rejected by the strict reply parser. */
export function hasCorrelatedWritingDenial(request: WritingCommandRequest, value: unknown): boolean {
  return correlatedReply(request, value)?.reply.kind === 'unavailable';
}

/** Validate every wire field before returning any application-visible data. */
export function readWritingCommandReply(request: WritingCommandRequest, value: unknown): WritingCommandReply | null {
  const correlated = correlatedReply(request, value);
  if (!correlated) return null;
  const { reply, common } = correlated;
  const target = request.target;
  const action = target.action;
  if (reply.kind === 'unavailable' || reply.kind === 'busy') {
    if ('change' in target) {
      const change = readWritingChange(reply.change);
      if (!exact(reply, [...common, 'change']) || !change || !sameWritingChange(change, target.change)) return null;
    } else if (!exact(reply, common)) return null;
    return { action, kind: reply.kind };
  }
  switch (action) {
    case 'document':
      return reply.kind === 'available' && exact(reply, [...common, 'document']) &&
        isWritingId(reply.document) && reply.document !== request.requestId
        ? { action, kind: 'available', document: reply.document } : null;
    case 'open':
    case 'set_up':
    case 'finish_save': {
      if (reply.kind === 'not_set_up' || reply.kind === 'interrupted') {
        return action === 'open' && exact(reply, common) ? { action, kind: reply.kind } : null;
      }
      if (reply.kind === 'refused') return exact(reply, common) ? { action, kind: 'refused' } : null;
      if (reply.kind !== 'available' || !exact(reply, [...common, 'visit', 'applicantLabel', 'snapshot']) ||
        !isWritingId(reply.visit) || [target.document, target.attempt.id, request.requestId].includes(reply.visit) ||
        !validApplicantLabel(reply.applicantLabel)) return null;
      const snapshot = readSnapshot(reply.snapshot);
      return snapshot ? { action, kind: 'available', visit: reply.visit, applicantLabel: reply.applicantLabel, snapshot } : null;
    }
    case 'current': {
      if (reply.kind !== 'available' || !exact(reply, [...common, 'snapshot'])) return null;
      const snapshot = readSnapshot(reply.snapshot);
      return snapshot ? { action, kind: 'available', snapshot } : null;
    }
    case 'source': {
      if (reply.kind !== 'available' || !exact(reply, [...common, 'revision'])) return null;
      const revision = readRevision(reply.revision);
      return revision?.id === target.revision ? { action, kind: 'available', revision } : null;
    }
    case 'commit':
    case 'check': {
      if (reply.kind === 'settled') {
        if (!exact(reply, [...common, 'receipt', 'snapshot'])) return null;
        const snapshot = readSnapshot(reply.snapshot);
        const receipt = snapshot && readReceipt(reply.receipt, target.change, snapshot);
        return snapshot && receipt ? { action, kind: 'settled', receipt, snapshot } : null;
      }
      if (reply.kind !== 'unconfirmed' && reply.kind !== 'conflict' && (reply.kind !== 'not_found' || action !== 'check')) return null;
      if (!exact(reply, [...common, 'change'])) return null;
      const change = readWritingChange(reply.change);
      return change && sameWritingChange(change, target.change) ? { action, kind: reply.kind, change } : null;
    }
    case 'retire_attempt':
    case 'retire_visit':
      return reply.kind === 'retired' && exact(reply, common) ? { action, kind: 'retired' } : null;
  }
}
