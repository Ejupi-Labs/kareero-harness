import { attemptStates } from './local-online-discovery';
import { sameActivityPlan, sameRun, type ActivityRow, type ActivityRun, type RunCursor, type RunGroup, type RunPage, type createLocalCampaignActivity } from './local-campaign-activity';
import type { OfferRunReview } from './saved-run-candidates';
import { focusWorkspaceControl, watchReadingPosition } from './workspace-focus';

type RunReader = Pick<ReturnType<typeof createLocalCampaignActivity>, 'runs' | 'runResults'>;
const stamp = new Intl.DateTimeFormat(undefined, {
  year: 'numeric', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit',
  second: '2-digit', timeZoneName: 'short',
});
const when = (seconds: number) => stamp.format(seconds * 1000);
const shortId = (id: string) => id.slice(0, 8) + '…' + id.slice(-8);

export function mountRecordedRuns(
  host: HTMLElement, original: ActivityRow, reader: RunReader,
  back: (trigger: HTMLButtonElement) => void, options: { fromUnconfirmedSettings?: true; offerReview?: OfferRunReview } = {},
) {
  const doc = host.ownerDocument;
  const el = <K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) => {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    return node;
  };
  const root = el('section');
  root.className = 'detail campaign-activity campaign-run-history';
  const heading = el('h1', 'Recorded runs');
  heading.id = 'recorded-search-runs';
  heading.tabIndex = -1;
  root.setAttribute('aria-labelledby', heading.id);
  const position = watchReadingPosition(doc);
  const lifetime = new AbortController();
  const live = () => !lifetime.signal.aborted && root.isConnected && host.contains(root) && !root.closest('[hidden], [inert]');
  let read = 0, focusVersion = 0, busy = false, usable = false;
  const fromSettings = options.fromUnconfirmedSettings === true;
  const hasUnconfirmed = fromSettings || original.unresolvedEarlier || original.unresolvedCurrent;
  let group: RunGroup = hasUnconfirmed ? 'unconfirmed' : 'all';
  let cursor: RunCursor = null;
  let page: RunPage | undefined;
  doc.addEventListener('focusin', () => { focusVersion++; }, { signal: lifetime.signal });

  function focus(target: HTMLElement) {
    focusWorkspaceControl(target);
    position.revealed();
  }

  function owns(trigger: HTMLElement) {
    const version = focusVersion;
    const unmoved = position.capture();
    return () => doc.hasFocus() && doc.activeElement === trigger && focusVersion === version && unmoved();
  }

  function button(label: string, press: (target: HTMLButtonElement) => void) {
    const control = el('button', label);
    control.type = 'button';
    control.className = 'button button-secondary';
    control.onkeydown = event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    };
    control.onclick = event => {
      if (!live() || event.detail > 1 || !root.contains(control) || control.closest('[hidden], [inert]') ||
          control.getAttribute('aria-disabled') === 'true') return;
      if (doc.activeElement !== control) control.focus({ preventScroll: true });
      press(control);
    };
    return control;
  }

  const intro = el('div');
  intro.className = 'intro';
  const query = el('p', 'Current query · ' + original.query);
  query.className = 'campaign-search-name';
  const references = el('details');
  references.className = 'campaign-activity-references';
  references.append(el('summary', 'Goal ' + shortId(original.goal.id) + ' · Campaign ' + shortId(original.campaignId)),
    el('p', 'Goal ' + original.goal.id), el('p', 'Campaign ' + original.campaignId));
  const owner = el('p', original.goal.title + ' · Current plan ' + original.revision);
  intro.append(owner, query, references);
  const exit = button(fromSettings ? 'Back to run settings' : 'Back to activity', back);
  exit.classList.add('campaign-back');
  const checks = el('div'), status = el('p'), checked = el('p');
  checks.className = 'campaign-checks';
  status.setAttribute('role', 'status');
  status.setAttribute('aria-atomic', 'true');
  checked.className = 'campaign-checked';
  checks.append(status, checked);
  const reason = el('p', 'An unconfirmed search may already have reached the provider. It stays counted as a run and is not repeated.');
  reason.className = 'campaign-run-warning';
  // This route starts from a fresh settings read, independent of the older Activity row.
  reason.hidden = !hasUnconfirmed;
  const navigation = el('div');
  navigation.className = 'actions campaign-pages';
  navigation.setAttribute('role', 'group');
  navigation.setAttribute('aria-label', 'Recorded search runs');
  const unconfirmed = button('Unconfirmed', ctl => void load('unconfirmed', null, ctl));
  const all = button('All runs', ctl => void load('all', null, ctl));
  const refresh = button('Refresh', ctl => void load(group, usable ? cursor : null, ctl));
  const previous = button('Previous', ctl => turn('previous', ctl));
  const next = button('Next', ctl => turn('next', ctl));
  navigation.append(unconfirmed, all, refresh, previous, next);
  const list = el('div');
  list.className = 'campaign-run-list';
  const reviews = new Map<HTMLElement, { dispose?: () => void }>();
  const reviewing = () => list.querySelector('.recorded-candidate-choice[aria-busy="true"]');
  function retireReview(owner: HTMLElement) {
    const review = reviews.get(owner);
    reviews.delete(owner);
    review?.dispose?.();
  }
  function retireReviews() {
    for (const owner of reviews.keys()) retireReview(owner);
  }
  // Keep the other expanded rows readable during a local review check.
  const held = new Set<HTMLButtonElement>();
  const reviewChanges = new MutationObserver(updateListControls);
  if (options.offerReview && !fromSettings) reviewChanges.observe(list, { subtree: true, attributes: true, attributeFilter: ['aria-busy'] });
  const pageHeading = el('h2');
  pageHeading.tabIndex = -1;
  root.append(heading, intro, exit, reason, checks, navigation, list);
  host.replaceChildren(root);
  focus(heading);

  function turn(direction: 'previous' | 'next', trigger: HTMLButtonElement) {
    if (!usable || !page?.runs.length) return;
    const run = page.runs[direction === 'previous' ? 0 : page.runs.length - 1];
    void load(group, { direction, operationId: run.operationId }, trigger);
  }

  function controls() {
    unconfirmed.setAttribute('aria-pressed', String(group === 'unconfirmed'));
    all.setAttribute('aria-pressed', String(group === 'all'));
    for (const control of [unconfirmed, all, refresh]) {
      control.setAttribute('aria-disabled', String(busy || (control !== refresh && !usable)));
    }
    for (const control of [previous, next]) {
      const available = control === previous ? page?.hasPrevious : page?.hasNext;
      control.hidden = !available && doc.activeElement !== control;
      control.setAttribute('aria-disabled', String(busy || !usable || !available));
    }
    updateListControls();
  }

  function updateListControls() {
    const checking = reviewing();
    for (const control of list.querySelectorAll('article > button')) {
      const open = control.getAttribute('aria-expanded') === 'true';
      control.setAttribute('aria-disabled', String(!open && (busy || !usable || !!checking)));
    }
    // A review can also disable its own control. Only release our temporary holds.
    for (const control of held) {
      if (!list.contains(control)) held.delete(control);
      else if (!busy && usable && !checking) {
        control.removeAttribute('aria-disabled');
        held.delete(control);
      }
    }
    if (busy || !usable || checking) {
      for (const control of list.querySelectorAll<HTMLButtonElement>('.recorded-candidate-choice button')) {
        if (checking?.contains(control) || control.getAttribute('aria-disabled') === 'true') continue;
        held.add(control);
        control.setAttribute('aria-disabled', 'true');
      }
    }
  }

  function failed(stale: boolean) {
    usable = false;
    retireReviews();
    status.textContent = stale
      ? 'This plan or run changed. Refresh the history or go back to ' + (fromSettings ? 'run settings.' : 'activity.')
      : 'Kareero could not check this history. Choose Refresh to try again.';
    if (page) checked.textContent = 'Earlier check · ' + when(page.checkedAt);
    controls();
  }

  function card(run: ActivityRun) {
    const item = el('article');
    const outcome = el('h3', attemptStates[run.outcome]);
    const identity = el('p', (run.revision === original.revision ? 'Current plan' : 'Earlier plan') + ' · Revision ' + run.revision);
    identity.className = 'campaign-identity';
    const title = el('div');
    title.className = 'campaign-run-title';
    title.append(outcome, identity);
    const started = el('p', 'Started ' + when(run.startedAt));
    const details = el('details');
    details.className = 'campaign-activity-references';
    details.append(el('summary', 'Run ' + shortId(run.operationId)),
      el('p', 'Scheduled ' + when(run.due)), el('p', 'Run ' + run.operationId));
    item.append(title, started, details);
    if (run.outcome !== 'completed' && run.outcome !== 'partial') return item;
    if (!run.candidateCount) {
      item.append(el('p', run.candidateCount === 0 ? 'No saved candidates.' : 'Saved results unavailable.'));
      return item;
    }
    const results = el('div');
    results.id = 'saved-results-' + run.operationId;
    results.hidden = true;
    const toggle = button('Show saved results', trigger => {
      if (results.hidden) void reveal(run, trigger, results);
      else {
        retireReview(results);
        results.hidden = true;
        results.replaceChildren();
        caption(false);
        focus(trigger);
        controls();
        if (usable && !busy) status.textContent = 'Saved results hidden.';
      }
    });
    function caption(open: boolean) {
      toggle.textContent = open ? 'Hide saved results' : 'Show saved results';
      toggle.setAttribute('aria-expanded', String(open));
      toggle.setAttribute('aria-label', toggle.textContent + ' · ' + when(run.startedAt) + ' · ' + run.operationId);
    }
    caption(false);
    toggle.setAttribute('aria-controls', results.id);
    item.append(toggle, results);

    async function reveal(selected: ActivityRun, trigger: HTMLButtonElement, destination: HTMLElement) {
      if (busy || !usable || reviewing()) return;
      const serial = ++read, stillHere = owns(trigger);
      busy = true;
      status.textContent = 'Checking this run’s saved results…';
      controls();
      const answer = await reader.runResults(original, selected);
      if (!live() || serial !== read || !list.contains(trigger)) return;
      busy = false;
      if (answer.status !== 'run_results' || !sameActivityPlan(answer.row, original) ||
          !sameRun(answer.run, selected) || answer.candidates.length !== selected.candidateCount) {
        failed(answer.status === 'stale');
        return;
      }
      controls();
      if (!stillHere()) {
        status.textContent = 'Results checked. Choose Show saved results again to read them.';
        return;
      }
      const note = el('p', 'Saved at search time. These listings have not been checked again.');
      const candidates = el('ol');
      for (const candidate of answer.candidates) {
        const line = el('li');
        line.append(el('strong', candidate.title), el('span', candidate.domain));
        candidates.append(line);
      }
      destination.replaceChildren(note, candidates);
      const { row } = answer;
      if (row.revoked || row.paused || row.expiresAt <= Math.floor(Date.now() / 1000)) {
        // This page offers no action under a stopped plan; say where one is.
        destination.append(el('p', 'This plan starts nothing new. A vacancy which Kareero already found eligible can still be prepared: go back to Today, open the goal “' +
          original.goal.title + '” and use its Campaign shortlist.'));
      }
      destination.hidden = false;
      caption(true);
      status.textContent = answer.candidates.length === 1 ? 'One saved result shown.' : answer.candidates.length + ' saved results shown.';
      if (options.offerReview && !fromSettings && group === 'all' && answer.candidates.length &&
          answer.row.goal.title === original.goal.title && answer.row.goal.createdAt === original.goal.createdAt) {
        const review: { dispose?: () => void } = {};
        reviews.set(destination, review);
        const available = () => {
          const checking = reviewing();
          return live() && usable && !busy && reviews.get(destination) === review && list.contains(item) && item.contains(trigger) &&
            item.contains(destination) && !destination.closest('[hidden], [inert]') && destination.contains(candidates) &&
            trigger.getAttribute('aria-expanded') === 'true' && (!checking || destination.contains(checking));
        };
        review.dispose = options.offerReview(destination, answer, available);
      }
    }
    return item;
  }

  async function load(requested: RunGroup, anchor: RunCursor, trigger?: HTMLButtonElement) {
    if (busy || !live()) return;
    const serial = ++read;
    const move = trigger ? owns(trigger) : () => false;
    group = requested;
    busy = true;
    usable = false;
    // Keep a focused navigation control in place until the reply arrives.
    retireReviews();
    list.replaceChildren();
    checked.textContent = '';
    status.textContent = 'Checking recorded runs…';
    controls();
    const answer = await reader.runs(original, requested, anchor);
    if (!live() || serial !== read) return;
    busy = false;
    if (answer.status !== 'runs') {
      page = undefined;
      failed(answer.status === 'stale');
      return;
    }
    const revealPage = move();
    cursor = anchor;
    page = answer;
    usable = true;
    checked.textContent = 'Checked ' + when(page.checkedAt);
    reason.hidden = !page.row.unresolvedEarlier && !page.row.unresolvedCurrent;
    const count = page.runs.length;
    pageHeading.textContent = count
      ? group === 'unconfirmed' ? 'Unconfirmed runs' : 'Recorded search history'
      : group === 'unconfirmed' ? 'No unconfirmed runs' : 'No recorded runs';
    list.append(pageHeading);
    if (!count) {
      list.append(el('p', group === 'unconfirmed' ? 'Choose All runs to check earlier outcomes.' : 'No search has been recorded for this campaign.'));
    } else {
      for (const run of page.runs) list.append(card(run));
    }
    status.textContent = count ? (count === 1 ? 'One run on this page.' : count + ' runs on this page.') : 'History checked.';
    if (revealPage && (trigger === previous || trigger === next)) focus(pageHeading);
    controls();
  }

  void load(group, null);
  return () => {
    read++;
    lifetime.abort();
    reviewChanges.disconnect();
    retireReviews();
    position.dispose();
    root.remove();
  };
}
