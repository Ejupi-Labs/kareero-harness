import { reviewDueSearch, type DueSearchReview } from './due-campaign-search';
import type { ActivityRow, createLocalCampaignActivity } from './local-campaign-activity';
import { type OnlineDiscovery, type attemptStates } from './local-online-discovery';
import { focusWorkspaceControl, revealWorkspaceControl, watchReadingPosition } from './workspace-focus';

type ReviewOptions = {
  activity: Pick<ReturnType<typeof createLocalCampaignActivity>, 'select'>;
  service: Pick<OnlineDiscovery, 'status' | 'run'>;
  makeId: () => string;
  back: () => void;
};

const outcomes: Record<keyof typeof attemptStates | 'idle' | 'unconfirmed' | 'not_due', string> = {
  completed: 'Search completed. Open recorded runs in Campaign activity to see the results.',
  partial: 'Only part of the search completed. Check recorded runs for the results Kareero saved.',
  unavailable: 'The service was unavailable. This may have used one run even if the provider was never contacted. Check recorded runs.',
  rejected: 'The provider declined the request. Check recorded runs before reviewing another search.',
  invalid_response: 'Kareero could not verify the search results. Check recorded runs.',
  uncertain: 'Search outcome unconfirmed. Check recorded runs before taking any further action.',
  idle: 'No run was confirmed here. The schedule may have changed or another worker may have started it. Check recorded runs.',
  unconfirmed: 'Kareero could not confirm this run. Check recorded runs before taking any further action.',
  not_due: 'This search is no longer due. Return to Campaign activity to check the schedule.',
};

const timestamp = new Intl.DateTimeFormat(undefined, {
  year: 'numeric', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit',
  second: '2-digit', timeZoneName: 'short',
});
const instant = (seconds: number) => timestamp.format(seconds * 1000);

export function mountDueSearchReview(host: HTMLElement, row: ActivityRow, options: ReviewOptions) {
  const doc = host.ownerDocument;
  const reading = watchReadingPosition(doc);
  const el = <K extends keyof HTMLElementTagNameMap>(tag: K, value?: string) => {
    const node = doc.createElement(tag);
    if (value !== undefined) node.textContent = value;
    return node;
  };
  let live = true;
  const root = el('section');
  root.className = 'detail campaign-activity-settings campaign-due-review';
  const active = () => live && root.isConnected && !root.hidden && host.contains(root);
  const heading = el('h1', 'Review due search');
  heading.id = 'due-search-heading';
  heading.tabIndex = -1;
  root.setAttribute('aria-labelledby', heading.id);

  function button(label: string, primary = false) {
    const node = el('button', label);
    node.type = 'button';
    node.className = primary ? 'button button-primary' : 'button button-secondary';
    node.onkeydown = event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    };
    return node;
  }

  const back = button('Back to campaign activity');
  back.classList.add('campaign-back');
  back.onclick = () => { if (active() && root.contains(back)) options.back(); };
  const top = el('header');
  top.append(heading, back);
  const query = el('h2', row.query);
  query.id = 'due-search-query';
  const owner = el('p', `${row.goal.title} · Revision ${row.revision}`);
  const when = el('p', 'Scheduled for ' + instant(row.nextDue));
  const summary = el('div');
  summary.className = 'due-search-summary';
  summary.append(query, owner, when);
  const refs = el('details');
  refs.className = 'campaign-activity-references';
  refs.append(el('summary', 'Full goal and campaign references'),
    el('p', 'Goal ' + row.goal.id), el('p', 'Campaign ' + row.campaignId));
  const plan = el('div'), decision = el('div');
  const message = el('p');
  message.setAttribute('role', 'status');
  message.setAttribute('aria-atomic', 'true');
  message.dataset.focusIdentity = '';
  decision.className = 'due-search-decision';
  decision.dataset.focusContext = '';
  decision.append(message);
  root.append(top, summary, refs, plan, decision);
  host.replaceChildren(root);
  message.textContent = 'Checking this scheduled search and its saved connection…';
  focusWorkspaceControl(heading, top);

  function showPlan(review: DueSearchReview) {
    const summary = el('dl');
    summary.className = 'due-search-limits';
    const remaining = row.maxRuns - row.used;
    for (const [label, value] of [
      ['Runs remaining', `${remaining} of ${row.maxRuns}`],
      ['Authorization expires', instant(row.expiresAt)],
      ['Provider', 'OpenAI web search · api.openai.com'],
      ['Model', review.model],
      ['Maximum web searches', String(review.maxWebCalls)],
      ['Maximum output tokens', String(review.maxOutputTokens)],
      ['Maximum leads', String(review.maxCandidates)],
      ['Search domains', review.allowedDomains.join(', ') || 'No domain restriction'],
    ]) {
      const pair = el('div');
      pair.append(el('dt', label), el('dd', value));
      summary.append(pair);
    }
    const note = el('p', 'Run this authorized search once. The provider may charge for usage. Review any results separately. No application will be sent.');
    note.id = 'due-search-disclosure';
    plan.append(summary, note);
    const run = button('Run due search', true);
    run.setAttribute('aria-describedby', query.id + ' ' + note.id);
    let used = false;
    run.onfocus = () => revealWorkspaceControl(run, decision);
    run.onclick = async () => {
      if (used || !active() || !decision.contains(run) || !root.contains(decision)) return;
      used = true;
      run.setAttribute('aria-disabled', 'true');
      message.textContent = 'Running this search… Leaving this page will not cancel it.';
      if (doc.activeElement === run) revealWorkspaceControl(run, decision);
      const stationary = reading.capture();
      let result: Awaited<ReturnType<DueSearchReview['run']>>;
      try { result = await review.run(); } catch { result = 'unconfirmed'; }
      if (!active() || !root.contains(decision) || !decision.contains(run)) return;
      const reveal = stationary() && doc.hasFocus() && doc.activeElement === run && doc.getSelection()?.isCollapsed !== false;
      message.textContent = outcomes[result === 'ignored' ? 'unconfirmed' : result];
      if (reveal) revealWorkspaceControl(run, decision);
    };
    decision.prepend(run);
    message.textContent = 'Search checked. Nothing has been started here.';
  }

  void reviewDueSearch(row, options.activity, options.service, options.makeId, active).then(result => {
    if (!active()) return;
    if (result) showPlan(result);
    else message.textContent = 'This search could not be confirmed. Return to Campaign activity to check the schedule and connection.';
  }, () => {
    if (active()) message.textContent = 'Kareero could not check this search. Return to Campaign activity to refresh.';
  });
  return () => { live = false; reading.dispose(); root.remove(); };
}
