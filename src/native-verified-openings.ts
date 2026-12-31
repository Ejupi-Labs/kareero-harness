import { invoke } from '@tauri-apps/api/core';
import { isMatchingPlan } from './campaign-matching';
import type { AssessInput, AssessmentReview, HistoryRow, VerifiedAssessmentHistory, VerifiedAssessmentReceipt, VerifiedPersonalAssessment } from './verified-opening-assessment';
import { parseFact, type Fact } from './local-profile-facts';
import { object } from './campaign-packet-row';
import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';
import type { SavedGoalFeatureEntry } from './retained-search-entry';
import type { ObservationVersion, VerifiedSource } from './verified-opening-observation';
import { VerifiedOpeningEntryUnavailable, type VerifiedOpening, type VerifiedOpeningReader } from './verified-openings';

type Page = Awaited<ReturnType<VerifiedOpeningReader['search']>>;
type Preview = Awaited<ReturnType<VerifiedOpeningReader['preview']>>;
const digest = (v: unknown): v is string => typeof v === 'string' && /^[a-f0-9]{64}$/.test(v);
function reason(value: unknown): value is Page['unavailableSources'][number] {
  return ['newer_verified', 'expired', 'refresh_inconclusive', 'provenance_unavailable', 'employer_unconfirmed',
    'posting_changed', 'posting_closed'].some(item => item === value);
}
function publication(value: unknown): value is ObservationVersion & Record<string, unknown> {
  if (!object(value) || !object(value.identity)) return false;
  const { identity } = value;
  return identity.authority === 'greenhouse' && typeof identity.tenant === 'string' && !!identity.tenant
    && typeof identity.postingId === 'string' && !!identity.postingId && isGoalId(value.verificationId)
    && typeof value.observedAt === 'number' && Number.isSafeInteger(value.observedAt) && value.observedAt > 0
    && Number.isFinite(new Date(value.observedAt * 1000).getTime())
    && typeof value.sourceUrl === 'string' && !!value.sourceUrl && typeof value.apiUrl === 'string' && !!value.apiUrl
    && digest(value.responseSha256) && digest(value.contentSha256) && digest(value.textSha256);
}
function opening(value: unknown): value is VerifiedOpening {
  return publication(value) && digest(value.reference) && typeof value.title === 'string' && !!value.title
    && (value.employer === null || typeof value.employer === 'string')
    && (value.originGoalLabel === null || typeof value.originGoalLabel === 'string');
}
function page(value: unknown): value is Page {
  return object(value) && Array.isArray(value.openings) && value.openings.length <= 20 && value.openings.every(opening)
    && (value.next === null || (object(value.next) && typeof value.next.offset === 'number'
      && Number.isSafeInteger(value.next.offset) && value.next.offset > 0 && value.next.offset % 20 === 0 && digest(value.next.seal)))
    && Array.isArray(value.unavailableSources) && value.unavailableSources.every(reason);
}
function preview(value: unknown): value is Preview {
  if (!object(value)) return false;
  if (value.status === 'held') return reason(value.reason)
    && (value.reason !== 'employer_unconfirmed' || Object.keys(value).every(key => key === 'status' || key === 'reason' || key === 'citation'))
    && (value.citation === undefined || (publication(value.citation) && typeof value.citation.text === 'string'));
  return value.status === 'available' && opening(value.opening) && publication(value.observation)
    && typeof value.observation.title === 'string' && typeof value.observation.text === 'string';
}

function request(value: unknown): value is AssessInput {
  if (!object(value) || !digest(value.reviewDigest) || !object(value.review)) return false;
  const r = value.review;
  return r.version === 1 && isGoalId(r.operationId) && isGoalId(r.contextId) && Number.isSafeInteger(r.contextRevision)
    && typeof r.contextRevision === 'number' && r.contextRevision > 0 && digest(r.reference)
    && Array.isArray(r.completeness) && r.completeness.length <= 24
    && r.completeness.every(c => object(c) && typeof c.criterion === 'string' && Array.isArray(c.selectedFacts)
      && c.selectedFacts.length <= 32 && c.selectedFacts.every(f => object(f) && isGoalId(f.id) && isGoalId(f.revision)));
}
function source(value: unknown): value is VerifiedSource {
  return publication(value) && typeof value.title === 'string' && !!value.title && typeof value.text === 'string' && !!value.text;
}
function historyRow(value: unknown): value is HistoryRow {
  return object(value) && isGoalId(value.goalId) && typeof value.title === 'string' && typeof value.posting === 'string'
    && Number.isSafeInteger(value.observedAt) && request(value.request) && source(value.source);
}
function citation(value: unknown): boolean {
  if (!object(value) || typeof value.quote !== 'string') return false;
  if (value.kind === 'profile') return object(value.fact) && isGoalId(value.fact.id) && isGoalId(value.fact.revision);
  return (value.kind === 'source_text' || value.kind === 'source_field') && isGoalId(value.verificationId) && digest(value.textSha256);
}
function finding(value: unknown): boolean {
  if (!object(value) || typeof value.key !== 'string' || (value.mode !== 'required' && value.mode !== 'preferred')
    || !Array.isArray(value.citations) || !value.citations.every(citation) || !object(value.finding)) return false;
  const f = value.finding;
  return typeof f.criterion === 'string' && typeof f.expected === 'string' && typeof f.reason === 'string'
    && typeof f.origin === 'string' && [f.observed, f.quote, f.followUp].every(v => v === null || typeof v === 'string')
    && ['match', 'unknown', 'gap'].some(v => v === f.outcome);
}
function receipt(value: unknown): value is VerifiedAssessmentReceipt {
  if (!object(value) || !digest(value.digest) || !object(value.decision)) return false;
  const d = value.decision;
  if (d.kind !== 'public_opening_assessment' || d.actor !== 'person' || !isGoalId(d.goalId)
    || !request(d.request) || !source(d.observation) || !object(d.assessment)) return false;
  const a = d.assessment, b = a.binding;
  return isGoalId(a.assessmentId) && object(b) && b.goalId === d.goalId && b.operationId === a.assessmentId
    && b.operationId === d.request.review.operationId && b.contextId === d.request.review.contextId
    && b.contextRevision === d.request.review.contextRevision && isGoalId(b.verificationId) && isMatchingPlan(a.plan)
    && ['eligible', 'needs_review', 'skipped'].some(k => k === a.status) && Array.isArray(a.findings) && a.findings.every(finding)
    && Array.isArray(a.unresolvedCitations) && a.unresolvedCitations.every(citation);
}

function parseConfirmedFacts(value: unknown): Fact[] | null {
  if (!Array.isArray(value)) return null;
  const facts = value.map(parseFact);
  if (facts.some(fact => !fact) || new Set(facts.map(fact => fact!.id)).size !== facts.length) return null;
  return facts as Fact[];
}
function personalReceipt(value: unknown): value is VerifiedAssessmentReceipt {
  if (!receipt(value)) return false;
  const { personal, assessment } = value.decision;
  if (!object(personal) || typeof personal.assessedAt !== 'number' || !Number.isSafeInteger(personal.assessedAt) || personal.assessedAt <= 0
    || !Number.isFinite(new Date(personal.assessedAt * 1000).getTime()) || assessment.plan.semantic) return false;
  const facts = parseConfirmedFacts(personal.facts);
  return !!facts && facts.length === assessment.plan.selectedFacts.length && facts.every((fact, i) =>
    fact.id === assessment.plan.selectedFacts[i].id && fact.revision === assessment.plan.selectedFacts[i].revision);
}

export function nativeVerifiedOpenings(entry: SavedGoalFeatureEntry<'verified_openings'> | undefined,
  call: Invoke = invoke, controlledHistory = false, personal = false): VerifiedOpeningReader | undefined {
  if (!entry) return;
  let retired = false;
  const read = async (action: 'search' | 'preview' | 'history' | 'check' | 'facts' | 'review' | 'retire' | 'assess', request: object,
    personalAction = false) => {
    if (retired) throw new VerifiedOpeningEntryUnavailable();
    let admitted = false;
    try {
      const result = await entry.useCurrent(child => {
        admitted = true;
        return call('goal_campaign_search', { input: { action: personalAction ? 'personal_opening_assessment' : 'current_verified_opening', entry: child, request: { action, ...request } } });
      });
      if (!admitted || retired) throw new VerifiedOpeningEntryUnavailable();
      return result;
    } catch (error) {
      if (error === 'stale_parent' || error instanceof VerifiedOpeningEntryUnavailable || retired) {
        retired = true;
        throw new VerifiedOpeningEntryUnavailable();
      }
      throw error;
    }
  };
  function history(personalAction: boolean): VerifiedAssessmentHistory {
    return {
      async historyPage(continuation) {
        const response = read('history', { continuation }, personalAction);
        const value = await (personalAction ? waitForNativeResponse(response, 15_000) : response);
        if (!object(value) || !Array.isArray(value.rows) || value.rows.length > 20 || !value.rows.every(historyRow)) {
          throw new Error('Saved assessments are unavailable for this entry');
        }
        if (value.next === null) return { rows: value.rows, next: null };
        if (!object(value.next) || !isGoalId(value.next.after) || !digest(value.next.seal) || value.rows.length !== 20
          || value.next.after !== value.rows.at(-1)?.request.review.operationId) throw new Error('Invalid saved assessment continuation');
        return { rows: value.rows, next: { after: value.next.after, seal: value.next.seal } };
      },
      async check(original) {
        const response = read('check', { original }, personalAction);
        const value = await (personalAction ? waitForNativeResponse(response, 30_000) : response);
        if (value === null) return null;
        if (!receipt(value) || (personalAction ? !personalReceipt(value) : value.decision.personal !== undefined)) {
          throw new Error('The saved assessment could not be confirmed');
        }
        return value;
      },
    };
  }
  function confirmedFacts(value: unknown): Fact[] {
    const facts = parseConfirmedFacts(value);
    if (!facts) throw new Error('Invalid confirmed contributions');
    return facts;
  }
  const personalAssessment: VerifiedPersonalAssessment | undefined = personal ? {
    ...history(true),
    async facts(reference) { return confirmedFacts(await read('facts', { reference }, true)); },
    async review(reference, criteria, completeness) {
      const value = await read('review', { reference, criteria, completeness }, true);
      if (!object(value) || !request(value.receipt)) throw new Error('The review could not be confirmed');
      const reviewed = value.receipt as AssessInput & Record<string, unknown>;
      try {
        if (!source(reviewed.observation) || !isMatchingPlan(reviewed.criteria) || reviewed.criteria.semantic) throw new Error('Invalid local review');
        const prepared: AssessmentReview = { review: reviewed.review, reviewDigest: reviewed.reviewDigest,
          criteria: reviewed.criteria, observation: reviewed.observation };
        return { receipt: prepared, facts: confirmedFacts(value.facts) };
      } catch (error) {
        await read('retire', { original: { review: reviewed.review, reviewDigest: reviewed.reviewDigest } }, true).catch(() => undefined);
        throw error;
      }
    },
    async retire(original) {
      if (await read('retire', { original }, true) !== null) throw new Error('The review could not be retired');
    },
    async assess(original) {
      const value = await read('assess', { original }, true);
      if (!personalReceipt(value)) throw new Error('The saved assessment could not be confirmed');
      return value;
    },
  } : undefined;
  return {
    history: personalAssessment ?? (controlledHistory ? history(false) : undefined),
    personalAssessment,
    async search(request) {
      const result = await read('search', request);
      if (!page(result) || (!controlledHistory && result.openings.some(row => row.originGoalLabel !== null))) {
        throw new Error('Verified openings are unavailable for this entry');
      }
      return result;
    },
    async preview(request) {
      const result = await read('preview', request);
      if (!preview(result) || (!controlledHistory && result.status === 'available' && result.opening.originGoalLabel !== null)) {
        throw new Error('The original verified opening is unavailable');
      }
      return result;
    },
  };
}
