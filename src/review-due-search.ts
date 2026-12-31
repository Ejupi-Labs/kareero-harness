import { reviewDueSearch, type DueSearchActivity, type DueSearchCheck, type DueSearchReview } from './due-campaign-search';
import type { ActivityRow } from './local-campaign-activity';
import type { OfferRunReview } from './saved-run-candidates';
import { attemptStates, type OnlineDiscovery } from './local-online-discovery';
import { focusWorkspaceControl, revealWorkspaceControl, watchReadingPosition } from './workspace-focus';

type ReviewOptions = {
  activity: DueSearchActivity;
  service: Pick<OnlineDiscovery, 'status' | 'run'>;
  makeId: () => string;
  back: () => void;
  offerReview?: OfferRunReview;
};

const outcomes: Record<keyof typeof attemptStates | 'idle' | 'unconfirmed' | 'not_due', string> = {
  completed: 'The first reply confirmed the search finished.',
  partial: 'The first reply reported a partial search.',
  unavailable: 'The service was unavailable. This may have used one run even if the provider was never contacted.',
  rejected: 'The provider declined the initial request.',
  not_sent: 'Nothing was sent because the connection could not be opened. No run was used.',
  invalid_response: 'Kareero could not verify the initial results.',
  uncertain: 'The first reply left the outcome unconfirmed.',
  idle: 'No run was confirmed here. The schedule may have changed or another worker may have started it.',
  unconfirmed: 'Kareero could not confirm this run at first.',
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
  let retireReview: (() => void) | undefined;
  const root = el('section');
  root.className = 'detail campaign-activity-settings campaign-due-review';
  const active = () => live && root.isConnected && !root.closest('[hidden], [inert]') && host.contains(root);
  const heading = el('h1', 'Review due search');
  heading.id = 'due-search-heading';
  heading.tabIndex = -1;
  root.setAttribute('aria-labelledby', heading.id);

  // A modifier change can make WebKit report a held Enter as a new press.
  // Keep the physical key through the local reply, even if focus has moved.
  const held = new Set<string>();
  const lifetime = new AbortController();
  const enterKey = (event: KeyboardEvent) =>
    event.code === 'NumpadEnter' || event.location === KeyboardEvent.DOM_KEY_LOCATION_NUMPAD ? 'NumpadEnter' : 'Enter';
  doc.defaultView?.addEventListener('keyup', event => {
    if (event.key === 'Enter') held.delete(enterKey(event));
  }, { capture: true, signal: lifetime.signal });
  doc.defaultView?.addEventListener('blur', () => held.clear(), { signal: lifetime.signal });
  doc.addEventListener('visibilitychange', () => {
    if (doc.hidden) held.clear();
  }, { signal: lifetime.signal });

  function button(label: string, primary = false) {
    const node = el('button', label);
    node.type = 'button';
    node.className = primary ? 'button button-primary' : 'button button-secondary';
    node.onkeydown = event => {
      if (event.key === 'Enter') {
        const key = enterKey(event);
        if (event.repeat || held.has(key)) event.preventDefault();
        else if (!event.defaultPrevented && !event.isComposing) held.add(key);
      } else if (event.repeat && event.key === ' ') event.preventDefault();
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

  function limitGroup(name: string, values: readonly (readonly [string, string])[]) {
    const group = el('div');
    group.tabIndex = 0;
    group.setAttribute('role', 'group');
    group.setAttribute('aria-label', name);
    const list = el('dl');
    for (const [label, value] of values) {
      const pair = el('div');
      pair.append(el('dt', label), el('dd', value));
      list.append(pair);
    }
    group.append(list);
    group.onfocus = () => {
      if (active() && doc.activeElement === group) revealWorkspaceControl(group);
    };
    return group;
  }

  function showCheck(review: DueSearchReview, acknowledgement: string) {
    const controls = el('div');
    controls.className = 'due-search-results';
    const section = el('section');
    section.className = 'due-search-result-area';
    const title = el('h2', 'Saved results for this run');
    section.setAttribute('aria-label', title.textContent!);
    const explanation = el('p', 'Reads saved results on this device. No new search will run.');
    explanation.id = 'due-search-check-description';
    const check = button('Check this run');
    check.setAttribute('aria-describedby', explanation.id);
    const evidence = el('div');
    evidence.className = 'due-search-recorded-evidence';
    section.append(title, evidence,
      el('p', 'For older or unavailable evidence, use Review recorded runs in Campaign activity.'));
    const action = el('div');
    action.className = 'due-search-check';
    // Reserve room when focus enters. A delayed result must not move the reader.
    const feedback = el('div');
    feedback.className = 'due-search-check-feedback';
    action.append(explanation, check, feedback);
    controls.append(action, section);
    root.append(controls);

    title.onfocus = () => {
      if (active() && root.contains(title) && doc.activeElement === title) {
        revealWorkspaceControl(title, evidence.querySelector('li'));
      }
    };

    function showEvidence(result: DueSearchCheck) {
      if (result.state === 'results') {
        title.tabIndex = 0;
        if (result.results.candidates.length) {
          const list = el('ul');
          for (const { title, domain } of result.results.candidates) {
            const item = el('li');
            item.append(el('span', title), ' ', el('span', domain));
            list.append(item);
          }
          evidence.append(list, el('p', 'These listings have not been checked again.'));
        } else {
          evidence.append(el('p', 'No listings were saved for this run.'));
        }
      }
      const run = result.state === 'results' ? result.results.run : 'run' in result ? result.run : undefined;
      if (run) {
        evidence.append(el('p', 'Recorded start: ' + instant(run.startedAt)),
          el('p', 'Recorded outcome: ' + attemptStates[run.outcome]));
        if (run.outcome === 'partial') evidence.append(el('p', 'This search has partial coverage.'));
      }
      switch (result.state) {
        case 'ignored':
        case 'unavailable': return 'History unavailable';
        case 'absent':
          evidence.append(el('p', 'No matching run was found in the most recent records.'));
          return 'No recent match';
        case 'uncertain': return 'Still unconfirmed';
        case 'unsuccessful': return 'Run unsuccessful';
        case 'no-results': return 'Results unavailable';
        case 'results': {
          const count = result.results.candidates.length;
          if (count && options.offerReview) {
            const list = evidence.querySelector('ul');
            const available = () => active() && !pending && root.contains(controls) && controls.contains(check) &&
              controls.contains(section) && section.contains(evidence) && evidence.contains(list) && !evidence.closest('[hidden], [inert]');
            retireReview = options.offerReview(evidence, result.results, available);
          }
          const saved = count ? `${count} saved ${count === 1 ? 'listing' : 'listings'}` : 'No saved listings';
          return result.results.run.outcome === 'partial' ? 'Partial · ' + saved : saved;
        }
      }
    }

    let pending = false;
    const originalReply = el('p', acknowledgement);
    originalReply.className = 'due-search-run-reply';
    check.onfocus = () => {
      if (active() && root.contains(check) && doc.activeElement === check) revealWorkspaceControl(check, action);
    };
    check.onclick = async event => {
      if (event.detail > 1 || pending || !active() || !root.contains(controls) || !controls.contains(check) || !controls.contains(section) || !review.canCheck()) return;
      pending = true;
      retireReview?.();
      retireReview = undefined;
      check.setAttribute('aria-disabled', 'true');
      if (!originalReply.isConnected) {
        message.textContent = '';
        message.replaceWith(originalReply);
        feedback.append(message);
      }
      title.removeAttribute('tabindex');
      evidence.replaceChildren();
      message.textContent = 'Checking saved results…';
      const result = await review.check();
      if (!active() || !root.contains(controls) || !controls.contains(check) || !controls.contains(section)) return;
      pending = false;
      check.removeAttribute('aria-disabled');
      message.textContent = showEvidence(result);
    };
  }

  function showPlan(review: DueSearchReview) {
    const limits = el('div');
    limits.className = 'due-search-limits';
    const remaining = row.maxRuns - row.used;
    const domains = review.allowedDomains.join(', ') || 'No domain restriction';
    limits.append(
      limitGroup('Search authorization', [
        ['Runs remaining', `${remaining} of ${row.maxRuns}`],
        ['Authorization expires', instant(row.expiresAt)],
      ]),
      limitGroup('Search destination', [
        ['Provider', 'OpenAI web search · api.openai.com'],
        ['Model', review.model],
        ['Search domains', domains],
      ]),
      limitGroup('Search limits', [
        ['Maximum web searches', String(review.maxWebCalls)],
        ['Maximum output tokens', String(review.maxOutputTokens)],
        ['Maximum leads', String(review.maxCandidates)],
      ]),
    );
    plan.append(limits);

    const terms = el('div');
    terms.className = 'due-search-terms';
    terms.id = 'due-search-terms';
    terms.append(el('strong', row.query), ' ', el('span', 'OpenAI · ' + domains), ' ',
      el('span', 'Charges may apply. No application will be sent.'));
    const run = button('Run due search', true);
    run.setAttribute('aria-describedby', terms.id);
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
      const acknowledgement = outcomes[result === 'ignored' ? 'unconfirmed' : result];
      const checkable = review.canCheck();
      message.textContent = checkable || result === 'not_due'
        ? acknowledgement : acknowledgement + ' Check recorded runs in Campaign activity.';
      if (checkable) showCheck(review, acknowledgement);
      if (reveal) revealWorkspaceControl(run, decision);
    };
    decision.prepend(terms, run);
    message.textContent = 'Ready to run once.';
  }

  void reviewDueSearch(row, options.activity, options.service, options.makeId, active).then(result => {
    if (!active()) return;
    if (result) showPlan(result);
    else message.textContent = 'This search could not be confirmed. If a search of this plan started a short time ago, try again after 10 minutes. Otherwise return to Campaign activity to check the schedule and connection.';
  }, () => {
    if (active()) message.textContent = 'Kareero could not check this search. Return to Campaign activity to refresh.';
  });
  return () => {
    if (!live) return;
    live = false;
    retireReview?.();
    lifetime.abort();
    reading.dispose();
    root.remove();
  };
}
