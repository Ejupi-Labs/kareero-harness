import { attemptStates, type OnlineDiscovery } from './local-online-discovery';
import { offerRecordedCandidates, type RecordedRunServices } from './saved-run-candidates';
import { dueSearchAvailable } from './due-campaign-search';
import { mountDueSearchReview } from './review-due-search';
import { mountCampaignRunSettings } from './campaign-run-settings';
import type { CampaignSettingsService } from './local-campaign-run-settings';
import { sameActivityPlan, type ActivityCursor, type ActivityPage, type ActivityRow, type createLocalCampaignActivity } from './local-campaign-activity';
import { focusWorkspaceControl, watchReadingPosition } from './workspace-focus';
import { mountRecordedRuns } from './campaign-recorded-runs';

type Options = RecordedRunServices & {
  activity: ReturnType<typeof createLocalCampaignActivity>;
  settings: CampaignSettingsService;
  discovery: Pick<OnlineDiscovery, 'run'> & RecordedRunServices['discovery'];
  makeId: () => string;
  back: () => void;
};
const first: ActivityCursor = { action: 'first' };
const formatter = new Intl.DateTimeFormat(undefined, {
  year: 'numeric', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit', timeZoneName: 'short',
});
const seconds = (value: number) => formatter.format(value * 1000);
const reference = (value: string) => value.slice(0, 8) + '…' + value.slice(-8);

function blockers(row: ActivityRow, checkedAt: number) {
  const items = [];
  if (row.unresolvedCurrent) items.push('A search on this revision is unconfirmed');
  if (row.unresolvedEarlier) items.push('An earlier search is unconfirmed');
  if (row.revoked) items.push('Authorization revoked');
  if (row.pausedAfterLostReplies) {
    const another = row.expiresAt > checkedAt && row.used < row.maxRuns;
    items.push('Paused after three searches without a confirmed reply. Candidate processing and automatic sending under this plan wait too' +
      (another ? '. Open Run settings to resume' : ''));
  } else if (row.paused) items.push('Paused');
  if (row.expiresAt <= checkedAt) items.push('Expired');
  if (row.used >= row.maxRuns) items.push('Run limit reached');
  return items;
}

export function mountCampaignActivity(host: HTMLElement, options: Options) {
  const doc = host.ownerDocument;
  const el = <K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) => {
    const node = doc.createElement(tag); if (text !== undefined) node.textContent = text; return node;
  };
  const root = el('section');
  root.className = 'detail campaign-activity';
  const heading = el('h1', 'Campaign activity');
  heading.id = 'campaign-activity-heading'; heading.tabIndex = -1;
  root.setAttribute('aria-labelledby', heading.id);
  const announce = el('p'), checked = el('p');
  announce.setAttribute('role', 'status'); announce.setAttribute('aria-atomic', 'true');
  const collection = el('div'), actions = el('div');
  collection.className = 'campaign-schedules';
  actions.className = 'actions campaign-pages';
  checked.className = 'campaign-checked';
  const lifetime = new AbortController();
  const reading = watchReadingPosition(doc);
  let live = true, read = 0, focusVersion = 0, busy = false, confirmed = false;
  let cursor: ActivityCursor = first;
  let page: ActivityPage | undefined, closeDetail: (() => void) | undefined;
  const cards = new Map<string, {
    section: HTMLElement; facts: HTMLElement; values: HTMLDListElement; row: ActivityRow;
    settings: HTMLButtonElement; runs: HTMLButtonElement; due: HTMLButtonElement;
  }>();
  const active = () => live && root.isConnected && !root.hidden;
  doc.addEventListener('focusin', () => { focusVersion++; }, { signal: lifetime.signal });
  let pendingDraw: (() => void) | undefined;
  function selectingCards() {
    const selection = doc.getSelection();
    if (!selection || selection.isCollapsed) return false;
    for (let index = 0; index < selection.rangeCount; index++) {
      if (selection.getRangeAt(index).intersectsNode(collection)) return true;
    }
    return false;
  }
  doc.addEventListener('selectionchange', () => {
    if (!pendingDraw || selectingCards()) return;
    const apply = pendingDraw;
    pendingDraw = undefined;
    apply();
  }, { signal: lifetime.signal });
  const button = (label: string, handler: (target: HTMLButtonElement) => void) => {
    const control = el('button', label); control.type = 'button'; control.className = 'button button-secondary';
    control.onkeydown = event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    };
    control.onclick = () => {
      if (active() && root.contains(control) && !control.hidden && control.getAttribute('aria-disabled') !== 'true') handler(control);
    };
    return control;
  };
  function ownsFocus(target: HTMLElement) {
    const version = focusVersion;
    return () => doc.hasFocus() && doc.activeElement === target && focusVersion === version;
  }
  const refresh = button('Refresh', control => void load(cursor, control));
  const restart = button('First page', control => void load(first, control));
  const previous = button('Previous', control => {
    if (page?.hasPrevious) void load({ action: 'before', campaignId: page.rows[0].campaignId }, control);
  });
  const next = button('Next', control => {
    if (page?.hasNext) void load({ action: 'after', campaignId: page.rows[page.rows.length - 1].campaignId }, control);
  });
  refresh.dataset.focus = 'campaign-activity-refresh';
  const back = button('Back to Today', options.back);
  actions.append(refresh, restart, previous, next);
  const intro = el('p', 'Review a due search here to run it yourself. Automatic searches need a worker and a connection. Manage local searches in each goal.');
  intro.className = 'intro';
  const checks = el('div');
  checks.className = 'campaign-checks';
  checks.append(announce, checked);
  back.classList.add('campaign-back');
  root.append(heading, intro, back, checks, actions, collection);
  host.replaceChildren(root);
  focusWorkspaceControl(heading);

  function updateControls() {
    refresh.setAttribute('aria-disabled', String(busy));
    restart.hidden = cursor.action === 'first' && confirmed;
    restart.setAttribute('aria-disabled', String(busy));
    previous.hidden = !page?.hasPrevious;
    next.hidden = !page?.hasNext;
    for (const action of [previous, next]) action.setAttribute('aria-disabled', String(busy || !confirmed));
    for (const view of cards.values()) {
      view.settings.setAttribute('aria-disabled', String(busy || !confirmed));
      view.runs.setAttribute('aria-disabled', String(busy || !confirmed));
      view.due.setAttribute('aria-disabled', String(busy || !confirmed));
    }
  }

  function draw(data: ActivityPage) {
    const incoming = new Map(data.rows.map(row => [row.campaignId, row]));
    for (const [id, card] of cards) {
      const row = incoming.get(id);
      if (!row || !sameActivityPlan(row, card.row)) {
        card.section.remove();
        cards.delete(id);
      }
    }
    data.rows.forEach((row, index) => {
      let card = cards.get(row.campaignId);
      if (!card) {
        const section = el('section'), facts = el('div');
        section.className = 'agent-section';
        const settings = button('Run settings', control => {
          const current = cards.get(row.campaignId);
          if (current?.settings === control) void openSettings(current.row, control);
        });
        const runs = button('Review recorded runs', () => {
          const selected = cards.get(row.campaignId);
          if (selected?.runs === runs) openRuns(selected.row);
        });
        const due = button('Review due search', control => {
          const selected = cards.get(row.campaignId);
          if (selected?.due === control && page && dueSearchAvailable(selected.row, page.checkedAt)) {
            openDueSearch(selected.row);
          }
        });
        due.className = 'button button-primary';
        const choices = el('div');
        choices.className = 'campaign-activity-actions';
        choices.append(settings, runs);
        facts.className = 'campaign-summary';
        settings.classList.add('campaign-settings-action');
        const values = el('dl');
        const refs = el('details');
        refs.className = 'campaign-activity-references';
        refs.append(el('summary', 'Full goal and campaign references'),
          el('p', 'Goal ' + row.goal.id), el('p', 'Campaign ' + row.campaignId));
        // A refresh of this same plan keeps the original opener and open disclosure in place.
        section.append(facts, choices, values, refs);
        card = { section, facts, settings, runs, due, values, row };
        cards.set(row.campaignId, card);
      }
      card.row = row;
      const { section, facts, settings, runs, due, values } = card;
      const goalReference = data.rows.some(other => other.goal.id !== row.goal.id &&
        reference(other.goal.id) === reference(row.goal.id)) ? row.goal.id : reference(row.goal.id);
      const campaignReference = data.rows.some(other => other.campaignId !== row.campaignId &&
        reference(other.campaignId) === reference(row.campaignId)) ? row.campaignId : reference(row.campaignId);
      const title = el('h2', row.goal.title);
      title.id = 'campaign-activity-' + row.campaignId;
      section.setAttribute('aria-labelledby', title.id);
      settings.dataset.focus = title.id + '-settings';
      settings.setAttribute('aria-label', `Run settings · ${row.goal.title} · ${row.query} · ${campaignReference}`);
      runs.dataset.focus = title.id + '-runs';
      runs.setAttribute('aria-label', `Review recorded runs · ${row.goal.title} · ${row.query} · ${campaignReference}`);
      if (dueSearchAvailable(row, data.checkedAt)) {
        due.dataset.focus = title.id + '-due';
        due.setAttribute('aria-label', `Review due search · ${row.goal.title} · ${row.query} · ${campaignReference}`);
        if (!due.isConnected) settings.before(due);
      } else {
        due.remove();
      }
      const blocked = blockers(row, data.checkedAt);
      const state = el('p', blocked.length ? blocked.join(' · ') : row.nextDue <= data.checkedAt ? 'Eligible time reached' : 'Authorized');
      state.className = blocked.length ? 'campaign-state needs-attention' : 'campaign-state';
      const query = el('p', row.query);
      query.className = 'campaign-search-name';
      const identity = el('p', `Goal saved ${formatter.format(new Date(row.goal.createdAt))} · Goal ${goalReference} · Campaign ${campaignReference}`);
      identity.className = 'campaign-identity';
      facts.replaceChildren(title, query, state, identity);
      const schedule = doc.createDocumentFragment();
      for (const [term, value] of [
        ['Plan revision', String(row.revision)], ['Background search', row.backgroundEnabled ? 'Allowed' : 'Off'],
        ['Interval', `${row.intervalMinutes} ${row.intervalMinutes === 1 ? 'minute' : 'minutes'}`],
        ['Next scheduled time', seconds(row.nextDue)], ['Expires', seconds(row.expiresAt)],
        ['Runs used', `${row.used} of ${row.maxRuns}`],
        ['Last attempt', row.last.kind === 'attempt'
          ? `${attemptStates[row.last.outcome]} · Revision ${row.last.revision} · ${seconds(row.last.startedAt)}`
          : row.last.kind === 'none' ? 'No attempts recorded' : 'Attempt summary unavailable'],
      ]) {
        const pair = el('div');
        pair.append(el('dt', term), el('dd', value));
        schedule.append(pair);
      }
      values.replaceChildren(schedule);
      const position = collection.children[index] ?? null;
      if (position !== section) collection.insertBefore(section, position);
    });
  }

  async function load(requested: ActivityCursor, trigger?: HTMLElement, returning?: ActivityRow, destination: 'settings' | 'runs' | 'due' = 'settings') {
    if (!active()) return;
    pendingDraw = undefined;
    const token = ++read, stillFocused = trigger ? ownsFocus(trigger) : () => false;
    const samePosition = reading.capture();
    busy = true;
    announce.textContent = 'Checking saved campaign activity…';
    updateControls();
    const result = await options.activity.page(requested);
    if (!active() || token !== read) return;
    busy = false;
    if (result.status !== 'page') {
      confirmed = false;
      checked.textContent = page ? 'Earlier check · ' + seconds(page.checkedAt) : '';
      announce.textContent = result.status === 'stale'
        ? 'This campaign activity page has changed. Check again or return to the first page.'
        : 'Kareero could not check campaign activity. Choose Refresh to try again.';
      updateControls();
      return;
    }
    const apply = (mayMove: boolean) => {
      if (!active() || token !== read) return;
      const move = mayMove && stillFocused() && (destination === 'settings' || samePosition());
      const focusedCard = [...cards.values()].find(card => card.section.contains(doc.activeElement));
      const dueFocus = focusedCard?.due === doc.activeElement && doc.hasFocus() ? focusedCard : undefined;
      const beforeDraw = focusVersion;
      cursor = requested; page = result; confirmed = true;
      draw(result);
      checked.textContent = 'Checked ' + seconds(result.checkedAt);
      const removed = focusedCard && !focusedCard.section.isConnected;
      const returned = returning && cards.get(returning.campaignId);
      const matchingReturn = returning && returned && sameActivityPlan(returned.row, returning) &&
        (destination !== 'due' || (returned.row.goal.title === returning.goal.title &&
          returned.row.goal.createdAt === returning.goal.createdAt)) ? returned : undefined;
      const occurrenceChanged = destination === 'due' && returning && matchingReturn &&
        (!matchingReturn.due.isConnected || matchingReturn.row.nextDue !== returning.nextDue || matchingReturn.row.used !== returning.used);
      announce.textContent = occurrenceChanged
        ? 'The scheduled search changed. Review recorded runs for this campaign.'
        : returning && !matchingReturn
        ? returned
          ? destination === 'due' ? 'The selected campaign changed while the search was open.'
            : destination === 'runs' ? 'The selected campaign changed while its history was open.' : 'The selected campaign changed while settings were open.'
          : 'The selected campaign is no longer on this page.'
        : result.rows.length ? 'Saved campaign activity checked.' : 'No saved campaign searches';
      updateControls();
      if (dueFocus && !dueFocus.due.isConnected && beforeDraw === focusVersion && doc.activeElement === doc.body) {
        // A refresh can remove just this action while its campaign remains on the page.
        const fallback = dueFocus.runs.isConnected ? dueFocus.runs : heading;
        if (mayMove && samePosition()) focusWorkspaceControl(fallback);
        else fallback.focus({ preventScroll: true });
      } else if (move && matchingReturn) {
        focusWorkspaceControl(occurrenceChanged ? matchingReturn.runs : matchingReturn[destination]);
      } else if ((removed && mayMove && (destination === 'settings' || samePosition())) || (move && trigger?.hidden)) {
        focusWorkspaceControl(heading);
      }
    };
    if (selectingCards()) {
      // Keep the original text nodes while the reader is copying a search.
      confirmed = false;
      pendingDraw = () => apply(false);
      checked.textContent = page ? 'Earlier check · ' + seconds(page.checkedAt) : '';
      announce.textContent = 'Campaign activity checked. Clear the selection to see the update.';
      updateControls();
      return;
    }
    apply(true);
  }

  function openDueSearch(row: ActivityRow) {
    if (!active() || busy || !confirmed) return;
    const panel = el('div');
    root.hidden = true;
    host.append(panel);
    const close = mountDueSearchReview(panel, row, {
      activity: options.activity, service: options.discovery, makeId: options.makeId,
      offerReview: offerRecordedCandidates(panel, row, options),
      back: () => {
        closeDetail?.();
        closeDetail = undefined;
        root.hidden = false;
        focusWorkspaceControl(heading);
        reading.revealed();
        void load(cursor, heading, row, 'due');
      },
    });
    closeDetail = () => { close(); panel.remove(); };
  }

  function openRuns(row: ActivityRow) {
    if (!active() || busy || !confirmed) return;
    const panel = el('div');
    root.hidden = true;
    host.append(panel);
    const close = mountRecordedRuns(panel, row, options.activity, () => {
      closeDetail?.();
      closeDetail = undefined;
      root.hidden = false;
      focusWorkspaceControl(heading);
      reading.revealed();
      void load(cursor, heading, row, 'runs');
    }, { offerReview: offerRecordedCandidates(panel, row, options) });
    closeDetail = () => { close(); panel.remove(); };
  }

  async function openSettings(row: ActivityRow, trigger: HTMLButtonElement) {
    // A deliberate pointer activation does not always focus a button in WebKit.
    if (doc.activeElement !== trigger) trigger.focus({ preventScroll: true });
    const token = ++read, canMove = ownsFocus(trigger);
    busy = true;
    announce.textContent = 'Checking the selected campaign…';
    updateControls();
    const result = await options.activity.select(row);
    if (!active() || token !== read) return;
    busy = false;
    if (result.status !== 'selection') {
      confirmed = false;
      checked.textContent = page ? 'Earlier check · ' + seconds(page.checkedAt) : '';
      announce.textContent = 'The selected campaign could not be confirmed. Refresh campaign activity to check again.';
      updateControls();
      return;
    }
    if (!canMove()) {
      announce.textContent = 'Campaign checked. Choose Run settings again to open it.';
      updateControls();
      return;
    }
    announce.textContent = '';
    updateControls();
    const selected = result.row;
    const panel = el('div');
    root.hidden = true;
    host.append(panel);
    let closeRuns: (() => void) | undefined;
    const close = mountCampaignRunSettings(panel, {
      campaign: { campaignId: selected.campaignId, revision: selected.revision, plan: {
        goalId: selected.goal.id, query: selected.query, expiresAt: selected.expiresAt, maxRuns: selected.maxRuns,
      } },
      activityGoal: selected.goal,
      service: options.settings, makeId: options.makeId, backLabel: 'Back to campaign activity',
      reviewUnconfirmed: resume => {
        if (!live || !panel.isConnected || closeRuns) return false;
        const history = el('div');
        host.append(history);
        const closeHistory = mountRecordedRuns(history, selected, options.activity, trigger => {
          if (!live || !panel.isConnected || !closeRuns) return;
          const ownsReturn = doc.hasFocus() && doc.activeElement === trigger && doc.getSelection()?.isCollapsed !== false;
          closeRuns();
          closeRuns = undefined;
          resume(ownsReturn);
        }, { fromUnconfirmedSettings: true });
        closeRuns = () => { closeHistory(); history.remove(); };
        return true;
      },
      back: () => {
        closeDetail?.();
        closeDetail = undefined;
        root.hidden = false;
        focusWorkspaceControl(heading);
        void load(cursor, heading, selected);
      },
    });
    closeDetail = () => { closeRuns?.(); closeRuns = undefined; close(); panel.remove(); };
  }

  void load(first);
  return { dispose() { live = false; read++; pendingDraw = undefined; lifetime.abort(); reading.dispose(); closeDetail?.(); root.remove(); } };
}
