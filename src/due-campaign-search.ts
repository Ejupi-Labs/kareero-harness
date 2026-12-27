import { sameActivityPlan, type ActivityRow, type createLocalCampaignActivity } from './local-campaign-activity';
import { isGoalId } from './local-goals';
import type { Campaign, OnlineDiscovery, attemptStates } from './local-online-discovery';

export type DueSearchReview = {
  model: string;
  allowedDomains: readonly string[];
  maxCandidates: number;
  maxWebCalls: number;
  maxOutputTokens: number;
  run: () => Promise<keyof typeof attemptStates | 'idle' | 'unconfirmed' | 'not_due' | 'ignored'>;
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

export async function reviewDueSearch(
  row: ActivityRow,
  activity: Pick<ReturnType<typeof createLocalCampaignActivity>, 'select'>,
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
    if (!sameActivityPlan(selected, original) || selected.goal.title !== original.goal.title ||
        selected.goal.createdAt !== original.goal.createdAt || selected.nextDue !== original.nextDue ||
        selected.used !== original.used || !dueSearchAvailable(selected, selection.checkedAt)) return null;

    const goalId = selected.goal.id;
    const { campaigns, connections } = await service.status(goalId, true, selected.campaignId);
    if (!active() || campaigns.length !== 1 || !matchesCampaign(selected, campaigns[0])) return null;
    const campaign = campaigns[0];
    const matchingConnections = connections?.filter(connection => connection.id === campaign.plan.connectionId);
    if (matchingConnections?.length !== 1 || matchingConnections[0].generation !== campaign.plan.connectionGeneration) return null;

    let used = false;
    return {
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
        try {
          const requestId = makeId();
          if (!active()) return 'ignored';
          if (!isGoalId(requestId)) return 'unconfirmed';
          if (!dueSearchAvailable(selected, Math.floor(Date.now() / 1000))) return 'not_due';
          const outcome = await service.run(goalId, campaign, requestId);
          return active() ? outcome : 'ignored';
        } catch {
          return active() ? 'unconfirmed' : 'ignored';
        }
      },
    };
  } catch {
    return null;
  }
}
