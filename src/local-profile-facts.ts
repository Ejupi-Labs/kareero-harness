import { invoke } from '@tauri-apps/api/core';
import { isGoalId } from './local-goals';

export type FactKind = 'project' | 'employment';
export type FactField = 'kind' | 'contribution' | 'source';
export type IntentField = FactField | 'requestId' | 'factId' | 'expectedRevision';
export interface Fact { id: string; kind: FactKind; contribution: string; source: string; revision: string; confirmedAt: string }
export interface ConfirmationIntent { requestId: string; factId: string | null; expectedRevision: string | null; kind: FactKind; contribution: string; source: string }
export interface Receipt { requestId: string; factId: string; baseRevision: string | null; resultRevision: string; confirmedAt: string }
export type Committed = { outcome: 'committed'; receipt: Receipt; currentFact: Fact };
export type CheckResult = Committed | { outcome: 'no_receipt'; baseMatches: boolean; currentFact: Fact | null } | { outcome: 'unavailable' | 'conflict' };
type FailureCode = 'validation' | 'store_unavailable' | 'save_not_written' | 'save_outcome_unknown' | 'request_conflict';
export type ConfirmationResult = Committed | { outcome: 'failure'; code: FailureCode; field?: IntentField; settled: boolean };
export type ReadResult<T> = { ok: true; value: T } | { ok: false };
export type Validation = { ok: true; kind: FactKind; contribution: string; source: string } | { ok: false; field: FactField; message: string };
type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
const whiteEdges = /^\p{White_Space}+|\p{White_Space}+$/gu;
const trim = (s: string) => s.replace(whiteEdges, '');
const object = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const exact = (v: Record<string, unknown>, keys: string[]) => Object.keys(v).length === keys.length && keys.every((key) => Object.hasOwn(v, key));
function scalar(s: string): boolean {
  for (let i = 0; i < s.length; i++) {
    const n = s.charCodeAt(i);
    if (n >= 0xd800 && n <= 0xdbff) { const next = s.charCodeAt(++i); if (!(next >= 0xdc00 && next <= 0xdfff)) return false; }
    else if (n >= 0xdc00 && n <= 0xdfff) return false;
  }
  return true;
}
export function validateFact(kind: unknown, rawContribution: string, rawSource: string): Validation {
  if (kind !== 'project' && kind !== 'employment') return { ok: false, field: 'kind', message: 'Choose Project or Employment.' };
  const contribution = trim(rawContribution.replace(/\r\n?/g, '\n'));
  const source = trim(rawSource);
  if (!scalar(contribution) || contribution.includes('\0')) return { ok: false, field: 'contribution', message: 'Use valid text without null characters.' };
  if (!contribution) return { ok: false, field: 'contribution', message: 'Enter what you did.' };
  if ([...contribution].length > 2000) return { ok: false, field: 'contribution', message: 'Use 2,000 characters or fewer.' };
  if (!scalar(source) || /[\0\r\n\u0085\u2028\u2029]/u.test(source)) return { ok: false, field: 'source', message: 'Use a single line of valid text for the source.' };
  if (!source) return { ok: false, field: 'source', message: 'Enter a source reference.' };
  if ([...source].length > 200) return { ok: false, field: 'source', message: 'Use 200 characters or fewer for the source.' };
  return { ok: true, kind, contribution, source };
}
function timestamp(v: unknown): v is string {
  if (typeof v !== 'string' || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/.test(v)) return false;
  const d = new Date(v); return Number.isFinite(d.valueOf()) && d.toISOString() === v;
}
export function parseFact(v: unknown): Fact | null {
  if (!object(v) || !exact(v, ['id','kind','contribution','source','revision','confirmedAt']) || !isGoalId(v.id) || !isGoalId(v.revision) || !timestamp(v.confirmedAt) || typeof v.contribution !== 'string' || typeof v.source !== 'string') return null;
  const check = validateFact(v.kind, v.contribution, v.source);
  if (!check.ok || check.contribution !== v.contribution || check.source !== v.source) return null;
  return v as unknown as Fact;
}
export function validIntent(v: ConfirmationIntent): boolean {
  if (!isGoalId(v.requestId) || !((v.factId === null && v.expectedRevision === null) || (isGoalId(v.factId) && isGoalId(v.expectedRevision)))) return false;
  const check = validateFact(v.kind, v.contribution, v.source);
  return check.ok && check.contribution === v.contribution && check.source === v.source;
}
function committed(value: unknown, input: ConfirmationIntent): Committed | null {
  if (!object(value) || !exact(value,['outcome','receipt','currentFact']) || value.outcome !== 'committed' || !object(value.receipt)) return null;
  const receipt = value.receipt;
  if (!exact(receipt,['requestId','factId','baseRevision','resultRevision','confirmedAt']) || receipt.requestId !== input.requestId || receipt.factId !== (input.factId ?? input.requestId) || receipt.baseRevision !== input.expectedRevision || receipt.resultRevision !== input.requestId || !timestamp(receipt.confirmedAt)) return null;
  const currentFact = parseFact(value.currentFact);
  if (!currentFact || currentFact.id !== receipt.factId) return null;
  if (currentFact.revision === input.requestId && (currentFact.kind !== input.kind || currentFact.contribution !== input.contribution || currentFact.source !== input.source || currentFact.confirmedAt !== receipt.confirmedAt)) return null;
  return { outcome: 'committed', receipt: receipt as unknown as Receipt, currentFact };
}
function failure(error: unknown, input: ConfirmationIntent): ConfirmationResult {
  const unknown: ConfirmationResult = { outcome: 'failure', code: 'save_outcome_unknown', settled: false };
  if (!object(error) || (Object.getPrototypeOf(error) !== Object.prototype && Object.getPrototypeOf(error) !== null) ||
      typeof error.code !== 'string' || !['validation','store_unavailable','save_not_written','save_outcome_unknown','request_conflict'].includes(error.code)) return unknown;
  if (Object.keys(error).some((k) => !['code','field','settledRequestId'].includes(k))) return unknown;
  const fields: IntentField[] = ['requestId','factId','expectedRevision','kind','contribution','source'];
  const hasField = Object.hasOwn(error,'field');
  const hasSettlement = Object.hasOwn(error,'settledRequestId');
  if (error.code === 'validation' ? hasField && !fields.includes(error.field as IntentField) : hasField) return unknown;
  if (hasSettlement && error.settledRequestId !== input.requestId) return unknown;
  // These exact native failures occur before the worker is created. A worker
  // response instead attests settlement with this invocation's request ID.
  const preWorker = !hasSettlement && (error.code === 'validation' || error.code === 'save_not_written');
  return { outcome: 'failure', code: error.code as FailureCode,
    ...(error.code === 'validation' && hasField ? { field: error.field as IntentField } : {}),
    settled: hasSettlement || preWorker };
}
function bounded<T>(promise: Promise<T>, ms: number): Promise<T> {
  return new Promise((resolve, reject) => { const timer = setTimeout(() => reject(new Error('Unavailable')), ms); promise.then(v => { clearTimeout(timer); resolve(v); }, e => { clearTimeout(timer); reject(e); }); });
}
export function createProfileAdapter(call: Invoke = invoke, timeoutMs = 10_000) {
  return {
    async list(): Promise<ReadResult<Fact[]>> {
      try { const r = await bounded(call('list_profile_facts'), timeoutMs); if (!object(r) || !exact(r,['facts']) || !Array.isArray(r.facts)) return { ok:false };
        const facts = r.facts.map(parseFact); if (facts.some(f => !f) || new Set(facts.map(f => f!.id)).size !== facts.length) return { ok:false };
        return { ok:true, value:facts as Fact[] }; } catch { return { ok:false }; }
    },
    async get(factId: string): Promise<ReadResult<Fact | null>> {
      if (!isGoalId(factId)) return { ok:false };
      try { const r = await bounded(call('get_profile_fact',{ input:{ factId } }),timeoutMs); if (!object(r) || !exact(r,['fact'])) return { ok:false };
        if (r.fact === null) return { ok:true,value:null }; const fact=parseFact(r.fact); return fact?.id === factId ? { ok:true,value:fact } : { ok:false }; } catch { return { ok:false }; }
    },
    async confirm(input: ConfirmationIntent): Promise<ConfirmationResult> {
      if (!validIntent(input)) return { outcome:'failure',code:'save_outcome_unknown',settled:false };
      try { const r=await call('confirm_profile_fact',{ input }); return committed(r,input) ?? { outcome:'failure',code:'save_outcome_unknown',settled:false }; } catch (e) { return failure(e,input); }
    },
    async check(input: ConfirmationIntent): Promise<CheckResult> {
      if (!validIntent(input)) return { outcome:'unavailable' };
      try { const r=await bounded(call('check_profile_confirmation',{ input }),timeoutMs); const done=committed(r,input); if (done) return done;
        if (!object(r) || !exact(r,['outcome','baseMatches','currentFact']) || r.outcome !== 'no_receipt' || typeof r.baseMatches !== 'boolean') return { outcome:'unavailable' };
        const fact=r.currentFact === null ? null : parseFact(r.currentFact); if (r.currentFact !== null && !fact) return { outcome:'unavailable' };
        if (fact && fact.id !== (input.factId ?? input.requestId)) return { outcome:'unavailable' };
        const baseMatches = input.factId === null ? fact === null : fact?.revision === input.expectedRevision;
        if (baseMatches !== r.baseMatches) return { outcome:'unavailable' };
        return { outcome:'no_receipt',baseMatches:r.baseMatches,currentFact:fact }; } catch(e) { return object(e) && exact(e,['code']) && e.code === 'request_conflict' ? { outcome:'conflict' } : { outcome:'unavailable' }; }
    },
  };
}
export type ProfileAdapter = ReturnType<typeof createProfileAdapter>;
