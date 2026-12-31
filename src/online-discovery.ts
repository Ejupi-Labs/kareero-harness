import type { RowPacketMount } from './campaign-packet-row';
import { holdTypedForm, leaveOpenWording } from './unsaved-wording-departure';
import type { CvDraftWorkspace } from './campaign-cv-draft';
import type { Goal } from './local-goals';
import { mountCampaignRunSettings } from './campaign-run-settings';
import { lostRepliesPauseText } from './local-campaign-run-settings';
import { createProfileAdapter, type Fact, type ProfileAdapter } from './local-profile-facts';
import { newMatching, prepareMatching, type MatchingDraft } from './campaign-matching';
import { matchingForm, matchingSummary } from './campaign-matching-form';
import { mountCandidateReview } from './campaign-candidate-review';
import type { ReadCampaignShortlist } from './campaign-shortlist';
import {
  attemptStates, campaignStates, type Campaign, type DiscoveryConnection,
  type DiscoveryReview, type DiscoveryStatus, type OnlineDiscovery, type ReviewRequest,
} from './local-online-discovery';

type Options = {
  goal: Goal; service: OnlineDiscovery; makeId: () => string; back: () => void; connections: () => void;
  openPacket?: RowPacketMount; profile?: Pick<ProfileAdapter, 'list'>; readShortlist?: ReadCampaignShortlist;
  /** Where the search being typed stays while this page is away. */
  kept?: KeptSearch; workspace?: Pick<CvDraftWorkspace, 'holdLeave'>;
};
const emptyDraft = () => ({ connection: '', query: '', domains: '', officialBoards: false,
  maxCandidates: '5', maxWebCalls: '1', maxOutputTokens: '2048', maxRuns: '1', intervalMinutes: '60', expiresIn: '24' });
export type KeptSearch = { value?: { draft: ReturnType<typeof emptyDraft>; matching: MatchingDraft } };
/** The typed parts of a search. A chosen connection or tick box is not wording. */
function typedSearch(draft: ReturnType<typeof emptyDraft>, matching: MatchingDraft) {
  return [draft.query, draft.domains, ...fields.map(([key]) => draft[key]), matching.headings, matching.markers,
    matching.maxInterpretations, ...matching.criteria.flatMap(item =>
      [item.label, item.accepted, item.unit, item.rangeSeparator, item.postingPrefix, item.factPrefix].filter(Boolean))];
}
const fields = [
  ['maxCandidates', 'Maximum leads per run', 1, 20],
  ['maxWebCalls', 'Maximum web searches per run', 1, 8],
  ['maxOutputTokens', 'Maximum output tokens per run', 256, 16384],
  ['maxRuns', 'Maximum runs', 1, 64],
  ['intervalMinutes', 'Minutes between runs', 1, 1440],
  ['expiresIn', 'Hours before authorization expires', 1, 744],
] as const;
const formatTime = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' });
const sourcePolicyText = 'Read retained postings up to the lead limit per run. Greenhouse: boards.greenhouse.io or job-boards.greenhouse.io and boards-api.greenhouse.io. Lever: jobs.lever.co and api.lever.co, or jobs.eu.lever.co and api.eu.lever.co. SmartRecruiters: jobs.smartrecruiters.com and api.smartrecruiters.com. Assess verified postings using the reviewed criteria.';
function utc(value: number) {
  return formatTime.format(value * 1000) + ' UTC';
}
function connectionKey(connection: DiscoveryConnection) {
  return connection.id + ':' + connection.generation;
}

export function mountOnlineDiscovery(host: HTMLElement, options: Options) {
  const { goal, service, makeId } = options;
  const doc = host.ownerDocument;
  const kept = options.kept ?? {};
  let { draft, matching } = kept.value ?? { draft: emptyDraft(), matching: newMatching() };
  // A kept search shows its form again, also beside saved campaigns.
  let showNew = !!kept.value;
  const typed = () => typedSearch(draft, matching);
  const unsavedSearch = () => JSON.stringify(typed()) !== JSON.stringify(typedSearch(emptyDraft(), newMatching()));
  // What was typed when a discard was chosen, and whether the exit is the step to Connections.
  let discarded: string | null = null, toConnections = false;
  let factList: Fact[] | null = null, factRead: Promise<void> | null = null;
  let candidateView: ReturnType<typeof mountCandidateReview> | null = null;
  let catalogPage: { after: string | null; next: string | null; campaigns: Campaign[] } | null = null;
  let state: DiscoveryStatus | null = null;
  let review: DiscoveryReview | null = null;
  let pendingAuthorization: { plan: DiscoveryReview; requestId: string } | null = null;
  let busy = false;
  let mustCheck = false;
  let active = true;
  let closeSettings: (() => void) | null = null;

  function el<K extends keyof HTMLElementTagNameMap>(tag: K, value?: string, className?: string) {
    const node = doc.createElement(tag);
    if (value !== undefined) node.textContent = value;
    if (className) node.className = className;
    return node;
  }
  function button(label: string, run: () => void, primary = false, disabled = false) {
    const node = el('button', label, 'button ' + (primary ? 'button-primary' : 'button-secondary'));
    node.type = 'button';
    node.disabled = disabled;
    node.addEventListener('click', run);
    return node;
  }
  function actions(...nodes: HTMLElement[]) {
    const row = el('div', undefined, 'actions');
    row.append(...nodes);
    return row;
  }
  function field(label: string, control: HTMLInputElement | HTMLSelectElement) {
    const wrapper = el('div', undefined, 'field');
    const caption = el('label', label);
    caption.htmlFor = control.id;
    wrapper.append(caption, control);
    return wrapper;
  }
  function facts(rows: [string, string][]) {
    const list = el('dl', undefined, 'agent-facts');
    for (const [label, value] of rows) list.append(el('dt', label), el('dd', value));
    return list;
  }

  const root = el('section', undefined, 'detail agent-session');
  const heading = el('h1', 'Search online');
  heading.tabIndex = -1;
  const notice = el('p', '', 'supporting');
  notice.setAttribute('role', 'status');
  const body = el('div');
  root.append(heading, el('p', goal.title), notice, body, actions(button('Back to agent session', () =>
    leaveOpenWording(root, () => {
      discarded = null;
      unsaved.requestLeave(() => { discarded = JSON.stringify(typed()); options.back(); });
    }))));
  host.replaceChildren(root);
  const unsaved = holdTypedForm({
    host, panel: root, identity: 'online-search', typed,
    unsaved: () => !toConnections && unsavedSearch(),
    held: () => root.hidden && !toConnections && unsavedSearch()
      ? 'Return to Search online from Run settings before leaving. Your search is not saved.' : null,
    fallback: () => body.querySelector<HTMLElement>('#online-discovery-query') ?? heading,
    workspace: options.workspace && { holdLeave: departure => options.workspace!.holdLeave({
      ...departure,
      approve(signal) {
        discarded = null;
        const answer = departure.approve(signal);
        // Only a question is answered later, so a later yes chose to discard.
        if (answer instanceof Promise) void answer.then(yes => { if (yes) discarded = JSON.stringify(typed()); });
        return answer;
      },
    }) },
  });
  heading.focus();

  function visibleCampaigns() {
    return catalogPage?.campaigns ?? state?.campaigns ?? [];
  }
  async function readPage(after: string | null) {
    const page = await service.campaignPage(goal.id, after);
    catalogPage = { ...page, after };
  }
  async function load() {
    let saved: DiscoveryStatus;
    try { saved = await service.status(goal.id, true); }
    catch { saved = await service.status(goal.id, false); }
    if (catalogPage) await readPage(catalogPage.after);
    return saved;
  }
  /** Resolves once the read in progress, or the one this starts, has been compared with the ticks. */
  function loadFacts() {
    if (factList !== null) return Promise.resolve();
    return factRead ??= readFacts().finally(() => { factRead = null; });
  }
  async function readFacts() {
    const read = await (options.profile ?? createProfileAdapter()).list();
    if (active && read.ok) {
      factList = read.value;
      // A kept search can name contributions which have changed since they were ticked.
      matching.selectedFacts = matching.selectedFacts.filter(ref =>
        read.value.some(fact => fact.id === ref.id && fact.revision === ref.revision));
      if (!candidateView && !busy && !review) {
        const panel = body.querySelector<HTMLElement>('[data-matching-facts]');
        const updated = formForMatching().querySelector('[data-matching-facts]');
        if (panel && updated) panel.replaceWith(updated);
      }
    }
  }
  function formForMatching() {
    const form = matchingForm(doc, matching, factList, id => {
      const current = body.querySelector<HTMLElement>('[data-matching-form]');
      if (current) { current.replaceWith(formForMatching()); if (id) doc.getElementById(id)?.focus(); }
    }, () => void loadFacts());
    form.dataset.matchingForm = '';
    return form;
  }
  async function operation(
    pending: string, run: () => Promise<string>, failed: string,
    checkAfterFailure = false, focus: 'check' | 'review' | 'preserve' = 'check',
  ) {
    if (busy || !active) return;
    const previousFocus = doc.activeElement;
    const ownsFocus = root.contains(previousFocus);
    busy = true;
    notice.textContent = pending;
    render();
    try {
      const message = await run();
      if (active) notice.textContent = message;
    } catch {
      if (checkAfterFailure) mustCheck = true;
      if (active) notice.textContent = failed;
    } finally {
      busy = false;
      if (active) {
        const restore = ownsFocus && (doc.activeElement === previousFocus || doc.activeElement === doc.body);
        render();
        if (restore && focus === 'review') (body.querySelector<HTMLElement>('h2') ?? check).focus();
        if (restore && focus === 'check') check.focus();
      }
    }
  }
  function checkState() {
    void operation('Checking this goal…', async () => {
      state = await load();
      if (pendingAuthorization) {
        const {plan} = pendingAuthorization;
        const record = state.campaigns.find(c => c.campaignId === plan.campaignId) ??
          (await service.status(goal.id, false, plan.campaignId)).campaigns[0];
        if (record) { finishAuthorization(); }
        else review = plan;
      }
      mustCheck = false;
      return state.connections === null ? 'Saved campaigns read. Discovery connections could not be checked.' : '';
    }, 'The campaign could not be read. Check again.', true);
  }

  const check = button('Check campaigns', checkState);
  root.insertBefore(actions(check), body);

  function showPlan(plan: Campaign['plan'], budget: Campaign['effectiveSearchBudget']) {
    const choice = state?.connections?.find(item => item.id === plan.connectionId && item.generation === plan.connectionGeneration);
    const summary = el('div');
    summary.append(facts([
      ['Search query', plan.query],
      ['Search domains', plan.allowedDomains.join(', ') || 'No domain restriction'],
      ['Connection', choice?.model ?? 'Connection unavailable for this revision'],
      ['Destination', 'OpenAI web search · api.openai.com'],
      ['Maximum leads per run', String(plan.maxCandidates)],
      ['Official source reads', plan.sourcePolicy ? sourcePolicyText : 'Review each retained search before processing its candidates'],
      ['Maximum web searches per run', String(budget.maxWebCalls)],
      ['Maximum output tokens per run', String(budget.maxOutputTokens)],
      ['Maximum runs', String(plan.maxRuns)],
      ['Minutes between runs', String(plan.intervalMinutes)],
      ['Authorization expires', utc(plan.expiresAt)],
    ]));
    if (plan.matching) {
      const semantic = plan.matching.semantic;
      const model = state?.connections?.find(c => c.id === semantic?.connectionId && c.generation === semantic.connectionGeneration)?.model;
      summary.append(matchingSummary(doc, plan.matching, factList, model));
    }
    return summary;
  }
  function runSearch(campaign: Campaign) {
    if (mustCheck || !visibleCampaigns().includes(campaign)) return;
    void operation('Running the authorized search…', async () => {
      const requestId = makeId();
      const outcome = await service.run(goal.id, campaign, requestId);
      try { state = await load(); }
      catch {
        mustCheck = true;
        return 'The search replied. Check campaigns to read the saved result.';
      }
      if (active && campaign.plan.sourcePolicy && ['completed','partial'].includes(outcome)) {
        const fresh = visibleCampaigns().find(c => c.campaignId === campaign.campaignId) ??
          (await service.status(goal.id, false, campaign.campaignId)).campaigns[0];
        const attempt = fresh?.attempts.find(a => a.operationId === requestId);
        if (fresh && attempt?.leads.length && fresh.plan.sourcePolicy === campaign.plan.sourcePolicy && fresh.revision === campaign.revision) {
          openCandidates(fresh, attempt, true);
          return 'Search saved. Checking approved official sources.';
        }
      }
      if (outcome === 'not_sent') {
        return 'Nothing was sent because the connection could not be opened. No run was used.';
      }
      return outcome === 'idle' ? 'That scheduled run is no longer available. Current campaign state is shown.'
        : 'The saved campaign result is shown below.';
    }, 'This search could not be confirmed. Check campaigns before another action.', true);
  }
  function openCandidates(campaign: Campaign, attempt: Campaign['attempts'][number], continueApproved: boolean) {
    const id = 'retained-' + attempt.operationId;
    check.hidden = true;
    candidateView = mountCandidateReview(body, { goalId: goal.id, campaignId: campaign.campaignId,
      expectedRevision: attempt.revision ?? campaign.revision, operationId: attempt.operationId }, service, () => {
      candidateView?.dispose(); candidateView = null; check.hidden = false; render(); doc.getElementById(id)?.focus();
    }, options.readShortlist, continueApproved, state?.connections ?? [], options.openPacket);
  }
  function drawCampaign(campaign: Campaign) {
    const card = el('section', undefined, 'agent-section');
    card.append(el('h2', 'Campaign'), el('p', campaignStates[campaign.status]),
      showPlan(campaign.plan, campaign.effectiveSearchBudget),
      facts([['Runs used', String(campaign.used)], ['Next scheduled run', utc(campaign.nextDue)]]));
    if (campaign.status === 'paused' && campaign.pausedAfterLostReplies === true) {
      // An expired plan's text offers no Resume, so nothing says where it is.
      const where = campaign.plan.expiresAt > Math.floor(Date.now() / 1000) ? ' Resume is in Run settings.' : '';
      card.append(el('p', lostRepliesPauseText(campaign.plan, campaign.used) + where));
    }
    const now = Math.floor(Date.now() / 1000);
    if (campaign.plan.expiresAt <= now) {
      card.append(el('p', 'No new search runs under this plan. What it already found stays usable.'));
    }
    const canRun = campaign.status === 'active' && campaign.nextDue <= now && campaign.plan.expiresAt > now
      && state?.connections?.some(item => item.id === campaign.plan.connectionId && item.generation === campaign.plan.connectionGeneration);
    const settings = button('Run settings', () => {
      if (!active || busy || closeSettings || !root.contains(settings) || !visibleCampaigns().includes(campaign)) return;
      const panel = el('div');
      root.hidden = true;
      host.append(panel);
      const dispose = mountCampaignRunSettings(panel, {
        campaign, service: service.runSettings, makeId,
        back: () => {
          closeSettings?.();
          closeSettings = null;
          root.hidden = false;
          unsaved.clearHoldNotice();
          check.focus();
          checkState();
        },
      });
      closeSettings = () => { dispose(); panel.remove(); };
    }, false, busy || mustCheck);
    const run = button('Run due search', () => {
      if (root.contains(run)) runSearch(campaign);
    }, true, busy || mustCheck || !canRun);
    card.append(actions(run, settings));
    if (campaign.attempts.length === 0) card.append(el('p', 'No search recorded yet.'));
    for (const attempt of campaign.attempts) {
      const result = el('article', undefined, 'agent-record');
      result.append(el('h3', attemptStates[attempt.status]), el('p', utc(attempt.startedAt)));
      if (attempt.status === 'completed' && !attempt.leads.length) result.append(el('p', 'No leads returned.'));
      if (attempt.leads.length && ['completed', 'partial'].includes(attempt.status)) {
        const list = el('ul');
        for (const lead of attempt.leads) {
          const item = el('li');
          const source = attempt.postings?.find(posting => posting.sourceUrl === lead.sourceUrl);
          const label = source?.status === 'verified' ? 'Official source verified'
            : source ? 'Official source verification unconfirmed' : 'Lead awaiting source verification';
          item.append(el('strong', lead.title), el('p', lead.sourceUrl, 'agent-verbatim'), el('p', label));
          list.append(item);
        }
        result.append(list);
        const open = button('Open retained candidates', () => openCandidates(campaign, attempt, false), false, busy || mustCheck);
        open.id = 'retained-' + attempt.operationId; result.append(open);
      }
      card.append(result);
    }
    body.append(card);
  }
  function finishAuthorization() {
    catalogPage = null; showNew = false; draft = emptyDraft(); matching = newMatching(); pendingAuthorization = null;
  }
  function authorize(plan: DiscoveryReview) {
    if (busy || mustCheck || review !== plan) return;
    review = null;
    const requestId = pendingAuthorization?.plan === plan ? pendingAuthorization.requestId : makeId();
    pendingAuthorization = { plan, requestId };
    void operation('Saving the campaign authorization…', async () => {
      await service.authorize(goal.id, plan, requestId);
      finishAuthorization();
      try { state = await load(); }
      catch {
        mustCheck = true;
        return 'Campaign authorized. Check campaigns to read the saved state.';
      }
      return 'Campaign authorized. Choose Run due search to start.';
    }, 'Authorization could not be confirmed. Check campaigns before another action.', true);
  }
  function drawReview(plan: DiscoveryReview) {
    const label = el('h2', 'Review online search');
    label.tabIndex = -1;
    body.append(label, el('p', 'Review the exact query and limits below. Authorizing saves the plan on this device. Choose Run due search separately to contact the provider.'),
      showPlan(plan.plan, plan.effectiveSearchBudget),
      actions(button('Authorize campaign', () => authorize(plan), true, busy || mustCheck),
        button('Edit search', () => { review = null; pendingAuthorization = null; render(); body.querySelector('input')?.focus(); }, false, busy)));
  }
  function prepare(choice: DiscoveryConnection, numeric: Map<string, number>) {
    const query = draft.query.trim();
    const domains = draft.domains.split(',').map(domain => domain.trim().toLowerCase()).filter(Boolean).sort();
    if (!query || Array.from(query).length > 300 || /[\p{Cc}\p{Cs}]/u.test(query)
        || domains.length > 10 || new Set(domains).size !== domains.length) {
      notice.textContent = 'Enter a single-line search query and up to ten distinct domains.';
      return;
    }
    let selected;
    try { selected = prepareMatching(matching, choice); }
    catch (error) { notice.textContent = error instanceof Error ? error.message : 'Check the matching criteria.'; return; }
    void operation('Preparing the local review…', async () => {
      // The ticks of a kept search are compared with what is confirmed now before they are reviewed.
      if (selected?.selectedFacts.length) {
        await loadFacts();
        if (!active) return '';
        selected.selectedFacts = matching.selectedFacts.map(ref => ({ ...ref }));
      }
      const request: ReviewRequest = {
        version: 1, requestId: makeId(), campaignId: makeId(), expectedRevision: 0,
        goalId: goal.id, connectionId: choice.id, connectionGeneration: choice.generation,
        query, allowedDomains: domains, maxCandidates: numeric.get('maxCandidates')!,
        maxRuns: numeric.get('maxRuns')!, intervalMinutes: numeric.get('intervalMinutes')!,
        expiresAt: Math.floor(Date.now() / 1000) + numeric.get('expiresIn')! * 3600,
        searchBudget: { maxWebCalls: numeric.get('maxWebCalls')!, maxOutputTokens: numeric.get('maxOutputTokens')! },
        ...(selected ? { matching: selected } : {}),
        ...(draft.officialBoards ? { sourcePolicy: 'official_boards_v1' as const } : {}),
      };
      review = await service.review(request);
      return 'Search review ready.';
    }, 'Kareero could not prepare this plan. Check the criteria and connection.', false, 'review');
  }
  function drawDraft(connections: DiscoveryConnection[]) {
    const unavailable = busy || mustCheck;
    const form = el('form');
    const query = el('input');
    query.id = 'online-discovery-query';
    query.required = true;
    query.maxLength = 600;
    query.value = draft.query;
    query.addEventListener('input', () => { draft.query = query.value; });
    const domains = el('input');
    domains.id = 'online-discovery-domains';
    domains.maxLength = 2540;
    domains.value = draft.domains;
    domains.addEventListener('input', () => { draft.domains = domains.value; });
    const select = el('select');
    select.id = 'online-discovery-connection';
    select.required = true;
    const placeholder = el('option', 'Select a connection');
    placeholder.value = '';
    select.append(placeholder);
    for (const item of connections) {
      const option = el('option', item.model);
      option.value = connectionKey(item);
      select.append(option);
    }
    select.value = draft.connection;
    select.addEventListener('change', () => { draft.connection = select.value; });
    const controls = el('fieldset');
    controls.disabled = unavailable;
    controls.append(el('legend', 'New campaign'), field('Search query', query),
      actions(button('Use goal title', () => { query.value = goal.title; draft.query = goal.title; query.focus(); })),
      field('Limit to domains (optional, comma separated)', domains), field('Discovery connection', select));
    const numbers = fields.map(([key, label, min, max]) => {
      const input = el('input');
      input.id = 'online-discovery-' + key;
      input.type = 'number';
      input.required = true;
      input.min = String(min);
      input.max = String(max);
      input.value = draft[key];
      input.addEventListener('input', () => { draft[key] = input.value; });
      controls.append(field(label, input));
      return [key, input] as const;
    });
    const submit = el('button', 'Review search', 'button button-primary');
    submit.type = 'submit';
    const autoRead = el('input'); autoRead.type = 'checkbox'; autoRead.id = 'approved-official-boards'; autoRead.checked = draft.officialBoards;
    autoRead.addEventListener('change', () => { draft.officialBoards = autoRead.checked; });
    controls.append(field('Automatically process supported official postings after each search', autoRead),
      el('p', sourcePolicyText, 'supporting'), formForMatching(), actions(submit));
    form.append(controls);
    form.addEventListener('submit', event => {
      event.preventDefault();
      if (unavailable || busy || mustCheck || !form.reportValidity()) return;
      const choice = connections.find(item => connectionKey(item) === select.value);
      if (choice) prepare(choice, new Map(numbers.map(([key, input]) => [key, input.valueAsNumber])));
    });
    body.append(form);
  }

  function render() {
    if (candidateView) return;
    check.disabled = busy;
    body.replaceChildren();
    if (review) { drawReview(review); return; }
    if (!state) return;
    for (const item of visibleCampaigns()) drawCampaign(item);
    if (state.campaigns.length === 20 || catalogPage) {
      const browse = (cursor: string | null) => void operation('Reading saved campaigns…', async () => {
        await readPage(cursor);
        return 'Saved campaigns in identifier order.';
      }, 'The campaign page could not be read.');
      const next = catalogPage?.next;
      body.append(actions(button('Browse campaigns from the start', () => browse(null), false, busy),
        ...(next ? [button('Next campaign page', () => browse(next), false, busy)] : [])));
    }
    if (state.connections?.length) {
      if (!state.campaigns.length || showNew) drawDraft(state.connections);
      else body.append(actions(button('New campaign', () => {
        showNew = true; render(); doc.getElementById('online-discovery-query')?.focus();
      }, false, busy || mustCheck)));
    }
    if (!state.connections?.length) body.append(
      el('p', state.connections === null ? 'Discovery connections could not be checked.' : 'Configure an API connection to search online.'),
      actions(button('Open Connections', () => {
        // A step of the same task, so it keeps the search and asks nothing.
        toConnections = true;
        try { options.connections(); } finally { toConnections = false; }
      }, false, busy)));
  }
  void operation('Checking this goal…', async () => { state = await load(); return ''; },
    'The campaign could not be read. Check again.', false, 'preserve');
  if (matching.enabled) void loadFacts();
  return { dispose() {
    active = false;
    // Kept unless the person chose to discard it.
    kept.value = discarded === JSON.stringify(typed()) || !unsavedSearch() ? undefined : { draft, matching };
    unsaved.dispose(); candidateView?.dispose(); closeSettings?.(); root.remove();
  } };
}
