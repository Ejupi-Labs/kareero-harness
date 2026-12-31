import { invoke } from '@tauri-apps/api/core';
import { createCampaignRunSettings } from './local-campaign-run-settings';
import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';
import { isMatchingPlan, sameMatching, type MatchingPlan } from './campaign-matching';

export type DiscoveryConnection = { id: string; generation: string; model: string };
export type SearchBudget = { maxWebCalls: number; maxOutputTokens: number };
export type SearchPlan = {
  goalId: string; connectionId: string; connectionGeneration: string; query: string; allowedDomains: string[];
  maxCandidates: number; intervalMinutes: number; maxRuns: number; expiresAt: number; searchBudget: SearchBudget;
  matching?: MatchingPlan;
  sourcePolicy?: 'official_boards_v1';
};
export const campaignStates = {
  active: 'Authorized', paused: 'Paused', revoked: 'Revoked', expired: 'Expired',
  budget_exhausted: 'Run limit reached', uncertain: 'A search of this plan started a short time ago. Try again after 10 minutes.',
};
export const attemptStates = {
  completed: 'Search completed', partial: 'Search incomplete', unavailable: 'Provider unavailable',
  not_sent: 'Not sent: no connection. Check the network, any sign-in page it shows and the device clock; a proxy is not used', rejected: 'Provider rejected the request', invalid_response: 'Search could not be verified',
  uncertain: 'Search outcome unconfirmed',
};
type Lead = { title: string; sourceUrl: string };
type Verification = { sourceUrl: string; status: string };
type Attempt = {
  operationId: string; revision?: number; startedAt: number; status: keyof typeof attemptStates; leads: Lead[]; postings?: Verification[];
};
export type Campaign = {
  campaignId: string; revision: number; plan: Omit<SearchPlan, 'searchBudget'>;
  nextDue: number; used: number; status: keyof typeof campaignStates; attempts: Attempt[];
  pausedAfterLostReplies?: boolean;
  effectiveSearchBudget: SearchBudget;
};
export type DiscoveryStatus = { campaigns: Campaign[]; connections: DiscoveryConnection[] | null };
export type DiscoveryReview = {
  campaignId: string; revision: 0; reviewDigest: string; plan: SearchPlan; effectiveSearchBudget: SearchBudget;
};
export type ReviewRequest = SearchPlan & { version: 1; requestId: string; campaignId: string; expectedRevision: 0 };
export type CandidateScope = { goalId: string; campaignId: string; expectedRevision: number; operationId: string; recordKey?: string };
export type CandidateAction = 'candidate_status' | 'review_candidates' | 'advance_candidates';
type CandidateRow = { title: string; sourceUrl: string; apiUrl: string | null; stage: string; reason: string | null;
  verificationId: string | null; assessmentId: string | null; rank: number | null };
export type CandidateState = CandidateScope & { status: string; authorized: boolean; hasMatching: boolean; reviewDigest: string;
  expiresAt: number; candidates: CandidateRow[]; shortlist: string[]; matching?: MatchingPlan | null };
const candidateStatuses = ['review', 'progressed', 'waiting_for_companion', 'shortlisted', 'blocked', 'exhausted'];
function candidateRow(v: unknown): v is CandidateRow {
  return object(v) && text(v.title, 512) && text(v.sourceUrl, 2048) && (v.apiUrl === null || text(v.apiUrl, 2048))
    && text(v.stage, 100) && (v.reason === null || text(v.reason, 150))
    && (v.verificationId === null || isGoalId(v.verificationId)) && (v.assessmentId === null || isGoalId(v.assessmentId))
    && (v.rank === null || (typeof v.rank === 'number' && Number.isSafeInteger(v.rank)));
}

function object(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}
function integer(value: unknown, min: number, max = Number.MAX_SAFE_INTEGER): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= min && value <= max;
}
function list<T>(value: unknown, max: number, valid: (item: unknown) => item is T): value is T[] {
  return Array.isArray(value) && value.length <= max && value.every(valid);
}
function text(value: unknown, max: number): value is string {
  return typeof value === 'string' && value.length > 0 && value.length <= max && !/[\p{Cc}\p{Cs}]/u.test(value);
}
function budget(value: unknown): value is SearchBudget {
  return object(value) && integer(value.maxWebCalls, 1, 8) && integer(value.maxOutputTokens, 256, 16384);
}
function plan(value: unknown): value is Omit<SearchPlan, 'searchBudget'> {
  return object(value) && isGoalId(value.goalId) && isGoalId(value.connectionId)
    && isGoalId(value.connectionGeneration) && text(value.query, 600)
    && list(value.allowedDomains, 10, (entry): entry is string => text(entry, 253))
    && integer(value.maxCandidates, 1, 20) && integer(value.intervalMinutes, 1, 1440)
    && integer(value.maxRuns, 1, 64) && integer(value.expiresAt, 1, 253402300799)
    && (value.matching === undefined || isMatchingPlan(value.matching))
    && (value.sourcePolicy === undefined || value.sourcePolicy === 'official_boards_v1');
}
function sameBudget(left: SearchBudget, right: SearchBudget) {
  return left.maxWebCalls === right.maxWebCalls && left.maxOutputTokens === right.maxOutputTokens;
}
function lead(value: unknown): value is Lead {
  return object(value) && text(value.title, 512) && text(value.sourceUrl, 2048);
}
function verification(value: unknown): value is Verification {
  return object(value) && text(value.sourceUrl, 2048) && text(value.status, 50);
}
function attemptStatus(value: unknown): value is keyof typeof attemptStates {
  return typeof value === 'string' && Object.hasOwn(attemptStates, value);
}
function attempt(value: unknown): value is Attempt {
  return object(value) && isGoalId(value.operationId) && integer(value.startedAt, 1, 253402300799)
    && (value.revision === undefined || integer(value.revision, 1))
    && attemptStatus(value.status) && list(value.leads, 20, lead)
    && (value.postings === undefined || list(value.postings, 20, verification));
}
function campaign(value: unknown): value is Campaign {
  return object(value) && isGoalId(value.campaignId) && integer(value.revision, 1) && plan(value.plan)
    && integer(value.nextDue, 1, 253402300799) && integer(value.used, 0, value.plan.maxRuns)
    && typeof value.status === 'string' && Object.hasOwn(campaignStates, value.status)
    && budget(value.effectiveSearchBudget) && list(value.attempts, 5, attempt);
}
function connection(value: unknown): value is DiscoveryConnection {
  return object(value) && isGoalId(value.id) && isGoalId(value.generation) && text(value.model, 200);
}

function exact(value: object, ...fields: string[]) {
  return Reflect.ownKeys(value).length === fields.length && fields.every(field => {
    const descriptor = Object.getOwnPropertyDescriptor(value, field);
    return descriptor?.enumerable && 'value' in descriptor;
  });
}
const hash = (value: unknown) => typeof value === 'string' && /^[0-9a-f]{64}$/.test(value);
const bindingFields = ['goalId', 'campaignId', 'expectedRevision', 'operationId', 'recordKey'];

export function recordedScope(scope: CandidateScope) {
  return exact(scope, ...bindingFields) && isGoalId(scope.goalId) && isGoalId(scope.campaignId) &&
    isGoalId(scope.operationId) && integer(scope.expectedRevision, 1) && hash(scope.recordKey);
}

export function recordedReply(reply: unknown, scope: CandidateScope, action: CandidateAction, digest?: string): reply is CandidateState {
  if (!object(reply) || !exact(reply, 'version', ...bindingFields, 'reviewDigest', 'status', 'authorized',
    'hasMatching', 'matching', 'expiresAt', 'candidates', 'shortlist') || reply.version !== 1 ||
    reply.goalId !== scope.goalId || reply.campaignId !== scope.campaignId || reply.operationId !== scope.operationId ||
    reply.expectedRevision !== scope.expectedRevision || reply.recordKey !== scope.recordKey ||
    !hash(reply.reviewDigest) || (digest !== undefined && reply.reviewDigest !== digest) ||
    typeof reply.authorized !== 'boolean' || typeof reply.hasMatching !== 'boolean' ||
    (reply.hasMatching ? !isMatchingPlan(reply.matching) : reply.matching !== null) ||
    !integer(reply.expiresAt, 1, 253402300799) || typeof reply.status !== 'string' ||
    !candidateStatuses.includes(reply.status) || (action === 'review_candidates') !== (reply.status === 'review') ||
    !list(reply.candidates, 20, candidateRow) || !reply.candidates.length || !list(reply.shortlist, 20, isGoalId)) return false;
  const rows = reply.candidates;
  if (Object.keys(rows).length !== rows.length || Object.keys(reply.shortlist).length !== reply.shortlist.length) return false;
  const assessments = rows.flatMap(row => row.assessmentId ? [row.assessmentId] : []);
  if (new Set(assessments).size !== assessments.length || rows.some(row =>
    !exact(row, 'title', 'sourceUrl', 'apiUrl', 'stage', 'reason', 'verificationId', 'assessmentId', 'rank') ||
    !['pending_source', 'pending_assessment', 'eligible', 'needs_review', 'skipped', 'blocked', 'waiting_for_companion'].includes(row.stage) ||
    (row.stage === 'eligible' && (!row.assessmentId || !row.verificationId ||
      row.reason !== 'eligible' || !integer(row.rank, 0, 255))))) return false;
  const ranked = rows.filter(row => row.stage === 'eligible').sort((a, b) => b.rank! - a.rank!);
  return sameMatching(reply.shortlist, ranked.map(row => row.assessmentId));
}

export function createOnlineDiscovery(call: Invoke = invoke) {
  async function send(goalId: string, action: 'status' | 'review' | 'authorize' | 'run_due' | CandidateAction, request: object) {
    if (!isGoalId(goalId)) throw new Error('Campaign goal is invalid');
    const reply = await waitForNativeResponse(call('goal_campaign_search', {
      input: { goalId, action, request },
    }), action === 'run_due' || action === 'advance_candidates' ? 45_000 : 10_000);
    if (!object(reply) || reply.version !== 1) throw new Error('Campaign response unavailable');
    return reply;
  }
  async function status(goalId: string, includeChoices: boolean, campaignId?: string): Promise<DiscoveryStatus> {
    const reply = await send(goalId, 'status', { version: 1, includeChoices, ...(campaignId ? { campaignId } : {}) });
    if (reply.status !== 'ok' || !list(reply.campaigns, 20, campaign)
        || reply.campaigns.some(item => item.plan.goalId !== goalId || (campaignId && item.campaignId !== campaignId))
        || new Set(reply.campaigns.map(item => item.campaignId)).size !== reply.campaigns.length) {
      throw new Error('Campaign status unavailable');
    }
    if (!includeChoices) return { campaigns: reply.campaigns, connections: null };
    if (!object(reply.choices) || !list(reply.choices.connections, 20, connection)
        || new Set(reply.choices.connections.map(item => item.id)).size !== reply.choices.connections.length) {
      throw new Error('Discovery connections unavailable');
    }
    return { campaigns: reply.campaigns, connections: reply.choices.connections };
  }
  return {
    status,
    runSettings: createCampaignRunSettings(call),
    async campaignPage(goalId: string, afterCampaignId: string | null) {
      const page = await waitForNativeResponse(call('list_goal_campaign_controls', { input: { goalId, afterCampaignId } }), 10_000);
      if (!object(page) || page.version !== 1 || !Array.isArray(page.campaigns) || page.campaigns.length > 20
          || !page.campaigns.every(c => object(c) && isGoalId(c.campaignId))) throw new Error('Campaign list unavailable');
      const ids = page.campaigns.map(c => c.campaignId as string);
      if (ids.some((id, i) => id <= (i === 0 ? afterCampaignId ?? '' : ids[i - 1]))
          || !(page.nextAfterCampaignId === null || (ids.length > 0 && page.nextAfterCampaignId === ids.at(-1)))) throw new Error('Invalid campaign page');
      const records = await Promise.all(ids.map(id => status(goalId, false, id)));
      return { campaigns: records.flatMap(record => record.campaigns), next: page.nextAfterCampaignId as string | null };
    },
    async candidates(action: CandidateAction, scope: CandidateScope, digest?: string): Promise<CandidateState> {
      if ('recordKey' in scope) {
        if (!recordedScope(scope) || !['candidate_status', 'review_candidates', 'advance_candidates'].includes(action) ||
            (action === 'advance_candidates' ? !hash(digest) : digest !== undefined)) throw new Error('Invalid saved search');
        const { goalId, campaignId, expectedRevision, operationId, recordKey } = scope;
        const binding = { campaignId, expectedRevision, operationId, recordKey };
        const request = { version: 1, ...binding, step: action, ...(action === 'advance_candidates' ? { reviewDigest: digest } : {}) };
        const reply = await waitForNativeResponse(call('goal_campaign_search', {
          input: { goalId, action: 'recorded_candidates', request },
        }), action === 'advance_candidates' ? 45_000 : 10_000);
        if (!recordedReply(reply, { goalId, ...binding }, action, digest)) throw new Error('Saved result did not match');
        return reply;
      }
      const {goalId, ...binding} = scope;
      const reply = await send(goalId, action, { version: 1, ...binding, ...(action === 'advance_candidates' ? { reviewDigest: digest } : {}) });
      if (reply.goalId !== goalId || reply.campaignId !== scope.campaignId || reply.operationId !== scope.operationId
          || reply.expectedRevision !== scope.expectedRevision || typeof reply.reviewDigest !== 'string' || !/^[0-9a-f]{64}$/.test(reply.reviewDigest)
          || (digest !== undefined && digest !== reply.reviewDigest) || typeof reply.authorized !== 'boolean'
          || typeof reply.hasMatching !== 'boolean' || !integer(reply.expiresAt, 1) || typeof reply.status !== 'string'
          || (reply.hasMatching ? !isMatchingPlan(reply.matching) : reply.matching != null)
          || !candidateStatuses.includes(reply.status) || (action === 'review_candidates' && reply.status !== 'review')
          || !list(reply.candidates, 20, candidateRow) || !list(reply.shortlist, 20, isGoalId)
          || new Set(reply.shortlist).size !== reply.shortlist.length
          || !reply.shortlist.every(id => (reply.candidates as CandidateRow[]).some(c => c.assessmentId === id))) throw new Error('Candidate response did not match');
      return reply as unknown as CandidateState;
    },
    async review(request: ReviewRequest): Promise<DiscoveryReview> {
      const reply = await send(request.goalId, 'review', request);
      const reviewed = reply.plan;
      const selectedBudget = object(reviewed) ? reviewed.searchBudget : undefined;
      if (reply.status !== 'review' || reply.campaignId !== request.campaignId || reply.revision !== 0
          || typeof reply.reviewDigest !== 'string' || !/^[a-f0-9]{64}$/u.test(reply.reviewDigest)
          || !plan(reviewed) || !budget(selectedBudget) || !budget(reply.effectiveSearchBudget)
          || !sameBudget(request.searchBudget, selectedBudget)
          || !sameBudget(request.searchBudget, reply.effectiveSearchBudget)
          || !sameMatching(request.matching, reviewed.matching)
          || request.sourcePolicy !== reviewed.sourcePolicy
          || reviewed.goalId !== request.goalId || reviewed.connectionId !== request.connectionId
          || reviewed.connectionGeneration !== request.connectionGeneration || reviewed.query !== request.query
          || JSON.stringify(reviewed.allowedDomains) !== JSON.stringify(request.allowedDomains)
          || reviewed.maxCandidates !== request.maxCandidates || reviewed.maxRuns !== request.maxRuns
          || reviewed.intervalMinutes !== request.intervalMinutes || reviewed.expiresAt !== request.expiresAt) {
        throw new Error('Campaign review did not match');
      }
      return {
        campaignId: request.campaignId, revision: 0, reviewDigest: reply.reviewDigest,
        plan: { ...reviewed, searchBudget: selectedBudget }, effectiveSearchBudget: reply.effectiveSearchBudget,
      };
    },
    async authorize(goalId: string, review: DiscoveryReview, requestId: string) {
      const reply = await send(goalId, 'authorize', {
        version: 1, requestId, campaignId: review.campaignId,
        expectedRevision: review.revision, reviewDigest: review.reviewDigest,
      });
      if (reply.status !== 'authorized' || reply.campaignId !== review.campaignId
          || reply.revision !== 1 || !integer(reply.nextDue, 1)) throw new Error('Campaign authorization was not confirmed');
    },
    async run(goalId: string, item: Campaign, requestId: string): Promise<keyof typeof attemptStates | 'idle'> {
      const reply = await send(goalId, 'run_due', {
        version: 1, requestId, campaignId: item.campaignId, expectedRevision: item.revision, expectedDue: item.nextDue,
      });
      if (reply.status === 'idle') return 'idle';
      if (reply.operationId !== requestId || reply.campaignId !== item.campaignId || reply.revision !== item.revision
          || !attemptStatus(reply.status)) {
        throw new Error('Campaign run was not confirmed');
      }
      return reply.status;
    },
  };
}

export type OnlineDiscovery = ReturnType<typeof createOnlineDiscovery>;
