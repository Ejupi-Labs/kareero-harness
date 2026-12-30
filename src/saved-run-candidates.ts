import { mountCandidateReview } from './campaign-candidate-review';
import type { RowPacketMount } from './campaign-packet-row';
import { sameActivityPlan, sameRun, type ActivityRow, type RunResults, type createLocalCampaignActivity } from './local-campaign-activity';
import type { Campaign, OnlineDiscovery } from './local-online-discovery';
import { createProfileAdapter, type Fact, type ProfileAdapter } from './local-profile-facts';
import { focusWorkspaceControl, revealWorkspaceControl, watchReadingPosition } from './workspace-focus';

export type OfferRunReview = (parent: HTMLElement, results: RunResults, available: () => boolean) => (() => void) | undefined;

export type RecordedRunServices = {
  activity: Pick<ReturnType<typeof createLocalCampaignActivity>, 'runResults'>;
  discovery: Pick<OnlineDiscovery, 'status'> & Partial<Pick<OnlineDiscovery, 'candidates'>>;
  profile?: Pick<ProfileAdapter, 'list'>;
  prepare?: (goal: ActivityRow['goal'], ...args: Parameters<RowPacketMount>) => ReturnType<RowPacketMount>;
};

const when = new Intl.DateTimeFormat(undefined, {
  year: 'numeric', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit',
  second: '2-digit', timeZoneName: 'short',
});

function current(owner: ActivityRow, saved: RunResults) {
  const { row, run, candidates, checkedAt } = saved;
  return sameActivityPlan(row, owner) && row.goal.createdAt === owner.goal.createdAt && row.goal.title === owner.goal.title &&
    row.revision === run.revision && !row.revoked && !row.paused &&
    row.expiresAt > checkedAt && row.expiresAt > Math.floor(Date.now() / 1000) &&
    (run.outcome === 'completed' || run.outcome === 'partial') && candidates.length > 0 &&
    candidates.length === run.candidateCount && !!run.recordKey && /^[0-9a-f]{64}$/.test(run.recordKey);
}

function sameResults(original: RunResults, saved: RunResults) {
  return current(original.row, saved) && sameRun(original.run, saved.run) &&
    saved.candidates.every((candidate, i) => original.candidates[i].title === candidate.title &&
      original.candidates[i].domain === candidate.domain);
}

function sameCampaign(row: ActivityRow, campaign: Campaign) {
  const { plan } = campaign;
  // A budget for new searches does not limit reading a completed run.
  return (campaign.status === 'active' || campaign.status === 'budget_exhausted') &&
    campaign.campaignId === row.campaignId && campaign.revision === row.revision &&
    plan.goalId === row.goal.id && plan.query === row.query && plan.intervalMinutes === row.intervalMinutes &&
    plan.expiresAt === row.expiresAt && plan.maxRuns === row.maxRuns &&
    campaign.used === row.used && campaign.nextDue === row.nextDue;
}

export function offerRecordedCandidates(host: HTMLElement, owner: ActivityRow, services: RecordedRunServices): OfferRunReview {
  const doc = host.ownerDocument;
  const { activity, discovery, prepare } = services;
  const candidates = discovery.candidates;
  let opening = false;
  return (parent, results, available) => {
    const original = host.firstElementChild;
    if (!candidates || !(original instanceof HTMLElement) || !original.contains(parent) || !current(owner, results)) return;
    const source = original;
    const saved = structuredClone(results);
    const { row, run } = saved;
    const start = when.format(run.startedAt * 1000);
    const region = doc.createElement('div');
    region.className = 'recorded-candidate-choice';
    const button = doc.createElement('button');
    button.type = 'button';
    button.className = 'button button-secondary';
    button.textContent = 'Review candidates';
    button.setAttribute('aria-label', 'Review candidates · ' + row.query + ' · ' + start);
    const context = doc.createElement('p');
    const count = saved.candidates.length;
    context.textContent = (count === 1 ? 'One saved candidate' : 'All ' + count + ' saved candidates') +
      ' from this run. You decide whether to process them.';
    const status = doc.createElement('p');
    status.setAttribute('role', 'status');
    region.append(context, button, status);
    parent.append(region);

    const lifetime = new AbortController();
    const { signal } = lifetime;
    let child: { dispose(): void } | undefined;
    let panel: HTMLElement | undefined;
    let pending = false;
    let stale = false;
    let deferred = '';
    function inform(message: string) {
      const selection = doc.getSelection();
      if (selection && !selection.isCollapsed && selection.rangeCount &&
          selection.getRangeAt(0).intersectsNode(status)) {
        deferred = message;
        return;
      }
      deferred = '';
      status.textContent = message;
    }
    doc.addEventListener('selectionchange', () => {
      if (deferred && ready() && doc.getSelection()?.isCollapsed) inform(deferred);
    }, { signal });
    const live = () => !signal.aborted && source.isConnected && host.contains(source) && source.contains(region);
    const visible = () => !doc.hidden && !region.closest('[hidden], [inert], [aria-hidden="true"]');
    const ready = () => live() && visible() && available();

    function release() {
      if (!pending) return;
      pending = opening = false;
      region.removeAttribute('aria-busy');
      if (stale) button.setAttribute('aria-disabled', 'true');
      else button.removeAttribute('aria-disabled');
    }

    function close() {
      child?.dispose();
      child = undefined;
      panel?.remove();
      panel = undefined;
      if (live()) {
        source.hidden = false;
        if (ready()) focusWorkspaceControl(button);
      }
    }

    function show(campaign: Campaign, connections: Parameters<typeof mountCandidateReview>[6], facts: Fact[] | null) {
      panel = doc.createElement('section');
      panel.className = 'detail recorded-candidate-review';
      const label = doc.createElement('h1');
      label.textContent = row.query;
      label.tabIndex = -1;
      const goal = doc.createElement('p');
      goal.className = 'campaign-identity';
      goal.textContent = row.goal.title + ' · ' + start;
      const scope = doc.createElement('p');
      scope.textContent = (run.outcome === 'partial' ? 'Partial search' : 'Completed search') +
        ' · ' + (count === 1 ? '1 candidate' : count + ' candidates') +
        '. Processing applies to this entire run and may contact the listed sources.';
      const content = doc.createElement('div');
      panel.append(goal, label, scope, content);
      host.append(panel);
      source.hidden = true;
      focusWorkspaceControl(label, goal);
      const packet: RowPacketMount | undefined = prepare && ((holder, target, back) => {
        if (!live() || !panel?.contains(holder) || !('campaignId' in target) ||
            target.goalId !== row.goal.id || target.campaignId !== row.campaignId) {
          throw new Error('Saved application unavailable');
        }
        return prepare(row.goal, holder, target, back);
      });
      child = mountCandidateReview(content, {
        goalId: row.goal.id, campaignId: row.campaignId, operationId: run.operationId,
        expectedRevision: row.revision, recordKey: run.recordKey!,
      }, { async candidates(step, scope, digest) {
        if (!live() || doc.hidden || !panel?.contains(content) || content.closest('[hidden], [inert], [aria-hidden="true"]') ||
            !current(owner, saved) ||
            scope.goalId !== row.goal.id || scope.campaignId !== row.campaignId ||
            scope.expectedRevision !== row.revision || scope.operationId !== run.operationId ||
            scope.recordKey !== run.recordKey) throw new Error('Review unavailable');
        const result = await candidates!(step, scope, digest);
        if (!live() || doc.hidden || !panel?.contains(content) || content.closest('[hidden], [inert], [aria-hidden="true"]') ||
            !current(owner, saved) ||
            result.expiresAt !== row.expiresAt || result.candidates.length !== count ||
            !saved.candidates.every((candidate, i) => {
              const next = result.candidates[i];
              return next.title === candidate.title && new URL(next.sourceUrl).hostname === candidate.domain;
            })) throw new Error('Review unavailable');
        return result;
      } }, close, undefined, false, connections, packet,
      { matching: campaign.plan.matching ?? null, facts });
    }

    button.addEventListener('keydown', event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    }, { signal });
    button.addEventListener('focus', () => revealWorkspaceControl(button, context), { signal });
    button.addEventListener('click', async event => {
      if (event.defaultPrevented || event.detail > 1 || opening || pending || stale || child || !ready() || button.getAttribute('aria-disabled') === 'true') return;
      if (!current(owner, saved)) {
        stale = true;
        button.setAttribute('aria-disabled', 'true');
        inform('This search is no longer active. Refresh the saved results.');
        return;
      }
      if (doc.activeElement !== button) button.focus({ preventScroll: true });
      if (doc.activeElement !== button || !ready()) return;
      opening = pending = true;
      region.setAttribute('aria-busy', 'true');
      button.setAttribute('aria-disabled', 'true');
      inform('Checking this saved run…');
      const reading = watchReadingPosition(doc);
      const unchanged = reading.capture();
      let left = false;
      const leave = () => { left = true; };
      button.addEventListener('blur', leave, { once: true, signal });
      doc.addEventListener('visibilitychange', leave, { signal });
      function continueHere() {
        if (!ready()) {
          if (live() && !visible()) inform('Review interrupted. Check the saved run again.');
          return false;
        }
        if (left || doc.activeElement !== button || !doc.hasFocus() || !unchanged() || doc.getSelection()?.isCollapsed === false) {
          inform('Use Review candidates when you are ready.');
          return false;
        }
        return true;
      }
      try {
        const result = await activity.runResults(saved.row, saved.run);
        if (!continueHere()) return;
        if (result.status !== 'run_results' || !sameResults(saved, result)) {
          stale = result.status !== 'unavailable';
          inform(stale ? 'These results have changed. Refresh the saved results before continuing.'
            : 'Could not check the saved results. Try again.');
          return;
        }
        const data = await discovery.status(row.goal.id, true, row.campaignId);
        if (!continueHere()) return;
        const [campaign] = data.campaigns;
        if (data.campaigns.length === 1 && campaign.status === 'uncertain') {
          inform('Another search of this plan started a short time ago. Try again after 10 minutes.');
          return;
        }
        if (data.campaigns.length !== 1 || !sameCampaign(result.row, campaign)) {
          stale = true;
          inform('This search has changed. Return to Campaign activity to check it.');
          return;
        }
        let facts: Fact[] | null = null;
        const selected = campaign.plan.matching?.selectedFacts ?? [];
        if (selected.length) {
          const read = await (services.profile ?? createProfileAdapter()).list();
          if (!continueHere()) return;
          if (read.ok) facts = read.value.filter(f => selected.some(ref => ref.id === f.id && ref.revision === f.revision));
        }
        if (!current(owner, result)) {
          stale = true;
          inform('This search is no longer active. Refresh the saved results.');
          return;
        }
        release();
        status.textContent = '';
        show(campaign, data.connections ?? [], facts);
      } catch {
        if (panel) close();
        if (continueHere()) inform('Candidate review is unavailable. Check your saved results and try again.');
      } finally {
        button.removeEventListener('blur', leave);
        doc.removeEventListener('visibilitychange', leave);
        reading.dispose();
        release();
      }
    }, { signal });

    return () => {
      lifetime.abort();
      release();
      close();
      region.remove();
    };
  };
}
