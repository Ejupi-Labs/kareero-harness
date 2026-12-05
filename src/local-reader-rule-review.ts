import { invoke } from '@tauri-apps/api/core';
import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';
import type { ReaderRuleProposal, ReaderRuleReviewProjection, ReaderRuleReviewReceipt } from './reader-rule-review';

export type ReaderRuleReviewScope = Pick<ReaderRuleProposal, 'goalId' | 'campaignId' | 'sourceId'>;
type QueryRule = NonNullable<ReaderRuleProposal['queryRule']>;

const digest = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{64}$/u.test(value);
const record = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);
const revision = (value: unknown, maximum = Number.MAX_SAFE_INTEGER): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= 1 && value <= maximum;
const text = (value: unknown, limit: number): value is string => typeof value === 'string'
  && value.length > 0 && value.length <= limit && value.trim() === value && !/[\p{Cc}\p{Cs}]/u.test(value);

function path(value: unknown): value is string {
  return typeof value === 'string' && value.length <= 384
    && /^\/(?:[A-Za-z0-9._~-]+\/)*[A-Za-z0-9._~-]*$/u.test(value)
    && !value.split('/').some(part => part === '.' || part === '..');
}
function httpsOrigin(value: unknown): value is string {
  if (!text(value, 1024)) return false;
  try {
    const url = new URL(value);
    return url.protocol === 'https:' && url.origin === value;
  } catch { return false; }
}
function queryRule(value: unknown, prefix: string): value is QueryRule {
  return record(value) && path(value.path) && value.path.startsWith(prefix)
    && typeof value.key === 'string'
    && ['id', 'job', 'jobId', 'posting', 'postingId', 'vacancy', 'vacancyId', 'position', 'positionId'].includes(value.key);
}
function publicEvidence(value: unknown, origin: string, prefix: string, query: QueryRule | null | undefined): value is string {
  if (!text(value, 1024) || value.includes('#')) return false;
  try {
    const url = new URL(value);
    if (url.href !== value || url.protocol !== 'https:' || url.origin !== origin
        || url.username || url.password || !url.pathname.startsWith(prefix)) return false;
    if (!value.includes('?')) return true;
    if (!query || url.pathname !== query.path) return false;
    const [key, number, ...extras] = url.search.slice(1).split('=');
    return !extras.length && key === query.key && /^(?:0|[1-9][0-9]{0,14})$/u.test(number ?? '');
  } catch { return false; }
}
function sameScope(value: Record<string, unknown>, scope: ReaderRuleReviewScope) {
  return value.goalId === scope.goalId && value.campaignId === scope.campaignId && value.sourceId === scope.sourceId;
}

function pending(value: unknown, scope: ReaderRuleReviewScope): ReaderRuleProposal | null {
  if (!record(value) || !sameScope(value, scope) || !isGoalId(value.proposalId) || !digest(value.proposalDigest)
      || !isGoalId(value.observationId) || !revision(value.campaignRevision) || !revision(value.mandateRevision)
      || !revision(value.sourceRevision, 0xffffffff) || !httpsOrigin(value.origin) || !path(value.pathPrefix)
      || !value.pathPrefix.endsWith('/') || (value.mode !== 'detail' && value.mode !== 'list')
      || !record(value.rule) || !Array.isArray(value.items)) return null;
  const { rule } = value;
  if (!text(rule.root, 80) || !text(rule.title, 80) || (rule.text !== null && !text(rule.text, 80))
      || (value.mode === 'detail' ? rule.link !== null : !text(rule.link, 80))
      || (value.mode === 'detail' ? value.items.length !== 1 : value.items.length < 2 || value.items.length > 4)) return null;
  const query = value.queryRule;
  if (query !== undefined && query !== null && !queryRule(query, value.pathPrefix)) return null;
  const items = new Map<string, { url: string; title: string }>();
  for (const item of value.items) {
    if (!record(item) || !text(item.title, 200) || !publicEvidence(item.url, value.origin, value.pathPrefix, query)
        || items.has(item.url)) return null;
    items.set(item.url, { url: item.url, title: item.title });
  }
  return {
    ...scope, proposalId: value.proposalId, proposalDigest: value.proposalDigest, observationId: value.observationId,
    campaignRevision: value.campaignRevision, mandateRevision: value.mandateRevision, sourceRevision: value.sourceRevision,
    origin: value.origin, pathPrefix: value.pathPrefix, mode: value.mode,
    ...(query === undefined ? {} : { queryRule: query ? { path: query.path, key: query.key } : null }),
    rule: { root: rule.root, title: rule.title, text: rule.text, link: rule.link as string | null },
    items: [...items.values()],
  };
}

export function createNativeReaderRuleReview(selected: ReaderRuleReviewScope, call: Invoke = invoke) {
  const scope = { goalId: selected.goalId, campaignId: selected.campaignId, sourceId: selected.sourceId };
  function send(action: 'pending' | 'approve' | 'status', proposed?: Pick<ReaderRuleProposal, 'proposalId' | 'proposalDigest'>) {
    if (!Object.values(scope).every(isGoalId)) throw new Error('Reader rule scope unavailable');
    return waitForNativeResponse(call('manage_goal_reader_rule', { input: { version: 1, action, ...scope, ...proposed } }), 10_000);
  }
  async function resolve(action: 'approve' | 'status', proposal: ReaderRuleProposal): Promise<ReaderRuleReviewReceipt> {
    if (!sameScope(proposal, scope) || !isGoalId(proposal.proposalId) || !digest(proposal.proposalDigest)
        || !revision(proposal.sourceRevision, 0xffffffff)) throw new Error('Reader rule review changed');
    const { proposalId, proposalDigest } = proposal;
    const response = await send(action, { proposalId, proposalDigest });
    if (!record(response) || response.proposalId !== proposalId || response.proposalDigest !== proposalDigest
        || response.sourceId !== scope.sourceId || !revision(response.revision, 0xffffffff)
        || (response.state !== 'saved' && response.state !== 'review_required' && response.state !== 'stale')
        || (response.state === 'saved' && response.revision !== proposal.sourceRevision + 1)
        || (response.state === 'review_required' && response.revision !== proposal.sourceRevision)) {
      throw new Error('Reader rule outcome unavailable');
    }
    return { proposalId, proposalDigest, sourceId: scope.sourceId, state: response.state, revision: response.revision };
  }
  return {
    async read(): Promise<ReaderRuleReviewProjection> {
      const response = await send('pending');
      if (record(response) && response.state === 'no_review') return { state: 'no_review' };
      const proposal = record(response) && response.state === 'review_required' ? pending(response.proposal, scope) : null;
      if (!proposal) throw new Error('Reader rule review unavailable');
      return { state: 'review_required', proposal };
    },
    confirm: (proposal: ReaderRuleProposal) => resolve('approve', proposal),
    check: (proposal: ReaderRuleProposal) => resolve('status', proposal),
  };
}
