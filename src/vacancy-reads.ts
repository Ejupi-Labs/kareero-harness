import { invoke } from '@tauri-apps/api/core';
import { isGoalId, waitForNativeResponse } from './local-goals';

export type SwissLocation = 'physical_ch' | 'remote_ch_eligible' | 'multi_country_ch';
export interface VacancyBrief { terms: string; canton: string | null; location: SwissLocation | null; internshipOnly: boolean }
export type ReadRequest =
  | ({ operation: 'search'; goalId: string } & VacancyBrief)
  | { operation: 'next_page' | 'retry'; goalId: string; fromReadId: string }
  | { operation: 'detail'; goalId: string; fromReadId: string; listingId: string };

export interface ReviewField { name: string; value: string }
export interface VacancyReview {
  goalId: string; reviewId: string; provider: 'Panta';
  operation: 'search' | 'next_page' | 'detail'; retry: boolean; fields: ReviewField[];
}
export interface Posting {
  postingId: string | null; sourceId: string | null;
  openKey: string | null;
  sourceName: string | null; sourceKind: string | null;
  sourceUrl: string | null; linkStatus: 'https' | 'missing' | 'unusable';
  availability: 'open' | 'uncertain' | 'closed' | 'unknown'; freshness: string | null;
  observedOpenAt: string | null; verifiedOpenAt: string | null; lastSeenAt: string | null; publishedAt: string | null;
}
export interface Vacancy {
  countries: { countryCode: string | null; eligibilityType: string | null; evidence: string | null; updatedAt: string | null }[];
  jobUrl: string | null; jobOpenKey: string | null;
  listingId: string; title: string; employer: string | null; locationClass: string; locationText: string | null;
  employmentType: string | null; activeInIndex: boolean | null; sources: Posting[];
  matchedLocation: { canton: string; basis: string; locationText: string | null; sourceId: string | null; sourceJobId: string | null; sourceUrl: string | null } | null;
}
export interface VacancyResult {
  goalId: string; readId: string; status: 'matches' | 'empty' | 'filtered_out' | 'partial' | 'detail' | 'failed';
  receivedAt: string; leads: Vacancy[]; hasMore: boolean; canReadNext: boolean; canReadDetail: boolean;
  canRetry: boolean; errorCode: string | null; retryAfterMs: number | null;
  loaded: number | null; excluded: number | null; unresolved: number | null; duplicates: number | null;
  localUpdate: 'updated' | 'not_kept' | 'unconfirmed' | null;
  snapshotAt: string | null; interpretedTerms: string[]; queryChanged: boolean;
  providerDiagnostic?: ProviderDiagnostic;
  unresolvedLeads?: UnresolvedLead[];
}
export type UnresolvedReason = 'source_status' | 'workplace' | 'region' | 'engagement';
export interface UnresolvedLead { lead: Vacancy; reasons: UnresolvedReason[] }
export interface PendingSource { id: string; goalId: string; readId: string; operationId: string; lead: Vacancy; reasons: UnresolvedReason[]; observedAt: string }
export interface ProviderDiagnostic {
  bodyState: 'parsed' | 'missing' | 'malformed' | 'not_json' | 'too_large' | 'timed_out' | 'unavailable';
  code: 'invalid_request' | 'other' | 'missing';
  parameter: 'limit' | 'unknown';
}
export interface SavedVacancy {
  goalId: string; vacancyId: string; provider: 'Panta'; lead: Vacancy;
  observedAt: string; lastCheckedAt: string; state: 'observed' | 'changed' | 'inactive' | 'unavailable';
  previousObservation: { lead: Vacancy; observedAt: string } | null; lastCheckErrorCode: string | null;
}
export type SourceObservation =
  | { kind: 'read'; readId: string; listingId: string }
  | { kind: 'saved'; vacancyId: string }
  | { kind: 'pending'; pendingId: string };

type NativeInvoke = (command: string, args: Record<string, unknown>) => Promise<unknown>;
type ObjectValue = Record<string, unknown>;
const object = (v: unknown): v is ObjectValue => !!v && typeof v === 'object' && !Array.isArray(v);
const text = (v: unknown, limit = 4096): v is string => typeof v === 'string' && v.length > 0 && v.length <= limit && !/[\u0000-\u001f\u007f]/u.test(v);
const nullableText = (v: unknown) => v === null || text(v);
function timestamp(value: unknown): value is string {
  if (typeof value !== 'string' || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,9})?(?:Z|[+-]\d\d:\d\d)$/u.test(value)
      || !Number.isFinite(Date.parse(value))) return false;
  const wall = value.slice(0, 19);
  return new Date(wall + 'Z').toISOString().slice(0, 19) === wall;
}

// A native observation can follow another within the same JavaScript millisecond.
function earlierThan(left: string, right: string) {
  const difference = Date.parse(left) - Date.parse(right);
  if (difference) return difference < 0;
  const fraction = (value: string) => (/\.(\d+)/u.exec(value)?.[1] ?? '').padEnd(9, '0');
  return fraction(left) < fraction(right);
}
const maybeTime = (v: unknown) => v === null || timestamp(v);
const count = (v: unknown): v is number => typeof v === 'number' && Number.isSafeInteger(v) && v >= 0;
const oneOf = (v: unknown, choices: string[]) => typeof v === 'string' && choices.includes(v);

function validPosting(v: unknown): v is Posting {
  return object(v) && nullableText(v.sourceName) && nullableText(v.sourceKind) && nullableText(v.sourceUrl)
    && nullableText(v.postingId) && nullableText(v.sourceId) && nullableText(v.openKey)
    && oneOf(v.linkStatus, ['https', 'missing', 'unusable']) && oneOf(v.availability, ['open', 'uncertain', 'closed', 'unknown'])
    && nullableText(v.freshness) && [v.observedOpenAt, v.verifiedOpenAt, v.lastSeenAt, v.publishedAt].every(maybeTime);
}
function validVacancy(v: unknown): v is Vacancy {
  if (!object(v) || !text(v.listingId, 512) || !text(v.title) || !nullableText(v.employer)
    || !nullableText(v.jobUrl) || !nullableText(v.jobOpenKey) || !Array.isArray(v.countries)
    || !v.countries.every(c => object(c) && [c.countryCode,c.eligibilityType,c.evidence].every(nullableText) && maybeTime(c.updatedAt))
    || !oneOf(v.locationClass, ['physical_ch', 'remote_ch_eligible', 'multi_country_ch', 'ambiguous', 'not_ch', 'unknown'])
    || !nullableText(v.locationText) || !nullableText(v.employmentType) || !(v.activeInIndex === null || typeof v.activeInIndex === 'boolean')
    || !Array.isArray(v.sources) || !v.sources.every(validPosting)) return false;
  const m = v.matchedLocation;
  return m === null || object(m) && text(m.canton) && text(m.basis)
    && [m.locationText, m.sourceId, m.sourceJobId, m.sourceUrl].every(nullableText);
}
function validSaved(v: unknown, goalId: string): v is SavedVacancy {
  if (!object(v) || v.goalId !== goalId || !text(v.vacancyId, 512) || v.provider !== 'Panta' || Object.hasOwn(v, 'officialSource')
    || !validVacancy(v.lead) || !timestamp(v.observedAt) || !timestamp(v.lastCheckedAt)) return false;
  const prior = v.previousObservation;
  if (prior !== null && (!object(prior) || !timestamp(prior.observedAt) || !earlierThan(prior.observedAt, v.observedAt)
    || !validVacancy(prior.lead) || prior.lead.listingId !== v.lead.listingId)) return false;
  if (v.state === 'unavailable') return text(v.lastCheckErrorCode) && earlierThan(v.observedAt, v.lastCheckedAt);
  if (v.lastCheckErrorCode !== null || v.observedAt !== v.lastCheckedAt) return false;
  if (v.lead.activeInIndex === false) return v.state === 'inactive';
  return v.state === 'observed' || (v.state === 'changed' && prior !== null);
}

const digest = (value: unknown): value is string => typeof value === 'string' && /^[0-9a-f]{64}$/u.test(value);

function validOfficialLead(value: unknown, reference: ObjectValue, observedAt: string) {
  if (!object(value) || !digest(value.listingId) || !text(value.title) || !nullableText(value.employer)
    || !nullableText(value.locationText) || value.locationClass !== 'unknown' || value.matchedLocation !== null
    || value.employmentType !== null || value.activeInIndex !== null || value.jobOpenKey !== null
    || !text(value.jobUrl) || !/^https?:\/\//iu.test(value.jobUrl) || !URL.canParse(value.jobUrl)
    || !Array.isArray(value.countries) || value.countries.length !== 0
    || !Array.isArray(value.sources) || value.sources.length !== 1) return false;
  const posting = value.sources[0];
  return object(posting) && posting.sourceKind === 'official' && posting.sourceUrl === value.jobUrl
    && posting.sourceName === reference.authority && posting.sourceId === reference.tenant && posting.postingId === reference.postingId
    && posting.linkStatus === 'verified' && posting.openKey === null && posting.availability === 'open'
    && [posting.observedOpenAt, posting.verifiedOpenAt, posting.lastSeenAt].every(time => time === observedAt)
    && [posting.freshness, posting.active, posting.sourceEnabled, posting.publishedAt].every(field => field === null);
}

// Official observations share the native catalogue. Their verified postings never grant Panta actions.
function validOfficial(row: ObjectValue, goalId: string) {
  const reference = row.officialSource;
  if (row.provider !== 'official_campaign' || row.goalId !== goalId || !digest(row.vacancyId)
    || !object(reference) || Object.keys(reference).length !== 7
    || ![reference.authority, reference.tenant, reference.postingId].every(value => text(value) && value.trim())
    || !isGoalId(reference.verificationId) || ![reference.responseSha256, reference.contentSha256, reference.textSha256].every(digest)
    || !timestamp(row.observedAt) || row.lastCheckedAt !== row.observedAt || row.lastCheckErrorCode !== null
    || !object(row.lead) || !validOfficialLead(row.lead, reference, row.observedAt)) return false;
  const prior = row.previousObservation;
  if (row.state === 'observed') return prior === null;
  return row.state === 'changed' && object(prior) && timestamp(prior.observedAt)
    && earlierThan(prior.observedAt, row.observedAt) && object(prior.lead)
    && prior.lead.listingId === row.lead.listingId && validOfficialLead(prior.lead, reference, prior.observedAt);
}

function pantaReferences(value: unknown, goalId: string) {
  if (!object(value) || !Array.isArray(value.vacancies)) throw new VacancyError('invalid_response');
  const seen = new Set<string>();
  const references: SavedVacancy[] = [];
  for (const row of value.vacancies) {
    if (!object(row) || !text(row.vacancyId, 512) || seen.has(row.vacancyId)) throw new VacancyError('invalid_response');
    seen.add(row.vacancyId);
    if (validSaved(row, goalId)) references.push(row);
    else if (!validOfficial(row, goalId)) throw new VacancyError('invalid_response');
  }
  return references;
}

const reasonsValid = (v: unknown): v is UnresolvedReason[] => Array.isArray(v) && v.length > 0 && v.length <= 4
  && v.every(r => oneOf(r, ['source_status','workplace','region','engagement'])) && new Set(v).size === v.length;
function validPending(v: unknown, goalId: string): v is PendingSource {
  return object(v) && v.goalId === goalId && typeof v.id === 'string' && /^[a-f0-9]{64}$/u.test(v.id)
    && text(v.readId, 512) && typeof v.operationId === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(v.operationId)
    && validVacancy(v.lead) && timestamp(v.observedAt) && reasonsValid(v.reasons);
}

export function sameFields(left: ReviewField[], right: ReviewField[]): boolean {
  return left.length === right.length && left.every(f => right.some(g => g.name === f.name && g.value === f.value));
}
export function briefFields(brief: VacancyBrief): ReviewField[] {
  const values = [{ name: 'q', value: brief.terms }, { name: 'limit', value: '5' }];
  if (brief.canton) values.push({ name: 'region', value: brief.canton });
  if (brief.internshipOnly) values.push({ name: 'engagement', value: 'internship' });
  return values;
}
function validReview(v: unknown, request: ReadRequest): v is VacancyReview {
  if (!object(v) || v.goalId !== request.goalId || !text(v.reviewId, 512) || v.provider !== 'Panta'
    || !oneOf(v.operation, ['search','next_page','detail']) || v.retry !== (request.operation === 'retry')
    || (request.operation !== 'retry' && request.operation !== v.operation) || !Array.isArray(v.fields) || !v.fields.length || v.fields.length > 6) return false;
  if (!v.fields.every((f: unknown) => object(f) && text(f.name, 32) && text(f.value, 1024))) return false;
  const fields: ReviewField[] = v.fields;
  if (new Set(fields.map(f => f.name)).size !== fields.length) return false;
  if (request.operation === 'search') return sameFields(fields, briefFields(request));
  if (request.operation === 'detail') return sameFields(fields, [{ name: 'id', value: request.listingId }]);
  return fields.every(f => ['q','limit','region','engagement','offset','id'].includes(f.name));
}
function validResult(v: unknown, goalId: string): v is VacancyResult {
  if (!object(v) || v.goalId !== goalId || !text(v.readId, 512) || !timestamp(v.receivedAt)
    || !oneOf(v.status,['matches','empty','filtered_out','partial','detail','failed'])
    || !Array.isArray(v.leads) || v.leads.length > 5 || !v.leads.every(validVacancy)
    || ![v.hasMore,v.canReadNext,v.canReadDetail,v.canRetry,v.queryChanged].every(b => typeof b === 'boolean')
    || ![v.loaded,v.excluded,v.unresolved,v.duplicates].every(n => n === null || count(n)) || !nullableText(v.errorCode)
    || !(v.localUpdate === null || oneOf(v.localUpdate,['updated','not_kept','unconfirmed']))
    || !(v.retryAfterMs === null || count(v.retryAfterMs) && v.retryAfterMs <= 8_640_000_000_000_000)
    || !maybeTime(v.snapshotAt) || !Array.isArray(v.interpretedTerms) || !v.interpretedTerms.every(t => text(t,200))) return false;
  if (v.unresolvedLeads !== undefined) {
    if (!Array.isArray(v.unresolvedLeads) || v.unresolvedLeads.length > 5
      || !v.unresolvedLeads.every((row: unknown) => object(row) && validVacancy(row.lead) && reasonsValid(row.reasons))) return false;
    const ids = [...v.leads, ...v.unresolvedLeads.map((row: UnresolvedLead) => row.lead)].map((row: Vacancy) => row.listingId);
    if (new Set(ids).size !== ids.length || (v.unresolvedLeads.length > 0
      && (v.status !== 'partial' || !count(v.unresolved) || v.unresolved < v.unresolvedLeads.length))) return false;
  }
  if (v.providerDiagnostic !== undefined && (!validDiagnostic(v.providerDiagnostic) || v.status !== 'failed' || v.errorCode !== 'invalid_brief')) return false;
  if (v.status === 'empty') return !v.hasMore && v.leads.length === 0 && v.loaded === 0 && v.unresolved === 0 && v.excluded === 0;
  if (v.status === 'detail') return v.leads.length === 1;
  if (v.status === 'failed') return v.leads.length === 0 && text(v.errorCode);
  if (![v.loaded,v.excluded,v.unresolved,v.duplicates].every(count)) return false;
  if (v.status === 'matches') return v.leads.length > 0;
  return true;
}
function validDiagnostic(v: unknown): v is ProviderDiagnostic {
  if (!object(v) || Object.keys(v).sort().join(',') !== 'bodyState,code,parameter'
    || !oneOf(v.bodyState, ['parsed','missing','malformed','not_json','too_large','timed_out','unavailable'])
    || !oneOf(v.code, ['invalid_request','other','missing']) || !oneOf(v.parameter, ['limit','unknown'])) return false;
  if (v.bodyState !== 'parsed') return v.code === 'missing' && v.parameter === 'unknown';
  return v.parameter !== 'limit' || v.code === 'invalid_request';
}
export class VacancyError extends Error {
  constructor(public readonly code: string, public readonly retryAfterMs: number | null = null) { super(code); }
}
export function createVacancyAdapter(call: NativeInvoke = invoke) {
  async function local<T extends { goalId: string }>(command: string, input: T, timeoutMs = 10_000) {
    if (!isGoalId(input.goalId)) throw new VacancyError('validation');
    try { return await waitForNativeResponse(call(command, { input }), timeoutMs); }
    catch (e) {
      if (object(e) && text(e.code, 64)) throw new VacancyError(e.code, count(e.retryAfterMs) && e.retryAfterMs <= 8_640_000_000_000_000 ? e.retryAfterMs : null);
      throw new VacancyError('store_unavailable');
    }
  }
  return {
    async prepare(request: ReadRequest): Promise<VacancyReview> {
      const v = await local('prepare_vacancy_read', request);
      if (!validReview(v, request)) {
        if (object(v) && v.goalId === request.goalId && text(v.reviewId, 512)) {
          await local('dismiss_vacancy_read', { goalId: request.goalId, reviewId: v.reviewId }).catch(() => {});
        }
        throw new VacancyError('invalid_response');
      }
      return v;
    },
    async confirm(review: VacancyReview): Promise<VacancyResult> {
      const input = { goalId: review.goalId, reviewId: review.reviewId };
      const v = await local('confirm_vacancy_read', input, 20_000);
      if (!validResult(v, input.goalId) || v.readId !== input.reviewId) throw new VacancyError('invalid_response');
      if (v.status !== 'failed' && ((v.status === 'detail') !== (review.operation === 'detail')
        || (v.status === 'detail' && v.leads[0].listingId !== review.fields.find(f => f.name === 'id')?.value))) {
        throw new VacancyError('invalid_response');
      }
      return v;
    },
    async dismiss(review: VacancyReview): Promise<void> {
      await local('dismiss_vacancy_read', { goalId: review.goalId, reviewId: review.reviewId });
    },
    async keep(goalId: string, readId: string, listingId: string): Promise<SavedVacancy> {
      const v = await local('keep_goal_vacancy', { goalId, readId, listingId });
      if (!validSaved(v, goalId) || v.lead.listingId !== listingId) throw new VacancyError('invalid_response');
      return v;
    },
    async list(goalId: string): Promise<SavedVacancy[]> {
      return pantaReferences(await local('list_goal_vacancies', { goalId }), goalId);
    },
    async get(goalId: string, vacancyId: string): Promise<SavedVacancy | null> {
      const v = await local('get_goal_vacancy', { goalId, vacancyId });
      if (v === null) return null;
      if (!validSaved(v, goalId) || v.vacancyId !== vacancyId) throw new VacancyError('invalid_response');
      return v;
    },
    async keepPending(goalId: string, readId: string, listingId: string, operationId: string): Promise<PendingSource> {
      const v = await local('keep_pending_vacancy_source', { goalId, readId, listingId, operationId });
      if (!validPending(v, goalId) || v.operationId !== operationId || v.readId !== readId || v.lead.listingId !== listingId) throw new VacancyError('invalid_response');
      return v;
    },
    async listPending(goalId: string): Promise<PendingSource[]> {
      const v = await local('list_pending_vacancy_sources', { goalId });
      if (!Array.isArray(v) || v.length > 1000 || !v.every(row => validPending(row, goalId))) throw new VacancyError('invalid_response');
      return v;
    },
    async removePending(goalId: string, pendingId: string): Promise<void> {
      const v = await local('remove_pending_vacancy_source', { goalId, pendingId });
      if (v !== true) throw new VacancyError('source_unavailable');
    },
    async openSource(goalId: string, observation: SourceObservation, sourceKey: string): Promise<void> {
      if (!text(sourceKey, 512)) throw new VacancyError('source_unavailable');
      const answer = await local('open_vacancy_source', { goalId, observation, sourceKey });
      if (answer !== true) throw new VacancyError('open_unavailable');
    },
  };
}
export type VacancyAdapter = ReturnType<typeof createVacancyAdapter>;
