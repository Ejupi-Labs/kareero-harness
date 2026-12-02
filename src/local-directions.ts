import { invoke } from '@tauri-apps/api/core';
import { isGoalId, waitForNativeResponse } from './local-goals';
import { parseFact, type Fact } from './local-profile-facts';

export type Choice = 'first' | 'second' | 'deferred';
export interface DirectionExample {
  direction: string;
  example: string;
  source: string;
  excerpt: string;
  transfer: string | null;
  openQuestion: string;
}
export interface DirectionEvidence {
  factId: string;
  factRevision: string;
  options: [DirectionExample, DirectionExample];
}
export interface DecisionRequest {
  comparisonId: string;
  operationId: string;
  previousRevision: string | null;
  evidence: DirectionEvidence | null;
  choice: Choice;
}
export interface Comparison {
  comparisonId: string;
  revision: string;
  fact: Fact;
  options: [DirectionExample, DirectionExample];
  choice: Choice;
  decidedAt: string;
}
export interface DecisionReceipt {
  request: DecisionRequest;
  decidedAt: string;
  current: Comparison;
}
const record = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value);
const timestamp = (value: unknown): value is string =>
  typeof value === 'string' && /^\d{4}-\d{2}-\d{2}T/.test(value) && Number.isFinite(Date.parse(value));
const isChoice = (value: unknown): value is Choice =>
  value === 'first' || value === 'second' || value === 'deferred';
function example(value: unknown): value is DirectionExample {
  return (
    record(value) &&
    ['direction', 'example', 'source', 'excerpt'].every(
      (key) => typeof value[key] === 'string' && !!value[key],
    ) &&
    typeof value.openQuestion === 'string' &&
    (value.transfer === null
      ? value.openQuestion.length > 0
      : typeof value.transfer === 'string' && value.transfer.length > 0)
  );
}
function comparison(value: unknown): value is Comparison {
  return (
    record(value) &&
    isGoalId(value.comparisonId) &&
    isGoalId(value.revision) &&
    !!parseFact(value.fact) &&
    Array.isArray(value.options) &&
    value.options.length === 2 &&
    value.options.every(example) &&
    isChoice(value.choice) &&
    timestamp(value.decidedAt)
  );
}
const pendingPrefix = 'kareero.direction-choice.v1.';
export function pendingDirection(storage: Storage): DecisionRequest | null {
  for (let i = 0; i < storage.length; i++) {
    const key = storage.key(i);
    if (!key?.startsWith(pendingPrefix)) continue;
    const raw = storage.getItem(key);
    if (raw === null) continue;
    if (raw.length > 50000) throw new Error('unavailable');
    const value: unknown = JSON.parse(raw);
    if (
      !record(value) ||
      !isGoalId(value.operationId) ||
      !isGoalId(value.comparisonId) ||
      key !== pendingPrefix + value.operationId ||
      !isChoice(value.choice)
    )
      throw new Error('unavailable');
    if (value.evidence !== null) {
      const e = value.evidence;
      if (
        value.operationId !== value.comparisonId ||
        value.previousRevision !== null ||
        !record(e) ||
        !isGoalId(e.factId) ||
        !isGoalId(e.factRevision) ||
        !Array.isArray(e.options) ||
        e.options.length !== 2 ||
        !e.options.every(example)
      )
        throw new Error('unavailable');
    } else if (!isGoalId(value.previousRevision) || value.operationId === value.comparisonId) {
      throw new Error('unavailable');
    }
    return value as unknown as DecisionRequest;
  }
  return null;
}
export function retainDirection(storage: Storage, request: DecisionRequest): DecisionRequest {
  const prior = pendingDirection(storage);
  if (prior) return prior;
  const key = pendingPrefix + request.operationId;
  const raw = JSON.stringify(request);
  storage.setItem(key, raw);
  if (storage.getItem(key) !== raw) throw new Error('unavailable');
  return request;
}
export function clearDirection(storage: Storage | null, request: DecisionRequest) {
  if (!storage) return;
  const key = pendingPrefix + request.operationId;
  try {
    if (storage.getItem(key) === JSON.stringify(request)) storage.removeItem(key);
  } catch {
    // A verified choice remains in SQLite. A retained request can be checked again after reopen.
  }
}
function equalOption(left: unknown, right: DirectionExample): boolean {
  return (
    example(left) && (Object.keys(right) as (keyof DirectionExample)[]).every((k) => left[k] === right[k])
  );
}
function evidenceMatches(left: unknown, right: DirectionEvidence | null): boolean {
  if (!right) return left === null;
  return (
    record(left) &&
    left.factId === right.factId &&
    left.factRevision === right.factRevision &&
    Array.isArray(left.options) &&
    left.options.length === 2 &&
    left.options.every((v, i) => equalOption(v, right.options[i]))
  );
}
function receipt(value: unknown, request: DecisionRequest): DecisionReceipt {
  if (
    !record(value) ||
    !record(value.request) ||
    value.request.comparisonId !== request.comparisonId ||
    value.request.operationId !== request.operationId ||
    value.request.choice !== request.choice ||
    value.request.previousRevision !== request.previousRevision ||
    !evidenceMatches(value.request.evidence, request.evidence) ||
    !timestamp(value.decidedAt) ||
    !comparison(value.current) ||
    value.current.comparisonId !== request.comparisonId ||
    (value.current.revision === request.operationId && value.current.choice !== request.choice)
  )
    throw new Error('unavailable');
  if (
    request.evidence &&
    (value.current.fact.id !== request.evidence.factId ||
      value.current.fact.revision !== request.evidence.factRevision ||
      value.current.options.some((option, i) => !equalOption(option, request.evidence!.options[i])))
  )
    throw new Error('unavailable');
  return { request, decidedAt: value.decidedAt, current: value.current };
}
export function createDirectionAdapter(
  call: (command: string, args?: Record<string, unknown>) => Promise<unknown> = invoke,
  timeout = 10000,
) {
  function send(command: string, request?: DecisionRequest) {
    return waitForNativeResponse(call(command, request ? { input: request } : undefined), timeout);
  }
  return {
    async list(): Promise<Comparison[]> {
      const result = await send('list_direction_comparisons');
      if (
        !Array.isArray(result) ||
        !result.every(comparison) ||
        new Set(result.map((x) => x.comparisonId)).size !== result.length
      )
        throw new Error('unavailable');
      return result;
    },
    async save(request: DecisionRequest) {
      return receipt(await send('save_direction_choice', request), request);
    },
    async check(request: DecisionRequest) {
      const result = await send('check_direction_choice', request);
      return result === null ? null : receipt(result, request);
    },
  };
}
export type DirectionAdapter = ReturnType<typeof createDirectionAdapter>;
