import { sameActivityPlan, sameRun, type ActivityRow, type ActivityRun, type RunResults, type createLocalCampaignActivity } from './local-campaign-activity';
import { isGoalId } from './local-goals';
import type { Campaign, OnlineDiscovery, attemptStates } from './local-online-discovery';

type RunOutcome = ActivityRun['outcome'];
type ActivityReader = ReturnType<typeof createLocalCampaignActivity>;
export type DueSearchActivity = Pick<ActivityReader, 'select'> & Partial<Pick<ActivityReader, 'runs' | 'runResults'>>;

type RecordedRun = Pick<ActivityRun, 'startedAt' | 'outcome'>;
export type DueSearchCheck =
  | { state: 'ignored' | 'absent' | 'unavailable' }
  | { state: 'uncertain' | 'unsuccessful' | 'no-results'; run: RecordedRun }
  | { state: 'results'; results: RunResults };

export type DueSearchReview = {
  model: string;
  allowedDomains: readonly string[];
  maxCandidates: number;
  maxWebCalls: number;
  maxOutputTokens: number;
  run: () => Promise<keyof typeof attemptStates | 'idle' | 'unconfirmed' | 'not_due' | 'ignored'>;
  canCheck: () => boolean;
  check: () => Promise<DueSearchCheck>;
};

export function dueSearchAvailable(row: ActivityRow, checkedAt: number): boolean {
  return Number.isSafeInteger(checkedAt) && checkedAt >= 0 &&
    row.nextDue <= checkedAt && checkedAt < row.expiresAt && row.used < row.maxRuns &&
    !row.paused && !row.revoked && !row.unresolvedCurrent && !row.unresolvedEarlier;
}

function matchesCampaign(selected: ActivityRow, campaign: Campaign): boolean {
  const { plan } = campaign;
  return campaign.status === 'active' && campaign.campaignId === selected.campaignId &&
    campaign.revision === selected.revision && campaign.nextDue === selected.nextDue && campaign.used === selected.used &&
    plan.goalId === selected.goal.id && plan.query === selected.query &&
    plan.intervalMinutes === selected.intervalMinutes && plan.expiresAt === selected.expiresAt && plan.maxRuns === selected.maxRuns &&
    !campaign.attempts.some(attempt => attempt.status === 'uncertain');
}

function sameOwner(current: ActivityRow, original: ActivityRow): boolean {
  return sameActivityPlan(current, original) && current.goal.title === original.goal.title &&
    current.goal.createdAt === original.goal.createdAt;
}

export async function reviewDueSearch(
  row: ActivityRow,
  activity: DueSearchActivity,
  service: Pick<OnlineDiscovery, 'status' | 'run'>,
  makeId: () => string,
  active: () => boolean,
): Promise<DueSearchReview | null> {
  if (!active()) return null;
  const original = { ...row, goal: { ...row.goal } };
  try {
    const selection = await activity.select(original);
    if (!active() || selection.status !== 'selection') return null;
    const selected = selection.row;
    if (!sameOwner(selected, original) || selected.nextDue !== original.nextDue ||
        selected.used !== original.used || !dueSearchAvailable(selected, selection.checkedAt)) return null;

    const goalId = selected.goal.id;
    const { campaigns, connections } = await service.status(goalId, true, selected.campaignId);
    if (!active() || campaigns.length !== 1 || !matchesCampaign(selected, campaigns[0])) return null;
    const campaign = campaigns[0];
    const matchingConnections = connections?.filter(connection => connection.id === campaign.plan.connectionId);
    if (matchingConnections?.length !== 1 || matchingConnections[0].generation !== campaign.plan.connectionGeneration) return null;

    let used = false, checking = false;
    let submitted: { requestId: string; outcome: RunOutcome | 'unconfirmed' } | undefined;
    const canCheck = () => !!submitted && !!activity.runs && !!activity.runResults && active();
    return {
      canCheck,
      async check() {
        const originalRequest = submitted;
        if (!originalRequest || !canCheck() || !activity.runs || !activity.runResults || checking) return { state: 'ignored' };
        checking = true;
        try {
          const page = await activity.runs(selected, 'all', null);
          if (!active()) return { state: 'ignored' };
          if (page.status !== 'runs' || !sameOwner(page.row, selected)) return { state: 'unavailable' };
          const matches = page.runs.filter(run => run.operationId === originalRequest.requestId);
          if (!matches.length) return { state: 'absent' };
          const [match] = matches;
          const acknowledged = originalRequest.outcome;
          if (matches.length !== 1 || match.revision !== selected.revision || match.due !== selected.nextDue ||
              (acknowledged !== 'unconfirmed' && acknowledged !== 'uncertain' && acknowledged !== match.outcome)) {
            return { state: 'unavailable' };
          }
          const run = { startedAt: match.startedAt, outcome: match.outcome };
          if (run.outcome === 'uncertain') return { state: 'uncertain', run };
          if (run.outcome !== 'completed' && run.outcome !== 'partial') return { state: 'unsuccessful', run };
          if (match.recordKey === null || match.candidateCount === null) return { state: 'no-results', run };

          const results = await activity.runResults(selected, match);
          if (!active()) return { state: 'ignored' };
          if (results.status !== 'run_results' || !sameOwner(results.row, selected) ||
              !sameRun(results.run, match) || results.candidates.length !== match.candidateCount) return { state: 'unavailable' };
          return { state: 'results', results };
        } catch {
          return { state: active() ? 'unavailable' : 'ignored' };
        } finally {
          checking = false;
        }
      },
      model: matchingConnections[0].model,
      allowedDomains: [...campaign.plan.allowedDomains],
      maxCandidates: campaign.plan.maxCandidates,
      maxWebCalls: campaign.effectiveSearchBudget.maxWebCalls,
      maxOutputTokens: campaign.effectiveSearchBudget.maxOutputTokens,
      async run() {
        if (used) return 'ignored';
        used = true;
        if (!active()) return 'ignored';
        if (!dueSearchAvailable(selected, Math.floor(Date.now() / 1000))) return 'not_due';
        let dispatchedId: string | undefined;
        try {
          const requestId = makeId();
          if (!active()) return 'ignored';
          if (!isGoalId(requestId) || requestId !== requestId.toLowerCase() ||
              campaign.attempts.some(attempt => attempt.operationId.toLowerCase() === requestId)) return 'unconfirmed';
          if (!dueSearchAvailable(selected, Math.floor(Date.now() / 1000))) return 'not_due';
          const response = service.run(goalId, campaign, requestId);
          dispatchedId = requestId;
          const outcome = await response;
          if (!active()) return 'ignored';
          if (outcome !== 'idle') submitted = { requestId, outcome };
          return outcome;
        } catch {
          if (!active()) return 'ignored';
          if (dispatchedId) submitted = { requestId: dispatchedId, outcome: 'unconfirmed' };
          return 'unconfirmed';
        }
      },
    };
  } catch {
    return null;
  }
}
