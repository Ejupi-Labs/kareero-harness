import { invoke } from '@tauri-apps/api/core';
import { isGoalId, waitForNativeResponse } from './local-goals';
import { isManualListing, sameManualObservation, type ManualListing } from './local-manual-listings';
import type { Posting } from './vacancy-reads';
import { validBrowserListing, browserAssessmentId, type BrowserListing } from './browser-listings';

export interface AssessmentScope {
  goalId: string;
  vacancyId: string;
}
export interface Selection extends AssessmentScope {
  postingIndex: number | null;
  revision: string;
}
export interface EvidenceSource extends AssessmentScope {
  goalTitle: string;
  listingId: string;
  listingTitle: string;
  provider: string;
  postingIndex: number | null;
  source: Posting | null;
  observedAt: string;
  lastCheckedAt: string | null;
  browserObservation?: BrowserListing;
  manualObservation?: ManualListing;
  referenceState: string;
  advertisedType: string | null;
}
export interface ManualEvidenceExpectation {
  listing: ManualListing;
  goalTitle?: string;
}
export function matchesManualEvidence(source: EvidenceSource, expected?: ManualEvidenceExpectation): boolean {
  if (!expected) return true;
  return !!source.manualObservation && source.manualObservation.goalId === expected.listing.goalId &&
    sameManualObservation(source.manualObservation, expected.listing) &&
    (expected.goalTitle === undefined || source.goalTitle === expected.goalTitle);
}
export interface PostingChoice {
  selection: Selection;
  source: EvidenceSource;
}
export interface PayUnits {
  currency: string;
  period: string;
  basis: string;
}
type PlacementEvidence = { kind: 'unknown' | 'advertised' } | { kind: 'quote'; quote: string; value: string };
export interface Criteria {
  placement: { wanted: string; evidence: PlacementEvidence } | null;
  pay: {
    minimum: string;
    units: PayUnits;
    evidence: { quote: string; low: string; high: string; units: PayUnits; exactBase: boolean } | null;
  } | null;
  office: {
    maximum: number;
    evidence: { quote: string; low: number | null; high: number | null; mandatoryWeekly: boolean } | null;
  } | null;
}
export interface AssessmentDraft {
  selection: Selection;
  criteria: Criteria;
}
export interface SaveAssessment {
  operationId: string;
  draft: AssessmentDraft;
  interpretedAt: string;
}
export interface Finding {
  criterion: string;
  expected: string;
  observed: string | null;
  origin: string;
  quote: string | null;
  outcome: 'match' | 'gap' | 'unknown';
  reason: string;
  followUp: string | null;
}
export interface Preview {
  source: EvidenceSource;
  findings: Finding[];
  interpretedAt: string;
}
export interface Assessment {
  request: SaveAssessment;
  preview: Preview;
  savedAt: string;
}

type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
const obj = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);
const time = (v: unknown): v is string =>
  typeof v === 'string' && Number.isFinite(Date.parse(v)) && v.includes('T');
const scopeMatch = (v: unknown, scope: AssessmentScope) =>
  obj(v) && v.goalId === scope.goalId && v.vacancyId === scope.vacancyId;
const nullableText = (v: unknown) => v === null || typeof v === 'string';
function validSelection(v: unknown, scope: AssessmentScope): v is Selection {
  return (
    obj(v) &&
    scopeMatch(v, scope) &&
    (v.postingIndex === null ||
      (typeof v.postingIndex === 'number' && Number.isSafeInteger(v.postingIndex) && v.postingIndex >= 0)) &&
    typeof v.revision === 'string' &&
    /^[a-f0-9]{64}$/u.test(v.revision)
  );
}
function source(v: unknown, scope: AssessmentScope): v is EvidenceSource {
  if (!obj(v) || !scopeMatch(v, scope) || typeof v.goalTitle !== 'string' ||
      typeof v.listingTitle !== 'string' || typeof v.listingId !== 'string') return false;
  if (v.provider === 'Manual') {
    const keys = ['goalId', 'vacancyId', 'goalTitle', 'listingTitle', 'listingId', 'provider',
      'postingIndex', 'source', 'observedAt', 'lastCheckedAt', 'referenceState', 'advertisedType', 'manualObservation'];
    return Object.keys(v).length === keys.length && keys.every(key => Object.hasOwn(v, key)) &&
      isGoalId(scope.goalId) && isManualListing(v.manualObservation) &&
      v.manualObservation.goalId === scope.goalId &&
      scope.vacancyId === 'manual:' + v.manualObservation.listingId &&
      v.listingId === v.manualObservation.listingId && v.listingTitle === v.manualObservation.title &&
      v.observedAt === v.manualObservation.enteredAt && v.goalTitle.trim().length > 0 &&
      v.referenceState === 'entered' && v.source === null && v.postingIndex === null &&
      v.lastCheckedAt === null && v.advertisedType === null;
  }
  if (scope.vacancyId.startsWith('manual:') || Object.hasOwn(v, 'manualObservation')) return false;
  return (
    (v.provider === 'Panta'
      ? v.browserObservation === undefined && time(v.lastCheckedAt)
      : v.provider === 'Browser' &&
        validBrowserListing(v.browserObservation) &&
        browserAssessmentId(v.browserObservation) === scope.vacancyId &&
        v.source === null &&
        v.postingIndex === null &&
        v.advertisedType === null &&
        v.lastCheckedAt === null &&
        v.observedAt === v.browserObservation.payload.observedAt &&
        v.listingId === v.browserObservation.payload.source.listingId &&
        v.listingTitle === v.browserObservation.payload.title &&
        v.referenceState === 'attached') &&
    typeof v.referenceState === 'string' &&
    nullableText(v.advertisedType) &&
    time(v.observedAt) &&
    (v.source === null
      ? v.postingIndex === null
      : obj(v.source) &&
        Number.isInteger(v.postingIndex) &&
        [
          'sourceName',
          'sourceId',
          'postingId',
          'sourceUrl',
          'verifiedOpenAt',
          'observedOpenAt',
          'freshness',
        ].every((k) => nullableText(v.source && (v.source as Record<string, unknown>)[k])) &&
        typeof v.source.availability === 'string')
  );
}
function validPreview(v: unknown, scope: AssessmentScope): v is Preview {
  if (!obj(v) || !source(v.source, scope)) return false;
  const manual = v.source.manualObservation;
  return (
    time(v.interpretedAt) &&
    Array.isArray(v.findings) &&
    v.findings.length >= 1 &&
    v.findings.length <= 3 &&
    v.findings.every(
      (f) =>
        obj(f) &&
        ['criterion', 'expected', 'origin', 'reason'].every((k) => typeof f[k] === 'string') &&
        (f.outcome === 'match' || f.outcome === 'gap' || f.outcome === 'unknown') &&
        [f.observed, f.quote, f.followUp].every(nullableText) &&
        (!manual || f.quote === null ||
          (typeof f.quote === 'string' && f.quote.length > 0 && !!manual.excerpt?.includes(f.quote))),
    )
  );
}
function result(v: unknown, scope: AssessmentScope): v is Assessment {
  return (
    obj(v) &&
    obj(v.request) &&
    typeof v.request.operationId === 'string' &&
    obj(v.request.draft) &&
    validSelection(v.request.draft.selection, scope) &&
    obj(v.request.draft.criteria) &&
    validPreview(v.preview, scope) &&
    v.preview.source.postingIndex === v.request.draft.selection.postingIndex &&
    v.request.interpretedAt === v.preview.interpretedAt &&
    time(v.savedAt)
  );
}
export function exactEvidence(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((v, i) => exactEvidence(v, b[i]));
  return (
    obj(a) &&
    obj(b) &&
    Object.keys(a).length === Object.keys(b).length &&
    Object.keys(a).every((k) => Object.hasOwn(b, k) && exactEvidence(a[k], b[k]))
  );
}
export class AssessmentError extends Error {}
export function createAssessmentAdapter(call: Call = invoke, expected?: ManualEvidenceExpectation) {
  // A read that never answers must end in a view with a way on. A write is awaited.
  async function send(command: string, input: object, limit?: number) {
    try {
      const reply = call(command, { input });
      return await (limit ? waitForNativeResponse(reply, limit) : reply);
    } catch (e) {
      throw new AssessmentError(obj(e) && typeof e.code === 'string' ? e.code : 'unknown_response');
    }
  }
  function verify(value: unknown, request: SaveAssessment) {
    if (!result(value, request.draft.selection) || !matchesManualEvidence(value.preview.source, expected) || !exactEvidence(value.request, request))
      throw new AssessmentError('unknown_response');
    return value;
  }
  return {
    async choices(scope: AssessmentScope): Promise<PostingChoice[]> {
      const v = await send('list_assessment_postings', scope, 10_000);
      if (
        !Array.isArray(v) ||
        !v.length ||
        !v.every(
          (c) =>
            obj(c) &&
            validSelection(c.selection, scope) &&
            source(c.source, scope) && matchesManualEvidence(c.source, expected) &&
            c.source.postingIndex === c.selection.postingIndex,
        )
      )
        throw new AssessmentError('invalid_response');
      return v;
    },
    async preview(draft: AssessmentDraft, original: EvidenceSource): Promise<Preview> {
      const v = await send('preview_vacancy_assessment', draft);
      if (!validPreview(v, draft.selection) || !matchesManualEvidence(v.source, expected) || !exactEvidence(v.source, original))
        throw new AssessmentError('stale_evidence');
      return v;
    },
    async save(request: SaveAssessment): Promise<Assessment> {
      return verify(await send('save_vacancy_assessment', request), request);
    },
    async check(request: SaveAssessment): Promise<Assessment | null> {
      const v = await send('check_vacancy_assessment', request, 10_000);
      return v === null ? null : verify(v, request);
    },
    async history(scope: AssessmentScope): Promise<Assessment[]> {
      const rows = await send('list_vacancy_assessments', scope, 10_000);
      if (!Array.isArray(rows) || !rows.every((row) => result(row, scope) && matchesManualEvidence(row.preview.source, expected)))
        throw new AssessmentError('invalid_response');
      return rows;
    },
  };
}
export type AssessmentAdapter = ReturnType<typeof createAssessmentAdapter>;

export { validSelection, source as validEvidenceSource };
